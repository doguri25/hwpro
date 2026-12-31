//! 다른 프로그램이 만든 문서의 저장: 용지를 바꾼 뒤의 고침.
//! `cargo test -p bitgeul-core --all-features --test received_save`
#![cfg(feature = "testkit")]

use std::io::Cursor;

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::look_walk;
use bitgeul_core::protocol::{CharProps, EditCmd, ParaProps, TextPos};
use bitgeul_core::testkit::png_bytes;
use rhwp::model::control::Control;
use rhwp::model::shape::{HorzRelTo, VertRelTo};
use rhwp::DocumentCore;

/// 제품의 저장: 병합, 단위 검사, 다시 연 검증.
fn save(e: &mut DocEngine) -> Result<(SaveSnapshot, Vec<u8>), String> {
    let snap = e.export_for_save().map_err(|x| format!("{x:?}"))?;
    let out = snap.merged().map_err(|x| x.to_string())?;
    snap.check(&out).map_err(|x| x.to_string())?;
    Ok((snap, out))
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 첫 문단에 위아래로 뜬 표(6줄), 그 아래 글 네 문단, 폭을 거의 채운 둘러싸기 그림, 그 아래 글. 그림 때문에 여백을 바꾸면 다시 연 저장본의 줄을
/// 화면으로 옮긴다.
fn floating_table() -> Vec<u8> {
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().unwrap();
    doc.create_table_native(0, 0, 0, 6, 2).unwrap();
    for (i, text) in ["표 아래 첫 문단", "표 아래 둘째 문단", "표 아래 셋째 문단", "끝 문단"].into_iter().enumerate() {
        if i > 0 {
            doc.insert_paragraph_native(0, i + 1).unwrap();
        }
        doc.insert_text_native(0, i + 1, 0, text).unwrap();
    }
    doc.insert_paragraph_native(0, 5).unwrap();
    doc.insert_paragraph_native(0, 6).unwrap();
    doc.insert_text_native(0, 6, 0, "그림 아래 글").unwrap();
    doc.insert_picture_native(0, 5, 0, &[], &png_bytes(80, 60), 42000, 15000, 80, 60, "png", "", Some(0), Some(0)).unwrap();
    for c in doc.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
        if let Control::Picture(p) = c {
            (p.common.vert_rel_to, p.common.horz_rel_to) = (VertRelTo::Para, HorzRelTo::Para);
        }
    }
    without_entry(&doc.export_hwpx_native().unwrap(), "META-INF/rhwp-hwp5-origin")
}

/// 묶음에서 `name`으로 시작하는 파일을 뺀다(한컴이 만든 hwpx에는 rhwp의 표지가 없다).
fn without_entry(b: &[u8], name: &str) -> Vec<u8> {
    let mut from = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..from.len() {
        let f = from.by_index_raw(i).unwrap();
        if !f.name().unwrap().starts_with(name) {
            to.raw_copy_file(f).unwrap();
        }
    }
    to.finish().unwrap().into_inner()
}

/// 받은 hwpx `o`의 왼쪽 여백을 5mm, 아래 여백을 `bottom`만큼 늘린 뒤 `edits`를 하나씩 해 본다. 모두 저장되고, 저장본을 다시 연 화면은 지금 화면이며,
/// 되돌리면 앞의 화면과 받은 바이트로 돌아온다.
fn edits_in_new_margins_are_saved(o: &[u8], bottom: i32, edits: Vec<(&str, EditCmd)>) {
    for (what, cmd) in edits {
        let mut e = DocEngine::open(o).unwrap();
        let mut p = e.page_setup(0).unwrap();
        p.margins.left += 1417;
        p.margins.bottom += bottom;
        let page = EditCmd::SetPage { section: 0, width: p.width, height: p.height, landscape: p.landscape, margins: p.margins };
        e.apply(&[page], 0).expect("여백");
        let before = look_walk(e.core_mut_for_test(), &[0]);
        e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
        let (_, out) = save(&mut e).unwrap_or_else(|x| panic!("{what}: {x}"));
        let again = look_walk(DocEngine::open(&out).unwrap().core_mut_for_test(), &[0]);
        assert_eq!(look_walk(e.core_mut_for_test(), &[0]), again, "{what}: 다시 연 화면");
        e.undo(0).unwrap().expect("되돌릴 것");
        assert_eq!(look_walk(e.core_mut_for_test(), &[0]), before, "{what}: 되돌린 화면");
        e.undo(0).unwrap().expect("되돌릴 것");
        assert!(save(&mut e).unwrap().1 == o, "{what}: 받은 바이트");
    }
}

