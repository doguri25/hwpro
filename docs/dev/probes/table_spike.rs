//! M3 조사 D 스파이크: 표 줄·칸 고치기와 새 문서 만들기. 제품 코드가 아니라 측정 코드다(시험은 모두 `#[ignore]`).
//!
//! 돌리기(앞에 `export CARGO_TARGET_DIR=… CARGO_PROFILE_DEV_DEBUG=0 BITGEUL_SPIKE_OUT=<폴더>`):
//! - 표 문서 시험: `cargo test -p bitgeul-core -j2 --features testkit --test table_spike -- --ignored --nocapture d1_`
//! - 표본: `BITGEUL_CORPUS_DIR=… cargo test --release … d2_corpus_hwp` / `d2_corpus_hwpx`
//!   (`BITGEUL_SPIKE_STRIDE`=건너뛰기 기본 10, `BITGEUL_CORPUS_SHARD=i/n`, `BITGEUL_SPIKE_SKIP=222,791`)
//! - 새 문서: `d3_`
//!
//! 표본은 남의 문서다: 이름·경로·내용을 찍지 않고 순번과 숫자만 찍는다.
#![cfg(feature = "testkit")]
#![allow(clippy::type_complexity)]

use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use bitgeul_core::engine::journal::EditJournal;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, parse_recs, plain, section_names, unit_hash, unit_slices, units,
};
use bitgeul_core::preserve::{self, PreserveBase, PreserveError, PreserveOptions, VerifyFailure};
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;

// ---------------------------------------------------------------- 공통 도구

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

fn corpus(ext: &str) -> Vec<(usize, PathBuf)> {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return Vec::new() };
    let mut files = Vec::new();
    collect(Path::new(&dir), ext, &mut files);
    files.sort();
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse::<usize>().ok()?, n.parse::<usize>().ok()?)).filter(|(i, n)| *n > 0 && i < n)
    });
    files.into_iter().enumerate().filter(|(i, _)| shard.is_none_or(|(k, n)| i % n == k)).collect()
}

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn skipped(i: usize) -> bool {
    std::env::var("BITGEUL_SPIKE_SKIP").is_ok_and(|v| v.split(',').any(|x| x.trim().parse() == Ok(i)))
}

fn with_timeout<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> Result<T, &'static str> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)));
    });
    match rx.recv_timeout(Duration::from_secs(secs)) {
        Err(_) => Err("시간 초과"),
        Ok(Err(_)) => Err("패닉"),
        Ok(Ok(v)) => Ok(v),
    }
}

struct Sink {
    file: Option<std::fs::File>,
}

impl Sink {
    fn new(name: &str) -> Sink {
        let file = std::env::var_os("BITGEUL_SPIKE_OUT").and_then(|d| {
            std::fs::create_dir_all(&d).ok()?;
            std::fs::File::create(Path::new(&d).join(name)).ok()
        });
        Sink { file }
    }

