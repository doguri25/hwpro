//! 글자처럼 놓인 표의 칸을 고친 뒤: 표의 높이, 표가 놓인 줄, 뒤 문단의 자리가 함께 움직이는가.
//! `cargo test -p bitgeul-core --all-features --test host_row`
//!
//! 칸을 나누거나 합치는 것은 `split_layout.rs`가 본다. 여기서는 구역을 통째로 다시 조판하는 일(서식, 그림, 그림 옆 본문)이 같은 요청에 섞인
//! 때를 본다. rhwp는 그때 고친 문단의 표시를 지워, 두면 표만 자라고 표가 놓인 줄과 뒤 문단은 옛 자리에 남는다(`engine/host_row.rs`).
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{DocEngine, Rich};
use bitgeul_core::protocol::{
    Align, CellAt, CellPad, CellRange, CellStep, CharProps, EditCmd, EqualAxis, ErrorCode, LineSpacing, ParaProps, PicCrop, PicRef, Placement, TableRef, TextPos,
};
use bitgeul_core::testkit::{
    clear_synth_lines, edit_fixture, inline_table, inner_table, paragraph_of, png_bytes, put_mark, slot_fixture, EditFixture, SlotKind,
};
use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::model::control::Control;
use rhwp::model::paragraph::{ColumnBreakType, Paragraph};
use rhwp::model::page::PageAreas;
use rhwp::model::shape::{Caption, CaptionDirection};
use rhwp::model::table::Table;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;
use std::cmp::Ordering::{self, Equal, Greater, Less};

/// 표 문단(본문 1)의 칸 `k`, 그 문단 `para`.
fn at(k: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: k, para }] }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn erase(from: TextPos, to: u32) -> EditCmd {
    EditCmd::DeleteRange { to: TextPos { offset: to, ..from.clone() }, from }
}

fn swap(from: TextPos, old: &str, new: &str) -> EditCmd {
    let end = TextPos { offset: from.offset + old.chars().count() as u32, ..from.clone() };
    EditCmd::ReplaceRange { start: from, end, text: new.into(), expect: old.into() }
}

fn chars(from: TextPos, to: u32, props: CharProps) -> EditCmd {
    EditCmd::FormatChars { end: TextPos { offset: to, ..from.clone() }, start: from, props }
}

fn paras(at: TextPos, props: ParaProps) -> EditCmd {
    EditCmd::FormatParas { start: at.clone(), end: at, props }
}

fn size(size: u32) -> CharProps {
    CharProps { size: Some(size), ..CharProps::default() }
}

fn red() -> CharProps {
    CharProps { color: Some("#ff0000".into()), ..CharProps::default() }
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

fn table(e: &DocEngine) -> &Table {
    let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[1].controls[0] else { panic!("표") };
    t
}

/// 줄 하나: (세로 자리, 줄 높이, 글자 높이, 기준선).
type Line = (i32, i32, i32, i32);

fn lines(p: &Paragraph) -> Vec<Line> {
    p.line_segs.iter().map(|l| (l.vertical_pos, l.line_height, l.text_height, l.baseline_distance)).collect()
}

/// 표의 높이, 칸마다의 높이, 본문 문단마다의 줄.
type Layout = (u32, Vec<u32>, Vec<Vec<Line>>);

fn layout(e: &DocEngine) -> Layout {
    let t = table(e);
    let paras = &e.core_for_test().document().sections[0].paragraphs;
    (t.common.height, t.cells.iter().map(|c| c.height).collect(), paras.iter().map(lines).collect())
}

/// 표가 놓인 줄은 표의 높이와 바깥 여백을 더한 것이고, 뒤 문단은 받은 문서와 같은 사이를 두고 그 아래에 있다.
fn sits(now: &Layout, was: &Layout, e: &DocEngine, what: &str) {
    let t = table(e);
    let high = now.0 as i32 + i32::from(t.outer_margin_top) + i32::from(t.outer_margin_bottom);
    assert_eq!((now.2[1][0].1, now.2[1][0].2), (high, high), "{what}: 표가 놓인 줄은 표 높이와 같다");
    let gap = |l: &Layout| l.2[2][0].0 - l.2[1][0].0 - l.2[1][0].1;
    assert_eq!(gap(now), gap(was), "{what}: 뒤 문단은 표 바로 아래에 있다");
}

/// 요청을 차례로 하고(요청 하나가 되돌리기 하나) 그때마다 표가 놓인 줄과 다시 연 저장본을, 모두 되돌린 뒤 처음 배치와 받은 바이트를,
/// 다시 한 뒤 같은 배치를 본다. 요청마다의 표 높이를 처음 것부터 돌려준다.
fn there_and_back(o: &[u8], pics: &[(&str, Vec<u8>)], steps: &[Vec<EditCmd>], what: &str) -> Vec<u32> {
    let mut e = open(o);
    let mut names = Vec::new();
    for (key, bytes) in pics {
        names.push((*key, e.put_picture(bytes.clone()).expect("그림").name));
    }
    let named = |cmd: &EditCmd| match cmd {
        EditCmd::InsertPicture { at, name, width, height, placement } => {
            let name = names.iter().find(|(k, _)| *k == name.as_str()).expect("그림 이름").1.clone();
            EditCmd::InsertPicture { at: at.clone(), name, width: *width, height: *height, placement: *placement }
        }
        c => c.clone(),
    };
    let first = layout(&e);
    sits(&first, &first, &e, &format!("{what}: 시험 문서"));
    let (mut seen, mut kept) = (vec![first.clone()], vec![first]);
    for (i, cmds) in steps.iter().enumerate() {
        let cmds: Vec<EditCmd> = cmds.iter().map(named).collect();
        e.apply(&cmds, 10_000 * i as u64).unwrap_or_else(|x| panic!("{what} {i}: {x:?}"));
        let now = layout(&e);
        sits(&now, &seen[0], &e, &format!("{what} {i}"));
        let again = layout(&open(&save(&mut e)));
        assert_eq!((again.0, &again.2[1..]), (now.0, &now.2[1..]), "{what} {i}: 다시 연 저장본");
        seen.push(now);
        kept.push(again);
    }
    for round in 0..2 {
        for i in (0..steps.len()).rev() {
            e.undo(1_000_000).expect("되돌리기").expect("되돌릴 것");
            assert_eq!(layout(&e), seen[i], "{what}: {i}까지 되돌린 배치({round})");
            assert_eq!(layout(&open(&save(&mut e))), kept[i], "{what}: {i}까지 되돌려 저장한 배치({round})");
        }
        assert!(save(&mut e) == o, "{what}: 되돌린 저장본은 받은 바이트({round})");
        for (i, want) in seen.iter().enumerate().skip(1) {
            e.redo(2_000_000).expect("다시 하기").expect("다시 할 것");
            assert_eq!(&layout(&e), want, "{what}: {i}까지 다시 한 배치({round})");
        }
    }
    seen.iter().map(|l| l.0).collect()
}

/// 칸 2에 "가나다라", 칸 3에 "칸4"가 있고 표가 글자처럼 놓인 문서.
fn table_doc(hwpx: bool, dress: impl Fn(&mut DocumentCore)) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).expect("열기");
    core.delete_text_in_cell_by_path(0, 1, &[(0, 2, 0)], 0, 2).expect("비우기");
    core.insert_text_in_cell_by_path(0, 1, &[(0, 2, 0)], 0, "가나다라").expect("칸 글");
    dress(&mut core);
    clear_synth_lines(&mut core);
    inline_table(&export(&core, hwpx), hwpx)
}

fn picture(at: TextPos, (w, h): (u32, u32), placement: Placement) -> EditCmd {
    EditCmd::InsertPicture { at, name: "그림".into(), width: Some(w), height: Some(h), placement }
}

