//! 서식까지 붙이기(`doc_copy_rich`, `EditCmd::PasteRich`).
//! `cargo test -p bitgeul-core --all-features --test rich_paste`
//!
//! 저장은 제품과 같은 길이고 모양은 뜻으로 견준다(`tests/looks`). 표본 전수는 `tests/rich_gate.rs`.
#![cfg(feature = "testkit")]

mod looks;

use bitgeul_core::engine::{DocEngine, Rich, UndoView};
use bitgeul_core::preserve::CaptureOptions;
use bitgeul_core::protocol::{Align, CellStep, CharMix, CharProps, Dropped, EditCmd, ErrorCode, LeftOut, ParaProps, TextPos};
use bitgeul_core::testkit::{
    box_fixture, cell_note_fixture, format_fixture_with, inner_hwp_fixture, locked_format_fixture, margin_table_fixture,
    memo_link_fixture, odt_sample, picture_fixture, wide_fixture, zone_fixture,
};
use rhwp::model::control::Control;

use looks::*;

// ---- 도우미 ----

fn moved(at: &TextPos, offset: u32) -> TextPos {
    TextPos { offset, ..at.clone() }
}

fn len(e: &DocEngine, at: &TextPos) -> u32 {
    para(e.core_for_test(), at).text.chars().count() as u32
}

fn text(e: &DocEngine, at: &TextPos) -> String {
    para(e.core_for_test(), at).text.clone()
}

fn insert(at: &TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at.clone(), text: text.into() }
}

fn cut(from: &TextPos, to: &TextPos) -> EditCmd {
    EditCmd::DeleteRange { from: from.clone(), to: to.clone() }
}

fn copy(e: &mut DocEngine, from: &TextPos, to: &TextPos) -> (Rich, String, Dropped) {
    e.copy_rich(from, to).expect("뜨기").expect("뜬 것")
}

fn paste(at: &TextPos, rich: &Rich) -> EditCmd {
    EditCmd::PasteRich { at: at.clone(), after: None, clip: 0, rich: Some(rich.clone()) }
}

/// 글이 없는 본문 문단 5가 있는 `doc`.
fn doc_with_blank(hwpx: bool) -> Vec<u8> {
    let mut e = open(&doc(hwpx));
    let n = len(&e, &body(5, 0));
    apply(&mut e, &[cut(&body(5, 0), &body(5, n))], "비우기");
    save(&mut e)
}

// ---- 되돌리기 ----

/// 치자마자 붙이고 되돌리면 붙인 것만 사라진다. 붙인 뒤 곧바로 친 글도 따로 되돌아간다.
#[test]
fn a_paste_right_after_typing_is_undone_alone() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let (rich, ..) = copy(&mut e, &body(1, 0), &body(1, 3));
        e.apply(&[insert(&body(2, 0), "가")], 0).expect("치기");
        e.apply(&[insert(&body(2, 1), "나")], 100).expect("치기");
        let typed = state(&e);
        e.apply(&[paste(&body(2, 2), &rich)], 200).expect("붙이기");
        let pasted = state(&e);
        assert_eq!(text(&e, &body(2, 0)), "가나하나둘둘째 문단 글");
        e.apply(&[insert(&body(2, 5), "다")], 300).expect("치기");
        e.apply(&[insert(&body(2, 6), "라")], 400).expect("치기");
        e.undo(500).expect("되돌리기").expect("친 글");
        assert_eq!(state(&e), pasted, "hwpx={hwpx}");
        e.undo(510).expect("되돌리기").expect("붙인 것");
        assert_eq!(state(&e), typed, "hwpx={hwpx}");
        e.undo(520).expect("되돌리기").expect("먼저 친 글");
        assert!(e.undo(530).expect("되돌리기").is_none());
        assert!(save(&mut e) == o, "hwpx={hwpx}");
        // 다시 해도 묶음이 그대로다.
        redo(&mut e);
        redo(&mut e);
        assert_eq!(state(&e), pasted);
        e.apply(&[insert(&body(2, 5), "마")], 600).expect("치기");
        undo(&mut e);
        assert_eq!(state(&e), pasted);
    }
}

/// 입힌 모양이 많아도 되돌릴 값은 하나로 모인다(하나씩이면 되돌릴 때마다 구역을 다시 짜고 뒤 문단의 줄 자리를 거듭 든다).
#[test]
fn the_looks_of_a_paste_are_undone_together() {
    for hwpx in [false, true] {
        for (from, to, at) in [(body(1, 0), body(5, 3), body(2, 2)), (cell(0, 0, 0), cell(0, 2, 2), cell(1, 0, 1)), (body(1, 0), body(4, 2), cell(1, 0, 0))] {
            let what = format!("hwpx={hwpx} {at:?}");
            let o = doc(hwpx);
            let mut e = open(&o);
            // 줄 높이가 달라 뒤 문단이 밀리는 크기를 섞는다.
            let last = to.cell.last().map_or(to.para, |s| s.para);
            for k in 0..=last {
                let here = TextPos { offset: 0, ..if from.cell.is_empty() { body(k, 0) } else { cell(0, k, 0) } };
                let n = len(&e, &here).min(2);
                let props = CharProps { size: Some(1200 + 300 * k), bold: Some(k % 2 == 0), ..Default::default() };
                apply(&mut e, &[EditCmd::FormatChars { start: here.clone(), end: moved(&here, n), props }], &what);
            }
            let dressed = save(&mut e);
            let was = state(&e);
            let (rich, ..) = copy(&mut e, &from, &to);
            apply(&mut e, &[paste(&at, &rich)], &what);
            let looks = e.last_applied_for_test().iter().filter(|a| matches!(a.undo, UndoView::Restyle { .. })).count();
            assert_eq!(looks, 1, "{what}");
            let pasted = (state(&e), save(&mut e));
            for _ in 0..2 {
                undo(&mut e);
                assert_eq!(state(&e), was, "{what}");
                assert!(save(&mut e) == dressed, "{what}");
                redo(&mut e);
                assert_eq!(state(&e), pasted.0, "{what}");
            }
            assert!(save(&mut e) == pasted.1, "{what}");
            while e.undo(0).expect("되돌리기").is_some() {}
            assert!(save(&mut e) == o, "{what}");
        }
    }
}

/// 되돌렸다가 다시 해도 커서는 붙인 글 뒤에 서고, 이어 치는 글은 거기에 붙이는 자리의 모양으로 들어간다. 붙이는 자리와 모양이 같은 토막이나
/// 제 모양을 지킨 끝 문단에는 입힌 것이 없어, 마지막으로 기록된 명령의 끝은 붙인 글 가운데다.
#[test]
fn the_caret_comes_back_to_the_end_when_a_paste_is_redone() {
    for hwpx in [false, true] {
        let mut e = open(&doc(hwpx));
        // 앞 두 글자만 굵은 문단: 뒤 토막은 아래에서 붙이는 자리와 모양이 같다.
        let bold = CharProps { bold: Some(true), ..CharProps::default() };
        apply(&mut e, &[EditCmd::FormatChars { start: body(2, 0), end: body(2, 2), props: bold }], "꾸미기");
        let o = save(&mut e);
        for (from, to, at) in [(body(2, 0), body(2, 7), body(2, 7)), (body(1, 0), body(2, 7), body(2, 4)), (cell(0, 0, 0), cell(0, 1, 1), cell(1, 0, 1))] {
            let what = format!("hwpx={hwpx} {from:?} {at:?}");
            let mut e = open(&o);
            let own = chars_of(&e, &moved(&at, at.offset - 1));
            let (rich, ..) = copy(&mut e, &from, &to);
            let end = apply(&mut e, &[paste(&at, &rich)], &what).caret.pos;
            let pasted = state(&e);
            for _ in 0..2 {
                undo(&mut e);
                let again = e.redo(0).expect("다시 하기").expect("다시 할 것").caret.pos;
                assert_eq!((again, state(&e) == pasted), (end.clone(), true), "{what}");
            }
            apply(&mut e, &[insert(&end, "뒤")], &what);
            assert_eq!(chars_of(&e, &end), own, "{what}: 이어 친 글");
            undo(&mut e);
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}");
        }
    }
}

