//! 두 번째 바퀴 N1: 저장 검증의 쪽 생김새(`break_walk`·`page_walk`·`note_walk`).
//! `cargo test -p bitgeul-core --all-features --test verify_page`
//!
//! 앞의 검증은 글·그림·모양·표·쪽 수만 견줘서, 여백·머리말·쪽 번호·각주를 바꾼 뒤 **고치지 않은 원본**을 저장본으로 내도
//! 통과했다. 여기서는 rhwp로 바로 고친 문서마다 ① 원본을 그대로 내면 거절되고 ② 제대로 병합한 저장본은 통과하는지를
//! hwp·hwpx에서 함께 본다. 머리말·꼬리말·각주·미주 안의 글자·문단 모양(`note_format_walk`, N5 ⑤)도 여기서 본다.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{
    break_walk, format_bad_refs, format_walk, merge, note_bad_refs, note_format_walk, note_walk, page_walk, text_walk,
    verify, verify_units, PreserveOptions, VerifyFailure, BREAK_COLUMN, BREAK_PAGE,
};
use bitgeul_core::testkit::{edit_fixture, edit_fixture_hwpx, inner_object_fixture, zone_fixture, EditFixture, ZoneSpot};
use rhwp::model::control::{AutoNumberType, Control, PageNumberPos};
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::Alignment;
use rhwp::DocumentCore;

const FORMATS: [bool; 2] = [false, true];

fn name(hwpx: bool) -> &'static str {
    if hwpx {
        "hwpx"
    } else {
        "hwp"
    }
}

fn fixture(kind: EditFixture, hwpx: bool) -> Vec<u8> {
    if hwpx {
        edit_fixture_hwpx(kind)
    } else {
        edit_fixture(kind)
    }
}

fn open(bytes: &[u8]) -> DocumentCore {
    DocumentCore::from_bytes(bytes).expect("열기")
}

/// 시험 문서를 rhwp로 꾸며 받은 파일을 만든다.
fn made(kind: EditFixture, hwpx: bool, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut d = open(&fixture(kind, hwpx));
    f(&mut d);
    if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.expect("내보내기")
}

/// `edit`로 고친 문서의 검증 둘: 고치지 않은 원본을 낸 것, 병합한 저장본을 낸 것(그 바이트도).
struct Trial {
    unedited: Result<(), VerifyFailure>,
    merged: Result<(), VerifyFailure>,
    out: Vec<u8>,
}

fn trial(original: &[u8], edit: impl FnOnce(&mut DocumentCore)) -> Trial {
    let mut e = DocEngine::open(original).expect("열기");
    e.force_editable_for_test();
    e.ensure_base_for_test().expect("기준");
    edit(e.core_mut_for_test());
    e.after_change_for_test();
    let snap = e.export_for_save().expect("내보내기");
    let mut journal = snap.journal.clone();
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        journal.touch(s as u32, sec.paragraphs.len() as u32);
    }
    let check = |bytes: &[u8]| verify(bytes, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map(|_| ());
    let (out, _) = merge(&snap.base, &snap.r1, &journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &journal).expect("단위 검사");
    Trial { unedited: check(original), merged: check(&out), out }
}

/// 원본을 그대로 내면 `want`로 거절되고, 병합한 저장본은 통과한다.
fn blind_spot_closed(what: &str, hwpx: bool, original: &[u8], want: VerifyFailure, edit: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let t = trial(original, edit);
    assert_eq!(t.unedited, Err(want), "{} {what}: 고치지 않은 원본", name(hwpx));
    assert_eq!(t.merged, Ok(()), "{} {what}: 병합한 저장본", name(hwpx));
    t.out
}

fn set_page(d: &mut DocumentCore, section: usize, set: &[(&str, i64)]) {
    let mut v: serde_json::Value = serde_json::from_str(&d.get_page_def_native(section).unwrap()).unwrap();
    for (k, x) in set {
        v[*k] = if *k == "landscape" { (*x != 0).into() } else { (*x).into() };
    }
    d.set_page_def_native(section, &v.to_string()).unwrap();
}

