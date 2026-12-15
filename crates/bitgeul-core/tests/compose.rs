//! 조합 칸(문서 안 임시 글) 시험(T6). `cargo test -p bitgeul-core --all-features --test compose`
//!
//! `edit_fixture(Plain{pages:1})` 문단 1, offset 2에서 조합하고, 칸 시험은 `Table` 문서에서 한다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{edit_fixture, EditFixture};

fn plain() -> DocEngine {
    DocEngine::open(&edit_fixture(EditFixture::Plain { pages: 1 })).expect("열기")
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn text(e: &DocEngine, para: usize) -> String {
    let core = e.core_for_test();
    let len = core.get_paragraph_length_native(0, para).unwrap();
    core.get_text_range_native(0, para, 0, len).unwrap()
}

fn texts(e: &DocEngine) -> Vec<String> {
    let n = e.core_for_test().get_paragraph_count_native(0).unwrap();
    (0..n).map(|p| text(e, p)).collect()
}

fn insert(at: TextPos, t: &str) -> EditCmd {
    EditCmd::InsertText { at, text: t.to_string() }
}

#[test]
fn compose_updates_replace_previous() {
    let mut e = plain();
    let orig = text(&e, 1);
    let with = |t: &str| {
        let head: String = orig.chars().take(2).collect();
        let tail: String = orig.chars().skip(2).collect();
        format!("{head}{t}{tail}")
    };
    for (i, t) in ["ㅎ", "하", "한"].iter().enumerate() {
        let r = e.compose(&pos(1, 2), t).unwrap();
        assert_eq!(text(&e, 1), with(t));
        assert_eq!(r.caret.pos, pos(1, 3));
        assert_eq!(r.revision, i as u64 + 1);
        assert!(e.is_composing());
    }
    assert_eq!(text(&e, 1).matches('한').count(), 1);
    assert!(!text(&e, 1).contains('ㅎ'));
}

#[test]
fn empty_compose_cancels() {
    let mut e = plain();
    let orig = texts(&e);
    e.compose(&pos(1, 2), "하").unwrap();
    assert_ne!(texts(&e), orig);
    let r = e.compose(&pos(1, 2), "").unwrap();
    assert_eq!(texts(&e), orig);
    assert!(!e.is_composing());
    assert_eq!(r.caret.pos, pos(1, 2));
}

#[test]
fn empty_compose_without_slot_is_noop() {
    let mut e = plain();
    let r = e.compose(&pos(1, 2), "").unwrap();
    assert_eq!(r.revision, 0);
    assert!(!e.is_composing());
}

#[test]
fn commit_clears_slot_and_is_one_undo_step() {
    let mut e = plain();
    let orig = text(&e, 1);
    e.compose(&pos(1, 2), "한").unwrap();
    e.apply(&[insert(pos(1, 2), "한")], 0).unwrap();
    assert!(!e.is_composing());
    assert_eq!(text(&e, 1).matches('한').count(), 1, "임시 글이 남지 않아 한 번만");
    assert_eq!(text(&e, 1).chars().count(), orig.chars().count() + 1);
}

#[test]
fn commit_clears_slot_and_is_one_undo_step_undo() {
    let mut e = plain();
    let orig = text(&e, 1);
    e.compose(&pos(1, 2), "한").unwrap();
    e.apply(&[insert(pos(1, 2), "한")], 0).unwrap();
    assert_eq!(e.undo(0).unwrap().map(|_| ()), Some(()));
    assert_eq!(text(&e, 1), orig);
    assert!(e.undo(0).unwrap().is_none(), "undo 스택은 1묶음");
}

#[test]
fn other_command_clears_slot_first() {
    let mut e = plain();
    let orig = texts(&e);
    e.compose(&pos(1, 2), "한").unwrap();
    e.apply(&[EditCmd::SplitParagraph { at: pos(1, 2) }], 0).unwrap();
    assert!(!e.is_composing());
    let now = texts(&e);
    assert_eq!(now.len(), orig.len() + 1);
    let head: String = orig[1].chars().take(2).collect();
    let tail: String = orig[1].chars().skip(2).collect();
    assert_eq!(now[1], head);
    assert_eq!(now[2], tail);
    assert!(now.iter().all(|t| !t.contains('한')));
}

#[test]
fn composition_is_not_in_export() {
    let mut e = plain();
    let before = e.core_for_test().export_hwp_native().unwrap();
    e.compose(&pos(1, 2), "ㅎ").unwrap();
    assert!(e.clear_composition().unwrap());
    assert!(!e.clear_composition().unwrap(), "빈 칸이면 false");
    let after = e.core_for_test().export_hwp_native().unwrap();
    // 고친 구역은 rhwp가 다시 직렬화해 바이트까지 같지는 않다(T2 약속). 다시 연 글을 비교한다.
    let reopen = |bytes: &[u8]| texts(&DocEngine::open(bytes).expect("다시 열기"));
    assert_eq!(reopen(&after), reopen(&before), "조합을 비운 뒤 내보내기는 조합 전과 같은 글");
    assert!(reopen(&after).iter().all(|t| !t.contains('ㅎ')));
}

#[test]
fn compose_in_cell() {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).expect("열기");
    let cp = |offset| TextPos {
        section: 0,
        para: 1,
        offset,
        cell: vec![CellStep { control: 0, cell: 0, para: 0 }],
    };
    let cell_text = |e: &DocEngine| {
        use rhwp::model::control::Control;
        let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[1].controls[0]
        else {
            panic!("표 아님")
        };
        t.cells[0].paragraphs[0].text.clone()
    };
    let orig = cell_text(&e);
    assert_eq!(orig, "칸1");
    e.compose(&cp(1), "ㅎ").unwrap();
    assert_eq!(cell_text(&e), "칸ㅎ1");
    let r = e.compose(&cp(1), "한").unwrap();
    assert_eq!(cell_text(&e), "칸한1");
    assert_eq!(r.caret.pos, cp(2));
    e.compose(&cp(1), "").unwrap();
    assert_eq!(cell_text(&e), orig);
    assert!(!e.is_composing());
}

