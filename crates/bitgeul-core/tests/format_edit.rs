//! 글자·문단 모양 명령 시험(M3d T2). `cargo test -p bitgeul-core --all-features --test format_edit`
//!
//! 문서는 `format_fixture`(본문 문단 0~5, 문단 6 = 2×2 표, 문단 7)와 `locked_format_fixture`(홀수 문단 잠김).
//! 값은 rhwp 모형(`doc_info.char_shapes`·`para_shapes`)을 바로 읽어 본다.
#![cfg(feature = "testkit")]

use std::time::Instant;

use bitgeul_core::engine::{set_font_addable_for_test, DocEngine};
use bitgeul_core::protocol::{
    Align, CellStep, CharProps, EditCmd, ErrorCode, HeadSet, LineSpacing, ParaProps, TextPos, FIXED_FONTS,
};
use bitgeul_core::testkit::{format_fixture, hwp_fixture, locked_format_fixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::Alignment;

// ---- 도우미 ----

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn fixture() -> DocEngine {
    open(&format_fixture(false))
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

/// 표(문단 6) 칸 `cell`의 칸 문단 `para`.
fn cell(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 6, offset, cell: vec![CellStep { control: 0, cell, para }] }
}

/// 칸 1 안쪽 표 칸 0의 문단 0("안칸 글").
fn nested(offset: u32) -> TextPos {
    TextPos {
        section: 0,
        para: 6,
        offset,
        cell: vec![CellStep { control: 0, cell: 1, para: 1 }, CellStep { control: 0, cell: 0, para: 0 }],
    }
}

fn chars(start: TextPos, end: TextPos, props: CharProps) -> EditCmd {
    EditCmd::FormatChars { start, end, props }
}

fn paras(start: TextPos, end: TextPos, props: ParaProps) -> EditCmd {
    EditCmd::FormatParas { start, end, props }
}

fn bold() -> CharProps {
    CharProps { bold: Some(true), ..CharProps::default() }
}

fn align(a: Align) -> ParaProps {
    ParaProps { align: Some(a), ..ParaProps::default() }
}

/// `pos`가 가리키는 문단(본문 또는 칸 길 끝).
fn para<'a>(e: &'a DocEngine, pos: &TextPos) -> &'a Paragraph {
    let mut p = &e.core_for_test().document().sections[pos.section as usize].paragraphs[pos.para as usize];
    for s in &pos.cell {
        let Some(Control::Table(t)) = p.controls.get(s.control as usize) else { panic!("표 아님") };
        p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    p
}

fn text(e: &DocEngine, pos: &TextPos) -> String {
    para(e, pos).text.clone()
}

/// 문단 전체의 글자 모양 구간 `(시작, 끝, id)`(rhwp `char_shape_runs`와 같은 셈).
fn runs(e: &DocEngine, pos: &TextPos) -> Vec<(usize, usize, u32)> {
    let p = para(e, pos);
    let mut out: Vec<(usize, usize, u32)> = Vec::new();
    for (i, &at) in p.char_offsets.iter().enumerate() {
        let id = p.char_shapes.iter().rev().find(|r| r.start_pos <= at).map_or(0, |r| r.char_shape_id);
        match out.last_mut() {
            Some(last) if last.2 == id => last.1 = i + 1,
            _ => out.push((i, i + 1, id)),
        }
    }
    out
}

fn shape_id_at(e: &DocEngine, pos: &TextPos) -> u32 {
    let p = para(e, pos);
    let at = p.char_offsets[pos.offset as usize];
    p.char_shapes.iter().rev().find(|r| r.start_pos <= at).map_or(0, |r| r.char_shape_id)
}

fn bold_at(e: &DocEngine, pos: &TextPos) -> bool {
    e.core_for_test().document().doc_info.char_shapes[shape_id_at(e, pos) as usize].bold
}

fn size_at(e: &DocEngine, pos: &TextPos) -> i32 {
    e.core_for_test().document().doc_info.char_shapes[shape_id_at(e, pos) as usize].base_size
}

fn alignment(e: &DocEngine, pos: &TextPos) -> Alignment {
    let id = para(e, pos).para_shape_id;
    e.core_for_test().document().doc_info.para_shapes[id as usize].alignment
}

/// 본문 문단 0~7과 칸 문단들의 (구간, 문단 모양 id, 스타일 id). 되돌린 뒤 견준다.
type ParaState = (String, Vec<(usize, usize, u32)>, u16, u8);
fn state(e: &DocEngine) -> Vec<ParaState> {
    let n = e.core_for_test().document().sections[0].paragraphs.len() as u32;
    let mut at: Vec<TextPos> = (0..n).map(|p| body(p, 0)).collect();
    let has_table = e.core_for_test().document().sections[0]
        .paragraphs
        .get(6)
        .is_some_and(|p| p.controls.iter().any(|c| matches!(c, Control::Table(_))));
    if has_table {
        at.extend([cell(0, 0, 0), cell(0, 1, 0), cell(0, 2, 0), cell(1, 0, 0), nested(0)]);
    }
    at.iter()
        .map(|p| {
            let q = para(e, p);
            (q.text.clone(), runs(e, p), q.para_shape_id, q.style_id)
        })
        .collect()
}

