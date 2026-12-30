//! 새 표·표 지우기와 연산 때 막기(M3e T7).
//! `cargo test -p bitgeul-core --all-features --test table_create`
//! 측정: `cargo test -p bitgeul-core --all-features --release --test table_create -- --ignored side_effect_check_timing --nocapture`
#![cfg(feature = "testkit")]

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::preserve::{merge, table_walk, verify, verify_units, PreserveOptions, UnitLock};
use bitgeul_core::protocol::{
    CellStep, DocFormat, EditCmd, EditResult, ErrorCode, PicRef, Placement, TableRef, TextPos, HU_PER_PX, NEW_TABLE_SIDE_GAP_HU,
};
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, hwp_fixture, locked_table_fixture, png_bytes, table_fixture2, TABLE2_FIRST_CONTROL,
    TABLE2_MAIN_PARA,
};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::{Table, TablePageBreak};
use rhwp::DocumentCore;
use serde_json::Value;

// ---- 자리 ----

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn t_at(para: u32, control: u32) -> TableRef {
    PicRef { section: 0, para, cell: Vec::new(), control }
}

fn main_t() -> TableRef {
    t_at(TABLE2_MAIN_PARA, 0)
}

/// 큰 표 칸 13(3,3)의 칸 문단 1에 든 안쪽 2×2 표.
fn inner_t() -> TableRef {
    PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: vec![CellStep { control: 0, cell: 13, para: 1 }], control: 0 }
}

/// 큰 표 칸 0(0,0) 칸 문단 0의 글 자리.
fn main_cell0(offset: u32) -> TextPos {
    TextPos { section: 0, para: TABLE2_MAIN_PARA, offset, cell: vec![CellStep { control: 0, cell: 0, para: 0 }] }
}

fn paras(core: &DocumentCore) -> &[Paragraph] {
    &core.document().sections[0].paragraphs
}

fn table<'a>(core: &'a DocumentCore, r: &TableRef) -> &'a Table {
    let mut p: &Paragraph = &paras(core)[r.para as usize];
    for s in &r.cell {
        let Some(Control::Table(t)) = p.controls.get(s.control as usize) else { panic!("칸 길이 표가 아님") };
        p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    match p.controls.get(r.control as usize) {
        Some(Control::Table(t)) => t,
        _ => panic!("표가 아님"),
    }
}

/// 구역 0의 표 수(칸 안 표 포함).
fn table_count(core: &DocumentCore) -> usize {
    fn visit(p: &Paragraph) -> usize {
        p.controls
            .iter()
            .map(|c| match c {
                Control::Table(t) => 1 + t.cells.iter().flat_map(|c| &c.paragraphs).map(visit).sum::<usize>(),
                _ => 0,
            })
            .sum()
    }
    paras(core).iter().map(visit).sum()
}

fn export(e: &DocEngine, hwpx: bool) -> Vec<u8> {
    let core = e.core_for_test();
    if hwpx {
        core.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        core.export_hwp_native().expect("hwp 내보내기")
    }
}

fn reopen(e: &DocEngine, hwpx: bool) -> DocumentCore {
    DocumentCore::from_bytes(&export(e, hwpx)).expect("다시 열기")
}

fn apply1(e: &mut DocEngine, cmd: EditCmd) -> EditResult {
    e.apply(&[cmd], 0).expect("표 명령")
}

fn err_code(e: &mut DocEngine, cmd: EditCmd) -> ErrorCode {
    e.apply(&[cmd], 0).expect_err("거절돼야 함").code
}

fn para_count(e: &DocEngine) -> usize {
    paras(e.core_for_test()).len()
}

/// 편집 지도 길이가 모형 문단 수와 같다(손대지 않은 구역이면 지도가 없다).
fn journal_matches(e: &DocEngine) {
    if let Some(m) = e.journal().section(0) {
        assert_eq!(m.len(), para_count(e), "편집 지도 문단 수 == 모형 문단 수");
    }
}

/// 쪽 0 단 너비(HU). 엔진 `place_width`의 본문 셈과 같다.
fn page_col_hu(core: &DocumentCore) -> u32 {
    let v: Value = serde_json::from_str(&core.get_page_info_native(0).unwrap()).unwrap();
    let min = v["columns"].as_array().unwrap().iter().filter_map(|c| c["width"].as_f64()).fold(f64::INFINITY, f64::min);
    (min * f64::from(HU_PER_PX)).round() as u32
}

/// 첫 줄 칸들의 너비.
fn row0_widths(t: &Table) -> Vec<u32> {
    let mut v: Vec<(u16, u32)> = t.cells.iter().filter(|c| c.row == 0).map(|c| (c.col, c.width)).collect();
    v.sort_unstable();
    v.into_iter().map(|(_, w)| w).collect()
}

/// 고른 너비: 몫, 마지막에 나머지.
fn even(total: u32, cols: u32) -> Vec<u32> {
    let mut v = vec![total / cols; cols as usize];
    if let Some(last) = v.last_mut() {
        *last += total % cols;
    }
    v
}

