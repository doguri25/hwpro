//! 모양 저장 관문(M3d T8): hwp·hwpx 표본에서 글자·문단 모양을 하나씩 바꾸고 제품 저장 길(export_for_save → merge
//! → verify_units → verify(모양 값 포함))로 저장해 본다. 고칠 때마다 되돌린 뒤 한 번 더 저장해 받은 바이트와 견준다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test format_gate -- --ignored --nocapture format_gate`
//!
//! 고르기: 확장자마다 정렬한 경로 순번 가운데 `BITGEUL_FORMAT_STRIDE`(기본 10)의 배수만(조사 C3와 같은 규칙).
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 바로 통과), `BITGEUL_CORPUS_SHARD`(`k/n`: 고른 문서 가운데 차례 % n == k만),
//! `BITGEUL_CORPUS_DOC_SECS`(문서 하나 시간 한도, 기본 300초), `BITGEUL_GATE_FORMATS`(`hwp`, `hwpx`, 기본 `hwp,hwpx`),
//! `BITGEUL_FORMAT_MAX_PAGES`(이 쪽 수를 넘는 문서는 "큰 문서"로 건너뜀, 기본 0 = 없음. 시간을 넘긴 문서의 스레드는
//! 끝까지 돌며 다른 문서를 느리게 하므로 기계가 바쁠 때 쓴다), `BITGEUL_GATE_EDITS`(쉼표로 나눈 고침 이름만).
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 형식과 순번, 숫자만 찍는다. 저장본은 메모리에서만 다룬다.
//!
//! 고침(하나씩 따로): 굵게·크기·색·있는 글꼴·새 글꼴·가운데·배분·나눔·줄 간격·들여쓰기·스타일·글머리표(있는 문서)·
//! 취소선·형광펜·형광펜 지우기(색 있는 음영이 있는 첫 문단에서).
//! 고침마다 그 뒤 되돌리고 저장한 것을 "되돌린 뒤 저장"으로 따로 센다(같음/다름/거절).
//! 대상: 잠기지 않은 첫 최상위 본문 문단(글이 있는)의 앞 4글자, 그리고 첫 열린 표 칸 문단(글이 있는)의 앞 4글자.
//! 문서 하나는 한 번 열어 고침 → 저장 → 되돌리기 → 저장을 되풀이한다. 되돌린 뒤 저장이 받은 바이트와 다르거나
//! 거절되면 다음 고침 전에 문서를 새로 연다.
//!
//! 기준(어기면 실패): ① 저장 ok면 verify(모양 값 포함)를 통과했고 받은 바이트는 그대로다. ② 저장이 거절되면 문서
//! (글·모양 값)는 그대로이고 다음 고침(되돌리기)이 된다. ③ 패닉 0. ④ 되돌린 뒤 저장이 ok면 받은 바이트와 같다(본문 대상이고
//! 새 글꼴이 아닌 고침만. 칸 대상과 새 글꼴의 다름은 "알려진 한계"로 순번과 함께 찍기만 하고 단언하지 않는다).
//! ⑤ 취소선·형광펜은 줄 배치와 쪽 수를 바꾸지 않는다.
//! 문턱: 본문 대상 ok 수의 바닥 값(`FLOOR_*`, 이번에 잰 값). 계획 목표(`GOAL_*`)는 나란히 찍는다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{
    format_walk, merge, text_walk, verify, verify_units, PreserveError, PreserveOptions, VerifyFailure,
};
use bitgeul_core::protocol::{
    Align, CellStep, CharProps, DocFormat, EditCmd, HeadKind, HeadSet, LineSpacing, LineSpacingVal, ParaProps,
    TextPos, FIXED_FONTS, INDENT_MAX_HU, NO_SHADE, SIZE_MAX_HU,
};
use bitgeul_core::session::WORKER_STACK_BYTES;
use rhwp::model::color::char_shade;
use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;
use sha2::{Digest, Sha256};

const EDITS: [&str; 15] = [
    "굵게", "크기", "색", "있는 글꼴", "새 글꼴", "가운데", "배분", "나눔", "줄 간격", "들여쓰기", "스타일", "글머리표", "취소선",
    "형광펜", "형광펜 지우기",
];
const TARGETS: [&str; 2] = ["본문", "칸"];
const PREFIX: u32 = 4;

/// 계획 목표(조사 C3·스파이크, 간격 10 본문 대상 ok 수). hwp: 굵게·크기·색·새 글꼴·가운데·줄 간격 각 76, 있는 글꼴 74,
/// 스타일 52, PageCount 0. hwpx: 굵게 69, 크기 77, 색 79, 가운데 76, 줄 간격 81, 새 글꼴 70(나머지는 편집 때
/// FONT_NOT_ALLOWED, 저장 거절 0). 되돌린 뒤 저장: 받은 바이트와 같음 == 고친 문서 수(기준 ④로 본다).
const GOAL_HWP: &[(&str, usize)] =
    &[("굵게", 76), ("크기", 76), ("색", 76), ("새 글꼴", 76), ("가운데", 76), ("줄 간격", 76), ("있는 글꼴", 74), ("스타일", 52)];
