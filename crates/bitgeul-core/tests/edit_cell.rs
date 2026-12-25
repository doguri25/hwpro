//! 표 칸 안 편집 시험(T3). `cargo test -p bitgeul-core --all-features --test edit_cell`
//!
//! 모두 `edit_fixture(Table)` 위에서 본다(문서 구성은 `testkit::EditFixture::Table` 설명).
//! 칸 글·문단 수·글자 모양 구간은 rhwp 문서 모형을 직접 읽어 확인한다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::journal::{ListKey, Origin};
use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{edit_fixture, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

fn table() -> DocEngine {
    DocEngine::open(&edit_fixture(EditFixture::Table)).expect("열기")
}

fn step(cell: u32, para: u32) -> CellStep {
    CellStep { control: 0, cell, para }
}

/// 칸 `cell`의 문단 `para`, 글자 `offset`.
fn cp(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![step(cell, para)] }
}

/// 칸 0 문단 1의 안쪽 표, 안쪽 칸 0의 문단 0, 글자 `offset`.
fn nested(offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![step(0, 1), step(0, 0)] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.to_string() }
}

fn delete(from: TextPos, to: TextPos) -> EditCmd {
    EditCmd::DeleteRange { from, to }
}

fn split(at: TextPos) -> EditCmd {
    EditCmd::SplitParagraph { at }
}

fn join(at: TextPos) -> EditCmd {
    EditCmd::JoinWithPrevious { at }
}

fn cell_paras(e: &DocEngine, cell: usize) -> &[Paragraph] {
    let doc = e.core_for_test().document();
    let Control::Table(t) = &doc.sections[0].paragraphs[1].controls[0] else {
        panic!("표 아님")
    };
    &t.cells[cell].paragraphs
}

/// 칸의 문단 글들.
fn texts(e: &DocEngine, cell: usize) -> Vec<String> {
    cell_paras(e, cell).iter().map(|p| p.text.clone()).collect()
}

/// 칸 안 문단의 글자 모양 구간. 나눴다 합치면 같은 모양의 구간이 둘로 남을 수 있어(보이는 것은 같다)
/// 이웃한 같은 모양은 하나로 본다.
fn runs(e: &DocEngine, cell: usize) -> Vec<String> {
    cell_paras(e, cell)
        .iter()
        .map(|p| {
            let mut v: Vec<(u32, u32)> = Vec::new();
            for r in &p.char_shapes {
                if v.last().is_none_or(|l| l.1 != r.char_shape_id) {
                    v.push((r.start_pos, r.char_shape_id));
                }
            }
            format!("{v:?}")
        })
        .collect()
}

fn nested_text(e: &DocEngine) -> String {
    let Control::Table(t) = &cell_paras(e, 0)[1].controls[0] else { panic!("안쪽 표 아님") };
    t.cells[0].paragraphs[0].text.clone()
}

fn top_count(e: &DocEngine) -> usize {
    e.core_for_test().get_paragraph_count_native(0).unwrap()
}

/// 문서 전체 칸 상태(글·문단 수·글자 모양·안쪽 글).
fn state(e: &DocEngine) -> Vec<(Vec<String>, Vec<String>)> {
    (0..4).map(|c| (texts(e, c), runs(e, c))).chain([(vec![nested_text(e)], vec![])]).collect()
}

fn identity_map(e: &DocEngine) -> Vec<Option<u32>> {
    (0..top_count(e) as u32).map(Some).collect()
}

#[test]
fn insert_in_cell() {
    let mut e = table();
    let n = top_count(&e);
    let r = e.apply(&[insert(cp(0, 0, 1), "가")], 0).unwrap();
    assert_eq!(texts(&e, 0)[0], "칸가1");
    assert_eq!(top_count(&e), n, "본문 문단 수 그대로");
    assert_eq!(r.caret.pos, cp(0, 0, 2));
    assert_eq!(r.revision, 1);
    assert_eq!(
        e.last_applied_for_test()[0].undo,
        UndoView::Delete { from: cp(0, 0, 1), to: cp(0, 0, 2) }
    );
}