fn err(e: &mut DocEngine, cmd: EditCmd) -> ErrorCode {
    e.apply(&[cmd], 0).expect_err("거절되어야 함").code
}

// ---- 문서 모양 ----

#[test]
fn format_fixture_layout() {
    for hwpx in [false, true] {
        let e = open(&format_fixture(hwpx));
        let texts: Vec<String> = (0..8).map(|p| text(&e, &body(p, 0))).collect();
        assert_eq!(
            texts,
            ["첫 문단 글", "하나둘셋넷다섯", "둘째 문단 글", "셋째 문단 글", "가\u{0301}나😀다", "다섯째 문단", "", "표 뒤 문단"],
            "hwpx={hwpx}"
        );
        assert_eq!(text(&e, &cell(0, 0, 0)), "칸 첫째");
        assert_eq!(text(&e, &cell(0, 1, 0)), "칸 둘째");
        assert_eq!(text(&e, &cell(0, 2, 0)), "칸 셋째");
        assert_eq!(text(&e, &cell(1, 0, 0)), "칸2");
        assert_eq!(text(&e, &nested(0)), "안칸 글");
        assert_eq!(text(&e, &cell(3, 0, 0)), "칸4");
    }
    for hwpx in [false, true] {
        let e = open(&locked_format_fixture(hwpx));
        assert_eq!(e.core_for_test().document().sections[0].paragraphs.len(), 10);
    }
}

// ---- 실행 ----

#[test]
fn bold_body_range_and_reopen() {
    for hwpx in [false, true] {
        let mut e = open(&format_fixture(hwpx));
        let r = e.apply(&[chars(body(1, 2), body(1, 5), bold())], 0).unwrap();
        assert_eq!(r.revision, 1);
        assert_eq!(r.skipped, 0);
        assert!(bold_at(&e, &body(1, 3)), "hwpx={hwpx}");
        assert!(bold_at(&e, &body(1, 2)));
        assert!(bold_at(&e, &body(1, 4)));
        assert!(!bold_at(&e, &body(1, 1)));
        assert!(!bold_at(&e, &body(1, 5)));
        // 저장 길이 아니라 rhwp 내보내기만으로 다시 열어도 같은 값.
        let bytes = if hwpx {
            e.core_for_test().export_hwpx_native().unwrap()
        } else {
            e.core_for_test().export_hwp_native().unwrap()
        };
        let again = open(&bytes);
        assert!(bold_at(&again, &body(1, 3)));
        assert!(!bold_at(&again, &body(1, 1)));
    }
}

#[test]
fn chars_over_three_paras_one_undo() {
    let mut e = fixture();
    let before = state(&e);
    e.apply(&[chars(body(1, 2), body(3, 1), bold())], 0).unwrap();
    assert!(!bold_at(&e, &body(1, 1)));
    assert!(bold_at(&e, &body(1, 2)));
    assert!(bold_at(&e, &body(1, 6)), "첫 문단은 끝까지");
    let len2 = text(&e, &body(2, 0)).chars().count() as u32;
    assert!((0..len2).all(|i| bold_at(&e, &body(2, i))), "가운데 문단 전부");
    assert!(bold_at(&e, &body(3, 0)));
    assert!(!bold_at(&e, &body(3, 1)), "끝 문단은 0..end");
    // 되돌리기 한 번에 세 문단이 처음으로 돌아오고, 묶음은 하나뿐이다.
    assert!(e.undo(0).unwrap().is_some());
    assert_eq!(state(&e), before);
    assert!(e.undo(0).unwrap().is_none(), "묶음 하나");
    // 다시 하기도 같은 결과.
    e.redo(0).unwrap().unwrap();
    assert!(bold_at(&e, &body(2, 0)) && bold_at(&e, &body(1, 2)) && !bold_at(&e, &body(1, 1)));
    assert!(!bold_at(&e, &body(3, 1)));
}

