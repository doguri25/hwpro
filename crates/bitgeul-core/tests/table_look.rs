//! 표의 모양 값(칸 글의 세로 맞춤, 안 여백, 제목 줄, 쪽 나눔)을 고치는 명령과, 그 값이 저장본까지 그대로 가는가.
//! `cargo test -p bitgeul-core --all-features --test table_look`
//!
//! 표본: `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test table_look -- --ignored --nocapture`
//! 환경 변수: `BITGEUL_CORPUS_SHARD`(`k/n`), `BITGEUL_CORPUS_EXT`(`hwp`나 `hwpx`만), `BITGEUL_CORPUS_ONLY`(형식별 정렬 순번을 쉼표로), `BITGEUL_CORPUS_DOC_SECS`(기본 120). 남의 문서이므로 이름·내용을 찍지 않는다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::Need;
use bitgeul_core::protocol::{
    BorderKind, BorderLine, CellAlign, CellPad, CellRange, CellSel, CellStep, EditCmd, EqualAxis, ErrorCode, LineStyle, PicRef, TableRef,
    TextPos, BORDER_WIDTHS, CELL_PAD_MAX_HU, ROW_HEIGHT_HU, TITLE_ROWS_MAX,
};
use bitgeul_core::session::WORKER_STACK_BYTES;
use bitgeul_core::testkit::{table_fixture2, TABLE2_MAIN_PARA};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::Padding;
use rhwp::model::table::{Cell, Table, TablePageBreak, VerticalAlign};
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

/// 그 줄에만 있는 칸들의 그린 높이(1/10px).
fn row_height(e: &mut DocEngine, t: &TableRef, row: u16) -> i64 {
    let n = e.core_for_test().page_count();
    let pages: Vec<u32> = (0..n).collect();
    let all = e.tables(&pages).unwrap().pages.into_iter().flat_map(|p| p.tables).filter(|x| x.at == *t);
    let cell = all.flat_map(|x| x.cells).find(|c| c.row == row && c.row_span == 1).expect("줄에만 있는 칸");
    (f64::from(cell.h) * 10.0).round() as i64
}

fn row_heights(e: &mut DocEngine, t: &TableRef, rows: std::ops::RangeInclusive<u16>) -> Vec<i64> {
    rows.map(|r| row_height(e, t, r)).collect()
}

/// 바란 높이가 화면과 저장본에 그대로 나오고, 글보다 낮추면 글 높이에서 멈춘다. 걸친 합친 칸도 같이 늘고 준다.
#[test]
fn row_height_is_what_was_asked() {
    everywhere(|e, o, t, _, what| {
        let text = row_heights(e, &t, 0..=1);
        let set = |height| EditCmd::TableRowHeight { table: t.clone(), top: 0, bottom: 1, height };
        for (height, want) in [(3000, 400), (6000, 800), (2250, 300)] {
            let mut e = DocEngine::open(o).unwrap();
            apply(&mut e, &set(9000));
            let r = apply(&mut e, &set(height));
            assert_eq!(r.cells, None, "{what}");
            assert_eq!(row_heights(&mut e, &t, 0..=1), [want; 2], "{what}");
            let rev = e.revision();
            apply(&mut e, &set(height));
            assert_eq!(e.revision(), rev, "{what}: 같은 높이는 할 일이 없다");
            e.undo(1).unwrap().expect("되돌림");
            e.undo(2).unwrap().expect("되돌림");
            apply(&mut e, &set(height));
            saves_and_undoes(&mut e, o, &what);
        }
        apply(e, &set(9000));
        apply(e, &set(*ROW_HEIGHT_HU.start()));
        assert_eq!(row_heights(e, &t, 0..=1), text, "{what}: 글보다 낮아지지 않는다");
        let mut code = |top, bottom, height| {
            let cmd = EditCmd::TableRowHeight { table: t.clone(), top, bottom, height };
            e.apply(&[cmd], 0).expect_err("거절").code
        };
        assert_eq!(code(1, 0, 3000), ErrorCode::BadArgs);
        assert_eq!(code(0, 0, ROW_HEIGHT_HU.start() - 1), ErrorCode::BadArgs);
        assert_eq!(code(0, 0, ROW_HEIGHT_HU.end() + 1), ErrorCode::BadArgs);
        assert_eq!(code(0, 9, 3000), ErrorCode::BadPosition);
    });
}

fn equalize(t: &TableRef, range: CellRange, axis: EqualAxis) -> EditCmd {
    EditCmd::TableEqualize { table: t.clone(), range, axis }
}

