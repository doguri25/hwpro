//! M3a 칸 경로까지 보는 잠금 검사(T5). `cargo test -p bitgeul-core --all-features --test inner_edit`
//!
//! 시험 문서는 `inner_hwp_fixture`·`inner_hwpx_fixture`(문단·칸 번호는 `EditFixture::Table`과 같다):
//! 표 단위(구역 0 문단 1)는 `Inner`, 칸 3 문단 0("칸4")만 참으로 잠기고, 칸 0 문단 1은 안쪽 표를 품어
//! 통째(`Whole`)가 잠긴다. 단위 안 병합은 `set_capture_options_for_test`로 켠다(엔진 상수는 꺼져 있다).
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, units, TAG_CTRL_HEADER};
use bitgeul_core::preserve::{merge, text_walk, verify, verify_units, CaptureOptions, Need, PreserveOptions, UnitLock};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{inner_hwp_fixture, inner_hwpx_fixture, inner_object_fixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

// ---- 도우미 ----

const INNER: CaptureOptions = CaptureOptions { inner: true, top_text: false, ext_payload: false };

/// 단위 안 병합(①만)을 켜고 연다.
fn on(o: &[u8]) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    e.set_capture_options_for_test(INNER);
    e
}

fn fixtures() -> [Vec<u8>; 2] {
    [inner_hwp_fixture(), inner_hwpx_fixture()]
}

fn step(cell: u32, para: u32) -> CellStep {
    CellStep { control: 0, cell, para }
}

/// 바깥 표 칸 `cell`의 문단 `para`, 글자 `offset`.
fn cp(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![step(cell, para)] }
}

/// 칸 0 문단 1의 안쪽 표, 안쪽 칸 0의 문단 0, 글자 `offset`.
fn nested(offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![step(0, 1), step(0, 0)] }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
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

fn replace(start: TextPos, end: TextPos, text: &str, expect: &str) -> EditCmd {
    EditCmd::ReplaceRange { start, end, text: text.to_string(), expect: expect.to_string() }
}

fn cell_paras(e: &DocEngine, cell: usize) -> &[Paragraph] {
    let doc = e.core_for_test().document();
    let Control::Table(t) = &doc.sections[0].paragraphs[1].controls[0] else { panic!("표 아님") };
    &t.cells[cell].paragraphs
}

fn cell_text(e: &DocEngine, cell: usize, para: usize) -> String {
    cell_paras(e, cell)[para].text.clone()
}

fn nested_text(e: &DocEngine) -> String {
    let Control::Table(t) = &cell_paras(e, 0)[1].controls[0] else { panic!("안쪽 표 아님") };
    t.cells[0].paragraphs[0].text.clone()
}

/// 요청 하나가 `PART_LOCKED`로 거절되고 수정 번호가 그대로인지.
fn refused(e: &mut DocEngine, cmds: &[EditCmd], what: &str) {
    let rev = e.revision();
    let err = e.apply(cmds, 0).expect_err(what);
    assert_eq!(err.code, ErrorCode::PartLocked, "{what}: {}", err.detail);
    assert_eq!(e.revision(), rev, "{what}: 수정 번호 그대로");
}

// ---- 시험 ----

#[test]
fn open_cell_takes_text_locked_cell_refuses() {
    for o in fixtures() {
        let mut e = on(&o);
        e.apply(&[insert(cp(0, 0, 2), "가")], 0).unwrap();
        assert_eq!(cell_text(&e, 0, 0), "칸1가");
        let err = e.apply(&[insert(cp(3, 0, 0), "가")], 0).unwrap_err();
        assert_eq!((err.code, err.detail.contains("원본 문단 1")), (ErrorCode::PartLocked, true), "{}", err.detail);
        assert_eq!(cell_text(&e, 3, 0), "칸4");
    }
}

