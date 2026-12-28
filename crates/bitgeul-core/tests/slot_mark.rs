//! 글과 겹친 누름틀 안내문: 화면의 쪽 그림에서만 작은 표지로 바꾼다.
//! `cargo test -p bitgeul-core --all-features --test slot_mark`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, EditCmd, TextPos};
use bitgeul_core::testkit::{box_fixture, form_fixture, put_slot, BoxSpot};
use rhwp::model::control::Control;
use rhwp::model::table::VerticalAlign;
use rhwp::paint::RenderProfile;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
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

/// 화면 그림에서 읽은, 문단 `para`의 글자마다의 (글 자리, 왼쪽, 가운데 높이, 너비). 빈칸은 뺀다.
fn letters(e: &mut DocEngine, para: u32) -> Vec<(u32, f32, f32, f32)> {
    let svg = e.render_svg(0).expect("화면");
    let text = &e.core_for_test().document().sections[0].paragraphs[para as usize].text;
    let want: Vec<(u32, char)> = (0..).zip(text.chars()).filter(|(_, c)| !c.is_whitespace()).collect();
    let one = |t: &str| {
        let (head, rest) = t.split_once('>')?;
        let num = |key: &str| head.split_once(key)?.1.split('"').next()?.parse::<f32>().ok();
        (!head.contains("fill=\"#ff0000\"")).then_some((rest.chars().next()?, num("x=\"")?, num(" y=\"")?, num("font-size=\"")?))
    };
    let drawn: Vec<_> = svg.split("<text ").skip(1).filter_map(one).collect();
    let from = drawn.windows(want.len()).position(|w| w.iter().zip(&want).all(|(d, w)| d.0 == w.1)).expect("문단의 그림");
    let line = &drawn[from..from + want.len()];
    let width = |i: usize| match (want.get(i + 1), line.get(i + 1)) {
        (Some(next), Some(b)) if next.0 == want[i].0 + 1 && b.2 == line[i].2 => b.1 - line[i].1,
        _ => line[i].3 * if want[i].1.is_ascii() { 0.3 } else { 0.9 },
    };
    want.iter().zip(line).enumerate().map(|(i, (w, d))| (w.0, d.1, d.2 - d.3 * 0.34, width(i))).collect()
}

/// 문단 `para`의 글자마다 왼쪽과 오른쪽 4분의 1을 눌러 그 글자의 앞과 뒤로 가는지, 커서가 거기에 서는지 본다. 글자 수를 준다.
fn press(e: &mut DocEngine, para: u32) -> usize {
    let all = letters(e, para);
    for &(i, x, y, w) in &all {
        for (part, to) in [(0.25, i), (0.75, i + 1)] {
            let c = e.hit(0, x + w * part, y).expect("누르기").expect("자리");
            let rect = c.rect.expect("커서");
            assert_eq!(c.pos, body(para, to), "{i}째 글자");
            assert!((rect.y..rect.y + rect.height).contains(&y), "{i}째 글자: {rect:?} {y}");
            assert!((rect.x - (x + w * (part * 2.0 - 0.5))).abs() < 2.0, "{i}째 글자: {rect:?} {x} {w}");
        }
    }
    all.len()
}