#[test]
fn paras_over_range_and_caret_only() {
    let mut e = fixture();
    let base = [1u32, 2, 3].map(|p| alignment(&e, &body(p, 0)));
    assert!(base.iter().all(|a| *a != Alignment::Center && *a != Alignment::Right));
    e.apply(&[paras(body(2, 3), body(2, 3), align(Align::Center))], 0).unwrap();
    assert_eq!(alignment(&e, &body(2, 0)), Alignment::Center);
    assert_eq!(alignment(&e, &body(1, 0)), base[0]);
    assert_eq!(alignment(&e, &body(3, 0)), base[2]);
    e.apply(&[paras(body(1, 2), body(3, 0), align(Align::Right))], 0).unwrap();
    for p in 1..=3 {
        assert_eq!(alignment(&e, &body(p, 0)), Alignment::Right, "문단 {p}");
    }
    assert_ne!(alignment(&e, &body(4, 0)), Alignment::Right);
    e.undo(0).unwrap().unwrap();
    assert_eq!(alignment(&e, &body(2, 0)), Alignment::Center);
    assert_eq!(alignment(&e, &body(1, 0)), base[0]);
}

#[test]
fn cell_and_nested_cell_format() {
    for hwpx in [false, true] {
        let mut e = open(&format_fixture(hwpx));
        let before = state(&e);
        // 칸 길 1단계: 칸 0의 문단 0..2에 걸쳐 굵게, 칸 문단 1 하나만 가운데.
        e.apply(&[chars(cell(0, 0, 2), cell(0, 2, 1), bold())], 0).unwrap();
        assert!(!bold_at(&e, &cell(0, 0, 1)));
        assert!(bold_at(&e, &cell(0, 0, 2)));
        assert!(bold_at(&e, &cell(0, 1, 0)));
        assert!(bold_at(&e, &cell(0, 2, 0)));
        assert!(!bold_at(&e, &cell(0, 2, 1)));
        e.apply(&[paras(cell(0, 1, 0), cell(0, 1, 0), align(Align::Center))], 0).unwrap();
        assert_eq!(alignment(&e, &cell(0, 1, 0)), Alignment::Center);
        assert_ne!(alignment(&e, &cell(0, 0, 0)), Alignment::Center);
        // 칸 길 2단계.
        e.apply(&[chars(nested(0), nested(2), bold())], 0).unwrap();
        e.apply(&[paras(nested(0), nested(0), align(Align::Center))], 0).unwrap();
        assert!(bold_at(&e, &nested(1)));
        assert!(!bold_at(&e, &nested(2)));
        assert_eq!(alignment(&e, &nested(0)), Alignment::Center, "hwpx={hwpx}");
        // 넷 모두 되돌리면 처음과 같다.
        for _ in 0..4 {
            e.undo(0).unwrap().unwrap();
        }
        assert_eq!(state(&e), before, "hwpx={hwpx}");
    }
}

#[test]
fn cross_container_range_is_bad_position() {
    let mut e = fixture();
    assert_eq!(err(&mut e, chars(body(5, 0), cell(0, 0, 2), bold())), ErrorCode::BadPosition);
    assert_eq!(err(&mut e, paras(cell(0, 0, 0), cell(2, 0, 1), align(Align::Center))), ErrorCode::BadPosition);
    // 거꾸로 된 범위도 거절한다.
    assert_eq!(err(&mut e, chars(body(2, 3), body(1, 0), bold())), ErrorCode::BadPosition);
    assert_eq!(e.revision(), 0);
}

#[test]
fn same_value_is_noop_no_revision() {
    let mut e = fixture();
    let r1 = e.apply(&[chars(body(1, 0), body(1, 3), bold())], 0).unwrap();
    let r2 = e.apply(&[chars(body(1, 0), body(1, 3), bold())], 0).unwrap();
    assert_eq!(r2.revision, r1.revision);
    let c1 = e.apply(&[paras(body(2, 0), body(2, 0), align(Align::Center))], 0).unwrap();
    let c2 = e.apply(&[paras(body(2, 0), body(2, 0), align(Align::Center))], 0).unwrap();
    assert_eq!(c2.revision, c1.revision);
    // 기록은 둘뿐(굵게, 가운데).
    e.undo(0).unwrap().unwrap();
    e.undo(0).unwrap().unwrap();
    assert!(e.undo(0).unwrap().is_none());
    assert!(!bold_at(&e, &body(1, 0)));
}

#[test]
fn mixed_bold_then_bold_all_on() {
    let mut e = fixture();
    e.apply(&[chars(body(1, 0), body(1, 3), bold())], 0).unwrap();
    e.apply(&[chars(body(1, 0), body(1, 7), bold())], 0).unwrap();
    assert!((0..7).all(|i| bold_at(&e, &body(1, i))));
    // 끄기도 범위 전체에 입힌다.
    e.apply(&[chars(body(1, 0), body(1, 7), CharProps { bold: Some(false), ..CharProps::default() })], 0)
        .unwrap();
    assert!((0..7).all(|i| !bold_at(&e, &body(1, i))));
}