    fn line(&mut self, s: &str) {
        println!("{s}");
        if let Some(f) = &mut self.file {
            let _ = writeln!(f, "{s}");
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fmt {
    Hwp,
    Hwpx,
}

impl Fmt {
    fn name(self) -> &'static str {
        match self {
            Fmt::Hwp => "hwp",
            Fmt::Hwpx => "hwpx",
        }
    }
}

fn export(core: &DocumentCore, f: Fmt) -> Vec<u8> {
    match f {
        Fmt::Hwp => core.export_hwp_native().expect("hwp 내보내기"),
        Fmt::Hwpx => core.export_hwpx_native().expect("hwpx 내보내기"),
    }
}

fn reopen(bytes: &[u8]) -> Option<DocumentCore> {
    std::panic::catch_unwind(|| DocumentCore::from_bytes(bytes)).ok()?.ok()
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}


// ---------------------------------------------------------------- 표 모양 읽기

/// 구역, 최상위 문단, 컨트롤 순번.
type Loc = (usize, usize, usize);

fn table_at(core: &DocumentCore, l: Loc) -> Option<&Table> {
    match core.document().sections.get(l.0)?.paragraphs.get(l.1)?.controls.get(l.2)? {
        Control::Table(t) => Some(t),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
struct CellInfo {
    row: u16,
    col: u16,
    rs: u16,
    cs: u16,
    w: u32,
    h: u32,
    bf: u16,
    pad: String,
    va: String,
    text: String,
    paras: usize,
    para_shape: Vec<u16>,
    char_shape: Vec<Vec<u32>>,
}

#[derive(Clone, Debug, PartialEq)]
struct TInfo {
    rows: u16,
    cols: u16,
    bf: u16,
    width: u32,
    height: u32,
    cells: Vec<CellInfo>,
}

fn tinfo(t: &Table) -> TInfo {
    TInfo {
        rows: t.row_count,
        cols: t.col_count,
        bf: t.border_fill_id,
        width: t.common.width,
        height: t.common.height,
        cells: t
            .cells
            .iter()
            .map(|c| CellInfo {
                row: c.row,
                col: c.col,
                rs: c.row_span,
                cs: c.col_span,
                w: c.width,
                h: c.height,
                bf: c.border_fill_id,
                pad: format!("{:?}", c.padding),
                va: format!("{:?}", c.vertical_align),
                text: c.paragraphs.iter().map(|p| p.text.clone()).collect::<Vec<_>>().join("\n"),
                paras: c.paragraphs.len(),
                para_shape: c.paragraphs.iter().map(|p| p.para_shape_id).collect(),
                char_shape: c
                    .paragraphs
                    .iter()
                    .map(|p| p.char_shapes.iter().map(|r| r.char_shape_id).collect())
                    .collect(),
            })
            .collect(),
    }
}

/// 문서의 모든 표(칸 안 표 포함): (경로, 줄×칸, 칸 내용 해시).
fn census(core: &DocumentCore) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (si, s) in core.document().sections.iter().enumerate() {
        walk(&s.paragraphs, &format!("s{si}:"), &mut out);
    }
    out
}

fn walk(paras: &[Paragraph], prefix: &str, out: &mut Vec<(String, String)>) {
    for (pi, p) in paras.iter().enumerate() {
        for (ci, c) in p.controls.iter().enumerate() {
            if let Control::Table(t) = c {
                let key = format!("{prefix}{pi}.{ci}");
                let mut h = DefaultHasher::new();
                for cell in &t.cells {
                    (cell.row, cell.col, cell.row_span, cell.col_span).hash(&mut h);
                    for cp in &cell.paragraphs {
                        cp.text.hash(&mut h);
                    }
                }
                out.push((key.clone(), format!("{}x{}:{:016x}", t.row_count, t.col_count, h.finish())));
                for (celi, cell) in t.cells.iter().enumerate() {
                    walk(&cell.paragraphs, &format!("{key}/{celi}/"), out);
                }
            }
        }
    }
}

/// 칸 크기·테두리 번호까지 넣은 강한 지도(저장본이 고친 모습을 담았는지 보는 검사 후보).
fn census_strong(core: &DocumentCore) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (si, s) in core.document().sections.iter().enumerate() {
        walk_strong(&s.paragraphs, &format!("s{si}:"), &mut out);
    }
    out
}

fn walk_strong(paras: &[Paragraph], prefix: &str, out: &mut Vec<(String, String)>) {
    for (pi, p) in paras.iter().enumerate() {
        for (ci, c) in p.controls.iter().enumerate() {
            if let Control::Table(t) = c {
                let key = format!("{prefix}{pi}.{ci}");
                let mut h = DefaultHasher::new();
                (t.row_count, t.col_count, t.common.width, t.common.height, t.border_fill_id).hash(&mut h);
                for cell in &t.cells {
                    (cell.row, cell.col, cell.row_span, cell.col_span, cell.width, cell.height, cell.border_fill_id).hash(&mut h);
                    for cp in &cell.paragraphs {
                        cp.text.hash(&mut h);
                    }
                }
                out.push((key.clone(), format!("{:016x}", h.finish())));
                for (celi, cell) in t.cells.iter().enumerate() {
                    walk_strong(&cell.paragraphs, &format!("{key}/{celi}/"), out);
                }
            }
        }
    }
}

fn border_fill_count(core: &DocumentCore) -> usize {
    core.document().doc_info.border_fills.len()
}

// ---------------------------------------------------------------- 표 고치기 종류

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    RowBelowLast,
    RowAboveFirst,
    DelLastRow,
    ColRightLast,
    ColLeftFirst,
    DelLastCol,
    Merge,
    Split,
    NewTable,
    DelTable,
    ColWidths,
    RowHeight,
    CellFill,
    CellBorder,
}

const ALL_OPS: [Op; 14] = [
    Op::RowBelowLast,
    Op::RowAboveFirst,
    Op::DelLastRow,
    Op::ColRightLast,
    Op::ColLeftFirst,
    Op::DelLastCol,
    Op::Merge,
    Op::Split,
    Op::NewTable,
    Op::DelTable,
    Op::ColWidths,
    Op::RowHeight,
    Op::CellFill,
    Op::CellBorder,
];

/// 표본 시도에서 쓰는 고침(가~바 + 배경 + 칸 너비).
const CORPUS_OPS: [Op; 8] = [
    Op::RowBelowLast,
    Op::DelLastRow,
    Op::ColRightLast,
    Op::Merge,
    Op::NewTable,
    Op::DelTable,
    Op::CellFill,
    Op::ColWidths,
];

/// 고친 뒤 문단 수가 바뀌는 고침(되돌리기 조각이 못 받는다).
fn changes_para_count(op: Op) -> bool {
    op == Op::NewTable
}

enum Applied {
    Done,
    /// 이 표에는 할 수 없는 고침(줄이 하나뿐, 합칠 칸 없음 등).
    NotApplicable(&'static str),
}

/// 표 고치기 하나를 rhwp 공개 함수로 한다. 문서 엔진처럼 배치(`begin`·`end`) 안에서 한다.
fn apply(core: &mut DocumentCore, l: Loc, op: Op) -> Result<Applied, String> {
    let (s, p, c) = l;
    let (rows, cols, merge_pair, split_cell, cell0_h) = match table_at(core, l) {
        Some(t) => {
            let pair = t.cells.iter().find_map(|a| {
                (a.row_span == 1 && a.col_span == 1).then(|| {
                    t.cells
                        .iter()
                        .find(|b| b.row == a.row && b.col == a.col + 1 && b.row_span == 1 && b.col_span == 1)
                        .map(|_| (a.row, a.col))
                })?
            });
            let sp = t.cells.iter().find(|a| a.row_span > 1 || a.col_span > 1).map(|a| (a.row, a.col));
            (t.row_count, t.col_count, pair, sp, t.cells.first().map_or(0, |c| c.height))
        }
        None => (0, 0, None, None, 0),
    };
    let widths: Vec<u32> = table_at(core, l).map(|t| t.get_column_widths()).unwrap_or_default();
    let na = |why| Ok(Applied::NotApplicable(why));
    core.begin_batch_native().map_err(|e| e.to_string())?;
    let r: Result<String, rhwp::HwpError> = match op {
        Op::RowBelowLast => core.insert_table_row_native(s, p, c, rows.saturating_sub(1), true),
        Op::RowAboveFirst => core.insert_table_row_native(s, p, c, 0, false),
        Op::DelLastRow => {
            if rows < 2 {
                let _ = core.end_batch_native();
                return na("줄이 하나");
            }
            core.delete_table_row_native(s, p, c, rows - 1)
        }
        Op::ColRightLast => core.insert_table_column_native(s, p, c, cols.saturating_sub(1), true),
        Op::ColLeftFirst => core.insert_table_column_native(s, p, c, 0, false),
        Op::DelLastCol => {
            if cols < 2 {
                let _ = core.end_batch_native();
                return na("칸이 하나");
            }
            core.delete_table_column_native(s, p, c, cols - 1)
        }
        Op::Merge => match merge_pair {
            Some((r0, c0)) => core.merge_table_cells_native(s, p, c, r0, c0, r0, c0 + 1),
            None => {
                let _ = core.end_batch_native();
                return na("합칠 이웃 칸 없음");
            }
        },
        Op::Split => match split_cell {
            Some((r0, c0)) => core.split_table_cell_native(s, p, c, r0, c0),
            None => {
                let _ = core.end_batch_native();
                return na("합친 칸 없음");
            }
        },
        Op::NewTable => core.create_table_native(s, p, 0, 2, 2),
        Op::DelTable => core.delete_table_control_native(s, p, c),
        Op::ColWidths => {
            if widths.len() < 2 || widths[0] < 1500 {
                let _ = core.end_batch_native();
                return na("열이 하나이거나 너무 좁음");
            }
            let mut w = widths.clone();
            w[0] -= 500;
            w[1] += 500;
            core.set_table_column_widths_native(s, p, c, w)
        }
        Op::RowHeight => core.resize_table_cells_by_cell_path_native(
            s,
            p,
            &[(c, 0, 0)],
            &format!("[{{\"cellIdx\":0,\"widthDelta\":0,\"heightDelta\":{}}}]", 300.max(cell0_h as i32 / 10)),
        ),
        Op::CellFill => {
            core.set_cell_properties_native(s, p, c, 0, "{\"fillType\":\"solid\",\"fillColor\":\"#ffff00\"}")
        }
        Op::CellBorder => core.set_cell_properties_native(
            s,
            p,
            c,
            0,
            "{\"borderBottom\":{\"type\":1,\"width\":3,\"color\":\"#ff0000\"}}",
        ),
    };
    let end = core.end_batch_native();
    match r {
        Err(e) => Err(format!("{e}")),
        Ok(_) => end.map(|_| Applied::Done).map_err(|e| format!("end_batch {e}")),
    }
}

// ---------------------------------------------------------------- 병합·검증 한 바퀴

fn merge_err_name(e: &PreserveError) -> String {
    match e {
        PreserveError::Parse(_) => "Parse".into(),
        PreserveError::NewSection => "NewSection".into(),
        PreserveError::UnitCount { .. } => "UnitCount".into(),
        PreserveError::HeaderChanged => "HeaderChanged".into(),
        PreserveError::Unsupported => "Unsupported".into(),
        PreserveError::Locked { .. } => "Locked".into(),
    }
}

fn verify_err_name(e: &VerifyFailure) -> String {
    match e {
        VerifyFailure::DoesNotOpen => "DoesNotOpen".into(),
        VerifyFailure::PageCount { .. } => "PageCount".into(),
        VerifyFailure::Text { .. } => "Text".into(),
    }
}

#[derive(Default, Debug, Clone)]
struct Outside {
    /// 고친 단위(와 새 단위) 밖 최상위 문단 단위: 바이트까지 같음 / 줄 배치만 다름 / 그 밖으로 다름.
    same: usize,
    layout_only: usize,
    other: usize,
    /// 고친(새) 단위 수.
    edited: usize,
    /// 구역 단위 수가 맞지 않아 견주지 못함.
    unmapped: bool,
    /// hwp: DocInfo가 O와 다른가. hwpx: header.xml이 O와 다른가.
    docinfo_changed: bool,
    /// 구역·DocInfo 밖의 다른 스트림/항목이 O와 다른 수.
    other_entries_changed: usize,
}

#[derive(Debug)]
struct Pipe {
    r1: Vec<u8>,
    merged: Result<(usize, u32, u32, u32, bool), String>, // (바이트 길이, kept, grafted, rewritten, docinfo_original)
    merged_bytes: Option<Vec<u8>>,
    verify: Option<Result<(u32, u32), String>>,
    /// 저장본을 다시 연 표 지도 = 메모리 지도 인가.
    struct_ok: Option<bool>,
    strong_ok: Option<bool>,
    outside: Option<Outside>,
    /// 문서 정보(R1)가 R0'와 다른가(hwpx는 header.xml 바이트, hwp는 태그 16을 뺀 레코드).
    r1_docinfo_vs_r0: Option<bool>,
}

fn strip_props(d: &[u8]) -> Option<Vec<Vec<u8>>> {
    let recs = parse_recs(d).ok()?;
    Some(recs.iter().filter(|r| r.tag != 16).map(|r| d[r.start..r.end].to_vec()).collect())
}

/// `snap`을 병합·검증하고 저장본을 다시 열어 견준다. `journal`은 우리가 만든 편집 지도.
fn pipeline(
    eng: &mut DocEngine,
    f: Fmt,
    journal: &EditJournal,
    mem_after: &[(String, String)],
    mem_strong: &[(String, String)],
    do_verify: bool,
) -> Pipe {
    let snap = match eng.export_for_save() {
        Ok(s) => s,
        Err(e) => {
            return Pipe {
                r1: Vec::new(),
                merged: Err(format!("export_for_save {}", e.detail.chars().take(30).collect::<String>())),
                merged_bytes: None,
                verify: None,
                struct_ok: None,
                strong_ok: None,
                outside: None,
                r1_docinfo_vs_r0: None,
            }
        }
    };
    let base = snap.base.clone();
    let r1_docinfo_vs_r0 = match f {
        Fmt::Hwpx => {
            let mut z = zip::ZipArchive::new(Cursor::new(&snap.r1[..])).ok();
            z.as_mut().and_then(|z| {
                let mut v = Vec::new();
                z.by_name("Contents/header.xml").ok()?.read_to_end(&mut v).ok()?;
                Some(v != base.docinfo_r0)
            })
        }
        Fmt::Hwp => cfb_streams(&snap.r1).ok().and_then(|s| {
            let comp = compressed(&s).ok()?;
            let d = plain(&s, "/DocInfo", comp).ok()?;
            Some(strip_props(&d)? != strip_props(&base.docinfo_r0)?)
        }),
    };
    let merged = preserve::merge(&base, &snap.r1, journal, &PreserveOptions::default());
    match merged {
        Err(e) => Pipe {
            r1: snap.r1,
            merged: Err(merge_err_name(&e)),
            merged_bytes: None,
            verify: None,
            struct_ok: None,
            strong_ok: None,
            outside: None,
            r1_docinfo_vs_r0,
        },
        Ok((bytes, rep)) => {
            let verify = do_verify.then(|| {
                preserve::verify(&bytes, &snap.r1, &snap.text)
                    .map(|v| (v.page_count, v.r1_page_count))
                    .map_err(|e| verify_err_name(&e))
            });
            let reopened = reopen(&bytes);
            let struct_ok = reopened.as_ref().map(|c| census(c) == mem_after);
            let strong_ok = reopened.as_ref().map(|c| census_strong(c) == mem_strong);
            drop(reopened);
            let outside = outside_diff(f, &base, &bytes, journal);
            Pipe {
                r1: snap.r1,
                merged: Ok((bytes.len(), rep.kept, rep.grafted, rep.rewritten, rep.docinfo_original)),
                merged_bytes: Some(bytes),
                verify,
                struct_ok,
                strong_ok,
                outside,
                r1_docinfo_vs_r0,
            }
        }
    }
}

fn outside_diff(f: Fmt, base: &PreserveBase, merged: &[u8], journal: &EditJournal) -> Option<Outside> {
    let mut out = Outside::default();
    match f {
        Fmt::Hwp => {
            let o = cfb_streams(&base.orig).ok()?;
            let m = cfb_streams(merged).ok()?;
            let comp_o = compressed(&o).ok()?;
            let comp_m = compressed(&m).ok()?;
            let secs = section_names(&o).ok()?;
            let sec_set: BTreeSet<&String> = secs.iter().collect();
            out.docinfo_changed = plain(&o, "/DocInfo", comp_o).ok()? != plain(&m, "/DocInfo", comp_m).ok()?;
            for (n, v) in &o {
                if sec_set.contains(n) || n == "/DocInfo" {
                    continue;
                }
                if m.get(n) != Some(v) {
                    out.other_entries_changed += 1;
                }
            }
            out.other_entries_changed += m.keys().filter(|n| !o.contains_key(*n)).count();
            for (k, name) in secs.iter().enumerate() {
                let ob = plain(&o, name, comp_o).ok()?;
                let mb = plain(&m, name, comp_m).ok()?;
                let ou = unit_slices(&ob).ok()?;
                let mu = unit_slices(&mb).ok()?;
                let nop = units(&parse_recs(&ob).ok()?).iter().take_while(|u| u.tag == 66).count();
                let map: Vec<Option<u32>> = match journal.section(k as u32) {
                    Some(m) => m.to_vec(),
                    None => (0..nop as u32).map(Some).collect(),
                };
                let nmp = units(&parse_recs(&mb).ok()?).iter().take_while(|u| u.tag == 66).count();
                if map.len() != nmp || mu.len() - nmp != ou.len() - nop {
                    out.unmapped = true;
                    continue;
                }
                let pairs = map.iter().copied().enumerate().chain((0..mu.len() - nmp).map(|t| (nmp + t, Some((nop + t) as u32))));
                for (i, oi) in pairs {
                    let Some(oi) = oi else {
                        out.edited += 1;
                        continue;
                    };
                    let (a, b) = (ou[oi as usize], mu[i]);
                    if a == b {
                        out.same += 1;
                    } else if unit_hash(a).ok()?.masked == unit_hash(b).ok()?.masked {
                        out.layout_only += 1;
                    } else {
                        // 고친 단위(O 단위와 다르고 새 단위도 아님)는 호출 쪽이 고친 문단 하나로 센다.
                        out.other += 1;
                    }
                }
            }
        }
        Fmt::Hwpx => {
            use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
            let mut zo = zip::ZipArchive::new(Cursor::new(&base.orig[..])).ok()?;
            let mut zm = zip::ZipArchive::new(Cursor::new(merged)).ok()?;
            let paths: BTreeSet<String> = section_paths(&base.orig).ok()?.into_iter().map(|p| p.trim_start_matches('/').to_string()).collect();
            let names_o: BTreeSet<String> = zo.file_names().filter_map(|s| s.ok().map(|c| c.into_owned())).collect();
            let names_m: BTreeSet<String> = zm.file_names().filter_map(|s| s.ok().map(|c| c.into_owned())).collect();
            out.other_entries_changed += names_o.symmetric_difference(&names_m).count();
            for n in names_o.intersection(&names_m) {
                let mut a = Vec::new();
                let mut b = Vec::new();
                zo.by_name(n).ok()?.read_to_end(&mut a).ok()?;
                zm.by_name(n).ok()?.read_to_end(&mut b).ok()?;
                if paths.contains(n) {
                    continue;
                }
                if a != b {
                    if n == "Contents/header.xml" {
                        out.docinfo_changed = true;
                    } else {
                        out.other_entries_changed += 1;
                    }
                }
            }
            for (k, n) in paths.iter().enumerate() {
                let mut xo = String::new();
                let mut xm = String::new();
                zo.by_name(n).ok()?.read_to_string(&mut xo).ok()?;
                zm.by_name(n).ok()?.read_to_string(&mut xm).ok()?;
                let po = section_prefix(&xo).ok()?;
                let pm = section_prefix(&xm).ok()?;
                let uo = top_units(&xo, &po).ok()?;
                let um = top_units(&xm, &pm).ok()?;
                let map: Vec<Option<u32>> = match journal.section(k as u32) {
                    Some(m) => m.to_vec(),
                    None => (0..uo.len() as u32).map(Some).collect(),
                };
                if map.len() != um.len() {
                    out.unmapped = true;
                    continue;
                }
                for (i, oi) in map.iter().copied().enumerate() {
                    let Some(oi) = oi else {
                        out.edited += 1;
                        continue;
                    };
                    let (a, b) = (&xo[uo[oi as usize].clone()], &xm[um[i].clone()]);
                    if a == b {
                        out.same += 1;
                    } else if bitgeul_core::preserve::hwpx::unit_hash(a, &po).ok()?.masked
                        == bitgeul_core::preserve::hwpx::unit_hash(b, &pm).ok()?.masked
                    {
                        out.layout_only += 1;
                    } else {
                        out.other += 1;
                    }
                }
            }
        }
    }
    Some(out)
}

// ---------------------------------------------------------------- 시험 문서

/// 위 문단 "표 앞", 표 rows×cols(칸 글 "r.c"), 아래 문단 "표 뒤"인 문서.
fn table_doc(rows: u16, cols: u16, merged: bool, f: Fmt) -> Vec<u8> {
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().expect("빈 문서");
    doc.begin_batch_native().unwrap();
    doc.insert_text_native(0, 0, 0, "표 앞").unwrap();
    doc.split_paragraph_native(0, 0, 3, None).unwrap();
    doc.create_table_native(0, 1, 0, rows, cols).expect("표 만들기");
    if merged && rows >= 3 && cols >= 3 {
        doc.merge_table_cells_native(0, 1, 0, 0, 0, 0, 1).expect("가로 합치기");
        doc.merge_table_cells_native(0, 1, 0, 1, 2, 2, 2).expect("세로 합치기");
    }
    let n = table_at(&doc, (0, 1, 0)).unwrap().cells.len();
    for cell in 0..n {
        let (r, c) = {
            let t = table_at(&doc, (0, 1, 0)).unwrap();
            (t.cells[cell].row, t.cells[cell].col)
        };
        doc.insert_text_in_cell_by_path(0, 1, &[(0, cell, 0)], 0, &format!("{r}.{c}")).unwrap();
    }
    let after = doc.get_paragraph_count_native(0).unwrap();
    doc.insert_text_native(0, after - 1, 0, "표 뒤").unwrap();
    doc.end_batch_native().unwrap();
    export(&doc, f)
}

struct Case {
    name: &'static str,
    hwp: Vec<u8>,
    hwpx: Vec<u8>,
}

fn cases() -> Vec<Case> {
    vec![
        Case { name: "testkit2x2(칸 안 표)", hwp: edit_fixture(EditFixture::Table), hwpx: edit_fixture_hwpx(EditFixture::Table) },
        Case { name: "4x3", hwp: table_doc(4, 3, false, Fmt::Hwp), hwpx: table_doc(4, 3, false, Fmt::Hwpx) },
        Case { name: "5x4합친칸", hwp: table_doc(5, 4, true, Fmt::Hwp), hwpx: table_doc(5, 4, true, Fmt::Hwpx) },
        Case { name: "30x4", hwp: table_doc(30, 4, false, Fmt::Hwp), hwpx: table_doc(30, 4, false, Fmt::Hwpx) },
        Case { name: "120x3쪽넘김", hwp: table_doc(120, 3, false, Fmt::Hwp), hwpx: table_doc(120, 3, false, Fmt::Hwpx) },
    ]
}

fn fmt_of(c: &Case, f: Fmt) -> &[u8] {
    match f {
        Fmt::Hwp => &c.hwp,
        Fmt::Hwpx => &c.hwpx,
    }
}

// ---------------------------------------------------------------- 한 문서·한 고침 시도

#[derive(Debug, Default, Clone)]
struct TrialRow {
    op: String,
    status: String, // 건너뜀 / 기준실패 / 적용실패 / 받음 / 거절:<까닭> / 검증거절:<까닭>
    apply_ms: f64,
    rows: u16,
    cols: u16,
    shape_expected: Option<bool>,
    struct_ok: Option<bool>,
    r1_reopen_ok: Option<bool>,
    outside: Option<Outside>,
    r1_docinfo_changed: Option<bool>,
    bf_before: usize,
    bf_after: usize,
    undo_same: Option<bool>,
    undo_ms: f64,
    after_ms: f64,
    raw_len: usize,
    strong_ok: Option<bool>,
    blind: Option<bool>,
    detail: String,
}

struct DocScan {
    tables_total: usize,
    tables_open: usize,
    nested_total: usize,
    target: Option<(Loc, u16, u16, bool, bool)>, // 위치, 줄, 칸, 합친 칸 있음, 칸 안 표 있음
}

/// 열린 단위의 첫 최상위 표를 고른다.
fn scan(eng: &mut DocEngine) -> Result<(Arc<PreserveBase>, DocScan), String> {
    let base = eng.ensure_base_for_test().map_err(|e| format!("기준:{:?}", e.code))?;
    let core = eng.core_for_test();
    let mut s = DocScan { tables_total: 0, tables_open: 0, nested_total: 0, target: None };
    for (si, sec) in core.document().sections.iter().enumerate() {
        for (pi, p) in sec.paragraphs.iter().enumerate() {
            for (ci, c) in p.controls.iter().enumerate() {
                if let Control::Table(t) = c {
                    s.tables_total += 1;
                    let open = !base.is_locked(si as u32, pi as u32);
                    if open {
                        s.tables_open += 1;
                    }
                    let nested = t.cells.iter().any(|cell| cell.paragraphs.iter().any(|cp| cp.controls.iter().any(|x| matches!(x, Control::Table(_)))));
                    let merged = t.cells.iter().any(|cell| cell.row_span > 1 || cell.col_span > 1);
                    if open && s.target.is_none() && t.row_count > 0 && t.col_count > 0 {
                        s.target = Some(((si, pi, ci), t.row_count, t.col_count, merged, nested));
                    }
                }
            }
        }
    }
    Ok((base, s))
}

/// 새 표를 넣을 자리: 열린 단위 중 글 없는 문단 하나(없으면 첫 열린 문단의 끝).
fn pick_new_table_spot(core: &DocumentCore, base: &PreserveBase) -> Option<Loc> {
    let mut first_open = None;
    for (si, sec) in core.document().sections.iter().enumerate() {
        for (pi, p) in sec.paragraphs.iter().enumerate() {
            if base.is_locked(si as u32, pi as u32) {
                continue;
            }
            if first_open.is_none() {
                first_open = Some((si, pi, 0));
            }
            if p.text.is_empty() && p.controls.is_empty() {
                return Some((si, pi, 0));
            }
        }
    }
    first_open
}

/// 문서 하나에 고침 하나. 열고 → 기준 → 고침 → (병합·검증) → (되돌리기 조각 시험).
fn trial(bytes: &[u8], f: Fmt, op: Op, with_undo: bool, do_verify: bool, blind: bool) -> TrialRow {
    let mut row = TrialRow { op: format!("{op:?}"), ..Default::default() };
    let mut eng = match DocEngine::open(bytes) {
        Ok(e) => e,
        Err(e) => {
            row.status = format!("열기실패:{:?}", e.code);
            return row;
        }
    };
    let (base, sc) = match scan(&mut eng) {
        Ok(v) => v,
        Err(e) => {
            row.status = format!("기준실패:{e}");
            return row;
        }
    };
    let loc = if op == Op::NewTable {
        match pick_new_table_spot(eng.core_for_test(), &base) {
            Some(l) => l,
            None => {
                row.status = "건너뜀:열린 문단 없음".into();
                return row;
            }
        }
    } else {
        match sc.target {
            Some((l, ..)) => l,
            None => {
                row.status = "건너뜀:열린 표 없음".into();
                return row;
            }
        }
    };
    row.raw_len = eng.core_for_test().document().sections[loc.0].raw_stream.as_ref().map_or(0, |r| r.len());
    if op == Op::NewTable {
        let p = &eng.core_for_test().document().sections[loc.0].paragraphs[loc.1];
        row.detail = format!("자리:{} ", if p.text.is_empty() && p.controls.is_empty() { "빈문단" } else { "글있는문단" });
    }
    let (rows0, cols0) = table_at(eng.core_for_test(), loc).map_or((0, 0), |t| (t.row_count, t.col_count));
    row.rows = rows0;
    row.cols = cols0;
    let before_info = table_at(eng.core_for_test(), loc).map(tinfo);
    let before_census = census(eng.core_for_test());
    let paras_before = eng.core_for_test().document().sections[loc.0].paragraphs.len();
    row.bf_before = border_fill_count(eng.core_for_test());
    let r1_before = if with_undo { Some(export(eng.core_for_test(), f)) } else { None };
    let frag = if with_undo && !changes_para_count(op) {
        eng.core_mut_for_test().capture_delete_range_native(loc.0, loc.1, loc.1).ok()
    } else {
        None
    };
    let t = Instant::now();
    let r = apply(eng.core_mut_for_test(), loc, op);
    row.apply_ms = ms(t);
    match r {
        Err(e) => {
            row.status = "적용실패".into();
            row.detail = e.chars().take(60).collect();
            return row;
        }
        Ok(Applied::NotApplicable(why)) => {
            row.status = format!("건너뜀:{why}");
            return row;
        }
        Ok(Applied::Done) => {}
    }
    let t = Instant::now();
    eng.after_change_for_test();
    row.after_ms = ms(t);
    row.bf_after = border_fill_count(eng.core_for_test());
    let mem_strong = census_strong(eng.core_for_test());
    let after_info = table_at(eng.core_for_test(), loc).map(tinfo);
    let mem_after = census(eng.core_for_test());
    let paras_after = eng.core_for_test().document().sections[loc.0].paragraphs.len();

    // 기대(고침의 뜻): 줄·칸 수와 글.
    row.shape_expected = match (op, &before_info, &after_info) {
        (Op::RowBelowLast | Op::RowAboveFirst, Some(b), Some(a)) => {
            Some(a.rows == b.rows + 1 && a.cols == b.cols && texts_kept(b, a, op == Op::RowAboveFirst))
        }
        (Op::ColRightLast | Op::ColLeftFirst, Some(b), Some(a)) => Some(a.cols == b.cols + 1 && a.rows == b.rows),
        (Op::DelLastRow, Some(b), Some(a)) => Some(a.rows + 1 == b.rows && a.cols == b.cols),
        (Op::DelLastCol, Some(b), Some(a)) => Some(a.cols + 1 == b.cols && a.rows == b.rows),
        (Op::Merge, Some(b), Some(a)) => Some(a.cells.len() + 1 == b.cells.len() && a.rows == b.rows && a.cols == b.cols),
        (Op::Split, Some(b), Some(a)) => Some(a.cells.len() > b.cells.len()),
        (Op::NewTable, _, _) => Some(paras_after > paras_before && census(eng.core_for_test()).len() == before_census.len() + 1),
        (Op::DelTable, _, _) => Some(census(eng.core_for_test()).len() < before_census.len()),
        (Op::ColWidths | Op::RowHeight | Op::CellFill | Op::CellBorder, Some(b), Some(a)) => Some(a.rows == b.rows && a.cols == b.cols && a.cells.len() == b.cells.len()),
        _ => None,
    };

    // R1을 다시 열어 표 지도가 같은가(메모리와).
    let r1_mem = export(eng.core_for_test(), f);
    row.r1_reopen_ok = reopen(&r1_mem).map(|c| census(&c) == mem_after);

    // 편집 지도: 손댄 구역은 항등 지도, 문단이 늘면 그 뒤에 새 문단(None)을 끼운다.
    let nsec = eng.core_for_test().document().sections.len();
    let mut journal = EditJournal::new(nsec);
    journal.touch(loc.0 as u32, paras_before as u32);
    for _ in 0..paras_after.saturating_sub(paras_before) {
        journal.split(loc.0 as u32, loc.1 as u32);
    }
    if paras_after < paras_before && loc.1 > 0 {
        journal.remove(loc.0 as u32, loc.1 as u32 - 1, loc.1 as u32 + (paras_before - paras_after) as u32 - 1);
    }
    let pipe = pipeline(&mut eng, f, &journal, &mem_after, &mem_strong, do_verify);
    row.strong_ok = pipe.strong_ok;
    if blind && do_verify && !pipe.r1.is_empty() {
        // 눈먼 검사: 고침을 담지 않은 원본 O를 저장본이라 내밀어도 verify가 받는가.
        let text = preserve::text_walk(eng.core_for_test());
        row.blind = Some(preserve::verify(&base.orig, &pipe.r1, &text).is_ok());
    }
    row.r1_docinfo_changed = pipe.r1_docinfo_vs_r0;
    row.outside = pipe.outside.clone();
    row.struct_ok = pipe.struct_ok;
    row.status = match (&pipe.merged, &pipe.verify) {
        (Err(e), _) => format!("거절:{e}"),
        (Ok(_), Some(Err(e))) => format!("검증거절:{e}"),
        (Ok(_), _) => "받음".into(),
    };

    // 되돌리기: 조각을 되살린 뒤 R1이 고치기 전과 바이트까지 같은가.
    if let (Some(frag), Some(r1_before)) = (frag, r1_before) {
        let t = Instant::now();
        let rr = eng.core_mut_for_test().restore_delete_fragment_native(frag);
        row.undo_ms = ms(t);
        match rr {
            Ok(_) => {
                let r1_undo = export(eng.core_for_test(), f);
                row.undo_same = Some(r1_undo == r1_before);
            }
            Err(e) => {
                row.undo_same = Some(false);
                row.detail = format!("복원실패:{}", e.to_string().chars().take(40).collect::<String>());
            }
        }
    }
    row
}

fn texts_kept(b: &TInfo, a: &TInfo, above: bool) -> bool {
    // 새 줄의 칸 글은 비어 있고, 나머지 칸 글은 그대로(위에 넣으면 한 줄 밀림).
    let mut ok = true;
    for c in &b.cells {
        let nr = if above { c.row + 1 } else { c.row };
        let m = a.cells.iter().find(|x| x.row == nr && x.col == c.col);
        ok &= m.is_some_and(|m| m.text == c.text && m.cs == c.cs && m.rs == c.rs);
    }
    let new_row = if above { 0 } else { b.rows };
    ok &= a.cells.iter().filter(|x| x.row == new_row).all(|x| x.text.is_empty());
    ok
}

fn describe(row: &TrialRow) -> String {
    let o = row.outside.as_ref();
    format!(
        "{}\t{}\t{}x{}\tapply={:.1}ms\tshape={}\tstruct={}\tr1reopen={}\tbf={}->{}\tr1doc={}\toutside=same{}/lay{}/other{}/edit{}{}\tdocinfo={}\tentries={}\tundo={}({:.0}ms)\tstrong={}\tblind={}\tafter={:.1}ms\traw={}\t{}",
        row.op,
        row.status,
        row.rows,
        row.cols,
        row.apply_ms,
        opt(row.shape_expected),
        opt(row.struct_ok),
        opt(row.r1_reopen_ok),
        row.bf_before,
        row.bf_after,
        opt(row.r1_docinfo_changed),
        o.map_or(0, |o| o.same),
        o.map_or(0, |o| o.layout_only),
        o.map_or(0, |o| o.other),
        o.map_or(0, |o| o.edited),
        if o.is_some_and(|o| o.unmapped) { "(지도불일치)" } else { "" },
        o.map_or("-".into(), |o| o.docinfo_changed.to_string()),
        o.map_or(0, |o| o.other_entries_changed),
        opt(row.undo_same),
        row.undo_ms,
        opt(row.strong_ok),
        opt(row.blind),
        row.after_ms,
        row.raw_len,
        row.detail
    )
}

fn opt(b: Option<bool>) -> &'static str {
    match b {
        Some(true) => "O",
        Some(false) => "X",
        None => "-",
    }
}

// ================================================================ D1·D2: 시험 문서

#[test]
#[ignore]
fn d1_fixture_ops() {
    let mut sink = Sink::new("d1_fixture_ops.tsv");
    for case in cases() {
        for f in [Fmt::Hwp, Fmt::Hwpx] {
            for op in ALL_OPS {
                let bytes = fmt_of(&case, f).to_vec();
                let row = with_timeout(240, move || trial(&bytes, f, op, true, true, true)).unwrap_or_else(|e| TrialRow {
                    op: format!("{op:?}"),
                    status: e.into(),
                    ..Default::default()
                });
                sink.line(&format!("{}\t{}\t{}", case.name, f.name(), describe(&row)));
            }
        }
    }
}

// ================================================================ D2: 표본

fn corpus_run(ext: &str, f: Fmt, tag: &str) {
    let stride = env_usize("BITGEUL_SPIKE_STRIDE", 10);
    let timeout = env_usize("BITGEUL_SPIKE_TIMEOUT", 180) as u64;
    let mut sink = Sink::new(&format!("{tag}.tsv"));
    sink.line("#doc\tfmt\top\tstatus\ttable\tapply\tshape\tstruct\tr1reopen\tbf\tr1doc\toutside\tdocinfo\tentries\tundo");
    for (i, path) in corpus(ext) {
        if i % stride != 0 || skipped(i) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        // 문서 정보: 표 수와 열린 단위의 표 수.
        let b2 = bytes.clone();
        let scanned = with_timeout(timeout, move || {
            let mut e = DocEngine::open(&b2).map_err(|e| format!("열기실패:{:?}", e.code))?;
            let (_, s) = scan(&mut e)?;
            Ok::<_, String>((s.tables_total, s.tables_open, s.target.map(|t| (t.1, t.2, t.3, t.4))))
        });
        match scanned {
            Ok(Ok((total, open, target))) => {
                sink.line(&format!("{i}\t{}\tscan\tok\ttotal={total}\topen={open}\ttarget={target:?}", f.name()));
                if target.is_none() && open == 0 {
                    // 새 표 넣기·표 지우기 말고는 할 수 없다. 새 표 넣기는 아래에서 시도한다.
                }
            }
            Ok(Err(e)) => {
                sink.line(&format!("{i}\t{}\tscan\t{e}", f.name()));
                continue;
            }
            Err(e) => {
                sink.line(&format!("{i}\t{}\tscan\t{e}", f.name()));
                continue;
            }
        }
        for op in CORPUS_OPS {
            let b3 = bytes.clone();
            let with_undo = matches!(op, Op::RowBelowLast | Op::Merge | Op::CellFill | Op::DelLastRow);
            let blind = !matches!(op, Op::NewTable | Op::DelTable);
            let r = with_timeout(timeout, move || trial(&b3, f, op, with_undo, true, blind));
            match r {
                Ok(row) => sink.line(&format!("{i}\t{}\t{}", f.name(), describe(&row))),
                Err(e) => sink.line(&format!("{i}\t{}\t{op:?}\t{e}", f.name())),
            }
        }
    }
    sink.line("끝");
}

#[test]
#[ignore]
fn d2_corpus_hwp() {
    corpus_run("hwp", Fmt::Hwp, "d2_corpus_hwp");
}

#[test]
#[ignore]
fn d2_corpus_hwpx() {
    corpus_run("hwpx", Fmt::Hwpx, "d2_corpus_hwpx");
}

// ================================================================ 탐색: hwpx에서 줄·칸 넣기가 Unsupported인 까닭

fn idref_counts(u: &str) -> std::collections::BTreeMap<String, usize> {
    // `이름IDRef="값"` 형태를 모두 센다(해석기가 아니라 글자 훑기).
    let mut out = std::collections::BTreeMap::new();
    let b = u.as_bytes();
    let mut i = 0;
    while let Some(p) = u[i..].find("IDRef=\"") {
        let end = i + p;
        let start = u[..end].rfind(|c: char| c.is_whitespace()).map_or(0, |x| x + 1);
        let name = &u[start..end + 5];
        let vs = end + 7;
        let ve = vs + u[vs..].find('"').unwrap_or(0);
        *out.entry(format!("{name}={}", &u[vs..ve])).or_default() += 1;
        i = ve.max(vs);
        if i >= b.len() {
            break;
        }
    }
    out
}

#[test]
#[ignore]
fn d1_hwpx_unsupported_why() {
    use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
    let bytes = table_doc(4, 3, false, Fmt::Hwpx);
    let mut eng = DocEngine::open(&bytes).unwrap();
    let (_base, _sc) = scan(&mut eng).unwrap();
    let before = export(eng.core_for_test(), Fmt::Hwpx);
    apply(eng.core_mut_for_test(), (0, 1, 0), Op::RowBelowLast).ok().unwrap();
    let after = export(eng.core_for_test(), Fmt::Hwpx);
    let get = |b: &[u8]| {
        let path = section_paths(b).unwrap().remove(0);
        let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
        let mut x = String::new();
        z.by_name(path.trim_start_matches('/')).unwrap().read_to_string(&mut x).unwrap();
        let pfx = section_prefix(&x).unwrap();
        let us = top_units(&x, &pfx).unwrap();
        x[us[1].clone()].to_string()
    };
    let (a, b) = (get(&before), get(&after));
    let (ca, cb) = (idref_counts(&a), idref_counts(&b));
    for (k, n) in &cb {
        let m = ca.get(k).copied().unwrap_or(0);
        if *n > m {
            println!("늘어남 {k}: {m} -> {n}");
        }
    }
    println!("전 {} 바이트, 후 {} 바이트", a.len(), b.len());
}

// ================================================================ D1: 새 줄·칸의 모양, 칸 번호, 되돌리기, 비용

fn cell_line(c: &CellInfo) -> String {
    format!(
        "(r{} c{} span{}x{} w{} h{} bf{} pad{} va{} ps{:?} cs{:?} '{}')",
        c.row, c.col, c.rs, c.cs, c.w, c.h, c.bf, c.pad, c.va, c.para_shape, c.char_shape, c.text
    )
}

/// 3x3 표(칸 글 "r.c")에서 칸마다 서로 다른 모양을 입혀 새 줄·칸이 누구를 닮는지 본다.
#[test]
#[ignore]
fn d1_inherit() {
    let mut sink = Sink::new("d1_inherit.txt");
    for f in [Fmt::Hwp, Fmt::Hwpx] {
        let make = || {
            let bytes = table_doc(3, 3, false, f);
            let mut eng = DocEngine::open(&bytes).unwrap();
            let c = eng.core_mut_for_test();
            // 칸 0(행0·열0)에 노랑 배경, 칸 6(행2·열0)에 빨간 아래 테두리, 칸 5(행1·열2)에 파랑 배경.
            c.set_cell_properties_native(0, 1, 0, 0, "{\"fillType\":\"solid\",\"fillColor\":\"#ffff00\"}").unwrap();
            c.set_cell_properties_native(0, 1, 0, 6, "{\"borderBottom\":{\"type\":1,\"width\":3,\"color\":\"#ff0000\"}}").unwrap();
            c.set_cell_properties_native(0, 1, 0, 5, "{\"fillType\":\"solid\",\"fillColor\":\"#0000ff\"}").unwrap();
            eng
        };
        for (name, op) in [
            ("줄 아래(맨 아래)", Op::RowBelowLast),
            ("줄 위(맨 위)", Op::RowAboveFirst),
            ("칸 오른쪽(맨 오른쪽)", Op::ColRightLast),
            ("칸 왼쪽(맨 왼쪽)", Op::ColLeftFirst),
        ] {
            let mut eng = make();
            let before = tinfo(table_at(eng.core_for_test(), (0, 1, 0)).unwrap());
            let bf_before = border_fill_count(eng.core_for_test());
            apply(eng.core_mut_for_test(), (0, 1, 0), op).ok().unwrap();
            let after = tinfo(table_at(eng.core_for_test(), (0, 1, 0)).unwrap());
            sink.line(&format!("== {} {} (DocInfo 테두리·배경 {}→{})", f.name(), name, bf_before, border_fill_count(eng.core_for_test())));
            sink.line("  전:");
            for c in &before.cells {
                sink.line(&format!("    {}", cell_line(c)));
            }
            sink.line("  후:");
            for c in &after.cells {
                sink.line(&format!("    {}", cell_line(c)));
            }
            sink.line(&format!(
                "  표 크기 {}x{} → {}x{}, 표 너비 {}→{}, 높이 {}→{}, 표 테두리 {}→{}",
                before.rows, before.cols, after.rows, after.cols, before.width, after.width, before.height, after.height, before.bf, after.bf
            ));
        }
    }
}

/// 구조를 바꾸면 `Table::cells` 순번(`TextPos.cell.cell`)이 어떻게 움직이는가.
#[test]
#[ignore]
fn d1_cell_index() {
    let mut sink = Sink::new("d1_cell_index.txt");
    for (name, op) in [
        ("줄 아래 넣기(맨 아래)", Op::RowBelowLast),
        ("줄 위 넣기(맨 위)", Op::RowAboveFirst),
        ("가운데 줄 지우기(맨 아래 줄)", Op::DelLastRow),
        ("칸 오른쪽 넣기(맨 오른쪽)", Op::ColRightLast),
        ("칸 왼쪽 넣기(맨 왼쪽)", Op::ColLeftFirst),
        ("맨 오른쪽 칸 지우기", Op::DelLastCol),
        ("칸 합치기(0,0)+(0,1)", Op::Merge),
    ] {
        let bytes = table_doc(3, 3, false, Fmt::Hwp);
        let mut eng = DocEngine::open(&bytes).unwrap();
        let before = tinfo(table_at(eng.core_for_test(), (0, 1, 0)).unwrap());
        apply(eng.core_mut_for_test(), (0, 1, 0), op).ok().unwrap();
        let after = tinfo(table_at(eng.core_for_test(), (0, 1, 0)).unwrap());
        let key = |i: &TInfo| i.cells.iter().map(|c| format!("{}", c.text.replace('\n', "/"))).collect::<Vec<_>>();
        let (kb, ka) = (key(&before), key(&after));
        // 옛 순번 i의 칸 글이 새 순번 어디에 있는가(합쳐진 칸은 글이 이어 붙어 따로 적는다).
        let map: Vec<String> = kb
            .iter()
            .enumerate()
            .map(|(i, t)| match ka.iter().position(|x| x == t) {
                Some(j) => format!("{i}->{j}"),
                None => format!("{i}->?"),
            })
            .collect();
        sink.line(&format!("{name}\n   전 순번별 글 {kb:?}\n   후 순번별 글 {ka:?}\n   옛→새 순번 {map:?}"));
    }
}

/// 칸 안 표(안쪽 표)와 합친 칸이 있는 표, 쪽을 넘는 표에서 고치기가 되는가(경로판).
#[test]
#[ignore]
fn d1_nested() {
    let mut sink = Sink::new("d1_nested.txt");
    for f in [Fmt::Hwp, Fmt::Hwpx] {
        let bytes = if f == Fmt::Hwp { edit_fixture(EditFixture::Table) } else { edit_fixture_hwpx(EditFixture::Table) };
        // 안쪽 표: 바깥 표(문단 1, 컨트롤 0)의 칸 0, 칸 문단 1의 컨트롤 0.
        let path = [(0usize, 0usize, 1usize), (0usize, 0usize, 0usize)];
        let mut eng = DocEngine::open(&bytes).unwrap();
        let (_, _) = scan(&mut eng).unwrap();
        let before = census(eng.core_for_test());
        let r = eng.core_mut_for_test().insert_table_row_by_path_native(0, 1, &path, 0, true);
        sink.line(&format!("{} 안쪽 표 줄 넣기(경로판): {:?}", f.name(), r.as_ref().map(|s| s.chars().take(60).collect::<String>())));
        let mem_after = census(eng.core_for_test());
        sink.line(&format!("  표 지도 전 {before:?}\n  표 지도 후 {mem_after:?}"));
        let mem_strong = census_strong(eng.core_for_test());
        let mut journal = EditJournal::new(1);
        let n = eng.core_for_test().document().sections[0].paragraphs.len();
        journal.touch(0, n as u32);
        let pipe = pipeline(&mut eng, f, &journal, &mem_after, &mem_strong, true);
        sink.line(&format!(
            "  병합 {:?}, 검증 {:?}, 표 지도 같음 {:?}, 강한 지도 같음 {:?}, 밖 {:?}",
            pipe.merged.as_ref().map(|m| (m.1, m.2, m.3)),
            pipe.verify,
            pipe.struct_ok,
            pipe.strong_ok,
            pipe.outside
        ));
        // 같은 안쪽 표에 줄 지우기·칸 합치기도.
        let mut eng = DocEngine::open(&bytes).unwrap();
        let r = eng.core_mut_for_test().delete_table_row_by_path_native(0, 1, &path, 0);
        sink.line(&format!("{} 안쪽 표 줄 지우기(경로판): {:?}", f.name(), r.as_ref().map(|s| s.chars().take(60).collect::<String>()).map_err(|e| e.to_string())));
        // 바깥 표 줄 넣기(칸 안에 표가 든 표): trial로.
        let row = trial(&bytes, f, Op::RowBelowLast, true, true, true);
        sink.line(&format!("{} 바깥 표(칸 안 표 있음) 줄 넣기: {}", f.name(), describe(&row)));
    }
}

fn rss_kb() -> usize {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<usize>().ok()))
        .map_or(0, |pages| pages * 4)
}

