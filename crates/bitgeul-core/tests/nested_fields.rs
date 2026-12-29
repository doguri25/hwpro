//! 겹친 필드가 든 문단을 잇고 나누고 되돌리기. rhwp 0.9.2는 문단을 합치거나 메모를 끼우면 필드의 목록을 시작한 차례로 늘어놓고, 저장할 때 끝 표지를 그
//! 차례로 적는다. 함께 끝나는 필드가 바깥 것부터 닫혀(`}×`) 저장되고, 되돌린 뒤 저장한 파일이 받은 것과 달라진다.
//! `cargo test -p bitgeul-core --all-features --test nested_fields`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::EditCmd;
use bitgeul_core::testkit::marked::{build, plain, save, steps, typings, Place, Trial, NOW};

const PLACES: [Place; 2] = [Place::Body, Place::Cell];

/// 고치고, 되돌리고, 다시 한다. 되돌린 저장본은 받은 바이트이고(`Trial`) 다시 한 저장본은 처음 고친 것과 같다.
fn check(cases: &[(&[&str], EditCmdOf, &[&str])]) {
    let mut bad = Vec::new();
    for (paras, cmd, want) in cases {
        for place in PLACES {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, paras);
                let want = plain(want);
                let want: Vec<&str> = want.iter().map(String::as_str).collect();
                let name = format!("{paras:?}");
                bad.extend(Trial { name: &name, bytes: &bytes, place, hwpx, want: &want }.run(steps(vec![cmd(place)])));
                let mut e = DocEngine::open(&bytes).expect("열기");
                e.apply(&[cmd(place)], NOW).expect("고치기");
                let first = save(&mut e).expect("저장");
                e.undo(NOW).expect("되돌리기");
                e.redo(NOW).expect("다시 하기");
                if save(&mut e).expect("다시 한 저장") != first {
                    bad.push(format!("{name} {place:?} hwpx={hwpx} 다시 한 저장본이 처음과 다름"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

type EditCmdOf = fn(Place) -> EditCmd;

#[test]
fn joining_keeps_the_order_of_the_ends() {
    let join: EditCmdOf = |place| EditCmd::JoinWithPrevious { at: place.at(1, 0) };
    check(&[
        (&["{D{M나}}라", "마바", "딴 문단"], join, &["{D{M나}}라마바", "딴 문단"]),
        (&["가{L나{M다}}", "마바", "딴 문단"], join, &["가{L나{M다}}마바", "딴 문단"]),
        (&["가나", "{L{M다라}}마", "딴 문단"], join, &["가나{L{M다라}}마", "딴 문단"]),
        (&["가{S{L{M나}}}", "{R{K다}}마", "딴 문단"], join, &["가{S{L{M나}}}{R{K다}}마", "딴 문단"]),
        // 여러 문단에 걸친 링크가 한 문단 안으로 들어온다.
        (&["가{L나{M다}", "라{S마}}바", "딴 문단"], join, &["가{L나{M다}라{S마}}바", "딴 문단"]),
    ]);
}

#[test]
fn splitting_and_undoing_keeps_the_order_of_the_ends() {
    check(&[
        (&["{S{D하차}}", "딴 문단"], |p| EditCmd::SplitParagraph { at: p.at(0, 0) }, &["", "{S{D하차}}", "딴 문단"]),
        (&["{M{L라자}}나차", "딴 문단"], |p| EditCmd::SplitParagraph { at: p.at(0, 3) }, &["{M{L라자}}나", "차", "딴 문단"]),
        (&["라사{R{K파}}", "딴 문단"], |p| EditCmd::SplitParagraph { at: p.at(0, 2) }, &["라사", "{R{K파}}", "딴 문단"]),
        // 앞 문단에 남는 것을 품고 있던 필드.
        (&["{R№나}바", "딴 문단"], |p| EditCmd::SplitParagraph { at: p.at(0, 0) }, &["№", "{R나}바", "딴 문단"]),
        // 채우지 않은 틀을 감싼 책갈피는 앞 문단에 통째로 남는다. 뒤 문단에 짝 없는 끝이 생겨 저장이 거절됐다.
        (&["{K{B안내말}}", "딴 문단"], |p| EditCmd::SplitParagraph { at: p.at(0, 0) }, &["{K{B안내말}}", "", "딴 문단"]),
        (&["가{K{L{B안내말}}}", "딴 문단"], |p| EditCmd::SplitParagraph { at: p.at(0, 1) }, &["가{K{L{B안내말}}}", "", "딴 문단"]),
    ]);
}

/// 메모를 단 글이 링크나 채울 곳과 함께 끝나면 메모가 먼저 닫힌다.
#[test]
fn a_memo_made_inside_a_field_closes_first() {
    let mut bad = Vec::new();
    for (para, (a, b), want) in [("가{L나다}라", (1, 3), "가{L{M나다}}라"), ("가{L나다}라", (2, 3), "가{L나{M다}}라"), ("가{S{R나}다}라", (1, 3), "가{S{M{R나}다}}라")] {
        for place in PLACES {
            let bytes = build(place, true, &[para, "딴 문단"]);
            let memo = EditCmd::AddMemo { start: place.at(0, a), end: place.at(0, b), text: "확인".into(), author: String::new(), time: None };
            bad.extend(Trial { name: para, bytes: &bytes, place, hwpx: true, want: &[want, "딴 문단"] }.run(steps(vec![memo])));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 여러 문단에 걸친 링크가 문단의 끝에서 끝나면, 거기에 친 글은 링크 밖이고 칸도 그 끝 뒤다.
#[test]
fn typing_right_after_a_spanning_link() {
    let mut bad = Vec::new();
    for (paras, at, want) in [(&["가{L나", "다}", "딴 문단"][..], 1, "다}새글"), (&["가{L나", "}", "딴 문단"], 0, "}새글")] {
        for place in PLACES {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, paras);
                for (name, way) in typings(place, 1, at) {
                    bad.extend(Trial { name: &format!("{paras:?} {name}"), bytes: &bytes, place, hwpx, want: &["가{L나", want, "딴 문단"] }.run(way));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
