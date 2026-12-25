//! 본문 편집 골격 시험(T2). `cargo test -p bitgeul-core --all-features --test edit_body`
//!
//! 모두 `edit_fixture(Plain{pages:2})`(구역 0, 문단 20개 "빛글 시험 {쪽}-{줄}") 위에서 본다.
//! 문단 글은 rhwp `get_text_range_native`로 확인한다.
#![cfg(feature = "testkit")]

use std::time::Instant;

use bitgeul_core::engine::journal::EditJournal;
use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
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
    // 합치기로 하지만 다시 할 명령은 받은 지우기다(이어 넣을 자리를 누름틀의 어느 쪽으로 할지 거기서 안다).
    assert_eq!(applied[0].forward, delete((1, len(&t1)), (2, 0)));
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
    e.keep_r0_for_test();
    let before = texts(&e);
    assert!(e.r0_for_test().is_none());
    e.apply(&[insert(1, 0, "가"), EditCmd::SplitParagraph { at: pos(2, 2) }], 0).unwrap();
    let r0 = e.r0_for_test().expect("첫 편집 뒤 R0'").to_vec();
    let reopened = DocEngine::open(&r0).expect("R0' 다시 열기");
    assert_eq!(texts(&reopened), before, "R0'는 편집 전 문서");
    e.apply(&[insert(3, 0, "나")], 0).unwrap();
    assert_eq!(e.r0_for_test().unwrap(), r0.as_slice(), "R0'는 한 번만 만든다");
}

