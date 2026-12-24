//! 지금 모양 값 묻기 시험(M3d T4). `cargo test -p bitgeul-core --all-features --test format_state`
//!
//! 문서는 `format_fixture`(본문 문단 0~5, 문단 6 = 2×2 표, 문단 7)와 `locked_format_fixture`(홀수 문단 잠김).
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};
use std::time::Instant;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{
    Align, CellStep, CharProps, EditCmd, ErrorCode, HeadKind, LineSpacingVal, ParaProps, TextPos, FIXED_FONTS,
    USED_COLORS_MAX,
};
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, format_fixture, format_fixture_with, hwp_fixture, hwpx_fixture, locked_format_fixture,
};
use serde_json::{json, Value};

// ---- 도우미 ----

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn fixture() -> DocEngine {
    open(&format_fixture(false))
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn cell(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 6, offset, cell: vec![CellStep { control: 0, cell, para }] }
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

fn color(c: &str) -> CharProps {
    CharProps { color: Some(c.into()), ..CharProps::default() }
}

fn err(e: &mut DocEngine, cmd: EditCmd) -> ErrorCode {
    e.apply(&[cmd], 0).expect_err("거절되어야 함").code
}

// ---- 지금 값 ----

#[test]
fn state_mixed_and_first() {
    let mut e = fixture();
    e.apply(&[chars(body(1, 2), body(1, 4), bold())], 0).unwrap();
    let s = e.format_state(&body(1, 0), &body(1, 6)).unwrap();
    assert_eq!(s.chars.bold, None);
    assert!(!s.chars_first.bold);
    // 다른 값은 그대로 모두 같다.
    assert_eq!(s.chars.italic, Some(false));
    assert!(s.chars.font.is_some() && s.chars.size.is_some() && s.chars.color.is_some());
    assert_eq!(s.revision, 1);
    let s = e.format_state(&body(1, 2), &body(1, 4)).unwrap();
    assert_eq!(s.chars.bold, Some(true));
    assert!(s.chars_first.bold);
    // 굵은 글에서 시작하는 섞인 범위: 첫 값은 굵게.
    let s = e.format_state(&body(1, 2), &body(1, 6)).unwrap();
    assert_eq!((s.chars.bold, s.chars_first.bold), (None, true));
}

#[test]
fn state_caret_uses_previous_char() {
    let mut e = fixture();
    e.apply(&[chars(body(1, 2), body(1, 4), bold())], 0).unwrap();
    // 굵은 글 바로 뒤(오프셋 4)는 앞 글자(굵음)의 모양.
    assert_eq!(e.format_state(&body(1, 4), &body(1, 4)).unwrap().chars.bold, Some(true));
    // 굵은 글 앞(오프셋 2)은 앞 글자(굵지 않음).
    assert_eq!(e.format_state(&body(1, 2), &body(1, 2)).unwrap().chars.bold, Some(false));
    // 오프셋 0은 첫 글자.
    assert_eq!(e.format_state(&body(1, 0), &body(1, 0)).unwrap().chars.bold, Some(false));
    e.apply(&[chars(body(1, 0), body(1, 2), bold())], 0).unwrap();
    assert_eq!(e.format_state(&body(1, 0), &body(1, 0)).unwrap().chars.bold, Some(true));
    // 문단 끝(글자 수)도 마지막 글자.
    let len = e.format_state(&body(1, 7), &body(1, 7)).unwrap();
    assert_eq!(len.chars.bold, Some(false));
}

#[test]
fn state_paras_and_style() {
    let mut e = fixture();
    let center = ParaProps { align: Some(Align::Center), ..ParaProps::default() };
    e.apply(&[paras(body(2, 0), body(2, 0), center)], 0).unwrap();
    let s = e.format_state(&body(2, 1), &body(2, 1)).unwrap();
    assert_eq!(s.paras.align, Some(Align::Center));
    assert_eq!(s.paras_first.align, Align::Center);
    assert_eq!(s.style, Some(0));
    // 가운데 문단 + 다른 문단: 섞임. 스타일은 같다.
    let s = e.format_state(&body(2, 0), &body(3, 2)).unwrap();
    assert_eq!(s.paras.align, None);
    assert_eq!(s.paras_first.align, Align::Center);
    assert_eq!(s.style, Some(0));
    assert_eq!(s.paras.head, Some(HeadKind::None));
    assert!(matches!(s.paras_first.line_spacing, LineSpacingVal::Percent(_)));
}

#[test]
fn state_cell_by_path() {
    let mut e = fixture();
    let size = CharProps { size: Some(2400), ..CharProps::default() };
    e.apply(&[chars(cell(0, 0, 0), cell(0, 0, 2), size)], 0).unwrap();
    let s = e.format_state(&cell(0, 0, 0), &cell(0, 0, 2)).unwrap();
    assert_eq!(s.chars.size, Some(2400));
    // 칸 문단 0의 전체(칸 둘째 글자까지)는 섞인다.
    let s = e.format_state(&cell(0, 0, 0), &cell(0, 0, 4)).unwrap();
    assert_eq!(s.chars.size, None);
    assert_eq!(s.chars_first.size, 2400);
    // 칸 안 여러 문단.
    let s = e.format_state(&cell(0, 0, 0), &cell(0, 2, 2)).unwrap();
    assert_eq!(s.chars.size, None);
    assert_eq!(s.chars_first.size, 2400);
}

#[test]
fn format_state_whole_doc_uses_runs() {
    let mut e = open(&hwp_fixture(120));
    let n = e.core_for_test().document().sections[0].paragraphs.len() as u32;
    let last = e.core_for_test().get_paragraph_length_native(0, n as usize - 1).unwrap() as u32;
    let t = Instant::now();
    let s = e.format_state(&body(0, 0), &body(n - 1, last)).unwrap();
    eprintln!("전체 범위 지금 값 {}문단: {:?}", n, t.elapsed());
    assert!(n > 100);
    assert_eq!(s.chars.bold, Some(false));
    assert!(s.chars.size.is_some());
    assert!(t.elapsed().as_millis() < 2000, "구간으로 센다: {:?}", t.elapsed());
}

#[test]
fn state_range_errors() {
    let mut e = fixture();
    let bad = [
        e.format_state(&body(2, 3), &body(1, 0)),
        e.format_state(&body(1, 3), &body(1, 1)),
        e.format_state(&body(1, 0), &cell(0, 0, 0)),
        e.format_state(&body(99, 0), &body(99, 0)),
        e.format_state(&body(1, 0), &body(1, 999)),
    ];
    for r in bad {
        assert_eq!(r.unwrap_err().code, ErrorCode::BadPosition);
    }
}

#[test]
fn state_locked_flag() {
    let mut e = open(&locked_format_fixture(false));
    // 홀수 문단이 잠긴다.
    assert!(e.format_state(&body(1, 0), &body(1, 2)).unwrap().locked);
    assert!(!e.format_state(&body(2, 0), &body(2, 2)).unwrap().locked);
    // 열린 문단이 하나라도 있으면 잠기지 않았다.
    assert!(!e.format_state(&body(1, 0), &body(2, 2)).unwrap().locked);
    // 문단이 모두 잠겨 기준을 못 만드는 문서는 보기만으로 바뀌고 질의는 성공하며 locked다.
    let mut v = open(&all_locked_hwpx_fixture());
    assert!(v.format_state(&body(0, 0), &body(0, 2)).unwrap().locked);
}

// ---- 카탈로그 ----

#[test]
fn catalog_lists() {
    let mut e = open(&format_fixture_with(false, true));
    e.apply(&[chars(body(1, 0), body(1, 2), color("#c00000"))], 0).unwrap();
    e.apply(&[chars(body(2, 0), body(2, 2), color("#0000ff"))], 0).unwrap();
    e.apply(&[chars(body(2, 2), body(2, 4), color("#0000ff"))], 0).unwrap();
    e.apply(&[chars(body(3, 0), body(3, 1), color("#000000"))], 0).unwrap();
    let c = e.catalog().unwrap();
    // 문단 스타일만(글자 스타일 없음).
    assert!(!c.styles.is_empty());
    let infos = &e.core_for_test().document().doc_info.styles;
    assert!(c.styles.iter().all(|s| infos[s.id as usize].style_type == 0 && s.id <= 255));
    assert_eq!(c.styles.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), {
        infos.iter().filter(|s| s.style_type == 0).map(|s| s.local_name.as_str()).collect::<Vec<_>>()
    });
    // 글꼴: 문서 한글 칸 것 + 고정 목록, 겹침 없이.
    let doc_fonts: Vec<String> =
        e.core_for_test().document().doc_info.font_faces[0].iter().map(|f| f.name.clone()).collect();
    assert_eq!(c.fonts[..doc_fonts.len()], doc_fonts[..]);
    for f in FIXED_FONTS {
        assert_eq!(c.fonts.iter().filter(|n| *n == f).count(), 1, "{f}");
    }
    let mut uniq = c.fonts.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(uniq.len(), c.fonts.len());
    // 쓴 색: 많이 쓴 차례(파랑 4글자, 빨강 2글자), 검정 없음.
    assert_eq!(c.colors, vec!["#0000ff".to_string(), "#c00000".to_string()]);
    assert!(c.colors.len() <= USED_COLORS_MAX);
    assert_eq!((c.bullet, c.numbering), (Some(1), Some(1)));
    assert!(c.font_addable);
    assert_eq!(c.revision, e.revision());
}

