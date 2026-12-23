//! 표의 모양 값(칸 글의 세로 맞춤, 안 여백, 제목 줄, 쪽 나눔)을 고치는 명령과, 그 값이 저장본까지 그대로 가는가.
//! `cargo test -p bitgeul-core --all-features --test table_look`
//!
//! 표본: `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test table_look -- --ignored --nocapture`
//! 환경 변수: `BITGEUL_CORPUS_SHARD`(`k/n`), `BITGEUL_CORPUS_DOC_SECS`(기본 120). 남의 문서이므로 이름·내용을 찍지 않는다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::Need;
use bitgeul_core::protocol::{
    CellAlign, CellPad, CellRange, CellSel, CellStep, EditCmd, ErrorCode, PicRef, TableRef, TextPos, CELL_PAD_MAX_HU,
};
use bitgeul_core::session::WORKER_STACK_BYTES;
use bitgeul_core::testkit::{table_fixture2, TABLE2_MAIN_PARA};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::Padding;
use rhwp::model::table::{Cell, Table, VerticalAlign};
use rhwp::DocumentCore;

/// 제품 저장 길. 거절되면 그 갈래 이름.
fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let s = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    let kind = |r: bitgeul_core::engine::save::Refusal| format!("{r:?}").chars().filter(|c| !c.is_ascii_digit()).take(70).collect::<String>();
    let x = s.merged().map_err(kind)?;
    s.check(&x).map_err(kind)?;
    Ok(x)
}

fn tables<'a>(p: &'a Paragraph, out: &mut Vec<&'a Table>) {
    for c in &p.controls {
        if let Control::Table(t) = c {
            out.push(t);
            t.cells.iter().flat_map(|c| &c.paragraphs).for_each(|p| tables(p, out));
        }
    }
}

/// 표마다 (쪽 나눔, 되풀이)와 칸마다 (세로 맞춤, 실제 안 여백, 제목 칸)을 글로.
fn looks(core: &DocumentCore) -> Vec<(String, Vec<String>)> {
    let mut all = Vec::new();
    core.document().sections.iter().flat_map(|s| &s.paragraphs).for_each(|p| tables(p, &mut all));
    all.iter()
        .map(|t| {
            let pad = |c: i16, t: i16, own: bool| if own && c >= 0 { c } else { t };
            let cells = t.cells.iter().map(|c| {
                let (o, p, q) = (c.apply_inner_margin, &c.padding, &t.padding);
                let sides = [pad(p.left, q.left, o), pad(p.right, q.right, o), pad(p.top, q.top, o), pad(p.bottom, q.bottom, o)];
                format!("{:?} {sides:?} {}", c.vertical_align, c.is_header)
            });
            (format!("{:?} {}", t.page_break, t.repeat_header), cells.collect())
        })
        .collect()
}

// ---- 명령 ----

fn main_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: Vec::new(), control: 0 }
}

/// 큰 표 칸 13(3,3)의 칸 문단 1에 든 안쪽 2×2 표.
fn inner_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: vec![CellStep { control: 0, cell: 13, para: 1 }], control: 0 }
}

fn rg(top: u16, left: u16, bottom: u16, right: u16) -> CellRange {
    CellRange { top, left, bottom, right }
}

fn table<'a>(core: &'a DocumentCore, r: &TableRef) -> &'a Table {
    let mut p = &core.document().sections[r.section as usize].paragraphs[r.para as usize];
    let at = |p: &'a Paragraph, control: u32| match p.controls.get(control as usize) {
        Some(Control::Table(t)) => t,
        _ => panic!("표가 아님"),
    };
    for s in &r.cell {
        p = &at(p, s.control).cells[s.cell as usize].paragraphs[s.para as usize];
    }
    at(p, r.control)
}

fn covers(c: &Cell, r: &CellRange) -> bool {
    c.row <= r.bottom && r.top < c.row + c.row_span && c.col <= r.right && r.left < c.col + c.col_span
}

fn apply(e: &mut DocEngine, cmd: &EditCmd) -> bitgeul_core::protocol::EditResult {
    e.apply(std::slice::from_ref(cmd), 0).unwrap_or_else(|x| panic!("{cmd:?}: {:?} {}", x.code, x.detail))
}