#[test]
fn split_and_join_in_cell() {
    let mut e = table();
    let before = texts(&e, 1);
    let r = e.apply(&[split(cp(1, 0, 1))], 0).unwrap();
    assert_eq!(texts(&e, 1), vec!["칸".to_string(), "2".to_string()]);
    assert_eq!(r.caret.pos.cell.last().unwrap().para, 1);
    assert_eq!(r.caret.pos.offset, 0);
    assert_eq!(r.caret.pos, cp(1, 1, 0));
    assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Join { at: cp(1, 1, 0) });

    let r = e.apply(&[join(cp(1, 1, 0))], 0).unwrap();
    assert_eq!(texts(&e, 1), before);
    assert_eq!(r.caret.pos, cp(1, 0, 1));
    assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Split { at: cp(1, 0, 1) });
    // 첫 칸 문단에서 합치기는 아무것도 하지 않는다.
    let rev = e.revision();
    e.apply(&[join(cp(1, 0, 0))], 0).unwrap();
    assert_eq!(e.revision(), rev);
}

#[test]
fn delete_range_in_cell() {
    let mut e = table();
    e.apply(&[insert(cp(1, 0, 2), "가나"), split(cp(1, 0, 1))], 0).unwrap();
    assert_eq!(texts(&e, 1), vec!["칸".to_string(), "2가나".to_string()]);
    let r = e.apply(&[delete(cp(1, 0, 1), cp(1, 1, 2))], 0).unwrap();
    assert_eq!(texts(&e, 1), vec!["칸나".to_string()]);
    assert_eq!(r.caret.pos, cp(1, 0, 1));
    assert!(matches!(
        e.last_applied_for_test()[0].undo,
        UndoView::Reinsert { ref pieces, .. } if pieces.len() == 2
    ));
}

#[test]
fn delete_of_cell_paragraph_boundary_becomes_join() {
    let mut e = table();
    e.apply(&[split(cp(1, 0, 1))], 0).unwrap();
    let r = e.apply(&[delete(cp(1, 0, 1), cp(1, 1, 0))], 0).unwrap();
    let a = e.last_applied_for_test();
    assert_eq!(a[0].forward, delete(cp(1, 0, 1), cp(1, 1, 0)));
    assert_eq!(a[0].undo, UndoView::Split { at: cp(1, 0, 1) });
    assert_eq!(texts(&e, 1), vec!["칸2".to_string()]);
    assert_eq!(r.caret.pos, cp(1, 0, 1));
}

#[test]
fn nested_cell_insert() {
    let mut e = table();
    let r = e.apply(&[insert(nested(1), "X")], 0).unwrap();
    assert_eq!(nested_text(&e), "안X칸");
    assert_eq!(r.caret.pos.cell.len(), 2);
    assert_eq!(r.caret.pos, nested(2));
    // 안쪽 칸 편집도 나누기·합치기·지우기가 된다.
    e.apply(&[split(nested(2))], 0).unwrap();
    let Control::Table(t) = &cell_paras(&e, 0)[1].controls[0] else { panic!() };
    assert_eq!(t.cells[0].paragraphs.len(), 2);
    e.apply(&[join(TextPos { cell: vec![step(0, 1), step(0, 1)], ..nested(0) })], 0).unwrap();
    e.apply(&[delete(nested(1), nested(3))], 0).unwrap();
    assert_eq!(nested_text(&e), "안");
}

#[test]
fn cross_cell_delete_rejected() {
    let mut e = table();
    let before = state(&e);
    let bytes = e.core_for_test().export_hwp_native().unwrap();
    let cases = vec![
        delete(cp(0, 0, 0), cp(1, 0, 1)),
        delete(cp(1, 0, 1), cp(1, 0, 0)),
        // 본문과 칸이 섞임
        delete(TextPos { section: 0, para: 1, offset: 0, cell: vec![] }, cp(1, 0, 1)),
        // 바깥 칸과 안쪽 칸
        delete(cp(0, 1, 0), nested(1)),
        insert(cp(1, 0, 99), "가"),
        insert(cp(9, 0, 0), "가"),
        insert(cp(1, 5, 0), "가"),
        insert(TextPos { section: 0, para: 0, offset: 0, cell: vec![step(0, 0)] }, "가"),
        split(cp(1, 0, 3)),
        join(cp(1, 5, 0)),
    ];
    for cmd in cases {
        let err = e.apply(std::slice::from_ref(&cmd), 0).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadPosition, "{cmd:?}");
        assert_eq!(e.revision(), 0, "{cmd:?}");
    }
    assert_eq!(state(&e), before);
    assert_eq!(e.core_for_test().export_hwp_native().unwrap(), bytes);
}