/// 대체 글꼴 알림의 밑감: 글에 쓰인 글꼴만, 문서에 적힌 이름과 쪽 그림에 적히는 이름을 짝지어 준다. 뒤의 것은 그 글꼴로 그린 쪽에서
/// 읽은 이름과 같다.
#[test]
fn catalog_pairs_document_fonts_with_drawn_names() {
    let mut core = rhwp::DocumentCore::from_bytes(&format_fixture(false)).unwrap();
    let info = &mut core.document_mut().doc_info;
    // 끝의 `신명 태명조`는 글꼴 표와 모양 표에만 있다. 그릴 때의 이름이 `신명 중명조`와 같아 쪽 그림으로는 가릴 수 없다.
    let written = ["신명 중명조", "신명 견고딕", "HYHeadLine-Medium", "가나다체"];
    let first = info.font_faces[0].len() as u16;
    for name in written.into_iter().chain(["신명 태명조"]) {
        // `신명`은 한컴 전용 글꼴(HFT)이다. 바꿔 적는 규칙이 이 종류를 본다.
        let alt_type = if name.starts_with("신명") { 2 } else { 1 };
        info.font_faces[0].push(rhwp::model::style::Font { name: name.into(), alt_type, ..Default::default() });
    }
    let shape = info.char_shapes.len() as u32;
    for i in 0..=written.len() as u16 {
        let mut c = info.char_shapes[0].clone();
        c.raw_data = None;
        c.font_ids[0] = first + i;
        info.char_shapes.push(c);
    }
    info.raw_stream = None;
    info.raw_stream_dirty = true;
    for i in 0..written.len() {
        let p = &mut core.document_mut().sections[0].paragraphs[1 + i];
        p.apply_char_shape_range(0, p.text.chars().count(), shape + i as u32);
    }
    // 글이 없는 문단의 모양은 세지 않는다. 표 칸의 글은 센다.
    let paras = &mut core.document_mut().sections[0].paragraphs;
    let rhwp::model::control::Control::Table(t) = &mut paras[6].controls[0] else { panic!("표") };
    let inside = &mut t.cells[3].paragraphs[0];
    inside.apply_char_shape_range(0, inside.text.chars().count(), shape);
    let empty = &mut t.cells[1].paragraphs[2];
    assert!(empty.text.is_empty());
    empty.char_shapes[0].char_shape_id = shape + written.len() as u32;
    core.document_mut().sections[0].raw_stream = None;
    let mut e = open(&core.export_hwp_native().unwrap());
    let c = e.catalog().unwrap();
    assert!(c.fonts.iter().any(|f| f == "신명 태명조"), "고르는 목록에는 있다");
    let pairs: Vec<(&str, &str)> = c.doc_fonts.iter().map(|f| (f.name.as_str(), f.drawn.as_str())).collect();
    let base = e.core_for_test().document().doc_info.font_faces[0].iter().map(|f| f.name.as_str()).find(|n| pairs.iter().any(|p| p.0 == *n));
    assert_eq!(pairs.iter().map(|p| p.0).collect::<Vec<_>>(), base.into_iter().chain(written).collect::<Vec<_>>());
    let drawn = |n: &str| pairs.iter().find(|p| p.0 == n).unwrap().1;
    assert_eq!((drawn("신명 중명조"), drawn("가나다체")), ("HY신명조", "가나다체"));
    let svg = e.render_svg(0).unwrap();
    for n in written {
        assert!(svg.contains(&format!("font-family=\"&apos;{}&apos;", drawn(n))), "{n} → {}", drawn(n));
    }
    // 가나다체를 쓰던 문단을 견고딕으로 바꾸면 빠진다.
    let gothic = CharProps { font: Some("신명 견고딕".into()), ..CharProps::default() };
    e.apply(&[chars(body(4, 0), body(4, 5), gothic)], 0).unwrap();
    let left: Vec<String> = e.catalog().unwrap().doc_fonts.into_iter().map(|f| f.name).collect();
    assert!(!left.iter().any(|n| n == "가나다체") && left.iter().any(|n| n == "신명 중명조"), "{left:?}");
}

