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
    BorderKind, BorderLine, CellAlign, CellPad, CellRange, CellSel, CellStep, EditCmd, EqualAxis, ErrorCode, LineStyle, PicRef, TableCellBox, TableRef,
    TextPos, BORDER_WIDTHS, CELL_PAD_MAX_HU, ROW_HEIGHT_HU, TITLE_ROWS_MAX,
};
use bitgeul_core::session::WORKER_STACK_BYTES;
use bitgeul_core::testkit::{table_fixture2, TABLE2_MAIN_PARA};
use rhwp::model::control::Control;
use rhwp::model::paragraph::{LineSeg, Paragraph};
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
    let same_place = |e: &mut DocEngine, file: &[u8], when: &str| {
        let (now, then) = (boxes(e), boxes(&mut DocEngine::open(file).unwrap()));
        let far = now.iter().zip(&then).find(|(a, b)| a.iter().zip(*b).any(|(x, y)| (x - y).abs() > 5));
        assert!(now.len() == then.len() && far.is_none(), "{what}: {when} {far:?}");
    };
    same_place(e, &out, "저장본의 칸이 화면과 같은 자리에 있다");
    e.undo(10).unwrap().expect("되돌림");
    while e.undo(10).unwrap().is_some() {}
    assert!(save(e).expect("되돌린 뒤 저장") == o, "{what}: 되돌리면 받은 바이트");
    same_place(e, o, "되돌리면 칸이 받은 문서의 자리로 돌아온다");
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

/// 한/글이 쓴 꼴의 본문 표: 칸에 적힌 높이는 작고(282) 글 줄이 줄을 키우며, 표의 높이는 그려진 줄의 합이다.
/// `lines`는 줄마다의 글 줄 수(한 줄이면 1282, 두 줄이면 2882). `edit`로 칸을 더 고친다.
fn hancom_table(hwpx: bool, lines: &[u32], edit: impl Fn(&mut Table)) -> (Vec<u8>, TableRef) {
    long_table(hwpx, lines.len() as u16, |m| {
        for c in &mut m.cells {
            (c.height, c.padding, c.apply_inner_margin) = (282, Padding { left: 510, right: 510, top: 141, bottom: 141 }, false);
            write_lines(&mut c.paragraphs[0], lines[usize::from(c.row)]);
        }
        m.padding = Padding { left: 510, right: 510, top: 141, bottom: 141 };
        edit(m);
        set_table_height(m, lines.iter().map(|n| 1282 + 1600 * (n - 1)).sum());
    })
}

/// 글자마다 한 줄인 글과 한/글이 저장한 줄 배치(꼬리표에 rhwp 표시인 비트 31이 없다).
fn write_lines(p: &mut Paragraph, lines: u32) {
    p.text = "가".repeat(lines as usize);
    p.char_count = lines + 1;
    p.char_offsets = (0..lines).collect();
    p.has_para_text = true;
    let line = |i: u32| LineSeg {
        text_start: i,
        vertical_pos: 1600 * i as i32,
        line_height: 1000,
        text_height: 1000,
        baseline_distance: 850,
        line_spacing: 600,
        column_start: 0,
        segment_width: 40_000,
        tag: 0x0006_0000,
    };
    p.line_segs = (0..lines).map(line).collect();
}

fn set_table_height(m: &mut Table, height: u32) {
    m.common.height = height;
    if let Some(b) = m.raw_ctrl_data.get_mut(16..20) {
        b.copy_from_slice(&height.to_le_bytes());
    }
}

/// 줄마다 그려진 높이(HU).
fn rows_hu(e: &mut DocEngine, t: &TableRef) -> Vec<i64> {
    drawn(e, t).expect("그려진 표").0.iter().map(|h| (f64::from(*h) * 75.0).round() as i64).collect()
}

fn assert_rows(e: &mut DocEngine, t: &TableRef, want: &[i64], what: &str) {
    let now = rows_hu(e, t);
    assert!(now.len() == want.len() && now.iter().zip(want).all(|(a, b)| (a - b).abs() <= 75), "{what}: {now:?}, 바란 {want:?}");
    let height = i64::from(table(e.core_for_test(), t).common.height);
    assert!((height - want.iter().sum::<i64>()).abs() <= 75, "{what}: 표 높이 {height}, 바란 {want:?}의 합");
}

fn row_height_cmd(t: &TableRef, top: u16, bottom: u16, height: u32) -> EditCmd {
    EditCmd::TableRowHeight { table: t.clone(), top, bottom, height }
}

/// 칸에 적힌 높이보다 글이 높은 표에서도 고른 줄만 바뀐다.
#[test]
fn only_the_chosen_row_changes_when_text_is_taller_than_the_stored_height() {
    for hwpx in [false, true] {
        let (o, t) = hancom_table(hwpx, &[1, 1, 1], |_| ());
        for row in 0..3u16 {
            let what = format!("hwpx={hwpx} 줄 {row}");
            let mut e = DocEngine::open(&o).unwrap();
            assert_rows(&mut e, &t, &[1282; 3], &what);
            apply(&mut e, &row_height_cmd(&t, row, row, 2835));
            let mut want = [1282; 3];
            want[usize::from(row)] = 2835;
            assert_rows(&mut e, &t, &want, &what);
            saves_and_undoes(&mut e, &o, &what);
            // 줄을 하나씩 다 바꾸고, 다시 글보다 낮은 값으로 낮춘다.
            for r in 0..3 {
                apply(&mut e, &row_height_cmd(&t, r, r, 2835));
            }
            assert_rows(&mut e, &t, &[2835; 3], &what);
            apply(&mut e, &row_height_cmd(&t, row, row, 500));
            let mut want = [2835; 3];
            want[usize::from(row)] = 1282;
            assert_rows(&mut e, &t, &want, &what);
            saves_and_undoes(&mut e, &o, &what);
        }
    }
}

