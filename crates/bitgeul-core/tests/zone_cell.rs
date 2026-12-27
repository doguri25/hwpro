//! 머리말·꼬리말 안 표의 칸 글과 모양(`docs/dev/M5-글자리-넓히기.md` 14절).
//! `cargo test -p bitgeul-core --all-features --test zone_cell`
//!
//! 자리는 두 걸음이다: `[머리말 컨트롤, 표 컨트롤]`. 저장은 제품과 같은 길(내보내기 → 병합 → 단위 검사 → 검증)이고, 고치지 않은 칸은
//! 저장본에서도 받은 바이트 그대로인지 레코드(hwp)와 XML(hwpx)로 따로 본다.
#![cfg(feature = "testkit")]

use std::sync::Arc;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, TAG_LIST_HEADER};
use bitgeul_core::preserve::{merge, note_format_walk, note_walk, text_walk, verify, verify_units, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{
    Align, CaretZone, CellStep, CharProps, EditCmd, EditResult, ErrorCode, MarginKind, Motion, ParaProps, PicRef, TextPos, ZoneField,
};
use bitgeul_core::testkit::{inner_first_para, lock_paras, margin_box_fixture, margin_picture_fixture, margin_table_fixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;

const TAGS: &str = "/RhwpLineSegTags";

// ---- 시험 문서 ----

fn each_para(paras: &mut [Paragraph], f: &mut dyn FnMut(&mut Paragraph)) {
    for p in paras {
        f(p);
        for c in &mut p.controls {
            if let Control::Table(t) = c {
                t.cells.iter_mut().for_each(|cell| each_para(&mut cell.paragraphs, f));
            }
        }
    }
}

/// `margin_table_fixture`를 한/글이 쓴 문서처럼 만든 것: 머리말·꼬리말(칸까지)의 줄 높이가 rhwp의 계산과 다르고 rhwp의 표지가 없다.
fn fixture(hwpx: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&margin_table_fixture(hwpx)).expect("열기");
    for sec in &mut core.document_mut().sections {
        sec.raw_stream = None;
        for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            let paras = match c {
                Control::Header(h) => &mut h.paragraphs,
                Control::Footer(f) => &mut f.paragraphs,
                _ => continue,
            };
            each_para(paras, &mut |p| {
                for l in &mut p.line_segs {
                    l.line_spacing += 40;
                    l.tag &= !(1u32 << 31);
                }
            });
        }
    }
    core.document_mut().extra_streams.retain(|(n, _)| n != TAGS);
    if hwpx {
        return core.export_hwpx_native().expect("hwpx 내보내기");
    }
    let mut c = cfb::CompoundFile::open(std::io::Cursor::new(core.export_hwp_native().expect("hwp 내보내기"))).expect("CFB");
    if c.is_stream(TAGS) {
        c.remove_stream(TAGS).expect("표지 빼기");
    }
    c.flush().expect("CFB 쓰기");
    c.into_inner().into_inner()
}

// ---- 도우미 ----

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn inner(c: &Control, header: bool) -> Option<&[Paragraph]> {
    match (c, header) {
        (Control::Header(h), true) => Some(&h.paragraphs),
        (Control::Footer(f), false) => Some(&f.paragraphs),
        _ => None,
    }
}

/// 머리말(꼬리말) 컨트롤과 그 안의 표 문단, 표 컨트롤의 순번.
fn table_at(core: &DocumentCore, header: bool) -> (u32, u32, u32) {
    let paras = &core.document().sections[0].paragraphs[0];
    let (c, inside) = paras.controls.iter().enumerate().find_map(|(c, x)| inner(x, header).map(|p| (c, p))).expect("머리말·꼬리말");
    let found = inside.iter().enumerate().find_map(|(p, x)| x.controls.iter().position(|c| matches!(c, Control::Table(_))).map(|t| (p, t)));
    let (p, t) = found.expect("안의 표");
    (c as u32, p as u32, t as u32)
}

fn table(core: &DocumentCore, header: bool) -> &Table {
    let (c, p, t) = table_at(core, header);
    let paras = inner(&core.document().sections[0].paragraphs[0].controls[c as usize], header).expect("머리말·꼬리말");
    let Control::Table(t) = &paras[p as usize].controls[t as usize] else { panic!("표") };
    t
}