/// 문단의 글머리표·번호와 빈 누름틀의 안내문도 쪽에 그려지는 글자다. 쓰지 않는 글머리표 정의의 글꼴은 아니다.
#[test]
fn fonts_drawn_only_in_markers_and_guides_are_paired() {
    use rhwp::model::control::Control;
    use rhwp::model::style::{Bullet, Font, HeadType, Numbering};
    let mut core = rhwp::DocumentCore::from_bytes(&hwp_fixture(1)).unwrap();
    // 문단 1~3에 글머리표, 번호, 개요 번호. 문단 5는 빈 누름틀뿐인 줄.
    let end = core.document().sections[0].paragraphs[4].text.chars().count();
    core.split_paragraph_native(0, 4, end, None).unwrap();
    core.insert_click_here_field_at(0, 5, 0, "여기에 쓰세요", "", "칸", true).unwrap();
    let doc = core.document_mut();
    let info = &mut doc.doc_info;
    let names = ["글머리표체", "번호체", "개요체", "안내문체", "안쓰는체"];
    let shape = info.char_shapes.len() as u32;
    for n in names {
        let mut c = info.char_shapes[0].clone();
        c.raw_data = None;
        // 머리 글자는 그 글자의 언어(기호, 숫자는 영문)의 글꼴로 그려진다.
        for (faces, id) in info.font_faces.iter_mut().zip(&mut c.font_ids) {
            *id = faces.len() as u16;
            faces.push(Font { name: n.into(), alt_type: 1, ..Default::default() });
        }
        info.char_shapes.push(c);
    }
    // 안내문은 글이 없는 줄에서 0번 모양으로 그려진다. 글이 쓰던 0번은 자리를 옮긴다.
    info.char_shapes.swap(0, shape as usize + 3);
    let bullet = |id| Bullet { bullet_char: '■', char_shape_id: id, ..Bullet::default() };
    info.bullets.extend([bullet(shape), bullet(shape + 4)]);
    for id in [shape + 1, shape + 2] {
        let mut n = Numbering { start_number: 1, level_start_numbers: [1; 10], ..Numbering::default() };
        n.level_formats[0] = "^1.".into();
        n.heads[0].char_shape_id = id;
        info.numberings.push(n);
    }
    let number = info.numberings.len() as u16;
    let heads = [(HeadType::Bullet, info.bullets.len() as u16 - 1), (HeadType::Number, number - 1), (HeadType::Outline, 0)];
    let shapes = info.para_shapes.len() as u16;
    for (head, id) in heads {
        let mut p = info.para_shapes[0].clone();
        p.raw_data = None;
        (p.head_type, p.numbering_id, p.para_level) = (head, id, 0);
        info.para_shapes.push(p);
    }
    info.raw_stream = None;
    info.raw_stream_dirty = true;
    let sec = &mut doc.sections[0];
    sec.section_def.outline_numbering_id = number;
    for c in &mut sec.paragraphs[0].controls {
        if let Control::SectionDef(d) = c {
            d.outline_numbering_id = number;
        }
    }
    for p in &mut sec.paragraphs {
        p.char_shapes.iter_mut().filter(|r| r.char_shape_id == 0).for_each(|r| r.char_shape_id = shape + 3);
    }
    for i in 0..3u16 {
        sec.paragraphs[1 + usize::from(i)].para_shape_id = shapes + i;
    }
    sec.raw_stream = None;
    let mut e = open(&core.export_hwp_native().unwrap());
    let svg = e.render_svg(0).unwrap();
    let pairs = e.catalog().unwrap().doc_fonts;
    for n in names {
        let drawn = svg.contains(&format!("font-family=\"&apos;{n}&apos;"));
        assert_eq!(drawn, n != "안쓰는체", "{n}: 쪽 그림");
        assert_eq!(pairs.iter().any(|p| p.name == n), drawn, "{n}: {pairs:?}");
    }
}

