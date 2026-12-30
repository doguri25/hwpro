//! 꽉 찬 쪽에서 개체나 표를 놓고 지워도 저장된다. 모두 `mix_fuzz`가 찾아 줄인 것이다.
//!
//! rhwp는 스스로 잰 줄과 받은 줄을 놓고 쪽을 다르게 나눈다. 한/글이 쓴 hwp의 저장본에는 그 표지가 없어, 화면은 두 쪽인데 저장본은 한 쪽이 되고
//! 저장이 `PageCount`로 거절되었다(`engine/like_saved.rs`, `engine/band.rs`의 `Marked`).
#![cfg(feature = "testkit")]

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CaptionSet, CaptionSide, CellStep, DocFormat, EditCmd, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{box_fixture, e2e_pictures_fixture, marked, png_bytes, svgs};

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn first_table() -> PicRef {
    PicRef { section: 0, para: 3, cell: vec![], control: 0 }
}

/// 명령마다 저장되고 다시 연 쪽 수가 화면과 같다. 모두 되돌리면 받은 바이트다.
fn saves_all_the_way(name: &str, bytes: &[u8], cmds: impl Fn(&str) -> Vec<EditCmd>) {
    let mut e = DocEngine::open(bytes).unwrap();
    let picture = e.put_picture(png_bytes(30, 40)).unwrap().name;
    for (i, c) in cmds(&picture).iter().enumerate() {
        e.apply(std::slice::from_ref(c), i as u64 * 10_000).unwrap_or_else(|x| panic!("{name}: {c:?}: {x:?}"));
        let saved = marked::save(&mut e).unwrap_or_else(|x| panic!("{name}: {c:?}: {x}"));
        let again = DocEngine::open(&saved).unwrap();
        assert_eq!(again.core_for_test().page_count(), e.core_for_test().page_count(), "{name}: {c:?}");
    }
    while e.undo(u64::MAX / 2).unwrap().is_some() {}
    assert!(marked::save(&mut e).unwrap() == bytes, "{name}: 되돌린 저장본");
}

#[test]
fn an_object_on_a_full_page_is_saved() {
    let picture = |at: TextPos, (w, h): (u32, u32), placement| move |name: &str| EditCmd::InsertPicture { at: at.clone(), name: name.into(), width: Some(w), height: Some(h), placement };
    let full = e2e_pictures_fixture(false);
    let inline = picture(at(10, 1), (5_658, 3_356), Placement::Inline);
    saves_all_the_way("그림", &full, |n| vec![inline(n)]);
    saves_all_the_way("그림과 표", &full, |n| vec![inline(n), EditCmd::TableCreate { at: at(33, 4), rows: 1, cols: 1 }]);
    let wrapped = picture(at(15, 0), (9_133, 6_972), Placement::Wrap);
    saves_all_the_way("둘러싸기 그림과 나누기", &full, |n| vec![wrapped(n), EditCmd::SplitParagraph { at: at(13, 4) }]);
    let wrapped = picture(at(21, 3), (8_394, 8_638), Placement::Wrap);
    saves_all_the_way("둘러싸기 그림과 표", &full, |n| vec![wrapped(n), EditCmd::TableCreate { at: at(21, 4), rows: 1, cols: 2 }]);
}

#[test]
fn a_table_on_a_full_page_is_saved() {
    let full = e2e_pictures_fixture(false);
    saves_all_the_way("지우고 새 표", &full, |_| vec![EditCmd::TableDelete { table: first_table() }, EditCmd::TableCreate { at: at(10, 2), rows: 2, cols: 2 }]);
    saves_all_the_way("쪽 나누기와 표 둘", &full, |_| {
        vec![
            EditCmd::PageBreak { at: at(23, 1), on: true },
            EditCmd::InsertBox { at: at(12, 1), width: 13_688, height: 9_968, placement: Placement::Inline },
            EditCmd::ApplyStyle { start: at(27, 0), end: at(27, 1), style: 3 },
            EditCmd::TableCreate { at: at(1, 1), rows: 2, cols: 1 },
            EditCmd::TableCreate { at: at(21, 3), rows: 1, cols: 1 },
        ]
    });
    // 칸을 지우고 글상자를 넣어 문단 수가 같아져도 스타일을 바꾼 문단으로 보지 않는다(보면 표 문단의 줄을 뺀다).
    saves_all_the_way("칸 안 글상자", &full, |_| {
        let cell = TextPos { cell: vec![CellStep { control: 0, cell: 0, para: 0 }], ..at(3, 0) };
        vec![
            EditCmd::TableInsertCol { table: first_table(), col: 0, right: false },
            EditCmd::JoinWithPrevious { at: at(17, 0) },
            EditCmd::InsertBox { at: cell, width: 16_315, height: 7_637, placement: Placement::Wrap },
            EditCmd::TableDeleteRows { table: first_table(), top: 1, bottom: 1 },
        ]
    });
    saves_all_the_way("캡션", &full, |_| {
        let caption = CaptionSet { text: Some("길게 이어지는 글을 한 번에 넣어 줄이 바뀌게 한다".into()), side: None };
        vec![
            EditCmd::TableInsertCol { table: first_table(), col: 0, right: true },
            EditCmd::TableCaption { table: first_table(), caption: Some(caption) },
            EditCmd::MakeNote { at: at(34, 2), after: None },
            EditCmd::TableDeleteRows { table: first_table(), top: 1, bottom: 1 },
        ]
    });
    // 칸 안의 스타일만 바꾸면 표가 든 문단의 줄은 받은 그대로 저장한다.
    saves_all_the_way("칸 안 스타일", &full, |_| {
        let cell = |offset| TextPos { cell: vec![CellStep { control: 0, cell: 1, para: 0 }], ..at(3, offset) };
        vec![
            EditCmd::ApplyStyle { start: cell(0), end: cell(1), style: 3 },
            EditCmd::TableCreate { at: at(7, 3), rows: 3, cols: 3 },
            EditCmd::PageBreak { at: at(30, 3), on: true },
            EditCmd::SplitParagraph { at: at(29, 4) },
            EditCmd::InsertBox { at: at(11, 3), width: 11_165, height: 11_280, placement: Placement::Front },
            EditCmd::SplitParagraph { at: at(18, 3) },
            EditCmd::TableCaption { table: PicRef { para: 8, ..first_table() }, caption: Some(CaptionSet { text: None, side: Some(CaptionSide::Bottom) }) },
        ]
    });
    // 쪽 수가 그대로인 명령 뒤에도 견준다.
    saves_all_the_way("새 표와 지우기", &full, |_| vec![EditCmd::TableCreate { at: at(11, 1), rows: 2, cols: 2 }, EditCmd::TableDelete { table: first_table() }]);
}