/// 표 모양 지문(다시 열어 견준다): 줄·칸 수와 칸마다 (줄, 칸, 너비).
fn shape(t: &Table) -> (u16, u16, Vec<(u16, u16, u32)>) {
    (t.row_count, t.col_count, t.cells.iter().map(|c| (c.row, c.col, c.width)).collect())
}

/// 문단의 저장 줄 끝(세로 자리 + 줄 높이 + 줄 간격).
fn seg_end(p: &Paragraph) -> Option<i32> {
    p.line_segs.last().map(|s| s.vertical_pos + s.line_height + s.line_spacing)
}

fn first_vpos(p: &Paragraph) -> Option<i32> {
    p.line_segs.first().map(|s| s.vertical_pos)
}

/// 문단 `i`(줄 있는 문단)의 줄 끝과 그 뒤 첫 줄 있는 문단의 첫 줄 세로 자리. 줄 없는 문단(hwpx 빈 문단)은 건너뛴다.
fn flow_at(ps: &[Paragraph], i: usize) -> Option<(i32, i32)> {
    let end = seg_end(&ps[i])?;
    let next = ps.get(i + 1..)?.iter().find_map(first_vpos)?;
    Some((end, next))
}

/// `table_fixture2`의 문단 1("표 앞 문단") 끝에서 나눠 빈 문단 2를 만든다(큰 표는 문단 3이 된다).
fn with_empty_para(e: &mut DocEngine) {
    let len = e.core_for_test().get_paragraph_length_native(0, 1).unwrap() as u32;
    apply1(e, EditCmd::SplitParagraph { at: body(1, len) });
    assert!(paras(e.core_for_test())[2].text.is_empty() && paras(e.core_for_test())[2].controls.is_empty());
}

// ---- 새 표 ----

#[test]
fn create_in_body_even_widths() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        with_empty_para(&mut e);
        let n0 = para_count(&e);
        let w = page_col_hu(e.core_for_test());
        let r = apply1(&mut e, EditCmd::TableCreate { at: body(2, 0), rows: 3, cols: 4 });
        let new_t = t_at(2, 0);
        let t = table(e.core_for_test(), &new_t);
        assert_eq!((t.row_count, t.col_count), (3, 4));
        let widths = row0_widths(t);
        assert_eq!(widths, even(w - NEW_TABLE_SIDE_GAP_HU, 4), "hwpx={hwpx}");
        assert_eq!(widths.iter().sum::<u32>(), w - NEW_TABLE_SIDE_GAP_HU);
        // 빈 문단은 표 문단으로 바뀌고 표 아래 빈 문단이 하나 생긴다.
        assert_eq!(para_count(&e), n0 + 1, "hwpx={hwpx}");
        journal_matches(&e);
        // 결과 커서는 새 표 (0,0) 칸 첫 자리, 칸 선택은 없다.
        let mut want = body(2, 0);
        want.cell.push(CellStep { control: 0, cell: 0, para: 0 });
        assert_eq!(r.caret.pos, want);
        assert!(r.cells.is_none());
        // 다시 열어 같다.
        let back = reopen(&e, hwpx);
        assert_eq!(shape(table(&back, &new_t)), shape(table(e.core_for_test(), &new_t)), "hwpx={hwpx}");
        assert_eq!(table_walk(&back), table_walk(e.core_for_test()), "hwpx={hwpx}");
    }
}

#[test]
fn create_in_text_middle_splits() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let n0 = para_count(&e);
    let r = apply1(&mut e, EditCmd::TableCreate { at: body(1, 2), rows: 2, cols: 2 });
    let ps = paras(e.core_for_test());
    // 결과 고정: 앞 글 | 표 | 표 아래 빈 문단 | 뒤 글 (rhwp `create_table_with_options_native` 문단 가운데 갈래).
    assert_eq!(ps.len(), n0 + 3);
    assert_eq!(ps[1].text, "표 ");
    assert!(matches!(ps[2].controls.first(), Some(Control::Table(_))));
    assert!(ps[3].text.is_empty() && ps[3].controls.is_empty());
    assert_eq!(ps[4].text, "앞 문단");
    // 큰 표는 세 문단 밀렸다.
    assert_eq!(table(e.core_for_test(), &t_at(TABLE2_MAIN_PARA + 3, 0)).row_count, 4);
    journal_matches(&e);
    assert_eq!(r.caret.pos.para, 2);
    assert_eq!(r.caret.pos.cell, vec![CellStep { control: 0, cell: 0, para: 0 }]);
    let back = reopen(&e, false);
    assert_eq!(table_walk(&back), table_walk(e.core_for_test()));
}