/// 머리말(꼬리말) 안 표의 칸 `cell`, 칸 문단 `para`, 글자 `offset`.
fn at(e: &DocEngine, header: bool, cell: u32, para: u32, offset: u32) -> TextPos {
    let (c, p, t) = table_at(e.core_for_test(), header);
    let cell = vec![CellStep { control: c, cell: 0, para: p }, CellStep { control: t, cell, para }];
    TextPos { section: 0, para: 0, offset, cell }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

/// 칸마다의 문단 글.
fn cells(e: &DocEngine, header: bool) -> Vec<Vec<String>> {
    table(e.core_for_test(), header).cells.iter().map(|c| c.paragraphs.iter().map(|p| p.text.clone()).collect()).collect()
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// 쪽마다의 그림(잘라내기 이름의 번호는 뺀다: `tests/zone_edit.rs`).
fn screen(e: &mut DocEngine) -> Vec<String> {
    let plain = |svg: Arc<str>| {
        let mut parts = svg.split("body-clip-");
        let first = parts.next().unwrap_or_default().to_string();
        parts.fold(first, |all, x| all + "body-clip-" + x.trim_start_matches(|c: char| c.is_ascii_digit()))
    };
    (0..e.page_count()).map(|p| plain(e.render_svg(p).expect("그리기"))).collect()
}

/// 고치지 않고 모든 구역을 다시 조판한 화면.
fn laid(e: &mut DocEngine) -> Vec<String> {
    for s in 0..e.core_for_test().document().sections.len() {
        e.core_mut_for_test().document_mut().sections[s].raw_provenance = None;
        e.core_mut_for_test().refresh_section_native(s).expect("다시 조판");
    }
    e.after_change_for_test();
    screen(e)
}

fn undo(e: &mut DocEngine) -> EditResult {
    e.undo(0).expect("되돌리기").expect("되돌릴 것")
}

fn walks(e: &DocEngine) -> (Vec<String>, Vec<String>) {
    (text_walk(e.core_for_test()), note_walk(e.core_for_test()))
}

fn code(r: Result<EditResult, bitgeul_core::engine::EngineError>) -> ErrorCode {
    r.expect_err("막음").code
}

/// 저장본에서 머리말과 꼬리말 안 표 칸마다의 바이트(칸 머리와 칸 문단 전부, 줄 배치까지). 머리말 여섯 칸, 꼬리말 여섯 칸.
fn cell_bytes(file: &[u8], hwpx: bool) -> Vec<Vec<u8>> {
    if hwpx {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).expect("zip");
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("Contents/section0.xml").expect("구역"), &mut xml).expect("읽기");
        let mut out = Vec::new();
        for tag in ["hp:header", "hp:footer"] {
            let (from, to) = (xml.find(&format!("<{tag} ")).expect(tag), xml.find(&format!("</{tag}>")).expect(tag));
            let part = &xml[from..to];
            out.extend(part.split("<hp:tc ").skip(1).map(|x| x.as_bytes()[..x.find("</hp:tc>").expect("칸 끝")].to_vec()));
        }
        return out;
    }
    let s = cfb_streams(file).expect("CFB");
    let b = plain(&s, "/BodyText/Section0", compressed(&s).expect("압축")).expect("구역");
    let recs = parse_recs(&b).expect("레코드");
    let mut out: Vec<Vec<u8>> = Vec::new();
    // 머리말 컨트롤은 level 1, 그 문단 2, 표 컨트롤 3, 칸 목록 머리 4.
    let mut on = false;
    for r in &recs {
        let v = &b[r.body..r.end];
        match r.level {
            0 => on = false,
            1 => on = v.starts_with(b"daeh") || v.starts_with(b"toof"),
            _ => {}
        }
        if on && r.level == 4 && r.tag == TAG_LIST_HEADER {
            out.push(Vec::new());
        }
        if on && r.level >= 4 && r.tag != rhwp_table_tag() {
            out.last_mut().expect("칸").extend_from_slice(&b[r.start..r.end]);
        }
    }
    out
}

/// 표 속성 레코드(`HWPTAG_TABLE`). 칸 앞에 하나 있다.
fn rhwp_table_tag() -> u16 {
    0x10 + 61
}

/// 고친 칸 `at`(머리말 0~5, 꼬리말 6~11) 말고는 저장본의 칸이 받은 것과 바이트까지 같다.
fn others_untouched(o: &[u8], x: &[u8], hwpx: bool, touched: usize, what: &str) {
    let (a, b) = (cell_bytes(o, hwpx), cell_bytes(x, hwpx));
    assert_eq!((a.len(), b.len()), (12, 12), "{what}: 칸 수");
    for (i, (p, q)) in a.iter().zip(&b).enumerate() {
        if (p == q) == (i == touched) {
            let show = |v: &[u8]| if hwpx { String::from_utf8_lossy(v).into_owned() } else { format!("{v:?}") };
            panic!("{what}: 칸 {i}\n받은 것 {}\n저장본 {}", show(p), show(q));
        }
    }
}

// ---- 글 ----

struct Case {
    what: &'static str,
    cmds: Vec<EditCmd>,
    /// 칸 3의 문단들.
    texts: Vec<&'static str>,
    caret: (u32, u32),
}

/// 머리말 표의 칸 3("머10", "둘째 줄")에 하는 일들.
fn cases(e: &DocEngine) -> Vec<Case> {
    let p = |para, offset| at(e, true, 3, para, offset);
    let del = |a: (u32, u32), b: (u32, u32)| vec![EditCmd::DeleteRange { from: p(a.0, a.1), to: p(b.0, b.1) }];
    let case = |what, cmds, texts: &[&'static str], caret| Case { what, cmds, texts: texts.to_vec(), caret };
    vec![
        case("넣기", vec![insert(p(0, 1), "리말\t")], &["머리말\t10", "둘째 줄"], (0, 4)),
        case("지우기", del((1, 0), (1, 3)), &["머10", "줄"], (1, 0)),
        case("여러 문단 지우기", del((0, 1), (1, 3)), &["머줄"], (0, 1)),
        case("모두 지우기", del((0, 0), (1, 4)), &[""], (0, 0)),
        case(
            "바꾸기",
            vec![EditCmd::ReplaceRange { start: p(1, 0), end: p(1, 2), text: "두 번째".into(), expect: "둘째".into() }],
            &["머10", "두 번째 줄"],
            (1, 4),
        ),
        case("나누기", vec![EditCmd::SplitParagraph { at: p(0, 1) }], &["머", "10", "둘째 줄"], (1, 0)),
        case("합치기", vec![EditCmd::JoinWithPrevious { at: p(1, 0) }], &["머10둘째 줄"], (0, 3)),
        case(
            "여러 줄이 되게 넣기",
            vec![insert(p(0, 0), "가나다라마바사아자차카타파하 가나다라마바사아자차카타파하 ")],
            &["가나다라마바사아자차카타파하 가나다라마바사아자차카타파하 머10", "둘째 줄"],
            (0, 30),
        ),
    ]
}

/// 글이 바뀌고 저장본에 들어간다. 다른 칸은 바이트 그대로고, 막 연 저장본의 화면이 고친 화면과 같다. 되돌리면 받은 파일이다. 실제
/// 문서처럼 구역 첫 문단이 안쪽만 열린 문서다. 통째로 열린 문단은 rhwp가 쓴 것을 단위째 받으므로 문단 `id`가 달라질 수 있다.
#[test]
fn text_commands_are_saved_and_undone() {
    for hwpx in [false, true] {
        let o = inner_first_para(fixture(hwpx), hwpx);
        let first = laid(&mut open(&o));
        let foot = cells(&open(&o), false);
        for case in cases(&open(&o)) {
            let what = format!("{} hwpx={hwpx}", case.what);
            let mut e = open(&o);
            let walk = walks(&e);
            let r = e.apply(&case.cmds, 0).expect(&what);
            let mut want = cells(&open(&o), true);
            want[3] = case.texts.iter().map(|t| t.to_string()).collect();
            assert_eq!((cells(&e, true), cells(&e, false)), (want.clone(), foot.clone()), "{what}");
            assert_eq!(walks(&e).0, walk.0, "{what}: 본문");
            assert_eq!((r.caret.pos, r.caret.zone), (at(&e, true, 3, case.caret.0, case.caret.1), Some(CaretZone::Header)), "{what}");

            let (out, shown) = (save(&mut e), screen(&mut e));
            others_untouched(&o, &out, hwpx, 3, &what);
            let mut re = open(&out);
            assert_eq!(cells(&re, true), want, "{what}: 저장본");
            assert_eq!(walks(&re), walks(&e), "{what}: 저장본");
            assert_eq!(laid(&mut re), shown, "{what}: 저장본의 화면");

            let back = undo(&mut e);
            assert_eq!(back.caret.zone, Some(CaretZone::Header), "{what}: 되돌린 커서");
            assert_eq!(walks(&e), walk, "{what}: 되돌리기");
            assert_eq!(screen(&mut e), first, "{what}: 되돌린 화면");
            assert_eq!(save(&mut e), o, "{what}: 되돌린 저장본");

            e.redo(0).expect("다시 하기").expect("다시 할 것");
            assert_eq!((save(&mut e), screen(&mut e)), (out, shown), "{what}: 다시 한 저장본과 화면");
            undo(&mut e);
            assert_eq!(save(&mut e), o, "{what}: 두 번째로 되돌린 저장본");
        }
    }
}

/// 저장본의 머리말 안 그림들(hwpx).
fn pictures(file: &[u8]) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).expect("zip");
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("Contents/section0.xml").expect("구역"), &mut xml).expect("읽기");
    let head = &xml[..xml.find("</hp:header>").expect("머리말")];
    head.split("<hp:pic ").skip(1).map(|x| x[..x.find("</hp:pic>").expect("그림 끝")].to_string()).collect()
}

