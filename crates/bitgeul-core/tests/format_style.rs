//! 스타일 적용과 번호·글머리표·수준 시험(M3d T3). `cargo test -p bitgeul-core --all-features --test format_style`
//!
//! 문서는 `format_fixture_with(hwpx, with_heads)`(본문 문단 0~5, 문단 6 = 2×2 표, 문단 7. `with_heads`면 글머리표
//! 모양 하나와 번호 모양 하나를 덧붙임), `locked_format_fixture`(홀수 문단 잠김), `inner_hwp_fixture`(표 단위가 Inner).
//! 값은 rhwp 모형(`doc_info.styles`·`para_shapes`·`char_shapes`)을 바로 읽어 본다.
#![cfg(feature = "testkit")]

use std::time::Instant;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, CharProps, EditCmd, ErrorCode, HeadSet, ParaProps, TextPos};
use bitgeul_core::testkit::{
    box_fixture, cell_note_fixture, format_fixture_with, hwp_fixture, inner_hwp_fixture, locked_format_fixture, zone_fixture,
};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::HeadType;

// ---- 도우미 ----

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn fixture(hwpx: bool, with_heads: bool) -> DocEngine {
    open(&format_fixture_with(hwpx, with_heads))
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

fn style_cmd(start: TextPos, end: TextPos, style: u32) -> EditCmd {
    EditCmd::ApplyStyle { start, end, style }
}

fn head_cmd(start: TextPos, end: TextPos, head: HeadSet) -> EditCmd {
    EditCmd::FormatParas { start, end, props: ParaProps { head: Some(head), ..ParaProps::default() } }
}

fn bold() -> CharProps {
    CharProps { bold: Some(true), ..CharProps::default() }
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

/// 문단 전체의 글자 모양 구간 `(시작, 끝, id)`.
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

/// (글, 글자 모양 구간, 문단 모양 id, 스타일 id). 문단 모양 구간이 아니라 원래 `char_shapes` 목록도 함께 본다.
type ParaState = (String, Vec<(usize, usize, u32)>, Vec<(u32, u32)>, u16, u8);
fn one_state(e: &DocEngine, pos: &TextPos) -> ParaState {
    let q = para(e, pos);
    let cs = q.char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect();
    (q.text.clone(), runs(e, pos), cs, q.para_shape_id, q.style_id)
}

/// 본문 문단 전부와(표가 있으면) 칸 문단들의 상태.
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
    at.iter().map(|p| one_state(e, p)).collect()
}

/// 이름으로 찾은 스타일 id.
fn style_id(e: &DocEngine, name: &str) -> u32 {
    e.core_for_test()
        .document()
        .doc_info
        .styles
        .iter()
        .position(|s| s.local_name == name)
        .unwrap_or_else(|| panic!("스타일 {name} 없음")) as u32
}

fn head_of(e: &DocEngine, pos: &TextPos) -> (HeadType, u16, u8) {
    let ps = &e.core_for_test().document().doc_info.para_shapes[para(e, pos).para_shape_id as usize];
    (ps.head_type, ps.numbering_id, ps.para_level)
}

fn err(e: &mut DocEngine, cmd: EditCmd) -> ErrorCode {
    e.apply(&[cmd], 0).expect_err("거절되어야 함").code
}

fn export(e: &DocEngine, hwpx: bool) -> Vec<u8> {
    if hwpx {
        e.core_for_test().export_hwpx_native().unwrap()
    } else {
        e.core_for_test().export_hwp_native().unwrap()
    }
}

// ---- 길 찾기 ----

/// 글머리표·번호의 `numberingId`는 `doc_info.bullets`·`numberings`의 1부터 센 순번이다(0 = 없음).
/// rhwp 그리기도 `numbering_id - 1`로 찾는다(renderer/layout/paragraph_layout.rs). 다시 열어도 남는다.
#[test]
fn head_path_probe() {
    for hwpx in [false, true] {
        // rhwp 빈 문서에는 글머리표가 없고 번호 모양은 (개요용으로) 이미 있다. 덧붙인 번호는 끝 순번이다.
        let plain = fixture(hwpx, false);
        let n0 = plain.core_for_test().document().doc_info.numberings.len();
        assert!(plain.core_for_test().document().doc_info.bullets.is_empty());
        let mut e = fixture(hwpx, true);
        let info = &e.core_for_test().document().doc_info;
        assert_eq!(info.bullets.len(), 1, "hwpx={hwpx}");
        assert_eq!(info.numberings.len(), n0 + 1, "hwpx={hwpx}");
        assert_eq!(info.bullets[0].bullet_char, '●');
        let num = (n0 + 1) as u16;
        eprintln!("빈 문서 번호 모양 {n0}개, 덧붙인 번호 id {num}");
        e.apply(&[head_cmd(body(1, 0), body(1, 0), HeadSet::Bullet(1))], 0).unwrap();
        e.apply(&[head_cmd(body(2, 0), body(2, 0), HeadSet::Number(num))], 0).unwrap();
        e.apply(&[head_cmd(body(3, 0), body(3, 0), HeadSet::Number(1))], 0).unwrap();
        assert_eq!(head_of(&e, &body(1, 0)), (HeadType::Bullet, 1, 0), "hwpx={hwpx}");
        assert_eq!(head_of(&e, &body(2, 0)), (HeadType::Number, num, 0), "hwpx={hwpx}");
        assert_eq!(head_of(&e, &body(3, 0)), (HeadType::Number, 1, 0), "hwpx={hwpx}");
        let again = open(&export(&e, hwpx));
        assert_eq!(head_of(&again, &body(1, 0)), (HeadType::Bullet, 1, 0), "다시 열어도 hwpx={hwpx}");
        assert_eq!(head_of(&again, &body(2, 0)), (HeadType::Number, num, 0), "다시 열어도 hwpx={hwpx}");
        assert_eq!(head_of(&again, &body(3, 0)), (HeadType::Number, 1, 0), "다시 열어도 hwpx={hwpx}");
        assert_eq!(again.core_for_test().document().doc_info.bullets[0].bullet_char, '●');
        assert_eq!(again.core_for_test().document().doc_info.numberings[n0].level_formats[0], "^1.");
    }
}

// ---- 스타일 ----

#[test]
fn apply_style_body_and_continue_after_split() {
    for hwpx in [false, true] {
        let mut e = fixture(hwpx, false);
        let s = style_id(&e, "본문");
        assert_ne!(para(&e, &body(2, 0)).style_id as u32, s);
        let r = e.apply(&[style_cmd(body(2, 1), body(2, 1), s)], 0).unwrap();
        assert_eq!((r.revision, r.skipped), (1, 0));
        let st = e.core_for_test().document().doc_info.styles[s as usize].clone();
        assert_eq!(para(&e, &body(2, 0)).style_id as u32, s, "hwpx={hwpx}");
        assert_eq!(para(&e, &body(2, 0)).para_shape_id, st.para_shape_id, "스타일의 문단 모양");
        assert!(runs(&e, &body(2, 0)).iter().all(|r| r.2 == st.char_shape_id as u32), "스타일의 글자 모양");
        assert_ne!(para(&e, &body(1, 0)).style_id as u32, s, "앞 문단은 그대로");
        // 개요 1: 머리 종류가 개요, 수준 0인 문단 모양.
        let o = style_id(&e, "개요 1");
        e.apply(&[style_cmd(body(3, 0), body(3, 0), o)], 0).unwrap();
        assert_eq!(para(&e, &body(3, 0)).style_id as u32, o);
        assert_eq!(head_of(&e, &body(3, 0)).0, HeadType::Outline);
        assert_eq!(head_of(&e, &body(3, 0)).2, 0);
        // 끝에서 나누기: 새 문단은 같은 스타일·같은 문단 모양을 잇는다(rhwp 결과를 고정한다. next_style_id를 따르지 않는다).
        let len = para(&e, &body(2, 0)).text.chars().count() as u32;
        e.apply(&[EditCmd::SplitParagraph { at: body(2, len) }], 0).unwrap();
        let next = para(&e, &body(3, 0));
        eprintln!("나누기 뒤 새 문단 스타일 {} (스타일 {s}의 next_style_id {})", next.style_id, st.next_style_id);
        assert_eq!(next.style_id as u32, s, "hwpx={hwpx}");
        assert_eq!(next.para_shape_id, st.para_shape_id);
        // 다시 열어도 남는다.
        let again = open(&export(&e, hwpx));
        assert_eq!(para(&again, &body(2, 0)).style_id as u32, s);
        assert_eq!(para(&again, &body(4, 0)).style_id as u32, o);
    }
}

/// 제목을 바탕글로 되돌리면 개요 번호도 사라진다. rhwp는 개요 스타일에 새 문단 모양을 만들어 입힌 뒤(hwpx) 그것을 사람이 바꾼 모양으로 보고
/// 남긴다. 가운데로 맞춘 제목도 맞춤만 남는다.
#[test]
fn a_heading_put_back_to_plain_text_loses_its_number() {
    use bitgeul_core::testkit::marked::{save, NOW};
    for hwpx in [false, true] {
        for center in [false, true] {
            for inside in [false, true] {
                let format = if hwpx { bitgeul_core::protocol::DocFormat::Hwpx } else { bitgeul_core::protocol::DocFormat::Hwp };
                let mut e = DocEngine::open(&bitgeul_core::blank::blank_bytes(format).unwrap()).unwrap();
                let what = format!("hwpx={hwpx} 가운데={center} 칸={inside}");
                let at = if inside { e.apply(&[EditCmd::TableCreate { at: body(0, 0), rows: 1, cols: 2 }], NOW).unwrap().caret.pos } else { body(0, 0) };
                let end = TextPos { offset: 2, ..at.clone() };
                e.apply(&[EditCmd::InsertText { at: at.clone(), text: "제목".into() }], NOW).unwrap();
                let was = save(&mut e).unwrap();
                let (heading, second, plain) = (style_id(&e, "개요 1"), style_id(&e, "개요 2"), style_id(&e, "바탕글"));
                for (style, head) in [(heading, HeadType::Outline), (second, HeadType::Outline), (plain, HeadType::None)] {
                    e.apply(&[style_cmd(at.clone(), end.clone(), style)], NOW).unwrap();
                    assert_eq!(head_of(&e, &at).0, head, "{what} {style}");
                    if center && style == heading {
                        let props = ParaProps { align: Some(bitgeul_core::protocol::Align::Center), ..ParaProps::default() };
                        e.apply(&[EditCmd::FormatParas { start: at.clone(), end: end.clone(), props }], NOW).unwrap();
                    }
                    let again = DocEngine::open(&save(&mut e).unwrap()).unwrap();
                    assert_eq!(head_of(&again, &at).0, head, "{what} {style}: 다시 연 것");
                }
                for _ in 0..3 + usize::from(center) {
                    e.undo(NOW).unwrap();
                }
                assert!(save(&mut e).unwrap() == was, "{what}: 되돌린 것");
            }
        }
    }
}

#[test]
fn apply_style_cell_one_level() {
    for hwpx in [false, true] {
        let mut e = fixture(hwpx, false);
        let before = state(&e);
        let s = style_id(&e, "본문");
        // 칸 0의 칸 문단 0..=1.
        let r = e.apply(&[style_cmd(cell(0, 0, 1), cell(0, 1, 2), s)], 0).unwrap();
        assert_eq!((r.revision, r.skipped), (1, 0));
        assert_eq!(para(&e, &cell(0, 0, 0)).style_id as u32, s, "hwpx={hwpx}");
        assert_eq!(para(&e, &cell(0, 1, 0)).style_id as u32, s);
        assert_ne!(para(&e, &cell(0, 2, 0)).style_id as u32, s, "범위 밖 칸 문단은 그대로");
        let again = open(&export(&e, hwpx));
        assert_eq!(para(&again, &cell(0, 1, 0)).style_id as u32, s);
        e.undo(0).unwrap().unwrap();
        assert_eq!(state(&e), before, "hwpx={hwpx}");
        e.redo(0).unwrap().unwrap();
        assert_eq!(para(&e, &cell(0, 0, 0)).style_id as u32, s);
    }
}

/// 칸 길 2단계는 rhwp에 스타일 길이 없어 건너뛴다(잠김과 같은 취급). 한 명령의 범위는 한 그릇이므로
/// 2단계 칸만 든 명령은 열린 문단이 없어 `PART_LOCKED`다. 건너뛴 수(`skipped`)는 잠긴 문단과 섞일 때
/// `locked_mixed_style_skips`가 본다.
#[test]
fn nested_cell_style_is_skipped() {
    let mut e = fixture(false, false);
    let before = state(&e);
    let s = style_id(&e, "본문");
    assert_eq!(err(&mut e, style_cmd(nested(0), nested(2), s)), ErrorCode::PartLocked);
    assert_eq!(e.revision(), 0);
    assert_eq!(state(&e), before);
    // 2단계 칸의 굵게는 받는다(글자·문단 모양 길은 by_path가 있다).
    e.apply(&[EditCmd::FormatChars { start: nested(0), end: nested(2), props: bold() }], 0).unwrap();
    assert_eq!(e.revision(), 1);
}

#[test]
fn char_style_is_not_found() {
    let mut e = fixture(false, false);
    let styles = e.core_for_test().document().doc_info.styles.clone();
    let char_style = styles.iter().position(|s| s.style_type == 1).expect("글자 스타일") as u32;
    for bad in [char_style, styles.len() as u32, 256, u32::MAX] {
        assert_eq!(err(&mut e, style_cmd(body(1, 0), body(1, 0), bad)), ErrorCode::StyleNotFound, "{bad}");
    }
    assert_eq!(e.revision(), 0);
}

/// 같은 스타일(이미 그 스타일인 문단)은 rhwp를 부르지 않고(모형을 건드리지 않고) 기록·수정 번호도 남기지 않는다.
#[test]
fn same_style_is_noop() {
    for hwpx in [false, true] {
        let mut e = fixture(hwpx, false);
        let base = para(&e, &body(1, 0)).style_id as u32;
        let segs = format!("{:?}", para(&e, &body(1, 0)).line_segs);
        let raw = e.core_for_test().document().sections[0].raw_stream.is_some();
        let r = e.apply(&[style_cmd(body(1, 0), body(2, 0), base)], 0).unwrap();
        assert_eq!((r.revision, r.skipped), (0, 0), "hwpx={hwpx}");
        assert_eq!(format!("{:?}", para(&e, &body(1, 0)).line_segs), segs);
        assert_eq!(e.core_for_test().document().sections[0].raw_stream.is_some(), raw, "구역 원본 바이트 그대로");
        assert!(e.undo(0).unwrap().is_none());
        // 다른 스타일 두 번: 둘째는 할 일이 없다.
        let s = style_id(&e, "본문");
        let r1 = e.apply(&[style_cmd(body(1, 0), body(2, 0), s)], 0).unwrap();
        let r2 = e.apply(&[style_cmd(body(1, 0), body(2, 0), s)], 0).unwrap();
        assert_eq!(r2.revision, r1.revision);
        // 반만 이미 그 스타일이면 나머지만 바꾸고 기록 하나다.
        let r3 = e.apply(&[style_cmd(body(2, 0), body(3, 0), s)], 0).unwrap();
        assert_eq!(r3.revision, r1.revision + 1);
        assert_eq!(para(&e, &body(3, 0)).style_id as u32, s);
        e.undo(0).unwrap().unwrap();
        assert_ne!(para(&e, &body(3, 0)).style_id as u32, s);
        assert_eq!(para(&e, &body(2, 0)).style_id as u32, s, "이미 그 스타일이던 문단은 그대로");
        e.undo(0).unwrap().unwrap();
        assert!(e.undo(0).unwrap().is_none());
    }
}

/// 굵게 → 스타일 → 나누기 → 되돌리기 세 번: 스타일 id·문단 모양 id·글자 모양 id가 처음과 같다(스타일 id는
/// rhwp에 되살리는 길이 없어 모형을 직접 고친다, `format.rs` `set_style_id`).
///
/// 나누기 되돌리기(M2 `Undo::Split` → 합치기)는 글자 모양 목록에 같은 id가 이어진 항목을 하나 남긴다(나눈 자리
/// `(2, 7)`). 보이는 구간은 같으므로 나누기가 낀 경우는 구간으로 견주고, 스타일만 되돌린 경우는 목록까지 견준다.
#[test]
fn style_then_split_then_undo_all() {
    let effective = |v: Vec<ParaState>| -> Vec<_> { v.into_iter().map(|(t, r, _, ps, st)| (t, r, ps, st)).collect() };
    for hwpx in [false, true] {
        let mut e = fixture(hwpx, false);
        let before = state(&e);
        e.apply(&[EditCmd::FormatChars { start: body(2, 1), end: body(2, 3), props: bold() }], 0).unwrap();
        let bolded = state(&e);
        let o = style_id(&e, "개요 1");
        let s = style_id(&e, "본문");
        // 스타일만 → 되돌리기: 목록까지 같다.
        e.apply(&[style_cmd(body(1, 0), body(3, 0), s)], 0).unwrap();
        assert!((1..=3).all(|p| para(&e, &body(p, 0)).style_id as u32 == s));
        e.undo(0).unwrap().unwrap();
        assert_eq!(state(&e), bolded, "스타일만 되돌림 hwpx={hwpx}");
        e.redo(0).unwrap().unwrap();
        assert!((1..=3).all(|p| para(&e, &body(p, 0)).style_id as u32 == s));
        e.undo(0).unwrap().unwrap();
        assert_eq!(state(&e), bolded);
        // 스타일 → 나누기 → 되돌리기 둘.
        e.apply(&[style_cmd(body(1, 0), body(3, 0), o)], 0).unwrap();
        assert!((1..=3).all(|p| para(&e, &body(p, 0)).style_id as u32 == o));
        e.apply(&[EditCmd::SplitParagraph { at: body(2, 2) }], 0).unwrap();
        assert_eq!(para(&e, &body(3, 0)).style_id as u32, o);
        e.undo(0).unwrap().unwrap();
        e.undo(0).unwrap().unwrap();
        assert_eq!(effective(state(&e)), effective(bolded.clone()), "hwpx={hwpx}");
        e.undo(0).unwrap().unwrap();
        assert!(e.undo(0).unwrap().is_none());
        assert_eq!(effective(state(&e)), effective(before.clone()), "hwpx={hwpx}");
        // 저장 바이트로 다시 열어도 처음 스타일.
        let again = open(&export(&e, hwpx));
        assert_eq!(para(&again, &body(2, 0)).style_id, before[2].4);
        assert_eq!(para(&again, &body(2, 0)).para_shape_id, before[2].3);
        // 다시 하기 셋(굵게, 스타일 개요 1, 나누기. "본문"은 되돌린 뒤 새 명령이 와서 다시 하기에서 빠졌다).
        for _ in 0..3 {
            e.redo(0).unwrap().unwrap();
        }
        assert_eq!(para(&e, &body(3, 0)).style_id as u32, o);
        assert!(e.redo(0).unwrap().is_none());
    }
}

// ---- 잠금 ----

/// M3a Inner 단위(표 단위, 칸 글은 열림): 스타일은 품은 최상위 문단 단위가 통째로 열려야 하므로 잠김이다.
/// 같은 칸 문단의 굵게는 받는다.
#[test]
fn inner_unit_root_style_is_locked() {
    let mut e = open(&inner_hwp_fixture());
    let s = style_id(&e, "본문");
    // `EditFixture::Table`: 문단 1 = 표, 칸 1 문단 0 "칸2".
    let c = TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
    assert_eq!(err(&mut e, style_cmd(c.clone(), c.clone(), s)), ErrorCode::PartLocked);
    assert_eq!(e.revision(), 0);
    let end = TextPos { offset: 2, ..c.clone() };
    let r = e.apply(&[EditCmd::FormatChars { start: c, end, props: bold() }], 0).unwrap();
    assert_eq!((r.revision, r.skipped), (1, 0));
}

/// `at`이 든 그릇의 문단마다와 그 문단이 품은 모든 그릇(표 칸, 머리말, 각주, 글상자)의 문단마다 커서 자리, 그릇마다 통째의 범위.
fn spans(e: &mut DocEngine, at: &TextPos, out: &mut Vec<(TextPos, TextPos)>) {
    let nth = |n: u32| {
        let mut p = at.clone();
        match p.cell.last_mut() {
            Some(s) => s.para = n,
            None => p.para = n,
        }
        p
    };
    let count = (0..).take_while(|&n| e.format_state(&nth(n), &nth(n)).is_ok()).count() as u32;
    if count == 0 {
        return;
    }
    out.push((nth(0), nth(count - 1)));
    for p in (0..count).map(nth) {
        out.push((p.clone(), p.clone()));
        for (control, cell) in (0..6).flat_map(|k| (0..6).map(move |c| (k, c))) {
            let mut q = p.clone();
            q.cell.push(CellStep { control, cell, para: 0 });
            spans(e, &q, out);
        }
    }
}

/// `doc_format`의 `noStyle`은 스타일 명령이 그 범위를 거절하는 것과 늘 같다. 잠금과 자리는 스타일 번호보다 먼저 보므로 없는
/// 번호로 물으면 아무것도 바뀌지 않는다.
#[test]
fn no_style_says_what_the_command_does() {
    let (mut seen, mut zoned) = ([0; 4], 0);
    for (name, file) in [
        ("inner", inner_hwp_fixture()),
        ("format hwp", format_fixture_with(false, false)),
        ("format hwpx", format_fixture_with(true, false)),
        ("locked hwp", locked_format_fixture(false)),
        ("locked hwpx", locked_format_fixture(true)),
        ("zone", zone_fixture(false)),
        ("box", box_fixture(true, false)),
        ("note", cell_note_fixture(true, true)),
    ] {
        let mut e = open(&file);
        let mut all = Vec::new();
        spans(&mut e, &body(0, 0), &mut all);
        for (a, b) in all {
            let now = e.format_state(&a, &b).expect("지금 값");
            let code = err(&mut e, style_cmd(a.clone(), b.clone(), 9999));
            let refused = code != ErrorCode::StyleNotFound;
            assert_eq!((now.no_style, now.locked && !refused), (refused, false), "{name} {a:?} ~ {b:?}: {code:?}");
            seen[usize::from(refused) + 2 * usize::from(!now.locked)] += 1;
            zoned += u32::from(code == ErrorCode::ZoneUnsupported);
        }
        assert_eq!(e.revision(), 0);
    }
    // 입힐 수 있는 곳, 글만 고칠 수 있는 곳, 잠긴 곳, 머리말이나 글상자 안을 모두 보았다.
    assert!(seen[0] == 0 && seen[1..].iter().all(|&n| n > 0) && zoned > 0, "{seen:?} {zoned}");
}

#[test]
fn locked_mixed_style_skips() {
    for hwpx in [false, true] {
        let mut e = open(&locked_format_fixture(hwpx));
        let before = state(&e);
        let s = style_id(&e, "본문");
        let r = e.apply(&[style_cmd(body(0, 0), body(2, 0), s)], 0).unwrap();
        assert_eq!(r.skipped, 1, "hwpx={hwpx}");
        assert_eq!(para(&e, &body(0, 0)).style_id as u32, s);
        assert_eq!(para(&e, &body(2, 0)).style_id as u32, s);
        assert_eq!(one_state(&e, &body(1, 0)), before[1], "잠긴 문단 그대로");
        e.undo(0).unwrap().unwrap();
        assert_eq!(state(&e), before);
        let rev = e.revision();
        // 모두 잠기면 PART_LOCKED. 검사 차례는 잠금이 스타일 찾기보다 먼저다.
        assert_eq!(err(&mut e, style_cmd(body(1, 0), body(1, 0), s)), ErrorCode::PartLocked);
        assert_eq!(err(&mut e, style_cmd(body(1, 0), body(1, 0), 9999)), ErrorCode::PartLocked);
        assert_eq!(err(&mut e, style_cmd(body(0, 0), body(0, 0), 9999)), ErrorCode::StyleNotFound);
        assert_eq!(e.revision(), rev, "hwpx={hwpx}");
    }
}

// ---- 번호·글머리표·수준 ----

#[test]
fn bullet_toggle_and_level() {
    for hwpx in [false, true] {
        let mut e = fixture(hwpx, true);
        let before = state(&e);
        let r = e.apply(&[head_cmd(body(1, 0), body(2, 3), HeadSet::Bullet(1))], 0).unwrap();
        assert_eq!((r.revision, r.skipped), (1, 0));
        assert_eq!(head_of(&e, &body(1, 0)), (HeadType::Bullet, 1, 0), "hwpx={hwpx}");
        assert_eq!(head_of(&e, &body(2, 0)), (HeadType::Bullet, 1, 0));
        assert_eq!(head_of(&e, &body(3, 0)).0, HeadType::None);
        // 같은 머리 다시: 할 일 없음.
        let r = e.apply(&[head_cmd(body(1, 0), body(2, 0), HeadSet::Bullet(1))], 0).unwrap();
        assert_eq!(r.revision, 1);
        // 수준: 머리 없는 문단 3은 건너뛰되 skipped에 세지 않는다.
        let shape3 = para(&e, &body(3, 0)).para_shape_id;
        let r = e.apply(&[head_cmd(body(1, 0), body(3, 0), HeadSet::Level(1))], 0).unwrap();
        assert_eq!((r.revision, r.skipped), (2, 0));
        assert_eq!(head_of(&e, &body(1, 0)), (HeadType::Bullet, 1, 1));
        assert_eq!(head_of(&e, &body(2, 0)), (HeadType::Bullet, 1, 1));
        assert_eq!(para(&e, &body(3, 0)).para_shape_id, shape3);
        // 머리 없는 문단만의 수준은 할 일이 없다.
        let r = e.apply(&[head_cmd(body(3, 0), body(3, 0), HeadSet::Level(2))], 0).unwrap();
        assert_eq!((r.revision, r.skipped), (2, 0));
        // 번호로 바꾸고 끄기.
        e.apply(&[head_cmd(body(2, 0), body(2, 0), HeadSet::Number(1))], 0).unwrap();
        assert_eq!(head_of(&e, &body(2, 0)).0, HeadType::Number);
        assert_eq!(head_of(&e, &body(2, 0)).1, 1);
        e.apply(&[head_cmd(body(1, 0), body(2, 0), HeadSet::Off)], 0).unwrap();
        assert_eq!(head_of(&e, &body(1, 0)).0, HeadType::None);
        assert_eq!(head_of(&e, &body(2, 0)).0, HeadType::None);
        // 끈 것을 다시 끄기: 할 일 없음.
        let rev = e.revision();
        assert_eq!(e.apply(&[head_cmd(body(1, 0), body(3, 0), HeadSet::Off)], 0).unwrap().revision, rev);
        // 칸 문단(by_path)도 된다.
        e.apply(&[head_cmd(cell(0, 0, 0), cell(0, 0, 0), HeadSet::Bullet(1))], 0).unwrap();
        assert_eq!(head_of(&e, &cell(0, 0, 0)).0, HeadType::Bullet);
        // 머리와 정렬을 함께 주면 둘 다 입는다.
        let both = EditCmd::FormatParas {
            start: body(4, 0),
            end: body(4, 0),
            props: ParaProps {
                head: Some(HeadSet::Number(1)),
                align: Some(bitgeul_core::protocol::Align::Center),
                ..ParaProps::default()
            },
        };
        e.apply(&[both], 0).unwrap();
        assert_eq!(head_of(&e, &body(4, 0)).0, HeadType::Number);
        let ps = para(&e, &body(4, 0)).para_shape_id as usize;
        assert_eq!(
            e.core_for_test().document().doc_info.para_shapes[ps].alignment,
            rhwp::model::style::Alignment::Center
        );
        while e.undo(0).unwrap().is_some() {}
        assert_eq!(state(&e), before, "hwpx={hwpx}");
    }
}

#[test]
fn no_bullet_doc_refuses() {
    let mut e = fixture(false, false);
    assert!(e.core_for_test().document().doc_info.bullets.is_empty());
    // rhwp 빈 문서에는 번호 모양이 있으므로 시험에서만 비운다(검사는 rhwp를 부르기 전이라 모형 나머지와 어긋나도 된다).
    e.core_mut_for_test().document_mut().doc_info.numberings.clear();
    assert_eq!(err(&mut e, head_cmd(body(1, 0), body(1, 0), HeadSet::Bullet(1))), ErrorCode::NoBullet);
    assert_eq!(err(&mut e, head_cmd(body(1, 0), body(1, 0), HeadSet::Number(1))), ErrorCode::NoNumbering);
    // 머리 없는 문서에서 끄기·수준은 할 일이 없다(거절하지 않는다).
    assert_eq!(e.apply(&[head_cmd(body(1, 0), body(2, 0), HeadSet::Off)], 0).unwrap().revision, 0);
    assert_eq!(e.apply(&[head_cmd(body(1, 0), body(2, 0), HeadSet::Level(3))], 0).unwrap().revision, 0);
    // 있는 문서에서 범위 밖 id는 값 오류다.
    let mut h = fixture(false, true);
    assert_eq!(err(&mut h, head_cmd(body(1, 0), body(1, 0), HeadSet::Bullet(2))), ErrorCode::BadArgs);
    assert_eq!(err(&mut h, head_cmd(body(1, 0), body(1, 0), HeadSet::Number(0))), ErrorCode::BadArgs);
    assert_eq!(h.revision(), 0);
}

// ---- 되돌린 뒤 모형(검토 뒤 고침) ----

/// 구역 0 최상위 문단마다 rhwp 모형 값(`Debug`: 줄 배치·칸 안 문단 포함).
fn section_dump(e: &DocEngine) -> Vec<String> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| format!("{p:?}")).collect()
}

