//! hwp와 hwpx를 서로 바꾸기(`bitgeul_core::convert`).
//! `cargo test -p bitgeul-core --all-features --test convert`

use std::io::{Cursor, Read, Write};

use bitgeul_core::convert::{exchange, targets, Converted};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, deflate, plain};
use bitgeul_core::preserve::text_walk;
use bitgeul_core::protocol::{ConvertNote, ConvertThing, DocFormat, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{self as t, marked};
use rhwp::document_core::queries::document_info::DocumentSummary;
use rhwp::model::control::{Control, UnknownControl};
use rhwp::model::header_footer::MasterPage;
use rhwp::DocumentCore;

/// 글, 표, 그림, 각주, 메모, 링크, 누름틀, 글상자, 머리말이 저마다 든 문서들.
fn samples(hwpx: bool) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("여러 쪽", if hwpx { t::hwpx_fixture(3) } else { t::hwp_fixture(3) }),
        ("표", t::table_fixture2(hwpx)),
        ("쪽을 넘는 표", t::paged_table_fixture(hwpx, 60)),
        ("캡션", t::caption_table_fixture(hwpx)),
        ("그림", t::picture_fixture(hwpx)),
        ("모양", t::format_fixture(hwpx)),
        ("머리말과 각주", t::zone_fixture(hwpx)),
        ("미주", t::endnote_fixture(hwpx, true)),
        ("칸 안 각주", t::cell_note_fixture(hwpx, true)),
        ("메모와 링크", t::memo_link_fixture(hwpx)),
        ("여러 쪽 메모", t::paged_memo_fixture(hwpx)),
        ("양식", t::form_fixture(hwpx)),
        ("글상자", t::box_fixture(hwpx, true)),
        ("칸 안 글상자", t::cell_box_fixture(hwpx)),
    ]
}

/// 한글 형식끼리 바꾼다.
fn convert(bytes: &[u8]) -> Result<Converted, bitgeul_core::engine::EngineError> {
    let from = DocEngine::open(bytes)?.format();
    exchange(bytes, targets(from)[0])
}

fn made(bytes: &[u8]) -> Converted {
    convert(bytes).unwrap_or_else(|e| panic!("바꾸기: {e:?}"))
}

fn core(bytes: &[u8]) -> DocumentCore {
    DocumentCore::from_bytes(bytes).expect("열기")
}

/// 글과 표와 그림이 빠지거나 옮겨 가지 않는다. 다르다고 하는 것은 줄 배치가 없던 칸이 있는 쪽의 자리뿐이고, 갔다가 돌아와도 글이 같다.
#[test]
fn everything_we_know_goes_along() {
    for hwpx in [false, true] {
        for (name, bytes) in samples(hwpx) {
            let c = made(&bytes);
            assert_eq!(c.to, if hwpx { DocFormat::Hwp } else { DocFormat::Hwpx }, "{name}");
            let only_places = c.notes.iter().all(|n| matches!(n, ConvertNote::Drawn { .. }));
            assert!(only_places, "{name} hwpx {hwpx}: {:?}", c.notes);
            let loose = matches!(name, "양식" | "글상자" | "칸 안 글상자") && !hwpx;
            assert!(loose || c.notes.is_empty(), "{name} hwpx {hwpx}: {:?}", c.notes);
            assert_eq!(text_walk(&core(&c.bytes)), text_walk(&core(&bytes)), "{name}");
            let back = made(&c.bytes);
            assert_eq!(text_walk(&core(&back.bytes)), text_walk(&core(&bytes)), "{name}: 돌아온 것");
        }
    }
}

/// 바꾼 파일은 여느 받은 파일처럼 고치고 저장할 수 있다.
#[test]
fn a_converted_file_is_edited_and_saved_as_usual() {
    for hwpx in [false, true] {
        for (name, bytes) in samples(hwpx) {
            let c = made(&bytes);
            let mut e = DocEngine::open(&c.bytes).unwrap();
            let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
            e.apply(&[EditCmd::InsertText { at, text: "고침 ".into() }], 0).unwrap_or_else(|x| panic!("{name}: {x:?}"));
            let saved = marked::save(&mut e).unwrap_or_else(|x| panic!("{name}: {x}"));
            assert!(text_walk(&core(&saved))[0].contains("고침 "), "{name}");
        }
    }
}