/// 그림이 든 머리말(rhwp가 `pic`의 자식 차례를 바꿔 쓴다): 머리말 글과 칸 글을 고쳐도 그림은 받은 바이트 그대로다. 그림이 든 문단을
/// 나누거나 그 앞에 글을 넣어도 같고, 그림을 지우는 것은 고치기 전에 막힌다.
#[test]
fn pictures_in_a_header_stay_the_original() {
    let o = inner_first_para(margin_picture_fixture(), true);
    let r0 = DocumentCore::from_bytes(&o).expect("열기").export_hwpx_native().expect("내보내기");
    let was = pictures(&o);
    assert_eq!(was.len(), 2);
    assert!(was.iter().zip(&pictures(&r0)).all(|(a, b)| a != b), "rhwp가 쓴 차례와 다른 그림");
    let e = open(&o);
    let cell = |c, offset| at(&e, true, c, 0, offset);
    let own = |para, offset| TextPos { offset, cell: vec![CellStep { para, ..cell(0, 0).cell[0] }], ..cell(0, 0) };
    for (what, cmds) in [
        ("다른 칸 글", vec![insert(cell(3, 1), "가나")]),
        ("그림이 든 칸의 글", vec![insert(cell(2, 1), "가나")]),
        ("그림이 든 칸의 글 모두 지우기", vec![EditCmd::DeleteRange { from: cell(2, 0), to: cell(2, 3) }]),
        ("그림이 든 칸 나누기", vec![EditCmd::SplitParagraph { at: cell(2, 1) }]),
        ("그림이 든 문단 앞에서 나누고 글 넣기", vec![EditCmd::SplitParagraph { at: cell(2, 0) }, insert(cell(2, 0), "가")]),
        ("머리말 글", vec![insert(own(0, 1), "가나")]),
        ("머리말 문단 나누기", vec![EditCmd::SplitParagraph { at: own(0, 2) }]),
    ] {
        let mut e = open(&o);
        let first = laid(&mut open(&o));
        e.apply(&cmds, 0).expect(what);
        let (out, shown) = (save(&mut e), screen(&mut e));
        assert_ne!(out, o, "{what}");
        assert_eq!(pictures(&out), was, "{what}");
        let mut re = open(&out);
        assert_eq!((cells(&re, true), walks(&re)), (cells(&e, true), walks(&e)), "{what}: 저장본");
        assert_eq!(laid(&mut re), shown, "{what}: 저장본의 화면");
        undo(&mut e);
        assert_eq!((screen(&mut e), save(&mut e)), (first, o.clone()), "{what}: 되돌리기");
    }
    // 그림의 뒤까지 지우는 범위는 막는다.
    let mut e2 = open(&o);
    assert_eq!(code(e2.apply(&[EditCmd::DeleteRange { from: own(0, 1), to: own(1, 0) }], 0)), ErrorCode::ZoneUnsupported);
    assert_eq!(save(&mut e2), o);
}

/// 구역 XML과, 그것을 바꿔 다시 묶은 파일.
fn section_xml(file: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).expect("zip");
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("Contents/section0.xml").expect("구역"), &mut xml).expect("읽기");
    xml
}

fn with_section_xml(file: &[u8], xml: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).expect("zip");
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).expect("항목");
        if f.name().expect("이름") == "Contents/section0.xml" {
            w.start_file("Contents/section0.xml", zip::write::SimpleFileOptions::default()).expect("항목");
            std::io::Write::write_all(&mut w, xml.as_bytes()).expect("쓰기");
        } else {
            w.raw_copy_file(f).expect("옮기기");
        }
    }
    w.finish().expect("끝").into_inner()
}

