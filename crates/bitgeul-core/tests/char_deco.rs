//! 한글 문서의 취소선과 형광펜(`CharProps.strike`·`shade`). `cargo test -p bitgeul-core --all-features --test char_deco`
//!
//! 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 시험 문서는 받은 파일처럼 만든다: 긋지 않은 글의 취소선 자리표
//! (hwp는 비트 1에 모양 15, hwpx는 `shape="3D"`)와, rhwp가 다시 재면 달라지는 줄 배치를 심는다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::{DocEngine, EngineError};
use bitgeul_core::preserve::{
    format_walk, merge, note_format_walk, note_walk, text_walk, verify, verify_units, PreserveOptions,
};
use bitgeul_core::protocol::{Align, CellStep, CharProps, EditCmd, EditResult, ErrorCode, ParaProps, TextPos, NO_SHADE};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{
    box_fixture, format_fixture, lock_paras, md_sample, odt_sample, zone_fixture, BoxSpot, ZoneSpot,
};
use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::{CharShapeRef, MarkpenMark, Paragraph, RangeTag};
use rhwp::model::style::CharShape;
use rhwp::DocumentCore;

const YELLOW: &str = "#ffff00";
const GRAY: &str = "#d9d9d9";
const HEADER: &str = "Contents/header.xml";

// ---- 시험 문서 ----

/// 문서의 모든 문단(칸, 머리말·꼬리말, 각주, 글상자까지)을 돌린다.
fn each_para(doc: &mut Document, f: &mut impl FnMut(&mut Paragraph)) {
    fn rec(p: &mut Paragraph, f: &mut impl FnMut(&mut Paragraph)) {
        f(p);
        for c in &mut p.controls {
            match c {
                Control::Table(t) => t.cells.iter_mut().flat_map(|c| &mut c.paragraphs).for_each(|q| rec(q, f)),
                Control::Header(h) => h.paragraphs.iter_mut().for_each(|q| rec(q, f)),
                Control::Footer(h) => h.paragraphs.iter_mut().for_each(|q| rec(q, f)),
                Control::Footnote(n) => n.paragraphs.iter_mut().for_each(|q| rec(q, f)),
                Control::Shape(s) => {
                    if let Some(t) = s.drawing_mut().and_then(|d| d.text_box.as_mut()) {
                        t.paragraphs.iter_mut().for_each(|q| rec(q, f));
                    }
                }
                _ => {}
            }
        }
    }
    for s in &mut doc.sections {
        s.raw_stream = None;
        s.paragraphs.iter_mut().for_each(|p| rec(p, f));
    }
}

/// `o`를 한/글이 쓴 파일처럼 만든다: 스스로 잰 줄이라는 표지를 빼고, 줄마다 rhwp가 잰 것과 다른 값을 심고, 긋지 않은 글의 취소선
/// 자리표를 넣는다. `old`면 버전 5.0.2.4(hwp만. 거기서는 비트 1에 모양 0이 긋지 않은 글이다).
fn received(o: &[u8], hwpx: bool, old: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(o).expect("열기");
    let doc = core.document_mut();
    each_para(doc, &mut |p| {
        for l in &mut p.line_segs {
            l.tag &= !(1u32 << 31);
            l.baseline_distance += 7;
        }
    });
    if hwpx {
        let x = core.export_hwpx_native().expect("내보내기");
        return with_header(&x, |h| {
            assert!(h.contains(r#"<hh:strikeout shape="NONE""#));
            h.replace(r#"<hh:strikeout shape="NONE""#, r#"<hh:strikeout shape="3D""#).replace(r##"shadeColor="#FFFFFFFF""##, r#"shadeColor="none""#)
        });
    }
    let info = &mut doc.doc_info;
    for s in &mut info.char_shapes {
        let raw = s.raw_data.as_mut().expect("받은 레코드");
        let attr = u32::from_le_bytes(raw[46..50].try_into().unwrap()) & !(0b111 << 18 | 0b1111 << 26);
        let attr = attr | 1 << 18 | if old { 0 } else { 15 << 26 };
        raw[46..50].copy_from_slice(&attr.to_le_bytes());
    }
    info.raw_stream = None;
    if old {
        if let Some(raw) = &mut doc.header.raw_data {
            raw[32..36].copy_from_slice(&[4, 2, 0, 5]);
        }
        (doc.header.version.major, doc.header.version.minor) = (5, 0);
        (doc.header.version.build, doc.header.version.revision) = (2, 4);
    }
    let out = core.export_hwp_native().expect("내보내기");
    let back = DocumentCore::from_bytes(&out).expect("다시 열기");
    assert_eq!(back.document().header.version.revision == 4, old, "버전");
    assert!(back.document().doc_info.char_shapes.iter().all(|s| !s.strikethrough), "자리표는 취소선이 아니다");
    out
}

/// zip의 머리 글을 고친다(나머지 항목은 그대로).
fn with_header(b: &[u8], f: impl FnOnce(&str) -> String) -> Vec<u8> {
    let mut f = Some(f);
    let mut zip = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).expect("항목");
        let mut data = Vec::new();
        e.read_to_end(&mut data).expect("읽기");
        let name = e.name().expect("이름").into_owned();
        if name == HEADER {
            data = (f.take().expect("머리는 하나"))(std::str::from_utf8(&data).expect("글")).into_bytes();
        }
        let how = zip::write::SimpleFileOptions::default().compression_method(e.compression());
        out.start_file(name, how).expect("항목 쓰기");
        out.write_all(&data).expect("항목 쓰기");
    }
    out.finish().expect("zip 끝").into_inner()
}

fn header(b: &[u8]) -> String {
    let mut s = String::new();
    zip::ZipArchive::new(Cursor::new(b)).expect("zip").by_name(HEADER).expect("머리").read_to_string(&mut s).expect("글");
    s
}

fn doc(hwpx: bool) -> Vec<u8> {
    received(&format_fixture(hwpx), hwpx, false)
}

// ---- 도우미 ----

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn cell(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 6, offset, cell: vec![CellStep { control: 0, cell, para }] }
}

