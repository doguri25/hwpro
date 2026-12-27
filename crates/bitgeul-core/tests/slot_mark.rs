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
        for (text, slot, whole) in [("기간은 까지 제출한다", "기간을 적으세요", true), ("사업명은 ", long.as_str(), false)] {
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