/// 계획은 UTF-16 오프셋을 전제했지만 규약의 `offset`은 유니코드 스칼라 순번이다(protocol.rs `TextPos`).
/// 그래서 서로게이트 쌍 가운데는 나타낼 수 없다. 스칼라 오프셋의 같은 뜻: 문단 길이를 넘는 끝은 `BAD_POSITION`,
/// 😀(스칼라 하나)를 감싼 범위는 그 글자 전체에 입힌다.
#[test]
fn range_splitting_surrogate_is_bad_position() {
    let mut e = fixture();
    assert_eq!(err(&mut e, chars(body(4, 3), body(4, 6), bold())), ErrorCode::BadPosition);
    assert_eq!(e.revision(), 0);
    e.apply(&[chars(body(4, 3), body(4, 4), bold())], 0).unwrap();
    assert!(bold_at(&e, &body(4, 3)));
    assert!(!bold_at(&e, &body(4, 2)));
    assert!(!bold_at(&e, &body(4, 4)));
}

#[test]
fn range_inside_combining_sequence_ok() {
    let mut e = fixture();
    // "가\u{0301}"의 가운데(스칼라 1)까지.
    e.apply(&[chars(body(4, 0), body(4, 1), bold())], 0).unwrap();
    assert!(bold_at(&e, &body(4, 0)));
    assert!(!bold_at(&e, &body(4, 1)));
}

#[test]
fn out_of_range_props_are_bad_args() {
    let mut e = fixture();
    let c = |p: CharProps| chars(body(1, 0), body(1, 2), p);
    for p in [
        CharProps { size: Some(99), ..Default::default() },
        CharProps { size: Some(409_601), ..Default::default() },
        CharProps { spacing: Some(51), ..Default::default() },
        CharProps { spacing: Some(-51), ..Default::default() },
        CharProps { ratio: Some(49), ..Default::default() },
        CharProps { ratio: Some(201), ..Default::default() },
        CharProps { color: Some("#ff00".into()), ..Default::default() },
        CharProps { color: Some("#GG0000".into()), ..Default::default() },
        CharProps { font: Some(" ".into()), ..Default::default() },
        CharProps::default(),
    ] {
        assert_eq!(err(&mut e, c(p.clone())), ErrorCode::BadArgs, "{p:?}");
    }
    let q = |p: ParaProps| paras(body(1, 0), body(1, 0), p);
    for p in [
        ParaProps { line_spacing: Some(LineSpacing::Percent(501)), ..Default::default() },
        ParaProps { line_spacing: Some(LineSpacing::Fixed(409_601)), ..Default::default() },
        ParaProps { indent: Some(20_001), ..Default::default() },
        ParaProps { indent: Some(-20_001), ..Default::default() },
        ParaProps { margin_left: Some(-1), ..Default::default() },
        ParaProps { margin_right: Some(20_001), ..Default::default() },
        ParaProps { space_before: Some(-1), ..Default::default() },
        ParaProps { space_after: Some(20_001), ..Default::default() },
        ParaProps { head: Some(HeadSet::Level(7)), ..Default::default() },
        ParaProps::default(),
    ] {
        assert_eq!(err(&mut e, q(p.clone())), ErrorCode::BadArgs, "{p:?}");
    }
    // 번호·글머리표·스타일은 T3가 열었다(`tests/format_style.rs`). 이 문서에는 글머리표 모양이 없고,
    // 머리 없는 문단을 끄는 것은 할 일이 없다. 없는 스타일은 STYLE_NOT_FOUND.
    assert_eq!(err(&mut e, q(ParaProps { head: Some(HeadSet::Bullet(1)), ..Default::default() })), ErrorCode::NoBullet);
    assert_eq!(e.apply(&[q(ParaProps { head: Some(HeadSet::Off), ..Default::default() })], 0).unwrap().revision, 0);
    assert_eq!(
        err(&mut e, EditCmd::ApplyStyle { start: body(1, 0), end: body(1, 0), style: 9999 }),
        ErrorCode::StyleNotFound
    );
    assert_eq!(e.revision(), 0);
    // 경계 값은 받는다.
    e.apply(&[c(CharProps { size: Some(100), spacing: Some(-50), ratio: Some(200), color: Some("#c00000".into()), ..Default::default() })], 0)
        .unwrap();
    e.apply(&[q(ParaProps { line_spacing: Some(LineSpacing::Percent(500)), indent: Some(-20_000), margin_left: Some(20_000), ..Default::default() })], 0)
        .unwrap();
    assert_eq!(size_at(&e, &body(1, 0)), 100);
}