/// 잘라내어 다른 곳에 붙이고 두 번 되돌리면 저장본이 받은 파일이다.
#[test]
fn cutting_and_pasting_undone_twice_gives_back_the_file() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        // 한 문단의 일부, 문단 하나, 여러 문단, 여러 칸 문단.
        for (from, to, at) in [
            (body(1, 2), body(1, 5), body(4, 1)),
            (body(1, 0), body(1, 7), body(3, 7)),
            (body(1, 3), body(3, 2), body(2, 2)),
            (cell(0, 0, 1), cell(0, 2, 2), body(2, 3)),
        ] {
            let what = format!("hwpx={hwpx} {from:?}");
            let mut e = open(&o);
            let (rich, ..) = copy(&mut e, &from, &to);
            apply(&mut e, &[cut(&from, &to)], &what);
            save(&mut e);
            let gone = state(&e);
            apply(&mut e, &[paste(&at, &rich)], &what);
            let done = state(&e);
            assert_eq!(state(&open(&save(&mut e))), done, "{what}");
            undo(&mut e);
            assert_eq!((state(&open(&save(&mut e))), &state(&e)), (gone.clone(), &gone), "{what}: 한 번");
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}: 두 번");
            redo(&mut e);
            redo(&mut e);
            assert_eq!(state(&e), done, "{what}: 다시 하기");
        }
    }
}

// ---- 문단 모양 규칙 ----

/// 문단을 통째로 복사해 빈 문단에 붙이면 글자와 문단 모양이 함께 온다. 고른 글을 지워 빈 문단도 같다.
#[test]
fn a_whole_paragraph_fills_an_empty_one() {
    for hwpx in [false, true] {
        let o = doc_with_blank(hwpx);
        let mut e = open(&o);
        let want = look(&e, &body(1, 0));
        let (rich, t, dropped) = copy(&mut e, &body(1, 0), &body(1, 7));
        assert_eq!((t.as_str(), dropped), ("하나둘셋넷다섯", Dropped::default()));
        let r = apply(&mut e, &[paste(&body(5, 0), &rich)], "빈 문단");
        assert_eq!((r.caret.pos, r.left_out, r.skipped), (body(5, 7), vec![], 0));
        assert_eq!([look(&e, &body(5, 0)), look(&e, &body(5, 6))], [want.clone(), want.clone()], "hwpx={hwpx}");
        saved_and_undone(&mut e, &o, "빈 문단");
        // 고른 글을 지우고 붙이기는 한 묶음이다.
        let n = len(&e, &body(4, 0));
        apply(&mut e, &[cut(&body(4, 0), &body(4, n)), paste(&body(4, 0), &rich)], "고른 글 위");
        assert_eq!((look(&e, &body(4, 0)), text(&e, &body(4, 0))), (want, t), "hwpx={hwpx}");
        saved_and_undone(&mut e, &o, "고른 글 위");
    }
}

/// 한 문단의 일부는 글자 모양만 옮긴다. 빈 문단에 붙여도, 글 가운데에 붙여도 문단은 그 자리의 모양이다.
#[test]
fn part_of_a_paragraph_brings_only_letters() {
    for hwpx in [false, true] {
        let o = doc_with_blank(hwpx);
        let mut e = open(&o);
        let want = chars_of(&e, &body(1, 0));
        for (at, n) in [(body(5, 0), 0), (body(2, 3), 3), (body(2, 0), 0), (body(2, 7), 7)] {
            let what = format!("hwpx={hwpx} {at:?}");
            let (own, rest) = (look(&e, &at), text(&e, &at));
            let (rich, ..) = copy(&mut e, &body(1, 1), &body(1, 4));
            apply(&mut e, &[paste(&at, &rich)], &what);
            let (a, b) = rest.split_at(rest.char_indices().nth(n).map_or(rest.len(), |(i, _)| i));
            assert_eq!(text(&e, &at), format!("{a}나둘셋{b}"), "{what}");
            assert_eq!([chars_of(&e, &at), chars_of(&e, &moved(&at, at.offset + 2))], [want.clone(), want.clone()], "{what}");
            assert_eq!(paras_of(&e, &at), own.1, "{what}: 문단 모양");
            if !b.is_empty() {
                assert_eq!(chars_of(&e, &moved(&at, at.offset + 3)), own.0, "{what}: 뒤 글");
            }
            if n > 0 {
                assert_ne!(chars_of(&e, &moved(&at, at.offset - 1)), want, "{what}: 앞 글");
            }
            saved_and_undone(&mut e, &o, &what);
        }
    }
}

/// 여러 문단을 글 가운데에 붙이면 사이 문단만 복사한 모양이고, 문단 끝에 붙이면 둘째부터, 문단 처음에 붙이면 마지막 앞까지다.
#[test]
fn paragraphs_with_old_text_keep_their_own_look() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let from: Vec<_> = (1..=3).map(|p| look(&e, &body(p, 0))).collect();
        assert!(from[0].1 != from[1].1 && from[1].1 != from[2].1);
        let own = look(&e, &body(4, 0));
        let (rich, t, _) = copy(&mut e, &body(1, 0), &body(3, 7));
        assert_eq!(t, "하나둘셋넷다섯\n둘째 문단 글\n셋째 문단 글");
        // (자리, 첫 문단과 끝 문단에 복사한 모양이 드는가)
        for (at, first, last) in [(body(4, 1), false, false), (body(4, 5), false, true), (body(4, 0), true, false)] {
            let what = format!("hwpx={hwpx} {at:?}");
            let old = text(&e, &at);
            let r = apply(&mut e, &[paste(&at, &rich)], &what);
            assert_eq!(r.caret.pos, body(6, 7), "{what}");
            let cut = old.char_indices().nth(at.offset as usize).map_or(old.len(), |(i, _)| i);
            let got: Vec<String> = (4..=6).map(|p| text(&e, &body(p, 0))).collect();
            assert_eq!(got.join("\n"), format!("{}{t}{}", &old[..cut], &old[cut..]), "{what}");
            let paras: Vec<_> = (4..=6).map(|p| paras_of(&e, &body(p, 0))).collect();
            let pick = |yes: bool, k: usize| if yes { from[k].1.clone() } else { own.1.clone() };
            assert_eq!(paras, [pick(first, 0), pick(true, 1), pick(last, 2)], "{what}: 문단 모양");
            let chars = [chars_of(&e, &body(4, at.offset)), chars_of(&e, &body(5, 0)), chars_of(&e, &body(6, 0))];
            assert_eq!(chars, [from[0].0.clone(), from[1].0.clone(), from[2].0.clone()], "{what}: 글자 모양");
            assert_eq!(text(&e, &body(7, 0)), "다섯째 문단", "{what}");
            saved_and_undone(&mut e, &o, &what);
        }
    }
}

/// 다음 문단의 맨 앞까지 고른 것은 문단 나눔까지다: 그 문단의 모양은 고르지 않았다. 빈 문단도 글자 모양까지 온다.
#[test]
fn the_edges_of_the_selection_are_read_exactly() {
    for hwpx in [false, true] {
        let o = doc_with_blank(hwpx);
        let mut e = open(&o);
        let (one, own) = (look(&e, &body(1, 0)), look(&e, &body(5, 0)));
        let (rich, t, _) = copy(&mut e, &body(1, 0), &body(2, 0));
        assert_eq!(t, "하나둘셋넷다섯\n");
        apply(&mut e, &[paste(&body(5, 0), &rich)], "문단 나눔까지");
        assert_eq!((look(&e, &body(5, 0)), look(&e, &body(6, 0))), (one.clone(), own), "hwpx={hwpx}");
        saved_and_undone(&mut e, &o, "문단 나눔까지");
        // 꾸민 빈 문단이 사이에 낀 것.
        let b = e.copy_format(&body(1, 0), &body(1, 0)).unwrap();
        apply(&mut e, &[EditCmd::PasteFormat { start: body(5, 0), end: body(5, 0), brush: Some(b) }], "빈 문단 꾸미기");
        let (rich, t, dropped) = copy(&mut e, &body(4, 0), &body(7, 2));
        assert_eq!((t.as_str(), dropped.tables), ("가\u{0301}나😀다\n\n\n표 ", 1));
        apply(&mut e, &[paste(&body(2, 7), &rich)], "빈 문단이 낀 것");
        assert_eq!((text(&e, &body(3, 0)), look(&e, &body(3, 0))), (String::new(), one.clone()), "hwpx={hwpx}");
        apply(&mut e, &[insert(&body(3, 0), "새")], "빈 문단에 치기");
        assert_eq!(chars_of(&e, &body(3, 0)), one.0);
        assert_eq!(state(&open(&save(&mut e))), state(&e));
    }
}