/// 되돌리기 방식 비교: (가) 문단 조각(`capture_delete_range_native` + `restore_delete_fragment_native`),
/// (나) 문서 통째 스냅샷(`save_snapshot_native` + `restore_snapshot_native`).
/// 되돌린 뒤 R1이 고치기 전과 바이트까지 같은가, 병합 결과가 O와 같은가, 시간.
#[test]
#[ignore]
fn d1_undo_compare() {
    let mut sink = Sink::new("d1_undo_compare.tsv");
    for case in cases() {
        for f in [Fmt::Hwp, Fmt::Hwpx] {
            for op in [Op::RowBelowLast, Op::ColRightLast, Op::DelLastRow, Op::Merge, Op::CellFill, Op::ColWidths, Op::DelTable] {
                for method in ["조각", "스냅샷"] {
                    let bytes = fmt_of(&case, f).to_vec();
                    let mut eng = DocEngine::open(&bytes).unwrap();
                    let (base, sc) = scan(&mut eng).unwrap();
                    let loc = sc.target.unwrap().0;
                    let r1_before = export(eng.core_for_test(), f);
                    let rss0 = rss_kb();
                    let t = Instant::now();
                    let (fid, sid) = if method == "조각" {
                        (eng.core_mut_for_test().capture_delete_range_native(loc.0, loc.1, loc.1).ok(), None)
                    } else {
                        (None, Some(eng.core_mut_for_test().save_snapshot_native()))
                    };
                    let cap_ms = ms(t);
                    let rss1 = rss_kb();
                    match apply(eng.core_mut_for_test(), loc, op) {
                        Ok(Applied::Done) => {}
                        _ => continue,
                    }
                    let bf_mid = border_fill_count(eng.core_for_test());
                    let t = Instant::now();
                    let res = if let Some(id) = fid {
                        eng.core_mut_for_test().restore_delete_fragment_native(id).map(|_| ())
                    } else {
                        eng.core_mut_for_test().restore_snapshot_native(sid.unwrap()).map(|_| ())
                    };
                    let undo_ms = ms(t);
                    let (same, merged_is_o) = match res {
                        Ok(()) => {
                            let r1_undo = export(eng.core_for_test(), f);
                            // 되돌린 뒤 병합 결과가 O와 같은가(편집 지도는 손댄 구역 항등).
                            let n = eng.core_for_test().document().sections[loc.0].paragraphs.len();
                            let mut j = EditJournal::new(eng.core_for_test().document().sections.len());
                            j.touch(loc.0 as u32, n as u32);
                            let m = preserve::merge(&base, &r1_undo, &j, &PreserveOptions::default());
                            (Some(r1_undo == r1_before), m.ok().map(|(b, _)| b[..] == base.orig[..]))
                        }
                        Err(_) => (None, None),
                    };
                    sink.line(&format!(
                        "{}\t{}\t{:?}\t{}\tcapture={:.1}ms\trss+{}KB\tundo={:.1}ms\tR1같음={}\t병합=O {}\tDocInfo항목(고침 뒤→되돌림 뒤) {}→{}",
                        case.name,
                        f.name(),
                        op,
                        method,
                        cap_ms,
                        rss1.saturating_sub(rss0),
                        undo_ms,
                        opt(same),
                        opt(merged_is_o),
                        bf_mid,
                        border_fill_count(eng.core_for_test())
                    ));
                }
            }
        }
    }
}