fn span_down(m: &mut Table, col: u16, top: u16, bottom: u16, height: u32) {
    m.cells.retain(|c| c.col != col || c.row <= top || c.row > bottom);
    let c = m.cells.iter_mut().find(|c| (c.row, c.col) == (top, col)).expect("합칠 칸");
    (c.row_span, c.height) = (bottom - top + 1, height);
    m.row_sizes = (0..m.row_count).map(|r| m.cells.iter().filter(|c| c.row == r).count() as i16).collect();
    m.rebuild_grid();
}

/// 합친 칸의 적힌 높이가 그려진 줄의 합이어도, 걸친 다른 줄은 그대로다.
#[test]
fn a_merged_cell_does_not_push_the_rows_it_spans() {
    for hwpx in [false, true] {
        let (o, t) = hancom_table(hwpx, &[1, 1, 1], |m| span_down(m, 0, 0, 1, 2564));
        for (row, want) in [(0, [2835, 1282, 1282]), (1, [1282, 2835, 1282]), (2, [1282, 1282, 2835])] {
            let what = format!("hwpx={hwpx} 줄 {row}");
            let mut e = DocEngine::open(&o).unwrap();
            assert_rows(&mut e, &t, &[1282; 3], &what);
            apply(&mut e, &row_height_cmd(&t, row, row, 2835));
            assert_rows(&mut e, &t, &want, &what);
            saves_and_undoes(&mut e, &o, &what);
            // 글보다 낮은 값을 되풀이해도 합친 칸에 적힌 높이가 계속 줄지 않는다.
            apply(&mut e, &row_height_cmd(&t, row, row, 500));
            assert_rows(&mut e, &t, &[1282; 3], &what);
            let (rev, tall) = (e.revision(), table(e.core_for_test(), &t).cells[0].height);
            assert!((2514..=2614).contains(&tall), "{what}: 합친 칸 {tall}");
            apply(&mut e, &row_height_cmd(&t, row, row, 500));
            assert_eq!(e.revision(), rev, "{what}: 되풀이하면 할 일이 없다");
        }
    }
}

/// 표에 적힌 높이가 줄보다 커서 줄들이 늘려 그려진 표에서도, 고르지 않은 줄은 그려지던 높이 그대로다.
#[test]
fn rows_stretched_by_the_table_height_keep_their_drawn_height() {
    for hwpx in [false, true] {
        let (o, t) = long_table(hwpx, 3, |m| {
            for c in &mut m.cells {
                (c.height, c.apply_inner_margin) = (282, false);
                write_lines(&mut c.paragraphs[0], 1);
            }
            m.padding = Padding { left: 510, right: 510, top: 141, bottom: 141 };
            set_table_height(m, 1923 * 3);
        });
        for (height, now) in [(2835, 2835), (1500, 1500), (500, 1282)] {
            let what = format!("hwpx={hwpx} 높이 {height}");
            let mut e = DocEngine::open(&o).unwrap();
            assert_rows(&mut e, &t, &[1923; 3], &what);
            apply(&mut e, &row_height_cmd(&t, 1, 1, height));
            assert_rows(&mut e, &t, &[1923, now, 1923], &what);
            saves_and_undoes(&mut e, &o, &what);
        }
    }
}

/// 글이 가장 많은 줄의 높이로 고르게 끝난다. 표에 적힌 높이도 그 합이다.
#[test]
fn equal_rows_stop_at_the_tallest_text() {
    for hwpx in [false, true] {
        for merged in [false, true] {
            let what = format!("hwpx={hwpx} 합친 칸={merged}");
            let (o, t) = hancom_table(hwpx, &[1, 1, 2], |m| if merged { span_down(m, 0, 0, 1, 2564) });
            let mut e = DocEngine::open(&o).unwrap();
            assert_rows(&mut e, &t, &[1282, 1282, 2882], &what);
            let all = equalize(&t, rg(0, 0, 2, 1), EqualAxis::Height);
            apply(&mut e, &all);
            assert_rows(&mut e, &t, &[2882; 3], &what);
            let rev = e.revision();
            apply(&mut e, &all);
            assert_eq!(e.revision(), rev, "{what}: 이미 같으면 할 일이 없다");
            saves_and_undoes(&mut e, &o, &what);
        }
    }
}

