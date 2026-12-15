//! 본문 편집 골격 시험(T2). `cargo test -p bitgeul-core --all-features --test edit_body`
//!
//! 모두 `edit_fixture(Plain{pages:2})`(구역 0, 문단 20개 "빛글 시험 {쪽}-{줄}") 위에서 본다.
//! 문단 글은 rhwp `get_text_range_native`로 확인한다.
#![cfg(feature = "testkit")]

use std::time::Instant;

use bitgeul_core::engine::journal::EditJournal;
use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, NotEditableReason, TextPos};
use bitgeul_core::testkit::{edit_fixture, hwp_fixture, hwpx_fixture, EditFixture};

fn plain(pages: u32) -> DocEngine {
    DocEngine::open(&edit_fixture(EditFixture::Plain { pages })).expect("열기")
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn insert(para: u32, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: pos(para, offset), text: text.to_string() }
}

fn delete(from: (u32, u32), to: (u32, u32)) -> EditCmd {
    EditCmd::DeleteRange { from: pos(from.0, from.1), to: pos(to.0, to.1) }
}

fn para_count(e: &DocEngine) -> usize {
    e.core_for_test().get_paragraph_count_native(0).unwrap()
}

fn text(e: &DocEngine, para: usize) -> String {
    let core = e.core_for_test();
    let len = core.get_paragraph_length_native(0, para).unwrap();
    core.get_text_range_native(0, para, 0, len).unwrap()
}

fn texts(e: &DocEngine) -> Vec<String> {
    (0..para_count(e)).map(|p| text(e, p)).collect()
}

fn chars(s: &str, from: usize, to: usize) -> String {
    s.chars().skip(from).take(to - from).collect()
}

fn len(s: &str) -> u32 {
    s.chars().count() as u32
}

#[test]
fn insert_moves_caret_and_bumps_revision() {
    let mut e = plain(2);
    assert_eq!(e.revision(), 0);
    let before = text(&e, 1);
    let r = e.apply(&[insert(1, 2, "가😀\t")], 0).unwrap();
    let want = format!("{}가😀\t{}", chars(&before, 0, 2), chars(&before, 2, before.chars().count()));
    assert_eq!(text(&e, 1), want);
    assert_eq!(r.caret.pos, pos(1, 5));
    assert_eq!(r.revision, 1);
    assert_eq!(e.revision(), 1);
    assert_eq!(r.page_count, 2);
    assert_eq!(e.page_count(), 2);
}

#[test]
fn batch_of_commands_is_one_layout() {
    let mut e = plain(2);
    let n = para_count(&e);
    let t1 = text(&e, 1);
    let r = e
        .apply(
            &[
                insert(1, 0, "앞"),
                EditCmd::SplitParagraph { at: pos(1, 3) },
                insert(2, 0, "뒤"),
            ],
            0,
        )
        .unwrap();
    assert_eq!(r.revision, 1, "요청 하나는 수정 번호 하나");
    assert_eq!(para_count(&e), n + 1);
    let joined = format!("앞{t1}");
    assert_eq!(text(&e, 1), chars(&joined, 0, 3));
    assert_eq!(text(&e, 2), format!("뒤{}", chars(&joined, 3, joined.chars().count())));
    assert_eq!(r.caret.pos, pos(2, 1));
}

#[test]
fn delete_range_across_paragraphs() {
    let mut e = plain(2);
    let n = para_count(&e);
    let (t1, t3) = (text(&e, 1), text(&e, 3));
    let r = e.apply(&[delete((1, 3), (3, 2))], 0).unwrap();
    assert_eq!(para_count(&e), n - 2);
    assert_eq!(text(&e, 1), format!("{}{}", chars(&t1, 0, 3), chars(&t3, 2, t3.chars().count())));
    assert_eq!(r.caret.pos, pos(1, 3));
    assert_eq!(r.revision, 1);
}

#[test]
fn delete_of_paragraph_boundary_becomes_join() {
    let mut e = plain(2);
    let n = para_count(&e);
    let (t1, t2) = (text(&e, 1), text(&e, 2));
    let r = e.apply(&[delete((1, len(&t1)), (2, 0))], 0).unwrap();
    let applied = e.last_applied_for_test();
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].forward, EditCmd::JoinWithPrevious { at: pos(2, 0) });
    assert_eq!(applied[0].undo, UndoView::Split { at: pos(1, len(&t1)) });
    assert_eq!(para_count(&e), n - 1);
    assert_eq!(text(&e, 1), format!("{t1}{t2}"));
    assert_eq!(r.caret.pos, pos(1, len(&t1)));
}

