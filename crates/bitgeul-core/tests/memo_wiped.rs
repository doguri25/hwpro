//! 누름틀의 값이나 링크의 글에 단 메모가 그 글과 함께 지워진 문단. rhwp는 메모를 빼면서 그것을 품던 필드의 품은 수(`inner_slot_count`)를 줄이지
//! 않는다. 그러면 필드의 끝이 뒤의 것을 하나 더 품어, 저장이 막히거나 뒤의 표와 번호가 필드 안으로 든 채 저장된다. 그 수는 열 때 센 것이라, 연 뒤에
//! 넣은 메모와 각주는 들어 있지 않다. 그것을 믿고 줄이면 거꾸로 안의 것이 필드 밖으로 나간다. `cargo test -p bitgeul-core --all-features --test memo_wiped`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::EditCmd;
use bitgeul_core::testkit::marked::{build, save, shown, steps, Place, Trial, Way, NOW};

/// (문단, 글 자리).
type Spot = (usize, usize);

struct Case {
    /// 메모를 달 문단들.
    paras: &'static [&'static str],
    memos: &'static [(usize, usize, usize)],
    /// 메모가 달린 문단들.
    with: &'static [&'static str],
    /// 차례로 지울 곳. 마지막 것이 있던 자리에 "새글"을 친다.
    cuts: &'static [(Spot, Spot)],
    wiped: &'static [&'static str],
}

const ONE: &[(Spot, Spot)] = &[((0, 1), (0, 3))];

const CASES: &[Case] = &[
    Case { paras: &["가{S나다}라¹마"], memos: &[(0, 1, 3)], with: &["가{S{M나다}}라¹마"], cuts: ONE, wiped: &["가{S}라¹마"] },
    Case { paras: &["가{L나다}라{S마}바"], memos: &[(0, 1, 3)], with: &["가{L{M나다}}라{S마}바"], cuts: ONE, wiped: &["가{L}라{S마}바"] },
    Case { paras: &["가{S나다}라{L마}바"], memos: &[(0, 1, 3)], with: &["가{S{M나다}}라{L마}바"], cuts: ONE, wiped: &["가{S}라{L마}바"] },
    Case { paras: &["가{L나다}▦라"], memos: &[(0, 1, 3)], with: &["가{L{M나다}}▦라"], cuts: ONE, wiped: &["가{L}▦라"] },
    Case { paras: &["가{S나다}¹라"], memos: &[(0, 2, 3)], with: &["가{S나{M다}}¹라"], cuts: ONE, wiped: &["가{S}¹라"] },
    Case { paras: &["가{L나다}{L라}마"], memos: &[(0, 1, 3)], with: &["가{L{M나다}}{L라}마"], cuts: ONE, wiped: &["가{L}{L라}마"] },
    Case { paras: &["가{S나다}라"], memos: &[(0, 1, 3)], with: &["가{S{M나다}}라"], cuts: ONE, wiped: &["가{S}라"] },
    Case { paras: &["성명{S홍길동}전화{B안내말}끝"], memos: &[(0, 2, 5)], with: &["성명{S{M홍길동}}전화{B안내말}끝"], cuts: &[((0, 2), (0, 5))], wiped: &["성명{S}전화{B안내말}끝"] },
    // 메모의 글을 먼저 지운다.
    Case { paras: &["가{S나다}라¹마"], memos: &[(0, 2, 3)], with: &["가{S나{M다}}라¹마"], cuts: &[((0, 2), (0, 3)), ((0, 1), (0, 2))], wiped: &["가{S}라¹마"] },
    Case { paras: &["가{L나다}▦라"], memos: &[(0, 1, 2)], with: &["가{L{M나}다}▦라"], cuts: &[((0, 1), (0, 2)), ((0, 1), (0, 2))], wiped: &["가{L}▦라"] },
    // 메모 둘.
    Case { paras: &["가{S나다}라¹마"], memos: &[(0, 1, 2), (0, 2, 3)], with: &["가{S{M나}{M다}}라¹마"], cuts: ONE, wiped: &["가{S}라¹마"] },
    Case { paras: &["가{S나다}라¹마"], memos: &[(0, 1, 2), (0, 2, 3)], with: &["가{S{M나}{M다}}라¹마"], cuts: &[((0, 1), (0, 2)), ((0, 1), (0, 2))], wiped: &["가{S}라¹마"] },
    // 여러 문단.
    Case { paras: &["가{S나다}", "라마{L바}¹사"], memos: &[(0, 1, 3)], with: &["가{S{M나다}}", "라마{L바}¹사"], cuts: &[((0, 1), (1, 1))], wiped: &["가{S}마{L바}¹사"] },
    Case { paras: &["가나", "{S다라}마¹바"], memos: &[(1, 0, 2)], with: &["가나", "{S{M다라}}마¹바"], cuts: &[((0, 1), (1, 2))], wiped: &["가{S}마¹바"] },
];