const GOAL_HWPX: &[(&str, usize)] =
    &[("굵게", 69), ("크기", 77), ("색", 79), ("가운데", 76), ("줄 간격", 81), ("새 글꼴", 70)];
/// 바닥 값: 2026-12-16 간격 10 표본에서 잰 본문 대상 ok 수(뒷걸음 잡기, `BITGEUL_FORMAT_MAX_PAGES=40`,
/// `BITGEUL_CORPUS_DOC_SECS=90`, 되돌리기 고침 `0d67718` 위). 목표에 못 미친 까닭: hwp는 40쪽 넘는 문서 8개와 시간 넘김 2개를
/// 돌리지 못함(조사 C3는 다 돌림, 고친 문서는 모두 ok). hwpx는 머리 덧붙이기를 받지 않는 문서 3개(HeaderChanged), 큰 문서 3개,
/// 시간 넘김 1개, 새 글꼴은 그 위에 편집 때 FONT_NOT_ALLOWED 11개. 자세히는 `docs/dev/M3-측정.md` "글자·문단 모양 (M3d)".
const FLOOR_HWP: &[(&str, usize)] = &[
    ("굵게", 69),
    ("크기", 69),
    ("색", 69),
    ("새 글꼴", 69),
    ("가운데", 69),
    ("줄 간격", 69),
    ("있는 글꼴", 67),
    ("스타일", 57),
];
const FLOOR_HWPX: &[(&str, usize)] =
    &[("굵게", 76), ("크기", 75), ("색", 75), ("가운데", 75), ("줄 간격", 75), ("새 글꼴", 64)];

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

fn shard() -> Option<(usize, usize)> {
    std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse().ok()?, n.parse().ok()?)).filter(|(i, n)| *n > 0 && i < n)
    })
}

fn stride() -> usize {
    env_usize("BITGEUL_FORMAT_STRIDE").unwrap_or(10).max(1)
}

/// 고른 문서: (형식별 정렬 순번, 경로).
fn sampled(dir: &Path, ext: &str) -> Vec<(usize, PathBuf)> {
    let mut files = Vec::new();
    collect(dir, ext, &mut files);
    files.sort();
    let st = stride();
    let sh = shard();
    files
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % st == 0)
        .enumerate()
        .filter(|(k, _)| sh.is_none_or(|(s, n)| k % n == s))
        .map(|(_, x)| x)
        .collect()
}

// ---- 결과 ----

#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Ok,
    /// 대상이나 고칠 값이 없음(글머리표 없는 문서, 다른 스타일 없음 등).
    Na,
    /// 명령이 아무것도 바꾸지 않음(같은 값).
    Unchanged,
    EditRejected(String),
    /// 병합 거절(`PreserveError`).
    Merge(String),
    /// 단위 검사·검증 실패.
    Verify(String),
    Other(String),
    /// 기준 어김(①②③).
    Violation(String),
}

impl Outcome {
    fn key(&self) -> String {
        match self {
            Outcome::Ok => "ok".into(),
            Outcome::Na => "na".into(),
            Outcome::Unchanged => "바뀜 없음".into(),
            Outcome::EditRejected(c) => format!("편집 {c}"),
            Outcome::Merge(w) | Outcome::Verify(w) => w.clone(),
            Outcome::Other(w) => format!("그 밖({w})"),
            Outcome::Violation(w) => format!("기준 어김({w})"),
        }
    }
}

/// 되돌린 뒤 저장.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Revert {
    /// 고침이 없었음(되돌릴 것 없음).
    None,
    Same,
    /// 저장 ok인데 받은 바이트와 다름(기준 ④ 어김).
    Diff,
    Rejected(String),
    /// 되돌리기 자체가 안 됨.
    UndoFailed(String),
}

impl Revert {
    fn key(&self) -> String {
        match self {
            Revert::None => "-".into(),
            Revert::Same => "같음".into(),
            Revert::Diff => "다름(기준 어김)".into(),
            Revert::Rejected(w) => format!("거절 {w}"),
            Revert::UndoFailed(w) => format!("되돌리기 안 됨 {w}"),
        }
    }
}

struct Row {
    target: &'static str,
    edit: &'static str,
    outcome: Outcome,
    revert: Revert,
}

#[derive(Default)]
struct DocResult {
    skipped: Option<String>,
    rows: Vec<Row>,
    reopened: usize,
}