fn set_section(d: &mut DocumentCore, key: &str, value: serde_json::Value) {
    let mut v: serde_json::Value = serde_json::from_str(&d.get_section_def_native(0).unwrap()).unwrap();
    assert!(v.get(key).is_some(), "구역 정의에 {key}가 없음: {v}");
    v[key] = value;
    d.set_section_def_native(0, &v.to_string()).unwrap();
}

const PLAIN: EditFixture = EditFixture::Plain { pages: 3 };

// ---- 여섯 경우 ----

#[test]
fn margins_must_match() {
    for x in FORMATS {
        let o = fixture(PLAIN, x);
        let out = blind_spot_closed("여백", x, &o, VerifyFailure::Page { section: 0 }, |d| {
            set_page(d, 0, &[("marginLeft", 5669), ("marginTop", 8504)]);
        });
        let p = open(&out).document().sections[0].section_def.page_def.clone();
        assert_eq!((p.margin_left, p.margin_top), (5669, 8504));
        blind_spot_closed("제본 여백", x, &o, VerifyFailure::Page { section: 0 }, |d| set_page(d, 0, &[("marginGutter", 1417)]));
    }
}

#[test]
fn paper_must_match() {
    for x in FORMATS {
        let o = fixture(PLAIN, x);
        let page0 = VerifyFailure::Page { section: 0 };
        blind_spot_closed("용지 B5", x, &o, page0, |d| set_page(d, 0, &[("width", 51592), ("height", 72852)]));
        blind_spot_closed("용지 가로", x, &o, page0, |d| set_page(d, 0, &[("landscape", 1)]));
        blind_spot_closed("제본 방식", x, &o, page0, |d| set_page(d, 0, &[("binding", 1)]));
        // 둘째 구역만 바꾸면 그 구역을 가리킨다.
        let two = fixture(EditFixture::TwoSections, x);
        blind_spot_closed("둘째 구역 용지", x, &two, VerifyFailure::Page { section: 1 }, |d| {
            set_page(d, 1, &[("width", 51592), ("height", 72852)]);
        });
    }
}

#[test]
fn section_start_number_and_hides_must_match() {
    for x in FORMATS {
        let o = fixture(PLAIN, x);
        let page0 = VerifyFailure::Page { section: 0 };
        blind_spot_closed("시작 쪽 번호", x, &o, page0, |d| set_section(d, "pageNum", 5.into()));
        blind_spot_closed("첫 쪽 머리말 감추기", x, &o, page0, |d| set_section(d, "hideHeader", true.into()));
    }
}