/// 지우기만, 덮어쓰기(한 요청), 지우고 나서 치기, 조합으로 덮어쓰기. 마지막은 한 요청으로 비우고 조합한다.
fn ways(place: Place, cuts: &'static [(Spot, Spot)]) -> Vec<(&'static str, Way)> {
    let cut = move |&((p, a), (q, b)): &(Spot, Spot)| EditCmd::DeleteRange { from: place.at(p, a), to: place.at(q, b) };
    let all: Vec<EditCmd> = cuts.iter().map(cut).collect();
    let at = place.at(cuts[cuts.len() - 1].0 .0, cuts[cuts.len() - 1].0 .1);
    let put = EditCmd::InsertText { at: at.clone(), text: "새글".into() };
    let (once, then, first) = (all.iter().cloned().chain([put.clone()]).collect::<Vec<_>>(), all.iter().cloned().chain([put.clone()]).collect(), all.clone());
    vec![
        ("지우기", steps(all)),
        ("덮어쓰기", Box::new(move |e| e.apply(&once, NOW).map(drop).map_err(|x| format!("{x:?}")))),
        ("지우고 치기", steps(then)),
        ("조합", Box::new(move |e| {
            steps(first.clone())(e)?;
            for text in ["ㅅ", "새", "새ㄱ", "새글"] {
                e.compose(&at, text).map_err(|x| format!("{x:?}"))?;
            }
            steps(vec![put.clone()])(e)
        })),
    ]
}