#[test]
fn journal_untouched_by_cell_edit() {
    let mut e = table();
    assert_eq!(e.journal().section(0), None);
    e.apply(&[insert(cp(1, 0, 1), "가"), split(cp(1, 0, 2)), insert(cp(1, 1, 0), "나")], 0)
        .unwrap();
    assert_eq!(e.journal().section(0), Some(identity_map(&e).as_slice()));
    e.apply(&[delete(cp(1, 0, 0), cp(1, 1, 1)), join(cp(1, 1, 0))], 0).ok();
    assert_eq!(e.journal().section(0), Some(identity_map(&e).as_slice()));
}

// ---- 역연산: 같은 요청의 다음 명령이 실패해 묶음이 되돌려질 때 ----

/// `cmds`를 실행한 뒤 `fail_after`개째 뒤에 실패를 흉내 내고, 칸 상태가 처음과 같은지 본다.
fn rolls_back(setup: &[EditCmd], cmds: &[EditCmd], fail_after: usize) {
    let mut e = table();
    if !setup.is_empty() {
        e.apply(setup, 0).unwrap();
    }
    let before = state(&e);
    let (rev, n) = (e.revision(), top_count(&e));
    e.fail_after_for_test(fail_after);
    let err = e.apply(cmds, 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::EditFailed, "{cmds:?}");
    assert_eq!(state(&e), before, "{cmds:?}");
    assert_eq!(top_count(&e), n);
    assert_eq!(e.revision(), rev);
}

#[test]
fn rollback_insert_in_cell() {
    rolls_back(&[], &[insert(cp(1, 0, 1), "가나"), insert(cp(2, 0, 0), "다")], 1);
}

#[test]
fn rollback_split_in_cell() {
    rolls_back(&[], &[split(cp(1, 0, 1)), insert(cp(1, 1, 0), "가")], 1);
}

#[test]
fn rollback_join_in_cell() {
    let setup = [split(cp(1, 0, 1))];
    rolls_back(&setup, &[join(cp(1, 1, 0)), insert(cp(1, 0, 0), "가")], 1);
}

#[test]
fn rollback_delete_range_across_two_cell_paragraphs() {
    // 칸 1을 "칸" / "2가나" 두 문단으로 만들어 두고 두 문단에 걸쳐 지운다.
    let setup = [insert(cp(1, 0, 2), "가나"), split(cp(1, 0, 1))];
    rolls_back(&setup, &[delete(cp(1, 0, 0), cp(1, 1, 2)), insert(cp(1, 0, 0), "다")], 1);
    // 글자 모양 구간까지 같은지(상태에 들어 있다) — 안쪽에 다른 서식이 있는 칸 0도 지우고 되돌린다.
    rolls_back(&setup, &[delete(cp(1, 0, 1), cp(1, 1, 1)), split(cp(1, 0, 0))], 1);
}

#[test]
fn rollback_delete_of_cell_paragraph_with_inner_table_uses_fragment() {
    let mut e = table();
    let before = state(&e);
    let n = top_count(&e);
    assert_eq!(cell_paras(&e, 0).len(), 3);
    e.fail_after_for_test(1);
    // 칸 0의 문단 0 처음 ~ 안쪽 표가 든 문단 1 처음.
    let err = e
        .apply(&[delete(cp(0, 0, 0), cp(0, 1, 0)), insert(cp(1, 0, 0), "가")], 0)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::EditFailed);
    assert_eq!(state(&e), before);
    assert_eq!(cell_paras(&e, 0).len(), 3);
    assert_eq!(nested_text(&e), "안칸");
    assert_eq!(top_count(&e), n);
    assert_eq!(e.revision(), 0);

    // 같은 지우기가 성공하면 조각 역연산이 기록된다.
    e.apply(&[delete(cp(0, 0, 0), cp(0, 1, 0))], 0).unwrap();
    assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Fragment { section: 0 });
    assert_eq!(top_count(&e), n);
}

#[test]
fn rollback_nested_cell_edits() {
    rolls_back(
        &[],
        &[insert(nested(1), "가나"), split(nested(2)), insert(cp(1, 0, 0), "다")],
        2,
    );
}

#[test]
fn bad_position_later_in_batch_rolls_back_cell_edits() {
    let mut e = table();
    let before = state(&e);
    let err = e
        .apply(&[insert(cp(1, 0, 1), "가"), split(cp(1, 0, 2)), insert(cp(1, 0, 99), "나")], 0)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
    assert_eq!(state(&e), before);
    assert_eq!(e.revision(), 0);
}