#[test]
fn cell_structure_needs_whole() {
    for o in fixtures() {
        let mut e = on(&o);
        // 칸1(칸 0 문단 0): 나누기 → 새 문단 1과 합치기 → 두 칸 문단 걸친 지우기 → 바꾸기 → 지우기.
        e.apply(&[split(cp(0, 0, 1))], 0).expect("칸1 나누기");
        assert_eq!((cell_text(&e, 0, 0), cell_text(&e, 0, 1)), ("칸".to_string(), "1".to_string()));
        e.apply(&[join(cp(0, 1, 0))], 0).expect("칸1 합치기");
        assert_eq!(cell_text(&e, 0, 0), "칸1");
        e.apply(&[split(cp(0, 0, 1))], 0).expect("칸1 다시 나누기");
        e.apply(&[delete(cp(0, 0, 1), cp(0, 1, 1))], 0).expect("두 칸 문단 걸친 지우기");
        assert_eq!(cell_text(&e, 0, 0), "칸");
        e.apply(&[replace(cp(0, 0, 0), cp(0, 0, 1), "셀", "칸")], 0).expect("칸1 바꾸기");
        assert_eq!(cell_text(&e, 0, 0), "셀");
        e.apply(&[insert(cp(0, 0, 1), "가나")], 0).unwrap();
        e.apply(&[delete(cp(0, 0, 1), cp(0, 0, 2))], 0).expect("칸1 지우기");
        assert_eq!(cell_text(&e, 0, 0), "셀나");

        // 칸4(칸 3 문단 0): 모두 막힌다.
        refused(&mut e, &[insert(cp(3, 0, 0), "가")], "칸4 넣기");
        refused(&mut e, &[replace(cp(3, 0, 0), cp(3, 0, 1), "셀", "칸")], "칸4 바꾸기");
        refused(&mut e, &[delete(cp(3, 0, 0), cp(3, 0, 1))], "칸4 지우기");
        refused(&mut e, &[split(cp(3, 0, 1))], "칸4 나누기");
        assert_eq!(cell_text(&e, 3, 0), "칸4");
    }
}

#[test]
fn nested_holder_split_needs_whole() {
    for o in fixtures() {
        let mut e = on(&o);
        // 칸 0 문단 1(안쪽 표를 품음, whole 아님): 자기 글 넣기는 된다.
        let len = cell_text(&e, 0, 1).chars().count() as u32;
        assert!(!e.pos_need_locked_for_test(&cp(0, 1, 0), Need::Text).unwrap());
        assert!(e.pos_need_locked_for_test(&cp(0, 1, 0), Need::Whole).unwrap());
        e.apply(&[insert(cp(0, 1, len), "가")], 0).expect("품은 문단 넣기");
        refused(&mut e, &[split(cp(0, 1, len))], "품은 문단 나누기");
        refused(&mut e, &[join(cp(0, 1, 0))], "품은 문단 앞과 합치기");
        e.apply(&[insert(nested(2), "나")], 0).expect("안칸 넣기");
        assert_eq!(nested_text(&e), "안칸나");
    }
}

#[test]
fn top_paragraph_of_inner_unit_is_locked_without_top_text() {
    for o in fixtures() {
        let mut e = on(&o);
        refused(&mut e, &[insert(body(1, 0), "가")], "표 문단 넣기");
        refused(&mut e, &[split(body(1, 0))], "표 문단 나누기");
        refused(&mut e, &[join(body(1, 0))], "표 문단을 문단 0과 합치기");
        refused(&mut e, &[delete(body(0, 0), body(2, 1))], "문단 0~2 걸친 지우기");
        // 이웃 열린 문단은 그대로 고친다.
        e.apply(&[insert(body(0, 0), "가")], 0).expect("문단 0 넣기");
        e.apply(&[insert(body(2, 0), "가")], 0).expect("문단 2 넣기");
    }
}

#[test]
fn compose_follows_cell_locks() {
    for o in fixtures() {
        let mut e = on(&o);
        e.compose(&cp(0, 0, 2), "가").expect("칸1 조합");
        assert!(e.is_composing());
        e.clear_composition().unwrap();
        let err = e.compose(&cp(3, 0, 0), "가").unwrap_err();
        assert_eq!(err.code, ErrorCode::PartLocked);
        assert!(!e.is_composing());
        assert_eq!(cell_text(&e, 3, 0), "칸4");
    }
}