/// 쪽마다 표와 칸의 네모(1/10px).
fn boxes(e: &mut DocEngine) -> Vec<[i64; 7]> {
    let n = e.core_for_test().page_count();
    let r = |v: f32| (f64::from(v) * 10.0).round() as i64;
    let pages = (0..n).flat_map(|p| e.tables(&[p]).unwrap().pages).flat_map(|p| p.tables);
    let mut out = Vec::new();
    for t in pages {
        out.push([i64::from(t.page), -1, -1, r(t.x), r(t.y), r(t.w), r(t.h)]);
        out.extend(t.cells.iter().map(|c| [i64::from(t.page), i64::from(c.row), i64::from(c.col), r(c.x), r(c.y), r(c.w), r(c.h)]));
    }
    out
}

/// 저장본을 다시 연 값과 칸의 자리가 화면과 같고, 되돌리면 받은 바이트다.
fn saves_and_undoes(e: &mut DocEngine, o: &[u8], what: &str) {
    let out = save(e).unwrap_or_else(|why| panic!("{what}: 저장 거절 {why}"));
    let back = DocumentCore::from_bytes(&out).expect("다시 열기");
    assert!(looks(&back) == looks(e.core_for_test()), "{what}: 저장본의 표가 화면과 같다");
    let (now, then) = (boxes(e), boxes(&mut DocEngine::open(&out).unwrap()));
    let far = now.iter().zip(&then).find(|(a, b)| a.iter().zip(*b).any(|(x, y)| (x - y).abs() > 5));
    assert!(now.len() == then.len() && far.is_none(), "{what}: 저장본의 칸이 화면과 같은 자리에 있다 {far:?}");
    e.undo(10).unwrap().expect("되돌림");
    assert!(save(e).expect("되돌린 뒤 저장") == o, "{what}: 되돌리면 받은 바이트");
}

/// 본문 표(합친 칸을 품은 범위)와 칸 안 표에서, hwp와 hwpx로.
fn everywhere(mut f: impl FnMut(&mut DocEngine, &[u8], TableRef, CellRange, String)) {
    for hwpx in [false, true] {
        let o = table_fixture2(hwpx);
        for (t, range) in [(main_t(), rg(1, 0, 1, 1)), (inner_t(), rg(0, 0, 0, 1))] {
            let what = format!("hwpx={hwpx} 깊이={}", t.cell.len());
            f(&mut DocEngine::open(&o).unwrap(), &o, t, range, what);
        }
    }
}

#[test]
fn align_moves_the_text_of_the_chosen_cells() {
    everywhere(|e, o, t, range, what| {
        let before = table(e.core_for_test(), &t).clone();
        let first = first_text(e, &t, &range);
        let y0 = e.caret_rect(&first).unwrap().unwrap().y;
        for (align, model) in [(CellAlign::Bottom, VerticalAlign::Bottom), (CellAlign::Top, VerticalAlign::Top)] {
            let r = apply(e, &EditCmd::TableAlign { table: t.clone(), range, align });
            assert_eq!(r.cells, Some(CellSel { table: t.clone(), range }), "{what}");
            for (a, b) in before.cells.iter().zip(&table(e.core_for_test(), &t).cells) {
                assert_eq!(b.vertical_align, if covers(a, &range) { model } else { a.vertical_align }, "{what} ({}, {})", a.row, a.col);
            }
            let rev = e.revision();
            apply(e, &EditCmd::TableAlign { table: t.clone(), range, align });
            assert_eq!(e.revision(), rev, "{what}: 이미 그런 칸이면 할 일이 없다");
            let y = e.caret_rect(&first).unwrap().unwrap().y;
            // 두 줄을 합친 칸이나 이웃보다 낮은 글은 칸 안에서 움직인다. 칸 높이가 글에 꼭 맞으면 그대로다.
            assert!(if align == CellAlign::Bottom { y >= y0 } else { y <= y0 }, "{what}: {y0} → {y}");
            let boxes = e.tables(&[0]).unwrap();
            let item = boxes.pages[0].tables.iter().find(|x| x.at == t).unwrap();
            assert!(item.cells.iter().filter(|c| c.row == range.top && c.col <= range.right).all(|c| c.align == align), "{what}: 쪽 위 표도 안다");
            saves_and_undoes(e, o, &what);
        }
    });
}

#[test]
fn a_tall_cell_shows_the_alignment() {
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    // (3,3)에는 안쪽 표가 있어 넷째 줄이 높다. (3,0)의 글은 위·가운데·아래로 움직인다.
    let at = TextPos { section: 0, para: TABLE2_MAIN_PARA, offset: 0, cell: vec![CellStep { control: 0, cell: 10, para: 0 }] };
    let ys = [CellAlign::Top, CellAlign::Middle, CellAlign::Bottom].map(|align| {
        apply(&mut e, &EditCmd::TableAlign { table: main_t(), range: rg(3, 0, 3, 0), align });
        e.caret_rect(&at).unwrap().unwrap().y
    });
    assert!(ys[0] + 5.0 < ys[1] && ys[1] + 5.0 < ys[2], "{ys:?}");
    assert!((ys[1] - (ys[0] + ys[2]) / 2.0).abs() < 1.0, "{ys:?}");
}