#[test]
fn join_at_container_start_is_noop() {
    let mut e = plain(2);
    let before = texts(&e);
    let r = e.apply(&[EditCmd::JoinWithPrevious { at: pos(0, 0) }], 0).unwrap();
    assert_eq!(r.revision, 0);
    assert_eq!(e.revision(), 0);
    assert_eq!(r.caret.pos, pos(0, 0));
    assert_eq!(texts(&e), before);
    // 문서를 바꾸지 않았으니 원본 기준(R0')도 아직 만들지 않는다.
    assert!(e.r0_for_test().is_none());
}

#[test]
fn join_merges_and_reports_previous_length() {
    let mut e = plain(2);
    let (t4, t5) = (text(&e, 4), text(&e, 5));
    let r = e.apply(&[EditCmd::JoinWithPrevious { at: pos(5, 0) }], 0).unwrap();
    assert_eq!(text(&e, 4), format!("{t4}{t5}"));
    assert_eq!(r.caret.pos, pos(4, len(&t4)));
    let applied = e.last_applied_for_test();
    assert_eq!(applied[0].undo, UndoView::Split { at: pos(4, len(&t4)) });
}

#[test]
fn bad_positions_rejected_without_change() {
    let mut e = plain(2);
    let bytes = e.core_for_test().export_hwp_native().unwrap();
    let cell = TextPos {
        section: 0,
        para: 1,
        offset: 0,
        cell: vec![CellStep { control: 0, cell: 0, para: 0 }],
    };
    let cases = vec![
        insert(999, 0, "가"),
        insert(1, 100, "가"),
        EditCmd::InsertText { at: TextPos { section: 5, ..pos(0, 0) }, text: "가".into() },
        delete((1, 5), (1, 2)),
        delete((3, 0), (1, 0)),
        delete((1, 0), (1, 100)),
        EditCmd::DeleteRange { from: pos(1, 0), to: cell.clone() },
        EditCmd::DeleteRange {
            from: pos(1, 0),
            to: TextPos { section: 1, ..pos(0, 0) },
        },
        insert(1, 0, "가\n나"),
        insert(1, 0, "가\r나"),
        EditCmd::SplitParagraph { at: pos(1, 100) },
        EditCmd::JoinWithPrevious { at: pos(2, 1) },
        EditCmd::JoinWithPrevious { at: pos(999, 0) },
    ];
    for cmd in cases {
        let err = e.apply(std::slice::from_ref(&cmd), 0).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadPosition, "{cmd:?}");
        assert_eq!(e.revision(), 0, "{cmd:?}");
    }
    // 빈 요청도 거절한다.
    assert_eq!(e.apply(&[], 0).unwrap_err().code, ErrorCode::BadPosition);
    assert_eq!(e.core_for_test().export_hwp_native().unwrap(), bytes);
}