/// 비용: 큰 표(30·60·120·300줄)에 줄 하나 넣는 시간. 열기·기준·고침·조판 뒤처리·내보내기·병합·검증을 나눠 잰다.
#[test]
#[ignore]
fn d1_cost() {
    let mut sink = Sink::new("d1_cost.tsv");
    sink.line("#형식\t줄\t열기\t기준\t고침(배치 포함)\t뒤처리(쪽 정보)\t내보내기\t병합\t검증\t쪽수");
    for f in [Fmt::Hwp, Fmt::Hwpx] {
        for rows in [10u16, 30, 60, 120, 300] {
            let bytes = table_doc(rows, 4, false, f);
            let mut v: Vec<[f64; 7]> = Vec::new();
            let mut pages = 0;
            for _ in 0..3 {
                let t = Instant::now();
                let mut eng = DocEngine::open(&bytes).unwrap();
                let open = ms(t);
                pages = eng.page_count();
                let t = Instant::now();
                let (_base, sc) = scan(&mut eng).unwrap();
                let base_ms = ms(t);
                let loc = sc.target.unwrap().0;
                let t = Instant::now();
                apply(eng.core_mut_for_test(), loc, Op::RowBelowLast).ok().unwrap();
                let ap = ms(t);
                let t = Instant::now();
                eng.after_change_for_test();
                let after = ms(t);
                let t = Instant::now();
                let snap = eng.export_for_save().unwrap();
                let exp = ms(t);
                let n = eng.core_for_test().document().sections[0].paragraphs.len();
                let mut j = EditJournal::new(1);
                j.touch(0, n as u32);
                let t = Instant::now();
                let m = preserve::merge(&snap.base, &snap.r1, &j, &PreserveOptions::default());
                let mg = ms(t);
                let t = Instant::now();
                let ver = m.as_ref().ok().map(|(b, _)| preserve::verify(b, &snap.r1, &snap.text).is_ok());
                let vf = ms(t);
                let _ = ver;
                v.push([open, base_ms, ap, after, exp, mg, vf]);
            }
            let col = |i: usize| median(&mut v.iter().map(|x| x[i]).collect::<Vec<_>>());
            sink.line(&format!(
                "{}\t{}\t{:.0}\t{:.0}\t{:.0}\t{:.0}\t{:.0}\t{:.0}\t{:.0}\t{}",
                f.name(),
                rows,
                col(0),
                col(1),
                col(2),
                col(3),
                col(4),
                col(5),
                col(6),
                pages
            ));
        }
    }
}

