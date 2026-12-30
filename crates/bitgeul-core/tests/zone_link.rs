//! 머리말·꼬리말, 각주, 글상자와 그 안 표의 칸에 링크와 책갈피를 단다. 저장하고 다시 열어도 쪽의 모습과 링크가 그대로이고, 되돌리면 받은
//! 바이트로 돌아간다. `cargo test -p bitgeul-core --all-features --test zone_link`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{EditCmd, ErrorCode, Placement, TextPos};
use bitgeul_core::testkit::{marked::save, paragraph_of, svgs, wide_fixture, zone_fixture, ZoneSpot};
use rhwp::model::control::Control;

const NOW: u64 = 1_760_000_000_000;
const WEB: &str = "https://example.com/a?b=1;c";

fn insert(at: &TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at.clone(), text: text.into() }
}

fn shift(at: &TextPos, by: u32) -> TextPos {
    TextPos { offset: at.offset + by, ..at.clone() }
}

fn link(at: &TextPos, len: u32, to: Option<&str>) -> EditCmd {
    EditCmd::SetLink { start: at.clone(), end: shift(at, len), address: to.map(Into::into) }
}

fn mark(at: &TextPos, name: &str) -> EditCmd {
    EditCmd::AddBookmark { at: at.clone(), name: name.into() }
}

/// 자리마다 (이름, 받은 파일, 글이 시작하는 자리). 글상자는 만들고 저장해 받은 것으로 삼는다.
fn spots(hwpx: bool) -> Vec<(String, Vec<u8>, TextPos)> {
    let bytes = zone_fixture(hwpx);
    let e = DocEngine::open(&bytes).expect("열기");
    // 각주와 미주가 함께 달린 문단은 hwp에서 잠기므로 각주는 다른 문서의 것을 본다.
    let plain = wide_fixture(hwpx, 2, |_| {});
    let noted = DocEngine::open(&plain).expect("열기");
    let mut out = vec![("Footnote".to_string(), plain, shift(&ZoneSpot::Footnote.find(noted.core_for_test()), 2))];
    for s in [ZoneSpot::Header, ZoneSpot::Footer, ZoneSpot::TableInHeader, ZoneSpot::NoteInCell] {
        let floor = if s == ZoneSpot::NoteInCell { 2 } else { 0 };
        let mut at = shift(&s.find(e.core_for_test()), floor);
        if s == ZoneSpot::TableInHeader {
            at.cell[1].cell = 1;
        }
        out.push((format!("{s:?}"), bytes.clone(), at));
    }
    for host in [ZoneSpot::Body, ZoneSpot::Cell] {
        let mut e = DocEngine::open(&bytes).expect("열기");
        let at = host.find(e.core_for_test());
        let made = e.apply(&[EditCmd::InsertBox { at, width: 20_000, height: 8_000, placement: Placement::Inline }], NOW).expect("글상자");
        e.apply(&[insert(&made.caret.pos, "상자 글입니다")], NOW).expect("상자 글");
        out.push((format!("{host:?}의 글상자"), save(&mut e).expect("저장"), made.caret.pos));
    }
    out
}

fn has(e: &DocEngine, at: &TextPos, f: fn(&Control) -> bool) -> usize {
    paragraph_of(e.core_for_test(), at).controls.iter().filter(|c| f(c)).count()
}

fn is_link(c: &Control) -> bool {
    matches!(c, Control::Field(f) if f.field_type == rhwp::model::control::FieldType::Hyperlink)
}

#[test]
fn links_and_bookmarks_live_outside_the_body_too() {
    let mut bad = Vec::new();
    for hwpx in [true, false] {
        for (name, bytes, at) in spots(hwpx) {
            let name = format!("{name} hwpx={hwpx}");
            let mut e = DocEngine::open(&bytes).expect("열기");
            // 받은 그대로에도, 방금 친 글에도 건다.
            for typed in [false, true] {
                let mut done = 0;
                if typed {
                    e.apply(&[insert(&at, "새 글 ")], NOW).unwrap_or_else(|x| panic!("{name}: {x:?}"));
                    done += 1;
                }
                for (cmd, links, marks) in [(link(&at, 2, Some(WEB)), 1, 0), (mark(&shift(&at, 2), "여기"), 1, 1), (link(&at, 1, None), 0, 1)] {
                    let was = svgs(&mut e);
                    if let Err(x) = e.apply(std::slice::from_ref(&cmd), NOW) {
                        bad.push(format!("{name} typed={typed} {cmd:?}: {x:?}"));
                        break;
                    }
                    done += 1;
                    let count = |e: &DocEngine| (has(e, &at, is_link), has(e, &at, |c| matches!(c, Control::Bookmark(_))));
                    if count(&e) != (links, marks) {
                        bad.push(format!("{name} typed={typed} {cmd:?}: {:?}", count(&e)));
                    }
                    let look = svgs(&mut e);
                    if was.len() != look.len() {
                        bad.push(format!("{name} typed={typed}: 쪽 수"));
                    }
                    match save(&mut e) {
                        Err(x) => bad.push(format!("{name} typed={typed} 저장: {x:?}")),
                        Ok(saved) => {
                            let mut again = DocEngine::open(&saved).expect("다시 열기");
                            if count(&again) != (links, marks) {
                                bad.push(format!("{name} typed={typed} 다시 연 것: {:?}", count(&again)));
                            }
                            if svgs(&mut again) != look {
                                bad.push(format!("{name} typed={typed} 다시 연 모습이 다름 ({cmd:?})"));
                            }
                        }
                    }
                }
                for _ in 0..done {
                    e.undo(NOW).expect("되돌리기");
                }
                if save(&mut e).expect("저장") != bytes {
                    bad.push(format!("{name} typed={typed}: 되돌린 저장본이 받은 것과 다름"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

#[test]
fn a_note_number_takes_no_mark_and_endnotes_stay_shut() {
    for hwpx in [true, false] {
        let mut e = DocEngine::open(&zone_fixture(hwpx)).expect("열기");
        let note = ZoneSpot::Footnote.find(e.core_for_test());
        assert_eq!(e.apply(&[mark(&note, "번호 앞")], NOW).expect_err("번호 앞").code, ErrorCode::BadPosition);
        let end = shift(&ZoneSpot::Endnote.find(e.core_for_test()), 2);
        assert_eq!(e.apply(&[link(&end, 1, Some(WEB))], NOW).expect_err("미주").code, ErrorCode::ZoneUnsupported);
    }
}
