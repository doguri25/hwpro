//! M3d hwp 모양 저장(T5): 꼬리 모양 잘라 내기, DocInfo 덧붙기만 검사, 스타일 단위 줄 배치 버리기.
//! `cargo test -p bitgeul-core --all-features --test format_save_hwp`
//!
//! 모양은 실제 명령(`FormatChars`·`FormatParas`, T2)으로 바꾸고, 아직 명령이 없는 스타일 적용(T3)과 모형 손질은
//! `core_mut_for_test`로 rhwp를 바로 부른다(그때는 기준을 고치기 **전에** `ensure_base_for_test`로 만든다).
#![cfg(feature = "testkit")]

use std::io::{Cursor, Write};

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, deflate, parse_recs, plain, unit_hash, units, TAG_PARA_LINE_SEG,
};
use bitgeul_core::preserve::shape_use::{shape_use, OCounts, TrimGuard};
use bitgeul_core::preserve::{
    merge, verify, verify_units, CaptureOptions, EditedLineSeg, MergeReport, PreserveError, PreserveOptions,
};
use bitgeul_core::protocol::{
    Align, CellStep, CharProps, EditCmd, LineSpacing, ParaProps, TextPos, FIXED_FONTS,
};
use bitgeul_core::testkit::{edit_fixture, format_fixture, inner_hwp_fixture, EditFixture};
use rhwp::model::control::{Control, UnknownControl};
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{Bullet, Numbering};
use rhwp::DocumentCore;

const TAG_ID_MAPPINGS: u16 = 17;
const TAG_FACE_NAME: u16 = 19;
const TAG_CHAR_SHAPE: u16 = 21;
const TAG_TAB_DEF: u16 = 22;
const TAG_NUMBERING: u16 = 23;
const TAG_PARA_SHAPE: u16 = 25;
/// ID_MAPPINGS 몸의 u32 자리: 글자 모양 수, 탭 정의 수.
const IDM_CHAR: usize = 9;
const IDM_TAB_DEF: usize = 10;
const IDM_NUMBERING: usize = 11;

// ---- 도우미 ----

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn chars(start: TextPos, end: TextPos, props: CharProps) -> EditCmd {
    EditCmd::FormatChars { start, end, props }
}

fn paras(start: TextPos, end: TextPos, props: ParaProps) -> EditCmd {
    EditCmd::FormatParas { start, end, props }
}

fn bold() -> CharProps {
    CharProps { bold: Some(true), ..CharProps::default() }
}

fn italic() -> CharProps {
    CharProps { italic: Some(true), ..CharProps::default() }
}

fn center() -> ParaProps {
    ParaProps { align: Some(Align::Center), ..ParaProps::default() }
}

fn try_save_with(e: &mut DocEngine, opt: &PreserveOptions) -> (SaveSnapshot, Result<(Vec<u8>, MergeReport), PreserveError>) {
    let snap = e.export_for_save().expect("내보내기");
    let got = merge(&snap.base, &snap.r1, &snap.journal, opt);
    (snap, got)
}

/// 저장 길 전부(병합 → 단위 검사 → 검증)가 통과해야 한다.
fn save_with(e: &mut DocEngine, opt: &PreserveOptions) -> (SaveSnapshot, Vec<u8>, MergeReport) {
    let (snap, got) = try_save_with(e, opt);
    let (out, report) = got.expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    let v = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    assert_eq!(v.page_count, v.r1_page_count, "쪽 수");
    (snap, out, report)
}

fn save(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>, MergeReport) {
    save_with(e, &PreserveOptions::default())
}

fn stream(b: &[u8], name: &str) -> Vec<u8> {
    let s = cfb_streams(b).unwrap();
    plain(&s, name, compressed(&s).unwrap()).expect("레코드 스트림")
}

/// DocInfo 레코드: (태그, 레코드 바이트 전체).
fn docinfo_recs(b: &[u8]) -> Vec<(u16, Vec<u8>)> {
    let di = stream(b, "/DocInfo");
    parse_recs(&di).unwrap().iter().map(|r| (r.tag, di[r.start..r.end].to_vec())).collect()
}

fn count_tag(b: &[u8], tag: u16) -> usize {
    docinfo_recs(b).iter().filter(|r| r.0 == tag).count()
}

/// 레코드 열을 풀린 스트림으로.
fn join_recs(recs: &[(u16, Vec<u8>)]) -> Vec<u8> {
    recs.iter().flat_map(|r| r.1.clone()).collect()
}