fn at(p: &TextPos, offset: u32) -> TextPos {
    TextPos { offset, ..p.clone() }
}

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn strike(on: bool) -> CharProps {
    CharProps { strike: Some(on), ..CharProps::default() }
}

fn shade(color: &str) -> CharProps {
    CharProps { shade: Some(color.into()), ..CharProps::default() }
}

fn cmd(start: &TextPos, end: &TextPos, props: CharProps) -> EditCmd {
    EditCmd::FormatChars { start: start.clone(), end: end.clone(), props }
}

fn set(e: &mut DocEngine, start: &TextPos, end: &TextPos, props: CharProps) -> EditResult {
    e.apply(&[cmd(start, end, props)], 0).expect("모양")
}

fn code<T: std::fmt::Debug>(r: Result<T, EngineError>) -> ErrorCode {
    r.expect_err("막음").code
}

/// 범위의 (취소선, 형광펜). 섞였으면 None.
fn deco(e: &mut DocEngine, start: &TextPos, end: &TextPos) -> (Option<bool>, Option<String>) {
    let c = e.format_state(start, end).expect("지금 값").chars;
    (c.strike, c.shade)
}

fn on(shade: &str, strike: bool) -> (Option<bool>, Option<String>) {
    (Some(strike), Some(shade.to_string()))
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 문서의 글과 모양(본문, 칸, 머리말, 각주, 글상자).
fn state(e: &DocEngine) -> [Vec<String>; 5] {
    let core = e.core_for_test();
    [text_walk(core), format_walk(core), note_walk(core), note_format_walk(core), bitgeul_core::preserve::box_walk(core)]
}

/// 모든 문단의 줄 배치.
fn lines(b: &[u8]) -> Vec<String> {
    let mut core = DocumentCore::from_bytes(b).expect("열기");
    let mut out = Vec::new();
    each_para(core.document_mut(), &mut |p| out.push(format!("{:?}", p.line_segs)));
    out
}

fn shapes(e: &DocEngine) -> usize {
    e.core_for_test().document().doc_info.char_shapes.len()
}

fn undo(e: &mut DocEngine) {
    e.undo(0).expect("되돌리기").expect("되돌릴 것");
}

/// 저장본을 막 연 것이 화면과 같고 줄 배치는 받은 파일 그대로다. 되돌리면 받은 바이트, 다시 하면 고친 저장본이다.
fn saved_and_undone(e: &mut DocEngine, o: &[u8], what: &str) -> Vec<u8> {
    let now = state(e);
    let out = save(e);
    assert_eq!(state(&open(&out)), now, "{what}: 저장본");
    assert_eq!(lines(&out), lines(o), "{what}: 줄 배치");
    undo(e);
    assert!(save(e) == o, "{what}: 되돌린 저장본이 받은 파일과 같다");
    e.redo(0).expect("다시 하기").expect("다시 할 것");
    assert_eq!(state(e), now, "{what}: 다시 하기");
    assert!(save(e) == out, "{what}: 다시 한 저장본");
    out
}

/// 시험 문서의 자리들: (이름, 문서, 글의 처음과 끝).
fn places(hwpx: bool) -> Vec<(&'static str, Vec<u8>, TextPos, TextPos)> {
    let fmt = doc(hwpx);
    let deep = TextPos { cell: vec![CellStep { control: 0, cell: 1, para: 1 }, CellStep { control: 0, cell: 0, para: 0 }], ..body(6, 0) };
    let mut out = vec![
        ("본문", fmt.clone(), body(1, 1), body(1, 4)),
        ("칸", fmt.clone(), cell(0, 1, 0), cell(0, 1, 3)),
        ("표 속 표", fmt, deep.clone(), at(&deep, 2)),
    ];
    let zone = received(&zone_fixture(hwpx), hwpx, false);
    let core = DocumentCore::from_bytes(&zone).expect("열기");
    for (what, spot, s, n) in [
        ("머리말", ZoneSpot::Header, 0, 2),
        ("꼬리말", ZoneSpot::Footer, 1, 3),
        ("각주", ZoneSpot::Footnote, 2, 4),
        ("머리말의 표", ZoneSpot::TableInHeader, 1, 1),
    ] {
        let p = spot.find(&core);
        out.push((what, zone.clone(), at(&p, s), at(&p, s + n)));
    }
    let boxes = received(&box_fixture(hwpx, false), hwpx, false);
    let p = BoxSpot::Plain.find(&DocumentCore::from_bytes(&boxes).expect("열기"));
    out.push(("글상자", boxes, at(&p, 0), at(&p, 2)));
    out
}

// ---- 켜고 끄기 ----

/// 자리마다: 취소선을 켜고 형광펜을 칠해 저장하면 그대로 남고, 고른 글에만 들어가며, 줄 배치는 받은 그대로다.
#[test]
fn strike_and_shade_survive_saving_everywhere() {
    for hwpx in [false, true] {
        for (what, o, start, end) in places(hwpx) {
            for (name, props, want) in [
                ("취소선", strike(true), on(NO_SHADE, true)),
                ("형광펜", shade(YELLOW), on(YELLOW, false)),
                ("둘 다", CharProps { shade: Some(GRAY.into()), ..strike(true) }, on(GRAY, true)),
            ] {
                let what = format!("hwpx={hwpx} {what} {name}");
                let mut e = open(&o);
                let r = set(&mut e, &start, &end, props);
                assert_eq!((r.skipped, deco(&mut e, &start, &end)), (0, want.clone()), "{what}");
                // 고르지 않은 글: 뒤 글이 있으면 그 글, 없으면 앞 글.
                let (next, first) = (at(&end, end.offset + 1), at(&start, 0));
                if e.format_state(&end, &next).is_ok() {
                    assert_eq!(deco(&mut e, &end, &next), on(NO_SHADE, false), "{what}: 뒤 글");
                } else {
                    assert!(start.offset > 0 && deco(&mut e, &first, &start) == on(NO_SHADE, false), "{what}: 앞 글");
                }
                let out = saved_and_undone(&mut e, &o, &what);
                assert_eq!(deco(&mut open(&out), &start, &end), want, "{what}: 다시 열기");
                undo(&mut e);
                assert!(e.undo(0).expect("되돌리기").is_none(), "{what}: 기록은 하나");
            }
        }
    }
}

/// 저장한 것을 다시 열어 끄고 지우면 글자 모양 표의 본디 모양으로 돌아가고, 저장본의 글은 처음 받은 파일과 같은 모양이다.
#[test]
fn turning_off_goes_back_to_the_first_look() {
    for hwpx in [false, true] {
        for (what, o, start, end) in places(hwpx) {
            let what = format!("hwpx={hwpx} {what}");
            let mut e = open(&o);
            let before = state(&e);
            set(&mut e, &start, &end, CharProps { shade: Some(YELLOW.into()), ..strike(true) });
            let marked = save(&mut e);
            // 같은 자리에서 바로 끄면 새 모양이 없고 저장본은 받은 파일이다.
            let n = shapes(&e);
            set(&mut e, &start, &end, CharProps { shade: Some(NO_SHADE.into()), ..strike(false) });
            assert_eq!((shapes(&e), state(&e)), (n, before.clone()), "{what}: 바로 끄기");
            assert!(save(&mut e) == o, "{what}: 켰다 끈 저장본");
            // 저장본을 열어 하나씩 끈다.
            let mut e = open(&marked);
            set(&mut e, &start, &end, strike(false));
            assert_eq!(deco(&mut e, &start, &end), on(YELLOW, false), "{what}");
            saved_and_undone(&mut e, &marked, &what);
            set(&mut e, &start, &end, shade(NO_SHADE));
            assert_eq!(state(&e), before, "{what}: 모두 끔");
            assert_eq!(state(&open(&save(&mut e))), before, "{what}: 모두 끈 저장본");
        }
    }
}

/// 버전 5.0.2.4의 hwp는 취소선 비트 1을 취소선으로 읽지 않는다. 켠 취소선은 그래도 남는다.
#[test]
fn strike_survives_in_a_file_that_reads_the_bit_differently() {
    let o = received(&format_fixture(false), false, true);
    let mut e = open(&o);
    set(&mut e, &body(1, 0), &body(1, 3), strike(true));
    let out = saved_and_undone(&mut e, &o, "5.0.2.4");
    assert_eq!(deco(&mut open(&out), &body(1, 0), &body(1, 3)), on(NO_SHADE, true));
}

// ---- 섞인 범위 ----

/// 크기와 색이 다른 글에 칠해도 저마다의 모양은 그대로고, 지우면 처음으로 돌아간다. 이미 그은 취소선의 모양은 지킨다.
#[test]
fn each_run_keeps_its_own_look() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        let sized = CharProps { size: Some(1700), color: Some("#c00000".into()), ..CharProps::default() };
        set(&mut e, &body(1, 2), &body(1, 4), sized);
        // 두 줄 취소선(모양 7)이 있는 파일: 모형에 심어 내보낸다.
        let o = {
            let mut core = DocumentCore::from_bytes(&save(&mut e)).expect("열기");
            let d = core.document_mut();
            let id = d.sections[0].paragraphs[2].char_shapes[0].char_shape_id as usize;
            let s = CharShape { raw_data: None, strikethrough: true, strike_shape: 7, strike_color: 0xFF, ..d.doc_info.char_shapes[id].clone() };
            d.doc_info.char_shapes.push(s);
            d.doc_info.raw_stream = None;
            let id = d.doc_info.char_shapes.len() as u32 - 1;
            d.sections[0].paragraphs[2].apply_char_shape_range(0, 2, id);
            d.sections[0].raw_stream = None;
            if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
        };
        let mut e = open(&o);
        let (start, end) = (body(1, 1), body(2, 4));
        assert_eq!(deco(&mut e, &start, &end), (None, Some(NO_SHADE.into())), "섞임");
        let first = state(&e);
        let looks = |e: &mut DocEngine| {
            let mut st = |a, b| e.format_state(&a, &b).expect("지금 값").chars;
            [st(body(1, 1), body(1, 2)), st(body(1, 2), body(1, 4)), st(body(2, 0), body(2, 2))].map(|c| (c.size, c.color, c.bold))
        };
        let before = looks(&mut e);
        set(&mut e, &start, &end, strike(true));
        assert_eq!((deco(&mut e, &start, &end), looks(&mut e)), (on(NO_SHADE, true), before.clone()));
        let kept = |e: &DocEngine| format_walk(e.core_for_test())[2].contains("|7:#0000ff|");
        assert!(kept(&e), "그은 취소선의 모양과 색은 그대로");
        saved_and_undone(&mut e, &o, "섞인 취소선");
        undo(&mut e);
        // 구간마다 다른 색을 칠했다가 한꺼번에 지운다.
        set(&mut e, &body(1, 1), &body(1, 3), shade(YELLOW));
        set(&mut e, &body(1, 5), &body(2, 1), shade(GRAY));
        assert_eq!(deco(&mut e, &start, &end).1, None, "여러 색");
        let painted = save(&mut e);
        let mut e = open(&painted);
        set(&mut e, &start, &end, shade(NO_SHADE));
        assert_eq!((state(&e), looks(&mut e)), (first, before));
        saved_and_undone(&mut e, &painted, "섞인 형광펜 지우기");
    }
}

