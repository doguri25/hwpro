//! 되돌리기·다시 하기 시험(T5). `cargo test -p bitgeul-core --all-features --test history`
//!
//! 모두 `edit_fixture(Plain{pages:3})`(구역 0, 문단 30개 "빛글 시험 {쪽}-{줄}", 문단 0에 구역·단 정의
//! 컨트롤) 위에서 본다. 묶음·조각 수, 되돌리기·다시 하기 도중 실패는 공개 API로 닿지 않아
//! `src/engine/history.rs`의 단위 시험이 본다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read};

use bitgeul_core::engine::{DocEngine, UndoView};
use bitgeul_core::protocol::{CellStep, CharProps, EditCmd, MarginKind, TextPos};
use bitgeul_core::testkit::{edit_fixture, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::ParaMeta;

fn plain() -> DocEngine {
    DocEngine::open(&edit_fixture(EditFixture::Plain { pages: 3 })).expect("열기")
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

/// 표가 든 모두 바꾸기는 문서 사본으로 되돌린다. 사본이 한도를 넘어 앞의 기록을 버리면 그 답이 몇 번치를 버렸는지 말한다.
#[test]
fn dropping_old_copies_is_told() {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).expect("열기");
    e.set_snapshot_cap_for_test(2);
    let cell = |offset| TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
    let swap = |e: &mut DocEngine, from: &str, to: &str, now| {
        let cmd = |start, end| EditCmd::ReplaceRange { start, end, text: to.into(), expect: from.into() };
        e.apply(&[cmd(pos(2, 2), pos(2, 3)), cmd(cell(0), cell(1))], now).expect("바꾸기").forgot
    };
    e.apply(&[EditCmd::InsertText { at: pos(2, 0), text: "칸 ".into() }], 0).expect("치기");
    // 문단 2 "칸 표 뒤 문단"의 글자 2와 칸 1 "칸2"의 글자 0을 같은 글로 맞춘다.
    e.apply(&[EditCmd::ReplaceRange { start: cell(0), end: cell(1), text: "표".into(), expect: "칸".into() }], 5000).expect("맞추기");
    // 사본이 셋이 되면 첫 바꾸기와 그 앞의 고침 둘까지 버린다.
    let told: Vec<u32> = [("표", "가"), ("가", "나"), ("나", "다"), ("다", "라")].iter().zip(1..).map(|((a, b), k)| swap(&mut e, a, b, k * 10_000)).collect();
    assert_eq!(told, [0, 0, 3, 1]);
    let undone: Vec<u32> = std::iter::from_fn(|| e.undo(0).expect("되돌리기").map(|r| r.forgot)).collect();
    assert_eq!((undone, text(&e, 2)), (vec![0, 0], "칸 나 뒤 문단".to_string()));
}

fn len(s: &str) -> u32 {
    s.chars().count() as u32
}

/// 문단마다 글자 모양 구간 JSON.
fn runs(e: &DocEngine) -> Vec<String> {
    let core = e.core_for_test();
    (0..para_count(e))
        .map(|p| {
            let len = core.get_paragraph_length_native(0, p).unwrap();
            core.get_char_shape_runs_native(0, p, 0, len).unwrap()
        })
        .collect()
}

fn meta(e: &DocEngine, para: usize) -> ParaMeta {
    e.core_for_test().document().sections[0].paragraphs[para].capture_meta()
}

/// 문단 수·글·글자 모양 구간.
fn content(e: &DocEngine) -> (usize, Vec<String>, Vec<String>) {
    (para_count(e), texts(e), runs(e))
}

fn is_identity(map: &[Option<u32>]) -> bool {
    map.iter().enumerate().all(|(i, o)| *o == Some(i as u32))
}

fn section0(hwp: &[u8]) -> Vec<u8> {
    let mut cfb = cfb::CompoundFile::open(Cursor::new(hwp)).expect("CFB 열기");
    let mut s = cfb.open_stream("/BodyText/Section0").expect("Section0");
    let mut out = Vec::new();
    s.read_to_end(&mut out).expect("Section0 읽기");
    out
}

#[test]
fn undo_with_empty_history_is_none() {
    let mut e = plain();
    assert!(e.undo(0).unwrap().is_none());
    assert!(e.redo(0).unwrap().is_none());
    assert_eq!(e.revision(), 0, "할 것이 없으면 문서도 수정 번호도 그대로");
}

#[test]
fn undo_insert_restores_content() {
    let mut e = plain();
    let start = content(&e);
    e.apply(&[insert(1, 2, "가나\t다")], 0).unwrap();
    assert_ne!(texts(&e), start.1);
    let r = e.undo(100).unwrap().expect("되돌림");
    assert_eq!(content(&e), start);
    assert_eq!(r.caret.pos, pos(1, 2), "커서는 묶음의 처음 자리");
    assert_eq!(r.revision, 2, "되돌리기도 수정 번호 +1");
    assert_eq!(e.revision(), 2);
}

#[test]
fn typing_coalesces_within_one_second() {
    let mut e = plain();
    let start = texts(&e);
    e.apply(&[insert(1, 0, "가")], 0).unwrap();
    e.apply(&[insert(1, 1, "나")], 300).unwrap();
    e.apply(&[insert(1, 2, "다")], 900).unwrap();
    let r = e.undo(1000).unwrap().expect("되돌림");
    assert_eq!(texts(&e), start, "1초 안에 이어 친 셋은 한 묶음");
    assert_eq!(r.caret.pos, pos(1, 0));
    assert!(e.undo(1100).unwrap().is_none());

    let mut e = plain();
    e.apply(&[insert(1, 0, "가")], 0).unwrap();
    e.apply(&[insert(1, 1, "나")], 300).unwrap();
    e.apply(&[insert(1, 2, "다")], 900).unwrap();
    let typed = texts(&e);
    e.apply(&[insert(1, 3, "라")], 1901).unwrap();
    e.undo(2000).unwrap().expect("되돌림");
    assert_eq!(texts(&e), typed, "1,001ms 뒤 넣기는 따로");
    e.undo(2100).unwrap().expect("되돌림");
    assert_eq!(texts(&e), start);
}

#[test]
fn typing_elsewhere_or_other_commands_do_not_coalesce() {
    let mut e = plain();
    let start = texts(&e);
    e.apply(&[insert(1, 0, "가")], 0).unwrap();
    let one = texts(&e);
    e.apply(&[insert(2, 0, "나")], 100).unwrap(); // 이어진 자리가 아님
    let two = texts(&e);
    e.apply(&[EditCmd::SplitParagraph { at: pos(2, 1) }], 200).unwrap(); // 넣기가 아님
    e.apply(&[insert(3, 0, "다")], 300).unwrap(); // 나누기 묶음 뒤
    e.undo(400).unwrap().unwrap();
    e.undo(410).unwrap().unwrap();
    assert_eq!(texts(&e), two);
    e.undo(420).unwrap().unwrap();
    assert_eq!(texts(&e), one);
    e.undo(430).unwrap().unwrap();
    assert_eq!(texts(&e), start);
}

#[test]
fn split_then_undo_is_join() {
    let mut e = plain();
    let start = content(&e);
    let m1 = meta(&e, 1);
    e.apply(&[EditCmd::SplitParagraph { at: pos(1, 3) }], 0).unwrap();
    assert_eq!(para_count(&e), start.0 + 1);
    let r = e.undo(100).unwrap().expect("되돌림");
    assert_eq!(content(&e), start);
    assert_eq!(meta(&e, 1), m1);
    assert_eq!(r.caret.pos, pos(1, 3));
}

#[test]
fn join_then_undo_restores_paragraph_meta() {
    let mut e = plain();
    let start = content(&e);
    let (m4, m5) = (meta(&e, 4), meta(&e, 5));
    e.apply(&[EditCmd::JoinWithPrevious { at: pos(5, 0) }], 0).unwrap();
    assert_eq!(para_count(&e), start.0 - 1);
    let r = e.undo(100).unwrap().expect("되돌림");
    assert_eq!(content(&e), start);
    assert_eq!(meta(&e, 4), m4);
    assert_eq!(meta(&e, 5), m5);
    assert_eq!(r.caret.pos, pos(5, 0));
}

#[test]
fn delete_multi_paragraph_undo() {
    let mut e = plain();
    let start = content(&e);
    let metas: Vec<ParaMeta> = (2..=4).map(|p| meta(&e, p)).collect();
    e.apply(&[delete((2, 3), (4, 2))], 0).unwrap();
    assert_eq!(para_count(&e), start.0 - 2);
    assert!(matches!(e.last_applied_for_test()[0].undo, UndoView::Reinsert { .. }));
    let r = e.undo(100).unwrap().expect("되돌림");
    assert_eq!(content(&e), start, "세 문단 글과 글자 모양 구간");
    assert_eq!((2..=4).map(|p| meta(&e, p)).collect::<Vec<_>>(), metas);
    assert_eq!(r.caret.pos, pos(2, 3));
}

#[test]
fn fragment_undo_for_control_paragraph() {
    let mut e = plain();
    let start = content(&e);
    let t0 = text(&e, 0);
    e.apply(&[delete((0, 0), (0, 2))], 0).unwrap();
    assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Fragment { section: 0 });
    assert_ne!(text(&e, 0), t0);
    let r = e.undo(100).unwrap().expect("되돌림");
    assert_eq!(text(&e, 0), t0);
    assert_eq!(content(&e), start);
    assert_eq!(r.caret.pos, pos(0, 0));
    // 조각은 소비됐다. 다시 하기는 지우기를 새로 실행한다(조각 수는 단위 시험이 본다).
    e.redo(200).unwrap().expect("다시 함");
    assert_eq!(text(&e, 0), t0.chars().skip(2).collect::<String>());
    e.undo(300).unwrap().expect("다시 되돌림");
    assert_eq!(text(&e, 0), t0);
}

