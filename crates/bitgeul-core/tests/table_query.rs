//! 쪽 위 표 질의 `doc_tables`(M3e T8). `cargo test -p bitgeul-core --all-features --test table_query`
#![cfg(feature = "testkit")]

use std::time::Duration;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::CaptureOptions;
use bitgeul_core::protocol::{CellStep, DocTables, ErrorCode, TableCellBox, TableItem, TextPos, TABLES_PAGES_MAX};
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, long_table_fixture, EditFixture, LONG_TABLE_ROWS};
use serde_json::json;

const OFF: CaptureOptions = CaptureOptions { inner: false, top_text: false, ext_payload: false };
const INNER: CaptureOptions = CaptureOptions { inner: true, top_text: true, ext_payload: true };

fn open_with(bytes: &[u8], opt: CaptureOptions) -> DocEngine {
    let mut e = DocEngine::open(bytes).expect("열기");
    e.set_capture_options_for_test(opt);
    e
}

fn page_tables(e: &mut DocEngine, page: u32) -> Vec<TableItem> {
    let r = e.tables(&[page]).expect("쪽 표 목록");
    assert_eq!(r.pages.len(), 1);
    assert_eq!(r.pages[0].page, page);
    r.pages.into_iter().next().unwrap().tables
}

fn cell(t: &TableItem, row: u16, col: u16) -> &TableCellBox {
    t.cells.iter().find(|c| c.row == row && c.col == col).unwrap_or_else(|| panic!("칸 ({row},{col}) 없음: {:?}", t.cells))
}

fn step(control: u32, cell: u32, para: u32) -> CellStep {
    CellStep { control, cell, para }
}

#[test]
fn tables_on_page_with_cells() {
    for hwpx in [false, true] {
        for opt in [OFF, INNER] {
            let bytes = if hwpx { edit_fixture_hwpx(EditFixture::Table) } else { edit_fixture(EditFixture::Table) };
            let mut e = open_with(&bytes, opt);
            let items = page_tables(&mut e, 0);
            assert_eq!(items.len(), 2, "바깥 표 + 칸 안 표 (hwpx={hwpx}, {opt:?})");
            let t = &items[0];
            assert_eq!((t.at.section, t.at.para, t.at.control, t.at.cell.len()), (0, 1, 0, 0));
            assert_eq!((t.rows, t.cols, t.page, t.depth), (2, 2, 0, 0));
            assert!(t.w > 0.0 && t.h > 0.0 && t.place_w >= t.w - 1.0, "표 크기와 놓일 자리 너비: {t:?}");
            assert_eq!(t.cells.len(), 4);
            for (r, c) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let b = cell(t, r, c);
                assert_eq!((b.row_span, b.col_span), (1, 1));
                assert!(b.w > 0.0 && b.h > 0.0);
                let eps = 1.0;
                assert!(
                    b.x >= t.x - eps && b.y >= t.y - eps && b.x + b.w <= t.x + t.w + eps && b.y + b.h <= t.y + t.h + eps,
                    "칸 네모가 표 네모 안: {b:?} / {t:?}"
                );
            }
            // 줄 우선 차례로 오른쪽·아래로 간다.
            assert!(cell(t, 0, 1).x > cell(t, 0, 0).x && cell(t, 1, 0).y > cell(t, 0, 0).y);
            // 칸 안 표 앞의 글 자리.
            assert_eq!((t.anchor.section, t.anchor.para, t.anchor.cell.len()), (0, 1, 0));
        }
    }
}

#[test]
fn nested_table_after_outer_with_depth() {
    let mut e = open_with(&edit_fixture(EditFixture::Table), OFF);
    let items = page_tables(&mut e, 0);
    assert_eq!((items[0].depth, items[1].depth), (0, 1), "바깥이 먼저");
    let inner = &items[1];
    assert_eq!(inner.at.para, 1);
    assert_eq!(inner.at.control, 0);
    assert_eq!(inner.at.cell, vec![step(0, 0, 1)], "칸 길 한 단계");
    assert_eq!((inner.rows, inner.cols, inner.cells.len()), (1, 1, 1));
    assert_eq!(inner.anchor.cell, vec![step(0, 0, 1)]);
    // 안쪽 표는 바깥 표 칸 (0,0) 안에 있다.
    let outer_cell = cell(&items[0], 0, 0);
    assert!(inner.x >= outer_cell.x - 1.0 && inner.x + inner.w <= outer_cell.x + outer_cell.w + 1.0);
    // 안쪽 표가 놓일 자리 너비는 바깥 칸의 글 너비를 넘지 않는다.
    assert!(inner.place_w <= outer_cell.w + 1.0 && inner.place_w > 0.0, "{} / {}", inner.place_w, outer_cell.w);
}

