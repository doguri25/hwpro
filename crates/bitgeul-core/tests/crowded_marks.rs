//! 필드의 끝, 빈 누름틀, 책갈피, 형광펜이 한자리에 모인 문단을 고치고 저장하기. rhwp 0.9.2는 글자 사이의 빈칸만 세어 표지의 자리를 찾으므로,
//! 여럿이 모이면 다른 것의 칸을 빼거나 뒤의 것을 글 뒤로 보낸다. 무작위 시험(`field_fuzz`)이 찾은 것들이다.
//! `cargo test -p bitgeul-core --all-features --test crowded_marks`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::open_core;
use bitgeul_core::protocol::{CharProps, EditCmd};
use bitgeul_core::testkit::marked::{build, save, shown, Place, NOW};
use rhwp::DocumentCore;

type Cmds = fn(Place) -> Vec<EditCmd>;

fn insert(place: Place, para: usize, at: usize) -> EditCmd {
    EditCmd::InsertText { at: place.at(para, at), text: "새".into() }
}

fn delete(place: Place, a: (usize, usize), b: (usize, usize)) -> EditCmd {
    EditCmd::DeleteRange { from: place.at(a.0, a.1), to: place.at(b.0, b.1) }
}

fn mark(place: Place, para: usize, at: usize) -> EditCmd {
    EditCmd::AddBookmark { at: place.at(para, at), name: "새".into() }
}

fn split(place: Place, para: usize, at: usize) -> EditCmd {
    EditCmd::SplitParagraph { at: place.at(para, at) }
}

fn bold(place: Place, para: usize, a: usize, b: usize) -> EditCmd {
    EditCmd::FormatChars { start: place.at(para, a), end: place.at(para, b), props: CharProps { bold: Some(true), ..CharProps::default() } }
}