/// 합친 칸만 지나가는 줄도 바란 높이가 되고, 되풀이하면 할 일이 없다.
#[test]
fn a_row_with_only_merged_cells_gets_the_height() {
    for hwpx in [false, true] {
        let (o, t) = hancom_table(hwpx, &[1, 1, 1], |m| {
            span_down(m, 0, 0, 1, 2564);
            span_down(m, 1, 1, 2, 2564);
        });
        for (top, height, want) in [(0, 2835, [2835, 2835, 1282]), (1, 2835, [1282, 2835, 1282]), (1, 600, [1282, 600, 1282])] {
            let what = format!("hwpx={hwpx} 줄 {top}~1 높이 {height}");
            let mut e = DocEngine::open(&o).unwrap();
            assert_rows(&mut e, &t, &[1282; 3], &what);
            let cmd = row_height_cmd(&t, top, 1, height);
            apply(&mut e, &cmd);
            assert_rows(&mut e, &t, &want, &what);
            let rev = e.revision();
            apply(&mut e, &cmd);
            assert_eq!(e.revision(), rev, "{what}: 되풀이하면 할 일이 없다");
            saves_and_undoes(&mut e, &o, &what);
        }
    }
}

/// 통째로 합쳐져 어느 칸도 시작하지 않는 줄은 그 위 줄과 한 덩어리다.
#[test]
fn a_hidden_row_moves_with_the_row_above() {
    for hwpx in [false, true] {
        let (o, t) = hancom_table(hwpx, &[1, 1, 1], |m| {
            span_down(m, 0, 0, 1, 2564);
            span_down(m, 1, 0, 1, 2564);
        });
        let what = format!("hwpx={hwpx}");
        let mut e = DocEngine::open(&o).unwrap();
        let block = |e: &mut DocEngine| rows_hu(e, &t)[..2].iter().sum::<i64>();
        assert!((block(&mut e) - 2564).abs() <= 75, "{what}: {}", block(&mut e));
        let cmd = row_height_cmd(&t, 0, 1, 2835);
        apply(&mut e, &cmd);
        assert!((block(&mut e) - 5670).abs() <= 75, "{what}: {}", block(&mut e));
        let rev = e.revision();
        apply(&mut e, &cmd);
        assert_eq!(e.revision(), rev, "{what}: 되풀이하면 할 일이 없다");
        saves_and_undoes(&mut e, &o, &what);
    }
}

/// 합친 칸만 지나가고 그 높이가 앞줄에서 이미 찬 줄은 높이가 0이다. 그런 줄이 있는 표도 줄 높이를 바꿀 수 있다.
#[test]
fn a_row_with_no_height_does_not_block_the_others() {
    for hwpx in [false, true] {
        let (o, t) = long_table(hwpx, 4, |m| {
            for c in &mut m.cells {
                (c.height, c.apply_inner_margin) = (2000, false);
                write_lines(&mut c.paragraphs[0], 1);
            }
            m.padding = Padding { left: 510, right: 510, top: 141, bottom: 141 };
            span_down(m, 0, 0, 1, 2000);
            span_down(m, 1, 1, 2, 2500);
            span_down(m, 0, 2, 3, 4500);
            set_table_height(m, 6500);
        });
        let was = [2000, 0, 2500, 2000];
        let height = |row, h| row_height_cmd(&t, row, row, h);
        let all = equalize(&t, rg(2, 0, 3, 1), EqualAxis::Height);
        for (cmd, want) in [
            (height(0, 2835), [2835, 0, 2500, 2000]),
            (height(0, 1500), [1500, 0, 2500, 2000]),
            (height(3, 2835), [2000, 0, 2500, 2835]),
            (height(2, 1500), [2000, 0, 1500, 2000]),
            (all, [2000, 0, 2250, 2250]),
        ] {
            let what = format!("hwpx={hwpx} {cmd:?}");
            let mut e = DocEngine::open(&o).unwrap();
            assert_rows(&mut e, &t, &was, &what);
            apply(&mut e, &cmd);
            assert_rows(&mut e, &t, &want, &what);
            let now = table(e.core_for_test(), &t);
            assert_eq!((now.row_count, now.cells.len()), (4, 5), "{what}: 줄과 칸의 수");
            saves_and_undoes(&mut e, &o, &what);
        }
    }
}