fn image() -> [(&'static str, Vec<u8>); 1] {
    [("그림", png_bytes(30, 30))]
}

/// 칸 `k`의 첫 문단에 든 그림.
fn pic_in(k: u32) -> PicRef {
    PicRef { section: 0, para: 1, control: 0, cell: vec![CellStep { control: 0, cell: k, para: 0 }] }
}

/// 서식 붙이기는 문단 모양과 글자 모양을 따로 입힌다. 둘 가운데 하나만 줄을 바꿔도, 칸마다 달라도 표가 놓인 줄이 따라온다.
#[test]
fn pasted_looks_move_the_row() {
    let center = || ParaProps { align: Some(Align::Center), ..ParaProps::default() };
    let wide = || ParaProps { line_spacing: Some(LineSpacing::Percent(300)), ..ParaProps::default() };
    for x in [false, true] {
        let two = table_doc(x, |core| {
            core.split_paragraph_in_cell_by_path(0, 1, &[(0, 2, 0)], 2, None).expect("나누기");
        });
        for (name, p, c) in [("정렬과 크기", center(), size(3000)), ("줄 간격과 색", wide(), red())] {
            let src = {
                let mut e = open(&two);
                e.apply(&[paras(body(0, 0), p)], 0).expect("본보기 문단");
                e.apply(&[chars(body(0, 0), 5, c)], 0).expect("본보기 글자");
                save(&mut e)
            };
            let brush = open(&src).copy_format(&body(0, 0), &body(0, 5)).expect("뜨기");
            let paste = |k: u32, para: u32, n: u32| EditCmd::PasteFormat { start: at(k, para, 0), end: at(k, para, n), brush: Some(brush.clone()) };
            let high = there_and_back(&src, &[], &[vec![paste(2, 0, 2), paste(2, 1, 2)]], &format!("{name} hwpx {x}"));
            assert!(high[1] > high[0] + 100, "{name} hwpx {x}: 표가 자란다 {high:?}");
            let high = there_and_back(&src, &[], &[vec![paste(2, 0, 2), paste(2, 1, 2), paste(3, 0, 2)]], &format!("{name} 여러 칸 hwpx {x}"));
            assert!(high[1] > high[0] + 100, "{name} 여러 칸 hwpx {x}: 표가 자란다 {high:?}");
        }
        // 고른 칸마다 명령 하나인 묶음: 한 칸은 커지고 다른 칸은 색이나 정렬만 바뀐다.
        for quiet in [chars(at(3, 0, 0), 2, red()), paras(at(3, 0, 0), center())] {
            for turn in [false, true] {
                let mut cmds = vec![chars(at(2, 0, 0), 2, size(3000)), quiet.clone()];
                if turn {
                    cmds.reverse();
                }
                let what = format!("칸마다 뒤집음 {turn} hwpx {x} {quiet:?}");
                let high = there_and_back(&two, &[], &[cmds], &what);
                assert!(high[1] > high[0] + 100, "{what}: 표가 자란다 {high:?}");
            }
        }
    }
}

/// 칸에 그림을 넣고 크기와 배치를 바꿔도 표가 놓인 줄이 따라오고, 그 뒤 Enter로도 자란다.
#[test]
fn a_picture_in_a_cell_moves_the_row() {
    let split = |k, para, offset| EditCmd::SplitParagraph { at: at(k, para, offset) };
    let set = |size: Option<u32>, placement| EditCmd::SetPicture {
        target: pic_in(2),
        width: size,
        height: size,
        natural: false,
        dx: 0,
        dy: 0,
        placement,
    };
    for x in [false, true] {
        let o = table_doc(x, |_| ());
        for place in [Placement::Inline, Placement::Front, Placement::Wrap] {
            let what = format!("{place:?} hwpx {x}");
            let steps = [
                vec![picture(at(2, 0, 1), (6000, 6000), place)],
                vec![split(3, 0, 1)],
                vec![set(Some(9000), None)],
                vec![split(2, 0, 3)],
                vec![set(Some(4000), None)],
                vec![set(None, Some(if place == Placement::Inline { Placement::Front } else { Placement::Inline }))],
            ];
            let high = there_and_back(&o, &image(), &steps, &what);
            assert!(high[0] < high[1] && high[2] == high[1], "{what}: 그림만큼 자란다 {high:?}");
            assert_eq!((high[3] - high[1], high[1] - high[5]), (3000, if place == Placement::Inline { 400 } else { 2000 }), "{what}: {high:?}");
            assert_eq!(high[4] > high[3], place == Placement::Inline, "{what}: 떠 있는 그림 옆에 줄이 들어간다 {high:?}");
            if place == Placement::Inline {
                let gone = [vec![picture(at(2, 0, 1), (9000, 9000), place)], vec![EditCmd::DeletePicture { target: pic_in(2) }]];
                let high = there_and_back(&o, &image(), &gone, &what);
                assert_eq!(high[2], high[0], "{what}: 그림을 지우면 돌아온다 {high:?}");
                let shape = |crop, angle| vec![EditCmd::ShapePicture { target: pic_in(2), crop, angle, flip: None }];
                let half = PicCrop { left: 0, top: 0, right: 0, bottom: 5000 };
                let turned = [vec![picture(at(2, 0, 1), (12000, 4000), place)], shape(None, Some(90)), shape(None, Some(0)), shape(Some(half), None)];
                let high = there_and_back(&o, &image(), &turned, &what);
                assert!(high[2] > high[1] && high[3] == high[1] && high[4] < high[1], "{what}: 돌리거나 자른 그림만큼 바뀐다 {high:?}");
            }
        }
    }
}

/// 높이를 넉넉히 둔 칸은 작은 그림을 넣어도, 그 그림의 크기를 바꿔도 줄어들지 않는다.
#[test]
fn a_roomy_cell_keeps_its_height() {
    for x in [false, true] {
        let o = table_doc(x, |core| {
            let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
            t.cells[2..].iter_mut().for_each(|c| c.height += 20_000);
            t.common.height += 20_000;
            if let Some(raw) = t.raw_ctrl_data.get_mut(16..20) {
                raw.copy_from_slice(&t.common.height.to_le_bytes());
            }
        });
        let was = layout(&open(&o));
        assert!(was.1[2] > 20_000 && was.0 > 20_000, "hwpx {x}: 시험 문서 {:?}", was.1);
        for place in [Placement::Inline, Placement::Front, Placement::Wrap] {
            let set = EditCmd::SetPicture { target: pic_in(2), width: Some(3000), height: Some(3000), natural: false, dx: 0, dy: 0, placement: None };
            let steps = [vec![picture(at(2, 0, 1), (8000, 8000), place)], vec![set]];
            let high = there_and_back(&o, &image(), &steps, &format!("넉넉한 칸 {place:?} hwpx {x}"));
            assert_eq!(high, [was.0; 3], "{place:?} hwpx {x}: 표가 줄지 않는다");
        }
    }
}

/// 줄을 키우던 그림이나 안쪽 표가 든 글을 지우거나 덮어쓰면 표가 놓인 줄도 준다.
#[test]
fn erasing_what_made_the_row_tall_shrinks_it() {
    for x in [false, true] {
        // 받은 문서의 칸에 적힌 높이는 그림보다 작다(한/글은 표의 높이만 키운다).
        let tall = |inner: bool| {
            let mut e = open(&table_doc(false, |_| ()));
            let cmd = if inner {
                EditCmd::TableCreate { at: at(2, 0, 2), rows: 3, cols: 1 }
            } else {
                let name = e.put_picture(png_bytes(30, 30)).expect("그림").name;
                EditCmd::InsertPicture { at: at(2, 0, 2), name, width: Some(7000), height: Some(7000), placement: Placement::Inline }
            };
            let low: Vec<u32> = table(&e).cells.iter().map(|c| c.height).collect();
            e.apply(&[cmd], 0).expect("넣기");
            e.apply(&[EditCmd::SplitParagraph { at: at(3, 0, 1) }], 10_000).expect("칸 3");
            let core = e.core_mut_for_test();
            let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
            t.cells.iter_mut().zip(low).for_each(|(c, h)| c.height = h);
            clear_synth_lines(core);
            inline_table(&export(core, x), x)
        };
        for inner in [false, true] {
            let o = tall(inner);
            let e = open(&o);
            let n = paragraph_of(e.core_for_test(), &at(2, 0, 0)).text.chars().count() as u32;
            let last = table(&e).cells[2].paragraphs.len() as u32 - 1;
            let end = paragraph_of(e.core_for_test(), &at(2, last, 0)).text.chars().count() as u32;
            let all = EditCmd::DeleteRange { from: at(2, 0, 1), to: if last > 0 { at(2, last, end) } else { at(2, 0, n) } };
            let what = |name: &str| format!("{name} 안쪽 표 {inner} hwpx {x}");
            let gone = there_and_back(&o, &[], &[vec![all.clone()]], &what("지우기"));
            assert!(gone[1] + 1000 < gone[0], "{}: 표가 준다 {gone:?}", what("지우기"));
            let over = there_and_back(&o, &[], &[vec![all.clone(), insert(at(2, 0, 1), "새 글")]], &what("덮어쓰기"));
            assert_eq!(over[1], gone[1], "{}: 지운 것과 같은 높이", what("덮어쓰기"));
            if !inner {
                let cut = there_and_back(&o, &[], &[vec![EditCmd::DeletePicture { target: pic_in(2) }]], &what("그림 지우기"));
                assert_eq!(cut[1], gone[1], "{}: 글과 함께 지운 것과 같은 높이", what("그림 지우기"));
            }
        }
    }
}

/// 문단 0의 글이 둘러싸기로 놓인 그림 옆을 비켜 흐르는 문서.
fn beside_doc(hwpx: bool) -> Vec<u8> {
    let mut e = open(&table_doc(false, |_| ()));
    let n = paragraph_of(e.core_for_test(), &body(0, 0)).text.chars().count() as u32;
    e.apply(&[insert(body(0, n), &" 낱말이 이어지는 긴 글".repeat(16))], 0).expect("긴 글");
    let name = e.put_picture(png_bytes(30, 30)).expect("그림").name;
    let pic = EditCmd::InsertPicture { at: body(0, 0), name, width: Some(9000), height: Some(9000), placement: Placement::Wrap };
    e.apply(&[pic], 10_000).expect("그림");
    let p = &e.core_for_test().document().sections[0].paragraphs[0];
    assert!(p.line_segs.iter().any(|l| l.segment_width < 36_000) && p.line_segs.len() > 2, "그림을 비켜 간다 {:?}", p.line_segs);
    clear_synth_lines(e.core_mut_for_test());
    inline_table(&export(e.core_for_test(), hwpx), hwpx)
}

/// 그림 옆 본문과 칸을 한 번에 바꿔도, 칸만 바꾼 것과 같은 높이가 되고 줄이 따라온다. 차례가 어느 쪽이어도 같다.
#[test]
fn words_beside_a_picture_do_not_hold_the_row() {
    for x in [false, true] {
        let o = beside_doc(x);
        let long = "새 낱말 ".repeat(20);
        let cell = swap(at(2, 0, 0), "가나다라", &long);
        let alone = there_and_back(&o, &[], &[vec![cell.clone()]], &format!("칸만 hwpx {x}"));
        assert!(alone[1] > alone[0] + 100, "hwpx {x}: 표가 자란다 {alone:?}");
        for beside in [swap(body(0, 0), "표", "큰 표"), insert(body(0, 0), "글"), erase(body(0, 0), 2)] {
            for turn in [false, true] {
                let mut cmds = vec![beside.clone(), cell.clone()];
                if turn {
                    cmds.reverse();
                }
                let what = format!("그림 옆과 칸 뒤집음 {turn} hwpx {x} {beside:?}");
                assert_eq!(there_and_back(&o, &[], &[cmds], &what)[1], alone[1], "{what}: 칸만 바꾼 높이");
            }
        }
    }
}

/// 글상자와 칸을 한 번에 바꾼 것을 되돌려도 표가 처음 높이로 돌아온다.
#[test]
fn a_box_and_a_cell_return_together() {
    for x in [false, true] {
        for para in [0, 2] {
            let o = table_doc(x, |core| {
                let n = core.document().sections[0].paragraphs[para].text.chars().count();
                core.create_shape_control_native(0, para, n, 12_000, 6000, 22_000, 40_000, false, "InFrontOfText", "textbox", false, false, &[])
                    .expect("글상자");
                let c = core.document().sections[0].paragraphs[para].controls.len() - 1;
                core.insert_text_in_cell_by_path(0, para, &[(c, 0, 0)], 0, "가나다라").expect("글상자 글");
            });
            let c = open(&o).core_for_test().document().sections[0].paragraphs[para].controls.len() as u32 - 1;
            let boxed = TextPos { section: 0, para: para as u32, offset: 0, cell: vec![CellStep { control: c, cell: 0, para: 0 }] };
            let long = "새 낱말 ".repeat(20);
            for turn in [false, true] {
                let mut cmds = vec![swap(boxed.clone(), "가나다라", &long), swap(at(2, 0, 0), "가나다라", &long)];
                if turn {
                    cmds.reverse();
                }
                let high = there_and_back(&o, &[], &[cmds], &format!("글상자 {para} 뒤집음 {turn} hwpx {x}"));
                assert!(high[1] > high[0] + 100, "hwpx {x}: 표가 자란다 {high:?}");
            }
        }
    }
}

/// `table_doc`의 칸 높이를 3,006으로 하고, 앱에서 칸을 한 번 고쳐 표의 높이가 줄의 합과 같아진 문서.
fn even_doc(hwpx: bool) -> Vec<u8> {
    let o = table_doc(hwpx, |core| {
        let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
        t.cells.iter_mut().for_each(|c| c.height = 3006);
    });
    let mut e = open(&o);
    e.apply(&[EditCmd::SplitParagraph { at: at(3, 0, 1) }], 0).expect("나누기");
    e.apply(&[EditCmd::JoinWithPrevious { at: at(3, 1, 0) }], 10_000).expect("합치기");
    save(&mut e)
}

/// 줄과 칸을 넣고 지우고 합치고 나누거나 높이와 안 여백을 바꿔도, 본문의 표든 칸 안의 표든 표가 놓인 줄이 따라온다.
#[test]
fn reshaping_a_table_moves_the_row() {
    let r = |top, left, bottom, right| CellRange { top, left, bottom, right };
    let t = || TableRef { section: 0, para: 1, control: 0, cell: vec![] };
    let high = |table: TableRef, top, height| EditCmd::TableRowHeight { table, top, bottom: 1, height };
    let row = |table: TableRef| EditCmd::TableInsertRow { table, row: 0, below: true };
    let gone = |table: TableRef, bottom| EditCmd::TableDeleteRows { table, top: 0, bottom };
    let line = |delta| EditCmd::TableMoveLine { table: t(), line: 1, delta };
    let sized = |table: TableRef, width, height| EditCmd::TableSet { table, width, height, dx: 0, dy: 0, placement: None };
    let even = |axis| EditCmd::TableEqualize { table: t(), range: r(0, 0, 1, 1), axis };
    let pad = CellPad { top: Some(1500), bottom: Some(1500), ..CellPad::default() };
    let long = || insert(at(2, 0, 0), &"긴 글 ".repeat(40));
    let enter = |k| EditCmd::SplitParagraph { at: at(k, 0, 1) };
    let split = EditCmd::TableSplit { table: t(), at: CellAt { row: 1, col: 0 }, into: Some([3, 1]) };
    // (이름, 요청들, 요청마다 표가 자라는가)
    let body: Vec<(&str, Vec<EditCmd>, &[Ordering])> = vec![
        ("줄 넣기", vec![row(t()), long()], &[Greater, Greater]),
        ("줄 지우기", vec![gone(t(), 0), enter(1)], &[Less, Equal]),
        ("열 넣기", vec![long(), EditCmd::TableInsertCol { table: t(), col: 1, right: true }], &[Greater]),
        ("열 지우기", vec![long(), EditCmd::TableDeleteCols { table: t(), left: 0, right: 0 }], &[Greater, Less]),
        ("합치기", vec![EditCmd::TableMerge { table: t(), range: r(0, 0, 1, 1) }, EditCmd::SplitParagraph { at: at(0, 0, 0) }], &[Greater, Greater]),
        ("나누기", vec![split], &[Greater]),
        ("금", vec![long(), line(-6000), even(EqualAxis::Width)], &[Greater]),
        ("안 여백", vec![EditCmd::TablePad { table: t(), range: r(1, 0, 1, 1), pad }, enter(2)], &[Greater, Greater]),
        ("높이", vec![high(t(), 1, 9000), enter(2), high(t(), 1, 3500), high(t(), 0, 9000)], &[Greater, Equal, Less, Greater]),
        ("높이를 같게", vec![even(EqualAxis::Height), enter(2), long()], &[Greater, Equal, Greater]),
        ("표 크기", vec![sized(t(), None, Some(16000)), enter(2), sized(t(), None, Some(12000))], &[Greater, Equal, Less]),
        ("표 너비", vec![long(), sized(t(), Some(24000), None)], &[Greater, Greater]),
    ];
    for x in [false, true] {
        let o = even_doc(x);
        let grows = |cmds: &[EditCmd], want: &[Ordering], what: &str| {
            let steps: Vec<Vec<EditCmd>> = cmds.iter().map(|c| vec![c.clone()]).collect();
            let high = there_and_back(&o, &[], &steps, what);
            let how: Vec<Ordering> = high.windows(2).map(|h| h[1].cmp(&h[0])).collect();
            assert_eq!(&how[..want.len()], want, "{what}: {high:?}");
        };
        for (name, cmds, want) in &body {
            grows(cmds, want, &format!("{name} hwpx {x}"));
        }
        let make = EditCmd::TableCreate { at: at(2, 0, 4), rows: 3, cols: 1 };
        let mut e = open(&o);
        e.apply(std::slice::from_ref(&make), 0).expect("안쪽 표");
        let holds = |p: &Paragraph| p.controls.iter().any(|c| matches!(c, Control::Table(_)));
        let para = table(&e).cells[2].paragraphs.iter().position(holds).expect("안쪽 표") as u32;
        let inner = || TableRef { cell: vec![CellStep { control: 0, cell: 2, para }], ..t() };
        let what = |name: &str| format!("안쪽 표 {name} hwpx {x}");
        grows(&[make.clone(), high(inner(), 1, 9000), high(inner(), 1, 3000)], &[Greater, Greater, Less], &what("높이"));
        grows(&[make.clone(), sized(inner(), None, Some(15000)), sized(inner(), None, Some(9000))], &[Greater, Greater, Less], &what("크기"));
        let rows = [make.clone(), row(inner()), gone(inner(), 1), EditCmd::TableDelete { table: inner() }];
        grows(&rows, &[Greater, Greater, Less, Less], &what("줄"));
    }
}

/// 칸의 링크·메모 글 가운데를 나누었다 되돌리면 표가 놓인 줄이 돌아온다. 같은 구역의 다른 문단을 고친 채 저장해도 받은 높이다. 누름틀의 값
/// 가운데는 나누지 않으며, 거절하면 표도 줄도 그대로다.
#[test]
fn a_split_inside_a_field_returns_with_the_row() {
    let source = open(&slot_fixture(false, SlotKind::Memo));
    let noted = |p: &&Paragraph| p.controls.iter().any(|c| matches!(c, Control::Field(f) if !f.memo_paragraphs.is_empty()));
    let cell = source.core_for_test().document().sections[0].paragraphs.iter().find(noted).expect("메모가 든 문단");
    for x in [false, true] {
        let click = table_doc(x, |core| {
            core.insert_click_here_field_at_by_path(0, 1, &[(0, 2, 0)], 2, "안내", "", "틀", true).expect("누름틀");
            core.insert_text_in_cell_by_path(0, 1, &[(0, 2, 0)], 2, "마바사").expect("누름틀 글");
        });
        let link = table_doc(x, |core| {
            let at = HyperlinkTarget { section: 0, para: 1, cell_path: vec![(0, 2, 0)] };
            core.insert_hyperlink_native(&at, 1, 4, "https://example.com/").expect("링크");
        });
        let memo = table_doc(x, |core| {
            let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
            t.cells[2].paragraphs[0] = cell.clone();
        });
        let mut e = open(&click);
        let was = layout(&e);
        assert_eq!(e.apply(&[EditCmd::SplitParagraph { at: at(2, 0, 3) }], 0).expect_err("값 가운데").code, ErrorCode::PartLocked);
        assert!(layout(&e) == was && save(&mut e) == click, "hwpx {x}: 거절하면 그대로다");
        for (name, o, offset) in [("링크", link, 2), ("메모", memo, 3)] {
            let split = EditCmd::SplitParagraph { at: at(2, 0, offset) };
            let steps = [vec![insert(body(2, 0), "뒤 ")], vec![split], vec![insert(at(2, 1, 0), "새")]];
            let high = there_and_back(&o, &[], &steps, &format!("{name} hwpx {x}"));
            assert!(high[1] == high[0] && high[2] > high[1], "{name} hwpx {x}: 줄이 늘면 표가 자란다 {high:?}");
        }
    }
}

fn whole(control: u32) -> TableRef {
    TableRef { section: 0, para: 1, control, cell: vec![] }
}

/// 그려진 표의 높이(HU).
fn drawn(e: &DocEngine, control: usize) -> i32 {
    let boxes = e.core_for_test().get_table_cell_bboxes_at_page_native(0, 1, control, 0).expect("칸 상자");
    let boxes: Vec<serde_json::Value> = serde_json::from_str(&boxes).expect("칸 상자");
    let n = |b: &serde_json::Value, k: &str| b[k].as_f64().expect("수");
    let top = boxes.iter().map(|b| n(b, "y")).fold(f64::MAX, f64::min);
    let end = boxes.iter().map(|b| n(b, "y") + n(b, "h")).fold(0.0, f64::max);
    ((end - top) * 75.0).round() as i32
}

/// 칸에 적힌 높이의 합(564)보다 표가 높은 문서. 한/글은 글이 칸보다 높으면 칸의 높이는 두고 표의 높이만 키운다.
fn grown_doc(hwpx: bool) -> Vec<u8> {
    let of = |high: u32| {
        table_doc(hwpx, |core| {
            let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
            t.cells.iter_mut().for_each(|c| c.height = 282);
            t.common.height = high;
            t.raw_ctrl_data[16..20].copy_from_slice(&high.to_le_bytes());
        })
    };
    let high = drawn(&open(&of(564)), 0);
    assert!(high > 2000, "글이 칸보다 높다 {high}");
    of(high as u32)
}

/// 글 때문에 자라 있던 표의 칸을 나누어도 표가 놓인 줄은 그려진 표의 높이다. 표에 줄이 늘지 않으면 높이도 그대로다.
#[test]
fn splitting_a_cell_of_a_grown_table_keeps_the_row() {
    let split = |row, col, into| EditCmd::TableSplit { table: whole(0), at: CellAt { row, col }, into: Some(into) };
    let merge = || EditCmd::TableMerge { table: whole(0), range: CellRange { top: 0, left: 1, bottom: 1, right: 1 } };
    // (이름, 요청들, 마지막 요청에 표의 높이가 그대로인가)
    let cases = [
        ("좌우로", vec![split(1, 0, [1, 2])], true),
        ("합친 칸을 위아래로", vec![merge(), split(0, 1, [2, 1])], true),
        ("합친 칸을 네 칸으로", vec![merge(), split(0, 1, [2, 2])], true),
        ("위아래로", vec![split(1, 0, [2, 1])], false),
        ("네 칸으로", vec![split(1, 0, [2, 2])], false),
        ("좌우로 나누고 글 넣기", vec![split(1, 0, [1, 2]), insert(at(2, 0, 0), &"긴 글 ".repeat(40))], false),
    ];
    for x in [false, true] {
        let o = grown_doc(x);
        for (name, cmds, same) in &cases {
            let what = format!("{name} hwpx {x}");
            let steps: Vec<Vec<EditCmd>> = cmds.iter().map(|c| vec![c.clone()]).collect();
            let mut e = open(&o);
            let mut highs = vec![drawn(&e, 0)];
            for (i, cmd) in cmds.iter().enumerate() {
                e.apply(std::slice::from_ref(cmd), 10_000 * i as u64).unwrap_or_else(|x| panic!("{what} {i}: {x:?}"));
                let (now, wrote) = (drawn(&e, 0), table(&e).common.height as i32);
                assert!((now - wrote).abs() <= 40, "{what} {i}: 그려진 높이 {now}, 적힌 높이 {wrote}");
                highs.push(now);
            }
            let last = highs[highs.len() - 1] - highs[highs.len() - 2];
            assert!(if *same { last.abs() <= 40 } else { last > 40 }, "{what}: {highs:?}");
            there_and_back(&o, &[], &steps, &what);
        }
    }
}

/// 이미 그 값인 것을 다시 주면 원본 바이트도, 그려지는 쪽도 그대로다. 바이트만 버리면 rhwp가 본문의 자리를 다른 규칙으로 놓는다
/// (`edited_look.rs`).
#[test]
fn nothing_to_do_keeps_the_bytes() {
    let mut e = open(&even_doc(false));
    let t = table(&e);
    let same = |c: u32| (at(c, 0, 0), at(c, 0, 1));
    let pad = |p: &rhwp::model::Padding| CellPad { left: Some(p.left as u16), right: Some(p.right as u16), top: Some(p.top as u16), bottom: Some(p.bottom as u16) };
    let r = CellRange { top: 1, left: 0, bottom: 1, right: 0 };
    let style = u32::from(t.cells[2].paragraphs[0].style_id);
    let brush = e.copy_format(&at(2, 0, 0), &at(2, 0, 1)).expect("뜨기");
    let (start, end) = same(2);
    let cases = [
        ("같은 안 여백", EditCmd::TablePad { table: whole(0), range: r, pad: pad(&t.cells[2].padding) }),
        ("같은 스타일", EditCmd::ApplyStyle { start: start.clone(), end: end.clone(), style }),
        ("같은 서식 옮기기", EditCmd::PasteFormat { start, end, brush: Some(brush) }),
        ("같은 줄 높이", EditCmd::TableRowHeight { table: whole(0), top: 1, bottom: 1, height: t.cells[2].height }),
    ];
    let kept = |e: &DocEngine| {
        let sec = &e.core_for_test().document().sections[0];
        (sec.raw_stream.is_some(), sec.raw_provenance.is_some())
    };
    let svg = |e: &DocEngine| e.core_for_test().render_page_svg_native(0).expect("그리기");
    assert_eq!(kept(&e), (true, true), "받은 구역");
    let (was, page) = (layout(&e), svg(&e));
    for (name, cmd) in cases {
        let done = e.apply(&[cmd], 0).unwrap_or_else(|x| panic!("{name}: {x:?}"));
        assert_eq!(done.revision, 0, "{name}: 할 일이 없다");
        assert_eq!(kept(&e), (true, true), "{name}: 원본 바이트와 봉인");
        assert!(layout(&e) == was && svg(&e) == page, "{name}: 그려지는 쪽");
    }
}

/// 한 문단에 높이가 같은 표 둘이 저마다 한 줄에 글자처럼 놓인 문서.
fn twin_doc(hwpx: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&even_doc(false)).expect("열기");
    let twin = core.document().sections[0].paragraphs[1].controls[0].clone();
    put_mark(&mut core, &body(1, 0), twin);
    let sec = &mut core.document_mut().sections[0];
    let mut second = sec.paragraphs[1].line_segs[0].clone();
    let down = second.line_height + second.line_spacing;
    (second.text_start, second.vertical_pos) = (8, second.vertical_pos + down);
    sec.paragraphs[1].line_segs.push(second);
    sec.paragraphs[2..].iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.vertical_pos += down);
    sec.raw_stream = None;
    export(&core, hwpx)
}