/// 높이의 합은 그대로 두고 고르게 나눈다. 글이 평균보다 높은 줄이 있으면 모두 그 높이다.
#[test]
fn rows_become_equally_tall() {
    everywhere(|e, o, t, _, what| {
        let two = equalize(&t, rg(0, 0, 1, 0), EqualAxis::Height);
        let rev = e.revision();
        apply(e, &two);
        assert_eq!(e.revision(), rev, "{what}: 이미 같다");
        apply(e, &EditCmd::TableRowHeight { table: t.clone(), top: 0, bottom: 0, height: 3000 });
        let before = row_heights(e, &t, 0..=1);
        apply(e, &two);
        let now = row_heights(e, &t, 0..=1);
        let mean = (before[0] + before[1]) / 2;
        assert!(before[0] != before[1] && now[0] == now[1] && (now[0] - mean).abs() <= 1, "{what}: {before:?} -> {now:?}");
        let out = save(e).unwrap();
        assert_eq!(row_heights(&mut DocEngine::open(&out).unwrap(), &t, 0..=1), now, "{what}: 저장본");
        e.undo(1).unwrap().expect("되돌림");
        assert_eq!(row_heights(e, &t, 0..=1), before, "{what}: 되돌림");
        e.redo(2).unwrap().expect("다시 하기");
        assert_eq!(row_heights(e, &t, 0..=1), now, "{what}: 다시 하기");
        while e.undo(3).unwrap().is_some() {}
        assert!(save(e).unwrap() == o, "{what}: 받은 바이트");
    });
    for hwpx in [false, true] {
        // 큰 표의 맨 아래 줄은 안에 표가 있어 높다.
        let o = table_fixture2(hwpx);
        let mut e = DocEngine::open(&o).unwrap();
        let before = row_heights(&mut e, &main_t(), 2..=3);
        apply(&mut e, &equalize(&main_t(), rg(2, 1, 3, 1), EqualAxis::Height));
        let now = row_heights(&mut e, &main_t(), 2..=3);
        assert!(before[0] * 2 < before[1] && now.iter().all(|h| (h - before[1]).abs() <= 1), "hwpx={hwpx}: {before:?} -> {now:?}");
        saves_and_undoes(&mut e, &o, "높은 글");
    }
}

/// 고른 세로줄만 같은 너비로 나누고, 표의 너비와 다른 세로줄은 그대로다.
#[test]
fn columns_become_equally_wide() {
    everywhere(|e, o, t, _, what| {
        let last = table(e.core_for_test(), &t).col_count - 1;
        let widths = |e: &mut DocEngine| {
            let tables = e.tables(&[0]).unwrap().pages.remove(0).tables;
            let mut cells = tables.into_iter().find(|x| x.at == t).unwrap().cells;
            cells.retain(|c| c.col_span == 1 && c.row + c.row_span > last.min(1));
            cells.sort_by_key(|c| c.col);
            cells.iter().map(|c| (c.col, (f64::from(c.w) * 10.0).round() as i64)).collect::<Vec<_>>()
        };
        let first = widths(e);
        apply(e, &EditCmd::TableMoveLine { table: t.clone(), line: 1, delta: 1500 });
        assert_ne!(widths(e), first, "{what}");
        let r = apply(e, &equalize(&t, rg(0, 0, 0, 1), EqualAxis::Width));
        assert_eq!(r.cells, None);
        let now = widths(e);
        assert!(now.iter().zip(&first).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() <= 1), "{what}: {first:?} -> {now:?}");
        let rev = e.revision();
        apply(e, &equalize(&t, rg(0, 0, 0, 1), EqualAxis::Width));
        assert_eq!(e.revision(), rev, "{what}: 이미 같다");
        let out = save(e).unwrap();
        assert_eq!(widths(&mut DocEngine::open(&out).unwrap()), now, "{what}: 저장본");
        while e.undo(1).unwrap().is_some() {}
        assert!(save(e).unwrap() == o, "{what}: 받은 바이트");
        let mut code = |range, axis| e.apply(&[equalize(&t, range, axis)], 0).expect_err("거절").code;
        assert_eq!(code(rg(0, 0, 1, 0), EqualAxis::Width), ErrorCode::BadArgs);
        assert_eq!(code(rg(0, 0, 0, 1), EqualAxis::Height), ErrorCode::BadArgs);
        assert_eq!(code(rg(0, 0, 0, 9), EqualAxis::Width), ErrorCode::BadPosition);
    });
    // 줄마다 금이 다른 표는 어느 금을 맞출지 알 수 없다.
    let (o, t) = long_table(false, 3, |m| {
        m.cells[0].width += 900;
        m.cells[1].width -= 900;
    });
    let err = DocEngine::open(&o).unwrap().apply(&[equalize(&t, rg(0, 0, 0, 1), EqualAxis::Width)], 0).expect_err("거절");
    assert_eq!(err.code, ErrorCode::BadArgs);
}