/// 칸 안에 글자처럼 놓인 표(한/글이 저장한 줄이 있다)도 바란 높이가 된다. 표에 적힌 높이가 끝 줄을 늘여 놓지 않는다.
#[test]
fn rows_of_an_inline_table_in_a_cell_get_the_height() {
    let inner = |hwpx: bool, rows: [u32; 3]| {
        let t = inner_t();
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        apply(&mut e, &EditCmd::TableInsertRow { table: t.clone(), row: 1, below: true });
        let mut core = DocumentCore::from_bytes(&save(&mut e).unwrap()).unwrap();
        let sec = &mut core.document_mut().sections[0];
        sec.raw_stream = None;
        let step = &t.cell[0];
        let Control::Table(main) = &mut sec.paragraphs[t.para as usize].controls[0] else { panic!("표") };
        let Control::Table(m) = &mut main.cells[step.cell as usize].paragraphs[step.para as usize].controls[0] else { panic!("표") };
        for c in &mut m.cells {
            (c.height, c.apply_inner_margin) = (rows[usize::from(c.row)], false);
            write_lines(&mut c.paragraphs[0], 1);
        }
        m.padding = Padding { left: 510, right: 510, top: 141, bottom: 141 };
        m.common.treat_as_char = true;
        assert_eq!(m.common.width, m.cells[0].width + m.cells[1].width, "칸 너비의 합이 표 너비다");
        set_table_height(m, rows.iter().sum());
        (if hwpx { core.export_hwpx_native().unwrap() } else { core.export_hwp_native().unwrap() }, t)
    };
    for hwpx in [false, true] {
        let t = inner_t();
        let all = equalize(&t, rg(0, 0, 2, 1), EqualAxis::Height);
        for (was, cmd, want) in [
            ([2835; 3], row_height_cmd(&t, 2, 2, 1500), [2835, 2835, 1500]),
            ([2835; 3], row_height_cmd(&t, 0, 0, 1500), [1500, 2835, 2835]),
            ([2835; 3], row_height_cmd(&t, 0, 2, 1500), [1500; 3]),
            ([2835; 3], row_height_cmd(&t, 2, 2, 500), [2835, 2835, 1282]),
            ([2835; 3], row_height_cmd(&t, 2, 2, 5000), [2835, 2835, 5000]),
            ([5000, 1500, 1500], all.clone(), [2667; 3]),
        ] {
            let what = format!("hwpx={hwpx} {was:?} {cmd:?}");
            let (o, _) = inner(hwpx, was);
            let mut e = DocEngine::open(&o).unwrap();
            assert!(table(e.core_for_test(), &t).common.treat_as_char, "{what}");
            assert_rows(&mut e, &t, &was.map(i64::from), &what);
            apply(&mut e, &cmd);
            assert_rows(&mut e, &t, &want, &what);
            saves_and_undoes(&mut e, &o, &what);
        }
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

/// 두 단으로 짠 문서의 표. 한 쪽의 두 단에 나뉘어 실린다.
fn two_columns(hwpx: bool, rows: u16, edit: impl Fn(&mut Table)) -> (Vec<u8>, TableRef) {
    let (o, t) = long_table(hwpx, rows, edit);
    let mut core = DocumentCore::from_bytes(&o).unwrap();
    core.set_column_def_native(0, 2, 0, true, 1134).unwrap();
    core.document_mut().sections[0].raw_stream = None;
    (if hwpx { core.export_hwpx_native().unwrap() } else { core.export_hwp_native().unwrap() }, t)
}

/// 단마다의 조각: (쪽, 보이는 줄).
fn parts_of(e: &mut DocEngine, t: &TableRef) -> Vec<(u32, Vec<u16>)> {
    let n = e.core_for_test().page_count();
    let items = (0..n).flat_map(|p| e.tables(&[p]).unwrap().pages).flat_map(|p| p.tables).filter(|i| i.at == *t);
    items.map(|i| (i.page, i.cells.iter().filter(|c| c.col == 0).map(|c| c.row).collect())).collect()
}

#[test]
fn rows_in_the_next_column_become_equally_tall() {
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let (o, t) = two_columns(hwpx, 60, |_| ());
        let mut e = DocEngine::open(&o).unwrap();
        apply(&mut e, &EditCmd::TableTitle { table: t.clone(), rows: 1 });
        let o = save(&mut e).unwrap();
        let parts = parts_of(&mut e, &t);
        let split = parts.windows(2).position(|p| p[0].0 == p[1].0).unwrap_or_else(|| panic!("{what}: 한 쪽의 두 단 {parts:?}"));
        let first = *parts[split + 1].1.iter().find(|r| **r > 0).expect("둘째 단의 줄");
        assert!(parts[split + 1].1.contains(&0), "{what}: 제목 줄이 둘째 단에 되풀이된다 {parts:?}");
        // 둘째 단의 줄만, 그리고 표 전체.
        for (top, bottom) in [(first, 59), (0, 59)] {
            let mut e = DocEngine::open(&o).unwrap();
            let tall = first + 1;
            apply(&mut e, &row_height_cmd(&t, tall, tall, 4000));
            let before = rows_hu(&mut e, &t);
            assert!((before[usize::from(tall)] - 4000).abs() <= 75, "{what}: {before:?}");
            apply(&mut e, &equalize(&t, rg(top, 0, bottom, 1), EqualAxis::Height));
            let now = rows_hu(&mut e, &t);
            let chosen = &before[usize::from(top)..=usize::from(bottom)];
            let mean = chosen.iter().sum::<i64>() / chosen.len() as i64;
            for (r, h) in now.iter().enumerate() {
                let want = if (usize::from(top)..=usize::from(bottom)).contains(&r) { mean } else { before[r] };
                assert!((h - want).abs() <= 75, "{what} {top}..={bottom}: 줄 {r} {h}, 바란 {want}");
            }
            saves_and_undoes(&mut e, &o, &what);
        }
    }
}

/// 줄 하나가 두 단에 걸쳐 나뉘었으면 두 조각의 합이 그 줄의 높이다.
#[test]
fn a_row_split_between_columns_is_measured_whole() {
    const LINES: u32 = 60;
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let (o, t) = two_columns(hwpx, 3, |m| {
            m.cells.iter_mut().filter(|c| c.row == 1 && c.col == 0).for_each(|c| write_lines(&mut c.paragraphs[0], LINES));
        });
        let mut e = DocEngine::open(&o).unwrap();
        let parts = parts_of(&mut e, &t);
        assert!(parts.windows(2).any(|p| p[0].0 == p[1].0 && p[0].1.contains(&1) && p[1].1.contains(&1)), "{what}: {parts:?}");
        let before = rows_hu(&mut e, &t);
        assert!(before[1] > 60_000, "{what}: {before:?}");
        // 이미 그 높이면 할 일이 없다. 왼쪽 단의 조각만 쟀으면 다른 높이로 보고 고친다.
        let rev = e.revision();
        apply(&mut e, &row_height_cmd(&t, 1, 1, 3000));
        let now = rows_hu(&mut e, &t);
        assert!(now.iter().zip(&before).all(|(a, b)| (a - b).abs() <= 75), "{what}: 글보다 낮아지지 않는다 {before:?} -> {now:?}");
        let total = i64::from(table(e.core_for_test(), &t).common.height);
        assert!(e.revision() == rev || (total - now.iter().sum::<i64>()).abs() <= 150, "{what}: 표 높이 {total}, 줄 {now:?}");
    }
}