/// 줄 없이 받은 문단 뒤에 표를 만들면 rhwp가 그 문단의 줄을 쪽의 처음(세로 자리 0)으로 재어 거기서 쪽이 갈렸다.
#[test]
fn a_table_below_a_bare_paragraph_stays_on_its_page() {
    saves_all_the_way("줄 없는 문단", &e2e_pictures_fixture(true), |_| {
        vec![
            EditCmd::SplitParagraph { at: at(15, 1) },
            EditCmd::SplitParagraph { at: at(23, 2) },
            EditCmd::InsertText { at: at(4, 5), text: "가".into() },
            EditCmd::TableCreate { at: at(17, 5), rows: 1, cols: 3 },
        ]
    });
}

/// 칸을 고쳤다 도로 지운 표의 문단은 받은 것을 쓰되, 위가 밀린 만큼 줄의 자리는 옮긴다. 칸 문단에 줄이 생겨 줄의 수가 달라도 그렇다.
#[test]
fn a_restored_table_moves_with_what_is_above() {
    for hwpx in [true, false] {
        saves_all_the_way("표 위의 글상자", &box_fixture(hwpx, false), |n| {
            let cell = vec![CellStep { control: 0, cell: 0, para: 0 }];
            vec![
                EditCmd::InsertPicture { at: TextPos { cell: cell.clone(), ..at(3, 4) }, name: n.into(), width: Some(9_968), height: Some(7_290), placement: Placement::Inline },
                EditCmd::InsertBox { at: at(1, 4), width: 9_628, height: 9_413, placement: Placement::Inline },
                EditCmd::DeletePicture { target: PicRef { section: 0, para: 3, cell, control: 0 } },
            ]
        });
    }
}

/// 줄 없이 받은 문단을 나누었다 되돌려도 줄이 남지 않는다. 남으면 그 뒤가 몇 px 밀렸다.
#[test]
fn undoing_a_split_leaves_a_bare_paragraph_bare() {
    let mut e = DocEngine::open(&box_fixture(true, false)).unwrap();
    let bare = |e: &DocEngine| e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.line_segs.is_empty()).collect::<Vec<_>>();
    let was = bare(&e);
    assert!(was[5] && was[6], "줄 없는 문단");
    e.apply(&[EditCmd::InsertBox { at: at(6, 0), width: 15_008, height: 11_605, placement: Placement::Front }], 0).unwrap();
    e.apply(&[EditCmd::SplitParagraph { at: at(5, 0) }], 10_000).unwrap();
    let look = svgs(&mut e);
    while e.undo(u64::MAX / 2).unwrap().is_some() {}
    assert_eq!(bare(&e), was);
    while e.redo(u64::MAX / 2).unwrap().is_some() {}
    assert!(svgs(&mut e) == look, "다시 한 모습");
}

/// 빈 문단에 표만 든 문단을 붙였다 되돌리면 표는 도로 뒤 문단에 있다. 앞 문단에 남으면 그 앞의 것들은 되돌릴 수 없었다.
#[test]
fn joining_a_table_to_an_empty_paragraph_is_undone() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        let bytes = blank_bytes(format).unwrap();
        let cell = TextPos { cell: vec![CellStep { control: 0, cell: 2, para: 0 }], ..at(1, 0) };
        saves_all_the_way("표 앞의 빈 문단", &bytes, |_| {
            vec![
                EditCmd::InsertText { at: at(0, 0), text: "끝".into() },
                EditCmd::TableCreate { at: at(0, 1), rows: 2, cols: 3 },
                EditCmd::InsertText { at: cell.clone(), text: "글 조각".into() },
                EditCmd::SplitParagraph { at: at(0, 1) },
                EditCmd::JoinWithPrevious { at: at(2, 0) },
            ]
        });
    }
}