#[test]
fn replace_all_with_one_locked_cell_refuses_batch() {
    for o in fixtures() {
        // 잠긴 칸이 처음(뒤에서부터)이든 끝이든 요청 전체가 거절된다.
        for order in [[3u32, 2, 1, 0], [0, 1, 2, 3]] {
            let mut e = on(&o);
            let cmds: Vec<EditCmd> =
                order.iter().map(|&c| replace(cp(c, 0, 0), cp(c, 0, 1), "셀", "칸")).collect();
            refused(&mut e, &cmds, "모두 바꾸기");
            let texts: Vec<String> = (0..4).map(|c| cell_text(&e, c, 0)).collect();
            assert_eq!(texts, ["칸1", "칸2", "칸3", "칸4"], "차례 {order:?}");
        }
    }
}

#[test]
fn locks_follow_cell_map_after_split() {
    for o in fixtures() {
        let mut e = on(&o);
        e.apply(&[split(cp(0, 0, 2))], 0).expect("칸1 끝에서 나누기");
        // 문단 1은 새 문단(통째로 열림), 안쪽 표를 품은 원본 1은 지금 2: Whole 잠김.
        assert!(!e.pos_need_locked_for_test(&cp(0, 1, 0), Need::Whole).unwrap());
        assert!(e.pos_need_locked_for_test(&cp(0, 2, 0), Need::Whole).unwrap());
        assert!(!e.pos_need_locked_for_test(&cp(0, 2, 0), Need::Text).unwrap());
        // 새 문단과 품은 문단 합치기는 품은 문단 쪽이 막는다.
        refused(&mut e, &[join(cp(0, 2, 0))], "새 문단과 품은 문단 합치기");
        // 안쪽 칸 길도 지도를 따라간다(바깥 칸 문단 지금 2 = 원본 1).
        let moved = TextPos { section: 0, para: 1, offset: 0, cell: vec![step(0, 2), step(0, 0)] };
        assert!(!e.pos_need_locked_for_test(&moved, Need::Text).unwrap());
        e.undo(10).unwrap();
        assert!(e.pos_need_locked_for_test(&cp(0, 1, 0), Need::Whole).unwrap());
        assert!(!e.pos_need_locked_for_test(&cp(0, 0, 0), Need::Whole).unwrap());
    }
}

#[test]
fn delete_over_control_needs_whole() {
    for o in fixtures() {
        let mut e = on(&o);
        // 품은 문단은 글이 비어 있다(안쪽 표 자리만). 글을 넣어 표 자리를 품은 범위를 만든다(글만 고침이라 된다).
        e.apply(&[insert(cp(0, 1, 0), "가나")], 0).expect("품은 문단 넣기");
        let p = &cell_paras(&e, 0)[1];
        let at = p.control_text_positions().first().copied().expect("안쪽 표 자리") as u32;
        let len = p.text.chars().count() as u32;
        // 안쪽 표 자리를 품은 한 문단 지우기. 표가 글 끝이면 앞 글자부터 끝까지(rhwp는 끝 자리 개체도 지운다).
        let (a, b) = if at < len { (at, at + 1) } else { (at.saturating_sub(1), len) };
        assert!(a < b, "지울 글자가 있어야 한다(글 {len}, 표 자리 {at})");
        refused(&mut e, &[delete(cp(0, 1, a), cp(0, 1, b))], "안쪽 표 자리 지우기");
        assert!(matches!(cell_paras(&e, 0)[1].controls.first(), Some(Control::Table(_))));
        // 표 자리를 비켜 간 한 글자 지우기는 글만 고침이라 된다.
        let (c, d) = if at == 0 { (len - 1, len) } else { (0, 1) };
        assert!(d <= at || c > at, "표 자리 {at}를 비켜야 한다");
        e.apply(&[delete(cp(0, 1, c), cp(0, 1, d))], 0).expect("표 자리 밖 지우기");
        assert_eq!(cell_paras(&e, 0)[1].text.chars().count() as u32, len - 1);
    }
}

