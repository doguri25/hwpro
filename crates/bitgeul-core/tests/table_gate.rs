//! 표 관문(M3e T10): hwp·hwpx 표본에서 문서마다 "첫 열린 최상위 표"에 표 명령을 하나씩 하고 제품 저장 길
//! (apply → export_for_save → merge → verify_units → verify(표 지도 포함))로 저장해 본다. 받은 것마다 되돌린 뒤 한 번 더
//! 저장해 받은 바이트와 견준다. 고르기와 연산은 조사 D2-1과 같다(`docs/dev/M3-조사-D-표-줄칸-새문서.md`).
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test table_gate -- --ignored --nocapture gate_table_ops`
//!
//! 고르기: 확장자마다 정렬한 경로 순번 가운데 `BITGEUL_GATE_STRIDE`(기본 10, 조사 D2-1과 같은 간격)의 배수만.
//! 환경 변수: `BITGEUL_CORPUS_DIR`(없으면 testkit 문서로 틀만 돌리고 통과), `BITGEUL_CORPUS_SHARD`(`k/n`: 고른 문서 가운데
//! 차례 % n == k만), `BITGEUL_CORPUS_DOC_SECS`(문서 하나 시간 한도, 기본 300초), `BITGEUL_GATE_MAX_PAGES`(이 쪽 수를
//! 넘는 문서는 "큰 문서"로 건너뜀, 기본 0 = 없음), `BITGEUL_GATE_FRESH`(`1`이면 연산마다 문서를 새로 연다. 기본은 되돌린
//! 뒤 저장이 받은 바이트와 같으면 그 문서를 이어 쓴다).
//! `BITGEUL_GATE_ONLY`(쉼표로 나눈 형식별 정렬 순번 목록)가 있으면 간격·나눔보다 앞서 그 순번의 문서만 돈다. 이때는 받음 수
//! 문턱을 보지 않는다.
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 형식과 순번, 숫자만 찍는다. 저장본은 메모리에서만 다룬다.
//!
//! 대상: 표 명령 잠금 질문(`Need::Whole`)이 열린 첫 최상위 표. 새 표만 표와 상관없이, 통째로 열린 첫 최상위 문단
//! (글도 컨트롤도 없는 문단이 있으면 그것)의 글 처음.
//! 연산(하나씩 따로): 줄 넣기(맨 아래 줄 아래), 줄 지우기(맨 아래 줄), 칸 넣기(맨 오른쪽 칸 오른쪽), 합치기(이웃한 두 칸),
//! 새 표(2×2), 표 지우기, 배경(첫 칸), 금 옮기기(첫 세로 금 300HU), 테두리 All(표 전체), 나누기(안 합친 첫 칸을 1줄 2칸).
//! 세로 맞춤(표 전체를 아래로), 칸 여백(첫 칸의 왼쪽만 1.5mm), 제목 줄(맨 위 줄. 이미 제목이면 없애기), 줄 높이(가운데 줄을 10mm로),
//! 높이·너비 같게(표 전체).
//! 배경·금 옮기기·나누기·세로 맞춤은 바뀐 것이 없거나 `TABLE_TOO_NARROW`면 다른 값(다른 색, 반대쪽, 2줄 1칸, 위로)으로 한 번 더 한다.
//!
//! 결과: 받음 / 건너뜀(까닭) / 바뀜 없음 / 편집 거절(오류 code) / 저장 거절(`PreserveError` 갈래) / 검증 거절
//! (`VerifyFailure` 갈래) / 그 밖. 연산마다 그 뒤 되돌리고 저장한 것을 "되돌린 뒤 저장"으로 따로 센다(같음/다름/거절).
//!
//! 기준(어기면 실패): ① 저장 ok면 verify를 통과했고 받은 바이트는 그대로다. ② 저장이 거절되면 문서(글·표 지도)는
//! 그대로이고 되돌리기가 된다. ③ 패닉 0. ④ 받은 것은 모두 되돌린 뒤 저장이 받은 바이트와 같다. 받지 못한 연산의
//! 되돌린 뒤 저장이 다르면 순번과 함께 찍기만 한다.
//! 문턱(어기면 실패): 받음 수 ≥ 조사 D2-2 값(`GOAL_*`). 나누지 않고 쪽 수 한도 없이 간격 10(조사와 같은 표본)이나
//! 간격 1(전부)로 돌렸을 때만 본다. 칸 넣기는 계획이 막는 `TABLE_TOO_NARROW`를 받음과 함께 센다(`gate` 주석).
//! 테두리·나누기와 그 뒤 연산은 잰 값만 찍는다. 되돌린 뒤 저장이 다르면 그 문서를 고치지 않고 저장한 것과도 견줘 따로 적는다
//! (고치지 않고 저장해도 받은 바이트가 아닌 문서가 있다. 그래도 기준 ④ 어김으로 센다).
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bitgeul_core::engine::history::snapshot_cap;
use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::preserve::records::cfb_streams;
use bitgeul_core::preserve::{
    merge, table_walk, text_walk, verify, verify_units, MergeReport, Need, PreserveError, PreserveOptions, TableMap,
    VerifyFailure,
};
use bitgeul_core::protocol::{BorderKind, CellAlign, CellPad, CellAt, CellRange, DocFormat, EditCmd, EqualAxis, PicRef, TableRef, TextPos};
use bitgeul_core::session::WORKER_STACK_BYTES;
use bitgeul_core::testkit::{big_table_fixture, paged_table_fixture, hwp_fixture, hwpx_fixture, locked_table_fixture, table_fixture2};
use rhwp::model::control::Control;
use rhwp::model::table::{Cell, Table};
use rhwp::DocumentCore;
use sha2::{Digest, Sha256};

const OPS: [&str; 16] = [
    "줄 넣기", "줄 지우기", "칸 넣기", "합치기", "새 표", "표 지우기", "배경", "금 옮기기", "테두리 All", "나누기", "세로 맞춤",
    "칸 여백", "제목 줄", "줄 높이", "높이 같게", "너비 같게",
];
const ROW_HU: u32 = 2835;
const MOVE_HU: i32 = 300;
const PAD_HU: u16 = 425;
const FILL_A: &str = "#fff2cc";
const FILL_B: &str = "#ddebf7";

/// 받음 수 문턱(조사 D2-2, 간격 10. 문서 수 hwp 99·hwpx 105). hwpx는 연결 목록 참조를 세지 않는 완화판 값이다.
/// 조사 때 hwpx 배경은 모두 `HeaderChanged`(57)였고 새 표는 27이 `HeaderChanged`였다. T9 뒤에 줄었는지는 잰 값으로 본다.
const GOAL_HWP: &[(&str, usize)] = &[
    ("줄 넣기", 60),
    ("줄 지우기", 37),
    ("칸 넣기", 59),
    ("합치기", 30),
    ("새 표", 96),
    ("표 지우기", 59),
    ("배경", 60),
    ("금 옮기기", 33),
];
const GOAL_HWPX: &[(&str, usize)] = &[
    ("줄 넣기", 57),
    ("줄 지우기", 33),
    ("칸 넣기", 57),
    ("합치기", 35),
    ("새 표", 78),
    ("표 지우기", 57),
    ("배경", 0),
    ("금 옮기기", 35),
];
/// 조사 D2-2 때 hwpx `HeaderChanged` 수(배경, 새 표).
const HWPX_HEADER_CHANGED_BEFORE: &[(&str, usize)] = &[("배경", 57), ("새 표", 27)];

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
    env_usize("BITGEUL_GATE_STRIDE").unwrap_or(10).max(1)
}

fn max_pages() -> u32 {
    env_usize("BITGEUL_GATE_MAX_PAGES").unwrap_or(0) as u32
}

fn fresh_each() -> bool {
    std::env::var("BITGEUL_GATE_FRESH").is_ok_and(|v| v == "1")
}

/// `BITGEUL_GATE_ONLY`: 쉼표로 나눈 순번 목록(없거나 비면 `None`).
fn only() -> Option<Vec<usize>> {
    let v = std::env::var("BITGEUL_GATE_ONLY").ok()?;
    let list: Vec<usize> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    (!list.is_empty()).then_some(list)
}

/// 고른 문서: (형식별 정렬 순번, 경로).
fn sampled(dir: &Path, ext: &str) -> Vec<(usize, PathBuf)> {
    let mut files = Vec::new();
    collect(dir, ext, &mut files);
    files.sort();
    if let Some(list) = only() {
        let mut files: Vec<Option<PathBuf>> = files.into_iter().map(Some).collect();
        return list.into_iter().filter_map(|i| files.get_mut(i)?.take().map(|p| (i, p))).collect();
    }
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
    /// 그 문서에 그 연산을 할 자리가 없음(열린 표 없음, 줄 하나, 이웃 칸 없음, 칸 하나 등).
    Skip(String),
    /// 명령이 아무것도 바꾸지 않음(이미 그 값).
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
            Outcome::Ok => "받음".into(),
            Outcome::Skip(w) => format!("건너뜀({w})"),
            Outcome::Unchanged => "바뀜 없음".into(),
            Outcome::EditRejected(c) => format!("편집 {c}"),
            Outcome::Merge(w) => format!("저장 {w}"),
            Outcome::Verify(w) => format!("검증 {w}"),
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
    /// 저장 ok인데 받은 바이트와 다름.
    Diff,
    /// 받은 바이트와 다르지만 고치지 않고 저장한 것과는 같음(그 문서는 고치지 않고 저장해도 받은 바이트가 아니다).
    /// 기준 ④는 여전히 어김이다. 표 명령 탓인지 아닌지 가르려고 따로 센다.
    DiffAsUnedited,
    Rejected(String),
    /// 되돌리기 자체가 안 됨.
    UndoFailed(String),
}

impl Revert {
    fn key(&self) -> String {
        match self {
            Revert::None => "-".into(),
            Revert::Same => "같음".into(),
            Revert::Diff => "다름".into(),
            Revert::DiffAsUnedited => "다름(고치지 않은 저장과 같음)".into(),
            Revert::Rejected(w) => format!("거절 {w}"),
            Revert::UndoFailed(w) => format!("되돌리기 안 됨 {w}"),
        }
    }
}

struct Row {
    op: &'static str,
    outcome: Outcome,
    revert: Revert,
    /// 명령 하나의 `apply` 시간(ms). 명령을 하지 않았으면 0.
    edit_ms: f64,
    /// 받은 것만: 엔진이 고른 되돌리기("사본"/"조각"), 병합이 R1에서 쓴 단위 수, 출력 DocInfo가 O와 다른가.
    /// 줄·표 지우기는 문단 수가 그대로라 "사본"이면 DocInfo가 바뀐 것이다(계획 "지시와 다르게 정한 것" 5).
    detail: Option<(&'static str, u32, bool)>,
}

#[derive(Default)]
struct DocResult {
    skipped: Option<String>,
    rows: Vec<Row>,
    reopened: usize,
    /// 최상위 표 수와 그 가운데 열린 것(조사 D2-4와 같은 셈).
    tables: usize,
    tables_open: usize,
    /// 고른 표(시험이 본다).
    picked: Option<TableRef>,
    /// 고치지 않고 저장해도 받은 바이트와 다른 문서.
    unedited_differs: bool,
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
fn save(e: &mut DocEngine) -> Result<(Vec<u8>, MergeReport), Outcome> {
    let snap = e.export_for_save().map_err(|err| Outcome::Other(format!("내보내기 {:?}", err.code)))?;
    let (out, report) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default())
        .map_err(|err| Outcome::Merge(merge_why(&err)))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|f| Outcome::Verify(verify_why(&f)))?;
    let r = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|f| Outcome::Verify(verify_why(&f)))?;
    if r.page_count != r.r1_page_count {
        return Err(Outcome::Violation("검증 ok인데 쪽 수 다름".into()));
    }
    Ok((out, report))
}

/// 되돌린 뒤 저장: 병합본이 받은 바이트와 같으면 같음, 다르면 검증까지 해 본다. `unedited`는 그 문서를 고치지 않고
/// 저장한 병합본(받은 바이트와 다를 때만).
fn save_reverted(e: &mut DocEngine, o: &[u8], unedited: Option<&[u8]>) -> Revert {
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
    if unedited == Some(out.as_slice()) {
        return Revert::DiffAsUnedited;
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

fn t_at(section: usize, para: usize, control: usize) -> TableRef {
    PicRef { section: section as u32, para: para as u32, cell: Vec::new(), control: control as u32 }
}

/// 최상위 표 `r`의 모형.
fn model<'a>(e: &'a DocEngine, r: &TableRef) -> Option<&'a Table> {
    let p = e.core_for_test().document().sections.get(r.section as usize)?.paragraphs.get(r.para as usize)?;
    match p.controls.get(r.control as usize) {
        Some(Control::Table(t)) => Some(t),
        _ => None,
    }
}

/// 문서 차례로 본 최상위 표 가운데 열린 첫 표와 (최상위 표 수, 열린 표 수).
fn first_open_table(e: &mut DocEngine) -> (Option<TableRef>, usize, usize) {
    let mut all = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            for (ci, c) in para.controls.iter().enumerate() {
                if matches!(c, Control::Table(_)) {
                    all.push(t_at(s, p, ci));
                }
            }
        }
    }
    let total = all.len();
    let open: Vec<TableRef> = all.into_iter().filter(|t| !e.picture_locked_for_test(t).unwrap_or(true)).collect();
    let n = open.len();
    (open.into_iter().next(), total, n)
}

/// 새 표 자리: 통째로 열린 최상위 문단 가운데 글도 컨트롤도 없는 첫 문단, 없으면 열린 첫 문단. 글 처음.
fn create_spot(e: &mut DocEngine) -> Option<TextPos> {
    let mut empty = Vec::new();
    let mut any = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let at = TextPos { section: s as u32, para: p as u32, offset: 0, cell: Vec::new() };
            if para.text.is_empty() && para.controls.is_empty() {
                empty.push(at.clone());
            }
            any.push(at);
        }
    }
    let mut pick = |cands: Vec<TextPos>| {
        cands.into_iter().find(|at| !e.pos_need_locked_for_test(at, Need::Whole).unwrap_or(true))
    };
    match pick(empty) {
        Some(at) => Some(at),
        None => pick(any),
    }
}

/// 칸이 덮는 마지막 줄·칸. 바깥 바이트의 걸침이 0이어도 넘치지 않게 1로 본다.
fn last(start: u16, span: u16) -> u16 {
    start.saturating_add(span.max(1) - 1)
}

/// 이웃한 두 칸을 덮는 네모(가로 이웃 먼저, 없으면 세로 이웃).
fn neighbor_range(t: &Table) -> Option<CellRange> {
    let side = t.cells.iter().find_map(|a| {
        t.cells
            .iter()
            .find(|b| b.row == a.row && b.row_span == a.row_span && b.col == a.col.saturating_add(a.col_span))
            .map(|b| CellRange { top: a.row, left: a.col, bottom: last(a.row, a.row_span), right: last(b.col, b.col_span) })
    });
    side.or_else(|| {
        t.cells.iter().find_map(|a| {
            t.cells
                .iter()
                .find(|b| b.col == a.col && b.col_span == a.col_span && b.row == a.row.saturating_add(a.row_span))
                .map(|b| CellRange { top: a.row, left: a.col, bottom: last(b.row, b.row_span), right: last(a.col, a.col_span) })
        })
    })
}

fn has_alt(op: &str) -> bool {
    matches!(op, "배경" | "금 옮기기" | "나누기" | "세로 맞춤")
}

fn cell_range(c: &Cell) -> CellRange {
    CellRange { top: c.row, left: c.col, bottom: last(c.row, c.row_span), right: last(c.col, c.col_span) }
}

/// 연산 하나의 명령. 할 자리가 없으면 Err(까닭). `alt`면 다른 값(다른 색, 반대쪽, 2줄 1칸, 위로).
fn command(e: &DocEngine, op: &str, table: Option<&TableRef>, spot: Option<&TextPos>, alt: bool) -> Result<EditCmd, &'static str> {
    if op == "새 표" {
        let at = spot.ok_or("열린 문단 없음")?.clone();
        return Ok(EditCmd::TableCreate { at, rows: 2, cols: 2 });
    }
    let r = table.ok_or("열린 표 없음")?;
    let t = model(e, r).ok_or("표를 못 찾음")?;
    let (rows, cols) = (t.row_count, t.col_count);
    if rows == 0 || cols == 0 || t.cells.is_empty() {
        return Err("빈 표");
    }
    let table = r.clone();
    let whole = CellRange { top: 0, left: 0, bottom: rows - 1, right: cols - 1 };
    Ok(match op {
        "줄 넣기" => EditCmd::TableInsertRow { table, row: rows - 1, below: true },
        "줄 지우기" if rows < 2 => return Err("줄 하나"),
        "줄 지우기" => EditCmd::TableDeleteRows { table, top: rows - 1, bottom: rows - 1 },
        "칸 넣기" => EditCmd::TableInsertCol { table, col: cols - 1, right: true },
        "합치기" => EditCmd::TableMerge { table, range: neighbor_range(t).ok_or("이웃 칸 없음")? },
        "표 지우기" => EditCmd::TableDelete { table },
        "배경" => {
            let c = t.cells.iter().min_by_key(|c| (c.row, c.col)).ok_or("빈 표")?;
            EditCmd::TableFill { table, range: cell_range(c), color: Some(if alt { FILL_B } else { FILL_A }.into()) }
        }
        "칸 여백" => {
            let c = t.cells.iter().min_by_key(|c| (c.row, c.col)).ok_or("빈 표")?;
            EditCmd::TablePad { table, range: cell_range(c), pad: CellPad { left: Some(PAD_HU), ..CellPad::default() } }
        }
        "제목 줄" if rows < 2 => return Err("줄 하나"),
        "제목 줄" => EditCmd::TableTitle { table, rows: u16::from(!t.repeat_header || t.leading_header_rows().is_empty()) },
        "줄 높이" => EditCmd::TableRowHeight { table, top: rows / 2, bottom: rows / 2, height: ROW_HU },
        "높이 같게" if rows < 2 => return Err("줄 하나"),
        "높이 같게" => EditCmd::TableEqualize { table, range: whole, axis: EqualAxis::Height },
        "너비 같게" if cols < 2 => return Err("칸 하나"),
        "너비 같게" => EditCmd::TableEqualize { table, range: whole, axis: EqualAxis::Width },
        "금 옮기기" if cols < 2 => return Err("칸 하나"),
        "금 옮기기" => EditCmd::TableMoveLine { table, line: 1, delta: if alt { -MOVE_HU } else { MOVE_HU } },
        "테두리 All" => EditCmd::TableBorder { table, range: whole, kind: BorderKind::All, line: None },
        "세로 맞춤" => EditCmd::TableAlign { table, range: whole, align: if alt { CellAlign::Top } else { CellAlign::Bottom } },
        "나누기" => {
            let c = t.cells.iter().find(|c| c.row_span == 1 && c.col_span == 1).ok_or("안 합친 칸 없음")?;
            let into = if alt { [2, 1] } else { [1, 2] };
            EditCmd::TableSplit { table, at: CellAt { row: c.row, col: c.col }, into: Some(into) }
        }
        _ => return Err("모르는 연산"),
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

/// 지금 문서의 글과 표 지도(기준 ② 견주기).
fn state(e: &DocEngine) -> (Vec<String>, Vec<TableMap>) {
    (text_walk(e.core_for_test()), table_walk(e.core_for_test()))
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

type Tried = (Outcome, Revert, f64, Option<(&'static str, u32, bool)>);

fn attempt(e: &mut DocEngine, o: &[u8], unedited: Option<&[u8]>, cmd: &EditCmd, tick: &mut u64) -> Tried {
    let rev0 = e.revision();
    let before_cmd = state(e);
    *tick += 10_000;
    let t = Instant::now();
    let applied = e.apply(std::slice::from_ref(cmd), *tick);
    let edit_ms = ms(t);
    // 거절했거나 바뀐 것이 없다는 명령은 문서(글·표 지도)를 그대로 둬야 한다. 아니면 문서를 이어 쓰는 다음 연산이 더럽혀진다.
    let untouched = |e: &DocEngine| state(e) == before_cmd;
    if let Err(err) = applied {
        if !untouched(e) {
            return (Outcome::Violation(format!("편집 거절 {:?} 뒤 문서 바뀜", err.code)), Revert::None, edit_ms, None);
        }
        return (Outcome::EditRejected(format!("{:?}", err.code)), Revert::None, edit_ms, None);
    }
    if e.revision() == rev0 {
        if !untouched(e) {
            return (Outcome::Violation("수정 번호 그대로인데 문서 바뀜".into()), Revert::None, edit_ms, None);
        }
        return (Outcome::Unchanged, Revert::None, edit_ms, None);
    }
    let undo_kind = match e.last_applied_for_test().first().map(|x| &x.undo) {
        Some(UndoView::Snapshot) => "사본",
        Some(UndoView::Fragment { .. }) => "조각",
        _ => "그 밖",
    };
    let before = state(e);
    let mut detail = None;
    let outcome = match save(e) {
        Ok((_, rep)) => {
            detail = Some((undo_kind, rep.rewritten, !rep.docinfo_original));
            Outcome::Ok
        }
        // ② 저장 거절 뒤 문서 그대로.
        Err(_) if state(e) != before => Outcome::Violation("거절 뒤 문서 바뀜".into()),
        Err(why) => why,
    };
    *tick += 10_000;
    let revert = match e.undo(*tick) {
        Ok(Some(_)) => save_reverted(e, o, unedited),
        Ok(None) => Revert::UndoFailed("되돌릴 것 없음".into()),
        Err(err) => Revert::UndoFailed(format!("{:?}", err.code)),
    };
    // ② 거절 뒤 되돌리기가 안 됨.
    let outcome = match (&outcome, &revert) {
        (Outcome::Merge(_) | Outcome::Verify(_) | Outcome::Other(_), Revert::UndoFailed(w)) => {
            Outcome::Violation(format!("거절 뒤 되돌리기 안 됨 {w}"))
        }
        _ => outcome,
    };
    (outcome, revert, edit_ms, detail)
}

/// 연산 하나: 첫 값으로 바뀐 것이 없거나 칸이 너무 좁아지면 다른 값으로 한 번 더.
fn run_op(
    e: &mut DocEngine,
    o: &[u8],
    unedited: Option<&[u8]>,
    op: &str,
    table: Option<&TableRef>,
    spot: Option<&TextPos>,
    tick: &mut u64,
) -> Tried {
    let cmd = match command(e, op, table, spot, false) {
        Ok(c) => c,
        Err(why) => return (Outcome::Skip(why.into()), Revert::None, 0.0, None),
    };
    let first = attempt(e, o, unedited, &cmd, tick);
    let retry = match &first.0 {
        Outcome::Unchanged => true,
        Outcome::EditRejected(c) => c == "TableTooNarrow",
        _ => false,
    };
    if !(retry && has_alt(op)) {
        return first;
    }
    match command(e, op, table, spot, true) {
        Ok(cmd) => attempt(e, o, unedited, &cmd, tick),
        Err(_) => first,
    }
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
    let (table, total, open) = first_open_table(&mut first);
    (r.tables, r.tables_open) = (total, open);
    let spot = create_spot(&mut first);
    r.picked = table.clone();
    // 고치지 않고 저장한 병합본이 받은 바이트와 다른 문서(새로 연 엔진으로 본다). 그런 문서의 기준 ④ 어김을 가른다.
    let unedited = open_editable(o).ok().and_then(|mut e| {
        let snap = e.export_for_save().ok()?;
        let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).ok()?;
        (out != o).then_some(out)
    });
    r.unedited_differs = unedited.is_some();
    let fresh = fresh_each();
    let mut cur = Some(first);
    let mut tick = 0u64;
    for op in OPS {
        let mut eng = match cur.take() {
            Some(x) => x,
            None => {
                r.reopened += 1;
                match open_editable(o) {
                    Ok(x) => x,
                    Err(why) => {
                        r.rows.push(Row { op, outcome: Outcome::Other(why), revert: Revert::None, edit_ms: 0.0, detail: None });
                        continue;
                    }
                }
            }
        };
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_op(&mut eng, o, unedited.as_deref(), op, table.as_ref(), spot.as_ref(), &mut tick)
        }));
        let (outcome, revert, edit_ms, detail) = res.unwrap_or((Outcome::Violation("패닉".into()), Revert::None, 0.0, None));
        // 되돌린 뒤 받은 바이트로 돌아오지 않았으면(또는 패닉) 다음 연산은 새로 연 문서에서.
        if !fresh && matches!(revert, Revert::Same | Revert::None) && !matches!(outcome, Outcome::Violation(_)) {
            cur = Some(eng);
        }
        r.rows.push(Row { op, outcome, revert, edit_ms, detail });
    }
    let after: [u8; 32] = Sha256::digest(o).into();
    if after != digest {
        let outcome = Outcome::Violation("받은 바이트 바뀜".into());
        r.rows.push(Row { op: "받은 바이트", outcome, revert: Revert::None, edit_ms: 0.0, detail: None });
    }
    r
}

// ---- 요약 ----

type Counts = BTreeMap<&'static str, BTreeMap<String, usize>>;

#[derive(Default)]
struct Summary {
    seen: usize,
    skipped: BTreeMap<String, usize>,
    timeouts: Vec<String>,
    reopened: usize,
    tables: usize,
    tables_open: usize,
    /// 연산 → 결과 → 수.
    per: Counts,
    revert: Counts,
    /// 연산 → 받은 것 가운데 되돌린 뒤 저장이 받은 바이트와 같은 수.
    same_of_ok: BTreeMap<&'static str, usize>,
    /// 연산 → 명령 시간(ms, 명령을 한 것만).
    edit_ms: BTreeMap<&'static str, Vec<f64>>,
    /// 받은 것만: 연산 → 되돌리기 갈래 수, R1에서 쓴 단위 수의 분포, 출력 DocInfo가 O와 다른 수.
    undo_kind: Counts,
    rewritten: BTreeMap<&'static str, BTreeMap<u32, usize>>,
    docinfo_changed: BTreeMap<&'static str, usize>,
    violations: Vec<String>,
    /// 고치지 않고 저장해도 받은 바이트와 다른 문서(순번).
    unedited_differs: Vec<String>,
    /// 받지 못한 연산인데 되돌린 뒤 저장이 받은 바이트로 돌아오지 않음(찍기만 한다).
    notes: Vec<String>,
}

fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    if s.is_empty() {
        0.0
    } else {
        s[s.len() / 2]
    }
}

fn max_of(v: &[f64]) -> f64 {
    v.iter().copied().fold(0.0, f64::max)
}

/// 문서 하나의 결과를 요약에 더한다. 기계용 줄(`ROW`)도 찍는다.
fn tally(sum: &mut Summary, ext: &str, i: usize, r: &DocResult) {
    let label = format!("{ext}#{i}");
    sum.reopened += r.reopened;
    sum.tables += r.tables;
    sum.tables_open += r.tables_open;
    if r.unedited_differs {
        sum.unedited_differs.push(label.clone());
    }
    for row in &r.rows {
        let k = row.outcome.key();
        *sum.per.entry(row.op).or_default().entry(k.clone()).or_default() += 1;
        *sum.revert.entry(row.op).or_default().entry(row.revert.key()).or_default() += 1;
        if row.edit_ms > 0.0 {
            sum.edit_ms.entry(row.op).or_default().push(row.edit_ms);
        }
        let mut more = String::new();
        if let Some((kind, rw, di)) = row.detail {
            *sum.undo_kind.entry(row.op).or_default().entry(kind.into()).or_default() += 1;
            *sum.rewritten.entry(row.op).or_default().entry(rw).or_default() += 1;
            if di {
                *sum.docinfo_changed.entry(row.op).or_default() += 1;
            }
            more = format!("\t{kind}\t단위 {rw}\tDocInfo {}", if di { "다름" } else { "같음" });
        }
        // 기계용 줄: 형식, 순번, 연산, 결과, 되돌린 뒤, 명령 시간(받은 것은 되돌리기 갈래, R1에서 쓴 단위 수, DocInfo).
        eprintln!("ROW\t{ext}\t{i}\t{}\t{k}\t{}\t{:.1}{more}", row.op, row.revert.key(), row.edit_ms);
        match (&row.outcome, &row.revert) {
            (Outcome::Violation(w), _) => sum.violations.push(format!("{label} {}: {w}", row.op)),
            (Outcome::Ok, Revert::Same) => *sum.same_of_ok.entry(row.op).or_default() += 1,
            // ④ 받은 것은 되돌린 뒤 저장이 받은 바이트와 같아야 한다.
            (Outcome::Ok, rv) => sum.violations.push(format!("{label} {}: 받았는데 되돌린 뒤 저장 {}", row.op, rv.key())),
            (_, Revert::None | Revert::Same) => {}
            (_, rv) => sum.notes.push(format!("{label} {} {k}: 되돌린 뒤 저장 {}", row.op, rv.key())),
        }
    }
}

fn print_summary(ext: &str, sum: &Summary, secs: u64) {
    eprintln!("==== {ext} 요약 ({secs}초) ====");
    eprintln!(
        "돌린 문서 {}, 건너뜀 {:?}, 시간 넘김 {:?}, 새로 열기 {}, 최상위 표 {}(열린 것 {})",
        sum.seen, sum.skipped, sum.timeouts, sum.reopened, sum.tables, sum.tables_open
    );
    for op in OPS {
        let Some(m) = sum.per.get(op) else { continue };
        let got = ok_count(sum, op);
        let same = sum.same_of_ok.get(op).copied().unwrap_or(0);
        let t = sum.edit_ms.get(op).map(Vec::as_slice).unwrap_or(&[]);
        eprintln!(
            "  {op}: {m:?} | 받은 {got} 가운데 되돌린 뒤 같음 {same} | 되돌린 뒤 {:?} | 명령 {}건 중앙값 {:.1}ms 최대 {:.1}ms",
            sum.revert.get(op),
            t.len(),
            median(t),
            max_of(t)
        );
        if got > 0 {
            eprintln!(
                "    받은 것: 되돌리기 {:?} | R1에서 쓴 단위 수 {:?} | 출력 DocInfo가 O와 다름 {}",
                sum.undo_kind.get(op),
                sum.rewritten.get(op),
                sum.docinfo_changed.get(op).copied().unwrap_or(0)
            );
        }
    }
}

fn ok_count(sum: &Summary, op: &str) -> usize {
    sum.per.get(op).and_then(|m| m.get("받음").copied()).unwrap_or(0)
}

fn run_format(dir: &Path, ext: &'static str) -> Summary {
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let docs = sampled(dir, ext);
    eprintln!(
        "{ext}: 고른 문서 {}개(간격 {}, 나눔 {:?}, 고른 순번 {:?}, 연산마다 새로 열기 {})",
        docs.len(),
        stride(),
        shard(),
        only(),
        fresh_each()
    );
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
        if let Some(why) = &r.skipped {
            eprintln!("{label}: 건너뜀({why})");
            *sum.skipped.entry(why.clone()).or_default() += 1;
            continue;
        }
        eprintln!("{label} {}ms 새로 열기 {} 최상위 표 {}(열린 것 {})", t.elapsed().as_millis(), r.reopened, r.tables, r.tables_open);
        tally(&mut sum, ext, i, &r);
    }
    print_summary(ext, &sum, started.elapsed().as_secs());
    sum
}

/// 표본 관문 하나(형식 하나). 표본이 없으면 testkit 문서로 틀만 돌린다.
fn gate(ext: &'static str, goal: &[(&str, usize)]) {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 표본 관문은 건너뛰고 testkit 문서로 틀만 돌린다(받음 수 문턱은 보지 않음)");
        body_on_testkit(ext == "hwpx");
        return;
    };
    // 문턱은 나누지 않고 쪽 수 한도 없이, 조사와 같은 간격 10이나 전부(간격 1)를 돌렸을 때만 본다.
    let full = only().is_none() && shard().is_none() && max_pages() == 0 && matches!(stride(), 1 | 10);
    let sum = run_format(Path::new(&dir), ext);
    let mut below = Vec::new();
    for (op, g) in goal {
        // 칸 넣기: 조사는 rhwp만 불러 놓일 자리보다 넓은 표도 받았다. 제품은 그때 모든 칸을 같은 비율로 줄이고 칸이
        // 너무 좁아지면 `TABLE_TOO_NARROW`로 막는다(계획 Global Constraints, Task 5). 그 거절은 조사 때 받은 문서이므로
        // 문턱에서는 받음과 함께 센다(따로 찍는다). 다른 편집 거절은 세지 않는다.
        let narrow = if *op == "칸 넣기" {
            sum.per.get(op).and_then(|m| m.get("편집 TableTooNarrow").copied()).unwrap_or(0)
        } else {
            0
        };
        let got = ok_count(&sum, op) + narrow;
        let note = if got < *g { " (문턱 못 미침)" } else { "" };
        let by = if narrow > 0 { format!(" (받음 {} + 계획이 막는 TableTooNarrow {narrow})", got - narrow) } else { String::new() };
        eprintln!("문턱 {ext} {op}: 조사 값 {g} / 잰 값 {got}{by}{note}");
        if full && got < *g {
            below.push(format!("{ext} {op}: {got} < {g}"));
        }
    }
    for op in ["테두리 All", "나누기"] {
        eprintln!("잰 값 {ext} {op}: 받음 {}", ok_count(&sum, op));
    }
    if ext == "hwpx" {
        for (op, was) in HWPX_HEADER_CHANGED_BEFORE {
            let now = sum.per.get(op).and_then(|m| m.get("저장 HeaderChanged").copied()).unwrap_or(0);
            eprintln!("hwpx {op} HeaderChanged: 조사 때 {was} / 지금 {now}");
        }
    }
    if !full {
        eprintln!("문턱: 고른 순번·나눔·쪽 수 한도가 있거나 간격이 1·10이 아니라 받음 수 문턱은 보지 않음");
    }
    eprintln!("고치지 않고 저장해도 받은 바이트와 다른 문서 {}건 {:?}", sum.unedited_differs.len(), sum.unedited_differs);
    // 시간을 넘긴 문서는 결과에 들지 않는다(받음 수가 그만큼 준다). 실패로 치지는 않지만 끝에 한 번 더 찍는다.
    eprintln!("시간 넘김 {}건 {:?}", sum.timeouts.len(), sum.timeouts);
    eprintln!("받지 못한 연산의 되돌린 뒤 저장이 받은 바이트로 돌아오지 않음 {}건", sum.notes.len());
    for n in &sum.notes {
        eprintln!("알림 {n}");
    }
    for v in &sum.violations {
        eprintln!("기준 어김 {v}");
    }
    assert!(sum.violations.is_empty(), "기준 어김 {}건", sum.violations.len());
    assert!(below.is_empty(), "받음 수가 조사 값보다 적음: {below:?}");
}

#[test]
#[ignore = "표 관문(hwp): BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn gate_table_ops_hwp() {
    gate("hwp", GOAL_HWP);
}

#[test]
#[ignore = "표 관문(hwpx): BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn gate_table_ops_hwpx() {
    gate("hwpx", GOAL_HWPX);
}

/// 받은 hwp에 rhwp 줄 배치 표지 스트림(`/RhwpLineSegTags`)이 있는 문서의 순번만 찍는다(저장 고침이 영향을 주는 문서).
/// `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test table_gate list_tagged_hwp -- --ignored --nocapture`
#[test]
#[ignore = "표지 있는 hwp 순번 찍기: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn list_tagged_hwp() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else {
        eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀");
        return;
    };
    let mut files = Vec::new();
    collect(Path::new(&dir), "hwp", &mut files);
    files.sort();
    let (mut tagged, mut unreadable) = (Vec::new(), 0usize);
    for (i, p) in files.iter().enumerate() {
        match std::fs::read(p).ok().and_then(|b| cfb_streams(&b).ok()) {
            Some(s) if s.contains_key("/RhwpLineSegTags") => tagged.push(i),
            Some(_) => {}
            None => unreadable += 1,
        }
    }
    eprintln!("hwp {}개 중 표지 있음 {}개, 스트림 읽기 실패 {}개", files.len(), tagged.len(), unreadable);
    let list: Vec<String> = tagged.iter().map(|i| i.to_string()).collect();
    eprintln!("표지 있는 순번: {}", list.join(","));
}

// ---- testkit으로 틀 돌리기 ----

fn find<'a>(r: &'a DocResult, op: &str) -> &'a Row {
    r.rows.iter().find(|x| x.op == op).unwrap_or_else(|| panic!("{op} 줄 없음"))
}

/// testkit 문서 하나를 관문 몸통에 넣고 요약까지 찍는다. 기준 어김이 없어야 한다.
fn run_testkit(name: &str, ext: &'static str, o: &[u8], sum: &mut Summary, i: usize) -> DocResult {
    let r = run_doc(o);
    assert!(r.skipped.is_none(), "{name}: 건너뜀 {:?}", r.skipped);
    assert_eq!(r.rows.len(), OPS.len(), "{name}: 연산마다 한 줄");
    eprintln!("{name}: {ext}#{i} 최상위 표 {}(열린 것 {}), 고른 표 {:?}", r.tables, r.tables_open, r.picked);
    sum.seen += 1;
    tally(sum, ext, i, &r);
    for row in &r.rows {
        assert!(!matches!(row.outcome, Outcome::Violation(_)), "{name} {}: {:?}", row.op, row.outcome);
        if row.outcome == Outcome::Ok {
            assert_eq!(row.revert, Revert::Same, "{name} {}: 받은 것은 되돌린 뒤 저장이 받은 바이트와 같다", row.op);
        }
    }
    r
}

/// 관문 몸통을 testkit 문서 셋으로 돌린다: 표 시험 문서(합친 칸·칸 안 표), 잠긴 표가 앞에 있는 문서, 표 없는 문서.
fn body_on_testkit(hwpx: bool) {
    let ext = if hwpx { "hwpx" } else { "hwp" };
    let started = Instant::now();
    let mut sum = Summary::default();

    // 표 시험 문서: 첫 열린 최상위 표는 구역 첫 문단의 2×2 표(컨트롤 2). 조사의 연산 여덟을 모두 받는다.
    let r = run_testkit("table_fixture2", ext, &table_fixture2(hwpx), &mut sum, 0);
    assert_eq!(r.picked, Some(t_at(0, 0, 2)), "hwpx={hwpx}: 문서 차례로 첫 표");
    assert_eq!((r.tables, r.tables_open), (3, 3), "hwpx={hwpx}: 최상위 표 셋 모두 열림");
    for op in &OPS[..8] {
        assert_eq!(find(&r, op).outcome, Outcome::Ok, "hwpx={hwpx} table_fixture2 {op}");
    }

    // 잠긴 표 문서: 문단 1(Inner)·문단 3(잠김)의 표를 지나 문단 5의 표를 고른다.
    let r = run_testkit("locked_table_fixture", ext, &locked_table_fixture(hwpx), &mut sum, 1);
    assert_eq!(r.picked, Some(t_at(0, 5, 0)), "hwpx={hwpx}: 잠긴 표를 건너뛴 첫 열린 표");
    assert_eq!((r.tables, r.tables_open), (3, 1), "hwpx={hwpx}: 최상위 표 셋 가운데 하나만 열림");
    assert_eq!(find(&r, "줄 넣기").outcome, Outcome::Ok, "hwpx={hwpx} locked_table_fixture 줄 넣기");

    // 표 없는 문서: 표 연산은 모두 건너뛰고 새 표만 한다.
    let plain = if hwpx { hwpx_fixture(1) } else { hwp_fixture(1) };
    let r = run_testkit("표 없는 문서", ext, &plain, &mut sum, 2);
    assert_eq!(r.picked, None);
    for row in &r.rows {
        if row.op == "새 표" {
            assert_eq!(row.outcome, Outcome::Ok, "hwpx={hwpx} 표 없는 문서 새 표");
        } else {
            assert_eq!(row.outcome, Outcome::Skip("열린 표 없음".into()), "hwpx={hwpx} 표 없는 문서 {}", row.op);
        }
    }

    print_summary(ext, &sum, started.elapsed().as_secs());
    assert!(sum.violations.is_empty(), "기준 어김 {:?}", sum.violations);
}

/// testkit 문서로 관문 몸통이 돈다(표본 없이도 컴파일·실행된다).
#[test]
fn table_gate_body_on_testkit() {
    let h = std::thread::Builder::new()
        .stack_size(WORKER_STACK_BYTES)
        .spawn(|| {
            for hwpx in [false, true] {
                body_on_testkit(hwpx);
            }
        })
        .expect("스레드");
    h.join().expect("틀 돌리기 실패");
}

#[test]
fn neighbor_range_prefers_side_by_side() {
    let e = DocEngine::open(&table_fixture2(false)).expect("열기");
    // 큰 4×4 표: (0,0)·(0,1)이 가로 이웃.
    let t = model(&e, &t_at(0, 2, 0)).expect("큰 표");
    assert_eq!(neighbor_range(t), Some(CellRange { top: 0, left: 0, bottom: 0, right: 1 }));
}

// ---- 시간·메모리 재기 ----

/// 큰 표 줄 수와 되풀이 수. 디버그 빌드는 틀이 도는지만 보므로 작게 한다(수치는 릴리스로만 잰다).
const BIG_ROWS: u16 = if cfg!(debug_assertions) { 60 } else { 300 };
const REPS: usize = if cfg!(debug_assertions) { 2 } else { 5 };
/// 계획 목표(300줄 표의 줄 넣기·지우기, ms): hwp 100, hwpx 150. 재서 적기만 하고 막지 않는다.
const ROW_GOAL_MS: [f64; 2] = [100.0, 150.0];

/// 이 프로세스의 지금 RSS(KiB). 리눅스만.
fn rss_kib() -> Option<i64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = s.lines().find(|l| l.starts_with("VmRSS:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

fn open_for_timing(o: &[u8]) -> Result<DocEngine, String> {
    let mut e = DocEngine::open(o).map_err(|err| format!("열기 {:?}", err.code))?;
    if !e.editability().editable {
        return Err(format!("보기 전용 {:?}", e.editability().reason));
    }
    e.ensure_base_for_test().map_err(|err| format!("기준 없음 {:?}", err.code))?;
    Ok(e)
}

/// testkit `BIG_ROWS`(릴리스 300)줄×10칸 표 문서에서 표 명령과 되돌리기 시간을 잰다(릴리스로 돌린다). 명령마다
/// 하기 → 되돌리기를 `REPS`번 되풀이해 첫 값·중앙값·최댓값을 찍는다.
fn timing(hwpx: bool, paged: bool) {
    let o = if paged { paged_table_fixture(hwpx, BIG_ROWS) } else { big_table_fixture(hwpx, BIG_ROWS) };
    eprintln!("TIME\t{}", if paged { "여러 쪽에 걸친 표(칸마다 저장된 줄)" } else { "한 쪽에 몰린 표" });
    let mid = BIG_ROWS / 2;
    let t = Instant::now();
    let mut e = DocEngine::open(&o).expect("열기");
    let t_open = ms(t);
    // 첫 고침이 만드는 병합 기준(R0')은 표 명령 시간이 아니므로 먼저 만든다.
    let t = Instant::now();
    e.ensure_base_for_test().expect("기준");
    let t_base = ms(t);
    eprintln!("TIME\thwpx={hwpx}\t문서 {}B, {}쪽\t열기 {t_open:.1}ms\t기준 만들기 {t_base:.1}ms", o.len(), e.page_count());
    let table = t_at(0, 1, 0);
    let all = CellRange { top: 0, left: 0, bottom: BIG_ROWS - 1, right: 9 };
    let cmds = [
        ("줄 넣기", EditCmd::TableInsertRow { table: table.clone(), row: mid, below: true }),
        ("줄 지우기", EditCmd::TableDeleteRows { table: table.clone(), top: mid, bottom: mid }),
        ("칸 넣기", EditCmd::TableInsertCol { table: table.clone(), col: 4, right: true }),
        ("배경 전체", EditCmd::TableFill { table: table.clone(), range: all, color: Some(FILL_A.into()) }),
        ("금 옮기기", EditCmd::TableMoveLine { table: table.clone(), line: 5, delta: -MOVE_HU }),
    ];
    let mut tick = 0u64;
    for (name, cmd) in &cmds {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let mut undo_kind = String::new();
        for _ in 0..REPS {
            tick += 10_000;
            let t = Instant::now();
            let r = e.apply(std::slice::from_ref(cmd), tick);
            a.push(ms(t));
            assert!(r.is_ok(), "hwpx={hwpx} {name}: {:?}", r.err().map(|x| x.code));
            undo_kind = match e.last_applied_for_test().first().map(|x| &x.undo) {
                Some(UndoView::Snapshot) => "사본".into(),
                Some(UndoView::Fragment { .. }) => "조각".into(),
                other => format!("{other:?}"),
            };
            tick += 10_000;
            let t = Instant::now();
            let u = e.undo(tick);
            b.push(ms(t));
            assert!(matches!(u, Ok(Some(_))), "hwpx={hwpx} {name} 되돌리기");
        }
        let goal = if matches!(*name, "줄 넣기" | "줄 지우기") {
            let g = ROW_GOAL_MS[usize::from(hwpx)];
            format!("\t목표 {g:.0}ms {}", if median(&a) <= g { "안" } else { "넘음" })
        } else {
            String::new()
        };
        eprintln!(
            "TIME\thwpx={hwpx}\t{name}\t하기 첫 {:.1} 중앙 {:.1} 최대 {:.1}ms\t되돌리기({undo_kind}) 첫 {:.1} 중앙 {:.1} 최대 {:.1}ms{goal}",
            a[0],
            median(&a),
            max_of(&a),
            b[0],
            median(&b),
            max_of(&b)
        );
    }
    raw_parts(hwpx, &o);
    // 줄 하나 넣은 뒤 저장(내보내기 + 병합 + 단위 검사 + 검증).
    tick += 10_000;
    e.apply(std::slice::from_ref(&cmds[0].1), tick).expect("줄 넣기");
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
        "TIME\thwpx={hwpx}\t줄 넣기 하나 뒤 저장\t합 {:.1}ms\t(내보내기 {t_export:.1}, 병합 {t_merge:.1}, 단위 검사 {t_units:.1}, 검증 {t_verify:.1})",
        t_export + t_merge + t_units + t_verify
    );
}

/// 엔진을 거치지 않고 rhwp만 불렀을 때의 시간(위 "줄 넣기"가 어디에 드는지 가늠한다): 묶음 안 줄 넣기(묶음 끝의 다시
/// 짜기 포함)와 문서 사본 잡기. 표 명령은 실행 전에 조각과 문서 사본을 둘 다 잡는다(`table::Guard`).
fn raw_parts(hwpx: bool, o: &[u8]) {
    let mut raw = DocumentCore::from_bytes(o).expect("rhwp 열기");
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for k in 0..REPS {
        let t = Instant::now();
        raw.begin_batch_native().expect("묶음 시작");
        raw.insert_table_row_native(0, 1, 0, BIG_ROWS / 2 + k as u16, true).expect("줄 넣기");
        raw.end_batch_native().expect("묶음 끝");
        a.push(ms(t));
        let t = Instant::now();
        let id = raw.save_snapshot_native();
        b.push(ms(t));
        raw.discard_snapshot_native(id);
    }
    eprintln!(
        "TIME\thwpx={hwpx}\trhwp만: 줄 넣기(묶음 시작~끝)\t첫 {:.1} 중앙 {:.1} 최대 {:.1}ms\t문서 사본 잡기 첫 {:.1} 중앙 {:.1} 최대 {:.1}ms",
        a[0],
        median(&a),
        max_of(&a),
        b[0],
        median(&b),
        max_of(&b)
    );
}

/// 문서 사본 크기: 사본으로 되돌리는 명령(새 색 배경, 테두리 정의가 는다)을 사본 상한(`snapshot_cap`)만큼 쌓고 RSS가
/// 는 양을 잰다. 사본 하나 ≈ 는 양 ÷ 든 사본 수, 어림(`weigh::copy_of`)과 견주는 정확한 값은 `tests/copy_weight.rs`가 잰다.
/// 열린 최상위 표가 없는 문서는 새 표를 넣어 그 표에 한다.
fn snapshot_cost(label: &str, o: &[u8]) -> Result<(), String> {
    let mut e = open_for_timing(o)?;
    let cap = snapshot_cap(o.len());
    let mut tick = 0u64;
    let (found, _, _) = first_open_table(&mut e);
    let table = match found {
        Some(t) => t,
        None => {
            let at = create_spot(&mut e).ok_or("열린 문단 없음")?;
            tick += 10_000;
            e.apply(&[EditCmd::TableCreate { at: at.clone(), rows: 2, cols: 2 }], tick).map_err(|x| format!("새 표 {:?}", x.code))?;
            let para = e.core_for_test().document().sections[at.section as usize]
                .paragraphs
                .iter()
                .enumerate()
                .skip(at.para as usize)
                .find_map(|(p, para)| para.controls.iter().position(|c| matches!(c, Control::Table(_))).map(|ci| (p, ci)))
                .ok_or("넣은 표를 못 찾음")?;
            t_at(at.section as usize, para.0, para.1)
        }
    };
    let cell = {
        let t = model(&e, &table).ok_or("표를 못 찾음")?;
        let c = t.cells.iter().min_by_key(|c| (c.row, c.col)).ok_or("빈 표")?;
        CellRange { top: c.row, left: c.col, bottom: last(c.row, c.row_span), right: last(c.col, c.col_span) }
    };
    let fill = |k: usize| EditCmd::TableFill {
        table: table.clone(),
        range: cell,
        color: Some(format!("#{:06x}", 0x10_20_30 + k * 0x01_03_05)),
    };
    // 첫 고침의 한 번뿐인 비용(조판 캐시 등)이 섞이지 않게 한 번 하고 되돌린 뒤부터 잰다.
    tick += 10_000;
    e.apply(&[fill(0)], tick).map_err(|x| format!("배경 {:?}", x.code))?;
    tick += 10_000;
    e.undo(tick).map_err(|x| format!("되돌리기 {:?}", x.code))?;
    let rss0 = rss_kib();
    let t = Instant::now();
    for k in 1..=cap {
        tick += 10_000;
        e.apply(&[fill(k)], tick).map_err(|x| format!("배경 {k} {:?}", x.code))?;
    }
    let per_ms = ms(t) / cap as f64;
    let rss1 = rss_kib();
    let held = e.snapshot_ids_for_test().len();
    // 하나 더 해도 상한을 넘지 않는다.
    tick += 10_000;
    e.apply(&[fill(cap + 1)], tick).map_err(|x| format!("배경 {:?}", x.code))?;
    let held_after = e.snapshot_ids_for_test().len();
    // 되돌린 첫 배경의 사본은 되돌릴 때 소비됐고 그 묶음은 다음 명령에서 버려진다. 지금 든 것은 모두 위에서 쌓은 사본이다.
    match (rss0, rss1) {
        (Some(a), Some(b)) if held > 0 => {
            let grow = (b - a).max(0) as f64 * 1024.0;
            let one = grow / held as f64;
            eprintln!(
                "SNAP\t{label}\t받은 파일 {}B\t사본 상한 {cap}\t든 사본 {held}(하나 더 한 뒤 {held_after})\tRSS 증가 {:.1}MiB\t사본 하나 {:.0}KiB\t사본 하나 ÷ 파일 길이 {:.2}\t배경 하나 {per_ms:.1}ms",
                o.len(),
                grow / 1048576.0,
                one / 1024.0,
                one / o.len().max(1) as f64
            );
        }
        _ => eprintln!(
            "SNAP\t{label}\t받은 파일 {}B\t사본 상한 {cap}\t든 사본 {held}(하나 더 한 뒤 {held_after})\tRSS를 재지 못함(리눅스 아님이거나 사본이 쌓이지 않음)",
            o.len()
        ),
    }
    Ok(())
}

/// 그림 수 어림(열지 않고 센다): hwp는 `/BinData/` 스트림 수, hwpx는 `BinData/` 항목 수.
fn bin_count(bytes: &[u8], hwpx: bool) -> usize {
    if hwpx {
        let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return 0 };
        (0..z.len()).filter(|i| z.by_index(*i).is_ok_and(|f| f.name().is_ok_and(|n| n.starts_with("BinData/")))).count()
    } else {
        cfb_streams(bytes).map_or(0, |s| s.keys().filter(|n| n.starts_with("/BinData/")).count())
    }
}

/// 표본에서 가장 큰 문서 하나와 그림이 가장 많은 문서 하나(고르기 규칙은 관문과 같다)로 사본 크기를 잰다.
fn corpus_snapshot_cost(dir: &Path) {
    let doc_secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    // (바이트 수, 그림 수, 딱지, 경로)
    let mut docs: Vec<(u64, usize, String, PathBuf)> = Vec::new();
    for ext in ["hwp", "hwpx"] {
        for (i, path) in sampled(dir, ext) {
            let Ok(bytes) = std::fs::read(&path) else { continue };
            docs.push((bytes.len() as u64, bin_count(&bytes, ext == "hwpx"), format!("{ext}#{i}"), path));
        }
    }
    let biggest = docs.iter().max_by_key(|d| d.0).map(|d| ("가장 큰 문서", d.2.clone(), d.3.clone()));
    let most = docs.iter().max_by_key(|d| d.1).map(|d| ("그림 많은 문서", d.2.clone(), d.3.clone()));
    for (what, label, path) in [biggest, most].into_iter().flatten() {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let name = format!("{what} {label}(BinData {}개)", bin_count(&bytes, label.starts_with("hwpx")));
        let (tx, rx) = mpsc::channel();
        let shown = name.clone();
        let spawned = std::thread::Builder::new().stack_size(WORKER_STACK_BYTES).spawn(move || {
            let r = std::panic::catch_unwind(move || snapshot_cost(&name, &bytes));
            let _ = tx.send(r);
        });
        if spawned.is_err() {
            eprintln!("SNAP\t{shown}\t스레드를 띄우지 못함");
            continue;
        }
        match rx.recv_timeout(Duration::from_secs(doc_secs)) {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(why))) => eprintln!("SNAP\t{shown}\t재지 못함({why})"),
            Ok(Err(_)) => eprintln!("SNAP\t{shown}\t패닉"),
            Err(_) => eprintln!("SNAP\t{shown}\t시간 넘김({doc_secs}초)"),
        }
    }
}

/// 큰 표 시간과 문서 사본 크기(릴리스로 돌린다). 표본 문서로 재는 부분은 `BITGEUL_CORPUS_DIR`가 있을 때만 한다.
///
/// `cargo test --release -p bitgeul-core --all-features --test table_gate big_table_timing -- --ignored --nocapture`
#[test]
#[ignore = "시간·메모리 재기: --release --ignored로 돌린다"]
fn big_table_timing() {
    if cfg!(debug_assertions) {
        eprintln!("디버그 빌드: 틀이 도는지만 본다(표 {BIG_ROWS}줄, 되풀이 {REPS}번). 수치는 --release로 잰다");
    }
    let h = std::thread::Builder::new()
        .stack_size(WORKER_STACK_BYTES)
        .spawn(|| {
            for hwpx in [false, true] {
                timing(hwpx, true);
                timing(hwpx, false);
            }
            for hwpx in [false, true] {
                let label = format!("testkit {BIG_ROWS}줄 표 hwpx={hwpx}");
                if let Err(why) = snapshot_cost(&label, &big_table_fixture(hwpx, BIG_ROWS)) {
                    panic!("{label}: {why}");
                }
            }
        })
        .expect("스레드");
    h.join().expect("시간 재기 패닉");
    match std::env::var_os("BITGEUL_CORPUS_DIR") {
        Some(dir) => corpus_snapshot_cost(Path::new(&dir)),
        None => eprintln!("BITGEUL_CORPUS_DIR 없음: 표본 문서(가장 큰 문서·그림 많은 문서)의 사본 크기는 재지 않음"),
    }
}

