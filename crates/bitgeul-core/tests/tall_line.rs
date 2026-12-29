//! 글과 글자처럼 놓인 표가 한 줄에 있는 문단에 각주나 그림이 있을 때: 고쳐도 줄이 표를 담고 뒤 문단이 표 아래에 있는가(`engine/tall.rs`).
//! `cargo test -p bitgeul-core --all-features --test tall_line`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{EditCmd, Placement, TextPos};
use bitgeul_core::testkit::{clear_synth_lines, edit_fixture, png_bytes, EditFixture};
use rhwp::model::control::Control;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};

const HOST: usize = 2;

fn at(para: usize, offset: u32) -> TextPos {
    TextPos { section: 0, para: para as u32, offset, cell: vec![] }
}

fn insert(para: usize, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at(para, offset), text: text.into() }
}

fn note(offset: u32) -> EditCmd {
    EditCmd::MakeNote { at: at(HOST, offset), after: None }
}

/// 문단 2가 "앞 글 [좁은 표] 뒤 글"인 문서. `lined`가 아니면 그 줄이 적히지 않은 hwpx(다른 도구가 만든 것)다.
fn doc(ext: &str, lined: bool) -> Vec<u8> {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Plain { pages: 1 })).unwrap();
    e.apply(&[EditCmd::TableCreate { at: at(HOST, 0), rows: 3, cols: 2 }], 0).unwrap();
    let core = e.core_mut_for_test();
    core.set_table_properties_native(0, HOST, 0, r#"{"treatAsChar":true}"#).unwrap();
    let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[HOST].controls[0] else { panic!("표") };
    t.common.width = 12_000;
    t.cells.iter_mut().for_each(|c| c.width = 6_000);
    e.apply(&[insert(HOST, 0, "앞 글 ")], 9_000).unwrap();
    if lined {
        clear_synth_lines(e.core_mut_for_test());
    }
    let core = e.core_for_test();
    if ext == "hwp" { core.export_hwp_native() } else { core.export_hwpx_native() }.unwrap()
}

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).unwrap()
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().unwrap();
    let bytes = snap.merged().unwrap();
    snap.check(&bytes).unwrap();
    bytes
}

/// 그려진 표의 아래 끝과, 표 뒤 첫 글("빛글 시험 1-3")의 줄 위 끝.
fn drawn(e: &DocEngine) -> (f64, f64) {
    fn walk(n: &RenderNode, table: &mut f64, text: &mut f64) {
        match &n.node_type {
            RenderNodeType::Table(_) => *table = n.bbox.y + n.bbox.height,
            RenderNodeType::TextRun(r) if r.text.contains("1-3") => *text = n.bbox.y,
            _ => {}
        }
        n.children.iter().for_each(|c| walk(c, table, text));
    }
    let tree = e.core_for_test().build_page_render_tree(0).unwrap();
    let (mut table, mut text) = (f64::NAN, f64::NAN);
    walk(&tree.root, &mut table, &mut text);
    (table, text)
}

const KINDS: [(&str, bool); 3] = [("hwp", true), ("hwpx", true), ("hwpx", false)];

/// 받은 문서와 견주어, 표와 뒤 글의 사이가 그대로인가.
fn check(e: &mut DocEngine, gap: f64, what: &str) {
    let (table, text) = drawn(e);
    assert!((text - table - gap).abs() < 1.5, "{what}: 표 {table}, 뒤 글 {text}, 처음 사이 {gap}");
    let again = open(&save(e));
    assert_eq!(again.page_count(), e.page_count(), "{what}: 쪽 수");
    let saved = drawn(&again);
    assert!((saved.0 - table).abs() < 1.5 && (saved.1 - text).abs() < 1.5, "{what}: 저장본 {saved:?}, 화면 {:?}", (table, text));
}

