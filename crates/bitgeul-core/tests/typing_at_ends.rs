//! 필드가 끝나는 자리에 이어 치기. rhwp 0.9.2의 글 넣기는 메모·상호 참조·문서 요약의 범위를 친 글까지 늘리면서, 글자의 칸은 끝 표지 뒤로 잡는다.
//! 둘이 어긋난 문단은 화면에서는 멀쩡한데, 저장하면 뒤의 각주 번호나 표가 친 글 앞으로 오고 뒤에 링크나 메모가 있으면 저장이 거절된다.
//! `cargo test -p bitgeul-core --all-features --test typing_at_ends`
#![cfg(feature = "testkit")]

use bitgeul_core::protocol::EditCmd;
use bitgeul_core::testkit::marked::{build, steps, typings, Place, Trial};

/// 첫 문단의 글 자리 `at`에 "새글"을 치면 `want`가 된다.
type Case = (&'static str, usize, &'static str);

/// 본문과 칸에서, 형광펜이 없으면 hwp로도, 네 가지로 친다.
fn check(places: &[Place], cases: &[Case]) {
    let mut bad = Vec::new();
    for &(para, at, want) in cases {
        for &place in places {
            for hwpx in [true, false] {
                if !hwpx && para.contains(['①', '②']) {
                    continue;
                }
                let bytes = build(place, hwpx, &[para, "딴 문단"]);
                for (name, way) in typings(place, 0, at) {
                    bad.extend(Trial { name: &format!("{para} {at} {name}"), bytes: &bytes, place, hwpx, want: &[want, "딴 문단"] }.run(way));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

const PLACES: [Place; 2] = [Place::Body, Place::Cell];

#[test]
fn typing_at_the_end_of_a_memo_stays_in_it() {
    check(&PLACES, &[
        ("가{M값임}", 3, "가{M값임새글}"),
        ("가{M값임}나다라¹마", 3, "가{M값임새글}나다라¹마"),
        ("가{M값임}¹나", 3, "가{M값임새글}¹나"),
        ("가{M값임}나다라▦마", 3, "가{M값임새글}나다라▦마"),
        ("가{M값임}▦마", 3, "가{M값임새글}▦마"),
        ("가{M값임}나{L다라}마", 3, "가{M값임새글}나{L다라}마"),
        ("가{M값임}{L다라}마", 3, "가{M값임새글}{L다라}마"),
        ("가{M값임}나{M다라}마", 3, "가{M값임새글}나{M다라}마"),
        ("가{M값임}{M나다}라", 3, "가{M값임새글}{M나다}라"),
    ]);
}

/// 메모와 링크가 겹쳤을 때. 링크·날짜·경로·책갈피는 경계에 친 글을 밖에 둔다: 가장 바깥의 그런 필드 바로 뒤다.
#[test]
fn a_link_does_not_grow_with_the_memo() {
    check(&PLACES, &[
        ("가{M{L값임}}나다라¹마", 3, "가{M{L값임}새글}나다라¹마"),
        ("가{M값{L임}}나¹마", 3, "가{M값{L임}새글}나¹마"),
        ("가{L{M값임}}나다라¹마", 3, "가{L{M값임}}새글나다라¹마"),
        ("가{L값{M임}}나다{L라}마", 3, "가{L값{M임}}새글나다{L라}마"),
        ("가{L값임}나¹마", 3, "가{L값임}새글나¹마"),
        ("가{D값임}나¹마", 3, "가{D값임}새글나¹마"),
        ("가{P값임}¹마", 3, "가{P값임}새글¹마"),
        ("가{K값임}나{L다}마", 3, "가{K값임}새글나{L다}마"),
    ]);
}

#[test]
fn other_fields_that_grow_are_the_same() {
    check(&PLACES, &[
        ("가{R값임}나다라¹마", 3, "가{R값임새글}나다라¹마"),
        ("가{U값임}나{L다라}마", 3, "가{U값임새글}나{L다라}마"),
        ("가{C값임}나다라¹마", 3, "가{C값임새글}나다라¹마"),
        ("가{R값임}{D나다}라", 3, "가{R값임새글}{D나다}라"),
    ]);
}

/// 한/글에서 칠한 형광펜과 누름틀이 가까이 있어도 같다.
#[test]
fn pens_and_slots_nearby_do_not_matter() {
    check(&PLACES, &[
        ("가{M값임}나①다②{L라마}바", 3, "가{M값임새글}나①다②{L라마}바"),
        ("가{M값임}①나②다{L라}마", 3, "가{M값임새글}①나②다{L라}마"),
        ("①가{M값임}②나다{L라}마", 3, "①가{M값임새글}②나다{L라}마"),
        ("가{M값임}나다라{S마바}사¹아", 3, "가{M값임새글}나다라{S마바}사¹아"),
        ("가{M{L값임}}나{S마바}사¹아", 3, "가{M{L값임}새글}나{S마바}사¹아"),
    ]);
}

/// 번호 앞의 커서에 친 글은 번호 앞에 선다. 번호 뒤에서 시작하는 필드는 그대로 뒤로 밀린다.
#[test]
fn typing_before_a_number_leaves_the_field_after_it() {
    check(&PLACES, &[
        ("가¹{M나다}라", 1, "가새글¹{M나다}라"),
        ("가¹{R나다}라{L마}바", 1, "가새글¹{R나다}라{L마}바"),
        ("가¹{L나다}라{L마}바", 1, "가새글¹{L나다}라{L마}바"),
        ("가{M나다}라¹마", 1, "가{M새글나다}라¹마"),
    ]);
}

/// 각주와 머리말의 글에도 같은 필드가 있다.
#[test]
fn notes_and_headers_are_the_same() {
    check(&[Place::Note, Place::Header], &[("가{R값임}나{L다라}마", 3, "가{R값임새글}나{L다라}마"), ("가{U값임}", 3, "가{U값임새글}")]);
    check(&[Place::Header], &[("가{U값임}나▦마", 3, "가{U값임새글}나▦마")]);
}

/// 메모가 걸린 글의 끝 글자를 지우고 다시 치기, 이어 친 뒤 뒤의 글에 메모와 각주를 달기.
#[test]
fn going_on_after_typing() {
    let mut bad = Vec::new();
    for place in PLACES {
        for hwpx in [true, false] {
            let put = |at, text: &str| EditCmd::InsertText { at: place.at(0, at), text: text.into() };
            let cut = |a, b| EditCmd::DeleteRange { from: place.at(0, a), to: place.at(0, b) };
            let note = |a| EditCmd::MakeNote { at: place.at(0, a), after: None };
            let memo = |a, b| EditCmd::AddMemo { start: place.at(0, a), end: place.at(0, b), text: "확인".into(), author: String::new(), time: None };
            let mut all = vec![
                ("가{M값임}나다라¹마", vec![cut(2, 3), put(2, "새글")], "가{M값새글}나다라¹마"),
                ("가{M값임}나다라", vec![put(3, "새글"), note(7)], "가{M값임새글}나다¹라"),
                ("가{M값임}나다라", vec![put(3, "새글"), note(5)], "가{M값임새글}¹나다라"),
            ];
            if hwpx {
                all.extend([
                    ("가{M값임}나다라마", vec![put(3, "새글"), memo(6, 8)], "가{M값임새글}나{M다라}마"),
                    ("가값임나다라마", vec![memo(1, 3), put(3, "새글"), note(6)], "가{M값임새글}나¹다라마"),
                    ("가값임나다라마", vec![memo(1, 3), put(3, "새글"), memo(6, 8), put(8, "더")], "가{M값임새글}나{M다라더}마"),
                    ("가값임나다라마", vec![memo(1, 3), put(3, "새"), put(4, "글"), put(5, " "), cut(5, 6), memo(5, 7)], "가{M값임새글}{M나다}라마"),
                ]);
            }
            for (para, cmds, want) in all {
                let bytes = build(place, hwpx, &[para, "딴 문단"]);
                bad.extend(Trial { name: &format!("{para} {cmds:?}"), bytes: &bytes, place, hwpx, want: &[want, "딴 문단"] }.run(steps(cmds)));
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 미주의 번호는 본문에서도 칸에서도 각주와 같다.
#[test]
fn endnotes_are_like_footnotes() {
    check(&PLACES, &[
        ("가{M값임}나다라ⁱ마", 3, "가{M값임새글}나다라ⁱ마"),
        ("가{M값임}ⁱ나", 3, "가{M값임새글}ⁱ나"),
        ("가{L값임}ⁱ나", 3, "가{L값임}새글ⁱ나"),
        ("가{M{L값임}}ⁱ나", 3, "가{M{L값임}새글}ⁱ나"),
        ("가{M값임}¹ⁱ나", 3, "가{M값임새글}¹ⁱ나"),
        ("가ⁱ{M나다}라", 1, "가새글ⁱ{M나다}라"),
        ("가ⁱ{R나다}라{L마}바", 1, "가새글ⁱ{R나다}라{L마}바"),
        ("가{M값임}나①다②ⁱ{L라마}바", 3, "가{M값임새글}나①다②ⁱ{L라마}바"),
        ("가{S나다}ⁱ라", 3, "가{S나다새글}ⁱ라"),
    ]);
}

/// 메모가 걸린 글 뒤에 이어 친 다음 미주를 달고, 미주 뒤에 메모를 단다.
#[test]
fn endnotes_after_typing() {
    let place = Place::Body;
    let put = |at, text: &str| EditCmd::InsertText { at: place.at(0, at), text: text.into() };
    let endnote = |a| EditCmd::MakeEndnote { at: place.at(0, a), after: None };
    let memo = |a, b| EditCmd::AddMemo { start: place.at(0, a), end: place.at(0, b), text: "확인".into(), author: String::new(), time: None };
    let mut bad = Vec::new();
    for (para, cmds, want) in [
        ("가{M값임}나다라", vec![put(3, "새글"), endnote(7)], "가{M값임새글}나다ⁱ라"),
        ("가{M값임}나다라", vec![put(3, "새글"), endnote(5)], "가{M값임새글}ⁱ나다라"),
        ("가값임나다라마", vec![memo(1, 3), endnote(3), put(5, "더")], "가{M값임}ⁱ나다더라마"),
        ("가값임ⁱ나다라마", vec![memo(3, 5), put(5, "더")], "가값임ⁱ{M나다더}라마"),
        ("가값임ⁱ나다라마", vec![memo(1, 3), put(3, "더")], "가{M값임더}ⁱ나다라마"),
    ] {
        let bytes = build(place, true, &[para, "딴 문단"]);
        bad.extend(Trial { name: &format!("{para} {cmds:?}"), bytes: &bytes, place, hwpx: true, want: &[want, "딴 문단"] }.run(steps(cmds)));
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
