//! 쪽 그림 목록(M3c T4). `cargo test -p bitgeul-core --all-features --test picture_pages`
//!
//! 단위 안 잠금(`INNER_UNITS`)이 켜져도 꺼져도 같은 결과여야 하므로 두 경우를 명시한다.
#![cfg(feature = "testkit")]

use std::time::{Duration, Instant};

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::CaptureOptions;
use bitgeul_core::protocol::{
    CellStep, EditCmd, ErrorCode, PagePictures, PicItem, PicRef, Placement, TextPos, PICTURES_PAGES_MAX,
};
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, jpeg_bytes, locked_picture_fixture, picture_fixture, png_bytes, PICTURE_FIXTURE_TABLE_PARA,
};
use serde_json::json;

const OFF: CaptureOptions = CaptureOptions { inner: false, top_text: false, ext_payload: false };
const INNER: CaptureOptions = CaptureOptions { inner: true, top_text: true, ext_payload: true };
const T: u32 = PICTURE_FIXTURE_TABLE_PARA;

fn open_with(bytes: &[u8], opt: CaptureOptions) -> DocEngine {
    let mut e = DocEngine::open(bytes).expect("열기");
    e.set_capture_options_for_test(opt);
    e
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn page0(e: &mut DocEngine) -> Vec<PicItem> {
    let r = e.pictures(&[0]).expect("쪽 그림 목록");
    assert_eq!(r.pages.len(), 1);
    assert_eq!(r.pages[0].page, 0);
    r.pages.into_iter().next().unwrap().pictures
}

fn find(items: &[PicItem], para: u32, cell_len: usize) -> &PicItem {
    items
        .iter()
        .find(|i| i.at.para == para && i.at.cell.len() == cell_len)
        .unwrap_or_else(|| panic!("문단 {para} 그림이 목록에 없음: {items:?}"))
}

fn ins(at: TextPos, name: &str, size: Option<(u32, u32)>, placement: Placement) -> EditCmd {
    EditCmd::InsertPicture { at, name: name.to_string(), width: size.map(|s| s.0), height: size.map(|s| s.1), placement }
}

#[test]
fn lists_body_and_cell_pictures_with_rects() {
    for hwpx in [false, true] {
        for opt in [OFF, INNER] {
            let mut e = open_with(&picture_fixture(hwpx), opt);
            let items = page0(&mut e);
            assert_eq!(items.len(), 5, "본문 4 + 칸 1 (hwpx={hwpx}, {opt:?})");
            for p in 1..=4 {
                let it = find(&items, p, 0);
                assert_eq!(it.at.control, 0);
                assert_eq!(it.page, 0);
                assert!(it.width > 0.0 && it.height > 0.0);
                assert!(it.natural.is_some(), "원래 크기를 읽는다");
            }
            let cell = find(&items, T, 1);
            assert_eq!(cell.at.cell, vec![CellStep { control: 0, cell: 1, para: 0 }]);
            assert_eq!(cell.at.control, 0);

            // 넣을 때 준 크기와 네모 px(HU/75, ±0.5).
            let name = e.put_picture(png_bytes(40, 30)).unwrap().name;
            let r = e.apply(&[ins(body(5, 1), &name, Some((7500, 3750)), Placement::Inline)], 0).unwrap();
            let at = r.picture.unwrap();
            let items = page0(&mut e);
            let it = items.iter().find(|i| i.at == at).expect("넣은 그림");
            assert!((it.width - 100.0).abs() <= 0.5, "너비 {}", it.width);
            assert!((it.height - 50.0).abs() <= 0.5, "높이 {}", it.height);
            assert_eq!(it.natural, Some([40, 30]));
            assert_eq!(it.placement, Placement::Inline);
            assert!(!it.locked);
        }
    }
}

#[test]
fn placement_and_anchor() {
    for opt in [OFF, INNER] {
        let mut e = open_with(&picture_fixture(false), opt);
        let name = e.put_picture(png_bytes(40, 30)).unwrap().name;
        let mut at = Vec::new();
        for (i, pl) in [Placement::Inline, Placement::Wrap, Placement::Front].into_iter().enumerate() {
            // 글 "파하" 문단 5의 다른 자리에 하나씩.
            let r = e.apply(&[ins(body(5, 0), &name, None, pl)], (i as u64 + 1) * 10_000).unwrap();
            at.push((r.picture.unwrap(), pl));
        }
        let items = page0(&mut e);
        for (r, pl) in &at {
            let it = items.iter().find(|i| i.at == *r).unwrap_or_else(|| panic!("{pl:?} 그림이 목록에 없음"));
            assert_eq!(it.placement, *pl);
            let a = &it.anchor;
            assert_eq!((a.section, a.para, a.cell.len()), (0, 5, 0));
            let expect = bitgeul_core_positions(&e, r);
            assert_eq!(a.offset, expect, "앵커는 컨트롤의 글 자리");
        }
        // 원래 있던 그림은 떠 있고 앵커는 문단 안.
        let items = page0(&mut e);
        for p in 1..=4 {
            let it = find(&items, p, 0);
            assert_eq!(it.anchor.para, p);
            assert_ne!(it.placement, Placement::Inline);
        }
    }
}

/// 컨트롤 글 자리(모형의 `control_text_positions`와 같은 값: 이 시험은 목록의 앵커가 문단 글 길이 안인지만 본다).
fn bitgeul_core_positions(e: &DocEngine, r: &PicRef) -> u32 {
    let p = &e.core_for_test().document().sections[0].paragraphs[r.para as usize];
    let list = p.control_text_positions();
    list[r.control as usize] as u32
}

#[test]
fn behind_text_and_header_pictures_are_not_listed() {
    let mut e = open_with(&picture_fixture(false), OFF);
    assert_eq!(page0(&mut e).len(), 5);
    // 글 뒤로 바꾼 그림(SetPicture로는 만들 수 없다)은 목록에서 빠진다.
    e.core_mut_for_test()
        .set_picture_properties_native(0, 3, 0, r#"{"treatAsChar":false,"textWrap":"BehindText"}"#)
        .expect("글 뒤로");
    let items = page0(&mut e);
    assert_eq!(items.len(), 4);
    assert!(items.iter().all(|i| i.at.para != 3));
    // 머리말 그림은 `headerFooter` 표시가 붙는데, 그 자리는 `pic_ref_of`가 거른다(모듈 단위 시험).
}

#[test]
fn shape_and_textbox_pictures_are_not_listed() {
    // 글상자·도형 안 그림은 `cellPath`가 표 칸으로 풀리지 않아 `resolve`가 거절한다. 문서에 있는 그림은 모두 본문·표 칸이다.
    let mut e = open_with(&picture_fixture(false), OFF);
    let items = page0(&mut e);
    for it in &items {
        assert!(bitgeul_core_positions_ok(&e, &it.at));
    }
}

fn bitgeul_core_positions_ok(e: &DocEngine, r: &PicRef) -> bool {
    let mut p = &e.core_for_test().document().sections[r.section as usize].paragraphs[r.para as usize];
    for s in &r.cell {
        let rhwp::model::control::Control::Table(t) = &p.controls[s.control as usize] else { return false };
        p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    matches!(p.controls[r.control as usize], rhwp::model::control::Control::Picture(_))
}

#[test]
fn locked_flags_follow_unit_lock() {
    for hwpx in [false, true] {
        for opt in [OFF, INNER] {
            let mut e = open_with(&locked_picture_fixture(hwpx), opt);
            let base = e.ensure_base_for_test().unwrap();
            let items = page0(&mut e);
            assert_eq!(items.len(), 4, "(hwpx={hwpx}, {opt:?})");
            for p in 1..=4u32 {
                let it = find(&items, p, 0);
                assert_eq!(it.locked, !base.unit_open(0, p), "단위 {p} (hwpx={hwpx}, {opt:?})");
                assert_eq!(it.locked, e.picture_locked_for_test(&it.at).unwrap());
            }
            assert!(find(&items, 2, 0).locked && !find(&items, 1, 0).locked);
        }
    }
    // 보기 전용 문서는 모두 locked.
    let mut e = DocEngine::open(&all_locked_hwpx_fixture()).unwrap();
    let cmd = EditCmd::InsertText { at: body(0, 0), text: "가".into() };
    assert_eq!(e.apply(&[cmd], 0).unwrap_err().code, ErrorCode::NotEditable);
    let r = e.pictures(&[0, 1]).unwrap();
    assert!(r.pages.iter().flat_map(|p| &p.pictures).all(|i| i.locked));
}

#[test]
fn listing_pages_without_pictures_does_not_build_base() {
    // 그림이 없는 쪽만 물으면 병합 기준을 만들지 않는다(화면은 문서를 열자마자 묻는다). 그래서 기준을 못 만드는
    // 문서(문단이 모두 잠김)도 묻는 것만으로는 보기 전용으로 바뀌지 않고, 처음 고칠 때 바뀐다. 패닉도 없다.
    let mut e = DocEngine::open(&all_locked_hwpx_fixture()).unwrap();
    let r = e.pictures(&[0]).unwrap();
    assert!(r.pages.iter().all(|p| p.pictures.is_empty()));
    assert!(e.editability().editable);
    let cmd = EditCmd::InsertText { at: body(0, 0), text: "가".into() };
    assert_eq!(e.apply(&[cmd], 0).unwrap_err().code, ErrorCode::NotEditable);
    assert!(!e.editability().editable);
    assert!(e.pictures(&[0]).unwrap().pages.iter().flat_map(|p| &p.pictures).all(|i| i.locked));
}

#[test]
fn out_of_range_page_is_empty_and_nine_pages_bad_args() {
    let mut e = open_with(&picture_fixture(false), OFF);
    let r = e.pictures(&[0, 7, 0, 99_999]).unwrap();
    let pages: Vec<u32> = r.pages.iter().map(|p| p.page).collect();
    assert_eq!(pages, vec![0, 7, 99_999], "같은 쪽은 한 번만");
    assert_eq!(r.pages[0].pictures.len(), 5);
    assert!(r.pages[1].pictures.is_empty() && r.pages[2].pictures.is_empty());
    assert!(e.pictures(&[]).unwrap().pages.is_empty());

    // 명령 층: 9쪽 이상은 BAD_ARGS.
    let dir = std::env::temp_dir().join(format!("bitgeul-pic-pages-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("p.hwp"), picture_fixture(false)).unwrap();
    let core = Core::with_fixture_root(dir.clone());
    let sum = dispatch(&core, "doc_open_path", json!({ "path": "p.hwp" })).unwrap();
    let id = sum["docId"].as_str().unwrap().to_string();
    core.docs.wait_settled(&id, Duration::from_secs(20)).unwrap();
    let nine: Vec<u32> = (0..=PICTURES_PAGES_MAX as u32).collect();
    let e = dispatch(&core, "doc_pictures", json!({ "docId": id, "pages": nine })).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadArgs);
    let v = dispatch(&core, "doc_pictures", json!({ "docId": id, "pages": [0] })).unwrap();
    let r: PagePictures = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(r.doc_id, id);
    assert_eq!(r.pages[0].pictures.len(), 5);
    assert!(v["pages"][0]["pictures"][0].get("locked").is_some(), "camelCase 키");
    let none = dispatch(&core, "doc_pictures", json!({ "docId": "없음", "pages": [0] })).unwrap_err();
    assert_eq!(none.code, ErrorCode::UnknownDoc);
    core.docs.close(&id).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn revision_matches_engine() {
    let mut e = open_with(&picture_fixture(false), OFF);
    assert_eq!(e.pictures(&[0]).unwrap().revision, e.revision());
    let name = e.put_picture(png_bytes(8, 8)).unwrap().name;
    e.apply(&[ins(body(5, 1), &name, None, Placement::Inline)], 0).unwrap();
    let r = e.pictures(&[0]).unwrap();
    assert_eq!(r.revision, e.revision());
    assert_eq!(r.pages[0].pictures.len(), 6);
    // 목록만 물으면 수정 번호는 그대로.
    let rev = e.revision();
    e.pictures(&[0]).unwrap();
    assert_eq!(e.revision(), rev);
}

/// 비용 측정(계획 Task 4 Step 4). `cargo test ... --test picture_pages -- --ignored --nocapture`
#[test]
#[ignore = "측정용"]
fn measure_cost() {
    for hwpx in [false, true] {
        let mut e = open_with(&picture_fixture(hwpx), OFF);
        let name = e.put_picture(png_bytes(400, 300)).unwrap().name;
        for i in 0..10u64 {
            e.apply(&[ins(body(5, 0), &name, None, Placement::Wrap)], i * 10_000).unwrap();
        }
        let t = Instant::now();
        let first = e.pictures(&[0]).unwrap();
        let first_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        for _ in 0..20 {
            e.pictures(&[0]).unwrap();
        }
        let next_ms = t.elapsed().as_secs_f64() * 1000.0 / 20.0;
        // 큰 그림(노이즈 JPEG) 두 장이 더 있을 때.
        let big_bytes = jpeg_bytes(3000, 2000, false, true);
        let size_mb = big_bytes.len() as f64 / 1_048_576.0;
        let big = e.put_picture(big_bytes).unwrap().name;
        for i in 0..2u64 {
            e.apply(&[ins(body(5, 0), &big, None, Placement::Wrap)], 200_000 + i * 10_000).unwrap();
        }
        let t = Instant::now();
        let with_big = e.pictures(&[0]).unwrap();
        let big_first = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        for _ in 0..5 {
            e.pictures(&[0]).unwrap();
        }
        let big_next = t.elapsed().as_secs_f64() * 1000.0 / 5.0;
        println!("hwpx={hwpx} 큰 그림({size_mb:.1}MB) 포함 {}개: 첫 호출 {big_first:.2}ms, 다음 호출 평균 {big_next:.2}ms", with_big.pages[0].pictures.len());
        println!("hwpx={hwpx} 그림 {}개: 첫 호출 {first_ms:.2}ms, 다음 호출 평균 {next_ms:.2}ms", first.pages[0].pictures.len());
    }
}
