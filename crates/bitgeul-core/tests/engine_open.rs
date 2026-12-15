//! DocEngine: 시험 문서 열기, 쪽 정보, SVG, 오류 분류, 캐시.
//! `cargo test -p bitgeul-core --all-features --test engine_open`

use std::sync::Arc;

use bitgeul_core::engine::cache::{RhwpCacheBudget, SvgCache, MAX_SVG_BYTES, MAX_SVG_PAGES};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{DocFormat, ErrorCode};
use bitgeul_core::testkit::{encrypted_hwpx_fixture, hwp_fixture, hwpx_fixture, write_fixture_dir};

fn open_ok(bytes: &[u8]) -> DocEngine {
    match DocEngine::open(bytes) {
        Ok(e) => e,
        Err(e) => panic!("열기 실패: {:?} {}", e.code, e.detail),
    }
}

fn open_err(bytes: &[u8]) -> ErrorCode {
    match DocEngine::open(bytes) {
        Ok(e) => panic!("열리면 안 되는데 {}쪽으로 열렸다", e.page_count()),
        Err(e) => e.code,
    }
}

fn check_four_pages(engine: &DocEngine) {
    assert_eq!(engine.page_count(), 4);
    assert_eq!(engine.pages().len(), 4);
    let p0 = &engine.pages()[0];
    assert!(p0.width > 700.0 && p0.width < 900.0, "A4 폭이어야 한다: {}", p0.width);
    assert!(p0.height > p0.width);
    assert_eq!(engine.pages()[3].index, 3);
    assert_eq!(engine.pages()[0].page_number, 1);
}

#[test]
fn opens_hwp_fixture() {
    let engine = open_ok(&hwp_fixture(4));
    assert_eq!(engine.format(), DocFormat::Hwp);
    check_four_pages(&engine);
}

#[test]
fn opens_hwpx_fixture() {
    let engine = open_ok(&hwpx_fixture(4));
    assert_eq!(engine.format(), DocFormat::Hwpx);
    check_four_pages(&engine);
}

#[test]
fn fixture_text_is_in_svg() {
    let mut engine = open_ok(&hwpx_fixture(2));
    let svg = engine.render_svg(1).unwrap();
    // rhwp는 글자마다 <text>를 따로 낸다. 글 내용만 이어 붙여 본다(공백은 그려지지 않는다).
    let text: String = svg
        .split("<text")
        .skip(1)
        .filter_map(|t| t.split_once('>').and_then(|(_, rest)| rest.split('<').next()))
        .collect();
    assert!(text.contains("빛글시험2-1"), "2쪽 첫 문단이 있어야 한다: {}", &text[..text.len().min(60)]);
    assert!(text.contains("빛글시험2-10"));
    assert!(!text.contains("빛글시험1-"), "1쪽 글이 2쪽에 있으면 안 된다");
}

#[test]
fn render_svg_is_svg() {
    let mut engine = open_ok(&hwpx_fixture(4));
    let a = engine.render_svg(0).unwrap();
    assert!(a.starts_with("<svg"), "앞부분: {}", &a[..a.len().min(80)]);
    assert!(a.contains("</svg>"));
    let b = engine.render_svg(0).unwrap();
    assert!(Arc::ptr_eq(&a, &b), "두 번째는 캐시에서 같은 Arc가 나와야 한다");
}

#[test]
fn render_out_of_range() {
    let mut engine = open_ok(&hwp_fixture(4));
    let err = engine.render_svg(4).unwrap_err();
    assert_eq!(err.code, ErrorCode::PageOutOfRange);
    let err = engine.render_svg(u32::MAX).unwrap_err();
    assert_eq!(err.code, ErrorCode::PageOutOfRange);
}

#[test]
fn classify_errors() {
    assert_eq!(open_err(&encrypted_hwpx_fixture()), ErrorCode::Encrypted);
    assert_eq!(open_err(b""), ErrorCode::EmptyFile);
    assert_eq!(open_err(b"hello"), ErrorCode::UnsupportedFormat);

    let mut drm = b"SCDSA002".to_vec();
    drm.extend_from_slice(&[0u8; 24]);
    assert_eq!(open_err(&drm), ErrorCode::DrmProtected);

    let mut zip = b"PK\x03\x04".to_vec();
    zip.extend_from_slice(&[0u8; 8]);
    assert_eq!(open_err(&zip), ErrorCode::UnsupportedFormat);

    let hwp = hwp_fixture(4);
    assert_eq!(open_err(&hwp[..hwp.len() / 2]), ErrorCode::Corrupt);

    assert_eq!(open_err(b"%PDF-1.7\n"), ErrorCode::UnsupportedFormat);
}

#[test]
fn trim_keeps_output_identical() {
    let mut engine = open_ok(&hwpx_fixture(40));
    assert_eq!(engine.page_count(), 40);
    let before = engine.render_svg(0).unwrap().to_string();
    engine.trim_caches();
    let after = engine.render_svg(0).unwrap();
    assert_eq!(before.as_str(), &*after);
}