/// 제목 줄이 스스로 단에서 나뉘면 둘째 조각은 되풀이가 아니라 이어진 몫이다. 되풀이로 세면 첫 조각만 재어 그 줄을 그만큼 낮춘다.
#[test]
fn a_title_row_split_between_columns_is_measured_whole() {
    const LINES: u32 = 60;
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let (o, t) = two_columns(hwpx, 3, |m| {
            m.cells.iter_mut().filter(|c| c.row == 0 && c.col == 0).for_each(|c| write_lines(&mut c.paragraphs[0], LINES));
        });
        let mut e = DocEngine::open(&o).unwrap();
        apply(&mut e, &EditCmd::TableTitle { table: t.clone(), rows: 1 });
        let parts = parts_of(&mut e, &t);
        assert!(parts.windows(2).any(|p| p[0].1.contains(&0) && p[1].1.contains(&0)), "{what}: {parts:?}");
        assert!(e.tables(&[parts[0].0]).unwrap().pages[0].tables.iter().any(|x| x.at == t && x.title_rows == 1), "{what}");
        let before = rows_hu(&mut e, &t);
        assert!(before[0] > 60_000, "{what}: {before:?}");
        // 다른 줄을 고쳐도 제목 줄은 그대로다.
        apply(&mut e, &row_height_cmd(&t, 2, 2, 5000));
        let now = rows_hu(&mut e, &t);
        assert!((now[0] - before[0]).abs() <= 75 && (now[1] - before[1]).abs() <= 75 && (now[2] - 5000).abs() <= 75, "{what}: {before:?} -> {now:?}");
        let total = i64::from(table(e.core_for_test(), &t).common.height);
        assert!((total - now.iter().sum::<i64>()).abs() <= 150, "{what}: 표 높이 {total}, 줄 {now:?}");
        // 칸에 적힌 높이도 두 조각을 더한 것이다.
        apply(&mut e, &row_height_cmd(&t, 0, 0, 3000));
        let kept = rows_hu(&mut e, &t);
        assert!((kept[0] - before[0]).abs() <= 75, "{what}: 글보다 낮아지지 않는다 {before:?} -> {kept:?}");
        let total = i64::from(table(e.core_for_test(), &t).common.height);
        assert!((total - kept.iter().sum::<i64>()).abs() <= 150, "{what}: 표 높이 {total}, 줄 {kept:?}");
    }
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
        for why in ["나누지 않음", "글자처럼", "세로쓰기 칸"] {
            let (o, t) = long_table(hwpx, 100, |m| match why {
                "나누지 않음" => m.page_break = TablePageBreak::None,
                "글자처럼" => {
                    m.common.treat_as_char = true;
                    m.common.attr |= 1;
                    m.attr |= 1;
                }
                // 쪽 나눔은 '셀 단위로 나눔' 그대로인데, 세로쓰기 칸이 하나라도 있으면 나뉘지 않는다.
                _ => m.cells[5].text_direction = 1,
            });
            let what = format!("hwpx={hwpx} {why}");
            let mut e = DocEngine::open(&o).unwrap();
            assert_eq!(table(e.core_for_test(), &t).page_break == TablePageBreak::None, why == "나누지 않음", "{what}");
            apply(&mut e, &EditCmd::TableTitle { table: t.clone(), rows: 1 });
            assert_eq!(title(&mut e, &t), (1, false), "{what}");
            let pages = rows_by_page(&mut e, &t);
            assert_eq!(pages.len(), 1, "{what}: {pages:?}");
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

/// 표의 모양을 바꾸는 명령은 글을 건드리지 않는다: 커서가 어디에 있든 화면이 보던 자리를 지키게 하고, 되돌리기와 다시 하기도 그렇다.
#[test]
fn shaping_a_table_keeps_the_place() {
    everywhere(|e, _, t, range, what| {
        let whole = rg(0, 0, 1, 1);
        let shape = [
            EditCmd::TableMoveLine { table: t.clone(), line: 1, delta: 400 },
            row_height_cmd(&t, range.top, range.top, 3600),
            equalize(&t, whole, EqualAxis::Width),
            equalize(&t, whole, EqualAxis::Height),
            EditCmd::TableTitle { table: t.clone(), rows: 1 },
        ];
        for cmd in &shape {
            let rev = e.revision();
            assert!(apply(e, cmd).keep_caret, "{what} {cmd:?}");
            assert!(e.revision() > rev, "{what} {cmd:?}: 표가 바뀐다");
            assert!(e.undo(0).unwrap().expect("되돌림").keep_caret, "{what} {cmd:?}: 되돌리기");
            assert!(e.redo(0).unwrap().expect("다시 함").keep_caret, "{what} {cmd:?}: 다시 하기");
            let rev = e.revision();
            assert!(apply(e, cmd).keep_caret, "{what} {cmd:?}: 할 일이 없어도 옮기지 않는다");
            // 금 옮기기는 옮길 만큼을 받으므로 되풀이하면 또 옮긴다.
            assert_eq!(e.revision() == rev, !matches!(cmd, EditCmd::TableMoveLine { .. }), "{what} {cmd:?}");
        }
        let fill = EditCmd::TableFill { table: t.clone(), range, color: Some("#ffff00".to_owned()) };
        assert!(!apply(e, &fill).keep_caret, "{what}: 칸을 고르는 명령은 커서를 그 칸에 둔다");
        assert!(!e.undo(0).unwrap().expect("되돌림").keep_caret, "{what}");
    });
}

/// 이미 그런 칸에 다시 보내도 화면이 고른 칸을 잃지 않게, 할 일이 없는 답도 그 범위를 준다.
#[test]
fn a_command_with_nothing_to_do_keeps_the_chosen_cells() {
    everywhere(|e, _, t, range, what| {
        let pad = CellPad { left: Some(500), right: None, top: None, bottom: None };
        let line = BorderLine { style: Some(LineStyle::Dash), width: Some(5), color: Some("#ff0000".to_owned()) };
        for cmd in [
            EditCmd::TableAlign { table: t.clone(), range, align: CellAlign::Bottom },
            EditCmd::TablePad { table: t.clone(), range, pad },
            EditCmd::TableFill { table: t.clone(), range, color: Some("#ffff00".to_owned()) },
            EditCmd::TableBorder { table: t.clone(), range, kind: BorderKind::All, line: Some(line) },
        ] {
            apply(e, &cmd);
            let rev = e.revision();
            let r = apply(e, &cmd);
            assert_eq!((e.revision(), r.cells), (rev, Some(CellSel { table: t.clone(), range })), "{what} {cmd:?}");
        }
    });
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

/// 줄마다 그려진 높이(px)와 표가 나뉜 조각 수. 조각마다의 높이를 더하고, 되풀이된 제목 줄은 세지 않는다.
/// 홑줄 칸이 없는 줄은 합친 칸을 끝 줄 차례로 보며 남는 몫을 그 끝 줄에 준다.
fn drawn(e: &mut DocEngine, t: &TableRef) -> Option<(Vec<f32>, usize)> {
    let page = e.core_for_test().get_page_of_position_native(t.section as usize, t.para as usize).ok()?;
    let page = serde_json::from_str::<serde_json::Value>(&page).ok()?["page"].as_u64()? as u32;
    let mut cells: BTreeMap<(u16, u16), (u16, f32)> = BTreeMap::new();
    let (mut rows, mut parts) = (0, 0);
    let mut prev: Vec<TableCellBox> = Vec::new();
    for p in page..e.core_for_test().page_count() {
        let here: Vec<_> = e.tables(&[p]).ok()?.pages.into_iter().flat_map(|p| p.tables).filter(|x| x.at == *t).collect();
        if here.is_empty() && (parts > 0 || p > page + 2) {
            break;
        }
        for part in here {
            // 앞 조각이 지난 제목 줄은 되풀이된 것이다. 앞 조각이 그 줄에서 끝났으면 높이까지 같고 다음 줄이 함께 있을 때만 그렇다.
            let end = |cs: &[TableCellBox]| cs.iter().map(|c| c.row).max();
            let again = |c: &TableCellBox| prev.iter().any(|p| (p.row, p.col) == (c.row, c.col) && (p.h - c.h).abs() < 0.5);
            let title = |c: &TableCellBox| c.row < part.title_rows && (end(&prev) > Some(c.row) || (end(&prev) == Some(c.row) && end(&part.cells) > end(&prev) && again(c)));
            for c in part.cells.iter().filter(|c| !title(c)) {
                cells.entry((c.row, c.col)).or_insert((c.row_span, 0.0)).1 += c.h;
            }
            prev = part.cells;
            (rows, parts) = (usize::from(part.rows), parts + 1);
        }
    }
    let mut out = vec![0.0f32; rows];
    let mut spans = Vec::new();
    for (&(row, _), &(span, h)) in &cells {
        let row = usize::from(row);
        if span == 1 {
            out[row] = out[row].max(h);
        } else {
            spans.push((row + usize::from(span), row, h));
        }
    }
    spans.sort_by(|a, b| (a.0, b.1).cmp(&(b.0, a.1)));
    for (end, row, h) in spans {
        let sum: f32 = out[row..end].iter().sum();
        // 네모는 0.1px로 반올림돼 온다.
        if h > sum + 0.3 {
            out[end - 1] += h - sum;
        }
    }
    (parts > 0).then_some((out, parts))
}

/// 그 줄의 칸이 글(저장된 줄)만으로 차지하는 높이(px). 개체가 든 칸이 있으면 None.
fn text_height(t: &Table, row: u16) -> Option<f32> {
    let mut most = 0;
    for c in t.cells.iter().filter(|c| c.row == row && c.row_span == 1) {
        if c.paragraphs.iter().any(|p| !p.controls.is_empty()) {
            return None;
        }
        let own = |c: i16, t: i16, own: bool| i32::from(if own && c >= 0 { c } else { t });
        let pad = own(c.padding.top, t.padding.top, c.apply_inner_margin) + own(c.padding.bottom, t.padding.bottom, c.apply_inner_margin);
        let lines = c.paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| l.vertical_pos + l.line_height).max().unwrap_or(0);
        most = most.max(lines + pad);
    }
    Some(most as f32 / 75.0)
}

/// 표본 한 문서에서 잴 표의 수와 줄 하나에 정할 높이(10mm).
const TABLES_PER_DOC: usize = 3;
const TEN_MM_HU: u32 = 2835;

/// 잴 표: 갈래 이름, 표, 높이를 정할 줄, 높이 같게도 해 볼까.
type Pick = (&'static str, TableRef, usize, bool);

/// 고칠 수 있는 최상위 표를 문서마다 몇 개. 표마다 가운데 줄, 첫 줄, 끝 줄을 차례로 고른다.
fn plain_tables(e: &mut DocEngine) -> Option<Vec<Pick>> {
    let base = e.editability().editable.then(|| e.ensure_base_for_test().ok()).flatten()?;
    let mut open = Vec::new();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let free = base.unit_open(s as u32, p as u32) && !base.lock_at(s as u32, p as u32, &[], Need::Whole);
            for (i, c) in para.controls.iter().enumerate() {
                let Control::Table(t) = c else { continue };
                if free && t.row_count > 1 && open.len() < TABLES_PER_DOC {
                    let n = usize::from(t.row_count);
                    let row = [n / 2, 0, n - 1][open.len()];
                    open.push(("", PicRef { section: s as u32, para: p as u32, cell: vec![], control: i as u32 }, row, open.is_empty()));
                }
            }
        }
    }
    Some(open)
}

