//! M3e T1: 저장 검증의 표 지도(`table_walk`). `cargo test -p bitgeul-core --all-features --test table_verify`
//!
//! 표 지도는 칸마다 자리·span·크기·테두리와 배경의 값(번호가 아니다)·글이다. 보존본과 R1을 다시 연 지도가 다르면
//! `VerifyFailure::Tables`다. 시험은 R1만 rhwp 문서로 바로 고쳐 내보낸 뒤 원본과 견준다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{
    format_expect, merge, picture_walk, table_walk, text_walk, verify, verify_units, PreserveOptions, VerifyFailure,
};
use bitgeul_core::protocol::NotEditableReason;
use bitgeul_core::testkit::{cell_object_fixture, edit_fixture, edit_fixture_hwpx, EditFixture};
use rhwp::DocumentCore;

fn open_core(bytes: &[u8]) -> DocumentCore {
    DocumentCore::from_bytes(bytes).expect("열기")
}

/// 원본을 보존본으로, `edit`로 고쳐 내보낸 것을 R1으로 두고 검증한다.
fn verify_with_r1(original: &[u8], hwpx: bool, edit: impl FnOnce(&mut DocumentCore)) -> Result<(), VerifyFailure> {
    let core = open_core(original);
    let (text, pics, shapes) = (text_walk(&core), picture_walk(&core), format_expect(&core));
    let mut r1 = open_core(original);
    edit(&mut r1);
    let r1_bytes = if hwpx { r1.export_hwpx_native() } else { r1.export_hwp_native() }.expect("내보내기");
    verify(original, &r1_bytes, &text, &pics, &shapes).map(|_| ())
}

fn tables_failure(r: Result<(), VerifyFailure>) -> (usize, &'static str) {
    match r {
        Err(VerifyFailure::Tables { index, what }) => (index, what),
        other => panic!("Tables 실패여야 한다: {other:?}"),
    }
}

#[test]
fn table_walk_fixture_shape() {
    let core = open_core(&edit_fixture(EditFixture::Table));
    let walk = table_walk(&core);
    assert_eq!(walk.len(), 2, "바깥 표와 칸 안 표");
    let outer = &walk[0];
    assert_eq!((outer.rows, outer.cols, outer.cells.len()), (2, 2, 4));
    let spots: Vec<(u16, u16)> = outer.cells.iter().map(|c| (c.row, c.col)).collect();
    assert_eq!(spots, [(0, 0), (0, 1), (1, 0), (1, 1)]);
    assert!(outer.cells.iter().all(|c| c.row_span == 1 && c.col_span == 1 && c.width > 0));
    assert!(outer.cells[0].text.starts_with("칸1"), "{:?}", outer.cells[0].text);
    assert_eq!(outer.cells[1].text, "칸2");
    assert_eq!(outer.cells[3].text, "칸4");
    // 칸 안 표는 바깥 표 다음에 온다. 자리가 서로 다르다.
    let inner = &walk[1];
    assert_eq!((inner.rows, inner.cols, inner.cells.len()), (1, 1, 1));
    assert_eq!(inner.cells[0].text, "안칸");
    assert_ne!(outer.path, inner.path);
    assert!(inner.path.starts_with(&outer.path), "{} / {}", outer.path, inner.path);
    // 표가 없는 문서는 빈 열이다.
    assert!(table_walk(&open_core(&edit_fixture(EditFixture::LongParagraph))).is_empty());
}

fn untouched_passes(open_bytes: Vec<u8>) {
    let mut e = DocEngine::open(&open_bytes).expect("열기");
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
}

#[test]
fn verify_passes_on_untouched_table_hwp_hwpx() {
    untouched_passes(edit_fixture(EditFixture::Table));
    untouched_passes(edit_fixture_hwpx(EditFixture::Table));
    untouched_passes(cell_object_fixture());
}

#[test]
fn table_map_detects_span_change() {
    for hwpx in [false, true] {
        let o = if hwpx { edit_fixture_hwpx(EditFixture::Table) } else { edit_fixture(EditFixture::Table) };
        verify_with_r1(&o, hwpx, |_| {}).expect("고치지 않으면 통과");
        let r = verify_with_r1(&o, hwpx, |c| {
            c.merge_table_cells_native(0, 1, 0, 0, 0, 0, 1).expect("합치기");
        });
        let (index, what) = tables_failure(r);
        assert_eq!(index, 0);
        assert!(["줄칸", "칸자리"].contains(&what), "{what}");
    }
}