/// ID_MAPPINGS 레코드의 u32 자리 `at`을 `delta`만큼 바꾼다(머리 4바이트 뒤가 몸).
fn bump_idm(recs: &mut [(u16, Vec<u8>)], at: usize, delta: i32) {
    let r = recs.iter_mut().find(|r| r.0 == TAG_ID_MAPPINGS).expect("ID_MAPPINGS");
    let p = 4 + at * 4;
    let v = u32::from_le_bytes(r.1[p..p + 4].try_into().unwrap());
    r.1[p..p + 4].copy_from_slice(&((v as i64 + delta as i64) as u32).to_le_bytes());
}

/// R1의 DocInfo를 갈아 쓴 사본(압축 비트를 따른다).
fn with_docinfo(r1: &[u8], recs: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let s = cfb_streams(r1).unwrap();
    let di = join_recs(recs);
    let data = if compressed(&s).unwrap() { deflate(&di) } else { di };
    let mut c = cfb::CompoundFile::open(Cursor::new(r1.to_vec())).unwrap();
    c.create_stream("/DocInfo").unwrap().write_all(&data).unwrap();
    c.flush().unwrap();
    c.into_inner().into_inner()
}

/// 저장본 DocInfo가 O에 덧붙기만 했는가: 태그마다 O 레코드 열이 저장본 같은 태그 열의 앞부분이다(FACE_NAME은 언어마다
/// 무리가 나뉘므로 차례를 지킨 부분 열이다). ID_MAPPINGS·문서 속성은 뺀다. 덧붙은 (태그, 수)를 돌려준다.
fn appended_only(o: &[u8], out: &[u8]) -> Vec<(u16, usize)> {
    let (ro, rx) = (docinfo_recs(o), docinfo_recs(out));
    let mut tags: Vec<u16> = rx.iter().map(|r| r.0).collect();
    tags.dedup();
    let mut added = Vec::new();
    for t in tags {
        if t == 16 || t == TAG_ID_MAPPINGS {
            continue;
        }
        let a: Vec<&Vec<u8>> = ro.iter().filter(|r| r.0 == t).map(|r| &r.1).collect();
        let b: Vec<&Vec<u8>> = rx.iter().filter(|r| r.0 == t).map(|r| &r.1).collect();
        if t == TAG_FACE_NAME {
            let mut it = b.iter();
            assert!(a.iter().all(|x| it.any(|y| y == x)), "글꼴: O 레코드가 차례대로 남아 있지 않음");
        } else {
            assert!(b.len() >= a.len() && b[..a.len()] == a[..], "태그 {t}: O 레코드가 앞부분 그대로가 아님");
        }
        if b.len() > a.len() {
            added.push((t, b.len() - a.len()));
        }
    }
    added
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("JSON {e}: {s}"))
}

fn char_props(b: &[u8], para: usize, offset: usize) -> serde_json::Value {
    let e = open(b);
    json(&e.core_for_test().get_char_properties_at_native(0, para, offset).expect("글자 속성"))
}

fn para_props(b: &[u8], para: usize) -> serde_json::Value {
    let e = open(b);
    json(&e.core_for_test().get_para_properties_at_native(0, para).expect("문단 속성"))
}

/// 구역 0 단위 `i`의 바이트.
fn unit(b: &[u8], i: usize) -> Vec<u8> {
    let sec = stream(b, "/BodyText/Section0");
    let u = units(&parse_recs(&sec).unwrap())[i];
    sec[u.start..u.end].to_vec()
}

fn has_line_seg(u: &[u8]) -> bool {
    parse_recs(u).unwrap().iter().any(|r| r.tag == TAG_PARA_LINE_SEG)
}

/// 문서에 없는 고정 목록 글꼴.
fn new_font(e: &DocEngine) -> &'static str {
    let have: Vec<String> =
        e.core_for_test().document().doc_info.font_faces.iter().flatten().map(|f| f.name.clone()).collect();
    FIXED_FONTS.iter().copied().find(|f| !have.iter().any(|h| h == f)).expect("문서에 없는 고정 글꼴")
}

// ---- 쓰임 세기 ----

