//! 두 번째 바퀴 N4: 용지와 여백(`EditCmd::SetPage`, `DocEngine::page_setup`).
//! `cargo test -p bitgeul-core --all-features --test page_setup`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 무엇이 원본에 심기고 무엇이 거절되는지, 바뀐 바이트의 자리는
//! `tests/section_head.rs`가 본다. 문서는 `head_fixture`(구역 첫 문단에 심은 차이마다 하나)다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::preserve::{
    look_walk, merge, note_walk, page_walk, text_walk, verify, verify_units, PreserveOptions, VerifyFailure,
};
use bitgeul_core::protocol::{EditCmd, ErrorCode, PageMargins, PageSetup, TextPos, BODY_MIN_HU, PAGE_MAX_HU};
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, edit_fixture, edit_fixture_hwpx, head_fixture, EditFixture, HeadDiff, HEAD_NOTE_PARA,
    HEAD_PARAS,
};

/// (hwpx인가, 첫 문단에 심은 차이): 모두 용지를 바꿀 수 있어야 한다.
const HEADS: [(bool, HeadDiff); 9] = [
    (true, HeadDiff::None),
    (true, HeadDiff::GridAttr),
    (true, HeadDiff::TabStop),
    (true, HeadDiff::TableHead),
    (true, HeadDiff::Locked),
    (false, HeadDiff::None),
    (false, HeadDiff::SecdHead),
    (false, HeadDiff::TableHead),
    (false, HeadDiff::Locked),
];

/// 지금 용지에서 값을 바꾸는 것.
type Change = fn(&mut PageSetup);

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn two_sections(hwpx: bool) -> Vec<u8> {
    if hwpx {
        edit_fixture_hwpx(EditFixture::TwoSections)
    } else {
        edit_fixture(EditFixture::TwoSections)
    }
}

/// 구역 `section`의 첫 쪽에서 물은 지금 용지.
fn of_section(e: &mut DocEngine, section: u32) -> PageSetup {
    (0..e.page_count()).map(|p| e.page_setup(p).expect("지금 용지")).find(|p| p.section == section).expect("구역의 쪽")
}

/// 구역 `section`의 지금 값에서 `f`가 바꾼 용지 명령.
fn cmd(e: &mut DocEngine, section: u32, f: impl Fn(&mut PageSetup)) -> EditCmd {
    let mut p = of_section(e, section);
    f(&mut p);
    let PageSetup { width, height, landscape, margins, .. } = p;
    EditCmd::SetPage { section, width, height, landscape, margins }
}

/// 왼쪽·오른쪽 여백을 5mm씩 좁게.
fn narrower(p: &mut PageSetup) {
    p.margins.left -= 1417;
    p.margins.right -= 1417;
}

/// 가로 방향의 A5, 여백 일곱을 모두 다르게.
fn a5_landscape(p: &mut PageSetup) {
    (p.width, p.height, p.landscape) = (41952, 59528, true);
    p.margins = PageMargins { left: 5000, right: 5001, top: 4002, bottom: 4003, header: 2004, footer: 2005, gutter: 1006 };
}

/// 본문 폭은 그대로: 위 여백만.
fn lower(p: &mut PageSetup) {
    p.margins.top += 1000;
}

/// 제품 저장 길(파일 쓰기 빼고). 검증을 통과한 저장본.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 저장본을 다시 열면 용지·쪽 수·글·머리말·각주가 화면과 같다(쪽마다 글자 자리는 `verify`가 본다).
fn saved_like_screen(e: &mut DocEngine, what: &str) -> Vec<u8> {
    let out = save(e);
    let re = open(&out);
    let (a, b) = (re.core_for_test(), e.core_for_test());
    assert_eq!(re.page_count(), e.page_count(), "{what}: 쪽 수");
    assert_eq!(page_walk(a), page_walk(b), "{what}: 용지");
    assert_eq!(text_walk(a), text_walk(b), "{what}: 글");
    assert_eq!(note_walk(a), note_walk(b), "{what}: 머리말·각주");
    out
}

