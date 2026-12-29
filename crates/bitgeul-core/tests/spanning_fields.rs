//! 여러 문단에 걸친 필드가 끝나는 문단에 누름틀이나 계산식도 있을 때. rhwp 0.9.2는 그런 문단에 글을 넣으며 걸친 필드의 끝을 두 번 민다.
//! 끝이 뒤의 글을 품은 채 조용히 저장되거나 문단 끝을 넘어 저장이 막힌다.
//! `cargo test -p bitgeul-core --all-features --test spanning_fields`
//!
//! 화면의 모형과 저장본이 똑같이 틀리면 저장 검증은 알아채지 못한다. 그래서 바랄 모습을 글로 적어 견준다(`testkit::marked`).
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::open_core;
use bitgeul_core::protocol::{CharProps, EditCmd};
use bitgeul_core::testkit::marked::{build, plain, save, shown, steps, typings, Place, Trial, NOW};
use bitgeul_core::testkit::paragraph_of;
use rhwp::DocumentCore;

const PLACES: [Place; 4] = [Place::Body, Place::Cell, Place::Note, Place::Header];

/// 글자마다의 모양.
fn looks(core: &DocumentCore, place: Place, para: usize) -> Vec<Option<u32>> {
    let p = paragraph_of(core, &place.at(para, 0));
    (0..p.text.chars().count()).map(|i| p.char_shape_id_at(i)).collect()
}

fn insert(place: Place, para: usize, at: usize, text: &str) -> EditCmd {
    EditCmd::InsertText { at: place.at(para, at), text: text.into() }
}

