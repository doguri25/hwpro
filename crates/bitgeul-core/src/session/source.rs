//! 문서의 원문 형식 갈래(첫 바퀴 C3, ODT는 F3). 한컴 문서(hwp·hwpx 등)는 지금 길을 그대로 부르고, 마크다운·ODT는
//! 원문 지도 위에서 고친 조각만 바꿔 끼운다(ODT의 길은 아래 "ODT" 절 머리 주석). 세션(`mod.rs`·`worker.rs`·`save.rs`)은 형식 갈래를 이 파일로 넘기는 줄만 가진다.
//!
//! 마크다운 문서의 길:
//! - 열기: 확장자(`.md`·`.markdown`, 대소문자 무시)로 고른다(rhwp의 형식 판별보다 앞). 원문 지도(`SourceMap`) →
//!   블록 → `DocEngine::from_blocks`(문서 작업 스레드에서). 블록 하나 = 최상위 문단 하나. 지은 직후의 문단 글을 블록마다
//!   적어 두고(`base`), 지도가 고칠 수 있다고 한 조각 가운데 그 글이 화면 글과 글자 그대로 같은 것만 고칠 수 있다.
//!   지문·받은 원본 보관·바깥 변경 감지는 원문 md 바이트로 한다(엔진의 `original()`은 지은 hwpx 바이트라 쓰지 않는다).
//! - 편집: 엔진을 바꾸기 **전에** 묶음 전체를 본다(`check_edit`). 글 넣기·지우기·바꾸기·문단 나누기·합치기·종류 바꾸기는
//!   건드리는 문단이 모두 고칠 수 있는 조각이거나 새 문단이면 받고, 잠긴 조각이면 `PART_LOCKED`. 모양·그림·표 명령은
//!   `MD_EDIT_UNSUPPORTED`. 하나라도 거절이면 묶음 전체를 거절한다. 나누기·합치기는 제목·목록에 맞게 종류 명령을 끼워
//!   돌려준다(W2, `md_blocks.rs`).
//! - 저장: 지금 문단 글·종류와 일지의 원본 번호(`journal().origin`)로 "블록마다의 문단 무리"를 만든다(원본 문단 하나와 그
//!   뒤의 새 문단들). 빈 문단은 마크다운에 없으므로 건너뛰고, 무리에서 원래와 글·종류가 같은 문단(없으면 종류가 같은 첫
//!   문단, 없으면 첫 문단)이 그 조각이 되고 나머지는 그 앞뒤의 새 조각이 된다. 무리가 모두 비었거나 원본 문단이
//!   사라졌으면(합치기) 그 조각을 지운다. → `markdown::write_checked`(쓰기 + 검증) →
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
use crate::engine::{BuildBlock, DocEngine, EngineError, ListPlace, ParaKind, SaveSnapshot};
use crate::fsio::{self, CommitError, DiskStamp, StageError};
use crate::markdown::{self, Block, FragKind, MdEdits, NewFrag, SourceMap, Span, VerifyFail};
use crate::odt::{self, FragKind as OdtFragKind, OdtMap, SaveError as OdtSaveError};
use crate::protocol::{BlockKind, DocFormat, EditCmd, ErrorCode, SaveReason, TextPos};

use super::md_blocks;
use super::save::{archive_guard, relink_new_doc, ArchiveInfo, Dest, SaveCtx, SaveDoc, SaveOutcome};

/// 문서의 원문 형식.
#[derive(Debug, Clone)]
pub(crate) enum SourceKind {
    /// hwp·hwpx·hwp3·hml: rhwp가 읽고 `preserve`가 병합한다(지금 길 그대로).
    Hancom,
    Markdown(Arc<MdDoc>),
    Odt(Arc<OdtDoc>),
}

/// 아직 형식을 정하지 않은 문서(열기 전)가 보는 값.
pub(crate) static HANCOM: SourceKind = SourceKind::Hancom;

impl SourceKind {
    /// 화면에 보일 형식. 한컴 문서는 엔진이 바이트로 판별한 것을 쓴다(`None`).
    pub(crate) fn format(&self) -> Option<DocFormat> {
        match self {
            SourceKind::Hancom => None,
            SourceKind::Markdown(_) => Some(DocFormat::Markdown),
            SourceKind::Odt(_) => Some(DocFormat::Odt),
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
    pub(super) frags: Vec<usize>,
    /// 블록마다 문단 종류.
    pub(super) kinds: Vec<ParaKind>,
    /// 블록마다 지은 직후의 문단 글.
    base: Vec<String>,
    /// 블록마다 잠김.
    pub(super) locked: Vec<bool>,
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
        FragKind::Para => BuildBlock::ListPara { depth, text },
        FragKind::ListItemPara { marker } => {
            BuildBlock::ListItem { depth, ordered: marker.starts_with(|c: char| c.is_ascii_digit()), text }
        }
        FragKind::CodeBlock => BuildBlock::Code { text },
        FragKind::Rule => BuildBlock::Locked { text: "―――".to_string() },
        FragKind::TableRow | FragKind::Html | FragKind::FrontMatter | FragKind::Raw => BuildBlock::Locked { text },
    }
}

/// 블록의 목록 자리: 겹 깊이와, 번호 항목이면 원문 기호의 번호와 뒤 글자(화면 번호가 원문 첫 번호에서 이어진다).
fn list_place(b: &Block) -> ListPlace {
    let number = match &b.kind {
        FragKind::ListItemPara { marker } => {
            let digits = marker.trim_end_matches(['.', ')']);
            digits.parse().ok().zip(marker[digits.len()..].chars().next())
        }
        _ => None,
    };
    ListPlace { depth: b.depth, number }
}

/// 열 때 고르는 형식 갈래(확장자로).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenAs {
    Hancom,
    Markdown,
    Odt,
}

