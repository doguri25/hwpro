//! 넣고 되돌린 뒤 저장하면 받은 바이트(손대지 않은 구역은 줄 배치도 받은 그대로).
//! `cargo test -p bitgeul-core --all-features --test undo_bytes`
//!
//! rhwp는 고친 문단의 줄 배치를 다시 재고, 되돌리기로 글이 돌아와도 다시 잰 줄 배치를 모형에 남긴다. 그래서 받은
//! 문서의 줄 배치가 rhwp 계산과 다르면(한/글이 쓴 문서는 대개 그렇다) 넣고 되돌린 구역의 R1 줄 배치가 R0'(열 때)와
//! 달라진다. 병합이 그 "줄 배치만 다른 단위"에 R1 줄 배치를 이식하면 고친 것이 없는데 받은 바이트와 달라졌다.
//! 고침: 편집 지도가 손대지 않은 구역은 줄 배치만 다른 단위를 이식하지 않고 O 그대로 둔다(`preserve::untouched_layout`).
//!
//! 시험 문서: testkit 문서의 줄 배치(본문·칸)를 rhwp 계산과 다르게 바꿔(줄 높이·글 높이를 키우고 bit 31을 끔) rhwp로
//! 다시 쓴 것("한/글이 쓴 줄 배치" 흉내). hwp는 rhwp 줄 배치 표지(`/RhwpLineSegTags`)를 빼서 한/글이 쓴 문서처럼 둔다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, plain};
use bitgeul_core::preserve::{merge, text_walk, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, CharProps, EditCmd, TextPos};
use bitgeul_core::testkit::{edit_fixture, table_fixture2, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

const TAGS: &str = "/RhwpLineSegTags";

/// 최상위 문단 줄 배치를 rhwp 계산과 다르게 바꾼다(줄 높이·글 높이를 키움). 칸 안 문단은 `skew_cell`.
fn skew(p: &mut Paragraph) {
    for ls in p.line_segs.iter_mut() {
        ls.line_height += 400;
        ls.text_height += 400;
        ls.tag &= !(1u32 << 31);
    }
    skew_cells(p);
}

/// 칸 안 문단 줄 배치를 rhwp 계산과 다르게 바꾼다. 줄 높이는 그대로 두고 기준선만 옮긴다: 칸 줄 높이를 바꾸면 rhwp가
/// 칸을 다시 잴 때 표 크기(표 CTRL_HEADER)까지 바뀌어 "줄 배치만 다른" 경우가 아니게 된다(그 경우는 이 고침 밖이다).
fn skew_cell(p: &mut Paragraph) {
    for ls in p.line_segs.iter_mut() {
        ls.baseline_distance += 50;
        ls.tag &= !(1u32 << 31);
    }
    skew_cells(p);
}

fn skew_cells(p: &mut Paragraph) {
    for c in p.controls.iter_mut() {
        if let Control::Table(t) = c {
            for cp in t.cells.iter_mut().flat_map(|cell| cell.paragraphs.iter_mut()) {
                skew_cell(cp);
            }
        }
    }
}

/// hwp에서 스트림 하나를 뺀다.
fn drop_stream(bytes: Vec<u8>, name: &str) -> Vec<u8> {
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes)).expect("CFB");
    if c.is_stream(name) {
        c.remove_stream(name).expect("스트림 빼기");
    }
    c.flush().expect("CFB 쓰기");
    c.into_inner().into_inner()
}

/// testkit 문서 `src`(hwp)를 줄 배치가 rhwp 계산과 다른 문서로 만든다. `hwpx`면 hwpx로 내보낸다.
fn skewed(src: &[u8], hwpx: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(src).expect("testkit 문서 열기");
    for s in core.document_mut().sections.iter_mut() {
        s.raw_stream = None;
        s.paragraphs.iter_mut().for_each(skew);
    }
    core.document_mut().extra_streams.retain(|(n, _)| n != TAGS);
    if hwpx {
        core.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        drop_stream(core.export_hwp_native().expect("hwp 내보내기"), TAGS)
    }
}

fn plain_doc(hwpx: bool) -> Vec<u8> {
    skewed(&edit_fixture(EditFixture::Plain { pages: 2 }), hwpx)
}

fn table_doc(hwpx: bool) -> Vec<u8> {
    skewed(&table_fixture2(false), hwpx)
}

fn two_sections_doc(hwpx: bool) -> Vec<u8> {
    skewed(&edit_fixture(EditFixture::TwoSections), hwpx)
}

fn open(o: &[u8], hwpx: bool) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    if hwpx {
        e.force_editable_for_test();
    }
    e
}