// ---------------------------------------------------------------- D3: 새 문서

fn blank_core() -> DocumentCore {
    let mut c = DocumentCore::new_empty();
    c.create_blank_document_native().expect("빈 문서");
    c
}

fn stat_line(label: &str, c: &DocumentCore) -> String {
    let d = c.document();
    let di = &d.doc_info;
    let sec = &d.sections[0];
    let pd = &sec.section_def.page_def;
    let fonts: Vec<String> = di
        .font_faces
        .iter()
        .map(|l| format!("{}[{}]", l.len(), l.iter().take(2).map(|f| f.name.clone()).collect::<Vec<_>>().join("/")))
        .collect();
    let styles: Vec<String> = di.styles.iter().map(|s| s.local_name.clone()).collect();
    format!(
        "{label}\t구역={} 문단={} 쪽={} 용지={}x{} 여백(좌우상하)={}/{}/{}/{} 머리말꼬리말={}/{} 제본={} 가로쓰기방향속성={:#x}\n\t글꼴(언어별 수[앞2])={}\n\t글자모양={} 문단모양={} 테두리배경={} 탭={} 번호={} 글머리={} 스타일={} {:?}",
        d.sections.len(),
        sec.paragraphs.len(),
        c.page_count(),
        pd.width,
        pd.height,
        pd.margin_left,
        pd.margin_right,
        pd.margin_top,
        pd.margin_bottom,
        pd.margin_header,
        pd.margin_footer,
        pd.margin_gutter,
        pd.attr,
        fonts.join(" "),
        di.char_shapes.len(),
        di.para_shapes.len(),
        di.border_fills.len(),
        di.tab_defs.len(),
        di.numberings.len(),
        di.bullets.len(),
        di.styles.len(),
        styles
    )
}

