//! 두 번째 바퀴 N1: 쪽 나누기(`EditCmd::PageBreak`).
//! `cargo test -p bitgeul-core --all-features --test page_break`
//!
//! hwp·hwpx에서 넣기·지우기·합치기를 저장까지 돌려 본다. 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증).
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::preserve::{break_walk, merge, verify, verify_units, PreserveOptions, BREAK_COLUMN, BREAK_PAGE};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{
    edit_fixture, edit_fixture_hwpx, inner_hwp_fixture, inner_hwpx_fixture, locked_format_fixture, object_fixture,
    table_fixture2, EditFixture, ObjectKind, TABLE2_MAIN_PARA,
};
use rhwp::model::control::Control;
use rhwp::DocumentCore;

const FORMATS: [bool; 2] = [false, true];

fn name(hwpx: bool) -> &'static str {
    if hwpx {
        "hwpx"
    } else {
        "hwp"
    }
}

fn fixture(kind: EditFixture, hwpx: bool) -> Vec<u8> {
    if hwpx {
        edit_fixture_hwpx(kind)
    } else {
        edit_fixture(kind)
    }
}

/// 쪽마다 10문단 "빛글 시험 {쪽}-{줄}". 둘째 쪽부터 첫 문단에 쪽 나누기가 켜져 있다.
fn plain(pages: u32, hwpx: bool) -> Vec<u8> {
    fixture(EditFixture::Plain { pages }, hwpx)
}

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn at(section: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section, para, offset, cell: Vec::new() }
}

fn brk(para: u32, offset: u32, on: bool) -> EditCmd {
    EditCmd::PageBreak { at: at(0, para, offset), on }
}

/// 제품 저장 길(파일 쓰기 빼고). 검증을 통과한 저장본.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

fn texts(core: &DocumentCore) -> Vec<String> {
    core.document().sections.iter().flat_map(|s| &s.paragraphs).map(|p| p.text.clone()).collect()
}

/// 쪽 나누기가 켜진 최상위 문단들(문서 전체 순번).
fn starts(core: &DocumentCore) -> Vec<usize> {
    break_walk(core).iter().enumerate().filter(|(_, b)| **b & BREAK_PAGE != 0).map(|(i, _)| i).collect()
}

/// 저장본을 다시 열면 쪽 수·글·쪽 나눔이 화면과 같다. 그 바이트를 준다.
fn saved_like_screen(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let out = save(e);
    let re = open(&out);
    assert_eq!(re.page_count(), e.page_count(), "{what}: 쪽 수");
    assert_eq!(texts(re.core_for_test()), texts(e.core_for_test()), "{what}: 글");
    assert_eq!(break_walk(re.core_for_test()), break_walk(e.core_for_test()), "{what}: 나눔");
    out
}

/// 문서 모형의 글·나눔·쪽 수.
fn shape(e: &DocEngine) -> (Vec<String>, Vec<u8>, u32) {
    (texts(e.core_for_test()), break_walk(e.core_for_test()), e.page_count())
}

// ---- 넣기 ----