fn diff_paras(a: &[String], b: &[String]) -> Vec<usize> {
    assert_eq!(a.len(), b.len(), "문단 수");
    (0..a.len()).filter(|&i| a[i] != b[i]).collect()
}

/// 스타일(본문·칸)·번호·글머리표·수준 → 되돌리기: 구역 전체 문단 모형이 입히기 전과 같다. 다시 하기 → 되돌리기도.
#[test]
fn style_and_head_undo_restores_section_layout() {
    for hwpx in [false, true] {
        let e0 = fixture(hwpx, true);
        let (s, o) = (style_id(&e0, "본문"), style_id(&e0, "개요 1"));
        let cases = [
            ("스타일 개요", vec![style_cmd(body(1, 0), body(3, 0), o)]),
            ("칸 스타일", vec![style_cmd(cell(0, 0, 0), cell(0, 1, 0), s)]),
            ("번호", vec![head_cmd(body(1, 0), body(4, 0), HeadSet::Number(1))]),
            ("글머리표", vec![head_cmd(body(2, 0), body(2, 0), HeadSet::Bullet(1))]),
            ("번호 뒤 수준", vec![head_cmd(body(1, 0), body(2, 0), HeadSet::Number(1)), head_cmd(body(1, 0), body(2, 0), HeadSet::Level(2))]),
        ];
        for (name, cmds) in cases {
            let mut e = fixture(hwpx, true);
            let mut dumps = vec![section_dump(&e)];
            for c in &cmds {
                e.apply(std::slice::from_ref(c), 0).expect(name);
                dumps.push(section_dump(&e));
            }
            for k in (0..cmds.len()).rev() {
                e.undo(0).unwrap().expect("기록");
                assert_eq!(diff_paras(&dumps[k], &section_dump(&e)), Vec::<usize>::new(), "{name} hwpx={hwpx}: 명령 {k} 되돌린 뒤");
            }
            while e.redo(0).unwrap().is_some() {}
            assert_eq!(diff_paras(&dumps[cmds.len()], &section_dump(&e)), Vec::<usize>::new(), "{name} hwpx={hwpx}: 다시 한 뒤");
            while e.undo(0).unwrap().is_some() {}
            assert_eq!(diff_paras(&dumps[0], &section_dump(&e)), Vec::<usize>::new(), "{name} hwpx={hwpx}: 모두 되돌린 뒤");
        }
    }
}