/// 칸 안에서만 쓰는 모양, 스타일·번호·글머리표만 쓰는 모양, 쓰인 글자 모양만 가리키는 글꼴 → 쓰임 참.
#[test]
fn shape_use_counts_cells_styles_heads() {
    let mut e = open(&format_fixture(false));
    let doc = e.core_mut_for_test().document_mut();
    let info = &mut doc.doc_info;
    let (nc, np, nf) = (info.char_shapes.len(), info.para_shapes.len(), info.font_faces[0].len());
    // 새 글자 모양 다섯(칸 0, 스타일 1, 번호 2, 글머리표 3, 아무도 4), 새 문단 모양 둘(칸 0, 아무도 1), 새 글꼴 둘.
    for _ in 0..5 {
        let c = info.char_shapes[0].clone();
        info.char_shapes.push(c);
    }
    for _ in 0..2 {
        let p = info.para_shapes[0].clone();
        info.para_shapes.push(p);
    }
    for _ in 0..2 {
        let f = info.font_faces[0][0].clone();
        info.font_faces[0].push(f);
    }
    info.char_shapes[nc].font_ids[0] = nf as u16; // 칸 모양이 새 글꼴 0을 쓴다.
    info.char_shapes[nc + 4].font_ids[0] = (nf + 1) as u16; // 쓰이지 않는 모양만 새 글꼴 1을 쓴다.
    info.styles[0].char_shape_id = (nc + 1) as u16;
    let mut n = Numbering::default();
    n.heads[0].char_shape_id = (nc + 2) as u32;
    info.numberings.push(n);
    info.bullets.push(Bullet { char_shape_id: (nc + 3) as u32, ..Bullet::default() });
    // 표(문단 6) 칸 0 문단 0.
    let Some(Control::Table(t)) = doc.sections[0].paragraphs[6].controls.get_mut(0) else { panic!("표 아님") };
    let p = &mut t.cells[0].paragraphs[0];
    p.char_shapes[0].char_shape_id = nc as u32;
    p.para_shape_id = np as u16;

    let u = shape_use(e.core_for_test().document());
    assert!(u.complete);
    assert_eq!(&u.char_shapes[nc..], &[true, true, true, true, false]);
    assert_eq!(&u.para_shapes[np..], &[true, false]);
    assert_eq!(&u.fonts[0][nf..], &[true, false], "쓰인 글자 모양이 가리키는 글꼴만");
    assert!(u.char_shapes[0], "본문 글자 모양");
}

#[test]
fn unknown_control_makes_incomplete() {
    let mut e = open(&format_fixture(false));
    assert!(shape_use(e.core_for_test().document()).complete);
    let doc = e.core_mut_for_test().document_mut();
    let Some(Control::Table(t)) = doc.sections[0].paragraphs[6].controls.get_mut(0) else { panic!("표 아님") };
    t.cells[0].paragraphs[0].controls.push(Control::Unknown(UnknownControl { ctrl_id: 0x1234 }));
    assert!(!shape_use(e.core_for_test().document()).complete, "칸 안 모르는 컨트롤도 센다");
}

/// 모양 3개를 덧붙이고 가운데 것만 쓰면 떼기 뒤 O+2, 되붙인 뒤 O+3. 살아 있는 구간·더러움 표시는 그대로.
/// 쓰이지 않는 꼬리 모양만 가리키는 꼬리 글꼴도 떼고, 남는(가운데) 모양이 가리키는 글꼴은 남긴다.
#[test]
fn trim_only_trailing_unused_and_restores() {
    let mut e = open(&format_fixture(false));
    let o = OCounts::of(&e.core_for_test().document().doc_info);
    let c = e.core_mut_for_test();
    let info = &mut c.document_mut().doc_info;
    let (n, nf) = (o.char_shapes, o.fonts[0]);
    for k in 0..3 {
        let mut s = info.char_shapes[0].clone();
        s.base_size += 100 * (k + 1);
        info.char_shapes.push(s);
    }
    for _ in 0..3 {
        let f = info.font_faces[0][0].clone();
        info.font_faces[0].push(f);
    }
    info.char_shapes[n].font_ids[0] = nf as u16; // 쓰이지 않지만 가운데라 남는 모양 → 새 글꼴 0은 남는다.
    info.char_shapes[n + 2].font_ids[0] = (nf + 2) as u16; // 떼는 꼬리 모양 → 새 글꼴 2도 뗀다(1은 아무도 안 씀).
    let dirty = info.raw_stream_dirty;
    c.document_mut().sections[0].paragraphs[1].char_shapes[0].char_shape_id = (n + 1) as u32;
    let runs = format!("{:?}", c.document().sections[0].paragraphs[1].char_shapes);
    {
        let g = TrimGuard::new(c, Some(&o));
        let info = &g.document().doc_info;
        assert_eq!(info.char_shapes.len(), n + 2, "꼬리 하나만 뗀다");
        assert_eq!(info.font_faces[0].len(), nf + 1, "가운데 모양이 쓰는 글꼴까지 남긴다");
        assert_eq!(info.para_shapes.len(), o.para_shapes);
    }
    let info = &c.document().doc_info;
    assert_eq!(info.char_shapes.len(), n + 3, "되붙인다");
    assert_eq!(info.font_faces[0].len(), nf + 3);
    assert_eq!(info.char_shapes[n + 2].base_size, info.char_shapes[0].base_size + 300, "같은 차례로");
    assert_eq!(info.raw_stream_dirty, dirty);
    assert_eq!(format!("{:?}", c.document().sections[0].paragraphs[1].char_shapes), runs);
    // 모르는 컨트롤이 있으면 떼지 않는다.
    c.document_mut().sections[0].paragraphs[2].controls.push(Control::Unknown(UnknownControl::default()));
    let g = TrimGuard::new(c, Some(&o));
    assert_eq!(g.document().doc_info.char_shapes.len(), n + 3);
}

