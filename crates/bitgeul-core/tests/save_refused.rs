//! 고칠 수는 있는데 저장이 거절되던 문서들. `cargo test -p bitgeul-core --all-features --test save_refused`
//!
//! 표본을 재어(`corpus_save.rs`의 `corpus_save_refused`) 찾은 까닭마다 그 꼴을 만든 문서로 옮겼다. 저마다 저장이 되는지와, 그 규칙이
//! 거절해야 할 것을 여전히 거절하는지를 함께 본다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::engine::save::Refusal;
use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::records::{cfb_streams, compressed, deflate, parse_recs, plain, TAG_CTRL_HEADER, TAG_TABLE};
use bitgeul_core::preserve::{merge, verify_units, PreserveError, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{CellStep, CharProps, EditCmd, TextPos};
use bitgeul_core::testkit::{clear_synth_lines, edit_fixture, format_fixture_with, hwp_fixture, hwpx_fixture, EditFixture};
use rhwp::DocumentCore;

const HEADER: &str = "Contents/header.xml";
const SECTION: &str = "Contents/section0.xml";

// ---- 도우미 ----

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn cell(para: u32, cell: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![CellStep { control: 0, cell, para: 0 }] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn bold(para: u32) -> EditCmd {
    EditCmd::FormatChars { start: at(para, 0), end: at(para, 2), props: CharProps { bold: Some(true), ..CharProps::default() } }
}

fn edited(o: &[u8], cmd: &EditCmd) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    e.apply(std::slice::from_ref(cmd), 0).expect("고치기");
    e
}

/// 제품의 저장과 같은 길: 병합, 단위 검사, 다시 열어 견주기.
fn save(e: &mut DocEngine) -> Result<(SaveSnapshot, Vec<u8>), Refusal> {
    let snap = e.export_for_save().expect("내보내기");
    let x = snap.merged()?;
    snap.check(&x)?;
    Ok((snap, x))
}

fn export(core: &DocumentCore, hwpx: bool) -> Vec<u8> {
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// zip 항목 하나를 `f`로 바꾼 문서.
fn with_entry(b: &[u8], name: &str, f: impl Fn(String) -> String) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut e = z.by_index(i).expect("항목");
        let n = e.name().expect("이름").into_owned();
        let mut d = Vec::new();
        e.read_to_end(&mut d).expect("읽기");
        let method = if n == "mimetype" { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        w.start_file(n.as_str(), zip::write::SimpleFileOptions::default().compression_method(method)).expect("쓰기");
        let d = if n == name { f(String::from_utf8(d).expect("UTF-8")).into_bytes() } else { d };
        w.write_all(&d).expect("쓰기");
    }
    w.finish().expect("끝").into_inner()
}

fn entry(b: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    let mut s = String::new();
    z.by_name(name).expect("항목").read_to_string(&mut s).expect("읽기");
    s
}

/// 풀린 구역 0 스트림.
fn section(file: &[u8]) -> Vec<u8> {
    stream(file, "/BodyText/Section0")
}

fn stream(file: &[u8], name: &str) -> Vec<u8> {
    let s = cfb_streams(file).expect("CFB");
    plain(&s, name, compressed(&s).expect("압축 플래그")).expect("스트림")
}

fn with_section(file: &[u8], sec: &[u8]) -> Vec<u8> {
    with_stream(file, "/BodyText/Section0", sec)
}

/// 풀린 스트림 `name`을 `data`로 바꾼 파일.
fn with_stream(file: &[u8], name: &str, data: &[u8]) -> Vec<u8> {
    let comp = compressed(&cfb_streams(file).expect("CFB")).expect("압축 플래그");
    let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).expect("CFB 열기");
    let data = if comp { deflate(data) } else { data.to_vec() };
    c.create_stream(name).expect("스트림").write_all(&data).expect("쓰기");
    c.flush().expect("flush");
    c.into_inner().into_inner()
}

/// rhwp의 줄 배치 표지가 없는 문서(한/글이나 다른 프로그램이 쓴 것처럼).
fn untagged(file: Vec<u8>) -> Vec<u8> {
    let mut c = cfb::CompoundFile::open(Cursor::new(file)).expect("CFB 열기");
    if c.is_stream("/RhwpLineSegTags") {
        c.remove_stream("/RhwpLineSegTags").expect("표지 빼기");
    }
    c.flush().expect("flush");
    c.into_inner().into_inner()
}

// ---- 받은 그대로 ----

/// 첫 문단의 줄이 rhwp가 재는 것보다 높게 적힌 문서: 그 문단을 고쳤다 되돌리면 줄이 다시 재어져 쪽 수가 준다.
fn tall(hwpx: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&if hwpx { hwpx_fixture(1) } else { hwp_fixture(1) }).expect("열기");
    clear_synth_lines(&mut core);
    let ps = &mut core.document_mut().sections[0].paragraphs;
    let more = 60_000;
    for (i, l) in ps.iter_mut().enumerate().flat_map(|(i, p)| p.line_segs.iter_mut().map(move |l| (i, l))) {
        if i == 0 {
            (l.line_height, l.text_height, l.baseline_distance) = (l.line_height + more, l.text_height + more, l.baseline_distance + more);
        } else {
            l.vertical_pos += more;
        }
    }
    let o = export(&core, hwpx);
    if hwpx { o } else { untagged(o) }
}