fn merge_why(e: &PreserveError) -> String {
    match e {
        PreserveError::InnerConflict { why, .. } => format!("InnerConflict:{why}"),
        PreserveError::Parse(_) => "Parse".into(),
        PreserveError::NewSection => "NewSection".into(),
        PreserveError::UnitCount { .. } => "UnitCount".into(),
        PreserveError::HeaderChanged => "HeaderChanged".into(),
        PreserveError::Unsupported => "Unsupported".into(),
        PreserveError::Locked { .. } => "Locked".into(),
    }
}

fn verify_why(f: &VerifyFailure) -> String {
    match f {
        VerifyFailure::DoesNotOpen => "DoesNotOpen",
        VerifyFailure::PageCount { .. } => "PageCount",
        VerifyFailure::Text { .. } => "Text",
        VerifyFailure::Pictures { .. } => "Pictures",
        VerifyFailure::Format { .. } => "Format",
        VerifyFailure::Refs => "Refs",
        VerifyFailure::Tables { what, .. } => return format!("Tables:{what}"),
        VerifyFailure::Structure { .. } => "Structure",
        VerifyFailure::Outside { .. } => "Outside",
        VerifyFailure::Header => "Header",
        VerifyFailure::Breaks { .. } => "Breaks",
        VerifyFailure::Page { .. } => "Page",
        VerifyFailure::Notes { .. } => "Notes",
        VerifyFailure::Look { .. } => "Look",
        VerifyFailure::NoteRefs => "NoteRefs",
        VerifyFailure::NoteFormat { .. } => "NoteFormat",
        VerifyFailure::Boxes { .. } => "Boxes",
        VerifyFailure::Slots { .. } => "Slots",
        VerifyFailure::Memos { .. } => "Memos",
        VerifyFailure::Fields { .. } => "Fields",
        VerifyFailure::Preview { .. } => "Preview",
    }
    .into()
}

// ---- 저장 ----

/// 제품 저장 길(파일 쓰기 빼고, `session/save.rs`와 같은 차례). Ok면 verify를 통과한 병합본.
fn save(e: &mut DocEngine) -> Result<Vec<u8>, Outcome> {
    let snap = e.export_for_save().map_err(|err| Outcome::Other(format!("내보내기 {:?}", err.code)))?;
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default())
        .map_err(|err| Outcome::Merge(merge_why(&err)))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|f| Outcome::Verify(verify_why(&f)))?;
    let r = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|f| Outcome::Verify(verify_why(&f)))?;
    if r.page_count != r1_pages(&r) {
        return Err(Outcome::Violation("검증 ok인데 쪽 수 다름".into()));
    }
    Ok(out)
}

fn r1_pages(r: &bitgeul_core::preserve::VerifyReport) -> u32 {
    r.r1_page_count
}

/// 되돌린 뒤 저장: 병합본이 받은 바이트와 같으면 같음, 다르면 검증까지 해 본다(ok면 기준 ④ 어김).
fn save_reverted(e: &mut DocEngine, o: &[u8]) -> Revert {
    let snap = match e.export_for_save() {
        Ok(s) => s,
        Err(err) => return Revert::Rejected(format!("내보내기 {:?}", err.code)),
    };
    let out = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok((out, _)) => out,
        Err(err) => return Revert::Rejected(merge_why(&err)),
    };
    if out == o {
        return Revert::Same;
    }
    if let Err(f) = verify_units(&snap.base, &out, &snap.r1, &snap.journal) {
        return Revert::Rejected(verify_why(&f));
    }
    match verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        Ok(_) => Revert::Diff,
        Err(f) => Revert::Rejected(verify_why(&f)),
    }
}

// ---- 대상과 명령 ----

fn tpos(section: u32, para: u32, offset: u32, cell: Vec<CellStep>) -> TextPos {
    TextPos { section, para, offset, cell }
}

/// 글이 있는 최상위 본문 문단과 본문 표 칸의 문단, 그 처음 자리(칸이면 `cell`이 있다).
fn spots(doc: &Document) -> Vec<(TextPos, &Paragraph)> {
    let mut out = Vec::new();
    for (s, sec) in doc.sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            out.push((tpos(s as u32, p as u32, 0, vec![]), para));
            for (ci, c) in para.controls.iter().enumerate() {
                let Control::Table(t) = c else { continue };
                for (cj, cell) in t.cells.iter().enumerate() {
                    for (k, cp) in cell.paragraphs.iter().enumerate() {
                        let step = CellStep { control: ci as u32, cell: cj as u32, para: k as u32 };
                        out.push((tpos(s as u32, p as u32, 0, vec![step]), cp));
                    }
                }
            }
        }
    }
    out.retain(|(_, p)| !p.text.is_empty());
    out
}