#[test]
fn rendering_many_pages_trips_budget_and_stays_correct() {
    // 한도(24쪽)를 넘겨 그리는 동안 저절로 비우기가 일어나도 결과는 같아야 한다.
    let mut engine = open_ok(&hwpx_fixture(30));
    let first = engine.render_svg(0).unwrap().to_string();
    for p in 0..30 {
        let svg = engine.render_svg(p).unwrap();
        assert!(svg.starts_with("<svg"));
    }
    engine.trim_caches();
    assert_eq!(first.as_str(), &*engine.render_svg(0).unwrap());
}

#[test]
fn svg_size_cap() {
    let mut engine = open_ok(&hwpx_fixture(2));
    engine.set_svg_cap_for_test(1024);
    let err = engine.render_svg(0).unwrap_err();
    assert_eq!(err.code, ErrorCode::RenderFailed);
}

#[test]
fn budget_trips_after_24() {
    assert_eq!(RhwpCacheBudget::MAX_RENDERED_PAGES, 24);
    let mut b = RhwpCacheBudget::default();
    for p in 0..24 {
        assert!(!b.note_render(p), "{p}번째에서 넘으면 안 된다");
        // 같은 쪽 반복은 세지 않는다.
        assert!(!b.note_render(p));
    }
    assert!(b.note_render(24));
    b.reset();
    assert!(!b.note_render(24));
}

fn small(page: u32) -> Arc<str> {
    Arc::from(format!("<svg>{page}</svg>"))
}

#[test]
fn svg_cache_evicts_by_count_and_bytes() {
    assert_eq!(MAX_SVG_PAGES, 16);
    assert_eq!(MAX_SVG_BYTES, 48 * 1024 * 1024);

    let mut c = SvgCache::default();
    for p in 0..16 {
        c.put(p, small(p));
    }
    // 0쪽을 최근에 쓴 것으로 만든다 → 17번째를 넣으면 1쪽이 빠진다.
    assert!(c.get(0).is_some());
    c.put(16, small(16));
    assert!(c.get(1).is_none(), "가장 오래 안 쓴 1쪽이 빠져야 한다");
    assert!(c.get(0).is_some());
    for p in 2..=16 {
        assert!(c.get(p).is_some(), "{p}쪽은 남아야 한다");
    }

    // 바이트 한도: 한도만 한 항목 하나를 넣으면 나머지가 모두 빠진다.
    let big: Arc<str> = Arc::from("x".repeat(MAX_SVG_BYTES));
    c.put(100, big.clone());
    assert!(c.get(100).is_some());
    for p in 0..=16 {
        assert!(c.get(p).is_none(), "{p}쪽은 빠져야 한다");
    }
    assert_eq!(c.bytes(), MAX_SVG_BYTES);

    // 같은 쪽을 다시 넣으면 바이트를 두 번 세지 않는다.
    c.put(100, big);
    assert_eq!(c.bytes(), MAX_SVG_BYTES);

    // 한도보다 큰 항목은 넣지 않는다.
    c.clear();
    assert_eq!(c.bytes(), 0);
    c.put(1, small(1));
    c.put(2, Arc::from("y".repeat(MAX_SVG_BYTES + 1)));
    assert!(c.get(2).is_none());
    assert!(c.get(1).is_some());
}

#[test]
fn fixture_dir_has_expected_files() {
    let dir = std::env::temp_dir().join(format!("bitgeul-fixtures-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let written = write_fixture_dir(&dir).unwrap();
    let names: Vec<String> = written
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    for want in [
        "four-pages.hwp",
        "four-pages.hwpx",
        "long-120.hwpx",
        "encrypted.hwpx",
        "empty.hwp",
        "garbage.hwp",
        "truncated.hwp",
        "drm.hwp",
        "fake-zip.hwpx",
        "한글 이름 문서.hwpx",
    ] {
        assert!(names.iter().any(|n| n == want), "{want} 없음: {names:?}");
        assert!(dir.join(want).is_file());
    }
    assert_eq!(written.len(), 10);

    let read = |n: &str| std::fs::read(dir.join(n)).unwrap();
    assert_eq!(open_ok(&read("four-pages.hwp")).page_count(), 4);
    assert_eq!(open_ok(&read("four-pages.hwpx")).page_count(), 4);
    assert_eq!(open_ok(&read("long-120.hwpx")).page_count(), 120);
    assert_eq!(open_ok(&read("한글 이름 문서.hwpx")).page_count(), 1);
    assert_eq!(open_err(&read("encrypted.hwpx")), ErrorCode::Encrypted);
    assert_eq!(open_err(&read("empty.hwp")), ErrorCode::EmptyFile);
    assert_eq!(open_err(&read("garbage.hwp")), ErrorCode::UnsupportedFormat);
    assert_eq!(open_err(&read("truncated.hwp")), ErrorCode::Corrupt);
    assert_eq!(open_err(&read("drm.hwp")), ErrorCode::DrmProtected);
    assert_eq!(open_err(&read("fake-zip.hwpx")), ErrorCode::UnsupportedFormat);
    let _ = std::fs::remove_dir_all(&dir);
}

