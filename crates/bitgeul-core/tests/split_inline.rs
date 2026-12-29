//! 두 번째 바퀴 E1: 각주·글자처럼 놓인 개체가 있는 문단 나누기(Enter, 합치기 되돌리기, 여러 줄 붙여넣기).
//! `cargo test -p bitgeul-core --all-features --test split_inline`
//!
//! rhwp의 나누기는 글자와 글자처럼 놓인 개체·각주를 한 칸씩 센 자리를 받고, `TextPos.offset`은 글자만 센다. 본문과 표 칸,
//! hwp와 hwpx에서 본다. 문서는 줄 배치를 rhwp 계산과 다르게 바꾼 것이다(`undo_bytes.rs`와 같은 "한/글이 쓴 줄 배치" 흉내).
//! 그래야 되돌린 뒤 저장본이 받은 바이트와 같은지가 뜻이 있다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, CharProps, EditCmd, Placement, TextPos};
use bitgeul_core::testkit::{edit_fixture, png_bytes, put_mark, zone_fixture, EditFixture, ZoneSpot};
use rhwp::document_core::queries::BookmarkPlace;
use rhwp::model::control::{AutoNumberType, Bookmark, Control, HiddenComment, IndexMark, NewNumber, PageHide, PageNumberPos};
use rhwp::model::header_footer::Header;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

/// 시험하는 자리: 본문(문단 1부터)과 표 칸(문단 1의 2×2 표, 칸 1의 칸 문단 0부터).
#[derive(Debug, Clone, Copy, PartialEq)]
enum At {
    Body,
    Cell,
}

/// 문단에 붙이는 것.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Obj {
    Note,
    /// 글자처럼 놓인 그림.
    Inline,
    /// 떠 있는 그림(글자처럼 놓이지 않음).
    Float,
}

/// (글 위치, 붙일 것).
type Objs<'a> = &'a [(u32, Obj)];
/// (종류, 글 위치). 종류는 `seen`이 정한다.
type Marks<'a> = &'a [(char, usize)];
/// 문단 하나: 글과 붙일 것.
type Para<'a> = (&'a str, Objs<'a>);
/// 문단의 지금 모습: 글과 (종류, 글 위치). 구역·단 정의는 뺀다.
type Seen = (String, Vec<(char, usize)>);

const PLACES: [(At, bool); 4] = [(At::Body, false), (At::Body, true), (At::Cell, false), (At::Cell, true)];

fn pos(place: At, para: u32, offset: u32) -> TextPos {
    match place {
        At::Body => TextPos { section: 0, para: 1 + para, offset, cell: vec![] },
        At::Cell => TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 1, para }] },
    }
}