#[test]
fn catalog_colors_cap_at_four() {
    let mut e = fixture();
    for (i, c) in ["#010000", "#020000", "#030000", "#040000", "#050000"].iter().enumerate() {
        let p = i as u32 + 1;
        e.apply(&[chars(body(p, 0), body(p, 2 + p % 3), color(c))], 0).unwrap();
    }
    let c = e.catalog().unwrap();
    assert_eq!(c.colors.len(), USED_COLORS_MAX);
}

#[test]
fn catalog_heads_none_without_shapes() {
    let mut e = fixture();
    let c = e.catalog().unwrap();
    assert_eq!(c.bullet, None, "rhwp 빈 문서에는 글머리표가 없다");
}

#[test]
fn catalog_cached_per_revision() {
    let mut e = fixture();
    let a = e.catalog().unwrap();
    let b = e.catalog().unwrap();
    assert_eq!(a, b);
    assert_eq!(e.catalog_builds_for_test(), 1, "같은 수정 번호는 한 번만 계산");
    e.apply(&[chars(body(1, 0), body(1, 2), color("#c00000"))], 0).unwrap();
    let c = e.catalog().unwrap();
    assert_eq!(e.catalog_builds_for_test(), 2);
    assert_eq!(c.colors, vec!["#c00000".to_string()]);
    assert_eq!(c.revision, 1);
}