/// 높이가 같은 두 표 가운데 하나만 고치면 그 표가 놓인 줄만 움직인다.
#[test]
fn each_of_two_tables_moves_its_own_row() {
    let cell = |control, cell| TextPos { cell: vec![CellStep { control, cell, para: 0 }], ..body(1, 1) };
    for (x, which) in [(false, 1), (true, 1), (false, 0), (true, 0)] {
        let what = format!("표 {which} hwpx {x}");
        let o = twin_doc(x);
        let mut e = open(&o);
        let rows = |e: &DocEngine| {
            let doc = e.core_for_test().document();
            let high = |c: &Control| if let Control::Table(t) = c { t.common.height as i32 + i32::from(t.outer_margin_top) + i32::from(t.outer_margin_bottom) } else { panic!("표") };
            let p = &doc.sections[0].paragraphs[1];
            (p.controls.iter().map(high).collect::<Vec<_>>(), lines(p), lines(&doc.sections[0].paragraphs[2])[0].0)
        };
        let was = rows(&e);
        assert!(was.0.len() == 2 && was.0[0] == was.0[1] && was.1.len() == 2 && was.1.iter().all(|l| l.2 == was.0[0]), "{what}: 시험 문서 {was:?}");
        let steps = [
            EditCmd::TableInsertRow { table: whole(which), row: 1, below: true },
            insert(cell(which, 3), &"긴 글 ".repeat(40)),
            EditCmd::TableDeleteRows { table: whole(which), top: 0, bottom: 0 },
        ];
        let mut seen = vec![was.clone()];
        for (i, cmd) in steps.into_iter().enumerate() {
            e.apply(&[cmd], 10_000 * i as u64).unwrap_or_else(|x| panic!("{what} {i}: {x:?}"));
            let now = rows(&e);
            assert_ne!(now.0[which as usize], seen[i].0[which as usize], "{what} {i}: 표의 높이가 달라진다");
            assert_eq!(now.0[1 - which as usize], was.0[0], "{what} {i}: 다른 표의 높이");
            let texts: Vec<i32> = now.1.iter().map(|l| l.2).collect();
            assert_eq!(texts, now.0, "{what} {i}: 줄마다 제 표의 높이");
            let gap = |r: &(Vec<i32>, Vec<Line>, i32)| (r.1[1].0 - r.1[0].0 - r.1[0].2, r.2 - r.1[1].0 - r.1[1].2);
            assert_eq!(gap(&now), gap(&was), "{what} {i}: 줄 사이와 뒤 문단 {now:?}");
            let again = rows(&open(&save(&mut e)));
            assert_eq!((&again.1, again.2), (&now.1, now.2), "{what} {i}: 다시 연 저장본");
            seen.push(now);
        }
        for want in seen.iter().rev().skip(1) {
            e.undo(1_000_000).expect("되돌리기").expect("기록");
            assert_eq!(&rows(&e), want, "{what}: 되돌린 배치");
        }
        assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
        for want in &seen[1..] {
            e.redo(2_000_000).expect("다시 하기").expect("기록");
            assert_eq!(&rows(&e), want, "{what}: 다시 한 배치");
        }
    }
}