#[test]
fn redo_after_undo() {
    let mut e = plain();
    let start = texts(&e);
    e.apply(&[insert(1, 0, "가"), EditCmd::SplitParagraph { at: pos(1, 1) }, insert(2, 0, "나")], 0)
        .unwrap();
    let edited = content(&e);
    e.undo(100).unwrap().expect("되돌림");
    assert_eq!(texts(&e), start);
    let r = e.redo(200).unwrap().expect("다시 함");
    assert_eq!(content(&e), edited);
    assert_eq!(r.caret.pos, pos(2, 1), "커서는 마지막 명령의 결과");
    assert_eq!(r.revision, 3);
    assert!(e.redo(300).unwrap().is_none());
    // 다시 한 묶음도 되돌릴 수 있다.
    e.undo(400).unwrap().expect("되돌림");
    assert_eq!(texts(&e), start);
}

#[test]
fn new_edit_clears_redo() {
    let mut e = plain();
    e.apply(&[insert(1, 0, "가")], 0).unwrap();
    e.undo(100).unwrap().expect("되돌림");
    e.apply(&[insert(3, 0, "나")], 5000).unwrap();
    let now = texts(&e);
    assert!(e.redo(5100).unwrap().is_none(), "새 기록은 다시 할 것을 비운다");
    assert_eq!(texts(&e), now);
}