/// 제목과 지은이 같은 문서 정보도 따라간다(만든 프로그램 이름으로 바뀌지 않는다).
#[test]
fn the_summary_goes_along() {
    for hwpx in [false, true] {
        let mut d = core(&t::format_fixture(hwpx));
        let want = DocumentSummary { title: Some("2학기 <계획> & 결과".into()), author: Some("도구리".into()), keywords: Some("공문".into()), ..d.document_summary() };
        d.update_document_summary(want.clone());
        let bytes = if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.unwrap();
        let now = core(&made(&bytes).bytes).document_summary();
        assert_eq!((now.title, now.author, now.keywords), (want.title, want.author, want.keywords), "hwpx {hwpx}");
        assert_eq!(now.created_at, want.created_at, "hwpx {hwpx}");
    }
}

fn dropped(c: &Converted) -> Vec<ConvertThing> {
    c.notes.iter().filter_map(|n| if let ConvertNote::Dropped { what } = n { Some(*what) } else { None }).collect()
}

/// hwpx 항목들을 바꾸거나 더한다.
fn with_parts(file: &[u8], parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(file)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opt = zip::write::SimpleFileOptions::default();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        if parts.iter().all(|p| p.0 != name) {
            let mut v = Vec::new();
            f.read_to_end(&mut v).unwrap();
            let opt = if name == "mimetype" { opt.compression_method(zip::CompressionMethod::Stored) } else { opt };
            w.start_file(name, opt).unwrap();
            w.write_all(&v).unwrap();
        }
    }
    for (name, v) in parts {
        w.start_file(*name, opt).unwrap();
        w.write_all(v).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn read_part(file: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(file)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

fn read_wide(file: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(file)).unwrap();
    let mut v = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut v).unwrap();
    String::from_utf16_lossy(&v.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())
}

/// hwp 스트림들을 바꾸거나 더한다.
fn with_streams(file: &[u8], streams: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).unwrap();
    for (name, v) in streams {
        if let Some((dir, _)) = name.rsplit_once('/').filter(|d| !d.0.is_empty()) {
            c.create_storage_all(dir).unwrap();
        }
        c.create_stream(name).unwrap().write_all(v).unwrap();
    }
    c.flush().unwrap();
    c.into_inner().into_inner()
}

/// 문서 모형에 드러나지 않는 것도 받은 파일에서 찾아 말한다. 빈 스크립트와 추적 설정만 있는 문서에는 말하지 않는다.
#[test]
fn what_only_the_file_holds_is_named() {
    let hwp = t::hwp_fixture(1);
    assert_eq!(dropped(&made(&hwp)), []);
    let streams = cfb_streams(&hwp).unwrap();
    let comp = compressed(&streams).unwrap();
    // 변경 추적 기록(태그 0x60) 하나를 DocInfo 끝에 더한다.
    let mut info = plain(&streams, "/DocInfo", comp).unwrap();
    info.extend_from_slice(&(0x60u32 | (1 << 10) | (8 << 20)).to_le_bytes());
    info.extend_from_slice(&[0; 8]);
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let one = |s: &str| [&(s.encode_utf16().count() as u32).to_le_bytes()[..], &wide(s)].concat();
    let script = deflate(&[one("var 셈 = 1;"), one("function 인사() { }"), vec![0; 8], vec![0xff; 4]].concat());
    let full = with_streams(
        &hwp,
        &[
            ("/DocInfo", if comp { deflate(&info) } else { info }),
            ("/Scripts/DefaultJScript", script),
            ("/DocHistory/HistoryLastDoc", vec![1, 2, 3]),
            ("/DocOptions/DigitalSignature", vec![1, 2, 3]),
        ],
    );
    let c = made(&full);
    // 스크립트는 두 쪽 모두 옮겨진다.
    assert_eq!(dropped(&c), [ConvertThing::Tracked, ConvertThing::History, ConvertThing::Signature]);
    assert!(read_wide(&c.bytes, "Scripts/sourceScripts").contains("인사"));

    let hwpx = t::hwpx_fixture(1);
    assert_eq!(dropped(&made(&hwpx)), []);
    let head = read_part(&hwpx, "Contents/header.xml");
    let at = head.rfind("</hh:head>").unwrap();
    let head = format!("{}<hh:trackChanges itemCnt=\"1\"><hh:trackChange id=\"1\" type=\"Insert\" date=\"2026-12-01T00:00:00Z\" authorID=\"1\" hide=\"0\"/></hh:trackChanges>{}", &head[..at], &head[at..]);
    let full = with_parts(&hwpx, &[("Contents/header.xml", head.as_bytes()), ("META-INF/signatures.xml", b"<s/>")]);
    assert_eq!(dropped(&made(&full)), [ConvertThing::Tracked, ConvertThing::Signature]);
    let full = with_parts(&hwpx, &[("Scripts/headerScripts", &wide("var 셈 = 1;")), ("Scripts/sourceScripts", &wide("function 인사() { }"))]);
    assert_eq!(dropped(&made(&full)), []);
}