/// 한 문단 안에서 글자 모양이 바뀌는 자리까지 그대로다.
#[test]
fn every_run_keeps_its_place() {
    for hwpx in [false, true] {
        let o = doc_with_blank(hwpx);
        let mut e = open(&o);
        let props = |bold, size| CharProps { bold: Some(bold), size: Some(size), ..CharProps::default() };
        let set = |s, t, p| EditCmd::FormatChars { start: body(2, s), end: body(2, t), props: p };
        apply(&mut e, &[set(1, 3, props(true, 2000)), set(3, 5, props(false, 800))], "꾸미기");
        let o = save(&mut e);
        let mut e = open(&o);
        let want: Vec<_> = (0..7).map(|i| chars_of(&e, &body(2, i))).collect();
        let (rich, ..) = copy(&mut e, &body(2, 0), &body(2, 7));
        for at in [body(5, 0), body(4, 2), cell(3, 0, 1)] {
            apply(&mut e, &[paste(&at, &rich)], "구간");
            let got: Vec<_> = (0..7).map(|i| chars_of(&e, &moved(&at, at.offset + i))).collect();
            assert_eq!(got, want, "hwpx={hwpx} {at:?}");
            saved_and_undone(&mut e, &o, "구간");
        }
    }
}

// ---- 이어 치는 글 ----

/// 붙인 바로 뒤에 친 글은 붙이는 자리의 모양이고, 단추에 보일 값도 그것이다. 조합으로 쳐도, 저장한 뒤에도, 글만 붙여도 같다.
#[test]
fn typing_after_a_paste_follows_the_place() {
    for hwpx in [false, true] {
        let o = doc_with_blank(hwpx);
        for at in [body(2, 3), body(2, 7), body(5, 0), cell(3, 0, 2)] {
            let what = format!("hwpx={hwpx} {at:?}");
            let mut e = open(&o);
            let (own, dressed) = (chars_of(&e, &at), chars_of(&e, &body(1, 0)));
            let (rich, ..) = copy(&mut e, &body(1, 0), &body(1, 7));
            let was = e.format_state(&at, &at).expect("값").chars;
            let end = apply(&mut e, &[paste(&at, &rich)], &what).caret.pos;
            let now = e.format_state(&end, &end).expect("값");
            assert_eq!((now.chars_first.bold, now.chars), (false, was), "{what}: 단추");
            save(&mut e);
            // 조합했다가 확정한다.
            e.compose(&end, "ㅎ").expect("조합");
            e.compose(&end, "한").expect("조합");
            e.apply(&[insert(&end, "한")], 100).expect("확정");
            e.apply(&[insert(&moved(&end, end.offset + 1), "글")], 200).expect("치기");
            let look_at = |e: &DocEngine, i: u32| chars_of(e, &moved(&end, end.offset + i));
            assert_eq!([look_at(&e, 0), look_at(&e, 1)], [own.clone(), own.clone()], "{what}: 친 글");
            assert_eq!(chars_of(&e, &moved(&end, end.offset - 1)), dressed, "{what}: 붙인 글");
            let out = save(&mut e);
            assert_eq!(state(&open(&out)), state(&e), "{what}");
            // 친 글은 한 묶음이고, 다시 친 것도 그 자리의 모양이다.
            undo(&mut e);
            apply(&mut e, &[insert(&end, "새")], &what);
            assert_eq!(look_at(&e, 0), own, "{what}: 되돌린 뒤");
            undo(&mut e);
            // 단추로 정한 다음 글 모양은 그 위에 얹힌다.
            let bold = CharProps { italic: Some(true), ..CharProps::default() };
            let then = |i: u32| EditCmd::FormatChars { start: moved(&end, end.offset + i), end: moved(&end, end.offset + i + 1), props: bold.clone() };
            e.apply(&[insert(&end, "가"), then(0)], 1000).expect("다음 글 모양");
            e.apply(&[insert(&moved(&end, end.offset + 1), "나"), then(1)], 1100).expect("다음 글 모양");
            assert_eq!(look_at(&e, 0), own.replacen("false false", "false true", 1), "{what}: 다음 글 모양");
            undo(&mut e);
            // 바로 뒤에 한 번 더 붙여도 처음 자리의 모양을 따른다.
            let end = apply(&mut e, &[paste(&end, &rich)], &what).caret.pos;
            apply(&mut e, &[insert(&end, "뒤")], &what);
            assert_eq!(chars_of(&e, &end), own, "{what}: 두 번 붙인 뒤");
            undo(&mut e);
            undo(&mut e);
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}");
        }
    }
}

/// 붙인 바로 뒤에 Enter를 치거나 쪽을 나누어도, 새 문단에 치는 글은 붙이는 자리의 모양이다. 되돌리기 한 번에 함께 돌아가고, 원래 글이
/// 따라간 문단에는 아무것도 하지 않는다.
#[test]
fn a_new_paragraph_after_a_paste_follows_the_place() {
    for hwpx in [false, true] {
        let o = doc_with_blank(hwpx);
        for (at, page) in [(body(2, 7), false), (body(5, 0), false), (cell(3, 0, 2), false), (body(2, 7), true), (body(2, 3), false)] {
            let what = format!("hwpx={hwpx} {at:?} 쪽={page}");
            let mut e = open(&o);
            let own = look(&e, &at);
            let was = e.format_state(&at, &at).expect("값").chars;
            let (rich, ..) = copy(&mut e, &body(1, 0), &body(1, 7));
            let end = apply(&mut e, &[paste(&at, &rich)], &what).caret.pos;
            let pasted = state(&e);
            let enter = if page { EditCmd::PageBreak { at: end.clone(), on: true } } else { EditCmd::SplitParagraph { at: end.clone() } };
            let next = apply(&mut e, &[enter], &what).caret.pos;
            let mut below = moved(&end, 0);
            match below.cell.last_mut() {
                Some(step) => step.para += 1,
                None => below.para += 1,
            }
            assert_eq!(next, below, "{what}: 커서");
            assert_eq!(e.last_applied_for_test().len(), if len(&e, &next) == 0 { 2 } else { 1 }, "{what}: 한 일");
            assert_eq!(e.format_state(&next, &next).expect("값").chars, was, "{what}: 단추");
            let entered = state(&e);
            apply(&mut e, &[insert(&next, "새")], &what);
            assert_eq!(chars_of(&e, &next), own.0, "{what}: 친 글");
            undo(&mut e);
            // 단추로 정한 다음 글 모양은 그 위에 얹힌다.
            let props = CharProps { italic: Some(true), ..CharProps::default() };
            apply(&mut e, &[insert(&next, "가"), EditCmd::FormatChars { start: next.clone(), end: moved(&next, 1), props }], &what);
            assert_eq!(chars_of(&e, &next), own.0.replacen("false false", "false true", 1), "{what}: 다음 글 모양");
            undo(&mut e);
            assert_eq!(state(&open(&save(&mut e))), entered, "{what}: 저장본");
            undo(&mut e);
            assert_eq!(state(&e), pasted, "{what}: 되돌리기");
            redo(&mut e);
            assert_eq!(state(&e), entered, "{what}: 다시 하기");
            undo(&mut e);
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}");
        }
    }
}

