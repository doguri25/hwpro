//! 찾기(`DocEngine::find`)와 찾은 곳 네모(`find_rects`) 시험(M3b T3).
//! `cargo test -p bitgeul-core --all-features --test find`
//!
//! 찾은 자리는 그대로 `ReplaceRange`에 넣을 수 있어야 하고(칸은 `cell` 경로 포함), 차례는 `text_walk`와 같다.
#![cfg(feature = "testkit")]

use std::sync::Arc;
use std::time::Instant;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::CaptureOptions;
use bitgeul_core::protocol::{CellStep, EditCmd, FindMatch, FindOptions, FindRange, TextPos, FIND_MAX_MATCHES};
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, edit_fixture, hwpx_fixture, inner_hwp_fixture, locked_hwp_fixture,
    object_fixture, EditFixture, ObjectKind,
};

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn plain(pages: u32) -> DocEngine {
    open(&edit_fixture(EditFixture::Plain { pages }))
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn step(control: u32, cell: u32, para: u32) -> CellStep {
    CellStep { control, cell, para }
}

fn text(e: &DocEngine, para: usize) -> String {
    e.core_for_test().document().sections[0].paragraphs[para].text.clone()
}

/// 본문 문단 `para` 맨 앞에 글을 넣는다.
fn put(e: &mut DocEngine, para: u32, s: &str) {
    e.apply(&[EditCmd::InsertText { at: body(para, 0), text: s.to_string() }], 0).expect("글 넣기");
}

fn replace_found(m: &FindMatch, with: &str) -> EditCmd {
    EditCmd::ReplaceRange {
        start: m.start.clone(),
        end: m.end.clone(),
        text: with.to_string(),
        expect: m.text.clone(),
    }
}

fn range(m: &FindMatch) -> FindRange {
    FindRange { start: m.start.clone(), end: m.end.clone() }
}

#[test]
fn finds_in_body_and_cells_in_walk_order() {
    let mut e = open(&edit_fixture(EditFixture::Table));
    let r = e.find("칸").unwrap();
    assert_eq!(r.total as usize, r.matches.len());
    assert!(!r.truncated);
    let order: Vec<_> = r.matches.iter().map(|m| (m.start.para, m.start.cell.clone(), m.start.offset)).collect();
    // text_walk 차례: 칸 0 문단 0 → 칸 0 문단 1의 안쪽 표 → 칸 1 → 칸 2 → 칸 3.
    let expected = vec![
        (1, vec![step(0, 0, 0)], 0),
        (1, vec![step(0, 0, 1), step(0, 0, 0)], 1),
        (1, vec![step(0, 1, 0)], 0),
        (1, vec![step(0, 2, 0)], 0),
        (1, vec![step(0, 3, 0)], 0),
    ];
    assert_eq!(order, expected);
    assert!(r.matches.iter().all(|m| m.text == "칸" && !m.locked));
    assert!(r.matches.iter().all(|m| m.end.offset == m.start.offset + 1 && m.end.cell == m.start.cell));
    assert_eq!(r.revision, e.revision());
}

#[test]
fn found_ranges_feed_replace_range() {
    // 본문 하나, 깊이 1 칸 하나, 깊이 2 칸 하나를 찾은 그대로 바꾼다.
    let mut e = open(&edit_fixture(EditFixture::Table));
    let found = e.find("칸").unwrap();
    let depth1 = found.matches.iter().find(|m| m.start.cell.len() == 1).unwrap().clone();
    let depth2 = found.matches.iter().find(|m| m.start.cell.len() == 2).unwrap().clone();
    let front = e.find("앞").unwrap().matches[0].clone();
    assert!(front.start.cell.is_empty());
    e.apply(&[replace_found(&front, "뒤"), replace_found(&depth1, "셀"), replace_found(&depth2, "셀")], 0)
        .expect("찾은 자리 바꾸기");
    assert_eq!(text(&e, 0), "표 뒤 문단");
    assert_eq!(e.text(&depth1.start, &TextPos { offset: 2, ..depth1.start.clone() }).unwrap(), "셀1");
    assert_eq!(e.text(&TextPos { offset: 0, ..depth2.start.clone() }, &depth2.end).unwrap(), "안셀");
    // 남은 "칸"은 셋.
    assert_eq!(e.find("칸").unwrap().total, 3);
}

#[test]
fn query_is_literal() {
    let mut e = plain(1);
    put(&mut e, 0, "a.*(b");
    assert_eq!(e.find(".*(").unwrap().total, 1);
    assert_eq!(e.find("a.b").unwrap().total, 0);
}

#[test]
fn case_fold_keeps_scalar_offsets() {
    let mut e = plain(1);
    put(&mut e, 0, "İstanbul Hello");
    let r = e.find("hello").unwrap();
    assert_eq!(r.total, 1);
    assert_eq!(r.matches[0].start, body(0, 9));
    assert_eq!(r.matches[0].end, body(0, 14));
    assert_eq!(r.matches[0].text, "Hello");
    // 대문자로 찾아도 같다.
    assert_eq!(e.find("HELLO").unwrap().matches[0].start, body(0, 9));
}

#[test]
fn matches_never_split_graphemes() {
    let mut e = plain(1);
    put(&mut e, 0, "e\u{301}x 👍🏽 한");
    assert_eq!(e.find("e").unwrap().total, 0);
    assert_eq!(e.find("👍").unwrap().total, 0);
    let r = e.find("👍🏽").unwrap();
    assert_eq!(r.total, 1);
    assert_eq!((r.matches[0].start.offset, r.matches[0].end.offset), (4, 6));
    assert_eq!(e.find("\u{1112}").unwrap().total, 0);
    assert_eq!(e.find("e\u{301}x").unwrap().total, 1);
}

#[test]
fn rejected_match_resumes_at_next_char() {
    // 버린 곳의 끝이 아니라 시작+1부터 잇는다: "e" + U+0301 + "e" 에서 "e"를 찾으면 둘째 e(2)가 맞는다.
    let mut e = plain(1);
    put(&mut e, 0, "e\u{301}e");
    let r = e.find("e").unwrap();
    assert_eq!(r.total, 1);
    assert_eq!(r.matches[0].start, body(0, 2));
    // 겹치는 후보: "aaa"에서 "aa"는 하나(겹치지 않게).
    put(&mut e, 1, "aaa");
    assert_eq!(e.find("aa").unwrap().total, 1);
}

#[test]
fn query_with_newline_or_empty_finds_nothing() {
    let mut e = plain(1);
    for q in ["", "시\n험", "시\r험"] {
        let r = e.find(q).unwrap();
        assert_eq!((r.total, r.truncated, r.matches.len()), (0, false, 0), "{q:?}");
    }
}

#[test]
fn caps_matches_and_counts_all() {
    let mut e = plain(250);
    let r = e.find("시험").unwrap();
    assert_eq!((r.total, r.truncated, r.matches.len()), (2500, true, FIND_MAX_MATCHES));
    // 목록은 걷기 앞쪽 2,000곳이다.
    assert_eq!(r.matches.last().unwrap().start.para, 1999);
}

/// 받은 것이 전부가 아니면 건너뛸 수를 주고 이어 받는다.
#[test]
fn the_rest_comes_after_the_skipped_ones() {
    let mut e = plain(250);
    let first = e.find("시험").unwrap();
    let mut rest = |skip| {
        let r = e.find_with("시험", &FindOptions::default(), skip).unwrap();
        assert_eq!((r.revision, r.total), (first.revision, 2500));
        (r.truncated, r.matches.iter().map(|m| m.start.para).collect::<Vec<_>>())
    };
    assert_eq!(rest(0), (true, (0..2000).collect()));
    assert_eq!(rest(300), (true, (300..2300).collect()));
    assert_eq!(rest(500), (false, (500..2500).collect()));
    assert_eq!(rest(2000), (false, (2000..2500).collect()));
    assert_eq!(rest(2500), (false, vec![]));
}

#[test]
fn locked_and_view_only_marked() {
    let r = open(&locked_hwp_fixture()).find("시험").unwrap();
    assert_eq!(r.total, 10);
    assert_eq!(r.matches.iter().filter(|m| m.locked).count(), 1);
    assert!(r.matches[1].locked);

    let mut all = open(&all_locked_hwpx_fixture());
    assert!(all.editability().editable);
    // 기준을 만들다 보기만으로 바뀐다: 모두 locked, 결과는 그대로 준다.
    let r = all.find("시험").unwrap();
    assert!(r.total > 0);
    assert!(r.matches.iter().all(|m| m.locked));
    assert!(!all.editability().editable);
    assert!(all.find("시험").unwrap().matches.iter().all(|m| m.locked));
}

#[test]
fn find_marks_follow_cell_locks() {
    // 단위 안 병합을 켜면 잠김 표시가 칸 문단까지 내려간다: 칸4만 잠기고, 안쪽 칸("안칸")은 열린다.
    let mut e = open(&inner_hwp_fixture());
    e.set_capture_options_for_test(CaptureOptions { inner: true, top_text: false, ext_payload: false });
    let r = e.find("칸").unwrap();
    let marks: Vec<(Vec<CellStep>, bool)> = r.matches.iter().map(|m| (m.start.cell.clone(), m.locked)).collect();
    assert_eq!(
        marks,
        vec![
            (vec![step(0, 0, 0)], false),
            (vec![step(0, 0, 1), step(0, 0, 0)], false),
            (vec![step(0, 1, 0)], false),
            (vec![step(0, 2, 0)], false),
            (vec![step(0, 3, 0)], true),
        ]
    );
}

#[test]
fn match_over_control_is_locked() {
    let mut e = open(&object_fixture(ObjectKind::Table));
    // 문단 3 "자차카타", 표가 글자 2 자리.
    let r = e.find("차카").unwrap();
    assert_eq!(r.total, 1);
    assert!(r.matches[0].locked);
    let r = e.find("자차").unwrap();
    assert_eq!(r.total, 1);
    assert!(!r.matches[0].locked, "개체가 끝 경계에 붙은 것은 안쪽이 아니다");
    assert!(e.editability().editable);
}

#[test]
fn page_hints_cover_true_pages() {
    let mut e = plain(5);
    let r = e.find("시험").unwrap();
    assert_eq!(r.total, 50);
    let ranges: Vec<_> = r.matches.iter().map(range).collect();
    let mut seen_pages = std::collections::BTreeSet::new();
    for (chunk, ms) in ranges.chunks(20).zip(r.matches.chunks(20)) {
        let rects = e.find_rects(chunk).unwrap();
        assert_eq!(rects.revision, e.revision());
        for (rs, m) in rects.rects.iter().zip(ms) {
            assert!(!rs.is_empty(), "{m:?}");
            let (lo, hi) = (m.page.expect("page"), m.last_page.expect("lastPage"));
            for rect in rs {
                assert!(lo <= rect.page && rect.page <= hi, "{m:?} {rect:?}");
                seen_pages.insert(rect.page);
            }
        }
    }
    assert_eq!(seen_pages.len(), 5);
}

#[test]
fn match_across_page_break() {
    let mut e = plain(2);
    let before = e.page_count();
    // 1쪽 마지막 문단(9) 뒤에 "가"를 넉넉히 붙여 다음 쪽으로 넘치게 한다.
    let base_len = text(&e, 9).chars().count() as u32;
    // N은 문단 9가 꼭 두 쪽에 걸치는 값으로 고른다(강제 쪽 나눔이 있는 문단 10이 한 쪽 밀려 쪽이 하나 는다).
    let mut n = 0u32;
    for cand in [1500u32, 1000, 2000, 2500, 700] {
        let r = e.apply(&[EditCmd::InsertText { at: body(9, base_len), text: "가".repeat(cand as usize) }], 0);
        r.unwrap();
        if e.page_count() == before + 1 {
            n = cand;
            break;
        }
        e.undo(0).unwrap();
    }
    assert!(n > 0, "문단 9를 두 쪽에 걸치게 할 N을 찾지 못함");
    eprintln!("match_across_page_break: N = {n}");
    let len = base_len + n;
    let page_of = |e: &mut DocEngine, k: u32| -> u32 {
        let s = e.select(&body(9, k), &body(9, k + 1)).unwrap();
        s.rects.first().expect("글자 네모").page
    };
    assert_eq!(page_of(&mut e, 0), 0);
    assert_eq!(page_of(&mut e, len - 1), 1, "문단 9가 두 쪽에 걸쳐야 한다");
    // 2쪽에 놓인 첫 글자 k를 찾는다.
    let (mut lo, mut hi) = (0, len - 1);
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if page_of(&mut e, mid) == 0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    // 한 글자 선택 네모는 줄 첫 글자에서 앞 줄로 나올 때가 있어(rhwp) k는 참 경계 b이거나 b+1이다.
    // [k-2, k+1)은 어느 쪽이든 경계를 넘는다.
    let k = hi;
    e.apply(
        &[EditCmd::ReplaceRange {
            start: body(9, k - 2),
            end: body(9, k + 1),
            text: "경계말".into(),
            expect: "가가가".into(),
        }],
        0,
    )
    .unwrap();
    let r = e.find("경계말").unwrap();
    assert_eq!(r.total, 1);
    let m = &r.matches[0];
    assert_eq!((m.page, m.last_page), (Some(0), Some(1)));
    let rects = e.find_rects(&[range(m)]).unwrap();
    let pages: std::collections::BTreeSet<u32> = rects.rects[0].iter().map(|r| r.page).collect();
    assert_eq!(pages, [0, 1].into_iter().collect());
}

#[test]
fn rects_for_stale_range_are_empty() {
    let mut e = plain(1);
    let good = FindRange { start: body(0, 0), end: body(0, 2) };
    let r = e.find_rects(&[good, FindRange { start: body(99, 0), end: body(99, 1) }]).unwrap();
    assert_eq!(r.rects.len(), 2);
    assert!(!r.rects[0].is_empty() && r.rects[1].is_empty());
    assert!(e.find_rects(&[]).unwrap().rects.is_empty());
}

#[test]
fn find_clears_composition_first() {
    let mut e = plain(1);
    e.compose(&body(0, 0), "임시").unwrap();
    assert!(e.is_composing());
    let r = e.find("빛글").unwrap();
    assert!(!e.is_composing());
    assert_eq!(r.matches[0].start, body(0, 0)); // 임시 글이 없는 문서 기준
    assert_eq!(r.revision, e.revision());
}

#[test]
fn find_builds_base_once() {
    let mut e = plain(1);
    assert!(e.base_for_test().is_none());
    e.find("빛글").unwrap();
    let base = e.base_for_test().expect("찾기가 기준을 만든다");
    put(&mut e, 0, "가");
    assert!(Arc::ptr_eq(&base, &e.base_for_test().unwrap()), "apply가 기준을 다시 만들지 않는다");
    e.find("빛글").unwrap();
    assert!(Arc::ptr_eq(&base, &e.base_for_test().unwrap()));
}

#[test]
fn failed_base_is_not_kept_and_empty_query_is_cheap() {
    // 기준을 만들지 못한 문서는 기준을 남기지 않는다(보기만으로 바뀐 뒤에는 다시 만들지 않는다).
    let mut all = open(&all_locked_hwpx_fixture());
    all.find("시험").unwrap();
    assert!(all.base_for_test().is_none());
    let mut e = plain(1);
    e.compose(&body(0, 0), "임").unwrap();
    let r = e.find("").unwrap();
    assert_eq!(r.total, 0);
}

#[test]
fn page_index_build_time_120_pages() {
    // 재기만 한다(통과·실패를 가르지 않는다). 쪽마다 첫 문단 표는 수정 번호마다 한 번 만든다.
    let mut e = open(&hwpx_fixture(120));
    assert_eq!(e.page_count(), 120);
    let t = Instant::now();
    let starts = e.page_starts_for_test();
    let build = t.elapsed();
    assert_eq!(starts.len(), 120);
    assert_eq!(starts[0], (0, 0));
    assert_eq!(starts[1], (0, 10));
    let t = Instant::now();
    let r = e.find("시험").unwrap();
    let first = t.elapsed();
    let t = Instant::now();
    let r2 = e.find("시험").unwrap();
    let second = t.elapsed();
    assert_eq!(r.total, 1200);
    assert_eq!(r2.total, 1200);
    assert!(r.matches.iter().all(|m| m.page.is_some() && m.last_page.is_some()));
    eprintln!(
        "측정: 120쪽 쪽 길잡이 표 {:.2}ms, 첫 찾기(기준·표 포함) {:.2}ms, 같은 수정 번호 다시 찾기 {:.2}ms",
        build.as_secs_f64() * 1000.0,
        first.as_secs_f64() * 1000.0,
        second.as_secs_f64() * 1000.0
    );
}