fn all_text(c: &DocumentCore) -> Vec<String> {
    c.document().sections.iter().flat_map(|s| s.paragraphs.iter().map(|p| p.text.clone())).collect()
}

fn template_bytes() -> Option<Vec<u8>> {
    let home = std::env::var("HOME").ok()?;
    let reg = Path::new(&home).join(".cargo/registry/src");
    for e in std::fs::read_dir(reg).ok()?.flatten() {
        let p = e.path().join("rhwp-0.9.2/saved/blank2010.hwp");
        if let Ok(b) = std::fs::read(&p) {
            return Some(b);
        }
    }
    None
}

fn sha8(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let d = Sha256::digest(b);
    d.iter().take(4).map(|x| format!("{x:02x}")).collect()
}

/// 편집(글 넣기) → 보존 병합 → 검증 → 다시 열기. `o`는 병합의 원본.
fn d3_save_route(s: &mut Sink, label: &str, o: &[u8], f: Fmt, new_table: bool) {
    use bitgeul_core::protocol::{EditCmd, TextPos};
    let mut eng = match DocEngine::open(o) {
        Ok(e) => e,
        Err(e) => {
            s.line(&format!("{label}\t{}\t열기실패 {:?}", f.name(), e.code));
            return;
        }
    };
    let edit = eng.editability();
    let paras0 = eng.core_for_test().document().sections[0].paragraphs.len();
    let base = match eng.ensure_base_for_test() {
        Ok(b) => b,
        Err(e) => {
            s.line(&format!("{label}\t{}\t기준실패 {:?} 편집가능={:?}", f.name(), e.code, edit));
            return;
        }
    };
    let locked: usize = base.locked.iter().map(|v| v.iter().filter(|x| **x).count()).sum();
    let units: usize = base.locked.iter().map(|v| v.len()).sum();
    let detail;
    if new_table {
        let core = eng.core_mut_for_test();
        let r = core.create_table_native(0, 0, 0, 2, 2);
        detail = format!("표만들기={}", r.is_ok());
        let _ = core.insert_text_in_cell_native(0, 0, 0, 0, 0, 0, "칸");
        eng.after_change_for_test();
    } else {
        let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
        let r = eng.apply(&[EditCmd::InsertText { at, text: "새 문서 첫 글".into() }], 1);
        detail = format!("글넣기={}", r.is_ok());
    }
    let mut myj = EditJournal::new(1);
    myj.touch(0, paras0 as u32);
    let n_after = eng.core_for_test().document().sections[0].paragraphs.len();
    for _ in 0..n_after.saturating_sub(paras0) {
        myj.split(0, 0);
    }
    let snap = match eng.export_for_save() {
        Ok(s) => s,
        Err(e) => {
            s.line(&format!("{label}\t{}\t내보내기실패 {:?}", f.name(), e.code));
            return;
        }
    };
    let jr = if new_table { &myj } else { &snap.journal };
    let m = preserve::merge(&snap.base, &snap.r1, jr, &PreserveOptions::default());
    match m {
        Err(e) => s.line(&format!("{label}\t{}\t병합거절 {} 편집가능={:?} 단위={units} 잠김={locked} {detail}", f.name(), merge_err_name(&e), edit)),
        Ok((bytes, rep)) => {
            let v = preserve::verify(&bytes, &snap.r1, &snap.text).map(|v| (v.page_count, v.r1_page_count)).map_err(|e| verify_err_name(&e));
            let re = reopen(&bytes);
            let txt = re.as_ref().map(all_text).unwrap_or_default();
            s.line(&format!(
                "{label}\t{}\t병합=O 편집가능={:?} 단위={units} 잠김={locked} 문단 {paras0}→{} kept={} grafted={} rewritten={} docinfo원본={} 검증={:?} 다시연글={:?} 바이트 O={} 저장본={} {detail}",
                f.name(),
                edit,
                re.as_ref().map_or(0, |c| c.document().sections[0].paragraphs.len()),
                rep.kept,
                rep.grafted,
                rep.rewritten,
                rep.docinfo_original,
                v,
                txt.iter().take(3).collect::<Vec<_>>(),
                o.len(),
                bytes.len()
            ));
        }
    }
}