/// 붙인 뒤 친 글을 지우거나 골라서 다시 쳐도, Enter로 나눈 문단을 도로 합치고 쳐도 붙이는 자리의 모양이다. 단추 값과 조합도 같다.
#[test]
fn typing_again_after_erasing_follows_the_place() {
    for hwpx in [false, true] {
        let o = doc_with_blank(hwpx);
        for at in [body(2, 3), body(2, 7), body(5, 0), cell(3, 0, 2)] {
            let what = format!("hwpx={hwpx} {at:?}");
            let mut e = open(&o);
            let (own, dressed) = (chars_of(&e, &at), chars_of(&e, &body(1, 0)));
            let (rich, ..) = copy(&mut e, &body(1, 0), &body(1, 7));
            let was = e.format_state(&at, &at).expect("값").chars;
            let end = apply(&mut e, &[paste(&at, &rich)], &what).caret.pos;
            let on = |i: u32| moved(&end, end.offset + i);
            let look_at = |e: &DocEngine, i: u32| chars_of(e, &on(i));
            let button = |e: &mut DocEngine| e.format_state(&end, &end).expect("값").chars;
            let pasted = state(&e);
            e.apply(&[insert(&on(0), "가")], 100).expect("치기");
            e.apply(&[insert(&on(1), "나")], 200).expect("치기");
            apply(&mut e, &[cut(&on(1), &on(2))], &what);
            apply(&mut e, &[cut(&on(0), &on(1))], &what);
            assert_eq!(button(&mut e), was, "{what}: 단추");
            e.compose(&end, "ㅎ").expect("조합");
            e.compose(&end, "한").expect("조합");
            assert_eq!(look_at(&e, 0), own, "{what}: 조합");
            e.apply(&[insert(&on(0), "한")], 300).expect("확정");
            e.apply(&[insert(&on(1), "글")], 400).expect("치기");
            assert_eq!([look_at(&e, 0), look_at(&e, 1)], [own.clone(), own.clone()], "{what}: 다시 친 글");
            // 친 글을 골라 덮어 친다.
            apply(&mut e, &[cut(&on(0), &on(2)), insert(&on(0), "새글")], &what);
            assert_eq!([look_at(&e, 0), look_at(&e, 1)], [own.clone(), own.clone()], "{what}: 덮어 친 글");
            // 골라서 서식까지 붙인 뒤에 치는 글도 그렇다.
            let over = apply(&mut e, &[cut(&on(0), &on(2)), paste(&end, &rich)], &what).caret.pos;
            apply(&mut e, &[insert(&over, "뒤")], &what);
            assert_eq!([chars_of(&e, &moved(&over, over.offset - 1)), chars_of(&e, &over)], [dressed.clone(), own.clone()], "{what}: 덮어 붙인 뒤");
            undo(&mut e);
            undo(&mut e);
            undo(&mut e);
            apply(&mut e, &[cut(&on(0), &on(2))], &what);
            // Enter를 치고 몇 자 쳤다가 다 지우고 합친다.
            let below = apply(&mut e, &[EditCmd::SplitParagraph { at: end.clone() }], &what).caret.pos;
            apply(&mut e, &[insert(&below, "아래")], &what);
            apply(&mut e, &[cut(&below, &moved(&below, 2))], &what);
            assert_eq!(apply(&mut e, &[EditCmd::JoinWithPrevious { at: below }], &what).caret.pos, end, "{what}: 합친 자리");
            assert_eq!(button(&mut e), was, "{what}: 합친 뒤 단추");
            apply(&mut e, &[insert(&end, "끝")], &what);
            assert_eq!([look_at(&e, 0), chars_of(&e, &moved(&end, end.offset - 1))], [own.clone(), dressed.clone()], "{what}: 합친 뒤");
            let out = save(&mut e);
            let done = state(&e);
            assert_eq!(state(&open(&out)), done, "{what}");
            // 친 글은 두 번 다 한 묶음이고 한 글자씩 이어 지운 것도 그렇다: 끝, 합치기, 지우기, 아래, Enter, 고른 것 지우기, 한글, 지우기 둘, 가나, 붙이기.
            for k in 0..10 {
                if k == 9 {
                    assert_eq!(state(&e), pasted, "{what}");
                }
                undo(&mut e);
            }
            assert!(e.undo(0).expect("되돌리기").is_none(), "{what}");
            assert!(save(&mut e) == o, "{what}");
            (0..10).for_each(|_| redo(&mut e));
            assert_eq!(state(&e), done, "{what}: 다시 하기");
        }
    }
}

/// 다른 데서 쓰다가 붙인 글 끝으로 돌아와 치는 글은 앞 글자의 모양이다(제목을 붙이고 본문을 쓴 뒤 제목을 늘린다). 붙인 글을 고쳤을 때도 그렇다.
#[test]
fn coming_back_to_a_paste_continues_it() {
    for hwpx in [false, true] {
        let mut e = open(&doc_with_blank(hwpx));
        let dressed = chars_of(&e, &body(1, 0));
        let (rich, ..) = copy(&mut e, &body(1, 0), &body(1, 7));
        let end = apply(&mut e, &[paste(&body(5, 0), &rich)], "붙이기").caret.pos;
        apply(&mut e, &[EditCmd::SplitParagraph { at: end.clone() }], "Enter");
        apply(&mut e, &[insert(&body(6, 0), "본문")], "치기");
        for _ in 0..2 {
            assert!(e.format_state(&end, &end).expect("값").chars_first.bold, "hwpx={hwpx}");
            apply(&mut e, &[insert(&end, "안")], "돌아와 치기");
            assert_eq!(chars_of(&e, &end), dressed, "hwpx={hwpx}");
            apply(&mut e, &[cut(&end, &moved(&end, end.offset + 1))], "지우기");
        }
        // 붙인 글의 끝 글자를 지우고 친다.
        let mut e = open(&doc_with_blank(hwpx));
        let end = apply(&mut e, &[paste(&body(5, 0), &rich.away())], "붙이기").caret.pos;
        let last = moved(&end, end.offset - 1);
        apply(&mut e, &[cut(&last, &end)], "붙인 글 지우기");
        apply(&mut e, &[insert(&last, "다")], "치기");
        assert_eq!(chars_of(&e, &last), chars_of(&e, &body(5, 0)), "hwpx={hwpx}");
    }
}

/// 붙인 글 끝에 각주를 넣고 번호 뒤에 이어 치는 글도 붙이는 자리의 모양이다. 번호의 모양은 그대로다.
#[test]
fn typing_behind_a_new_note_follows_the_place() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let at = body(2, 7);
        let (own, was) = (chars_of(&e, &at), e.format_state(&at, &at).expect("값").chars);
        let (rich, ..) = copy(&mut e, &body(1, 0), &body(1, 7));
        let end = apply(&mut e, &[paste(&at, &rich)], "붙이기").caret.pos;
        let first = moved(&end, end.offset - 1);
        let dressed = chars_of(&e, &body(1, 0));
        assert_ne!(dressed, own, "hwpx={hwpx}");
        let note = apply(&mut e, &[EditCmd::MakeNote { at: end.clone(), after: None }], "각주").caret.pos;
        apply(&mut e, &[insert(&note, "각주 글")], "각주 글");
        let control = note.cell[0].control;
        let number = |e: &DocEngine| {
            let q = para(e.core_for_test(), &end);
            // 번호는 붙인 글의 끝 글자 바로 다음 자리를 쓴다.
            let raw = q.char_offsets[first.offset as usize] + 1;
            q.char_shapes.iter().rfind(|r| r.start_pos <= raw).map(|r| r.char_shape_id)
        };
        let before = number(&e);
        let behind = |text: &str| EditCmd::InsertTextAfter { at: end.clone(), control, text: text.into() };
        for round in ["처음", "지운 뒤"] {
            let what = format!("hwpx={hwpx} {round}");
            assert_eq!(e.format_state(&end, &end).expect("값").chars, was, "{what}: 단추");
            e.compose_at(&end, Some(control), "ㄷ").expect("조합");
            assert_eq!(chars_of(&e, &end), own, "{what}: 조합");
            apply(&mut e, &[behind("뒤")], &what);
            assert_eq!([chars_of(&e, &end), chars_of(&e, &first)], [own.clone(), dressed.clone()], "{what}: 친 글");
            assert_eq!(number(&e), before, "{what}: 번호");
            assert_eq!(state(&open(&save(&mut e))), state(&e), "{what}: 저장본");
            apply(&mut e, &[cut(&end, &moved(&end, end.offset + 1))], &what);
        }
        while e.undo(0).expect("되돌리기").is_some() {}
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