/// 본문(칸이면 `cell`)에서 `want`인 첫 열린 문단의 앞 `max`글자.
fn first_open(e: &mut DocEngine, cell: bool, max: u32, want: impl Fn(&Document, &Paragraph) -> bool) -> Option<(TextPos, TextPos)> {
    let doc = e.core_for_test().document();
    let hits: Vec<_> = spots(doc)
        .into_iter()
        .filter(|(at, p)| at.cell.is_empty() != cell && want(doc, p))
        .map(|(at, p)| (at, (p.text.chars().count() as u32).min(max)))
        .collect();
    let (at, n) = hits.into_iter().find(|(at, _)| !e.pos_locked_for_test(at).unwrap_or(true))?;
    let end = TextPos { offset: n, ..at.clone() };
    Some((at, end))
}

/// (시작, 끝) 범위. 본문: 글이 있고 잠기지 않은 첫 최상위 문단. 칸: 표 칸의 글 있는 문단 가운데 잠기지 않은 첫 것.
fn targets(e: &mut DocEngine) -> [Option<(TextPos, TextPos)>; 2] {
    [false, true].map(|cell| first_open(e, cell, PREFIX, |_, _| true))
}

fn doc_fonts(e: &DocEngine) -> Vec<String> {
    e.core_for_test()
        .document()
        .doc_info
        .font_faces
        .first()
        .map(|l| l.iter().map(|f| f.name.clone()).collect())
        .unwrap_or_default()
}

/// 돌릴 고침(`BITGEUL_GATE_EDITS`, 없으면 모두).
fn edits() -> Vec<&'static str> {
    let only = std::env::var("BITGEUL_GATE_EDITS").ok();
    EDITS.into_iter().filter(|e| only.as_ref().is_none_or(|o| o.split(',').any(|x| x.trim() == *e))).collect()
}

/// 색 있는 음영이 있는 문단인가(문단 끝 표시의 모양은 글이 아니다).
fn shaded(doc: &Document, p: &Paragraph) -> bool {
    let shape = |id: u32| doc.doc_info.char_shapes.get(id as usize);
    let in_text = |start: u32| p.char_offsets.last().is_some_and(|last| start <= *last);
    let seen = |id: u32| shape(id).is_some_and(|s| char_shade(s.shade_color).is_some());
    p.char_shapes.iter().any(|r| in_text(r.start_pos) && seen(r.char_shape_id))
}

/// 본문과 칸 문단의 줄 배치, 쪽 수(기준 ⑤).
fn frames(e: &DocEngine) -> (Vec<String>, u32) {
    fn rec(p: &Paragraph, out: &mut Vec<String>) {
        out.push(format!("{:?}", p.line_segs));
        for c in &p.controls {
            if let Control::Table(t) = c {
                t.cells.iter().flat_map(|c| &c.paragraphs).for_each(|q| rec(q, out));
            }
        }
    }
    let mut out = Vec::new();
    e.core_for_test().document().sections.iter().flat_map(|s| &s.paragraphs).for_each(|p| rec(p, &mut out));
    (out, e.page_count())
}

/// 고침 하나의 명령. 지금 값과 다른 값을 고른다. 고를 값이 없으면 None(na).
fn command(e: &mut DocEngine, edit: &str, start: &TextPos, end: &TextPos) -> Result<Option<EditCmd>, String> {
    let st = e.format_state(start, end).map_err(|x| format!("지금 값 {:?}", x.code))?;
    let cat = e.catalog().map_err(|x| format!("목록 {:?}", x.code))?;
    let fonts = doc_fonts(e);
    let (s, en) = (start.clone(), end.clone());
    let chars = |props: CharProps| Some(EditCmd::FormatChars { start: s.clone(), end: en.clone(), props });
    let paras = |props: ParaProps| Some(EditCmd::FormatParas { start: s.clone(), end: en.clone(), props });
    let c = &st.chars_first;
    let p = &st.paras_first;
    let align = |a: Align| paras(ParaProps { align: Some(if p.align == a { Align::Left } else { a }), ..Default::default() });
    Ok(match edit {
        "굵게" => chars(CharProps { bold: Some(!c.bold), ..Default::default() }),
        "크기" => {
            let size = if c.size + 200 <= SIZE_MAX_HU { c.size + 200 } else { c.size - 200 };
            chars(CharProps { size: Some(size), ..Default::default() })
        }
        "색" => {
            let color = if c.color.eq_ignore_ascii_case("#c00000") { "#0000ff" } else { "#c00000" };
            chars(CharProps { color: Some(color.into()), ..Default::default() })
        }
        "있는 글꼴" => fonts.iter().find(|f| **f != c.font).and_then(|f| chars(CharProps { font: Some(f.clone()), ..Default::default() })),
        "새 글꼴" => FIXED_FONTS
            .iter()
            .find(|f| !fonts.iter().any(|h| h == *f))
            .and_then(|f| chars(CharProps { font: Some((*f).into()), ..Default::default() })),
        "가운데" => align(Align::Center),
        "배분" => align(Align::Distribute),
        "나눔" => align(Align::Split),
        "줄 간격" => {
            let v = if p.line_spacing == LineSpacingVal::Percent(200) { 180 } else { 200 };
            paras(ParaProps { line_spacing: Some(LineSpacing::Percent(v)), ..Default::default() })
        }
        "들여쓰기" => {
            let v = if p.indent + 1000 <= INDENT_MAX_HU { p.indent + 1000 } else { p.indent - 1000 };
            paras(ParaProps { indent: Some(v), ..Default::default() })
        }
        "스타일" => cat
            .styles
            .iter()
            .find(|x| Some(x.id) != st.style)
            .map(|x| EditCmd::ApplyStyle { start: s.clone(), end: en.clone(), style: x.id }),
        "글머리표" => match cat.bullet {
            Some(id) if p.head != HeadKind::Bullet => {
                paras(ParaProps { head: Some(HeadSet::Bullet(id)), ..Default::default() })
            }
            _ => None,
        },
        "취소선" => chars(CharProps { strike: Some(!c.strike), ..Default::default() }),
        "형광펜" => {
            let color = if c.shade == "#ffff00" { "#d9d9d9" } else { "#ffff00" };
            chars(CharProps { shade: Some(color.into()), ..Default::default() })
        }
        "형광펜 지우기" => first_open(e, !start.cell.is_empty(), u32::MAX, shaded).map(|(start, end)| {
            EditCmd::FormatChars { start, end, props: CharProps { shade: Some(NO_SHADE.into()), ..Default::default() } }
        }),
        _ => None,
    })
}