#[test]
fn bad_position_later_in_batch_rolls_back() {
    let mut e = plain(2);
    let before = texts(&e);
    let err = e.apply(&[insert(1, 0, "가"), insert(1, 100, "나")], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
    assert_eq!(texts(&e), before);
    assert_eq!(e.revision(), 0);
}

#[test]
fn failure_midway_rolls_back() {
    let mut e = plain(2);
    let before = texts(&e);
    e.fail_after_for_test(1);
    let err = e
        .apply(
            &[
                insert(1, 0, "가"),
                EditCmd::SplitParagraph { at: pos(3, 2) },
                insert(5, 0, "나"),
            ],
            0,
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::EditFailed);
    assert_eq!(texts(&e), before);
    assert_eq!(e.revision(), 0);
    // 지도도 편집 전으로 돌아간다(처음 손대기 전이라 지도 없음).
    assert_eq!(e.journal().section(0), None);
    // 고리는 한 번만 걸린다.
    e.apply(&[insert(1, 0, "가")], 0).unwrap();
    assert_eq!(e.revision(), 1);
}

#[test]
fn failure_midway_rolls_back_split_and_delete() {
    let mut e = plain(2);
    let before = texts(&e);
    e.fail_after_for_test(3);
    let err = e
        .apply(
            &[
                EditCmd::SplitParagraph { at: pos(3, 2) },
                delete((5, 1), (7, 3)),
                EditCmd::JoinWithPrevious { at: pos(9, 0) },
                insert(1, 0, "가"),
            ],
            0,
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::EditFailed);
    assert_eq!(texts(&e), before);
    assert_eq!(e.revision(), 0);
}

#[test]
fn journal_tracks_split_join_delete() {
    let mut e = plain(2);
    let n = para_count(&e) as u32;
    assert_eq!(e.journal().section(0), None, "손대기 전에는 지도가 없다");

    e.apply(&[EditCmd::SplitParagraph { at: pos(1, 3) }], 0).unwrap();
    let mut want: Vec<Option<u32>> = vec![Some(0), Some(1), None];
    want.extend((2..n).map(Some));
    assert_eq!(e.journal().section(0), Some(want.as_slice()));

    e.apply(&[EditCmd::JoinWithPrevious { at: pos(2, 0) }], 0).unwrap();
    let identity: Vec<Option<u32>> = (0..n).map(Some).collect();
    assert_eq!(e.journal().section(0), Some(identity.as_slice()));

    e.apply(&[delete((1, 3), (3, 2))], 0).unwrap();
    let mut want: Vec<Option<u32>> = vec![Some(0), Some(1)];
    want.extend((4..n).map(Some));
    assert_eq!(e.journal().section(0), Some(want.as_slice()));

    // 같은 문단 안 넣기·지우기는 지도를 바꾸지 않는다.
    e.apply(&[insert(5, 0, "가"), delete((6, 0), (6, 2))], 0).unwrap();
    assert_eq!(e.journal().section(0), Some(want.as_slice()));
}

#[test]
fn journal_unit_operations() {
    let mut j = EditJournal::new(2);
    assert_eq!(j.section(0), None);
    j.touch(1, 4);
    assert_eq!(j.section(1), Some(&[Some(0), Some(1), Some(2), Some(3)][..]));
    let snap = j.snapshot(&[1]);
    j.touch(1, 99); // 두 번째부터는 그대로
    j.split(1, 0);
    assert_eq!(j.section(1), Some(&[Some(0), None, Some(1), Some(2), Some(3)][..]));
    j.join(1, 2);
    assert_eq!(j.section(1), Some(&[Some(0), None, Some(2), Some(3)][..]));
    j.remove(1, 0, 2);
    assert_eq!(j.section(1), Some(&[Some(0), Some(3)][..]));
    j.restore(&snap);
    assert_eq!(j.section(1), Some(&[Some(0), Some(1), Some(2), Some(3)][..]));
    let untouched = j.snapshot(&[0]);
    j.touch(0, 2);
    j.restore(&untouched);
    assert_eq!(j.section(0), None);
    assert_eq!(j.section(7), None);
}

#[test]
fn undo_records_capture_text_and_runs() {
    let mut e = plain(2);
    let t1 = text(&e, 1);
    e.apply(&[delete((1, 2), (1, 5))], 0).unwrap();
    let applied = e.last_applied_for_test();
    match &applied[0].undo {
        UndoView::Reinsert { at, pieces } => {
            assert_eq!(at, &pos(1, 2));
            assert_eq!(pieces.len(), 1);
            assert_eq!(pieces[0].text, chars(&t1, 2, 5));
            assert!(pieces[0].runs.contains("charShapeId"), "{}", pieces[0].runs);
            assert!(!pieces[0].next_meta);
        }
        other => panic!("Reinsert여야 한다: {other:?}"),
    }

    // 여러 문단: 조각마다 글, 마지막 말고는 다음 문단 메타.
    let (t3, t4, t5) = (text(&e, 3), text(&e, 4), text(&e, 5));
    e.apply(&[delete((3, 4), (5, 2))], 0).unwrap();
    match &e.last_applied_for_test()[0].undo {
        UndoView::Reinsert { at, pieces } => {
            assert_eq!(at, &pos(3, 4));
            let got: Vec<_> = pieces.iter().map(|p| (p.text.clone(), p.next_meta)).collect();
            assert_eq!(
                got,
                vec![
                    (chars(&t3, 4, t3.chars().count()), true),
                    (t4.clone(), true),
                    (chars(&t5, 0, 2), false),
                ]
            );
        }
        other => panic!("Reinsert여야 한다: {other:?}"),
    }

    // 컨트롤(구역 정의)이 있는 문단 0을 지우면 문단 조각으로 되돌린다.
    e.apply(&[delete((0, 0), (0, 2))], 0).unwrap();
    assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Fragment { section: 0 });
}