/// 이름(파일 이름·경로)의 확장자로 형식 갈래를 고른다(rhwp의 형식 판별보다 앞).
pub(crate) fn open_as(name: &OsStr) -> OpenAs {
    if wants_markdown(name) {
        OpenAs::Markdown
    } else if wants_odt(name) {
        OpenAs::Odt
    } else {
        OpenAs::Hancom
    }
}

/// 지난 모습을 남기지 않는 형식(마크다운·ODT, G5): 되돌리기·지난 모습 복원·기록 목록이 없다.
pub(crate) fn no_history(format: DocFormat) -> bool {
    matches!(format, DocFormat::Markdown | DocFormat::Odt)
}

/// 받은 바이트로 엔진을 연다. 한컴 문서는 지금 길(`DocEngine::open_owned`) 그대로.
/// 마크다운: UTF-8이 아니면 `NOT_UTF8`, 너무 크면 `TOO_LARGE`, 짓기 실패는 `EDIT_FAILED`.
/// ODT: `OdtMap::parse`의 거절(`ODT_ENCRYPTED`·`CORRUPT`·`TOO_LARGE`·`UNSUPPORTED_FORMAT`) 그대로.
pub(crate) fn open(kind: OpenAs, bytes: Vec<u8>) -> Result<(DocEngine, SourceKind), EngineError> {
    match kind {
        OpenAs::Hancom => {
            // 원본 바이트는 엔진이 들고 있는다(저장의 보존 병합·보관함).
            let owned: Arc<[u8]> = Arc::from(bytes);
            return DocEngine::open_owned(owned).map(|e| (e, SourceKind::Hancom));
        }
        OpenAs::Odt => return open_odt(bytes),
        OpenAs::Markdown => {}
    }
    let map = SourceMap::parse(&bytes).map_err(|code| EngineError::new(code, "마크다운 원문 지도"))?;
    drop(bytes);
    let blocks = map.blocks();
    let build: Vec<BuildBlock> = blocks.iter().map(build_block).collect();
    let (mut engine, links) = DocEngine::from_blocks(&build).map_err(|code| EngineError::new(code, "마크다운 문서 짓기"))?;
    if links.len() != blocks.len() || links.iter().enumerate().any(|(i, l)| l.block != i || l.para as usize != i) {
        return Err(EngineError::new(ErrorCode::EditFailed, "블록과 문단 대응이 어긋남"));
    }
    engine.set_list_places(blocks.iter().map(list_place).collect());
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
    let kinds = build.iter().map(BuildBlock::kind).collect();
    let doc = MdDoc { map: map.clone(), frags, kinds, base, locked, disk: Mutex::new(map) };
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

pub(super) fn unsupported() -> EngineError {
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

/// 편집 묶음을 엔진에 넣기 전에 본다(마크다운·ODT. ODT는 `check_odt_edit`). 모양·그림·표 명령은 `MD_EDIT_UNSUPPORTED`, 잠긴 조각을 건드리면
/// `PART_LOCKED`. 종류 바꾸기(`SetBlockKind`)는 마크다운만 받는다. 엔진에 넣을 묶음을 돌려준다(마크다운의 나누기·합치기는
/// 종류 명령이 끼워진다, `md_blocks::expand`).
pub(crate) fn check_edit(kind: &SourceKind, engine: &DocEngine, cmds: Vec<EditCmd>) -> Result<Vec<EditCmd>, EngineError> {
    let md = match kind {
        SourceKind::Hancom if cmds.iter().any(|c| matches!(c, EditCmd::SetBlockKind { .. })) => {
            return Err(EngineError::new(ErrorCode::BadArgs, "문단 종류는 마크다운에서만 바꾼다"));
        }
        SourceKind::Hancom => return Ok(cmds),
        SourceKind::Odt(odt) => return check_odt_edit(odt, engine, &cmds).map(|()| cmds),
        SourceKind::Markdown(md) => md,
    };
    let text_cmd = |c: &EditCmd| {
        matches!(
            c,
            EditCmd::InsertText { .. }
                | EditCmd::DeleteRange { .. }
                | EditCmd::SplitParagraph { .. }
                | EditCmd::JoinWithPrevious { .. }
                | EditCmd::ReplaceRange { .. }
                | EditCmd::SetBlockKind { .. }
        )
    };
    if !cmds.iter().all(text_cmd) {
        return Err(unsupported());
    }
    if cmds.iter().any(md_blocks::is_structural) {
        return md_blocks::expand(md, engine, &cmds);
    }
    // 글자 치기: 문단이 늘거나 줄지 않으므로 건드리는 문단만 본다.
    let states = para_states(md, engine);
    for cmd in &cmds {
        let checked = match cmd {
            EditCmd::InsertText { at, .. } => need(&states, at, at),
            EditCmd::DeleteRange { from: a, to: b } | EditCmd::ReplaceRange { start: a, end: b, .. } => need(&states, a, b),
            _ => return Err(unsupported()),
        };
        match checked {
            Some(r) => r?,
            // 자리가 틀렸다: 엔진이 묶음 전체를 거절한다(그 뒤 명령은 볼 필요가 없다).
            None => break,
        }
    }
    Ok(cmds)
}

/// 범위의 문단 종류(`FormatState.block`). 마크다운이 아니거나 바꿀 수 없으면 None.
pub(crate) fn block_state(kind: &SourceKind, engine: &DocEngine, start: &TextPos, end: &TextPos) -> Option<BlockKind> {
    match kind {
        SourceKind::Markdown(md) => md_blocks::block_state(md, engine, start, end),
        SourceKind::Hancom | SourceKind::Odt(_) => None,
    }
}

/// 조합 글(입력기)을 넣기 전에 본다(마크다운·ODT). 잠긴 조각이면 `PART_LOCKED`. 빈 글(취소)은 늘 받는다.
pub(crate) fn check_compose(kind: &SourceKind, engine: &DocEngine, at: &TextPos, text: &str) -> Result<(), EngineError> {
    let md = match kind {
        SourceKind::Hancom => return Ok(()),
        SourceKind::Odt(odt) => return check_odt_compose(odt, engine, at, text),
        SourceKind::Markdown(md) => md,
    };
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
    Odt(OdtSnap),
}

/// 마크다운 문서의 지금 최상위 문단 하나: 원본 번호, 글, 종류.
pub(crate) type MdPara = (Origin, String, ParaKind);

/// 마크다운 문서의 저장 한 벌.
pub(crate) struct MdSnap {
    pub doc: Arc<MdDoc>,
    pub revision: u64,
    pub paras: Vec<MdPara>,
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
                .map(|(s, p, t)| {
                    let origin = if s == 0 { journal.origin(0, p, &[]) } else { Origin::Unknown };
                    (origin, t, engine.para_kind(p).unwrap_or(ParaKind::Body))
                })
                .collect();
            Ok(SaveBody::Markdown(MdSnap { doc: md.clone(), revision: engine.revision(), paras }))
        }
        SourceKind::Odt(odt) => {
            if engine.is_composing() {
                return Err(EngineError::edit_failed("composing"));
            }
            let journal = engine.journal();
            let paras = engine
                .para_texts()
                .into_iter()
                .map(|(s, p, t)| (if s == 0 { journal.origin(0, p, &[]) } else { Origin::Unknown }, t))
                .collect();
            Ok(SaveBody::Odt(OdtSnap { doc: odt.clone(), revision: engine.revision(), paras }))
        }
    }
}