fn cell_path(p: &TextPos) -> Vec<(usize, usize, usize)> {
    p.cell.iter().map(|c| (c.control as usize, c.cell as usize, c.para as usize)).collect()
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn split(at: TextPos) -> EditCmd {
    EditCmd::SplitParagraph { at }
}

/// 줄 높이·기준선을 rhwp 계산과 다르게 바꾼다(칸은 표 크기가 안 바뀌게 기준선만).
fn skew(p: &mut Paragraph, body: bool) {
    for ls in p.line_segs.iter_mut() {
        if body {
            ls.line_height += 400;
            ls.text_height += 400;
        } else {
            ls.baseline_distance += 50;
        }
        ls.tag &= !(1u32 << 31);
    }
    for c in p.controls.iter_mut() {
        if let Control::Table(t) = c {
            t.cells.iter_mut().flat_map(|cell| cell.paragraphs.iter_mut()).for_each(|cp| skew(cp, false));
        }
    }
}

fn export(core: &mut DocumentCore, hwpx: bool) -> Vec<u8> {
    for s in core.document_mut().sections.iter_mut() {
        s.raw_stream = None;
        s.paragraphs.iter_mut().for_each(|p| skew(p, true));
    }
    // rhwp 줄 배치 표지가 없으면 다시 열 때 한/글이 쓴 문서처럼 다룬다.
    core.document_mut().extra_streams.retain(|(n, _)| n != "/RhwpLineSegTags");
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// `paras`를 차례로 넣은 문서의 모형. 본문은 앞뒤에 문단이 하나씩 더 있다.
fn build(place: At, paras: &[Para]) -> DocEngine {
    let kind = if place == At::Body { EditFixture::LongParagraph } else { EditFixture::Table };
    let mut e = DocEngine::open(&edit_fixture(kind)).expect("열기");
    let mut cmds = Vec::new();
    if place == At::Cell {
        cmds.push(EditCmd::DeleteRange { from: pos(place, 0, 0), to: pos(place, 0, 2) });
    }
    for (i, (text, _)) in paras.iter().enumerate() {
        let i = i as u32;
        cmds.push(insert(pos(place, i, 0), text));
        cmds.push(split(pos(place, i, text.chars().count() as u32)));
    }
    cmds.retain(|c| !matches!(c, EditCmd::InsertText { text, .. } if text.is_empty()));
    e.apply(&cmds, 0).expect("글 넣기");
    let pic = e.put_picture(png_bytes(30, 20)).expect("그림").name;
    for (i, (_, objs)) in paras.iter().enumerate() {
        for (offset, obj) in objs.iter() {
            let at = pos(place, i as u32, *offset);
            let placement = match obj {
                Obj::Note => {
                    let (s, p, o) = (0, at.para as usize, *offset as usize);
                    let core = e.core_mut_for_test();
                    match place {
                        At::Body => core.insert_footnote_native(s, p, o),
                        At::Cell => core.insert_footnote_by_path_native(s, p, &cell_path(&at), o),
                    }
                    .expect("각주 넣기");
                    continue;
                }
                Obj::Inline => Placement::Inline,
                Obj::Float => Placement::Wrap,
            };
            let cmd = EditCmd::InsertPicture { at, name: pic.clone(), width: None, height: None, placement };
            e.apply(&[cmd], 0).expect("그림 넣기");
        }
        // 칸에 넣은 글자처럼 놓인 그림은 그 문단을 다음에 고칠 때 줄 높이와 표 크기에 든다. 그 뒤의 문서로 시험한다.
        let at = pos(place, i as u32, 0);
        let end = TextPos { offset: 1, ..at.clone() };
        e.apply(&[insert(at.clone(), "가"), EditCmd::DeleteRange { from: at, to: end }], 0).expect("다시 재기");
    }
    e
}

/// `build`를 줄 배치를 바꿔 내보낸 문서.
fn doc(place: At, hwpx: bool, paras: &[Para]) -> Vec<u8> {
    let mut e = build(place, paras);
    let o = export(e.core_mut_for_test(), hwpx);
    let got = seen(&open(&o), place);
    for (i, (text, objs)) in paras.iter().enumerate() {
        assert_eq!((got[i].0.as_str(), got[i].1.len()), (*text, objs.len()), "{place:?} hwpx {hwpx}: 시험 문서 문단 {i}");
    }
    o
}

fn open(o: &[u8]) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    e.force_editable_for_test();
    e
}

fn paragraphs(e: &DocEngine, place: At) -> &[Paragraph] {
    let body = &e.core_for_test().document().sections[0].paragraphs;
    match place {
        At::Body => &body[1..],
        At::Cell => match &body[1].controls[0] {
            Control::Table(t) => &t.cells[1].paragraphs,
            other => panic!("표가 아님: {other:?}"),
        },
    }
}

fn seen(e: &DocEngine, place: At) -> Vec<Seen> {
    let kind = |c: &Control| match c {
        Control::Footnote(_) => '각',
        Control::Picture(p) if p.common.treat_as_char => '글',
        Control::Picture(_) => '뜬',
        Control::Bookmark(_) => '책',
        Control::Field(_) => '필',
        Control::IndexMark(_) => '찾',
        Control::HiddenComment(_) => '숨',
        Control::NewNumber(n) if n.number_type == AutoNumberType::Page => '쪽',
        Control::NewNumber(_) => '새',
        Control::PageNumberPos(_) => '번',
        Control::PageHide(_) => '감',
        Control::Header(_) => '머',
        _ => '?',
    };
    paragraphs(e, place)
        .iter()
        .map(|p| (p.text.clone(), p.controls.iter().map(kind).zip(p.control_text_positions()).collect()))
        .collect()
}

fn s(text: &str, objs: Marks) -> Seen {
    (text.into(), objs.to_vec())
}

/// 제품 저장 길(파일 쓰기 빼고).
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// `cmds`를 하면 처음 문단들이 `want`이고, 저장본도 그렇고, 되돌리면 받은 바이트 그대로이고, 다시 하면 같은 결과다.
fn round_trip(place: At, hwpx: bool, o: &[u8], cmds: &[EditCmd], want: &[Seen]) -> DocEngine {
    let what = format!("{place:?} hwpx {hwpx} {cmds:?}");
    let mut e = open(o);
    let before = seen(&e, place);
    e.apply(cmds, 0).unwrap_or_else(|err| panic!("{what}: {err:?}"));
    let after = seen(&e, place);
    assert_eq!(&after[..want.len()], want, "{what}");
    assert_eq!(seen(&open(&save(&mut e)), place), after, "{what}: 저장본");
    for again in [false, true] {
        e.undo(10_000).expect("되돌리기").expect("되돌릴 것");
        assert_eq!(seen(&e, place), before, "{what}: 되돌리면 처음과 같다({again})");
        assert!(save(&mut e) == o, "{what}: 되돌린 저장본은 받은 바이트({again})");
        e.redo(20_000).expect("다시 하기").expect("다시 할 것");
        assert_eq!(seen(&e, place), after, "{what}: 다시 하기({again})");
    }
    assert_eq!(seen(&open(&save(&mut e)), place), after, "{what}: 다시 한 저장본");
    e
}

// ---- Enter ----

#[test]
fn enter_after_footnotes_splits_at_the_caret() {
    for (place, x) in PLACES {
        let cases: [(Objs, Marks); 3] = [
            (&[(3, Obj::Note)], &[('각', 3)]),
            (&[(3, Obj::Note), (4, Obj::Note)], &[('각', 3), ('각', 4)]),
            (&[(3, Obj::Note), (3, Obj::Note)], &[('각', 3), ('각', 3)]),
        ];
        for (objs, kept) in cases {
            let o = doc(place, x, &[("각주가 있는 문단", objs)]);
            let want = [s("각주가 있", kept), s("는 문단", &[])];
            round_trip(place, x, &o, &[split(pos(place, 0, 5))], &want);
        }
        // 각주 둘 사이.
        let o = doc(place, x, &[("각주가 있는 문단", &[(3, Obj::Note), (6, Obj::Note)])]);
        round_trip(place, x, &o, &[split(pos(place, 0, 5))], &[s("각주가 있", &[('각', 3)]), s("는 문단", &[('각', 1)])]);
    }
}

#[test]
fn enter_before_the_footnote_takes_it_along() {
    for (place, x) in PLACES {
        let o = doc(place, x, &[("각주가 있는 문단", &[(3, Obj::Note)])]);
        round_trip(place, x, &o, &[split(pos(place, 0, 2))], &[s("각주", &[]), s("가 있는 문단", &[('각', 1)])]);
        // 커서와 같은 자리의 각주는 뒤 글을 따라간다(넣은 글도 그 앞에 들어간다. 쪽 나누기와 같은 규칙).
        round_trip(place, x, &o, &[split(pos(place, 0, 3))], &[s("각주가", &[]), s(" 있는 문단", &[('각', 0)])]);
        round_trip(place, x, &o, &[split(pos(place, 0, 0))], &[s("", &[]), s("각주가 있는 문단", &[('각', 3)])]);
    }
}

#[test]
fn enter_after_an_inline_picture_splits_at_the_caret() {
    for (place, x) in PLACES {
        let o = doc(place, x, &[("가나다라마바", &[(2, Obj::Inline)])]);
        round_trip(place, x, &o, &[split(pos(place, 0, 4))], &[s("가나다라", &[('글', 2)]), s("마바", &[])]);
        let o = doc(place, x, &[("가나다라마바", &[(1, Obj::Note), (2, Obj::Inline)])]);
        round_trip(place, x, &o, &[split(pos(place, 0, 5))], &[s("가나다라마", &[('각', 1), ('글', 2)]), s("바", &[])]);
        // 떠 있는 그림은 칸을 차지하지 않는다.
        let o = doc(place, x, &[("가나다라마바", &[(2, Obj::Float)])]);
        round_trip(place, x, &o, &[split(pos(place, 0, 4))], &[s("가나다라", &[('뜬', 2)]), s("마바", &[])]);
    }
}

/// 글 끝에서 Enter: 각주와 글자처럼 놓인 개체는 앞 문단에 남는다. 본문의 둘러싸기 그림(쪽에서 자리를 센다)도 남는다: 새 문단으로 가면 앞 문단의 글을
/// 가린다. 칸에서는 새 문단으로 간다.
#[test]
fn enter_at_the_end_keeps_footnotes_and_inline_objects() {
    for (place, x) in PLACES {
        let floating: [(Marks, Marks); 2] = match place {
            At::Body => [(&[('뜬', 4)], &[]), (&[('각', 4), ('뜬', 4)], &[])],
            At::Cell => [(&[], &[('뜬', 0)]), (&[('각', 4)], &[('뜬', 0)])],
        };
        let cases: [(Objs, Marks, Marks); 7] = [
            (&[], &[], &[]),
            (&[(2, Obj::Note)], &[('각', 2)], &[]),
            (&[(4, Obj::Note)], &[('각', 4)], &[]),
            (&[(2, Obj::Note), (4, Obj::Note), (4, Obj::Note)], &[('각', 2), ('각', 4), ('각', 4)], &[]),
            (&[(4, Obj::Inline)], &[('글', 4)], &[]),
            (&[(4, Obj::Float)], floating[0].0, floating[0].1),
            (&[(4, Obj::Note), (4, Obj::Float)], floating[1].0, floating[1].1),
        ];
        for (objs, kept, moved) in cases {
            let o = doc(place, x, &[("가나다라", objs)]);
            round_trip(place, x, &o, &[split(pos(place, 0, 4))], &[s("가나다라", kept), s("", moved)]);
        }
    }
}

/// 글자 모양 구간의 처음·가운데·끝에서 나눴다 되돌려도 구간이 처음과 같다.
#[test]
fn undoing_enter_restores_char_shape_runs() {
    for (place, x) in PLACES {
        let mut e = build(place, &[("가나다라마바", &[(3, Obj::Note)])]);
        let bold = CharProps { bold: Some(true), ..CharProps::default() };
        let cmd = EditCmd::FormatChars { start: pos(place, 0, 2), end: pos(place, 0, 5), props: bold };
        e.apply(&[cmd], 0).expect("굵게");
        let o = export(e.core_mut_for_test(), x);
        assert_eq!(paragraphs(&open(&o), place)[0].char_shapes.len(), 3, "{place:?} hwpx {x}: 구간 셋");
        for k in 0..=6 {
            let text: Vec<char> = "가나다라마바".chars().collect();
            let (front, back) = (String::from_iter(&text[..k]), String::from_iter(&text[k..]));
            let (kept, moved): (Marks, Marks) = if k > 3 { (&[('각', 3)], &[]) } else { (&[], &[('각', 3 - k)]) };
            round_trip(place, x, &o, &[split(pos(place, 0, k as u32))], &[s(&front, kept), s(&back, moved)]);
        }
    }
}

// ---- 합치기 되돌리기 ----

#[test]
fn undoing_a_join_splits_where_it_was() {
    for (place, x) in PLACES {
        let cases: [(Para, Para); 5] = [
            (("각주가 있는", &[(3, Obj::Note)]), ("뒤 문단", &[])),
            (("각주가 있는", &[(1, Obj::Note), (3, Obj::Inline)]), ("뒤 문단", &[(1, Obj::Note)])),
            // 뒤 문단이 각주로 시작하거나 글 없이 각주만 있어도 그 각주는 뒤 문단으로 돌아간다.
            (("각주가 있는", &[(3, Obj::Note)]), ("뒤 문단", &[(0, Obj::Note)])),
            (("각주가 있는", &[(3, Obj::Note)]), ("", &[(0, Obj::Note)])),
            (("각주가 없는", &[]), ("", &[(0, Obj::Inline)])),
        ];
        for (front, back) in cases {
            let o = doc(place, x, &[front, back]);
            let mut e = open(&o);
            let before = seen(&e, place);
            let joined = format!("{}{}", front.0, back.0);
            let len = front.0.chars().count();
            let objs: Vec<_> =
                before[0].1.iter().copied().chain(before[1].1.iter().map(|&(k, p)| (k, p + len))).collect();
            let cmd = EditCmd::JoinWithPrevious { at: pos(place, 1, 0) };
            e.apply(std::slice::from_ref(&cmd), 0).expect("합치기");
            assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Split { at: pos(place, 0, len as u32) });
            round_trip(place, x, &o, &[cmd], &[s(&joined, &objs)]);
        }
    }
}