/// 드문 모양의 표를 문서마다 몇 개: 높이가 0인 줄이 있는 본문 표(높이가 있는 첫 줄과 끝 줄)와 칸 안에 글자처럼 놓인 표(끝 줄).
fn rare_tables(e: &mut DocEngine) -> Option<Vec<Pick>> {
    const EACH: usize = 6;
    fn inline_in_cells(p: &Paragraph, at: &TableRef, out: &mut Vec<Pick>) {
        for (i, c) in p.controls.iter().enumerate() {
            let Control::Table(t) = c else { continue };
            let lines = t.cells.iter().flat_map(|c| &c.paragraphs).any(|p| !p.line_segs.is_empty());
            if !at.cell.is_empty() && t.common.treat_as_char && t.row_count > 1 && lines {
                out.push(("칸 안 표: ", PicRef { control: i as u32, ..at.clone() }, usize::from(t.row_count) - 1, true));
            }
            for (k, cell) in t.cells.iter().enumerate() {
                for (n, p) in cell.paragraphs.iter().enumerate() {
                    let step = CellStep { control: i as u32, cell: k as u32, para: n as u32 };
                    inline_in_cells(p, &PicRef { cell: [at.cell.clone(), vec![step]].concat(), ..at.clone() }, out);
                }
            }
        }
    }
    let (mut flat, mut inline) = (Vec::new(), Vec::new());
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let at = PicRef { section: s as u32, para: p as u32, cell: vec![], control: 0 };
            inline_in_cells(para, &at, &mut inline);
            for (i, c) in para.controls.iter().enumerate() {
                let Control::Table(t) = c else { continue };
                // 합친 칸만 시작하는 줄이 있어야 높이가 0일 수 있다.
                let merged_only = |r| t.cells.iter().any(|c| c.row == r) && !t.cells.iter().any(|c| c.row == r && c.row_span == 1);
                if t.row_count > 1 && (0..t.row_count).any(merged_only) {
                    flat.push(PicRef { control: i as u32, ..at.clone() });
                }
            }
        }
    }
    if flat.is_empty() && inline.is_empty() {
        return Some(Vec::new());
    }
    let base = e.editability().editable.then(|| e.ensure_base_for_test().ok()).flatten()?;
    let free = |t: &TableRef| base.unit_open(t.section, t.para) && !base.lock_at(t.section, t.para, &t.cell, Need::Whole);
    inline.retain(|x| free(&x.1));
    inline.truncate(EACH);
    let mut out = inline;
    let mut found = 0;
    for t in flat.into_iter().filter(free) {
        let Some((rows, _)) = drawn(e, &t).filter(|_| found < EACH) else { continue };
        let starts = |r: usize| table(e.core_for_test(), &t).cells.iter().any(|c| usize::from(c.row) == r);
        if rows.iter().enumerate().any(|(r, h)| *h < 0.5 && starts(r)) {
            let tall = |r: &usize| rows[*r] >= 1.0;
            let (first, last) = ((0..rows.len()).find(tall), (0..rows.len()).rfind(tall));
            out.extend(first.map(|r| ("높이 0인 줄이 있는 표: ", t.clone(), r, true)));
            out.extend(last.filter(|r| Some(*r) != first).map(|r| ("높이 0인 줄이 있는 표: ", t.clone(), r, false)));
            found += 1;
        }
    }
    Some(out)
}