/// 제품 저장 길: 내보내기 → 병합 → 단위 검사 → 검증.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

fn body(section: u32, para: u32) -> TextPos {
    TextPos { section, para, offset: 0, cell: vec![] }
}

/// `table_fixture2` 문단 4(끝 표)의 칸 0 문단 0.
fn cell_pos() -> TextPos {
    TextPos { section: 0, para: 4, offset: 0, cell: vec![CellStep { control: 0, cell: 0, para: 0 }] }
}

fn insert(e: &mut DocEngine, at: TextPos, text: &str, now: u64) {
    e.apply(&[EditCmd::InsertText { at, text: text.into() }], now).expect("글 넣기");
}

fn undo(e: &mut DocEngine, now: u64) {
    e.undo(now).expect("되돌리기").expect("되돌릴 것");
}

/// 저장본을 다시 열어 문단 글을 모두 이은 것.
fn saved_text(out: &[u8]) -> String {
    let e = DocEngine::open(out).expect("저장본 열기");
    text_walk(e.core_for_test()).concat()
}

/// 구역 `k`의 풀린 바이트(hwp: 레코드 스트림, hwpx: 구역 XML).
fn section_bytes(b: &[u8], hwpx: bool, k: usize) -> Vec<u8> {
    if hwpx {
        let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
        let name = format!("Contents/section{k}.xml");
        let mut f = z.by_name(&name).expect("구역 항목");
        let mut v = Vec::new();
        f.read_to_end(&mut v).expect("읽기");
        v
    } else {
        let s = cfb_streams(b).expect("CFB");
        plain(&s, &format!("/BodyText/Section{k}"), compressed(&s).unwrap()).expect("구역")
    }
}

/// 시험 문서가 정말 그 경우인지: 넣고 되돌린 모형을 rhwp로 내보내면 받은 구역과 달라진다(줄 배치를 다시 잼).
#[test]
fn fixture_layout_differs_from_rhwp() {
    for hwpx in [false, true] {
        let o = plain_doc(hwpx);
        if !hwpx {
            assert!(!cfb_streams(&o).unwrap().contains_key(TAGS), "표지 없음(한/글이 쓴 문서처럼)");
        }
        let mut e = open(&o, hwpx);
        assert_eq!(save(&mut e), o, "hwpx {hwpx}: 고치지 않고 저장");
        insert(&mut e, body(0, 0), "가", 10_000);
        undo(&mut e, 20_000);
        let snap = e.export_for_save().unwrap();
        assert_ne!(section_bytes(&snap.r1, hwpx, 0), section_bytes(&o, hwpx, 0), "hwpx {hwpx}: R1 줄 배치가 달라야 시험이 뜻이 있다");
        assert!(!snap.journal.is_touched(), "되돌린 뒤 지도는 손대지 않은 상태");
    }
}

#[test]
fn body_insert_undo_save_is_received_bytes() {
    for hwpx in [false, true] {
        let o = plain_doc(hwpx);
        let mut e = open(&o, hwpx);
        insert(&mut e, body(0, 0), "가", 10_000);
        undo(&mut e, 20_000);
        assert!(save(&mut e) == o, "hwpx {hwpx}: 본문 넣고 되돌린 뒤 저장");
        // 여러 문단에 걸쳐 넣고(묶음 둘) 모두 되돌려도 같다.
        insert(&mut e, body(0, 3), "나다", 30_000);
        insert(&mut e, body(0, 12), "라", 60_000);
        undo(&mut e, 70_000);
        undo(&mut e, 80_000);
        assert!(save(&mut e) == o, "hwpx {hwpx}: 두 번 넣고 모두 되돌린 뒤 저장");
    }
}

#[test]
fn cell_insert_undo_save_is_received_bytes() {
    for hwpx in [false, true] {
        let o = table_doc(hwpx);
        let mut e = open(&o, hwpx);
        insert(&mut e, cell_pos(), "가", 10_000);
        undo(&mut e, 20_000);
        assert!(save(&mut e) == o, "hwpx {hwpx}: 칸 넣고 되돌린 뒤 저장");
        insert(&mut e, body(0, 1), "가", 30_000);
        undo(&mut e, 40_000);
        assert!(save(&mut e) == o, "hwpx {hwpx}: 표 문서 본문 넣고 되돌린 뒤 저장");
    }
}