#[test]
fn off_switch_restores_m2() {
    for o in fixtures() {
        let mut e = DocEngine::open(&o).expect("열기");
        e.set_capture_options_for_test(CaptureOptions::OFF);
        let err = e.apply(&[insert(cp(0, 0, 2), "가")], 0).unwrap_err();
        assert_eq!(err.code, ErrorCode::PartLocked, "단위 통째 잠김");
        assert_eq!(cell_text(&e, 0, 0), "칸1");
        e.apply(&[insert(body(0, 0), "가")], 0).expect("열린 문단 0");
    }
}

#[test]
fn unit_open_for_m3c() {
    for o in fixtures() {
        let mut e = on(&o);
        let base = e.ensure_base_for_test().unwrap();
        assert!(!base.unit_open(0, 1));
        assert!(base.unit_open(0, 0));
        assert!(base.unit_open(0, 2));
    }
}

// ---- ② 개체를 품은 최상위 문단의 글(T9) ----
//
// 시험 문서는 `inner_object_fixture`(문단 1~4가 그림을 품고 그림 머리만 rhwp가 다르게 쓴다. 문단 1 "가나다라" + 그림이 글 끝(4),
// 문단 2 "마바사아" + 그림이 글 처음(0), 문단 3 "자차카타" + 가운데(2), 문단 4 글 없음 + 그림, 문단 5 "파하").

const TOP: CaptureOptions = CaptureOptions { inner: true, top_text: true, ext_payload: false };

fn objects() -> [Vec<u8>; 2] {
    [inner_object_fixture(false), inner_object_fixture(true)]
}

fn is_hwpx(o: &[u8]) -> bool {
    o.starts_with(b"PK")
}

fn on_with(o: &[u8], opt: CaptureOptions) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    if e.editability().reason == Some(bitgeul_core::protocol::NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    e.set_capture_options_for_test(opt);
    e
}

/// 단위 안 병합 + ②를 켜고 연다.
fn on_top(o: &[u8]) -> DocEngine {
    on_with(o, TOP)
}

fn para_text(e: &DocEngine, para: usize) -> String {
    e.core_for_test().document().sections[0].paragraphs[para].text.clone()
}

/// 저장 길 전체(병합 → 단위 검사 → 검증)를 지나 병합본을 돌려준다.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 구역 0 최상위 문단 `para` 단위 안의 그림 바이트(hwp: 그림 CTRL_HEADER와 그 아래 레코드 전부, hwpx: `pic` 요소).
fn picture_bytes(file: &[u8], para: usize) -> Vec<u8> {
    if is_hwpx(file) {
        use std::io::Read;
        let p = section_paths(file).expect("구역 경로").remove(0);
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(file)).expect("zip");
        let mut x = String::new();
        z.by_name(p.trim_start_matches('/')).expect("구역").read_to_string(&mut x).expect("읽기");
        let pfx = section_prefix(&x).expect("접두어");
        let u = top_units(&x, &pfx).expect("단위").swap_remove(para);
        let u = &x[u];
        let a = u.find(&format!("<{pfx}:pic ")).expect("pic 시작");
        let b = u.find(&format!("</{pfx}:pic>")).expect("pic 끝");
        return u.as_bytes()[a..b].to_vec();
    }
    let s = cfb_streams(file).expect("CFB");
    let sec = plain(&s, "/BodyText/Section0", compressed(&s).expect("압축")).expect("구역 0");
    let recs = parse_recs(&sec).expect("레코드");
    let u = units(&recs)[para];
    let at = recs
        .iter()
        .find(|r| r.start >= u.start && r.end <= u.end && r.tag == TAG_CTRL_HEADER)
        .expect("컨트롤 머리")
        .start;
    sec[at..u.end].to_vec()
}

#[test]
fn inner_object_fixture_is_inner() {
    for o in objects() {
        let mut e = on_top(&o);
        let base = e.ensure_base_for_test().expect("기준");
        for para in 1..=4 {
            assert!(matches!(base.unit_lock(0, para), UnitLock::Inner(_)), "hwpx={} 문단 {para} Inner", is_hwpx(&o));
        }
        assert!(matches!(base.unit_lock(0, 5), UnitLock::Open), "그림 없는 문단 5는 열림");
        assert!(!e.pos_need_locked_for_test(&body(1, 0), Need::Text).unwrap(), "글은 열림");
        assert!(e.pos_need_locked_for_test(&body(1, 0), Need::Whole).unwrap(), "통째는 잠김");
    }
}