#[test]
fn limits_drop_oldest() {
    let mut e = plain();
    let start = texts(&e);
    for i in 0..201u64 {
        // 2초씩 떨어뜨려 묶이지 않게 한다.
        e.apply(&[insert(1, 0, "가")], i * 2000).unwrap();
    }
    for i in 0..200u64 {
        assert!(e.undo(500_000 + i).unwrap().is_some(), "{i}번째 되돌리기");
    }
    assert!(e.undo(600_000).unwrap().is_none(), "201번째(가장 오래된) 묶음은 빠졌다");
    assert_eq!(text(&e, 1), format!("가{}", start[1]));

    // 조각 33개: 넣기 묶음 하나 + 조각 지우기 33번 → 오래된 넣기 묶음과 첫 조각 묶음이 빠진다.
    let mut e = plain();
    e.apply(&[insert(0, 0, &"나".repeat(40))], 0).unwrap();
    let after_insert = text(&e, 0);
    e.apply(&[delete((0, 0), (0, 1))], 2000).unwrap();
    let after_first_delete = text(&e, 0);
    for i in 1..33u64 {
        e.apply(&[delete((0, 0), (0, 1))], (i + 1) * 2000).unwrap();
    }
    for i in 0..32u64 {
        assert!(e.undo(500_000 + i).unwrap().is_some(), "{i}번째 되돌리기");
    }
    assert!(e.undo(600_000).unwrap().is_none());
    assert_eq!(text(&e, 0), after_first_delete);
    assert_ne!(text(&e, 0), after_insert);
}