/// 다섯 가지 첫 문단(과 통째로 잠긴 것)에서 바꾸고 저장한다. 되돌리면 원본 바이트 그대로이고 다시 하기는 같은 화면이다.
#[test]
fn change_save_undo_and_redo() {
    for (x, d) in HEADS {
        let o = head_fixture(x, d);
        for (name, f) in [("좁게", narrower as Change), ("가로 A5", a5_landscape), ("위 여백", lower)] {
            let what = format!("{d:?} hwpx {x} {name}");
            let mut e = open(&o);
            let before = (page_walk(e.core_for_test()), e.page_count());
            let c = cmd(&mut e, 0, f);
            let r = e.apply(std::slice::from_ref(&c), 0).expect("용지");
            assert_eq!((r.revision, r.page_count), (1, e.page_count()), "{what}");
            assert_eq!(r.caret.pos, TextPos { section: 0, para: 0, offset: 0, cell: vec![] }, "{what}");
            assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Snapshot, "{what}");
            assert_eq!(cmd(&mut e, 0, |_| {}), c, "{what}: 묻으면 바꾼 값");
            let out = saved_like_screen(&mut e, &what);
            assert!(out != o, "{what}");
            let after = page_walk(e.core_for_test());
            e.undo(0).expect("되돌리기").expect("있음");
            assert_eq!((page_walk(e.core_for_test()), e.page_count()), before, "{what}: 되돌림");
            assert!(save(&mut e) == o, "{what}: 되돌리면 원본 바이트 그대로");
            e.redo(0).expect("다시 하기").expect("있음");
            assert_eq!(page_walk(e.core_for_test()), after, "{what}: 다시 하기");
            assert!(saved_like_screen(&mut e, &what) == out, "{what}: 다시 하면 같은 저장본");
        }
    }
}

/// 본문 폭을 바꿨다가 명령으로 처음 값을 다시 넣으면 용지 값은 원본과 같다. 본문은 다시 접힌 것이라 줄 배치는 원본을 쓰지 않는다.
#[test]
fn going_back_to_the_first_width_follows_the_screen() {
    for (x, d) in HEADS {
        let what = format!("{d:?} hwpx {x}");
        let o = head_fixture(x, d);
        let mut e = open(&o);
        let first = cmd(&mut e, 0, |_| {});
        let c = cmd(&mut e, 0, narrower);
        e.apply(&[c], 0).expect("좁게");
        e.apply(&[first], 0).expect("처음 값");
        assert!(e.export_for_save().expect("내보내기").journal.refolded(0), "{what}");
        saved_like_screen(&mut e, &what);
        e.undo(0).expect("되돌리기").expect("있음");
        e.undo(0).expect("되돌리기").expect("있음");
        assert!(!e.export_for_save().expect("내보내기").journal.refolded(0), "{what}");
        assert!(save(&mut e) == o, "{what}: 모두 되돌리면 원본");
    }
}

/// 용지를 바꾼 뒤 본문·각주 문단을 고치고 나누고 합쳐도 저장된다. 여러 명령을 한 묶음으로도 보낸다.
#[test]
fn edits_after_the_change_are_saved_together() {
    for (x, d) in HEADS {
        let what = format!("{d:?} hwpx {x}");
        let o = head_fixture(x, d);
        let mut e = open(&o);
        let at = |para: u32, offset: u32| TextPos { section: 0, para, offset, cell: vec![] };
        let page = cmd(&mut e, 0, narrower);
        let cmds = [
            page,
            EditCmd::InsertText { at: at(HEAD_NOTE_PARA, 1), text: "새 글 ".into() },
            EditCmd::SplitParagraph { at: at(HEAD_PARAS - 1, 12) },
            EditCmd::JoinWithPrevious { at: at(HEAD_PARAS - 2, 0) },
        ];
        e.apply(&cmds, 0).expect("묶음");
        saved_like_screen(&mut e, &what);
        e.undo(0).expect("되돌리기").expect("있음");
        assert!(save(&mut e) == o, "{what}: 묶음은 되돌리기 한 번");
    }
}

/// 여러 구역 문서에서는 그 구역만 바뀐다.
#[test]
fn only_the_named_section_changes() {
    for x in [false, true] {
        for k in [0, 1] {
            let what = format!("구역 {k} hwpx {x}");
            let mut e = open(&two_sections(x));
            let before = page_walk(e.core_for_test());
            let c = cmd(&mut e, k, narrower);
            let r = e.apply(&[c], 0).expect("용지");
            assert_eq!(r.caret.pos.section, k, "{what}");
            let after = page_walk(e.core_for_test());
            let changed: Vec<usize> = (0..before.len()).filter(|i| before[*i] != after[*i]).collect();
            assert_eq!(changed, [k as usize], "{what}");
            saved_like_screen(&mut e, &what);
        }
    }
}