fn joined(paras: &[&'static str]) -> Vec<&'static str> {
    paras.iter().copied().chain(["딴 문단"]).collect()
}

/// 문서에서 읽은 표지 줄은 채우지 않은 틀도 `{S`로 적는다.
fn as_shown(paras: &[&str]) -> Vec<String> {
    paras.iter().map(|p| p.replace("{B", "{S")).collect()
}

/// 메모를 달아 저장한 파일.
fn made(place: Place, c: &Case) -> Vec<u8> {
    let mut e = DocEngine::open(&build(place, true, &joined(c.paras))).expect("열기");
    for &(p, a, b) in c.memos {
        let memo = EditCmd::AddMemo { start: place.at(p, a), end: place.at(p, b), text: "확인".into(), author: String::new(), time: None };
        e.apply(&[memo], NOW).expect("메모 달기");
    }
    save(&mut e).expect("메모 저장")
}

/// 메모를 달지 않은 같은 문단에 같은 일을 한 줄. 메모까지 지운 문단은 이것과 같아야 한다.
fn without_memo(place: Place, hwpx: bool, c: &Case, way: Way) -> Vec<String> {
    let mut e = DocEngine::open(&build(place, hwpx, &joined(c.paras))).expect("열기");
    way(&mut e).expect("메모 없는 문단의 고침");
    shown(e.core_for_test(), place, c.wiped.len() + 1)
}

#[test]
fn a_field_lets_go_of_the_memo_wiped_with_its_text() {
    let mut bad = Vec::new();
    for c in CASES {
        for place in [Place::Body, Place::Cell] {
            for hwpx in [true, false] {
                let bytes = if hwpx { made(place, c) } else { build(place, false, &joined(c.with)) };
                let e = DocEngine::open(&bytes).expect("다시 열기");
                assert_eq!(shown(e.core_for_test(), place, c.with.len()), as_shown(c.with), "{place:?} hwpx={hwpx}");
                for (name, way) in ways(place, c.cuts) {
                    // 메모까지 지우면 덮어쓰던 자리를 잊으므로(`seam.rs`) 덮어쓴 글도 지우고 나서 친 글과 같은 쪽에 놓인다.
                    let same = if name == "덮어쓰기" { "지우고 치기" } else { name };
                    let twin = ways(place, c.cuts).into_iter().find(|w| w.0 == same).expect("같은 일").1;
                    let want = without_memo(place, hwpx, c, twin);
                    if name == "지우기" {
                        assert_eq!(want, as_shown(&joined(c.wiped)), "{:?}", c.paras);
                    }
                    let want: Vec<&str> = want.iter().map(String::as_str).collect();
                    bad.extend(Trial { name: &format!("{:?} {name}", c.with), bytes: &bytes, place, hwpx, want: &want }.run(way));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 연 뒤에 넣는 것.
#[derive(Clone, Copy)]
enum Put {
    Memo(usize, usize),
    Note(usize),
}

impl Put {
    fn cmd(self, place: Place) -> EditCmd {
        match self {
            Put::Memo(a, b) => EditCmd::AddMemo { start: place.at(0, a), end: place.at(0, b), text: "확인".into(), author: String::new(), time: None },
            Put::Note(at) => EditCmd::MakeNote { at: place.at(0, at), after: None },
        }
    }
}

/// 연 뒤에 메모나 각주를 넣고 저장하지 않은 채 필드의 글을 모두 지운다. 필드가 품던 것은 그 안에 남는다.
#[test]
fn what_a_field_holds_stays_when_the_memo_was_put_after_opening() {
    let mut bad = Vec::new();
    let two: &[(usize, usize)] = &[(1, 2), (1, 2)];
    for (para, puts, cuts, want) in [
        ("가{S나{L다}}라", &[Put::Memo(1, 2)][..], &[(1, 3)][..], "가{S{L}}라"),
        ("가{S나{L다}}라", &[Put::Memo(1, 3)], &[(1, 3)], "가{S{L}}라"),
        ("가{S나{L다{D라}}}마", &[Put::Memo(1, 2)], &[(1, 4)], "가{S{L{D}}}마"),
        ("가{L나{D다}{R라}}마", &[Put::Memo(1, 2)], &[(1, 4)], "가{L{D}{R}}마"),
        ("가{L나{D다}{R라}}마", &[Put::Memo(1, 2), Put::Memo(3, 4)], &[(1, 4)], "가{L{D}{R}}마"),
        ("가{S나▦다}라", &[Put::Memo(1, 2)], two, "가{S▦}라"),
        ("가{L나¹다}라", &[Put::Memo(1, 2)], two, "가{L¹}라"),
        // 글 끝에 붙은 것은 열 때부터 필드 밖이다.
        ("가{L나▦}라", &[Put::Memo(1, 2)], &[(1, 2)], "가{L}▦라"),
        // 받은 메모가 있는 필드에 넣은 것.
        ("가{S나{M다}{L라}마}바", &[Put::Note(2)], &[(1, 2), (1, 4)], "가{S¹{L}}바"),
        ("가{L나{M다}▦마}바", &[Put::Note(2)], &[(1, 2), (1, 2), (1, 2)], "가{L¹▦}바"),
        // 넣은 것이 필드 밖이면 밖에 남는다.
        ("가{S나{M다}}라¹마", &[Put::Note(4)], &[(1, 3)], "가{S}라¹¹마"),
    ] {
        for place in [Place::Body, Place::Cell] {
            let puts = puts.iter().map(|p| p.cmd(place));
            let cuts = cuts.iter().map(|&(a, b)| EditCmd::DeleteRange { from: place.at(0, a), to: place.at(0, b) });
            let bytes = build(place, true, &[para, "딴 문단"]);
            bad.extend(Trial { name: para, bytes: &bytes, place, hwpx: true, want: &[want, "딴 문단"] }.run(steps(puts.chain(cuts).collect())));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 쪽 번호를 새로 매기는 자리(`№`)가 있어도 같다. rhwp는 그런 문단에서 메모를 빼면 글자의 칸을 새로 세다가 뒤의 각주와 표를 앞으로 옮긴다.
#[test]
fn a_new_number_in_the_paragraph_changes_nothing() {
    let mut bad = Vec::new();
    for (para, cut, want) in [
        ("№가{S{M나}}▦다", (0, 2), "№{S}▦다"),
        ("№가{L{M나}}다{S라}마", (0, 2), "№{L}다{S라}마"),
        ("№가{L{M나}}¹다", (0, 2), "№{L}¹다"),
        ("№가{M나}다라¹마", (1, 2), "№가다라¹마"),
        ("가{M나}다№라▦마", (1, 2), "가다№라▦마"),
        ("가{M나다}라¹마▦바№사", (1, 4), "가¹마▦바№사"),
        ("№가{M나}{M다}라{L마}바¹", (0, 3), "№라{L마}바¹"),
    ] {
        for place in [Place::Body, Place::Cell] {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, &[para, "딴 문단"]);
                let cut = EditCmd::DeleteRange { from: place.at(0, cut.0), to: place.at(0, cut.1) };
                bad.extend(Trial { name: para, bytes: &bytes, place, hwpx, want: &[want, "딴 문단"] }.run(steps(vec![cut])));
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 두 번에 나눠 지워도 글자 모양 구간의 차례가 그대로다. rhwp는 지운 글 사이에 남은 표지를 세지 않고 구간을 당겨, 이은 문단의 구간보다 뒤에
/// 두고 저장이 거절됐다.
#[test]
fn cutting_twice_across_paragraphs_still_saves() {
    let mut bad = Vec::new();
    for (paras, cuts, want) in [
        (&["{M러머버}서", "서어저처커터"][..], &[((0, 4), (1, 1)), ((0, 0), (1, 2))][..], &["문단"][..]),
        (&["{M러머버}서", "서어저처커터"], &[((0, 4), (1, 1)), ((0, 0), (0, 6))], &["처커터", "딴 문단"]),
        (&["가{L러머}서", "서어{D저}처"], &[((0, 4), (1, 1)), ((0, 1), (0, 6))], &["가{L}{D}처", "딴 문단"]),
        (&["가{L러머}서", "어저처"], &[((0, 4), (1, 1)), ((0, 2), (1, 2))], &["가{L러}문단"]),
    ] {
        for place in [Place::Body, Place::Cell] {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, &joined(paras));
                let cuts = cuts.iter().map(|&((p, a), (q, b)): &(Spot, Spot)| EditCmd::DeleteRange { from: place.at(p, a), to: place.at(q, b) });
                // 본문에서 끝 문단까지 지우면 다른 문단이 없다.
                bad.extend(Trial { name: paras[0], bytes: &bytes, place, hwpx, want }.run(steps(cuts.collect())));
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 각주와 머리말의 글을 지우는 rhwp 함수는 메모를 빼지 않는다. 여기서도 메모는 글과 함께 없어지고 뒤의 것은 밖에 남는다.
#[test]
fn a_memo_in_a_note_goes_with_its_text() {
    let mut bad = Vec::new();
    for (para, (a, b), want) in [
        ("가{S{M나다}}라{L마}바", (1, 3), "가{S}라{L마}바"),
        ("가{L{M나다}}{L라}마", (1, 3), "가{L}{L라}마"),
        ("성명{S{M홍길동}}전화{B안내말}끝", (2, 5), "성명{S}전화{S안내말}끝"),
        ("가{M나다}라", (0, 3), "라"),
    ] {
        for place in [Place::Note, Place::Header] {
            for hwpx in [true, false] {
                let cut = EditCmd::DeleteRange { from: place.at(0, a), to: place.at(0, b) };
                let bytes = build(place, hwpx, &[para, "딴 문단"]);
                bad.extend(Trial { name: para, bytes: &bytes, place, hwpx, want: &[want, "딴 문단"] }.run(steps(vec![cut])));
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