/// 본문 폭을 바꾼 hwpx에서 뜬 표 바로 아래 문단을 고쳐도 표 높이만큼 내려온 자리에 남는다. 다시 연 저장본도 그 자리다.
#[test]
fn an_edit_below_a_floating_table_keeps_its_place() {
    let whole = |para: u32| (body(para, 0), body(para, 3));
    let ((start, end), (from, to)) = (whole(1), whole(2));
    let chars = CharProps { size: Some(1600), ..Default::default() };
    let paras = ParaProps { space_before: Some(4000), ..Default::default() };
    let edits = vec![
        ("글자", EditCmd::InsertText { at: body(1, 2), text: "가".into() }),
        ("나누기", EditCmd::SplitParagraph { at: body(1, 0) }),
        ("끝에서 나누기", EditCmd::SplitParagraph { at: body(1, 9) }),
        ("크기", EditCmd::FormatChars { start: start.clone(), end: end.clone(), props: chars }),
        ("문단 위 간격", EditCmd::FormatParas { start, end, props: paras }),
        ("합치기", EditCmd::JoinWithPrevious { at: body(2, 0) }),
        ("다음 문단", EditCmd::DeleteRange { from, to }),
    ];
    edits_in_new_margins_are_saved(&floating_table(), 0, edits);
}

/// 글 서른두 문단, 글자처럼 놓인 표 둘을 두 줄에 품은 문단, 글 여섯 문단. 아래 여백을 늘리면 표 둘째 줄이 쪽 끝에 걸친다.
fn two_tables_at_the_page_end() -> Vec<u8> {
    const FILL: usize = 32;
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().unwrap();
    for i in 0..FILL {
        doc.insert_text_native(0, i, 0, &format!("채우는 문단 {i}")).unwrap();
        doc.insert_paragraph_native(0, i + 1).unwrap();
    }
    doc.create_table_native(0, FILL, 0, 3, 2).unwrap();
    doc.create_table_native(0, FILL, 0, 3, 2).unwrap();
    let paras = &mut doc.document_mut().sections[0].paragraphs;
    let below = paras.remove(FILL + 1);
    paras[FILL].char_count += 8;
    paras[FILL].controls.extend(below.controls);
    paras[FILL].ctrl_data_records.extend(below.ctrl_data_records);
    for c in paras.iter_mut().flat_map(|p| &mut p.controls) {
        if let Control::Table(t) = c {
            t.common.treat_as_char = true;
            t.common.attr |= 1;
        }
    }
    let n = paras.len();
    for i in n..n + 6 {
        doc.insert_paragraph_native(0, i).unwrap();
        doc.insert_text_native(0, i, 0, "표 아래 글").unwrap();
    }
    without_entry(&doc.export_hwpx_native().unwrap(), "META-INF/rhwp-hwp5-origin")
}

/// 본문 폭을 바꾼 hwpx에서 문단을 고치면 쪽이 저장본과 같은 자리에서 나뉜다.
#[test]
fn an_edit_in_new_margins_breaks_pages_as_saved() {
    let edits = vec![
        ("위에서 나누기", EditCmd::SplitParagraph { at: body(1, 0) }),
        ("가운데서 나누기", EditCmd::SplitParagraph { at: body(6, 2) }),
        ("글자", EditCmd::InsertText { at: body(3, 0), text: "가".into() }),
        ("합치기", EditCmd::JoinWithPrevious { at: body(9, 0) }),
    ];
    edits_in_new_margins_are_saved(&two_tables_at_the_page_end(), 5400, edits);
}