#[test]
#[ignore]
fn d3_blank() {
    let mut s = Sink::new("d3_blank.txt");
    let c = blank_core();
    s.line(&stat_line("rhwp 빈 문서(메모리)", &c));
    let tpl = template_bytes();
    s.line(&format!("템플릿 blank2010.hwp: {}", tpl.as_ref().map_or("없음".into(), |b| format!("{}바이트 sha={}", b.len(), sha8(b)))));
    let hwp = export(&c, Fmt::Hwp);
    let hwpx = export(&c, Fmt::Hwpx);
    s.line(&format!("내보낸 hwp {}바이트 sha={} / hwpx {}바이트 sha={}", hwp.len(), sha8(&hwp), hwpx.len(), sha8(&hwpx)));
    if let Some(t) = &tpl {
        s.line(&format!("내보낸 hwp == 템플릿 바이트? {}", &hwp == t));
        if let Some(tc) = reopen(t) {
            s.line(&stat_line("템플릿 그대로 다시 열기", &tc));
        }
    }
    for (f, b) in [(Fmt::Hwp, &hwp), (Fmt::Hwpx, &hwpx)] {
        match reopen(b) {
            Some(r) => s.line(&stat_line(&format!("{} 내보내기→다시 열기", f.name()), &r)),
            None => s.line(&format!("{} 다시 열기 실패", f.name())),
        }
    }
    // 글 넣기 → 내보내기 → 다시 열기(rhwp만)
    for f in [Fmt::Hwp, Fmt::Hwpx] {
        let mut c = blank_core();
        c.insert_text_native(0, 0, 0, "새 문서 첫 글").unwrap();
        let b = export(&c, f);
        let r = reopen(&b);
        s.line(&format!("{} 글 넣고 저장→다시 열기: 글={:?} 쪽={:?}", f.name(), r.as_ref().map(all_text), r.as_ref().map(|x| x.page_count())));
        // 다시 글 넣고 또 저장
        if let Some(mut r) = r {
            r.insert_text_native(0, 0, 0, "둘째 ").unwrap();
            let b2 = export(&r, f);
            let r2 = reopen(&b2);
            s.line(&format!("{} 한 번 더 넣고 저장→다시 열기: 글={:?}", f.name(), r2.as_ref().map(all_text)));
        }
    }
    // 보존 병합 길: O가 (가) rhwp 내보내기 hwp, (나) 템플릿 원본, (다) rhwp 내보내기 hwpx
    d3_save_route(&mut s, "길A: O=rhwp빈문서 내보내기 | 글", &hwp, Fmt::Hwp, false);
    d3_save_route(&mut s, "길A: O=rhwp빈문서 내보내기 | 표", &hwp, Fmt::Hwp, true);
    d3_save_route(&mut s, "길A: O=rhwp빈문서 내보내기 | 글", &hwpx, Fmt::Hwpx, false);
    d3_save_route(&mut s, "길A: O=rhwp빈문서 내보내기 | 표", &hwpx, Fmt::Hwpx, true);
    if let Some(t) = &tpl {
        d3_save_route(&mut s, "길B: O=템플릿 원본 바이트 | 글", t, Fmt::Hwp, false);
        d3_save_route(&mut s, "길B: O=템플릿 원본 바이트 | 표", t, Fmt::Hwp, true);
    }
}