#[test]
fn compose_moves_when_at_changes() {
    let mut e = plain();
    let orig = texts(&e);
    e.compose(&pos(1, 2), "하").unwrap();
    e.compose(&pos(2, 0), "하").unwrap();
    let now = texts(&e);
    assert_eq!(now[1], orig[1], "옛 자리의 임시 글은 사라짐");
    assert_eq!(now[2], format!("하{}", orig[2]));
    assert_eq!(now.iter().map(|t| t.matches('하').count()).sum::<usize>(), 1);
}

#[test]
fn undo_while_composing_removes_temp_text() {
    let mut e = plain();
    let orig = texts(&e);
    e.compose(&pos(1, 2), "하").unwrap();
    let r = e.undo(0).unwrap();
    assert!(r.is_none(), "기록이 비었으니 되돌릴 것 없음");
    assert!(!e.is_composing());
    assert_eq!(texts(&e), orig);
}

#[test]
fn bad_compose_changes_nothing() {
    let mut e = plain();
    let orig = texts(&e);
    for (at, t) in [
        (pos(1, 9999), "하"),
        (pos(9999, 0), "하"),
        (pos(1, 2), "가\n나"),
        (pos(1, 2), "가\r"),
        (pos(1, 2), "가\u{7}"),
    ] {
        let err = e.compose(&at, t).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadPosition);
        assert_eq!(texts(&e), orig);
        assert!(!e.is_composing());
        assert_eq!(e.revision(), 0);
    }
    // 조합 중에 틀린 위치가 와도 옛 임시 글은 그대로다.
    e.compose(&pos(1, 2), "하").unwrap();
    let mid = texts(&e);
    let rev = e.revision();
    assert!(e.compose(&pos(1, 9999), "한").is_err());
    assert_eq!(texts(&e), mid);
    assert!(e.is_composing());
    assert_eq!(e.revision(), rev);
    e.compose(&pos(1, 2), "").unwrap();
    assert_eq!(texts(&e), orig);
}

#[test]
fn compose_wide_chars() {
    let mut e = plain();
    let orig = texts(&e);
    for t in ["😀", "e\u{301}", "😀e\u{301}한"] {
        e.compose(&pos(1, 2), t).unwrap();
        let n = t.chars().count() as u32;
        assert_eq!(
            e.core_for_test().get_paragraph_length_native(0, 1).unwrap() as u32,
            orig[1].chars().count() as u32 + n
        );
    }
    let r = e.compose(&pos(1, 2), "😀").unwrap();
    assert_eq!(r.caret.pos, pos(1, 3));
    let head: String = orig[1].chars().take(2).collect();
    let tail: String = orig[1].chars().skip(2).collect();
    assert_eq!(text(&e, 1), format!("{head}😀{tail}"));
    e.compose(&pos(1, 2), "").unwrap();
    assert_eq!(texts(&e), orig);
}

#[test]
fn journal_and_history_untouched() {
    let mut e = plain();
    e.compose(&pos(1, 2), "ㅎ").unwrap();
    e.compose(&pos(1, 2), "한").unwrap();
    assert!(!e.journal().is_touched());
    assert!(e.clear_composition().unwrap());
    assert!(!e.journal().is_touched());
    assert!(e.undo(0).unwrap().is_none(), "되돌리기 기록이 늘지 않았다");
}

#[test]
fn failed_compose_keeps_state_consistent() {
    let mut e = plain();
    let orig = texts(&e);
    e.compose(&pos(1, 2), "하").unwrap();
    let mid = texts(&e);
    e.fail_after_for_test(0);
    assert!(e.compose(&pos(2, 0), "한").is_err());
    // 옛 임시 글이 문서에도 칸에도 그대로 있다.
    assert_eq!(texts(&e), mid);
    assert!(e.is_composing());
    e.compose(&pos(1, 2), "").unwrap();
    assert_eq!(texts(&e), orig, "칸의 (at, len)이 문서의 실제 임시 글과 맞는다");
    assert!(!e.is_composing());
}