// ---- 문서 하나 ----

fn open_editable(o: &[u8]) -> Result<DocEngine, String> {
    let mut e = DocEngine::open(o).map_err(|err| format!("열기 {:?}", err.code))?;
    if !matches!(e.format(), DocFormat::Hwp | DocFormat::Hwpx) {
        return Err("hwp·hwpx 아님".into());
    }
    if !e.editability().editable {
        return Err(format!("보기 전용 {:?}", e.editability().reason));
    }
    e.ensure_base_for_test().map_err(|err| format!("기준 없음 {:?}", err.code))?;
    Ok(e)
}

fn max_pages() -> u32 {
    env_usize("BITGEUL_FORMAT_MAX_PAGES").unwrap_or(0) as u32
}

/// 지금 문서의 글과 모양 값(기준 ② 견주기).
fn state(e: &DocEngine) -> (Vec<String>, Vec<String>) {
    (text_walk(e.core_for_test()), format_walk(e.core_for_test()))
}

fn attempt(e: &mut DocEngine, o: &[u8], edit: &str, start: &TextPos, end: &TextPos, tick: &mut u64) -> (Outcome, Revert) {
    let cmd = match command(e, edit, start, end) {
        Ok(Some(c)) => c,
        Ok(None) => return (Outcome::Na, Revert::None),
        Err(w) => return (Outcome::Other(w), Revert::None),
    };
    let rev0 = e.format_state(start, start).map(|s| s.revision).unwrap_or(0);
    *tick += 10_000;
    let still = matches!(edit, "취소선" | "형광펜" | "형광펜 지우기").then(|| frames(e));
    if let Err(err) = e.apply(std::slice::from_ref(&cmd), *tick) {
        return (Outcome::EditRejected(format!("{:?}", err.code)), Revert::None);
    }
    let moved = still.is_some_and(|f| f != frames(e));
    let rev1 = e.format_state(start, start).map(|s| s.revision).unwrap_or(0);
    if rev1 == rev0 {
        return (Outcome::Unchanged, Revert::None);
    }
    let before = state(e);
    let outcome = match save(e) {
        Ok(_) => Outcome::Ok,
        // ② 저장 거절 뒤 문서 그대로.
        Err(_) if state(e) != before => Outcome::Violation("거절 뒤 문서 바뀜".into()),
        Err(why) => why,
    };
    *tick += 10_000;
    let revert = match e.undo(*tick) {
        Ok(Some(_)) => save_reverted(e, o),
        Ok(None) => Revert::UndoFailed("되돌릴 것 없음".into()),
        Err(err) => Revert::UndoFailed(format!("{:?}", err.code)),
    };
    // ② 거절 뒤 다음 고침(되돌리기)이 안 됨.
    let outcome = match (&outcome, &revert) {
        (Outcome::Merge(_) | Outcome::Verify(_) | Outcome::Other(_), Revert::UndoFailed(w)) => {
            Outcome::Violation(format!("거절 뒤 되돌리기 안 됨 {w}"))
        }
        _ => outcome,
    };
    (if moved { Outcome::Violation("줄 배치 바뀜".into()) } else { outcome }, revert)
}