/// 다른 값과 함께 온 꾸밈(다음 글 모양)은 기록 하나로 모두 들어간다.
#[test]
fn deco_with_other_values_is_one_step() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        for (start, end) in [(body(1, 0), body(1, 3)), (cell(0, 0, 0), cell(0, 0, 2))] {
            let mut e = open(&o);
            let props = CharProps { bold: Some(true), size: Some(1500), shade: Some(YELLOW.into()), ..strike(true) };
            set(&mut e, &start, &end, props);
            let c = e.format_state(&start, &end).expect("지금 값").chars;
            assert_eq!((c.bold, c.size, c.strike, c.shade.as_deref()), (Some(true), Some(1500), Some(true), Some(YELLOW)));
            let (now, out) = (state(&e), save(&mut e));
            assert_eq!(state(&open(&out)), now);
            undo(&mut e);
            assert!(save(&mut e) == o);
            assert!(e.undo(0).expect("되돌리기").is_none(), "기록은 하나");
            e.redo(0).expect("다시 하기").expect("다시 할 것");
            assert_eq!(state(&e), now);
            // 이미 있는 굵게·크기에 꾸밈만 새로 켜거나, 꾸밈은 그대로고 굵게만 달라도 하나다.
            let props = CharProps { bold: Some(false), shade: Some(YELLOW.into()), ..CharProps::default() };
            set(&mut e, &start, &end, props);
            assert_eq!(deco(&mut e, &start, &end), on(YELLOW, true));
            undo(&mut e);
            assert_eq!(state(&e), now);
        }
    }
}