/// 고치고, 저장해 다시 열고, 되돌린다. 화면과 다시 연 저장본이 바란 모습이고 되돌린 저장본은 받은 바이트다. 파일의 표지를 글로 견주지 않고 다시 열어
/// 견준다: 맞붙은 먼 끝과 빈 누름틀은 `{S}}`와 `}{S}` 가운데 어느 차례로 적혀도 같은 것으로 읽는다.
fn check(formats: &[bool], cases: &[(&[&str], Cmds, &[&str])]) {
    let mut bad = Vec::new();
    for (paras, cmds, want) in cases {
        for place in [Place::Body, Place::Cell] {
            for &hwpx in formats {
                let bytes = build(place, hwpx, paras);
                let mut e = DocEngine::open(&bytes).expect("열기");
                let mut differs = |when: &str, core: &DocumentCore| {
                    let now = shown(core, place, want.len());
                    if now != *want {
                        bad.push(format!("{paras:?} {place:?} hwpx={hwpx} {when}: {now:?}"));
                    }
                };
                for cmd in cmds(place) {
                    e.apply(&[cmd], NOW).unwrap_or_else(|x| panic!("{paras:?} {place:?} hwpx={hwpx} 고치기: {x:?}"));
                }
                differs("화면", e.core_for_test());
                match save(&mut e) {
                    Ok(saved) => differs("저장본", &open_core(&saved).expect("다시 열기")),
                    Err(x) => bad.push(format!("{paras:?} {place:?} hwpx={hwpx} 저장: {x}")),
                }
                while e.undo(NOW).expect("되돌리기").is_some() {}
                if save(&mut e).expect("되돌린 저장") != bytes {
                    bad.push(format!("{paras:?} {place:?} hwpx={hwpx} 되돌린 저장본이 받은 것과 다름"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 앞 문단에서 온 필드의 끝과 빈 누름틀이 한자리에 있는 문단. 뒤의 각주와 새 책갈피는 제 글자 옆에 남는다.
#[test]
fn marks_after_a_far_end_and_a_blank_slot_stay() {
    check(
        &[true, false],
        &[
            (&["{L앞", "}{B차}다아¹타마", "딴 문단"], |p| vec![insert(p, 1, 1)], &["{L앞", "}{S차}다새아¹타마", "딴 문단"]),
            (&["{L앞", "}{B차}다아¹타마", "딴 문단"], |p| vec![mark(p, 1, 3)], &["{L앞", "}{S차}다아¹타⚑마", "딴 문단"]),
            (&["{L앞", "가}{B차}{B나}다아¹타마", "딴 문단"], |p| vec![insert(p, 1, 4)], &["{L앞", "가}{S차}{S나}다아¹타새마", "딴 문단"]),
            (&["{L앞", "}¹{D나}", "딴 문단"], |p| vec![insert(p, 1, 0)], &["{L앞", "}새¹{D나}", "딴 문단"]),
            (&["{L앞", "가}¹{D나}", "딴 문단"], |p| vec![insert(p, 1, 1), insert(p, 1, 2)], &["{L앞", "가}새새¹{D나}", "딴 문단"]),
            (&["{L", "차}⚑", "", "딴 문단"], |p| vec![insert(p, 1, 1), insert(p, 1, 2)], &["{L", "차}새새⚑", "", "딴 문단"]),
            (&["{L", "차}⚑{S}", "딴 문단"], |p| vec![insert(p, 1, 1)], &["{L", "차}⚑{S새}", "딴 문단"]),
            (&["{L앞", "}{B차}다{S가타}마", "딴 문단"], |p| vec![delete(p, (1, 0), (1, 1))], &["{L앞", "}{S차}{S가타}마", "딴 문단"]),
        ],
    );
}

/// 빈 누름틀만 품은 링크. 저장해도 누름틀이 링크 밖으로 나가지 않는다.
#[test]
fn blank_slots_stay_in_their_link() {
    check(
        &[true, false],
        &[
            (&["{L{B나}{B라}}가마", "딴 문단"], |p| vec![insert(p, 0, 1)], &["{L{S나}{S라}}가새마", "딴 문단"]),
            (&["하", "{L{B나}{B라}}가", "딴 문단"], |p| vec![delete(p, (0, 0), (1, 0))], &["{L{S나}{S라}}가", "딴 문단"]),
        ],
    );
}

/// 칠한 글을 모두 지운 자리에 단 책갈피. 형광펜의 시작과 끝 사이에 끼지 않는다.
#[test]
fn a_bookmark_at_an_emptied_highlight() {
    check(&[true], &[(&["①②가", "딴 문단"], |p| vec![mark(p, 0, 0)], &["⚑①②가", "딴 문단"])]);
}

/// 필드의 끝이 앞에 남은 채 문단 끝까지 지우고 뒤 문단을 이으면 지운 글의 모양이 남지 않는다. 남으면 저장이 거절됐다.
#[test]
fn deleting_to_the_end_leaves_no_runs_behind() {
    check(
        &[true, false],
        &[
            (&["{L", "차}{M차}하사", "나바", "딴 문단"], |p| vec![bold(p, 1, 0, 1), delete(p, (1, 1), (2, 1))], &["{L", "차}바", "딴 문단"]),
            (
                &["{L", "차}{M차}하사", "나바", "딴 문단"],
                |p| vec![bold(p, 1, 0, 1), delete(p, (1, 1), (1, 4)), EditCmd::JoinWithPrevious { at: p.at(2, 0) }],
                &["{L", "차}나바", "딴 문단"],
            ),
        ],
    );
}

/// 글이 비워진 블록 책갈피에서 나누기. 시작은 앞에, 끝은 뒤에 간다. 그 안에 있던 누름틀이 뒤로 가도 글자의 칸이 모자라지 않는다.
#[test]
fn splitting_at_an_emptied_block() {
    check(
        &[true, false],
        &[
            (&["카자{K{B나}}카", "딴 문단"], |p| vec![split(p, 0, 2)], &["카자{K", "}{S나}카", "딴 문단"]),
            (&["카자{K{B나}}{S카}하", "딴 문단"], |p| vec![split(p, 0, 2), insert(p, 1, 2)], &["카자{K", "}{S나}{S카}하새", "딴 문단"]),
        ],
    );
}

/// 앞에 필드가 있는 문단에서 그림까지 지운다. 지운 그림의 칸이 빠지고 필드의 칸은 남는다.
#[test]
fn deleting_past_a_picture_keeps_the_fields_ahead() {
    check(
        &[true, false],
        &[(&["마라{K}{S하라}타마▦하", "▦", "가", "딴 문단"], |p| vec![delete(p, (0, 6), (2, 0))], &["마라{K}{S하라}타마▦가", "딴 문단"])],
    );
}

/// 글이 없는 문단에서 그림과 함께 링크에 든 책갈피를 지운다. 링크는 그림을 계속 품는다.
#[test]
fn dropping_a_bookmark_from_a_wordless_link() {
    let drop: Cmds = |p| vec![EditCmd::DropBookmark { at: p.at(0, 0), name: "책갈피1".into() }];
    check(&[true, false], &[(&["{L▦{K}}", "딴 문단"], drop, &["{L▦}", "딴 문단"]), (&["{L{K}▦}가", "딴 문단"], drop, &["{L▦}가", "딴 문단"])]);
}

/// 안내문 뒤에서 끝나는 걸친 필드와 형광펜이 함께 있는 문단. 끝을 안내문만큼 당겨 읽으므로 잠그지 않는다.
#[test]
fn a_blank_slot_before_a_far_end_and_a_pen_opens() {
    check(
        &[true],
        &[
            (&["앞{K가나", "{B안내말}마}바①다②{L라}사", "딴 문단"], |p| vec![insert(p, 1, 1)], &["앞{K가나", "{S안내말}마}새바①다②{L라}사", "딴 문단"]),
            (&["앞{K가나", "{B안내말}마}바①다②{L라}사", "딴 문단"], |p| vec![insert(p, 1, 2), delete(p, (1, 0), (1, 1))], &["앞{K가나", "}{S안내말}바새①다②{L라}사", "딴 문단"]),
        ],
    );
}

/// 블록 책갈피를 나누면 그 끝이 뒤 문단의 것이 된다. 그 끝과 맞붙어 시작하는 링크가 더 뒤 문단에서 끝나도 저장된다.
#[test]
fn a_split_leaves_a_far_end_before_a_link_that_ends_later() {
    check(
        &[true, false],
        &[
            (&["{K나마라하}{L자", "}", "딴 문단"], |p| vec![split(p, 0, 2)], &["{K나마", "라하}{L자", "}", "딴 문단"]),
            (&["{K나마라하}{L자차", "카}타", "딴 문단"], |p| vec![split(p, 0, 2), insert(p, 1, 1)], &["{K나마", "라새하}{L자차", "카}타", "딴 문단"]),
        ],
    );
}

/// 링크 안의 글에 메모를 달고 그 자리에서 나누면 링크와 메모가 함께 끝난다. 안쪽인 메모부터 닫아 적어야 메모로 읽힌다.
#[test]
fn a_link_cut_at_the_end_of_its_memo() {
    fn memo(p: Place, a: usize, b: usize) -> EditCmd {
        EditCmd::AddMemo { start: p.at(0, a), end: p.at(0, b), text: "확인".into(), author: String::new(), time: None }
    }
    check(
        &[true, false],
        &[
            (&["마{L타아카}파", "딴 문단"], |p| vec![memo(p, 1, 2), split(p, 0, 2)], &["마{L{M타}}", "아카파", "딴 문단"]),
            (&["마{L타아카}파", "딴 문단"], |p| vec![memo(p, 1, 3), split(p, 0, 2)], &["마{L{M타}}", "아카파", "딴 문단"]),
            (&["마{R타{L아카}}파", "딴 문단"], |p| vec![memo(p, 2, 3), split(p, 0, 3)], &["마{R타{L{M아}}}", "카파", "딴 문단"]),
        ],
    );
}

fn join(place: Place, para: usize) -> EditCmd {
    EditCmd::JoinWithPrevious { at: place.at(para, 0) }
}

/// 사이 문단에서 끝나거나 시작하는 걸친 필드를 가로질러 지운다. 앞에서 온 필드는 지운 자리에서 닫히고, 뒤에서 끝나는 필드는 지운 자리에서 시작한다.
/// 통째로 지운 필드는 끝도 남기지 않는다.
#[test]
fn deleting_across_a_far_field_keeps_it_closed() {
    check(
        &[true, false],
        &[
            (&["앞{K가나다라}마", "딴 문단"], |p| vec![split(p, 0, 3), delete(p, (0, 2), (2, 1))], &["앞{K가} 문단"]),
            (&["앞{K가나다라}마", "딴 문단"], |p| vec![split(p, 0, 3), delete(p, (0, 2), (2, 4))], &["앞{K가}"]),
            (&["앞{L가나", "다", "라}마", "{S}딴 문단"], |p| vec![delete(p, (1, 0), (3, 0))], &["앞{L가나", "}{S}딴 문단"]),
            (&["앞{L가나", "다{R라", "마}바}사", "딴 문단"], |p| vec![delete(p, (0, 2), (3, 1))], &["앞{L가} 문단"]),
            (&["앞{L가나", "다}{R라", "마}바", "딴 문단"], |p| vec![delete(p, (0, 2), (2, 0))], &["앞{L가}{R마}바", "딴 문단"]),
            (&["앞{L가나", "다}{R라", "마}바", "딴 문단"], |p| vec![delete(p, (0, 2), (2, 1))], &["앞{L가}바", "딴 문단"]),
            (&["앞", "나{K라마바}사", "딴 문단"], |p| vec![split(p, 1, 2), split(p, 2, 1), delete(p, (0, 1), (2, 1))], &["앞{K", "바}사", "딴 문단"]),
            (&["앞뒤", "나{R라{L가", "마", "바}사}", "딴 문단"], |p| vec![delete(p, (0, 1), (3, 1))], &["앞{R사}", "딴 문단"]),
            (&["", "나{K라{L가", "마", "바}사}", "딴 문단"], |p| vec![delete(p, (0, 0), (2, 1))], &["{K{L", "바}사}", "딴 문단"]),
        ],
    );
}

/// 글이 없는 문단에서 각주 뒤에 시작한 링크를, 그 끝이 있는 문단과 잇는다.
#[test]
fn a_link_begun_after_a_note_in_a_wordless_paragraph() {
    check(
        &[true, false],
        &[
            (&["¹{L", "}", "딴 문단"], |p| vec![join(p, 1)], &["¹{L}", "딴 문단"]),
            (&["¹{L", "}나", "딴 문단"], |p| vec![join(p, 1)], &["¹{L}나", "딴 문단"]),
            (&["▦¹{L{R", "나}}다", "딴 문단"], |p| vec![join(p, 1)], &["▦¹{L{R나}}다", "딴 문단"]),
            // 본문에서는 각주 자리에서 문단을 넘겨 지우지 못한다(rhwp). 나누어 지운다.
            (
                &["¹아{L마", "}", "딴 문단"],
                |p| if p == Place::Cell { vec![delete(p, (0, 0), (1, 0))] } else { vec![delete(p, (0, 0), (0, 2)), join(p, 1)] },
                &["¹{L}", "딴 문단"],
            ),
        ],
    );
}

/// 뒤 문단으로 갈 링크나 메모가 품은 빈 블록 책갈피는 나눠지지 않고 함께 간다.
#[test]
fn an_empty_block_goes_with_the_field_that_holds_it() {
    check(
        &[true, false],
        &[
            (&["파바{M{K{B가}}타}", "딴 문단"], |p| vec![split(p, 0, 2)], &["파바", "{M{K{S가}}타}", "딴 문단"]),
            (&["파바{L{K{K}}타}", "딴 문단"], |p| vec![split(p, 0, 2)], &["파바", "{L{K{K}}타}", "딴 문단"]),
            (&["파{L바{K}타}", "딴 문단"], |p| vec![split(p, 0, 2)], &["파{L바}{K", "}타", "딴 문단"]),
        ],
    );
}