#[test]
fn unknown_font_is_font_not_found() {
    let mut e = fixture();
    let font = |name: &str| chars(body(1, 0), body(1, 2), CharProps { font: Some(name.into()), ..Default::default() });
    assert_eq!(err(&mut e, font("없는글꼴")), ErrorCode::FontNotFound);
    assert_eq!(e.revision(), 0);
    assert!(FIXED_FONTS.contains(&"궁서"));
    let faces = |e: &DocEngine| -> Vec<Vec<String>> {
        e.core_for_test().document().doc_info.font_faces.iter().map(|l| l.iter().map(|f| f.name.clone()).collect()).collect()
    };
    let before = faces(&e);
    assert!(before.iter().all(|l| !l.iter().any(|n| n == "궁서")), "궁서는 문서에 없다");
    e.apply(&[font("궁서")], 0).unwrap();
    let after = faces(&e);
    assert_eq!(after.len(), 7);
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(a.len(), b.len() + 1, "언어 칸마다 하나 덧붙음");
        assert_eq!(a.last().map(String::as_str), Some("궁서"));
    }
    let id = shape_id_at(&e, &body(1, 0)) as usize;
    let cs = &e.core_for_test().document().doc_info.char_shapes[id];
    assert_eq!(after[0][cs.font_ids[0] as usize], "궁서");
}

/// 글꼴을 바꿀 수 없는 문서(`font_addable == false`)는 문서에 있는 글꼴로 바꾸기도 `FONT_NOT_ALLOWED`다.
#[test]
fn font_not_addable_refuses_every_font() {
    let mut e = fixture();
    let in_doc = e.core_for_test().document().doc_info.font_faces[0][0].name.clone();
    let font = |name: &str| chars(body(1, 0), body(1, 2), CharProps { font: Some(name.into()), ..Default::default() });
    set_font_addable_for_test(Some(false));
    let got = [err(&mut e, font(&in_doc)), err(&mut e, font("궁서")), err(&mut e, font("없는글꼴"))];
    // 글꼴이 없는 글자 명령은 그대로 받는다.
    let r = e.apply(&[chars(body(1, 0), body(1, 2), bold())], 0);
    set_font_addable_for_test(None);
    assert_eq!(got, [ErrorCode::FontNotAllowed; 3]);
    assert_eq!(r.unwrap().revision, 1);
    // 자리 함수 그대로면 문서에 있는 글꼴은 받는다.
    e.apply(&[font(&in_doc)], 0).unwrap();
}

// ---- 잠금 ----

#[test]
fn locked_mixed_skips_and_counts() {
    for hwpx in [false, true] {
        let mut e = open(&locked_format_fixture(hwpx));
        let before = state(&e);
        let r = e.apply(&[chars(body(0, 0), body(2, 3), bold())], 0).unwrap();
        assert_eq!(r.skipped, 1, "hwpx={hwpx}");
        assert!(bold_at(&e, &body(0, 0)));
        assert!(bold_at(&e, &body(2, 0)));
        assert_eq!(runs(&e, &body(1, 0)), before[1].1, "잠긴 문단 구간 그대로");
        let r = e.apply(&[paras(body(2, 0), body(4, 0), align(Align::Center))], 0).unwrap();
        assert_eq!(r.skipped, 1);
        assert_eq!(alignment(&e, &body(2, 0)), Alignment::Center);
        assert_eq!(alignment(&e, &body(4, 0)), Alignment::Center);
        assert_eq!(para(&e, &body(3, 0)).para_shape_id, before[3].2);
        // 다시 하기도 잠긴 문단을 건드리지 않는다.
        e.undo(0).unwrap().unwrap();
        e.redo(0).unwrap().unwrap();
        assert_eq!(para(&e, &body(3, 0)).para_shape_id, before[3].2);
        assert_eq!(alignment(&e, &body(4, 0)), Alignment::Center);
        e.undo(0).unwrap().unwrap();
        // 되돌리기 한 번에 두 열린 문단이 함께 돌아온다.
        e.undo(0).unwrap().unwrap();
        assert_eq!(state(&e), before, "hwpx={hwpx}");
    }
}

#[test]
fn all_locked_is_part_locked() {
    for hwpx in [false, true] {
        let mut e = open(&locked_format_fixture(hwpx));
        assert_eq!(err(&mut e, chars(body(1, 0), body(1, 3), bold())), ErrorCode::PartLocked);
        assert_eq!(err(&mut e, paras(body(3, 1), body(3, 1), align(Align::Center))), ErrorCode::PartLocked);
        assert_eq!(e.revision(), 0, "hwpx={hwpx}");
        // 빈 범위(커서)의 글자 명령은 입힐 글이 없으므로 할 일이 없다(잠김을 묻지 않는다).
        let r = e.apply(&[chars(body(1, 3), body(1, 3), bold())], 0).unwrap();
        assert_eq!((r.revision, r.skipped), (0, 0));
    }
}

// ---- 다른 편집과 섞기 ----