/// 쪽을 넘는 표에서도 되풀이된 제목 줄에 속지 않고 줄 높이를 잰다.
#[test]
fn rows_on_the_next_page_become_equally_tall() {
    let (o, t) = long_table(false, 100, |_| ());
    let mut e = DocEngine::open(&o).unwrap();
    apply(&mut e, &EditCmd::TableTitle { table: t.clone(), rows: 1 });
    apply(&mut e, &EditCmd::TableRowHeight { table: t.clone(), top: 70, bottom: 70, height: 6000 });
    let before = row_heights(&mut e, &t, 70..=71);
    apply(&mut e, &equalize(&t, rg(70, 0, 71, 0), EqualAxis::Height));
    let now = row_heights(&mut e, &t, 70..=71);
    assert!(before[0] == 800 && now[0] == now[1] && (now[0] - (before[0] + before[1]) / 2).abs() <= 1, "{before:?} -> {now:?}");
    save(&mut e).expect("저장");
}

/// 가장 굵은 선을 그어도 저장본의 칸이 화면과 같은 자리에 있다.
#[test]
fn a_thick_line_keeps_the_saved_cells_in_place() {
    for hwpx in [false, true] {
        let o = table_fixture2(hwpx);
        for t in [main_t(), inner_t()] {
            let mut e = DocEngine::open(&o).unwrap();
            let line = BorderLine { style: Some(LineStyle::Triple), width: Some(BORDER_WIDTHS - 1), color: None };
            apply(&mut e, &EditCmd::TableBorder { table: t, range: rg(0, 0, 1, 1), kind: BorderKind::All, line: Some(line) });
            saves_and_undoes(&mut e, &o, "굵은 선");
        }
    }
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

/// 쪽을 넘는 `rows`줄 표가 든 문서와 그 표. `edit`로 표를 더 고친 뒤 저장한 것이다.
fn long_table(hwpx: bool, rows: u16, edit: impl Fn(&mut Table)) -> (Vec<u8>, TableRef) {
    let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
    let r = apply(&mut e, &EditCmd::TableCreate { at: TextPos { section: 0, para: 1, offset: 0, cell: vec![] }, rows, cols: 2 });
    let t = PicRef { section: 0, para: r.caret.pos.para, cell: vec![], control: r.caret.pos.cell[0].control };
    let mut core = DocumentCore::from_bytes(&save(&mut e).unwrap()).unwrap();
    let doc = core.document_mut();
    doc.sections[0].raw_stream = None;
    let Control::Table(m) = &mut doc.sections[0].paragraphs[t.para as usize].controls[t.control as usize] else { panic!("표") };
    edit(m);
    (if hwpx { core.export_hwpx_native().unwrap() } else { core.export_hwp_native().unwrap() }, t)
}

/// 쪽마다 그 쪽에 보이는 표 `t`의 줄(첫 칸이 보이는 줄, 위에서부터).
fn rows_by_page(e: &mut DocEngine, t: &TableRef) -> Vec<Vec<u16>> {
    let n = e.core_for_test().page_count();
    let items = (0..n).flat_map(|p| e.tables(&[p]).unwrap().pages).flat_map(|p| p.tables).filter(|i| i.at == *t);
    items
        .map(|i| {
            let mut v: Vec<(i64, u16)> = i.cells.iter().filter(|c| c.col == 0).map(|c| ((c.y * 10.0) as i64, c.row)).collect();
            v.sort_unstable();
            v.into_iter().map(|(_, r)| r).collect()
        })
        .collect()
}

fn title(e: &mut DocEngine, t: &TableRef) -> (u16, bool) {
    let n = e.core_for_test().page_count();
    let item = (0..n).flat_map(|p| e.tables(&[p]).unwrap().pages).flat_map(|p| p.tables).find(|i| i.at == *t).unwrap();
    (item.title_rows, item.splits)
}

#[test]
fn title_rows_repeat_on_every_page() {
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let (o, t) = long_table(hwpx, 100, |_| {});
        let mut e = DocEngine::open(&o).unwrap();
        let plain = rows_by_page(&mut e, &t);
        assert!(plain.len() > 1 && plain[1][0] > 0, "{what}: 처음에는 되풀이가 없다 {plain:?}");
        assert_eq!(title(&mut e, &t), (0, true), "{what}");
        let set = |rows| EditCmd::TableTitle { table: t.clone(), rows };
        for rows in [2u16, 1] {
            let r = apply(&mut e, &set(rows));
            assert_eq!(r.cells, None, "{what}");
            assert_eq!(title(&mut e, &t).0, rows, "{what}");
            let now = rows_by_page(&mut e, &t);
            let head: Vec<u16> = (0..rows).collect();
            for (k, v) in now.iter().enumerate() {
                assert_eq!(v[..rows as usize], head[..], "{what} {rows}줄, 조각 {k}: 맨 위에 제목 줄이 있다");
                assert!(v[rows as usize] >= rows, "{what} {rows}줄, 조각 {k}: 정한 줄까지만 되풀이된다");
            }
            let mut body: Vec<u16> = now.iter().flat_map(|v| v[rows as usize..].to_vec()).collect();
            body.dedup();
            assert_eq!(body, (rows..100).collect::<Vec<_>>(), "{what}: 빠지거나 겹치는 줄이 없다");
            let rev = e.revision();
            apply(&mut e, &set(rows));
            assert_eq!(e.revision(), rev, "{what}: 이미 그런 표면 할 일이 없다");
            if rows == 2 {
                saves_and_undoes(&mut e, &o, &what);
                assert_eq!(rows_by_page(&mut e, &t), plain, "{what}: 되돌린 화면");
                apply(&mut e, &set(2));
            }
        }
        // 없애면 처음 모습이다.
        apply(&mut e, &set(0));
        assert_eq!((title(&mut e, &t), rows_by_page(&mut e, &t)), ((0, true), plain), "{what}");
        let out = save(&mut e).unwrap();
        assert!(looks(&DocumentCore::from_bytes(&out).unwrap()) == looks(e.core_for_test()), "{what}");
        while e.undo(0).unwrap().is_some() {}
        assert!(save(&mut e).unwrap() == o, "{what}: 모두 되돌리면 받은 바이트다");
    }
}