/// 칸마다 6,206, 표는 12,412로 넉넉히 적힌 표. 칸 2의 글 앞에 `text`가 더 있다.
fn roomy_doc(hwpx: bool, text: &str) -> Vec<u8> {
    high_doc(hwpx, text, 6206)
}

/// 칸마다 `high`, 표는 그 두 배로 적힌 표.
fn high_doc(hwpx: bool, text: &str, high: u32) -> Vec<u8> {
    table_doc(hwpx, |core| {
        if !text.is_empty() {
            core.insert_text_in_cell_by_path(0, 1, &[(0, 2, 0)], 0, text).expect("칸 글");
        }
        let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
        t.cells.iter_mut().for_each(|c| c.height = high);
        t.common.height = high * 2;
        t.raw_ctrl_data[16..20].copy_from_slice(&(high * 2).to_le_bytes());
    })
}

/// 화면에 그려진 (윗줄, 아랫줄)의 높이.
fn drawn_rows(e: &DocEngine) -> [i32; 2] {
    let boxes = e.core_for_test().get_table_cell_bboxes_at_page_native(0, 1, 0, 0).expect("칸 상자");
    let boxes: Vec<serde_json::Value> = serde_json::from_str(&boxes).expect("칸 상자");
    [0, 2].map(|k: usize| (boxes[k]["h"].as_f64().expect("수") * 75.0).round() as i32)
}

/// 칸 `k`의 글과 위아래 여백의 높이.
fn filled(e: &DocEngine, k: usize) -> i32 {
    let t = table(e);
    let end = t.cells[k].paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| l.vertical_pos + l.line_height).max().expect("줄");
    end + t.cells[k].effective_vertical_padding_hu(&t.padding)
}

fn near(a: i32, b: i32) -> bool {
    (a - b).abs() <= 12
}

/// 넉넉히 둔 칸의 글이 칸을 넘겨 자라면 표도 그만큼 자란다. 다른 줄의 빈 자리를 빼앗아 적힌 높이에 눌러 담지 않는다. 글을 도로 빼면
/// 표도 돌아온다.
#[test]
fn a_roomy_table_grows_with_its_text() {
    let long = "긴 글 ".repeat(40);
    let split = |para| vec![EditCmd::SplitParagraph { at: at(2, para, if para == 0 { 2 } else { 0 }) }];
    let join = |para| vec![EditCmd::JoinWithPrevious { at: at(2, para, 0) }];
    let cases: Vec<(&str, Vec<Vec<EditCmd>>)> = vec![
        ("큰 글자", vec![vec![chars(at(2, 0, 0), 1, size(8000))], vec![chars(at(2, 0, 0), 1, size(1000))]]),
        ("윗줄의 Enter 다섯", (0..5).map(|p| vec![EditCmd::SplitParagraph { at: at(1, p, 0) }]).collect()),
        ("Enter 여섯", (0..6).map(split).chain((1..7).rev().map(join)).collect()),
        ("긴 글", vec![vec![insert(at(2, 0, 2), &long)], vec![erase(at(2, 0, 2), 2 + long.chars().count() as u32)]]),
        ("긴 글과 색", vec![vec![insert(at(2, 0, 2), &long), chars(at(0, 0, 0), 1, red())]]),
    ];
    for x in [false, true] {
        let o = roomy_doc(x, "");
        for (name, steps) in &cases {
            let what = format!("hwpx={x} {name}");
            there_and_back(&o, &[], steps, &what);
            let mut e = open(&o);
            let mut most = 0;
            for (i, cmds) in steps.iter().enumerate() {
                e.apply(cmds, i as u64 * 10_000).expect("고침");
                let want = [filled(&e, 1).max(6206), filled(&e, 2).max(6206)];
                let (rows, high) = (drawn_rows(&e), table(&e).common.height as i32);
                assert!(near(rows[0], want[0]) && near(rows[1], want[1]) && near(high, want[0] + want[1]), "{what} {i}: 줄 {rows:?} 표 {high}, 바른 값 {want:?}");
                most = most.max(high);
            }
            assert!((12_412 + 1000..12_412 * 3 / 2).contains(&most), "{what}: 1.5배 안에서 자란다 {most}");
        }
    }
}

/// 취소선과 형광펜은 줄을 바꾸지 않으므로 글로 자란 표의 칸에 입혀도 표가 그대로다. 글을 넣고 키우는 일과 한 요청에 들면 구역을 다시 조판해
/// 고친 표시가 지워지지만, 표의 높이는 하나씩 한 것과 같다.
#[test]
fn strikes_and_highlights_keep_the_height() {
    let long = "긴 글 ".repeat(40);
    let deco = |from: TextPos, to| chars(from, to, CharProps { strike: Some(true), shade: Some("#ffff00".into()), ..CharProps::default() });
    for x in [false, true] {
        for (name, o) in [("꼭 맞는 표", table_doc(x, |_| ())), ("넉넉한 표", roomy_doc(x, ""))] {
            let what = format!("hwpx={x} {name}");
            let apart = [
                vec![insert(at(2, 0, 2), &long)],
                vec![deco(at(2, 0, 0), 4)],
                vec![deco(at(3, 0, 0), 2), deco(at(2, 0, 1), 3)],
                vec![chars(at(2, 0, 0), 1, size(3000))],
                vec![deco(body(2, 0), 3), deco(at(1, 0, 0), 1)],
            ];
            let high = there_and_back(&o, &[], &apart, &what);
            assert!(high[1] > high[0] + 1000 && high[4] > high[3], "{what}: 글과 큰 글자는 표를 키운다 {high:?}");
            assert_eq!((high[2], high[3], high[5]), (high[1], high[1], high[4]), "{what}: 꾸밈은 표를 그대로 둔다");
            for (turn, once) in [apart.concat(), apart.iter().rev().flatten().cloned().collect()].into_iter().enumerate() {
                let one = there_and_back(&o, &[], &[once], &format!("{what}, 한 요청({turn})"));
                assert_eq!(one[1], high[5], "{what}, 한 요청({turn}): 하나씩 한 것과 같은 높이");
            }
        }
    }
}

/// 조합하는 글도 같다. 조합이 짧아지면 표도 따라 줄고, 버리면 받은 바이트다.
#[test]
fn a_roomy_table_follows_a_composition() {
    let long = "긴 글 ".repeat(40);
    for x in [false, true] {
        let o = roomy_doc(x, "");
        let mut e = open(&o);
        let was = layout(&e);
        for text in ["긴", &long, "긴", &long, &long[..long.len() / 2], &long] {
            e.compose(&at(2, 0, 2), text).expect("조합");
            let want = 6206 + filled(&e, 2).max(6206);
            let now = layout(&e);
            assert!(near(now.0 as i32, want), "hwpx={x} 글 {}자: 표 {}, 바른 값 {want}", text.chars().count(), now.0);
            sits(&now, &was, &e, &format!("hwpx={x} 조합"));
        }
        e.compose(&at(2, 0, 2), "").expect("조합 버리기");
        assert_eq!(layout(&e), was, "hwpx={x}: 버린 뒤의 배치");
        assert!(save(&mut e) == o, "hwpx={x}: 버린 뒤의 저장본");
    }
}

/// 받을 때부터 적힌 높이에 눌려 있던 표는 자란 만큼만 자란다.
#[test]
fn a_pressed_table_grows_by_what_was_added() {
    for x in [false, true] {
        let what = format!("hwpx={x}");
        let o = roomy_doc(x, &"긴 글 ".repeat(25));
        let e = open(&o);
        let (was, text) = (drawn_rows(&e), filled(&e, 2));
        assert!(text > 6206 + 1000 && near(was[0] + was[1], 12_412), "{what}: 눌려 있는 시험 문서 {was:?} 글 {text}");
        let steps = [vec![EditCmd::SplitParagraph { at: at(2, 0, 0) }], vec![insert(at(0, 0, 0), "가")]];
        let highs = there_and_back(&o, &[], &steps, &what);
        let mut e = open(&o);
        e.apply(&steps[0], 0).expect("나누기");
        let grown = filled(&e, 2) - text;
        assert!(grown > 1000 && near(highs[1] as i32, 12_412 + grown) && highs[2] == highs[1], "{what}: {highs:?} 자란 글 {grown}");
        assert!(near(drawn_rows(&e)[0], was[0]), "{what}: 고치지 않은 줄 {was:?} -> {:?}", drawn_rows(&e));
    }
}