/// 이미 그 값이면 문서도 기록도 그대로다. 글이 없는 범위도 그렇다.
#[test]
fn the_same_value_changes_nothing() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        for (_, o, start, end) in places(hwpx) {
            let mut e = open(&o);
            for props in [strike(false), shade(NO_SHADE)] {
                assert_eq!(set(&mut e, &start, &end, props).revision, 0);
            }
            assert!(e.undo(0).expect("되돌리기").is_none());
        }
        let mut e = open(&o);
        assert_eq!(set(&mut e, &body(1, 2), &body(1, 2), strike(true)).revision, 0);
        assert!(save(&mut e) == o);
    }
}

/// 잠긴 문단은 건너뛰고 몇 개인지 답한다. 섞인 명령도 한 번만 센다.
#[test]
fn locked_paragraphs_are_skipped_once() {
    for hwpx in [false, true] {
        let o = lock_paras(doc(hwpx), hwpx, |p| p == 2);
        for more in [None, Some(true)] {
            let mut e = open(&o);
            let r = set(&mut e, &body(1, 1), &body(3, 2), CharProps { bold: more, ..shade(YELLOW) });
            assert_eq!(r.skipped, 1, "hwpx={hwpx}");
            assert_eq!(deco(&mut e, &body(3, 0), &body(3, 2)), on(YELLOW, false));
            assert_eq!(deco(&mut e, &body(2, 0), &body(2, 2)), on(NO_SHADE, false));
            let out = save(&mut e);
            assert_eq!(state(&open(&out)), state(&e));
            undo(&mut e);
            assert!(save(&mut e) == o);
            assert_eq!(code(e.apply(&[cmd(&body(2, 0), &body(2, 2), CharProps { bold: more, ..strike(true) })], 0)), ErrorCode::PartLocked);
        }
    }
}

// ---- 파일의 꼴 ----