/// 고쳤다 되돌린 문서의 저장본은 받은 파일 그대로다. 화면의 쪽 수가 달라져 있어도 저장한다.
#[test]
fn undone_edits_save_the_received_file() {
    for hwpx in [false, true] {
        let o = tall(hwpx);
        let mut e = edited(&o, &insert(at(0, 0), "가"));
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        let snap = e.export_for_save().expect("내보내기");
        let x = snap.merged().expect("병합");
        assert!(x == o, "hwpx={hwpx}: 저장본은 받은 그대로");
        let count = |b: &[u8]| DocEngine::open(b).expect("열기").page_count();
        assert_ne!(count(&snap.r1), count(&o), "hwpx={hwpx}: 시험 준비(되돌린 화면의 쪽 수가 다르다)");
        snap.check(&x).unwrap_or_else(|why| panic!("hwpx={hwpx}: {why}"));
    }
}

/// 원본 바이트라도, 화면에 고침이 남아 있으면 쪽 수를 그대로 견준다(병합이 고침을 놓친 것을 막는다).
#[test]
fn the_received_file_does_not_stand_for_an_edit() {
    for hwpx in [false, true] {
        let o = if hwpx { hwpx_fixture(1) } else { hwp_fixture(1) };
        let mut e = edited(&o, &EditCmd::PageBreak { at: at(3, 0), on: true });
        let snap = e.export_for_save().expect("내보내기");
        let got = snap.check(&o);
        assert!(matches!(got, Err(Refusal::Saved(VerifyFailure::PageCount { preserved: 1, r1: 2 }))), "hwpx={hwpx}: {got:?}");
        assert!(save(&mut e).is_ok(), "hwpx={hwpx}");
    }
}

// ---- 설명문이 없는 표 머리 ----

/// 옛 판의 표: 표 머리에 설명문이 없고(몸 44바이트) 표 레코드에 영역 수가 없다. rhwp는 둘 다 적으므로 표의 자기 부분이 O ≠ R0'다.
fn old_table() -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).expect("열기");
    clear_synth_lines(&mut core);
    let o = untagged(export(&core, false));
    let sec = section(&o);
    let mut out = Vec::new();
    for r in parse_recs(&sec).expect("레코드") {
        let body = &sec[r.body..r.end];
        let mut body = body.to_vec();
        if r.tag == TAG_TABLE {
            assert!(body.ends_with(&[0, 0]), "영역 수 0");
            body.truncate(body.len() - 2);
        } else if r.tag == TAG_CTRL_HEADER && body.starts_with(b" lbt") {
            body.resize(44, 0);
        }
        out.extend_from_slice(&(u32::from(r.tag) | (u32::from(r.level) << 10) | ((body.len() as u32) << 20)).to_le_bytes());
        out.extend_from_slice(&body);
    }
    with_section(&o, &out)
}

/// 표 머리마다 (몸 길이, 높이).
fn table_heads(file: &[u8]) -> Vec<(usize, u32)> {
    let sec = section(file);
    let heads = parse_recs(&sec).expect("레코드").into_iter().filter(|r| r.tag == TAG_CTRL_HEADER);
    let bodies = heads.map(|r| &sec[r.body..r.end]).filter(|b| b.starts_with(b" lbt"));
    bodies.map(|b| (b.len(), u32::from_le_bytes([b[20], b[21], b[22], b[23]]))).collect()
}

/// 설명문이 없는 표의 칸을 길게 고쳐 표가 높아져도 저장한다. 표 머리의 길이는 받은 그대로고 높이만 늘어난다.
#[test]
fn a_table_without_a_note_grows() {
    let o = old_table();
    let was = table_heads(&o);
    assert!(was.iter().all(|h| h.0 == 44), "시험 준비: {was:?}");
    let mut e = edited(&o, &insert(cell(1, 3, 1), &"가나다라마바사 ".repeat(20)));
    let snap = e.export_for_save().expect("내보내기");
    assert_eq!(table_heads(&snap.r1)[0].0, 46, "시험 준비: rhwp는 빈 설명문을 적는다");
    let (_, x) = save(&mut e).expect("저장");
    let now = table_heads(&x);
    assert!(now[0].0 == 44 && now[0].1 > was[0].1 && now[1..] == was[1..], "{was:?} -> {now:?}");
}

// ---- 처음부터 빈 참조 ----

