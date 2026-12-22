//! 공문 표기 검사(두 번째 바퀴 K1): 문서에서 찾은 자리가 맞고, 찾아 바꾸기와 같은 길로 고쳐지고, 저장까지 가는가.
//! 규칙 자체의 시험은 `src/check/tests.rs`에 있다. `cargo test -p bitgeul-core --all-features --test check`
#![cfg(feature = "testkit")]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bitgeul_core::check::Rule;
use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::engine::{check_document_for_test, DocEngine};
use bitgeul_core::preserve::text_walk;
use bitgeul_core::protocol::{
    CellStep, CharProps, CheckFinding, CheckResult, DocStatus, EditCmd, ErrorCode, HeadSet, ParaProps, SaveState, TextPos,
};
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, format_fixture_with, hwpx_fixture, letter_fixture, locked_letter_fixture,
};
use serde_json::json;

const LONG: Duration = Duration::from_secs(30);

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

/// 화면이 고치는 길 그대로: 뒤에서부터 `ReplaceRange`.
fn cmds(r: &CheckResult, pick: impl Fn(&CheckFinding) -> bool) -> Vec<EditCmd> {
    r.findings
        .iter()
        .rev()
        .filter(|f| !f.locked && pick(f))
        .filter_map(|f| {
            Some(EditCmd::ReplaceRange {
                start: f.start.clone(),
                end: f.end.clone(),
                text: f.fix.clone()?,
                expect: f.text.clone(),
            })
        })
        .collect()
}

/// (문단, 칸에 있는가, 규칙, 지금 글, 고친 글, 확실한가)
type Row = (u32, bool, Rule, String, Option<String>, bool);

fn rows(r: &CheckResult) -> Vec<Row> {
    r.findings
        .iter()
        .map(|f| (f.start.para, !f.start.cell.is_empty(), f.rule, f.text.clone(), f.fix.clone(), f.sure))
        .collect()
}

fn row(para: u32, cell: bool, rule: Rule, text: &str, fix: &str, sure: bool) -> Row {
    (para, cell, rule, text.into(), Some(fix.into()), sure)
}

const FIXED: [&str; 16] = [
    "수신: 빛글초등학교장",
    "제목  독서 행사 안내",
    "",
    "1. 초등교육과-1234(2026. 11. 2.)호와 관련입니다.",
    "2. 다음과 같이 독서 행사를 엽니다.",
    "  가. 때: 2026. 12. 1.(화) 15:20",
    "  나. 곳: 도서관 2026호",
    "  다. 대상: 5학년 23명",
    "  라. 예산: 1,200,000원(1인당 2.5점)",
    "3. 문의: 031-2026-1201, 버전 2026.12.1",
    "",
    "모임",
    "날짜",
    "첫 모임",
    "2026. 12. 1.",
    "붙임  1. 계획서 1부.",
];

const LAST: &str = "      2. 명단 1부.  끝.";

#[test]
fn finds_places_in_body_and_cells() {
    for hwpx in [false, true] {
        let mut e = open(&letter_fixture(hwpx));
        let before = e.revision();
        let r = e.check().unwrap();
        assert_eq!(
            rows(&r),
            vec![
                row(3, false, Rule::Date, "2026.11.2.", "2026. 11. 2.", true),
                row(5, false, Rule::Date, "2026년 12월 1일", "2026. 12. 1.", true),
                row(5, false, Rule::Weekday, "수", "화", false),
                row(5, false, Rule::Time, "오후 3시 20분", "15:20", true),
                row(7, false, Rule::Item, "나", "다", true),
                row(9, false, Rule::Item, "2", "3", false),
                row(10, true, Rule::Date, "2026.12.1", "2026. 12. 1.", true),
                row(11, false, Rule::Attach, "첨부: ", "붙임  1. ", false),
                row(11, false, Rule::Attach, "1부", "1부.", true),
                row(12, false, Rule::Attach, "명단", "2. 명단", false),
                row(12, false, Rule::End, "1부", "1부.  끝.", true),
            ],
            "hwpx {hwpx}"
        );
        assert_eq!(r.findings[6].start.cell, vec![CellStep { control: 0, cell: 3, para: 0 }]);
        assert_eq!(r.total as usize, r.findings.len());
        assert!(r.findings.iter().all(|f| !f.locked && f.page == Some(0) && f.last_page == Some(0)));
        assert!(r.findings.iter().enumerate().all(|(i, f)| f.id == i as u32 && !f.message.is_empty()));
        assert_eq!((r.revision, e.revision()), (before, before), "검사는 문서를 바꾸지 않는다");
    }
}