#[test]
fn journal_restored_on_undo() {
    // 처음 손대는 묶음을 되돌리면 지도는 손대지 않은 상태로 돌아간다.
    let mut e = plain();
    e.apply(&[EditCmd::SplitParagraph { at: pos(1, 3) }], 0).unwrap();
    assert!(e.journal().section(0).is_some_and(|m| !is_identity(m)));
    e.undo(100).unwrap().expect("되돌림");
    assert!(e.journal().section(0).is_none());

    // 앞에 다른 편집이 있으면 항등 지도로 돌아간다.
    let mut e = plain();
    e.apply(&[insert(5, 0, "가")], 0).unwrap();
    e.apply(&[EditCmd::SplitParagraph { at: pos(1, 3) }], 5000).unwrap();
    e.undo(5100).unwrap().expect("되돌림");
    let map = e.journal().section(0).expect("손댄 구역");
    assert_eq!(map.len(), para_count(&e));
    assert!(is_identity(map));

    // 여러 문단 지우기(되살린 문단은 지도에서 None이 되지만) 되돌리면 항등.
    e.apply(&[delete((2, 1), (4, 1))], 9000).unwrap();
    e.undo(9100).unwrap().expect("되돌림");
    assert!(is_identity(e.journal().section(0).unwrap()));
    // 조각 되돌리기도.
    e.apply(&[delete((0, 0), (0, 1))], 12000).unwrap();
    e.undo(12100).unwrap().expect("되돌림");
    assert!(is_identity(e.journal().section(0).unwrap()));

    // 다시 하면 그 묶음 뒤 지도.
    e.apply(&[EditCmd::JoinWithPrevious { at: pos(3, 0) }], 15000).unwrap();
    let joined = e.journal().clone();
    e.undo(15100).unwrap().expect("되돌림");
    e.redo(15200).unwrap().expect("다시 함");
    assert_eq!(e.journal(), &joined);
}

/// 조사 미확인 항목: 나누기 → 되돌리기(합치기) 뒤 Section0 바이트가 R0'와 같은가. 기록만 한다.
#[test]
fn undo_split_join_bytes() {
    let mut e = plain();
    e.keep_r0_for_test();
    let start = content(&e);
    let m1 = meta(&e, 1);
    e.apply(&[EditCmd::SplitParagraph { at: pos(1, 3) }], 0).unwrap();
    let r0 = e.r0_for_test().expect("R0'").to_vec();
    e.undo(100).unwrap().expect("되돌림");
    assert_eq!(content(&e), start);
    assert_eq!(meta(&e, 1), m1);

    let now = e.core_for_test().export_hwp_native().expect("내보내기");
    let (a, b) = (section0(&r0), section0(&now));
    report_bytes("압축된 Section0", &a, &b);
    report_bytes("푼 Section0", &inflate(&a), &inflate(&b));
}

/// 본문 스트림은 raw deflate로 압축돼 있다. 풀지 못하면 그대로 둔다.
fn inflate(z: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    match flate2::read::DeflateDecoder::new(z).read_to_end(&mut out) {
        Ok(_) => out,
        Err(_) => z.to_vec(),
    }
}

fn report_bytes(what: &str, a: &[u8], b: &[u8]) {
    if a == b {
        eprintln!("undo_split_join_bytes: {what} 같음({}B)", a.len());
    } else {
        let first = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
        eprintln!(
            "undo_split_join_bytes: {what} 다름(R0' {}B, 되돌린 뒤 {}B, 처음 다른 바이트 {first})",
            a.len(),
            b.len()
        );
    }
}

fn cell_text(e: &DocEngine, cell: usize) -> String {
    match &e.core_for_test().document().sections[0].paragraphs[1].controls[0] {
        Control::Table(t) => t.cells[cell].paragraphs[0].text.clone(),
        other => panic!("표가 아님: {other:?}"),
    }
}

#[test]
fn cell_edit_undo_redo() {
    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).expect("열기");
    let at = TextPos {
        section: 0,
        para: 1,
        offset: 1,
        cell: vec![CellStep { control: 0, cell: 1, para: 0 }],
    };
    let before = cell_text(&e, 1);
    assert_eq!(before, "칸2");
    e.apply(&[EditCmd::InsertText { at: at.clone(), text: "가나".into() }], 0).unwrap();
    assert_eq!(cell_text(&e, 1), "칸가나2");
    let r = e.undo(100).unwrap().expect("되돌림");
    assert_eq!(cell_text(&e, 1), before);
    assert_eq!(r.caret.pos, at);
    let r = e.redo(200).unwrap().expect("다시 함");
    assert_eq!(cell_text(&e, 1), "칸가나2");
    assert_eq!(r.caret.pos, TextPos { offset: 3, ..at });
    assert_eq!(len(&cell_text(&e, 1)), 4);
}

// ---- 개체를 지키는 지우기(T2b) ----

fn objects_engine() -> DocEngine {
    use bitgeul_core::testkit::{object_fixture, ObjectKind};
    DocEngine::open(&object_fixture(ObjectKind::Table)).expect("열기")
}