/// 쪽 경계에서 칸 단위로 나뉘는 긴 표 문서: 문단 0 "표 앞 문단", 문단 1 = `LONG_TABLE_ROWS`행×2열 표, 문단 2 "표 뒤 문단".
/// (`long_table_fixture`의 표는 나누지 않는 표라 한 쪽에 몰아 그린다.)
fn splitting_table_doc(hwpx: bool) -> Vec<u8> {
    use rhwp::model::control::Control;
    use rhwp::model::table::TablePageBreak;
    let mut doc = rhwp::DocumentCore::new_empty();
    doc.create_blank_document_native().expect("빈 문서");
    doc.insert_text_native(0, 0, 0, "표 앞 문단").expect("글");
    doc.split_paragraph_native(0, 0, 6, None).expect("문단 나누기");
    doc.create_table_native(0, 1, 0, LONG_TABLE_ROWS, 2).expect("표 만들기");
    for r in 0..usize::from(LONG_TABLE_ROWS) {
        for c in 0..2 {
            doc.insert_text_in_cell_by_path(0, 1, &[(0, r * 2 + c, 0)], 0, &format!("행{}-{}", r + 1, c + 1)).expect("칸 글");
        }
    }
    let after = doc.get_paragraph_count_native(0).expect("문단 수");
    doc.insert_text_native(0, after - 1, 0, "표 뒤 문단").expect("표 뒤 글");
    let section = &mut doc.document_mut().sections[0];
    let Some(Control::Table(t)) = section.paragraphs[1].controls.get_mut(0) else { panic!("표 아님") };
    t.page_break = TablePageBreak::CellBreak;
    section.raw_stream = None;
    if hwpx {
        doc.export_hwpx_native().expect("hwpx")
    } else {
        doc.export_hwp_native().expect("hwp")
    }
}

#[test]
fn split_table_on_two_pages() {
    for hwpx in [false, true] {
        let mut e = open_with(&splitting_table_doc(hwpx), OFF);
        let r = e.tables(&[0, 1]).unwrap();
        assert_eq!(r.pages.len(), 2);
        let (a, b) = (&r.pages[0].tables, &r.pages[1].tables);
        assert_eq!((a.len(), b.len()), (1, 1), "hwpx={hwpx}");
        assert_eq!(a[0].at, b[0].at, "같은 표 자리");
        assert_eq!((a[0].page, b[0].page), (0, 1));
        assert_eq!((a[0].rows, b[0].rows), (LONG_TABLE_ROWS, LONG_TABLE_ROWS));
        let last_a = a[0].cells.iter().map(|c| c.row).max().unwrap();
        let first_b = b[0].cells.iter().map(|c| c.row).min().unwrap();
        let last_b = b[0].cells.iter().map(|c| c.row).max().unwrap();
        assert_eq!(first_b, last_a + 1, "줄이 쪽 경계에서 이어진다");
        assert_eq!(last_b, LONG_TABLE_ROWS - 1);
        assert_eq!(a[0].cells.iter().map(|c| c.row).min(), Some(0));
    }
}

#[test]
fn cell_start_end_positions() {
    let mut e = open_with(&edit_fixture(EditFixture::Table), OFF);
    let items = page_tables(&mut e, 0);
    let t = &items[0];
    let pos = |para_in_cell: u32, cell_idx: u32, offset: u32| TextPos { section: 0, para: 1, offset, cell: vec![step(0, cell_idx, para_in_cell)] };
    // 칸 1 "칸2": 처음과 글 끝.
    let b = cell(t, 0, 1);
    assert_eq!(b.start, pos(0, 1, 0));
    assert_eq!(b.end, pos(0, 1, 2));
    // 칸 2(줄 1, 칸 0) "칸3".
    let b = cell(t, 1, 0);
    assert_eq!((b.start.clone(), b.end.clone()), (pos(0, 2, 0), pos(0, 2, 2)));
    // 칸 0: 문단 3개(글, 안쪽 표 문단, 빈 문단). 끝은 마지막 문단의 끝.
    let b = cell(t, 0, 0);
    assert_eq!(b.start, pos(0, 0, 0));
    assert_eq!(b.end, pos(2, 0, 0));
    // 안쪽 표 칸 "안칸".
    let inner = &items[1];
    let b = cell(inner, 0, 0);
    let ipos = |offset: u32| TextPos { section: 0, para: 1, offset, cell: vec![step(0, 0, 1), step(0, 0, 0)] };
    assert_eq!((b.start.clone(), b.end.clone()), (ipos(0), ipos(2)));
}