#[test]
fn format_then_split_join_delete_undo_all() {
    let mut e = fixture();
    let before = state(&e);
    e.apply(&[chars(body(1, 1), body(1, 6), bold())], 0).unwrap();
    // 굵은 글 가운데 나누기.
    e.apply(&[EditCmd::SplitParagraph { at: body(1, 3) }], 0).unwrap();
    assert!(bold_at(&e, &body(2, 0)), "나눈 뒤 문단도 굵다");
    assert_eq!(text(&e, &body(2, 0)), "셋넷다섯");
    e.apply(&[EditCmd::JoinWithPrevious { at: body(2, 0) }], 0).unwrap();
    assert_eq!(text(&e, &body(1, 0)), "하나둘셋넷다섯");
    assert!(bold_at(&e, &body(1, 4)) && !bold_at(&e, &body(1, 6)));
    e.apply(&[EditCmd::DeleteRange { from: body(1, 2), to: body(2, 2) }], 0).unwrap();
    for _ in 0..4 {
        e.undo(0).unwrap().unwrap();
    }
    assert!(e.undo(0).unwrap().is_none());
    assert_eq!(state(&e), before);
}

// ---- 길 찾기(rhwp 결과를 고정한다) ----

/// 크기는 줄 배치를 다시 재고 굵게는 그대로 둔다(조사 C: `char_shape_mods_affect_text_flow`).
#[test]
fn relayout_happens_for_size_not_for_bold() {
    let mut e = fixture();
    let segs = |e: &DocEngine, p: u32| format!("{:?}", para(e, &body(p, 0)).line_segs);
    let s1 = segs(&e, 1);
    e.apply(&[chars(body(1, 0), body(1, 7), bold())], 0).unwrap();
    assert_eq!(segs(&e, 1), s1, "굵게: 줄 배치 그대로");
    let s2 = segs(&e, 2);
    e.apply(&[chars(body(2, 0), body(2, 7), CharProps { size: Some(2000), ..Default::default() })], 0).unwrap();
    assert_ne!(segs(&e, 2), s2, "크기: 줄 배치를 다시 잰다");
    assert_eq!(size_at(&e, &body(2, 0)), 2000);
}

/// 굵게 입힌 글 끝·가운데에 넣은 글자는 앞 글자 모양을 잇는다(T15가 이 결과에 기댄다).
#[test]
fn typed_after_format_inherits_or_not() {
    let mut e = fixture();
    e.apply(&[chars(body(1, 2), body(1, 5), bold())], 0).unwrap();
    // 굵은 글 끝(5) 바로 뒤에 넣기.
    e.apply(&[EditCmd::InsertText { at: body(1, 5), text: "X".into() }], 0).unwrap();
    let at_end = bold_at(&e, &body(1, 5));
    // 굵은 글 앞(2)에 넣기.
    e.apply(&[EditCmd::InsertText { at: body(1, 2), text: "Y".into() }], 0).unwrap();
    let at_start = bold_at(&e, &body(1, 2));
    eprintln!("굵은 글 끝 뒤 넣기 bold={at_end}, 굵은 글 앞 넣기 bold={at_start}");
    assert!(at_end, "끝 뒤에 넣은 글자는 앞 글자(굵게)를 잇는다");
    assert!(!at_start, "앞에 넣은 글자는 앞 글자(보통)를 잇는다");
}

#[test]
#[ignore = "측정: --ignored로 돌린다"]
fn bold_200_paras_timing() {
    let mut e = open(&hwp_fixture(120));
    let end = body(199, 3);
    let t = Instant::now();
    let r = e.apply(&[chars(body(0, 0), end.clone(), bold())], 0).unwrap();
    let bold_ms = t.elapsed().as_millis();
    assert_eq!(r.skipped, 0);
    let t = Instant::now();
    e.apply(&[paras(body(0, 0), end.clone(), align(Align::Center))], 0).unwrap();
    let center_ms = t.elapsed().as_millis();
    let t = Instant::now();
    e.undo(0).unwrap().unwrap();
    let undo_ms = t.elapsed().as_millis();
    eprintln!("200문단: 굵게 {bold_ms}ms, 가운데 {center_ms}ms, 가운데 되돌리기 {undo_ms}ms");
}

// ---- 같은 값 명령 뒤 저장(검토에서 더함) ----

