//! HWP 원본 보존 병합·검증 시험(T7). `cargo test -p bitgeul-core --all-features --test preserve`
//!
//! testkit 문서를 `DocEngine`으로 고친 뒤 `export_for_save` → `merge` → `verify`.
//! testkit 문서는 rhwp가 만든 것이라 O에 `/RhwpLineSegTags`가 이미 있다. 한컴 문서처럼 그 스트림이 없는
//! 원본이 필요한 시험은 `hancom_like`로 뺀 것을 쓴다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::sync::Arc;

use bitgeul_core::engine::journal::EditJournal;
use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, deflate, strip_line_seg, header_attr, inflate, parse_recs, plain, unit_hash, unit_slices,
    TAG_PARA_LINE_SEG,
};
use bitgeul_core::preserve::{
    merge, verify, BaseFormat, CaptureOptions, CellLock, CtrlShape, EditedLineSeg, InnerUnit, LayoutPolicy,
    MergeReport, ModelShape, Need, ParaLock, PreserveBase, PreserveError, PreserveOptions, TableLock, UnitLock,
    VerifyFailure,
};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{
    edit_fixture, hwp_fixture, locked_hwp_fixture, locked_hwpx_fixture, EditFixture,
};

// ---- 도구 ----

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn pos_in(section: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section, para, offset, cell: Vec::new() }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.to_string() }
}

fn split(at: TextPos) -> EditCmd {
    EditCmd::SplitParagraph { at }
}

fn join(at: TextPos) -> EditCmd {
    EditCmd::JoinWithPrevious { at }
}

fn delete(from: TextPos, to: TextPos) -> EditCmd {
    EditCmd::DeleteRange { from, to }
}

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn plain_fixture(pages: u32) -> Vec<u8> {
    edit_fixture(EditFixture::Plain { pages })
}

/// CFB 스트림을 갈아 쓰거나(Some) 지운(None) 사본.
fn rebuild(bytes: &[u8], edits: &[(&str, Option<Vec<u8>>)]) -> Vec<u8> {
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes.to_vec())).expect("CFB");
    for (name, data) in edits {
        match data {
            Some(d) => {
                let parent = std::path::Path::new(name).parent().expect("부모");
                if !c.exists(parent) {
                    c.create_storage_all(parent).expect("저장소");
                }
                c.create_stream(name).expect("스트림").write_all(d).expect("쓰기")
            }
            None => c.remove_stream(name).expect("지우기"),
        }
    }
    c.flush().expect("flush");
    c.into_inner().into_inner()
}

/// 한컴이 만든 문서처럼: `/RhwpLineSegTags`를 빼고, `compressed`가 false면 레코드 스트림을 풀고
/// FileHeader 압축 비트를 끈다.
fn hancom_like(bytes: &[u8], keep_compressed: bool) -> Vec<u8> {
    let s = cfb_streams(bytes).unwrap();
    let mut edits: Vec<(&str, Option<Vec<u8>>)> = vec![("/RhwpLineSegTags", None)];
    if !keep_compressed {
        let mut fh = s["/FileHeader"].clone();
        fh[36] &= !1;
        edits.push(("/FileHeader", Some(fh)));
        for name in s.keys().filter(|n| *n == "/DocInfo" || n.starts_with("/BodyText/")) {
            edits.push((name.as_str(), Some(inflate(&s[name]).unwrap())));
        }
    }
    let out = rebuild(bytes, &edits);
    assert!(DocEngine::open(&out).is_ok(), "고친 시험 문서가 열려야 한다");
    out
}

fn streams(b: &[u8]) -> BTreeMap<String, Vec<u8>> {
    cfb_streams(b).expect("CFB 스트림")
}

/// 풀린 레코드 스트림.
fn rec_stream(b: &[u8], name: &str) -> Vec<u8> {
    let s = streams(b);
    plain(&s, name, compressed(&s).unwrap()).expect("레코드 스트림")
}

fn section_units(b: &[u8], sec: u32) -> Vec<Vec<u8>> {
    let p = rec_stream(b, &format!("/BodyText/Section{sec}"));
    unit_slices(&p).unwrap().into_iter().map(<[u8]>::to_vec).collect()
}

/// 줄 배치(PARA_LINE_SEG, PARA_HEADER 줄 수) 밖은 같은가.
fn same_outside_layout(a: &[u8], b: &[u8]) -> bool {
    unit_hash(a).unwrap().masked == unit_hash(b).unwrap().masked
}

fn save(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>, MergeReport) {
    save_with(e, &PreserveOptions::default())
}

fn save_with(e: &mut DocEngine, opt: &PreserveOptions) -> (SaveSnapshot, Vec<u8>, MergeReport) {
    let snap = e.export_for_save().expect("내보내기");
    let (out, report) = merge(&snap.base, &snap.r1, &snap.journal, opt).expect("병합");
    (snap, out, report)
}