/// hwpx에 새로 적는 '없음'은 `none`이다(rhwp는 `#FFFFFFFF`로 쓴다). 받은 요소는 바꾸지 않는다.
#[test]
fn a_cleared_shade_is_written_as_none() {
    // 받은 문서의 글자 모양이 모두 형광펜이라 '없음'이 새 모양이 된다.
    let o = with_header(&doc(true), |h| h.replace(r#"shadeColor="none""#, r##"shadeColor="#FFFF00""##));
    let mut e = open(&o);
    set(&mut e, &body(1, 0), &body(1, 3), shade(NO_SHADE));
    let out = saved_and_undone(&mut e, &o, "없음");
    let (was, now) = (header(&o), header(&out));
    assert_eq!((was.matches("shadeColor=\"none\"").count(), now.matches("shadeColor=\"none\"").count()), (0, 1));
    for kept in ["#FFFFFFFF", "#FFFF00"] {
        assert_eq!(now.matches(kept).count(), was.matches(kept).count(), "{kept}");
    }
    assert_eq!(deco(&mut open(&out), &body(1, 0), &body(1, 3)), on(NO_SHADE, false));
}

/// 켠 취소선은 파일에 실선으로 적힌다(자리표 모양이 남으면 다시 열 때 취소선이 아니다).
#[test]
fn a_new_strike_is_a_solid_line() {
    let o = doc(true);
    let mut e = open(&o);
    set(&mut e, &body(1, 0), &body(1, 3), strike(true));
    let h = header(&save(&mut e));
    assert_eq!((h.matches(r#"<hh:strikeout shape="SOLID""#).count(), h.matches(r#"shape="NONE""#).count()), (1, header(&o).matches(r#"shape="NONE""#).count()));
    let o = doc(false);
    let mut e = open(&o);
    set(&mut e, &body(1, 0), &body(1, 3), strike(true));
    let core = DocumentCore::from_bytes(&save(&mut e)).expect("열기");
    let s = core.document().doc_info.char_shapes.last().expect("새 모양");
    assert_eq!((s.strikethrough, s.strike_shape), (true, 0));
}

// ---- 막는 것 ----

#[test]
fn refusals_leave_the_document_alone() {
    let o = doc(false);
    let mut e = open(&o);
    for bad in ["", "#000000", "#ffffff", "#FFFFFF", "#ff0", "#ffff0g", "yellow", "None", "#ffffffff", "+1#ff00"] {
        assert_eq!(code(e.apply(&[cmd(&body(1, 0), &body(1, 3), shade(bad))], 0)), ErrorCode::BadArgs, "{bad:?}");
    }
    let code_props = CharProps { code: Some(true), ..strike(true) };
    assert_eq!(code(e.apply(&[cmd(&body(1, 0), &body(1, 3), code_props)], 0)), ErrorCode::BadArgs);
    assert_eq!((e.revision(), save(&mut e) == o), (0, true));
}

/// 마크다운에는 형광펜이 없고(취소선은 있다), ODT에는 둘 다 없다. 까닭을 말하고 문서는 그대로다.
#[test]
fn other_formats_answer_why_not() {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.temp_roots = Vec::new();
    let m = DocManager::with_config(Arc::new(cfg));
    let (md, odt) = (ErrorCode::MdEditUnsupported, ErrorCode::OdtEditUnsupported);
    for (name, bytes, cases) in [
        ("a.md", md_sample(), [(shade(YELLOW), Err(md)), (CharProps { shade: Some(NO_SHADE.into()), ..strike(true) }, Err(md)), (strike(true), Ok(1))]),
        ("a.odt", odt_sample(), [(shade(YELLOW), Err(odt)), (strike(true), Err(odt)), (shade(NO_SHADE), Err(odt))]),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let s = m.open_path(&path);
        let s = m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
        for (props, want) in cases {
            let r = m.edit(&s.doc_id, vec![cmd(&body(0, 0), &body(0, 1), props.clone())]);
            assert_eq!(r.map(|r| r.revision), want, "{name} {props:?}");
        }
    }
}

/// 옮긴 서식에도 취소선과 형광펜이 들어가고, 그 자리의 지금 값에 보인다. 보통 글의 서식을 옮기면 지워진다.
#[test]
fn a_moved_look_carries_the_deco() {
    for hwpx in [false, true] {
        let o = doc(hwpx);
        let mut e = open(&o);
        set(&mut e, &body(1, 0), &body(1, 3), CharProps { shade: Some(YELLOW.into()), ..strike(true) });
        let paste = |e: &mut DocEngine, from: &TextPos, a: &TextPos, b: &TextPos| {
            let brush = Some(e.copy_format(from, from).expect("뜨기"));
            e.apply(&[EditCmd::PasteFormat { start: a.clone(), end: b.clone(), brush }], 0).expect("붙이기");
        };
        paste(&mut e, &body(1, 1), &cell(0, 1, 0), &cell(0, 1, 3));
        assert_eq!(deco(&mut e, &cell(0, 1, 0), &cell(0, 1, 3)), on(YELLOW, true));
        paste(&mut e, &body(5, 0), &body(1, 0), &body(1, 3));
        assert_eq!(deco(&mut e, &body(1, 0), &body(1, 3)), on(NO_SHADE, false));
        assert_eq!(state(&open(&save(&mut e))), state(&e));
        for _ in 0..3 {
            undo(&mut e);
        }
        assert!(save(&mut e) == o);
    }
}

/// 문단 1의 글자 2~4에 받은 파일의 꾸밈(물결 모양 빨간 취소선과 음영)이 있고, 문단 2의 글자 1~3에는 앱에서 준 꾸밈이 있는 문서.
fn decked(hwpx: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&format_fixture(hwpx)).expect("열기");
    let d = core.document_mut();
    let p = &mut d.sections[0].paragraphs[1];
    let id = p.char_shapes[0].char_shape_id;
    let own = CharShape {
        raw_data: None, strikethrough: true, strike_shape: 2, strike_color: 0x0000_00FF, shade_color: 0x00CC_FFCC,
        ..d.doc_info.char_shapes[id as usize].clone()
    };
    p.char_shapes = [(0, id), (2, d.doc_info.char_shapes.len() as u32), (4, id)].map(|(start_pos, char_shape_id)| CharShapeRef { start_pos, char_shape_id }).into();
    d.doc_info.char_shapes.push(own);
    d.doc_info.raw_stream = None;
    d.sections[0].raw_stream = None;
    let mut e = open(&if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기"));
    set(&mut e, &body(2, 1), &body(2, 3), CharProps { shade: Some(YELLOW.into()), ..strike(true) });
    save(&mut e)
}

/// 글자 하나의 꾸밈: (취소선이 있으면 그 모양과 색, 음영).
type Strokes = (Option<(u8, u32)>, Option<u32>);

fn strokes(e: &DocEngine, start: &TextPos, n: u32) -> Vec<Strokes> {
    let doc = e.core_for_test().document();
    let mut p = &doc.sections[0].paragraphs[start.para as usize];
    for s in &start.cell {
        let Control::Table(t) = &p.controls[s.control as usize] else { panic!("표") };
        p = &t.cells[s.cell as usize].paragraphs[s.para as usize];
    }
    let of = |i: u32| {
        let at = p.char_offsets[i as usize];
        let id = p.char_shapes.iter().rev().find(|r| r.start_pos <= at).expect("모양 구간").char_shape_id;
        let c = &doc.doc_info.char_shapes[id as usize];
        (c.strikethrough.then_some((c.strike_shape, c.strike_color)), Some(c.shade_color & 0xFF_FFFF).filter(|c| *c != 0xFF_FFFF))
    };
    (start.offset..start.offset + n).map(of).collect()
}

/// 서식까지 붙이면 취소선과 형광펜도 함께 간다: 받은 파일의 것은 선 모양과 색까지, 앱에서 준 것도, 같은 문서와 다른 문서·다른 형식에.
/// 붙인 바로 뒤에 친 글은 그 자리의 꾸밈을 잇고, 되돌리면 받은 바이트다.
#[test]
fn a_rich_paste_carries_the_deco() {
    for (from, to) in [(false, false), (true, true), (false, true), (true, false)] {
        let source = decked(from);
        for own in [true, false].into_iter().filter(|own| !own || from == to) {
            for (a, b) in [(body(1, 0), body(1, 6)), (body(2, 0), body(2, 5)), (body(1, 1), body(2, 4))] {
                let mut e = open(&source);
                let first = if a.para == b.para { b.offset - a.offset } else { 5 };
                let want = strokes(&e, &a, first);
                assert!(want.iter().any(|w| w.0.is_some() && w.1.is_some()) && want.contains(&(None, None)), "{want:?}");
                let (rich, ..) = e.copy_rich(&a, &b).expect("뜨기").expect("뜬 것");
                let o = if own { source.clone() } else { doc(to) };
                let (mut e, rich) = if own { (e, rich) } else { (open(&o), rich.away()) };
                for spot in [body(4, 2), cell(0, 1, 1)] {
                    let what = format!("{from}→{to} own={own} {a:?} {spot:?}");
                    // 칠한 글 가운데에 붙인다: 꾸밈 없는 글은 꾸밈 없이 들어간다.
                    set(&mut e, &at(&spot, 0), &at(&spot, 3), shade(GRAY));
                    let painted = state(&e);
                    let paste = EditCmd::PasteRich { at: spot.clone(), after: None, clip: 0, rich: Some(rich.clone()) };
                    let r = e.apply(&[paste], 0).expect("붙이기");
                    assert_eq!(strokes(&e, &spot, first), want, "{what}");
                    let end = r.caret.pos;
                    let pasted = (state(&e), save(&mut e));
                    assert_eq!(state(&open(&pasted.1)), pasted.0, "{what}: 저장본");
                    assert_eq!(strokes(&open(&pasted.1), &spot, first), want, "{what}: 저장본");
                    e.apply(&[EditCmd::InsertText { at: end.clone(), text: "뒤".into() }], 5_000).expect("치기");
                    assert_eq!(strokes(&e, &end, 1), [(None, Some(0x00D9_D9D9))], "{what}: 이어 친 글");
                    undo(&mut e);
                    undo(&mut e);
                    assert_eq!(state(&open(&save(&mut e))), painted, "{what}: 되돌린 저장본");
                    e.redo(0).expect("다시 하기").expect("다시 할 것");
                    assert_eq!(state(&e), pasted.0, "{what}: 다시 하기");
                    undo(&mut e);
                    undo(&mut e);
                    assert!(save(&mut e) == o, "{what}: 받은 파일");
                }
            }
        }
    }
}

// ---- 글 사이의 컨트롤 ----

/// 제 모양(글자 모양 하나를 새로 만들어 준 것)을 지닌 각주가 글 사이에 든 문서. 문단 1의 글자 3 앞과 글 끝에 각주가 하나씩 있다.
fn noted(hwpx: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&format_fixture(hwpx)).expect("열기");
    let n = core.document().sections[0].paragraphs[1].text.chars().count();
    for at in [n, 3] {
        core.insert_footnote_native(0, 1, at).expect("각주");
    }
    let d = core.document_mut();
    let base = d.doc_info.char_shapes[d.sections[0].paragraphs[1].char_shapes[0].char_shape_id as usize].clone();
    let info = &mut d.doc_info;
    let first = info.char_shapes.len() as u32;
    info.char_shapes.push(CharShape { raw_data: None, bold: true, text_color: 0x00FF_0000, ..base.clone() });
    info.char_shapes.push(CharShape { raw_data: None, base_size: 700, italic: true, ..base });
    info.raw_stream = None;
    let p = &mut d.sections[0].paragraphs[1];
    // 글자 0~2는 굵은 파랑, 각주 자리는 작은 기울임, 그 뒤 글은 보통이다.
    let (plain, gap) = (p.char_shapes[0].char_shape_id, p.char_offsets[2] + 1);
    assert_eq!(p.char_offsets[3], gap + 8, "글자 3 앞에 컨트롤 하나");
    p.char_shapes = [(0, first), (gap, first + 1), (gap + 8, plain)].map(|(start_pos, char_shape_id)| CharShapeRef { start_pos, char_shape_id }).into();
    d.sections[0].raw_stream = None;
    let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
    received(&o, hwpx, false)
}

/// 문단 1의 모양 구간: (자리, 크기, 굵게, 기울임, 색, 취소선, 음영).
fn refs(e: &DocEngine) -> Vec<(u32, i32, bool, bool, u32, bool, u32)> {
    let d = e.core_for_test().document();
    let look = |r: &CharShapeRef| {
        let s = &d.doc_info.char_shapes[r.char_shape_id as usize];
        (r.start_pos, s.base_size, s.bold, s.italic, s.text_color, s.strikethrough, s.shade_color & 0xFF_FFFF)
    };
    d.sections[0].paragraphs[1].char_shapes.iter().map(look).collect()
}

/// 고른 글 사이나 바로 뒤의 각주 번호는 제 크기·색·굵기를 지닌 채 꾸밈만 받는다. 끄면 저장본이 받은 바이트다.
#[test]
fn a_note_between_letters_keeps_its_own_look() {
    for hwpx in [false, true] {
        let o = noted(hwpx);
        let before = refs(&open(&o));
        assert_eq!(before.len(), 3, "{before:?}");
        for (what, a, b) in [("낱말만", 0, 3), ("각주를 사이에 두고", 1, 5), ("문단 끝까지", 0, 7)] {
            for props in [strike(true), shade(YELLOW)] {
                let what = format!("hwpx={hwpx} {what} {props:?}");
                let mut e = open(&o);
                set(&mut e, &body(1, a), &body(1, b), props.clone());
                let now = refs(&e);
                let note = now.iter().find(|r| r.0 == before[1].0).expect("각주 자리의 구간");
                assert_eq!((note.1, note.2, note.3, note.4), (700, false, true, before[1].4), "{what}: 각주의 모양");
                assert_eq!((note.5, note.6 == 0xFFFF), (props.strike.is_some(), props.shade.is_some()), "{what}: 각주의 꾸밈");
                let out = saved_and_undone(&mut e, &o, &what);
                assert_eq!(refs(&open(&out)), now, "{what}: 저장본의 구간");
                let off = CharProps { strike: props.strike.map(|_| false), shade: props.shade.map(|_| NO_SHADE.into()), ..CharProps::default() };
                set(&mut e, &body(1, a), &body(1, b), off);
                assert_eq!(refs(&e), before, "{what}: 끔");
                assert!(save(&mut e) == o, "{what}: 켰다 끈 저장본은 받은 파일");
            }
        }
    }
}

/// 문서에 똑같은 모양이 둘이거나 같은 번호로 나뉜 구간이 있어도, 켰다 끄면 받은 번호와 구간으로 돌아간다.
#[test]
fn turning_off_finds_the_received_shapes() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&format_fixture(hwpx)).expect("열기");
        let d = core.document_mut();
        let id = d.sections[0].paragraphs[1].char_shapes[0].char_shape_id;
        let twin = d.doc_info.char_shapes.len() as u32;
        let shape = CharShape { raw_data: None, ..d.doc_info.char_shapes[id as usize].clone() };
        d.doc_info.char_shapes.push(shape);
        d.doc_info.raw_stream = None;
        d.sections[0].paragraphs[1].char_shapes = [(0, id), (2, twin), (4, twin)].map(|(start_pos, char_shape_id)| CharShapeRef { start_pos, char_shape_id }).into();
        d.sections[0].raw_stream = None;
        let o = received(&if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기"), hwpx, false);
        let ids = |e: &DocEngine| -> Vec<_> { e.core_for_test().document().sections[0].paragraphs[1].char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect() };
        let mut e = open(&o);
        let own = ids(&e);
        assert!(own.len() == 3 && own[0].1 != own[1].1 && own[1].1 == own[2].1, "{own:?}");
        for (a, b) in [(0, 7), (2, 4), (1, 3)] {
            let (a, b) = (body(1, a), body(1, b));
            // 켠 차례와 다른 차례로 끈다.
            for props in [strike(true), shade(YELLOW), strike(false), shade(NO_SHADE)] {
                assert_ne!(set(&mut e, &a, &b, props).revision, 0);
            }
            assert_eq!(ids(&e), own, "hwpx={hwpx} {a:?}");
            assert!(save(&mut e) == o, "hwpx={hwpx} {a:?}: 켰다 끈 저장본은 받은 파일");
        }

        // 글이 달랐던 동안의 구간은 지금 글의 자리가 아니다: 그때 칠했다 되돌렸어도 받은 것으로 돌아간다.
        let insert = EditCmd::InsertText { at: body(1, 0), text: "앞에 넣은 글".into() };
        let paint = EditCmd::FormatChars { start: body(1, 0), end: body(1, 5), props: shade(YELLOW) };
        let saved = [vec![insert.clone()], vec![insert, paint]].map(|cmds| {
            let mut e = open(&o);
            e.apply(&cmds, 0).unwrap();
            e.undo(0).unwrap().expect("되돌리기");
            for props in [strike(true), strike(false)] {
                set(&mut e, &body(1, 0), &body(1, 7), props);
            }
            assert_eq!(ids(&e), own, "hwpx={hwpx}: 글이 달랐던 동안의 구간");
            save(&mut e)
        });
        assert!(saved[0] == saved[1], "hwpx={hwpx}: 칠하지 않고 넣었다 되돌린 것과 같다");

        // 칠한 채 앞에 글을 넣고 칠을 지워도 구간은 글과 함께 밀린 채다.
        let mut e = open(&o);
        set(&mut e, &body(1, 0), &body(1, 7), shade(YELLOW));
        e.apply(&[EditCmd::InsertText { at: body(1, 0), text: "넣은 글".into() }], 0).unwrap();
        set(&mut e, &body(1, 0), &body(1, 11), shade(NO_SHADE));
        let mut plain = open(&o);
        plain.apply(&[EditCmd::InsertText { at: body(1, 0), text: "넣은 글".into() }], 0).unwrap();
        assert!(ids(&e).iter().all(|r| ids(&plain).contains(r)), "hwpx={hwpx}: {:?} {:?}", ids(&e), ids(&plain));
    }
}

// ---- 지금 값과 지울 것 ----

/// 흰색·검정 음영은 보이지 않는다: 값은 '없음'이고 섞임으로 세지 않으며, 지우기는 문서를 건드리지 않는다.
#[test]
fn an_unseen_shade_is_no_shade() {
    for color in ["#FFFFFF", "#000000"] {
        let mut n = 0;
        // 문단 1의 글자 2~4만 그 음영이다.
        let o = {
            let mut e = open(&doc(true));
            set(&mut e, &body(1, 2), &body(1, 4), shade(YELLOW));
            with_header(&save(&mut e), |h| {
                n = h.matches("#FFFF00").count();
                h.replace("#FFFF00", color)
            })
        };
        assert_eq!(n, 1);
        let mut e = open(&o);
        assert_eq!(deco(&mut e, &body(1, 0), &body(2, 4)), on(NO_SHADE, false), "{color}: 섞임이 아니다");
        assert_eq!(deco(&mut e, &body(1, 2), &body(1, 4)), on(NO_SHADE, false), "{color}");
        let r = set(&mut e, &body(1, 0), &body(2, 4), shade(NO_SHADE));
        assert_eq!((r.revision, save(&mut e) == o), (0, true), "{color}: 지울 것이 없다");
        // 칠했다 지우면 다시 그 음영이다.
        set(&mut e, &body(1, 2), &body(1, 4), shade(YELLOW));
        set(&mut e, &body(1, 2), &body(1, 4), shade(NO_SHADE));
        assert!(save(&mut e) == o, "{color}: 칠했다 지운 저장본");
    }
}

/// 커서가 칠한 글 안에 있으면 지금 값이 그 이어진 칠의 글자 범위를 말한다(같은 색만, 가장자리는 아니다). 범위를 고르면 말하지 않는다.
#[test]
fn a_caret_in_a_painted_run_knows_the_run() {
    let mut e = open(&doc(false));
    let run = |e: &mut DocEngine, p: &TextPos, i: u32| e.format_state(&at(p, i), &at(p, i)).expect("지금 값").shade_run;
    let (a, b, c) = (Some((0, 3)), Some((3, 5)), Some((5, 7)));
    for (p, want) in [(body(3, 0), vec![None, a, a, None, b, None, c, None]), (cell(0, 1, 0), vec![None, a, a, None, None])] {
        let len = want.len() as u32 - 1;
        set(&mut e, &p, &at(&p, len), shade(YELLOW));
        set(&mut e, &at(&p, 3), &at(&p, len.min(5)), shade(GRAY));
        // 취소선이 갈라도 칠은 하나다.
        set(&mut e, &at(&p, 1), &at(&p, 2), strike(true));
        let runs: Vec<_> = (0..=len).map(|i| run(&mut e, &p, i)).collect();
        assert_eq!(runs, want);
        assert_eq!(e.format_state(&at(&p, 1), &at(&p, 2)).expect("지금 값").shade_run, None);
        set(&mut e, &p, &at(&p, 3), shade(NO_SHADE));
        assert_eq!(run(&mut e, &p, 1), None);
    }
}

/// 한컴에서 칠한 형광펜(글자 모양이 아닌 표지)이 범위에 걸치면 지금 값이 그렇다고 말한다. 음영을 지워도 표지는 그대로이고, 서식까지 붙여도
/// 옮겨 가지 않는다.
#[test]
fn a_hancom_pen_mark_is_reported() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&format_fixture(hwpx)).expect("열기");
        let sec = &mut core.document_mut().sections[0];
        sec.paragraphs[1].range_tags.push(RangeTag { start: 2, end: 4, tag: 2 << 24 | 0xFFFF });
        if hwpx {
            let mark = |i: usize, color: Option<&str>| MarkpenMark { char_idx: i, color: color.map(Into::into), utf16_pos: Some(i as u32) };
            sec.paragraphs[1].markpen_marks = vec![mark(2, Some("#FFFF00")), mark(4, None)];
        }
        sec.raw_stream = None;
        let o = received(&if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기"), hwpx, false);
        let mut e = open(&o);
        let mut pen = |a: TextPos, b: TextPos| e.format_state(&a, &b).expect("지금 값").pen_mark;
        for (a, b, want) in [(0, 2, false), (0, 3, true), (3, 6, true), (4, 6, false), (3, 3, true), (0, 0, false), (6, 6, false)] {
            assert_eq!(pen(body(1, a), body(1, b)), want, "hwpx={hwpx} {a}..{b}");
        }
        assert!(pen(body(0, 1), body(2, 1)) && !pen(body(2, 0), body(3, 1)), "hwpx={hwpx}: 여러 문단");
        let r = set(&mut e, &body(1, 0), &body(1, 6), shade(NO_SHADE));
        assert_eq!((r.revision, save(&mut e) == o), (0, true), "hwpx={hwpx}");
        let (rich, ..) = e.copy_rich(&body(1, 0), &body(1, 6)).expect("뜨기").expect("뜬 것");
        e.apply(&[EditCmd::PasteRich { at: body(2, 1), after: None, clip: 0, rich: Some(rich) }], 0).expect("붙이기");
        let now = e.format_state(&body(2, 0), &body(2, 8)).expect("지금 값");
        assert_eq!((now.pen_mark, now.chars.shade.as_deref()), (false, Some(NO_SHADE)), "hwpx={hwpx}: 붙인 글");
    }
}