fn run_doc(o: &[u8]) -> DocResult {
    let mut r = DocResult::default();
    let mut first = match open_editable(o) {
        Ok(e) => e,
        Err(why) => {
            r.skipped = Some(why);
            return r;
        }
    };
    let cap = max_pages();
    if cap > 0 && first.page_count() > cap {
        r.skipped = Some("큰 문서".into());
        return r;
    }
    let digest: [u8; 32] = Sha256::digest(o).into();
    let tgs = targets(&mut first);
    let mut cur = Some(first);
    let mut tick = 0u64;
    for (ti, tg) in tgs.iter().enumerate() {
        for edit in edits() {
            let target = TARGETS[ti];
            let Some((start, end)) = tg else {
                r.rows.push(Row { target, edit, outcome: Outcome::Na, revert: Revert::None });
                continue;
            };
            let mut eng = match cur.take() {
                Some(x) => x,
                None => {
                    r.reopened += 1;
                    match open_editable(o) {
                        Ok(x) => x,
                        Err(why) => {
                            r.rows.push(Row { target, edit, outcome: Outcome::Other(why), revert: Revert::None });
                            continue;
                        }
                    }
                }
            };
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                attempt(&mut eng, o, edit, start, end, &mut tick)
            }));
            let (outcome, revert) = res.unwrap_or((Outcome::Violation("패닉".into()), Revert::None));
            // 되돌린 뒤 받은 바이트로 돌아오지 않았으면(또는 패닉) 다음 고침은 새로 연 문서에서.
            if matches!(revert, Revert::Same | Revert::None) && !matches!(outcome, Outcome::Violation(_)) {
                cur = Some(eng);
            }
            r.rows.push(Row { target, edit, outcome, revert });
        }
    }
    let after: [u8; 32] = Sha256::digest(o).into();
    if after != digest {
        let outcome = Outcome::Violation("받은 바이트 바뀜".into());
        r.rows.push(Row { target: "문서", edit: "받은 바이트", outcome, revert: Revert::None });
    }
    r
}

// ---- 요약 ----

type Counts = BTreeMap<(&'static str, &'static str), BTreeMap<String, usize>>;

#[derive(Default)]
struct Summary {
    seen: usize,
    skipped: BTreeMap<String, usize>,
    timeouts: Vec<String>,
    reopened: usize,
    /// (대상, 고침) → 까닭 → 수.
    per: Counts,
    revert: Counts,
    violations: Vec<String>,
    /// 기준 ④의 알려진 한계: 칸 대상이나 새 글꼴에서 되돌린 뒤 저장이 받은 바이트와 다름(단언하지 않는다).
    known: Vec<String>,
}

/// 기준 ④를 어김으로 세는 고침인가: 본문 대상이고 새 글꼴이 아님. 칸 대상의 줄 배치 되살리기와 되돌린 뒤 머리에 남는
/// 글꼴 이름은 남은 일이다(`docs/dev/M3-측정.md` "알려진 한계").
fn revert_checked(target: &str, edit: &str) -> bool {
    target == "본문" && edit != "새 글꼴"
}

fn run_format(dir: &Path, ext: &'static str) -> Summary {
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let docs = sampled(dir, ext);
    eprintln!("{ext}: 고른 문서 {}개(간격 {}, 나눔 {:?})", docs.len(), stride(), shard());
    let mut sum = Summary::default();
    let started = Instant::now();
    for (i, path) in docs {
        let label = format!("{ext}#{i}");
        let Ok(bytes) = std::fs::read(&path) else {
            *sum.skipped.entry("읽기 실패".into()).or_default() += 1;
            continue;
        };
        sum.seen += 1;
        let (tx, rx) = mpsc::channel();
        let t = Instant::now();
        let spawned = std::thread::Builder::new().stack_size(WORKER_STACK_BYTES).spawn(move || {
            let r = std::panic::catch_unwind(move || run_doc(&bytes));
            let _ = tx.send(r);
        });
        if spawned.is_err() {
            sum.violations.push(format!("{label}: 스레드를 띄우지 못함"));
            continue;
        }
        let r = match rx.recv_timeout(Duration::from_secs(doc_secs)) {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => {
                sum.violations.push(format!("{label}: 패닉"));
                eprintln!("{label}: 패닉");
                continue;
            }
            Err(_) => {
                // 그 스레드는 버린다.
                sum.timeouts.push(label.clone());
                eprintln!("{label}: 시간 넘김({doc_secs}초)");
                continue;
            }
        };
        if let Some(why) = r.skipped {
            eprintln!("{label}: 건너뜀({why})");
            *sum.skipped.entry(why).or_default() += 1;
            continue;
        }
        sum.reopened += r.reopened;
        eprintln!("{label} {}ms 새로 열기 {}", t.elapsed().as_millis(), r.reopened);
        for row in &r.rows {
            let k = row.outcome.key();
            *sum.per.entry((row.target, row.edit)).or_default().entry(k.clone()).or_default() += 1;
            *sum.revert.entry((row.target, row.edit)).or_default().entry(row.revert.key()).or_default() += 1;
            // 기계용 줄: 형식, 순번, 대상, 고침, 결과, 되돌린 뒤.
            eprintln!("ROW\t{ext}\t{i}\t{}\t{}\t{k}\t{}", row.target, row.edit, row.revert.key());
            if let Outcome::Violation(w) = &row.outcome {
                sum.violations.push(format!("{label} {} {}: {w}", row.target, row.edit));
            }
            if row.revert == Revert::Diff {
                let line = format!("{label} {} {}: 되돌린 뒤 저장 ok인데 받은 바이트와 다름", row.target, row.edit);
                if revert_checked(row.target, row.edit) {
                    sum.violations.push(line);
                } else {
                    sum.known.push(line);
                }
            }
        }
    }
    eprintln!("==== {ext} 요약 ({}초) ====", started.elapsed().as_secs());
    eprintln!(
        "돌린 문서 {}, 건너뜀 {:?}, 시간 넘김 {:?}, 새로 열기 {}",
        sum.seen, sum.skipped, sum.timeouts, sum.reopened
    );
    for ((t, ed), m) in &sum.per {
        eprintln!("  {t} {ed}: {m:?} | 되돌린 뒤 {:?}", sum.revert.get(&(*t, *ed)));
    }
    sum
}

