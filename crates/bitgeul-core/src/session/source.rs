//! 문서의 원문 형식 갈래(첫 바퀴 C3). 한컴 문서(hwp·hwpx 등)는 지금 길을 그대로 부르고, 마크다운은 원문 지도 위에서
//! 고친 조각만 바꿔 끼운다. 세션(`mod.rs`·`worker.rs`·`save.rs`)은 형식 갈래를 이 파일로 넘기는 줄만 가진다.
//!
//! 마크다운 문서의 길:
//! - 열기: 확장자(`.md`·`.markdown`, 대소문자 무시)로 고른다(rhwp의 형식 판별보다 앞). 원문 지도(`SourceMap`) →
//!   블록 → `DocEngine::from_blocks`(문서 작업 스레드에서). 블록 하나 = 최상위 문단 하나. 지은 직후의 문단 글을 블록마다
//!   적어 두고(`base`), 지도가 고칠 수 있다고 한 조각 가운데 그 글이 화면 글과 글자 그대로 같은 것만 고칠 수 있다.
//!   지문·받은 원본 보관·바깥 변경 감지는 원문 md 바이트로 한다(엔진의 `original()`은 지은 hwpx 바이트라 쓰지 않는다).
//! - 편집: 엔진을 바꾸기 **전에** 묶음 전체를 본다(`check_edit`). 글 넣기·지우기·바꾸기·문단 나누기·합치기는
//!   건드리는 문단이 모두 고칠 수 있는 조각이거나 새 문단이면 받고, 잠긴 조각이면 `PART_LOCKED`. 모양·그림·표 명령은
//!   `MD_EDIT_UNSUPPORTED`. 하나라도 거절이면 묶음 전체를 거절한다.
//! - 저장: 지금 문단 글과 일지의 원본 번호(`journal().origin`)로 "블록마다의 문단 무리"를 만든다(원본 문단 하나와 그 뒤의
//!   새 문단들). 빈 문단은 마크다운에 없으므로 건너뛰고, 무리의 첫 글이 그 조각의 글, 나머지는 그 조각 뒤 새 조각이 된다.
//!   무리가 모두 비었거나 원본 문단이 사라졌으면(합치기) 그 조각을 지운다. → `markdown::write` → `markdown::verify` →
//!   단계 쓰기(다시 읽기 → 지문 확인 → 받은 원본 보관 → 바꿔 넣기 → 색인). 지난 모습은 남기지 않는다(G5).
//!   쓰기 기준은 늘 연 원문 지도다: 엔진의 일지가 연 때의 문단 번호를 기준으로 하고 저장해도 다시 세지 않기 때문이다
//!   (한컴 문서가 늘 받은 원본에 병합하는 것과 같다). 고친 조각은 화면 글로 늘 같은 바이트가 나오므로, 지난 저장 뒤
//!   그대로인 조각은 다시 써도 바이트가 같다. 저장한 바이트의 새 지도는 `disk`에 두어 "바꿀 것이 없음"을 가린다.

use std::cell::OnceCell;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};

use crate::archive::archive_id;
use crate::engine::journal::Origin;
use crate::engine::{BuildBlock, DocEngine, EngineError, SaveSnapshot};
use crate::fsio::{self, CommitError, DiskStamp, StageError};
use crate::markdown::{self, Block, FragKind, MdEdits, SourceMap, Span};
use crate::protocol::{DocFormat, EditCmd, ErrorCode, SaveReason, TextPos};

use super::save::{archive_guard, ArchiveInfo, Dest, SaveCtx, SaveDoc, SaveOutcome};

/// 문서의 원문 형식.
#[derive(Debug, Clone)]
pub(crate) enum SourceKind {
    /// hwp·hwpx·hwp3·hml: rhwp가 읽고 `preserve`가 병합한다(지금 길 그대로).
    Hancom,
    Markdown(Arc<MdDoc>),
    // Odt(..)는 F3가 더한다.
}

