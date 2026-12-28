//! 필드가 끝나는 자리에 이어 치기. rhwp 0.9.2의 글 넣기는 메모·상호 참조·문서 요약의 범위를 친 글까지 늘리면서, 글자의 칸은 끝 표지 뒤로 잡는다.
//! 둘이 어긋난 문단은 화면에서는 멀쩡한데, 저장하면 뒤의 각주 번호나 표가 친 글 앞으로 오고 뒤에 링크나 메모가 있으면 저장이 거절된다.
//! `cargo test -p bitgeul-core --all-features --test typing_at_ends`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::EditCmd;
use bitgeul_core::testkit::marked::{build, save, shown, steps, typings, Place, Trial, Way, NOW};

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

/// 글 없이 번호나 표만 품은 필드(링크가 걸린 그림 따위)의 앞에 친 글은 그 필드의 밖에 선다. 그 필드가 친 글을 차지하면 저장할 때 품은 것을 잃는다.
#[test]
fn typing_before_a_field_that_holds_only_an_object() {
    check(&PLACES, &[
        ("가{L▦}{M나다}라", 1, "가새글{L▦}{M나다}라"),
        ("가{L¹}{M나다}라¹마", 1, "가새글{L¹}{M나다}라¹마"),
        ("{L▦}{M나다}라", 0, "새글{L▦}{M나다}라"),
        ("가{K▦}{R나다}라", 1, "가새글{K▦}{R나다}라"),
        ("가{D¹}{R나다}라", 1, "가새글{D¹}{R나다}라"),
        ("가{L{K▦}}{M나다}라", 1, "가새글{L{K▦}}{M나다}라"),
        ("가{L¹{M나다}}라", 1, "가새글{L¹{M나다}}라"),
        ("가¹{L▦}{M나다}라", 1, "가새글¹{L▦}{M나다}라"),
        ("가{L▦}나라", 1, "가새글{L▦}나라"),
        ("가{L¹}{L나}라", 1, "가새글{L¹}{L나}라"),
        ("가{L▦}", 1, "가새글{L▦}"),
        ("가{M▦}나라", 1, "가새글{M▦}나라"),
        ("가{L▦}나{S다}라", 1, "가새글{L▦}나{S다}라"),
    ]);
    check(&[Place::Header], &[("가{L▦}{R나다}라", 1, "가새글{L▦}{R나다}라"), ("가{L▦}나라", 1, "가새글{L▦}나라")]);
}

/// 링크가 걸린 글에 단 메모의 바로 앞. 링크가 친 글을 밖에 두므로 안의 메모도 그렇다. 메모가 링크를 감쌌으면 메모의 글이 된다.
#[test]
fn typing_before_a_memo_inside_a_link() {
    check(&PLACES, &[
        ("가{L{M나다}}라", 1, "가새글{L{M나다}}라"),
        ("가{L{M나다}라}마¹", 1, "가새글{L{M나다}라}마¹"),
        ("{L{M나다}}라", 0, "새글{L{M나다}}라"),
        ("가{D{R나다}}라¹", 1, "가새글{D{R나다}}라¹"),
        ("가{P{M나다}}라", 1, "가새글{P{M나다}}라"),
        ("가{K{U나다}}라", 1, "가새글{K{U나다}}라"),
        ("가{L{K{M나다}}}라¹", 1, "가새글{L{K{M나다}}}라¹"),
        ("가{L나다}{L{M라마}}바", 3, "가{L나다}새글{L{M라마}}바"),
        ("가{M{L나다}}라¹", 1, "가{M새글{L나다}}라¹"),
    ]);
    check(&[Place::Note, Place::Header], &[("가{L{R나다}}라", 1, "가새글{L{R나다}}라")]);
}