#[test]
fn create_in_cell() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let outer0 = shape(table(e.core_for_test(), &main_t()));
        let n0 = para_count(&e);
        let host = &table(e.core_for_test(), &main_t()).cells[0];
        let pad = host.padding.left as u32 + host.padding.right as u32;
        let inner_w = host.width - pad;
        let len = e.core_for_test().get_cell_paragraph_length_native(0, TABLE2_MAIN_PARA as usize, 0, 0, 0).unwrap() as u32;
        let r = apply1(&mut e, EditCmd::TableCreate { at: main_cell0(len), rows: 2, cols: 2 });
        // 바깥 표 칸 수·너비 그대로, 최상위 문단 수 그대로.
        assert_eq!(shape(table(e.core_for_test(), &main_t())), outer0, "hwpx={hwpx}");
        assert_eq!(para_count(&e), n0);
        journal_matches(&e);
        // 새 표는 칸 0의 글 뒤 문단(칸 문단 1)에 든다.
        let step = r.caret.pos.cell[0];
        assert_eq!((step.control, step.cell), (0, 0));
        let new_t = PicRef { section: 0, para: TABLE2_MAIN_PARA, cell: vec![step], control: r.caret.pos.cell[1].control };
        let t = table(e.core_for_test(), &new_t);
        assert_eq!((t.row_count, t.col_count), (2, 2));
        let widths = row0_widths(t);
        assert_eq!(widths, even(inner_w - NEW_TABLE_SIDE_GAP_HU, 2), "hwpx={hwpx}");
        assert!(widths.iter().sum::<u32>() <= inner_w - NEW_TABLE_SIDE_GAP_HU);
        assert_eq!(r.caret.pos.cell[1].cell, 0);
        assert_eq!(r.caret.pos.cell.len(), 2);
        let back = reopen(&e, hwpx);
        assert_eq!(table_walk(&back), table_walk(e.core_for_test()), "hwpx={hwpx}");
    }
}

#[test]
fn create_at_last_para_end() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let n0 = para_count(&e);
        let last = (n0 - 1) as u32;
        let len = e.core_for_test().get_paragraph_length_native(0, last as usize).unwrap() as u32;
        let r = apply1(&mut e, EditCmd::TableCreate { at: body(last, len), rows: 2, cols: 3 });
        let ps = paras(e.core_for_test());
        // 표만 든 마지막 문단 끝: 그 뒤에 표 문단, 그 아래 빈 문단(문서 끝).
        assert_eq!(ps.len(), n0 + 2, "hwpx={hwpx}");
        assert!(matches!(ps[n0].controls.first(), Some(Control::Table(t)) if t.col_count == 3));
        let end = ps.last().unwrap();
        assert!(end.text.is_empty() && end.controls.is_empty(), "문서 끝은 빈 문단");
        journal_matches(&e);
        assert_eq!(r.caret.pos.para, n0 as u32);
        let back = reopen(&e, hwpx);
        assert_eq!(paras(&back).len(), n0 + 2);
        assert_eq!(table_walk(&back), table_walk(e.core_for_test()), "hwpx={hwpx}");
    }
}

#[test]
fn create_too_narrow() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let b0 = export(&e, false);
    let rev = e.revision();
    assert_eq!(err_code(&mut e, EditCmd::TableCreate { at: main_cell0(0), rows: 1, cols: 20 }), ErrorCode::TableTooNarrow);
    assert_eq!(e.revision(), rev);
    assert!(export(&e, false) == b0, "거절하면 문서 그대로");
    // 본문 20칸은 된다(칸 ≥ 최소 너비).
    apply1(&mut e, EditCmd::TableCreate { at: body(1, 0), rows: 1, cols: 20 });
}

#[test]
fn create_bad_position() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let len = e.core_for_test().get_paragraph_length_native(0, 1).unwrap() as u32;
    for at in [body(99, 0), body(1, len + 1), TextPos { section: 3, para: 0, offset: 0, cell: Vec::new() }] {
        assert_eq!(err_code(&mut e, EditCmd::TableCreate { at: at.clone(), rows: 2, cols: 2 }), ErrorCode::BadPosition, "{at:?}");
    }
    let mut bad_cell = main_cell0(0);
    bad_cell.cell[0].cell = 99;
    assert_eq!(err_code(&mut e, EditCmd::TableCreate { at: bad_cell, rows: 2, cols: 2 }), ErrorCode::BadPosition);
}

#[test]
fn create_undo_bytes_and_redo() {
    for hwpx in [false, true] {
        for at in [body(1, 2), main_cell0(0)] {
            let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
            let b0 = export(&e, hwpx);
            let w0 = table_walk(e.core_for_test());
            let n0 = para_count(&e);
            apply1(&mut e, EditCmd::TableCreate { at: at.clone(), rows: 2, cols: 2 });
            if at.cell.is_empty() {
                // 문단 수가 바뀌었으니 사본으로 되돌린다.
                assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Snapshot, "hwpx={hwpx}");
            }
            let w1 = table_walk(e.core_for_test());
            let n1 = para_count(&e);
            e.undo(10).unwrap().expect("되돌림");
            assert_eq!(para_count(&e), n0);
            journal_matches(&e);
            assert_eq!(table_walk(e.core_for_test()), w0, "hwpx={hwpx} {at:?}");
            assert!(export(&e, hwpx) == b0, "되돌린 뒤 바이트가 처음과 같다: hwpx={hwpx} {at:?}");
            e.redo(20).unwrap().expect("다시 함");
            assert_eq!(para_count(&e), n1);
            journal_matches(&e);
            assert_eq!(table_walk(e.core_for_test()), w1, "hwpx={hwpx} {at:?}");
        }
    }
}