#[test]
fn the_same_values_leave_no_history() {
    for (x, d) in HEADS {
        let what = format!("{d:?} hwpx {x}");
        let o = head_fixture(x, d);
        let mut e = open(&o);
        let same = cmd(&mut e, 0, |_| {});
        assert_eq!(e.apply(&[same], 0).expect("같은 값").revision, 0, "{what}: 수정 번호 그대로");
        assert!(e.undo(0).expect("되돌리기").is_none(), "{what}: 기록 없음");
        assert!(e.snapshot_ids_for_test().is_empty(), "{what}: 남은 사본 없음");
        assert!(save(&mut e) == o, "{what}");
    }
}

/// 범위 밖의 값은 `BAD_ARGS`, 없는 구역은 `BAD_POSITION`. 문서는 그대로다.
#[test]
fn bad_values_are_refused() {
    let bad: [(&str, Change); 10] = [
        ("음수 폭", |p| p.width = -1),
        ("음수 여백", |p| p.margins.header = -1),
        ("음수 제본 여백", |p| p.margins.gutter = -1),
        ("5m를 넘는 폭", |p| p.width = PAGE_MAX_HU + 1),
        ("5m를 넘는 높이", |p| p.height = PAGE_MAX_HU + 1),
        ("본문 폭이 30mm보다 1 작다", |p| p.margins.left = p.width - p.margins.right - BODY_MIN_HU + 1),
        ("제본 여백까지 빼면 좁다", |p| p.margins.gutter = p.width - p.margins.left - p.margins.right - BODY_MIN_HU + 1),
        ("본문 높이가 모자란다", |p| p.margins.bottom = p.height),
        ("가로로 눕히면 본문 높이가 모자란다", |p| (p.width, p.landscape) = (24000, true)),
        ("넘치는 여백", |p| (p.margins.left, p.margins.right) = (i32::MAX, i32::MAX)),
    ];
    for x in [false, true] {
        let o = head_fixture(x, HeadDiff::None);
        let mut e = open(&o);
        for (what, f) in bad {
            let c = cmd(&mut e, 0, f);
            let err = e.apply(&[c], 0).expect_err(what);
            assert_eq!(err.code, ErrorCode::BadArgs, "hwpx {x} {what}");
        }
        let EditCmd::SetPage { width, height, landscape, margins, .. } = cmd(&mut e, 0, |_| {}) else { unreachable!() };
        let err = e.apply(&[EditCmd::SetPage { section: 1, width, height, landscape, margins }], 0).expect_err("없는 구역");
        assert_eq!(err.code, ErrorCode::BadPosition, "hwpx {x}");
        let pages = e.page_count();
        assert_eq!(e.page_setup(pages).expect_err("없는 쪽").code, ErrorCode::PageOutOfRange, "hwpx {x}");
        assert!(e.undo(0).expect("되돌리기").is_none(), "hwpx {x}: 기록 없음");
        assert!(save(&mut e) == o, "hwpx {x}: 문서 그대로");
        // 꼭 끝값은 받는다.
        let c = cmd(&mut e, 0, |p| p.margins.left = p.width - p.margins.right - BODY_MIN_HU);
        e.apply(&[c], 0).expect("본문 폭 30mm");
        let c = cmd(&mut e, 0, |p| (p.width, p.height) = (PAGE_MAX_HU, PAGE_MAX_HU));
        e.apply(&[c], 0).expect("5m");
    }
}

/// 원본에 심을 수 없는 구역은 `PART_LOCKED`이고 묻는 답도 그렇다. 값이 같으면 잠금을 묻지 않는다.
#[test]
fn a_page_that_cannot_be_planted_is_locked() {
    for x in [false, true] {
        let what = format!("hwpx {x}");
        let o = head_fixture(x, HeadDiff::PageDef);
        let mut e = open(&o);
        assert!(e.page_setup(0).expect("지금 용지").locked, "{what}");
        let same = cmd(&mut e, 0, |_| {});
        assert_eq!(e.apply(&[same], 0).expect("같은 값").revision, 0, "{what}");
        for f in [narrower as Change, lower] {
            let c = cmd(&mut e, 0, f);
            let err = e.apply(&[c], 0).expect_err("잠김");
            assert_eq!(err.code, ErrorCode::PartLocked, "{what}");
        }
        assert!(save(&mut e) == o, "{what}: 문서 그대로");
        // 다른 문단은 그대로 고칠 수 있다.
        let at = TextPos { section: 0, para: 1, offset: 0, cell: vec![] };
        e.apply(&[EditCmd::InsertText { at, text: "글".into() }], 0).expect("글");
        save(&mut e);
    }
}