/// 칸이 제 여백을 쓰지 않는데 엉뚱한 값이 남아 있는 문서(실제 문서에 흔하다).
fn leftover_pads(hwpx: bool) -> Vec<u8> {
    fn each(p: &mut Paragraph) {
        for c in &mut p.controls {
            let Control::Table(t) = c else { continue };
            for c in &mut t.cells {
                c.padding = Padding { left: 2000, right: 2000, top: 1500, bottom: 1500 };
                c.set_apply_inner_margin(false);
                c.paragraphs.iter_mut().for_each(each);
            }
        }
    }
    let mut core = DocumentCore::from_bytes(&table_fixture2(hwpx)).unwrap();
    for s in &mut core.document_mut().sections {
        s.raw_stream = None;
        s.paragraphs.iter_mut().for_each(each);
    }
    if hwpx { core.export_hwpx_native().unwrap() } else { core.export_hwp_native().unwrap() }
}

fn first_text(e: &DocEngine, t: &TableRef, range: &CellRange) -> TextPos {
    let cell = table(e.core_for_test(), t).cells.iter().position(|c| covers(c, range)).unwrap() as u32;
    let path = [t.cell.clone(), vec![CellStep { control: t.control, cell, para: 0 }]].concat();
    TextPos { section: 0, para: t.para, offset: 0, cell: path }
}

#[test]
fn pad_changes_only_the_given_sides() {
    for hwpx in [false, true] {
        let o = leftover_pads(hwpx);
        for (t, range) in [(main_t(), rg(1, 0, 1, 1)), (inner_t(), rg(0, 0, 0, 1))] {
            let what = format!("hwpx={hwpx} 깊이={}", t.cell.len());
            let mut e = DocEngine::open(&o).unwrap();
            let before = table(e.core_for_test(), &t).clone();
            let at = first_text(&e, &t, &range);
            let x0 = e.caret_rect(&at).unwrap().unwrap().x;
            let all = before.padding;
            assert!(before.cells.iter().all(|c| c.effective_padding(&all) == all), "{what}: 처음에는 모두 표의 여백");
            // 왼쪽만 3mm.
            let cmd = EditCmd::TablePad { table: t.clone(), range, pad: CellPad { left: Some(850), ..CellPad::default() } };
            assert_eq!(apply(&mut e, &cmd).cells, Some(CellSel { table: t.clone(), range }), "{what}");
            for (a, b) in before.cells.iter().zip(&table(e.core_for_test(), &t).cells) {
                let want = if covers(a, &range) { Padding { left: 850, ..all } } else { all };
                assert_eq!(b.effective_padding(&all), want, "{what} ({}, {})", a.row, a.col);
                assert_eq!((b.width, b.apply_inner_margin), (a.width, covers(a, &range)), "{what}: 고르지 않은 칸은 그대로");
            }
            let x = e.caret_rect(&at).unwrap().unwrap().x;
            assert!((x - x0 - f32::from(850 - all.left) / 75.0).abs() < 0.2, "{what}: 글이 그만큼 옮는다 {x0} → {x}");
            let rev = e.revision();
            apply(&mut e, &cmd);
            assert_eq!(e.revision(), rev, "{what}: 이미 그런 칸이면 할 일이 없다");
            saves_and_undoes(&mut e, &o, &what);
            // 네 변 모두 4mm: 글 자리가 좁아지고 줄이 높아진다.
            let h0 = boxes(&mut e);
            let wide = Some(1134);
            apply(&mut e, &EditCmd::TablePad { table: t.clone(), range, pad: CellPad { left: wide, right: wide, top: wide, bottom: wide } });
            assert!(boxes(&mut e) != h0, "{what}: 줄 높이가 는다");
            saves_and_undoes(&mut e, &o, &what);
            assert_eq!(boxes(&mut e), h0, "{what}: 되돌리면 화면도 처음과 같다");
        }
    }
}