/// 잠긴 문단은 바꿀 수 없으므로 섞임에 세지 않는다: 켠 것을 다시 끌 수 있다. 모두 잠겼으면 그 값을 그대로 말한다.
#[test]
fn locked_paragraphs_do_not_make_a_mix() {
    for hwpx in [false, true] {
        let o = lock_paras(doc(hwpx), hwpx, |p| p == 2);
        let mut e = open(&o);
        let all = (body(2, 0), body(3, 4));
        let props = CharProps { bold: Some(true), size: Some(1500), shade: Some(YELLOW.into()), ..strike(true) };
        assert_eq!(set(&mut e, &all.0, &all.1, props).skipped, 1);
        e.apply(&[EditCmd::FormatParas { start: all.0.clone(), end: all.1.clone(), props: ParaProps { align: Some(Align::Center), ..ParaProps::default() } }], 0).expect("가운데");
        let s = e.format_state(&all.0, &all.1).expect("지금 값");
        assert_eq!((s.chars.bold, s.chars.size, s.chars_first.size), (Some(true), Some(1500), 1500), "hwpx={hwpx}");
        assert_eq!((s.chars.strike, s.chars.shade.as_deref()), (Some(true), Some(YELLOW)), "hwpx={hwpx}");
        assert_eq!((s.paras.align, s.paras_first.align, s.locked), (Some(Align::Center), Align::Center, false), "hwpx={hwpx}");
        // 고칠 문단에 고른 글이 없으면 잠긴 글의 값이다.
        assert_eq!(e.format_state(&body(2, 0), &body(3, 0)).expect("지금 값").chars.bold, Some(false));
        let shut = e.format_state(&body(2, 0), &body(2, 3)).expect("지금 값");
        assert_eq!((shut.locked, shut.chars.bold), (true, Some(false)));
    }
}