// ---- 저장 ----

/// 모양 하나 → 되돌리기 → 저장. (저장본, 보고)
fn format_undo_save(o: &[u8], name: &str, cmd: EditCmd) -> (Vec<u8>, MergeReport) {
    let mut e = open(o);
    e.apply(&[cmd], 1_000).expect(name);
    let snap = e.export_for_save().unwrap();
    assert_ne!(stream(&snap.r1, "/DocInfo"), stream(o, "/DocInfo"), "{name}: 고친 R1에는 덧붙은 모양이 있다");
    e.undo(20_000).expect("되돌리기").expect("기록");
    let (_, out, report) = save(&mut e);
    assert!(report.header_appended.is_empty() && report.docinfo_original, "{name}: {report:?}");
    assert_eq!(stream(&out, "/DocInfo"), stream(o, "/DocInfo"), "{name}: DocInfo는 O 그대로");
    (out, report)
}

/// 줄 배치를 다시 재는 모양(크기·장평·줄 간격·들여쓰기, 본문과 표 칸).
fn reflow_cases() -> Vec<(&'static str, EditCmd)> {
    let cell = |cell: u32, para: u32, offset: u32| TextPos {
        section: 0,
        para: 6,
        offset,
        cell: vec![CellStep { control: 0, cell, para }],
    };
    let size = |hu: u32| CharProps { size: Some(hu), ..CharProps::default() };
    vec![
        ("크기", chars(body(1, 0), body(1, 3), size(2000))),
        ("장평", chars(body(2, 0), body(3, 2), CharProps { ratio: Some(150), ..CharProps::default() })),
        ("줄 간격", paras(body(1, 0), body(2, 0), ParaProps { line_spacing: Some(LineSpacing::Percent(250)), ..ParaProps::default() })),
        ("들여쓰기", paras(body(3, 0), body(3, 0), ParaProps { indent: Some(3000), ..ParaProps::default() })),
        ("칸 크기", chars(cell(0, 0, 0), cell(0, 1, 2), size(2400))),
    ]
}

/// 굵게·새 글꼴·가운데 각각 → 되돌리기 → 저장 바이트 == 받은 바이트(나누기를 끼우지 않는 길). 크기는 아래 둘.
#[test]
fn format_undo_save_equals_original_hwp() {
    let o = format_fixture(false);
    let font = new_font(&open(&o));
    let cases: [(&str, EditCmd); 3] = [
        ("굵게", chars(body(1, 0), body(1, 3), bold())),
        ("새 글꼴", chars(body(1, 0), body(1, 3), CharProps { font: Some(font.into()), ..CharProps::default() })),
        ("가운데", paras(body(2, 0), body(2, 0), center())),
    ];
    for (name, cmd) in cases {
        let (out, _) = format_undo_save(&o, name, cmd);
        assert!(out == o, "{name}: 되돌린 뒤 저장은 받은 바이트 그대로");
    }
}

/// 줄 배치를 바꾸는 모양 → 되돌리기 → 저장: DocInfo는 O 그대로(꼬리 잘라 내기)이고 단위는 줄 배치 밖이 모두 O와 같다.
/// 바이트까지 같은지는 아래 시험이 본다.
#[test]
fn format_undo_save_reflow_keeps_docinfo_hwp() {
    let o = format_fixture(false);
    for (name, cmd) in reflow_cases() {
        let (out, report) = format_undo_save(&o, name, cmd);
        assert_eq!(report.rewritten, 0, "{name}: {report:?}");
        let n = units(&parse_recs(&stream(&o, "/BodyText/Section0")).unwrap()).len();
        for i in 0..n {
            let (a, b) = (unit(&o, i), unit(&out, i));
            assert_eq!(unit_hash(&a).unwrap().masked, unit_hash(&b).unwrap().masked, "{name}: 단위 {i}");
        }
        eprintln!("{name} → 되돌리기 → 저장: 받은 바이트와 같음={}, 줄 배치 이식 {}", out == o, report.grafted);
    }
}

/// 계획 Review Focus 6의 바이트 시험(줄 배치를 바꾸는 모양). 되돌리기가 입히기 전에 잡아 둔 문단과 뒤 문단 줄 배치를
/// 그대로 되살리므로(`engine/format.rs` `LayoutSave`) 받은 바이트와 같다.
#[test]
fn format_undo_save_equals_original_hwp_reflow() {
    let o = format_fixture(false);
    for (name, cmd) in reflow_cases() {
        let (out, _) = format_undo_save(&o, name, cmd);
        assert!(out == o, "{name}: 되돌린 뒤 저장은 받은 바이트 그대로");
    }
}