/// 아직 형식을 정하지 않은 문서(열기 전)가 보는 값.
pub(crate) static HANCOM: SourceKind = SourceKind::Hancom;

impl SourceKind {
    /// 화면에 보일 형식. 한컴 문서는 엔진이 바이트로 판별한 것을 쓴다(`None`).
    pub(crate) fn format(&self) -> Option<DocFormat> {
        match self {
            SourceKind::Hancom => None,
            SourceKind::Markdown(_) => Some(DocFormat::Markdown),
        }
    }

    /// 열린 형식을 한 번 적어 두는 칸(작업 스레드의 `SaveSide`).
    pub(crate) fn cell() -> OnceCell<SourceKind> {
        OnceCell::new()
    }
}

/// 열린 마크다운 문서 하나.
#[derive(Debug)]
pub(crate) struct MdDoc {
    /// 연 원문의 지도(쓰기 기준).
    pub map: Arc<SourceMap>,
    /// 블록마다 `map.spans` 안의 조각 자리.
    frags: Vec<usize>,
    /// 블록마다 지은 직후의 문단 글.
    base: Vec<String>,
    /// 블록마다 잠김.
    locked: Vec<bool>,
    /// 마지막으로 읽거나 쓴 바이트의 지도(바꿀 것이 없는지 가린다). 끝 잠금(다른 잠금을 쥔 채 잡지 않는다).
    disk: Mutex<Arc<SourceMap>>,
}