/// 표 지우기가 `Locked`로 거절되는 문서를 들여다본다(순번과 숫자만 찍는다). `BITGEUL_DBG_DOC=180`.
#[test]
#[ignore]
fn d2_debug_deltable() {
    let want = env_usize("BITGEUL_DBG_DOC", 180);
    for (i, path) in corpus("hwp") {
        if i != want {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let mut eng = DocEngine::open(&bytes).unwrap();
        eng.keep_r0_for_test();
        let (base, sc) = scan(&mut eng).unwrap();
        let (loc, ..) = sc.target.unwrap();
        let r0 = eng.r0_for_test().map(|b| b.to_vec());
        let before = eng.core_for_test().document().sections[loc.0].paragraphs.len();
        let p = &eng.core_for_test().document().sections[loc.0].paragraphs[loc.1];
        println!("표 문단: 구역 {} 번호 {} 문단 수 {} 글 길이 {} 컨트롤 수 {}", loc.0, loc.1, before, p.text.chars().count(), p.controls.len());
        let lk: Vec<usize> = base.locked[loc.0].iter().enumerate().filter(|(_, l)| **l).map(|(i, _)| i).collect();
        println!("잠긴 단위 수 {} 가까운 잠긴 번호 {:?}", lk.len(), lk.iter().filter(|x| (**x as i64 - loc.1 as i64).abs() < 3).collect::<Vec<_>>());
        let r = apply(eng.core_mut_for_test(), loc, Op::DelTable);
        eng.after_change_for_test();
        let after = eng.core_for_test().document().sections[loc.0].paragraphs.len();
        println!("적용 {:?} 문단 수 {} → {}", r.is_ok(), before, after);
        let pp = eng.core_for_test().document().sections[loc.0].paragraphs.get(loc.1);
        if let Some(r0) = r0 {
            let r1 = export(eng.core_for_test(), Fmt::Hwp);
            let get = |b: &[u8]| -> Vec<Vec<u8>> {
                let st = cfb_streams(b).unwrap();
                let comp = compressed(&st).unwrap();
                let name = section_names(&st).unwrap()[0].clone();
                let d = plain(&st, &name, comp).unwrap();
                unit_slices(&d).unwrap().iter().map(|u| u.to_vec()).collect()
            };
            let (a, b) = (get(&r0), get(&r1));
            let changed: Vec<usize> = (0..a.len().min(b.len())).filter(|i| unit_hash(&a[*i]).map(|h| h.full) != unit_hash(&b[*i]).map(|h| h.full)).collect();
            println!("R0' 단위 {} R1 단위 {} 달라진 단위 번호 {:?} 그중 잠긴 것 {:?}", a.len(), b.len(), changed.iter().take(12).collect::<Vec<_>>(), changed.iter().filter(|i| base.locked[0].get(**i).copied().unwrap_or(false)).collect::<Vec<_>>());
        }
        println!("그 자리 문단: 있음={} 글 길이={:?} 컨트롤={:?}", pp.is_some(), pp.map(|p| p.text.chars().count()), pp.map(|p| p.controls.len()));
    }
}

/// 새 문서를 `DocManager`로 끝까지: 바이트로 열기(저장 자리 없음) → 글 넣기 → 저장(NoLocation) → 다른 곳에 저장 → 다시 열기.
#[test]
#[ignore]
fn d3_manager() {
    use bitgeul_core::clock::ManualClock;
    use bitgeul_core::config::CoreConfig;
    use bitgeul_core::protocol::{DocStatus, EditCmd, TextPos};
    use bitgeul_core::session::DocManager;
    let mut s = Sink::new("d3_manager.txt");
    for f in [Fmt::Hwp, Fmt::Hwpx] {
        let blank = export(&blank_core(), f);
        let data = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new(1_000_000));
        let mut cfg = CoreConfig::new(data.path().to_path_buf());
        cfg.clock = clock.clone();
        let m = DocManager::with_config(Arc::new(cfg));
        let sum = m.open_bytes(&format!("새 문서.{}", f.name()), blank.clone());
        let id = sum.doc_id;
        let st = m.wait_settled(&id, Duration::from_secs(30)).unwrap();
        s.line(&format!("{} 열림: {:?}", f.name(), matches!(st.status, DocStatus::Ready { .. })));
        m.edit(&id, vec![EditCmd::InsertText { at: TextPos { section: 0, para: 0, offset: 0, cell: vec![] }, text: "새 문서 첫 글".into() }]).unwrap();
        clock.advance(5000);
        let state = m.wait_saved(&id, Duration::from_secs(30));
        s.line(&format!("{} 저장 시도(자리 없음): {:?}", f.name(), state));
        let target = out.path().join(format!("보관본.{}", f.name()));
        let r = m.save_as(&id, &target);
        s.line(&format!("{} 다른 곳에 저장: {:?}", f.name(), r.as_ref().map(|x| x.name.clone())));
        if let Ok(b) = std::fs::read(&target) {
            let re = reopen(&b);
            s.line(&format!("{} 저장본 {}바이트 다시 열어 글={:?} 쪽={:?}", f.name(), b.len(), re.as_ref().map(all_text), re.as_ref().map(|c| c.page_count())));
            // 저장 뒤 한 번 더 고치기(이제 자리가 있다)
            m.edit(&id, vec![EditCmd::InsertText { at: TextPos { section: 0, para: 0, offset: 0, cell: vec![] }, text: "둘째 ".into() }]).unwrap();
            clock.advance(5000);
            let st2 = m.wait_saved(&id, Duration::from_secs(30));
            let b2 = std::fs::read(&target).unwrap();
            let re2 = reopen(&b2);
            s.line(&format!("{} 두 번째 저장(자동): {:?} 글={:?}", f.name(), st2, re2.as_ref().map(all_text)));
        }
        if let Ok(st) = m.status(&id) {
            if let DocStatus::Ready { original_kept, .. } = st.status {
                s.line(&format!("{} 받은 원본 보관됨={original_kept}", f.name()));
            }
        }
    }
}

/// 칸 합치기·열 너비를 바꾼 뒤 R1을 다시 열면 칸 너비·높이가 메모리와 달라지는가(강한 지도가 어긋나는 까닭).
#[test]
#[ignore]
fn d1_strong_diff() {
    for f in [Fmt::Hwp, Fmt::Hwpx] {
        for op in [Op::Merge, Op::ColWidths] {
            let b = table_doc(4, 3, false, f);
            let mut c = reopen(&b).unwrap();
            let loc = (0usize, 1usize, 0usize);
            let _ = apply(&mut c, loc, op);
            let mem = table_at(&c, loc).map(tinfo).unwrap();
            let r1 = export(&c, f);
            let re = reopen(&r1).unwrap();
            let rt = table_at(&re, loc).map(tinfo).unwrap();
            let cell = |t: &TInfo| t.cells.iter().map(|c| (c.row, c.col, c.rs, c.cs, c.w, c.h)).collect::<Vec<_>>();
            let bfs = |t: &TInfo| t.cells.iter().map(|c| c.bf).collect::<Vec<_>>();
            println!("{} {:?} 표 폭/높이/bf 메모리 {}/{}/{} R1 {}/{}/{}; 칸 bf 같음={} 칸 크기 같음={}\n   메모리bf {:?}\n   R1bf {:?}", f.name(), op, mem.width, mem.height, mem.bf, rt.width, rt.height, rt.bf, bfs(&mem) == bfs(&rt), cell(&mem) == cell(&rt), bfs(&mem), bfs(&rt));
        }
    }
}

/// 새 표 넣기는 문단 수가 바뀌어 조각 되돌리기를 못 쓴다. 통째 사본(`save_snapshot_native`)으로는 되돌려지는가.
#[test]
#[ignore]
fn d1_newtable_undo() {
    for f in [Fmt::Hwp, Fmt::Hwpx] {
        for (label, bytes) in [("4x3 문서", table_doc(4, 3, false, f)), ("120x3 문서", table_doc(120, 3, false, f))] {
            let mut c = reopen(&bytes).unwrap();
            let before = export(&c, f);
            let n0 = c.document().sections[0].paragraphs.len();
            let bf0 = border_fill_count(&c);
            let t = Instant::now();
            let id = c.save_snapshot_native();
            let cap = ms(t);
            // 표 뒤 빈 문단이 없으면 첫 문단 끝에 새 표를 넣는다.
            let r = c.create_table_native(0, 0, 0, 2, 2);
            let n1 = c.document().sections[0].paragraphs.len();
            let bf1 = border_fill_count(&c);
            let t = Instant::now();
            let ok = c.restore_snapshot_native(id).is_ok();
            let und = ms(t);
            let after = export(&c, f);
            println!(
                "{} {label}: 표만들기={} 문단 {n0}→{n1}→{} 테두리배경 {bf0}→{bf1}→{} 사본 {cap:.1}ms 되돌림 {und:.1}ms 복원={ok} R1같음={}",
                f.name(),
                r.is_ok(),
                c.document().sections[0].paragraphs.len(),
                border_fill_count(&c),
                before == after
            );
        }
    }
}