// ---- 여러 문단 지우기 ----

/// 각주가 든 문단에 걸친 지우기는 문단 조각으로, 각주가 없는 문단들은 글과 나누기(`Reinsert`)로 되돌린다.
#[test]
fn deleting_across_paragraphs_with_footnotes_is_undone() {
    for (place, x) in PLACES {
        let paras: [Para; 4] =
            [("각주가 있는", &[(1, Obj::Note)]), ("사이", &[]), ("뒤 문단", &[(3, Obj::Note)]), ("끝 문단", &[])];
        let o = doc(place, x, &paras);
        let del = |a: (u32, u32), b: (u32, u32)| {
            let (from, to) = (pos(place, a.0, a.1), pos(place, b.0, b.1));
            EditCmd::DeleteRange { from, to }
        };
        round_trip(place, x, &o, &[del((0, 3), (2, 1))], &[s("각주가 문단", &[('각', 1), ('각', 5)]), s("끝 문단", &[])]);
        let o = doc(place, x, &[("앞 문단", &[]), ("사이", &[]), ("끝 문단", &[])]);
        let e = round_trip(place, x, &o, &[del((0, 1), (2, 1))], &[s("앞 문단", &[])]);
        assert!(matches!(e.last_applied_for_test()[0].undo, UndoView::Reinsert { .. }));
    }
}