// ---- 새 표와 쪽 나눔 ----

/// 저장본을 제품 길로 만든다: 내보내기 → 병합 → 단위 검사 → 검증.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 쪽마다의 (쪽, 표 네모, 칸 네모들)과 종이 높이.
type Boxes = Vec<(u32, [f32; 4], Vec<(u16, u16, [f32; 4])>)>;

fn boxes(e: &mut DocEngine, control_para: u32) -> Boxes {
    let pages: Vec<u32> = (0..e.core_for_test().page_count()).collect();
    let mut out = Vec::new();
    for chunk in pages.chunks(8) {
        for p in e.tables(chunk).unwrap().pages {
            for t in p.tables.into_iter().filter(|t| t.at.para == control_para && t.at.cell.is_empty()) {
                let cells = t.cells.iter().map(|c| (c.row, c.col, [c.x, c.y, c.w, c.h])).collect();
                out.push((p.page, [t.x, t.y, t.w, t.h], cells));
            }
        }
    }
    out
}

/// 쪽마다 같은 줄이 같은 크기로 놓인다. 위쪽 자리는 표의 위 바깥 여백(283HU, 3.8px)까지 다를 수 있다: 빈 hwp 문서 맨 위의
/// 긴 표는 다시 열면 rhwp가 첫 조각에서만 그 여백을 그리지 않는다.
fn same_look(a: &Boxes, b: &Boxes) {
    assert_eq!(a.len(), b.len(), "조각 수");
    for ((pa, ta, ca), (pb, tb, cb)) in a.iter().zip(b) {
        assert_eq!((pa, ta[0], ta[2], ta[3], ca.len()), (pb, tb[0], tb[2], tb[3], cb.len()));
        let dy = tb[1] - ta[1];
        assert!(dy.abs() < 3.9, "쪽 {pa}: 위쪽 자리 {} {}", ta[1], tb[1]);
        for ((ra, xa, ba), (rb, xb, bb)) in ca.iter().zip(cb) {
            assert_eq!((ra, xa, ba[0], ba[2], ba[3]), (rb, xb, bb[0], bb[2], bb[3]));
            assert!((bb[1] - ba[1] - dy).abs() < 0.2, "쪽 {pa} 칸 {ra},{xa}");
        }
    }
}

fn page_height(core: &DocumentCore, page: u32) -> f32 {
    let v: Value = serde_json::from_str(&core.get_page_info_native(page).unwrap()).unwrap();
    v["height"].as_f64().unwrap() as f32
}

/// 한 쪽보다 긴 새 표는 한컴 새 표처럼 줄 단위로 쪽에서 나뉜다. 모든 칸이 종이 안에 있고, 저장본을 다시 연 모습도 같다.
#[test]
fn a_long_new_table_splits_by_rows() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        let hwpx = format == DocFormat::Hwpx;
        let blank = blank_bytes(format).unwrap();
        for (o, at) in [(blank, body(0, 0)), (table_fixture2(hwpx), body(1, 2))] {
            let mut e = DocEngine::open(&o).unwrap();
            let r = apply1(&mut e, EditCmd::TableCreate { at, rows: 100, cols: 3 });
            let t = table(e.core_for_test(), &t_at(r.caret.pos.para, r.caret.pos.cell[0].control));
            assert_eq!(t.page_break, TablePageBreak::RowBreak);
            assert!(t.repeat_header && t.cells.iter().all(|c| !c.is_header), "한컴 새 표: 되풀이는 켜 있고 제목 칸은 없다");
            let now = boxes(&mut e, r.caret.pos.para);
            assert!(now.len() > 1, "hwpx={hwpx}: 여러 쪽");
            let mut seen: Vec<(u16, u16)> = Vec::new();
            for (page, _, cells) in &now {
                let h = page_height(e.core_for_test(), *page);
                for (row, col, b) in cells {
                    assert!(b[1] >= 0.0 && b[1] + b[3] <= h, "hwpx={hwpx}: {row},{col} 쪽 {page} 밖");
                    seen.push((*row, *col));
                }
            }
            let want: Vec<(u16, u16)> = (0..100).flat_map(|r| (0..3).map(move |c| (r, c))).collect();
            assert_eq!(seen, want, "hwpx={hwpx}: 모든 칸이 한 번씩, 차례대로");
            let saved = save(&mut e);
            let mut back = DocEngine::open(&saved).unwrap();
            assert_eq!(back.core_for_test().page_count(), e.core_for_test().page_count());
            same_look(&boxes(&mut back, r.caret.pos.para), &now);
            e.undo(10).unwrap().expect("되돌림");
            assert!(save(&mut e) == o, "hwpx={hwpx}: 되돌리면 받은 바이트");
        }
    }
}