/// 나누기를 끼운 길(모양 → 나누기 → 모두 되돌리기 → 저장)도 받은 바이트 그대로다(T5가 잰 값을 단언으로).
/// 줄 배치를 바꾸는 모양(크기)도 같다.
#[test]
fn format_split_undo_save_measured() {
    let o = format_fixture(false);
    let cases = [
        ("굵게", chars(body(1, 0), body(1, 3), bold())),
        ("크기", chars(body(1, 0), body(1, 3), CharProps { size: Some(2000), ..CharProps::default() })),
    ];
    for (name, cmd) in cases {
        let mut e = open(&o);
        e.apply(&[cmd], 1_000).unwrap();
        e.apply(&[EditCmd::SplitParagraph { at: body(1, 2) }], 20_000).unwrap();
        while e.undo(40_000).unwrap().is_some() {}
        let (_, out, report) = save(&mut e);
        assert!(out == o, "{name}: 모양→나누기→모두 되돌리기→저장은 받은 바이트 그대로: {report:?}");
    }
}

/// 굵게·색·줄 간격 고정 → 저장 → 다시 열어 값, DocInfo는 덧붙기만(글자 모양 2, 문단 모양 1).
#[test]
fn format_save_keeps_values_hwp() {
    let o = format_fixture(false);
    let mut e = open(&o);
    let cmds = [
        chars(body(1, 0), body(1, 3), bold()),
        chars(body(3, 0), body(3, 2), CharProps { color: Some("#ff0000".into()), ..CharProps::default() }),
        paras(body(2, 0), body(2, 0), ParaProps { line_spacing: Some(LineSpacing::Fixed(2000)), ..ParaProps::default() }),
    ];
    for (k, c) in cmds.into_iter().enumerate() {
        e.apply(&[c], 1_000 + 20_000 * k as u64).expect("모양");
    }
    let (_, out, report) = save(&mut e);
    assert_eq!(char_props(&out, 1, 0)["bold"], true);
    assert_eq!(char_props(&out, 1, 4)["bold"], false);
    let v = char_props(&out, 3, 0);
    assert_eq!(v["textColor"].as_str().map(str::to_lowercase).as_deref(), Some("#ff0000"), "{v}");
    let p = para_props(&out, 2);
    assert_eq!(p["lineSpacingType"], "Fixed", "{p}");
    let x = open(&out);
    let id = x.core_for_test().document().sections[0].paragraphs[2].para_shape_id;
    assert_eq!(x.core_for_test().document().doc_info.para_shapes[id as usize].line_spacing, 2000);
    assert_eq!(appended_only(&o, &out), vec![(TAG_CHAR_SHAPE, 2), (TAG_PARA_SHAPE, 1)]);
    assert!(!report.docinfo_original);
    assert_eq!(report.header_appended, vec![("charPr".to_string(), 2), ("paraPr".to_string(), 1)]);
}

/// 새 글꼴은 언어마다 FACE_NAME이 그 언어 무리 끝에 덧붙는다(무리가 여럿으로 나뉘어도 덧붙기만으로 받는다).
#[test]
fn new_font_appends_per_language_hwp() {
    let o = format_fixture(false);
    let mut e = open(&o);
    let font = new_font(&e);
    e.apply(&[chars(body(1, 0), body(1, 3), CharProps { font: Some(font.into()), ..CharProps::default() })], 1_000)
        .unwrap();
    let (_, out, report) = save(&mut e);
    assert_eq!(char_props(&out, 1, 0)["fontFamily"], font);
    let added = appended_only(&o, &out);
    let faces = added.iter().find(|a| a.0 == TAG_FACE_NAME).map_or(0, |a| a.1);
    assert!(faces >= 1, "{added:?}");
    let fonts: u32 = report.header_appended.iter().filter(|(t, _)| t.starts_with("font#")).map(|(_, n)| n).sum();
    assert_eq!(fonts as usize, faces, "{report:?}");
}

/// 굵게 → 되돌리기 → 기울임: 쓰이지 않는 굵게 모양은 가운데라 번호를 지키려고 남고, 기울임 모양이 그 뒤에 온다
/// (T6 hwpx 규칙과 같은 뜻).
#[test]
fn unused_middle_kept_for_numbering_hwp() {
    let o = format_fixture(false);
    let mut e = open(&o);
    e.apply(&[chars(body(1, 0), body(1, 3), bold())], 1_000).unwrap();
    e.undo(20_000).unwrap().unwrap();
    e.apply(&[chars(body(1, 0), body(1, 3), italic())], 40_000).unwrap();
    let (_, out, report) = save(&mut e);
    assert_eq!(report.header_appended, vec![("charPr".to_string(), 2)]);
    assert_eq!(appended_only(&o, &out), vec![(TAG_CHAR_SHAPE, 2)]);
    let v = char_props(&out, 1, 0);
    assert_eq!((v["bold"].clone(), v["italic"].clone()), (false.into(), true.into()), "{v}");
}