#[test]
fn title_follows_merged_cells_and_the_repeat_switch() {
    for hwpx in [false, true] {
        // 첫 칸이 두 줄에 걸치고, 되풀이가 꺼져 있고, 셋째 줄과 다섯째 줄에 제목 칸이 흩어져 있는 표.
        let (o, t) = long_table(hwpx, 100, |m| {
            m.repeat_header = false;
            let gone = m.cells.iter().position(|c| (c.row, c.col) == (1, 0)).unwrap();
            m.cells.remove(gone);
            m.cells[0].row_span = 2;
            m.cells[0].height *= 2;
            m.cells.iter_mut().filter(|c| c.row == 2 || c.row == 4).for_each(|c| c.set_header(true));
            m.rebuild_grid();
        });
        let mut e = DocEngine::open(&o).unwrap();
        assert_eq!(title(&mut e, &t).0, 0);
        apply(&mut e, &EditCmd::TableTitle { table: t.clone(), rows: 1 });
        let m = table(e.core_for_test(), &t);
        let heads: Vec<(u16, u16)> = m.cells.iter().filter(|c| c.is_header).map(|c| (c.row, c.col)).collect();
        assert_eq!(heads, [(0, 0), (0, 1), (1, 1), (4, 0), (4, 1)], "hwpx={hwpx}: 걸친 줄까지 제목, 바로 아래의 것은 끄고 떨어진 것은 둔다");
        assert!(m.repeat_header);
        assert_eq!(title(&mut e, &t).0, 2);
        saves_and_undoes(&mut e, &o, "걸친 제목");
        let rev = e.revision();
        apply(&mut e, &EditCmd::TableTitle { table: t.clone(), rows: 0 });
        assert_eq!(e.revision(), rev, "되풀이가 꺼진 표에는 없앨 제목 줄이 없다");
        let mut code = |rows| e.apply(&[EditCmd::TableTitle { table: t.clone(), rows }], 0).expect_err("거절").code;
        assert_eq!((code(TITLE_ROWS_MAX + 1), code(100), code(101)), (ErrorCode::BadArgs, ErrorCode::BadArgs, ErrorCode::BadPosition));
        assert!(save(&mut e).unwrap() == o);
    }
}