/// `at`(각주 번호 `after`가 있으면 그 뒤)에 이어 칠 글의 단추 값, 조합하는 글의 모양, 넣은 글의 모양. 문서는 그대로 둔다.
fn next_typed(e: &mut DocEngine, at: &TextPos, after: Option<u32>, what: &str) -> (CharMix, [String; 2]) {
    let button = e.format_state(at, at).expect("값").chars;
    e.compose_at(at, after, "ㅎ").expect("조합");
    let composed = chars_of(e, at);
    let cmd = match after {
        Some(control) => EditCmd::InsertTextAfter { at: at.clone(), control, text: "글".into() },
        None => insert(at, "글"),
    };
    apply(e, &[cmd], what);
    let typed = chars_of(e, at);
    undo(e);
    (button, [composed, typed])
}

/// 제목을 붙이고 본문을 쓴 뒤, 제목 문단에 달린 것(머리말, 먼저 있던 각주, 표 칸, 글상자)을 고치고 제목 끝으로 돌아와 치는 글도 제목의 모양이다.
#[test]
fn coming_back_from_what_hangs_on_the_paragraph_continues_it() {
    type Pick = fn(&Control) -> bool;
    let mut wrong = Vec::new();
    for hwpx in [false, true] {
        let mut src = open(&doc(hwpx));
        let rich = copy(&mut src, &body(1, 0), &body(1, 7)).0.away();
        let cases: [(&str, Vec<u8>, Pick, bool); 4] = [
            ("머리말", wide_fixture(hwpx, 1, |_| {}), |c| matches!(c, Control::Header(_)), true),
            ("각주", wide_fixture(hwpx, 1, |_| {}), |c| matches!(c, Control::Footnote(_)), true),
            ("표 칸", doc(hwpx), |c| matches!(c, Control::Table(_)), false),
            ("글상자", box_fixture(hwpx, false), |c| matches!(c, Control::Shape(_)), false),
        ];
        for (name, o, pick, enter) in cases {
            let what = format!("hwpx={hwpx} {name}");
            let mut e = open(&o);
            let paras = &e.core_for_test().document().sections[0].paragraphs;
            let (para, control) = paras.iter().enumerate().find_map(|(p, x)| Some((p as u32, x.controls.iter().position(pick)? as u32))).expect(name);
            let inner = TextPos { cell: vec![CellStep { control, cell: 0, para: 0 }], ..body(para, 0) };
            let inner = moved(&inner, len(&e, &inner));
            let at = body(para, len(&e, &body(para, 0)));
            let end = apply(&mut e, &[paste(&at, &rich)], &what).caret.pos;
            let last = moved(&end, end.offset - 1);
            let title = (e.format_state(&last, &end).expect("값").chars, chars_of(&e, &last));
            let own = next_typed(&mut e, &end, None, &what);
            assert_ne!((&own.0, &own.1[1]), (&title.0, &title.1), "{what}: 붙인 바로 뒤");
            let below = body(para + 1, 0);
            if enter {
                apply(&mut e, &[EditCmd::SplitParagraph { at: end.clone() }], &what);
            }
            apply(&mut e, &[insert(&below, "본문")], &what);
            apply(&mut e, &[insert(&inner, "고침")], &what);
            let same = (title.0.clone(), [title.1.clone(), title.1.clone()]);
            let got = next_typed(&mut e, &end, None, &what);
            if got != same {
                wrong.push((what.clone(), got.0 == same.0, got.1[0] == same.1[0], got.1[1] == same.1[1]));
            }
            while e.undo(0).expect("되돌리기").is_some() {}
            assert!(save(&mut e) == o, "{what}");
        }
    }
    assert!(wrong.is_empty(), "(자리, 단추, 조합, 넣은 글) {wrong:?}");
}

/// 붙인 글 끝에 단 각주는 이어 쓰는 동안만 붙이는 자리의 모양을 지킨다. 본문을 쓴 뒤 그 각주를 다시 고치고 돌아오면 제목의 모양이다.
#[test]
fn coming_back_to_a_note_behind_a_paste_continues_it() {
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let mut e = open(&doc(hwpx));
        let at = body(2, 7);
        let own = (e.format_state(&at, &at).expect("값").chars, [chars_of(&e, &at), chars_of(&e, &at)]);
        let (rich, ..) = copy(&mut e, &body(1, 0), &body(1, 7));
        let end = apply(&mut e, &[paste(&at, &rich)], &what).caret.pos;
        let last = moved(&end, end.offset - 1);
        let title = (e.format_state(&last, &end).expect("값").chars, [chars_of(&e, &last), chars_of(&e, &last)]);
        assert_ne!(own, title, "{what}");
        let note = apply(&mut e, &[EditCmd::MakeNote { at: end.clone(), after: None }], &what).caret.pos;
        let behind = Some(note.cell[0].control);
        assert_eq!(next_typed(&mut e, &end, behind, &what), own, "{what}: 빈 각주에서 바로");
        e.apply(&[insert(&note, "각주")], 0).expect("각주 글");
        apply(&mut e, &[insert(&moved(&note, note.offset + 2), " 글")], &what);
        apply(&mut e, &[cut(&moved(&note, note.offset + 3), &moved(&note, note.offset + 4))], &what);
        assert_eq!(next_typed(&mut e, &end, behind, &what), own, "{what}: 각주를 쓰고 바로");
        // 번호 뒤에서 Enter(화면의 `behindNote`)를 치고 본문을 쓴다.
        let split = moved(&end, end.offset + 1);
        let enter = [
            EditCmd::InsertTextAfter { at: end.clone(), control: note.cell[0].control, text: " ".into() },
            EditCmd::SplitParagraph { at: split.clone() },
            cut(&end, &split),
            insert(&body(end.para + 1, 0), ""),
        ];
        apply(&mut e, &enter, &what);
        assert_eq!(next_typed(&mut e, &end, behind, &what), title, "{what}: Enter 뒤에 돌아와");
        apply(&mut e, &[insert(&body(end.para + 1, 0), "본문")], &what);
        assert_eq!(chars_of(&e, &body(end.para + 1, 0)), own.1[0], "{what}: 본문");
        assert_eq!(next_typed(&mut e, &end, behind, &what), title, "{what}: 본문을 쓰고 돌아와");
        apply(&mut e, &[insert(&note, "고친 ")], &what);
        assert_eq!(next_typed(&mut e, &end, behind, &what), title, "{what}: 각주를 다시 고치고");
    }
}

/// 붙인 바로 뒤에 조합하는 글도 붙이는 자리의 모양으로 보인다. 조합을 지우면 문서는 조합하기 전과 같다.
#[test]
fn composing_after_a_paste_shows_the_look_of_the_place() {
    for hwpx in [false, true] {
        let o = doc_with_blank(hwpx);
        let zone = dressed(&zone_fixture(hwpx), hwpx, "시험 글꼴", &[(0, true, 0)]);
        let e = open(&zone);
        let places = e.core_for_test().document().sections[0].paragraphs.iter().enumerate().flat_map(|(p, x)| {
            let inside = |c: &Control| matches!(c, Control::Header(_) | Control::Footnote(_));
            x.controls.iter().enumerate().filter(move |(_, c)| inside(c)).map(move |(c, _)| (p as u32, c as u32))
        });
        let places: Vec<TextPos> = places
            .map(|(para, control)| {
                let at = TextPos { section: 0, para, offset: 0, cell: vec![CellStep { control, cell: 0, para: 0 }] };
                moved(&at, len(&e, &at))
            })
            .collect();
        assert!(places.len() >= 2);
        let mut all: Vec<(&[u8], TextPos)> = [body(2, 3), body(2, 7), body(5, 0), cell(3, 0, 2), cell(3, 0, 1)].map(|at| (&o[..], at)).to_vec();
        all.extend(places.into_iter().map(|at| (&zone[..], at)));
        for (o, at) in all {
            let what = format!("hwpx={hwpx} {at:?}");
            let mut e = open(o);
            let (own, from) = (chars_of(&e, &at), if o == zone { body(0, 0) } else { body(1, 0) });
            let (rich, ..) = copy(&mut e, &from, &moved(&from, 2));
            let end = apply(&mut e, &[paste(&at, &rich)], &what).caret.pos;
            assert_ne!(chars_of(&e, &moved(&end, end.offset - 1)), own, "{what}");
            let runs = |e: &DocEngine| para(e.core_for_test(), &end).char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect::<Vec<_>>();
            let table = |e: &DocEngine| e.core_for_test().document().doc_info.char_shapes.len();
            let (pasted, was) = (state(&e), (runs(&e), table(&e)));
            let saved = save(&mut e);
            for text in ["ㅎ", "하", "한"] {
                e.compose(&end, text).expect("조합");
                assert_eq!((chars_of(&e, &end), table(&e)), (own.clone(), was.1), "{what}: {text}");
            }
            // 확정하지 않고 지운다.
            e.compose(&end, "").expect("지우기");
            assert_eq!((state(&e), (runs(&e), table(&e))), (pasted.clone(), was.clone()), "{what}: 지운 뒤");
            assert!(save(&mut e) == saved, "{what}: 지운 뒤 저장본");
            // 조합하다가 되돌리면 붙인 것이 되돌아간다.
            e.compose(&end, "가").expect("조합");
            undo(&mut e);
            assert!(save(&mut e) == o, "{what}: 되돌리기");
            redo(&mut e);
            e.compose(&end, "나").expect("조합");
            apply(&mut e, &[insert(&end, "나")], &what);
            assert_eq!(chars_of(&e, &end), own, "{what}: 확정한 글");
            undo(&mut e);
            assert_eq!(state(&e), pasted, "{what}");
        }
    }
}

