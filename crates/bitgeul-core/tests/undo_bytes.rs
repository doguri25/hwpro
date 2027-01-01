//! 넣고 되돌린 뒤 저장하면 받은 바이트(손대지 않은 구역은 줄 배치도 받은 그대로).
//! `cargo test -p bitgeul-core --all-features --test undo_bytes`
//!
//! rhwp는 고친 문단의 줄 배치를 다시 재고, 글이 돌아와도 다시 잰 줄 배치를 모형에 남긴다. 그래서 받은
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
use bitgeul_core::protocol::{CellStep, CharProps, EditCmd, TableRef, TextPos};
use bitgeul_core::testkit::{edit_fixture, short_tables, table_fixture2, EditFixture};
use rhwp::model::control::{Bookmark, Control};
use rhwp::model::paragraph::{MarkpenMark, Paragraph, RangeTag};
use rhwp::model::shape::{TextWrap, VertRelTo};
use rhwp::model::table::TablePageBreak;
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
    skewed_by(src, hwpx, skew)
}

fn skewed_by(src: &[u8], hwpx: bool, skew: fn(&mut Paragraph)) -> Vec<u8> {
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

/// 문단과 칸의 줄 높이를 rhwp 계산과 다르게 바꾼다.
fn tall(p: &mut Paragraph) {
    for ls in p.line_segs.iter_mut() {
        ls.line_height += 400;
        ls.text_height += 400;
        ls.tag &= !(1u32 << 31);
    }
    for c in p.controls.iter_mut() {
        if let Control::Table(t) = c {
            t.cells.iter_mut().flat_map(|cell| cell.paragraphs.iter_mut()).for_each(tall);
        }
    }
}

/// 칸의 줄 높이까지 rhwp 계산과 다르다: 칸의 글을 고치면 rhwp가 표의 크기를 다시 잰다.
fn tall_table_doc(hwpx: bool) -> Vec<u8> {
    skewed_by(&table_fixture2(false), hwpx, tall)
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

/// 시험 문서가 정말 그 경우인지: rhwp로 글을 넣었다 지우면 글은 그대로인데 다시 잰 줄 배치가 남아, 내보낸 구역이 받은 것과 다르다. 그래도 저장본은 받은
/// 바이트다. 앱의 되돌리기는 줄 배치까지 받은 대로 놓는다.
#[test]
fn fixture_layout_differs_from_rhwp() {
    for hwpx in [false, true] {
        let o = plain_doc(hwpx);
        if !hwpx {
            assert!(!cfb_streams(&o).unwrap().contains_key(TAGS), "표지 없음(한/글이 쓴 문서처럼)");
        }
        let mut e = open(&o, hwpx);
        assert_eq!(save(&mut e), o, "hwpx {hwpx}: 고치지 않고 저장");
        e.ensure_base_for_test().expect("기준");
        let core = e.core_mut_for_test();
        core.insert_text_native(0, 0, 0, "가").expect("모형 고치기");
        core.delete_text_native(0, 0, 0, 1).expect("모형 도로 놓기");
        let snap = e.export_for_save().unwrap();
        assert_ne!(section_bytes(&snap.r1, hwpx, 0), section_bytes(&o, hwpx, 0), "hwpx {hwpx}: R1 줄 배치가 달라야 시험이 뜻이 있다");
        assert!(!snap.journal.is_touched(), "지도는 손대지 않은 상태");
        assert!(save(&mut e) == o, "hwpx {hwpx}: 줄 배치만 달라진 저장본");

        let mut e = open(&o, hwpx);
        insert(&mut e, body(0, 0), "가", 10_000);
        undo(&mut e, 20_000);
        let snap = e.export_for_save().unwrap();
        assert!(section_bytes(&snap.r1, hwpx, 0) == section_bytes(&o, hwpx, 0), "hwpx {hwpx}: 되돌린 줄 배치");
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

/// 모두 바꾸기는 표 여럿의 칸을 한 번에 고친다. 되돌리면 rhwp가 다시 잰 표의 크기도 남지 않는다.
#[test]
fn replace_all_undo_save_is_received_bytes() {
    for hwpx in [false, true] {
        let o = tall_table_doc(hwpx);
        // 표 하나의 칸 한 곳, 표 여럿, 본문까지.
        for (what, only) in [("한 곳", Some(1)), ("모두", None)] {
            let mut e = open(&o, hwpx);
            let found = e.find("0").expect("찾기").matches;
            let cells: Vec<_> = found.iter().filter(|m| !m.locked && !m.start.cell.is_empty()).take(only.unwrap_or(usize::MAX)).collect();
            assert!(!cells.is_empty() && (only.is_some() || cells[0].start.para != cells[cells.len() - 1].start.para), "표 여럿에 있다");
            let cmds: Vec<EditCmd> = cells
                .iter()
                .rev()
                .map(|m| EditCmd::ReplaceRange { start: m.start.clone(), end: m.end.clone(), text: "빛글".into(), expect: m.text.clone() })
                .collect();
            for round in 0..2u64 {
                if round == 0 {
                    e.apply(&cmds, 10_000).expect("바꾸기");
                } else {
                    e.redo(30_000).expect("다시 하기").expect("다시 할 것");
                }
                assert!(save(&mut e) != o, "hwpx {hwpx} {what}: 바꿨다");
                undo(&mut e, 20_000 + 20_000 * round);
                assert!(!e.journal().is_touched());
                assert!(save(&mut e) == o, "hwpx {hwpx} {what} {round}: 되돌린 저장본");
                assert_eq!(e.find("0").expect("찾기").matches, found, "hwpx {hwpx} {what} {round}: 찾은 곳");
            }
        }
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

// ── 지우고 합친 것을 되돌리면 빈 줄의 글자 모양도 돌아온다 ──
// 공문은 글자 크기를 줄인 빈 줄로 간격을 맞춘다. 빈 줄에는 글이 없어 "글과 글자 모양 구간"만 적어 두면 되돌린 빈 줄이 앞 문단의
// 글자 모양을 물려받았다. 문단 끝(글 뒤)에만 따로 있는 글자 모양도 같다.

/// 문단들을 글과 글자 모양(글 자리마다의 id, 마지막은 문단 끝)으로 다시 채운다.
fn fill(paras: &mut [Paragraph], rows: &[(&str, &[u32])]) {
    for (p, (text, ids)) in paras.iter_mut().zip(rows) {
        assert_eq!(ids.len(), text.chars().count() + 1, "글자마다 하나와 문단 끝 하나");
        assert!(p.controls.is_empty(), "시험 문단에는 컨트롤이 없다");
        p.text = (*text).into();
        p.char_offsets = (0..text.chars().count() as u32).collect();
        p.char_count = ids.len() as u32;
        p.has_para_text = !text.is_empty(); // 한/글은 빈 문단에 글 레코드를 두지 않는다
        p.char_shapes.clear();
        for (k, id) in ids.iter().enumerate() {
            if p.char_shapes.last().is_none_or(|r| r.char_shape_id != *id) {
                p.char_shapes.push(rhwp::model::paragraph::CharShapeRef { start_pos: k as u32, char_shape_id: *id });
            }
        }
    }
}

/// 빈 줄과 문단 끝의 글자 모양이 이웃과 다른 문서. 본문은 문단 1~5, 칸은 문단 1(표)의 칸 3.
const ROWS: [(&str, &[u32]); 5] = [("가나", &[0, 0, 0]), ("", &[2]), ("다라", &[1, 1, 2]), ("", &[1]), ("마", &[0, 0])];

fn spaced_doc(cell: bool, hwpx: bool) -> Vec<u8> {
    let src = edit_fixture(if cell { EditFixture::Table } else { EditFixture::Plain { pages: 1 } });
    let mut core = DocumentCore::from_bytes(&src).expect("testkit 문서 열기");
    let doc = core.document_mut();
    let base = doc.doc_info.char_shapes[0].clone();
    doc.doc_info.char_shapes.truncate(1);
    for size in [500, 300] {
        doc.doc_info.char_shapes.push(rhwp::model::style::CharShape { base_size: size, raw_data: None, ..base.clone() });
    }
    doc.doc_info.raw_stream = None;
    let s = &mut doc.sections[0];
    s.raw_stream = None;
    if cell {
        let Control::Table(t) = &mut s.paragraphs[1].controls[0] else { panic!("표") };
        let paras = &mut t.cells[3].paragraphs;
        let one = Paragraph { controls: vec![], ..paras[0].clone() };
        *paras = vec![one; ROWS.len()];
        fill(paras, &ROWS);
    } else {
        fill(&mut s.paragraphs[1..=ROWS.len()], &ROWS);
    }
    if hwpx {
        core.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        core.export_hwp_native().expect("hwp 내보내기")
    }
}

fn spaced_paras(core: &DocumentCore, cell: bool) -> &[Paragraph] {
    let paras = &core.document().sections[0].paragraphs;
    if !cell {
        return &paras[1..=ROWS.len()];
    }
    let Control::Table(t) = &paras[1].controls[0] else { panic!("표") };
    &t.cells[3].paragraphs
}

/// 문단마다 글과 글자 모양 구간(자리, 글자 크기).
fn looks(core: &DocumentCore, cell: bool) -> Vec<(String, Vec<(u32, i32)>)> {
    let shapes = &core.document().doc_info.char_shapes;
    spaced_paras(core, cell)
        .iter()
        .map(|p| (p.text.clone(), p.char_shapes.iter().map(|r| (r.start_pos, shapes[r.char_shape_id as usize].base_size)).collect()))
        .collect()
}

#[test]
fn undone_delete_and_join_bring_back_the_look_of_empty_lines() {
    for (cell, hwpx) in [(false, false), (false, true), (true, false), (true, true)] {
        let o = spaced_doc(cell, hwpx);
        let at = |row: u32, offset: u32| match cell {
            true => TextPos { offset, cell: vec![CellStep { control: 0, cell: 3, para: row }], ..body(0, 1) },
            false => TextPos { offset, ..body(0, 1 + row) },
        };
        let del = |a: (u32, u32), b: (u32, u32)| EditCmd::DeleteRange { from: at(a.0, a.1), to: at(b.0, b.1) };
        let join = |row: u32| EditCmd::JoinWithPrevious { at: at(row, 0) };
        let cases = [
            ("빈 줄을 앞에 합침", vec![join(1)]),
            ("빈 줄에 뒤 문단을 합침", vec![join(2)]),
            ("잇달아 합침", vec![join(1), join(1), join(1)]),
            ("빈 줄을 낀 지우기", vec![del((0, 1), (2, 1))]),
            ("빈 줄 둘을 낀 지우기", vec![del((0, 0), (4, 1))]),
            ("빈 줄에서 시작", vec![del((1, 0), (2, 2))]),
            ("빈 줄에서 끝남", vec![del((0, 2), (3, 0))]),
            ("문단 글 전체", vec![del((2, 0), (2, 2))]),
            ("문단 끝 글자", vec![del((2, 1), (2, 2))]),
            ("글 바꾸기", vec![EditCmd::ReplaceRange { start: at(2, 0), end: at(2, 2), text: "바사아".into(), expect: "다라".into() }]),
            ("빈 줄에 글 넣기", vec![EditCmd::InsertText { at: at(1, 0), text: "바".into() }]),
            ("빈 줄 나누기", vec![EditCmd::SplitParagraph { at: at(3, 0) }]),
        ];
        let mut e = open(&o, hwpx);
        let before = looks(e.core_for_test(), cell);
        assert_eq!(before.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ROWS.map(|r| r.0));
        assert_eq!(before[1].1, [(0, 300)], "빈 줄의 글자 크기");
        for (k, (name, cmds)) in cases.into_iter().enumerate() {
            let why = format!("칸 {cell}, hwpx {hwpx}, {name}");
            let now = 100_000 * (k as u64 + 1);
            e.apply(&cmds, now).unwrap_or_else(|x| panic!("{why}: {x:?}"));
            undo(&mut e, now + 10_000);
            assert_eq!(looks(e.core_for_test(), cell), before, "{why}: 되돌린 뒤");
            e.redo(now + 20_000).expect("다시 하기").expect("다시 할 것");
            undo(&mut e, now + 30_000);
            assert_eq!(looks(e.core_for_test(), cell), before, "{why}: 다시 하고 되돌린 뒤");
            // 칸은 시험 문서의 표 높이가 내용과 맞지 않아 rhwp가 표 크기를 다시 잰다(머리 주석의 고침 밖 경우).
            assert!(cell || save(&mut e) == o, "{why}: 되돌린 뒤 저장은 받은 바이트");
        }
        // 다른 곳을 고치고 저장해도 빈 줄은 받은 모양이다.
        insert(&mut e, body(0, 0), "가", 9_000_000);
        let out = save(&mut e);
        assert_eq!(looks(DocEngine::open(&out).expect("저장본 열기").core_for_test(), cell), before, "칸 {cell}, hwpx {hwpx}: 다른 곳을 고친 저장본");
    }
}

// ── 글이 아닌 것도 지킨다: 빈칸 표기, 형광펜, 탭 정보, 옮겨지지 않는 개체 ──

/// 한/글의 제어 문자로 저장하는 표시 비트: 숨은 하이픈(U+00AD), 묶음 빈칸(U+00A0), 고정폭 빈칸(U+2007).
const HYPHEN: u32 = 1 << 24;
const BOUND: u32 = 1 << 30;
const FIGURE: u32 = 1 << 31;

/// [`spaced_doc`]의 문단들을 `change`로 고쳐 다시 쓴 문서.
fn changed_doc(cell: bool, hwpx: bool, change: impl FnOnce(&mut [Paragraph])) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&spaced_doc(cell, false)).expect("열기");
    let s = &mut core.document_mut().sections[0];
    s.raw_stream = None;
    if cell {
        let Control::Table(t) = &mut s.paragraphs[1].controls[0] else { panic!("표") };
        change(&mut t.cells[3].paragraphs);
    } else {
        change(&mut s.paragraphs[1..=ROWS.len()]);
    }
    if hwpx {
        core.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        core.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 문단들의 글. 제어 문자로 저장할 고정폭 빈칸은 `_`, 묶음 빈칸은 `~`, 숨은 하이픈은 `-`로, 보통 글자로 저장할 것은 `2`, `0`, `=`로 적는다.
fn blanks(core: &DocumentCore, cell: bool, count: usize) -> Vec<String> {
    let paras = &core.document().sections[0].paragraphs;
    let paras = match &paras[1].controls.first() {
        Some(Control::Table(t)) if cell => &t.cells[3].paragraphs[..count],
        _ => &paras[1..1 + count],
    };
    let one = |p: &Paragraph, i: usize, c: char| match c {
        '\u{2007}' if p.control_mask & FIGURE != 0 && !p.literal_figure_spaces.contains(&i) => '_',
        '\u{2007}' => '2',
        '\u{A0}' if p.nb_space_is_control_at(i) => '~',
        '\u{A0}' => '0',
        '\u{AD}' if p.control_mask & HYPHEN != 0 => '-',
        '\u{AD}' => '=',
        c => c,
    };
    paras.iter().map(|p| p.text.chars().enumerate().map(|(i, c)| one(p, i, c)).collect()).collect()
}

/// 고정폭 빈칸과 숨은 하이픈은 두 가지로 적혀 있다(한/글의 제어 문자, 보통 글자). rhwp는 문단을 나누고 합칠 때 어느 꼴인지를 잊어
/// Enter만 쳐도 그 문단의 것이 모두 보통 글자로 저장됐다.
#[test]
fn split_and_join_keep_how_blanks_are_written() {
    for (cell, hwpx) in [(false, false), (false, true), (true, false), (true, true)] {
        let o = changed_doc(cell, hwpx, |paras| {
            fill(paras, &[("가\u{2007}나\u{AD}다", &[0; 6]), ("\u{2007}라\u{A0}", &[0; 4]), ("마\u{AD}바", &[0; 4])]);
            paras[0].control_mask |= FIGURE | HYPHEN;
            paras[1].control_mask |= FIGURE | BOUND;
        });
        let at = |row: u32, offset: u32| match cell {
            true => TextPos { offset, cell: vec![CellStep { control: 0, cell: 3, para: row }], ..body(0, 1) },
            false => TextPos { offset, ..body(0, 1 + row) },
        };
        let split = |row, offset| EditCmd::SplitParagraph { at: at(row, offset) };
        let join = |row| EditCmd::JoinWithPrevious { at: at(row, 0) };
        let before = ["가_나-다", "_라~", "마=바"];
        let mut cases: Vec<(&str, Vec<EditCmd>, Vec<&str>)> = vec![
            ("가운데서 나누기", vec![split(0, 2)], vec!["가_", "나-다", "_라~", "마=바"]),
            ("처음에서 나누기", vec![split(1, 0)], vec!["가_나-다", "", "_라~", "마=바"]),
            ("나누고 합치기", vec![split(0, 3), join(1)], before.to_vec()),
            ("합치기", vec![join(1)], vec!["가_나-다_라~", "마=바"]),
            // 한 문단의 숨은 하이픈은 한 꼴뿐이다. 섞이면 보통 글자로 둔다.
            ("하이픈의 꼴이 다른 문단을 합침", vec![join(1), join(1)], vec!["가_나=다_라~마=바"]),
            ("걸쳐 지우기", vec![EditCmd::DeleteRange { from: at(0, 2), to: at(1, 1) }], vec!["가_라~", "마=바"]),
            ("바꾸기", vec![EditCmd::ReplaceRange { start: at(0, 2), end: at(0, 3), text: "아".into(), expect: "나".into() }], vec!["가_아-다", "_라~", "마=바"]),
        ];
        if !cell {
            cases.push(("쪽 나누기", vec![EditCmd::PageBreak { at: at(0, 2), on: true }], vec!["가_", "나-다", "_라~", "마=바"]));
        }
        let mut e = open(&o, hwpx);
        assert_eq!(blanks(e.core_for_test(), cell, 3), before, "칸 {cell}, hwpx {hwpx}: 연 문서");
        for (k, (name, cmds, want)) in cases.into_iter().enumerate() {
            let why = format!("칸 {cell}, hwpx {hwpx}, {name}");
            let now = 100_000 * (k as u64 + 1);
            e.apply(&cmds, now).unwrap_or_else(|x| panic!("{why}: {x:?}"));
            assert_eq!(blanks(e.core_for_test(), cell, want.len()), want, "{why}");
            let saved = DocEngine::open(&save(&mut e)).expect("저장본 열기");
            assert_eq!(blanks(saved.core_for_test(), cell, want.len()), want, "{why}: 저장본");
            undo(&mut e, now + 10_000);
            assert_eq!(blanks(e.core_for_test(), cell, 3), before, "{why}: 되돌린 뒤");
            e.redo(now + 20_000).expect("다시 하기").expect("다시 할 것");
            assert_eq!(blanks(e.core_for_test(), cell, want.len()), want, "{why}: 다시 한 뒤");
            undo(&mut e, now + 30_000);
            assert!(cell || save(&mut e) == o, "{why}: 되돌린 뒤 저장은 받은 바이트");
        }
    }
}

/// 되돌리면 형광펜(hwp 영역 표지, hwpx 표지), 탭의 채움 정보, 책갈피가 제자리에 있다.
#[test]
fn undo_brings_back_highlights_tabs_and_bookmarks() {
    for (cell, hwpx) in [(false, false), (false, true), (true, false), (true, true)] {
        let o = changed_doc(cell, hwpx, |paras| {
            fill(paras, &[("가나다", &[0; 4]), ("", &[2]), ("라\t마", &[1; 4]), ("", &[1]), ("바사", &[0; 3])]);
            if hwpx {
                let pen = |char_idx, color: Option<&str>| MarkpenMark { char_idx, color: color.map(Into::into), utf16_pos: None };
                paras[0].markpen_marks = vec![pen(1, Some("#FFFF00")), pen(3, None)];
            } else {
                paras[0].range_tags = vec![RangeTag { start: 1, end: 3, tag: 0x0200_FFFF }];
            }
            let tab = &mut paras[2];
            (tab.char_offsets, tab.char_count) = (vec![0, 1, 9], 11);
            tab.tab_extended = vec![[4000, 0, 3, 0, 0, 0, 9]];
            let mark = &mut paras[4];
            (mark.char_offsets, mark.char_count) = (vec![8, 9], 11);
            mark.controls = vec![Control::Bookmark(Bookmark { name: "여기".into() })];
            mark.ctrl_data_records = vec![None];
        });
        let at = |row: u32, offset: u32| match cell {
            true => TextPos { offset, cell: vec![CellStep { control: 0, cell: 3, para: row }], ..body(0, 1) },
            false => TextPos { offset, ..body(0, 1 + row) },
        };
        let del = |a: (u32, u32), b: (u32, u32)| EditCmd::DeleteRange { from: at(a.0, a.1), to: at(b.0, b.1) };
        let sides = |core: &DocumentCore| -> Vec<String> {
            let one = |p: &Paragraph| format!("{} {:?} {:?} {:?} {}", p.text, p.range_tags, p.markpen_marks, p.tab_extended, p.controls.len());
            spaced_paras(core, cell).iter().map(one).collect()
        };
        let mut e = open(&o, hwpx);
        let before = sides(e.core_for_test());
        assert!(before[0].contains("start: 1") || before[0].contains("color"), "칸 {cell}, hwpx {hwpx}: 형광펜 {}", before[0]);
        assert!(before[2].contains("4000") && before[4].ends_with(" 1"), "칸 {cell}, hwpx {hwpx}: 탭과 책갈피 {before:?}");
        let cases = [
            ("형광펜 가운데서 나누기", EditCmd::SplitParagraph { at: at(0, 2) }),
            ("형광펜을 걸쳐 지우기", del((0, 2), (2, 0))),
            ("형광펜 글자 지우기", del((0, 1), (0, 2))),
            ("탭 지우기", del((2, 1), (2, 2))),
            ("탭 바꾸기", EditCmd::ReplaceRange { start: at(2, 0), end: at(2, 3), text: "아".into(), expect: "라\t마".into() }),
            ("빈 줄에 책갈피 문단을 합침", EditCmd::JoinWithPrevious { at: at(4, 0) }),
            ("빈 줄 지우기", del((3, 0), (4, 0))),
            ("책갈피까지 지우기", del((2, 1), (4, 1))),
        ];
        for (k, (name, cmd)) in cases.into_iter().enumerate() {
            let why = format!("칸 {cell}, hwpx {hwpx}, {name}");
            let now = 100_000 * (k as u64 + 1);
            e.apply(&[cmd], now).unwrap_or_else(|x| panic!("{why}: {x:?}"));
            undo(&mut e, now + 10_000);
            assert_eq!(sides(e.core_for_test()), before, "{why}: 되돌린 뒤");
            assert!(cell || save(&mut e) == o, "{why}: 되돌린 뒤 저장은 받은 바이트");
        }
    }
}

/// 칸(문단 1의 표, 칸 3)의 첫 문단을 고쳤다 되돌려 저장한 것.
fn settled(o: &[u8], hwpx: bool) -> Vec<u8> {
    let mut e = open(o, hwpx);
    insert(&mut e, TextPos { offset: 1, cell: vec![CellStep { control: 0, cell: 3, para: 0 }], ..body(0, 1) }, "하", 0);
    undo(&mut e, 10_000);
    save(&mut e)
}

/// 셋째 문단이 너비를 적은 오른쪽 탭을 품은("제목\t12") 본문(문단 1부터)이나 칸 3의 문단 다섯.
fn right_tab_doc(cell: bool, hwpx: bool) -> Vec<u8> {
    let o = changed_doc(cell, hwpx, |paras| {
        fill(paras, &[("가나다", &[0; 4]), ("", &[2]), ("제목\t12", &[1; 6]), ("", &[1]), ("바사", &[0; 3])]);
        let tab = &mut paras[2];
        (tab.char_offsets, tab.char_count) = (vec![0, 1, 2, 10, 11], 13);
        tab.tab_extended = vec![[4000, 0, 0x0203, 0, 0, 0, 9]];
    });
    // 채운 칸의 줄 자리와 표 높이를 rhwp가 잰 것으로 맞춘 것이 받은 파일이다(탭이 없는 칸 문단을 고쳤다 되돌려도 다시 재므로).
    if cell { settled(&o, hwpx) } else { o }
}

/// [`right_tab_doc`]의 문단 `row`.
fn row_at(cell: bool, row: u32, offset: u32) -> TextPos {
    match cell {
        true => TextPos { offset, cell: vec![CellStep { control: 0, cell: 3, para: row }], ..body(0, 1) },
        false => TextPos { offset, ..body(0, 1 + row) },
    }
}

/// rhwp는 글을 넣은 문단에서 오른쪽 탭의 너비를 지운다. 이어 친 글을 되돌리면 너비도 돌아온다: 저장본은 받은 바이트고, 다른 문단을 고친 뒤에도
/// 그 문단은 받은 그대로다.
#[test]
fn undone_typing_beside_a_right_tab_brings_its_width_back() {
    for (cell, hwpx) in [(false, false), (false, true), (true, false), (true, true)] {
        let o = right_tab_doc(cell, hwpx);
        let at = |row: u32, offset: u32| row_at(cell, row, offset);
        let mut e = open(&o, hwpx);
        let tabs = |core: &DocumentCore| spaced_paras(core, cell)[2].tab_extended.clone();
        let had = tabs(e.core_for_test());
        assert_eq!(had, [[4000, 0, 0x0203, 0, 0, 0, 9]], "칸 {cell}, hwpx {hwpx}: 시험 준비");
        for (k, offset) in [0, 2, 3, 5].into_iter().enumerate() {
            let (why, now) = (format!("칸 {cell}, hwpx {hwpx}, 자리 {offset}"), 100_000 * (k as u64 + 1));
            for i in 0..3 {
                insert(&mut e, at(2, offset + i), "하", now + 100 * u64::from(i));
            }
            assert_eq!(tabs(e.core_for_test())[0][..3], [0, 0, 0x0203], "{why}: rhwp가 너비를 지운다");
            undo(&mut e, now + 10_000);
            assert_eq!(tabs(e.core_for_test()), had, "{why}");
            assert!(save(&mut e) == o, "{why}: 되돌린 저장본");
        }
        insert(&mut e, at(4, 2), "하", 900_000);
        let again = DocumentCore::from_bytes(&save(&mut e)).expect("다시 열기");
        assert_eq!(tabs(&again), had, "칸 {cell}, hwpx {hwpx}: 다른 문단을 고친 뒤");
    }
}

/// 한글 조합도 같다: 확정한 글을 되돌리거나, 조합을 버리거나, 조합하던 자리를 옮기면 너비가 돌아온다.
#[test]
fn composing_beside_a_right_tab_brings_its_width_back() {
    for (cell, hwpx) in [(false, false), (false, true), (true, false), (true, true)] {
        let (o, why) = (right_tab_doc(cell, hwpx), format!("칸 {cell}, hwpx {hwpx}"));
        let at = |row: u32, offset: u32| row_at(cell, row, offset);
        let tabs = |core: &DocumentCore| spaced_paras(core, cell)[2].tab_extended.clone();
        let mut e = open(&o, hwpx);
        let had = tabs(e.core_for_test());
        let compose = |e: &mut DocEngine, at: &TextPos| {
            for t in ["ㅎ", "하", "한"] {
                e.compose(at, t).expect("조합");
            }
            assert_eq!(tabs(e.core_for_test())[0][2], 0x0203, "{why}: 탭은 그대로 있다");
        };
        for (k, offset) in [0, 3].into_iter().enumerate() {
            let now = 100_000 * (k as u64 + 1);
            for i in 0..2 {
                compose(&mut e, &at(2, offset + i));
                insert(&mut e, at(2, offset + i), "한", now + 100 * u64::from(i));
            }
            undo(&mut e, now + 10_000);
            assert_eq!(tabs(e.core_for_test()), had, "{why}: 두 음절을 확정하고 되돌린 뒤");
            assert!(save(&mut e) == o, "{why}: 되돌린 저장본");
        }
        // 버리기, 다른 문단으로 옮기기, 다른 칸이나 본문으로 옮기기.
        for to in [None, Some(at(4, 1)), Some(body(0, 0))] {
            compose(&mut e, &at(2, 3));
            match &to {
                Some(to) => compose(&mut e, to),
                None => drop(e.compose(&at(2, 3), "").expect("조합 버리기")),
            }
            assert_eq!(tabs(e.core_for_test()), had, "{why}: {to:?}");
            e.compose(to.as_ref().unwrap_or(&at(2, 3)), "").expect("조합 버리기");
            assert!(save(&mut e) == o, "{why}: {to:?} 뒤의 저장본");
        }
        compose(&mut e, &at(2, 3));
        insert(&mut e, at(4, 2), "하", 900_000);
        let again = DocumentCore::from_bytes(&save(&mut e)).expect("다시 열기");
        assert_eq!(tabs(&again), had, "{why}: 조합하다 다른 문단을 고친 뒤");
    }
}

/// 표의 높이가 칸의 글보다 낮게 적힌 문서. 칸의 글을 고쳐 다시 짠 표라는 rhwp의 표시가 하나라도 남으면 저장할 때 높이를 새로 잰 값으로 적는다.
/// 문단 2의 표에는 안쪽 표가 있다.
fn low_table_doc(hwpx: bool) -> Vec<u8> {
    short_tables(short_tables(tall_table_doc(hwpx), 4, 500, hwpx), 2, 500, hwpx)
}

/// `low_table_doc`과 같되 표의 머리까지 rhwp가 똑같이 다시 쓴다: 표의 짜임도 고칠 수 있다.
fn low_open_table_doc(hwpx: bool) -> Vec<u8> {
    fn low(p: &mut Paragraph) {
        tall(p);
        for c in &mut p.controls {
            if let Control::Table(t) = c {
                t.common.height = 500;
                t.raw_ctrl_data[16..20].copy_from_slice(&500u32.to_le_bytes());
            }
        }
    }
    skewed_by(&table_fixture2(false), hwpx, low)
}

/// 낮게 적힌 표가 든 문서에서 고칠 칸 문단들: 끝 표의 칸, 안쪽 표를 품은 칸의 첫 문단, 안쪽 표의 칸.
fn low_cells(e: &DocEngine) -> [(&'static str, TextPos); 3] {
    let Control::Table(t) = &e.core_for_test().document().sections[0].paragraphs[2].controls[0] else { panic!("표") };
    let host = t.cells.iter().position(|c| c.paragraphs.len() == 3).expect("안쪽 표를 품은 칸") as u32;
    let step = |cell, para| CellStep { control: 0, cell, para };
    let at = |cell| TextPos { section: 0, para: 2, offset: 0, cell };
    [("칸", cell_pos()), ("안쪽 표를 품은 칸", at(vec![step(host, 0)])), ("안쪽 표의 칸", at(vec![step(host, 1), step(1, 0)]))]
}

/// 모든 칸 문단의 줄 배치와 다시 쟀다는 표시들.
fn cell_lines(e: &DocEngine) -> Vec<String> {
    fn frame(p: &Paragraph) -> String {
        let marks = (p.layout_object_projection, p.layout_float_band, p.stored_text_partition_dirty, p.cell_format_vpos_dirty, p.cell_vpos_reset, p.stored_flow_shifted, p.cell_lines_edited);
        format!("{:?} {:?} {:?} {marks:?}", p.line_segs, p.layout_space_metrics, p.source_line_seg_vertical_pos)
    }
    fn walk(paras: &[Paragraph], out: &mut Vec<String>) {
        for p in paras {
            for c in &p.controls {
                let Control::Table(t) = c else { continue };
                for cell in &t.cells {
                    out.extend(cell.paragraphs.iter().map(frame));
                    walk(&cell.paragraphs, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    e.core_for_test().document().sections.iter().for_each(|s| walk(&s.paragraphs, &mut out));
    out
}

/// 칸의 글을 고쳤다가 되돌리거나 치던 글을 거두면, 표에 아무 자취도 남지 않아 저장본이 받은 바이트와 같다.
#[test]
fn undone_cell_text_leaves_no_trace_on_the_table() {
    let long = "칸을 넘쳐 여러 줄이 되는 긴 글 ".repeat(8);
    let mut wrong = Vec::new();
    for hwpx in [false, true] {
        let o = low_table_doc(hwpx);
        for (place, at) in low_cells(&open(&o, hwpx)) {
            let put = |text: &str| EditCmd::InsertText { at: at.clone(), text: text.into() };
            let end = |k: u32| TextPos { offset: k, ..at.clone() };
            let next = |k: u32| {
                let mut next = at.clone();
                next.cell.last_mut().unwrap().para += k;
                next
            };
            let split = EditCmd::SplitParagraph { at: end(1) };
            let cut = |from: u32, to: u32| EditCmd::DeleteRange { from: end(from), to: end(to) };
            let ways: [(&str, Vec<Vec<EditCmd>>); 7] = [
                ("한 글자", vec![vec![put("가")]]),
                ("긴 글", vec![vec![put(&long)]]),
                ("글자마다", vec![vec![put("가")], vec![put("나")], vec![put(&long)]]),
                ("지우기", vec![vec![cut(0, 1)]]),
                ("모두 지우기", vec![vec![cut(0, 3)]]),
                ("나누기", vec![vec![split.clone()], vec![EditCmd::InsertText { at: next(1), text: long.clone() }]]),
                ("나누고 합치기", vec![vec![split], vec![EditCmd::JoinWithPrevious { at: next(1) }]]),
            ];
            for (name, steps) in &ways {
                let mut e = open(&o, hwpx);
                let was = cell_lines(&e);
                for (i, cmds) in steps.iter().enumerate() {
                    e.apply(cmds, i as u64 * 10_000).unwrap_or_else(|err| panic!("{place} {name}: {err:?}"));
                }
                steps.iter().for_each(|_| undo(&mut e, 100_000));
                let same = (cell_lines(&e) == was, save(&mut e) == o);
                steps.iter().for_each(|_| drop(e.redo(200_000).expect("다시 하기").expect("다시 할 것")));
                steps.iter().for_each(|_| undo(&mut e, 300_000));
                let again = (cell_lines(&e) == was, save(&mut e) == o);
                if (same, again) != ((true, true), (true, true)) {
                    wrong.push(format!("hwpx={hwpx} {place} {name}: (줄, 저장본) 되돌린 뒤 {same:?}, 다시 하고 되돌린 뒤 {again:?}"));
                }
            }
            for (name, texts, commit) in [("조합하다 말기", ["ㅎ", "하", ""], false), ("긴 조합을 말기", ["ㅎ", &long, ""], false), ("조합을 굳히고 되돌리기", ["ㅎ", "하", "한"], true)] {
                let mut e = open(&o, hwpx);
                let was = cell_lines(&e);
                texts.iter().for_each(|t| drop(e.compose(&at, t).expect("조합")));
                if commit {
                    e.apply(&[put("한")], 0).expect("굳히기");
                    undo(&mut e, 100_000);
                }
                let same = (cell_lines(&e) == was, save(&mut e) == o);
                if same != (true, true) {
                    wrong.push(format!("hwpx={hwpx} {place} {name}: (줄, 저장본) {same:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 문단이 아주 많은 칸도 같다: 고친 문단에서 먼 문단은 밀린 만큼 돌아온다.
#[test]
fn undone_cell_text_brings_far_lines_back() {
    const ROWS: u32 = 200;
    fn many(p: &mut Paragraph) {
        tall(p);
        for c in &mut p.controls {
            let Control::Table(t) = c else { continue };
            let row = t.cells[0].paragraphs[0].clone();
            let high = row.line_segs.iter().map(|l| l.line_height + l.line_spacing).sum::<i32>();
            t.cells[0].paragraphs = (0..ROWS as i32)
                .map(|k| {
                    let mut p = row.clone();
                    p.line_segs.iter_mut().for_each(|l| l.vertical_pos += k * high);
                    p
                })
                .collect();
        }
    }
    let long = "칸을 넘쳐 여러 줄이 되는 긴 글 ".repeat(8);
    let mut wrong = Vec::new();
    for hwpx in [false, true] {
        let o = skewed_by(&table_fixture2(false), hwpx, many);
        let at = |para: u32| TextPos { cell: vec![CellStep { control: 0, cell: 0, para }], ..cell_pos() };
        let put = |para| vec![EditCmd::InsertText { at: at(para), text: long.clone() }];
        let join = |para| vec![EditCmd::JoinWithPrevious { at: at(para) }];
        let ways = [("첫 문단", put(0)), ("가운데", put(100)), ("끝 문단", put(ROWS - 1)), ("앞에 합치기", join(120)), ("여러 문단 지우기", vec![EditCmd::DeleteRange { from: at(60), to: at(90) }])];
        for (name, cmds) in ways {
            let mut e = open(&o, hwpx);
            let was = cell_lines(&e);
            e.apply(&cmds, 0).unwrap_or_else(|err| panic!("{name}: {err:?}"));
            undo(&mut e, 100_000);
            let now = cell_lines(&e);
            let far: Vec<usize> = (0..was.len()).filter(|k| was[*k] != now[*k]).collect();
            let same = save(&mut e) == o;
            if !far.is_empty() || !same {
                wrong.push(format!("hwpx={hwpx} {name}: 줄이 다른 칸 문단 {}개 {:?}, 저장본 {same}", far.len(), &far[..far.len().min(8)]));
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 앞서 한 다른 고침은 그대로 두고 칸의 글만 되돌리면 저장본은 앞의 고침만 한 것과 같다. 앞의 고침이 같은 표의 글이면 그 글에 맞춰 잰 높이가
/// 남는다.
#[test]
fn undone_cell_text_keeps_what_was_done_before_it() {
    let long = "칸을 넘쳐 여러 줄이 되는 긴 글 ".repeat(8);
    let mut wrong = Vec::new();
    for hwpx in [false, true] {
        let o = low_open_table_doc(hwpx);
        for (place, at) in low_cells(&open(&o, hwpx)) {
            let put = |at: &TextPos, text: &str| EditCmd::InsertText { at: at.clone(), text: text.into() };
            let mut beside = at.clone();
            beside.cell[0].cell = u32::from(beside.cell[0].cell == 0);
            beside.cell[0].para = 0;
            beside.cell.truncate(1);
            let table = TableRef { section: 0, para: at.para, control: 0, cell: vec![] };
            let row = if at.para == 2 { 3 } else { 1 };
            // 문단을 나누고 합친 뒤에도 표는 앞에서부터 같은 차례에 있다.
            let nth = usize::from(at.para == 4) + 1;
            let firsts = [
                ("본문", vec![put(&body(0, 1), "앞")]),
                ("앞 문단 나누기", vec![EditCmd::SplitParagraph { at: TextPos { offset: 1, ..body(0, 1) } }]),
                ("같은 표의 다른 칸", vec![put(&beside, &long)]),
                ("같은 표의 다른 칸 뒤 표의 줄 늘리기", vec![put(&beside, &long), EditCmd::TableInsertRow { table, row, below: true }]),
                ("같은 표의 다른 칸 뒤 표를 앞 문단에 합치기", vec![put(&beside, &long), EditCmd::JoinWithPrevious { at: body(0, at.para) }]),
                ("같은 표의 다른 칸 뒤 표 앞에서 나누기", vec![put(&beside, &long), EditCmd::SplitParagraph { at: body(0, at.para) }]),
            ];
            for (name, cmds) in firsts {
                let mut e = open(&o, hwpx);
                for (i, c) in cmds.iter().enumerate() {
                    e.apply(std::slice::from_ref(c), i as u64 * 10_000).unwrap_or_else(|err| panic!("{place} {name}: {err:?}"));
                }
                let mut at = at.clone();
                let tables = e.core_for_test().document().sections[0].paragraphs.iter().enumerate();
                let mut tables = tables.flat_map(|(k, p)| p.controls.iter().enumerate().filter(|(_, c)| matches!(c, Control::Table(_))).map(move |(c, _)| (k as u32, c as u32)));
                (at.para, at.cell[0].control) = tables.nth(nth).expect("표");
                let (was, first) = (cell_lines(&e), save(&mut e));
                e.apply(&[put(&at, &long)], 100_000).expect("칸 글");
                undo(&mut e, 200_000);
                let same = (cell_lines(&e) == was, save(&mut e) == first);
                (0..cmds.len()).for_each(|_| undo(&mut e, 300_000));
                let all = save(&mut e) == o;
                if (same, all) != ((true, true), true) {
                    wrong.push(format!("hwpx={hwpx} {place} {name}: (줄, 저장본) 하나 되돌린 뒤 {same:?}, 모두 되돌린 저장본 {all}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 본문 문단 열 개 뒤에 세 쪽에 걸치는 한 칸짜리 뜬 표(문단 10, 칸 문단 90개)가 오는 문서. 줄의 자리는 한/글처럼 쪽마다 처음부터 적는다.
fn split_table_doc(hwpx: bool) -> Vec<u8> {
    const HOST: usize = 10;
    const PER_PAGE: usize = 30;
    const AFTER: i32 = 32_248; // 표가 끝난 쪽에서 표 뒤 문단이 놓일 자리
    let mut d = DocumentCore::new_empty();
    d.create_blank_document_native().expect("빈 문서");
    d.begin_batch_native().expect("묶음");
    for k in 0..HOST {
        d.insert_text_native(0, k, 0, &format!("앞 문단 {k}")).expect("글");
        d.split_paragraph_native(0, k, 6, None).expect("나누기");
    }
    d.create_table_native(0, HOST, 0, 1, 1).expect("표");
    for k in 0..90 {
        let text = format!("줄 {k}");
        d.insert_text_in_cell_by_path(0, HOST, &[(0, 0, k)], 0, &text).expect("칸 글");
        if k < 89 {
            d.split_paragraph_in_cell_by_path(0, HOST, &[(0, 0, k)], text.chars().count(), None).expect("칸 나누기");
        }
    }
    d.insert_text_native(0, HOST + 1, 0, "뒤 문단").expect("글");
    d.end_batch_native().expect("묶음 끝");
    let Control::Table(t) = &mut d.document_mut().sections[0].paragraphs[HOST].controls[0] else { panic!("표") };
    t.common.treat_as_char = false;
    t.common.text_wrap = TextWrap::TopAndBottom;
    t.common.vert_rel_to = VertRelTo::Para;
    t.common.flow_with_text = true;
    t.page_break = TablePageBreak::CellBreak;
    t.attr = 0;
    t.raw_ctrl_data.clear();
    let mut d = DocumentCore::from_bytes(&d.export_hwp_native().expect("내보내기")).expect("다시 열기");
    let sec = &mut d.document_mut().sections[0];
    sec.raw_stream = None;
    sec.paragraphs.iter_mut().flat_map(|p| p.line_segs.iter_mut()).for_each(|l| l.tag &= !(1u32 << 31));
    sec.paragraphs[HOST + 1].line_segs[0].vertical_pos = AFTER;
    let Control::Table(t) = &mut sec.paragraphs[HOST].controls[0] else { panic!("표") };
    let cell = &mut t.cells[0].paragraphs;
    cell.iter_mut().flat_map(|p| p.line_segs.iter_mut()).for_each(|l| l.tag &= !(1u32 << 31));
    let from = cell[PER_PAGE].line_segs[0].vertical_pos;
    cell[PER_PAGE..].iter_mut().flat_map(|p| p.line_segs.iter_mut()).for_each(|l| l.vertical_pos -= from);
    d.document_mut().extra_streams.retain(|(n, _)| n != TAGS);
    if hwpx {
        d.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        drop_stream(d.export_hwp_native().expect("hwp 내보내기"), TAGS)
    }
}

/// 쪽을 넘는 표 바로 앞의 본문을 지우면 rhwp가 그 표도 다시 짠다. 그 뒤에 칸의 글을 넣고 되돌리거나 치던 글을 거두면, 화면과 저장본은 지운
/// 직후와 같다. 지운 것까지 되돌리면 받은 바이트다.
#[test]
fn undone_cell_text_keeps_the_table_as_the_deletion_above_left_it() {
    let draw = |e: &mut DocEngine| (0..e.page_count()).map(|p| e.core_for_test().render_page_svg_native(p).expect("그리기")).collect::<Vec<_>>();
    let mut wrong = Vec::new();
    for hwpx in [false, true] {
        let o = split_table_doc(hwpx);
        let cut = EditCmd::DeleteRange { from: body(0, 7), to: TextPos { offset: 6, ..body(0, 9) } };
        for (place, para) in [("칸의 앞", 3), ("칸의 끝", 89)] {
            for way in ["넣고 되돌리기", "조합하다 말기", "조합을 굳히고 되돌리기"] {
                let mut e = open(&o, hwpx);
                e.apply(std::slice::from_ref(&cut), 0).expect("지우기");
                let (seen, saved) = (draw(&mut e), save(&mut e));
                assert!(seen.len() > 1, "표가 쪽을 넘는다");
                let at = TextPos { section: 0, para: 8, offset: 0, cell: vec![CellStep { control: 0, cell: 0, para }] };
                if way != "넣고 되돌리기" {
                    ["ㅎ", "하"].iter().for_each(|t| drop(e.compose(&at, t).expect("조합")));
                }
                if way == "조합하다 말기" {
                    e.compose(&at, "").expect("조합 버리기");
                } else {
                    insert(&mut e, at, "하", 100_000);
                    undo(&mut e, 200_000);
                }
                let same = (draw(&mut e) == seen, save(&mut e) == saved);
                undo(&mut e, 300_000);
                let all = save(&mut e) == o;
                if (same, all) != ((true, true), true) {
                    wrong.push(format!("hwpx={hwpx} {place} {way}: (화면, 저장본) {same:?}, 모두 되돌린 저장본 {all}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}건\n{}", wrong.len(), wrong.join("\n"));
}

/// 표본 문서(`BITGEUL_CORPUS_DIR`)의 본문 빈 줄(문서마다 12곳까지)을 앞에 합치고, 뒤 문단과 함께 지우고, 되돌린다. 되돌린 뒤 글자 모양이
/// 처음과 다른 문서와 저장본이 받은 바이트와 다른 문서를 센다. `BITGEUL_CORPUS_SHARD=k/n`으로 나눈다. 순번과 숫자만 찍는다.
#[test]
#[ignore = "표본: BITGEUL_CORPUS_DIR, --release --ignored --nocapture"]
fn undone_empty_lines_corpus() {
    fn collect(dir: &std::path::Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
        for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.is_dir() {
                collect(&p, ext, out);
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
                out.push(p);
            }
        }
    }
    let shapes = |e: &DocEngine| -> Vec<Vec<(u32, u32)>> {
        let paras = &e.core_for_test().document().sections[0].paragraphs;
        paras.iter().map(|p| p.char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect()).collect()
    };
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok();
    let (k, n) = shard.as_deref().and_then(|v| v.split_once('/')).map_or((0, 1), |(k, n)| (k.parse().unwrap(), n.parse().unwrap()));
    let mut bad = Vec::new();
    for ext in ["hwp", "hwpx"] {
        let mut files = Vec::new();
        collect(std::path::Path::new(&dir), ext, &mut files);
        files.sort();
        let (mut docs, mut edits, mut bytes) = (0, 0, Vec::new());
        for (i, p) in files.iter().enumerate().filter(|(i, _)| i % n == k) {
            let Ok(o) = std::fs::read(p) else { continue };
            let run = std::thread::Builder::new().stack_size(64 << 20).spawn(move || {
                let mut e = DocEngine::open(&o).ok().filter(|e| e.editability().editable && e.core_for_test().page_count() <= 60)?;
                let paras = &e.core_for_test().document().sections.first()?.paragraphs;
                let empty = |p: &Paragraph| p.text.is_empty() && p.controls.is_empty();
                let rows: Vec<u32> = (1..paras.len().saturating_sub(1)).filter(|i| empty(&paras[*i])).map(|i| i as u32).collect();
                let step = rows.len().div_ceil(12).max(1);
                let before = shapes(&e);
                let (mut did, mut now) = (0, 0);
                for row in rows.into_iter().step_by(step) {
                    let end = TextPos { offset: 0, ..body(0, row + 1) };
                    for cmd in [EditCmd::JoinWithPrevious { at: body(0, row) }, EditCmd::DeleteRange { from: body(0, row), to: end }] {
                        now += 100_000;
                        if e.apply(&[cmd], now).is_ok() {
                            did += 1;
                            undo(&mut e, now + 10_000);
                        }
                    }
                }
                let kept = did == 0 || save(&mut e) == o;
                Some((did, shapes(&e) == before, kept))
            });
            match run.expect("스레드").join() {
                Ok(None) => {}
                Ok(Some((did, same, kept))) => {
                    docs += usize::from(did > 0);
                    edits += did;
                    bad.extend((!same).then_some((ext, i, "글자 모양")));
                    bytes.extend((!kept).then_some(i));
                }
                Err(_) => bad.push((ext, i, "패닉")),
            }
        }
        eprintln!("{ext}: 문서 {docs}, 하고 되돌린 것 {edits}, 저장본이 받은 바이트와 다른 문서 {}개 {bytes:?}", bytes.len());
    }
    assert!(bad.is_empty(), "다름(형식, 순번, 곳) {}개: {bad:?}", bad.len());
}
