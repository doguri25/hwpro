//! 구역의 뿌리에 그림과 도형의 안쪽 요소(`hc:img`, `hc:pt0`)가 쓰는 이름공간 선언이 없는 hwpx(다른 도구가 만든 파일)에 그림과 글상자를 넣는다.
//! 받은 뿌리는 고치지 않고 새 개체의 여는 태그에 선언한다. 전에는 넣을 수는 있는데 저장이 늘 거절되었다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellRange, CellStep, CharProps, DocFormat, EditCmd, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{marked, png_bytes, svgs};

const DECLARED: &str = r#" xmlns:hc="http://www.hancom.co.kr/hwpml/2011/core""#;
const SECTION: &str = "Contents/section0.xml";

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn section(bytes: &[u8]) -> String {
    let mut text = String::new();
    zip::ZipArchive::new(Cursor::new(bytes)).unwrap().by_name(SECTION).unwrap().read_to_string(&mut text).unwrap();
    text
}

/// 뿌리의 여는 태그.
fn root(section: &str) -> &str {
    let from = section.find("<hs:sec").unwrap();
    &section[from..=from + section[from..].find('>').unwrap()]
}

/// 글이 든 문서에서 뿌리의 `hc` 선언만 뺀 것. `with`는 그 뒤에 넣을 다른 선언이다.
fn received(with: &str) -> Vec<u8> {
    let mut e = DocEngine::open(&blank_bytes(DocFormat::Hwpx).unwrap()).unwrap();
    let cmds = [
        EditCmd::InsertText { at: at(0, 0), text: "본문 글입니다".into() },
        EditCmd::SplitParagraph { at: at(0, 7) },
        EditCmd::TableCreate { at: at(1, 0), rows: 2, cols: 2 },
    ];
    for (i, c) in (0u64..).zip(cmds) {
        e.apply(&[c], marked::NOW + i * 90_000).unwrap();
    }
    let bytes = marked::save(&mut e).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes[..])).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let file = zip.by_index_raw(i).unwrap();
        if file.name().unwrap() == SECTION {
            let text = section(&bytes);
            assert!(text.matches(DECLARED).count() == 1 && !text.contains("<hc:"), "뿌리의 선언 하나뿐이고 쓰지 않는다");
            out.start_file(SECTION, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(text.replace(DECLARED, with).as_bytes()).unwrap();
        } else {
            out.raw_copy_file(file).unwrap();
        }
    }
    out.finish().unwrap().into_inner()
}

/// 수가 0.01 안에서만 다른 화면.
fn alike(a: &[String], b: &[String]) -> bool {
    let digit = |c: char| c.is_ascii_digit() || c == '.';
    let rest = |v: &[String]| v.concat().replace(digit, "");
    let nums = |v: &[String]| v.concat().split(|c| !digit(c)).filter_map(|n| n.parse::<f64>().ok()).collect::<Vec<_>>();
    let (x, y) = (nums(a), nums(b));
    rest(a) == rest(b) && x.len() == y.len() && x.iter().zip(&y).all(|(x, y)| (x - y).abs() < 0.01)
}

struct Doc {
    e: DocEngine,
    now: u64,
}

impl Doc {
    fn open(bytes: &[u8]) -> Doc {
        Doc { e: DocEngine::open(bytes).unwrap(), now: marked::NOW }
    }

    fn run(&mut self, c: EditCmd) {
        self.now += 90_000;
        self.e.apply(&[c], self.now).unwrap();
    }

    fn picture(&mut self, at: TextPos, placement: Placement) {
        let name = self.e.put_picture(png_bytes(40, 40)).unwrap().name;
        self.run(EditCmd::InsertPicture { at, name, width: Some(6_000), height: Some(5_000), placement });
    }

    /// 저장해 다시 연 화면이 같다. 받은 뿌리는 그대로이고, 새 개체 `made`개에만 선언이 붙는다.
    fn saved(&mut self, name: &str, from: &[u8], made: usize) -> Vec<u8> {
        let saved = marked::save(&mut self.e).unwrap_or_else(|x| panic!("{name}: {x}"));
        let (was, now) = (section(from), section(&saved));
        assert_eq!(root(&was), root(&now), "{name}: 뿌리");
        assert_eq!(now.matches(DECLARED).count(), made, "{name}: 선언의 수");
        assert!(alike(&svgs(&mut DocEngine::open(&saved).unwrap()), &svgs(&mut self.e)), "{name}: 다시 연 화면");
        saved
    }