#[test]
fn top_text_opens_object_paragraph_text() {
    for o in objects() {
        let mut e = on_top(&o);
        e.apply(&[insert(body(1, 0), "앞")], 0).expect("그림 문단 글 넣기");
        assert_eq!(para_text(&e, 1), "앞가나다라");
        let out = save(&mut e);
        for para in 1..=4 {
            assert_eq!(picture_bytes(&out, para), picture_bytes(&o, para), "hwpx={} 문단 {para} 그림 바이트 = O", is_hwpx(&o));
        }
        let re = DocEngine::open(&out).expect("다시 열기");
        assert_eq!(para_text(&re, 1), "앞가나다라", "hwpx={}", is_hwpx(&o));
        assert!(text_walk(re.core_for_test()).contains(&"앞가나다라".to_string()));
    }
}

#[test]
fn top_text_saves_every_insert_position() {
    // 그림이 글 처음·가운데·끝·글 없음인 네 문단 모두 글을 넣어 저장한다.
    for o in objects() {
        let mut e = on_top(&o);
        for (para, at) in [(1, 4), (2, 0), (3, 2), (4, 0)] {
            e.apply(&[insert(body(para, at), "새")], u64::from(para) * 10_000).expect("넣기");
        }
        let out = save(&mut e);
        for para in 1..=4 {
            assert_eq!(picture_bytes(&out, para), picture_bytes(&o, para), "hwpx={} 문단 {para}", is_hwpx(&o));
        }
        let re = DocEngine::open(&out).expect("다시 열기");
        assert_eq!(
            (1..=4).map(|p| para_text(&re, p)).collect::<Vec<_>>(),
            ["가나다라새", "새마바사아", "자차새카타", "새"],
            "hwpx={}",
            is_hwpx(&o)
        );
    }
}

#[test]
fn top_structure_and_control_delete_stay_locked() {
    for o in objects() {
        let mut e = on_top(&o);
        refused(&mut e, &[split(body(1, 2))], "그림 문단 나누기");
        refused(&mut e, &[join(body(2, 0))], "그림 문단 2를 앞과 합치기");
        // 문단 1은 그림이 글 끝(4)이다. [3,5)는 그림 자리를 품는다.
        refused(&mut e, &[delete(body(1, 3), body(1, 4))], "그림 자리(끝)까지 지우기");
        refused(&mut e, &[delete(body(1, 0), body(2, 2))], "두 그림 문단 걸친 지우기");
        assert_eq!(para_text(&e, 1), "가나다라");
        // 그림 자리를 비킨 지우기·바꾸기는 된다.
        e.apply(&[delete(body(1, 0), body(1, 2))], 0).expect("[0,2) 지우기");
        assert_eq!(para_text(&e, 1), "다라");
        e.apply(&[replace(body(3, 0), body(3, 1), "라", "자")], 10_000).expect("바꾸기");
        assert_eq!(para_text(&e, 3), "라차카타");
        let out = save(&mut e);
        let re = DocEngine::open(&out).expect("다시 열기");
        assert_eq!((para_text(&re, 1), para_text(&re, 3)), ("다라".to_string(), "라차카타".to_string()), "hwpx={}", is_hwpx(&o));
    }
}

#[test]
fn table_paragraph_top_text_saves() {
    // 표를 품은 문단(inner_hwp_fixture 문단 1)의 자기 글도 열린다. 표 머리·칸은 O 그대로.
    for o in [inner_hwp_fixture(), inner_hwpx_fixture()] {
        let mut e = on_top(&o);
        e.apply(&[insert(body(1, 0), "앞")], 0).expect("표 문단 넣기");
        e.apply(&[insert(cp(0, 0, 2), "가")], 10_000).expect("칸 넣기");
        assert_eq!(para_text(&e, 1), "앞");
        let out = save(&mut e);
        let re = DocEngine::open(&out).expect("다시 열기");
        assert_eq!(para_text(&re, 1), "앞", "hwpx={}", is_hwpx(&o));
        assert!(text_walk(re.core_for_test()).contains(&"칸1가".to_string()));
        // 표 문단 나누기·합치기는 그대로 잠긴다.
        let mut e = on_top(&o);
        refused(&mut e, &[split(body(1, 0))], "표 문단 나누기");
    }
}