/// 쪽에서 나뉘지 않는다고 알리는 표는 정말로 한 쪽에만 놓인다.
#[test]
fn a_table_that_does_not_split_says_so() {
    for hwpx in [false, true] {
        for tac in [false, true] {
            let (o, t) = long_table(hwpx, 100, |m| {
                if tac {
                    m.common.treat_as_char = true;
                    m.common.attr |= 1;
                    m.attr |= 1;
                } else {
                    m.page_break = TablePageBreak::None;
                }
            });
            let mut e = DocEngine::open(&o).unwrap();
            apply(&mut e, &EditCmd::TableTitle { table: t.clone(), rows: 1 });
            assert_eq!(title(&mut e, &t), (1, false), "hwpx={hwpx} 글자처럼={tac}");
            let pages = rows_by_page(&mut e, &t);
            assert_eq!(pages.len(), 1, "hwpx={hwpx} 글자처럼={tac}: {pages:?}");
            saves_and_undoes(&mut e, &o, "안 나뉘는 표");
        }
    }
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

/// 줄이나 세로 칸마다의 크기(px). 합친 칸뿐이면 None.
type Sizes = Vec<Option<f32>>;
/// 그려진 (줄 높이, 칸 너비)가 바란 것과 다르면 그 갈래 이름.
type Judge<'a> = &'a dyn Fn(&[Option<f32>], &[Option<f32>]) -> Option<String>;

/// 첫 열린 최상위 표에서 줄 높이와 같게 나누기를 해 본다. 화면·저장본·바란 값을 견준다.
fn run_sizes(o: Vec<u8>) -> Vec<(&'static str, String)> {
    let Ok(mut e) = DocEngine::open(&o) else { return vec![("열기", "안 됨".into())] };
    let Some(base) = e.editability().editable.then(|| e.ensure_base_for_test().ok()).flatten() else { return vec![("열기", "못 고침".into())] };
    let core = e.core_for_test();
    let open = core.document().sections.iter().enumerate().find_map(|(s, sec)| {
        sec.paragraphs.iter().enumerate().find_map(|(p, para)| {
            let free = base.unit_open(s as u32, p as u32) && !base.lock_at(s as u32, p as u32, &[], Need::Whole);
            let control = para.controls.iter().position(|c| matches!(c, Control::Table(t) if t.row_count > 1 && t.col_count > 1))?;
            free.then(|| PicRef { section: s as u32, para: p as u32, cell: vec![], control: control as u32 })
        })
    });
    let Some(t) = open else { return vec![("열기", "열린 표 없음".into())] };
    let page = core.get_page_of_position_native(t.section as usize, t.para as usize).unwrap();
    let page = serde_json::from_str::<serde_json::Value>(&page).unwrap()["page"].as_u64().unwrap() as u32;
    // 표가 한 쪽에 다 있을 때만 잰다. 줄마다의 높이와 맨 위 줄부터 만난 세로 칸 너비.
    let measure = |e: &mut DocEngine| -> Option<(Sizes, Sizes)> {
        let n = e.core_for_test().page_count();
        let on = |e: &mut DocEngine, p: u32| e.tables(&[p]).ok()?.pages.into_iter().flat_map(|p| p.tables).find(|x| x.at == t);
        let item = on(e, page).filter(|_| page + 1 >= n || on(e, page + 1).is_none())?;
        let (mut rows, mut cols) = (vec![None; usize::from(item.rows)], vec![None; usize::from(item.cols)]);
        for c in &item.cells {
            if c.row_span == 1 {
                rows[usize::from(c.row)] = Some(c.h);
            }
            if c.col_span == 1 {
                cols[usize::from(c.col)] = Some(c.w);
            }
        }
        Some((rows, cols))
    };
    let Some((rows, cols)) = measure(&mut e) else { return vec![("열기", "쪽을 넘는 표".into())] };
    let Some((row, h)) = rows.iter().enumerate().skip(rows.len() / 2).find_map(|(i, h)| Some((i as u16, (*h)?))) else {
        return vec![("열기", "합친 줄뿐".into())];
    };
    let mut out = Vec::new();
    let near = |a: f32, b: f32| (a - b).abs() <= 1.0;
    let mut act = |what: &'static str, cmd: EditCmd, good: Judge| {
        let mut e = DocEngine::open(&o).unwrap();
        if let Err(x) = e.apply(&[cmd], 0) {
            return out.push((what, format!("거절 {:?}", x.code)));
        }
        let Some(now) = measure(&mut e) else { return out.push((what, "쪽을 넘게 됨".into())) };
        let screen = good(&now.0, &now.1).unwrap_or("맞음".into());
        let saved = match save(&mut e) {
            Err(why) => format!("저장 거절 {why}"),
            Ok(b) => match DocEngine::open(&b).ok().and_then(|mut e| measure(&mut e)) {
                Some(then) => {
                    let same = |a: &[Option<f32>], b: &[Option<f32>]| a.iter().zip(b).all(|(a, b)| near(a.unwrap_or(0.0), b.unwrap_or(0.0)));
                    if same(&then.0, &now.0) && same(&then.1, &now.1) { "저장본 같음".into() } else { "저장본 다름".into() }
                }
                None => "저장본에서 쪽을 넘음".to_string(),
            },
        };
        out.push((what, format!("화면 {screen}, {saved}")));
    };
    let set = |height: f32| EditCmd::TableRowHeight { table: t.clone(), top: row, bottom: row, height: (height * 75.0) as u32 };
    let i = usize::from(row);
    let one = |want: f32| move |rows: &[Option<f32>], _: &[Option<f32>]| (!near(rows[i].unwrap(), want)).then(|| "바란 값과 다름".to_string());
    act("10mm 높게", set(h + 37.8), &one(h + 37.8));
    act("20% 낮게", set((h * 0.8).max(3.0)), &|rows, _| {
        let now = rows[i].unwrap();
        (!near(now, h * 0.8)).then(|| if near(now, h) { "글에 막혀 그대로" } else if now < h { "글까지 낮아짐" } else { "도리어 높아짐" }.to_string())
    });
    let even = |v: &[Option<f32>]| {
        let v: Vec<f32> = v.iter().copied().flatten().collect();
        (!v.iter().all(|x| near(*x, v[0]))).then(|| "안 고름".to_string())
    };
    let whole = rg(0, 0, rows.len() as u16 - 1, cols.len() as u16 - 1);
    act("높이 같게", equalize(&t, whole, EqualAxis::Height), &|rows, _| even(rows));
    act("너비 같게", equalize(&t, whole, EqualAxis::Width), &|_, cols| even(cols));
    out
}