/// 한 쪽에 드는 새 표는 나뉘지 않는 표와 같은 자리에 놓인다.
#[test]
fn a_short_new_table_stays_where_it_was() {
    for hwpx in [false, true] {
        for (at, rows) in [(body(1, 0), 2u16), (body(1, 2), 5), (body(1, 5), 12)] {
            let o = table_fixture2(hwpx);
            let mut e = DocEngine::open(&o).unwrap();
            let r = apply1(&mut e, EditCmd::TableCreate { at, rows, cols: 3 });
            let now = boxes(&mut e, r.caret.pos.para);
            let mut plain = reopen(&e, hwpx);
            plain
                .set_table_properties_native(0, r.caret.pos.para as usize, r.caret.pos.cell[0].control as usize, r#"{"pageBreak":0,"repeatHeader":false}"#)
                .unwrap();
            let bytes = if hwpx { plain.export_hwpx_native() } else { plain.export_hwp_native() }.unwrap();
            let mut plain = DocEngine::open(&bytes).unwrap();
            assert_eq!(table(plain.core_for_test(), &t_at(r.caret.pos.para, r.caret.pos.cell[0].control)).page_break, TablePageBreak::None);
            assert_eq!(plain.core_for_test().page_count(), e.core_for_test().page_count());
            assert_eq!(boxes(&mut plain, r.caret.pos.para), now, "hwpx={hwpx} 줄 {rows}");
        }
    }
}

// ---- 표 지우기 ----

#[test]
fn delete_table_body_and_caret() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let c0 = table_count(e.core_for_test());
        let n0 = para_count(&e);
        let r = apply1(&mut e, EditCmd::TableDelete { table: t_at(4, 0) });
        assert_eq!(table_count(e.core_for_test()), c0 - 1);
        assert_eq!(para_count(&e), n0, "표 지우기는 문단 수를 바꾸지 않는다");
        journal_matches(&e);
        assert!(paras(e.core_for_test())[4].controls.is_empty());
        assert_eq!(r.caret.pos, body(4, 0), "표가 있던 컨트롤 자리");
        assert!(r.cells.is_none());
        let back = reopen(&e, hwpx);
        assert_eq!(table_walk(&back), table_walk(e.core_for_test()), "hwpx={hwpx}");
    }
}

#[test]
fn delete_table_in_first_para() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let c0 = table_count(e.core_for_test());
        let n0 = para_count(&e);
        let ctrl0 = paras(e.core_for_test())[0].controls.len();
        let r = apply1(&mut e, EditCmd::TableDelete { table: t_at(0, TABLE2_FIRST_CONTROL) });
        assert_eq!(table_count(e.core_for_test()), c0 - 1);
        assert_eq!(para_count(&e), n0);
        journal_matches(&e);
        // 구역·단 정의는 남는다.
        assert_eq!(paras(e.core_for_test())[0].controls.len(), ctrl0 - 1);
        assert_eq!((r.caret.pos.para, r.caret.pos.cell.len()), (0, 0));
        // 표 뒤 문단들은 그대로 이어진다.
        assert_eq!(paras(e.core_for_test())[1].text, "표 앞 문단");
        assert_eq!(table(e.core_for_test(), &main_t()).row_count, 4);
        let back = reopen(&e, hwpx);
        assert_eq!(table_walk(&back), table_walk(e.core_for_test()), "hwpx={hwpx}");
    }
}

#[test]
fn delete_nested_table() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        let outer0 = shape(table(e.core_for_test(), &main_t()));
        let c0 = table_count(e.core_for_test());
        let r = apply1(&mut e, EditCmd::TableDelete { table: inner_t() });
        assert_eq!(table_count(e.core_for_test()), c0 - 1);
        assert_eq!(shape(table(e.core_for_test(), &main_t())), outer0, "바깥 표 그대로 hwpx={hwpx}");
        journal_matches(&e);
        assert_eq!(r.caret.pos.para, TABLE2_MAIN_PARA);
        assert_eq!(r.caret.pos.cell, inner_t().cell);
        let back = reopen(&e, hwpx);
        assert_eq!(table_walk(&back), table_walk(e.core_for_test()), "hwpx={hwpx}");
    }
}

#[test]
fn delete_undo_bytes() {
    for hwpx in [false, true] {
        for t in [t_at(4, 0), t_at(0, TABLE2_FIRST_CONTROL), main_t(), inner_t()] {
            let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
            let b0 = export(&e, hwpx);
            let w0 = table_walk(e.core_for_test());
            apply1(&mut e, EditCmd::TableDelete { table: t.clone() });
            let w1 = table_walk(e.core_for_test());
            e.undo(10).unwrap().expect("되돌림");
            assert_eq!(table_walk(e.core_for_test()), w0, "hwpx={hwpx} {t:?}");
            journal_matches(&e);
            assert!(export(&e, hwpx) == b0, "되돌린 뒤 바이트가 처음과 같다: hwpx={hwpx} {t:?}");
            e.redo(20).unwrap().expect("다시 함");
            assert_eq!(table_walk(e.core_for_test()), w1, "hwpx={hwpx} {t:?}");
        }
    }
}