#[test]
fn fix_all_is_one_undo_and_ends_at_zero() {
    for hwpx in [false, true] {
        let mut e = open(&letter_fixture(hwpx));
        let old = text_walk(e.core_for_test());
        let r = e.check().unwrap();
        let sure = cmds(&r, |f| f.sure);
        assert_eq!(sure.len(), 7);
        e.apply(&sure, 0).unwrap();
        let left = e.check().unwrap();
        assert!(left.revision > r.revision);
        assert_eq!(left.findings.iter().map(|f| f.sure).collect::<Vec<_>>(), [false; 4], "확실하지 않은 것만 남는다");
        e.undo(10_000).unwrap().expect("되돌리기");
        assert_eq!(text_walk(e.core_for_test()), old, "되돌리기 한 번에 모두 돌아온다");

        let r = e.check().unwrap();
        e.apply(&cmds(&r, |_| true), 20_000).unwrap();
        assert_eq!(rows(&e.check().unwrap()), Vec::new());
        let now = text_walk(e.core_for_test());
        assert_eq!(now[..FIXED.len()], FIXED);
        assert_eq!(now[FIXED.len()], LAST);
    }
}

/// 하나씩 고쳐도(고칠 때마다 다시 검사한다) 끝이 있다: 고친 곳이 다시 틀린 곳이 되지 않는다.
#[test]
fn fixing_one_by_one_reaches_zero() {
    let mut e = open(&letter_fixture(false));
    let mut left = e.check().unwrap().total;
    for step in 0..11 {
        let r = e.check().unwrap();
        e.apply(&cmds(&r, |f| f.id == 0), step * 10_000).unwrap();
        let now = e.check().unwrap().total;
        assert!(now < left, "{step}번째: {left} → {now}");
        left = now;
        if now == 0 {
            break;
        }
    }
    assert_eq!(left, 0);
    let now = text_walk(e.core_for_test());
    assert_eq!(now[..FIXED.len()], FIXED);
    assert_eq!(now[FIXED.len()], LAST);
}

/// 검사한 뒤 글이 바뀐 자리는 `expect`가 막는다(화면은 판 번호가 다르면 다시 검사한다).
#[test]
fn stale_fix_is_refused() {
    let mut e = open(&letter_fixture(false));
    let r = e.check().unwrap();
    e.apply(&[EditCmd::InsertText { at: body(3, 0), text: "새 ".into() }], 0).unwrap();
    let e2 = e.apply(&cmds(&r, |f| f.start.para == 3), 0).unwrap_err();
    assert_eq!(e2.code, ErrorCode::BadPosition);
}

#[test]
fn fix_keeps_the_letter_shape() {
    let mut e = open(&letter_fixture(true));
    let r = e.check().unwrap();
    let f = &r.findings[0];
    let bold = CharProps { bold: Some(true), ..CharProps::default() };
    e.apply(&[EditCmd::FormatChars { start: f.start.clone(), end: f.end.clone(), props: bold }], 0).unwrap();
    let r = e.check().unwrap();
    let f = &r.findings[0];
    e.apply(&cmds(&r, |x| x.id == f.id), 0).unwrap();
    let end = TextPos { offset: f.start.offset + "2026. 11. 2.".chars().count() as u32, ..f.start.clone() };
    assert_eq!(e.format_state(&f.start, &end).unwrap().chars.bold, Some(true));
    assert_eq!(e.format_state(&body(3, 0), &f.start).unwrap().chars.bold, Some(false));
}

#[test]
fn locked_places_are_marked_and_skipped() {
    let mut e = open(&locked_letter_fixture());
    let r = e.check().unwrap();
    assert_eq!(r.findings.len(), 11);
    let locked: Vec<u32> = r.findings.iter().filter(|f| f.locked).map(|f| f.start.para).collect();
    assert_eq!(locked, [3]);
    e.apply(&cmds(&r, |_| true), 0).unwrap();
    let left = e.check().unwrap();
    assert_eq!(rows(&left), vec![row(3, false, Rule::Date, "2026.11.2.", "2026. 11. 2.", true)]);
}