// ---- 그릇마다 ----

/// 칸, 안쪽 표의 칸, 머리말(표 칸도), 각주(칸 안의 것도), 글상자에 붙이고 거기서 복사한다.
#[test]
fn it_works_in_cells_margins_notes_and_boxes() {
    type Is = fn(&Control) -> bool;
    let deep = |cells: &[(u32, u32, u32)], p: u32, offset: u32| TextPos {
        section: 0,
        para: p,
        offset,
        cell: cells.iter().map(|&(control, cell, para)| CellStep { control, cell, para }).collect(),
    };
    for hwpx in [false, true] {
        let docs: [(&str, u32, Vec<u8>, Is); 7] = [
            ("칸", 0, format_fixture_with(hwpx, true), |c| matches!(c, Control::Table(_))),
            ("머리말", 0, zone_fixture(hwpx), |c| matches!(c, Control::Header(_))),
            ("꼬리말", 0, zone_fixture(hwpx), |c| matches!(c, Control::Footer(_))),
            ("각주", 0, zone_fixture(hwpx), |c| matches!(c, Control::Footnote(_))),
            ("머리말 표", 0, margin_table_fixture(hwpx), |c| matches!(c, Control::Header(_))),
            ("칸의 각주", 1, cell_note_fixture(hwpx, false), |c| matches!(c, Control::Table(_))),
            ("글상자", 0, box_fixture(hwpx, false), |c| matches!(c, Control::Shape(_))),
        ];
        for (what, nth, o, is) in docs {
            let what = format!("{what} hwpx={hwpx}");
            let o = dressed(&o, hwpx, "시험 글꼴", &[(0, true, 1)]);
            let mut e = open(&o);
            let sec = &e.core_for_test().document().sections[0];
            let (p, c) = sec.paragraphs.iter().enumerate().find_map(|(p, x)| Some((p as u32, x.controls.iter().position(is)? as u32))).expect(&what);
            let mut at = deep(&[(c, nth, 0)], p, 0);
            let inside = paras_at(e.core_for_test(), &at).iter().enumerate().find_map(|(p, x)| {
                let c = x.controls.iter().position(|c| matches!(c, Control::Table(_) | Control::Footnote(_)))?;
                Some((p as u32, c as u32))
            });
            if let Some((p, c)) = inside {
                at.cell[0].para = p;
                at.cell.push(CellStep { control: c, cell: 0, para: 0 });
            }
            // 각주의 글은 번호와 빈칸 뒤에서 시작한다.
            let leaf = para(e.core_for_test(), &at);
            if let Some(n) = leaf.controls.iter().position(|c| matches!(c, Control::AutoNumber(_))) {
                at.offset = leaf.control_text_positions()[n] as u32 + 1;
            }
            let (head, own) = (len(&e, &body(0, 0)), look(&e, &at));
            let want = look(&e, &body(0, 0));
            assert!(want.0.contains("시험 글꼴 1") && want != own, "{what}: {want:?}");
            // 본문 두 문단(둘째는 처음 두 글자)을 그 글의 한 글자 뒤에.
            let next = (1..).find(|p| len(&e, &body(*p, 0)) > 2).unwrap();
            let (rich, t, _) = copy(&mut e, &body(0, 0), &body(0, head));
            let spot = moved(&at, at.offset + 1);
            let r = apply(&mut e, &[paste(&spot, &rich)], &what);
            assert_eq!(r.caret.pos, moved(&at, at.offset + 1 + head), "{what}");
            assert!(text(&e, &at).contains(&t), "{what}");
            assert_eq!([look(&e, &spot).0, look(&e, &spot).1], [want.0.clone(), own.1.clone()], "{what}");
            saved_and_undone(&mut e, &o, &what);
            let (rich, ..) = copy(&mut e, &body(0, 0), &body(next, 2));
            apply(&mut e, &[paste(&spot, &rich)], &format!("{what}: 여러 문단"));
            saved_and_undone(&mut e, &o, &format!("{what}: 여러 문단"));
            // 거기 것을 통째로 떠서 본문 문단 끝에: 각주의 번호는 글이 아니다.
            let n = len(&e, &at);
            let (rich, t, dropped) = copy(&mut e, &moved(&at, 0), &moved(&at, n));
            let plain: String = text(&e, &at).chars().skip(at.offset as usize).filter(|c| !matches!(c, '\u{15}'..='\u{17}')).collect();
            assert_eq!(t.trim(), plain.trim(), "{what}");
            assert_eq!(dropped, Dropped::default(), "{what}");
            apply(&mut e, &[paste(&body(0, head), &rich)], &format!("{what}: 거기서 뜨기"));
            assert_eq!(chars_of(&e, &body(0, head)), own.0, "{what}");
            saved_and_undone(&mut e, &o, &format!("{what}: 거기서 뜨기"));
        }
    }
}

/// 각주 번호 바로 뒤에서 붙이면 번호 뒤에 들어간다(여러 문단도, 문단 나눔으로 시작하는 것도).
#[test]
fn it_goes_behind_a_note_number() {
    for hwpx in [false, true] {
        let o = dressed(&zone_fixture(hwpx), hwpx, "시험 글꼴", &[(0, true, 1)]);
        let mut e = open(&o);
        let paras = &e.core_for_test().document().sections[0].paragraphs;
        let (p, n) = paras.iter().enumerate().find_map(|(p, x)| Some((p as u32, x.controls.iter().position(|c| matches!(c, Control::Footnote(_)))?))).unwrap();
        let at = body(p, paras[p as usize].control_text_positions()[n] as u32);
        let (head, old) = (len(&e, &body(0, 0)), text(&e, &at));
        let next = (1..).find(|q| len(&e, &body(*q, 0)) > 2).unwrap();
        let tail: String = old.chars().skip(at.offset as usize).collect();
        for (from, to) in [(body(0, 0), body(0, head)), (body(0, 1), body(next, 2)), (body(0, head), body(next, 2))] {
            let what = format!("hwpx={hwpx} {from:?}");
            let (rich, t, _) = copy(&mut e, &from, &to);
            let cmd = EditCmd::PasteRich { at: at.clone(), after: Some(n as u32), clip: 0, rich: Some(rich) };
            let r = apply(&mut e, &[cmd], &what);
            let q = &e.core_for_test().document().sections[0].paragraphs[p as usize];
            assert_eq!((q.controls.iter().position(|c| matches!(c, Control::Footnote(_))), q.control_text_positions()[n] as u32), (Some(n), at.offset), "{what}: 번호 자리");
            let end = r.caret.pos.clone();
            let got: Vec<String> = (p..=end.para).map(|q| text(&e, &body(q, 0))).collect();
            assert_eq!(got.join("\n"), format!("{}{t}{tail}", old.chars().take(at.offset as usize).collect::<String>()), "{what}");
            saved_and_undone(&mut e, &o, &what);
        }
    }
}