// ---- 글꼴 막기 ----

/// hwpx 머리에서 fontface 하나(LATIN)를 빼 새 글꼴을 받지 못하는 문서로 만든다(T6 `new_font_table_shape_probe`와 같다).
fn drop_latin(o: &[u8]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(o)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut d = Vec::new();
        f.read_to_end(&mut d).unwrap();
        if name == "Contents/header.xml" {
            let h = String::from_utf8(d).unwrap();
            let s = h.find("<hh:fontface lang=\"LATIN\"").expect("LATIN fontface");
            let e = s + h[s..].find("</hh:fontface>").unwrap() + "</hh:fontface>".len();
            let h = format!("{}{}", &h[..s], &h[e..]).replacen("<hh:fontfaces itemCnt=\"7\"", "<hh:fontfaces itemCnt=\"6\"", 1);
            d = h.into_bytes();
        }
        let method = if name == "mimetype" { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        w.start_file(name.as_str(), zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
        w.write_all(&d).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn font_addable_follows_document_base() {
    // hwp와 보통 hwpx 문서는 글꼴을 바꿀 수 있다.
    for bytes in [format_fixture(false), format_fixture(true)] {
        let mut e = open(&bytes);
        assert!(e.catalog().unwrap().font_addable);
        let in_doc = e.core_for_test().document().doc_info.font_faces[0][0].name.clone();
        let font = CharProps { font: Some(in_doc), ..CharProps::default() };
        e.apply(&[chars(body(1, 0), body(1, 2), font)], 0).expect("글꼴 바꾸기");
    }
    assert!(open(&hwpx_fixture(1)).catalog().unwrap().font_addable);
    // fontface 구성이 빠진 hwpx는 글꼴 바꾸기 전부가 막힌다. 다른 모양은 그대로 된다.
    let mut e = open(&drop_latin(&format_fixture(true)));
    assert!(!e.catalog().unwrap().font_addable, "① 카탈로그");
    let in_doc = e.core_for_test().document().doc_info.font_faces[0][0].name.clone();
    let font = |n: &str| chars(body(1, 0), body(1, 2), CharProps { font: Some(n.into()), ..CharProps::default() });
    assert_eq!(err(&mut e, font(&in_doc)), ErrorCode::FontNotAllowed, "② 문서에 있는 글꼴");
    assert_eq!(err(&mut e, font("궁서")), ErrorCode::FontNotAllowed, "② 고정 목록 글꼴");
    assert_eq!(e.revision(), 0, "거절된 명령은 문서를 바꾸지 않는다");
    e.apply(&[chars(body(1, 0), body(1, 2), bold())], 0).expect("③ 굵게는 그대로");
    let size = CharProps { size: Some(1800), ..CharProps::default() };
    e.apply(&[chars(body(1, 0), body(1, 2), size)], 0).expect("③ 크기는 그대로");
    e.apply(&[paras(body(1, 0), body(1, 0), ParaProps { align: Some(Align::Right), ..ParaProps::default() })], 0)
        .expect("③ 문단 모양은 그대로");
    assert!(!e.catalog().unwrap().font_addable, "고친 뒤에도 같다");
}

// ---- 명령 ----

#[test]
fn dispatch_doc_format_and_catalog() {
    let dir = std::env::temp_dir().join(format!("bitgeul-format-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("f.hwp"), format_fixture(false)).unwrap();
    let core = Core::with_fixture_root(dir.clone());
    let sum = dispatch(&core, "doc_open_path", json!({ "path": "f.hwp" })).unwrap();
    let id = sum["docId"].as_str().unwrap().to_string();
    core.docs.wait_settled(&id, std::time::Duration::from_secs(20)).unwrap();
    let pos = |p: u32, o: u32| json!({ "section": 0, "para": p, "offset": o, "cell": [] });
    let v = dispatch(&core, "doc_format", json!({ "docId": id, "start": pos(1, 0), "end": pos(1, 4) })).unwrap();
    assert_eq!(v["docId"], id.as_str());
    assert_eq!(v["chars"]["bold"], Value::Bool(false));
    assert_eq!(v["paras"]["lineSpacing"]["kind"], "percent");
    assert_eq!(v["locked"], false);
    let c = dispatch(&core, "doc_catalog", json!({ "docId": id })).unwrap();
    assert_eq!(c["docId"], id.as_str());
    assert_eq!(c["fontAddable"], true);
    assert!(c["styles"].as_array().is_some_and(|a| !a.is_empty()));
    // 오류.
    let e = dispatch(&core, "doc_format", json!({ "docId": id, "start": pos(2, 3), "end": pos(1, 0) })).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadPosition);
    let e = dispatch(&core, "doc_format", json!({ "docId": "nope", "start": pos(1, 0), "end": pos(1, 0) })).unwrap_err();
    assert_eq!(e.code, ErrorCode::UnknownDoc);
    let e = dispatch(&core, "doc_catalog", json!({ "docId": "nope" })).unwrap_err();
    assert_eq!(e.code, ErrorCode::UnknownDoc);
    let e = dispatch(&core, "doc_format", json!({ "docId": id })).unwrap_err();
    assert_eq!(e.code, ErrorCode::BadArgs);
    let _ = std::fs::remove_dir_all(&dir);
}