/// 이미 그 값인 문단에 같은 값 모양 명령(`Unchanged`) → 다른 문단에 글 넣기 → 저장(병합·단위 검사·검증)이
/// 성공하고, 출력이 같은 값 명령 없이 글만 넣은 저장과 바이트까지 같다(같은 값 명령을 받은 문단 단위는 O 그대로).
#[test]
fn same_value_format_then_other_edit_saves_like_plain_edit() {
    use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
    use bitgeul_core::protocol::NotEditableReason;
    use bitgeul_core::testkit::hwpx_fixture;

    fn editable(b: &[u8]) -> DocEngine {
        let mut e = open(b);
        if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
            e.force_editable_for_test();
        }
        e.ensure_base_for_test().expect("기준");
        e
    }
    fn saved(e: &mut DocEngine) -> Vec<u8> {
        let snap = e.export_for_save().expect("내보내기");
        let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
        verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
        verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
        out
    }
    let insert = EditCmd::InsertText { at: body(3, 0), text: "가".into() };
    for hwpx in [false, true] {
        let o = if hwpx { hwpx_fixture(1) } else { hwp_fixture(1) };
        let mut plain = editable(&o);
        plain.apply(std::slice::from_ref(&insert), 0).expect("글 넣기");
        let want = saved(&mut plain);

        let mut e = editable(&o);
        let now = match alignment(&e, &body(0, 0)) {
            Alignment::Justify => Align::Justify,
            Alignment::Left => Align::Left,
            Alignment::Right => Align::Right,
            Alignment::Center => Align::Center,
            Alignment::Distribute => Align::Distribute,
            Alignment::Split => Align::Split,
        };
        let size = size_at(&e, &body(1, 0)) as u32;
        let len = text(&e, &body(1, 0)).chars().count() as u32;
        assert!(!bold_at(&e, &body(1, 0)));
        let same = [
            paras(body(0, 0), body(1, 0), align(now)),
            chars(body(1, 0), body(1, len), CharProps { bold: Some(false), ..CharProps::default() }),
            chars(body(1, 0), body(1, len), CharProps { size: Some(size), ..CharProps::default() }),
        ];
        for cmd in same {
            let r = e.apply(&[cmd], 0).expect("같은 값 명령");
            assert_eq!(r.revision, 0, "hwpx={hwpx}: 같은 값은 기록하지 않는다");
        }
        e.apply(std::slice::from_ref(&insert), 0).expect("글 넣기");
        let got = saved(&mut e);
        assert!(got == want, "hwpx={hwpx}: 같은 값 명령을 받은 문단이 저장에서 달라졌다");
    }
}

/// 묶음 가운데 실패하면 앞의 모양 명령이 모두 되돌려진다(모형 id까지, 수정 번호 그대로).
#[test]
fn failure_mid_batch_rolls_back_formats() {
    let mut e = fixture();
    let before = state(&e);
    e.fail_after_for_test(2);
    let cmds = [
        chars(body(0, 0), body(2, 3), bold()),
        paras(body(1, 0), body(3, 0), align(Align::Center)),
        chars(body(3, 0), body(3, 2), CharProps { italic: Some(true), ..CharProps::default() }),
    ];
    e.apply(&cmds, 0).expect_err("시험 고리 실패");
    assert_eq!(e.revision(), 0);
    assert_eq!(state(&e), before);
}

// ---- 되돌린 뒤 줄 배치(검토 뒤 고침: 되돌린 뒤 저장 = 받은 바이트) ----

/// 구역 0 최상위 문단마다 rhwp 모형 값(`Debug`: 줄 배치·저장 좌표·칸 안 문단·표 포함).
fn section_dump(e: &DocEngine) -> Vec<String> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| format!("{p:?}")).collect()
}

/// 두 모형 값이 다른 최상위 문단 번호.
fn diff_paras(a: &[String], b: &[String]) -> Vec<usize> {
    assert_eq!(a.len(), b.len(), "문단 수");
    (0..a.len()).filter(|&i| a[i] != b[i]).collect()
}

fn size(hu: u32) -> CharProps {
    CharProps { size: Some(hu), ..CharProps::default() }
}

fn line(pct: u32) -> ParaProps {
    ParaProps { line_spacing: Some(LineSpacing::Percent(pct)), ..ParaProps::default() }
}

/// 줄 배치를 다시 재는 모양 명령들(본문·칸·안쪽 칸).
fn reflow_cmds() -> Vec<(&'static str, EditCmd)> {
    vec![
        ("본문 크기", chars(body(1, 0), body(1, 3), size(2000))),
        ("본문 장평", chars(body(2, 0), body(3, 2), CharProps { ratio: Some(150), ..CharProps::default() })),
        ("본문 줄 간격", paras(body(1, 0), body(2, 0), line(250))),
        ("본문 들여쓰기", paras(body(3, 0), body(3, 0), ParaProps { indent: Some(3000), ..ParaProps::default() })),
        ("칸 크기", chars(cell(0, 0, 0), cell(0, 1, 2), size(2400))),
        ("칸 줄 간격", paras(cell(0, 1, 0), cell(0, 1, 0), line(300))),
        ("안쪽 칸 크기", chars(nested(0), nested(2), size(2400))),
    ]
}