/// 표를 지운 뒤 뒤 문단의 저장 줄 세로 자리가 표를 품은 문단의 줄 끝을 따라간다(rhwp 지우기 계열이 되밀지 않는 경우
/// 보정, `engine/picture.rs` `shift_after_delete`와 같은 뜻). 그 뒤 문단 사이 간격은 그대로다.
#[test]
fn delete_keeps_following_vpos_flow() {
    for hwpx in [false, true] {
        for t in [main_t(), inner_t(), t_at(0, TABLE2_FIRST_CONTROL)] {
            let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
            let host = t.para as usize;
            let flowed = |core: &DocumentCore| {
                let ps = paras(core);
                (host..ps.len() - 1).map(|i| flow_at(ps, i)).collect::<Vec<_>>()
            };
            let before = flowed(e.core_for_test());
            apply1(&mut e, EditCmd::TableDelete { table: t.clone() });
            let after = flowed(e.core_for_test());
            // 표를 품은 문단의 줄 끝이 움직인 만큼 뒤 첫 줄도 움직인다.
            match (before[0], after[0]) {
                (Some((be, bn)), Some((ae, an))) => {
                    assert_eq!(an - bn, ae - be, "뒤 문단이 줄 끝을 따라간다 hwpx={hwpx} {t:?}")
                }
                (b, a) => assert_eq!(b.is_some(), a.is_some(), "줄 있음이 그대로 hwpx={hwpx} {t:?}"),
            }
            for (i, (b, a)) in before.iter().zip(&after).enumerate().skip(1) {
                if let (Some((be, bn)), Some((ae, an))) = (b, a) {
                    assert_eq!(an - ae, bn - be, "문단 {} 뒤 간격 그대로 hwpx={hwpx} {t:?}", host + i);
                }
            }
            // 넣기 전 상태로: 되돌리면 줄 자리도 처음과 같다.
            e.undo(10).unwrap().expect("되돌림");
            assert_eq!(flowed(e.core_for_test()), before, "hwpx={hwpx} {t:?}");
        }
    }
}

/// 새 표를 넣고 그 표를 지우면, 표 아래 생긴 빈 문단만큼을 빼면 뒤 문단의 줄 자리가 넣기 전 흐름과 같다:
/// 뒤 문단 첫 줄이 앞 문단 줄 끝에 이어진다.
#[test]
fn create_then_delete_vpos_flow() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&table_fixture2(hwpx)).unwrap();
        with_empty_para(&mut e);
        apply1(&mut e, EditCmd::TableCreate { at: body(2, 0), rows: 3, cols: 2 });
        apply1(&mut e, EditCmd::TableDelete { table: t_at(2, 0) });
        let ps = paras(e.core_for_test());
        for i in 1..4 {
            if let Some((end, next)) = flow_at(ps, i) {
                assert_eq!(end, next, "문단 {i} 뒤 hwpx={hwpx}");
            }
        }
        assert!(flow_at(ps, 1).is_some());
    }
}

// ---- 잠금과 부작용 막기 ----

#[test]
fn create_locked_unit_is_part_locked() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&locked_table_fixture(hwpx)).unwrap();
        // 잠긴 단위(문단 3)와 Inner 단위(문단 1) 칸 안.
        let in_inner = TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
        for at in [body(3, 0), in_inner] {
            assert_eq!(err_code(&mut e, EditCmd::TableCreate { at: at.clone(), rows: 2, cols: 2 }), ErrorCode::PartLocked, "hwpx={hwpx} {at:?}");
        }
        for t in [t_at(3, 0), t_at(1, 0)] {
            assert_eq!(err_code(&mut e, EditCmd::TableDelete { table: t.clone() }), ErrorCode::PartLocked, "hwpx={hwpx} {t:?}");
        }
        // 열린 문단은 된다.
        apply1(&mut e, EditCmd::TableCreate { at: body(4, 0), rows: 2, cols: 2 });
    }
}

#[test]
fn side_effect_check_skipped_without_locks() {
    let mut e = DocEngine::open(&table_fixture2(false)).unwrap();
    let m0 = e.side_effect_stats_for_test().0;
    apply1(&mut e, EditCmd::TableDelete { table: t_at(4, 0) });
    apply1(&mut e, EditCmd::TableCreate { at: body(1, 0), rows: 2, cols: 2 });
    assert_eq!(e.side_effect_stats_for_test().0, m0, "잠김 없는 문서는 병합을 돌려 보지 않는다");
    // 잠김이 있는 문서에서는 지우기·새 표마다 한 번, 다른 표 명령은 돌려 보지 않는다.
    let mut e = DocEngine::open(&locked_table_fixture(false)).unwrap();
    let m0 = e.side_effect_stats_for_test().0;
    apply1(&mut e, EditCmd::TableInsertRow { table: t_at(5, 0), row: 0, below: true });
    assert_eq!(e.side_effect_stats_for_test().0, m0);
    apply1(&mut e, EditCmd::TableDelete { table: t_at(5, 0) });
    assert_eq!(e.side_effect_stats_for_test().0, m0 + 1);
    apply1(&mut e, EditCmd::TableCreate { at: body(4, 0), rows: 2, cols: 2 });
    assert_eq!(e.side_effect_stats_for_test().0, m0 + 2);
}