/// 형광펜 뒤에 있는 링크는 rhwp가 자리를 밀어 읽는다. 바로잡은 자리로 옮긴다.
#[test]
fn a_link_after_a_pen_stays_on_its_words() {
    let bytes = marked::build(marked::Place::Body, true, &["칠한 낱말과 {L끝말}을 잇는 글"]);
    let penned = marked::with_section(&bytes, |x| {
        assert_eq!(x.matches("낱말").count(), 1);
        x.replace("낱말", "<hp:markpenBegin color=\"#FFFF00\"/>낱말<hp:markpenEnd/>")
    });
    let c = made(&penned);
    let on = |b: &[u8]| {
        let doc = core(b);
        doc.document().sections[0].paragraphs[0].field_ranges.iter().map(|r| (r.start_char_idx, r.end_char_idx)).collect::<Vec<_>>()
    };
    assert_eq!(on(&c.bytes), [(7, 9)]);
    assert!(!c.notes.iter().any(|n| matches!(n, ConvertNote::Moved { .. })), "{:?}", c.notes);
}

/// 마지막 쪽의 바탕쪽은 여는 형식마다 다른 곳에 적힌다. 그 글을 두 번 세어 달라졌다고 하지 않는다.
#[test]
fn a_last_page_sheet_is_counted_once() {
    for hwpx in [false, true] {
        let mut d = core(&if hwpx { t::hwpx_fixture(2) } else { t::hwp_fixture(2) });
        let mut words = d.document().sections[0].paragraphs[1].clone();
        words.controls.clear();
        let sheet = |ext: bool| MasterPage {
            paragraphs: vec![words.clone()],
            text_width: 42000,
            text_height: 60000,
            is_extension: ext,
            overlap: ext,
            ext_flags: if ext { 3 } else { 0 },
            ..Default::default()
        };
        let sheets = vec![sheet(false), sheet(true)];
        let sec = &mut d.document_mut().sections[0];
        sec.section_def.master_pages = sheets.clone();
        for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            if let Control::SectionDef(s) = c {
                s.master_pages = sheets.clone();
            }
        }
        sec.raw_stream = None;
        let bytes = if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.unwrap();
        assert_eq!(core(&bytes).document().sections[0].section_def.master_pages.len(), 2, "hwpx {hwpx}");
        let c = made(&bytes);
        let false_alarm = |n: &ConvertNote| matches!(n, ConvertNote::Text { .. } | ConvertNote::Lost { .. });
        assert!(!c.notes.iter().any(false_alarm), "hwpx {hwpx}: {:?}", c.notes);
    }
}