/// 큰 글자와 작은 글자, 가운데 문단이 번갈아 나오는 세 문단을 서식까지 뜬다.
fn clip() -> Rich {
    let mut e = open(&edit_fixture(EditFixture::Plain { pages: 1 }));
    let mut cmds = Vec::new();
    for p in 0..3 {
        cmds.push(insert(body(p, 0), "큰 글 작은 글"));
        cmds.push(chars(body(p, 0), 3, size(2400 + 400 * p)));
    }
    cmds.push(paras(body(1, 0), ParaProps { align: Some(Align::Center), line_spacing: Some(LineSpacing::Percent(200)), ..ParaProps::default() }));
    e.apply(&cmds, 0).expect("뜰 글");
    e.copy_rich(&body(0, 0), &body(2, 7)).expect("뜨기").expect("뜬 것").0.away()
}

fn paste(at: TextPos, rich: &Rich) -> EditCmd {
    EditCmd::PasteRich { at, after: None, clip: 0, rich: Some(rich.clone()) }
}

/// 서식까지 붙이면 잇단 모양을 한 번에 입힌다. 그때도 표와 표가 놓인 줄과 뒤 문단이 함께 움직이고, 되돌리면 표의 높이와 바이트가, 다시
/// 하면 붙인 뒤의 배치가 돌아온다. 그림 옆 본문까지 한 요청에 고쳐 구역을 다시 조판해도 같다.
#[test]
fn a_paste_with_looks_moves_the_row() {
    let rich = clip();
    for x in [false, true] {
        let o = table_doc(x, |_| {});
        let steps = [
            vec![paste(at(2, 0, 2), &rich)],
            // 붙인 바로 뒤에 치는 글에는 붙이는 자리의 모양을 입힌다.
            vec![insert(at(2, 2, 7), &"이어 친 글 ".repeat(8))],
            vec![paste(at(3, 0, 1), &rich), insert(body(2, 0), "본문")],
            vec![chars(at(2, 0, 0), 3, size(4000)), paste(at(3, 0, 0), &rich)],
        ];
        let high = there_and_back(&o, &[], &steps, &format!("hwpx={x} 서식까지 붙이기"));
        assert!(high[0] < high[1] && high[1] < high[2] && high[3] < high[4], "hwpx={x}: 표가 자란다 {high:?}");
    }
}

/// 넉넉한 표에 서식까지 붙여도 표는 글이 자란 만큼 자라고, 붙인 바로 뒤에 조합하는 글에도 따라간다.
#[test]
fn a_roomy_table_grows_with_a_paste() {
    let rich = clip();
    for x in [false, true] {
        let o = roomy_doc(x, "");
        let mut e = open(&o);
        let was = layout(&e);
        let want = |e: &DocEngine| 6206 + filled(e, 2).max(6206);
        e.apply(&[paste(at(2, 0, 2), &rich)], 0).expect("붙이기");
        let pasted = layout(&e);
        assert!(near(pasted.0 as i32, want(&e)), "hwpx={x}: 표 {}, 바른 값 {}", pasted.0, want(&e));
        sits(&pasted, &was, &e, &format!("hwpx={x} 붙이기"));
        for text in ["긴", &"긴 글 ".repeat(40)] {
            e.compose(&at(2, 2, 7), text).expect("조합");
            assert!(near(layout(&e).0 as i32, want(&e)), "hwpx={x} 조합 {}자: 표 {}, 바른 값 {}", text.len(), layout(&e).0, want(&e));
            sits(&layout(&e), &was, &e, &format!("hwpx={x} 조합"));
        }
        e.compose(&at(2, 2, 7), "").expect("조합 버리기");
        assert_eq!(layout(&e), pasted, "hwpx={x}: 조합을 버린 배치");
        assert_eq!(layout(&open(&save(&mut e))).0, pasted.0, "hwpx={x}: 저장본의 표");
        e.undo(0).expect("되돌리기").expect("기록");
        assert_eq!(layout(&e), was, "hwpx={x}: 되돌린 배치");
        assert!(save(&mut e) == o, "hwpx={x}: 되돌린 저장본");
        e.redo(0).expect("다시 하기").expect("기록");
        assert_eq!(layout(&e), pasted, "hwpx={x}: 다시 한 배치");
    }
}

/// 넉넉한 표 뒤로 한 쪽이 꽉 차고 다음 쪽이 이어지는 문서. 받은 문서처럼 줄의 세로 자리를 쪽마다 맨 위부터 센다. `free`만큼 쪽 끝을
/// 비우고, `next`는 다음 쪽 첫 문단의 나누기, `note`면 표 뒤 문단에 긴 각주가 있다.
fn paged_doc(hwpx: bool, free: i32, next: ColumnBreakType, note: bool) -> Vec<u8> {
    let mut e = open(&high_doc(hwpx, "", 12_000));
    if note {
        let made = e.apply(&[EditCmd::MakeNote { at: body(2, 0), after: None }], 0).expect("각주");
        e.apply(&[insert(made.caret.pos, &"긴 각주 글 ".repeat(60))], 10_000).expect("각주 글");
    }
    fill(&mut e, 2..45);
    paged(&mut e, hwpx, free, next, 1)
}

/// 문단 `at`들 뒤에 글 문단을 하나씩 더한다.
fn fill(e: &mut DocEngine, at: std::ops::Range<usize>) {
    let core = e.core_mut_for_test();
    for p in at {
        let end = core.document().sections[0].paragraphs[p].text.chars().count();
        core.split_paragraph_native(0, p, end, None).expect("문단");
        core.insert_text_native(0, p + 1, 0, "이어지는 문단").expect("글");
    }
}

/// 받은 문서처럼 줄의 세로 자리를 쪽마다 맨 위부터 센다. 앞의 `turns`쪽은 끝을 `free`만큼 비우고, `next`는 새 쪽 첫 문단의 나누기다.
fn paged(e: &mut DocEngine, hwpx: bool, free: i32, next: ColumnBreakType, turns: usize) -> Vec<u8> {
    let core = e.core_mut_for_test();
    clear_synth_lines(core);
    let sec = &mut core.document_mut().sections[0];
    let page = PageAreas::from_page_def_for_page(&sec.section_def.page_def, 1).body_area;
    let notes: i32 = sec.paragraphs.iter().flat_map(|p| &p.controls).map(|c| match c {
        Control::Footnote(n) => n.paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| l.line_height + l.line_spacing).sum::<i32>() + 2000,
        _ => 0,
    }).sum();
    let bottom = page.bottom - page.top - notes - free;
    let (mut y, mut turned) = (0, 0);
    for p in &mut sec.paragraphs {
        p.source_line_seg_vertical_pos = None;
        for l in &mut p.line_segs {
            if y + l.line_height > bottom && turned < turns {
                (y, turned) = (0, turned + 1);
                p.column_type = next;
            }
            l.vertical_pos = y;
            y += l.line_height + l.line_spacing;
        }
    }
    assert_eq!(turned, turns, "쪽이 넘어가는 시험 문서");
    export(core, hwpx)
}