#[test]
fn header_and_footer_must_match() {
    for x in FORMATS {
        let o = fixture(EditFixture::HeaderFooter, x);
        let first = VerifyFailure::Notes { index: 0 };
        blind_spot_closed("머리말 글", x, &o, first, |d| {
            d.insert_text_in_header_footer_native(0, true, 0, 0, 3, " 새").unwrap();
        });
        blind_spot_closed("머리말 문단 나누기", x, &o, first, |d| {
            d.split_paragraph_in_header_footer_native(0, true, 0, 0, 3, None).unwrap();
        });
        blind_spot_closed("머리말 지우기", x, &o, first, |d| {
            d.delete_header_footer_native(0, true, 0).unwrap();
        });
        let plain = fixture(PLAIN, x);
        blind_spot_closed("꼬리말 새로", x, &plain, first, |d| {
            d.create_header_footer_native(0, false, 0).unwrap();
            d.insert_text_in_header_footer_native(0, false, 0, 0, 0, "쪽 ").unwrap();
            d.insert_field_in_hf_native(0, false, 0, 0, 2, 1).unwrap();
        });
        // 편집 중에는 필드가 표지 글자 하나이고 저장본에는 컨트롤이다: 같은 꼴로 정돈해 견준다.
        let fields = blind_spot_closed("꼬리말 필드 둘", x, &plain, first, |d| {
            d.create_header_footer_native(0, false, 0).unwrap();
            d.insert_text_in_header_footer_native(0, false, 0, 0, 0, " /  끝").unwrap();
            d.insert_field_in_hf_native(0, false, 0, 0, 3, 2).unwrap();
            d.insert_field_in_hf_native(0, false, 0, 0, 0, 1).unwrap();
        });
        let lines = note_walk(&open(&fields));
        assert_eq!(lines.len(), 3, "{} {lines:?}", name(x));
        assert!(lines[1].contains("자동 번호 Page ") && lines[2].contains("자동 번호 TotalPage "), "{} {lines:?}", name(x));
        // 저장된 꼬리말에서 쪽 번호가 전체 쪽수로 바뀌면 다르다.
        blind_spot_closed("꼬리말 필드 갈래", x, &fields, VerifyFailure::Notes { index: 1 }, |d| {
            let s = &mut d.document_mut().sections[0];
            s.raw_stream = None;
            let f = s.paragraphs[0].controls.iter_mut().find_map(|c| match c {
                Control::Footer(f) => Some(f),
                _ => None,
            });
            for c in &mut f.expect("꼬리말").paragraphs[0].controls {
                if let Control::AutoNumber(n) = c {
                    n.number_type = AutoNumberType::TotalPage;
                }
            }
        });
        // 적용 쪽(홀·짝)만 다른 머리말도 다르다.
        let odd = made(PLAIN, x, |d| {
            d.create_header_footer_native(0, true, 2).unwrap();
            d.insert_text_in_header_footer_native(0, true, 2, 0, 0, "글").unwrap();
        });
        blind_spot_closed("머리말 적용 쪽", x, &odd, first, |d| {
            d.delete_header_footer_native(0, true, 2).unwrap();
            d.create_header_footer_native(0, true, 1).unwrap();
            d.insert_text_in_header_footer_native(0, true, 1, 0, 0, "글").unwrap();
        });
    }
}

#[test]
fn page_numbers_must_match() {
    for x in FORMATS {
        let o = fixture(PLAIN, x);
        let first = VerifyFailure::Notes { index: 0 };
        let numbered = blind_spot_closed("쪽 번호 넣기", x, &o, first, |d| {
            d.set_page_number_position_native(0, 5, 0, true).unwrap();
        });
        blind_spot_closed("쪽 번호 자리", x, &numbered, first, |d| {
            d.set_page_number_position_native(0, 3, 0, true).unwrap();
        });
        blind_spot_closed("쪽 번호 모양", x, &numbered, first, |d| {
            d.set_page_number_position_native(0, 5, 2, true).unwrap();
        });
        blind_spot_closed("쪽 감추기", x, &numbered, first, |d| {
            d.set_page_hide_native(0, 0, true, true, false, false, false, true).unwrap();
        });
        blind_spot_closed("새 번호", x, &o, first, |d| {
            d.insert_new_number_native(0, 10, 0, 7).unwrap();
        });
        // 쪽 번호가 놓인 문단이 옮겨 가도 다르다.
        let moved = made(PLAIN, x, |d| {
            let s = &mut d.document_mut().sections[0];
            s.raw_stream = None;
            s.paragraphs[4].controls.push(Control::PageNumberPos(PageNumberPos { position: 5, ..Default::default() }));
            s.paragraphs[4].char_count += 8;
        });
        assert_eq!(note_walk(&open(&moved)).len(), 1, "문단 4의 쪽 번호");
        blind_spot_closed("다른 문단의 쪽 번호", x, &moved, first, |d| {
            d.set_page_number_position_native(0, 3, 0, false).unwrap();
        });
    }
}

/// 문단 2와 6에 주석(각주 또는 미주)이 있는 문서.
fn with_notes(hwpx: bool, end: bool) -> Vec<u8> {
    made(EditFixture::Plain { pages: 1 }, hwpx, |d| {
        for p in [2usize, 6] {
            insert_note(d, p, end, &format!("원래 {p}"));
        }
    })
}