/// 지금 문단들을 원문 고침으로 옮긴다. 옮길 수 없으면(잠긴 조각이 바뀜·사라짐, 지도 밖 문단, 차례가 뒤집힘) 그 이유.
pub(crate) fn plan(md: &MdDoc, paras: &[MdPara]) -> Result<MdEdits, &'static str> {
    let n = md.frags.len();
    // (원본 블록, 그 무리의 글과 종류). 원본 블록이 `None`이면 문서 맨 앞에 놓인다.
    type Run<'a> = (Option<usize>, Vec<(&'a str, ParaKind)>);
    let mut runs: Vec<Run> = Vec::new();
    let mut seen = vec![false; n];
    let mut last = None;
    for (origin, text, kind) in paras {
        let para = (text.as_str(), *kind);
        match origin {
            Origin::Orig { para: b, cell } if cell.is_empty() => {
                let b = *b as usize;
                if n == 0 {
                    if b != 0 || !runs.is_empty() {
                        return Err("빈 문서의 지도 밖 문단");
                    }
                    runs.push((None, vec![para]));
                    continue;
                }
                if b >= n || seen[b] || last.is_some_and(|l| l >= b) {
                    return Err("원본 문단 차례가 어긋남");
                }
                seen[b] = true;
                last = Some(b);
                runs.push((Some(b), vec![para]));
            }
            Origin::New => match runs.last_mut() {
                Some(run) => run.1.push(para),
                None => runs.push((None, vec![para])),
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
    let mut add = |after: Option<usize>, paras: &[(&str, ParaKind)]| {
        let after = after.map(|b| md.frags[b]);
        edits.added.extend(paras.iter().filter(|p| !p.0.is_empty()).map(|(t, kind)| NewFrag {
            after,
            kind: *kind,
            text: t.to_string(),
        }));
    };
    for (anchor, paras) in runs {
        let Some(b) = anchor else {
            add(None, &paras);
            continue;
        };
        let (frag, base, kind) = (md.frags[b], md.base[b].as_str(), md.kinds[b]);
        if md.locked[b] {
            if paras[0].0 != base {
                return Err("잠긴 조각의 글이 바뀜");
            }
            add(Some(b), &paras[1..]);
            continue;
        }
        // 원래 조각으로 볼 문단: 글과 종류가 그대로인 것, 없으면 종류가 같은 첫 글, 없으면 첫 글. 딸린 문단은 앞에 새 글을
        // 두면 매달릴 항목이 없을 수 있어(`- - 가`) 늘 첫 글이 그 자리를 잇는다.
        let find = |f: &dyn Fn(&(&str, ParaKind)) -> bool| paras.iter().position(|p| !p.0.is_empty() && f(p));
        let same = |p: &(&str, ParaKind)| p.1 == kind;
        let alone = !matches!(kind, ParaKind::Follow { .. } | ParaKind::Item { depth: 1.., .. });
        let Some(k) = find(&|p| alone && same(p) && p.0 == base).or_else(|| find(&same)).or_else(|| find(&|_| true)) else {
            edits.removed.push(frag);
            continue;
        };
        add(b.checked_sub(1), &paras[..k]);
        add(Some(b), &paras[k + 1..]);
        let (text, now) = paras[k];
        if now != kind {
            edits.rekind.push((frag, now, text.to_string()));
        } else if text != base {
            edits.edited.push((frag, text.to_string()));
        }
    }
    edits.removed.sort_unstable();
    Ok(edits)
}

/// 종류를 정했는데 비어 있는 문단을 `with`로 채운다. 명령을 받을 때(`md_blocks::can_save`)와 저장(`write_paras`)이 같은 자리를
/// 채워야 받은 구조는 늘 저장된다.
pub(crate) fn fill_blanks(md: &MdDoc, paras: &[MdPara], with: &str) -> Vec<MdPara> {
    let locked = |o: &Origin| matches!(o, Origin::Orig { para, .. } if md.locked.get(*para as usize) == Some(&true));
    paras
        .iter()
        .map(|(o, text, kind)| {
            let fill = text.is_empty() && *kind != ParaKind::Body && !locked(o);
            (o.clone(), if fill { with.to_owned() } else { text.clone() }, *kind)
        })
        .collect()
}

/// 바깥 항목이 지워져 매달릴 곳이 없는 안쪽 항목·딸린 문단 앞에, 빠진 층마다 빈칸 항목을 하나씩 놓는다.
fn bridge(paras: &[MdPara]) -> Vec<MdPara> {
    let mut out = Vec::with_capacity(paras.len() + 2);
    let mut open = 0;
    for p in paras {
        let (need, now) = match p.2 {
            _ if p.1.is_empty() => (0, open),
            ParaKind::Item { depth, .. } => (depth, depth + 1),
            ParaKind::Follow { depth } => (depth + 1, depth + 1),
            _ => (0, 0),
        };
        out.extend((open..need).map(|depth| (Origin::New, " ".to_owned(), ParaKind::Item { depth, ordered: false })));
        out.push(p.clone());
        open = now;
    }
    out
}

/// 지금 문단들을 원문 고침으로 옮겨 쓰고 검증한다. 빈 항목은 파일에 적지 않는데, 그러면 딸린 글이 매달릴 곳을 잃어 어긋날
/// 때가 있다. 그때는 빈 항목에 빈칸 하나(`&#32;`)를 두고, 그래도 안 되면 빠진 층을 이어(`bridge`) 다시 쓴다. 글이 디스크에
/// 못 가는 것보다 보이지 않는 빈 항목이 남는 쪽이 낫다.
fn write_paras(md: &MdDoc, paras: &[MdPara]) -> Result<(Vec<u8>, SourceMap), SaveReason> {
    let attempt = |paras: &[MdPara]| {
        let edits = plan(md, paras).map_err(|why| {
            eprintln!("빛글: 마크다운 고침을 원문으로 옮기지 못함: {why}");
            SaveReason::MergeFailed
        })?;
        markdown::write_checked(&md.map, &edits).map_err(|f| match f {
            VerifyFail::Write(code) => {
                eprintln!("빛글: 마크다운 쓰기 실패: {code:?}");
                SaveReason::MergeFailed
            }
            f => {
                eprintln!("빛글: 마크다운 저장본 검증 실패: {f:?}");
                SaveReason::VerifyFailed
            }
        })
    };
    let first = match attempt(paras) {
        Ok(done) => return Ok(done),
        Err(e) => e,
    };
    let filled = fill_blanks(md, paras, " ");
    let bridged = bridge(&filled);
    let mut last = paras;
    for next in [&filled, &bridged] {
        if next.as_slice() != last {
            if let Ok(done) = attempt(next) {
                return Ok(done);
            }
        }
        last = next;
    }
    Err(first)
}

/// 마크다운 저장 한 번(저장 스레드): 고침 옮기기 → 쓰기 → 검증 → (바꿀 것이 없으면 여기서 끝) → 단계 쓰기 → 다시 읽기 →
/// 디스크 지문 확인 → (처음이면) 받은 원본 보관 → 바꿔 넣기 → 색인. 어디서 멈춰도 대상 파일은 그대로다.
/// 지난 모습은 남기지 않는다(`history: None`).
pub(crate) fn save_markdown(ctx: &SaveCtx, doc: &SaveDoc, snap: &MdSnap, dest: &Dest) -> SaveOutcome {
    use SaveOutcome::Problem;
    let md = &snap.doc;
    let force_fail = force_verify_failure(doc);
    let (target, expect) = match resolve_target(doc, dest) {
        Ok(t) => t,
        Err(out) => return out,
    };

    let (bytes, new_map) = match write_paras(md, &snap.paras) {
        Ok(done) => done,
        Err(reason) => return Problem(reason),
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
    // 받은 원본은 연 md 바이트다.
    let stamp = match commit_bytes(ctx, doc, &target, expect.as_ref(), &bytes, md.map.bytes(), "마크다운") {
        Ok(s) => s,
        Err(out) => return out,
    };
    md.set_disk(new_map);
    SaveOutcome::Saved { stamp, revision: snap.revision, history: None }
}

/// 시험용 "검증 실패" 표시.
fn force_verify_failure(doc: &SaveDoc) -> bool {
    #[cfg(any(test, feature = "testkit"))]
    let force_fail = doc.lock().force_verify_failure;
    #[cfg(not(any(test, feature = "testkit")))]
    let force_fail = {
        let _ = doc;
        false
    };
    force_fail
}

/// 쓸 곳과 그 자리의 기대 지문. 자리를 정할 수 없으면 자리 필요 결과.
fn resolve_target(doc: &SaveDoc, dest: &Dest) -> Result<(PathBuf, Option<DiskStamp>), SaveOutcome> {
    use SaveOutcome::NeedsLocation;
    let (location, expect, untitled) = {
        let g = doc.lock();
        (g.location.clone(), g.expect.clone(), g.untitled.as_ref().map(|u| u.path.clone()))
    };
    match dest {
        Dest::InPlace => match (location, untitled) {
            (Some(loc), _) => match expect {
                Some(e) => Ok((loc.canonical, Some(e))),
                None => Err(NeedsLocation(SaveReason::ChangedOnDisk)),
            },
            (None, Some(path)) => Ok((path, expect)),
            (None, None) => Err(NeedsLocation(SaveReason::NoLocation)),
        },
        Dest::SaveAs { target, expect } => Ok((target.clone(), expect.clone())),
    }
}

/// 검증을 지난 바이트를 쓴다: 단계 쓰기 → 다시 읽기 → 디스크 지문 확인 → (처음이면) 받은 원본(`orig`) 보관 →
/// 바꿔 넣기 → 색인. 새 문서(M3f)는 받은 원본이 없어 보관·색인 대신 녹음만 옮겨 적는다(`save::save_one`과 같다). 어디서 멈춰도 대상 파일은 그대로다. `what`은 로그에 적을 형식 이름.
fn commit_bytes(
    ctx: &SaveCtx,
    doc: &SaveDoc,
    target: &Path,
    expect: Option<&DiskStamp>,
    bytes: &[u8],
    orig: &[u8],
    what: &str,
) -> Result<DiskStamp, SaveOutcome> {
    use SaveOutcome::{NeedsLocation, Problem};
    let (archive, kept, new_doc) = {
        let g = doc.lock();
        (g.archive.clone(), g.original_kept, g.new_doc)
    };
    let staged = match fsio::stage(target, bytes) {
        Ok(s) => s,
        Err(StageError::ReadOnly) => return Err(NeedsLocation(SaveReason::ReadOnly)),
        Err(StageError::Write(_)) => return Err(Problem(SaveReason::WriteFailed)),
    };
    match staged.read_back() {
        Ok(back) if back == bytes => {}
        Ok(_) => {
            eprintln!("빛글: {what} 저장본을 다시 읽은 바이트가 쓴 것과 다름");
            return Err(Problem(SaveReason::VerifyFailed));
        }
        Err(_) => return Err(Problem(SaveReason::WriteFailed)),
    }
    match expect {
        Some(e) => match fsio::stamp(target) {
            Ok(now) if &now == e => {}
            Ok(_) => return Err(NeedsLocation(SaveReason::ChangedOnDisk)),
            Err(ErrorCode::NotFound) => return Err(NeedsLocation(SaveReason::Missing)),
            Err(_) => return Err(Problem(SaveReason::WriteFailed)),
        },
        None if std::fs::symlink_metadata(target).is_ok() => return Err(NeedsLocation(SaveReason::ChangedOnDisk)),
        None => {}
    }
    // 받은 원본을 처음 한 번 보관한다.
    let info = (!new_doc).then(|| {
        archive.unwrap_or_else(|| {
            let sha: [u8; 32] = Sha256::digest(orig).into();
            ArchiveInfo { id: archive_id(&sha), orig_sha: sha }
        })
    });
    if let (Some(info), false) = (&info, kept) {
        let _g = archive_guard();
        if let Err(code) = ctx.archive.keep_original(&info.id, orig) {
            eprintln!("빛글: 받은 원본 보관 실패: {code:?}");
            return Err(Problem(SaveReason::ArchiveFailed));
        }
    }
    // 기대 지문이 없으면 비어 있어야 하는 이름이다.
    let committed = match expect {
        Some(e) => staged.commit(Some(e)),
        None => staged.commit_new(),
    };
    let stamp = match committed {
        Ok(s) => s,
        Err(CommitError::ChangedOnDisk) => return Err(NeedsLocation(SaveReason::ChangedOnDisk)),
        Err(CommitError::Missing) => return Err(NeedsLocation(SaveReason::Missing)),
        Err(CommitError::Io(_)) => return Err(Problem(SaveReason::WriteFailed)),
    };
    let Some(info) = info else {
        relink_new_doc(ctx, doc, &stamp);
        return Ok(stamp);
    };
    {
        let _g = archive_guard();
        if let Err(code) = ctx.archive.note_saved(&info.id, &info.orig_sha, &stamp.sha256, ctx.now()) {
            eprintln!("빛글: 보관함 색인 적기 실패: {code:?}");
        }
    }
    doc.update(|g| g.archive = Some(info));
    Ok(stamp)
}

// ───────────────────────── ODT(첫 바퀴 F3) ─────────────────────────
//
// ODT 문서의 길(마크다운과 같은 틀, 다른 점만 적는다):
// - 열기: 확장자 `.odt`로 고른다. `OdtMap::parse`(암호 → `ODT_ENCRYPTED`) → `blocks()` → `DocEngine::from_blocks`.
//   블록 하나 = 최상위 문단 하나 = 조각 하나. 조각이 고칠 수 있고(`editable`, 문단·제목) 지은 문단 글이 조각의 화면 글과
//   글자 그대로 같을 때만 그 문단을 고칠 수 있다.
// - 편집: `odt::save`는 조각을 더하거나 빼지 못하므로 **있던 조각의 글 고치기**만 받는다. 글 넣기·지우기·바꾸기가 한
//   문단 안에 있고, 묶음을 다 한 뒤 그 문단의 글로 `odt::can_edit`가 참일 때만 엔진에 넘긴다. 문단 나누기·합치기,
//   여러 문단에 걸친 편집, 모양·그림·표 명령은 `ODT_EDIT_UNSUPPORTED`, 잠긴 조각·칸 안은 `PART_LOCKED`.
//   이렇게 문단 수가 늘 그대로이므로 되돌리기·다시 하기 뒤에도 "문단 i = 블록 i"가 지켜진다(저장 때 일지의 원본 번호로
//   한 번 더 확인한다).
// - 저장: 고친 조각마다 (자리, 지금 글) → `odt::save`(쓰기 + 검증) → 단계 쓰기. 거절·검증 실패면 파일 그대로, 저장 상태는
//   문제(`VerifyFailed`). 쓰기 기준은 늘 받은 원본 바이트와 그 지도다(고친 조각은 화면 글로 늘 같은 바이트가 나온다).
//   지문·받은 원본 보관·바깥 변경 감지는 받은 `.odt` 바이트로 한다. 지난 모습은 남기지 않는다(G5).

/// 열린 ODT 문서 하나.
#[derive(Debug)]
pub(crate) struct OdtDoc {
    /// 받은 `.odt` 바이트(쓰기 기준, 받은 원본 보관).
    orig: Arc<[u8]>,
    /// 받은 바이트의 지도.
    map: Arc<OdtMap>,
    /// 블록마다 `map.spans` 안의 조각 자리.
    frags: Vec<usize>,
    /// 블록마다 지은 직후의 문단 글.
    base: Vec<String>,
    /// 블록마다 잠김.
    locked: Vec<bool>,
    /// 마지막으로 읽거나 쓴 바이트(바꿀 것이 없는지 가린다). 끝 잠금.
    disk: Mutex<Arc<[u8]>>,
}

impl OdtDoc {
    fn disk(&self) -> Arc<[u8]> {
        self.disk.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_disk(&self, bytes: Arc<[u8]>) {
        *self.disk.lock().unwrap_or_else(|e| e.into_inner()) = bytes;
    }
}

/// 이름(파일 이름·경로)의 확장자가 ODT인가.
pub(crate) fn wants_odt(name: &OsStr) -> bool {
    Path::new(name).extension().and_then(OsStr::to_str).is_some_and(|e| e.eq_ignore_ascii_case("odt"))
}

fn open_odt(bytes: Vec<u8>) -> Result<(DocEngine, SourceKind), EngineError> {
    let map = OdtMap::parse(&bytes).map_err(|code| EngineError::new(code, "ODT 원문 지도"))?;
    let blocks = map.blocks();
    let build: Vec<BuildBlock> = blocks.iter().map(|(_, b)| b.clone()).collect();
    let (engine, links) = DocEngine::from_blocks(&build).map_err(|code| EngineError::new(code, "ODT 문서 짓기"))?;
    if links.len() != blocks.len() || links.iter().enumerate().any(|(i, l)| l.block != i || l.para as usize != i) {
        return Err(EngineError::new(ErrorCode::EditFailed, "블록과 문단 대응이 어긋남"));
    }
    let texts: Vec<String> = engine.para_texts().into_iter().filter(|r| r.0 == 0).map(|r| r.2).collect();
    let mut base = Vec::with_capacity(blocks.len());
    let mut locked = Vec::with_capacity(blocks.len());
    for (i, (frag, _)) in blocks.iter().enumerate() {
        let text = texts.get(i).cloned().unwrap_or_default();
        let open = map.frag(*frag).is_some_and(|f| {
            f.editable && matches!(f.kind, OdtFragKind::P | OdtFragKind::H { .. }) && f.plain_text == text
        });
        locked.push(!open);
        base.push(text);
    }
    let frags = blocks.iter().map(|(f, _)| *f).collect();
    let orig: Arc<[u8]> = Arc::from(bytes);
    let doc = OdtDoc { orig: orig.clone(), map: Arc::new(map), frags, base, locked, disk: Mutex::new(orig) };
    Ok((engine, SourceKind::Odt(Arc::new(doc))))
}

fn odt_unsupported() -> EngineError {
    EngineError::new(ErrorCode::OdtEditUnsupported, "ODT 원본 서식대로 적을 수 없는 고침")
}

/// 지금 최상위 문단(구역 0)마다 고칠 수 있는 블록 번호. 잠긴 조각은 `Err(true)`, 블록에 닿지 않는 문단은 `Err(false)`.
fn odt_states(odt: &OdtDoc, engine: &DocEngine, count: usize) -> Vec<Result<usize, bool>> {
    let journal = engine.journal();
    (0..count)
        .map(|p| {
            let b = match journal.origin(0, p as u32, &[]) {
                Origin::Orig { para, cell } if cell.is_empty() => para as usize,
                _ => return Err(false),
            };
            match odt.locked.get(b) {
                Some(false) => Ok(b),
                Some(true) => Err(true),
                None => Err(false),
            }
        })
        .collect()
}

/// 지금 최상위 문단(구역 0) 글. 조합 중 임시 글은 뺀다(편집 자리는 임시 글이 없는 문서 기준이다).
fn odt_texts(engine: &DocEngine) -> Vec<Vec<char>> {
    let mut texts: Vec<Vec<char>> =
        engine.para_texts().into_iter().filter(|r| r.0 == 0).map(|r| r.2.chars().collect()).collect();
    if let Some((at, len)) = engine.composition_span() {
        if at.section == 0 && at.cell.is_empty() {
            if let Some(t) = texts.get_mut(at.para as usize) {
                let a = (at.offset as usize).min(t.len());
                let b = a.saturating_add(len as usize).min(t.len());
                t.drain(a..b);
            }
        }
    }
    texts
}

/// 문단 안 고침 하나를 흉내 낸다. 자리가 맞지 않으면(구역·범위 밖·거꾸로) `None` — 엔진이 묶음 전체를 거절하게 둔다.
fn odt_step(
    states: &[Result<usize, bool>],
    texts: &mut [Vec<char>],
    touched: &mut Vec<usize>,
    a: &TextPos,
    b: &TextPos,
    put: &str,
) -> Option<Result<(), EngineError>> {
    if a.section != 0 || b.section != 0 {
        return None;
    }
    if !a.cell.is_empty() || !b.cell.is_empty() {
        return Some(Err(EngineError::part_locked(a.section, a.para)));
    }
    let (pa, pb) = (a.para as usize, b.para as usize);
    if pa >= texts.len() || pb >= texts.len() || pb < pa {
        return None;
    }
    if pa != pb {
        // 여러 문단에 걸친 편집은 조각 수를 바꾼다. 잠긴 조각이 끼었으면 그것을 먼저 알린다.
        return match (pa..=pb).find(|p| states.get(*p) == Some(&Err(true))) {
            Some(p) => Some(Err(EngineError::part_locked(0, p as u32))),
            None => Some(Err(odt_unsupported())),
        };
    }
    match states.get(pa) {
        Some(Ok(_)) => {}
        Some(Err(true)) => return Some(Err(EngineError::part_locked(0, a.para))),
        _ => return Some(Err(odt_unsupported())),
    }
    let t = texts.get_mut(pa)?;
    let (x, y) = (a.offset as usize, b.offset as usize);
    if x > y || y > t.len() {
        return None;
    }
    t.splice(x..y, put.chars());
    if !touched.contains(&pa) {
        touched.push(pa);
    }
    Some(Ok(()))
}

/// 고친 문단들의 글이 원본 서식대로 적힐 수 있는지(`odt::can_edit`).
fn odt_can_write(
    odt: &OdtDoc,
    states: &[Result<usize, bool>],
    texts: &[Vec<char>],
    touched: &[usize],
) -> Result<(), EngineError> {
    for &p in touched {
        let (Some(Ok(b)), Some(t)) = (states.get(p), texts.get(p)) else { return Err(odt_unsupported()) };
        let Some(&frag) = odt.frags.get(*b) else { return Err(odt_unsupported()) };
        let text: String = t.iter().collect();
        if !odt::can_edit(&odt.map, frag, &text) {
            return Err(odt_unsupported());
        }
    }
    Ok(())
}

/// ODT 편집 묶음을 엔진에 넣기 전에 본다.
fn check_odt_edit(odt: &OdtDoc, engine: &DocEngine, cmds: &[EditCmd]) -> Result<(), EngineError> {
    let text_cmd = |c: &EditCmd| {
        matches!(c, EditCmd::InsertText { .. } | EditCmd::DeleteRange { .. } | EditCmd::ReplaceRange { .. })
    };
    // 나누기·합치기·모양·그림·표 명령: 조각 수나 서식을 바꾼다.
    if !cmds.iter().all(text_cmd) {
        return Err(odt_unsupported());
    }
    let mut texts = odt_texts(engine);
    let states = odt_states(odt, engine, texts.len());
    let mut touched = Vec::new();
    for cmd in cmds {
        let step = match cmd {
            EditCmd::InsertText { at, text } => odt_step(&states, &mut texts, &mut touched, at, at, text),
            EditCmd::DeleteRange { from, to } => odt_step(&states, &mut texts, &mut touched, from, to, ""),
            EditCmd::ReplaceRange { start, end, text, .. } => {
                odt_step(&states, &mut texts, &mut touched, start, end, text)
            }
            _ => return Err(odt_unsupported()),
        };
        match step {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(e),
            // 자리가 틀렸다: 엔진이 묶음 전체를 거절한다.
            None => return Ok(()),
        }
    }
    odt_can_write(odt, &states, &texts, &touched)
}

/// ODT 조합 글: 확정되면 들어갈 글로 같은 판정을 한다. 빈 글(취소)은 늘 받는다.
fn check_odt_compose(odt: &OdtDoc, engine: &DocEngine, at: &TextPos, text: &str) -> Result<(), EngineError> {
    if text.is_empty() {
        return Ok(());
    }
    let mut texts = odt_texts(engine);
    let states = odt_states(odt, engine, texts.len());
    let mut touched = Vec::new();
    match odt_step(&states, &mut texts, &mut touched, at, at, text) {
        Some(Ok(())) => odt_can_write(odt, &states, &texts, &touched),
        Some(Err(e)) => Err(e),
        None => Ok(()),
    }
}

/// ODT 문서의 저장 한 벌: 지금 최상위 문단마다 (원본 번호, 글).
pub(crate) struct OdtSnap {
    pub doc: Arc<OdtDoc>,
    pub revision: u64,
    pub paras: Vec<(Origin, String)>,
}

/// 지금 문단들을 조각 고침으로 옮긴다. 문단 i가 블록 i가 아니거나 잠긴 조각의 글이 바뀌었으면 그 이유.
pub(crate) fn plan_odt(odt: &OdtDoc, paras: &[(Origin, String)]) -> Result<Vec<(usize, String)>, &'static str> {
    let n = odt.frags.len();
    if n == 0 {
        // 보일 블록이 없는 문서: 지은 빈 문단 하나뿐이고 아무것도 고칠 수 없다.
        return if paras.iter().all(|(_, t)| t.is_empty()) { Ok(Vec::new()) } else { Err("빈 문서에 글이 생김") };
    }
    if paras.len() != n {
        return Err("문단 수가 조각 수와 다름");
    }
    let mut edited = Vec::new();
    for (i, (origin, text)) in paras.iter().enumerate() {
        match origin {
            Origin::Orig { para, cell } if cell.is_empty() && *para as usize == i => {}
            _ => return Err("문단과 조각의 짝이 어긋남"),
        }
        if *text == odt.base[i] {
            continue;
        }
        if odt.locked[i] {
            return Err("잠긴 조각의 글이 바뀜");
        }
        edited.push((odt.frags[i], text.clone()));
    }
    Ok(edited)
}

/// ODT 저장 한 번(저장 스레드): 고침 옮기기 → `odt::save`(쓰기 + 검증) → (바꿀 것이 없으면 여기서 끝) → 단계 쓰기.
/// 거절·검증 실패면 대상 파일은 그대로이고 저장 상태는 문제(`VerifyFailed`). 지난 모습은 남기지 않는다.
pub(crate) fn save_odt(ctx: &SaveCtx, doc: &SaveDoc, snap: &OdtSnap, dest: &Dest) -> SaveOutcome {
    use SaveOutcome::Problem;
    let odt = &snap.doc;
    let force_fail = force_verify_failure(doc);
    let (target, expect) = match resolve_target(doc, dest) {
        Ok(t) => t,
        Err(out) => return out,
    };
    let edited = match plan_odt(odt, &snap.paras) {
        Ok(e) => e,
        Err(why) => {
            eprintln!("빛글: ODT 고침을 원문으로 옮기지 못함: {why}");
            return Problem(SaveReason::VerifyFailed);
        }
    };
    let bytes: Arc<[u8]> = match odt::save(&odt.orig, &odt.map, &odt::OdtEdits { edited, ..Default::default() }) {
        Ok(b) => Arc::from(b),
        Err(OdtSaveError::Refused(code)) => {
            eprintln!("빛글: ODT 쓰기 거절: {code:?}");
            return Problem(SaveReason::VerifyFailed);
        }
        Err(OdtSaveError::VerifyFailed(m)) => {
            eprintln!("빛글: ODT 저장본 검증 실패: {}", m.0);
            return Problem(SaveReason::VerifyFailed);
        }
    };
    if force_fail {
        return Problem(SaveReason::VerifyFailed);
    }
    // 디스크에 이미 같은 바이트가 있으면 쓰지 않는다(그 자리 저장만).
    if let (Dest::InPlace, Some(e)) = (dest, &expect) {
        if *odt.disk() == *bytes {
            return SaveOutcome::Saved { stamp: e.clone(), revision: snap.revision, history: None };
        }
    }
    let stamp = match commit_bytes(ctx, doc, &target, expect.as_ref(), &bytes, &odt.orig, "ODT") {
        Ok(s) => s,
        Err(out) => return out,
    };
    odt.set_disk(bytes);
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

    #[test]
    fn odt_extension() {
        for (name, want) in [("a.odt", OpenAs::Odt), ("가.ODT", OpenAs::Odt), ("a.md", OpenAs::Markdown), ("a.hwp", OpenAs::Hancom), ("odt", OpenAs::Hancom)] {
            assert_eq!(open_as(OsStr::new(name)), want, "{name}");
        }
    }
}