/// 개체(구역 정의, 표)가 든 문단에서 조합해도 그 개체가 사라지지 않는다.
/// 임시 글을 지울 때 같은 자리의 컨트롤까지 지우면 쪽 설정이나 표를 잃는다.
#[test]
fn compose_in_control_paragraph_keeps_controls() {
    fn controls(e: &DocEngine, para: usize) -> usize {
        e.core_for_test().document().sections[0].paragraphs[para].controls.len()
    }

    // 문단 0에는 구역·단 정의 컨트롤이 있다.
    let mut e = plain();
    let orig = texts(&e);
    let pages = e.page_count();
    let n = controls(&e, 0);
    assert!(n >= 1, "문단 0에 컨트롤이 있어야 시험이 뜻이 있다");
    for t in ["ㅎ", "하", "한"] {
        e.compose(&pos(0, 0), t).unwrap();
        assert_eq!(controls(&e, 0), n);
    }
    assert!(e.clear_composition().unwrap());
    assert_eq!(texts(&e), orig);
    assert_eq!(controls(&e, 0), n);
    // 조합 뒤 확정, 그리고 되돌리기까지.
    e.compose(&pos(0, 0), "한").unwrap();
    e.apply(&[insert(pos(0, 0), "한")], 0).unwrap();
    assert_eq!(controls(&e, 0), n);
    e.undo(10).unwrap().expect("되돌림");
    assert_eq!(texts(&e), orig);
    assert_eq!(controls(&e, 0), n);
    assert_eq!(e.page_count(), pages);

    // 표가 든 문단(글 없음, 컨트롤 0 = 표).
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).expect("열기");
    let orig = texts(&e);
    assert_eq!(controls(&e, 1), 1);
    e.compose(&pos(1, 0), "ㅎ").unwrap();
    e.compose(&pos(1, 0), "하").unwrap();
    assert_eq!(controls(&e, 1), 1);
    assert!(e.clear_composition().unwrap());
    assert_eq!(texts(&e), orig);
    let para = &e.core_for_test().document().sections[0].paragraphs[1];
    assert!(matches!(para.controls[..], [rhwp::model::control::Control::Table(_)]));
}

/// 칸 문단에 붙은 안쪽 표·그림 자리에서 조합해도 개체가 사라지지 않는다.
#[test]
fn compose_in_cell_keeps_objects() {
    use bitgeul_core::testkit::cell_object_fixture;
    use rhwp::model::control::Control;

    fn cell_objects(e: &DocEngine, cell: usize) -> Vec<(String, usize)> {
        let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[1].controls[0]
        else {
            panic!("표 아님")
        };
        let p = &t.cells[cell].paragraphs[0];
        let kinds = p.controls.iter().map(|c| format!("{c:?}").chars().take(5).collect());
        kinds.zip(p.control_text_positions()).collect()
    }
    fn cell_text(e: &DocEngine, cell: usize) -> String {
        let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[1].controls[0]
        else {
            panic!("표 아님")
        };
        t.cells[cell].paragraphs[0].text.clone()
    }

    // 칸 0 "칸1" 끝(2)에 안쪽 표, 칸 1 "칸2" 처음(0)에 그림, 칸 3 "칸4" 끝(2)에 그림.
    for (cell, offset) in [(0u32, 2u32), (1, 0), (3, 2)] {
        let mut e = DocEngine::open(&cell_object_fixture()).expect("열기");
        let at = TextPos {
            section: 0,
            para: 1,
            offset,
            cell: vec![CellStep { control: 0, cell, para: 0 }],
        };
        let (text0, objs0) = (cell_text(&e, cell as usize), cell_objects(&e, cell as usize));
        assert_eq!(objs0.len(), 1);
        for t in ["ㅎ", "하", "한"] {
            e.compose(&at, t).unwrap();
            assert_eq!(cell_objects(&e, cell as usize).len(), 1, "칸 {cell} 조합 {t}");
        }
        assert!(e.clear_composition().unwrap());
        assert_eq!(cell_text(&e, cell as usize), text0);
        assert_eq!(cell_objects(&e, cell as usize), objs0, "칸 {cell}");
        // 조합 뒤 확정하고 되돌리기.
        e.compose(&at, "한").unwrap();
        e.apply(&[insert(at.clone(), "한")], 0).unwrap();
        e.undo(10).unwrap().expect("되돌림");
        assert_eq!(cell_text(&e, cell as usize), text0);
        assert_eq!(cell_objects(&e, cell as usize), objs0, "칸 {cell} 되돌린 뒤");
    }
}