// ---- 빼는 것 ----

/// 표·그림·각주·필드 껍데기는 빼고 센다. 줄 나눔과 탭은 글과 함께 간다.
#[test]
fn objects_are_left_and_counted() {
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        // 링크 둘(칸 안의 것은 표와 함께 빠진다)과 메모, 표.
        let o = memo_link_fixture(hwpx);
        let mut e = open(&o);
        let paras = &e.core_for_test().document().sections[0].paragraphs;
        let web = paras.iter().position(|p| p.text.starts_with("웹")).unwrap() as u32;
        let last = web + 1;
        let (rich, t, dropped) = copy(&mut e, &body(0, 0), &body(web, 11));
        assert_eq!(dropped, Dropped { tables: 1, fields: 3, ..Dropped::default() }, "{what}");
        assert_eq!(t, e.text(&body(0, 0), &body(web, 11)).unwrap());
        assert!(t.starts_with("메모 둘과 링크\n") && t.ends_with("웹 주소와 파일 주소"), "{t}");
        let n = len(&e, &body(last, 0));
        apply(&mut e, &[paste(&body(last, n), &rich)], &what);
        assert_eq!(text(&e, &body(last, 0)), "마지막 문단메모 둘과 링크");
        saved_and_undone(&mut e, &o, &what);
        // 각주·미주: 구역 정의와 머리말은 세지 않는다.
        let mut e = open(&zone_fixture(hwpx));
        let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
        let n = len(&e, &body(last, 0));
        let (_, _, dropped) = copy(&mut e, &body(0, 0), &body(last, n));
        assert_eq!(dropped, Dropped { tables: 1, notes: 2, ..Dropped::default() }, "{what}");
        let mut e = open(&picture_fixture(hwpx));
        let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
        let n = len(&e, &body(last, 0));
        let (_, _, dropped) = copy(&mut e, &body(0, 0), &body(last, n));
        assert!(dropped.pictures > 0, "{what}: {dropped:?}");
        // 줄 나눔은 문단을 나누지 않는다.
        let o = doc_with_blank(hwpx);
        let mut e = open(&o);
        apply(&mut e, &[insert(&body(1, 2), "\n"), insert(&body(1, 5), "\t")], &what);
        let (want, lines) = (text(&e, &body(1, 0)), look(&e, &body(1, 2)));
        assert_eq!(want, "하나\n둘셋\t넷다섯");
        let o = save(&mut e);
        let mut e = open(&o);
        let (rich, t, _) = copy(&mut e, &body(1, 0), &body(1, 9));
        assert_eq!(t, want);
        apply(&mut e, &[paste(&body(5, 0), &rich)], &what);
        assert_eq!((text(&e, &body(5, 0)), look(&e, &body(5, 2))), (want, lines), "{what}");
        assert_eq!(text(&e, &body(6, 0)), "", "표 문단");
        saved_and_undone(&mut e, &o, &what);
    }
}

/// 문단 끝까지 고르면 그 끝에 달린 각주도 센다. 그 앞에서 멈추거나 다음 문단의 맨 앞까지만 고르면 세지 않는다.
#[test]
fn a_note_at_the_very_end_is_counted() {
    for hwpx in [false, true] {
        let what = format!("hwpx={hwpx}");
        let mut e = open(&doc(hwpx));
        let note = |at| EditCmd::MakeNote { at, after: None };
        for at in [body(1, 7), body(3, 7), body(2, 0)] {
            apply(&mut e, &[note(at)], &what);
        }
        let o = save(&mut e);
        let mut e = open(&o);
        let one = Dropped { notes: 1, ..Dropped::default() };
        for (from, to, want) in [
            (body(1, 0), body(1, 7), one),
            (body(1, 2), body(1, 7), one),
            (body(1, 0), body(1, 6), Dropped::default()),
            (body(1, 0), body(2, 0), one),
            (body(2, 0), body(3, 7), Dropped { notes: 2, ..one }),
            (body(2, 0), body(3, 6), one),
        ] {
            let (rich, t, dropped) = copy(&mut e, &from, &to);
            assert_eq!(dropped, want, "{what} {from:?} {to:?}");
            assert!(!t.contains(|c: char| c.is_control() && c != '\n'), "{what}: {t:?}");
            apply(&mut e, &[paste(&body(4, 5), &rich)], &what);
            saved_and_undone(&mut e, &o, &what);
        }
    }
}

// ---- 다른 문서로 ----

/// 다른 문서에 붙이면 모양의 값이 같고, 그 문서에 없는 것만 빼고 이름을 댄다. 옮기지 않은 문단 모양은 뺐다고 하지 않는다.
#[test]
fn another_document_gets_the_look_and_names_what_it_lacks() {
    for hwpx in [false, true] {
        let mut from = open(&doc(hwpx));
        let want = look(&from, &body(1, 0));
        let (rich, ..) = copy(&mut from, &body(1, 0), &body(3, 7));
        let (part, ..) = copy(&mut from, &body(1, 1), &body(1, 3));
        drop(from);
        // 같은 글꼴·글머리표·탭을 가진 문서.
        let o = dressed(&format_fixture_with(hwpx, true), hwpx, "시험 글꼴", &[(5, true, 1)]);
        let mut e = open(&o);
        let r = apply(&mut e, &[paste(&body(2, 7), &rich.away()), insert(&body(4, 7), "")], "다른 문서");
        assert_eq!(r.left_out, vec![], "hwpx={hwpx}");
        assert_eq!(chars_of(&e, &body(2, 7)), want.0, "hwpx={hwpx}");
        assert!(paras_of(&e, &body(4, 0)).contains("번호"), "hwpx={hwpx}");
        saved_and_undone(&mut e, &o, "다른 문서");
        // 아무것도 없는 문서.
        let o = format_fixture_with(hwpx, false);
        let mut e = open(&o);
        let r = apply(&mut e, &[paste(&body(2, 3), &part.away())], "없는 문서");
        let border = |l: &LeftOut| matches!(l, LeftOut::Border);
        assert!(r.left_out.iter().all(|l| matches!(l, LeftOut::Font(_)) || border(l)) && r.left_out.len() == 8, "{:?}", r.left_out);
        assert!(chars_of(&e, &body(2, 3)).contains("1300 true"), "hwpx={hwpx}");
        saved_and_undone(&mut e, &o, "없는 문서");
        let r = apply(&mut e, &[paste(&body(2, 7), &rich.away())], "없는 문서");
        assert!(r.left_out.contains(&LeftOut::Tabs) && r.left_out.iter().any(|l| matches!(l, LeftOut::Head)), "{:?}", r.left_out);
        saved_and_undone(&mut e, &o, "없는 문서");
    }
}

// ---- 거절 ----