/// 자동 번호 문단은 번호가 글에 없다. 그 글이 `2.`로 시작해도 번호로 읽지 않는다.
#[test]
fn auto_numbered_paragraphs_are_left_alone() {
    let mut e = open(&format_fixture_with(false, true));
    for (para, text) in [(1, "1. 하나 "), (2, "2. 둘 "), (3, "2. 셋 "), (4, "4. 넷 ")] {
        e.apply(&[EditCmd::InsertText { at: body(para, 0), text: text.into() }], 0).unwrap();
    }
    assert_eq!(rows(&e.check().unwrap()), vec![row(3, false, Rule::Item, "2", "3", true)]);
    let props = ParaProps { head: Some(HeadSet::Number(1)), ..ParaProps::default() };
    e.apply(&[EditCmd::FormatParas { start: body(3, 0), end: body(3, 0), props }], 0).unwrap();
    assert_eq!(rows(&e.check().unwrap()), Vec::new());
}

/// 고칠 수 없는 문서도 살핀다. 찾은 곳은 모두 잠김이다.
#[test]
fn view_only_document_is_checked_but_locked() {
    let mut e = open(&all_locked_hwpx_fixture());
    assert_eq!(e.check().unwrap().findings, Vec::new());
    assert!(!e.editability().editable, "기준을 만들다 보기만으로 바뀐다(찾기와 같다)");
}

/// 재기: 문단 1만 개 문서에서 규칙에만 걸린 시간과, 글 꺼내기·잠김·쪽 길잡이까지 모두 든 시간.
#[test]
#[ignore = "측정: cargo test --test check -- --ignored big_document_timing --nocapture"]
fn big_document_timing() {
    let mut e = open(&hwpx_fixture(1_000));
    let (texts, _, rules) = check_document_for_test(e.core_for_test().document());
    for turn in ["첫 검사(병합 기준·쪽 길잡이 만들기 포함)", "다시 검사"] {
        let t = Instant::now();
        e.check().unwrap();
        println!("문단 {}개: {turn} {:?}, 규칙만 {rules:?}", texts.len(), t.elapsed());
    }
    assert!(rules < Duration::from_millis(500), "{rules:?}");
}

// ---- 명령과 저장 ----

fn core(data: &Path, clock: &Arc<ManualClock>) -> Core {
    let mut cfg = CoreConfig::new(data.to_path_buf());
    cfg.clock = clock.clone();
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    Core::with_config(cfg)
}

#[test]
fn command_checks_fixes_and_saves() {
    for hwpx in [false, true] {
        let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let clock = Arc::new(ManualClock::new(1_000_000));
        let core = core(data.path(), &clock);
        let path = dir.path().join(if hwpx { "공문.hwpx" } else { "공문.hwp" });
        std::fs::write(&path, letter_fixture(hwpx)).unwrap();
        let id = core.docs.open_path(&path).doc_id;
        assert!(matches!(core.docs.wait_settled(&id, LONG).unwrap().status, DocStatus::Ready { .. }));

        let v = dispatch(&core, "doc_check", json!({ "docId": id })).unwrap();
        assert_eq!((v["docId"].as_str(), v["total"].as_u64()), (Some(id.as_str()), Some(11)));
        assert_eq!(v["findings"][0]["rule"], "date");
        let r: CheckResult = serde_json::from_value(v).unwrap();
        core.docs.edit(&id, cmds(&r, |_| true)).unwrap();
        clock.advance(60);
        assert_eq!(core.docs.wait_saved(&id, LONG).unwrap(), SaveState::Saved);

        let mut e = open(&std::fs::read(&path).unwrap());
        assert_eq!(text_walk(e.core_for_test())[..FIXED.len()], FIXED);
        assert_eq!(rows(&e.check().unwrap()), Vec::new(), "저장한 파일을 다시 열어도 0건");
    }
}

#[test]
fn command_refuses_bad_input() {
    let core = Core::new();
    assert_eq!(dispatch(&core, "doc_check", json!({})).unwrap_err().code, ErrorCode::BadArgs);
    let gone = dispatch(&core, "doc_check", json!({ "docId": "d9" })).unwrap_err().code;
    assert_eq!(gone, dispatch(&core, "doc_find", json!({ "docId": "d9", "query": "가" })).unwrap_err().code);
}
