//! 링크를 걸고 떼며(`EditCmd::SetLink`), 책갈피를 달고 지운다(`AddBookmark`·`DropBookmark`).
//! `cargo test -p bitgeul-core --all-features --test anchor`
#![cfg(feature = "testkit")]

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::marked::{build, plain, save, section_xml, shown, steps, Place, Trial, NOW};
use bitgeul_core::testkit::{box_fixture, paragraph_of};
use rhwp::model::control::{Control, Field, FieldType};
use serde_json::json;

const PLACES: [Place; 2] = [Place::Body, Place::Cell];
const WEB: &str = "https://example.com/길?a=1;b#c";

fn link(place: Place, a: usize, b: usize, address: Option<&str>) -> EditCmd {
    EditCmd::SetLink { start: place.at(0, a), end: place.at(0, b), address: address.map(Into::into) }
}

fn mark(place: Place, at: usize, name: &str) -> EditCmd {
    EditCmd::AddBookmark { at: place.at(0, at), name: name.into() }
}

type Make = fn(Place) -> EditCmd;

/// 고치고 저장하고 되돌린 것을 견준다. 다시 한 저장본은 처음 고친 것과 같다.
fn check(cases: &[(&str, Make, &str)]) {
    let mut bad = Vec::new();
    for (para, make, want) in cases {
        for place in PLACES {
            for hwpx in [true, false] {
                if !hwpx && para.contains('①') {
                    continue;
                }
                let bytes = build(place, hwpx, &[para, "딴 문단"]);
                let want = plain(&[want, "딴 문단"]);
                let want: Vec<&str> = want.iter().map(String::as_str).collect();
                bad.extend(Trial { name: para, bytes: &bytes, place, hwpx, want: &want }.run(steps(vec![make(place)])));
                let mut e = DocEngine::open(&bytes).expect("열기");
                if let Err(x) = e.apply(&[make(place)], NOW) {
                    bad.push(format!("{para} {place:?} hwpx={hwpx}: {x:?}"));
                    continue;
                }
                let first = save(&mut e).expect("저장");
                e.undo(NOW).expect("되돌리기");
                e.redo(NOW).expect("다시 하기");
                if save(&mut e).expect("다시 한 저장") != first {
                    bad.push(format!("{para} {place:?} hwpx={hwpx} 다시 한 저장본이 처음과 다름"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

#[test]
fn a_link_is_put_on_the_chosen_text() {
    check(&[
        ("가나다라", |p| link(p, 1, 3, Some(WEB)), "가{L나다}라"),
        ("가나다라", |p| link(p, 0, 4, Some(WEB)), "{L가나다라}"),
        // 다른 필드와 겹치면 긴 것이 바깥이다.
        ("가{M나}다라", |p| link(p, 0, 4, Some(WEB)), "{L가{M나}다라}"),
        ("{M가나}다라", |p| link(p, 0, 3, Some(WEB)), "{L{M가나}다}라"),
        ("가{M나다라}", |p| link(p, 1, 3, Some(WEB)), "가{M{L나다}라}"),
        ("가{S나다}라", |p| link(p, 1, 3, Some(WEB)), "가{S{L나다}}라"),
        // 글 사이의 각주와 표는 링크 안에 든다. 고른 글의 앞뒤에 놓인 것은 밖이다.
        ("가나¹다라", |p| link(p, 1, 3, Some(WEB)), "가{L나¹다}라"),
        ("가나▦다라", |p| link(p, 2, 4, Some(WEB)), "가나▦{L다라}"),
        ("가나다¹라", |p| link(p, 1, 3, Some(WEB)), "가{L나다}¹라"),
        ("가①나②다라", |p| link(p, 0, 3, Some(WEB)), "{L가①나②다}라"),
    ]);
}

#[test]
fn a_link_in_the_way_is_changed_or_replaced() {
    check(&[
        // 링크의 안이면 주소만 바뀐다. 커서만 있어도 된다.
        ("가{L나다라}마", |p| link(p, 2, 3, Some(WEB)), "가{L나다라}마"),
        ("가{L나다라}마", |p| link(p, 2, 2, Some(WEB)), "가{L나다라}마"),
        // 통째로 품으면 새 링크 하나가 된다.
        ("가{L나}다{L라}마", |p| link(p, 0, 5, Some(WEB)), "{L가나다라마}"),
        ("가{L나{M다}}라", |p| link(p, 0, 3, Some(WEB)), "{L가나{M다}}라"),
    ]);
}

#[test]
fn a_link_is_taken_off_and_its_text_stays() {
    check(&[
        ("가{L나다라}마", |p| link(p, 2, 2, None), "가나다라마"),
        ("가{L나}다{L라}마", |p| link(p, 0, 5, None), "가나다라마"),
        // 반만 골라도 통째로 뗀다.
        ("가{L나다}라", |p| link(p, 2, 4, None), "가나다라"),
        ("{M가{L나¹다}}라", |p| link(p, 1, 2, None), "{M가나¹다}라"),
        // 맞붙은 두 링크 사이의 커서는 뒤의 것이다.
        ("{L가나}{L다라}", |p| link(p, 2, 2, None), "{L가나}다라"),
    ]);
}

#[test]
fn a_bookmark_is_put_outside_the_fields() {
    check(&[
        ("가나다라", |p| mark(p, 2, "둘째"), "가나⚑다라"),
        ("가나다라", |p| mark(p, 0, "처음"), "⚑가나다라"),
        ("가나다라", |p| mark(p, 4, "끝"), "가나다라⚑"),
        ("가{L나다}라", |p| mark(p, 1, "링크 앞"), "가⚑{L나다}라"),
        ("가{L나다}라", |p| mark(p, 3, "링크 뒤"), "가{L나다}⚑라"),
        ("가{L나다}라", |p| mark(p, 2, "링크 안"), "가{L나⚑다}라"),
        ("가{S나}라", |p| mark(p, 1, "틀 앞"), "가⚑{S나}라"),
        ("가{B안내말}라", |p| mark(p, 1, "빈 틀 앞"), "가⚑{B안내말}라"),
        ("가나¹다라", |p| mark(p, 2, "각주 앞"), "가나⚑¹다라"),
        ("가①나②다", |p| mark(p, 2, "칠 뒤"), "가①나②⚑다"),
    ]);
}

#[test]
fn a_bookmark_is_deleted_wherever_it_came_from() {
    check(&[
        ("가나⚑다라", |p| EditCmd::DropBookmark { at: p.at(0, 2), name: "자리0".into() }, "가나다라"),
        ("⚑가나", |p| EditCmd::DropBookmark { at: p.at(0, 0), name: "자리0".into() }, "가나"),
        ("가¹⚑▦나", |p| EditCmd::DropBookmark { at: p.at(0, 1), name: "자리1".into() }, "가¹▦나"),
        ("가{L나⚑다}라", |p| EditCmd::DropBookmark { at: p.at(0, 2), name: "자리0".into() }, "가{L나다}라"),
        // 글을 묶은 책갈피도 지운다.
        ("가{K나다}라", |p| EditCmd::DropBookmark { at: p.at(0, 1), name: "책갈피0".into() }, "가나다라"),
    ]);
}

fn field(e: &DocEngine, at: &TextPos) -> Field {
    let p = paragraph_of(e.core_for_test(), at);
    let link = |c: &Control| if let Control::Field(f) = c { (f.field_type == FieldType::Hyperlink).then(|| f.clone()) } else { None };
    p.controls.iter().find_map(link).expect("링크")
}

/// 글자마다 (색, 밑줄이 있는가).
fn looks(e: &DocEngine, at: &TextPos) -> Vec<(u32, bool)> {
    let core = e.core_for_test();
    let p = paragraph_of(core, at);
    let shape = |i: usize| p.char_shape_id_at(i).map_or(0, |id| id as usize);
    let of = |i: usize| &core.document().doc_info.char_shapes[shape(i)];
    (0..p.text.chars().count()).map(|i| (of(i).text_color, of(i).underline_type != Default::default())).collect()
}

const BLUE: (u32, bool) = (0x00FF_0000, true);
const BLACK: (u32, bool) = (0, false);

#[test]
fn the_address_and_the_look_are_saved() {
    for place in PLACES {
        for hwpx in [true, false] {
            let o = build(place, hwpx, &["가나다라", "딴 문단"]);
            let mut e = DocEngine::open(&o).expect("열기");
            let head = place.at(0, 0);
            e.apply(&[link(place, 1, 3, Some(WEB))], NOW).expect("걸기");
            assert_eq!(looks(&e, &head), [BLACK, BLUE, BLUE, BLACK]);
            let again = DocEngine::open(&save(&mut e).expect("저장")).expect("다시 열기");
            assert_eq!(looks(&again, &head), [BLACK, BLUE, BLUE, BLACK], "{place:?} hwpx={hwpx}");
            assert_eq!(field(&again, &head).command, "https\\://example.com/길?a=1\\;b\\#c;1;0;0;");
            assert!(field(&again, &head).hyperlink_format.is_none(), "rhwp만 아는 자리에 적지 않는다");
            // 안에서 주소를 바꾸면 글의 모습은 그대로다.
            for (address, command) in [("mailto:a@example.com", "mailto\\:a@example.com;1;0;0;"), (WEB, "https\\://example.com/길?a=1\\;b\\#c;1;0;0;")] {
                e.apply(&[link(place, 2, 2, Some(address))], NOW).expect("바꾸기");
                assert_eq!(field(&e, &head).command, command);
                assert_eq!(e.format_state(&place.at(0, 2), &place.at(0, 2)).expect("상태").link.as_deref(), Some(address));
                save(&mut e).expect("저장");
            }
            e.apply(&[link(place, 2, 2, None)], NOW).expect("떼기");
            assert_eq!(looks(&e, &head), [BLACK; 4]);
            assert_eq!(e.format_state(&place.at(0, 2), &place.at(0, 2)).expect("상태").link, None);
            assert!(save(&mut e).expect("저장") == o, "{place:?} hwpx={hwpx}: 걸었다 떼면 받은 파일이다");
        }
    }
}

/// 링크가 아닌 까닭으로 꾸민 글은 링크를 떼도 그대로다.
#[test]
fn a_look_the_link_did_not_give_stays() {
    let o = build(Place::Body, true, &["가{L나다}라", "딴 문단"]);
    let mut e = DocEngine::open(&o).expect("열기");
    let was = looks(&e, &Place::Body.at(0, 0));
    e.apply(&[link(Place::Body, 2, 2, None)], NOW).expect("떼기");
    assert_eq!(looks(&e, &Place::Body.at(0, 0)), was);
}

#[test]
fn a_link_leads_to_a_bookmark() {
    for hwpx in [true, false] {
        let o = build(Place::Body, hwpx, &["가나다라", "⚑딴 문단"]);
        let mut e = DocEngine::open(&o).expect("열기");
        e.apply(&[link(Place::Body, 0, 2, Some("#자리0"))], NOW).expect("걸기");
        let again = DocEngine::open(&save(&mut e).expect("저장")).expect("다시 열기");
        assert_eq!(field(&again, &Place::Body.at(0, 0)).command, "?자리0;0;0;0;", "hwpx={hwpx}");
        assert_eq!(again.bookmark_named("자리0"), Some(Place::Body.at(1, 0)));
        let err = e.apply(&[link(Place::Body, 2, 4, Some("#없는 자리"))], NOW).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadArgs);
    }
}

#[test]
fn bookmarks_are_listed_with_their_place() {
    for hwpx in [true, false] {
        let o = build(Place::Cell, hwpx, &["가나⚑다라", "가{K나}⚑"]);
        let mut e = DocEngine::open(&o).expect("열기");
        let got = e.bookmarks().expect("목록");
        let brief: Vec<_> = got.bookmarks.iter().map(|b| (b.name.as_str(), b.at.clone(), b.page, b.fixed)).collect();
        let at = |p, o| Some(Place::Cell.at(p, o));
        assert_eq!(brief, [("자리0", at(0, 2), Some(0), false), ("책갈피0", at(1, 1), Some(0), false), ("자리1", at(1, 2), Some(0), false)], "hwpx={hwpx}");
        assert_eq!((got.total, got.revision), (3, 0));
        assert!(save(&mut e).expect("저장") == o);
    }
    // 머리말의 것도 지울 수 있다.
    let o = build(Place::Header, true, &["머⚑리말"]);
    let mut e = DocEngine::open(&o).expect("열기");
    let got = e.bookmarks().expect("목록").bookmarks;
    assert_eq!(got.iter().map(|b| (b.name.as_str(), b.fixed)).collect::<Vec<_>>(), [("자리0", false)]);
    e.apply(&[EditCmd::DropBookmark { at: got[0].at.clone().expect("자리"), name: "자리0".into() }], NOW).expect("지우기");
    assert_eq!(e.bookmarks().expect("목록").total, 0);
    e.undo(NOW).expect("되돌리기");
    assert!(save(&mut e).expect("저장") == o);
}

#[test]
fn what_cannot_be_done_is_refused_and_changes_nothing() {
    let place = Place::Body;
    let long = "가".repeat(101);
    let cases: Vec<(&str, EditCmd, ErrorCode)> = vec![
        ("가나다라", link(place, 1, 1, Some(WEB)), ErrorCode::BadArgs),
        ("가나다라", link(place, 1, 3, Some("javascript:alert(1)")), ErrorCode::BadArgs),
        ("가나다라", link(place, 1, 3, Some("file:///etc/passwd")), ErrorCode::BadArgs),
        ("가나다라", link(place, 1, 3, Some("https://a@example.com/")), ErrorCode::BadArgs),
        ("가나다라", link(place, 1, 3, Some("https://example.com/가 나")), ErrorCode::BadArgs),
        ("가나다라", link(place, 1, 3, Some("")), ErrorCode::BadArgs),
        ("가나다라", link(place, 3, 1, Some(WEB)), ErrorCode::BadArgs),
        ("가나다라", link(place, 1, 9, Some(WEB)), ErrorCode::BadPosition),
        ("가나다라", EditCmd::SetLink { start: place.at(0, 1), end: place.at(1, 1), address: None }, ErrorCode::BadArgs),
        // 반만 걸친 링크.
        ("가{L나다}라", link(place, 2, 4, Some(WEB)), ErrorCode::NotEditable),
        ("가나다라", mark(place, 1, ""), ErrorCode::BadArgs),
        ("가나다라", mark(place, 1, " 앞 빈칸"), ErrorCode::BadArgs),
        ("가나다라", mark(place, 1, "줄\n바꿈"), ErrorCode::BadArgs),
        ("가나다라", mark(place, 1, &long), ErrorCode::BadArgs),
        ("가나다라", mark(place, 9, "멀리"), ErrorCode::BadPosition),
        ("가⚑나다라", mark(place, 3, "자리0"), ErrorCode::BadArgs),
        ("가{K나}다라", mark(place, 3, "책갈피0"), ErrorCode::BadArgs),
        // 누름틀의 안.
        ("가{S나다}라", mark(place, 2, "틀 안"), ErrorCode::PartLocked),
        ("가⚑나다라", EditCmd::DropBookmark { at: place.at(0, 2), name: "자리0".into() }, ErrorCode::BadPosition),
        ("가⚑나다라", EditCmd::DropBookmark { at: place.at(0, 1), name: "자리1".into() }, ErrorCode::BadPosition),
    ];
    for (para, cmd, code) in cases {
        let o = build(place, true, &[para, "딴 문단"]);
        let mut e = DocEngine::open(&o).expect("열기");
        let was = shown(e.core_for_test(), place, 2);
        let err = e.apply(std::slice::from_ref(&cmd), NOW).expect_err(&format!("{cmd:?}"));
        assert_eq!(err.code, code, "{cmd:?}: {}", err.detail);
        assert_eq!((shown(e.core_for_test(), place, 2), e.revision()), (was, 0), "{cmd:?}");
        assert!(save(&mut e).expect("저장") == o, "{cmd:?}");
    }
    // 혼자 와야 한다(머리말, 각주 같은 자리는 `zone_link`가 본다).
    let mut e = DocEngine::open(&build(place, true, &["가나다라", "딴 문단"])).expect("열기");
    let two = [mark(place, 1, "하나"), mark(place, 2, "둘")];
    assert_eq!(e.apply(&two, NOW).unwrap_err().code, ErrorCode::BadArgs);
}

/// 같은 주소로 바꾸거나 링크가 없는 글에서 떼는 것은 할 일이 없다: 되돌릴 것도 남지 않는다.
#[test]
fn nothing_to_do_leaves_no_trace() {
    let place = Place::Body;
    let mut e = DocEngine::open(&build(place, true, &["가{L나다}라", "딴 문단"])).expect("열기");
    let same = e.format_state(&place.at(0, 2), &place.at(0, 2)).expect("상태").link.expect("주소");
    for cmd in [link(place, 2, 2, Some(&same)), link(place, 4, 4, None)] {
        e.apply(&[cmd], NOW).expect("할 일 없음");
        assert_eq!(e.revision(), 0);
        assert!(e.undo(NOW).expect("되돌리기").is_none());
    }
}

/// 여러 줄 문단의 줄은 그대로고, 파일에서 달라지는 것은 그 문단뿐이다.
#[test]
fn lines_and_other_paragraphs_stay() {
    let long: String = (0..90).map(|i| format!("낱말{i} ")).collect();
    let o = build(Place::Body, true, &["앞", &long, "뒤"]);
    let lines = |e: &DocEngine| {
        let p = paragraph_of(e.core_for_test(), &Place::Body.at(1, 0));
        let first = |l: &rhwp::model::paragraph::LineSeg| p.char_offsets.iter().filter(|x| **x < p.line_seg_text_start_of(l.text_start)).count();
        p.line_segs.iter().map(|l| (first(l), l.vertical_pos, l.line_height)).collect::<Vec<_>>()
    };
    let paras = |b: &[u8]| section_xml(b).split("<hp:p ").map(str::to_string).collect::<Vec<_>>();
    for cmd in [
        EditCmd::SetLink { start: Place::Body.at(1, 100), end: Place::Body.at(1, 220), address: Some(WEB.into()) },
        EditCmd::AddBookmark { at: Place::Body.at(1, 150), name: "가운데".into() },
    ] {
        let mut e = DocEngine::open(&o).expect("열기");
        let was = lines(&e);
        assert!(was.len() > 3);
        e.apply(&[cmd], NOW).expect("고치기");
        assert_eq!(lines(&e), was);
        let out = save(&mut e).expect("저장");
        let again = DocEngine::open(&out).expect("다시 열기");
        assert_eq!(lines(&again), was);
        let (a, b) = (paras(&o), paras(&out));
        assert_eq!(a.len(), b.len());
        let changed: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
        assert_eq!(changed, [2], "고친 문단만");
    }
}

/// 명령 길: 목록과, 누른 자리의 링크가 가는 책갈피.
#[test]
fn commands_tell_the_place_of_the_bookmark() {
    let dir = tempfile::tempdir().expect("임시 폴더");
    let path = dir.path().join("책갈피.hwpx");
    let mut e = DocEngine::open(&build(Place::Body, true, &["가나다라", "⚑딴 문단"])).expect("열기");
    e.apply(&[link(Place::Body, 0, 4, Some("#자리0"))], NOW).expect("걸기");
    let sel = e.select(&Place::Body.at(0, 1), &Place::Body.at(0, 2)).expect("선택").rects[0];
    std::fs::write(&path, save(&mut e).expect("저장")).expect("쓰기");
    let core = Core::with_fixture_root(dir.path().to_path_buf());
    let id = dispatch(&core, "doc_open_path", json!({ "path": "책갈피.hwpx" })).expect("열기")["docId"].as_str().expect("문서").to_string();
    core.docs.wait_settled(&id, std::time::Duration::from_secs(20)).expect("다 열림");
    let v = dispatch(&core, "doc_bookmarks", json!({ "docId": id })).expect("목록");
    assert_eq!(v["bookmarks"][0], json!({ "name": "자리0", "at": Place::Body.at(1, 0), "page": 0 }));
    let hit = json!({ "docId": id, "page": sel.page, "x": sel.x + sel.width / 2.0, "y": sel.y + sel.height / 2.0 });
    let v = dispatch(&core, "doc_link_at", hit).expect("링크");
    assert_eq!((&v["address"], &v["url"], &v["to"]), (&json!("#자리0"), &json!(null), &json!(Place::Body.at(1, 0))));
}

/// 링크나 메모가 달린 문단의 글상자 안에도 링크를 단다. rhwp는 글상자의 글에 달 때 품은 문단의 것을 보지 못해 같은 번호를 주었고,
/// 그러면 저장이 거절되었다.
#[test]
fn a_link_in_a_box_and_one_beside_it_are_told_apart() {
    for hwpx in [true, false] {
        let mut e = DocEngine::open(&box_fixture(hwpx, false)).unwrap();
        let body = |offset| TextPos { section: 0, para: 0, offset, cell: vec![] };
        let link = |start, end| EditCmd::SetLink { start, end, address: Some("https://example.com".into()) };
        let memo = |start, end| EditCmd::AddMemo { start, end, text: "메모".into(), author: "나".into(), time: None };
        e.apply(&[link(body(3), body(5))], NOW).unwrap();
        e.apply(&[memo(body(0), body(2))], NOW).unwrap();
        let paras = &e.core_for_test().document().sections[0].paragraphs;
        let control = paras[0].controls.iter().position(|c| matches!(c, Control::Shape(_))).unwrap() as u32;
        let inner = |offset| TextPos { cell: vec![CellStep { control, cell: 0, para: 2 }], ..body(offset) };
        e.apply(&[link(inner(4), inner(5))], NOW).unwrap();
        let mut ids = Vec::new();
        bitgeul_core::testkit::each_field(e.core_for_test().document(), &mut |f| ids.push(f.field_id));
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert!(count >= 3 && ids.len() == count, "hwpx {hwpx}: {ids:?}");
        save(&mut e).unwrap_or_else(|x| panic!("hwpx {hwpx}: {x}"));
    }
}