#[test]
fn insert_and_split_undo_records() {
    let mut e = plain(2);
    e.apply(&[insert(2, 1, "가나"), EditCmd::SplitParagraph { at: pos(4, 3) }], 0).unwrap();
    let applied = e.last_applied_for_test();
    assert_eq!(applied[0].undo, UndoView::Delete { from: pos(2, 1), to: pos(2, 3) });
    assert_eq!(applied[0].caret, pos(2, 3));
    assert_eq!(applied[1].undo, UndoView::Join { at: pos(5, 0) });
    assert_eq!(applied[1].caret, pos(5, 0));
}

#[test]
fn r0_captured_once_before_first_change() {
    let mut e = plain(2);
    let before = texts(&e);
    assert!(e.r0_for_test().is_none());
    e.apply(&[insert(1, 0, "가"), EditCmd::SplitParagraph { at: pos(2, 2) }], 0).unwrap();
    let r0 = e.r0_for_test().expect("첫 편집 뒤 R0'").to_vec();
    let reopened = DocEngine::open(&r0).expect("R0' 다시 열기");
    assert_eq!(texts(&reopened), before, "R0'는 편집 전 문서");
    e.apply(&[insert(3, 0, "나")], 0).unwrap();
    assert_eq!(e.r0_for_test().unwrap(), r0.as_slice(), "R0'는 한 번만 만든다");
}

#[test]
fn hwpx_and_old_formats_not_editable() {
    let hwp = DocEngine::open(&hwp_fixture(1)).unwrap();
    let ed = hwp.editability();
    assert!(ed.editable);
    assert_eq!(ed.reason, None);

    let mut x = DocEngine::open(&hwpx_fixture(1)).unwrap();
    let ed = x.editability();
    assert!(!ed.editable);
    assert_eq!(ed.reason, Some(NotEditableReason::HwpxNotReady));
    assert_eq!(x.apply(&[insert(0, 0, "가")], 0).unwrap_err().code, ErrorCode::NotEditable);
    assert_eq!(x.revision(), 0);
    assert!(x.r0_for_test().is_none());
}

#[test]
fn original_bytes_kept() {
    let bytes = edit_fixture(EditFixture::Plain { pages: 1 });
    let e = DocEngine::open(&bytes).unwrap();
    assert_eq!(&e.original()[..], bytes.as_slice());
}

#[test]
fn edit_clears_svg_cache_and_pages_follow() {
    let mut e = plain(1);
    let a = e.render_svg(0).unwrap();
    assert_eq!(e.cache_stats().svg_pages, 1);
    // 쪽이 넘치도록 문단을 많이 나눈다.
    let cmds: Vec<EditCmd> =
        (0..40).map(|i| EditCmd::SplitParagraph { at: pos(5 + i, 0) }).collect();
    e.apply(&cmds, 0).unwrap();
    assert_eq!(e.cache_stats().svg_pages, 0, "편집 뒤에는 쪽 그림 캐시를 버린다");
    assert!(e.page_count() > 1, "쪽 정보를 다시 모은다");
    assert_eq!(e.pages().len() as u32, e.page_count());
    let b = e.render_svg(0).unwrap();
    assert!(!b.is_empty());
    drop(a);
}

/// `after_change`의 쪽 정보 다시 모으기 시간(보고용). `--ignored --nocapture`로 돌린다.
#[test]
#[ignore]
fn after_change_timing() {
    for pages in [4u32, 120] {
        let mut e = plain(pages);
        let mut best = u128::MAX;
        for _ in 0..5 {
            let t = Instant::now();
            e.after_change_for_test();
            best = best.min(t.elapsed().as_micros());
        }
        let t = Instant::now();
        e.apply(&[insert(1, 0, "가")], 0).unwrap();
        let apply = t.elapsed().as_micros();
        eprintln!("{pages}쪽: after_change 최소 {best}µs, 넣기 한 번(apply 전체) {apply}µs");
    }
}