#[test]
fn the_end_of_a_spanning_field_moves_once() {
    let mut bad = Vec::new();
    let cases: &[(&[&str], usize, usize, &str)] = &[
        (&["앞{L가나", "마라}뒤에 남은 글{S바}", "사아"], 1, 0, "새글마라}뒤에 남은 글{S바}"),
        (&["앞{L가나", "마라}뒤에 남은 글{S바}", "사아"], 1, 1, "마새글라}뒤에 남은 글{S바}"),
        (&["앞{L가나", "마라}뒤에 남은 글{S바}", "사아"], 1, 5, "마라}뒤에 새글남은 글{S바}"),
        (&["{S가나", "마{S바}라}", "사아"], 1, 0, "새글마{S바}라}"),
        (&["{S가나", "마{S바}라}", "사아"], 1, 2, "마{S바새글}라}"),
        (&["{S가나", "{S사}마라}바", "사아"], 1, 1, "{S사새글}마라}바"),
        (&["앞{L가나", "마라}뒤에 남은 글{F12}바", "사아"], 1, 1, "마새글라}뒤에 남은 글{F12}바"),
        (&["{K가{L나", "마라}바}뒤{S값}끝", "사아"], 1, 1, "마새글라}바}뒤{S값}끝"),
    ];
    for (paras, para, at, want) in cases {
        for place in PLACES {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, paras);
                let e = DocEngine::open(&bytes).expect("열기");
                let read = shown(e.core_for_test(), place, paras.len());
                assert_eq!(read, plain(paras), "{place:?} hwpx={hwpx}");
                let mut all = read.clone();
                // 각주와 머리말은 누름틀 끝에서 친 글을 틀 밖에 둔다(누름틀 채우기를 하지 않는 곳).
                let filled = matches!(place, Place::Body | Place::Cell);
                all[*para] = if filled { want.to_string() } else { want.replace("새글}", "}새글") };
                let all: Vec<&str> = all.iter().map(String::as_str).collect();
                for (name, way) in typings(place, *para, *at) {
                    bad.extend(Trial { name: &format!("{} {name}", paras[*para]), bytes: &bytes, place, hwpx, want: &all }.run(way));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 걸친 필드의 끝 바로 뒤에서 굵은 글이 시작한다. 글자마다의 모양도 밀리지 않는다.
#[test]
fn letters_keep_their_looks_past_the_end() {
    let mut bad = Vec::new();
    let paras = ["앞{L가나", "마라}뒤에 남은 글{S바}", "사아"];
    for place in PLACES {
        for hwpx in [true, false] {
            for (a, b) in [(2, 4), (3, 5), (1, 2)] {
                let bytes = build(place, hwpx, &paras);
                let mut e = DocEngine::open(&bytes).expect("열기");
                let bold = CharProps { bold: Some(true), ..Default::default() };
                e.apply(&[EditCmd::FormatChars { start: place.at(1, a), end: place.at(1, b), props: bold }], NOW).expect("굵게");
                let bytes = save(&mut e).expect("굵은 글");
                let was = looks(&open_core(&bytes).expect("열기"), place, 1);
                let want = &["앞{L가나", "새글마라}뒤에 남은 글{S바}", "사아"];
                bad.extend(Trial { name: &format!("굵게 {a}..{b}"), bytes: &bytes, place, hwpx, want }.run(steps(vec![insert(place, 1, 0, "새글")])));
                let mut e = DocEngine::open(&bytes).expect("열기");
                e.apply(&[insert(place, 1, 0, "새글")], NOW).expect("넣기");
                let now = looks(e.core_for_test(), place, 1);
                let saved = save(&mut e).map(|x| looks(&open_core(&x).expect("열기"), place, 1));
                if now[2..] != was[..] || !saved.as_ref().is_ok_and(|x| x[2..] == was[..]) {
                    bad.push(format!("{place:?} hwpx={hwpx} 굵게 {a}..{b}: {was:?} -> {now:?} {saved:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 끝에서 떨어진 글을 바꾸거나 지우고 되돌려도 끝은 제자리다. 칸의 바꾸기와 되돌리기의 넣기는 친 글이 지나는 길을 지나지 않는다.
#[test]
fn replacing_and_restoring_text_moves_the_end_once() {
    let mut bad = Vec::new();
    let paras = ["앞{L가나", "마라바}뒤에 남은 글{S사}", "사아"];
    for place in PLACES {
        for hwpx in [true, false] {
            let bytes = build(place, hwpx, &paras);
            let (a, b) = (place.at(1, 0), place.at(1, 1));
            let swap = EditCmd::ReplaceRange { start: a.clone(), end: b.clone(), text: "바꾼말".into(), expect: "마".into() };
            let want = &[paras[0], "바꾼말라바}뒤에 남은 글{S사}", paras[2]];
            bad.extend(Trial { name: "바꾸기", bytes: &bytes, place, hwpx, want }.run(steps(vec![swap])));
            let cut = EditCmd::DeleteRange { from: a, to: b };
            let want = &[paras[0], "새글마라바}뒤에 남은 글{S사}", paras[2]];
            bad.extend(Trial { name: "지우고 되돌린 뒤 치기", bytes: &bytes, place, hwpx, want }.run(|e| {
                steps(vec![cut])(e)?;
                e.undo(NOW).map_err(|x| format!("{x:?}"))?;
                steps(vec![insert(place, 1, 0, "새글")])(e)
            }));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 누름틀이 든 다음 문단을 걸친 필드가 끝나는 문단에 이은 뒤 친다.
#[test]
fn typing_after_joining_a_slot_moves_the_end_once() {
    let mut bad = Vec::new();
    for place in PLACES {
        for hwpx in [true, false] {
            let bytes = build(place, hwpx, &["{L가나", "마}가", "{S바}", "사아"]);
            let cmds = vec![EditCmd::JoinWithPrevious { at: place.at(2, 0) }, insert(place, 1, 0, "새글")];
            let want = &["{L가나", "새글마}가{S바}", "사아"];
            bad.extend(Trial { name: "이은 뒤 치기", bytes: &bytes, place, hwpx, want }.run(steps(cmds)));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 걸친 필드의 끝이 다른 필드의 시작과 맞붙은 자리. rhwp는 hwpx로 내보내며 시작을 먼저 적어 두 필드의 짝을 바꾼다(`preserve/uncross.rs`).
#[test]
fn an_end_right_before_another_field_stays_an_end() {
    let mut bad = Vec::new();
    let cut = |place: Place, para: usize, a: usize, b: usize| EditCmd::DeleteRange { from: place.at(para, a), to: place.at(para, b) };
    for (paras, (a, b), want) in [
        (["앞{L가나", "마}뒤{L바사}끝", "사아"], (1, 2), "마}{L바사}끝"),
        (["앞{L가나", "마}뒤{S바}끝", "사아"], (1, 2), "마}{S바}끝"),
        (["앞{L가나", "마}뒤{M바사}끝", "사아"], (1, 2), "마}{M바사}끝"),
        (["앞{L가나", "마}뒤{L바{M사}}끝", "사아"], (1, 2), "마}{L바{M사}}끝"),
        (["{K앞{L가나", "마}}뒤{L바사}끝", "사아"], (1, 2), "마}}{L바사}끝"),
        (["앞{L가나", "마}{L바사}끝", "사아"], (0, 1), "}{L바사}끝"),
        (["앞{L가나", "마}{L바사}끝", "사아"], (3, 4), "마}{L바사}"),
    ] {
        for place in PLACES {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, &paras);
                let read = shown(&open_core(&bytes).expect("열기"), place, 3);
                if read != plain(&paras) {
                    bad.push(format!("{place:?} hwpx={hwpx} 연 모습 {read:?}"));
                    continue;
                }
                let want = [paras[0], want, paras[2]];
                bad.extend(Trial { name: paras[1], bytes: &bytes, place, hwpx, want: &want }.run(steps(vec![cut(place, 1, a, b)])));
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// rhwp가 스스로 끝을 먼저 적기 시작하면 이 시험이 떨어진다. 그때는 `preserve/uncross.rs`를 걷는다.
#[test]
fn rhwp_alone_still_crosses_them() {
    let bytes = build(Place::Body, true, &["앞{L가나", "마}{L바사}끝", "사아"]);
    let core = open_core(&bytes).expect("열기");
    assert_eq!(shown(&core, Place::Body, 2)[1], "마}{L바사}끝");
    let again = core.export_hwpx_native().expect("내보내기");
    assert_eq!(bitgeul_core::testkit::marked::written(&again, Place::Body)[1], "마{L}×바사}끝");
}

/// rhwp는 채우지 않은 누름틀의 안내문을 걷으면서 앞 문단에서 온 필드의 끝은 두고 간다. 스스로 당기면 `preserve/unguide.rs`를 걷는다.
#[test]
fn rhwp_alone_leaves_the_end_behind() {
    for hwpx in [true, false] {
        let bytes = build(Place::Body, hwpx, &["앞{L가", "나{B안내문}다}라", "끝"]);
        let end = |core: &DocumentCore| core.document().sections[0].paragraphs[1].orphan_field_ends[0].char_idx;
        assert_eq!(end(&DocumentCore::from_bytes(&bytes).expect("열기")), 5, "hwpx={hwpx}");
        assert_eq!(end(&open_core(&bytes).expect("열기")), 2, "hwpx={hwpx}");
    }
}

/// 걸친 필드의 끝이 빈 누름틀 뒤에 있는 문단. 끝은 제 글자 뒤에 남고 저장된다.
#[test]
fn a_blank_slot_before_the_end_does_not_push_it() {
    let mut bad = Vec::new();
    let del = |place: Place, a: (usize, usize), b: (usize, usize)| EditCmd::DeleteRange { from: place.at(a.0, a.1), to: place.at(b.0, b.1) };
    for place in PLACES {
        for hwpx in [true, false] {
            let paras = ["앞{L가", "나{B안내문}다}라", "끝"];
            let bytes = build(place, hwpx, &paras);
            let e = DocEngine::open(&bytes).expect("열기");
            assert_eq!(shown(e.core_for_test(), place, 3), ["앞{L가", "나{S안내문}다}라", "끝"], "{place:?} hwpx={hwpx}");
            let cases = [
                (insert(place, 1, 3, "새"), ["앞{L가", "나{S안내문}다}라새", "끝"]),
                (insert(place, 1, 0, "새"), ["앞{L가", "새나{S안내문}다}라", "끝"]),
                (del(place, (1, 2), (1, 3)), ["앞{L가", "나{S안내문}다}", "끝"]),
            ];
            for (cmd, want) in cases {
                bad.extend(Trial { name: &format!("{cmd:?}"), bytes: &bytes, place, hwpx, want: &want }.run(steps(vec![cmd.clone()])));
            }
            // 사이의 글을 지워 맞붙으면 끝이 틀의 앞인지 뒤인지 모형으로는 가릴 수 없다. 어느 쪽이든 저장된다.
            let mut e = DocEngine::open(&bytes).expect("열기");
            e.apply(&[del(place, (1, 1), (1, 2))], NOW).expect("지우기");
            bad.extend(save(&mut e).err().map(|x| format!("{place:?} hwpx={hwpx} 맞붙은 것: {x}")));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