/// 문단마다 컨트롤 수와 글 위치.
fn controls(e: &DocEngine) -> Vec<Vec<usize>> {
    e.core_for_test().document().sections[0]
        .paragraphs
        .iter()
        .map(|p| p.control_text_positions())
        .collect()
}

/// 경계 표를 지키며 지운 것은 문단 조각으로 되돌리고, 되돌리기·다시 하기를 거듭해도 표가 남는다.
#[test]
fn protected_delete_undo_redo() {
    let mut e = objects_engine();
    let start = (content(&e), controls(&e));
    // 문단 1 "가나다라"+표(4): 표 바로 앞 글자 지우기(Backspace).
    e.apply(&[delete((1, 3), (1, 4))], 0).unwrap();
    assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Fragment { section: 0 });
    let after = (content(&e), controls(&e));
    assert_eq!(after.1[1], vec![3]);
    for i in 0..3 {
        e.undo(100 + i * 10).unwrap().expect("되돌림");
        assert_eq!((content(&e), controls(&e)), start);
        e.redo(105 + i * 10).unwrap().expect("다시 함");
        assert_eq!((content(&e), controls(&e)), after);
    }
}

/// 넣기 되돌리기는 글만 지운다(역연산은 Delete 그대로).
#[test]
fn insert_undo_before_object_keeps_it() {
    let mut e = objects_engine();
    let start = (content(&e), controls(&e));
    e.apply(&[insert(4, 0, "가")], 0).unwrap();
    e.apply(&[insert(4, 1, "나")], 100).unwrap();
    assert_eq!(controls(&e)[4], vec![2]);
    e.undo(200).unwrap().expect("되돌림");
    assert_eq!((content(&e), controls(&e)), start);
}

/// 앞 문단 끝에 표가 있는 합치기는 조각으로 되돌린다(다시 나누면 표가 뒤 문단으로 넘어가기 때문).
#[test]
fn join_after_end_object_undoes_exactly() {
    let mut e = objects_engine();
    let start = (content(&e), controls(&e));
    e.apply(&[EditCmd::JoinWithPrevious { at: pos(2, 0) }], 0).unwrap();
    assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Fragment { section: 0 });
    assert_eq!(controls(&e)[1], vec![4, 4]);
    e.undo(100).unwrap().expect("되돌림");
    assert_eq!((content(&e), controls(&e)), start);
    e.redo(200).unwrap().expect("다시 함");
    assert_eq!(controls(&e)[1], vec![4, 4]);
    // 앞 문단 끝에 개체가 없으면 지금처럼 나누기로 되돌린다.
    let mut e = objects_engine();
    e.apply(&[EditCmd::JoinWithPrevious { at: pos(3, 0) }], 0).unwrap();
    assert_eq!(e.last_applied_for_test()[0].undo, UndoView::Split { at: pos(2, 4) });
    e.undo(100).unwrap().expect("되돌림");
    assert_eq!((content(&e), controls(&e)), start);
}

fn color(start: (u32, u32), end: (u32, u32), hex: &str) -> EditCmd {
    EditCmd::FormatChars {
        start: pos(start.0, start.1),
        end: pos(end.0, end.1),
        props: CharProps { color: Some(hex.to_string()), ..CharProps::default() },
    }
}

/// 다음 글 모양(T15): 넣기 + 그 글만 덮는 글자 모양은 이어 친 글이다(1초 안이면 한 묶음).
#[test]
fn insert_with_format_coalesces() {
    let mut e = plain();
    let start = content(&e);
    // 앞 글자 색을 물려받은 뒤 다른 색을 입히므로 모양 명령이 매번 실제로 바뀐다(기록에 든다).
    for (k, (t, hex)) in [(0u64, "#ff0000"), (300, "#00ff00"), (900, "#0000ff")].into_iter().enumerate() {
        let k = k as u32;
        e.apply(&[insert(1, k, "가"), color((1, k), (1, k + 1), hex)], t).unwrap();
        assert_eq!(e.last_applied_for_test().len(), 2, "넣기와 모양 둘 다 기록({k})");
    }
    assert_ne!(content(&e), start);
    let r = e.undo(1000).unwrap().expect("되돌림");
    assert_eq!(content(&e), start, "모양 붙은 넣기 셋은 한 묶음");
    assert_eq!(r.caret.pos, pos(1, 0));
    assert!(e.undo(1100).unwrap().is_none());
    // 모양 없는 넣기 뒤에 모양 붙은 넣기가 와도 이어 친 글이다.
    let mut e = plain();
    e.apply(&[insert(1, 0, "가")], 0).unwrap();
    e.apply(&[insert(1, 1, "나"), color((1, 1), (1, 2), "#ff0000")], 300).unwrap();
    e.apply(&[insert(1, 2, "다")], 600).unwrap();
    e.undo(700).unwrap().expect("되돌림");
    assert_eq!(content(&e), start);
    assert!(e.undo(800).unwrap().is_none());
}