/// 각주 뒤 Enter 둘과 여러 문단 지우기(`Reinsert`)를 한 묶음으로 하고 되돌린다.
#[test]
fn a_batch_of_splits_and_a_delete_is_one_undo() {
    for (place, x) in PLACES {
        let o = doc(place, x, &[("각주가 있는 문단", &[(3, Obj::Note)])]);
        let cmds = [
            split(pos(place, 0, 7)),
            split(pos(place, 0, 5)),
            // 각주가 없는 두 문단에 걸친 지우기(`Reinsert`).
            EditCmd::DeleteRange { from: pos(place, 1, 1), to: pos(place, 2, 1) },
        ];
        round_trip(place, x, &o, &cmds, &[s("각주가 있", &[('각', 3)]), s("는단", &[])]);
    }
}

// ---- 여러 줄 붙여넣기 ----

/// 화면의 여러 줄 붙여넣기는 넣기와 나누기를 번갈아 보낸다(`ui/src/lib/edit/textCmds.ts`).
#[test]
fn pasting_lines_after_a_footnote() {
    for (place, x) in PLACES {
        let o = doc(place, x, &[("각주가 있는 문단", &[(3, Obj::Note)])]);
        let paste = |offset: u32| {
            [
                insert(pos(place, 0, offset), "첫줄"),
                split(pos(place, 0, offset + 2)),
                insert(pos(place, 1, 0), "둘째"),
                split(pos(place, 1, 2)),
                insert(pos(place, 2, 0), "셋"),
            ]
        };
        let want = [s("각주가 있첫줄", &[('각', 3)]), s("둘째", &[]), s("셋는 문단", &[])];
        round_trip(place, x, &o, &paste(5), &want);
        // 각주가 붙은 글 끝.
        let o = doc(place, x, &[("각주가", &[(3, Obj::Note)])]);
        let want = [s("각주가첫줄", &[('각', 5)]), s("둘째", &[]), s("셋", &[])];
        round_trip(place, x, &o, &paste(3), &want);
    }
}