/// 문단 `para`의 글 자리 `at`의 글자.
fn letter(e: &mut DocEngine, para: u32, at: u32) -> (f32, f32, f32) {
    letters(e, para).into_iter().find(|l| l.0 == at).map(|l| (l.1, l.2, l.3)).expect("글자")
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

/// 표지로 바꾼 자리에는 안내문이 보이지 않는다. 거기의 글을 누르면 그 글자로 가고, 표지를 누르면 틀로 간다.
#[test]
fn the_text_behind_a_mark_takes_the_press() {
    let mut doc = form();
    doc.insert_text_native(0, 3, 6, " 제출한다").expect("글");
    for mut e in both(doc) {
        assert_eq!(marks(&e.render_svg(0).expect("화면")).len(), 1);
        // 그린 뒤에도, 고쳐서 나무를 새로 지은 뒤에도 같다.
        assert_eq!(press(&mut e, 3), 9);
        e.apply(&[EditCmd::InsertText { at: body(3, 11), text: ".".into() }], 0).expect("넣기");
        assert_eq!(press(&mut e, 3), 10);
        let (x, y, _) = letter(&mut e, 3, 7);
        let at = e.hit(0, x + 1.0, y).expect("누르기").expect("자리").pos;
        e.apply(&[EditCmd::InsertText { at, text: "꼭 ".into() }], 0).expect("넣기");
        assert_eq!(marks(&e.render_svg(0).expect("화면")).len(), 1, "글이 틀에 들었다");
        // 표지를 누르고 치면 틀에 든다.
        let (x, y, _) = letter(&mut e, 3, 4);
        let at = e.hit(0, x - 1.0, y).expect("누르기").expect("자리").pos;
        e.apply(&[EditCmd::InsertText { at, text: "오월".into() }], 0).expect("넣기");
        assert_eq!(marks(&e.render_svg(0).expect("화면")), []);
    }
}

/// 접힌 뒷줄을 지운 자리에는 다음 문단의 글만 보인다. 줄 사이를 눌러도 앞 문단의 틀로 가지 않는다. 남긴 앞줄은 틀로 간다.
#[test]
fn the_paragraph_under_a_dropped_line_takes_the_press() {
    let mut doc = form();
    let long = "사업의 이름과 목적과 기간을 모두 적고 ".repeat(6).trim().to_string();
    put_slot(&mut doc, &body(3, 6), &long, &long);
    doc.insert_text_native(0, 4, 0, "이 문단의 글은 앞 문단의 틀보다 오른쪽까지 이어진다. ").expect("글");
    let [mut e, _] = both(doc);
    e.apply(&[EditCmd::InsertText { at: body(3, 4), text: "오월".into() }], 0).expect("채우기");
    assert_eq!(marks(&e.render_svg(0).expect("화면")).len(), 1);
    assert!(press(&mut e, 4) > 25);
    let (x, y, _) = letter(&mut e, 4, 20);
    let gap = e.hit(0, x + 2.0, y - 9.0).expect("누르기").expect("자리");
    assert_eq!(gap.pos, body(4, 20));
    let rect = gap.rect.expect("커서");
    assert!((rect.y..rect.y + rect.height).contains(&y));
    let (x, y, w) = letter(&mut e, 3, 7);
    assert_eq!(e.hit(0, x + w + 40.0, y).expect("누르기").expect("자리").pos, body(3, 8));
}

/// 남은 안내문의 줄 수(기준선의 높이로 센다). 칸의 것은 뺀다.
fn guide_lines(svg: &str) -> usize {
    let red = svg.split("<text ").skip(1).filter(|t| t.contains("fill=\"#ff0000\"") && t.contains("oblique"));
    red.filter_map(|t| t.split_once(" y=\"")?.1.split('"').next()).collect::<std::collections::BTreeSet<_>>().len()
}

/// 표지마다 그린 자리의 x.
fn places(svg: &str) -> Vec<f32> {
    svg.split("data-rhwp-slot=\"").skip(1).filter_map(|s| s.split_once("<path d=\"M")?.1.split_once(' ')?.0.parse().ok()).collect()
}

/// 마지막 문단 앞에 `text`를 넣고 틀 `slots`(글 자리, 안내문)를 만든 문서.
fn line(text: &str, slots: &[(u32, &str)]) -> DocumentCore {
    let mut doc = form();
    doc.insert_text_native(0, 4, 0, text).expect("글");
    let len = doc.document().sections[0].paragraphs[4].text.chars().count();
    doc.delete_text_native(0, 4, text.chars().count(), len - text.chars().count()).expect("지우기");
    slots.iter().rev().for_each(|(at, guide)| put_slot(&mut doc, &body(4, *at), guide, guide));
    doc
}

/// rhwp는 한 줄의 둘째 안내문부터 앞 안내문의 폭만큼 밀어 놓는데 글은 밀지 않는다. 표지는 저마다 제 글 자리에 서고, 거기에 친 글은 그 틀에 든다.
#[test]
fn every_mark_on_a_line_stands_at_its_own_slot() {
    let (a, b, c) = ("시작 날짜를 적으세요", "끝 날짜를 적으세요", "맡은 사람을 적으세요");
    for (text, slots) in [
        ("기간: 부터 까지 운영하고 결과를 알린다", vec![(4, a), (7, b)]),
        // 뒤 글이 짧아, 밀려 놓인 둘째 안내문은 글과 겹치지 않는다.
        ("기간: 부터 까지", vec![(4, a), (7, b)]),
        ("기간: 부터 ", vec![(4, a), (7, b)]),
        ("기간: 부터 까지 이고 담당은 이다", vec![(4, a), (7, b), (17, c)]),
    ] {
        for (hwpx, mut e) in both(line(text, &slots)).into_iter().enumerate() {
            let svg = e.render_svg(0).expect("화면");
            let own = |svg: &str| marks(svg).into_iter().filter(|m| m.0.starts_with("0/4/")).collect::<Vec<_>>();
            let want: Vec<_> = slots.iter().map(|(at, guide)| (format!("0/4/{at}"), guide.to_string(), true)).collect();
            assert_eq!(own(&svg), want, "{text} {hwpx}");
            assert!(guide(&raw(&e)).contains("끝날짜를적으세요") && !guide(&svg).contains("날짜를"), "{text} {hwpx}");
            press(&mut e, 4);
            // 표지를 뒤에서부터 눌러 채운다.
            let xs = places(&svg);
            for (i, (at, _)) in slots.iter().enumerate().rev() {
                let x = xs[xs.len() - slots.len() + i];
                // 바로 뒤가 글자면 그 글자의 왼쪽, 아니면 앞 글자(빈칸 하나 건너)의 오른쪽 뒤다.
                let all = letters(&mut e, 4);
                let near = all.iter().find(|l| l.0 == *at).map(|l| l.1).or_else(|| all.last().map(|l| l.1 + l.3 + 5.0)).expect("글자");
                assert!((x - near).abs() < 3.0, "{text} {hwpx} {at}: {x} {near}");
                // Tab으로 가서 선 커서도 거기다.
                let caret = e.caret_rect(&body(4, *at)).expect("커서").expect("자리");
                assert!((caret.x - x).abs() < 3.0, "{text} {hwpx} {at}: {x} {caret:?}");
                let to = e.hit(0, x, all[0].2).expect("누르기").expect("자리").pos;
                assert_eq!(to, body(4, *at), "{text} {hwpx}");
                e.apply(&[EditCmd::InsertText { at: to, text: "값".into() }], 0).expect("채우기");
                assert_eq!(own(&e.render_svg(0).expect("화면")), want[..i], "{text} {hwpx}");
            }
        }
    }
}

/// 앞의 틀은 제 자리가 있고 뒤의 틀만 겹친다: 앞 안내문이 민 글의 자리에 표지가 선다.
#[test]
fn a_mark_follows_the_text_that_was_pushed() {
    let mut doc = line("기간: 부터 까지 운영한다", &[(4, "시작 날짜"), (7, "끝 날짜")]);
    let end = doc.document().sections[0].paragraphs[4].text.chars().count();
    doc.apply_char_format_native(0, 4, 4, end, r#"{"bold":true}"#).expect("굵게");
    for mut e in both(doc) {
        let svg = e.render_svg(0).expect("화면");
        let own: Vec<_> = marks(&svg).into_iter().filter(|m| m.0.starts_with("0/4/")).collect();
        assert_eq!(own, [("0/4/7".into(), "끝 날짜".into(), true)]);
        assert!(guide(&svg).contains("시작날짜"));
        press(&mut e, 4);
        let (x, y, _) = letter(&mut e, 4, 7);
        let mark = *places(&svg).last().expect("표지");
        assert!((mark - x).abs() < 3.0, "{mark} {x}");
        assert_eq!(e.hit(0, mark, y).expect("누르기").expect("자리").pos, body(4, 7));
    }
}

/// 안내문의 밑줄과 취소선, 강조점은 글과 따로 그려진다. 글자만 지우면 종이에 없는 줄이 뒤 글과 다음 문단에 남는다.
#[test]
fn the_lines_of_a_dropped_guide_go_with_it() {
    let long = "사업의 이름과 목적과 기간을 모두 적고 ".repeat(5).trim().to_string();
    // (모양, 안내문 한 줄에 딸린 줄, 한 글자에 딸린 점)
    for (look, rules, dots) in [
        (r#"{"underline":true}"#, 1, 0),
        (r#"{"strikethrough":true}"#, 1, 0),
        (r#"{"emphasisDot":1}"#, 0, 1),
        (r#"{"underline":true,"strikethrough":true,"emphasisDot":1}"#, 2, 1),
    ] {
        // 한 줄짜리는 통째로, 접힌 것은 뒷줄만 지운다.
        for (text, slot, whole) in [("기간은 까지 제출한다", "기간을 적으세요", true), ("사업명은", long.as_str(), false)] {
            let mut doc = line(text, &[(4, slot)]);
            let end = doc.document().sections[0].paragraphs[4].text.chars().count();
            doc.apply_char_format_native(0, 4, 0, end, look).expect("모양");
            doc.split_paragraph_native(0, 4, end, None).expect("문단");
            doc.insert_text_native(0, 5, 0, "이 문단의 글은 앞 문단의 틀보다 오른쪽까지 이어진다.").expect("글");
            doc.apply_char_format_native(0, 5, 0, 30, r#"{"underline":false,"strikethrough":false,"emphasisDot":0}"#).expect("모양");
            let [mut e, _] = both(doc);
            let svg = e.render_svg(0).expect("화면");
            let paper = e.core_for_test().render_page_svg_layer_with_profile_native(0, RenderProfile::Print).expect("인쇄");
            assert!(marks(&svg).contains(&("0/4/4".into(), slot.into(), whole)), "{look} {text}");
            // 칸의 안내문 두 줄, 열네 글자는 늘 남는다.
            let (lines, letters) = (guide_lines(&svg) - 2, guide(&svg).chars().count() - 14);
            assert_eq!(lines == 0, whole, "{look} {text}");
            let more = |tag: &str| svg.matches(tag).count() - paper.matches(tag).count();
            assert_eq!((more("<line "), more("<text ")), (lines * rules, 14 + letters * (1 + dots)), "{look} {text}");
        }
    }
}

/// 안내문의 빈칸 밑에 놓인 글은 가려지지 않아 안내문을 지우지 않는다. 그 글을 눌러도 틀로 가지 않고, 안내문의 글자를 누르면 틀로 간다.
#[test]
fn the_text_under_the_spaces_of_a_guide_takes_the_press() {
    let slot = format!("기간{}끝", " ".repeat(180));
    let mut doc = line("성명은 ", &[(4, &slot)]);
    let end = doc.document().sections[0].paragraphs[4].text.chars().count();
    doc.split_paragraph_native(0, 4, end, None).expect("문단");
    doc.insert_text_native(0, 5, 0, "다음 문단의 글이다").expect("글");
    let [mut e, _] = both(doc);
    let svg = e.render_svg(0).expect("화면");
    assert!(guide(&svg).contains("끝기간") && marks(&svg).iter().all(|m| !m.0.starts_with("0/4/")));
    assert_eq!(press(&mut e, 5), 8);
    let (x, y, w) = letter(&mut e, 4, 2);
    assert_eq!(e.hit(0, x + w + 15.0, y).expect("누르기").expect("자리").pos, body(4, 4));
}

/// 맞붙은 두 빈 틀에서 앞의 것을 채우면 커서 자리가 뒤 틀의 시작과 같아지는데, 이어 친 글은 앞 틀에 든다. 뒤 틀의 표지에는 자리를 적지 않아
/// 그 안내문이 커서 위에 뜨지 않는다. 다시 열어 뒤 틀에 칠 수 있게 되면 적는다.
#[test]
fn a_slot_that_would_not_take_the_text_names_no_place() {
    let own = |svg: &str| marks(svg).into_iter().filter(|m| m.0.starts_with("0/4/")).collect::<Vec<_>>();
    // 두 틀 사이의 글자를 지워 맞붙인다.
    let mut doc = line("받는 이: ·귀하", &[(6, "이름"), (7, "직위")]);
    doc.delete_text_native(0, 4, 8, 1).expect("지우기");
    for mut e in both(doc) {
        assert_eq!(own(&e.render_svg(0).expect("화면")), [("0/4/6".into(), "이름".into(), true)]);
        e.apply(&[EditCmd::InsertText { at: body(4, 6), text: "홍길동".into() }], 0).expect("채우기");
        let svg = e.render_svg(0).expect("화면");
        assert_eq!(own(&svg), []);
        // 표지와 안내문은 그림에 남는다.
        assert!(svg.contains("<g><title>직위</title><path"));
        let o = e.export_for_save().expect("내보내기").merged().expect("병합");
        let mut e = DocEngine::open(&o).expect("다시 열기");
        assert_eq!(own(&e.render_svg(0).expect("화면")), [("0/4/9".into(), "직위".into(), true)]);
    }
}

/// 접힌 뒷줄이 다음 줄의 안내문하고만 겹치면 뒷줄을 지운다. 아래의 안내문은 남는다.
#[test]
fn a_folded_line_gives_way_to_the_next_guide() {
    let long = "사업의 이름과 목적과 기간을 모두 적고 ".repeat(5).trim().to_string();
    let mut doc = line("사업명: ", &[(5, &long)]);
    let end = doc.document().sections[0].paragraphs[4].text.chars().count();
    doc.split_paragraph_native(0, 4, end, None).expect("문단");
    doc.insert_text_native(0, 5, 0, "담당자: ").expect("글");
    put_slot(&mut doc, &body(5, 5), "맡은 사람을 적으세요", "맡은 사람을 적으세요");
    let [mut e, _] = both(doc);
    let svg = e.render_svg(0).expect("화면");
    let own: Vec<_> = marks(&svg).into_iter().filter(|m| !m.0.starts_with("0/3/")).collect();
    assert_eq!(own, [("0/4/5".into(), long, false)]);
    assert!(guide(&svg).contains("맡은사람을적으세요") && guide(&svg).contains("사업의이름과"));
    // 남은 아래 안내문을 누르면 그 틀로 간다.
    let shown = svg.split("<text ").find(|t| t.contains(">맡<")).expect("안내문");
    let num = |key: &str| shown.split_once(key).and_then(|x| x.1.split('"').next()).and_then(|x| x.parse::<f32>().ok()).expect("자리");
    for x in [3.0, 40.0, 90.0] {
        let at = e.hit(0, num("x=\"") + x, num(" y=\"") - 4.0).expect("누르기").expect("자리").pos;
        assert_eq!(at, body(5, 5));
    }
}

/// 안내문에 XML이 받지 않는 글자가 들어도 쪽이 그려진다.
#[test]
fn a_title_holds_only_what_xml_allows() {
    // 값이 없는 틀로 만든다. 글로 넣으면 다시 열 때 안내문과 달라진다. hwpx로 내보내면 그런 글자가 빠진다.
    let mut doc = line("기간은 까지 제출한다", &[]);
    put_slot(&mut doc, &body(4, 4), "기간\u{1}을 \u{fffe}적\u{1f}으\"세요", "");
    for mut e in both(doc) {
        let svg = e.render_svg(0).expect("화면");
        let own: Vec<_> = marks(&svg).into_iter().filter(|m| m.0.starts_with("0/4/")).collect();
        assert_eq!(own, [("0/4/4".into(), "기간을 적으\"세요".into(), true)]);
        assert!(svg.chars().all(|c| matches!(c, '\t' | '\n' | '\r' | ' '..='\u{fffd}' | '\u{10000}'..)));
    }
}

/// 화면 그림의 안내문 글자(빨강·기울임)마다 (글자, 왼쪽, 기준선).
fn red(svg: &str) -> Vec<(char, f32, f32)> {
    svg.split("<text ").skip(1).filter(|t| t.contains("fill=\"#ff0000\"") && t.contains("oblique")).filter_map(glyph).collect()
}

/// `<text ` 뒤의 글에서 읽은 (글자, 왼쪽, 기준선).
fn glyph(t: &str) -> Option<(char, f32, f32)> {
    let (head, rest) = t.split_once('>')?;
    let num = |key: &str| head.split_once(key)?.1.split('"').next()?.parse().ok();
    Some((rest.chars().next()?, num("x=\"")?, num(" y=\"")?))
}

/// 틀 자리마다 굵기를 갈라 안내문이 모두 글처럼 자리를 차지하게 한 문단. `text`의 `|`가 틀 자리다. `at`은 빈 문단이나 칸.
fn roomy(doc: &mut DocumentCore, at: &TextPos, text: &str, guides: &[&str]) -> Vec<TextPos> {
    let path: Vec<_> = at.cell.iter().map(|c| (c.control as usize, c.cell as usize, c.para as usize)).collect();
    let (plain, para) = (text.replace('|', ""), at.para as usize);
    let spots: Vec<usize> = text.chars().enumerate().filter(|(_, c)| *c == '|').enumerate().map(|(n, (i, _))| i - n).collect();
    let end = plain.chars().count();
    if path.is_empty() {
        doc.insert_text_native(0, para, 0, &plain).expect("글");
    } else {
        doc.insert_text_in_cell_by_path(0, para, &path, 0, &plain).expect("글");
    }
    for (i, from) in spots.iter().enumerate().filter(|(i, _)| i % 2 == 0) {
        let to = spots.get(i + 1).copied().unwrap_or(end);
        if *from == to {
            continue;
        }
        let bold = r#"{"bold":true}"#;
        if path.is_empty() {
            doc.apply_char_format_native(0, para, *from, to, bold).expect("굵게");
        } else {
            doc.apply_char_format_in_cell_by_path(0, para, &path, *from, to, bold).expect("굵게");
        }
    }
    let spots: Vec<_> = spots.iter().map(|&o| TextPos { offset: o as u32, ..at.clone() }).collect();
    spots.iter().zip(guides).rev().for_each(|(at, guide)| put_slot(doc, at, guide, guide));
    spots
}

/// 문단 `at`(본문, 칸, 글상자)의 틀마다 든 값.
fn values(e: &DocEngine, at: &TextPos) -> Vec<String> {
    let mut p = &e.core_for_test().document().sections[0].paragraphs[at.para as usize];
    for c in &at.cell {
        p = match &p.controls[c.control as usize] {
            Control::Table(t) => &t.cells[c.cell as usize].paragraphs[c.para as usize],
            Control::Shape(s) => &s.drawing().and_then(|d| d.text_box.as_ref()).expect("글상자").paragraphs[c.para as usize],
            _ => panic!("글이 든 자리"),
        };
    }
    p.field_ranges.iter().map(|r| p.text.chars().skip(r.start_char_idx).take(r.end_char_idx - r.start_char_idx).collect()).collect()
}

/// 화면 그림에서 읽은 안내문마다의 글자들(`red`).
fn guide_letters(e: &mut DocEngine, guides: &[&str], drawn: &[usize]) -> Vec<Vec<(char, f32, f32)>> {
    let all = red(&e.render_svg(0).expect("화면"));
    let mut from = 0;
    let mut letters = vec![Vec::new(); guides.len()];
    for &n in drawn {
        let g: Vec<char> = guides[n].chars().filter(|c| !c.is_whitespace()).collect();
        let i = (from..=all.len() - g.len()).find(|&i| all[i..].iter().zip(&g).all(|(a, c)| a.0 == *c)).expect("보이는 안내문");
        from = i + g.len();
        letters[n] = all[i..from].to_vec();
    }
    letters
}

/// `doc`의 안내문마다 글자 하나하나를 높이 셋으로 눌러 제 틀의 자리가 나오는지, 거기에서 조합하고 친 글이 그 틀에 드는지 본다. `drawn`은 안내문이
/// 그림에 놓인 차례다.
fn press_guides(doc: DocumentCore, at: &TextPos, spots: &[TextPos], guides: &[&str], drawn: &[usize]) {
    for (hwpx, mut e) in both(doc).into_iter().enumerate() {
        let letters = guide_letters(&mut e, guides, drawn);
        for (n, (spot, letters)) in spots.iter().zip(&letters).enumerate().rev() {
            for (c, x, y) in letters {
                for up in [1.0, 4.5, 9.0] {
                    let hit = e.hit(0, x + 4.0, y - up).expect("누르기").expect("자리");
                    assert_eq!(hit.pos, *spot, "{guides:?} {hwpx} {n} {c}");
                    let rect = hit.rect.expect("커서");
                    assert!((rect.y..rect.y + rect.height).contains(&(y - up)), "{guides:?} {hwpx} {n} {c}");
                }
            }
            let (_, x, y) = letters[letters.len() / 2];
            let to = e.hit(0, x + 4.0, y - 4.5).expect("누르기").expect("자리").pos;
            e.compose(&to, "ㄱ").expect("조합");
            e.apply(&[EditCmd::InsertText { at: to, text: "값".into() }], 0).expect("채우기");
            let mut want = vec![""; guides.len()];
            want[n] = "값";
            assert_eq!(values(&e, at), want, "{guides:?} {hwpx}");
            e.undo(9_000_000).expect("되돌리기");
            assert_eq!(values(&e, at), vec![""; guides.len()], "{guides:?} {hwpx}");
        }
    }
}

/// 한 줄에 보이는 안내문이 여럿이면 저마다 누른 안내문의 틀로 간다. rhwp는 둘째부터도 문단의 첫 빈 틀을 준다.
#[test]
fn every_shown_guide_takes_the_press_to_its_own_slot() {
    for (at, text, guides) in [
        (body(4, 0), "성명: |  연락처: |  담당: | 귀하", vec!["성명을 적으세요", "번호를 적으세요", "맡은 이를 적으세요"]),
        // 같은 안내문이 둘이고, 뒤에 글이 없다.
        (body(4, 0), "부터: |  까지: |", vec!["날짜를 적으세요", "날짜를 적으세요"]),
        // 뒤 안내문이 앞 안내문의 처음과 같다.
        (body(4, 0), "부터: |  까지: |", vec!["날짜를 적으세요", "날짜"]),
        (cell(5), "성: |  이름: | 님", vec!["성", "이름"]),
        (cell(5), "앞: |  뒤: |", vec!["글", "글"]),
    ] {
        let mut doc = line("", &[]);
        let spots = roomy(&mut doc, &at, text, &guides);
        press_guides(doc, &at, &spots, &guides, &(0..guides.len()).collect::<Vec<_>>());
    }
}

fn cell(i: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell: i, para: 0 }] }
}

/// 안내문의 바로 위와 아래(줄 사이, 칸의 여백)를 눌러도 그 안내문의 틀로 가고 커서는 그 앞에 선다. 두 틀 사이의 글이 앞 안내문보다 짧으면
/// rhwp는 둘째 틀의 자리를 앞 안내문 한가운데로 친다.
#[test]
fn the_space_above_and_below_a_guide_belongs_to_it() {
    for (at, text, guides) in [
        (body(4, 0), "성명: |  연락처: |", ["성명을 적으세요", "연락처를 적으세요"]),
        (cell(5), "성: |  명: |", ["성씨를", "이름"]),
        // 틀 앞에 글이 없다.
        (cell(5), "| 귀하 |", ["성씨를", "이름"]),
        (body(4, 0), "|", ["성명을 적으세요", ""]),
    ] {
        let mut doc = line("", &[]);
        let guides: Vec<&str> = guides.into_iter().filter(|g| !g.is_empty()).collect();
        let drawn: Vec<usize> = (0..guides.len()).collect();
        // 칸의 글줄 위아래에 여백을 둔다.
        let Control::Table(t) = &mut doc.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
        t.cells.iter_mut().filter(|c| c.row == 2).for_each(|c| (c.height, c.vertical_align) = (c.height + 1500, VerticalAlign::Center));
        t.common.height += 1500;
        let height = t.common.height.to_le_bytes();
        t.raw_ctrl_data[16..20].copy_from_slice(&height);
        let spots = roomy(&mut doc, &at, text, &guides);
        for (hwpx, mut e) in both(doc).into_iter().enumerate() {
            let letters = guide_letters(&mut e, &guides, &drawn);
            for (n, (spot, letters)) in spots.iter().zip(&letters).enumerate() {
                let first = letters[0].1;
                let on = e.hit(0, first + 4.0, letters[0].2 - 4.5).expect("누르기").expect("자리").rect.expect("커서");
                for (c, x, _) in letters {
                    for y in [on.y - 2.0, on.y + on.height + 2.0] {
                        let hit = e.hit(0, x + 4.0, y).expect("누르기").expect("자리");
                        assert_eq!(hit.pos, *spot, "{guides:?} {hwpx} {n} {c} {y}");
                        let rect = hit.rect.expect("커서");
                        assert!((rect.x - first).abs() < 2.0 && (rect.y - on.y).abs() < 2.0, "{guides:?} {hwpx} {n} {c} {y}: {rect:?} {first} {on:?}");
                    }
                }
            }
        }
    }
}

/// 줄 나눔으로 가른 줄마다 같은 안내문의 틀이 하나씩 있고 줄에 글이 없으면, 가운데나 오른쪽으로 맞춘 안내문은 틀 자리에 놓이지 않는다. 그래도 누른
/// 줄의 틀로 간다.
#[test]
fn twin_guides_on_aligned_lines_take_the_press_to_their_own_lines() {
    for align in ["center", "right"] {
        for at in [body(4, 0), cell(5)] {
            let mut doc = line("", &[]);
            let guides = ["날짜", "날짜"];
            let spots = roomy(&mut doc, &at, "|\n|", &guides);
            let look = format!(r#"{{"alignment":"{align}"}}"#);
            match at.cell.first() {
                None => doc.apply_para_format_native(0, 4, &look),
                Some(c) => doc.apply_para_format_in_cell_native(0, 1, c.control as usize, c.cell as usize, 0, &look),
            }
            .expect("맞춤");
            press_guides(doc, &at, &spots, &guides, &[0, 1]);
        }
    }
}

/// 지운 뒷줄은 아래 문단의 보이는 안내문 위를 지나기도 한다. 보이는 안내문을 누르면 그 틀로 가고 커서도 그 줄에 선다.
#[test]
fn a_shown_guide_under_a_dropped_line_takes_the_press() {
    // 두 줄로 접히면 뒷줄이 아래 줄의 위쪽만, 세 줄이면 아래쪽까지 덮는다.
    for times in [5, 7] {
        let long = "사업의 이름과 목적과 기간을 모두 적고 ".repeat(times).trim().to_string();
        let mut doc = line("사업명: ", &[(5, &long)]);
        let end = doc.document().sections[0].paragraphs[4].text.chars().count();
        doc.split_paragraph_native(0, 4, end, None).expect("문단");
        let guide = "날짜를 적으세요";
        // 좁은 글자만 두어야 rhwp가 어림한 틀 자리가 이름표에 닿지 않는다.
        doc.insert_text_native(0, 5, 0, &format!("(1){}(2)", " ".repeat(40))).expect("글");
        put_slot(&mut doc, &body(5, 3), guide, guide);
        let [mut e, _] = both(doc);
        let svg = e.render_svg(0).expect("화면");
        assert!(marks(&svg).contains(&("0/4/5".into(), long.clone(), false)), "{times}: 뒷줄을 지웠다");
        let line = letter(&mut e, 5, 0).1;
        for (c, x, y) in &guide_letters(&mut e, &[guide], &[0])[0] {
            for up in [1.0, 4.5, 9.0] {
                let hit = e.hit(0, x + 4.0, y - up).expect("누르기").expect("자리");
                assert_eq!(hit.pos, body(5, 3), "{times} {c} {up}");
                let rect = hit.rect.expect("커서");
                assert!((rect.y..rect.y + rect.height).contains(&line), "{times} {c} {up}: {rect:?} {line}");
            }
        }
        // 뒤의 글은 지금처럼 그 글자로 간다.
        let (x, y, _) = letter(&mut e, 5, 43);
        assert_eq!(e.hit(0, x + 1.0, y).expect("누르기").expect("자리").pos, body(5, 43));
    }
}

/// 글상자 안에서 빈칸 위에 놓인 안내문도 누르면 틀로 간다. 뒤의 글을 누르면 그 글자로 간다.
#[test]
fn a_guide_over_the_spaces_of_a_box_takes_the_press() {
    for (spot, old) in [(BoxSpot::Plain, "상자 첫째"), (BoxSpot::TableCell(1), "오른칸")] {
        let mut doc = DocumentCore::from_bytes(&box_fixture(false, false)).expect("열기");
        let at = spot.find(&doc);
        let path: Vec<_> = at.cell.iter().map(|c| (c.control as usize, c.cell as usize, c.para as usize)).collect();
        doc.delete_text_in_cell_by_path(0, at.para as usize, &path, 0, old.chars().count()).expect("비우기");
        doc.insert_text_in_cell_by_path(0, at.para as usize, &path, 0, &format!("성: {}(인)", " ".repeat(8))).expect("글");
        let to = TextPos { offset: 3, ..at.clone() };
        put_slot(&mut doc, &to, "이름", "이름");
        for (hwpx, mut e) in both(doc).into_iter().enumerate() {
            assert_eq!(values(&e, &at), [""], "빈 틀로 열린다");
            let letters = guide_letters(&mut e, &["이름"], &[0]).remove(0);
            for (c, x, y) in &letters {
                for up in [1.0, 4.5, 9.0] {
                    let hit = e.hit(0, x + 4.0, y - up).expect("누르기").expect("자리");
                    assert_eq!(hit.pos, to, "{spot:?} {hwpx} {c} {up}");
                    let rect = hit.rect.expect("커서");
                    assert!((rect.y..rect.y + rect.height).contains(&(y - up)) && (rect.x - letters[0].1).abs() < 3.0, "{spot:?} {hwpx} {c}: {rect:?} {letters:?}");
                    assert_eq!(Some(rect), e.caret_rect(&to).expect("커서"), "{spot:?} {hwpx} {c}: 화살표로 온 커서와 같다");
                }
            }
            // 안내문 뒤의 "(인)".
            let svg = e.render_svg(0).expect("화면");
            let texts: Vec<_> = svg.split("<text ").skip(1).filter_map(glyph).collect();
            let from = texts.windows(3).position(|w| w[0].0 == '(' && w[1].0 == '인' && w[2].0 == ')').expect("뒤의 글");
            for (i, (c, x, y)) in texts[from..from + 3].iter().enumerate() {
                let hit = e.hit(0, x + 1.0, y - 4.5).expect("누르기").expect("자리");
                assert_eq!(hit.pos, TextPos { offset: 3 + 8 + i as u32, ..at.clone() }, "{spot:?} {hwpx} {c}");
            }
            e.apply(&[EditCmd::InsertText { at: to.clone(), text: "값".into() }], 0).expect("채우기");
            assert_eq!(values(&e, &at), ["값"], "{spot:?} {hwpx}");
        }
    }
}

/// 1열 2행 표를 둔 곳.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stack {
    Body,
    /// 본문에 글자처럼. 표를 품은 줄이 표를 다 덮는다.
    Inline,
    Box,
}

/// 그 표가 든 문서, 윗칸의 틀 자리와 아랫칸의 첫 자리. 윗칸은 `before` 뒤의 안내문이 접혀 뒷줄이 칸 밖으로 나가고, 아랫칸에는 `below`가 들었다.
fn stacked(place: Stack, before: &str, below: &str) -> (DocumentCore, [TextPos; 2]) {
    let boxed = place == Stack::Box;
    let mut doc = if boxed { DocumentCore::from_bytes(&box_fixture(false, false)).expect("열기") } else { line("", &[]) };
    let para = if boxed { 6 } else { 2 };
    doc.create_table_ex_native(0, para, 0, 2, 1, place == Stack::Inline, None, None).expect("표");
    for (cell, text) in [(0, before), (1, below)].into_iter().filter(|(_, text)| !text.is_empty()) {
        doc.insert_text_in_cell_by_path(0, para, &[(0, cell, 0)], 0, text).expect("칸의 글");
    }
    let offset = before.chars().count() as u32;
    let at = |cell, offset| TextPos { section: 0, para: para as u32, offset, cell: vec![CellStep { control: 0, cell, para: 0 }] };
    let guide = "성명과 소속과 연락처를 모두 적으세요 ".repeat(5).trim().to_string();
    put_slot(&mut doc, &at(0, offset), &guide, &guide);
    if !boxed {
        return (doc, [at(0, offset), at(1, 0)]);
    }
    let table = doc.document().sections[0].paragraphs[para].clone();
    let host = BoxSpot::WithTable.find(&doc);
    let Control::Shape(s) = &mut doc.document_mut().sections[0].paragraphs[2].controls[host.cell[0].control as usize] else { panic!("글상자") };
    s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자").paragraphs[1] = table;
    let step = |cell| vec![CellStep { para: 1, ..host.cell[0] }, CellStep { control: 0, cell, para: 0 }];
    (doc, [(0, offset), (1, 0)].map(|(cell, offset)| TextPos { cell: step(cell), offset, ..host.clone() }))
}

/// 쪽 0에서 그 점을 덮는 가장 작은 칸의 (왼쪽, 위, 너비, 높이).
fn cell_box(e: &DocEngine, x: f32, y: f32) -> (f32, f32, f32, f32) {
    fn walk(n: &RenderNode, at: (f64, f64), out: &mut Vec<(f64, f64, f64, f64)>) {
        let b = &n.bbox;
        if matches!(n.node_type, RenderNodeType::TableCell(_)) && (b.x..b.x + b.width).contains(&at.0) && (b.y..b.y + b.height).contains(&at.1) {
            out.push((b.x, b.y, b.width, b.height));
        }
        n.children.iter().for_each(|c| walk(c, at, out));
    }
    let mut all = Vec::new();
    walk(&e.core_for_test().build_page_render_tree(0).expect("쪽").root, (x.into(), y.into()), &mut all);
    let (x, y, w, h) = all.into_iter().min_by(|a, b| (a.2 * a.3).total_cmp(&(b.2 * b.3))).expect("칸");
    (x as f32, y as f32, w as f32, h as f32)
}

/// 접힌 안내문의 뒷줄이 아랫칸에 걸쳐도 아랫칸을 누르면 아랫칸으로 가고 커서도 거기에 선다.
fn press_below(place: Stack) {
    for (before, below) in [("", ""), ("", "전화:"), ("성명: ", ""), ("성명: ", "전화:")] {
        let (doc, [upper, lower]) = stacked(place, before, below);
        for (hwpx, mut e) in both(doc).into_iter().enumerate() {
            // rhwp가 내보낸 hwpx는 빈 문단의 줄 배치를 적지 않아 안내문이 그려지지 않는다.
            if hwpx == 1 && before.is_empty() {
                continue;
            }
            let case = format!("{place:?} {before:?} {below:?} {hwpx}");
            let caret = e.caret_rect(&lower).expect("커서").expect("네모");
            let (x, y, w, h) = cell_box(&e, caret.x, caret.y + caret.height / 2.0);
            let folded: Vec<_> = red(&raw(&e)).into_iter().filter(|g| g.2 > y + 4.0 && g.2 < y + 60.0).collect();
            assert!(folded.iter().any(|g| g.2 < y + h), "{case}: 뒷줄이 아랫칸에 걸친다");
            for up in 1..h as u32 {
                for part in [0.05, 0.3, 0.5] {
                    let hit = e.hit(0, x + w * part, y + up as f32).expect("누르기").expect("자리");
                    assert_eq!(hit.pos.cell, lower.cell, "{case} {up}/{h} {part}");
                    let rect = hit.rect.expect("커서");
                    assert!(rect.y > y - 1.0 && rect.y + rect.height < y + h + 1.0, "{case} {up}/{h} {part}: {rect:?} {y}");
                }
            }
            // 윗칸에 보이는 줄은 그 틀로 간다. 표 밑으로 나간 줄은 글상자에서만 보인다(본문의 표는 칸에서 잘린다).
            assert_eq!(e.hit(0, x + w * 0.3, y - 6.0).expect("누르기").expect("자리").pos, upper, "{case}");
            if below.is_empty() {
                let (_, left, base) = folded.iter().copied().find(|g| g.2 > y + h + 12.0).expect("표 밑의 줄");
                let to = e.hit(0, left + 2.0, base - 4.5).expect("누르기").map(|h| h.pos);
                assert_eq!(to == Some(upper.clone()), place == Stack::Box, "{case}: {to:?}");
            }
            let at = e.hit(0, x + w * 0.05, y + 3.0).expect("누르기").expect("자리").pos;
            e.apply(&[EditCmd::InsertText { at, text: "값".into() }], 0).expect("치기");
            assert_eq!(values(&e, &upper), [""], "{case}: 윗칸의 틀에 들지 않는다");
        }
    }
}

#[test]
fn a_folded_line_out_of_a_cell_leaves_the_cell_below_alone() {
    press_below(Stack::Body);
    press_below(Stack::Inline);
}

#[test]
fn a_folded_line_out_of_a_cell_in_a_box_leaves_the_cell_below_alone() {
    press_below(Stack::Box);
}

/// 글상자 안의 안내문도 그렇다.
#[test]
fn a_guide_in_a_box_takes_the_press_to_its_own_slot() {
    let mut doc = DocumentCore::from_bytes(&box_fixture(false, false)).expect("열기");
    let at = BoxSpot::Plain.find(&doc);
    let spots = roomy(&mut doc, &at, "성: |  이름: | ", &["성", "이름"]);
    press_guides(doc, &at, &spots, &["성", "이름"], &[0, 1]);
}

/// 빈칸뿐인 줄을 가운데나 오른쪽으로 맞추면 안내문이 틀 자리가 아니라 저마다의 폭으로 자리를 잡아, 긴 뒤 안내문이 앞에 놓이기도 한다.
#[test]
fn guides_on_an_aligned_blank_line_take_the_press_to_their_own_slots() {
    for align in ["center", "right"] {
        for (guides, drawn) in [(["이름", "소속을 적으세요"], [1, 0]), (["이름을 적으세요", "이름"], [0, 1]), (["이름", "이름"], [0, 1])] {
            let mut doc = line("    ", &[]);
            doc.apply_para_format_native(0, 4, &format!(r#"{{"alignment":"{align}"}}"#)).expect("맞춤");
            let spots = [body(4, 1), body(4, 3)];
            spots.iter().zip(guides).rev().for_each(|(at, guide)| put_slot(&mut doc, at, guide, guide));
            press_guides(doc, &spots[0], &spots, &guides, &drawn);
        }
    }
}

/// 같은 안내문의 틀이 한 줄에 둘이면 접힌 뒷줄도 제 틀로 간다. 뒷줄의 글이 안내문의 처음과 같아도 그렇다.
#[test]
fn the_folded_lines_of_twin_guides_go_to_their_own_slots() {
    let apart: String = (0..41u32).filter_map(|i| char::from_u32(0xac00 + i * 28)).collect();
    for guide in [apart, "이름".repeat(21), "이름을".repeat(14)] {
        let mut doc = line("", &[]);
        let spots = roomy(&mut doc, &body(4, 0), "부터: | 그 사이에 벌어진 이름표 까지: |", &[&guide, &guide]);
        // 긴 둘째 틀은 rhwp가 내보낸 hwpx에 남지 않아 hwp로만 본다.
        let [mut e, _] = both(doc);
        let svg = e.render_svg(0).expect("화면");
        assert!(marks(&svg).iter().all(|m| !m.0.starts_with("0/4/")), "{guide}");
        // 뒷줄은 앞 안내문에 밀리지 않고 틀 자리에서 시작한다. 글은 밀려 있어 제 폭으로 자리를 얻는다.
        let first = letter(&mut e, 4, 0).1 + 6.0;
        let back: Vec<_> = red(&svg).into_iter().filter(|l| l.2 > first).collect();
        let row = |y: f32| back.iter().filter(|l| l.2 == y).map(|l| l.1).collect::<Vec<_>>();
        let second = row(back.iter().map(|l| l.2).fold(f32::MAX, f32::min));
        let start = second.windows(2).map(|w| w[1] - w[0]).position(|gap| gap > 20.0).expect("두 뒷줄") + 1;
        let (mut own, mut twin) = (0, 0);
        for (_, x, y) in &back {
            let n = usize::from(*x > second[start] - 1.0);
            *[&mut own, &mut twin][n] += 1;
            assert_eq!(e.hit(0, x + 4.0, y - 4.5).expect("누르기").expect("자리").pos, spots[n], "{guide} {x} {y}");
        }
        assert!(own > 0 && twin > own, "{guide} {own} {twin}");
    }
}

/// 앞 안내문은 빈칸에 들어맞고, 둘째는 제자리라면 들어맞지만 앞 안내문의 폭만큼 밀려 뒤 글 위에 그려진다. 둘째만 표지로 바꾼다.
#[test]
fn a_guide_pushed_over_text_becomes_a_mark() {
    // rhwp는 런의 너비를 글자 수로 나누어 틀 자리를 어림한다. 좁은 글자만 두면 어림한 자리도 틈 안이다.
    let text = format!("(1){}(2){}(3)", " ".repeat(10), " ".repeat(22));
    let doc = line(&text, &[(3, "이름"), (16, "번호를 모두 적으세요")]);
    for mut e in both(doc) {
        // 둘째 안내문은 약 130px, 앞 안내문은 약 26px다. 뒤 글까지의 틈은 둘째보다 넓고 둘을 더한 것보다 좁다.
        let gap = letter(&mut e, 4, 38).0 - letter(&mut e, 4, 15).0;
        assert!((138.0..157.0).contains(&gap), "{gap}");
        let svg = e.render_svg(0).expect("화면");
        let own: Vec<_> = marks(&svg).into_iter().filter(|m| m.0.starts_with("0/4/")).collect();
        assert_eq!(own, [("0/4/16".into(), "번호를 모두 적으세요".into(), true)]);
        let base = letter(&mut e, 4, 0).1;
        let left: Vec<_> = red(&svg).into_iter().filter(|l| (l.2 - base).abs() < 8.0).collect();
        assert_eq!(left.iter().map(|l| l.0).collect::<String>(), "이름");
        assert_eq!(press(&mut e, 4), 9);
        assert_eq!(e.hit(0, left[0].1 + 4.0, base).expect("누르기").expect("자리").pos, body(4, 3));
    }
}
