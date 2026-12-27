//! 글과 겹친 누름틀 안내문: 화면의 쪽 그림에서만 작은 표지로 바꾼다.
//! `cargo test -p bitgeul-core --all-features --test slot_mark`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{EditCmd, TextPos};
use bitgeul_core::testkit::{form_fixture, put_slot};
use rhwp::paint::RenderProfile;
use rhwp::DocumentCore;

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 안내문의 글자(빨강·기울임)들.
fn guide(svg: &str) -> String {
    let texts = svg.split("<text ").skip(1).filter(|t| t.contains("fill=\"#ff0000\"") && t.contains("oblique"));
    texts.filter_map(|t| t.split_once('>')?.1.split_once('<')).map(|x| x.0).collect()
}

/// 표지마다 (글 자리, 안내문, 그림이 있는가).
fn marks(svg: &str) -> Vec<(String, String, bool)> {
    let between = |s: &str, a: &str, b: &str| s.split_once(a).and_then(|x| x.1.split_once(b)).map(|x| x.0.to_string()).expect("표지");
    let one = |s: &str| (s.split('"').next().unwrap_or_default().to_string(), between(s, "<title>", "</title>"), between(s, "</title>", "</g>").contains("<path"));
    svg.split("data-rhwp-slot=\"").skip(1).map(one).collect()
}

fn raw(e: &DocEngine) -> String {
    e.core_for_test().render_page_svg_native(0).expect("쪽")
}

fn both(mut doc: DocumentCore) -> [DocEngine; 2] {
    doc.document_mut().sections[0].raw_stream = None;
    [doc.export_hwp_native(), doc.export_hwpx_native()].map(|o| DocEngine::open(&o.expect("내보내기")).expect("열기"))
}

fn form() -> DocumentCore {
    DocumentCore::from_bytes(&form_fixture(false)).expect("열기")
}

#[test]
fn a_guide_laid_over_text_becomes_a_mark_on_screen_only() {
    for hwpx in [false, true] {
        let o = form_fixture(hwpx);
        let mut e = DocEngine::open(&o).expect("열기");
        let was = raw(&e);
        let print = |e: &DocEngine| e.core_for_test().render_page_svg_layer_with_profile_native(0, RenderProfile::Print).expect("인쇄");
        let paper = print(&e);
        let svg = e.render_svg(0).expect("화면");
        assert!(guide(&was).contains("기간을적으세요"), "{}", guide(&was));
        assert_eq!(guide(&svg), guide(&was).replace("기간을적으세요", ""), "칸의 안내문은 그대로");
        assert_eq!(marks(&svg), [("0/3/4".into(), "기간을 적으세요".into(), true)]);
        // 조판과 인쇄, 저장은 그대로다. 인쇄에는 안내문도 표지도 없다.
        assert!(raw(&e) == was && print(&e) == paper);
        assert_eq!((guide(&paper).as_str(), marks(&paper).len()), ("", 0));
        let snap = e.export_for_save().expect("내보내기");
        assert!(snap.merged().expect("병합") == o, "저장본이 받은 파일과 다르다");
        // 채우면 표지가 없고, 비우면 돌아온다.
        e.apply(&[EditCmd::InsertText { at: body(3, 4), text: "오월".into() }], 0).expect("채우기");
        assert_eq!(marks(&e.render_svg(0).expect("화면")), []);
        e.undo(9_000_000).expect("되돌리기");
        assert_eq!(marks(&e.render_svg(0).expect("화면")).len(), 1);
    }
}

/// 한컴이 만든 양식처럼 틀 자리에서 글자 모양이 갈리면 안내문이 글처럼 자리를 차지한다. 그런 쪽은 한 바이트도 바꾸지 않는다.
#[test]
fn a_guide_with_room_of_its_own_is_left_alone() {
    let mut doc = form();
    doc.apply_char_format_native(0, 3, 4, 6, r#"{"bold":true}"#).expect("굵게");
    for mut e in both(doc) {
        let was = raw(&e);
        assert!(guide(&was).contains("기간을적으세요"));
        assert!(*e.render_svg(0).expect("화면") == *was);
    }
}

/// 접힌 안내문의 뒷줄은 다음 문단 위에 얹힌다. 겹친 줄부터 지우고 앞줄은 둔다.
#[test]
fn only_the_folded_lines_over_the_next_paragraph_are_dropped() {
    let mut doc = form();
    let long = "사업의 이름과 <목적> & \"기간\"을 모두 적고 ".repeat(5).trim().to_string();
    put_slot(&mut doc, &body(3, 6), &long, &long);
    doc.insert_text_native(0, 4, 0, "이 문단의 글은 앞 문단의 틀보다 오른쪽까지 이어진다. ").expect("글");
    // rhwp가 내보낸 hwpx는 이 둘째 틀을 잃어 hwp로만 본다. 앞의 틀은 채워 이 틀만 본다.
    let [mut e, _] = both(doc);
    e.apply(&[EditCmd::InsertText { at: body(3, 4), text: "오월".into() }], 0).expect("채우기");
    let (was, svg) = (guide(&raw(&e)), e.render_svg(0).expect("화면"));
    let title = long.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    assert_eq!(marks(&svg), [("0/3/8".into(), title, false)]);
    let (left, first) = (guide(&svg), "사업의이름과&lt;목적&gt;");
    assert!(was.matches(first).count() > left.matches(first).count(), "{left}");
    assert!(left.contains(first) && left.ends_with("소속을적으세요"), "{left}");
}