fn ok_count(sum: &Summary, edit: &str) -> usize {
    sum.per.get(&("본문", EDITS.iter().find(|e| **e == edit).copied().unwrap_or(""))).and_then(|m| m.get("ok").copied()).unwrap_or(0)
}

#[test]
#[ignore = "모양 저장 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn format_gate() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    let formats = std::env::var("BITGEUL_GATE_FORMATS").unwrap_or_else(|_| "hwp,hwpx".into());
    let mut violations = Vec::new();
    let mut known = Vec::new();
    let mut below = Vec::new();
    // 바닥 값은 나누지 않고 간격 10으로 그 형식을 다 돌렸을 때만 본다.
    let full = shard().is_none() && stride() == 10 && edits().len() == EDITS.len();
    for ext in ["hwp", "hwpx"] {
        if !formats.split(',').any(|f| f.trim() == ext) {
            continue;
        }
        let sum = run_format(Path::new(&dir), ext);
        violations.extend(sum.violations.iter().cloned());
        known.extend(sum.known.iter().cloned());
        let (goal, floor) = if ext == "hwp" { (GOAL_HWP, FLOOR_HWP) } else { (GOAL_HWPX, FLOOR_HWPX) };
        for (edit, g) in goal {
            let got = ok_count(&sum, edit);
            let f = floor.iter().find(|(e, _)| e == edit).map_or(0, |x| x.1);
            let note = if got < *g { " (목표 못 미침)" } else { "" };
            eprintln!("문턱 {ext} 본문 {edit}: 목표 {g} / 잰 값 {got} / 바닥 {f}{note}");
            if full && got < f {
                below.push(format!("{ext} {edit}: {got} < 바닥 {f}"));
            }
        }
        if ext == "hwp" {
            let pc: usize =
                sum.per.iter().filter(|((t, _), _)| *t == "본문").filter_map(|(_, m)| m.get("PageCount")).sum();
            eprintln!("문턱 hwp 본문 PageCount: 목표 0 / 잰 값 {pc}");
        }
    }
    if !full {
        eprintln!("문턱: 나눔이나 간격이 기본이 아니라 바닥 값은 보지 않음");
    }
    eprintln!("알려진 한계(기준 ④, 칸 대상·새 글꼴) {}건", known.len());
    for k in &known {
        eprintln!("알려진 한계 {k}");
    }
    for v in &violations {
        eprintln!("기준 어김 {v}");
    }
    assert!(violations.is_empty(), "기준 어김 {}건", violations.len());
    assert!(below.is_empty(), "바닥 값 밑: {below:?}");
}

/// testkit 문서로 관문 몸통이 돈다(표본 없이도 컴파일·실행된다).
#[test]
fn format_gate_body_on_testkit() {
    for hwpx in [false, true] {
        let o = bitgeul_core::testkit::format_fixture_with(hwpx, true);
        let r = run_doc(&o);
        assert!(r.skipped.is_none(), "건너뜀 {:?}", r.skipped);
        assert_eq!(r.rows.len(), EDITS.len() * TARGETS.len());
        for row in &r.rows {
            eprintln!("hwpx={hwpx} {} {}: {} | 되돌린 뒤 {}", row.target, row.edit, row.outcome.key(), row.revert.key());
            assert!(!matches!(row.outcome, Outcome::Violation(_)), "{} {}: {:?}", row.target, row.edit, row.outcome);
            assert_ne!(row.revert, Revert::Diff, "{} {}", row.target, row.edit);
        }
        let bold = r.rows.iter().find(|x| x.target == "본문" && x.edit == "굵게").expect("본문 굵게");
        assert_eq!(bold.outcome, Outcome::Ok);
        assert_eq!(bold.revert, Revert::Same);
        assert!(r.rows.iter().any(|x| x.target == "칸" && x.outcome == Outcome::Ok), "칸 대상 ok 없음");
        for x in r.rows.iter().filter(|x| matches!(x.edit, "취소선" | "형광펜")) {
            assert_eq!((&x.outcome, &x.revert), (&Outcome::Ok, &Revert::Same), "{} {}", x.target, x.edit);
        }
    }
}