// ---- 측정 ----

#[test]
#[ignore = "측정: --ignored로 돌린다"]
fn style_200_paras_timing() {
    let mut e = open(&hwp_fixture(120));
    let s = style_id(&e, "본문");
    let end = body(199, 3);
    let t = Instant::now();
    let r = e.apply(&[style_cmd(body(0, 0), end.clone(), s)], 0).unwrap();
    let style_ms = t.elapsed().as_millis();
    assert_eq!(r.skipped, 0);
    let t = Instant::now();
    e.undo(0).unwrap().unwrap();
    let undo_ms = t.elapsed().as_millis();
    let mut h = open(&hwp_fixture(120));
    assert!(!h.core_for_test().document().doc_info.numberings.is_empty(), "빈 문서의 번호 모양");
    let t = Instant::now();
    h.apply(&[head_cmd(body(0, 0), end.clone(), HeadSet::Number(1))], 0).unwrap();
    let head_ms = t.elapsed().as_millis();
    let t = Instant::now();
    h.apply(&[head_cmd(body(0, 0), end, HeadSet::Level(1))], 0).unwrap();
    let level_ms = t.elapsed().as_millis();
    eprintln!("200문단: 스타일 {style_ms}ms, 스타일 되돌리기 {undo_ms}ms, 번호 {head_ms}ms, 수준 {level_ms}ms");
}