/// 줄 배치가 바뀌는 모양 → 되돌리기: 구역 전체 문단(뒤 문단의 줄 세로 자리, 칸 안 문단 포함)이 입히기 전과 같다.
/// 다시 하기는 처음 입힌 결과와 같고, 그 뒤 되돌리기도 입히기 전과 같다.
#[test]
fn reflow_format_undo_restores_section_layout() {
    for hwpx in [false, true] {
        for (name, cmd) in reflow_cmds() {
            let mut e = open(&format_fixture(hwpx));
            let before = section_dump(&e);
            e.apply(std::slice::from_ref(&cmd), 0).expect(name);
            let done = section_dump(&e);
            assert!(!diff_paras(&before, &done).is_empty(), "{name} hwpx={hwpx}: 모형이 바뀌어야 함");
            e.undo(0).unwrap().expect("기록");
            let now = section_dump(&e);
            assert_eq!(diff_paras(&before, &now), Vec::<usize>::new(), "{name} hwpx={hwpx}: 되돌린 뒤");
            e.redo(0).unwrap().expect("다시 하기");
            assert_eq!(diff_paras(&done, &section_dump(&e)), Vec::<usize>::new(), "{name} hwpx={hwpx}: 다시 한 뒤");
            e.undo(0).unwrap().expect("기록");
            assert_eq!(diff_paras(&before, &section_dump(&e)), Vec::<usize>::new(), "{name} hwpx={hwpx}: 다시 하기 뒤 되돌리기");
        }
    }
}

/// 본문 크기는 뒤 문단들의 줄 세로 자리를 민다(위 시험이 그 되살리기를 보는지 확인).
#[test]
fn body_size_moves_following_paras() {
    let mut e = fixture();
    let before = section_dump(&e);
    e.apply(&[chars(body(1, 0), body(1, 3), size(2000))], 0).unwrap();
    let moved = diff_paras(&before, &section_dump(&e));
    assert!(moved.len() > 2 && moved.contains(&1) && moved.contains(&7), "{moved:?}");
}

/// 겹친 모양 명령(크기 → 줄 간격 → 칸 크기 → 본문 크기)을 하나씩 되돌리면 단계마다 그 명령 전 모형과 같다.
#[test]
fn stacked_reflow_formats_undo_step_by_step() {
    for hwpx in [false, true] {
        let mut e = open(&format_fixture(hwpx));
        let cmds = [
            chars(body(1, 0), body(1, 3), size(2000)),
            paras(body(0, 0), body(3, 0), line(200)),
            chars(cell(0, 0, 0), cell(0, 2, 1), size(1800)),
            chars(body(1, 1), body(2, 2), size(2600)),
        ];
        let mut dumps = vec![section_dump(&e)];
        for c in &cmds {
            e.apply(std::slice::from_ref(c), 0).unwrap();
            dumps.push(section_dump(&e));
        }
        for k in (0..cmds.len()).rev() {
            e.undo(0).unwrap().expect("기록");
            assert_eq!(diff_paras(&dumps[k], &section_dump(&e)), Vec::<usize>::new(), "hwpx={hwpx}: 명령 {k} 되돌린 뒤");
        }
        // 모두 다시 하고 모두 되돌려도 처음과 같다.
        while e.redo(0).unwrap().is_some() {}
        assert_eq!(diff_paras(&dumps[cmds.len()], &section_dump(&e)), Vec::<usize>::new(), "hwpx={hwpx}: 모두 다시 한 뒤");
        while e.undo(0).unwrap().is_some() {}
        assert_eq!(diff_paras(&dumps[0], &section_dump(&e)), Vec::<usize>::new(), "hwpx={hwpx}: 모두 되돌린 뒤");
    }
}

/// 묶음 가운데 실패하면 앞의 줄 배치를 바꾼 모양 명령도 구역 모형째 되돌려진다.
#[test]
fn failure_mid_batch_restores_layout() {
    for hwpx in [false, true] {
        let mut e = open(&format_fixture(hwpx));
        let before = section_dump(&e);
        e.fail_after_for_test(3);
        let cmds = [
            chars(body(0, 0), body(2, 3), size(2200)),
            paras(body(1, 0), body(3, 0), line(260)),
            chars(cell(0, 0, 0), cell(0, 0, 2), size(2000)),
            chars(body(3, 0), body(3, 2), bold()),
        ];
        e.apply(&cmds, 0).expect_err("시험 고리 실패");
        assert_eq!(e.revision(), 0);
        assert_eq!(diff_paras(&before, &section_dump(&e)), Vec::<usize>::new(), "hwpx={hwpx}");
    }
}

/// 이미 그 크기인 글에 같은 크기(rhwp는 줄 배치를 다시 잰다): 기록하지 않고 모형도 그대로다.
#[test]
fn same_size_leaves_layout() {
    for hwpx in [false, true] {
        let mut e = open(&format_fixture(hwpx));
        let before = section_dump(&e);
        let now = size_at(&e, &body(1, 0)) as u32;
        let r = e.apply(&[chars(body(1, 0), body(1, 3), size(now))], 0).unwrap();
        assert_eq!(r.revision, 0);
        assert_eq!(diff_paras(&before, &section_dump(&e)), Vec::<usize>::new(), "hwpx={hwpx}");
    }
}
