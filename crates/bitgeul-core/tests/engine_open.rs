//! DocEngine: 시험 문서 열기, 쪽 정보, SVG, 오류 분류, 캐시.
//! `cargo test -p bitgeul-core --all-features --test engine_open`

use std::sync::Arc;

use bitgeul_core::engine::cache::{RhwpCacheBudget, SvgCache, MAX_SVG_BYTES, MAX_SVG_PAGES};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{DocFormat, ErrorCode};
use bitgeul_core::testkit::{
    edit_fixture, edit_fixture_hwpx, encrypted_hwpx_fixture, hwp_fixture, hwpx_fixture,
    write_fixture_dir, EditFixture,
};
use rhwp::DocumentCore;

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
        "edit-long.hwp",
        "edit-table.hwp",
        "edit-table.hwpx",
        "edit-footnote.hwp",
        "edit-header.hwp",
        "edit-header.hwpx",
    ] {
        assert!(names.iter().any(|n| n == want), "{want} 없음: {names:?}");
        assert!(dir.join(want).is_file());
    }
    assert_eq!(written.len(), 16);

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
    for name in ["edit-long.hwp", "edit-table.hwp", "edit-footnote.hwp", "edit-header.hwp"] {
        assert_eq!(open_ok(&read(name)).format(), DocFormat::Hwp, "{name}");
    }
    for name in ["edit-table.hwpx", "edit-header.hwpx"] {
        assert_eq!(open_ok(&read(name)).format(), DocFormat::Hwpx, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}


const EDIT_FIXTURES: [EditFixture; 6] = [
    EditFixture::Plain { pages: 2 },
    EditFixture::LongParagraph,
    EditFixture::Table,
    EditFixture::Footnote,
    EditFixture::HeaderFooter,
    EditFixture::TwoSections,
];

fn core(bytes: &[u8]) -> DocumentCore {
    DocumentCore::from_bytes(bytes).expect("rhwp로 다시 열기")
}

#[test]
fn edit_fixtures_open() {
    for kind in EDIT_FIXTURES {
        let hwp = open_ok(&edit_fixture(kind));
        assert_eq!(hwp.format(), DocFormat::Hwp, "{kind:?}");
        assert!(hwp.page_count() >= 1, "{kind:?}");
        let hwpx = open_ok(&edit_fixture_hwpx(kind));
        assert_eq!(hwpx.format(), DocFormat::Hwpx, "{kind:?}");
        assert_eq!(hwpx.page_count(), hwp.page_count(), "{kind:?} hwp·hwpx 쪽 수");
    }
    assert_eq!(open_ok(&edit_fixture(EditFixture::Plain { pages: 2 })).page_count(), 2);

    for bytes in [edit_fixture(EditFixture::Table), edit_fixture_hwpx(EditFixture::Table)] {
        let c = core(&bytes);
        // 문단 1의 표(컨트롤 0)는 칸이 4개다. 칸마다 문단이 하나 이상.
        for cell in 0..4 {
            let n = c.get_cell_paragraph_count_native(0, 1, 0, cell).expect("칸 문단 수");
            assert!(n >= 1, "칸 {cell}");
        }
    }
    for bytes in [edit_fixture(EditFixture::LongParagraph), edit_fixture_hwpx(EditFixture::LongParagraph)] {
        let c = core(&bytes);
        assert_eq!(c.get_paragraph_length_native(0, 0).unwrap(), 300);
    }
}

/// 본문 문단 글 전체.
fn body_text(c: &DocumentCore, sec: usize, para: usize) -> String {
    c.get_text_range_native(sec, para, 0, usize::MAX / 2).expect("본문 글")
}
/// 칸 문단 글 전체.
fn cell_text(c: &DocumentCore, para: usize, path: &[(usize, usize, usize)]) -> String {
    c.get_text_in_cell_by_path(0, para, path, 0, usize::MAX / 2).expect("칸 글")
}

/// `testkit::EditFixture` 각 변형의 문서 주석에 적은 번호가 맞는지 본다(hwp·hwpx 모두).
#[test]
fn edit_fixture_positions() {
    let both = |kind| [("hwp", edit_fixture(kind)), ("hwpx", edit_fixture_hwpx(kind))];

    for (fmt, bytes) in both(EditFixture::Plain { pages: 2 }) {
        let c = core(&bytes);
        assert_eq!(c.document().sections.len(), 1, "{fmt}");
        assert_eq!(c.get_paragraph_count_native(0).unwrap(), 20, "{fmt}");
        assert_eq!(body_text(&c, 0, 0), "빛글 시험 1-1", "{fmt}");
        assert_eq!(body_text(&c, 0, 1), "빛글 시험 1-2", "{fmt}");
        assert_eq!(body_text(&c, 0, 10), "빛글 시험 2-1", "{fmt}");
        // 문단 0에만 구역·단 정의 컨트롤이 있다.
        assert_eq!(c.document().sections[0].paragraphs[0].controls.len(), 2, "{fmt}");
        assert!(c.document().sections[0].paragraphs[1].controls.is_empty(), "{fmt}");
    }

    for (fmt, bytes) in both(EditFixture::LongParagraph) {
        let c = core(&bytes);
        assert_eq!(c.get_paragraph_count_native(0).unwrap(), 2, "{fmt}");
        assert_eq!(body_text(&c, 0, 0), "가나다라마바사아자차".repeat(30), "{fmt}");
        assert_eq!(body_text(&c, 0, 1), "둘째 문단", "{fmt}");
        let e = open_ok(&bytes);
        assert_eq!(e.page_count(), 1, "{fmt}");
    }

    for (fmt, bytes) in both(EditFixture::Table) {
        let c = core(&bytes);
        assert_eq!(c.get_paragraph_count_native(0).unwrap(), 3, "{fmt}");
        assert_eq!(body_text(&c, 0, 0), "표 앞 문단", "{fmt}");
        assert_eq!(body_text(&c, 0, 1), "", "{fmt} 표 문단은 글이 없다");
        assert_eq!(body_text(&c, 0, 2), "표 뒤 문단", "{fmt}");
        assert_eq!(c.document().sections[0].paragraphs[1].controls.len(), 1, "{fmt} 표 하나");
        // 칸 0: 문단 0 "칸1", 문단 1 안쪽 표(컨트롤 0), 문단 2 빈 문단.
        assert_eq!(c.get_cell_paragraph_count_native(0, 1, 0, 0).unwrap(), 3, "{fmt}");
        assert_eq!(cell_text(&c, 1, &[(0, 0, 0)]), "칸1", "{fmt}");
        assert_eq!(cell_text(&c, 1, &[(0, 0, 1)]), "", "{fmt}");
        assert_eq!(cell_text(&c, 1, &[(0, 0, 2)]), "", "{fmt}");
        assert_eq!(cell_text(&c, 1, &[(0, 0, 1), (0, 0, 0)]), "안칸", "{fmt}");
        for (cell, want) in [(1, "칸2"), (2, "칸3"), (3, "칸4")] {
            assert_eq!(c.get_cell_paragraph_count_native(0, 1, 0, cell).unwrap(), 1, "{fmt}");
            assert_eq!(cell_text(&c, 1, &[(0, cell, 0)]), want, "{fmt}");
        }
        assert!(c.get_cell_paragraph_count_native(0, 1, 0, 4).is_err(), "{fmt} 칸은 4개");
        assert_eq!(open_ok(&bytes).page_count(), 1, "{fmt}");
    }

    for (fmt, bytes) in both(EditFixture::Footnote) {
        let c = core(&bytes);
        assert_eq!(c.get_paragraph_count_native(0).unwrap(), 3, "{fmt}");
        assert_eq!(body_text(&c, 0, 0), "각주 앞", "{fmt}");
        assert_eq!(body_text(&c, 0, 1), "각주가 있는 문단", "{fmt}");
        assert_eq!(body_text(&c, 0, 2), "각주 뒤", "{fmt}");
        // 문단 1의 컨트롤 0이 각주다. 각주 문단 글은 rhwp가 번호 뒤에 넣는 빈칸 2개 + "각주 글".
        let info: serde_json::Value =
            serde_json::from_str(&c.get_footnote_info_native(0, 1, 0).unwrap()).unwrap();
        assert_eq!(info["texts"], serde_json::json!(["  각주 글"]), "{fmt}");
        assert_eq!(c.document().sections[0].paragraphs[1].controls.len(), 1, "{fmt}");
        assert_eq!(open_ok(&bytes).page_count(), 1, "{fmt}");
    }

    for (fmt, bytes) in both(EditFixture::HeaderFooter) {
        let c = core(&bytes);
        assert_eq!(c.get_paragraph_count_native(0).unwrap(), 1, "{fmt}");
        assert_eq!(body_text(&c, 0, 0), "본문 첫 문단", "{fmt}");
        // 머리말(양 쪽)은 문단 0의 컨트롤 2(구역 정의·단 정의 다음).
        let info: serde_json::Value =
            serde_json::from_str(&c.get_header_footer_native(0, true, 0).unwrap()).unwrap();
        assert_eq!(info["exists"], true, "{fmt}");
        assert_eq!(info["text"], "머리말 글", "{fmt}");
        assert_eq!(info["paraIndex"], 0, "{fmt}");
        assert_eq!(info["controlIndex"], 2, "{fmt}");
        assert_eq!(open_ok(&bytes).page_count(), 1, "{fmt}");
    }

    for (fmt, bytes) in both(EditFixture::TwoSections) {
        let c = core(&bytes);
        assert_eq!(c.document().sections.len(), 2, "{fmt}");
        assert_eq!(c.get_paragraph_count_native(0).unwrap(), 2, "{fmt}");
        assert_eq!(c.get_paragraph_count_native(1).unwrap(), 2, "{fmt}");
        assert_eq!(body_text(&c, 0, 0), "첫 구역 문단", "{fmt}");
        assert_eq!(body_text(&c, 0, 1), "첫 구역 끝 문단", "{fmt}");
        assert_eq!(body_text(&c, 1, 0), "둘째 구역 문단", "{fmt}");
        assert_eq!(body_text(&c, 1, 1), "둘째 구역 끝 문단", "{fmt}");
        // 새 구역은 새 쪽에서 시작한다.
        assert_eq!(open_ok(&bytes).page_count(), 2, "{fmt}");
    }
}

// ---- 열 때 "보존 가능" 검사(T10) ----

use bitgeul_core::engine::HWPX_EDITABLE;
use bitgeul_core::preserve::{precheck, BaseFormat, PreserveError};
use bitgeul_core::protocol::{EditCmd, NotEditableReason, TextPos};

/// hwp 사본에 스트림을 더한다.
fn with_stream(bytes: &[u8], name: &str, data: &[u8]) -> Vec<u8> {
    use std::io::{Cursor, Write};
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes.to_vec())).expect("CFB");
    let parent = std::path::Path::new(name).parent().expect("부모");
    if !c.exists(parent) {
        c.create_storage_all(parent).expect("저장소");
    }
    c.create_stream(name).expect("스트림").write_all(data).expect("쓰기");
    c.flush().expect("flush");
    c.into_inner().into_inner()
}

