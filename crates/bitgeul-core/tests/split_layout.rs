//! 문단을 나누거나 되돌린 뒤의 줄 배치: 글자처럼 놓인 표의 높이와 그 표가 놓인 줄, 뒤 문단의 자리, 새 문단의 줄.
//! `cargo test -p bitgeul-core --all-features --test split_layout`
//!
//! 글과 표시의 자리, 저장 바이트는 `split_inline.rs`가 본다. 여기서는 그때 보이지 않는 것, 곧 모형의 줄 배치가 저장본을 막 연 것과 같은지와
//! 모두 되돌린 뒤 처음 값으로 돌아오는지를 본다. rhwp는 칸이 자란 만큼 글자처럼 놓인 표의 높이를 배치 끝에서 맞추는데, 그 배치 안에서
//! 고친 문단을 표시해 둔 때만 한다. 구역을 통째로 다시 조판하면(`refresh_section_native`) 그 표시가 지워진다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, CharProps, EditCmd, ErrorCode, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{clear_synth_lines, edit_fixture, inline_table, paragraph_of, png_bytes, put_mark, EditFixture};
use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::model::control::{Bookmark, Control, IndexMark, PageNumberPos};
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

/// 표 칸 2(둘째 줄 왼쪽)의 문단 `para`.
fn cell(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 2, para }] }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn split(at: TextPos) -> EditCmd {
    EditCmd::SplitParagraph { at }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let bytes = snap.merged().expect("병합");
    snap.check(&bytes).expect("검증");
    bytes
}

fn export(core: &DocumentCore, hwpx: bool) -> Vec<u8> {
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 글자를 차지하지 않는 표시. 앞의 둘은 제 글을 따라가고 뒤의 하나는 앞 문단에 남는다.
fn mark(kind: char) -> Control {
    match kind {
        '책' => Control::Bookmark(Bookmark { name: "표시".into() }),
        '찾' => Control::IndexMark(IndexMark { first_key: "낱말".into(), second_key: String::new() }),
        '번' => Control::PageNumberPos(PageNumberPos { position: 5, dash_char: '-', ..PageNumberPos::default() }),
        _ => unreachable!("{kind}"),
    }
}

/// 줄 하나: (세로 자리, 줄 높이, 글자 높이, 기준선).
type Line = (i32, i32, i32, i32);

fn lines(p: &Paragraph) -> Vec<Line> {
    p.line_segs.iter().map(|l| (l.vertical_pos, l.line_height, l.text_height, l.baseline_distance)).collect()
}

/// 표의 높이, 표가 놓인 문단과 그 뒤 문단들의 줄, 칸 2의 문단들의 줄.
type Frame = (u32, Vec<Vec<Line>>, Vec<Vec<Line>>);

fn frame(e: &DocEngine) -> Frame {
    let paras = &e.core_for_test().document().sections[0].paragraphs;
    let Control::Table(t) = &paras[1].controls[0] else { panic!("표") };
    (t.common.height, paras[1..].iter().map(lines).collect(), t.cells[2].paragraphs.iter().map(lines).collect())
}

/// 칸 2에 "가나다라"가 한 줄로 있고 표가 글자처럼 놓인 문서. `dress`로 칸에 무엇을 놓는다.
fn table_doc(hwpx: bool, dress: impl Fn(&mut DocumentCore)) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).expect("열기");
    core.delete_text_in_cell_by_path(0, 1, &[(0, 2, 0)], 0, 2).expect("비우기");
    core.insert_text_in_cell_by_path(0, 1, &[(0, 2, 0)], 0, "가나다라").expect("칸 글");
    dress(&mut core);
    clear_synth_lines(&mut core);
    inline_table(&export(&core, hwpx), hwpx)
}

