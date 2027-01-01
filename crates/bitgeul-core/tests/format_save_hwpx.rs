//! M3d hwpx 머리 덧붙이기 병합(T6). `cargo test -p bitgeul-core --all-features --test format_save_hwpx`
//!
//! 모양 명령(T2)을 기다리지 않고 `core_mut_for_test`로 rhwp를 바로 불러 모양을 바꾼다. 그래서 편집 지도는 비어 있고
//! (항등 지도), 바뀐 단위는 해시가 R0'와 달라 R1 단위로 들어간다. 기준은 고치기 **전에** `ensure_base_for_test`로 만든다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::{
    merge, verify, verify_units, CaptureOptions, MergeReport, PreserveError, PreserveOptions, VerifyFailure, HEADER_APPEND_M3D,
};
use bitgeul_core::protocol::{Align, CellStep, CharProps, EditCmd, LineSpacing, NotEditableReason, ParaProps, TextPos};
use bitgeul_core::testkit::{format_fixture, hwpx_fixture, inner_hwpx_fixture};
use rhwp::model::style::{CharShape, UnderlineType};
use rhwp::DocumentCore;

const HEADER: &str = "Contents/header.xml";
/// testkit 문단 0 "빛글 시험 1-1"의 길이.
const LEN: usize = 9;
const SECTION: &str = "Contents/section0.xml";

// ---- 도우미 ----

fn open(bytes: &[u8]) -> DocEngine {
    let mut e = DocEngine::open(bytes).expect("열기");
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    assert!(e.editability().editable, "고칠 수 있어야 한다: {:?}", e.editability());
    e
}

/// 열고 기준을 만든 뒤 `f`로 rhwp 모형을 바로 고친다.
fn edited(o: &[u8], f: impl FnOnce(&mut DocumentCore)) -> DocEngine {
    let mut e = open(o);
    e.ensure_base_for_test().expect("기준");
    f(e.core_mut_for_test());
    e
}

fn try_save(e: &mut DocEngine) -> (SaveSnapshot, Result<(Vec<u8>, MergeReport), PreserveError>) {
    let snap = e.export_for_save().expect("내보내기");
    let got = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default());
    (snap, got)
}

/// 저장 길 전부(병합 → 단위 검사 → 검증)가 통과해야 한다.
fn save(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>, MergeReport) {
    let (snap, got) = try_save(e);
    let (out, report) = got.expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    let v = verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    assert_eq!(v.page_count, v.r1_page_count);
    (snap, out, report)
}

/// zip 항목: (이름, 푼 바이트).
fn entries(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut d = Vec::new();
            f.read_to_end(&mut d).unwrap();
            (f.name().unwrap().into_owned(), d)
        })
        .collect()
}

fn entry(b: &[u8], name: &str) -> String {
    let d = entries(b).into_iter().find(|e| e.0 == name).unwrap_or_else(|| panic!("{name} 없음")).1;
    String::from_utf8(d).expect("UTF-8")
}

/// 푼 바이트가 O와 다른 항목 이름.
fn changed(o: &[u8], x: &[u8]) -> Vec<String> {
    let (eo, ex) = (entries(o), entries(x));
    assert_eq!(
        eo.iter().map(|e| &e.0).collect::<Vec<_>>(),
        ex.iter().map(|e| &e.0).collect::<Vec<_>>(),
        "항목 이름·차례가 같아야 한다"
    );
    eo.iter().zip(&ex).filter(|(a, b)| a.1 != b.1).map(|(a, _)| a.0.clone()).collect()
}