/// 문단의 이름공간 접두어가 `hp`가 아닌 문서에서도 글상자와 그림이 든 머리말을 고쳐 저장한다. 개체의 줄 배치가 정말 다르면 독립 검사가
/// 잡는 것은 접두어와 상관없다.
#[test]
fn objects_in_a_header_are_compared_without_the_prefix() {
    let hp = inner_first_para(margin_box_fixture(), true);
    let ns1 = with_section_xml(&hp, &section_xml(&hp).replace("xmlns:hp=", "xmlns:ns1=").replace("<hp:", "<ns1:").replace("</hp:", "</ns1:"));
    for (o, pfx) in [(hp, "hp"), (ns1, "ns1")] {
        let objects = |xml: &str| -> Vec<String> {
            let head = &xml[..xml.find(&format!("</{pfx}:header>")).expect("머리말")];
            let part = |tag: &str| -> Vec<String> {
                let (from, to) = (format!("<{pfx}:{tag} "), format!("</{pfx}:{tag}>"));
                head.split(&from).skip(1).map(|x| x[..x.find(&to).expect("끝")].to_string()).collect()
            };
            [part("pic"), part("rect")].concat()
        };
        let was = objects(&section_xml(&o));
        assert_eq!(was.len(), 3, "{pfx}");
        assert!(was[2].contains(":linesegarray>"), "{pfx}: 글상자에 줄 배치가 있다");
        let e = open(&o);
        let own = TextPos { offset: 1, cell: vec![at(&e, true, 0, 0, 0).cell[0]].into_iter().map(|s| CellStep { para: 0, ..s }).collect(), ..at(&e, true, 0, 0, 0) };
        for (what, to) in [("칸 글", at(&e, true, 3, 0, 1)), ("머리말 글", own)] {
            let mut e = open(&o);
            e.apply(&[insert(to, "가나")], 0).expect(what);
            let snap = e.export_for_save().expect("내보내기");
            let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
            let xml = section_xml(&out);
            assert_eq!(verify_units(&snap.base, &out, &snap.r1, &snap.journal), Ok(()), "{pfx} {what}: 단위 검사");
            verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
            assert_eq!(objects(&xml), was, "{pfx} {what}: 개체는 받은 바이트");
            assert!(pfx == "hp" || !xml.contains("<hp:"), "{pfx} {what}: 받은 접두어");
            assert_eq!(walks(&open(&out)), walks(&e), "{pfx} {what}: 저장본");
            // 줄 배치의 값이 정말 다르면 여전히 거절한다: 고치는 동안 달라진 글상자(R1), 병합본에서 손대지 않은 칸.
            let refused = Err(VerifyFailure::Outside { section: 0, unit: 0 });
            let spoil = |file: &[u8], after: &str| {
                let x = section_xml(file);
                let from = x.find(after).expect(after);
                let v = from + x[from..].find("vertsize=\"").expect("줄 높이") + 10;
                with_section_xml(file, &format!("{}7{}", &x[..v], &x[v..]))
            };
            let r1 = spoil(&snap.r1, "<hp:rect ");
            assert_eq!(verify_units(&snap.base, &out, &r1, &snap.journal), refused, "{pfx} {what}: 값이 다른 글상자 줄 배치");
            let x = spoil(&out, "머12<");
            assert_eq!(verify_units(&snap.base, &x, &snap.r1, &snap.journal), refused, "{pfx} {what}: 값이 다른 칸 줄 배치");
            undo(&mut e);
            assert_eq!(save(&mut e), o, "{pfx} {what}: 되돌리기");
        }
    }
}

// ---- 커서 ----

/// 모든 칸의 모든 글자 자리에 커서가 서고, 그 네모를 누르면 그 자리로 돌아온다. 이동과 선택은 칸을 넘지 않는다.
#[test]
fn carets_stand_in_every_cell() {
    for hwpx in [false, true] {
        for (header, which) in [(true, MarginKind::Header), (false, MarginKind::Footer)] {
            let mut e = open(&fixture(hwpx));
            let what = format!("hwpx={hwpx} {which:?}");
            // 줄이 넘어가는 칸과 빈 칸도 본다.
            let long = "가나다라마바사아자차카타파하 가나다라마바사아자차카타파하 ";
            let (from, to) = (at(&e, header, 2, 0, 0), at(&e, header, 2, 0, 3));
            e.apply(&[insert(at(&e, header, 0, 0, 0), long), EditCmd::DeleteRange { from, to }], 0).expect(&what);
            let all = cells(&e, header);
            for (cell, paras) in all.iter().enumerate() {
                let p = |para: usize, offset: u32| at(&e, header, cell as u32, para as u32, offset);
                let ends = (p(0, 0), p(paras.len() - 1, paras.last().unwrap().chars().count() as u32));
                let spots: Vec<TextPos> =
                    paras.iter().enumerate().flat_map(|(i, t)| (0..=t.chars().count() as u32).map(move |o| (i, o))).map(|(i, o)| p(i, o)).collect();
                for (k, pos) in spots.iter().enumerate() {
                    let what = format!("{what} {pos:?}");
                    let r = e.caret_rect(pos).expect(&what).expect(&what);
                    let z = e.zone_info(0, which, Some((r.x, r.y + r.height / 2.0))).expect(&what);
                    assert!(!z.locked, "{what}");
                    let c = z.caret.expect(&what);
                    assert_eq!(c.zone, Some(if header { CaretZone::Header } else { CaretZone::Footer }), "{what}");
                    // 필드는 글자 하나로 여러 글자를 보이므로 네모의 자리로 견준다.
                    let near = c.rect.expect(&what);
                    assert_eq!((c.pos.cell.len(), &c.pos.cell[1].cell), (2, &pos.cell[1].cell), "{what}");
                    assert!((near.x - r.x).abs() < 0.5, "{what}: {near:?} {r:?}");
                    let mut go = |m| e.move_caret(pos, m, None).expect(&what).pos;
                    let next = spots.get(k + 1).unwrap_or(pos);
                    let prev = k.checked_sub(1).map_or(pos, |k| &spots[k]);
                    assert_eq!((&go(Motion::Right), &go(Motion::Left)), (next, prev), "{what}");
                    // 이동마다 쪽 그림을 다시 지어 느리므로 나머지는 칸의 처음과 끝에서만 본다.
                    if k == 0 || k + 1 == spots.len() {
                        assert_eq!((go(Motion::DocStart), go(Motion::DocEnd)), ends, "{what}");
                        for m in [Motion::Up, Motion::Down, Motion::LineStart, Motion::LineEnd, Motion::WordLeft, Motion::WordRight] {
                            assert_eq!(go(m).cell[1].cell, cell as u32, "{what} {m:?}");
                        }
                    }
                }
                let s = e.select(&ends.0, &ends.1).expect(&what);
                assert_eq!((s.rects.is_empty(), s.zone.is_some()), (ends.0 == ends.1, true), "{what} 칸 {cell}");
            }
            // 여러 줄인 칸에서 아래로 가면 같은 칸의 다음 줄이다.
            let top = at(&e, header, 0, 0, 1);
            let down = e.move_caret(&top, Motion::Down, None).expect(&what);
            assert!(down.pos.offset > 1 && down.pos.cell == top.cell, "{what}: {down:?}");
            // 다른 칸이나 머리말 글까지 고르면 처음 칸의 끝(앞쪽이면 처음)에서 멈춘다. 머리말 글에서 칸까지 고르면 표가 놓인 자리까지다.
            // 본문으로는 이어지지 않는다.
            let p = |cell: u32, para: usize, offset: usize| at(&e, header, cell, para as u32, offset as u32);
            let end = p(0, all[0].len() - 1, all[0].last().unwrap().chars().count());
            let own = TextPos { offset: 0, cell: vec![top.cell[0]], ..top.clone() };
            let body = TextPos { offset: 0, cell: vec![], ..top.clone() };
            let cases = [
                (top.clone(), p(1, 0, 0), Ok(end)),
                (p(1, 0, 1), top.clone(), Ok(p(1, 0, 0))),
                (top.clone(), body, Err(ErrorCode::BadPosition)),
                (top.clone(), p(99, 0, 0), Err(ErrorCode::BadPosition)),
            ];
            for (a, f, want) in cases {
                assert_eq!(e.select(&a, &f).map(|s| s.focus).map_err(|e| e.code), want, "{what} {a:?} {f:?}");
            }
            assert_eq!(e.select(&own, &top).expect(&what).focus.cell, own.cell, "{what}");
        }
    }
}