#[test]
fn utf16_wide_chars_use_scalar_offsets() {
    // 가(1) 😀(UTF-16 2칸) e + 결합 악센트(스칼라 2개) = 스칼라 4개.
    let mut e = table();
    let r = e.apply(&[insert(cp(1, 0, 1), "가😀e\u{301}")], 0).unwrap();
    assert_eq!(texts(&e, 1)[0], "칸가😀e\u{301}2");
    assert_eq!(r.caret.pos, cp(1, 0, 5));
    // 😀와 e를 지운다(스칼라 2~4).
    let r = e.apply(&[delete(cp(1, 0, 2), cp(1, 0, 4))], 0).unwrap();
    assert_eq!(texts(&e, 1)[0], "칸가\u{301}2");
    assert_eq!(r.caret.pos, cp(1, 0, 2));
    // 같은 지우기가 되돌려지는지(뒤 명령 실패).
    let before = state(&e);
    e.fail_after_for_test(1);
    let err = e.apply(&[delete(cp(1, 0, 1), cp(1, 0, 3)), insert(cp(1, 0, 0), "x")], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::EditFailed);
    assert_eq!(state(&e), before);
    // 문단 길이(스칼라 4)를 넘는 위치는 거절한다.
    let err = e.apply(&[insert(cp(1, 0, 5), "x")], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
}

// ---- 개체를 지키는 지우기(T2b), 칸 안 ----
//
// `cell_object_fixture()`: 칸 0 문단 0 "칸1" + 안쪽 표가 글 끝(2), 칸 0 문단 1 빈 문단;
// 칸 1 "칸2" + 그림 처음(0); 칸 2 "칸3" + 그림 가운데(1); 칸 3 "칸4" + 그림 끝(2).

use bitgeul_core::testkit::cell_object_fixture;

fn cell_objects() -> DocEngine {
    DocEngine::open(&cell_object_fixture()).expect("열기")
}

fn obj_kind(c: &Control) -> char {
    match c {
        Control::Table(_) => 'T',
        Control::Picture(_) => 'P',
        _ => '?',
    }
}

/// 칸마다, 칸 문단마다 (글, [(개체 종류, 글 위치)]). 안쪽 표 칸 글도 덧붙인다.
#[allow(clippy::type_complexity)]
fn cell_snap(e: &DocEngine) -> (Vec<Vec<(String, Vec<(char, usize)>)>>, Vec<String>) {
    let cells = (0..4)
        .map(|c| {
            cell_paras(e, c)
                .iter()
                .map(|p| {
                    let kinds = p.controls.iter().map(obj_kind);
                    let objs = kinds.zip(p.control_text_positions()).collect();
                    (p.text.clone(), objs)
                })
                .collect()
        })
        .collect();
    let inner = cell_paras(e, 0)
        .iter()
        .flat_map(|p| &p.controls)
        .filter_map(|c| match c {
            Control::Table(t) => Some(t.cells[0].paragraphs[0].text.clone()),
            _ => None,
        })
        .collect();
    (cells, inner)
}

fn cell_round_trip(cmds: &[EditCmd], check: impl Fn(&DocEngine)) {
    let mut e = cell_objects();
    let start = cell_snap(&e);
    let n = top_count(&e);
    e.apply(cmds, 0).unwrap_or_else(|err| panic!("{cmds:?}: {err:?}"));
    let after = cell_snap(&e);
    check(&e);
    assert_eq!(top_count(&e), n);
    e.undo(10_000).unwrap().expect("되돌림");
    assert_eq!(cell_snap(&e), start, "{cmds:?}: 되돌리면 처음과 같다");
    e.redo(20_000).unwrap().expect("다시 함");
    assert_eq!(cell_snap(&e), after, "{cmds:?}: 다시 하면 실행 뒤와 같다");
    e.undo(30_000).unwrap().expect("다시 되돌림");
    assert_eq!(cell_snap(&e), start, "{cmds:?}: 두 번째 되돌림");
}

/// 칸 `cell` 문단 `para`의 (글, 개체).
fn cell_para(e: &DocEngine, cell: usize, para: usize) -> (String, Vec<(char, usize)>) {
    cell_snap(e).0[cell][para].clone()
}

fn s(t: &str, objs: &[(char, usize)]) -> (String, Vec<(char, usize)>) {
    (t.to_string(), objs.to_vec())
}

#[test]
fn cell_object_fixture_layout() {
    let e = cell_objects();
    let (cells, inner) = cell_snap(&e);
    assert_eq!(cells[0], vec![s("칸1", &[('T', 2)]), s("", &[])]);
    assert_eq!(cells[1], vec![s("칸2", &[('P', 0)])]);
    assert_eq!(cells[2], vec![s("칸3", &[('P', 1)])]);
    assert_eq!(cells[3], vec![s("칸4", &[('P', 2)])]);
    assert_eq!(inner, vec!["안칸".to_string()]);
}

#[test]
fn cell_insert_then_undo_keeps_objects() {
    for (at, cell, want) in [
        (cp(0, 0, 2), 0, s("칸1가", &[('T', 3)])),
        (cp(1, 0, 0), 1, s("가칸2", &[('P', 1)])),
        (cp(2, 0, 1), 2, s("칸가3", &[('P', 2)])),
        (cp(3, 0, 2), 3, s("칸4가", &[('P', 3)])),
    ] {
        cell_round_trip(&[insert(at.clone(), "가")], |e| {
            assert_eq!(cell_para(e, cell, 0), want, "{at:?}");
        });
    }
}

#[test]
fn cell_delete_one_char_beside_object_keeps_it() {
    for (from, to, cell, want) in [
        (cp(0, 0, 1), cp(0, 0, 2), 0, s("칸", &[('T', 1)])), // 끝 표 바로 앞(Backspace)
        (cp(1, 0, 0), cp(1, 0, 1), 1, s("2", &[('P', 0)])), // 처음 그림 바로 뒤(Delete)
        (cp(2, 0, 0), cp(2, 0, 1), 2, s("3", &[('P', 0)])), // 가운데 그림 바로 앞
        (cp(2, 0, 1), cp(2, 0, 2), 2, s("칸", &[('P', 1)])), // 가운데 그림 바로 뒤
        (cp(3, 0, 1), cp(3, 0, 2), 3, s("칸", &[('P', 1)])), // 끝 그림 바로 앞
    ] {
        cell_round_trip(&[delete(from.clone(), to.clone())], |e| {
            assert_eq!(cell_para(e, cell, 0), want, "{from:?}-{to:?}");
        });
    }
}

#[test]
fn cell_delete_whole_text_keeps_boundary_object() {
    for (cell, want) in [
        (0, s("", &[('T', 0)])),
        (1, s("", &[('P', 0)])),
        (2, s("", &[])), // 가운데 그림은 안쪽이라 함께 지워진다
        (3, s("", &[('P', 0)])),
    ] {
        cell_round_trip(&[delete(cp(cell, 0, 0), cp(cell, 0, 2))], |e| {
            assert_eq!(cell_para(e, cell as usize, 0), want, "칸 {cell}");
        });
    }
}

#[test]
fn cell_multi_paragraph_delete_keeps_and_deletes_by_rule() {
    // 칸 0: 문단 0 끝의 안쪽 표가 a 자리(2) → 남는다.
    cell_round_trip(&[insert(cp(0, 1, 0), "가나"), delete(cp(0, 0, 2), cp(0, 1, 1))], |e| {
        assert_eq!(cell_snap(e).0[0], vec![s("칸1나", &[('T', 2)])]);
    });
    // a(1) < 2 이면 안쪽 표는 범위 안이라 지워진다.
    cell_round_trip(&[delete(cp(0, 0, 1), cp(0, 1, 0))], |e| {
        assert_eq!(cell_snap(e).0[0], vec![s("칸", &[])]);
    });
    // 끝 문단 끝의 그림(b = 문단 끝)은 남는다: 칸 3 "칸4"+그림을 나눈 뒤 (0,1)~(1,끝).
    cell_round_trip(&[split(cp(3, 0, 1)), delete(cp(3, 0, 1), cp(3, 1, 1))], |e| {
        assert_eq!(cell_snap(e).0[3], vec![s("칸", &[('P', 1)])]);
    });
}

#[test]
fn cell_split_and_join_keep_objects() {
    for at in [cp(0, 0, 2), cp(0, 0, 1), cp(1, 0, 0), cp(2, 0, 1), cp(3, 0, 2)] {
        cell_round_trip(&[split(at.clone())], |e| {
            let count: usize = cell_snap(e).0.iter().flatten().map(|p| p.1.len()).sum();
            assert_eq!(count, 4, "{at:?}");
        });
    }
    // 끝에 안쪽 표가 있는 문단 0에 빈 문단 1을 합친다. 되돌리면 표가 문단 0에 그대로 있다.
    cell_round_trip(&[join(cp(0, 1, 0))], |e| {
        assert_eq!(cell_snap(e).0[0], vec![s("칸1", &[('T', 2)])]);
    });
    cell_round_trip(&[delete(cp(0, 0, 2), cp(0, 1, 0))], |e| {
        assert_eq!(cell_snap(e).0[0], vec![s("칸1", &[('T', 2)])]);
    });
}

// ---- 칸 목록 편집 지도(M3a T4) ----

/// 최상위 문단 `para`의 첫째 컨트롤, 칸 `cell`의 목록 열쇠(원본 번호, 바깥 길 없음).
fn key(para: u32, cell: u32) -> ListKey {
    ListKey { section: 0, para, outer: Vec::new(), control: 0, cell }
}

fn list(e: &DocEngine, k: &ListKey) -> Option<Vec<Option<u32>>> {
    e.journal().cell_list(k).map(<[Option<u32>]>::to_vec)
}

#[test]
fn cell_split_join_update_cell_map() {
    let mut e = table();
    assert_eq!(list(&e, &key(1, 0)), None, "손대기 전");
    e.apply(&[split(cp(0, 0, 1))], 0).unwrap();
    assert_eq!(e.journal().cell_list(&key(1, 0)), Some(&[Some(0), None, Some(1), Some(2)][..]));
    assert_eq!(list(&e, &key(1, 1)), None, "다른 칸 목록은 그대로");
    e.apply(&[join(cp(0, 1, 0))], 0).unwrap();
    assert_eq!(e.journal().cell_list(&key(1, 0)), Some(&[Some(0), Some(1), Some(2)][..]));
}

#[test]
fn cell_insert_delete_replace_touch_map_only() {
    let mut e = table();
    e.apply(&[insert(cp(1, 0, 1), "가")], 0).unwrap();
    assert_eq!(list(&e, &key(1, 1)), Some(vec![Some(0)]));
    e.apply(&[delete(cp(2, 0, 0), cp(2, 0, 1))], 0).unwrap();
    assert_eq!(list(&e, &key(1, 2)), Some(vec![Some(0)]));
    e.apply(
        &[EditCmd::ReplaceRange { start: cp(3, 0, 0), end: cp(3, 0, 1), text: "셀".into(), expect: "칸".into() }],
        0,
    )
    .unwrap();
    assert_eq!(list(&e, &key(1, 3)), Some(vec![Some(0)]));
    assert_eq!(e.journal().origin(0, 1, &[step(3, 0)]), Origin::Orig { para: 1, cell: vec![step(3, 0)] });
}

#[test]
fn cell_split_undo_redo_restores_cell_map() {
    let mut e = table();
    e.apply(&[split(cp(0, 0, 1))], 0).unwrap();
    let a = list(&e, &key(1, 0));
    assert_eq!(a, Some(vec![Some(0), None, Some(1), Some(2)]));
    e.undo(0).unwrap().unwrap();
    assert_eq!(texts(&e, 0).len(), 3);
    assert_eq!(list(&e, &key(1, 0)), None, "처음 지도로(손대지 않음)");
    e.redo(0).unwrap().unwrap();
    assert_eq!(list(&e, &key(1, 0)), a);
    // 넣기 셋을 사이에 끼워도 같다.
    e.apply(&[insert(cp(0, 1, 0), "가")], 100_000).unwrap();
    e.apply(&[insert(cp(0, 1, 1), "나")], 200_000).unwrap();
    e.apply(&[insert(cp(0, 1, 2), "다")], 300_000).unwrap();
    assert_eq!(list(&e, &key(1, 0)), a);
    e.undo(0).unwrap().unwrap();
    assert_eq!(list(&e, &key(1, 0)), a);
    e.redo(0).unwrap().unwrap();
    assert_eq!(list(&e, &key(1, 0)), a);
    // 나누기를 되돌리고(Reinsert 아닌 Join) 합치기를 되돌려도(Split) 지도가 따라간다.
    e.apply(&[join(cp(0, 1, 0))], 400_000).unwrap();
    let b = list(&e, &key(1, 0));
    assert_eq!(b, Some(vec![Some(0), Some(1), Some(2)]));
    e.undo(0).unwrap().unwrap();
    assert_eq!(list(&e, &key(1, 0)), a);
    e.redo(0).unwrap().unwrap();
    assert_eq!(list(&e, &key(1, 0)), b);
}

#[test]
fn cell_delete_across_paragraphs_removes_entries() {
    let mut e = table();
    // 칸 0 문단 0의 1 ~ 문단 1의 0: 문단 1이 합쳐져 사라진다.
    e.apply(&[delete(cp(0, 0, 1), cp(0, 1, 0))], 0).unwrap();
    assert_eq!(list(&e, &key(1, 0)), Some(vec![Some(0), Some(2)]));
    e.undo(0).unwrap().unwrap();
    assert_eq!(list(&e, &key(1, 0)), None);
    e.redo(0).unwrap().unwrap();
    assert_eq!(list(&e, &key(1, 0)), Some(vec![Some(0), Some(2)]));
    // 문단 경계만 지우면 합치기로 바뀌어 같은 결과다.
    let mut e = table();
    e.apply(&[delete(cp(0, 0, 2), cp(0, 1, 0))], 0).unwrap();
    assert_eq!(list(&e, &key(1, 0)), Some(vec![Some(0), Some(2)]));
}

#[test]
fn cell_map_keyed_by_original_top_paragraph() {
    let mut e = table();
    // 본문 문단 0을 나눠 표 문단이 지금 2가 된다.
    let top = TextPos { section: 0, para: 0, offset: 2, cell: Vec::new() };
    e.apply(&[split(top)], 0).unwrap();
    let at = TextPos { section: 0, para: 2, offset: 1, cell: vec![step(0, 0)] };
    e.apply(&[split(at)], 100_000).unwrap();
    assert_eq!(list(&e, &key(1, 0)), Some(vec![Some(0), None, Some(1), Some(2)]));
    assert_eq!(list(&e, &key(2, 0)), None);
    assert_eq!(
        e.journal().origin(0, 2, &[step(0, 3)]),
        Origin::Orig { para: 1, cell: vec![step(0, 2)] }
    );
    assert_eq!(e.journal().origin(0, 2, &[step(0, 1)]), Origin::New);
    assert_eq!(e.journal().origin(0, 1, &[step(0, 0)]), Origin::New, "새 최상위 문단 안");
}

#[test]
fn nested_cell_split_uses_original_outer_path() {
    let mut e = table();
    e.apply(&[split(nested(1))], 0).unwrap();
    let k = ListKey { section: 0, para: 1, outer: vec![step(0, 1)], control: 0, cell: 0 };
    assert_eq!(list(&e, &k), Some(vec![Some(0), None]));
    assert_eq!(list(&e, &key(1, 0)), None, "바깥 칸 목록은 손대지 않음");
    // 바깥 칸 문단 0을 나눠 안쪽 표 문단이 2번이 된 뒤 안칸을 또 나눠도 같은 열쇠다.
    e.apply(&[split(cp(0, 0, 1))], 100_000).unwrap();
    let inner = TextPos { section: 0, para: 1, offset: 1, cell: vec![step(0, 2), step(0, 1)] };
    e.apply(&[split(inner)], 200_000).unwrap();
    assert_eq!(list(&e, &k), Some(vec![Some(0), None, None]));
    assert_eq!(list(&e, &key(1, 0)), Some(vec![Some(0), None, Some(1), Some(2)]));
}

#[test]
fn failed_batch_restores_cell_map() {
    // 처음 손대는 목록.
    let mut e = table();
    e.fail_after_for_test(1);
    e.apply(&[split(cp(0, 0, 1)), insert(cp(0, 1, 0), "가")], 0).unwrap_err();
    assert_eq!(list(&e, &key(1, 0)), None);
    assert_eq!(texts(&e, 0).len(), 3);
    // 이미 지도가 있는 목록.
    let mut e = table();
    e.apply(&[split(cp(0, 0, 1))], 0).unwrap();
    let a = list(&e, &key(1, 0));
    e.fail_after_for_test(1);
    e.apply(&[join(cp(0, 1, 0)), insert(cp(0, 0, 0), "가")], 100_000).unwrap_err();
    assert_eq!(list(&e, &key(1, 0)), a);
}