fn read_stream(bytes: &[u8], name: &str) -> Vec<u8> {
    use std::io::{Cursor, Read};
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes)).expect("CFB");
    let mut v = Vec::new();
    c.open_stream(name).expect("스트림").read_to_end(&mut v).expect("읽기");
    v
}

#[test]
fn ordinary_fixtures_pass_precheck_and_keep_editability() {
    for b in [hwp_fixture(4), edit_fixture(EditFixture::Table), edit_fixture(EditFixture::TwoSections)] {
        assert_eq!(precheck(BaseFormat::Hwp, &b), Ok(()));
        let e = open_ok(&b);
        assert!(e.editability().editable);
        assert_eq!(e.editability().reason, None);
    }
    for b in [hwpx_fixture(4), edit_fixture_hwpx(EditFixture::Table), edit_fixture_hwpx(EditFixture::TwoSections)] {
        assert_eq!(precheck(BaseFormat::Hwpx, &b), Ok(()));
        let e = open_ok(&b);
        let want = if HWPX_EDITABLE { None } else { Some(NotEditableReason::HwpxNotReady) };
        assert_eq!(e.editability().reason, want);
        assert_eq!(e.editability().editable, HWPX_EDITABLE);
    }
}

/// 배포용 비트는 없는데 본문이 `/ViewText`에 있는 hwp: 열리고, 배포용과 같은 이유로 보기만 된다.
#[test]
fn view_text_hwp_opens_read_only_as_distribution() {
    let o = hwp_fixture(1);
    let body = read_stream(&o, "/BodyText/Section0");
    let fake = with_stream(&o, "/ViewText/Section0", &body);
    assert_eq!(precheck(BaseFormat::Hwp, &fake), Err(PreserveError::Unsupported));
    let mut e = open_ok(&fake);
    assert!(!e.editability().editable);
    assert_eq!(e.editability().reason, Some(NotEditableReason::Distribution));
    let at = TextPos { section: 0, para: 0, offset: 0, cell: Vec::new() };
    let err = e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::NotEditable);
    assert_eq!(e.revision(), 0);
    assert_eq!(e.export_for_save().unwrap_err().code, ErrorCode::NotEditable);
}