/// hwp와 hwpx(`HWPX_EDITABLE`, T10b에서 켬)는 고칠 수 있다. 기준은 첫 고침 때 만든다.
#[test]
fn hwp_and_hwpx_editable() {
    const { assert!(bitgeul_core::engine::HWPX_EDITABLE) };
    let hwp = DocEngine::open(&hwp_fixture(1)).unwrap();
    let ed = hwp.editability();
    assert!(ed.editable);
    assert_eq!(ed.reason, None);

    let mut x = DocEngine::open(&hwpx_fixture(1)).unwrap();
    let ed = x.editability();
    assert!(ed.editable);
    assert_eq!(ed.reason, None);
    assert!(x.base_for_test().is_none());
    x.apply(&[insert(0, 0, "가")], 0).unwrap();
    assert_eq!(x.revision(), 1);
    assert!(x.base_for_test().is_some());
    assert!(x.r0_for_test().is_none(), "R0' 바이트는 기준을 만든 뒤 버린다");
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

// ---- 개체를 지키는 지우기(T2b) ----
//
// `object_fixture(kind)`: 문단 0 "첫 문단"(구역·단 정의), 1 "가나다라"+개체 끝(4), 2 개체 처음(0)+"마바사아",
// 3 "자차"+개체(2)+"카타", 4 개체만, 5 "파하". 표와 그림 두 가지로 같은 시험을 돌린다.

use bitgeul_core::testkit::{object_fixture, ObjectKind};
use rhwp::model::control::Control;

const KINDS: [ObjectKind; 2] = [ObjectKind::Table, ObjectKind::Picture];

fn objects(kind: ObjectKind) -> DocEngine {
    DocEngine::open(&object_fixture(kind)).expect("열기")
}

fn kind_char(c: &Control) -> char {
    match c {
        Control::SectionDef(_) => 'S',
        Control::ColumnDef(_) => 'C',
        Control::Table(_) => 'T',
        Control::Picture(_) => 'P',
        Control::Footnote(_) => 'F',
        _ => '?',
    }
}

/// 문단마다 (컨트롤 종류, 글 위치) 목록.
fn objs(e: &DocEngine) -> Vec<Vec<(char, usize)>> {
    e.core_for_test().document().sections[0]
        .paragraphs
        .iter()
        .map(|p| p.controls.iter().map(kind_char).zip(p.control_text_positions()).collect())
        .collect()
}

/// 문서 상태: 문단 글들과 문단마다의 개체.
fn snap(e: &DocEngine) -> (Vec<String>, Vec<Vec<(char, usize)>>) {
    (texts(e), objs(e))
}

fn obj_char(kind: ObjectKind) -> char {
    match kind {
        ObjectKind::Table => 'T',
        ObjectKind::Picture => 'P',
    }
}

/// `cmds`를 실행하고 `check`로 결과를 본 뒤, 되돌리면 처음과 같고 다시 하면 실행 뒤와 같은지 본다.
fn round_trip(
    kind: ObjectKind,
    cmds: &[EditCmd],
    check: impl Fn(&DocEngine, &(Vec<String>, Vec<Vec<(char, usize)>>)),
) {
    let mut e = objects(kind);
    let start = snap(&e);
    e.apply(cmds, 0).unwrap_or_else(|err| panic!("{kind:?} {cmds:?}: {err:?}"));
    let after = snap(&e);
    check(&e, &start);
    e.undo(10_000).unwrap().expect("되돌림");
    assert_eq!(snap(&e), start, "{kind:?} {cmds:?}: 되돌리면 처음과 같다");
    e.redo(20_000).unwrap().expect("다시 함");
    assert_eq!(snap(&e), after, "{kind:?} {cmds:?}: 다시 하면 실행 뒤와 같다");
    e.undo(30_000).unwrap().expect("다시 되돌림");
    assert_eq!(snap(&e), start, "{kind:?} {cmds:?}: 두 번째 되돌림");
}

#[test]
fn object_fixture_layout() {
    for kind in KINDS {
        let e = objects(kind);
        let k = obj_char(kind);
        assert_eq!(
            snap(&e),
            (
                ["첫 문단", "가나다라", "마바사아", "자차카타", "", "파하"].map(String::from).to_vec(),
                vec![
                    vec![('S', 0), ('C', 0)],
                    vec![(k, 4)],
                    vec![(k, 0)],
                    vec![(k, 2)],
                    vec![(k, 0)],
                    vec![],
                ]
            )
        );
    }
}

#[test]
fn insert_then_undo_keeps_objects() {
    for kind in KINDS {
        let k = obj_char(kind);
        for (p, o, want) in [(1, 4, 5), (2, 0, 1), (3, 2, 3), (4, 0, 1), (0, 0, 0)] {
            round_trip(kind, &[insert(p, o, "가")], |e, start| {
                let now = objs(e);
                assert_eq!(now[p as usize].len(), start.1[p as usize].len(), "{kind:?} ({p},{o})");
                if p > 0 {
                    // 넣은 글은 같은 자리의 개체 앞에 들어간다.
                    assert_eq!(now[p as usize], vec![(k, want)], "{kind:?} ({p},{o})");
                }
            });
        }
    }
}

#[test]
fn typing_several_then_undo_keeps_end_object() {
    for kind in KINDS {
        let mut e = objects(kind);
        let start = snap(&e);
        e.apply(&[insert(1, 4, "마")], 0).unwrap();
        e.apply(&[insert(1, 5, "바")], 100).unwrap();
        e.apply(&[insert(1, 6, "사")], 200).unwrap();
        assert_eq!(objs(&e)[1], vec![(obj_char(kind), 7)]);
        while e.undo(10_000).unwrap().is_some() {}
        assert_eq!(snap(&e), start, "{kind:?}");
    }
}

#[test]
fn deleting_one_char_beside_object_keeps_it() {
    for kind in KINDS {
        let k = obj_char(kind);
        // (지울 범위, 지운 뒤 그 문단의 개체)
        let cases = [
            (((1, 3), (1, 4)), vec![(k, 3)]), // 끝 개체 바로 앞 글자(Backspace)
            (((2, 0), (2, 1)), vec![(k, 0)]), // 처음 개체 바로 뒤 글자(Delete)
            (((3, 1), (3, 2)), vec![(k, 1)]), // 가운데 개체 바로 앞
            (((3, 2), (3, 3)), vec![(k, 2)]), // 가운데 개체 바로 뒤
        ];
        for ((from, to), want) in cases {
            round_trip(kind, &[delete(from, to)], |e, start| {
                let now = objs(e);
                assert_eq!(now[from.0 as usize], want, "{kind:?} {from:?}-{to:?}");
                assert_eq!(now.len(), start.1.len());
            });
        }
    }
}

#[test]
fn deleting_whole_paragraph_text_keeps_boundary_object() {
    for kind in KINDS {
        let k = obj_char(kind);
        let cases = [
            (1, vec![(k, 0)]), // 끝 개체: 경계라 남는다
            (2, vec![(k, 0)]), // 처음 개체: 경계라 남는다
            (3, vec![]),       // 가운데 개체: 범위 안쪽이라 함께 지워진다
        ];
        for (p, want) in cases {
            round_trip(kind, &[delete((p, 0), (p, 4))], |e, _| {
                assert_eq!(text(e, p as usize), "", "{kind:?} {p}");
                assert_eq!(objs(e)[p as usize], want, "{kind:?} {p}");
            });
        }
    }
}

#[test]
fn object_inside_range_is_deleted_and_undo_restores_it() {
    for kind in KINDS {
        round_trip(kind, &[delete((3, 1), (3, 3))], |e, _| {
            assert_eq!(text(e, 3), "자타");
            assert_eq!(objs(e)[3], vec![]);
        });
    }
}

#[test]
fn multi_paragraph_range_keeps_boundary_objects() {
    for kind in KINDS {
        let k = obj_char(kind);
        // 끝 문단의 끝에 개체: (0,2)~(1,4). 개체는 합친 문단 끝에 남는다.
        round_trip(kind, &[delete((0, 2), (1, 4))], |e, start| {
            assert_eq!(texts(e).len(), start.0.len() - 1);
            assert_eq!(text(e, 0), "첫 ");
            assert_eq!(objs(e)[0], vec![('S', 0), ('C', 0), (k, 2)]);
        });
        // 첫 문단의 a 자리에 개체: (2,0)~(3,1). 문단 2의 개체와 문단 3의 개체(위치 2 > b)가 남는다.
        round_trip(kind, &[delete((2, 0), (3, 1))], |e, start| {
            assert_eq!(texts(e).len(), start.0.len() - 1);
            assert_eq!(text(e, 2), "차카타");
            assert_eq!(objs(e)[2], vec![(k, 0), (k, 1)]);
        });
        // 첫 문단 a 자리 개체는 남고, 끝 문단 안쪽(위치 0 < b) 개체는 지워진다: (1,4)~(2,2).
        round_trip(kind, &[delete((1, 4), (2, 2))], |e, _| {
            assert_eq!(text(e, 1), "가나다라사아");
            assert_eq!(objs(e)[1], vec![(k, 4)]);
        });
        // 첫 문단 a 자리와 끝 문단 끝의 개체가 모두 남고, 사이 문단(개체만 든 문단 4 포함)은 지워진다.
        round_trip(kind, &[delete((1, 4), (3, 2))], |e, start| {
            assert_eq!(texts(e).len(), start.0.len() - 2);
            assert_eq!(text(e, 1), "가나다라카타");
            assert_eq!(objs(e)[1], vec![(k, 4), (k, 4)]);
        });
        // 개체만 든 문단이 첫 문단(a = 0 자리 개체)이면 그 개체는 남는다: (4,0)~(5,1).
        round_trip(kind, &[delete((4, 0), (5, 1))], |e, _| {
            assert_eq!(text(e, 4), "하");
            assert_eq!(objs(e)[4], vec![(k, 0)]);
        });
    }
}

#[test]
fn range_spanning_object_only_paragraph_deletes_it() {
    for kind in KINDS {
        let k = obj_char(kind);
        round_trip(kind, &[delete((3, 3), (5, 1))], |e, start| {
            assert_eq!(texts(e).len(), start.0.len() - 2);
            assert_eq!(text(e, 3), "자차카하");
            assert_eq!(objs(e)[3], vec![(k, 2)]);
        });
        // 가운데 개체(안쪽)와 사이 문단 개체가 함께 지워진다.
        round_trip(kind, &[delete((3, 1), (5, 0))], |e, _| {
            assert_eq!(text(e, 3), "자파하");
            assert_eq!(objs(e)[3], vec![]);
        });
    }
}

#[test]
fn section_definition_paragraph_keeps_its_controls() {
    for kind in KINDS {
        let sc = vec![('S', 0), ('C', 0)];
        round_trip(kind, &[insert(0, 0, "가")], |e, _| assert_eq!(objs(e)[0], sc));
        round_trip(kind, &[delete((0, 0), (0, 1))], |e, _| assert_eq!(objs(e)[0], sc));
        round_trip(kind, &[delete((0, 0), (0, 4))], |e, _| assert_eq!(objs(e)[0], sc));
        round_trip(kind, &[delete((0, 0), (1, 2))], |e, _| {
            assert_eq!(text(e, 0), "다라");
            assert_eq!(objs(e)[0], vec![('S', 0), ('C', 0), (obj_char(kind), 2)]);
        });
        round_trip(kind, &[EditCmd::SplitParagraph { at: pos(0, 0) }], |e, _| {
            let all: usize = objs(e).iter().map(Vec::len).sum();
            assert_eq!(all, 6);
        });
    }
}

#[test]
fn split_and_join_keep_objects() {
    for kind in KINDS {
        for (p, o) in [(1, 4), (1, 2), (2, 0), (2, 2), (3, 2), (4, 0)] {
            round_trip(kind, &[EditCmd::SplitParagraph { at: pos(p, o) }], |e, start| {
                let flat = |v: &Vec<Vec<(char, usize)>>| -> Vec<char> {
                    v.iter().flatten().map(|x| x.0).collect()
                };
                assert_eq!(flat(&objs(e)), flat(&start.1), "{kind:?} 나누기 ({p},{o})");
            });
        }
        for p in [2, 3, 4, 5] {
            round_trip(kind, &[EditCmd::JoinWithPrevious { at: pos(p, 0) }], |e, start| {
                let all: usize = objs(e).iter().map(Vec::len).sum();
                assert_eq!(all, start.1.iter().map(Vec::len).sum::<usize>(), "{kind:?} 합치기 {p}");
            });
        }
        // 문단 경계 지우기(합치기로 바뀐다): 끝에 개체가 있는 문단 1과 처음에 개체가 있는 문단 2.
        round_trip(kind, &[delete((1, 4), (2, 0))], |e, _| {
            let k = obj_char(kind);
            assert_eq!(objs(e)[1], vec![(k, 4), (k, 4)]);
        });
    }
}

/// 사이 문단에 표·그림 말고 다른 개체(각주)가 있고 경계 개체를 지켜야 하는 범위는 거절한다.
/// 문서·수정 번호는 그대로.
#[test]
fn unsupported_protected_range_is_rejected_without_change() {
    for kind in KINDS {
        let mut core = rhwp::DocumentCore::from_bytes(&object_fixture(kind)).expect("열기");
        core.insert_footnote_native(0, 2, 2).expect("각주 넣기");
        let bytes = core.export_hwp_native().expect("내보내기");
        let mut e = DocEngine::open(&bytes).expect("열기");
        assert!(objs(&e)[2].contains(&('F', 2)));
        let before = e.core_for_test().export_hwp_native().unwrap();
        let start = snap(&e);
        let err = e.apply(&[delete((1, 4), (3, 1))], 0).unwrap_err();
        assert_eq!(err.code, ErrorCode::EditFailed, "{kind:?}");
        assert_eq!(e.revision(), 0);
        assert_eq!(snap(&e), start);
        assert_eq!(e.core_for_test().export_hwp_native().unwrap(), before, "{kind:?}: 바이트 그대로");
        // 경계 개체를 지킬 필요가 없는 범위는 지금처럼 된다(각주 문단을 사이에 두어도).
        e.apply(&[delete((1, 3), (3, 1))], 0).unwrap();
    }
}