/// `steps`를 하나씩 하면서 줄 배치가 저장본을 막 연 것과 같은지 보고, 모두 되돌리면 처음 배치와 받은 바이트로, 다시 하면 같은 배치로
/// 가는지 본다. 다 한 뒤의 배치를 돌려준다.
fn there_and_back(o: &[u8], steps: &[EditCmd], what: &str) -> Frame {
    let mut e = open(o);
    let mut seen = vec![frame(&e)];
    for (i, cmd) in steps.iter().enumerate() {
        // 묶이지 않게 시각을 벌린다.
        e.apply(std::slice::from_ref(cmd), 10_000 * i as u64).unwrap_or_else(|x| panic!("{what} {i}: {x:?}"));
        let now = frame(&e);
        assert_eq!(frame(&open(&save(&mut e))).0, now.0, "{what} {i}: 저장본의 표 높이");
        seen.push(now);
    }
    for round in 0..2 {
        for i in (0..steps.len()).rev() {
            e.undo(1_000_000).expect("되돌리기").expect("되돌릴 것");
            assert_eq!(frame(&e), seen[i], "{what}: {i}까지 되돌린 배치({round})");
        }
        assert!(save(&mut e) == o, "{what}: 되돌린 저장본은 받은 바이트({round})");
        for (i, want) in seen.iter().enumerate().skip(1) {
            e.redo(2_000_000).expect("다시 하기").expect("다시 할 것");
            assert_eq!(&frame(&e), want, "{what}: {i}까지 다시 한 배치({round})");
        }
    }
    seen.pop().expect("마지막")
}

/// 글자처럼 놓인 표의 칸에서 표시 앞에 Enter를 치면 표가 표시 없는 칸과 똑같이 자라고, 되돌리면 처음 높이로 돌아온다.
#[test]
fn an_inline_table_grows_and_shrinks_with_a_marked_cell() {
    for x in [false, true] {
        let steps = [split(cell(0, 1)), split(cell(1, 1)), insert(cell(2, 0), "새")];
        let was = frame(&open(&table_doc(x, |_| ())));
        let one = there_and_back(&table_doc(x, |_| ()), &steps[..1], &format!("표시 없음 hwpx {x} 한 번"));
        let plain = there_and_back(&table_doc(x, |_| ()), &steps, &format!("표시 없음 hwpx {x}"));
        assert!(was.0 < one.0 && one.0 < plain.0, "hwpx {x}: 줄이 늘면 표가 자란다 {} {} {}", was.0, one.0, plain.0);
        for marks in [&[('책', 3)][..], &[('찾', 4)], &[('번', 2)], &[('책', 2), ('번', 3), ('찾', 4)]] {
            let what = format!("{marks:?} hwpx {x}");
            let o = table_doc(x, |core| marks.iter().for_each(|&(k, at)| put_mark(core, &cell(0, at), mark(k))));
            assert_eq!(there_and_back(&o, &steps[..1], &format!("{what} 한 번")), one, "{what}: 표시가 없는 칸과 같다");
            assert_eq!(there_and_back(&o, &steps, &what), plain, "{what}: 이어 나눈 뒤");
        }
    }
}

/// 글자처럼 놓인 표에 적힌 높이와 그 줄이 rhwp가 재는 값보다 `by`만큼 큰 문서. 한/글이 적은 높이는 반올림만큼 다를 수 있다.
fn taller(o: &[u8], hwpx: bool, by: u32) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(o).expect("열기");
    let sec = &mut core.document_mut().sections[0];
    sec.raw_stream = None;
    let p = &mut sec.paragraphs[1];
    let Control::Table(t) = &mut p.controls[0] else { panic!("표") };
    t.common.height += by;
    if let Some(raw) = t.raw_ctrl_data.get_mut(16..20) {
        raw.copy_from_slice(&t.common.height.to_le_bytes());
    }
    let l = &mut p.line_segs[0];
    (l.line_height, l.text_height) = (l.line_height + by as i32, l.text_height + by as i32);
    sec.paragraphs[2..].iter_mut().flat_map(|q| &mut q.line_segs).for_each(|l| l.vertical_pos += by as i32);
    export(&core, hwpx)
}