#[test]
fn at_paragraph_start_only_the_mark_is_set() {
    for x in FORMATS {
        let mut e = open(&plain(2, x));
        let before = shape(&e);
        assert_eq!((before.2, starts(e.core_for_test())), (2, vec![10]), "{}", name(x));
        let r = e.apply(&[brk(5, 0, true)], 0).expect("쪽 나누기");
        assert_eq!((r.caret.pos.clone(), r.page_count, r.skipped), (at(0, 5, 0), 3, 0), "{}", name(x));
        assert_eq!(r.caret.rect.expect("커서").page, 1, "{}: 커서는 새 쪽에", name(x));
        assert_eq!(texts(e.core_for_test()), before.0, "{}: 글과 문단 수는 그대로", name(x));
        assert_eq!(starts(e.core_for_test()), [5, 10], "{}", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

#[test]
fn in_the_middle_and_at_the_end_the_paragraph_splits() {
    for x in FORMATS {
        let mut e = open(&plain(2, x));
        let old = texts(e.core_for_test());
        let len = old[3].chars().count() as u32;
        let r = e.apply(&[brk(3, 2, true)], 0).expect("가운데");
        assert_eq!((r.caret.pos.clone(), r.page_count), (at(0, 4, 0), 3), "{}", name(x));
        let now = texts(e.core_for_test());
        assert_eq!(format!("{}{}", now[3], now[4]), old[3], "{}", name(x));
        assert_eq!(now[3].chars().count(), 2);
        assert_eq!(starts(e.core_for_test()), [4, 11], "{}", name(x));
        saved_like_screen(&mut e, name(x));

        let mut e = open(&plain(2, x));
        let r = e.apply(&[brk(3, len, true)], 0).expect("끝");
        assert_eq!(r.caret.pos, at(0, 4, 0), "{}", name(x));
        let now = texts(e.core_for_test());
        assert_eq!((now[3].as_str(), now[4].as_str()), (old[3].as_str(), ""), "{}: 새 쪽은 빈 문단으로 시작", name(x));
        saved_like_screen(&mut e, name(x));
        // 이어서 새 쪽에 글을 쓴다.
        e.apply(&[EditCmd::InsertText { at: at(0, 4, 0), text: "새 쪽".into() }], 0).expect("글");
        saved_like_screen(&mut e, name(x));
    }
}

#[test]
fn a_section_start_splits_instead_of_marking() {
    for x in FORMATS {
        let mut e = open(&fixture(EditFixture::TwoSections, x));
        let pages = e.page_count();
        let r = e.apply(&[EditCmd::PageBreak { at: at(1, 0, 0), on: true }], 0).expect("구역 첫 문단");
        assert_eq!((r.caret.pos, r.page_count), (at(1, 1, 0), pages + 1), "{}", name(x));
        let p = &e.core_for_test().document().sections[1].paragraphs;
        assert_eq!((p[0].text.as_str(), p[1].text.as_str()), ("", "둘째 구역 문단"), "{}", name(x));
        assert!(p[0].controls.iter().any(|c| matches!(c, Control::SectionDef(_))), "{}: 구역 정의는 첫 문단에", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

/// 글자처럼 놓이는 것(각주)이 앞에 있어도 커서가 있던 글자 앞에서 나뉜다.
#[test]
fn a_footnote_before_the_caret_does_not_shift_the_split() {
    for x in FORMATS {
        let mut e = open(&fixture(EditFixture::Footnote, x));
        let whole: Vec<char> = texts(e.core_for_test())[1].chars().collect();
        e.apply(&[brk(1, 5, true)], 0).expect("각주 뒤");
        let now = texts(e.core_for_test());
        assert_eq!((now[1].clone(), now[2].clone()), (whole[..5].iter().collect(), whole[5..].iter().collect()), "{}", name(x));
        let p = &e.core_for_test().document().sections[0].paragraphs;
        assert!(p[1].controls.iter().any(|c| matches!(c, Control::Footnote(_))), "{}: 각주는 앞 문단에", name(x));
        saved_like_screen(&mut e, name(x));
        // 각주 앞에서 나누면 각주는 새 쪽으로 간다.
        let mut e = open(&fixture(EditFixture::Footnote, x));
        e.apply(&[brk(1, 1, true)], 0).expect("각주 앞");
        let p = &e.core_for_test().document().sections[0].paragraphs;
        assert!(p[2].controls.iter().any(|c| matches!(c, Control::Footnote(_))), "{}: 각주는 뒤 문단에", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

/// 글 끝에 붙은 개체는 앞 쪽에 남고, 커서 자리의 개체는 뒤 글과 함께 새 쪽으로 간다. 개체만 든 문단은 표시만 켠다.
#[test]
fn objects_stay_with_their_text() {
    let has = |e: &DocEngine, p: usize| {
        e.core_for_test().document().sections[0].paragraphs[p]
            .controls
            .iter()
            .any(|c| matches!(c, Control::Table(_) | Control::Picture(_)))
    };
    for kind in [ObjectKind::Table, ObjectKind::Picture] {
        let o = object_fixture(kind);
        let run = |para, offset| {
            let mut e = open(&o);
            e.apply(&[brk(para, offset, true)], 0).expect("쪽 나누기");
            saved_like_screen(&mut e, &format!("{kind:?} {para}:{offset}"));
            e
        };
        let e = run(1, 4);
        assert_eq!((has(&e, 1), has(&e, 2)), (true, false), "{kind:?}: 글 끝 개체는 앞 문단에");
        let e = run(3, 2);
        assert_eq!((has(&e, 3), has(&e, 4)), (false, true), "{kind:?}: 커서 자리 개체는 새 쪽으로");
        let e = run(4, 0);
        assert_eq!((has(&e, 4), starts(e.core_for_test())), (true, vec![4]), "{kind:?}: 개체만 든 문단");
    }
}

// ---- 지우기·합치기 ----

#[test]
fn turning_off_joins_the_pages_and_keeps_the_text() {
    for x in FORMATS {
        let mut e = open(&plain(2, x));
        let old = texts(e.core_for_test());
        let r = e.apply(&[brk(10, 0, false)], 0).expect("지우기");
        assert_eq!((r.caret.pos, r.page_count), (at(0, 10, 0), 1), "{}", name(x));
        assert_eq!(texts(e.core_for_test()), old, "{}", name(x));
        assert!(starts(e.core_for_test()).is_empty(), "{}", name(x));
        saved_like_screen(&mut e, name(x));
        // 이어서 앞 문단과 합친다(Backspace 두 번).
        e.apply(&[EditCmd::JoinWithPrevious { at: at(0, 10, 0) }], 0).expect("합치기");
        assert_eq!(texts(e.core_for_test())[9], format!("{}{}", old[9], old[10]), "{}", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

/// 커서가 문단 가운데 있어도 그 문단의 쪽 나누기를 끈다.
#[test]
fn turning_off_ignores_the_offset() {
    for x in FORMATS {
        let mut e = open(&plain(2, x));
        let r = e.apply(&[brk(10, 3, false)], 0).expect("지우기");
        assert_eq!((r.caret.pos, r.page_count), (at(0, 10, 3), 1), "{}", name(x));
    }
}

#[test]
fn set_then_cleared_is_byte_identical_to_the_original() {
    for x in FORMATS {
        let o = plain(2, x);
        let mut e = open(&o);
        e.apply(&[brk(5, 0, true)], 0).expect("넣기");
        e.apply(&[brk(5, 0, false)], 0).expect("지우기");
        assert_eq!(e.page_count(), 2);
        assert!(save(&mut e) == o, "{}: 넣었다 지우면 원본 바이트 그대로", name(x));
        // 원래 있던 나눔도 지웠다 다시 넣으면 원본 그대로다.
        let mut e = open(&o);
        e.apply(&[brk(10, 0, false)], 0).expect("지우기");
        e.apply(&[brk(10, 0, true)], 0).expect("넣기");
        assert!(save(&mut e) == o, "{}: 지웠다 넣어도 원본 바이트 그대로", name(x));
    }
}

/// rhwp의 조판 부호 지우기는 같은 칸의 단 나눔 표시까지 지운다. 쪽 나눔만 꺼야 한다.
#[test]
fn turning_off_keeps_the_column_break() {
    for x in FORMATS {
        let mut d = DocumentCore::from_bytes(&plain(2, x)).expect("열기");
        d.mark_column_break_at_paragraph_start_native(0, 10).expect("단 나눔");
        let o = if x { d.export_hwpx_native() } else { d.export_hwp_native() }.expect("내보내기");
        let mut e = open(&o);
        assert_eq!(break_walk(e.core_for_test())[10], BREAK_PAGE | BREAK_COLUMN, "{}", name(x));
        e.apply(&[brk(10, 0, false)], 0).expect("지우기");
        assert_eq!(break_walk(e.core_for_test())[10], BREAK_COLUMN, "{}", name(x));
        saved_like_screen(&mut e, name(x));
        e.apply(&[brk(10, 0, true)], 0).expect("다시 넣기");
        assert_eq!(break_walk(e.core_for_test())[10], BREAK_PAGE | BREAK_COLUMN, "{}", name(x));
        assert!(save(&mut e) == o, "{}", name(x));
    }
}

#[test]
fn nothing_to_do_leaves_no_history() {
    for x in FORMATS {
        let mut e = open(&plain(2, x));
        let before = shape(&e);
        for (cmd, what) in [(brk(10, 0, true), "이미 켜짐"), (brk(5, 0, false), "꺼진 문단")] {
            let r = e.apply(&[cmd], 0).expect(what);
            assert_eq!(r.revision, 0, "{} {what}: 수정 번호 그대로", name(x));
            assert_eq!(shape(&e), before, "{} {what}", name(x));
            assert!(e.undo(0).expect("되돌리기").is_none(), "{} {what}: 기록 없음", name(x));
        }
        assert!(e.snapshot_ids_for_test().is_empty(), "{}: 남은 사본 없음", name(x));
    }
}

// ---- 되돌리기 ----

#[test]
fn one_undo_restores_the_original_bytes_and_redo_repeats() {
    for x in FORMATS {
        let o = plain(2, x);
        for (what, cmd) in [("속성", brk(5, 0, true)), ("가운데", brk(3, 2, true)), ("지우기", brk(10, 0, false))] {
            let mut e = open(&o);
            let before = shape(&e);
            e.apply(&[cmd], 0).expect(what);
            assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Snapshot, "{} {what}", name(x));
            let after = shape(&e);
            assert_ne!(before, after);
            e.undo(0).expect("되돌리기").expect("있음");
            assert_eq!(shape(&e), before, "{} {what}: 한 번에 되돌림", name(x));
            assert!(save(&mut e) == o, "{} {what}: 되돌리면 원본 바이트 그대로", name(x));
            e.redo(0).expect("다시 하기").expect("있음");
            assert_eq!(shape(&e), after, "{} {what}: 다시 하기", name(x));
            saved_like_screen(&mut e, what);
            e.undo(0).expect("되돌리기").expect("있음");
            assert!(save(&mut e) == o, "{} {what}: 다시 되돌려도 원본 그대로", name(x));
        }
    }
}

/// 선택을 지우고 나누는 묶음도 되돌리기 한 번이다. 앞 명령의 조각이 사본 되살리기 뒤에도 쓰인다.
#[test]
fn erase_and_break_is_one_undo() {
    for x in FORMATS {
        let o = plain(2, x);
        let mut e = open(&o);
        let before = shape(&e);
        let cmds = [EditCmd::DeleteRange { from: at(0, 3, 2), to: at(0, 6, 1) }, brk(3, 2, true)];
        let r = e.apply(&cmds, 0).expect("묶음");
        assert_eq!((r.caret.pos, r.page_count), (at(0, 4, 0), 3), "{}", name(x));
        saved_like_screen(&mut e, name(x));
        e.undo(0).expect("되돌리기").expect("있음");
        assert_eq!(shape(&e), before, "{}", name(x));
        assert!(save(&mut e) == o, "{}", name(x));
        assert!(e.undo(0).expect("되돌리기").is_none(), "{}: 한 번뿐", name(x));
        e.redo(0).expect("다시 하기").expect("있음");
        saved_like_screen(&mut e, name(x));
    }
}

/// 묶음 가운데서 실패하면 쪽 나누기도 남지 않는다.
#[test]
fn a_failed_batch_leaves_nothing() {
    for x in FORMATS {
        let o = plain(2, x);
        let mut e = open(&o);
        let before = shape(&e);
        e.fail_after_for_test(1);
        let err = e.apply(&[brk(5, 0, true), brk(7, 0, true)], 0).expect_err("시험 고리");
        assert_eq!(err.code, ErrorCode::EditFailed);
        assert_eq!(shape(&e), before, "{}", name(x));
        assert!(e.snapshot_ids_for_test().is_empty(), "{}: 남은 사본 없음", name(x));
        assert!(save(&mut e) == o, "{}", name(x));
    }
}

// ---- 막는 곳 ----

#[test]
fn table_cells_are_refused() {
    for x in FORMATS {
        let mut e = open(&table_fixture2(x));
        let before = shape(&e);
        let cell = vec![CellStep { control: 0, cell: 0, para: 0 }];
        for on in [true, false] {
            let pos = TextPos { section: 0, para: TABLE2_MAIN_PARA, offset: 0, cell: cell.clone() };
            let err = e.apply(&[EditCmd::PageBreak { at: pos, on }], 0).expect_err("칸 안");
            assert_eq!(err.code, ErrorCode::NotEditable, "{} {on}", name(x));
        }
        assert_eq!(shape(&e), before, "{}", name(x));
        // 없는 자리.
        for pos in [at(0, 9999, 0), at(7, 0, 0), at(0, 0, 9999)] {
            let err = e.apply(&[EditCmd::PageBreak { at: pos, on: true }], 0).expect_err("없는 자리");
            assert_eq!(err.code, ErrorCode::BadPosition, "{}", name(x));
        }
    }
}

/// 표 앞(표만 든 문단의 맨 앞)에도 넣을 수 있다: 표 문단에 표시만 켜므로 표는 그대로다.
#[test]
fn a_table_paragraph_can_start_a_page() {
    for x in FORMATS {
        let mut e = open(&fixture(EditFixture::Table, x));
        let r = e.apply(&[brk(1, 0, true)], 0).expect("표 앞");
        assert_eq!((r.caret.pos, r.page_count), (at(0, 1, 0), 2), "{}", name(x));
        saved_like_screen(&mut e, name(x));
        // 표 머리만 rhwp가 다르게 쓰는(단위 안에서 병합되는) 표도 된다.
        let mut e = open(&if x { inner_hwpx_fixture() } else { inner_hwp_fixture() });
        let r = e.apply(&[brk(1, 0, true)], 0).expect("머리만 잠긴 표 앞");
        assert_eq!((r.page_count, r.skipped), (2, 0), "{}", name(x));
        saved_like_screen(&mut e, name(x));
    }
}

/// 잠긴 문단(홀수 문단) 앞에 넣으면 앞 문단 끝에서 나눈다. 가운데서는 거절한다. 잠긴 문단은 그대로다.
#[test]
fn before_a_locked_paragraph_the_previous_one_splits() {
    for x in FORMATS {
        let o = locked_format_fixture(x);
        let mut e = open(&o);
        let before = shape(&e);
        let r = e.apply(&[brk(3, 0, true)], 0).expect("잠긴 문단 앞");
        assert_eq!((r.caret.pos, r.page_count, r.skipped), (at(0, 3, 0), 2, 1), "{}", name(x));
        let now = texts(e.core_for_test());
        assert_eq!((now[2].as_str(), now[3].as_str(), now[4].as_str()), (before.0[2].as_str(), "", before.0[3].as_str()));
        assert_eq!(starts(e.core_for_test()), [3], "{}", name(x));
        saved_like_screen(&mut e, name(x));
        // 되돌리고 다시 해도 같은 곳이다(기록에는 실제로 한 명령이 남는다).
        e.undo(0).expect("되돌리기").expect("있음");
        assert_eq!(shape(&e), before, "{}", name(x));
        assert!(save(&mut e) == o, "{}", name(x));
        e.redo(0).expect("다시 하기").expect("있음");
        assert_eq!(texts(e.core_for_test()), now, "{}", name(x));
        saved_like_screen(&mut e, name(x));

        // 잠긴 문단 가운데는 고치기 전에 거절한다.
        let mut e = open(&o);
        let err = e.apply(&[brk(3, 2, true)], 0).expect_err("잠긴 문단 가운데");
        assert_eq!(err.code, ErrorCode::PartLocked, "{}", name(x));
        assert_eq!(shape(&e), before, "{}", name(x));
    }
}

// ---- 지금 상태 묻기 ----

#[test]
fn format_state_tells_whether_the_paragraph_starts_a_page() {
    for x in FORMATS {
        let mut e = open(&plain(2, x));
        for (p, want) in [(9, false), (10, true), (11, false)] {
            assert_eq!(e.format_state(&at(0, p, 1), &at(0, p, 1)).expect("모양").page_break, want, "{} {p}", name(x));
        }
        // 범위면 첫 문단.
        assert!(!e.format_state(&at(0, 9, 0), &at(0, 10, 2)).expect("모양").page_break);
        e.apply(&[brk(10, 0, false)], 0).expect("지우기");
        assert!(!e.format_state(&at(0, 10, 0), &at(0, 10, 0)).expect("모양").page_break, "{}", name(x));
        // 칸 안은 늘 거짓.
        let mut e = open(&fixture(EditFixture::Table, x));
        e.apply(&[brk(1, 0, true)], 0).expect("표 앞");
        let cell = TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
        assert!(!e.format_state(&cell, &cell).expect("모양").page_break, "{}", name(x));
        assert!(e.format_state(&at(0, 1, 0), &at(0, 1, 0)).expect("모양").page_break, "{}", name(x));
    }
}