/// 여러 칸에 한꺼번에 준 모양: 통째로 잠긴 칸은 건너뛰고 세며, 되돌리기 한 번이다. 모두 잠겼으면 그렇게 답한다.
#[test]
fn looks_for_many_cells_skip_the_shut_ones() {
    for hwpx in [false, true] {
        let o = lock_paras(doc(hwpx), hwpx, |p| p == 2);
        let mut e = open(&o);
        let spots = [cell(0, 0, 0), body(2, 0), cell(2, 0, 0)];
        let to_all = |props: &CharProps| spots.iter().map(|p| cmd(p, &at(p, 2), props.clone())).collect::<Vec<_>>();
        let both = CharProps { bold: Some(true), ..shade(YELLOW) };
        let r = e.apply(&to_all(&both), 0).expect("칸마다");
        assert_eq!(r.skipped, 1, "hwpx={hwpx}");
        for (p, want) in spots.iter().zip([YELLOW, NO_SHADE, YELLOW]) {
            assert_eq!(deco(&mut e, p, &at(p, 2)).1.as_deref(), Some(want), "hwpx={hwpx}");
        }
        undo(&mut e);
        assert!(save(&mut e) == o && e.undo(0).expect("되돌리기").is_none());
        let shut = [cmd(&body(2, 0), &body(2, 1), both.clone()), cmd(&body(2, 1), &body(2, 2), both.clone())];
        let rev = e.revision();
        assert_eq!((code(e.apply(&shut, 0)), e.revision()), (ErrorCode::PartLocked, rev));
        // 글을 넣는 묶음은 하나라도 잠기면 모두 하지 않는다.
        let typed = [EditCmd::InsertText { at: body(1, 0), text: "가".into() }, cmd(&body(2, 0), &body(2, 2), both.clone())];
        assert_eq!((code(e.apply(&typed, 0)), save(&mut e) == o), (ErrorCode::PartLocked, true));
    }
}