#[test]
fn min_w_from_padding() {
    let mut e = open_with(&edit_fixture(EditFixture::Table), OFF);
    let items = page_tables(&mut e, 0);
    // rhwp가 만든 표의 기본 안 여백은 왼쪽·오른쪽 합 1020 HU다(조사 D1).
    let want = (1020.0 + 1000.0) / 75.0;
    for t in &items {
        for c in &t.cells {
            assert!((c.min_w - want as f32).abs() < 0.01, "min_w {} != {want}", c.min_w);
        }
    }
}

#[test]
fn locked_flags() {
    for opt in [OFF, INNER] {
        // 열린 단위의 표(바깥·안쪽 모두).
        let mut e = open_with(&edit_fixture(EditFixture::Table), opt);
        assert!(page_tables(&mut e, 0).iter().all(|t| !t.locked), "{opt:?}");
        // 표 머리가 다르게 쓰이는 단위: 통째로 열리지 않으므로 잠김.
        for hwpx in [false, true] {
            let mut e = open_with(&long_table_fixture(hwpx), opt);
            let r = e.tables(&[0, 1]).unwrap();
            let all: Vec<_> = r.pages.iter().flat_map(|p| &p.tables).collect();
            assert_eq!(all.len(), 1, "나누지 않는 표는 0쪽에 통째로");
            assert!(all.iter().all(|t| t.locked), "hwpx={hwpx} {opt:?}");
        }
    }
}

#[test]
fn tables_only_requested_pages() {
    let mut e = open_with(&splitting_table_doc(false), OFF);
    let r = e.tables(&[1]).unwrap();
    assert_eq!(r.pages.len(), 1);
    assert_eq!(r.pages[0].page, 1);
    assert_eq!(r.pages[0].tables.len(), 1);
    // 쪽 밖은 빈 목록, 같은 쪽은 한 번만, 빈 입력은 빈 결과.
    let r = e.tables(&[0, 9, 0, 99_999]).unwrap();
    assert_eq!(r.pages.iter().map(|p| p.page).collect::<Vec<_>>(), vec![0, 9, 99_999]);
    assert!(r.pages[1].tables.is_empty() && r.pages[2].tables.is_empty());
    assert!(e.tables(&[]).unwrap().pages.is_empty());
    assert_eq!(e.tables(&[0]).unwrap().revision, e.revision());

    // 명령 층: 9쪽 이상은 BAD_ARGS, 모르는 문서는 UNKNOWN_DOC.
    let dir = std::env::temp_dir().join(format!("bitgeul-table-query-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.hwp"), edit_fixture(EditFixture::Table)).unwrap();
    let core = Core::with_fixture_root(dir.clone());
    let sum = dispatch(&core, "doc_open_path", json!({ "path": "t.hwp" })).unwrap();
    let id = sum["docId"].as_str().unwrap().to_string();
    core.docs.wait_settled(&id, Duration::from_secs(20)).unwrap();
    let nine: Vec<u32> = (0..=TABLES_PAGES_MAX as u32).collect();
    let err = dispatch(&core, "doc_tables", json!({ "docId": id, "pages": nine })).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadArgs);
    let v = dispatch(&core, "doc_tables", json!({ "docId": id, "pages": [0] })).unwrap();
    let r: DocTables = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(r.doc_id, id);
    assert_eq!(r.pages[0].tables.len(), 2);
    let t0 = &v["pages"][0]["tables"][0];
    for k in ["at", "anchor", "page", "rows", "cols", "depth", "placeW", "locked", "cells"] {
        assert!(t0.get(k).is_some(), "camelCase 키 {k}");
    }
    for k in ["row", "col", "rowSpan", "colSpan", "minW", "start", "end"] {
        assert!(t0["cells"][0].get(k).is_some(), "칸 키 {k}");
    }
    let none = dispatch(&core, "doc_tables", json!({ "docId": "없음", "pages": [0] })).unwrap_err();
    assert_eq!(none.code, ErrorCode::UnknownDoc);
    core.docs.close(&id).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn listing_does_not_change_revision() {
    let mut e = open_with(&edit_fixture(EditFixture::Table), OFF);
    let rev = e.revision();
    e.tables(&[0]).unwrap();
    assert_eq!(e.revision(), rev);
}