// ---- 칸을 차지하지 않는 것 ----

/// 누름틀·책갈피·메모는 앞에 있어도 자리를 밀지 않는다.
#[test]
fn fields_bookmarks_and_memos_take_no_slot() {
    type Put = fn(&mut DocumentCore, &TextPos);
    let field: Put = |core, at| {
        let (p, o) = (at.para as usize, at.offset as usize);
        match at.cell.is_empty() {
            true => core.insert_click_here_field_at(0, p, o, "안내", "", "틀", true),
            false => core.insert_click_here_field_at_by_path(0, p, &cell_path(at), o, "안내", "", "틀", true),
        }
        .expect("누름틀");
    };
    let bookmark: Put = |core, at| {
        let place = BookmarkPlace { section: 0, para: at.para as usize, cell_path: cell_path(at), header_footer: None };
        core.add_bookmark_at_native(&place, at.offset as usize, "표시").expect("책갈피");
    };
    let memo: Put = |core, at| {
        let (p, o) = (at.para as usize, at.offset as usize);
        match at.cell.is_empty() {
            true => core.insert_memo_at(0, p, o, o + 1, "쓴이", "메모 글"),
            false => core.insert_memo_by_path(0, p, &cell_path(at), o, o + 1, "쓴이", "메모 글"),
        }
        .unwrap_or_else(|e| panic!("메모: {e:?}"));
    };
    for (place, x) in PLACES {
        for (what, put) in [("누름틀", field), ("책갈피", bookmark), ("메모", memo)] {
            let mut e = build(place, &[("가나다라마바", &[])]);
            put(e.core_mut_for_test(), &pos(place, 0, 2));
            let mut e = open(&export(e.core_mut_for_test(), x));
            assert_eq!(paragraphs(&e, place)[0].controls.len(), 1, "{what} {place:?} hwpx {x}: 하나 붙음");
            let before = seen(&e, place);
            e.apply(&[split(pos(place, 0, 4))], 0).expect("나누기");
            let after = seen(&e, place);
            assert_eq!((after[0].0.as_str(), after[1].0.as_str()), ("가나다라", "마바"), "{what} {place:?} hwpx {x}");
            assert_eq!(after[0].1, before[0].1, "{what} {place:?} hwpx {x}: 앞 문단에 남는다");
            e.undo(10_000).expect("되돌리기").expect("되돌릴 것");
            assert_eq!(seen(&e, place), before, "{what} {place:?} hwpx {x}: 되돌리기");
        }
    }
}