/// 머리말 표의 칸 1에 글 "가나"·"다라"·"마바"인 문단 셋(한 줄씩, 위 맞춤)을 두고 `lined`인 문단에만 줄 배치를 남긴 문서.
fn mixed_lines(hwpx: bool, lined: [bool; 3]) -> Vec<u8> {
    let o = fixture(hwpx);
    let to = at(&open(&o), true, 1, 0, 0);
    let path = |para: usize| -> Vec<(usize, usize, usize)> {
        to.cell.iter().map(|s| (s.control as usize, s.cell as usize, s.para as usize)).take(1).chain([(to.cell[1].control as usize, 1, para)]).collect()
    };
    let mut core = DocumentCore::from_bytes(&o).expect("열기");
    let cell = |core: &mut DocumentCore, f: &mut dyn FnMut(&mut rhwp::model::table::Cell)| {
        let sec = &mut core.document_mut().sections[0];
        sec.raw_stream = None;
        let Control::Header(h) = &mut sec.paragraphs[0].controls[to.cell[0].control as usize] else { panic!("머리말") };
        let Control::Table(t) = &mut h.paragraphs[to.cell[0].para as usize].controls[to.cell[1].control as usize] else { panic!("표") };
        f(&mut t.cells[1]);
    };
    cell(&mut core, &mut |c| {
        c.vertical_align = rhwp::model::table::VerticalAlign::Top;
        c.paragraphs = vec![c.paragraphs[0].clone(); 3];
        c.paragraphs.iter_mut().zip(["가나", "다라", "마바"]).for_each(|(p, t)| {
            p.delete_text_at(0, p.text.chars().count());
            p.insert_text_at(0, t);
        });
    });
    for para in 0..3 {
        core.insert_text_in_cell_by_path(0, 0, &path(para), 0, "").expect("줄 재기");
    }
    cell(&mut core, &mut |c| {
        for (p, on) in c.paragraphs.iter_mut().zip(lined) {
            p.line_segs.iter_mut().for_each(|l| l.tag &= !(1 << 31));
            if !on {
                p.line_segs.clear();
            }
        }
    });
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 줄 배치가 없는 문단이 섞인 칸(다른 프로그램이 만든 문서): 고쳐도 아래 문단이 위로 겹치지 않고, 손대지 않은 문단의 줄 배치는 받은 값이다.
#[test]
fn paragraphs_without_lines_keep_the_ones_below_in_place() {
    let cell = |e: &DocEngine, para, offset| at(e, true, 1, para, offset);
    let tops = |e: &mut DocEngine, what: &str| -> Vec<(f32, f32)> {
        let n = cells(e, true)[1].len() as u32;
        (0..n).map(|p| e.caret_rect(&cell(e, p, 0)).expect(what).expect(what)).map(|r| (r.y, r.height)).collect()
    };
    let stacked = |e: &mut DocEngine, what: &str| {
        let t = tops(e, what);
        assert!(t.windows(2).all(|w| w[1].0 >= w[0].0 + w[0].1 - 0.5), "{what}: 겹치지 않는다 {t:?}");
    };
    let lines = |e: &DocEngine| -> Vec<Vec<i32>> {
        table(e.core_for_test(), true).cells[1].paragraphs.iter().map(|p| p.line_segs.iter().map(|l| l.vertical_pos).collect()).collect()
    };
    let e = open(&mixed_lines(true, [true; 3]));
    let end = |para| cell(&e, para, 2);
    let split = |para, offset| EditCmd::SplitParagraph { at: cell(&e, para, offset) };
    let join = |para| EditCmd::JoinWithPrevious { at: cell(&e, para, 0) };
    let cut = |para| EditCmd::DeleteRange { from: cell(&e, para, 0), to: cell(&e, para, 1) };
    let center = |para| EditCmd::FormatParas { start: cell(&e, para, 0), end: end(para), props: ParaProps { align: Some(Align::Center), ..Default::default() } };
    let big = |para| EditCmd::FormatChars { start: cell(&e, para, 0), end: end(para), props: CharProps { size: Some(2000), ..Default::default() } };
    // (줄 배치가 있는 문단, 명령들, 손대지 않아 줄 배치가 그대로여야 하는(없었으면 없어야 하는) 문단)
    let cases: Vec<([bool; 3], Vec<EditCmd>, Vec<usize>)> = vec![
        ([true, false, true], vec![insert(end(0), "사")], vec![1, 2]),
        ([true, false, true], vec![insert(end(1), "사")], vec![0, 2]),
        ([false, false, true], vec![insert(end(1), "사")], vec![0, 2]),
        ([false, false, true], vec![insert(end(0), "사")], vec![1, 2]),
        ([false, true, true], vec![insert(end(1), "사")], vec![0, 2]),
        ([true, false, true], vec![cut(1)], vec![0, 2]),
        ([true, false, true], vec![center(1)], vec![0, 2]),
        ([true, false, true], vec![big(0)], vec![1]),
        ([false, false, true], vec![big(1)], vec![0]),
        ([false, false, false], vec![split(2, 1), insert(end(1), "사")], vec![0]),
        ([false, false, true], vec![split(1, 1), insert(end(0), "사")], vec![]),
        ([true, false, true], vec![split(0, 1), insert(cell(&e, 2, 1), "사")], vec![]),
        ([true, false, true], vec![join(1), insert(end(0), "사")], vec![]),
        ([true, true, true], vec![insert(end(0), "사"), insert(end(1), "아")], vec![2]),
    ];
    let mut bad = Vec::new();
    let docs = [false, true].into_iter().flat_map(|hwpx| cases.iter().enumerate().map(move |c| (hwpx, c)));
    for (hwpx, (k, (lined, cmds, kept))) in docs {
        let o = mixed_lines(hwpx, *lined);
        let mut e = open(&o);
        let what = format!("hwpx={hwpx} {k}: {lined:?}");
        let was = lines(&e);
        assert_eq!(was.iter().map(|l| !l.is_empty()).collect::<Vec<_>>(), *lined, "{what}: 시험 준비");
        stacked(&mut e, &what);
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for (i, cmd) in cmds.iter().enumerate() {
                e.apply(std::slice::from_ref(cmd), i as u64 * 10_000).expect(&what);
                stacked(&mut e, &format!("{what} 명령 {i}"));
            }
            let now = lines(&e);
            for &p in kept {
                assert_eq!(now[p], was[p], "{what}: 손대지 않은 문단 {p}의 줄 배치");
            }
            let out = save(&mut e);
            let mut re = open(&out);
            assert_eq!(lines(&re), now, "{what}: 저장본의 줄 배치");
            assert_eq!(screen(&mut re), screen(&mut e), "{what}: 막 연 저장본의 화면");
            while e.undo(0).expect("되돌리기").is_some() {}
            assert_eq!(save(&mut e), o, "{what}: 되돌리기");
        }));
        if let Err(p) = ran {
            bad.push(p.downcast_ref::<String>().cloned().unwrap_or_default());
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// 머리말의 표와 같은 문단에 떠 있는 글상자를 놓고, 그 글상자 안에도 같은 순번의 2×3 표를 넣은 문서.
fn table_in_a_box(hwpx: bool) -> Vec<u8> {
    let o = fixture(hwpx);
    let (header, host, _) = table_at(open(&o).core_for_test(), true);
    let mut core = DocumentCore::from_bytes(&o).expect("열기");
    let last = core.get_paragraph_count_native(0).expect("문단 수") - 1;
    core.create_shape_control_native(0, last, 0, 45_000, 4000, 0, 3500, false, "InFrontOfText", "textbox", false, false, &[]).expect("글상자");
    let sec = &mut core.document_mut().sections[0];
    sec.raw_stream = None;
    let p = &mut sec.paragraphs[last];
    let k = p.controls.iter().position(|c| matches!(c, Control::Shape(_))).expect("글상자");
    let mut shape = p.controls.remove(k);
    p.ctrl_data_records.truncate(k);
    p.char_count -= 8;
    let Control::Header(h) = &mut sec.paragraphs[0].controls[header as usize] else { panic!("머리말") };
    let host = &mut h.paragraphs[host as usize];
    let Control::Shape(s) = &mut shape else { panic!("글상자") };
    s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자 글").paragraphs = vec![host.clone()];
    host.controls.push(shape);
    host.ctrl_data_records.push(None);
    host.char_count += 8;
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 머리말 글상자 안의 표는 고칠 수 있는 자리가 아니다. 눌러도 옆에 바로 놓인 표의 칸이 아니라 머리말 글로 간다.
#[test]
fn a_table_in_a_box_is_not_the_table_beside_it() {
    use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
    /// 글상자 안(`boxed`)이나 밖의 표의 칸 `cell`의 가운데.
    fn middle(n: &RenderNode, boxed: bool, cell: u32) -> Option<(f32, f32)> {
        if let RenderNodeType::Table(t) = &n.node_type {
            return n.children.iter().filter(|_| t.cell_context.is_some() == boxed).find_map(|c| match &c.node_type {
                RenderNodeType::TableCell(k) if k.model_cell_index == Some(cell) => {
                    Some(((c.bbox.x + c.bbox.width / 2.0) as f32, (c.bbox.y + c.bbox.height / 2.0) as f32))
                }
                _ => None,
            });
        }
        n.children.iter().find_map(|c| middle(c, boxed, cell))
    }
    for hwpx in [false, true] {
        let mut e = open(&table_in_a_box(hwpx));
        let what = format!("hwpx={hwpx}");
        let tree = e.core_for_test().build_page_render_tree(0).expect("그림 나무");
        let head = tree.root.children.iter().find(|n| matches!(n.node_type, RenderNodeType::Header)).expect("머리말");
        let (inside, beside) = (middle(head, true, 1).expect("글상자 안의 표"), middle(head, false, 1).expect("바로 놓인 표"));
        let mut hit = |at| e.zone_info(0, MarginKind::Header, Some(at)).expect(&what).caret.expect(&what).pos;
        let pos = hit(beside);
        assert_eq!((pos.cell.len(), pos.cell[1].cell), (2, 1), "{what}: 바로 놓인 표의 칸");
        let pos = hit(inside);
        assert_eq!(pos.cell.len(), 1, "{what}: 글상자 안의 표 {pos:?}");
        // 바로 놓인 표의 커서 네모는 그 표에 있다.
        let r = e.caret_rect(&at(&e, true, 1, 0, 0)).expect(&what).expect(&what);
        assert!((r.y + r.height / 2.0 - beside.1).abs() < 12.0, "{what}: {r:?} {beside:?}");
    }
}

/// 세로쓰기 칸은 글자 자리를 맞추지 못해 네모가 없다. 화면은 네모 없이도 머리말 안임을 안다(`tableRoutes.test.ts`).
#[test]
fn a_vertical_cell_has_no_caret_box() {
    for hwpx in [false, true] {
        let o = fixture(hwpx);
        let mut core = DocumentCore::from_bytes(&o).expect("열기");
        let (header, host, control) = table_at(&core, true);
        let sec = &mut core.document_mut().sections[0];
        sec.raw_stream = None;
        let Control::Header(h) = &mut sec.paragraphs[0].controls[header as usize] else { panic!("머리말") };
        let Control::Table(t) = &mut h.paragraphs[host as usize].controls[control as usize] else { panic!("표") };
        t.cells[1].text_direction = 1;
        let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        let mut e = open(&o);
        let (flat, vertical) = (at(&e, true, 0, 0, 0), at(&e, true, 1, 0, 0));
        assert!(e.caret_rect(&flat).expect("칸 0").is_some(), "hwpx={hwpx}");
        assert_eq!(e.caret_rect(&vertical).expect("칸 1"), None, "hwpx={hwpx}");
    }
}

/// 여러 쪽에 그려지는 머리말의 칸: 들어온 쪽의 네모를 준다. 그 쪽 밖의 글은 전과 같이 머리말 글로 간다.
#[test]
fn a_cell_is_drawn_on_the_page_it_was_entered_on() {
    for hwpx in [false, true] {
        let mut core = DocumentCore::from_bytes(&fixture(hwpx)).expect("열기");
        for _ in 0..60 {
            core.split_paragraph_native(0, 0, 0, None).expect("문단 나누기");
        }
        let o = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        let mut e = open(&o);
        assert!(e.page_count() >= 2, "hwpx={hwpx}: {}", e.page_count());
        let pos = at(&e, true, 4, 0, 1);
        let first = e.caret_rect(&pos).expect("커서").expect("네모");
        assert_eq!(first.page, 0, "hwpx={hwpx}");
        let z = e.zone_info(1, MarginKind::Header, Some((first.x, first.y + first.height / 2.0))).expect("누르기");
        assert_eq!(z.caret.expect("자리").pos, pos, "hwpx={hwpx}");
        let second = e.caret_rect(&pos).expect("커서").expect("네모");
        assert_eq!((second.page, second.x, second.y), (1, first.x, first.y), "hwpx={hwpx}");
        // 고친 뒤의 커서도 그 쪽이다.
        let r = e.apply(&[insert(pos, "가")], 0).expect("넣기");
        assert_eq!(r.caret.rect.expect("네모").page, 1, "hwpx={hwpx}");
    }
}

/// 꼬리말의 표(글자처럼 놓이지 않은 것)도 같다. 쪽 번호가 든 칸에서는 번호가 글자 하나처럼 움직이고, 새 번호도 넣는다.
#[test]
fn a_footer_cell_keeps_its_page_number() {
    let numbers = |e: &DocEngine, i: usize| {
        let c = &table(e.core_for_test(), false).cells[i];
        c.paragraphs.iter().flat_map(|p| &p.controls).filter(|c| matches!(c, Control::AutoNumber(_))).count()
    };
    for hwpx in [false, true] {
        let o = fixture(hwpx);
        let e = open(&o);
        assert_eq!((numbers(&e, 5), numbers(&e, 4)), (1, 0), "hwpx={hwpx}");
        let p = |cell, offset| at(&e, false, cell, 0, offset);
        for (what, cell, cmd, left) in [
            ("앞에 넣기", 5, insert(p(5, 0), "앞 "), 1),
            ("뒤에 넣기", 5, insert(p(5, 4), " 쪽"), 1),
            ("번호 지우기", 5, EditCmd::DeleteRange { from: p(5, 3), to: p(5, 4) }, 0),
            ("번호 넣기", 4, EditCmd::InsertZoneField { at: p(4, 1), kind: ZoneField::Page }, 1),
            ("다른 칸에 넣기", 0, insert(p(0, 0), "가"), 0),
        ] {
            let what = format!("{what} hwpx={hwpx}");
            let mut e = open(&o);
            let first = laid(&mut open(&o));
            let r = e.apply(&[cmd], 0).expect(&what);
            assert_eq!(r.caret.zone, Some(CaretZone::Footer), "{what}");
            assert_eq!(numbers(&e, cell), left, "{what}");
            let out = save(&mut e);
            others_untouched(&o, &out, hwpx, 6 + cell, &what);
            let mut re = open(&out);
            assert_eq!((numbers(&re, cell), walks(&re)), (left, walks(&e)), "{what}: 저장본");
            assert_eq!(laid(&mut re), screen(&mut e), "{what}: 저장본의 화면");
            undo(&mut e);
            assert_eq!((screen(&mut e), save(&mut e)), (first, o.clone()), "{what}: 되돌리기");
        }
    }
}

/// 글자 모양과 문단 모양. 값이 저장본에 들어가고 되돌아오며, 같은 값이면 기록하지 않는다.
#[test]
fn shapes_are_saved_and_undone() {
    for hwpx in [false, true] {
        let o = fixture(hwpx);
        let e = open(&o);
        let (a, b) = (at(&e, true, 3, 0, 0), at(&e, true, 3, 1, 4));
        let bold = CharProps { bold: Some(true), ..CharProps::default() };
        let big = CharProps { size: Some(2400), ..CharProps::default() };
        let right = ParaProps { align: Some(Align::Right), ..ParaProps::default() };
        for (what, cmd) in [
            ("굵게", EditCmd::FormatChars { start: a.clone(), end: b.clone(), props: bold }),
            ("크기", EditCmd::FormatChars { start: a.clone(), end: b.clone(), props: big }),
            ("정렬", EditCmd::FormatParas { start: a.clone(), end: b.clone(), props: right }),
        ] {
            let what = format!("{what} hwpx={hwpx}");
            let mut e = open(&o);
            let (first, shapes) = (laid(&mut open(&o)), note_format_walk(e.core_for_test()));
            assert!(!e.format_state(&a, &b).expect(&what).locked, "{what}");
            let r = e.apply(std::slice::from_ref(&cmd), 0).expect(&what);
            assert_eq!(r.skipped, 0, "{what}");
            assert_ne!(note_format_walk(e.core_for_test()), shapes, "{what}: 모양이 바뀜");
            let out = save(&mut e);
            others_untouched(&o, &out, hwpx, 3, &what);
            let mut re = open(&out);
            assert_eq!(note_format_walk(re.core_for_test()), note_format_walk(e.core_for_test()), "{what}: 저장본");
            assert_eq!(laid(&mut re), screen(&mut e), "{what}: 저장본의 화면");
            let revision = e.revision();
            e.apply(&[cmd], 0).expect(&what);
            assert_eq!(e.revision(), revision, "{what}: 같은 값");
            undo(&mut e);
            assert_eq!((screen(&mut e), save(&mut e)), (first, o.clone()), "{what}: 되돌리기");
        }
    }
}

/// 조합 글은 보이기만 한다. 취소하면 조합하기 전과 같고, 확정한 화면은 조합하던 화면과 같다.
#[test]
fn composing_leaves_no_trace() {
    for hwpx in [false, true] {
        let o = fixture(hwpx);
        let first = laid(&mut open(&o));
        let mut e = open(&o);
        let (walk, p) = (walks(&e), at(&e, true, 1, 0, 3));
        for t in ["ㅎ", "하", "한"] {
            let r = e.compose(&p, t).expect("조합");
            assert_eq!((r.caret.pos.offset, r.caret.zone), (4, Some(CaretZone::Header)), "hwpx={hwpx}");
            assert_eq!(cells(&e, true)[1], [format!("머01{t}")], "hwpx={hwpx}");
        }
        let composing = screen(&mut e);
        e.clear_composition().expect("비우기");
        assert_eq!((walks(&e), screen(&mut e), save(&mut e)), (walk, first, o), "hwpx={hwpx}");
        e.apply(&[insert(p, "한")], 0).expect("확정");
        assert_eq!(screen(&mut e), composing, "hwpx={hwpx}: 확정한 화면");
    }
}

// ---- 닫아 둔 것 ----

/// 표 구조와 표·그림 넣기, 스타일은 닫아 둔다. 표 칸보다 깊은 곳도 받지 않는다. 거절하면 문서는 그대로다.
#[test]
fn table_commands_stay_shut() {
    for hwpx in [false, true] {
        let o = fixture(hwpx);
        let mut e = open(&o);
        let p = at(&e, true, 1, 0, 1);
        let table = PicRef { section: 0, para: 0, cell: vec![CellStep { para: p.cell[0].para, ..p.cell[0] }], control: p.cell[1].control };
        for cmd in [
            EditCmd::TableInsertRow { table: table.clone(), row: 0, below: true },
            EditCmd::TableDeleteRows { table: table.clone(), top: 0, bottom: 0 },
            EditCmd::TableDelete { table },
            EditCmd::TableCreate { at: p.clone(), rows: 1, cols: 1 },
            EditCmd::ApplyStyle { start: p.clone(), end: p.clone(), style: 0 },
            EditCmd::MakeNote { at: p.clone(), after: None },
            EditCmd::MakeEndnote { at: p.clone(), after: None },
            EditCmd::DropZone { at: p.clone() },
            EditCmd::SplitOddEven { at: p.clone(), on: true },
        ] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::ZoneUnsupported, "hwpx={hwpx} {cmd:?}");
        }
        // 두 칸에 걸친 범위와 없는 자리.
        for cmd in [
            EditCmd::DeleteRange { from: p.clone(), to: at(&open(&o), true, 2, 0, 1) },
            insert(at(&open(&o), true, 9, 0, 0), "가"),
            insert(at(&open(&o), true, 1, 5, 0), "가"),
            insert(at(&open(&o), true, 1, 0, 99), "가"),
        ] {
            assert_eq!(code(e.apply(std::slice::from_ref(&cmd), 0)), ErrorCode::BadPosition, "hwpx={hwpx} {cmd:?}");
        }
        assert_eq!((e.revision(), save(&mut e)), (0, o), "hwpx={hwpx}");
    }
}

/// 머리말을 품은 문단이 잠겼으면 칸도 고치기 전에 막는다.
#[test]
fn a_locked_header_locks_its_cells() {
    for hwpx in [false, true] {
        let o = lock_paras(fixture(hwpx), hwpx, |p| p == 0);
        let mut e = open(&o);
        let p = at(&e, true, 1, 0, 1);
        assert_eq!(code(e.apply(&[insert(p.clone(), "가")], 0)), ErrorCode::PartLocked, "hwpx={hwpx}");
        assert!(e.format_state(&p, &p).expect("모양").locked, "hwpx={hwpx}");
        assert_eq!((e.revision(), save(&mut e)), (0, o), "hwpx={hwpx}");
    }
}