/// 받은 표 높이가 rhwp가 잰 값과 조금 달라도, 칸을 고쳐 표가 자란 것을 되돌리면 잰 값이 아니라 받은 값으로 돌아온다. 받은 높이가 잰
/// 값보다 작은 문서는 되돌리기와 상관없이 rhwp가 내보낼 때 높이를 키우므로(`grown_table_heights`) 여기서 보지 않는다.
#[test]
fn a_table_height_off_by_rounding_returns_exactly() {
    for x in [false, true] {
        let plain = table_doc(x, |_| ());
        let o = taller(&plain, x, 3);
        let was = frame(&open(&o));
        assert_eq!(was.0, frame(&open(&plain)).0 + 3, "hwpx {x}: 시험 문서");
        let long = "가나다라마바사아자차".repeat(12);
        let note = EditCmd::MakeNote { at: cell(0, 1), after: None };
        for (name, steps) in [
            ("Enter", vec![split(cell(0, 1)), split(cell(1, 1))]),
            ("긴 글", vec![insert(cell(0, 0), &long)]),
            ("긴 글과 각주", vec![insert(cell(0, 0), &long), note]),
        ] {
            let now = there_and_back(&o, &steps, &format!("{name} hwpx {x}"));
            assert!(now.0 > was.0 + 100, "{name} hwpx {x}: 표가 자란다");
        }

        // 조합하던 긴 글을 지운 때와, 요청이 중간에 실패해 앞 명령을 되돌린 때도 같다.
        let mut e = open(&o);
        e.compose(&cell(0, 0), &long).expect("조합");
        let grown = frame(&e).0;
        assert!(grown > was.0 + 100, "hwpx {x}: 조합하는 동안 표가 자란다");
        e.compose(&cell(0, 0), &long.repeat(2)).expect("이어 조합");
        assert!(frame(&e).0 > grown, "hwpx {x}: 이어 조합하면 더 자란다");
        e.compose(&cell(0, 0), "").expect("조합 취소");
        assert_eq!(frame(&e), was, "hwpx {x}: 조합을 지운 배치");
        e.compose(&cell(0, 0), &long).expect("조합");
        assert!(e.clear_composition().expect("비우기"));
        assert_eq!(frame(&e), was, "hwpx {x}: 조합 칸을 비운 배치");
        e.apply(&[split(cell(0, 1)), insert(cell(9, 0), "없는 자리")], 0).expect_err("둘째 명령의 자리가 없다");
        assert_eq!(frame(&e), was, "hwpx {x}: 실패한 요청 뒤의 배치");
        assert!(save(&mut e) == o, "hwpx {x}: 받은 바이트");
    }
}

/// 링크 안이나 빈 누름틀로 끝나는 문단의 끝에서 나눈 것은 문단을 통째로 되살려 되돌린다. 그때도 표가 줄어든다. 누름틀의 값 가운데는
/// 나누지 않는다.
#[test]
fn an_inline_table_shrinks_back_after_a_split_inside_a_field() {
    for x in [false, true] {
        let slot_at = |core: &mut DocumentCore, at| {
            core.insert_click_here_field_at_by_path(0, 1, &[(0, 2, 0)], at, "안내", "", "틀", true).expect("누름틀");
        };
        let value = table_doc(x, |core| {
            slot_at(core, 2);
            core.insert_text_in_cell_by_path(0, 1, &[(0, 2, 0)], 2, "마바사").expect("누름틀 글");
        });
        let mut e = open(&value);
        let was = frame(&e);
        assert_eq!(e.apply(&[split(cell(0, 3))], 0).expect_err("값 가운데").code, ErrorCode::PartLocked);
        assert_eq!(frame(&e), was, "hwpx {x}: 거절하면 그대로다");
        let empty = table_doc(x, |core| slot_at(core, 4));
        let link = table_doc(x, |core| {
            let at = HyperlinkTarget { section: 0, para: 1, cell_path: vec![(0, 2, 0)] };
            core.insert_hyperlink_native(&at, 1, 4, "https://example.com/").expect("링크");
        });
        // 커서 자리에 각주와 책갈피가 이 차례로 있어도 통째로 되살린다.
        let note = table_doc(x, |core| {
            core.insert_footnote_by_path_native(0, 1, &[(0, 2, 0)], 2).expect("각주");
            put_mark(core, &cell(0, 2), mark('책'));
        });
        for (what, o, at) in [("빈 누름틀", empty, 4), ("링크", link, 2), ("각주와 책갈피", note, 2)] {
            let p = open(&o);
            let field = paragraph_of(p.core_for_test(), &cell(0, 0));
            assert!(!field.controls.is_empty(), "{what} hwpx {x}: 시험 문서");
            let was = frame(&p).0;
            let now = there_and_back(&o, &[split(cell(0, at)), insert(cell(1, 0), "새")], &format!("{what} hwpx {x}")).0;
            assert!(now > was, "{what} hwpx {x}: 줄이 늘면 표가 자란다 {was} {now}");
        }
    }
}