/// R1 DocInfo의 있던 레코드가 바뀌거나, 무리 가운데에 끼거나, 허용 밖 태그(테두리)가 덧붙으면 `HeaderChanged`.
#[test]
fn docinfo_non_append_change_is_header_changed() {
    let o = format_fixture(false);
    let mut e = open(&o);
    e.apply(&[chars(body(1, 0), body(1, 3), bold())], 1_000).unwrap();
    let snap = e.export_for_save().unwrap();
    let good = docinfo_recs(&snap.r1);
    merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("덧붙기만은 받는다");
    let first = |t: u16| good.iter().position(|r| r.0 == t).unwrap();
    let last = |t: u16| good.iter().rposition(|r| r.0 == t).unwrap();
    let refused = |recs: &[(u16, Vec<u8>)], why: &str| {
        let bad = with_docinfo(&snap.r1, recs);
        let got = merge(&snap.base, &bad, &snap.journal, &PreserveOptions::default());
        assert_eq!(got.unwrap_err(), PreserveError::HeaderChanged, "{why}");
    };
    // 있던 CHAR_SHAPE 바이트를 고침.
    let mut recs = good.clone();
    let k = first(TAG_CHAR_SHAPE);
    let end = recs[k].1.len() - 1;
    recs[k].1[end] ^= 1;
    refused(&recs, "있던 레코드가 바뀜");
    // 무리 가운데에 끼움(첫 글자 모양 바로 뒤).
    let mut recs = good.clone();
    let dup = recs[k].clone();
    recs.insert(k + 1, dup);
    bump_idm(&mut recs, IDM_CHAR, 1);
    refused(&recs, "무리 가운데");
    // 허용 밖 태그(NUMBERING)를 무리 끝에 덧붙임. BORDER_FILL은 M3e가, TAB_DEF는 차례가 허용 태그로 더했다.
    let mut recs = good.clone();
    let b = last(TAG_NUMBERING);
    let dup = recs[b].clone();
    recs.insert(b + 1, dup);
    bump_idm(&mut recs, IDM_NUMBERING, 1);
    refused(&recs, "허용 밖 태그");
    // 탭(차례의 오른쪽 탭)은 무리 끝에만, 수까지 맞을 때만 받는다.
    let tab = last(TAG_TAB_DEF);
    let with_tab = |at: usize, count: i32| {
        let mut recs = good.clone();
        let mut new = recs[tab].clone();
        let end = new.1.len() - 1;
        new.1[end] ^= 1;
        recs.insert(at, new);
        bump_idm(&mut recs, IDM_TAB_DEF, count);
        recs
    };
    let r1 = with_docinfo(&snap.r1, &with_tab(tab + 1, 1));
    let (out, report) = merge(&snap.base, &r1, &snap.journal, &PreserveOptions::default()).expect("탭 덧붙기");
    assert_eq!(count_tag(&out, TAG_TAB_DEF), count_tag(&o, TAG_TAB_DEF) + 1);
    assert!(report.header_appended.contains(&("tabPr".to_string(), 1)), "{report:?}");
    refused(&with_tab(tab, 1), "탭 무리 가운데");
    refused(&with_tab(tab + 1, 0), "탭 수");
    refused(&with_tab(last(TAG_PARA_SHAPE) + 1, 1), "탭 무리 밖");
    // 덧붙였는데 ID_MAPPINGS 수가 맞지 않음.
    let mut recs = good.clone();
    bump_idm(&mut recs, IDM_CHAR, 1);
    refused(&recs, "ID_MAPPINGS 수");
}