// ---- 시간 재기 ----

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// testkit 120쪽 1,200문단 문서에서 모양 명령과 저장 시간을 잰다(릴리스로 돌린다).
#[test]
#[ignore = "시간 재기: --release --ignored로 돌린다"]
fn format_timing() {
    let h = std::thread::Builder::new()
        .stack_size(WORKER_STACK_BYTES)
        .spawn(|| {
            for hwpx in [false, true] {
                let o = if hwpx { bitgeul_core::testkit::hwpx_fixture(120) } else { bitgeul_core::testkit::hwp_fixture(120) };
                timing(hwpx, &o);
            }
        })
        .expect("스레드");
    h.join().expect("시간 재기 패닉");
}

fn timing(hwpx: bool, o: &[u8]) {
    let mut e = open_editable(o).expect("열기");
    let doc = e.core_for_test().document();
    let secs = doc.sections.len();
    let last_sec = (secs - 1) as u32;
    let last_para = (doc.sections[secs - 1].paragraphs.len() - 1) as u32;
    let last_len = doc.sections[secs - 1].paragraphs[last_para as usize].text.chars().count() as u32;
    let paras: usize = doc.sections.iter().map(|s| s.paragraphs.len()).sum();
    let len199 = doc.sections[0].paragraphs.get(199).map_or(0, |p| p.text.chars().count() as u32);
    let start = tpos(0, 0, 0, vec![]);
    let end200 = tpos(0, 199, len199, vec![]);
    let end_all = tpos(last_sec, last_para, last_len, vec![]);
    let style = e.catalog().expect("목록").styles.iter().map(|s| s.id).find(|id| *id != 0).expect("스타일");
    let mut tick = 0u64;
    let mut row = |e: &mut DocEngine, name: &str, cmd: EditCmd| {
        tick += 10_000;
        let t = Instant::now();
        let r = e.apply(std::slice::from_ref(&cmd), tick);
        let a = ms(t);
        assert!(r.is_ok(), "{name}: {r:?}");
        tick += 10_000;
        let t = Instant::now();
        let u = e.undo(tick);
        let b = ms(t);
        assert!(matches!(u, Ok(Some(_))), "{name} 되돌리기");
        eprintln!("TIME\thwpx={hwpx}\t{name}\t입히기 {a:.1}ms\t되돌리기 {b:.1}ms");
    };
    let bold = CharProps { bold: Some(true), ..Default::default() };
    row(&mut e, "200문단 굵게", EditCmd::FormatChars { start: start.clone(), end: end200.clone(), props: bold.clone() });
    let center = ParaProps { align: Some(Align::Center), ..Default::default() };
    row(&mut e, "200문단 가운데", EditCmd::FormatParas { start: start.clone(), end: end200.clone(), props: center });
    row(&mut e, "200문단 스타일", EditCmd::ApplyStyle { start: start.clone(), end: end200, style });
    let all = format!("전체({paras}문단) 굵게");
    row(&mut e, &all, EditCmd::FormatChars { start: start.clone(), end: end_all.clone(), props: bold.clone() });
    let t = Instant::now();
    let st = e.format_state(&start, &end_all).expect("doc_format");
    eprintln!("TIME\thwpx={hwpx}\tdoc_format 전체 범위\t{:.1}ms\t(굵게 {:?})", ms(t), st.chars.bold);
    // 굵게 하나 뒤 저장(내보내기 + 병합 + 단위 검사 + 검증).
    tick += 10_000;
    let one = EditCmd::FormatChars { start: start.clone(), end: tpos(0, 0, 4, vec![]), props: bold };
    e.apply(&[one], tick).expect("굵게");
    let t = Instant::now();
    let snap = e.export_for_save().expect("내보내기");
    let t_export = ms(t);
    let t = Instant::now();
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    let t_merge = ms(t);
    let t = Instant::now();
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    let t_units = ms(t);
    let t = Instant::now();
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    let t_verify = ms(t);
    eprintln!(
        "TIME\thwpx={hwpx}\t굵게 하나 뒤 저장\t합 {:.1}ms\t(내보내기 {t_export:.1}, 병합 {t_merge:.1}, 단위 검사 {t_units:.1}, 검증 {t_verify:.1})",
        t_export + t_merge + t_units + t_verify
    );
}