/// 합치기를 되돌리면 표시가 든 문단을 다시 나눈다. 그때도 표가 처음 높이로 자란다.
#[test]
fn an_inline_table_grows_back_when_a_join_is_undone() {
    for x in [false, true] {
        let o = table_doc(x, |core| {
            core.split_paragraph_in_cell_by_path(0, 1, &[(0, 2, 0)], 2, None).expect("나누기");
            put_mark(core, &cell(1, 1), mark('책'));
        });
        let was = frame(&open(&o)).0;
        let now = there_and_back(&o, &[EditCmd::JoinWithPrevious { at: cell(1, 0) }], &format!("합치기 hwpx {x}")).0;
        assert!(now < was, "hwpx {x}: 줄이 줄면 표도 준다 {was} {now}");
    }
}

/// 한 요청에 꾸밈이나 크기가 나누기와 섞여 있어도 하나씩 한 것과 배치가 같고, 되돌리면 처음 배치와 받은 바이트다. 꾸밈은 구역을 통째로
/// 다시 조판하므로 나누기가 남긴 표시를 지우고, 되돌리기는 그 차례가 거꾸로다.
#[test]
fn looks_and_splits_in_one_request_are_laid_as_one_by_one() {
    let look = |a: TextPos, b: TextPos, props: CharProps| EditCmd::FormatChars { start: a, end: b, props };
    let shade = || CharProps { shade: Some("#ffff00".into()), ..CharProps::default() };
    let big = || CharProps { size: Some(3000), ..shade() };
    for x in [false, true] {
        let o = table_doc(x, |_| ());
        for (what, cmds) in [
            ("칠하고 나누기", vec![look(cell(0, 0), cell(0, 4), shade()), split(cell(0, 2))]),
            ("나누고 칠하기", vec![split(cell(0, 2)), look(cell(0, 0), cell(1, 2), shade())]),
            ("나누고 칠하고 또 나누기", vec![split(cell(0, 2)), look(cell(1, 0), cell(1, 2), shade()), split(cell(1, 1)), insert(cell(2, 0), "새")]),
            ("키우며 칠하고 나누기", vec![look(cell(0, 0), cell(0, 2), big()), split(cell(0, 2)), look(cell(1, 0), cell(1, 2), big())]),
            ("표 뒤 문단까지", vec![split(cell(0, 2)), look(body(2, 0), body(2, 1), big()), split(cell(1, 1)), look(cell(0, 0), cell(0, 2), shade())]),
        ] {
            let what = format!("{what} hwpx {x}");
            let (mut once, mut each) = (open(&o), open(&o));
            let was = frame(&once);
            for (i, cmd) in cmds.iter().enumerate() {
                each.apply(std::slice::from_ref(cmd), 10_000 * i as u64).unwrap_or_else(|e| panic!("{what} {i}: {e:?}"));
            }
            once.apply(&cmds, 0).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            let now = frame(&once);
            assert_eq!(now, frame(&each), "{what}: 하나씩 한 배치");
            assert_eq!(frame(&open(&save(&mut once))).0, now.0, "{what}: 저장본의 표 높이");
            for round in 0..2 {
                once.undo(1_000_000).expect("되돌리기").expect("되돌릴 것");
                assert_eq!(frame(&once), was, "{what}: 되돌린 배치({round})");
                assert!(save(&mut once) == o, "{what}: 되돌린 저장본은 받은 바이트({round})");
                once.redo(2_000_000).expect("다시 하기").expect("다시 할 것");
                assert_eq!(frame(&once), now, "{what}: 다시 한 배치({round})");
            }
        }
    }
}