/// 다음 글 모양에 꾸밈과 다른 값이 섞여 모양 기록이 둘로 나뉘어도 이어 친 글이다. 만든 머리말에 친 글도 그렇다.
#[test]
fn insert_with_two_looks_coalesces() {
    let look = CharProps { bold: Some(true), strike: Some(true), shade: Some("#ffff00".into()), ..CharProps::default() };
    let typed = |at: &TextPos, k: u32, text: &str| {
        let (start, end) = (TextPos { offset: k, ..at.clone() }, TextPos { offset: k + 1, ..at.clone() });
        [EditCmd::InsertText { at: start.clone(), text: text.into() }, EditCmd::FormatChars { start, end, props: look.clone() }]
    };
    let mut e = plain();
    let start = content(&e);
    for (k, t) in ["가", "나", "다"].into_iter().enumerate() {
        e.apply(&typed(&pos(1, 0), k as u32, t), k as u64 * 300).unwrap();
        // 첫 글자만 두 모양이 바뀌고, 뒤 글자는 앞 글자의 모양을 물려받는다.
        assert_eq!(e.last_applied_for_test().len(), if k == 0 { 3 } else { 1 });
    }
    let now = content(&e);
    e.undo(1000).unwrap().expect("되돌림");
    assert_eq!(content(&e), start, "이어 친 셋은 한 묶음");
    assert!(e.undo(1100).unwrap().is_none());
    e.redo(1200).unwrap().expect("다시 함");
    assert_eq!(content(&e), now);

    let mut e = plain();
    let made = e.apply(&[EditCmd::MakeZone { page: 0, which: MarginKind::Header, spot: None }], 0).unwrap();
    for (k, t) in ["가", "나"].into_iter().enumerate() {
        e.apply(&typed(&made.caret.pos, k as u32, t), 5000 + k as u64 * 5000).unwrap();
    }
    e.undo(20000).unwrap().expect("되돌림");
    assert!(e.undo(20100).unwrap().is_none(), "만든 머리말과 이어 친 글은 한 묶음");
}

/// 넣은 글 밖까지 덮는 모양, 다른 자리의 모양, 모양만 있는 요청은 이어 친 글이 아니다.
#[test]
fn format_not_covering_insert_does_not_coalesce() {
    let mut e = plain();
    let start = content(&e);
    e.apply(&[insert(1, 0, "가"), color((1, 0), (1, 1), "#ff0000")], 0).unwrap();
    let one = content(&e);
    // 넣은 "나"(1..2)보다 넓게(0..2) 덮는다.
    e.apply(&[insert(1, 1, "나"), color((1, 0), (1, 2), "#00ff00")], 100).unwrap();
    let two = content(&e);
    // 다른 문단을 덮는다.
    e.apply(&[insert(1, 2, "다"), color((2, 0), (2, 3), "#0000ff")], 200).unwrap();
    let three = content(&e);
    // 앞 묶음이 이어 친 글이 아니므로 그 뒤 넣기도 따로다.
    e.apply(&[insert(1, 3, "라")], 300).unwrap();
    let four = content(&e);
    // 모양만 있는 요청(넣기 없음)도 이어 친 글이 아니다.
    e.apply(&[color((1, 0), (1, 4), "#808080")], 400).unwrap();
    e.apply(&[insert(1, 4, "마"), color((1, 4), (1, 5), "#ff0000")], 500).unwrap();
    e.undo(600).unwrap().expect("되돌림");
    e.undo(610).unwrap().expect("되돌림");
    assert_eq!(content(&e), four);
    e.undo(620).unwrap().expect("되돌림");
    assert_eq!(content(&e), three);
    e.undo(630).unwrap().expect("되돌림");
    assert_eq!(content(&e), two);
    e.undo(640).unwrap().expect("되돌림");
    assert_eq!(content(&e), one);
    e.undo(650).unwrap().expect("되돌림");
    assert_eq!(content(&e), start);
    assert!(e.undo(660).unwrap().is_none());
}
