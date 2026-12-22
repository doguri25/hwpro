//! 글을 고친 화면이, 저장해 다시 연 화면과 같은가.
//! `cargo test -p bitgeul-core --all-features --test edited_look`
//!
//! rhwp는 원본 바이트를 버린 구역에 봉인이 남아 있으면 문서 전체를 "이 세션에서 고친 문서"로 보고 본문의 세로 자리를 다른 규칙으로
//! 놓는다. 그러면 글자 하나만 쳐도 화면이 저장본과 달라진다(`DocEngine::begin_batch`). 표본에서는 `zone_measure`의 `body_edits`가
//! 잰다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, EditCmd, TextPos};
use bitgeul_core::testkit::{edit_fixture, table_fixture2, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

/// rhwp가 쓴 줄 배치 표지를 뺀다(한/글이 쓴 문서처럼).
fn untagged(bytes: Vec<u8>) -> Vec<u8> {
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes)).unwrap();
    if c.is_stream("/RhwpLineSegTags") {
        c.remove_stream("/RhwpLineSegTags").unwrap();
    }
    c.flush().unwrap();
    let mut inner = c.into_inner();
    let mut out = Vec::new();
    inner.set_position(0);
    inner.read_to_end(&mut out).unwrap();
    out
}

/// 한/글이 저장한 문서처럼 줄 배치의 세로 자리가 rhwp의 계산과 다른 문서: 문단 사이가 조금씩 벌어져 있다.
fn spread(kind: EditFixture) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&edit_fixture(kind)).unwrap();
    for s in &mut core.document_mut().sections {
        s.raw_stream = None;
        for (i, p) in s.paragraphs.iter_mut().enumerate() {
            for l in &mut p.line_segs {
                l.vertical_pos += 300 * (i as i32 % 10);
                l.tag &= !(1u32 << 31);
            }
        }
    }
    untagged(core.export_hwp_native().unwrap())
}

fn at(section: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section, para, offset, cell: vec![] }
}

fn put(e: &mut DocEngine, section: u32, text: &str) {
    e.apply(&[EditCmd::InsertText { at: at(section, 1, 1), text: text.into() }], 0).unwrap();
}

fn pages(core: &DocumentCore) -> Vec<String> {
    (0..core.page_count()).map(|p| core.render_page_svg_native(p).unwrap()).collect()
}

/// 저장해 막 연 화면.
fn reopened(e: &mut DocEngine) -> Vec<String> {
    let snap = e.export_for_save().unwrap();
    let bytes = snap.merged().unwrap();
    snap.check(&bytes).unwrap();
    pages(DocEngine::open(&bytes).unwrap().core_for_test())
}

/// 구역마다 (원본 바이트가 남았나, 봉인이 남았나).
fn kept(e: &DocEngine) -> Vec<(bool, bool)> {
    e.core_for_test().document().sections.iter().map(|s| (s.raw_stream.is_some(), s.raw_provenance.is_some())).collect()
}

/// 표가 있는 문서의 본문과 표 칸: 한/글이 쓴 줄 배치와 rhwp가 쓴 줄 배치(빛글이 만들어 저장한 새 문서도 이 꼴이다).
///
/// 칸에 줄이 늘 만큼 긴 글을 넣는 것은 여기서 보지 않는다: rhwp가 표 높이를 저장 사본에만 키워 적어, 쪽 끝에 걸린 표가 다르게
/// 놓일 수 있다(`docs/dev/M5-글자리-넓히기.md` 10-5).
#[test]
fn typing_around_tables_looks_like_the_saved_file() {
    let docs = [spread(EditFixture::Table), edit_fixture(EditFixture::Table), untagged(table_fixture2(false)), table_fixture2(false)];
    let long = "가나다라 마바사 ".repeat(20);
    for (i, o) in docs.iter().enumerate() {
        let mut e = DocEngine::open(o).unwrap();
        let paras = &e.core_for_test().document().sections[0].paragraphs;
        let tables = |p: &Paragraph| p.controls.iter().position(|c| matches!(c, Control::Table(_)));
        let plain = paras.iter().position(|p| tables(p).is_none() && !p.text.is_empty()).unwrap() as u32;
        let (host, control) = paras.iter().enumerate().find_map(|(k, p)| Some((k as u32, tables(p)? as u32))).unwrap();
        let cell = TextPos { cell: vec![CellStep { control, cell: 0, para: 0 }], ..at(0, host, 0) };
        for (n, (at, text)) in [(at(0, plain, 0), "가"), (cell, "나"), (at(0, plain, 1), long.as_str())].into_iter().enumerate() {
            e.apply(&[EditCmd::InsertText { at, text: text.into() }], 0).unwrap();
            assert!(pages(e.core_for_test()) == reopened(&mut e), "문서 {i}, {n}번째 글");
        }
    }
}

#[test]
fn typing_looks_like_the_saved_file() {
    let o = spread(EditFixture::Plain { pages: 2 });
    let mut e = DocEngine::open(&o).unwrap();
    let first = pages(e.core_for_test());
    put(&mut e, 0, "가");
    let one = pages(e.core_for_test());
    assert!(one == reopened(&mut e), "글자 하나");
    assert_ne!(first, one);
    e.undo(0).unwrap().unwrap();
    e.redo(0).unwrap().unwrap();
    assert!(one == pages(e.core_for_test()), "다시 하기");
}

/// 한글 조합 중인 화면도 다 친 화면과 같은 규칙으로 놓인다.
#[test]
fn composing_looks_like_typing() {
    let o = spread(EditFixture::Plain { pages: 2 });
    let mut typed = DocEngine::open(&o).unwrap();
    put(&mut typed, 0, "한");
    let mut e = DocEngine::open(&o).unwrap();
    e.compose(&at(0, 1, 1), "하").unwrap();
    e.compose(&at(0, 1, 1), "한").unwrap();
    assert!(pages(e.core_for_test()) == pages(typed.core_for_test()));
    assert!(!e.core_for_test().document().layout_profile().session_edited());
}

#[test]
fn seals_stay_where_the_original_bytes_stay() {
    let mut e = DocEngine::open(&spread(EditFixture::TwoSections)).unwrap();
    assert_eq!(kept(&e), [(true, true); 2]);
    put(&mut e, 0, "가");
    assert_eq!(kept(&e), [(false, false), (true, true)]);
    assert!(e.core_for_test().document().sections[1].raw_provenance_permits_reuse());
    put(&mut e, 1, "나");
    assert_eq!(kept(&e), [(false, false); 2]);
    assert!(!e.core_for_test().document().layout_profile().session_edited());
}

/// 거절된 고침과 문서 사본을 되살린 되돌리기 뒤에도 바이트를 지키는 봉인이 제자리에 있다.
#[test]
fn seals_come_back_after_a_failure_and_a_snapshot() {
    let mut e = DocEngine::open(&spread(EditFixture::TwoSections)).unwrap();
    e.fail_after_for_test(0);
    assert!(e.apply(&[EditCmd::InsertText { at: at(0, 1, 1), text: "가".into() }], 0).is_err());
    assert_eq!(kept(&e), [(true, true); 2], "거절");
    e.apply(&[EditCmd::PageBreak { at: at(0, 1, 0), on: true }], 0).unwrap();
    e.undo(0).unwrap().unwrap();
    assert!(kept(&e).iter().all(|(raw, seal)| raw == seal), "되돌림: {:?}", kept(&e));
}