/// 링크의 끝, 번호나 표, 다음 필드가 맞붙은 자리에서는 링크 바로 뒤다.
#[test]
fn typing_between_a_link_and_the_number_before_the_next_field() {
    check(&PLACES, &[
        ("가{L나다}¹{M라마}바", 3, "가{L나다}새글¹{M라마}바"),
        ("가{L나다}▦{M라마}바¹", 3, "가{L나다}새글▦{M라마}바¹"),
        ("가{D나다}¹{R라마}바", 3, "가{D나다}새글¹{R라마}바"),
        ("가{P나다}▦{R라마}바", 3, "가{P나다}새글▦{R라마}바"),
        ("가{L나다}¹{L라마}바", 3, "가{L나다}새글¹{L라마}바"),
        ("가{K나다}▦{L라마}바", 3, "가{K나다}새글▦{L라마}바"),
        ("가{L나다}¹{D라마}바¹", 3, "가{L나다}새글¹{D라마}바¹"),
        ("{L가}¹{L나}", 1, "{L가}새글¹{L나}"),
        ("가{L나다}{L▦}{M라}마", 3, "가{L나다}새글{L▦}{M라}마"),
        ("가{K{L나다}}¹{M라}마", 3, "가{K{L나다}}새글¹{M라}마"),
    ]);
    check(&[Place::Header], &[("가{L나다}▦{L라마}바", 3, "가{L나다}새글▦{L라마}바")]);
}