#[test]
fn redo_after_undo_saves_the_edit() {
    for hwpx in [false, true] {
        for (o, at) in [(plain_doc(hwpx), body(0, 0)), (table_doc(hwpx), cell_pos())] {
            let mut e = open(&o, hwpx);
            insert(&mut e, at.clone(), "넣은글", 10_000);
            undo(&mut e, 20_000);
            e.redo(30_000).expect("다시 하기").expect("다시 할 것");
            let out = save(&mut e);
            assert!(out != o, "hwpx {hwpx} {at:?}: 다시 한 뒤 저장은 받은 바이트와 다르다");
            assert!(saved_text(&out).contains("넣은글"), "hwpx {hwpx} {at:?}: 넣은 글이 들어 있다");
        }
    }
}

#[test]
fn undone_section_stays_received_while_other_section_is_edited() {
    for hwpx in [false, true] {
        let o = two_sections_doc(hwpx);
        let mut e = open(&o, hwpx);
        assert_eq!(e.core_for_test().document().sections.len(), 2, "구역 둘");
        insert(&mut e, body(0, 0), "가", 10_000);
        undo(&mut e, 20_000);
        insert(&mut e, body(1, 0), "둘째구역고침", 30_000);
        let out = save(&mut e);
        assert!(section_bytes(&out, hwpx, 0) == section_bytes(&o, hwpx, 0), "hwpx {hwpx}: 구역 0은 받은 그대로");
        assert!(section_bytes(&out, hwpx, 1) != section_bytes(&o, hwpx, 1), "hwpx {hwpx}: 구역 1은 고침");
        assert!(saved_text(&out).contains("둘째구역고침"), "hwpx {hwpx}: 구역 1 글");
    }
}

/// 한 구역 안에서 문단 A를 넣고 되돌린 뒤 뒤쪽 문단 B를 고친다: 그 구역은 손댄 구역이라 예전처럼 이식한다
/// (바이트 약속은 없다). 저장이 검증을 통과하고 B 글이 들어 있다.
#[test]
fn same_section_undo_then_edit_later_paragraph_verifies() {
    for hwpx in [false, true] {
        let o = plain_doc(hwpx);
        let mut e = open(&o, hwpx);
        insert(&mut e, body(0, 0), "가", 10_000);
        undo(&mut e, 20_000);
        insert(&mut e, body(0, 15), "뒤문단고침", 30_000);
        let out = save(&mut e);
        assert!(saved_text(&out).contains("뒤문단고침"), "hwpx {hwpx}: B 글");
    }
}

fn bold() -> CharProps {
    CharProps { bold: Some(true), ..CharProps::default() }
}

fn format_chars(e: &mut DocEngine, at: TextPos, len: u32, now: u64) {
    let mut end = at.clone();
    end.offset = len;
    e.apply(&[EditCmd::FormatChars { start: at, end, props: bold() }], now).expect("굵게");
}

/// 모양 고침(굵게)을 본문·칸에 입히고 되돌린 뒤 저장.
#[test]
fn format_undo_save_is_received_bytes() {
    for hwpx in [false, true] {
        let o = plain_doc(hwpx);
        let mut e = open(&o, hwpx);
        format_chars(&mut e, body(0, 2), 2, 10_000);
        undo(&mut e, 20_000);
        assert!(save(&mut e) == o, "hwpx {hwpx}: 본문 굵게 되돌린 뒤 저장");
        let o = table_doc(hwpx);
        let mut e = open(&o, hwpx);
        format_chars(&mut e, cell_pos(), 2, 10_000);
        undo(&mut e, 20_000);
        assert!(save(&mut e) == o, "hwpx {hwpx}: 칸 굵게 되돌린 뒤 저장");
    }
}

/// 손대지 않은 구역에서 R1이 줄 배치 말고도 다르면 예전 갈래 그대로(열린 단위는 R1을 쓴다). 지도를 거치지 않고 모형을
/// 바로 고쳐(시험 고리) 흉내 낸다: 이 규칙이 그 갈래를 받아 주지(O로 두지) 않는다.
#[test]
fn untouched_section_with_non_layout_change_is_not_kept() {
    for hwpx in [false, true] {
        let o = plain_doc(hwpx);
        let mut e = open(&o, hwpx);
        e.ensure_base_for_test().expect("기준");
        e.core_mut_for_test().insert_text_native(0, 0, 0, "몰래").expect("모형 고치기");
        let snap = e.export_for_save().unwrap();
        assert!(!snap.journal.is_touched());
        let (out, rep) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
        assert!(out != o, "hwpx {hwpx}: 줄 배치 말고도 다른 단위는 O로 두지 않는다");
        assert!(rep.rewritten >= 1, "hwpx {hwpx}: R1 단위를 씀");
        assert_eq!(rep.grafted, 0, "hwpx {hwpx}: 손대지 않은 구역은 이식하지 않는다");
    }
}