/// 표가 자라 받은 쪽의 끝을 넘기게 되면 자라지 않고 적힌 높이에 눌려 있는다. 자라면 화면은 밀려난 문단에 다음 쪽을 잇는데 다시 연
/// 저장본은 쪽을 한 번 더 나눈다. 쪽에 자리가 있거나, 다음 쪽이 쪽 나누기로 시작하면 자란다.
#[test]
fn a_roomy_table_does_not_break_a_received_page() {
    use ColumnBreakType::{None as Flow, Page};
    let long = "긴 글 ".repeat(80);
    let mut wrong = Vec::new();
    for x in [false, true] {
        for (name, free, next, note, grows) in [
            ("꽉 찬 쪽", 0, Flow, false, false),
            ("자리가 있는 쪽", 15_000, Flow, false, true),
            ("쪽 나누기가 뒤따르는 쪽", 0, Page, false, true),
            ("각주가 자리를 쓰는 쪽", 6000, Flow, true, false),
        ] {
            let what = format!("hwpx={x} {name}");
            let o = paged_doc(x, free, next, note);
            let mut e = open(&o);
            let (was, pages) = (table(&e).common.height, e.page_count());
            for (i, cmd) in [insert(at(2, 0, 2), &long), chars(at(2, 0, 0), 2, size(1100))].into_iter().enumerate() {
                e.apply(&[cmd], i as u64 * 10_000).expect("고침");
                let saved = open(&save(&mut e));
                if saved.page_count() != e.page_count() || table(&saved).common.height != table(&e).common.height {
                    wrong.push(format!("{what} {i}: 쪽 {pages}>{} 다시 {}, 표 {was}>{} 다시 {}", e.page_count(), saved.page_count(), table(&e).common.height, table(&saved).common.height));
                }
            }
            if (table(&e).common.height > was + 8000) != grows {
                wrong.push(format!("{what}: 표 {was}>{}", table(&e).common.height));
            }
            e.undo(1_000_000).expect("되돌리기").expect("기록");
            e.undo(1_000_000).expect("되돌리기").expect("기록");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

/// 단위 안에서 병합하는 표는 줄 수가 그대로면 저장이 적힌 높이를 지킨다. 화면의 표도 그대로 두어 다시 연 저장본과 같게 한다. 줄이
/// 늘면 둘 다 자란다.
#[test]
fn a_table_whose_height_is_kept_on_save_stays() {
    let mut wrong = Vec::new();
    for x in [false, true] {
        let o = inner_table(roomy_doc(x, ""), x);
        let mut e = open(&o);
        let was = table(&e).common.height;
        for (i, (cmd, grows)) in [(chars(at(2, 0, 0), 1, size(6500)), false), (insert(at(2, 0, 2), &"긴 글 ".repeat(40)), true)].into_iter().enumerate() {
            e.apply(&[cmd], i as u64 * 10_000).expect("고침");
            let (now, saved) = (table(&e).common.height, table(&open(&save(&mut e))).common.height);
            if saved != now || (now > was + 1000) != grows {
                wrong.push(format!("hwpx={x} {i}: 표 {was}>{now} 다시 {saved}"));
            }
        }
        e.undo(1_000_000).expect("되돌리기").expect("기록");
        e.undo(1_000_000).expect("되돌리기").expect("기록");
        assert!(save(&mut e) == o, "hwpx={x}: 되돌린 저장본");
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

/// 문단 1의 줄마다 (글자 높이, 그 줄에 놓인 표마다 바깥 여백까지의 높이). 표는 모두 글자처럼 놓여 있고 줄마다 `each`개다.
fn row_tables(e: &DocEngine, each: usize) -> Vec<(i32, Vec<i32>)> {
    let p = &e.core_for_test().document().sections[0].paragraphs[1];
    let high = |c: &Control| match c {
        Control::Table(t) => Some(t.common.height as i32 + i32::from(t.outer_margin_top) + i32::from(t.outer_margin_bottom)),
        _ => None,
    };
    let highs: Vec<i32> = p.controls.iter().filter_map(high).collect();
    p.line_segs.iter().zip(highs.chunks(each)).map(|(l, t)| (l.text_height, t.to_vec())).collect()
}

/// 문단 1의 줄 끝에서 뒤 문단까지.
fn gap_below(e: &DocEngine) -> i32 {
    let paras = &e.core_for_test().document().sections[0].paragraphs;
    let last = paras[1].line_segs.last().expect("줄");
    paras[2].line_segs[0].vertical_pos - last.vertical_pos - last.line_height
}

/// 글자처럼 놓인 표에 캡션이 달린 문서. 줄은 표와 캡션을 함께 담는다.
fn caption_doc(hwpx: bool) -> Vec<u8> {
    const CAPTION: i32 = 2000;
    let mut core = DocumentCore::from_bytes(&high_doc(hwpx, "", 9600)).expect("열기");
    let sec = &mut core.document_mut().sections[0];
    let Control::Table(t) = &mut sec.paragraphs[1].controls[0] else { panic!("표") };
    let mut title = t.cells[1].paragraphs[0].clone();
    title.insert_text_at(0, "표 제목");
    t.caption = Some(Caption { direction: CaptionDirection::Bottom, spacing: 1000, max_width: t.common.width, paragraphs: vec![title], ..Caption::default() });
    t.common.attr |= 1 << 29;
    let line = &mut sec.paragraphs[1].line_segs[0];
    (line.line_height, line.text_height) = (line.line_height + CAPTION, line.text_height + CAPTION);
    sec.paragraphs[2..].iter_mut().flat_map(|p| &mut p.line_segs).for_each(|l| l.vertical_pos += CAPTION);
    sec.raw_stream = None;
    export(&core, hwpx)
}

/// 한 줄에 표 둘이 나란히 놓인 문서. 앞 표의 높이는 `low`의 두 배, 뒤 표는 `high`의 두 배다.
fn abreast_doc(hwpx: bool, low: u32, high: u32) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&high_doc(false, "", high)).expect("열기");
    let thin = |c: &mut Control, high: Option<u32>| {
        let Control::Table(t) = c else { panic!("표") };
        t.cells.iter_mut().for_each(|c| c.width = 9000);
        t.common.width = 18_000;
        t.raw_ctrl_data[12..16].copy_from_slice(&18_000u32.to_le_bytes());
        if let Some(high) = high {
            t.cells.iter_mut().for_each(|c| c.height = high);
            t.common.height = high * 2;
            t.raw_ctrl_data[16..20].copy_from_slice(&(high * 2).to_le_bytes());
        }
    };
    let mut twin = core.document().sections[0].paragraphs[1].controls[0].clone();
    thin(&mut twin, Some(low));
    put_mark(&mut core, &body(1, 0), twin);
    let sec = &mut core.document_mut().sections[0];
    let of = |c: &Control| if let Control::Table(t) = c { t.common.height } else { 0 };
    sec.paragraphs[1].controls.sort_by_key(|c| of(c) != low * 2);
    sec.paragraphs[1].controls.iter_mut().for_each(|c| thin(c, None));
    sec.raw_stream = None;
    export(&core, hwpx)
}

/// 문단 1의 `control`번 표의 칸.
fn cell_of(control: u32, cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { cell: vec![CellStep { control, cell, para }], ..body(1, offset) }
}

/// 표가 자라도 표가 놓인 줄이 따라오지 못하면 늘이지 않는다: 캡션이 달린 표, 한 줄의 더 높은 표를 넘어서는 낮은 표. 낮은 표도 줄 안에서는
/// 자란다. 어느 때든 줄은 표를 담고, 뒤 문단은 받은 만큼 떨어져 있고, 저장본도 같다.
#[test]
fn a_table_grows_only_as_far_as_its_line() {
    let mut wrong = Vec::new();
    for x in [false, true] {
        for (name, o, each, times) in [("캡션", caption_doc(x), 1, 8), ("낮은 표", abreast_doc(x, 9600, 12_000), 2, 10), ("높은 표", abreast_doc(x, 9600, 12_000), 2, 10)] {
            let which = u32::from(name == "높은 표");
            let mut e = open(&o);
            let (was, below) = (row_tables(&e, each), gap_below(&e));
            assert_eq!((was.len(), was[0].1.len()), (1, each), "hwpx={x} {name}: 시험 문서");
            let slack = was[0].0 - was[0].1.iter().max().expect("표");
            let splits = (0..times).map(|p| EditCmd::SplitParagraph { at: cell_of(which, 2, p, 0) });
            let joins = (1..=times).rev().map(|p| EditCmd::JoinWithPrevious { at: cell_of(which, 2, p, 0) });
            let mut most = 0;
            for (i, cmd) in splits.chain(joins).enumerate() {
                e.apply(&[cmd], i as u64 * 10_000).expect("고침");
                let now = row_tables(&e, each);
                let tall = *now[0].1.iter().max().expect("표");
                if now[0].0 - tall != slack || gap_below(&e) != below {
                    wrong.push(format!("hwpx={x} {name} {i}: 줄 {} 표 {:?} (처음 {was:?}), 뒤 {} (처음 {below})", now[0].0, now[0].1, gap_below(&e)));
                }
                let again = open(&save(&mut e));
                if (row_tables(&again, each), gap_below(&again)) != (now.clone(), gap_below(&e)) {
                    wrong.push(format!("hwpx={x} {name} {i}: 저장본 {:?} 화면 {now:?}", row_tables(&again, each)));
                }
                most = most.max(now[0].1[which as usize]);
            }
            // 열 줄이면 낮은 표는 높은 표를 넘어선다. 줄 안에 드는 아홉 줄까지만 자란다.
            let was_high = was[0].1[which as usize];
            let want = match name {
                "캡션" => was_high..was_high + 100,
                "낮은 표" => was_high + 4000..was[0].0,
                _ => was_high + 4000..i32::MAX,
            };
            if !want.contains(&most) {
                wrong.push(format!("hwpx={x} {name}: 표 {was_high}에서 가장 높을 때 {most}"));
            }
            if !near(row_tables(&e, each)[0].1[which as usize], was_high) {
                wrong.push(format!("hwpx={x} {name}: 도로 합친 뒤 {:?} 처음 {was:?}", row_tables(&e, each)));
            }
            (0..times * 2).for_each(|_| drop(e.undo(1_000_000).expect("되돌리기").expect("기록")));
            assert!(save(&mut e) == o, "hwpx={x} {name}: 되돌린 저장본");
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 다른 도구가 만든 문서에는 줄 배치가 없다. 저장본에도 줄을 적지 않으므로 다시 열면 rhwp가 자란 표에 맞춰 줄을 새로 잰다. 화면의 표와 줄도
/// 함께 자라, 뒤 문단이 다시 연 저장본과 같은 자리에 놓인다.
#[test]
fn a_table_whose_line_is_not_saved_grows_with_it() {
    let mut wrong = Vec::new();
    for (x, from) in [(true, 0), (true, 1), (false, 0), (false, 1)] {
        let mut core = DocumentCore::from_bytes(&high_doc(x, "", 9600)).expect("열기");
        let sec = &mut core.document_mut().sections[0];
        sec.paragraphs[from..].iter_mut().for_each(|p| p.line_segs.clear());
        sec.raw_stream = None;
        let o = export(&core, x);
        let mut e = open(&o);
        let what = format!("hwpx={x} 문단 {from}부터 줄 없음");
        let see = |e: &DocEngine| {
            let p = &e.core_for_test().document().sections[0].paragraphs[1];
            let Control::Table(t) = &p.controls[0] else { panic!("표") };
            (t.common.height, p.line_segs.last().map(|l| l.text_height), e.page_count(), first_line(e, 2))
        };
        let was = see(&e);
        for p in 0..8 {
            e.apply(&[EditCmd::SplitParagraph { at: cell_of(0, 2, p, 0) }], u64::from(p) * 10_000).expect("나누기");
            let (now, again) = (see(&e), see(&open(&save(&mut e))));
            if now != again {
                wrong.push(format!("{what} {p}: 화면 {now:?} 저장본 {again:?} 처음 {was:?}"));
            }
        }
        if see(&e).0 < was.0 + 4000 {
            wrong.push(format!("{what}: 표 {:?} 처음 {was:?}", see(&e)));
        }
        (0..8).for_each(|_| drop(e.undo(1_000_000).expect("되돌리기").expect("기록")));
        assert_eq!(see(&e), was, "{what}: 되돌린 자리");
        assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 본문 문단 `para`의 첫 줄이 그려진 자리(1/10 픽셀).
fn first_line(e: &DocEngine, para: usize) -> Option<i64> {
    fn walk(n: &RenderNode, para: usize) -> Option<i64> {
        match &n.node_type {
            RenderNodeType::Table(_) => None,
            RenderNodeType::TextLine(l) if l.para_index == Some(para) => Some((n.bbox.y * 10.0).round() as i64),
            _ => n.children.iter().find_map(|c| walk(c, para)),
        }
    }
    walk(&e.core_for_test().build_page_render_tree(0).expect("쪽").root, para)
}

/// 한 줄에 놓인 같은 높이의 두 표를 한 요청으로 함께 키우면 줄은 더 자란 표만큼만 자란다. 하나만 도로 줄여도 줄은 남은 표를 담는다.
#[test]
fn two_tables_on_a_line_grow_together() {
    let mut wrong = Vec::new();
    for x in [false, true] {
        let o = abreast_doc(x, 6206, 6206);
        let mut e = open(&o);
        let below = gap_below(&e);
        let (long, longer) = ("긴 글 ".repeat(14), "긴 글 ".repeat(20));
        let steps = [
            vec![insert(cell_of(1, 2, 0, 2), &long), insert(cell_of(0, 2, 0, 2), &longer)],
            vec![erase(cell_of(0, 2, 0, 2), 2 + longer.chars().count() as u32)],
            vec![erase(cell_of(1, 2, 0, 2), 2 + long.chars().count() as u32)],
        ];
        for (i, cmds) in steps.into_iter().enumerate() {
            e.apply(&cmds, i as u64 * 10_000).expect("고침");
            let now = row_tables(&e, 2);
            let again = open(&save(&mut e));
            if now[0].1.iter().max() != Some(&now[0].0) || gap_below(&e) != below || (i == 0) != (now[0].1[0] > 13_500 && now[0].1[1] > 13_500) {
                wrong.push(format!("hwpx={x} {i}: 줄과 표 {now:?}, 뒤 {} (처음 {below})", gap_below(&e)));
            }
            if (row_tables(&again, 2), gap_below(&again)) != (now.clone(), gap_below(&e)) {
                wrong.push(format!("hwpx={x} {i}: 저장본 {:?} 화면 {now:?}", row_tables(&again, 2)));
            }
        }
        (0..3).for_each(|_| drop(e.undo(1_000_000).expect("되돌리기").expect("기록")));
        assert!(save(&mut e) == o, "hwpx={x}: 되돌린 저장본");
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 받을 때부터 눌려 있던 표에서 조합하는 동안 단계마다의 배치는 그 글을 한 번에 넣은 것과 같다. 버리면 받은 바이트다.
#[test]
fn a_pressed_table_does_not_creep_while_composing() {
    let mut wrong = Vec::new();
    for x in [false, true] {
        let o = roomy_doc(x, &"긴 글 ".repeat(25));
        let mut e = open(&o);
        let was = layout(&e);
        let long = "긴 글 ".repeat(10);
        let texts = [format!("{long}ㄱ"), format!("{long}가"), format!("{long}각"), format!("{long}{long}가"), format!("{long}가"), "가".into(), format!("{long}각")];
        for (i, text) in texts.iter().enumerate() {
            e.compose(&at(2, 0, 2), text).expect("조합");
            let mut once = open(&o);
            once.apply(&[insert(at(2, 0, 2), text)], 0).expect("넣기");
            if layout(&e) != layout(&once) {
                wrong.push(format!("hwpx={x} {i}: 처음 {} 조합 {} 넣기 {}, 줄 {:?} {:?}", was.0, layout(&e).0, layout(&once).0, layout(&e).2[1], layout(&once).2[1]));
            }
        }
        e.compose(&at(2, 0, 2), "").expect("조합 버리기");
        assert_eq!(layout(&e), was, "hwpx={x}: 버린 뒤의 배치");
        assert!(save(&mut e) == o, "hwpx={x}: 버린 뒤의 저장본");
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 받을 때부터 눌려 있던 표에서 줄을 늘렸다 줄이기를 되풀이해도 표는 받은 높이로 돌아온다. 저장이 높이를 지키는 표도 화면과 저장본이 같다.
#[test]
fn a_pressed_table_returns_to_its_height() {
    let long = "긴 글 ".repeat(10);
    let split = EditCmd::SplitParagraph { at: at(2, 0, 0) };
    let join = EditCmd::JoinWithPrevious { at: at(2, 1, 0) };
    let more = "긴 글 ".repeat(60);
    let ways = [
        ("Enter", split.clone(), join.clone()),
        ("긴 글", insert(at(2, 0, 2), &long), erase(at(2, 0, 2), 2 + long.chars().count() as u32)),
        ("1.5배를 넘는 글", insert(at(2, 0, 2), &more), erase(at(2, 0, 2), 2 + more.chars().count() as u32)),
    ];
    let mut wrong = Vec::new();
    for x in [false, true] {
        let pressed = roomy_doc(x, &"긴 글 ".repeat(25));
        for (doc, o) in [("넓은 표", pressed.clone()), ("높이를 지키는 표", inner_table(pressed, x))] {
            for (name, grow, back) in &ways {
                let what = format!("hwpx={x} {doc} {name}");
                let mut e = open(&o);
                let was = layout(&e);
                let mut first = None;
                for round in 0..3u64 {
                    e.apply(std::slice::from_ref(grow), round * 20_000).expect("늘리기");
                    let now = layout(&e);
                    if now.0 < was.0 + 1000 || *first.get_or_insert(now.clone()) != now {
                        wrong.push(format!("{what} {round}: 늘린 높이 {} (받은 {}, 처음 늘린 {:?})", now.0, was.0, first.as_ref().map(|l: &Layout| l.0)));
                    }
                    e.apply(std::slice::from_ref(back), round * 20_000 + 10_000).expect("줄이기");
                    let (now, saved) = (layout(&e), layout(&open(&save(&mut e))));
                    if now != was || (saved.0, &saved.2[1..]) != (was.0, &was.2[1..]) {
                        wrong.push(format!("{what} {round}: 줄인 높이 {} 저장본 {} (받은 {}), 뒤 {:?} 받은 {:?}", now.0, saved.0, was.0, now.2[2], was.2[2]));
                    }
                }
                (0..6).for_each(|_| drop(e.undo(1_000_000).expect("되돌리기").expect("기록")));
                assert!(layout(&e) == was && save(&mut e) == o, "{what}: 되돌린 저장본");
                for i in 0..5 {
                    e.redo(2_000_000).expect("다시 하기").expect("기록");
                    let want = if i % 2 == 0 { first.as_ref() } else { Some(&was) };
                    if Some(&layout(&e)) != want {
                        wrong.push(format!("{what} 다시 하기 {i}: 높이 {} 바른 값 {:?}", layout(&e).0, want.map(|l| l.0)));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 받을 때부터 눌려 있던 표를 늘린 뒤 같은 문단의 글에 메모나 각주를 달면 그 문단의 개체가 하나 늘고, 표 앞이면 표의 번호도 밀린다. 그래도
/// 늘린 표의 처음 높이를 기억해, 도로 줄이면 받은 높이로 돌아온다.
#[test]
fn a_pressed_table_returns_to_its_height_after_a_note_beside_it() {
    const TEXT: &str = "가나다라마바";
    let find = |e: &DocEngine| e.core_for_test().document().sections[0].paragraphs[1].controls.iter().position(|c| matches!(c, Control::Table(_))).expect("표");
    let looks = |e: &DocEngine| {
        let paras = &e.core_for_test().document().sections[0].paragraphs;
        let Control::Table(t) = &paras[1].controls[find(e)] else { panic!("표") };
        let line = &paras[1].line_segs[0];
        (t.common.height, line.vertical_pos, line.line_height, paras[2].line_segs[0].vertical_pos)
    };
    let mut wrong = Vec::new();
    for x in [false, true] {
        for (place, before) in [("표 앞", true), ("표 뒤", false)] {
            let o = table_doc(x, |core| {
                // 글과 한 줄에 놓이게 좁힌다.
                let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[1].controls[0] else { panic!("표") };
                t.cells.iter_mut().for_each(|c| c.width = c.width * 3 / 4);
                t.common.width = t.common.width * 3 / 4;
                t.raw_ctrl_data[12..16].copy_from_slice(&t.common.width.to_le_bytes());
                core.insert_text_in_cell_by_path(0, 1, &[(0, 2, 0)], 0, &"긴 글 ".repeat(22)).expect("칸 글");
                core.insert_text_native(0, 1, 0, TEXT).expect("표 옆 글");
                let p = &mut core.document_mut().sections[0].paragraphs[1];
                let first = if before { 0 } else { 8 };
                p.char_offsets = (first..).take(TEXT.chars().count()).collect();
                let Control::Table(t) = &mut p.controls[0] else { panic!("표") };
                t.cells.iter_mut().for_each(|c| c.height = 6206);
                t.common.height = 12_412;
                t.raw_ctrl_data[16..20].copy_from_slice(&12_412u32.to_le_bytes());
            });
            let memo = EditCmd::AddMemo { start: body(1, 1), end: body(1, 3), text: "메모".into(), author: String::new(), time: None };
            let note = EditCmd::MakeNote { at: body(1, 2), after: None };
            for (name, put) in [("메모", memo), ("각주", note)].into_iter().filter(|(name, _)| x || *name == "각주") {
                let what = format!("hwpx={x} {place} {name}");
                let mut e = open(&o);
                let was = looks(&e);
                e.apply(&[EditCmd::SplitParagraph { at: at(2, 0, 0) }], 0).expect("늘리기");
                let grown = looks(&e);
                assert!(grown.0 > was.0 + 1000, "{what}: 늘린 높이 {grown:?} (받은 {was:?})");
                e.apply(&[put], 10_000).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                // 각주를 넣으면 rhwp가 그 문단의 줄을 다시 나누며 표를 세지 않는다. 여기서는 표의 높이만 본다.
                let seen = |l: (u32, i32, i32, i32)| if name == "각주" { (l.0, 0, 0, 0) } else { l };
                assert_eq!((find(&e), seen(looks(&e))), (usize::from(before), seen(grown)), "{what}: 단 뒤");
                e.apply(&[EditCmd::JoinWithPrevious { at: cell_of(find(&e) as u32, 2, 1, 0) }], 20_000).expect("줄이기");
                let (now, saved) = (looks(&e), looks(&open(&save(&mut e))));
                if seen(now) != seen(was) || seen(saved) != seen(was) {
                    wrong.push(format!("{what}: 받은 {was:?} 늘린 {grown:?} 줄인 {now:?} 저장본 {saved:?}"));
                }
                (0..3).for_each(|_| drop(e.undo(1_000_000).expect("되돌리기").expect("기록")));
                assert!(looks(&e) == was && save(&mut e) == o, "{what}: 되돌린 저장본");
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 줄 높이가 글에 꼭 맞아 빈 자리가 없는 `rows`줄 표의 문서. 쪽 끝이 `free`만큼 비어 있다.
fn tight_doc(hwpx: bool, rows: usize, caption: bool, free: i32) -> Vec<u8> {
    const CAPTION: i32 = 2000;
    let mut e = open(&high_doc(false, "", 5000));
    for i in 2..rows {
        e.apply(&[EditCmd::TableInsertRow { table: whole(0), row: 1, below: true }], i as u64 * 10_000).expect("줄");
    }
    let some = (2..rows as u32 * 2).map(|k| insert(at(k, 0, 0), "글")).collect::<Vec<_>>();
    e.apply(&some, 1_000_000).expect("칸 글");
    fill(&mut e, 2..45);
    clear_synth_lines(e.core_mut_for_test());
    let mut e = open(&export(e.core_for_test(), false));
    // 첫 줄은 rhwp가 글의 높이보다 조금 더 높게 그린다. 적힌 높이가 그보다 낮으면 그 차이로 이미 조금 눌린 표가 된다.
    let highs: Vec<i32> = (0..rows).map(|r| filled(&e, r * 2).max(filled(&e, r * 2 + 1)).max(if r == 0 { 4730 } else { 0 })).collect();
    let p = &mut e.core_mut_for_test().document_mut().sections[0].paragraphs[1];
    let Control::Table(t) = &mut p.controls[0] else { panic!("표") };
    t.cells.iter_mut().for_each(|c| c.height = highs[c.row as usize] as u32);
    let total: i32 = highs.iter().sum();
    t.common.height = total as u32;
    t.raw_ctrl_data[16..20].copy_from_slice(&total.to_le_bytes());
    let mut high = total + i32::from(t.outer_margin_top) + i32::from(t.outer_margin_bottom);
    if caption {
        let mut title = t.cells[1].paragraphs[0].clone();
        title.insert_text_at(0, "표 제목");
        t.caption = Some(Caption { direction: CaptionDirection::Bottom, spacing: 1000, max_width: t.common.width, paragraphs: vec![title], ..Caption::default() });
        t.common.attr |= 1 << 29;
        high += CAPTION;
    }
    let line = &mut p.line_segs[0];
    (line.line_height, line.text_height, line.baseline_distance) = (high, high, high * 17 / 20);
    paged(&mut e, hwpx, free, ColumnBreakType::None, 1)
}

/// 줄이 따라올 수 없거나 자라면 쪽 끝을 넘겨 늘이지 않는 표라도, 빼앗을 빈 자리가 모자라 글이 잘리게 되면 글을 담는 높이까지는 늘인다.
#[test]
fn a_table_never_hides_what_was_typed() {
    let mut wrong = Vec::new();
    for x in [false, true] {
        for (name, rows, caption, free, turns) in [("캡션 여덟 줄", 8, true, 12_000, 4), ("캡션 열여섯 줄", 16, true, 12_000, 6), ("꽉 찬 쪽", 16, false, 0, 6)] {
            let what = format!("hwpx={x} {name}");
            let o = tight_doc(x, rows, caption, free);
            let hidden = |e: &DocEngine| {
                let boxes = e.core_for_test().get_table_cell_bboxes_at_page_native(0, 1, 0, 0).expect("칸 상자");
                let boxes: Vec<serde_json::Value> = serde_json::from_str(&boxes).expect("칸 상자");
                let high = |k: usize| (boxes[k]["h"].as_f64().expect("수") * 75.0).round() as i32;
                (0..boxes.len()).map(|k| (k, high(k), filled(e, k))).filter(|(_, high, text)| *high + 12 < *text).collect::<Vec<_>>()
            };
            let mut e = open(&o);
            let was = table(&e).common.height;
            assert!(hidden(&e).is_empty() && table(&e).cells.len() == rows * 2, "{what}: 시험 문서 {:?}", hidden(&e));
            for p in 0..turns {
                e.apply(&[EditCmd::SplitParagraph { at: at(4, p, if p == 0 { 1 } else { 0 }) }], u64::from(p) * 10_000).expect("나누기");
                let again = open(&save(&mut e));
                for (whose, e) in [("화면", &e), ("저장본", &again)] {
                    if !hidden(e).is_empty() {
                        wrong.push(format!("{what} {p} {whose}: 표 {was} > {}, (칸, 높이, 글) {:?}", table(e).common.height, hidden(e)));
                    }
                }
            }
            for p in (1..=turns).rev() {
                e.apply(&[EditCmd::JoinWithPrevious { at: at(4, p, 0) }], 1_000_000 + u64::from(turns - p) * 10_000).expect("합치기");
            }
            if table(&e).common.height != was {
                wrong.push(format!("{what}: 도로 합친 뒤 {} 처음 {was}", table(&e).common.height));
            }
            (0..turns * 2).for_each(|_| drop(e.undo(9_000_000).expect("되돌리기").expect("기록")));
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 한 문단의 줄마다 표가 하나씩 있고 쪽 끝이 `free`만큼 빈 문서. 첫 표는 칸 3의 글 때문에 칸 높이의 합보다 높아 칸 2가 자라도 그대로이고,
/// 둘째 표는 넉넉하다. `front`는 칸 3에 되풀이하는 글의 수, `high`는 둘째 표의 칸 높이.
fn stacked_doc(hwpx: bool, front: usize, high: u32, free: i32) -> Vec<u8> {
    let mut e = open(&high_doc(false, "", high));
    fill(&mut e, 2..45);
    let core = e.core_mut_for_test();
    let twin = core.document().sections[0].paragraphs[1].controls[0].clone();
    put_mark(core, &body(1, 0), twin);
    core.insert_text_in_cell_by_path(0, 1, &[(0, 3, 0)], 0, &"긴 글 ".repeat(front)).expect("칸 글");
    clear_synth_lines(core);
    // 고친 문서를 내보내면 rhwp가 잰 높이를 적으므로, 다시 연 뒤에 높이를 정한다.
    let mut e = open(&export(core, false));
    let p = &mut e.core_mut_for_test().document_mut().sections[0].paragraphs[1];
    let line = p.line_segs[0].clone();
    let mut size = |k: usize, cell: u32| {
        let Control::Table(t) = &mut p.controls[k] else { panic!("표") };
        t.cells.iter_mut().for_each(|c| c.height = cell);
        let end = t.cells[3].paragraphs[0].line_segs.last().map_or(0, |l| l.vertical_pos + l.line_height);
        let total = cell + cell.max(end as u32 + t.cells[3].effective_vertical_padding_hu(&t.padding) as u32);
        t.common.height = total;
        t.raw_ctrl_data[16..20].copy_from_slice(&total.to_le_bytes());
        let mut line = line.clone();
        line.line_height = total as i32 + i32::from(t.outer_margin_top) + i32::from(t.outer_margin_bottom);
        (line.text_start, line.text_height, line.baseline_distance) = (k as u32 * 8, line.line_height, line.line_height * 17 / 20);
        line
    };
    let lines = vec![size(0, 5000), size(1, high)];
    p.line_segs = lines;
    paged(&mut e, hwpx, free, ColumnBreakType::None, 1)
}

/// 한 문단의 두 표를 한 요청으로 고쳐도 자란 표의 자란 만큼만 쪽에 남은 자리와 견준다. 다른 표의 크기는 상관없다.
#[test]
fn only_what_grew_counts_against_the_page() {
    let mut wrong = Vec::new();
    for x in [false, true] {
        for (name, front, high, more, free, grows) in [("앞이 높다, 꽉 찬 쪽", 110, 9600, 55, 0, false), ("앞이 낮다, 자리가 있는 쪽", 50, 12_000, 65, 8000, true)] {
            let o = stacked_doc(x, front, high, free);
            let mut e = open(&o);
            let was = row_tables(&e, 1);
            let (long, some) = ("긴 글 ".repeat(more), "긴 글 ".repeat(30));
            e.apply(&[insert(cell_of(1, 2, 0, 2), &long), insert(cell_of(0, 2, 0, 2), &some)], 0).expect("고침");
            let (now, again) = (row_tables(&e, 1), open(&save(&mut e)));
            let grown = now[1].1[0] - was[1].1[0];
            if now[0] != was[0] || (grown > 4000) != grows || (!grows && grown > 10) || now.iter().any(|(l, t)| *l != t[0]) {
                wrong.push(format!("hwpx={x} {name}: {was:?} > {now:?}"));
            }
            if row_tables(&again, 1) != now || again.page_count() != e.page_count() {
                wrong.push(format!("hwpx={x} {name}: 저장본 {:?} 쪽 {} 화면 {}", row_tables(&again, 1), again.page_count(), e.page_count()));
            }
            e.undo(1_000_000).expect("되돌리기").expect("기록");
            assert!(save(&mut e) == o, "hwpx={x} {name}: 되돌린 저장본");
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 넉넉한 표를 문단 `also`에 하나 더 둔 문서. 앞의 두 쪽은 끝이 `free`만큼 비어 있다.
fn spread_doc(hwpx: bool, also: usize, free: i32) -> Vec<u8> {
    let mut e = open(&high_doc(false, "", 8000));
    fill(&mut e, 2..90);
    let sec = &mut e.core_mut_for_test().document_mut().sections[0];
    let twin = sec.paragraphs[1].clone();
    sec.paragraphs[also] = twin;
    paged(&mut e, hwpx, free, ColumnBreakType::None, 2)
}

/// 모두 바꾸기처럼 한 요청이 여러 쪽의 표를 키우면 쪽마다 제 쪽에 남은 자리만 본다. 한 쪽의 표들은 함께 센다. 눌러 두면 글이 잘리는
/// 표는 자리가 모자라도 글을 담는 높이까지 자란다.
#[test]
fn each_page_has_its_own_room() {
    let mut wrong = Vec::new();
    for x in [false, true] {
        for (name, also, free, long) in [("쪽마다 하나", 40usize, 8000, 60), ("한 쪽에 둘", 5, 4000, 40), ("한 쪽에 둘, 누르면 잘림", 5, 8000, 60)] {
            let o = spread_doc(x, also, free);
            let mut e = open(&o);
            let of = |e: &DocEngine, p: usize| {
                if let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[p].controls[0] { t.clone() } else { panic!("표") }
            };
            let highs = |e: &DocEngine| [1, also].map(|p| of(e, p).common.height as i32);
            let (was, pages) = (highs(&e), e.page_count());
            let into = |para: usize| insert(TextPos { para: para as u32, ..at(2, 0, 2) }, &"긴 글 ".repeat(long));
            e.apply(&[into(also), into(1)], 0).expect("고침");
            let (now, again) = (highs(&e), open(&save(&mut e)));
            // 두 표의 글은 같다. 누르지 않은 높이와 글을 담는 높이.
            let (free, text): (i32, i32) = (was[0] / 2 + filled(&e, 2), filled(&e, 0).max(filled(&e, 1)) + filled(&e, 2));
            assert_eq!(text > was[1], long == 60, "hwpx={x} {name}: 시험 문서 {text}");
            // 먼저 고친 표(`also`)가 자리를 먼저 갖는다.
            let left = if also == 40 { free } else { was[0].max(text) };
            if !near(now[1], free) || !near(now[0], left) || e.page_count() != pages {
                wrong.push(format!("hwpx={x} {name}: {was:?} > {now:?} 바람 {:?}, 쪽 {pages} > {}", [left, free], e.page_count()));
            }
            if highs(&again) != now || again.page_count() != e.page_count() {
                wrong.push(format!("hwpx={x} {name}: 저장본 {:?} 쪽 {}", highs(&again), again.page_count()));
            }
            e.undo(1_000_000).expect("되돌리기").expect("기록");
            assert!(save(&mut e) == o, "hwpx={x} {name}: 되돌린 저장본");
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 이어 누른 Backspace는 되돌리기 한 번이다. 지우는 동안 표가 줄었어도 한 번에 되돌리면 표와 줄이 받은 그대로다.
#[test]
fn erasing_letter_by_letter_returns_at_once() {
    for x in [false, true] {
        for marked in [false, true] {
            let what = format!("hwpx={x} 표시 {marked}");
            let o = table_doc(x, |core| {
                if marked {
                    put_mark(core, &at(2, 0, 1), Control::Bookmark(rhwp::model::control::Bookmark { name: "자리".into() }));
                }
            });
            let mut e = open(&o);
            e.apply(&[insert(at(2, 0, 2), &"긴 글 ".repeat(40))], 0).expect("긴 글");
            let o = save(&mut e);
            let mut e = open(&o);
            let was = layout(&e);
            let high = table(&e).common.height;
            let end = table(&e).cells[2].paragraphs[0].text.chars().count() as u32;
            for k in 0..100 {
                e.apply(&[erase(at(2, 0, end - k - 1), end - k)], u64::from(k) * 100).unwrap_or_else(|r| panic!("{what} {k}: {r:?}"));
            }
            assert!(table(&e).common.height + 1000 < high, "{what}: 표가 줄었다 {high} → {}", table(&e).common.height);
            let gone = layout(&e);
            assert_eq!(layout(&open(&save(&mut e))), gone, "{what}: 지운 저장본");
            e.undo(20_000).expect("되돌리기").expect("기록");
            assert_eq!(layout(&e), was, "{what}: 되돌린 배치");
            assert!(e.undo(20_000).expect("되돌리기").is_none(), "{what}: 한 묶음");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
            e.redo(30_000).expect("다시 하기").expect("기록");
            assert_eq!(layout(&e), gone, "{what}: 다시 한 배치");
        }
    }
}

/// 적힌 높이의 1.5배를 넘게 자란 표는 rhwp가 누르지 않고 글대로 그리며 그 높이를 적는다. 쪽 끝을 넘기는 표라도 글이 잘리지 않으므로 다른 줄의
/// 빈 자리를 줄여 낮추지 않는다.
#[test]
fn a_table_grown_past_pressing_is_not_lowered() {
    let mut wrong = Vec::new();
    for x in [false, true] {
        let mut e = open(&paged_doc(x, 0, ColumnBreakType::None, false));
        e.apply(&[insert(at(2, 0, 2), &"긴 글 ".repeat(120))], 0).expect("긴 글");
        let text = filled(&e, 2);
        assert!((26_000..40_000).contains(&text), "hwpx={x}: 시험 문서 {text}");
        for (whose, e) in [("저장본", &open(&save(&mut e))), ("화면", &e)] {
            let (high, rows) = (table(e).common.height as i32, drawn_rows(e));
            if !near(rows[0], 12_000) || !near(high, 12_000 + text) {
                wrong.push(format!("hwpx={x} {whose}: 표 {high} 줄 {rows:?} 글 {text}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 저장이 적힌 높이를 지키는 표는 글보다 훨씬 낮은 높이가 적혀 있어도 그대로 둔다. rhwp는 적힌 높이의 1.5배를 넘는 표를 누르지 않고 글대로
/// 그리므로 잘릴 글도 없다. 나누었다 도로 합치면 줄 수가 돌아와 받은 높이가 남는다.
#[test]
fn a_kept_table_far_below_its_text_keeps_what_is_written() {
    let mut wrong = Vec::new();
    for (x, caption) in [(false, false), (false, true), (true, false), (true, true)] {
        let what = format!("hwpx={x} 캡션 {caption}");
        let o = if caption { caption_doc(x) } else { roomy_doc(x, "") };
        let mut core = DocumentCore::from_bytes(&o).expect("열기");
        let sec = &mut core.document_mut().sections[0];
        let Control::Table(t) = &mut sec.paragraphs[1].controls[0] else { panic!("표") };
        t.cells.iter_mut().for_each(|c| c.height = 576);
        t.common.height = 1152;
        if let Some(raw) = t.raw_ctrl_data.get_mut(16..20) {
            raw.copy_from_slice(&1152u32.to_le_bytes());
        }
        sec.raw_stream = None;
        let o = inner_table(export(&core, x), x);
        let mut e = open(&o);
        assert_eq!(table(&e).common.height, 1152, "{what}: 받은 높이");
        for (i, (cmd, kept)) in [(EditCmd::SplitParagraph { at: at(2, 0, 1) }, false), (EditCmd::JoinWithPrevious { at: at(2, 1, 0) }, true)].into_iter().enumerate() {
            e.apply(&[cmd], i as u64 * 10_000).expect("고침");
            let (now, rows) = (table(&e).common.height, drawn_rows(&e));
            let saved = table(&open(&save(&mut e))).common.height;
            // 캡션이 달린 표가 1.5배를 넘게 자라면 저장본에만 자란 높이가 적힌다(줄이 따라오지 못해 화면은 적힌 높이를 고치지 않는다).
            let apart = caption && !kept;
            if !apart && (now != saved || kept != (now == 1152)) || rows[1] + 12 < filled(&e, 2) {
                wrong.push(format!("{what} {i}: 화면 {now} 저장본 {saved} 줄 {rows:?} 글 {}", filled(&e, 2)));
            }
        }
        (0..2).for_each(|_| drop(e.undo(9_000_000).expect("되돌리기").expect("기록")));
        if save(&mut e) != o {
            wrong.push(format!("{what}: 되돌린 저장본"));
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}