#[test]
fn a_note_or_picture_beside_an_inline_table_keeps_the_line_as_tall_as_the_table() {
    for (ext, lined) in KINDS {
        let o = doc(ext, lined);
        let mut e = open(&o);
        let (table, text) = drawn(&e);
        let gap = text - table;
        assert!(gap > 0.0, "{ext} {lined}: 처음부터 겹침");
        let first = e.render_svg(0).unwrap().to_string();
        let png = e.put_picture(png_bytes(20, 20)).unwrap().name;
        let picture = EditCmd::InsertPicture { at: at(HOST, 0), name: png, width: Some(3_000), height: Some(1_500), placement: Placement::Inline };
        for (what, cmd) in [("각주", note(2)), ("그림", picture)] {
            let what = format!("{ext} {lined} {what}");
            e.apply(&[cmd], 0).unwrap();
            check(&mut e, gap, &what);
            e.apply(&[insert(HOST, 1, "가")], 9_000).unwrap();
            check(&mut e, gap, &format!("{what} 뒤 글자"));
            e.apply(&[EditCmd::DeleteRange { from: at(HOST, 1), to: at(HOST, 2) }], 18_000).unwrap();
            check(&mut e, gap, &format!("{what} 뒤 지우기"));
            for _ in 0..3 {
                e.undo(0).unwrap();
            }
            assert_eq!(e.render_svg(0).unwrap().to_string(), first, "{what}: 되돌린 화면");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
            for _ in 0..3 {
                e.redo(0).unwrap();
            }
            check(&mut e, gap, &format!("{what} 다시 하기"));
            for _ in 0..3 {
                e.undo(0).unwrap();
            }
        }
    }
}

#[test]
fn composing_and_undoing_in_a_received_paragraph_leaves_its_line_as_it_was() {
    for (ext, lined) in KINDS {
        let mut e = open(&doc(ext, lined));
        e.apply(&[note(2)], 0).unwrap();
        let o = save(&mut e);
        let mut e = open(&o);
        let (table, text) = drawn(&e);
        let gap = text - table;
        let first = e.render_svg(0).unwrap().to_string();
        for part in ["ㅎ", "하", "한"] {
            e.compose(&at(HOST, 1), part).unwrap();
            let (table, text) = drawn(&e);
            assert!((text - table - gap).abs() < 1.5, "{ext} {lined} 조합 {part}: 표 {table}, 뒤 글 {text}");
        }
        e.compose(&at(HOST, 1), "").unwrap();
        assert_eq!(e.render_svg(0).unwrap().to_string(), first, "{ext} {lined}: 조합 취소");
        e.apply(&[insert(HOST, 1, "한")], 0).unwrap();
        check(&mut e, gap, &format!("{ext} {lined} 글자"));
        e.undo(0).unwrap();
        assert_eq!(e.render_svg(0).unwrap().to_string(), first, "{ext} {lined}: 되돌린 화면");
        assert!(save(&mut e) == o, "{ext} {lined}: 되돌린 저장본");
    }
}

/// 표 뒤에 이어지는 긴 글은 표의 너비를 센 자리에서 줄이 바뀐다.
#[test]
fn text_after_the_table_wraps_where_the_table_leaves_room() {
    let mut plain = open(&doc("hwp", true));
    let long = "표 뒤에 이어지는 글 ".repeat(8);
    plain.apply(&[insert(HOST, 4, &long)], 0).unwrap();
    let cuts = |e: &DocEngine, notes: u32| {
        let p = &e.core_for_test().document().sections[0].paragraphs[HOST];
        p.line_segs.iter().map(|l| if l.text_start == 0 { 0 } else { l.text_start - notes * 8 }).collect::<Vec<_>>()
    };
    let want = cuts(&plain, 0);
    assert!(want.len() > 1, "한 줄이다");
    let mut e = open(&doc("hwp", true));
    e.apply(&[note(2)], 0).unwrap();
    e.apply(&[insert(HOST, 4, &long)], 9_000).unwrap();
    assert_eq!(cuts(&e, 1), want);
}