/// 칸의 모양을 바꾸거나 그림을 넣고 지울 때도 표의 높이가 따라오고 되돌아온다(구역을 다시 조판하는 다른 길들).
#[test]
fn other_cell_edits_keep_the_height_too() {
    for x in [false, true] {
        let size = |size: u32| CharProps { size: Some(size), ..CharProps::default() };
        let two = table_doc(x, |core| {
            core.split_paragraph_in_cell_by_path(0, 1, &[(0, 2, 0)], 2, None).expect("나누기");
        });
        let big = EditCmd::FormatChars { start: cell(0, 0), end: cell(1, 2), props: size(3000) };
        let was = frame(&open(&two)).0;
        let now = there_and_back(&two, &[big], &format!("크게 hwpx {x}")).0;
        assert!(now > was, "hwpx {x}: 글자가 커지면 표가 자란다 {was} {now}");

        // 그림을 넣고 지울 때는 rhwp가 스스로 구역을 다시 조판하고 표의 높이도 달리 맞춘다. 그래도 되돌리면 처음 배치다.
        let mut e = open(&two);
        let name = e.put_picture(png_bytes(30, 20)).expect("그림").name;
        let pic = EditCmd::InsertPicture { at: cell(0, 1), name, width: Some(6000), height: Some(6000), placement: Placement::Inline };
        let target = PicRef { section: 0, para: 1, control: 0, cell: vec![CellStep { control: 0, cell: 2, para: 0 }] };
        let was = frame(&e);
        e.apply(&[pic], 0).expect("그림 넣기");
        let with = save(&mut e);
        let mut d = open(&with);
        let held = frame(&d);
        d.apply(&[EditCmd::DeletePicture { target }], 0).expect("그림 지우기");
        save(&mut d);
        for (e, o, want) in [(&mut e, &two, was), (&mut d, &with, held)] {
            e.undo(1_000_000).expect("되돌리기").expect("되돌릴 것");
            assert_eq!(frame(e), want, "그림 hwpx {x}: 되돌린 배치");
            assert!(save(e) == *o, "그림 hwpx {x}: 되돌린 저장본은 받은 바이트");
        }

        // 첫 문단은 크기가 바뀌고 둘째는 색만 바뀌는 서식 붙이기: 줄이 바뀌는 일과 바뀌지 않는 일이 한 명령에 섞인다.
        let mut e = open(&two);
        let red = CharProps { size: Some(3000), color: Some("#ff0000".into()), ..CharProps::default() };
        e.apply(&[EditCmd::FormatChars { start: cell(1, 0), end: cell(1, 1), props: red }], 0).expect("빨갛게");
        e.apply(&[EditCmd::FormatChars { start: cell(1, 1), end: cell(1, 2), props: size(3000) }], 0).expect("크게");
        let o = save(&mut e);
        let brush = open(&o).copy_format(&cell(1, 0), &cell(1, 0)).expect("뜨기");
        let paste = EditCmd::PasteFormat { start: cell(0, 0), end: cell(1, 2), brush: Some(brush) };
        let was = frame(&open(&o)).0;
        let now = there_and_back(&o, &[paste], &format!("서식 붙이기 hwpx {x}")).0;
        assert!(now > was, "hwpx {x}: 서식을 붙여 글자가 커져도 표가 자란다 {was} {now}");
    }
}