/// 기준의 문단 3 단위(잠긴 표, 지금 판에서는 Inner)를 `Locked`로 바꾼다. Inner 단위 머리 글이 바뀌면 병합은 원본 머리를
/// 두고 받으므로(검증이 잡는다) 병합 거절을 보려면 통째로 잠긴 단위가 있어야 한다.
fn lock_unit3(e: &mut DocEngine) {
    let mut base = (*e.ensure_base_for_test().unwrap()).clone();
    base.locks[0][3] = UnitLock::Locked;
    e.replace_base_for_test(base);
}

#[test]
fn side_effect_locked_rolls_back() {
    for hwpx in [false, true] {
        for cmd in [EditCmd::TableDelete { table: t_at(5, 0) }, EditCmd::TableCreate { at: body(4, 0), rows: 2, cols: 2 }] {
            let mut e = DocEngine::open(&locked_table_fixture(hwpx)).unwrap();
            lock_unit3(&mut e);
            // 다시 하기 목록에 하나를 둔다.
            apply1(&mut e, EditCmd::InsertText { at: body(6, 0), text: "가".into() });
            e.undo(5).unwrap().expect("되돌림");
            let b0 = export(&e, hwpx);
            let w0 = table_walk(e.core_for_test());
            let rev = e.revision();
            e.force_side_effect_for_test();
            let err = e.apply(std::slice::from_ref(&cmd), 10).expect_err("부작용 막기");
            assert_eq!(err.code, ErrorCode::SideEffectLocked, "hwpx={hwpx} {cmd:?} {}", err.detail);
            assert_eq!(e.revision(), rev, "수정 번호 그대로");
            assert_eq!(table_walk(e.core_for_test()), w0);
            journal_matches(&e);
            assert!(export(&e, hwpx) == b0, "바이트가 처음과 같다 hwpx={hwpx} {cmd:?}");
            // 다시 하기 목록 그대로: 되돌렸던 글 넣기를 다시 한다.
            e.redo(20).unwrap().expect("다시 하기 남음");
            assert_eq!(paras(e.core_for_test())[6].text, "가끝");
            // 고리 없이 같은 명령은 된다.
            apply1(&mut e, cmd.clone());
        }
    }
}

#[test]
fn hwpx_create_delete_model() {
    let mut e = DocEngine::open(&table_fixture2(true)).unwrap();
    let c0 = table_count(e.core_for_test());
    // 글 처음(문단 1)에 넣으면 그 앞에 표 문단과 빈 문단이 들어 뒤 문단이 둘 밀린다.
    apply1(&mut e, EditCmd::TableCreate { at: body(1, 0), rows: 2, cols: 3 });
    let shift = |mut p: TextPos| {
        p.para += 2;
        p
    };
    apply1(&mut e, EditCmd::TableCreate { at: shift(main_cell0(0)), rows: 1, cols: 2 });
    assert_eq!(table_count(e.core_for_test()), c0 + 2);
    let mut inner = inner_t();
    inner.para += 2;
    apply1(&mut e, EditCmd::TableDelete { table: inner });
    assert_eq!(table_count(e.core_for_test()), c0 + 1);
    journal_matches(&e);
    let back = reopen(&e, true);
    assert_eq!(table_walk(&back), table_walk(e.core_for_test()));
}

#[test]
fn view_only_doc_rejects_table_cmds() {
    let mut e = DocEngine::open(&all_locked_hwpx_fixture()).unwrap();
    // 첫 고침에서 보기만으로 바뀐다.
    assert_eq!(err_code(&mut e, EditCmd::TableCreate { at: body(0, 0), rows: 2, cols: 2 }), ErrorCode::NotEditable);
    assert!(!e.editability().editable);
    assert_eq!(err_code(&mut e, EditCmd::TableCreate { at: body(0, 0), rows: 2, cols: 2 }), ErrorCode::NotEditable);
    assert_eq!(err_code(&mut e, EditCmd::TableDelete { table: t_at(0, 0) }), ErrorCode::NotEditable);
    assert_eq!(err_code(&mut e, EditCmd::TableInsertRow { table: t_at(0, 0), row: 0, below: true }), ErrorCode::NotEditable);
    assert_eq!(e.revision(), 0);
}

/// 측정: 120쪽 문서 + 잠긴 단위에서 표 지우기 한 번의 부작용 검사 시간.
#[test]
#[ignore]
fn side_effect_check_timing() {
    // 잠긴 표 문서 뒤에 큰 본문을 붙일 수 없으니, 큰 hwp 문서를 열고 잠긴 문서에서와 같은 셈(내보내기 + 병합)을 잰다.
    let mut e = DocEngine::open(&locked_table_fixture(false)).unwrap();
    let t = std::time::Instant::now();
    apply1(&mut e, EditCmd::TableDelete { table: t_at(5, 0) });
    let (calls, us) = e.side_effect_stats_for_test();
    eprintln!("잠긴 표 문서: 지우기 전체 {:?}, 검사 {} µs (부른 수 {calls})", t.elapsed(), us);

    let mut big = DocEngine::open(&hwp_fixture(120)).unwrap();
    big.force_side_effect_check_for_test();
    apply1(&mut big, EditCmd::TableCreate { at: body(5, 0), rows: 3, cols: 3 });
    let t = std::time::Instant::now();
    apply1(&mut big, EditCmd::TableDelete { table: t_at(5, 0) });
    let (calls, us) = big.side_effect_stats_for_test();
    eprintln!("hwp_fixture(120): 지우기 전체 {:?}, 검사 {} µs (부른 수 {calls})", t.elapsed(), us);
}