#[test]
fn broken_inputs_fail_precheck_without_panic() {
    let o = hwp_fixture(1);
    for cut in [0, 8, 512, o.len() / 2] {
        assert!(precheck(BaseFormat::Hwp, &o[..cut]).is_err(), "잘린 hwp {cut}B");
    }
    assert!(precheck(BaseFormat::Hwp, b"not a cfb").is_err());
    assert!(precheck(BaseFormat::Hwp, &hwpx_fixture(1)).is_err());
    assert!(precheck(BaseFormat::Hwpx, &o).is_err());
    let x = hwpx_fixture(1);
    for cut in [0, 30, x.len() / 2, x.len() - 1] {
        assert!(precheck(BaseFormat::Hwpx, &x[..cut]).is_err(), "잘린 hwpx {cut}B");
    }
}

/// 열 때 검사는 싸야 한다: 4쪽 문서 열기에 견줘 작다(재서 찍는다).
#[test]
fn precheck_is_cheap() {
    use std::time::Instant;
    for (name, b, f) in [("hwp", hwp_fixture(4), BaseFormat::Hwp), ("hwpx", hwpx_fixture(4), BaseFormat::Hwpx)] {
        let t = Instant::now();
        let n = 20;
        for _ in 0..n {
            precheck(f, &b).unwrap();
        }
        let pre = t.elapsed() / n;
        let t = Instant::now();
        let _ = open_ok(&b);
        let open = t.elapsed();
        eprintln!("열 때 검사 {name} 4쪽: {:?} (열기 전체 {:?})", pre, open);
        assert!(pre * 4 < open.max(std::time::Duration::from_millis(1)), "{name}: 검사 {pre:?}, 열기 {open:?}");
    }
}