/// 서식까지 붙인 글이 줄을 늘리거나 높여도 표가 자라고(색만 다르면 글만 넣은 것과 똑같이), 되돌리면 돌아온다. 색은 줄을 바꾸지 않으므로 모양을
/// 입히는 일이 표의 높이를 맞추지 않는다. 붙인 바로 뒤에 치는 글과 Enter(붙이는 자리의 모양을 따로 입힌다)도 같다.
#[test]
fn a_paste_with_looks_grows_the_table_as_plain_text_does() {
    for x in [false, true] {
        let long = "줄을 넘기는 긴 글 ".repeat(12);
        let n = long.chars().count() as u32;
        let red = |start, end| EditCmd::FormatChars { start, end, props: CharProps { color: Some("#ff0000".into()), ..CharProps::default() } };
        let mut e = open(&table_doc(x, |_| ()));
        e.apply(&[insert(body(0, 0), &long), split(body(0, n)), insert(body(1, 0), &long), split(body(1, n))], 0).expect("글");
        e.apply(&[red(body(0, 0), body(0, n)), red(body(1, 3), body(1, 9))], 0).expect("빨갛게");
        let big = CharProps { size: Some(3000), ..CharProps::default() };
        e.apply(&[EditCmd::FormatChars { start: body(2, 0), end: body(2, 1), props: big }], 0).expect("크게");
        let mut look = |from, to| e.copy_rich(&from, &to).expect("뜨기").expect("뜬 것").0;
        let (one, two, big) = (look(body(0, 0), body(0, n)), look(body(0, 0), body(1, n)), look(body(2, 0), body(2, 2)));
        let o = table_doc(x, |_| ());
        let paste = |rich| EditCmd::PasteRich { at: cell(0, 4), after: None, clip: 0, rich: Some(rich) };
        let end = |para| cell(para, if para == 0 { 4 + n } else { n });
        for (what, after) in [("붙이기만", None), ("이어 치기", Some(insert(end(0), &long))), ("Enter", Some(split(end(0))))] {
            let steps = |first| std::iter::once(first).chain(after.clone()).collect::<Vec<_>>();
            let plain = there_and_back(&o, &steps(insert(cell(0, 4), &long)), &format!("글만 {what} hwpx {x}"));
            assert!(frame(&open(&o)).0 < plain.0, "hwpx {x} {what}: 줄이 늘면 표가 자란다");
            assert_eq!(there_and_back(&o, &steps(paste(one.clone())), &format!("서식까지 {what} hwpx {x}")), plain, "hwpx {x} {what}");
        }
        let grown = there_and_back(&o, &[paste(big)], &format!("큰 글자 hwpx {x}")).0;
        assert!(frame(&open(&o)).0 < grown, "hwpx {x}: 글자가 커지면 표가 자란다");
        let many = there_and_back(&o, &[paste(two)], &format!("두 문단 hwpx {x}"));
        let plain = [insert(cell(0, 4), &long), split(end(0)), insert(cell(1, 0), &long)];
        let plain = there_and_back(&o, &plain, &format!("글만 두 문단 hwpx {x}"));
        // 세 번에 나눠 넣은 표의 기준선은 반올림만큼 다르다.
        assert_eq!((many.0, many.2), (plain.0, plain.2), "두 문단 hwpx {x}");
    }
}

/// 다음 글 모양을 정하고 친 글과 붙인 글은 넣은 글만 덮는 글자 모양이 따라온다. 앞 글에서 이어받아 이미 그 모양이어도 표가 글만 넣은 것과
/// 똑같이 자라고, 되돌리면 돌아온다.
#[test]
fn text_with_a_chosen_look_grows_the_table_as_plain_text_does() {
    for x in [false, true] {
        let long = "줄을 넘기는 긴 글 ".repeat(12);
        let n = long.chars().count() as u32;
        let o = table_doc(x, |_| ());
        let look = |start, end| {
            let props = CharProps { bold: Some(true), color: Some("#ff0000".into()), ..CharProps::default() };
            EditCmd::FormatChars { start, end, props }
        };
        // 굵은 글은 너비가 같아 줄이 같다.
        let typing = |look: &dyn Fn(TextPos, TextPos) -> Option<EditCmd>| {
            let one = [Some(insert(cell(0, 4), "앞")), look(cell(0, 4), cell(0, 5))];
            let two = [Some(insert(cell(0, 5), &long)), look(cell(0, 5), cell(0, 5 + n))];
            vec![one.into_iter().flatten().collect::<Vec<_>>(), two.into_iter().flatten().collect()]
        };
        // `at` 뒤에 원래 글이 남으면 새 문단은 그 글의 모양으로 들어가 모양이 정말 바뀐다.
        let pasting = |at: u32, look: &dyn Fn(TextPos, TextPos) -> Option<EditCmd>| {
            let first = [Some(insert(cell(0, at), &long)), look(cell(0, at), cell(0, at + n)), Some(split(cell(0, at + n)))];
            let rest = [Some(insert(cell(1, 0), &long)), look(cell(1, 0), cell(1, n))];
            vec![first.into_iter().chain(rest).flatten().collect::<Vec<_>>()]
        };
        for (what, steps) in [
            ("이어 치기", [typing(&|_, _| None), typing(&|a, b| Some(look(a, b)))]),
            ("칸 끝에 여러 줄 붙이기", [pasting(4, &|_, _| None), pasting(4, &|a, b| Some(look(a, b)))]),
            ("칸 가운데에 여러 줄 붙이기", [pasting(2, &|_, _| None), pasting(2, &|a, b| Some(look(a, b)))]),
        ] {
            let [plain, dressed] = steps.map(|steps| {
                let mut e = open(&o);
                let was = frame(&e);
                for (i, cmds) in steps.iter().enumerate() {
                    e.apply(cmds, 10_000 * i as u64).unwrap_or_else(|x| panic!("{what}: {x:?}"));
                }
                let now = frame(&e);
                assert_eq!(frame(&open(&save(&mut e))).0, now.0, "hwpx {x} {what}: 저장본의 표 높이");
                while e.undo(1_000_000).expect("되돌리기").is_some() {}
                assert_eq!(frame(&e), was, "hwpx {x} {what}: 되돌린 배치");
                assert!(save(&mut e) == o, "hwpx {x} {what}: 되돌린 저장본은 받은 바이트");
                while e.redo(2_000_000).expect("다시 하기").is_some() {}
                assert_eq!(frame(&e), now, "hwpx {x} {what}: 다시 한 배치");
                now
            });
            assert!(frame(&open(&o)).0 < plain.0, "hwpx {x} {what}: 줄이 늘면 표가 자란다");
            // 나눠 맞춘 표의 기준선은 반올림만큼 다르다.
            assert_eq!((plain.0, plain.2), (dressed.0, dressed.2), "hwpx {x} {what}");
        }
    }
}