/// 빛글에서 메모를 단 뒤에도 같다: 링크가 걸린 글, 링크가 걸린 표 뒤의 글, 링크와 번호 뒤의 글.
#[test]
fn typing_before_a_memo_made_here() {
    let mut bad = Vec::new();
    for (para, (a, b), at, want) in [
        ("가{L나다}라", (1, 3), 1, "가새글{L{M나다}}라"),
        ("가{L▦}나다라", (1, 3), 1, "가새글{L▦}{M나다}라"),
        ("{L▦}나다라", (0, 2), 0, "새글{L▦}{M나다}라"),
        ("가{L¹}나다라¹마", (1, 3), 1, "가새글{L¹}{M나다}라¹마"),
        ("가{L나다}¹라마바", (3, 5), 3, "가{L나다}새글¹{M라마}바"),
        ("가{L나다}▦라마바", (3, 5), 3, "가{L나다}새글▦{M라마}바"),
    ] {
        for place in PLACES {
            let bytes = build(place, true, &[para, "딴 문단"]);
            let memo = EditCmd::AddMemo { start: place.at(0, a), end: place.at(0, b), text: "확인".into(), author: String::new(), time: None };
            for (name, way) in typings(place, 0, at) {
                let memo = steps(vec![memo.clone()]);
                let trial = Trial { name: &format!("{para} {name}"), bytes: &bytes, place, hwpx: true, want: &[want, "딴 문단"] };
                bad.extend(trial.run(move |e| memo(e).and_then(|_| way(e))));
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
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

/// `a..b`를 지우고 그 자리에 "새글"을 치는 길들: 고른 채로(한 요청), 글자마다 지우고, 지운 뒤에 [`typings`]의 네 가지로.
fn retypings(place: Place, a: usize, b: usize) -> Vec<(&'static str, Way)> {
    let cut = move |a, b| EditCmd::DeleteRange { from: place.at(0, a), to: place.at(0, b) };
    let put = move || EditCmd::InsertText { at: place.at(0, a), text: "새글".into() };
    let after = |way: Way| -> Way { Box::new(move |e| steps(vec![cut(a, b)])(e).and_then(|_| way(e))) };
    let mut ways: Vec<(&'static str, Way)> = vec![
        ("고른 채로", Box::new(move |e| e.apply(&[cut(a, b), put()], NOW).map(drop).map_err(|x| format!("{x:?}")))),
        ("글자마다 지우고", steps((a..b).rev().map(|k| cut(k, k + 1)).chain([put()]).collect())),
    ];
    // 고른 글 위에 조합하면 화면은 지우기와 빈 넣기를 한 요청으로 먼저 보낸다.
    let open = move |e: &mut DocEngine| {
        let empty = EditCmd::InsertText { at: place.at(0, a), text: String::new() };
        e.apply(&[cut(a, b), empty], NOW).map(drop).map_err(|x| format!("{x:?}"))
    };
    let opened = |way: Way| -> Way { Box::new(move |e| open(e).and_then(|_| way(e))) };
    ways.extend(typings(place, 0, a).into_iter().zip(["알리고 한 번에", "알리고 글자마다", "알리고 조합", "알리고 조합하다 그만두고"]).map(|((_, way), name)| (name, opened(way))));
    ways.extend(typings(place, 0, a).into_iter().map(|(name, way)| (name, after(way))));
    ways
}

/// 첫 문단의 `a..b`를 지우고 "새글"을 치면 `want`가 된다.
fn check_again(places: &[Place], cases: &[(&[&str], usize, usize, &[&str])]) {
    let mut bad = Vec::new();
    for &(paras, a, b, want) in cases {
        for &place in places {
            for hwpx in [true, false] {
                if !hwpx && paras.concat().contains('①') {
                    continue;
                }
                let bytes = build(place, hwpx, &[paras, &["딴 문단"]].concat());
                for (name, way) in retypings(place, a, b) {
                    bad.extend(Trial { name: &format!("{paras:?} {a}..{b} {name}"), bytes: &bytes, place, hwpx, want: &[want, &["딴 문단"]].concat() }.run(way));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 필드의 글을 모두 지우고 다시 치면 그 필드의 글이 된다. 링크는 비면 친 글을 품지 않고, 메모는 글과 함께 없어진다.
#[test]
fn typing_again_into_an_emptied_field() {
    check_again(&PLACES, &[
        (&["가{D값임}"], 1, 3, &["가{D새글}"]),
        (&["가{R값임}"], 1, 3, &["가{R새글}"]),
        (&["가{C값임}"], 1, 3, &["가{C새글}"]),
        (&["가{P값임}"], 1, 3, &["가{P새글}"]),
        (&["가{K값임}"], 1, 3, &["가{K새글}"]),
        (&["가{U값임}"], 1, 3, &["가{U새글}"]),
        (&["{D값임}"], 0, 2, &["{D새글}"]),
        (&["{K값임}"], 0, 2, &["{K새글}"]),
        (&["제1조{R 제3쪽}을 본다"], 3, 7, &["제1조{R새글}을 본다"]),
        (&["가{D값임}나다"], 1, 3, &["가{D새글}나다"]),
        (&["가{P값임}나다¹"], 1, 3, &["가{P새글}나다¹"]),
        (&["가{L값임}"], 1, 3, &["가{L}새글"]),
        (&["가{L값임}나¹"], 1, 3, &["가{L}새글나¹"]),
        (&["가{M값임}나¹"], 1, 3, &["가새글나¹"]),
    ]);
    check_again(&[Place::Note, Place::Header], &[(&["가{D값임}"], 1, 3, &["가{D새글}"]), (&["{U값임}나"], 0, 2, &["{U새글}나"]), (&["가{R값임}나다"], 1, 3, &["가{R새글}나다"])]);
}

/// 비운 필드의 앞뒤에 다른 것이 있어도 같다.
#[test]
fn typing_again_leaves_the_neighbours_alone() {
    check_again(&PLACES, &[
        (&["{C값임}나"], 0, 2, &["{C새글}나"]),
        (&["가{R값임}나다¹라"], 1, 3, &["가{R새글}나다¹라"]),
        (&["가{R값임}¹나{L다}라"], 1, 3, &["가{R새글}¹나{L다}라"]),
        (&["가{R값임}▦"], 1, 3, &["가{R새글}▦"]),
        (&["가{R값임}{D나다}라¹"], 1, 3, &["가{R새글}{D나다}라¹"]),
        (&["가{R나다}{D값임}라¹"], 3, 5, &["가{R나다}{D새글}라¹"]),
        (&["가{R값임}나{S다}라¹"], 1, 3, &["가{R새글}나{S다}라¹"]),
        (&["가{R값임}①나②"], 1, 3, &["가{R새글}①나②"]),
        (&["가{R{L값임}}"], 1, 3, &["가{R{L}새글}"]),
        (&["가{L{R값임}}나"], 1, 3, &["가{L{R새글}}나"]),
        (&["가{R{D값임}}나¹"], 1, 3, &["가{R{D새글}}나¹"]),
    ]);
}

/// 번호 뒤의 비운 필드에는 번호 뒤의 커서만 닿는다. 본문에서는 rhwp가 번호에 맞붙은 필드의 글을 통째로 지우지 않으므로(까닭을 말하고 거절한다) 칸만 본다.
#[test]
fn an_emptied_field_after_a_number_is_filled_from_its_own_side() {
    check_again(&[Place::Cell], &[
        (&["가¹{R값임}나"], 1, 3, &["가새글¹{R}나"]),
        (&["가¹{D값임}나"], 1, 3, &["가새글¹{D}나"]),
        (&["가¹{L값임}나"], 1, 3, &["가새글¹{L}나"]),
        // 누름틀이 있는 문단에서는 rhwp가 자리를 고른다.
        (&["가¹{R값임}나{S다}라"], 1, 3, &["가¹{R새글}나{S다}라"]),
        (&["가{D값임}¹나"], 1, 3, &["가{D새글}¹나"]),
    ]);
    let mut bad = Vec::new();
    for hwpx in [true, false] {
        for (para, want) in [("가¹{R값임}나", "가¹{R새글}나"), ("가¹{D값임}나", "가¹{D새글}나")] {
            let place = Place::Cell;
            let bytes = build(place, hwpx, &[para, "딴 문단"]);
            let put = |at, text: &str| EditCmd::InsertTextAfter { at: place.at(0, at), control: 0, text: text.into() };
            let cmds = vec![EditCmd::DeleteRange { from: place.at(0, 1), to: place.at(0, 3) }, put(1, "새"), EditCmd::InsertText { at: place.at(0, 2), text: "글".into() }];
            bad.extend(Trial { name: para, bytes: &bytes, place, hwpx, want: &[want, "딴 문단"] }.run(steps(cmds)));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 글 없이 번호나 표만 품은 필드라도 그것이 친 글 앞에 남으면 필드의 글이 된다. 저장본의 끝 표지도 글 뒤에 온다.
#[test]
fn typing_after_the_object_a_field_holds() {
    let mut bad = Vec::new();
    for (para, cut, want) in [
        ("가{L¹나}라", true, "가{L¹새글}라"),
        ("가{R¹나}라", true, "가{R¹새글}라"),
        ("가{L¹}라", false, "가{L¹새글}라"),
        ("가{R¹}라", false, "가{R¹새글}라"),
        ("가{L¹{B안내말}}라", false, "가{L¹{S새글}}라"),
    ] {
        for place in PLACES {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, &[para, "딴 문단"]);
                let first: Vec<EditCmd> = cut.then(|| EditCmd::DeleteRange { from: place.at(0, 1), to: place.at(0, 2) }).into_iter().collect();
                // 본문의 첫 문단은 구역과 단 정의로 시작한다.
                let note = if place == Place::Body { 3 } else { 1 };
                let put = EditCmd::InsertTextAfter { at: place.at(0, 1), control: note, text: "새글".into() };
                let (typed, composed) = ([first.clone(), vec![put.clone()]].concat(), put);
                let ways: [(&str, Way); 2] = [
                    ("한 번에", steps(typed)),
                    ("조합", Box::new(move |e| {
                        steps(first.clone())(e)?;
                        for text in ["ㅅ", "새", "새글"] {
                            e.compose_at(&place.at(0, 1), Some(note), text).map_err(|x| format!("{x:?}"))?;
                        }
                        steps(vec![composed.clone()])(e)
                    })),
                ];
                for (name, way) in ways {
                    bad.extend(Trial { name: &format!("{para} {name}"), bytes: &bytes, place, hwpx, want: &[want, "딴 문단"] }.run(way));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
    check(&PLACES, &[("가{L▦{B안내말}}¹라", 1, "가{L▦{S새글}}¹라")]);
}

/// 여러 문단에 걸친 필드의 글을 문단 경계까지 모두 지우고 다시 치면 한 문단의 필드가 된다.
#[test]
fn typing_again_into_an_emptied_spanning_field() {
    let mut bad = Vec::new();
    for (paras, end, want) in [
        (["앞{C가나", "}"], 0, "앞{C새글}"),
        (["앞{C가나", "}라¹"], 0, "앞{C새글}라¹"),
        (["앞{C가나", "다라}"], 2, "앞{C새글}"),
        (["{R가나", "다}라{L마}"], 1, "{R새글}라{L마}"),
    ] {
        for place in PLACES {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, &[paras[0], paras[1], "딴 문단"]);
                let from = paras[0].chars().take_while(|c| *c != '{').count();
                let cut = EditCmd::DeleteRange { from: place.at(0, from), to: place.at(1, end) };
                for (name, way) in typings(place, 0, from) {
                    let cut = steps(vec![cut.clone()]);
                    let trial = Trial { name: &format!("{paras:?} {name}"), bytes: &bytes, place, hwpx, want: &[want, "딴 문단"] };
                    bad.extend(trial.run(move |e| cut(e).and_then(|_| way(e))));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 되돌린 뒤 다시 해도 새 글은 비운 필드의 안에 있다. 다른 곳을 누르고 온 뒤에 친 글은 여느 끝처럼 날짜의 밖이다.
#[test]
fn redoing_fills_the_same_field() {
    for place in PLACES {
        for hwpx in [true, false] {
            for apart in [0, 100_000] {
                let o = build(place, hwpx, &["가{D값임}나¹", "딴 문단"]);
                let mut e = DocEngine::open(&o).expect("열기");
                let put = |at, text: &str| EditCmd::InsertText { at: place.at(0, at), text: text.into() };
                let cmds = [EditCmd::DeleteRange { from: place.at(0, 1), to: place.at(0, 3) }, put(1, "새"), put(2, "글")];
                for (k, c) in cmds.iter().enumerate() {
                    e.apply(std::slice::from_ref(c), NOW + k as u64 * apart).expect("고치기");
                }
                let look = |e: &DocEngine| shown(e.core_for_test(), place, 1);
                assert_eq!(look(&e), ["가{D새글}나¹"]);
                while e.undo(NOW * 2).expect("되돌리기").is_some() {}
                assert_eq!(look(&e), ["가{D값임}나¹"]);
                while e.redo(NOW * 2).expect("다시 하기").is_some() {}
                assert_eq!(look(&e), ["가{D새글}나¹"], "{place:?} hwpx={hwpx} {apart}");
                save(&mut e).expect("저장");
                e.hit(0, 100., 100.).expect("누르기");
                e.apply(&[put(3, "밖")], NOW * 3).expect("고치기");
                assert_eq!(look(&e), ["가{D새글}밖나¹"]);
                save(&mut e).expect("저장");
            }
        }
    }
}

/// 비운 필드 뒤의 미주도 각주와 같다. 필드 앞의 미주는, 본문에서는 번호 앞뒤의 커서를 가리므로 번호 앞에 친 글이 되고, 칸의 미주는 가리지 않으므로 필드에 든다.
#[test]
fn refilling_beside_an_endnote() {
    let mut bad = Vec::new();
    for (para, wants) in [
        ("가{R나다}ⁱ라", ["가{R새글}ⁱ라"; 2]),
        ("가{D나다}ⁱ", ["가{D새글}ⁱ"; 2]),
        ("가ⁱ{C나다}라", ["가새글ⁱ{C}라", "가ⁱ{C새글}라"]),
    ] {
        for (place, want) in PLACES.into_iter().zip(wants) {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, &[para, "딴 문단"]);
                for (name, way) in retypings(place, 1, 3) {
                    bad.extend(Trial { name: &format!("{para} {name}"), bytes: &bytes, place, hwpx, want: &[want, "딴 문단"] }.run(way));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 채우지 않은 누름틀이나 번호, 표만 감싼 메모에는 처음부터 걸린 글이 없다. 거기에 조합하고, 비우고, 친 것을 되돌려도 메모가 남는다.
#[test]
fn a_memo_around_an_empty_slot_outlives_what_is_typed() {
    check(&PLACES, &[
        ("가나{M{B안내말}}라", 2, "가나{M{S새글}}라"),
        ("{M{B안내말}}", 0, "{M{S새글}}"),
        ("가{M¹}나{S다}라", 1, "가새글{M¹}나{S다}라"),
        ("가{M▦}나라", 1, "가새글{M▦}나라"),
    ]);
    for (para, at) in [("가나{M{B안내말}}라", 2), ("{M{B안내말}}", 0), ("가{M¹}나{S다}라", 1)] {
        // 각주 안에는 각주가 없다.
        for place in [Place::Body, Place::Cell, Place::Note, Place::Header].into_iter().filter(|p| PLACES.contains(p) || !para.contains('¹')) {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, &[para, "딴 문단"]);
                let mut e = DocEngine::open(&bytes).expect("열기");
                let was = shown(e.core_for_test(), place, 1);
                let same = |e: &mut DocEngine| {
                    assert_eq!(shown(e.core_for_test(), place, 1), was, "{para} {place:?} hwpx={hwpx}");
                    assert!(save(e).is_ok_and(|x| x == bytes), "{para} {place:?} hwpx={hwpx}");
                };
                for text in ["ㅎ", "호", "홍", ""] {
                    e.compose(&place.at(0, at), text).unwrap_or_else(|x| panic!("{para} {place:?} hwpx={hwpx}: {x:?}"));
                }
                same(&mut e);
                steps(vec![EditCmd::InsertText { at: place.at(0, at), text: "새글".into() }])(&mut e).expect("치기");
                while e.undo(NOW).expect("되돌리기").is_some() {}
                same(&mut e);
            }
        }
    }
}