/// 길 찾기: 조사 C3에서 굵게 2건이 스파이크 검사(LCS 맞추기, `format_spike.rs` `docinfo_delta`)로는
/// "덧붙기만=false"였는데 저장은 통과했다. 그 문서들은 표본이라 여기서 다시 열 수 없다. 스파이크 검사는 덧붙은
/// 레코드가 같은 무리의 있던 레코드와 바이트가 같으면 LCS가 덧붙은 것을 있던 것에 짝지어 "가운데에 끼움"으로 볼 수
/// 있다. testkit에서 그 모양(무리 끝 레코드와 같은 바이트가 덧붙음)을 손으로 만들면, 제품 검사(차례대로 걷기,
/// 같은 자리 레코드와 먼저 견줌)는 덧붙기로 받는다.
/// 허용 규칙: R0' 레코드는 모두 같은 차례로 R1에 있고(ID_MAPPINGS·문서 속성은 바뀜 허용), R1에만 있는 레코드는
/// 허용 태그(BIN_DATA·FACE_NAME·CHAR_SHAPE·PARA_SHAPE)이고 R0'의 같은 무리(FACE_NAME은 언어마다)를 다 지난 자리에,
/// 그 무리 끝 바로 뒤(또는 R0'에 없던 무리면 태그 차례 자리)에 들어가며, ID_MAPPINGS 수가 레코드 수와 맞는다.
#[test]
fn docinfo_append_only_probe() {
    let o = format_fixture(false);
    let mut e = open(&o);
    e.apply(&[chars(body(1, 0), body(1, 3), bold())], 1_000).unwrap();
    let snap = e.export_for_save().unwrap();
    let mut recs = docinfo_recs(&snap.r1);
    let last = recs.iter().rposition(|r| r.0 == TAG_CHAR_SHAPE).unwrap();
    let dup = recs[last].clone();
    recs.insert(last + 1, dup);
    bump_idm(&mut recs, IDM_CHAR, 1);
    let r1 = with_docinfo(&snap.r1, &recs);
    let (out, report) = merge(&snap.base, &r1, &snap.journal, &PreserveOptions::default()).expect("덧붙기로 받는다");
    assert_eq!(count_tag(&out, TAG_CHAR_SHAPE), count_tag(&o, TAG_CHAR_SHAPE) + 2);
    assert_eq!(report.header_appended, vec![("charPr".to_string(), 2)]);
}

/// 스타일 적용 단위 → 저장본 그 단위에 PARA_LINE_SEG 없음, 다른 고친 단위(굵게)는 R1 줄 배치 그대로.
/// `restyled_lineseg: Keep`이면 스타일 단위도 R1 그대로다.
#[test]
fn restyled_unit_strips_lineseg() {
    let o = format_fixture(false);
    let edit = |e: &mut DocEngine| {
        e.ensure_base_for_test().expect("기준");
        let c = e.core_mut_for_test();
        let styles = &c.document().doc_info.styles;
        let now = c.document().sections[0].paragraphs[1].style_id as usize;
        let sid = (0..styles.len()).find(|&i| i != now && styles[i].style_type == 0).expect("다른 문단 스타일");
        c.apply_style_native(0, 1, sid).expect("스타일");
        c.apply_char_format_native(0, 3, 0, 2, r#"{"bold":true}"#).expect("굵게");
    };
    let mut e = open(&o);
    edit(&mut e);
    let (snap, out, report) = save(&mut e);
    assert!(has_line_seg(&unit(&snap.r1, 1)), "R1 스타일 단위에는 줄 배치가 있다");
    assert!(!has_line_seg(&unit(&out, 1)), "스타일 단위는 줄 배치를 뺀다");
    assert_eq!(unit(&out, 3), unit(&snap.r1, 3), "굵게 단위는 R1 그대로");
    assert_eq!(report.restyled, 1, "{report:?}");
    assert_eq!(report.rewritten, 2, "{report:?}");

    let mut e = open(&o);
    edit(&mut e);
    let keep = PreserveOptions { restyled_lineseg: EditedLineSeg::Keep, ..PreserveOptions::default() };
    let (snap, got) = try_save_with(&mut e, &keep);
    let (out, report) = got.expect("병합");
    assert_eq!(unit(&out, 1), unit(&snap.r1, 1));
    assert_eq!(report.restyled, 0);
    assert_eq!(PreserveOptions::default().restyled_lineseg, EditedLineSeg::Strip);
}

/// 각주·미주·머리말·꼬리말·글상자 안의 스타일이 다른 두 문단을 합쳤다 도로 나누면 둘째 문단의 스타일만 달라진다. 그것은 그 컨트롤이 달린
/// 본문 문단의 스타일이 아니므로 본문 문단의 줄 배치는 원본 그대로 남는다.
#[test]
fn a_restyled_note_paragraph_keeps_the_host_lines() {
    let lines = |b: &[u8]| -> Vec<Vec<u8>> {
        let u = unit(b, 1);
        parse_recs(&u).unwrap().iter().filter(|r| r.tag == TAG_PARA_LINE_SEG && r.level == 1).map(|r| u[r.start..r.end].to_vec()).collect()
    };
    for what in ["각주", "미주", "머리말", "꼬리말", "글상자"] {
        let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Plain { pages: 1 })).expect("열기");
        match what {
            "각주" => drop(core.insert_footnote_native(0, 1, 2).expect(what)),
            "미주" => drop(core.insert_endnote_native(0, 1, 2).expect(what)),
            "글상자" => {
                let inline = false;
                core.create_shape_control_native(0, 1, 0, 20_000, 9_000, 10_000, 30_000, inline, "InFrontOfText", "textbox", false, false, &[]).expect(what);
            }
            _ => {
                // rhwp는 머리말을 구역의 첫 문단에 단다. 문단 1로 옮긴다.
                core.create_header_footer_native(0, what == "머리말", 0).expect(what);
                let paras = &mut core.document_mut().sections[0].paragraphs;
                let i = paras[0].controls.iter().position(|c| matches!(c, Control::Header(_) | Control::Footer(_))).expect(what);
                let c = paras[0].controls.remove(i);
                let p = &mut paras[1];
                p.controls.push(c);
                p.ctrl_data_records.push(None);
                p.char_offsets.iter_mut().for_each(|o| *o += 8);
                p.char_count += 8;
            }
        }
        let inside = |core: &mut DocumentCore, f: &mut dyn FnMut(&mut Vec<Paragraph>)| match &mut core.document_mut().sections[0].paragraphs[1].controls[0] {
            Control::Footnote(n) => f(&mut n.paragraphs),
            Control::Endnote(n) => f(&mut n.paragraphs),
            Control::Header(h) => f(&mut h.paragraphs),
            Control::Footer(h) => f(&mut h.paragraphs),
            Control::Shape(s) => f(&mut s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자").paragraphs),
            c => panic!("{what}: {c:?}"),
        };
        let mut len = 0;
        inside(&mut core, &mut |p| {
            len = p[0].text.chars().count();
            p[0].insert_text_at(len, "첫째");
            let mut second = Paragraph::new_empty_like(&p[0]);
            second.insert_text_at(0, "둘째");
            second.style_id = u8::from(p[0].style_id == 0);
            p.push(second);
        });
        core.document_mut().sections[0].raw_stream = None;
        let o = core.export_hwp_native().expect("내보내기");
        let styles = |b: &[u8]| {
            let mut c = DocumentCore::from_bytes(b).expect("다시 열기");
            let mut out = Vec::new();
            inside(&mut c, &mut |p| out = p.iter().map(|p| p.style_id).collect());
            out
        };
        let had = styles(&o);
        assert!(had.len() == 2 && had[0] != had[1] && !lines(&o).is_empty(), "{what}: {had:?}");

        let mut e = open(&o);
        let at = |para, offset| TextPos { offset, cell: vec![CellStep { control: 0, cell: 0, para }], ..body(1, 0) };
        e.apply(&[EditCmd::JoinWithPrevious { at: at(1, 0) }], 1_000).expect("합치기");
        e.apply(&[EditCmd::SplitParagraph { at: at(0, len as u32 + 2) }], 20_000).expect("나누기");
        let (_, out, report) = save(&mut e);
        assert_eq!(styles(&out), [had[0]; 2], "{what}: 둘째의 스타일이 달라졌다");
        assert_eq!((report.rewritten, report.restyled), (1, 0), "{what}: {report:?}");
        assert_eq!(lines(&out), lines(&o), "{what}: 본문 문단의 줄 배치");
    }
}