/// 여러 줄인 글의 앞쪽에 표시(빈칸이면 없음)가, 뒤쪽 줄에 글자처럼 놓인 높은 그림이 있는 문서. 칸이면 칸 2, 본문이면 문단 0이다.
fn tall_doc(hwpx: bool, in_cell: bool, kind: char) -> (Vec<u8>, TextPos) {
    let at = |offset| if in_cell { cell(0, offset) } else { body(0, offset) };
    let mut e = open(&edit_fixture(if in_cell { EditFixture::Table } else { EditFixture::LongParagraph }));
    if in_cell {
        e.apply(&[insert(at(0), &"가나다라마바사아자차".repeat(12))], 0).expect("칸 글");
    }
    let name = e.put_picture(png_bytes(30, 20)).expect("그림").name;
    let pic = EditCmd::InsertPicture { at: at(100), name, width: Some(6000), height: Some(6000), placement: Placement::Inline };
    e.apply(&[pic], 0).expect("그림 넣기");
    if kind != ' ' {
        put_mark(e.core_mut_for_test(), &at(5), mark(kind));
    }
    e.core_mut_for_test().refresh_section_native(0).expect("다시 조판");
    clear_synth_lines(e.core_mut_for_test());
    (export(e.core_for_test(), hwpx), at(2))
}

/// 표시를 옮긴 뒤의 새 문단은 그림이 제 줄에 있는 것으로 재어진다: 다시 재도 같고, 표시 없이 나눈 것과도 같다.
#[test]
fn the_new_paragraph_is_measured_with_its_picture_in_place() {
    for x in [false, true] {
        for (in_cell, brk) in [(false, false), (false, true), (true, false)] {
            for kind in ['책', '번'] {
                let what = format!("{kind} hwpx {x} 칸 {in_cell} 쪽 나누기 {brk}");
                let (o, at) = tall_doc(x, in_cell, kind);
                let cmd = if brk { EditCmd::PageBreak { at: at.clone(), on: true } } else { split(at.clone()) };
                let next = if in_cell { cell(1, 0) } else { body(1, 0) };
                let mut e = open(&o);
                e.apply(std::slice::from_ref(&cmd), 0).unwrap_or_else(|err| panic!("{what}: {err:?}"));
                let p = paragraph_of(e.core_for_test(), &next).clone();
                let tall: Vec<bool> = p.line_segs.iter().map(|l| l.line_height >= 6000).collect();
                assert!(tall.len() > 2 && !tall[0], "{what}: 첫 줄은 글자 높이다 {tall:?}");
                assert_eq!(tall.iter().filter(|t| **t).count(), 1, "{what}: 그림이 있는 줄만 높다 {tall:?}");
                let rest = |e: &DocEngine| {
                    let paras = &e.core_for_test().document().sections[0].paragraphs;
                    paras.iter().map(lines).collect::<Vec<_>>()
                };
                let was = rest(&e);
                let (bare, _) = tall_doc(x, in_cell, ' ');
                let mut b = open(&bare);
                b.apply(std::slice::from_ref(&cmd), 0).expect("표시 없이");
                assert_eq!(lines(paragraph_of(b.core_for_test(), &next)), lines(&p), "{what}: 표시 없이 나눈 것과 같은 줄");
                assert_eq!(rest(&b), was, "{what}: 표시 없이 나눈 것과 같은 자리");
                let first = rest(&open(&o));
                e.apply(&[insert(next.clone(), "새")], 0).expect("넣기");
                e.apply(&[EditCmd::DeleteRange { from: next.clone(), to: TextPos { offset: 1, ..next.clone() } }], 0).expect("지우기");
                let again = paragraph_of(e.core_for_test(), &next);
                let starts = |p: &Paragraph| p.line_segs.iter().map(|l| l.text_start).collect::<Vec<_>>();
                assert_eq!((starts(&p), lines(&p)), (starts(again), lines(again)), "{what}: 다시 재도 같은 줄");
                assert_eq!(was, rest(&e), "{what}: 뒤 문단의 자리도 같다");
                while e.undo(1_000_000).expect("되돌리기").is_some() {}
                assert_eq!(rest(&e), first, "{what}: 되돌린 배치");
                assert!(save(&mut e) == o, "{what}: 되돌린 저장본은 받은 바이트");
            }
        }
    }
}