/// 보기만 하는 문서도 값은 준다.
#[test]
fn view_only_documents_answer_locked() {
    let mut e = open(&all_locked_hwpx_fixture());
    let p = e.page_setup(0).expect("지금 용지");
    assert!(p.locked && p.width > 0 && p.height > p.width);
    for (x, d) in HEADS {
        assert!(!open(&head_fixture(x, d)).page_setup(0).expect("지금 용지").locked, "{d:?} hwpx {x}");
    }
}

/// 묶음 가운데서 실패하면 용지도 되돌아간다.
#[test]
fn a_failed_batch_leaves_nothing() {
    for x in [false, true] {
        let o = head_fixture(x, HeadDiff::Locked);
        let mut e = open(&o);
        let before = page_walk(e.core_for_test());
        let (a, b) = (cmd(&mut e, 0, narrower), cmd(&mut e, 0, a5_landscape));
        e.fail_after_for_test(1);
        assert_eq!(e.apply(&[a, b], 0).expect_err("시험 고리").code, ErrorCode::EditFailed);
        assert_eq!(page_walk(e.core_for_test()), before, "hwpx {x}");
        assert!(e.snapshot_ids_for_test().is_empty(), "hwpx {x}: 남은 사본 없음");
        assert!(save(&mut e) == o, "hwpx {x}");
    }
}

/// 다시 접은 구역은 쪽마다 글자의 차례와 자리도 화면과 견준다: 글자 하나가 없거나, 옆으로 0.5px·아래로 한 줄 옮겨져 있거나, 쪽
/// 하나가 모자라면 거절한다. 다시 접지 않았으면 견주지 않는다.
#[test]
fn a_page_that_looks_different_is_refused() {
    for x in [false, true] {
        let mut e = open(&head_fixture(x, HeadDiff::Locked));
        let c = cmd(&mut e, 0, narrower);
        e.apply(&[c], 0).expect("용지");
        let snap = e.export_for_save().expect("내보내기");
        let out = save(&mut e);
        let look = &snap.shapes.layout.look;
        assert_eq!(look.len(), e.page_count() as usize, "hwpx {x}: 쪽마다 하나");
        assert!(look.iter().all(|p| p.glyphs.len() > 10), "hwpx {x}");
        assert_eq!(*look, look_walk(e.core_for_test(), &[0]), "hwpx {x}");
        assert!(look_walk(e.core_for_test(), &[1]).is_empty(), "hwpx {x}: 다른 구역");
        let check = |f: &dyn Fn(&mut bitgeul_core::preserve::LayoutExpect)| {
            let mut s = snap.shapes.clone();
            f(&mut s.layout);
            verify(&out, &snap.r1, &snap.text, &snap.pictures, &s).err()
        };
        assert_eq!(check(&|_| {}), None, "hwpx {x}");
        let wrong = Some(VerifyFailure::Look { page: 1 });
        assert_eq!(check(&|l| _ = l.look[1].glyphs.pop()), wrong, "hwpx {x}: 글자 하나");
        assert_eq!(check(&|l| l.look[1].glyphs[3].0 = '틀'), wrong, "hwpx {x}: 다른 글자");
        assert_eq!(check(&|l| l.look[1].glyphs[3].1 += 5 + 10), wrong, "hwpx {x}: 옆으로");
        assert_eq!(check(&|l| l.look[1].glyphs[3].2 += 400), wrong, "hwpx {x}: 아래로");
        let last = look.len() as u32 - 1;
        let short = check(&|l| _ = l.look.pop());
        assert_eq!(short, Some(VerifyFailure::Look { page: last }), "hwpx {x}: 쪽 하나");
        let not_refolded = check(&|l| (l.refolded, l.look) = Default::default());
        assert_eq!(not_refolded, None, "hwpx {x}: 견주지 않음");
    }
}