#[test]
#[ignore = "표본: BITGEUL_CORPUS_DIR"]
fn corpus_sizes() {
    over_corpus(run_sizes);
}

#[test]
#[ignore = "표본: BITGEUL_CORPUS_DIR"]
fn corpus_keeps_table_looks() {
    over_corpus(run);
}

fn over_corpus(run: fn(Vec<u8>) -> Vec<(&'static str, String)>) {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let var = |k: &str| std::env::var(k).ok();
    let shard = var("BITGEUL_CORPUS_SHARD").and_then(|v| v.split_once('/').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))).unwrap_or((0usize, 1usize));
    let only: Option<Vec<usize>> = var("BITGEUL_CORPUS_ONLY").map(|v| v.split(',').map(|x| x.parse().unwrap()).collect());
    let secs = var("BITGEUL_CORPUS_DOC_SECS").and_then(|v| v.parse().ok()).unwrap_or(120);
    let kind = var("BITGEUL_CORPUS_EXT");
    for ext in ["hwp", "hwpx"].into_iter().filter(|x| kind.as_deref().is_none_or(|k| k == *x)) {
        let mut files = Vec::new();
        collect(Path::new(&dir), ext, &mut files);
        files.sort();
        let mut sum: BTreeMap<(&str, String), Vec<usize>> = BTreeMap::new();
        let chosen = |i: usize| only.as_ref().map_or(i % shard.1 == shard.0, |v| v.contains(&i));
        for (i, f) in files.iter().enumerate().filter(|(i, _)| chosen(*i)) {
            let o = std::fs::read(f).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::Builder::new().stack_size(WORKER_STACK_BYTES).spawn(move || drop(tx.send(run(o)))).unwrap();
            let done = rx.recv_timeout(Duration::from_secs(secs)).unwrap_or_else(|e| {
                vec![("열기", if e == RecvTimeoutError::Timeout { "시간 넘김" } else { "패닉" }.into())]
            });
            for (what, why) in done {
                sum.entry((what, why)).or_default().push(i);
            }
        }
        for ((what, why), v) in &sum {
            let which = if why.starts_with("통과, 값 같음") { String::new() } else { format!(" {:?}", &v[..v.len().min(40)]) };
            println!("LOOK {ext} | {what} | {why} | {}{which}", v.len());
        }
    }
}