fn insert_note(d: &mut DocumentCore, p: usize, end: bool, text: &str) {
    if end { d.insert_endnote_native(0, p, 2) } else { d.insert_footnote_native(0, p, 2) }.unwrap();
    let ci = d.document().sections[0].paragraphs[p].controls.len() - 1;
    d.insert_text_in_footnote_native(0, p, ci, 0, 2, text).unwrap();
}

#[test]
fn footnotes_and_endnotes_must_match() {
    for x in FORMATS {
        for end in [false, true] {
            let w = if end { "미주" } else { "각주" };
            let o = with_notes(x, end);
            // 각주 하나가 두 줄이다: 각주 자신과 그 안의 자동 번호.
            assert_eq!(note_walk(&open(&o)).len(), 4, "{} {w}: {:?}", name(x), note_walk(&open(&o)));
            blind_spot_closed(&format!("{w} 넣기"), x, &o, VerifyFailure::Notes { index: 2 }, |d| insert_note(d, 4, end, "새로"));
            blind_spot_closed(&format!("{w} 글"), x, &o, VerifyFailure::Notes { index: 0 }, |d| {
                d.insert_text_in_footnote_native(0, 2, 0, 0, 2, "더 ").unwrap();
            });
            blind_spot_closed(&format!("{w} 지우기"), x, &o, VerifyFailure::Notes { index: 0 }, |d| {
                d.delete_footnote_native(0, 2, 0).unwrap();
            });
        }
    }
}

/// 파일 이름 필드도 화면(표지 글자)과 저장본(필드와 그때 파일 이름)이 같은 줄이 된다. 이 필드가 든 저장은 hwpx 병합이 아직
/// 받지 않으므로(`PreserveError::Unsupported`) rhwp가 바로 내보낸 바이트로 걷기만 본다.
#[test]
fn file_name_field_reads_the_same_after_reopening() {
    for x in FORMATS {
        let mut d = open(&fixture(PLAIN, x));
        d.create_header_footer_native(0, true, 0).unwrap();
        d.insert_text_in_header_footer_native(0, true, 0, 0, 0, "이름  쪽").unwrap();
        d.insert_field_in_hf_native(0, true, 0, 0, 4, 1).unwrap();
        d.insert_field_in_hf_native(0, true, 0, 0, 3, 3).unwrap();
        let live = note_walk(&d);
        let bytes = if x { d.export_hwpx_native() } else { d.export_hwp_native() }.expect("내보내기");
        assert_eq!(live.len(), 2, "{} {live:?}", name(x));
        assert_eq!(note_walk(&open(&bytes)), live, "{}", name(x));
    }
}

// ---- 머리말·꼬리말·각주·미주 안의 글자·문단 모양 ----

/// `zone_fixture`의 본문·표 칸 밖 글 자리와 그 이름.
const SPOTS: [(ZoneSpot, &str); 6] = [
    (ZoneSpot::Header, "머리말"),
    (ZoneSpot::Footer, "꼬리말"),
    (ZoneSpot::Footnote, "각주"),
    (ZoneSpot::Endnote, "미주"),
    (ZoneSpot::TableInHeader, "머리말 안 표"),
    (ZoneSpot::NoteInCell, "표 칸의 각주"),
];

/// 자리의 문단. 구역 원본 바이트도 비워 내보낼 때 모형에서 다시 쓰게 한다.
fn zone_para(d: &mut DocumentCore, spot: ZoneSpot) -> &mut Paragraph {
    let at = spot.find(d);
    let s = &mut d.document_mut().sections[at.section as usize];
    s.raw_stream = None;
    let mut p = &mut s.paragraphs[at.para as usize];
    for step in &at.cell {
        let inside = match &mut p.controls[step.control as usize] {
            Control::Table(t) => &mut t.cells[step.cell as usize].paragraphs,
            Control::Header(h) => &mut h.paragraphs,
            Control::Footer(f) => &mut f.paragraphs,
            Control::Footnote(n) => &mut n.paragraphs,
            Control::Endnote(n) => &mut n.paragraphs,
            _ => panic!("글 자리"),
        };
        p = &mut inside[step.para as usize];
    }
    p
}