/// 글자처럼 놓인 그림과 각주 뒤에서도 고른 글 자리에 표가 놓인다. rhwp의 자리는 그런 것도 한 칸으로 세어, 글 자리를 그대로 주면 표가 앞에 놓였다.
#[test]
fn a_table_after_an_inline_object_goes_to_its_place() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        for in_cell in [false, true] {
            let mut e = DocEngine::open(&blank_bytes(format).unwrap()).unwrap();
            let start = if in_cell { apply1(&mut e, EditCmd::TableCreate { at: body(0, 0), rows: 1, cols: 1 }).caret.pos } else { body(0, 0) };
            let at = |para: u32, offset: u32| match &start.cell[..] {
                [] => body(para, offset),
                [step] => TextPos { cell: vec![CellStep { para, ..*step }], offset, ..start.clone() },
                _ => unreachable!(),
            };
            let name = e.put_picture(png_bytes(30, 40)).unwrap().name;
            apply1(&mut e, EditCmd::InsertText { at: at(0, 0), text: "가나다라마".into() });
            apply1(&mut e, EditCmd::InsertPicture { at: at(0, 1), name, width: Some(3000), height: Some(3000), placement: Placement::Inline });
            apply1(&mut e, EditCmd::MakeNote { at: at(0, 2), after: None });
            apply1(&mut e, EditCmd::TableCreate { at: at(0, 3), rows: 1, cols: 1 });
            let hwpx = format == DocFormat::Hwpx;
            for core in [e.core_for_test(), &reopen(&e, hwpx)] {
                let list = if in_cell { &table(core, &TableRef { section: 0, para: 0, cell: vec![], control: start.cell[0].control }).cells[0].paragraphs } else { &core.document().sections[0].paragraphs };
                let got: Vec<(&str, bool)> = list.iter().map(|p| (p.text.as_str(), p.controls.iter().any(|c| matches!(c, Control::Table(_))))).collect();
                assert_eq!((got[0], got[1].1, got[got.len() - 1]), (("가나다", false), true, ("라마", false)), "{format:?} 칸 {in_cell}: {got:?}");
            }
        }
    }
}

/// 표를 글 가운데에 넣으면 그 뒤의 책갈피와 링크도 글과 함께 표 아래로 간다. 책갈피가 표 앞에 남고 뒤 글의 모양이 밀려 저장이 거절되었다.
#[test]
fn marks_behind_a_new_table_go_with_their_text() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        for (in_cell, offset) in [(false, 2), (true, 2), (true, 0)] {
            let what = format!("{format:?} 칸 {in_cell} {offset}");
            let hwpx = format == DocFormat::Hwpx;
            let mut e = DocEngine::open(&blank_bytes(format).unwrap()).unwrap();
            let start = if in_cell { apply1(&mut e, EditCmd::TableCreate { at: body(0, 0), rows: 1, cols: 1 }).caret.pos } else { body(0, 0) };
            let at = |offset: u32| TextPos { offset, ..start.clone() };
            apply1(&mut e, EditCmd::InsertText { at: at(0), text: "가나다라마바사".into() });
            apply1(&mut e, EditCmd::SetLink { start: at(5), end: at(6), address: Some("https://example.com".into()) });
            apply1(&mut e, EditCmd::AddBookmark { at: at(4), name: "자리".into() });
            let was = export(&e, hwpx);
            apply1(&mut e, EditCmd::TableCreate { at: at(offset), rows: 1, cols: 1 });
            for core in [e.core_for_test(), &reopen(&e, hwpx)] {
                let list = if in_cell { &table(core, &TableRef { section: 0, para: 0, cell: vec![], control: start.cell[0].control }).cells[0].paragraphs } else { &core.document().sections[0].paragraphs };
                let is_table = |p: &Paragraph| p.controls.iter().any(|c| matches!(c, Control::Table(_)));
                let texts: Vec<&str> = list.iter().map(|p| if is_table(p) { "표" } else { p.text.as_str() }).collect();
                let want: &[&str] = match (in_cell, offset) {
                    (false, _) => &["가나", "표", "", "다라마바사"],
                    (true, 0) => &["표", "", "가나다라마바사"],
                    _ => &["가나", "표", "다라마바사"],
                };
                assert_eq!(texts, want, "{what}");
                let back = &list[list.len() - 1];
                assert_eq!((back.controls.len(), back.char_offsets[0]), (2, 0), "{what}");
                assert_eq!(back.field_ranges.iter().map(|r| (r.start_char_idx, r.end_char_idx)).collect::<Vec<_>>(), [(5 - offset as usize, 6 - offset as usize)], "{what}");
            }
            save(&mut e);
            e.undo(1).unwrap().unwrap();
            assert!(export(&e, hwpx) == was, "{what}: 되돌리기");
        }
    }
}