#[test]
fn pad_refuses_what_leaves_no_room() {
    let o = table_fixture2(true);
    let mut e = DocEngine::open(&o).unwrap();
    let mut code = |pad| e.apply(&[EditCmd::TablePad { table: inner_t(), range: rg(0, 0, 1, 1), pad }], 0).expect_err("거절").code;
    let max = Some(CELL_PAD_MAX_HU);
    assert_eq!(code(CellPad::default()), ErrorCode::BadArgs);
    assert_eq!(code(CellPad { top: Some(CELL_PAD_MAX_HU + 1), ..CellPad::default() }), ErrorCode::BadArgs);
    assert_eq!(code(CellPad { left: max, right: max, ..CellPad::default() }), ErrorCode::TableTooNarrow);
    assert!(save(&mut e).unwrap() == o, "거절하면 문서는 그대로다");
}

#[test]
fn look_commands_check_their_cells() {
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    let mut code = |range| e.apply(&[EditCmd::TableAlign { table: main_t(), range, align: CellAlign::Top }], 0).expect_err("거절").code;
    assert_eq!(code(rg(2, 0, 1, 0)), ErrorCode::BadArgs);
    assert_eq!(code(rg(0, 0, 4, 0)), ErrorCode::BadPosition);
}

// ---- 표본 ----

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for p in rd.flatten().map(|x| x.path()) {
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

fn insert_at(at: TextPos) -> EditCmd {
    EditCmd::InsertText { at, text: "가".into() }
}

/// 문서 하나: 할 일마다 결과 글.
fn run(o: Vec<u8>) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let Ok(mut e) = DocEngine::open(&o) else { return vec![("열기", "안 됨".into())] };
    if !e.editability().editable {
        return vec![("열기", "보기만".into())];
    }
    let mut note = |what: &'static str, e: &mut DocEngine| match save(e) {
        Err(why) => out.push((what, why)),
        Ok(b) => {
            let same = DocumentCore::from_bytes(&b).is_ok_and(|c| looks(&c) == looks(e.core_for_test()));
            out.push((what, if same { "통과, 값 같음" } else { "통과, 값 다름" }.into()));
        }
    };
    note("그대로 저장", &mut e);
    let Ok(base) = e.ensure_base_for_test() else { return vec![("열기", "기준 없음".into())] };
    let (mut cell, mut body) = (None, None);
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let at = |cell: Vec<CellStep>| TextPos { section: s as u32, para: p as u32, offset: 0, cell };
            if !base.unit_open(s as u32, p as u32) || base.lock_at(s as u32, p as u32, &[], Need::Whole) {
                continue;
            }
            if body.is_none() && para.controls.is_empty() && para.text.chars().count() > 5 {
                body = Some(at(Vec::new()));
            }
            let t = para.controls.iter().position(|c| matches!(c, Control::Table(t) if t.cells.first().is_some_and(|c| !c.paragraphs.is_empty())));
            if let (None, Some(control)) = (&cell, t) {
                cell = Some(at(vec![CellStep { control: control as u32, cell: 0, para: 0 }]));
            }
        }
    }
    for (what, at) in [("본문 한 자", body), ("칸 한 자", cell)] {
        let Some(at) = at else { continue };
        let Ok(mut e) = DocEngine::open(&o) else { continue };
        if e.apply(&[insert_at(at)], 0).is_ok() {
            note(what, &mut e);
        }
    }
    out
}

#[test]
#[ignore = "표본: BITGEUL_CORPUS_DIR"]
fn corpus_keeps_table_looks() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let var = |k: &str| std::env::var(k).ok();
    let shard = var("BITGEUL_CORPUS_SHARD").and_then(|v| v.split_once('/').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))).unwrap_or((0usize, 1usize));
    let secs = var("BITGEUL_CORPUS_DOC_SECS").and_then(|v| v.parse().ok()).unwrap_or(120);
    for ext in ["hwp", "hwpx"] {
        let mut files = Vec::new();
        collect(Path::new(&dir), ext, &mut files);
        files.sort();
        let mut sum: BTreeMap<(&str, String), Vec<usize>> = BTreeMap::new();
        for (i, f) in files.iter().enumerate().filter(|(i, _)| i % shard.1 == shard.0) {
            let o = std::fs::read(f).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::Builder::new().stack_size(WORKER_STACK_BYTES).spawn(move || drop(tx.send(run(o)))).unwrap();
            for (what, why) in rx.recv_timeout(Duration::from_secs(secs)).unwrap_or_else(|_| vec![("열기", "멈춤이나 패닉".into())]) {
                sum.entry((what, why)).or_default().push(i);
            }
        }
        for ((what, why), v) in &sum {
            let which = if why.starts_with("통과, 값 같음") || what == &"열기" { String::new() } else { format!(" {:?}", &v[..v.len().min(40)]) };
            println!("LOOK {ext} | {what} | {why} | {}{which}", v.len());
        }
    }
}