/// 빈 글이 든 문단 하나.
fn note(text: &str) -> Vec<Paragraph> {
    let mut p = Paragraph { char_count: 1, char_shapes: vec![rhwp::model::paragraph::CharShapeRef::default()], ..Paragraph::default() };
    p.insert_text_at(0, text);
    vec![p]
}

/// 글자를 차지하지 않는 표시 하나. 종류는 `seen`과 같다.
fn mark(kind: char) -> Control {
    let new_number = |number_type| Control::NewNumber(NewNumber { number_type, number: 7 });
    match kind {
        '책' => Control::Bookmark(Bookmark { name: "표시".into() }),
        '찾' => Control::IndexMark(IndexMark { first_key: "낱말".into(), second_key: String::new() }),
        '숨' => Control::HiddenComment(Box::new(HiddenComment { paragraphs: note("숨은 글") })),
        '새' => new_number(AutoNumberType::Table),
        '쪽' => new_number(AutoNumberType::Page),
        '번' => Control::PageNumberPos(PageNumberPos { position: 5, dash_char: '-', ..PageNumberPos::default() }),
        '감' => Control::PageHide(PageHide { hide_header: true, ..PageHide::default() }),
        '머' => Control::Header(Box::new(Header { paragraphs: note("머리말"), ..Header::default() })),
        _ => unreachable!("{kind}"),
    }
}