/// 항목 하나만 `f`로 바꾼 zip(다른 항목은 그대로, 같은 차례).
fn with_entry(b: &[u8], name: &str, f: impl Fn(&str) -> String) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, d) in entries(b) {
        let method = if n == "mimetype" { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        w.start_file(n.as_str(), zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
        let d = if n == name { f(&String::from_utf8(d).unwrap()).into_bytes() } else { d };
        w.write_all(&d).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("JSON {e}: {s}"))
}

fn char_props(b: &[u8], para: usize, offset: usize) -> serde_json::Value {
    let e = DocEngine::open(b).expect("다시 열기");
    json(&e.core_for_test().get_char_properties_at_native(0, para, offset).expect("글자 속성"))
}

fn para_props(b: &[u8], para: usize) -> serde_json::Value {
    let e = DocEngine::open(b).expect("다시 열기");
    json(&e.core_for_test().get_para_properties_at_native(0, para).expect("문단 속성"))
}

/// `<…:{el} ` 여는 태그 수(접두어 무관).
fn count_el(x: &str, el: &str) -> usize {
    x.match_indices(&format!(":{el} ")).filter(|(i, _)| x[..*i].rfind('<').is_some_and(|p| !x[p..*i].contains(['>', '/', ' ']))).count()
}

/// 머리 글에서 `<…:{el} … id="{id}"` 요소 하나(여는 태그부터 짝 닫는 태그까지, 같은 이름이 안에 겹치지 않는다고 본다).
fn element(x: &str, el: &str, id: &str) -> String {
    if let Some(at) = x.find(&format!(":{el} id=\"{id}\"")) {
        let start = x[..at].rfind('<').unwrap();
        let name = &x[start + 1..at + 1 + el.len()];
        let head_end = start + x[start..].find('>').unwrap();
        if x.as_bytes()[head_end - 1] == b'/' {
            return x[start..=head_end].to_string();
        }
        let close = format!("</{name}>");
        let end = head_end + x[head_end..].find(&close).unwrap() + close.len();
        return x[start..end].to_string();
    }
    panic!("{el} id={id} 없음");
}

/// 끼운 곳 밖의 바이트는 O 그대로: O 머리를 앞뒤로 나눠 O'가 그 둘로 시작·끝나고 가운데에 끼운 것뿐인지 대략 본다
/// (끼운 자리가 여럿이면 O'에서 끼운 조각들을 빼면 O가 된다).
fn remove_all(x: &str, pieces: &[String]) -> String {
    let mut s = x.to_string();
    for p in pieces {
        let at = s.find(p.as_str()).unwrap_or_else(|| panic!("끼운 조각이 없음: {p}"));
        s.replace_range(at..at + p.len(), "");
    }
    s
}

// ---- 시험 ----

/// 굵게·크기·색·가운데·줄 간격 각각: 저장 ok, 다시 열어 값, 바뀐 zip 항목은 header.xml과 구역 하나,
/// 머리는 O에 덧붙인 것뿐이다.
#[test]
fn bold_size_color_center_line_save_hwpx() {
    let o = hwpx_fixture(1);
    type Edit = fn(&mut DocumentCore);
    type Check = fn(&[u8]);
    let cases: [(&str, Edit, Check, &str); 5] = [
        (
            "굵게",
            |c| {
                c.apply_char_format_native(0, 0, 0, 2, r#"{"bold":true}"#).unwrap();
            },
            |b| {
                assert_eq!(char_props(b, 0, 0)["bold"], true);
                assert_eq!(char_props(b, 0, 3)["bold"], false);
            },
            "charPr",
        ),
        (
            "크기",
            |c| {
                c.apply_char_format_native(0, 0, 0, 2, r#"{"fontSize":2000}"#).unwrap();
            },
            |b| assert_eq!(char_props(b, 0, 0)["fontSize"], 2000),
            "charPr",
        ),
        (
            "색",
            |c| {
                c.apply_char_format_native(0, 0, 0, 2, r##"{"textColor":"#ff0000"}"##).unwrap();
            },
            |b| {
                let v = char_props(b, 0, 0);
                assert_eq!(v["textColor"].as_str().map(str::to_lowercase).as_deref(), Some("#ff0000"), "{v}");
            },
            "charPr",
        ),
        (
            "가운데",
            |c| {
                c.apply_para_format_native(0, 0, r#"{"alignment":"center"}"#).unwrap();
            },
            |b| assert_eq!(para_props(b, 0)["alignment"], "center"),
            "paraPr",
        ),
        (
            "줄 간격",
            |c| {
                c.apply_para_format_native(0, 0, r#"{"lineSpacing":200,"lineSpacingType":"Percent"}"#).unwrap();
            },
            |b| assert_eq!(para_props(b, 0)["lineSpacing"].as_f64(), Some(200.0)),
            "paraPr",
        ),
    ];
    for (name, edit, check, table) in cases {
        let mut e = edited(&o, edit);
        let (_, out, report) = save(&mut e);
        check(&out);
        assert_eq!(changed(&o, &out), vec![HEADER.to_string(), SECTION.to_string()], "{name}");
        assert_eq!(report.header_appended, vec![(table.to_string(), 1)], "{name}");
        assert!(!report.docinfo_original, "{name}");
        assert_eq!(report.rewritten, 1, "{name}: 고친 단위 하나");
        // 덧붙인 요소 하나를 빼면 O 머리(수 속성만 다름).
        let (ho, hx) = (entry(&o, HEADER), entry(&out, HEADER));
        let n = count_el(&ho, table);
        assert_eq!(count_el(&hx, table), n + 1, "{name}");
        let added = element(&hx, table, &n.to_string());
        let cnt = |h: &str, c: usize| h.replacen(&format!("itemCnt=\"{c}\""), "itemCnt=\"#\"", 1);
        let container = if table == "charPr" { "charProperties" } else { "paraProperties" };
        let fix = |h: &str, c: usize| {
            let p = h.find(&format!(":{container} itemCnt=\"{c}\"")).unwrap();
            format!("{}{}", &h[..p], cnt(&h[p..], c))
        };
        assert_eq!(fix(&remove_all(&hx, &[added]), n + 1), fix(&ho, n), "{name}: 끼운 곳 밖은 O 그대로");
    }
}

/// O의 기준 요소 표현(rhwp가 다르게 쓰는 `shadeColor="none"`)을 덧붙인 요소가 따른다.
#[test]
fn appended_charpr_follows_o_representation() {
    let o0 = hwpx_fixture(1);
    let o = with_entry(&o0, HEADER, |h| h.replace("shadeColor=\"#FFFFFFFF\"", "shadeColor=\"none\""));
    assert!(entry(&o, HEADER).contains("shadeColor=\"none\""));
    let mut e = edited(&o, |c| {
        c.apply_char_format_native(0, 0, 0, 2, r#"{"bold":true}"#).unwrap();
    });
    let (snap, out, _) = save(&mut e);
    let r1h = entry(&snap.r1, HEADER);
    let hx = entry(&out, HEADER);
    let n = count_el(&entry(&o, HEADER), "charPr");
    let added = element(&hx, "charPr", &n.to_string());
    assert!(added.contains("shadeColor=\"none\""), "{added}");
    assert!(added.contains(":bold/>"), "{added}");
    assert!(element(&r1h, "charPr", &n.to_string()).contains("shadeColor=\"#FFFFFFFF\""), "R1은 rhwp 표현");
    assert_eq!(char_props(&out, 0, 0)["bold"], true);
}

/// testkit 문서는 일곱 언어 fontface가 다 있어 새 글꼴을 받는다: 저장 ok, 언어마다 font 하나, fontCnt 하나 늘어남.
#[test]
fn new_font_save_hwpx_or_refused_at_edit() {
    let o = hwpx_fixture(1);
    let mut e = open(&o);
    let base = e.ensure_base_for_test().expect("기준");
    assert!(base.font_addable, "testkit hwpx는 새 글꼴을 받아야 한다");
    e.core_mut_for_test().apply_char_format_native(0, 0, 0, 2, r#"{"fontName":"빛글새글꼴"}"#).unwrap();
    let (_, out, report) = save(&mut e);
    let v = char_props(&out, 0, 0);
    assert_eq!(v["fontFamily"], "빛글새글꼴", "{v}");
    let mut tables: Vec<String> = report.header_appended.iter().map(|(t, _)| t.clone()).collect();
    tables.sort();
    let mut want: Vec<String> = ["HANGUL", "LATIN", "HANJA", "JAPANESE", "OTHER", "SYMBOL", "USER"]
        .iter()
        .map(|l| format!("font#{l}"))
        .chain(["charPr".to_string()])
        .collect();
    want.sort();
    assert_eq!(tables, want);
    let hx = entry(&out, HEADER);
    assert_eq!(hx.matches("face=\"빛글새글꼴\"").count(), 7);
    assert_eq!(hx.matches("fontCnt=\"3\"").count(), 7, "언어마다 fontCnt 2 → 3");
    // 편집 때 막기(FONT_NOT_ALLOWED)는 모양 명령(T2)이 `font_addable`을 읽어 한다. 여기서는 막아야 할 문서를
    // 저장이 거절하는지(받은 파일을 망치지 않는지)만 본다: `new_font_table_shape_probe`.
}

/// 길 찾기: 새 글꼴에서 "표 구성 다름"이 나는 조건. O 머리에서 fontface 하나(LATIN)를 빼면 rhwp 모형의 그 언어 칸이
/// 비고, 글꼴 이름을 주면 rhwp(`find_or_register_font_ids`)가 빈 칸에도 그 글꼴을 넣어 R1에 fontface가 새로 생긴다
/// (표 구성 다름). 문서에 있는 글꼴 이름이어도 같다(빈 칸에는 없으므로). 그래서 `font_addable`은
/// "O·R0' fontface 구성(언어)과 글꼴 id 열이 같고 일곱 언어가 다 있다"이고, 거짓이면 글꼴 바꾸기는 모두 저장이 거절한다.
#[test]
fn new_font_table_shape_probe() {
    let o0 = hwpx_fixture(1);
    let drop_latin = |h: &str| {
        let s = h.find("<hh:fontface lang=\"LATIN\"").unwrap();
        let e = s + h[s..].find("</hh:fontface>").unwrap() + "</hh:fontface>".len();
        let mut h = format!("{}{}", &h[..s], &h[e..]);
        h = h.replacen("<hh:fontfaces itemCnt=\"7\"", "<hh:fontfaces itemCnt=\"6\"", 1);
        h
    };
    let o = with_entry(&o0, HEADER, drop_latin);
    let mut e = open(&o);
    let base = e.ensure_base_for_test().expect("기준");
    assert!(!base.font_addable, "언어 하나가 빠진 문서는 새 글꼴을 받지 않는다");
    // 새 글꼴: R1 fontface 구성이 R0'와 다르다 → 저장 거절.
    e.core_mut_for_test().apply_char_format_native(0, 0, 0, 2, r#"{"fontName":"빛글새글꼴"}"#).unwrap();
    let (snap, got) = try_save(&mut e);
    let r1h = entry(&snap.r1, HEADER);
    assert!(r1h.contains("lang=\"LATIN\""), "rhwp가 빈 언어 칸에도 새 글꼴을 넣어 fontface가 생긴다");
    assert_eq!(got.unwrap_err(), PreserveError::HeaderChanged);
    // 다른 언어 칸에 있는 글꼴 이름도 빈 LATIN 칸에 새로 들어가 거절된다.
    let mut e = edited(&o, |c| {
        c.apply_char_format_native(0, 0, 0, 2, r#"{"fontName":"함초롬돋움"}"#).unwrap();
    });
    let (snap, got) = try_save(&mut e);
    assert!(entry(&snap.r1, HEADER).contains("lang=\"LATIN\""));
    assert_eq!(got.unwrap_err(), PreserveError::HeaderChanged);
    // 글꼴을 바꾸지 않는 모양(굵게)은 받는다.
    let mut e = edited(&o, |c| {
        c.apply_char_format_native(0, 0, 0, 2, r#"{"bold":true}"#).unwrap();
    });
    let (_, out, _) = save(&mut e);
    assert_eq!(char_props(&out, 0, 0)["bold"], true);
}

/// 굵게 → 되돌리기 → 저장은 받은 바이트 그대로다(쓰이지 않는 덧붙은 charPr은 넣지 않는다).
#[test]
fn format_undo_save_equals_original_hwpx() {
    let o = hwpx_fixture(1);
    let mut e = open(&o);
    e.ensure_base_for_test().expect("기준");
    let c = e.core_mut_for_test();
    let runs = c.get_char_shape_runs_native(0, 0, 0, LEN).expect("구간");
    c.apply_char_format_native(0, 0, 0, 2, r#"{"bold":true}"#).unwrap();
    c.apply_para_format_native(0, 0, r#"{"alignment":"center"}"#).unwrap();
    assert_ne!(c.get_char_shape_runs_native(0, 0, 0, LEN).unwrap(), runs);
    // 되돌리기(Undo::Restyle과 같은 길): 구간과 문단 모양 id를 되살린다.
    c.set_char_shape_runs_native(0, 0, 0, LEN, &runs).expect("구간 되살리기");
    let o_shape = DocEngine::open(&o).unwrap().core_for_test().document().sections[0].paragraphs[0].para_shape_id;
    c.set_para_shape_id_native(0, 0, o_shape).expect("문단 모양 되살리기");
    let (snap, out, report) = save(&mut e);
    assert_ne!(entry(&snap.r1, HEADER), entry(&o, HEADER), "R1 머리에는 덧붙은 모양이 남아 있다");
    assert!(report.header_appended.is_empty(), "{report:?}");
    assert!(out == o, "되돌린 뒤 저장은 받은 바이트 그대로");
}

/// 줄 배치를 다시 재는 모양(크기·장평·줄 간격·들여쓰기, 본문과 표 칸)을 실제 명령으로 입히고 → 되돌리기 → 저장은
/// 받은 바이트 그대로다(되돌리기가 입히기 전 문단과 뒤 문단 줄 배치를 되살린다, `engine/format.rs` `LayoutSave`).
/// 모양 → 나누기 → 모두 되돌리기 → 저장도 같다.
#[test]
fn format_undo_save_equals_original_hwpx_reflow() {
    let o = format_fixture(true);
    let body = |para: u32, offset: u32| TextPos { section: 0, para, offset, cell: Vec::new() };
    let cell = |cell: u32, para: u32, offset: u32| TextPos {
        section: 0,
        para: 6,
        offset,
        cell: vec![CellStep { control: 0, cell, para }],
    };
    let size = |hu: u32| CharProps { size: Some(hu), ..CharProps::default() };
    let line = ParaProps { line_spacing: Some(LineSpacing::Percent(250)), ..ParaProps::default() };
    let cases = [
        ("크기", EditCmd::FormatChars { start: body(1, 0), end: body(1, 3), props: size(2000) }),
        ("장평", EditCmd::FormatChars { start: body(2, 0), end: body(3, 2), props: CharProps { ratio: Some(150), ..CharProps::default() } }),
        ("줄 간격", EditCmd::FormatParas { start: body(1, 0), end: body(2, 0), props: line }),
        ("들여쓰기", EditCmd::FormatParas { start: body(3, 0), end: body(3, 0), props: ParaProps { indent: Some(3000), ..ParaProps::default() } }),
        ("칸 크기", EditCmd::FormatChars { start: cell(0, 0, 0), end: cell(0, 1, 2), props: size(2400) }),
        ("굵게", EditCmd::FormatChars { start: body(1, 0), end: body(1, 3), props: CharProps { bold: Some(true), ..CharProps::default() } }),
    ];
    for (name, cmd) in cases {
        for split in [false, true] {
            let mut e = open(&o);
            e.apply(std::slice::from_ref(&cmd), 1_000).expect(name);
            if split {
                e.apply(&[EditCmd::SplitParagraph { at: body(1, 2) }], 20_000).expect("나누기");
            }
            while e.undo(40_000).unwrap().is_some() {}
            let (_, out, report) = save(&mut e);
            assert!(report.header_appended.is_empty(), "{name}: {report:?}");
            assert!(out == o, "{name} 나누기={split}: 되돌린 뒤 저장은 받은 바이트 그대로: {:?}", changed(&o, &out));
        }
    }
}

/// 굵게 → 되돌리기 → 같은 문단에 글 넣기: R1 머리에는 쓰이지 않는 charPr만 남고(넣을 것 없음), 고친 단위가 쓰는
/// 참조는 O 머리로 본다. 저장 ok, 머리는 O 그대로.
#[test]
fn undo_then_text_edit_saves_with_original_header() {
    let o = hwpx_fixture(1);
    let mut e = open(&o);
    e.ensure_base_for_test().expect("기준");
    let c = e.core_mut_for_test();
    let runs = c.get_char_shape_runs_native(0, 0, 0, LEN).unwrap();
    c.apply_char_format_native(0, 0, 0, 2, r#"{"bold":true}"#).unwrap();
    c.set_char_shape_runs_native(0, 0, 0, LEN, &runs).unwrap();
    let at = TextPos { section: 0, para: 0, offset: 0, cell: Vec::new() };
    e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 0).expect("글 넣기");
    let (snap, out, report) = save(&mut e);
    assert_ne!(entry(&snap.r1, HEADER), entry(&o, HEADER));
    assert!(report.header_appended.is_empty() && report.docinfo_original, "{report:?}");
    assert_eq!(changed(&o, &out), vec![SECTION.to_string()]);
}

/// 덧붙인 id를 참조하는 문단은 받고, 머리 어디에도 없는 id를 참조하면 거절한다.
#[test]
fn header_refs_checked_against_augmented() {
    let o = hwpx_fixture(1);
    let mut e = edited(&o, |c| {
        c.apply_char_format_native(0, 0, 0, 2, r#"{"bold":true}"#).unwrap();
    });
    let (snap, got) = try_save(&mut e);
    got.expect("덧붙인 id 참조는 받는다");
    let n = count_el(&entry(&o, HEADER), "charPr");
    let r1 = entry(&snap.r1, SECTION);
    let at = format!("charPrIDRef=\"{n}\"");
    assert!(r1.contains(&at));
    let bad = with_entry(&snap.r1, SECTION, |x| x.replacen(&at, "charPrIDRef=\"99\"", 1));
    let got = merge(&snap.base, &bad, &snap.journal, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::HeaderChanged);
}

/// 쓰이지 않는 덧붙은 요소 뒤에 쓰이는 요소가 오면(되돌린 굵게 뒤에 기울임) 둘 다 넣는다(번호를 지킨다).
#[test]
fn unused_middle_appended_kept_for_numbering() {
    let o = hwpx_fixture(1);
    let mut e = open(&o);
    e.ensure_base_for_test().expect("기준");
    let c = e.core_mut_for_test();
    let runs = c.get_char_shape_runs_native(0, 0, 0, LEN).unwrap();
    c.apply_char_format_native(0, 0, 0, 2, r#"{"bold":true}"#).unwrap();
    c.set_char_shape_runs_native(0, 0, 0, LEN, &runs).unwrap();
    c.apply_char_format_native(0, 0, 0, 2, r#"{"italic":true}"#).unwrap();
    let (_, out, report) = save(&mut e);
    assert_eq!(report.header_appended, vec![("charPr".to_string(), 2)]);
    let v = char_props(&out, 0, 0);
    assert_eq!((v["bold"].clone(), v["italic"].clone()), (false.into(), true.into()), "{v}");
}

/// 덧붙이기 허용 밖의 표(스타일)나 표 밖이 바뀐 R1은 거절한다. 허용한 표라도 아무도 쓰지 않는 새 탭은 넣지 않는다.
#[test]
fn not_allowed_table_or_outside_change_refused() {
    assert_eq!(HEADER_APPEND_M3D, &["charPr", "paraPr", "font"]);
    let o = hwpx_fixture(1);
    let mut e = edited(&o, |c| {
        c.apply_char_format_native(0, 0, 0, 2, r#"{"bold":true}"#).unwrap();
    });
    let snap = e.export_for_save().unwrap();
    let h = entry(&snap.r1, HEADER);
    // 요소 하나를 덧붙이고 `itemCnt`도 하나 올린다(수가 틀려서가 아니라 허용 밖 표라서 거절되는지 본다).
    let with_one_more = |list: &str, name: &str| {
        let new = element(&h, name, "0").replacen("id=\"0\"", "id=\"99\"", 1);
        with_entry(&snap.r1, HEADER, |x| {
            let mut x = x.to_string();
            x.insert_str(x.find(&format!("</hh:{list}>")).unwrap(), &new);
            let at = x.find(&format!("<hh:{list} ")).unwrap();
            let v = at + x[at..].find("itemCnt=\"").unwrap() + "itemCnt=\"".len();
            let end = v + x[v..].find('"').unwrap();
            let n: usize = x[v..end].parse().unwrap();
            x.replace_range(v..end, &(n + 1).to_string());
            x
        })
    };
    let merged = |r1: &[u8]| merge(&snap.base, r1, &snap.journal, &PreserveOptions::default());
    assert_eq!(merged(&with_one_more("styles", "style")).unwrap_err(), PreserveError::HeaderChanged);
    assert_eq!(merged(&with_one_more("tabProperties", "tabPr")).unwrap().0, merged(&snap.r1).unwrap().0);
    // 표 밖(beginNum)이 바뀜.
    let bad = with_entry(&snap.r1, HEADER, |x| x.replacen("page=\"1\"", "page=\"2\"", 1));
    assert_eq!(merged(&bad).unwrap_err(), PreserveError::HeaderChanged);
}

/// M3a Inner 단위(표 머리를 rhwp가 다르게 씀)의 열린 칸 문단에 굵게 → 머리 덧붙이기와 단위 안 병합이 같이 돈다.
#[test]
fn inner_unit_with_augmented_header() {
    let o = inner_hwpx_fixture();
    let mut e = open(&o);
    e.set_capture_options_for_test(CaptureOptions { inner: true, top_text: false, ext_payload: false });
    let at = TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell: 0, para: 0 }] };
    e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 0).expect("칸에 넣기");
    e.core_mut_for_test().apply_char_format_in_cell_by_path(0, 1, &[(0, 0, 0)], 0, 2, r#"{"bold":true}"#).unwrap();
    let (_, out, report) = save(&mut e);
    assert_eq!(report.inner, 1, "{report:?}");
    assert_eq!(report.header_appended, vec![("charPr".to_string(), 1)]);
    let mut e2 = DocEngine::open(&out).unwrap();
    let v = json(&e2.core_mut_for_test().get_cell_char_properties_at_by_path(0, 1, &[(0, 0, 0)], 0).unwrap());
    assert_eq!(v["bold"], true, "{v}");
}

// ---- 받은 파일의 글자 모양에 없는 자식(밑줄·취소선·외곽선·그림자) ----

const DRAWN: [&str; 4] = ["underline", "strikeout", "outline", "shadow"];

/// 머리의 글자 모양에서 `names` 자식을 모두 뺀 문서. 한/글은 그리지 않는 것을 적지 않기도 한다.
fn without(b: &[u8], names: &[&str]) -> Vec<u8> {
    with_entry(b, HEADER, |h| {
        let mut h = h.to_string();
        for n in names {
            let open = format!("<hh:{n} ");
            assert!(h.contains(&open), "{n}");
            while let Some(at) = h.find(&open) {
                let end = at + h[at..].find("/>").expect("빈 요소") + 2;
                h.replace_range(at..end, "");
            }
        }
        h
    })
}

/// 꾸민 글자 모양 하나를 덧붙여 문단 0의 앞 두 글자에 입힌다.
fn put_shape(c: &mut DocumentCore, f: impl FnOnce(&mut CharShape)) {
    let info = &mut c.document_mut().doc_info;
    let mut s = info.char_shapes[0].clone();
    s.raw_data = None;
    f(&mut s);
    info.char_shapes.push(s);
    info.raw_stream_dirty = true;
    let id = info.char_shapes.len() as u32 - 1;
    c.set_char_shape_id_native(0, 0, 0, 2, id).expect("모양");
}

/// 새로 덧붙은 글자 모양의 자식 이름(그리기 자식만, 차례대로).
fn drawn_in(piece: &str) -> Vec<&'static str> {
    let mut at: Vec<(usize, &str)> = DRAWN.iter().filter_map(|n| Some((piece.find(&format!("<hh:{n} "))?, *n))).collect();
    at.sort();
    at.into_iter().map(|(_, n)| n).collect()
}

/// 넷 가운데 무엇이 없든, 켠 것만 새로 생기고 있던 요소는 그대로이며, 되돌리면 받은 바이트다.
#[test]
fn turning_on_what_the_file_never_had_saves() {
    let full = hwpx_fixture(1);
    for missing in [&DRAWN[..1], &DRAWN[1..2], &DRAWN[2..3], &DRAWN[3..], &DRAWN[..]] {
        let o = without(&full, missing);
        let n = count_el(&entry(&o, HEADER), "charPr");
        for (on, set) in [
            ("underline", (|s| s.underline_type = UnderlineType::Bottom) as fn(&mut CharShape)),
            ("strikeout", |s| s.strikethrough = true),
            ("outline", |s| s.outline_type = 1),
            ("shadow", |s| (s.shadow_type, s.shadow_offset_x) = (1, 10)),
        ] {
            let mut e = edited(&o, |c| put_shape(c, set));
            let (_, out, report) = save(&mut e);
            assert_eq!(report.header_appended, vec![("charPr".to_string(), 1)]);
            let x = entry(&out, HEADER);
            let added = element(&x, "charPr", &n.to_string());
            let want: Vec<&str> = DRAWN.into_iter().filter(|d| *d == on || !missing.contains(d)).collect();
            assert_eq!(drawn_in(&added), want, "{missing:?} {on}: {added}");
            assert_eq!(remove_all(&x, &[added]).replacen(&format!("itemCnt=\"{}\"", n + 1), &format!("itemCnt=\"{n}\""), 1), entry(&o, HEADER));
        }
        // 실제 명령: 밑줄 켜기 → 저장 → 되돌리기 → 받은 바이트.
        let mut e = open(&o);
        let at = |offset| TextPos { section: 0, para: 0, offset, cell: vec![] };
        let on = CharProps { underline: Some(true), ..CharProps::default() };
        e.apply(&[EditCmd::FormatChars { start: at(0), end: at(2), props: on }], 0).expect("밑줄");
        let (_, out, _) = save(&mut e);
        assert_eq!((char_props(&out, 0, 0)["underline"].clone(), char_props(&out, 0, 3)["underline"].clone()), (true.into(), false.into()));
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        assert!(save(&mut e).1 == o, "{missing:?}");
    }
}

/// 머리의 표 차례가 rhwp와 다른 문서도 서식을 고쳐 저장한다. 차례는 받은 그대로다.
#[test]
fn a_header_with_lists_in_another_order_saves() {
    let o = with_entry(&hwpx_fixture(1), HEADER, |x| {
        let from = x.find("<hh:charProperties").expect("글자 모양 표");
        let to = x[from..].find("</hh:charProperties>").expect("끝") + from + "</hh:charProperties>".len();
        let (list, rest) = (&x[from..to], format!("{}{}", &x[..from], &x[to..]));
        rest.replacen("<hh:fontfaces", &format!("{list}<hh:fontfaces"), 1)
    });
    let order = |x: &str| x.find("<hh:charProperties") < x.find("<hh:fontfaces");
    assert!(order(&entry(&o, HEADER)));
    let at = |offset| TextPos { section: 0, para: 0, offset, cell: vec![] };
    let chars = |props| EditCmd::FormatChars { start: at(0), end: at(2), props };
    for cmd in [
        chars(CharProps { bold: Some(true), ..CharProps::default() }),
        chars(CharProps { underline: Some(true), ..CharProps::default() }),
        EditCmd::FormatParas { start: at(0), end: at(0), props: ParaProps { align: Some(Align::Center), ..ParaProps::default() } },
    ] {
        let mut e = open(&o);
        e.apply(std::slice::from_ref(&cmd), 0).expect("모양");
        let (_, out, report) = save(&mut e);
        assert_eq!(report.header_appended.len(), 1, "{cmd:?}");
        assert!(order(&entry(&out, HEADER)), "{cmd:?}");
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        assert!(save(&mut e).1 == o, "{cmd:?}");
    }
}

/// 다른 문서에서 뜬 서식의 꺼진 그림자·밑줄·취소선의 색과 자리는 옮기지 않는다: 그 요소가 없는 문서에 뜻 없는 요소가 생기지 않는다.
#[test]
fn a_look_from_another_document_brings_no_hidden_parts() {
    let mut core = DocumentCore::from_bytes(&format_fixture(false)).expect("열기");
    put_shape(&mut core, |s| {
        (s.bold, s.attr) = (true, s.attr | 2);
        (s.shadow_color, s.shadow_offset_x, s.shadow_offset_y) = (0x00B2_B2B2, 10, 10);
        (s.underline_color, s.underline_shape, s.strike_color) = (0x0000_00FF, 1, 0x00FF_0000);
    });
    core.document_mut().sections[0].raw_stream = None;
    let source = DocEngine::open(&core.export_hwp_native().expect("내보내기")).expect("열기");
    let at = |offset| TextPos { section: 0, para: 0, offset, cell: vec![] };
    let brush = source.copy_format(&at(0), &at(0)).expect("뜨기").away();
    for missing in [&DRAWN[..], &[]] {
        let full = hwpx_fixture(1);
        let o = if missing.is_empty() { full } else { without(&full, missing) };
        let mut e = open(&o);
        e.apply(&[EditCmd::PasteFormat { start: at(0), end: at(LEN as u32), brush: Some(brush.clone()) }], 0).expect("붙이기");
        let info = &e.core_for_test().document().doc_info;
        let (new, old) = (info.char_shapes.last().unwrap(), &info.char_shapes[0]);
        let hidden = |s: &CharShape| (s.shadow_color, s.shadow_offset_x, s.shadow_offset_y, s.underline_color, s.underline_shape, s.strike_color);
        assert!(new.bold && hidden(new) == hidden(old), "{new:?}");
        let (_, out, _) = save(&mut e);
        let x = entry(&out, HEADER);
        let added = element(&x, "charPr", &count_el(&entry(&o, HEADER), "charPr").to_string());
        assert_eq!(drawn_in(&added).is_empty(), !missing.is_empty(), "{added}");
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        assert!(save(&mut e).1 == o);
    }
}

/// 단위 검사는 병합을 믿지 않는다: 머리를 어긋나게 한 저장본을 막는다.
#[test]
fn a_broken_header_does_not_pass_the_unit_check() {
    let o = without(&hwpx_fixture(1), &DRAWN);
    let mut e = edited(&o, |c| put_shape(c, |s| s.underline_type = UnderlineType::Bottom));
    let (snap, out, _) = save(&mut e);
    let n = count_el(&entry(&o, HEADER), "charPr");
    let added = element(&entry(&out, HEADER), "charPr", &n.to_string());
    let line = {
        let at = added.find("<hh:underline ").expect("밑줄");
        added[at..at + added[at..].find("/>").unwrap() + 2].to_string()
    };
    let first = element(&entry(&out, HEADER), "charPr", "0");
    let cases: [(&str, String, String); 8] = [
        ("밑줄이 빠짐", line.clone(), String::new()),
        ("밑줄의 값", line.clone(), line.replace("BOTTOM", "TOP")),
        ("켜지 않은 그림자", line.clone(), format!(r##"{line}<hh:shadow type="NONE" color="#000000" offsetX="0" offsetY="0"/>"##)),
        ("두 번", line.clone(), format!("{line}{line}")),
        ("자리", added.clone(), added.replace(&line, "").replacen("<hh:fontRef ", &format!("{line}<hh:fontRef "), 1)),
        ("번호", format!("<hh:charPr id=\"{n}\""), format!("<hh:charPr id=\"{}\"", n + 1)),
        ("있던 요소", first.clone(), first.replacen("height=\"", "height=\"1", 1)),
        ("표 밖", "<hh:beginNum page=\"1\"".into(), "<hh:beginNum page=\"2\"".into()),
    ];
    for (what, from, to) in cases {
        let bad = with_entry(&out, HEADER, |h| {
            assert!(h.contains(&from), "{what}: {from}");
            h.replacen(&from, &to, 1)
        });
        assert_eq!(verify_units(&snap.base, &bad, &snap.r1, &snap.journal), Err(VerifyFailure::Header), "{what}");
    }
    // 고친 것이 없는데 머리가 다르다.
    let mut e = open(&o);
    e.ensure_base_for_test().expect("기준");
    let snap = e.export_for_save().expect("내보내기");
    assert_eq!(verify_units(&snap.base, &out, &snap.r1, &snap.journal), Err(VerifyFailure::Header));
}

/// 머리의 문단 여백을 `switch` 없이, `hc`가 아닌 접두어(`prefix`)로 적은 파일. 한/글과 rhwp는 그 값을 읽지 않는다.
fn unread_margins(o: &[u8], prefix: &str) -> Vec<u8> {
    let header = |x: &str| {
        let (mut out, mut rest) = (String::new(), x);
        while let Some(a) = rest.find("<hp:switch>") {
            let b = a + rest[a..].find("</hp:switch>").expect("닫는 태그") + 12;
            let plain = &rest[a + rest[a..b].find("<hp:default>").expect("기본") + 12..a + rest[a..b].find("</hp:default>").expect("기본")];
            out += &rest[..a];
            out += &plain.replace("hc:", &format!("{prefix}:")).replace("left value=\"0\"", "left value=\"3000\"");
            rest = &rest[b..];
        }
        out += rest;
        // 이름공간을 통째로 다른 접두어로 부르는 파일.
        if prefix == "ns1" { out.replace("hc:", "ns1:").replace("xmlns:hc=", "xmlns:ns1=") } else { out }
    };
    with_entry(&with_entry(o, HEADER, header), "version.xml", |x| {
        let at = x.find("xmlVersion=\"").expect("판") + 12;
        format!("{}1.2{}", &x[..at], &x[at + x[at..].find('"').unwrap()..])
    })
}

/// 여백의 값을 `hc`가 아닌 접두어로 적은 파일에서 문단의 여백을 바꾸면 새 모양의 여백은 읽히는 접두어로 적힌다. 여백을 그대로 둔 새 모양에는 받은
/// 글이 남는다(읽히지 않던 값이 살아나지 않는다).
#[test]
fn a_new_margin_is_written_where_it_is_read() {
    for prefix in ["ns1", "hh"] {
        let o = unread_margins(&format_fixture(true), prefix);
        let at = |offset| TextPos { section: 0, para: 0, offset, cell: vec![] };
        // 고친 문단의 왼쪽 여백과 머리에 늘어난 것.
        let set = |props: ParaProps| {
            let mut e = open(&o);
            e.apply(&[EditCmd::FormatParas { start: at(0), end: at(1), props }], 0).unwrap_or_else(|x| panic!("{prefix}: {x:?}"));
            let now = json(&e.core_for_test().get_para_properties_at_native(0, 0).expect("문단 속성"));
            let (snap, x, _) = save(&mut e);
            snap.check(&x).unwrap_or_else(|x| panic!("{prefix}: {x:?}"));
            assert_eq!(para_props(&x, 0), now, "{prefix}");
            let (had, has) = (entry(&o, HEADER), entry(&x, HEADER));
            (now["marginLeft"].as_f64().expect("여백"), element(&has, "paraPr", &count_el(&had, "paraPr").to_string()))
        };
        let (left, new) = set(ParaProps { margin_left: Some(2000), ..ParaProps::default() });
        assert!(left > 0.0, "{prefix}");
        // 받은 머리에 `hc`가 없으면 여백의 태그에 선언한다.
        let declared = if prefix == "ns1" { " xmlns:hc=\"http://www.hancom.co.kr/hwpml/2011/core\"" } else { "" };
        assert!(new.contains(&format!("<hh:margin{declared}><hc:intent value=\"0\" unit=\"HWPUNIT\"/><hc:left value=\"2000\" ")), "{prefix}: {new}");
        let (left, new) = set(ParaProps { align: Some(Align::Center), ..ParaProps::default() });
        assert_eq!(left, 0.0, "{prefix}");
        assert!(new.contains(&format!("<{prefix}:left value=\"3000\"")) && !new.contains("hc:"), "{prefix}: {new}");
    }
}