/// `x` 안 속성 `attr`의 값을 모두 `to`로.
fn with_attr(x: &str, attr: &str, to: &str) -> String {
    let key = format!("{attr}=\"");
    let mut parts = x.split(&key);
    let mut out = parts.next().unwrap_or("").to_string();
    for p in parts {
        out.push_str(&key);
        out.push_str(to);
        out.push_str(&p[p.find('"').expect("값의 끝")..]);
    }
    out
}

/// 구역 정의가 처음부터 없는 테두리("0"번. 표는 1부터 센다)를 가리키는 hwpx도 글자 모양을 고쳐 저장한다. 새로 생긴 빈 참조는 막는다.
#[test]
fn a_reference_that_was_always_empty_stays() {
    let o = with_entry(&hwpx_fixture(1), SECTION, |x| {
        let (from, to) = (x.find("<hp:secPr").expect("구역 정의"), x.find("</hp:secPr>").expect("끝"));
        format!("{}{}{}", &x[..from], with_attr(&x[from..to], "borderFillIDRef", "0"), &x[to..])
    });
    let zero = "borderFillIDRef=\"0\"";
    assert!(entry(&o, SECTION).contains(zero) && !entry(&o, HEADER).contains("<hh:borderFill id=\"0\""), "시험 준비");
    let mut e = edited(&o, &bold(0));
    let (snap, x) = save(&mut e).expect("저장");
    assert!(entry(&x, SECTION).contains(zero));
    assert_ne!(entry(&x, HEADER), entry(&o, HEADER), "글자 모양이 머리에 늘어난다");
    // rhwp가 쓴 구역에 받은 파일이 쓰지 않던 빈 번호가 생기면 병합이 막는다.
    let r1 = entry(&snap.r1, SECTION);
    let at = r1.find("borderFillIDRef=\"").expect("테두리 참조");
    let bad = with_entry(&snap.r1, SECTION, |x| format!("{}{}", &x[..at], x[at..].replacen(zero, "borderFillIDRef=\"77\"", 1)));
    let got = merge(&snap.base, &bad, &snap.journal, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::HeaderChanged);
    // 단위 검사도 따로 막는다.
    let bad = with_entry(&x, SECTION, |x| x.replacen(zero, "borderFillIDRef=\"77\"", 1));
    assert_eq!(verify_units(&snap.base, &bad, &snap.r1, &snap.journal), Err(VerifyFailure::Header));
}

// ---- 머리의 접두어 ----

/// 머리에 다른 접두어(`ns0`)를 쓴 hwpx도 글자 모양을 고쳐 저장한다. rhwp는 번호 모양의 조각을 그 접두어째 베껴 적는다.
#[test]
fn a_header_with_another_prefix_saves() {
    let o = with_entry(&format_fixture_with(true, true), HEADER, |x| {
        x.replace("<hh:", "<ns0:").replace("</hh:", "</ns0:").replace("xmlns:hh=", "xmlns:ns0=")
    });
    let (snap, x) = save(&mut edited(&o, &bold(0))).expect("저장");
    let r1 = entry(&snap.r1, HEADER);
    assert!(r1.contains("<ns0:") && !r1.contains("xmlns:ns0="), "시험 준비: rhwp가 베껴 적은 조각");
    let (was, now) = (entry(&o, HEADER), entry(&x, HEADER));
    assert!(now.len() > was.len() && !now.contains("<hh:"), "늘어난 요소도 받은 접두어를 쓴다");
    // 선언하지 않은 접두어의 요소가 저장본에 들어오면 막는다.
    let at = now.rfind("</ns0:charPr>").expect("늘어난 글자 모양");
    let bad = with_entry(&x, HEADER, |h| format!("{}<hh:italic/>{}", &h[..at], &h[at..]));
    assert_eq!(verify_units(&snap.base, &bad, &snap.r1, &snap.journal), Err(VerifyFailure::Header));
}

// ---- 문서 정보 끝의 채움 ----

/// 문서 정보의 마지막 레코드 뒤에 레코드가 아닌 채움(예약 태그의 머리가 스트림 끝을 넘는다)이 붙어 온 hwp도 글을 고쳐 저장한다. 문서
/// 정보는 채움까지 받은 그대로다. 모양을 고치면 표를 맞출 수 없으므로 거절한다.
#[test]
fn padding_after_the_document_info_stays() {
    let whole = hwp_fixture(1);
    let mut info = stream(&whole, "/DocInfo");
    info.extend_from_slice(&(480u32 << 20).to_le_bytes());
    info.extend_from_slice(&[0; 31]);
    let o = with_stream(&whole, "/DocInfo", &info);
    let (_, x) = save(&mut edited(&o, &insert(at(3, 1), "가"))).expect("저장");
    assert!(x != o && stream(&x, "/DocInfo") == info);
    let got = save(&mut edited(&o, &bold(3)));
    assert!(matches!(got, Err(Refusal::Merge(PreserveError::Parse(_)))), "{:?}", got.map(|_| ()));
}