impl MdDoc {
    fn disk(&self) -> Arc<SourceMap> {
        self.disk.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_disk(&self, map: SourceMap) {
        *self.disk.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(map);
    }
}

/// 이름(파일 이름·경로)의 확장자가 마크다운인가.
pub(crate) fn wants_markdown(name: &OsStr) -> bool {
    Path::new(name)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// 지도의 블록 하나를 짓는 블록으로. 목록 안 문단은 목록 들여쓰기로, 표 행·HTML·머리말·원문 조각은 잠긴 글로 보인다.
fn build_block(b: &Block) -> BuildBlock {
    let text = b.text.clone();
    let depth = b.depth.saturating_sub(1);
    match &b.kind {
        FragKind::Heading { level, .. } => BuildBlock::Heading { level: *level, text },
        FragKind::Para if b.depth == 0 => BuildBlock::Para { text },
        FragKind::Para => BuildBlock::ListItem { depth, ordered: false, text },
        FragKind::ListItemPara { marker } => {
            BuildBlock::ListItem { depth, ordered: marker.starts_with(|c: char| c.is_ascii_digit()), text }
        }
        FragKind::CodeBlock => BuildBlock::Code { text },
        FragKind::Rule => BuildBlock::Locked { text: "―――".to_string() },
        FragKind::TableRow | FragKind::Html | FragKind::FrontMatter | FragKind::Raw => BuildBlock::Locked { text },
    }
}

/// 받은 바이트로 엔진을 연다. 마크다운이 아니면 지금 길(`DocEngine::open_owned`) 그대로.
/// 마크다운: UTF-8이 아니면 `NOT_UTF8`, 너무 크면 `TOO_LARGE`, 짓기 실패는 `EDIT_FAILED`.
pub(crate) fn open(markdown: bool, bytes: Vec<u8>) -> Result<(DocEngine, SourceKind), EngineError> {
    if !markdown {
        // 원본 바이트는 엔진이 들고 있는다(저장의 보존 병합·보관함).
        let owned: Arc<[u8]> = Arc::from(bytes);
        return DocEngine::open_owned(owned).map(|e| (e, SourceKind::Hancom));
    }
    let map = SourceMap::parse(&bytes).map_err(|code| EngineError::new(code, "마크다운 원문 지도"))?;
    drop(bytes);
    let blocks = map.blocks();
    let build: Vec<BuildBlock> = blocks.iter().map(build_block).collect();
    let (engine, links) = DocEngine::from_blocks(&build).map_err(|code| EngineError::new(code, "마크다운 문서 짓기"))?;
    if links.len() != blocks.len() || links.iter().enumerate().any(|(i, l)| l.block != i || l.para as usize != i) {
        return Err(EngineError::new(ErrorCode::EditFailed, "블록과 문단 대응이 어긋남"));
    }
    let texts: Vec<String> = engine.para_texts().into_iter().filter(|r| r.0 == 0).map(|r| r.2).collect();
    let mut base = Vec::with_capacity(blocks.len());
    let mut locked = Vec::with_capacity(blocks.len());
    for (i, b) in blocks.iter().enumerate() {
        let text = texts.get(i).cloned().unwrap_or_default();
        let editable = match map.spans.get(b.frag) {
            Some(Span::Frag(f)) => {
                f.editable
                    && matches!(f.kind, FragKind::Heading { .. } | FragKind::Para | FragKind::ListItemPara { .. })
            }
            _ => false,
        };
        // 화면 글이 원문 글과 글자 그대로 같을 때만 고칠 수 있다(지은 글이 다르면 저장이 맞출 수 없다).
        locked.push(!(editable && text == b.text));
        base.push(text);
    }
    let frags = blocks.iter().map(|b| b.frag).collect();
    let map = Arc::new(map);
    let doc = MdDoc { map: map.clone(), frags, base, locked, disk: Mutex::new(map) };
    Ok((engine, SourceKind::Markdown(Arc::new(doc))))
}

// ───────────────────────── 편집 거절 ─────────────────────────

/// 문단 하나가 고칠 수 있는가(고칠 수 있는 조각이거나 새 문단).
fn para_states(md: &MdDoc, engine: &DocEngine) -> Vec<bool> {
    let free = |b: u32| -> bool {
        let b = b as usize;
        if md.frags.is_empty() {
            // 빈 문서: 지은 빈 문단 하나에 쓰면 맨 앞에 새 조각이 된다.
            return b == 0;
        }
        md.locked.get(b).is_some_and(|l| !l)
    };
    match engine.journal().section(0) {
        None => (0..md.frags.len().max(1) as u32).map(free).collect(),
        Some(map) => map.iter().map(|o| o.is_none_or(free)).collect(),
    }
}

fn unsupported() -> EngineError {
    EngineError::new(ErrorCode::MdEditUnsupported, "마크다운으로 적을 수 없는 고침")
}

/// 범위 `a..=b`의 문단이 모두 고칠 수 있는지. 자리가 맞지 않으면(구역·범위 밖·거꾸로) `None` — 엔진이 거절하게 둔다.
fn need(states: &[bool], a: &TextPos, b: &TextPos) -> Option<Result<(), EngineError>> {
    if a.section != 0 || b.section != 0 || b.para < a.para || b.para as usize >= states.len() {
        return None;
    }
    if !a.cell.is_empty() || !b.cell.is_empty() {
        return Some(Err(EngineError::part_locked(a.section, a.para)));
    }
    match (a.para..=b.para).find(|p| !states[*p as usize]) {
        Some(p) => Some(Err(EngineError::part_locked(0, p))),
        None => Some(Ok(())),
    }
}

/// 편집 묶음을 엔진에 넣기 전에 본다(마크다운만). 모양·그림·표 명령은 `MD_EDIT_UNSUPPORTED`, 잠긴 조각을 건드리면
/// `PART_LOCKED`. 뒤 명령의 자리는 앞 명령 뒤의 문서 위이므로 나누기·합치기·여러 문단 지우기를 따라 문단 목록을 옮긴다.
pub(crate) fn check_edit(kind: &SourceKind, engine: &DocEngine, cmds: &[EditCmd]) -> Result<(), EngineError> {
    let SourceKind::Markdown(md) = kind else { return Ok(()) };
    let text_cmd = |c: &EditCmd| {
        matches!(
            c,
            EditCmd::InsertText { .. }
                | EditCmd::DeleteRange { .. }
                | EditCmd::SplitParagraph { .. }
                | EditCmd::JoinWithPrevious { .. }
                | EditCmd::ReplaceRange { .. }
        )
    };
    if !cmds.iter().all(text_cmd) {
        return Err(unsupported());
    }
    let mut states = para_states(md, engine);
    for cmd in cmds {
        let checked = match cmd {
            EditCmd::InsertText { at, .. } => need(&states, at, at),
            EditCmd::DeleteRange { from: a, to: b } | EditCmd::ReplaceRange { start: a, end: b, .. } => {
                let r = need(&states, a, b);
                if matches!(r, Some(Ok(()))) {
                    states.drain(a.para as usize + 1..=b.para as usize);
                }
                r
            }
            EditCmd::SplitParagraph { at } => {
                let r = need(&states, at, at);
                if matches!(r, Some(Ok(()))) {
                    states.insert(at.para as usize + 1, true);
                }
                r
            }
            EditCmd::JoinWithPrevious { at } if at.para == 0 => need(&states, at, at),
            EditCmd::JoinWithPrevious { at } => {
                let prev = TextPos { para: at.para - 1, ..at.clone() };
                let r = need(&states, &prev, at);
                if matches!(r, Some(Ok(()))) {
                    states.remove(at.para as usize);
                }
                r
            }
            _ => return Err(unsupported()),
        };
        match checked {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(e),
            // 자리가 틀렸다: 엔진이 묶음 전체를 거절한다(그 뒤 명령은 볼 필요가 없다).
            None => return Ok(()),
        }
    }
    Ok(())
}

/// 조합 글(입력기)을 넣기 전에 본다(마크다운만). 잠긴 조각이면 `PART_LOCKED`. 빈 글(취소)은 늘 받는다.
pub(crate) fn check_compose(kind: &SourceKind, engine: &DocEngine, at: &TextPos, text: &str) -> Result<(), EngineError> {
    let SourceKind::Markdown(md) = kind else { return Ok(()) };
    if text.is_empty() {
        return Ok(());
    }
    need(&para_states(md, engine), at, at).unwrap_or(Ok(()))
}

// ───────────────────────── 저장 ─────────────────────────

/// 저장 스레드로 넘기는 한 벌.
pub(crate) enum SaveBody {
    Hancom(SaveSnapshot),
    Markdown(MdSnap),
}

/// 마크다운 문서의 저장 한 벌: 지금 최상위 문단마다 (원본 번호, 글).
pub(crate) struct MdSnap {
    pub doc: Arc<MdDoc>,
    pub revision: u64,
    pub paras: Vec<(Origin, String)>,
}

/// 저장할 한 벌을 뜬다(문서 작업 스레드). 한컴 문서는 지금 길(`export_for_save`) 그대로.
pub(crate) fn export(kind: &SourceKind, engine: &mut DocEngine) -> Result<SaveBody, EngineError> {
    match kind {
        SourceKind::Hancom => engine.export_for_save().map(SaveBody::Hancom),
        SourceKind::Markdown(md) => {
            if engine.is_composing() {
                return Err(EngineError::edit_failed("composing"));
            }
            let journal = engine.journal();
            let paras = engine
                .para_texts()
                .into_iter()
                .map(|(s, p, t)| (if s == 0 { journal.origin(0, p, &[]) } else { Origin::Unknown }, t))
                .collect();
            Ok(SaveBody::Markdown(MdSnap { doc: md.clone(), revision: engine.revision(), paras }))
        }
    }
}

/// 지금 문단들을 원문 고침으로 옮긴다. 옮길 수 없으면(잠긴 조각이 바뀜·사라짐, 지도 밖 문단, 차례가 뒤집힘) 그 이유.
pub(crate) fn plan(md: &MdDoc, paras: &[(Origin, String)]) -> Result<MdEdits, &'static str> {
    let n = md.frags.len();
    // (원본 블록, 그 무리의 글들). 원본 블록이 `None`이면 문서 맨 앞에 놓인다.
    let mut runs: Vec<(Option<usize>, Vec<&str>)> = Vec::new();
    let mut seen = vec![false; n];
    for (origin, text) in paras {
        match origin {
            Origin::Orig { para, cell } if cell.is_empty() => {
                let b = *para as usize;
                if n == 0 {
                    if b != 0 || !runs.is_empty() {
                        return Err("빈 문서의 지도 밖 문단");
                    }
                    runs.push((None, vec![text]));
                    continue;
                }
                if b >= n || seen[b] || runs.iter().rev().find_map(|r| r.0).is_some_and(|last| last >= b) {
                    return Err("원본 문단 차례가 어긋남");
                }
                seen[b] = true;
                runs.push((Some(b), vec![text]));
            }
            Origin::New => match runs.last_mut() {
                Some(run) => run.1.push(text),
                None => runs.push((None, vec![text])),
            },
            _ => return Err("지도 밖 문단"),
        }
    }
    let mut edits = MdEdits::default();
    for b in (0..n).filter(|b| !seen[*b]) {
        if md.locked[b] {
            return Err("잠긴 조각이 사라짐");
        }
        edits.removed.push(md.frags[b]);
    }
    for (anchor, texts) in runs {
        let Some(b) = anchor else {
            edits.added.extend(texts.into_iter().filter(|t| !t.is_empty()).map(|t| (None, t.to_string())));
            continue;
        };
        let frag = md.frags[b];
        let rest = if md.locked[b] {
            if texts.first().copied() != Some(md.base[b].as_str()) {
                return Err("잠긴 조각의 글이 바뀜");
            }
            &texts[1..]
        } else {
            let first = texts.iter().position(|t| !t.is_empty());
            match first {
                None => {
                    edits.removed.push(frag);
                    continue;
                }
                Some(k) => {
                    if texts[k] != md.base[b] {
                        edits.edited.push((frag, texts[k].to_string()));
                    }
                    &texts[k + 1..]
                }
            }
        };
        edits.added.extend(rest.iter().filter(|t| !t.is_empty()).map(|t| (Some(frag), t.to_string())));
    }
    edits.removed.sort_unstable();
    Ok(edits)
}

/// 마크다운 저장 한 번(저장 스레드): 고침 옮기기 → 쓰기 → 검증 → (바꿀 것이 없으면 여기서 끝) → 단계 쓰기 → 다시 읽기 →
/// 디스크 지문 확인 → (처음이면) 받은 원본 보관 → 바꿔 넣기 → 색인. 어디서 멈춰도 대상 파일은 그대로다.
/// 지난 모습은 남기지 않는다(`history: None`).
pub(crate) fn save_markdown(ctx: &SaveCtx, doc: &SaveDoc, snap: &MdSnap, dest: &Dest) -> SaveOutcome {
    use SaveOutcome::{NeedsLocation, Problem};
    let md = &snap.doc;
    let (location, expect, archive, kept, untitled) = {
        let g = doc.lock();
        (
            g.location.clone(),
            g.expect.clone(),
            g.archive.clone(),
            g.original_kept,
            g.untitled.as_ref().map(|u| u.path.clone()),
        )
    };
    #[cfg(any(test, feature = "testkit"))]
    let force_fail = doc.lock().force_verify_failure;
    #[cfg(not(any(test, feature = "testkit")))]
    let force_fail = false;
    let (target, expect): (PathBuf, Option<DiskStamp>) = match dest {
        Dest::InPlace => match (location, untitled) {
            (Some(loc), _) => match expect {
                Some(e) => (loc.canonical, Some(e)),
                None => return NeedsLocation(SaveReason::ChangedOnDisk),
            },
            (None, Some(path)) => (path, expect),
            (None, None) => return NeedsLocation(SaveReason::NoLocation),
        },
        Dest::SaveAs { target, expect } => (target.clone(), expect.clone()),
    };

    let edits = match plan(md, &snap.paras) {
        Ok(e) => e,
        Err(why) => {
            eprintln!("빛글: 마크다운 고침을 원문으로 옮기지 못함: {why}");
            return Problem(SaveReason::MergeFailed);
        }
    };
    let bytes = match markdown::write(&md.map, &edits) {
        Ok(b) => b,
        Err(code) => {
            eprintln!("빛글: 마크다운 쓰기 실패: {code:?}");
            return Problem(SaveReason::MergeFailed);
        }
    };
    let new_map = match markdown::verify(&md.map, &bytes, &edits) {
        Ok(m) => m,
        Err(f) => {
            eprintln!("빛글: 마크다운 저장본 검증 실패: {f:?}");
            return Problem(SaveReason::VerifyFailed);
        }
    };
    if force_fail {
        return Problem(SaveReason::VerifyFailed);
    }
    // 디스크에 이미 같은 바이트가 있으면 쓰지 않는다(그 자리 저장만).
    if let (Dest::InPlace, Some(e)) = (dest, &expect) {
        if md.disk().bytes() == bytes.as_slice() {
            return SaveOutcome::Saved { stamp: e.clone(), revision: snap.revision, history: None };
        }
    }
    let staged = match fsio::stage(&target, &bytes) {
        Ok(s) => s,
        Err(StageError::ReadOnly) => return NeedsLocation(SaveReason::ReadOnly),
        Err(StageError::Write(_)) => return Problem(SaveReason::WriteFailed),
    };
    match staged.read_back() {
        Ok(back) if back == bytes => {}
        Ok(_) => {
            eprintln!("빛글: 마크다운 저장본을 다시 읽은 바이트가 쓴 것과 다름");
            return Problem(SaveReason::VerifyFailed);
        }
        Err(_) => return Problem(SaveReason::WriteFailed),
    }
    match &expect {
        Some(e) => match fsio::stamp(&target) {
            Ok(now) if &now == e => {}
            Ok(_) => return NeedsLocation(SaveReason::ChangedOnDisk),
            Err(ErrorCode::NotFound) => return NeedsLocation(SaveReason::Missing),
            Err(_) => return Problem(SaveReason::WriteFailed),
        },
        None if std::fs::symlink_metadata(&target).is_ok() => return NeedsLocation(SaveReason::ChangedOnDisk),
        None => {}
    }
    // 받은 원본(연 md 바이트)을 처음 한 번 보관한다.
    let orig = md.map.bytes();
    let info = archive.unwrap_or_else(|| {
        let sha: [u8; 32] = Sha256::digest(orig).into();
        ArchiveInfo { id: archive_id(&sha), orig_sha: sha }
    });
    if !kept {
        let _g = archive_guard();
        if let Err(code) = ctx.archive.keep_original(&info.id, orig) {
            eprintln!("빛글: 받은 원본 보관 실패: {code:?}");
            return Problem(SaveReason::ArchiveFailed);
        }
    }
    let stamp = match staged.commit(expect.as_ref()) {
        Ok(s) => s,
        Err(CommitError::ChangedOnDisk) => return NeedsLocation(SaveReason::ChangedOnDisk),
        Err(CommitError::Missing) => return NeedsLocation(SaveReason::Missing),
        Err(CommitError::Io(_)) => return Problem(SaveReason::WriteFailed),
    };
    {
        let _g = archive_guard();
        if let Err(code) = ctx.archive.note_saved(&info.id, &info.orig_sha, &stamp.sha256, ctx.now()) {
            eprintln!("빛글: 보관함 색인 적기 실패: {code:?}");
        }
    }
    md.set_disk(new_map);
    doc.update(|g| g.archive = Some(info));
    SaveOutcome::Saved { stamp, revision: snap.revision, history: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_extensions() {
        for (name, want) in [("a.md", true), ("a.MD", true), ("가.markdown", true), ("a.hwpx", false), ("md", false)] {
            assert_eq!(wants_markdown(OsStr::new(name)), want, "{name}");
        }
    }
}