/// M3a Inner 단위(표 머리를 rhwp가 다르게 씀)의 열린 칸 문단에 굵게·가운데 → 저장 → 다시 열어 값이 남는다
/// (단위 안 병합 규칙 3(나)가 문단 머리·글자 모양 구간을 가져온다).
#[test]
fn inner_unit_keeps_format_of_edited_cell() {
    let o = inner_hwp_fixture();
    let mut e = open(&o);
    e.set_capture_options_for_test(CaptureOptions { inner: true, top_text: false, ext_payload: false });
    let cp = |offset| TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
    e.apply(&[chars(cp(0), cp(2), bold())], 1_000).expect("칸 굵게");
    e.apply(&[paras(cp(0), cp(0), center())], 20_000).expect("칸 가운데");
    let (_, out, report) = save(&mut e);
    assert_eq!(report.inner, 1, "{report:?}");
    let mut x = open(&out);
    let c = x.core_mut_for_test();
    let v = json(&c.get_cell_char_properties_at_by_path(0, 1, &[(0, 1, 0)], 0).unwrap());
    assert_eq!(v["bold"], true, "{v}");
    let p = json(&c.get_cell_para_properties_at_by_path(0, 1, &[(0, 1, 0)]).unwrap());
    assert_eq!(p["alignment"], "center", "{p}");
}

/// 글만 고친 저장은 모양 길이 없던 때와 같다: DocInfo는 O, 머리 덧붙임 없음.
#[test]
fn text_only_save_keeps_docinfo() {
    let o = format_fixture(false);
    let mut e = open(&o);
    e.apply(&[EditCmd::InsertText { at: body(1, 0), text: "가".into() }], 1_000).unwrap();
    let (_, out, report) = save(&mut e);
    assert!(report.docinfo_original && report.header_appended.is_empty() && report.restyled == 0, "{report:?}");
    assert_eq!(stream(&out, "/DocInfo"), stream(&o, "/DocInfo"));
}