    fn undone(&mut self, name: &str, from: &[u8]) {
        while self.e.undo(u64::MAX / 2).unwrap().is_some() {}
        assert!(marked::save(&mut self.e).unwrap() == from, "{name}: 되돌린 저장본");
    }
}

/// 표(문단 1)의 첫 칸.
fn in_cell(d: &Doc) -> TextPos {
    let paras = &d.e.core_for_test().document().sections[0].paragraphs;
    let find = |p: &rhwp::model::paragraph::Paragraph| p.controls.iter().position(|c| matches!(c, rhwp::model::control::Control::Table(_)));
    let (para, control) = paras.iter().enumerate().find_map(|(i, p)| Some((i as u32, find(p)? as u32))).unwrap();
    TextPos { section: 0, para, offset: 0, cell: vec![CellStep { control, cell: 0, para: 0 }] }
}

fn insert(d: &mut Doc, what: &str) {
    match what {
        "글자처럼 그림" => d.picture(at(0, 2), Placement::Inline),
        "둘러싸기 그림" => d.picture(at(0, 0), Placement::Wrap),
        "칸 안 그림" => d.picture(in_cell(d), Placement::Inline),
        "글상자" => d.run(EditCmd::InsertBox { at: at(0, 2), width: 8_000, height: 5_000, placement: Placement::Inline }),
        "칸 안 글상자" => d.run(EditCmd::InsertBox { at: in_cell(d), width: 8_000, height: 5_000, placement: Placement::Inline }),
        _ => {
            // 그림이 든 칸을 다른 문서에서 복사해 새 표로 붙인다.
            let mut other = Doc::open(&blank_bytes(DocFormat::Hwpx).unwrap());
            other.run(EditCmd::TableCreate { at: at(0, 0), rows: 2, cols: 2 });
            let cell = in_cell(&other);
            let (table, all) = (PicRef { section: 0, para: cell.para, cell: vec![], control: cell.cell[0].control }, CellRange { top: 0, left: 0, bottom: 1, right: 1 });
            other.picture(cell, Placement::Inline);
            let cells = other.e.copy_cells(&table, &all).unwrap().unwrap().0;
            d.run(EditCmd::TablePasteNew { at: at(0, 7), clip: 1, cells: Some(cells) });
        }
    }
}

const WHAT: [&str; 6] = ["글자처럼 그림", "둘러싸기 그림", "칸 안 그림", "글상자", "칸 안 글상자", "그림이 든 칸"];

#[test]
fn a_new_object_declares_the_names_its_section_lacks() {
    let from = received("");
    for what in WHAT {
        let mut d = Doc::open(&from);
        insert(&mut d, what);
        let first = d.saved(what, &from, 1);
        d.undone(what, &from);
        // 우리가 저장한 것을 다시 열어 이어서 고친다: 그 개체가 든 문단의 글, 굵게, 또 하나 넣기.
        let mut d = Doc::open(&first);
        d.run(EditCmd::InsertText { at: at(0, 1), text: "사이".into() });
        d.saved(what, &from, 1);
        let bold = CharProps { bold: Some(true), ..Default::default() };
        d.run(EditCmd::FormatChars { start: at(0, 0), end: at(0, 3), props: bold });
        d.saved(what, &from, 1);
        insert(&mut d, "글자처럼 그림");
        d.saved(what, &from, 2);
        d.undone(what, &first);
    }
}

/// 그 접두어가 받은 뿌리에서 다른 것을 가리키면 선언을 덮어쓰지 않고 거절한다.
#[test]
fn a_taken_prefix_is_not_declared_again() {
    let from = received(r#" xmlns:hc="http://example.org/other""#);
    for what in WHAT {
        let mut d = Doc::open(&from);
        insert(&mut d, what);
        assert!(marked::save(&mut d.e).is_err(), "{what}");
        d.undone(what, &from);
    }
}

/// 이름공간이 있는 보통 문서에는 선언을 적지 않는다.
#[test]
fn a_section_with_the_names_gets_no_new_declaration() {
    let from = received(DECLARED);
    for what in WHAT {
        let mut d = Doc::open(&from);
        insert(&mut d, what);
        d.saved(what, &from, 1);
        d.undone(what, &from);
    }
}