/// 고른 표에서 줄 높이와 높이 같게를 해 본다. 고른 줄은 바란 값(글이 더 높으면 글 높이)이고, 고르지 않은 줄은 그대로이며,
/// 다시 연 저장본도 화면과 같은가. 어긋난 갈래마다 표를 하나씩 센다.
fn run_sizes(o: Vec<u8>, pick: fn(&mut DocEngine) -> Option<Vec<Pick>>) -> Vec<(&'static str, String)> {
    let Ok(mut e) = DocEngine::open(&o) else { return vec![("열기", "안 됨".into())] };
    let Some(open) = pick(&mut e) else { return vec![("열기", "못 고침".into())] };
    let mut out = Vec::new();
    for (kind, t, row, even) in open {
        let Some((before, parts)) = drawn(&mut e, &t) else { continue };
        let n = before.len();
        if before[row] < 1.0 {
            out.push(("줄", format!("{kind}가린 줄")));
            continue;
        }
        // 고른 줄의 그려진 높이가 바란 값이거나, 바란 값보다 높은 글의 높이인가.
        let right = |core: &DocumentCore, back: Option<&DocumentCore>, now: f32, want: f32| {
            let text = |c: &DocumentCore| text_height(table(c, &t), row as u16);
            let texts = [text(core), back.and_then(text)];
            if (now - want).abs() <= 1.0 || now > want && texts.iter().flatten().any(|h| (now - h).abs() <= 2.0) {
                None
            } else if texts[0].is_none() && now > want {
                Some("개체가 든 줄이라 더 높음")
            } else {
                Some("고른 줄 다름")
            }
        };
        let one = |height: u32| EditCmd::TableRowHeight { table: t.clone(), top: row as u16, bottom: row as u16, height };
        let low = ((before[row] * 0.8 * 75.0) as u32).max(*ROW_HEIGHT_HU.start());
        let mut cmds = vec![("10mm", one(TEN_MM_HU), Some(TEN_MM_HU)), ("20% 낮게", one(low), Some(low))];
        let whole = rg(0, 0, n as u16 - 1, table(e.core_for_test(), &t).col_count - 1);
        if even {
            cmds.push(("높이 같게", equalize(&t, whole, EqualAxis::Height), None));
        }
        for (what, cmd, want) in cmds {
            let mut e = DocEngine::open(&o).unwrap();
            if let Err(x) = e.apply(&[cmd], 0) {
                out.push((what, format!("{kind}거절 {:?}", x.code)));
                continue;
            }
            let Some((now, then_parts)) = drawn(&mut e, &t) else {
                out.push((what, format!("{kind}표가 안 그려짐")));
                continue;
            };
            let mut bad = Vec::new();
            if want.is_some() && now.iter().zip(&before).enumerate().any(|(i, (a, b))| i != row && (a - b).abs() > 2.0) {
                bad.push("고르지 않은 줄이 움직임".to_string());
            }
            if want.is_none() && now.iter().any(|h| (h - now[0]).abs() > 1.0) {
                bad.push("안 고름".into());
            }
            let saved = save(&mut e).map(|b| DocEngine::open(&b).unwrap());
            match saved {
                Err(why) => bad.push(format!("저장 거절 {why}")),
                Ok(mut back) => {
                    let same = drawn(&mut back, &t).is_some_and(|(then, _)| then.len() == now.len() && then.iter().zip(&now).all(|(a, b)| (a - b).abs() <= 1.0));
                    if !same {
                        bad.push("저장본 다름".into());
                    }
                    let want = want.map(|w| w as f32 / 75.0);
                    if let Some(why) = want.and_then(|w| right(e.core_for_test(), Some(back.core_for_test()), now[row], w)) {
                        bad.push(why.into());
                    }
                }
            }
            let split = if parts.max(then_parts) > 1 { "나뉜 표: " } else { "" };
            out.push((what, format!("{kind}{split}표")));
            if bad.is_empty() {
                bad.push("맞음".into());
            }
            out.extend(bad.into_iter().map(|b| (what, format!("{kind}{split}{b}"))));
        }
    }
    out
}

#[test]
#[ignore = "표본: BITGEUL_CORPUS_DIR"]
fn corpus_sizes() {
    over_corpus(|o| run_sizes(o, plain_tables));
}

#[test]
#[ignore = "표본: BITGEUL_CORPUS_DIR"]
fn corpus_rare_sizes() {
    over_corpus(|o| run_sizes(o, rare_tables));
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
            let which = if why.starts_with("통과, 값 같음") || why.ends_with("표") || why.ends_with("맞음") { String::new() } else { format!(" {:?}", &v[..v.len().min(60)]) };
            println!("LOOK {ext} | {what} | {why} | {}{which}", v.len());
        }
    }
}