/// 받은 파일의 줄이 rhwp가 잰 것보다 높아도, 되돌리면 그 줄과 함께 같은 칸(본문)의 뒤 문단도 제자리로 온다.
#[test]
fn paragraphs_behind_a_taller_stored_line_return_too() {
    for x in [false, true] {
        for in_cell in [true, false] {
            let at = |para, offset| if in_cell { cell(para, offset) } else { body(para, offset) };
            let mut e = open(&edit_fixture(if in_cell { EditFixture::Table } else { EditFixture::LongParagraph }));
            let first = |core: &DocumentCore| paragraph_of(core, &at(0, 0)).text.chars().count() as u32;
            let n = first(e.core_for_test());
            e.apply(&[EditCmd::DeleteRange { from: at(0, 0), to: at(0, n) }], 0).expect("비우기");
            e.apply(&[insert(at(0, 0), "가나다라")], 0).expect("글");
            for i in 0..2 {
                e.apply(&[split(at(i, if i == 0 { 4 } else { 1 }))], 0).expect("나누기");
                e.apply(&[insert(at(i + 1, 0), "뒤")], 0).expect("글");
            }
            let core = e.core_mut_for_test();
            let (para, cell_path) = if in_cell { (1, vec![(0, 2, 0)]) } else { (0, vec![]) };
            core.insert_hyperlink_native(&HyperlinkTarget { section: 0, para, cell_path }, 1, 4, "https://example.com/").expect("링크");
            clear_synth_lines(core);
            // 첫 줄은 200 더 높고 그 칸(구역)의 뒤 문단들은 그만큼 아래에 있다.
            let paras = &mut core.document_mut().sections[0].paragraphs;
            let list = if in_cell {
                let Control::Table(t) = &mut paras[1].controls[0] else { panic!("표") };
                &mut t.cells[2].paragraphs
            } else {
                paras
            };
            let l = &mut list[0].line_segs[0];
            (l.line_height, l.text_height, l.baseline_distance) = (l.line_height + 200, l.text_height + 200, l.baseline_distance + 170);
            list[1..].iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.vertical_pos += 200);
            let o = export(core, x);
            let mut e = open(&o);
            let list = |e: &DocEngine| (0..3).map(|i| lines(paragraph_of(e.core_for_test(), &at(i, 0)))).collect::<Vec<_>>();
            let was = list(&e);
            assert_eq!(was[0][0].1, 1200, "시험 문서");
            e.apply(&[split(at(0, 3))], 0).expect("나누기");
            e.undo(1_000_000).expect("되돌리기").expect("되돌릴 것");
            assert_eq!(list(&e), was, "hwpx {x} 칸 {in_cell}");
            assert!(save(&mut e) == o, "hwpx {x} 칸 {in_cell}: 받은 바이트");
        }
    }
}