#[test]
fn top_text_off_keeps_object_unit_locked() {
    for o in objects() {
        let mut e = on_with(&o, INNER);
        let base = e.ensure_base_for_test().expect("기준");
        assert!(matches!(base.unit_lock(0, 1), UnitLock::Locked), "hwpx={} 그림 단위 Locked", is_hwpx(&o));
        refused(&mut e, &[insert(body(1, 0), "앞")], "그림 문단 넣기");
        e.apply(&[insert(body(5, 0), "앞")], 0).expect("그림 없는 문단은 열림");
    }
}

#[test]
fn find_in_object_paragraph_is_open() {
    for o in objects() {
        for (opt, locked) in [(TOP, false), (INNER, true)] {
            let mut e = on_with(&o, opt);
            let found = e.find("가나").expect("찾기");
            assert_eq!(found.matches.len(), 1, "hwpx={}", is_hwpx(&o));
            assert_eq!(found.matches[0].locked, locked, "hwpx={} top_text={}", is_hwpx(&o), opt.top_text);
        }
    }
}

/// 구역 0 스트림·XML을 고쳐 그림 문단 1의 "자기 부분"만 R0'와 달라지게 한 문서.
fn object_with_own_diff(hwpx: bool) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let o = inner_object_fixture(hwpx);
    if hwpx {
        let p = section_paths(&o).expect("구역 경로").remove(0);
        let mut z = zip::ZipArchive::new(Cursor::new(&o)).expect("zip");
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..z.len() {
            let name = z.by_index_raw(i).unwrap().name().unwrap().into_owned();
            if name != p.trim_start_matches('/') {
                w.raw_copy_file(z.by_index_raw(i).unwrap()).unwrap();
                continue;
            }
            let mut x = String::new();
            z.by_index(i).unwrap().read_to_string(&mut x).unwrap();
            let open = "<hp:t>가나다라<";
            assert_eq!(x.matches(open).count(), 1);
            let x = x.replacen(open, "<hp:t charStyleIDRef=\"0\">가나다라<", 1);
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            w.start_file(name, opts).unwrap();
            w.write_all(x.as_bytes()).unwrap();
        }
        return w.finish().unwrap().into_inner();
    }
    // hwp: 문단 1의 PARA_HEADER를 옛 판 길이(22바이트)로 줄인다.
    let s = cfb_streams(&o).expect("CFB");
    let comp = compressed(&s).expect("압축");
    let sec = plain(&s, "/BodyText/Section0", comp).expect("구역 0");
    let recs = parse_recs(&sec).expect("레코드");
    let at = units(&recs)[1].start;
    let r = recs.iter().find(|r| r.start == at).expect("문단 머리");
    let head = u32::from(r.tag) | (u32::from(r.level) << 10) | (22 << 20);
    let mut out = sec[..r.start].to_vec();
    out.extend_from_slice(&head.to_le_bytes());
    out.extend_from_slice(&sec[r.body..r.body + 22]);
    out.extend_from_slice(&sec[r.end..]);
    let data = if comp { bitgeul_core::preserve::records::deflate(&out) } else { out };
    let mut c = cfb::CompoundFile::open(Cursor::new(o)).expect("CFB 열기");
    c.create_stream("/BodyText/Section0").expect("구역 0").write_all(&data).expect("쓰기");
    c.flush().expect("flush");
    c.into_inner().into_inner()
}

#[test]
fn top_text_stays_locked_when_own_part_differs() {
    // 그림 문단 자기 부분이 R0'와 다르면(O ≠ R0') 뿌리 글은 열지 않는다. 다른 그림 문단은 그대로 열린다.
    for hwpx in [false, true] {
        let o = object_with_own_diff(hwpx);
        let mut e = on_top(&o);
        refused(&mut e, &[insert(body(1, 0), "앞")], "자기 부분이 다른 문단 넣기");
        e.apply(&[insert(body(2, 0), "앞")], 0).expect("다른 그림 문단은 열림");
        save(&mut e);
    }
}