/// 굵게만 다른 새 글자 모양의 번호.
fn bold_shape(d: &mut DocumentCore) -> u32 {
    let info = &mut d.document_mut().doc_info;
    info.raw_stream = None;
    let mut cs = info.char_shapes[0].clone();
    (cs.bold, cs.raw_data) = (!cs.bold, None);
    info.char_shapes.push(cs);
    info.char_shapes.len() as u32 - 1
}

/// 오른쪽 맞춤만 다른 새 문단 모양의 번호.
fn right_shape(d: &mut DocumentCore, like: u16) -> u16 {
    let info = &mut d.document_mut().doc_info;
    info.raw_stream = None;
    let mut ps = info.para_shapes[usize::from(like)].clone();
    assert_ne!(ps.alignment, Alignment::Right);
    (ps.alignment, ps.raw_data) = (Alignment::Right, None);
    info.para_shapes.push(ps);
    info.para_shapes.len() as u16 - 1
}

fn set_chars(d: &mut DocumentCore, spot: ZoneSpot) {
    let id = bold_shape(d);
    let p = zone_para(d, spot);
    assert!(!p.char_shapes.is_empty());
    p.char_shapes[0].char_shape_id = id;
}

fn set_paras(d: &mut DocumentCore, spot: ZoneSpot) {
    let like = zone_para(d, spot).para_shape_id;
    zone_para(d, spot).para_shape_id = right_shape(d, like);
}

#[test]
fn shapes_inside_headers_and_notes_must_match() {
    for x in FORMATS {
        // 병합이 고친 것을 받는 문서들이다. 표 칸의 각주와 한 문단에 섞인 각주·미주는 아래 시험이 검증만 본다.
        let zones = zone_fixture(x);
        for (spot, what, o) in [
            (ZoneSpot::Header, "머리말", &zones),
            (ZoneSpot::Footer, "꼬리말", &zones),
            (ZoneSpot::TableInHeader, "머리말 안 표", &zones),
            (ZoneSpot::Footnote, "각주", &with_notes(x, false)),
            (ZoneSpot::Endnote, "미주", &with_notes(x, true)),
        ] {
            let before = open(o);
            let lines = note_format_walk(&before);
            for (kind, set) in [("글자", set_chars as fn(&mut DocumentCore, ZoneSpot)), ("문단", set_paras)] {
                let what = format!("{what} {kind} 모양");
                let mut d = open(o);
                set(&mut d, spot);
                let changed = note_format_walk(&d);
                assert_eq!(changed.len(), lines.len());
                let diff: Vec<usize> = (0..lines.len()).filter(|&i| lines[i] != changed[i]).collect();
                assert_eq!(diff.len(), 1, "{} {what}: 한 줄만 다르다", name(x));
                // 앞의 견주기는 모두 같다고 보던 차이다.
                let seen = |d: &DocumentCore| (format_walk(d), note_walk(d), text_walk(d));
                assert_eq!(seen(&d), seen(&before), "{} {what}", name(x));
                blind_spot_closed(&what, x, o, VerifyFailure::NoteFormat { index: diff[0] }, |d| set(d, spot));
            }
        }
    }
}