/// `가나다라`의 `라`만 굵고, `marks`가 놓인 문서.
fn marked(place: At, hwpx: bool, marks: Marks) -> Vec<u8> {
    let mut e = build(place, &[("가나다라", &[])]);
    let bold = CharProps { bold: Some(true), ..CharProps::default() };
    e.apply(&[EditCmd::FormatChars { start: pos(place, 0, 3), end: pos(place, 0, 4), props: bold }], 0).expect("굵게");
    for &(kind, offset) in marks {
        if kind == '각' {
            let (p, at) = (1, pos(place, 0, offset as u32));
            let core = e.core_mut_for_test();
            match place {
                At::Body => core.insert_footnote_native(0, p, offset),
                At::Cell => core.insert_footnote_by_path_native(0, p, &cell_path(&at), offset),
            }
            .expect("각주");
        } else {
            put_mark(e.core_mut_for_test(), &pos(place, 0, offset as u32), mark(kind));
        }
    }
    let o = export(e.core_mut_for_test(), hwpx);
    assert_eq!(seen(&open(&o), place)[0], s("가나다라", marks), "{place:?} hwpx {hwpx}: 시험 문서");
    o
}

/// 커서 뒤에 있는 표시는 Enter 때 제 글을 따라 새 문단으로 간다. 쪽에 매인 것(머리말·쪽 번호 따위)은 앞 문단에 남는다. 어느 쪽이든 뒤
/// 글자의 모양은 저장본에서도 그대로이고, 되돌리면 받은 파일이다. rhwp는 그런 표시를 앞 문단에 두면서 그 자리는 새 문단에 남겨,
/// 뒤 글자의 모양이 저장본에서 밀리고 되돌려도 자리가 달라졌다.
#[test]
fn marks_behind_the_caret_go_with_their_text() {
    for (place, x) in PLACES {
        for kind in ['책', '찾', '숨', '새', '쪽', '번', '감', '머'] {
            let stays = matches!(kind, '쪽' | '번' | '감' | '머');
            // rhwp의 hwpx 읽기는 숨은 설명의 자리를 적어 두지 않는다. 어느 글의 것인지 모르므로 앞 문단에 둔다.
            let unplaced = x && kind == '숨';
            let stays = stays || unplaced;
            // 칸은 본문과 같은 길이다: 가운데 자리만 본다.
            let spots = if unplaced { 4..5 } else if matches!(place, At::Cell) { 3..4 } else { 2..5 };
            for at in spots {
                let o = marked(place, x, &[(kind, at)]);
                let (front, back): (Marks, Marks) = if stays { (&[(kind, 1)], &[]) } else { (&[], &[(kind, at - 1)]) };
                round_trip(place, x, &o, &[split(pos(place, 0, 1))], &[s("가", front), s("나다라", back)]);
            }
            if unplaced {
                continue;
            }
            // 커서와 같은 자리의 것은 앞 문단에 남는다.
            let o = marked(place, x, &[(kind, 2)]);
            round_trip(place, x, &o, &[split(pos(place, 0, 2))], &[s("가나", &[(kind, 2)]), s("다라", &[])]);
        }
    }
}

/// hwpx에서 숨은 설명과 다른 표시가 함께 있으면 그 표시의 자리도 믿을 수 없다. 고치기 전에 거절한다.
#[test]
fn marks_beside_an_unplaced_comment_are_not_moved() {
    for place in [At::Body, At::Cell] {
        let o = marked(place, true, &[('책', 2), ('숨', 4)]);
        let mut e = open(&o);
        for k in [1, 3] {
            assert!(e.apply(&[split(pos(place, 0, k))], 0).is_err(), "{place:?} {k}");
        }
        assert!(save(&mut e) == o, "{place:?}: 거절한 뒤에도 받은 바이트");
    }
}