fn verify_ok(snap: &SaveSnapshot, out: &[u8]) {
    let r = verify(out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    assert_eq!(r.page_count, r.r1_page_count);
}

/// 출력 단위 `out[i]`가 원본 `o[map[i]]`과 같거나(줄 배치만 다른 것 허용) — `changed`에 든 원본 번호와 새 문단은 뺀다.
/// 줄 배치만 다른 단위 수를 돌려준다.
fn assert_untouched_preserved(o: &[Vec<u8>], out: &[Vec<u8>], map: &[Option<u32>], changed: &[u32]) -> u32 {
    assert_eq!(out.len(), map.len(), "출력 단위 수 = 지도 길이");
    let mut layout_only = 0;
    for (i, m) in map.iter().enumerate() {
        let Some(oi) = m else { continue };
        if changed.contains(oi) {
            continue;
        }
        let (a, b) = (&o[*oi as usize], &out[i]);
        if a != b {
            assert!(same_outside_layout(a, b), "출력 단위 {i}(원본 {oi})가 줄 배치 밖에서 다르다");
            layout_only += 1;
        }
    }
    layout_only
}

fn identity(n: usize) -> Vec<Option<u32>> {
    (0..n as u32).map(Some).collect()
}

// ---- 계획서 시험 ----

#[test]
fn untouched_units_are_byte_identical() {
    let o = plain_fixture(3);
    let mut e = open(&o);
    e.apply(&[insert(pos(5, 2), "고침")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    assert_eq!(ou.len(), xu.len());
    assert_ne!(ou[5], xu[5], "고친 문단은 R1");
    let layout = assert_untouched_preserved(&ou, &xu, &identity(ou.len()), &[5]);
    assert_eq!(report.grafted, layout, "줄 배치만 다른 단위 수 = grafted");
    assert_eq!(report.rewritten, 1);
    assert_eq!(report.kept + report.grafted + report.rewritten, ou.len() as u32);
    verify_ok(&snap, &out);
}

#[test]
fn docinfo_tag16_always_original() {
    let o = hancom_like(&plain_fixture(2), true);
    let mut e = open(&o);
    e.apply(&[insert(pos(3, 0), "가나다")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    // rhwp는 편집 뒤 문서 속성(태그 16)에 커서를 찍는다. R1 DocInfo는 O와 다를 수 있지만 출력은 O다.
    assert_eq!(rec_stream(&out, "/DocInfo"), rec_stream(&o, "/DocInfo"));
    assert!(report.docinfo_original);
    verify_ok(&snap, &out);
}

#[test]
fn rhwp_linesegtags_dropped() {
    let o = hancom_like(&plain_fixture(2), true);
    assert!(!streams(&o).contains_key("/RhwpLineSegTags"));
    let mut e = open(&o);
    e.apply(&[insert(pos(1, 1), "넣음")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    assert!(streams(&snap.r1).contains_key("/RhwpLineSegTags"), "R1에는 rhwp 표지 스트림이 있다");
    assert!(!streams(&out).contains_key("/RhwpLineSegTags"));
    assert!(report.dropped_streams.iter().any(|n| n == "/RhwpLineSegTags"));
    verify_ok(&snap, &out);
}

#[test]
fn non_record_streams_identical() {
    let o = hancom_like(&plain_fixture(2), true);
    let mut e = open(&o);
    e.apply(&[insert(pos(4, 0), "앞"), split(pos(6, 2))], 0).unwrap();
    let (_snap, out, _) = save(&mut e);
    let (so, sx) = (streams(&o), streams(&out));
    assert_eq!(so.keys().collect::<Vec<_>>(), sx.keys().collect::<Vec<_>>(), "스트림 이름 집합이 같다");
    for (name, data) in &so {
        if name == "/DocInfo" || name.starts_with("/BodyText/") {
            continue;
        }
        assert_eq!(&sx[name], data, "{name}은 바이트까지 같다");
    }
}

#[test]
fn multi_command_then_save() {
    let o = plain_fixture(3);
    let mut e = open(&o);
    // 원본 30문단. 앞쪽(0~9)은 손대지 않고, 10~19에서 섞어 고친다.
    let requests: Vec<Vec<EditCmd>> = vec![
        vec![insert(pos(12, 0), "가")],
        vec![insert(pos(12, 1), "나")],
        vec![split(pos(13, 3))],                              // 13 → 13, 14(새)
        vec![insert(pos(14, 0), "새 문단 ")],
        vec![delete(pos(15, 2), pos(17, 1))],                 // 원본 14·15·16 → 15(원본 14)에 합쳐짐
        vec![join(pos(17, 0))],                               // 원본 18을 16(원본 17)에 합침
        vec![insert(pos(10, 3), "\t탭")],
        vec![delete(pos(11, 0), pos(11, 2))],
        vec![split(pos(18, 0)), insert(pos(18, 0), "빈 문단에 글")], // 18 = 원본 20
        vec![insert(pos(25, 1), "끝쪽")],                    // 25 = 원본 26
    ];
    for (i, r) in requests.iter().enumerate() {
        e.apply(r, i as u64 * 2000).unwrap_or_else(|err| panic!("요청 {i}: {err:?}"));
    }
    let (snap, out, report) = save(&mut e);
    verify_ok(&snap, &out);
    let map = snap.journal.section(0).expect("구역 0 지도").to_vec();
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    // 글을 고친 원본 문단(지도에는 Some으로 남는다).
    let mut changed: Vec<u32> = Vec::new();
    for (i, m) in map.iter().enumerate() {
        if let Some(oi) = m {
            if !same_outside_layout(&ou[*oi as usize], &xu[i]) {
                changed.push(*oi);
            }
        }
    }
    // 손대지 않은 원본 문단: 0~9, 19, 21~29(26 제외). 15·16·18은 지워지거나 합쳐졌고 20은 처음에서 나눴다.
    for untouched in (0..10).chain([19]).chain(21..30).filter(|p| *p != 26) {
        assert!(!changed.contains(&untouched), "원본 문단 {untouched}은 고치지 않았는데 다르다");
        assert!(map.contains(&Some(untouched)), "원본 문단 {untouched}이 지도에 남아 있어야 한다");
    }
    assert_untouched_preserved(&ou, &xu, &map, &changed);
    assert!(report.rewritten >= 1);
}

#[test]
fn undo_to_clean_saves_original_bytes() {
    let o = plain_fixture(2);
    let mut e = open(&o);
    e.apply(&[insert(pos(3, 1), "가")], 0).unwrap();
    assert!(e.undo(0).unwrap().is_some(), "되돌릴 것이 있어야 한다");
    let (snap, out, report) = save(&mut e);
    assert_eq!(out, o, "출력 파일 바이트 = O 바이트");
    assert_eq!(report.rewritten, 0);
    verify_ok(&snap, &out);
}

#[test]
fn cell_edit_saves() {
    let o = edit_fixture(EditFixture::Table);
    let mut e = open(&o);
    let at = TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
    e.apply(&[insert(at, "칸에 넣음")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    assert_eq!(ou.len(), xu.len());
    assert_ne!(ou[1], xu[1], "표 문단 단위는 R1");
    let r1u = section_units(&snap.r1, 0);
    assert_eq!(xu[1], r1u[1]);
    assert_untouched_preserved(&ou, &xu, &identity(ou.len()), &[1]);
    assert_eq!(report.rewritten, 1);
    verify_ok(&snap, &out);
}

#[test]
fn merge_refuses_new_section_stream() {
    let o = plain_fixture(1);
    let mut e = open(&o);
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let sec0 = streams(&snap.r1)["/BodyText/Section0"].clone();
    let fake = rebuild(&snap.r1, &[("/BodyText/Section1", Some(sec0))]);
    let got = merge(&snap.base, &fake, &snap.journal, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::NewSection);
}

#[test]
fn verify_detects_text_mismatch() {
    let o = plain_fixture(2);
    let mut e = open(&o);
    e.apply(&[insert(pos(3, 0), "가")], 0).unwrap();
    let (snap, out, _) = save(&mut e);
    let mut wrong = snap.text.clone();
    wrong[7].push('!');
    assert_eq!(verify(&out, &snap.r1, &wrong, &snap.pictures, &snap.shapes).unwrap_err(), VerifyFailure::Text { index: 7 });
    let mut short = snap.text.clone();
    short.pop();
    assert_eq!(
        verify(&out, &snap.r1, &short, &snap.pictures, &snap.shapes).unwrap_err(),
        VerifyFailure::Text { index: snap.text.len() - 1 }
    );
    assert_eq!(verify(&out[..out.len() / 2], &snap.r1, &snap.text, &snap.pictures, &snap.shapes).unwrap_err(), VerifyFailure::DoesNotOpen);
    assert_eq!(verify(b"hello", &snap.r1, &snap.text, &snap.pictures, &snap.shapes).unwrap_err(), VerifyFailure::DoesNotOpen);
}

#[test]
fn export_refused_while_composing() {
    let mut e = open(&plain_fixture(1));
    e.compose(&pos(1, 0), "ㄱ").expect("조합");
    assert!(e.is_composing());
    let err = e.export_for_save().unwrap_err();
    assert_eq!(err.code, ErrorCode::EditFailed);
    assert_eq!(err.detail, "composing");
}

// ---- 더한 시험 ----

#[test]
fn export_without_edits_merges_to_original() {
    let o = plain_fixture(2);
    let mut e = open(&o);
    let (snap, out, report) = save(&mut e);
    assert_eq!(out, o);
    assert_eq!(report, MergeReport { docinfo_original: true, ..MergeReport::default() });
    verify_ok(&snap, &out);
    // 두 번째 저장은 같은 기준을 다시 쓴다.
    e.apply(&[insert(pos(0, 0), "가")], 0).unwrap();
    let snap2 = e.export_for_save().unwrap();
    assert!(Arc::ptr_eq(&snap.base, &snap2.base));
}

#[test]
fn second_save_reuses_base_and_keeps_preserving() {
    let o = plain_fixture(2);
    let mut e = open(&o);
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let (s1, _, _) = save(&mut e);
    e.apply(&[insert(pos(8, 0), "나")], 0).unwrap();
    let (s2, out, report) = save(&mut e);
    assert!(Arc::ptr_eq(&s1.base, &s2.base));
    assert!(s2.revision > s1.revision);
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    assert_untouched_preserved(&ou, &xu, &identity(ou.len()), &[2, 8]);
    assert_eq!(report.rewritten, 2);
    verify_ok(&s2, &out);
}

#[test]
fn edit_first_paragraph_with_section_def() {
    let o = plain_fixture(2);
    let mut e = open(&o);
    e.apply(&[insert(pos(0, 0), "첫 문단 앞에")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    assert_ne!(ou[0], xu[0]);
    assert_eq!(xu[0], section_units(&snap.r1, 0)[0], "고친 첫 문단(구역 정의 포함)은 R1 단위");
    assert_untouched_preserved(&ou, &xu, &identity(ou.len()), &[0]);
    assert_eq!(report.rewritten, 1);
    verify_ok(&snap, &out);
}

#[test]
fn edit_last_paragraph() {
    let o = plain_fixture(2);
    let last = (section_units(&o, 0).len() - 1) as u32;
    let mut e = open(&o);
    e.apply(&[insert(pos(last, 3), "끝 문단")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    assert_ne!(ou[last as usize], xu[last as usize]);
    assert_untouched_preserved(&ou, &xu, &identity(ou.len()), &[last]);
    assert_eq!(report.rewritten, 1);
    verify_ok(&snap, &out);
}

#[test]
fn split_adds_unit_and_neighbours_survive() {
    let o = plain_fixture(2);
    let mut e = open(&o);
    e.apply(&[split(pos(4, 3))], 0).unwrap();
    let (snap, out, _) = save(&mut e);
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    assert_eq!(xu.len(), ou.len() + 1);
    let map = snap.journal.section(0).unwrap().to_vec();
    assert_eq!(map[5], None);
    // 앞 0~3은 바이트까지(줄 배치도 앞쪽이라 그대로), 뒤는 줄 배치 밖 같음.
    for i in 0..4 {
        assert_eq!(xu[i], ou[i], "나눈 문단 앞 단위 {i}");
    }
    assert_untouched_preserved(&ou, &xu, &map, &[4]);
    for i in 6..xu.len() {
        assert!(same_outside_layout(&xu[i], &ou[i - 1]), "나눈 문단 뒤 단위 {i}");
    }
    verify_ok(&snap, &out);
}

#[test]
fn join_removes_unit_and_neighbours_survive() {
    let o = plain_fixture(2);
    let mut e = open(&o);
    e.apply(&[join(pos(6, 0))], 0).unwrap();
    let (snap, out, _) = save(&mut e);
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    assert_eq!(xu.len() + 1, ou.len());
    let map = snap.journal.section(0).unwrap().to_vec();
    assert!(!map.contains(&Some(6)));
    for i in 0..5 {
        assert_eq!(xu[i], ou[i], "합친 문단 앞 단위 {i}");
    }
    assert_untouched_preserved(&ou, &xu, &map, &[5]);
    for i in 6..xu.len() {
        assert!(same_outside_layout(&xu[i], &ou[i + 1]), "합친 문단 뒤 단위 {i}");
    }
    verify_ok(&snap, &out);
}

#[test]
fn untouched_section_stream_identical() {
    let o = hancom_like(&edit_fixture(EditFixture::TwoSections), true);
    let mut e = open(&o);
    e.apply(&[insert(pos_in(1, 1, 0), "둘째 구역 고침")], 0).unwrap();
    let (snap, out, _) = save(&mut e);
    assert!(snap.journal.section(0).is_none());
    assert_eq!(streams(&out)["/BodyText/Section0"], streams(&o)["/BodyText/Section0"]);
    let (ou, xu) = (section_units(&o, 1), section_units(&out, 1));
    assert_untouched_preserved(&ou, &xu, &identity(ou.len()), &[1]);
    verify_ok(&snap, &out);
}

#[test]
fn uncompressed_original_stays_uncompressed() {
    let o = hancom_like(&plain_fixture(2), false);
    let so = streams(&o);
    assert!(!compressed(&so).unwrap());
    let mut e = open(&o);
    e.apply(&[insert(pos(5, 1), "압축 안 된 문서")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    let sx = streams(&out);
    assert_eq!(header_attr(&sx).unwrap(), header_attr(&so).unwrap());
    // 풀지 않은 스트림이 그대로 레코드로 읽힌다.
    parse_recs(&sx["/BodyText/Section0"]).expect("압축 없이 쓴 구역");
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    assert_untouched_preserved(&ou, &xu, &identity(ou.len()), &[5]);
    assert_eq!(report.rewritten, 1);
    assert!(report.docinfo_original);
    verify_ok(&snap, &out);

    // rhwp는 O의 압축 플래그를 따라 쓰지만, R1이 압축돼 와도 출력은 O 플래그(압축 없음)를 따른다.
    let r1c = recompress(&snap.r1);
    assert!(compressed(&streams(&r1c)).unwrap());
    let (out2, _) = merge(&snap.base, &r1c, &snap.journal, &PreserveOptions::default()).unwrap();
    assert_eq!(out2, out);
}

/// 압축 안 된 HWP를 압축한 사본(FileHeader 비트 0, DocInfo·BodyText를 raw deflate).
fn recompress(bytes: &[u8]) -> Vec<u8> {
    let s = cfb_streams(bytes).unwrap();
    let mut fh = s["/FileHeader"].clone();
    fh[36] |= 1;
    let mut edits: Vec<(&str, Option<Vec<u8>>)> = vec![("/FileHeader", Some(fh))];
    for name in s.keys().filter(|n| *n == "/DocInfo" || n.starts_with("/BodyText/")) {
        edits.push((name.as_str(), Some(deflate(&s[name]))));
    }
    rebuild(bytes, &edits)
}

#[test]
fn compressed_original_stays_compressed() {
    let o = hancom_like(&plain_fixture(2), true);
    let mut e = open(&o);
    e.apply(&[insert(pos(5, 1), "압축 문서")], 0).unwrap();
    let (snap, out, _) = save(&mut e);
    let sx = streams(&out);
    assert!(compressed(&sx).unwrap());
    inflate(&sx["/BodyText/Section0"]).expect("압축해 쓴 구역");
    verify_ok(&snap, &out);
}

/// R0'와 같은 R1 단위는 O 단위를 쓴다 — O가 R0'와 바이트로 달라도(한컴 문서). 되돌려 깨끗해진 구역의 규칙.
#[test]
fn clean_units_take_original_bytes_even_when_o_differs_from_r0() {
    let fixture = plain_fixture(2);
    let mut e = open(&fixture);
    e.keep_r0_for_test();
    e.apply(&[insert(pos(5, 0), "가")], 0).unwrap();
    let r0 = e.r0_for_test().expect("R0'").to_vec();
    let snap = e.export_for_save().unwrap();

    // O': 단위 2의 PARA_HEADER 인스턴스 번호(바이트 18..22)만 바꾼 원본. 글은 같다.
    let mut sec = rec_stream(&fixture, "/BodyText/Section0");
    let u2_start = {
        let us = unit_slices(&sec).unwrap();
        us[0].len() + us[1].len()
    };
    let body = u2_start + 4 + 18;
    sec[body] ^= 0x5a;
    let o2 = rebuild(&fixture, &[("/BodyText/Section0", Some(deflate(&sec)))]);
    let base = PreserveBase::capture(BaseFormat::Hwp, Arc::from(&o2[..]), &r0).unwrap();
    let ou = section_units(&o2, 0);

    // (가) 되돌려 깨끗해진 구역: 지도는 항등(손댐), R1 = R0'. 출력 = O' 바이트 그대로.
    let mut j = EditJournal::new(1);
    j.touch(0, ou.len() as u32);
    let (out, report) = merge(&base, &r0, &j, &PreserveOptions::default()).unwrap();
    assert_eq!(out, o2, "깨끗한 구역은 원본 바이트");
    assert_eq!(report.rewritten, 0);
    assert_eq!(report.kept, ou.len() as u32);

    // (나) 손대지 않은 구역(지도 None)도 같다.
    let (out, _) = merge(&base, &r0, &EditJournal::new(1), &PreserveOptions::default()).unwrap();
    assert_eq!(out, o2);

    // (다) 실제 편집 R1: 단위 2는 R1이 아니라 O' 단위, 단위 5만 R1.
    let (out, report) = merge(&base, &snap.r1, &snap.journal, &PreserveOptions::default()).unwrap();
    let (xu, r1u) = (section_units(&out, 0), section_units(&snap.r1, 0));
    assert_eq!(xu[2], ou[2]);
    assert_ne!(xu[2], r1u[2]);
    assert_eq!(xu[5], r1u[5]);
    assert_eq!(report.rewritten, 1);
}

/// 되돌리기 없이 손으로 되돌림(넣고 같은 자리 지우기): 출력 = O 바이트. T5 시험의 앞선 확인.
#[test]
fn manual_inverse_edit_saves_original_bytes() {
    let o = plain_fixture(2);
    let mut e = open(&o);
    e.apply(&[insert(pos(3, 1), "가")], 0).unwrap();
    e.apply(&[delete(pos(3, 1), pos(3, 2))], 5000).unwrap();
    assert!(e.journal().is_touched());
    let (snap, out, report) = save(&mut e);
    assert_eq!(report.rewritten, 0);
    assert_eq!(out, o, "출력 파일 바이트 = O 바이트");
    verify_ok(&snap, &out);
}

#[test]
fn journal_length_mismatch_is_refused() {
    let o = plain_fixture(1);
    let mut e = open(&o);
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let n = section_units(&o, 0).len() as u32;
    let opt = PreserveOptions::default();
    let mut longer = EditJournal::new(1);
    longer.touch(0, n);
    longer.split(0, 3);
    assert_eq!(merge(&snap.base, &snap.r1, &longer, &opt).unwrap_err(), PreserveError::UnitCount { section: 0 });
    let mut shorter = EditJournal::new(1);
    shorter.touch(0, n);
    shorter.join(0, 3);
    assert_eq!(merge(&snap.base, &snap.r1, &shorter, &opt).unwrap_err(), PreserveError::UnitCount { section: 0 });
    // 원본 번호가 범위 밖.
    let mut out_of_range = EditJournal::new(1);
    out_of_range.touch(0, n + 1);
    out_of_range.join(0, 0);
    assert_eq!(
        merge(&snap.base, &snap.r1, &out_of_range, &opt).unwrap_err(),
        PreserveError::UnitCount { section: 0 }
    );
}

#[test]
fn broken_inputs_are_errors_not_panics() {
    let o = plain_fixture(1);
    let mut e = open(&o);
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let opt = PreserveOptions::default();
    let m = |r1: &[u8]| merge(&snap.base, r1, &snap.journal, &opt);

    assert!(matches!(m(&[]), Err(PreserveError::Parse(_))));
    assert!(matches!(m(b"hello"), Err(PreserveError::Parse(_))));
    for cut in [8, 512, snap.r1.len() / 3, snap.r1.len() / 2, snap.r1.len() - 1] {
        assert!(m(&snap.r1[..cut]).is_err(), "잘린 R1({cut}B)");
    }
    // 레코드 길이가 스트림을 넘는 구역.
    let mut sec = rec_stream(&snap.r1, "/BodyText/Section0");
    sec.truncate(sec.len() - 3);
    let bad = rebuild(&snap.r1, &[("/BodyText/Section0", Some(deflate(&sec)))]);
    assert!(matches!(m(&bad), Err(PreserveError::Parse(_))));
    // 압축이 깨진 구역.
    let bad = rebuild(&snap.r1, &[("/BodyText/Section0", Some(vec![0xff; 40]))]);
    assert!(matches!(m(&bad), Err(PreserveError::Parse(_))));
    // DocInfo가 깨짐.
    let mut di = rec_stream(&snap.r1, "/DocInfo");
    di.truncate(di.len() - 1);
    let bad = rebuild(&snap.r1, &[("/DocInfo", Some(deflate(&di)))]);
    assert!(matches!(m(&bad), Err(PreserveError::Parse(_))));
    // 원본이 깨진 기준.
    let mut broken_base = (*snap.base).clone();
    broken_base.orig = Arc::from(&o[..o.len() / 2]);
    assert!(merge(&broken_base, &snap.r1, &snap.journal, &opt).is_err());
    // R0'가 깨졌으면 기준을 만들지 않는다.
    assert!(PreserveBase::capture(BaseFormat::Hwp, Arc::from(&o[..]), &o[..100]).is_err());
}

#[test]
fn edited_lineseg_options() {
    let o = hancom_like(&plain_fixture(1), true);
    let mut e = open(&o);
    e.apply(&[insert(pos(3, 2), "줄 배치 시험")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let r1u = section_units(&snap.r1, 0);

    let strip = PreserveOptions { edited_lineseg: EditedLineSeg::Strip, ..PreserveOptions::default() };
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &strip).unwrap();
    let u = &section_units(&out, 0)[3];
    let recs = parse_recs(u).unwrap();
    assert!(!recs.iter().any(|r| r.tag == TAG_PARA_LINE_SEG && r.level == 1));
    assert_eq!(&u[recs[0].body + 16..recs[0].body + 18], &[0, 0]);
    assert_eq!(*u, strip_line_seg(&r1u[3]).unwrap());

    let clear = PreserveOptions { edited_lineseg: EditedLineSeg::ClearBit31, ..PreserveOptions::default() };
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &clear).unwrap();
    let u = &section_units(&out, 0)[3];
    for r in parse_recs(u).unwrap().iter().filter(|r| r.tag == TAG_PARA_LINE_SEG && r.level == 1) {
        for item in u[r.body..r.end].chunks(36) {
            assert_eq!(item[35] & 0x80, 0);
        }
    }
    assert!(same_outside_layout(u, &r1u[3]));
    // 둘 다 rhwp가 다시 연다.
    for opt in [strip, clear] {
        let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &opt).unwrap();
        assert!(DocEngine::open(&out).is_ok());
    }
}

#[test]
fn keep_original_layout_policy_never_grafts() {
    let o = plain_fixture(2);
    let mut e = open(&o);
    e.apply(&[split(pos(2, 2))], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let keep = PreserveOptions { layout: LayoutPolicy::KeepOriginal, ..PreserveOptions::default() };
    let (out, report) = merge(&snap.base, &snap.r1, &snap.journal, &keep).unwrap();
    assert_eq!(report.grafted, 0);
    let map = snap.journal.section(0).unwrap().to_vec();
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    for (i, m) in map.iter().enumerate() {
        if let Some(oi) = m {
            if *oi != 2 {
                assert_eq!(xu[i], ou[*oi as usize], "KeepOriginal은 손대지 않은 단위를 바이트까지 둔다");
            }
        }
    }
    assert!(DocEngine::open(&out).is_ok());
}

/// 본문이 `/ViewText`에 있는 원본(배포용 비트가 없어도)은 BodyText를 고쳐도 소용없으므로 거절한다.
#[test]
fn view_text_original_is_refused() {
    let o = plain_fixture(1);
    let mut e = open(&o);
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let sec0 = streams(&o)["/BodyText/Section0"].clone();
    let mut with_view = (*snap.base).clone();
    with_view.orig = Arc::from(&rebuild(&o, &[("/ViewText/Section0", Some(sec0))])[..]);
    let got = merge(&with_view, &snap.r1, &snap.journal, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::Unsupported);
}

/// HWPX 기준은 T10부터 만든다. zip이 아닌 R0'면 해석 실패로 거절한다(시험은 `tests/hwpx_save.rs`).
#[test]
fn hwpx_capture_rejects_non_zip() {
    let r = PreserveBase::capture(BaseFormat::Hwpx, Arc::from(&b"x"[..]), b"x");
    assert!(matches!(r.unwrap_err(), PreserveError::Parse(_)));
}

/// 열 때 검사(T10)와 병합의 `/ViewText` 판정이 같다: 병합이 거절하는 원본은 열 때도 거른다.
#[test]
fn precheck_agrees_with_merge_on_view_text() {
    let o = plain_fixture(1);
    assert_eq!(bitgeul_core::preserve::precheck(BaseFormat::Hwp, &o), Ok(()));
    let sec0 = streams(&o)["/BodyText/Section0"].clone();
    let with_view = rebuild(&o, &[("/ViewText/Section0", Some(sec0))]);
    assert_eq!(bitgeul_core::preserve::precheck(BaseFormat::Hwp, &with_view), Err(PreserveError::Unsupported));
    let no_body = rebuild(&o, &[("/BodyText/Section0", None)]);
    assert!(matches!(bitgeul_core::preserve::precheck(BaseFormat::Hwp, &no_body), Err(PreserveError::Parse(_))));
}

// ---- 잠긴 단위(T10b) ----

fn para_texts(e: &DocEngine) -> Vec<String> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.clone()).collect()
}

fn locked_code(e: &mut DocEngine, cmds: &[EditCmd]) -> ErrorCode {
    let (rev, before) = (e.revision(), para_texts(e));
    let err = e.apply(cmds, 0).expect_err("잠긴 문단은 고칠 수 없다");
    assert_eq!(e.revision(), rev, "{cmds:?}: 문서는 그대로");
    assert_eq!(para_texts(e), before, "{cmds:?}: 글은 그대로");
    err.code
}

/// 문단 1이 잠긴 hwp: 그 문단을 건드리는 명령은 모두 `PART_LOCKED`, 다른 문단은 고쳐지고 저장에서 잠긴 단위는 O 바이트.
#[test]
fn locked_hwp_paragraph_is_refused_and_kept() {
    let o = locked_hwp_fixture();
    let mut e = open(&o);
    assert!(e.editability().editable);
    assert!(e.base_for_test().is_none(), "기준은 첫 고침 때 만든다");
    for cmds in [
        vec![insert(pos(1, 0), "가")],
        vec![split(pos(1, 2))],
        vec![join(pos(1, 0))],
        vec![join(pos(2, 0))],
        vec![delete(pos(0, 1), pos(2, 1))],
        vec![delete(pos(1, 0), pos(1, 2))],
        // 둘째 명령에서 걸리면 첫 명령도 되돌린다.
        vec![insert(pos(0, 0), "앞"), insert(pos(1, 0), "가")],
    ] {
        assert_eq!(locked_code(&mut e, &cmds), ErrorCode::PartLocked, "{cmds:?}");
    }
    let base = e.base_for_test().expect("기준");
    assert_eq!(base.locks[0].iter().filter(|l| !matches!(l, UnitLock::Open)).count(), 1);
    assert!(!base.unit_open(0, 1));
    // 조합도 막는다.
    assert_eq!(e.compose(&pos(1, 0), "가").unwrap_err().code, ErrorCode::PartLocked);
    assert!(!e.is_composing());

    // 다른 문단은 된다. 문단 0 끝에서 나누면 새 문단(지도 None)은 고칠 수 있고, 잠긴 문단은 2로 밀린다.
    e.apply(&[insert(pos(0, 0), "앞")], 0).unwrap();
    let len0 = para_texts(&e)[0].chars().count() as u32;
    e.apply(&[split(pos(0, len0))], 0).unwrap();
    e.apply(&[insert(pos(1, 0), "새 문단")], 0).unwrap();
    assert_eq!(locked_code(&mut e, &[insert(pos(2, 0), "가")]), ErrorCode::PartLocked);
    e.apply(&[insert(pos(3, 0), "뒤")], 0).unwrap();
    // 되돌리기·다시 하기는 막지 않는다.
    e.undo(10_000).unwrap().expect("되돌림");
    e.redo(20_000).unwrap().expect("다시 함");

    let (snap, out, _) = save(&mut e);
    verify_ok(&snap, &out);
    let (ou, xu) = (section_units(&o, 0), section_units(&out, 0));
    // 잠긴 단위는 O 바이트(위 문단이 늘어 줄 배치만 R1 것을 이식할 수 있다).
    assert!(same_outside_layout(&xu[2], &ou[1]), "잠긴 단위는 O 바이트 그대로");
    assert!(DocEngine::open(&out).is_ok());
}

/// 저장 병합의 이중 안전: 잠김 검사를 건너뛰어 잠긴 문단을 고치면 병합이 `Locked`로 거절한다.
#[test]
fn locked_hwp_unit_rewrite_is_refused_by_merge() {
    let o = locked_hwp_fixture();
    let mut e = open(&o);
    e.force_skip_locks_for_test();
    e.apply(&[insert(pos(1, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let got = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::Locked { section: 0 });
    // 잠긴 문단을 지워도(빠진 O 단위) 거절한다.
    let mut e = open(&o);
    e.force_skip_locks_for_test();
    e.apply(&[join(pos(2, 0)), join(pos(1, 0))], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let got = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::Locked { section: 0 });
}

// ---- M3a T1: 단위 잠금 지도 규약 ----

fn step(control: u32, cell: u32, para: u32) -> CellStep {
    CellStep { control, cell, para }
}

/// 문서를 한 번 고쳐 R0'를 얻는다(문단 0 앞에 글을 넣는다. 잠긴 문서도 문단 0은 열려 있다).
fn r0_of(bytes: &[u8]) -> Vec<u8> {
    let mut e = open(bytes);
    e.keep_r0_for_test();
    e.apply(&[insert(pos(0, 0), "가")], 0).unwrap();
    e.r0_for_test().expect("R0'").to_vec()
}

#[test]
fn capture_with_off_equals_capture() {
    for (fmt, o) in [
        (BaseFormat::Hwp, hwp_fixture(2)),
        (BaseFormat::Hwp, locked_hwp_fixture()),
        (BaseFormat::Hwpx, locked_hwpx_fixture()),
    ] {
        let r0 = r0_of(&o);
        let orig: Arc<[u8]> = Arc::from(&o[..]);
        let a = PreserveBase::capture(fmt, orig.clone(), &r0).unwrap();
        let b = PreserveBase::capture_with(fmt, orig, &r0, None, CaptureOptions::OFF).unwrap();
        assert_eq!(a.locks, b.locks);
        assert_eq!(a.sections, b.sections);
        assert_eq!(a.paras, b.paras);
        assert_eq!(a.options, CaptureOptions::OFF);
        assert_eq!(b.inner_r0_bytes(), 0);
        assert!(a.locks.iter().flatten().all(|l| !matches!(l, UnitLock::Inner(_))));
    }
    let o = locked_hwp_fixture();
    let lb = PreserveBase::capture(BaseFormat::Hwp, Arc::from(&o[..]), &r0_of(&o)).unwrap();
    assert!(matches!(lb.unit_lock(0, 1), UnitLock::Locked));
    assert!(matches!(lb.unit_lock(0, 0), UnitLock::Open));
    assert!(matches!(lb.unit_lock(7, 0), UnitLock::Locked), "모르는 번호는 잠김");
    assert_eq!(lb.inner_r0_bytes(), 0);
    let ox = locked_hwpx_fixture();
    let xb = PreserveBase::capture(BaseFormat::Hwpx, Arc::from(&ox[..]), &r0_of(&ox)).unwrap();
    assert!(matches!(xb.unit_lock(0, 1), UnitLock::Locked));
}

fn base_of(o: &[u8], fmt: BaseFormat) -> PreserveBase {
    PreserveBase::capture(fmt, Arc::from(o), &r0_of(o)).unwrap()
}

#[test]
fn lock_at_on_open_and_locked_units() {
    let o = locked_hwp_fixture();
    let b = base_of(&o, BaseFormat::Hwp);
    assert!(!b.lock_at(0, 0, &[], Need::Text) && !b.lock_at(0, 0, &[], Need::Whole));
    assert!(!b.lock_at(0, 0, &[step(0, 0, 0)], Need::Text), "Open 단위 안은 어디든 열림");
    assert!(b.lock_at(0, 1, &[], Need::Text) && b.lock_at(9, 0, &[], Need::Text) && b.lock_at(0, 999, &[], Need::Text));
    assert!(b.unit_open(0, 0) && !b.unit_open(0, 1) && !b.unit_open(9, 0));
    assert!(!b.all_locked());
}

#[test]
fn lock_at_walks_inner_map() {
    let o = hwp_fixture(1);
    let mut b = base_of(&o, BaseFormat::Hwp);
    let open_p = ParaLock { text: true, whole: false, controls: Vec::new() };
    let locked_p = ParaLock::default();
    let root = ParaLock {
        text: false,
        whole: false,
        controls: vec![
            None,
            Some(TableLock { tree: 0, cells: vec![CellLock { tree: 0, paras: vec![open_p, locked_p] }] }),
        ],
    };
    b.locks[0][0] = UnitLock::Inner(Box::new(InnerUnit { r0: Box::from(&b"x"[..]), root, heads: Vec::new() }));
    for u in 1..b.locks[0].len() {
        b.locks[0][u] = UnitLock::Locked;
    }
    assert!(!b.lock_at(0, 0, &[step(1, 0, 0)], Need::Text));
    assert!(b.lock_at(0, 0, &[step(1, 0, 1)], Need::Text));
    assert!(b.lock_at(0, 0, &[step(0, 0, 0)], Need::Text), "짝 없는 컨트롤");
    assert!(b.lock_at(0, 0, &[step(1, 5, 0)], Need::Text), "범위 밖 칸");
    assert!(b.lock_at(0, 0, &[step(1, 0, 0)], Need::Whole), "open은 whole이 아님");
    assert!(b.lock_at(0, 0, &[], Need::Text), "뿌리 글은 top_text 없이는 잠김");
    assert!(!b.unit_open(0, 0), "Inner는 통째로 열린 것이 아님");
    assert!(!b.all_locked(), "열린 칸 글이 있다");
    assert_eq!(b.inner_r0_bytes(), 1);
}

#[test]
fn model_shape_of_table_fixture() {
    let e = open(&edit_fixture(EditFixture::Table));
    let m = ModelShape::of(e.core_for_test());
    assert_eq!(m.sections.len(), 1);
    let paras = &m.sections[0];
    assert_eq!(paras.len(), 3);
    let CtrlShape::Table { cells } = &paras[1].controls[0] else { panic!("표 문단의 컨트롤 0은 표") };
    assert_eq!(cells.len(), 4);
    assert_eq!(cells[0].len(), 3, "칸 0은 문단 3");
    assert!(matches!(cells[0][1].controls[0], CtrlShape::Table { .. }), "칸 0 문단 1의 안쪽 표");
    assert!(matches!(&cells[0][1].controls[0], CtrlShape::Table { cells } if cells.len() == 1));
    assert!(paras[0].controls.iter().all(|c| matches!(c, CtrlShape::Other)));
}

#[test]
fn inner_conflict_message_is_korean() {
    assert!(PreserveError::InnerConflict { section: 0, why: "자식 모양" }.to_string().contains("자식 모양"));
}