/// 저장본의 번호를 손으로 바꾼 것(화면은 그대로)도 거절한다. 값이 같은 다른 번호는 같은 모양이라 통과한다.
#[test]
fn a_tampered_shape_id_is_refused() {
    for x in FORMATS {
        let o = zone_fixture(x);
        let mut e = DocEngine::open(&o).expect("열기");
        let snap = e.export_for_save().expect("내보내기");
        let check = |d: &mut DocumentCore| {
            let bytes = if x { d.export_hwpx_native() } else { d.export_hwp_native() }.expect("내보내기");
            verify(&bytes, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map(|_| ())
        };
        for (spot, what) in SPOTS {
            for set in [set_chars as fn(&mut DocumentCore, ZoneSpot), set_paras] {
                let mut d = open(&o);
                set(&mut d, spot);
                let got = check(&mut d);
                assert!(matches!(got, Err(VerifyFailure::NoteFormat { .. })), "{} {what}: {got:?}", name(x));
            }
            let mut d = open(&o);
            let twin = {
                let id = zone_para(&mut d, spot).char_shapes[0].char_shape_id;
                let info = &mut d.document_mut().doc_info;
                info.raw_stream = None;
                info.char_shapes.push(info.char_shapes[id as usize].clone());
                info.char_shapes.len() as u32 - 1
            };
            zone_para(&mut d, spot).char_shapes[0].char_shape_id = twin;
            assert_eq!(check(&mut d), Ok(()), "{} {what}: 값이 같은 번호", name(x));
        }
    }
}

#[test]
fn a_shape_id_out_of_range_inside_a_note_is_refused() {
    type Break = fn(&mut DocumentCore, ZoneSpot);
    let breaks: [(&str, Break); 3] = [
        ("글자 모양", |d, s| {
            let n = d.document().doc_info.char_shapes.len() as u32;
            zone_para(d, s).char_shapes[0].char_shape_id = n;
        }),
        ("문단 모양", |d, s| {
            let n = d.document().doc_info.para_shapes.len() as u16;
            zone_para(d, s).para_shape_id = n;
        }),
        ("스타일", |d, s| {
            let n = d.document().doc_info.styles.len() as u8;
            zone_para(d, s).style_id = n;
        }),
    ];
    for x in FORMATS {
        let o = zone_fixture(x);
        assert_eq!(note_bad_refs(&open(&o)), 0);
        let mut e = DocEngine::open(&o).expect("열기");
        let snap = e.export_for_save().expect("내보내기");
        for (spot, what) in SPOTS {
            for (kind, set) in breaks {
                let mut d = open(&o);
                set(&mut d, spot);
                assert_eq!((note_bad_refs(&d), format_bad_refs(&d)), (1, 0), "{} {what} {kind}", name(x));
                if x {
                    // hwpx 쓰기는 범위 밖 번호를 스스로 거절해 바이트로 만들 수 없다.
                    continue;
                }
                let bytes = d.export_hwp_native().expect("내보내기");
                let got = verify(&bytes, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map(|_| ());
                assert_eq!(got, Err(VerifyFailure::NoteRefs), "{what} {kind}");
            }
        }
    }
}

/// 본문과 표 칸의 줄은 지금까지와 같은 차례와 값이고, 안쪽 문단은 따로 센다(본문 문단 번호가 밀리지 않는다).
#[test]
fn note_shapes_are_listed_apart_from_the_body() {
    for x in FORMATS {
        let d = open(&zone_fixture(x));
        assert_eq!(format_walk(&d).len(), text_walk(&d).len(), "{}", name(x));
        let lines = note_format_walk(&d);
        let places: Vec<&str> = lines.iter().map(|l| l.split(' ').next().unwrap()).collect();
        let kinds: Vec<&str> = lines.iter().map(|l| l.split(' ').nth(1).unwrap()).collect();
        // 머리말 문단 둘과 그 표의 칸 여섯, 꼬리말, 표 칸의 각주, 본문 문단 2의 각주와 미주.
        let header = kinds.iter().filter(|k| **k == "머리말").count();
        assert!(header > 2, "{} 머리말 안 표 칸도 든다: {kinds:?}", name(x));
        assert_eq!(kinds[header..], ["꼬리말", "각주", "각주", "미주"], "{}", name(x));
        assert_eq!(places[header..], ["0:0", "0:1", "0:2", "0:2"], "{}", name(x));
    }
}

/// 쪽 번호·전체 쪽수 표지 글자는 저장본에서 공백과 컨트롤이 되지만 둘 다 한 글자라 모양 구간이 같다: 따로 정돈하지 않는다.
#[test]
fn field_marks_keep_the_same_runs_after_saving() {
    for x in FORMATS {
        let plain = fixture(PLAIN, x);
        let header = |d: &mut DocumentCore, bold: (usize, usize)| {
            d.create_header_footer_native(0, true, 0).unwrap();
            d.insert_text_in_header_footer_native(0, true, 0, 0, 0, "쪽  / 끝").unwrap();
            d.insert_field_in_hf_native(0, true, 0, 0, 5, 2).unwrap();
            d.insert_field_in_hf_native(0, true, 0, 0, 2, 1).unwrap();
            d.apply_char_format_in_header_footer_native(0, true, 0, 0, bold.0, 0, bold.1, r#"{"bold":true}"#).unwrap();
        };
        // 필드 하나만, 필드에서 시작, 필드에서 끝나는 굵은 구간.
        for bold in [(2, 3), (2, 5), (0, 3), (6, 7)] {
            let t = trial(&plain, |d| header(d, bold));
            assert_eq!(t.merged, Ok(()), "{} {bold:?}", name(x));
            // 굵은 구간이 한 글자만 달라도 다르다.
            let want = VerifyFailure::NoteFormat { index: 0 };
            blind_spot_closed("필드 둘레의 구간", x, &t.out, want, |d| {
                d.apply_char_format_in_header_footer_native(0, true, 0, 0, bold.0, 0, bold.0 + 1, r#"{"bold":false}"#).unwrap();
            });
        }
    }
}

#[test]
fn untouched_documents_with_notes_still_pass() {
    for x in FORMATS {
        for (what, o) in [("글 자리", zone_fixture(x)), ("칸 안의 개체", inner_object_fixture(x))] {
            let t = trial(&o, |_| {});
            assert_eq!((t.unedited, t.merged), (Ok(()), Ok(())), "{} {what}", name(x));
            let t = trial(&o, |d| {
                d.insert_text_native(0, 0, 0, "글 ").unwrap();
            });
            assert_eq!(t.merged, Ok(()), "{} {what} 글 넣기", name(x));
        }
    }
}

// ---- 쪽·단 나눔 ----

#[test]
fn breaks_must_match() {
    for x in FORMATS {
        let o = fixture(EditFixture::Plain { pages: 2 }, x);
        assert_eq!(break_walk(&open(&o)).iter().filter(|b| **b == BREAK_PAGE).count(), 1);
        assert_eq!(break_walk(&open(&o))[10], BREAK_PAGE);
        // 쪽 수가 달라지는 나눔은 지금까지와 같이 쪽 수로 거절된다(까닭이 바뀌지 않는다).
        let t = trial(&o, |d| {
            d.mark_page_break_at_paragraph_start_native(0, 5).unwrap();
        });
        assert_eq!(t.unedited, Err(VerifyFailure::PageCount { preserved: 2, r1: 3 }), "{}", name(x));
        assert_eq!(t.merged, Ok(()), "{}", name(x));
        // 쪽 수가 그대로면 이제 나눔 표시로 거절된다: 나눔을 한 문단 뒤로 옮긴다(글과 쪽 수는 같다).
        blind_spot_closed("쪽 나눔 옮기기", x, &o, VerifyFailure::Breaks { index: 10 }, |d| {
            assert_eq!(d.erase_control_codes_native(&["강제 쪽 나눔".to_string()], Some(&[0])).unwrap(), 1);
            d.mark_page_break_at_paragraph_start_native(0, 11).unwrap();
        });
        // 단이 하나인 문서의 단 나눔도 표시다.
        let t = trial(&o, |d| {
            d.mark_column_break_at_paragraph_start_native(0, 10).unwrap();
        });
        assert_eq!(t.unedited, Err(VerifyFailure::Breaks { index: 10 }), "{}", name(x));
        assert_eq!(t.merged, Ok(()), "{}", name(x));
        assert_eq!(break_walk(&open(&t.out))[10] & BREAK_COLUMN, BREAK_COLUMN, "{}", name(x));
    }
}

/// 걷기는 표시 하나를 두 칸(비트와 `column_type`)에 나눠 든 rhwp 모형을 같은 값으로 읽는다.
#[test]
fn break_walk_reads_either_field() {
    let mut d = open(&fixture(EditFixture::Plain { pages: 1 }, false));
    let set = |d: &mut DocumentCore, p: usize, raw: u8, ty| {
        let p = &mut d.document_mut().sections[0].paragraphs[p];
        p.raw_break_type = raw;
        p.column_type = ty;
    };
    use rhwp::model::paragraph::ColumnBreakType as T;
    set(&mut d, 1, 0x04, T::None);
    set(&mut d, 2, 0, T::Page);
    set(&mut d, 3, 0x08, T::None);
    set(&mut d, 4, 0, T::Column);
    set(&mut d, 5, 0x03, T::Section);
    set(&mut d, 6, 0x04, T::Page);
    d.document_mut().sections[0].paragraphs[6].page_break_synthesized = true;
    let (p, c) = (BREAK_PAGE, BREAK_COLUMN);
    assert_eq!(break_walk(&d)[..7], [0, p, p, c, c, 0, 0]);
}

// ---- 표 칸·머리말 안 ----

#[test]
fn note_walk_reads_cells_and_nested_controls() {
    for x in FORMATS {
        // 표 칸 안의 각주도 본다.
        let o = made(EditFixture::Table, x, |d| {
            let Control::Footnote(note) = ({
                let mut n = open(&fixture(EditFixture::Footnote, x));
                n.document_mut().sections[0].paragraphs[1].controls.remove(0)
            }) else {
                panic!("각주 시험 문서");
            };
            let s = &mut d.document_mut().sections[0];
            s.raw_stream = None;
            let Control::Table(t) = &mut s.paragraphs[1].controls[0] else { panic!("표") };
            let p = &mut t.cells[1].paragraphs[0];
            p.controls.push(Control::Footnote(note));
            p.char_count += 8;
        });
        let lines = note_walk(&open(&o));
        assert!(lines.iter().any(|l| l.starts_with("0:1 각주") && l.contains("각주 글")), "{} {lines:?}", name(x));
        // 머리말 안의 쪽 번호 칸도 한 줄이다.
        let o = made(PLAIN, x, |d| {
            d.create_header_footer_native(0, true, 0).unwrap();
            d.insert_field_in_hf_native(0, true, 0, 0, 0, 1).unwrap();
        });
        let lines = note_walk(&open(&o));
        assert_eq!(lines.len(), 2, "{} {lines:?}", name(x));
        assert!(lines[0].contains("머리말") && lines[1].contains("자동 번호"), "{} {lines:?}", name(x));
        blind_spot_closed("머리말 안 쪽 번호 지우기", x, &o, VerifyFailure::Notes { index: 0 }, |d| {
            d.delete_header_footer_native(0, true, 0).unwrap();
        });
    }
}

// ---- 지금 통과하는 저장은 그대로 통과 ----

#[test]
fn untouched_and_text_edited_documents_still_pass() {
    let kinds = [
        PLAIN,
        EditFixture::LongParagraph,
        EditFixture::Table,
        EditFixture::Footnote,
        EditFixture::HeaderFooter,
        EditFixture::TwoSections,
    ];
    for x in FORMATS {
        for (i, k) in kinds.into_iter().enumerate() {
            let o = fixture(k, x);
            let t = trial(&o, |_| {});
            assert_eq!((t.unedited, t.merged), (Ok(()), Ok(())), "{} 시험 문서 {i}", name(x));
            let t = trial(&o, |d| {
                d.insert_text_native(0, 0, 0, "글 ").unwrap();
            });
            assert_eq!(t.merged, Ok(()), "{} 시험 문서 {i} 글 넣기", name(x));
        }
        for end in [false, true] {
            let t = trial(&with_notes(x, end), |_| {});
            assert_eq!((t.unedited, t.merged), (Ok(()), Ok(())), "{} 주석 {end}", name(x));
        }
    }
}

#[test]
fn page_walk_lists_every_section() {
    for x in FORMATS {
        let d = open(&fixture(EditFixture::TwoSections, x));
        let lines = page_walk(&d);
        assert_eq!(lines.len(), 2);
        let p = &d.document().sections[1].section_def.page_def;
        assert!(lines[1].starts_with(&format!("용지 {}x{} ", p.width, p.height)), "{}", lines[1]);
    }
}