#[test]
fn table_map_detects_border_value_not_id() {
    let o = edit_fixture(EditFixture::Table);
    // 같은 값의 다른 id: 통과.
    verify_with_r1(&o, false, |c| {
        let doc = c.document_mut();
        let id = doc.sections[0].paragraphs[1].controls.iter_mut().find_map(|x| match x {
            rhwp::model::control::Control::Table(t) => Some(t.cells[1].border_fill_id),
            _ => None,
        });
        let id = usize::from(id.expect("표"));
        let copy = doc.doc_info.border_fills[id - 1].clone();
        doc.doc_info.border_fills.push(copy);
        let new_id = doc.doc_info.border_fills.len() as u16;
        if let Some(rhwp::model::control::Control::Table(t)) = doc.sections[0].paragraphs[1].controls.get_mut(0) {
            t.cells[1].border_fill_id = new_id;
        }
    })
    .expect("값이 같으면 통과");
    // 다른 값: 위 변 굵기를 바꾼 새 테두리.
    let r = verify_with_r1(&o, false, |c| {
        let doc = c.document_mut();
        let id = match doc.sections[0].paragraphs[1].controls.first() {
            Some(rhwp::model::control::Control::Table(t)) => usize::from(t.cells[1].border_fill_id),
            _ => panic!("표"),
        };
        let mut bf = doc.doc_info.border_fills[id - 1].clone();
        bf.borders[2].width = bf.borders[2].width.wrapping_add(2);
        doc.doc_info.border_fills.push(bf);
        let new_id = doc.doc_info.border_fills.len() as u16;
        if let Some(rhwp::model::control::Control::Table(t)) = doc.sections[0].paragraphs[1].controls.get_mut(0) {
            t.cells[1].border_fill_id = new_id;
        }
    });
    assert_eq!(tables_failure(r), (0, "테두리"));
}

#[test]
fn table_map_detects_fill() {
    let o = edit_fixture(EditFixture::Table);
    let r = verify_with_r1(&o, false, |c| {
        c.set_cell_properties_native(0, 1, 0, 2, r##"{"fillType":"solid","fillColor":"#ff0000"}"##).expect("배경");
    });
    let (index, what) = tables_failure(r);
    assert_eq!(index, 0);
    assert!(["배경", "테두리"].contains(&what), "{what}");
    // 값 풀이를 직접도 본다(rhwp가 이웃 칸 테두리를 맞추면 "테두리"가 먼저 걸릴 수 있다).
    let mut c = open_core(&o);
    c.set_cell_properties_native(0, 1, 0, 2, r##"{"fillType":"solid","fillColor":"#ff0000"}"##).expect("배경");
    let walk = table_walk(&c);
    assert!(walk[0].cells[2].fill.is_some());
    assert!(table_walk(&open_core(&o))[0].cells[2].fill.is_none());
}

#[test]
fn table_map_detects_width_and_text() {
    let o = edit_fixture(EditFixture::Table);
    let r = verify_with_r1(&o, false, |c| {
        if let Some(rhwp::model::control::Control::Table(t)) = c.document_mut().sections[0].paragraphs[1].controls.get_mut(0) {
            t.cells[1].width += 100;
        }
    });
    assert_eq!(tables_failure(r), (0, "크기"));
    let r = verify_with_r1(&o, false, |c| {
        c.insert_text_in_cell_by_path(0, 1, &[(0, 3, 0)], 0, "새").expect("글");
    });
    assert_eq!(tables_failure(r), (0, "글"));
    // 칸 안 표의 글은 두 번째 표 차례다.
    let r = verify_with_r1(&o, false, |c| {
        c.insert_text_in_cell_by_path(0, 1, &[(0, 0, 1), (0, 0, 0)], 0, "새").expect("안칸 글");
    });
    assert_eq!(tables_failure(r), (1, "글"));
}

#[test]
fn table_map_counts_nested() {
    let o = edit_fixture(EditFixture::Table);
    let r = verify_with_r1(&o, false, |c| {
        c.delete_cell_table_control_by_path_native(0, 1, r#"[{"controlIndex":0,"cellIndex":0,"cellParaIndex":1}]"#, 0)
            .expect("칸 안 표 지우기");
    });
    assert_eq!(tables_failure(r), (1, "수"));
}

#[test]
fn table_map_ignores_cell_height_but_not_width() {
    // rhwp가 열 때 칸 높이를 내용에 맞춰 다시 정하므로 높이만 다르면 통과한다(표본 #687).
    let o = edit_fixture(EditFixture::Table);
    verify_with_r1(&o, false, |c| {
        if let Some(rhwp::model::control::Control::Table(t)) = c.document_mut().sections[0].paragraphs[1].controls.get_mut(0) {
            t.cells[1].height += 500;
        }
    })
    .expect("높이만 다르면 통과");
}