/// 다른 형식에 담기지 않는 개체는 몇 개가 빠지는지 센다.
#[test]
fn what_is_left_out_is_counted() {
    let mut d = core(&t::hwp_fixture(1));
    for para in [0, 1] {
        let at = TextPos { section: 0, para, offset: 0, cell: vec![] };
        t::put_mark(&mut d, &at, Control::Unknown(UnknownControl { ctrl_id: 0x7a7a_7a7a }));
    }
    let c = made(&d.export_hwp_native().unwrap());
    assert_eq!(c.notes, [ConvertNote::Lost { what: ConvertThing::Other, count: 2 }]);
}

#[test]
fn only_hancom_formats_that_we_can_edit() {
    assert_eq!([DocFormat::Hwp, DocFormat::Hwpx, DocFormat::Hwp3, DocFormat::Hml].map(|f| targets(f)[0]), [DocFormat::Hwpx, DocFormat::Hwp, DocFormat::Hwpx, DocFormat::Hwpx]);
    assert_eq!(exchange(&t::hwp_fixture(1), DocFormat::Hwp).unwrap_err().code, ErrorCode::NotEditable);
    assert!(convert(b"not a document").is_err());
    // 배포용 문서는 형식을 바꿔도 풀리지 않는다.
    let hwp = t::hwp_fixture(1);
    let mut head = cfb_streams(&hwp).unwrap()["/FileHeader"].clone();
    head[36] |= 4;
    let locked = with_streams(&hwp, &[("/FileHeader", head)]);
    let e = convert(&locked).unwrap_err();
    assert!(matches!(e.code, ErrorCode::NotEditable | ErrorCode::Distribution | ErrorCode::Corrupt), "{e:?}");
}

const HML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><HWPML Version="2.91"><HEAD/><BODY><SECTION Id="0"><P ParaShape="0" Style="0"><TEXT CharShape="0"><CHAR>옛 형식의 첫 문단</CHAR></TEXT></P><P ParaShape="0" Style="0"><TEXT CharShape="0"><TABLE BorderFill="1" CellSpacing="0" ColCount="2" RowCount="1"><SHAPEOBJECT ZOrder="0"><SIZE Height="1000" Width="20000"/><POSITION TreatAsChar="true"/></SHAPEOBJECT><ROW><CELL BorderFill="1" ColAddr="0" ColSpan="1" Height="1000" RowAddr="0" RowSpan="1" Width="10000"><PARALIST><P ParaShape="0" Style="0"><TEXT CharShape="0"><CHAR>가</CHAR></TEXT></P></PARALIST></CELL><CELL BorderFill="1" ColAddr="1" ColSpan="1" Height="1000" RowAddr="0" RowSpan="1" Width="10000"><PARALIST><P ParaShape="0" Style="0"><TEXT CharShape="0"><CHAR>나</CHAR></TEXT></P></PARALIST></CELL></ROW></TABLE></TEXT></P></SECTION></BODY><TAIL/></HWPML>"#;

/// 고칠 수 없는 옛 형식(hml)은 hwpx로 바꾸면 고칠 수 있다. hwp 3.x는 표본이 없어 여기서 보지 못한다.
#[test]
fn an_old_format_becomes_an_editable_hwpx() {
    let was = DocEngine::open(HML.as_bytes()).unwrap();
    assert_eq!((was.format(), was.editability().editable), (DocFormat::Hml, false));
    let c = made(HML.as_bytes());
    assert_eq!(c.to, DocFormat::Hwpx);
    assert!(!c.notes.iter().any(|n| matches!(n, ConvertNote::Text { .. } | ConvertNote::Lost { .. })), "{:?}", c.notes);
    let texts = text_walk(&core(&c.bytes));
    assert_eq!(texts, text_walk(&core(HML.as_bytes())));
    assert_eq!(texts.concat(), "옛 형식의 첫 문단가나");
    let mut e = DocEngine::open(&c.bytes).unwrap();
    let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
    e.apply(&[EditCmd::InsertText { at, text: "고침 ".into() }], 0).unwrap();
    marked::save(&mut e).unwrap();
}