/// 기억한 것이 없거나, 자리가 틀리거나, 잠긴 곳이거나, 하다가 실패하면 문서를 바꾸지 않는다.
#[test]
fn refusals_leave_the_document_alone() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let (rich, ..) = copy(&mut e, &body(1, 2), &body(3, 7));
        let none = EditCmd::PasteRich { at: body(2, 0), after: None, clip: 1, rich: None };
        assert_eq!(code(e.apply(&[none], 0)), ErrorCode::BadArgs);
        assert_eq!(code(e.apply(&[paste(&body(2, 99), &rich)], 0)), ErrorCode::BadPosition);
        assert_eq!(code(e.copy_rich(&body(2, 0), &body(99, 0))), ErrorCode::BadPosition);
        assert!(e.copy_rich(&body(2, 3), &body(2, 3)).unwrap().is_none(), "빈 글");
        let before = state(&e);
        // 지우기, 나누기 둘, 넣기 셋, 문단 모양과 글자 모양 몇, 끝 커서 가운데 어디서 실패해도.
        let cmds = [cut(&body(2, 1), &body(4, 2)), paste(&body(2, 1), &rich)];
        for n in 0..20 {
            e.fail_after_for_test(n);
            match e.apply(&cmds, 0) {
                Err(x) => assert_eq!(x.code, ErrorCode::EditFailed),
                Ok(_) => {
                    assert!(n >= 8, "{n}번 뒤에 다 되었다");
                    undo(&mut e);
                    break;
                }
            }
            assert_eq!(state(&e), before, "{n}번 뒤 실패");
            assert!(n < 19);
        }
        assert!(save(&mut e) == o, "hwpx={hwpx}");
        // 잠긴 문단.
        let o = locked_format_fixture(hwpx);
        let mut e = open(&o);
        let (rich, ..) = copy(&mut e, &body(1, 0), &body(2, 2));
        let before = state(&e);
        for at in [body(1, 0), body(3, 1)] {
            assert_eq!(code(e.apply(&[paste(&at, &rich)], 0)), ErrorCode::PartLocked);
        }
        assert_eq!((state(&e), e.revision()), (before, 0));
        // 잠긴 문단의 글도 열린 문단에는 붙는다.
        apply(&mut e, &[paste(&body(2, 1), &rich)], "열린 문단");
        saved_and_undone(&mut e, &o, "열린 문단");
    }
    // 잠긴 칸.
    let o = inner_hwp_fixture();
    let mut e = open(&o);
    e.set_capture_options_for_test(CaptureOptions { inner: true, ..CaptureOptions::OFF });
    let at = |cell, offset| TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell, para: 0 }] };
    let n = len(&e, &at(3, 0));
    let (rich, ..) = copy(&mut e, &at(3, 0), &at(3, n));
    assert_eq!(code(e.apply(&[paste(&at(3, 0), &rich)], 0)), ErrorCode::PartLocked);
    apply(&mut e, &[paste(&at(1, 1), &rich)], "열린 칸");
    saved_and_undone(&mut e, &o, "열린 칸");
}

// ---- 많은 문단 ----

/// 한 칸에 문단 300개를 붙여도 되돌리기 한 번이다(조각을 나눠 쓰는 길, `engine/hold.rs`).
#[test]
fn many_paragraphs_in_a_cell_are_undone_at_once() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let right = ParaProps { align: Some(Align::Right), ..ParaProps::default() };
        let mut cmds = Vec::new();
        for k in 0..300 {
            cmds.push(insert(&body(2 + k, 0), "글 "));
            cmds.push(EditCmd::SplitParagraph { at: body(2 + k, 2) });
            if k % 2 == 0 {
                cmds.push(EditCmd::FormatParas { start: body(2 + k, 0), end: body(2 + k, 0), props: right.clone() });
            }
        }
        apply(&mut e, &cmds, "늘리기");
        let (rich, t, _) = copy(&mut e, &body(2, 0), &body(301, 2));
        assert_eq!(t.lines().count(), 300);
        undo(&mut e);
        for at in [cell(2, 0, 1), body(4, 2)] {
            let r = apply(&mut e, &[paste(&at, &rich)], "붙이기");
            let nth = |k: u32| if at.cell.is_empty() { body(at.para + k, 0) } else { cell(2, k, 0) };
            assert_eq!(r.caret.pos, moved(&nth(299), 2));
            assert!(paras_of(&e, &nth(2)).starts_with("Right") && !paras_of(&e, &nth(1)).starts_with("Right"), "hwpx={hwpx}");
            saved_and_undone(&mut e, &o, "많은 문단");
        }
    }
}

// ---- 명령(`doc_copy_rich` → `doc_edit`) ----

/// 화면이 부르는 길: 같은 문서, 다른 문서, 닫은 문서의 것도 붙인다. 마지막에 복사한 것만 붙고, 다시 하기는 기억에 기대지 않는다.
#[test]
fn the_screen_copies_and_pastes_across_documents() {
    use bitgeul_core::commands::{dispatch, Core};
    use serde_json::{json, Value};
    let dir = std::env::temp_dir().join(format!("bitgeul-rich-paste-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.hwp"), doc(false)).unwrap();
    std::fs::write(dir.join("b.hwpx"), doc_with_blank(true)).unwrap();
    std::fs::write(dir.join("c.md"), "글 하나\n\n글 둘\n").unwrap();
    std::fs::write(dir.join("d.odt"), odt_sample()).unwrap();
    let core = Core::with_fixture_root(dir.clone());
    let open = |f: &str| {
        let sum = dispatch(&core, "doc_open_path", json!({ "path": f })).unwrap();
        let id = sum["docId"].as_str().unwrap().to_string();
        core.docs.wait_settled(&id, std::time::Duration::from_secs(20)).unwrap();
        id
    };
    let (a, b, md, odt) = (open("a.hwp"), open("b.hwpx"), open("c.md"), open("d.odt"));
    let pos = |p: u32, o: u32| json!({ "section": 0, "para": p, "offset": o, "cell": [] });
    let copy = |id: &str, revision: u64, to: Value| {
        dispatch(&core, "doc_copy_rich", json!({ "docId": id, "revision": revision, "from": pos(1, 0), "to": to }))
    };
    let paste = |id: &str, at: Value, clip: &Value| {
        dispatch(&core, "doc_edit", json!({ "docId": id, "cmds": [{ "kind": "PasteRich", "at": at, "clip": clip }] }))
    };
    let bold = |id: &str, p: u32| {
        let v = dispatch(&core, "doc_format", json!({ "docId": id, "start": pos(p, 0), "end": pos(p, 0) })).unwrap();
        (v["chars"]["bold"].as_bool().unwrap(), v["paras"]["align"].as_str().unwrap().to_string())
    };
    assert_eq!(paste(&a, pos(2, 0), &json!(0)).unwrap_err().code, ErrorCode::BadArgs, "뜬 것이 없다");
    let one = copy(&a, 0, pos(1, 7)).unwrap();
    assert_eq!(one["text"], "하나둘셋넷다섯");
    assert_eq!(one["dropped"], json!({ "tables": 0, "pictures": 0, "notes": 0, "fields": 0, "others": 0 }));
    // 같은 문서.
    let r = paste(&a, pos(2, 0), &one["clip"]).unwrap();
    assert_eq!((r["revision"].as_u64(), bold(&a, 2).0), (Some(1), true));
    // 뜬 뒤에 고쳐졌으면 뜨지 않고, 앞에 뜬 것도 버린다.
    assert!(copy(&a, 0, pos(1, 7)).unwrap().is_null());
    assert_eq!(paste(&a, pos(2, 0), &one["clip"]).unwrap_err().code, ErrorCode::BadArgs, "낡은 번호");
    let two = copy(&a, 1, pos(2, 0)).unwrap();
    assert_ne!(one["clip"], two["clip"]);
    assert_eq!(copy(&a, 1, pos(99, 0)).unwrap_err().code, ErrorCode::BadPosition);
    assert_eq!(paste(&a, pos(2, 0), &two["clip"]).unwrap_err().code, ErrorCode::BadArgs, "뜨지 못했다");
    // 다른 문서, 복사한 문서를 닫은 뒤.
    let three = copy(&a, 1, pos(1, 7)).unwrap();
    dispatch(&core, "doc_close", json!({ "docId": a })).unwrap();
    paste(&b, pos(5, 0), &three["clip"]).unwrap();
    assert_eq!(bold(&b, 5), (true, "center".into()));
    // 새로 복사한 뒤의 다시 하기.
    dispatch(&core, "doc_undo", json!({ "docId": b })).unwrap();
    assert_eq!(bold(&b, 5).1, "justify");
    let four = copy(&b, 2, pos(3, 1)).unwrap();
    assert!(four["clip"].is_u64());
    dispatch(&core, "doc_redo", json!({ "docId": b })).unwrap();
    assert_eq!(bold(&b, 5), (true, "center".into()));
    // 마크다운·odt.
    for (id, no) in [(&md, ErrorCode::MdEditUnsupported), (&odt, ErrorCode::OdtEditUnsupported)] {
        assert_eq!(paste(id, pos(1, 0), &four["clip"]).unwrap_err().code, no);
        assert!(dispatch(&core, "doc_copy_rich", json!({ "docId": id, "revision": 0, "from": pos(0, 0), "to": pos(0, 1) })).unwrap().is_null());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