/// 여럿이 섞여 있어도 차례를 지키고 되돌아온다.
#[test]
fn mixed_marks_behind_the_caret_keep_their_order() {
    for (place, x) in PLACES {
        let last = if x { '찾' } else { '숨' };
        let o = marked(place, x, &[('책', 0), ('머', 2), ('찾', 2), ('각', 2), ('책', 3), ('번', 4), (last, 4)]);
        let after = [
            s("가", &[('책', 0), ('머', 1), ('번', 1)]),
            s("나다라", &[('찾', 1), ('각', 1), ('책', 2), (last, 3)]),
        ];
        round_trip(place, x, &o, &[split(pos(place, 0, 1))], &after);
        // 커서 자리에서 각주 뒤에 놓인 표시: 각주는 뒤 글을 따라가고 표시는 남는다.
        let o = marked(place, x, &[('각', 2), ('책', 2)]);
        round_trip(place, x, &o, &[split(pos(place, 0, 2))], &[s("가나", &[('책', 2)]), s("다라", &[('각', 0)])]);
        // 나눈 뒤 고치고, 다시 나누고, 모두 되돌린다.
        let o = marked(place, x, &[('책', 2), ('책', 4)]);
        let cmds = [split(pos(place, 0, 1)), insert(pos(place, 1, 2), "새"), split(pos(place, 1, 1)), insert(pos(place, 2, 0), "앞")];
        round_trip(place, x, &o, &cmds, &[s("가", &[]), s("나", &[('책', 1)]), s("앞다새라", &[('책', 4)])]);
    }
}

/// 머리말·꼬리말·각주와 그 안팎의 표 칸에서도 같다.
#[test]
fn marks_in_headers_and_notes_follow_their_text() {
    use ZoneSpot::*;
    let texts = |e: &DocEngine| bitgeul_core::preserve::text_walk(e.core_for_test());
    let runs = |e: &DocEngine, at: &TextPos| {
        let p = bitgeul_core::testkit::paragraph_of(e.core_for_test(), at);
        (p.text.clone(), p.controls.iter().map(std::mem::discriminant).zip(p.control_text_positions()).collect::<Vec<_>>())
    };
    for x in [false, true] {
        for spot in [Header, Footer, Footnote, TableInHeader, NoteInCell] {
            let mut e = open(&export(&mut DocumentCore::from_bytes(&zone_fixture(x)).expect("열기"), x));
            let head = spot.find(e.core_for_test());
            let n = bitgeul_core::testkit::paragraph_of(e.core_for_test(), &head).text.chars().count() as u32;
            e.apply(&[insert(TextPos { offset: n, ..head.clone() }, "가나다")], 0).expect("글");
            let n = n + 3;
            put_mark(e.core_mut_for_test(), &TextPos { offset: n - 1, ..head.clone() }, mark('책'));
            let o = export(e.core_mut_for_test(), x);
            let mut e = open(&o);
            let mut next = head.clone();
            next.cell.last_mut().expect("안쪽 걸음").para += 1;
            e.apply(&[split(TextPos { offset: n - 2, ..head.clone() })], 0).unwrap_or_else(|err| panic!("{spot:?} hwpx {x}: {err:?}"));
            let after = (runs(&e, &head), runs(&e, &next));
            let book = std::mem::discriminant(&mark('책'));
            assert!(!after.0 .1.iter().any(|c| c.0 == book) && after.1 .1.contains(&(book, 1)), "{spot:?} hwpx {x}: {after:?}");
            let again = open(&save(&mut e));
            assert_eq!((texts(&again), runs(&again, &head), runs(&again, &next)), (texts(&e), after.0, after.1), "{spot:?} hwpx {x}: 저장본");
            e.undo(10_000).expect("되돌리기").expect("되돌릴 것");
            assert!(save(&mut e) == o, "{spot:?} hwpx {x}: 되돌린 저장본은 받은 바이트");
        }
    }
}
