//! ODT의 그림과 새 표(`odt/object.rs`): 보이기, 넣기, 지우기, 크기 바꾸기와 저장본의 바이트.
//! `cargo test -p bitgeul-core --all-features --test odt_object`

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::odt::{can_write, save, verify, NewFile, NewPicture, Object, OdtEdits, OdtMap, Seat, ShapeCell, Span, TableShape};
use bitgeul_core::protocol::{CellStep, DocStatus, EditCmd, ErrorCode, PicRef, Placement, SaveState, TableRef, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{jpeg_bytes, make_odt_with_content, odt_content_xml, png_bytes};
use rhwp::model::control::Control;
use tempfile::TempDir;

struct Bench {
    m: DocManager,
    id: String,
    path: PathBuf,
    orig: Vec<u8>,
    _dirs: (TempDir, TempDir),
}

const FRAME: &str = "<draw:frame draw:name=\"사진\" text:anchor-type=\"as-char\" svg:width=\"3cm\" svg:height=\"2cm\" draw:z-index=\"0\"><draw:image xlink:href=\"Pictures/a.png\" xlink:type=\"simple\"/><svg:desc>설명 &amp; 글</svg:desc></draw:frame>";
const SVG: &str = "xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\"";

fn p(inner: &str) -> String {
    format!("<text:p text:style-name=\"Standard\">{inner}</text:p>")
}

/// 묶음을 다시 싼다. `edit`은 항목마다 새 바이트를 준다(`None`이면 뺀다).
fn repack(bytes: &[u8], more: &[(&str, &[u8])], edit: impl Fn(&str, Vec<u8>) -> Option<Vec<u8>>) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let (name, method) = (f.name().unwrap().to_string(), f.compression());
        let mut b = Vec::new();
        f.read_to_end(&mut b).unwrap();
        let Some(b) = edit(&name, b) else { continue };
        w.start_file(name, zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
        w.write_all(&b).unwrap();
    }
    for (name, b) in more {
        w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// `Pictures/a.png`가 든 문서.
fn doc(body: &str) -> Vec<u8> {
    repack(&make_odt_with_content(&odt_content_xml(body)), &[("Pictures/a.png", &png_bytes(60, 40))], |name, b| {
        let line = "<manifest:file-entry manifest:full-path=\"Pictures/a.png\" manifest:media-type=\"image/png\"/></manifest:manifest>";
        let s = || String::from_utf8(b.clone()).unwrap();
        Some(match name {
            "content.xml" => s().replace("<office:document-content ", &format!("<office:document-content {SVG} ")).into_bytes(),
            "META-INF/manifest.xml" => s().replace("</manifest:manifest>", line).into_bytes(),
            _ => b,
        })
    })
}

fn entry(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut b = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut b).unwrap();
    b
}

fn text(bytes: &[u8], name: &str) -> String {
    String::from_utf8(entry(bytes, name)).unwrap()
}

fn body(bytes: &[u8]) -> String {
    let xml = text(bytes, "content.xml");
    xml.split_once("<office:text>").unwrap().1.split_once("</office:text>").unwrap().0.to_owned()
}

fn names(bytes: &[u8]) -> Vec<String> {
    let z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..z.len()).map(|i| z.name_for_index(i).unwrap().unwrap().to_string()).collect()
}

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

impl Bench {
    fn new(orig: Vec<u8>) -> Bench {
        let dirs = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut cfg = CoreConfig::new(dirs.1.path().to_path_buf());
        cfg.clock = Arc::new(ManualClock::new(1_000_000));
        cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
        cfg.temp_roots = Vec::new();
        let m = DocManager::with_config(Arc::new(cfg));
        let path = dirs.0.path().join("글.odt");
        std::fs::write(&path, &orig).unwrap();
        let id = open(&m, &path);
        Bench { m, id, path, orig, _dirs: dirs }
    }

    fn run(&self, cmd: EditCmd) -> Result<TextPos, ErrorCode> {
        self.m.edit(&self.id, vec![cmd]).map(|r| r.caret.pos)
    }

    /// 저장하고 파일의 바이트를 준다. 다시 연 화면의 글과 그림, 표가 지금 화면과 같은지도 본다.
    #[track_caller]
    fn saved(&self) -> Vec<u8> {
        assert_eq!(self.m.save_now(&self.id).unwrap(), SaveState::Saved);
        let again = open(&self.m, &copy_of(&self.path));
        assert_eq!(view(&self.m, &self.id), view(&self.m, &again));
        self.m.close(&again).unwrap();
        std::fs::read(&self.path).unwrap()
    }

    /// 모두 되돌리면 받은 바이트다.
    #[track_caller]
    fn undone(&self) {
        while self.m.undo(&self.id).unwrap().is_some() {}
        assert_eq!(self.m.save_now(&self.id).unwrap(), SaveState::Saved);
        assert_eq!(std::fs::read(&self.path).unwrap(), self.orig);
    }

    fn insert(&self, at: TextPos, bytes: Vec<u8>) -> Result<TextPos, ErrorCode> {
        let name = self.m.put_picture_bytes(&self.id, bytes).unwrap().name;
        self.run(EditCmd::InsertPicture { at, name, width: None, height: None, placement: Placement::Wrap })
    }

    /// 문단 `para`에 든 그림이나 표의 컨트롤 번호.
    fn control(&self, para: u32) -> u32 {
        with(&self.m, &self.id, move |c| c.document().sections[0].paragraphs[para as usize].controls.iter().position(|c| matches!(c, Control::Table(_) | Control::Picture(_)))).unwrap() as u32
    }

    fn picture(&self, para: u32) -> PicRef {
        PicRef { section: 0, para, cell: vec![], control: self.control(para) }
    }

    fn table(&self, para: u32) -> TableRef {
        TableRef { section: 0, para, cell: vec![], control: self.control(para) }
    }

    fn cell(&self, para: u32, cell: u32, offset: u32) -> TextPos {
        TextPos { section: 0, para, offset, cell: vec![CellStep { control: self.control(para), cell, para: 0 }] }
    }
}

fn copy_of(path: &Path) -> PathBuf {
    let copy = path.with_extension("copy.odt");
    std::fs::copy(path, &copy).unwrap();
    copy
}

fn open(m: &DocManager, path: &Path) -> String {
    let s = m.open_path(path);
    let s = m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
    s.doc_id
}

fn with<T: Send + 'static>(m: &DocManager, id: &str, f: impl FnOnce(&rhwp::DocumentCore) -> T + Send + 'static) -> T {
    let out = Arc::new(Mutex::new(None));
    let o = out.clone();
    m.engine_for_test(id, move |e| *o.lock().unwrap() = Some(f(e.core_for_test()))).unwrap();
    let v = out.lock().unwrap().take();
    v.unwrap()
}

/// 문단마다의 글, 그림의 크기(HU)와 대체 글, 표의 칸마다의 글.
fn view(m: &DocManager, id: &str) -> Vec<String> {
    with(m, id, |c| {
        let doc = c.document();
        let of = |p: &rhwp::model::paragraph::Paragraph| {
            let held = p.controls.iter().find_map(|c| match c {
                Control::Picture(p) => {
                    let n = doc.bin_data_content[usize::from(p.image_attr.bin_data_id) - 1].data.load_shared().len();
                    Some(format!("[그림 {}x{} {} {n}]", p.common.width, p.common.height, p.common.description))
                }
                Control::Table(t) => {
                    let cells: Vec<String> = t.cells.iter().map(|c| c.paragraphs.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("/")).collect();
                    Some(format!("[표 {}x{} {}]", t.row_count, t.col_count, cells.join("|")))
                }
                _ => None,
            });
            p.text.clone() + &held.unwrap_or_default()
        };
        doc.sections[0].paragraphs.iter().map(of).collect()
    })
}

#[test]
fn a_received_picture_is_shown_resized_and_deleted() {
    let b = Bench::new(doc(&(p("앞") + &p(FRAME) + &p("뒤"))));
    let size = png_bytes(60, 40).len();
    assert_eq!(view(&b.m, &b.id), ["앞".to_owned(), format!("[그림 8504x5669 설명 & 글 {size}]"), "뒤".to_owned()]);
    // 크기만 바꾸면 그림 틀의 두 값만 달라진다.
    let set = |w: Option<u32>, h: Option<u32>, natural| EditCmd::SetPicture { target: b.picture(1), width: w, height: h, natural, dx: 0, dy: 0, placement: None };
    b.run(set(Some(12_050), Some(5_000), false)).unwrap();
    let want = FRAME.replace("svg:width=\"3cm\" svg:height=\"2cm\"", "svg:width=\"120.5pt\" svg:height=\"50pt\"");
    let bytes = b.saved();
    assert_eq!(body(&bytes), p("앞") + &p(&want) + &p("뒤"));
    assert_eq!(names(&bytes), names(&b.orig));
    // 지우면 빈 문단이 남는다. 그 자리의 글은 본문이다.
    b.run(EditCmd::DeletePicture { target: b.picture(1) }).unwrap();
    assert_eq!(body(&b.saved()), p("앞") + &p("") + &p("뒤"));
    b.run(EditCmd::InsertText { at: at(1, 0), text: "사이".into() }).unwrap();
    assert_eq!(body(&b.saved()), p("앞") + &p("사이") + &p("뒤"));
    // 앞뒤 문단과 합쳐도 된다.
    b.run(EditCmd::JoinWithPrevious { at: at(2, 0) }).unwrap();
    b.run(EditCmd::JoinWithPrevious { at: at(1, 0) }).unwrap();
    assert_eq!(body(&b.saved()), p("앞사이뒤"));
    b.undone();
}

/// 배치를 바꾸거나 옮기는 일, 그림이 든 문단의 글은 받지 않는다. 글과 섞인 그림은 앞처럼 잠긴다.
#[test]
fn what_cannot_be_written_is_refused() {
    let b = Bench::new(doc(&(p("앞") + &p(FRAME) + &p(&format!("글 {FRAME}")) + &p("뒤"))));
    assert_eq!(view(&b.m, &b.id)[2], "글");
    let target = b.picture(1);
    let set = |dx, placement| EditCmd::SetPicture { target: target.clone(), width: None, height: None, natural: false, dx, dy: 0, placement };
    assert_eq!(b.run(set(100, None)), Err(ErrorCode::OdtEditUnsupported));
    assert_eq!(b.run(set(0, Some(Placement::Wrap))), Err(ErrorCode::OdtEditUnsupported));
    assert_eq!(b.run(EditCmd::InsertText { at: at(1, 0), text: "글".into() }), Err(ErrorCode::PartLocked));
    assert_eq!(b.run(EditCmd::InsertText { at: at(2, 0), text: "글".into() }), Err(ErrorCode::PartLocked));
    assert_eq!(b.run(EditCmd::DeleteRange { from: at(0, 0), to: at(3, 1) }), Err(ErrorCode::PartLocked));
    assert_eq!(std::fs::read(&b.path).unwrap(), b.orig);
}

#[test]
fn a_new_picture_goes_into_the_package_once() {
    let b = Bench::new(doc(&(p("가나") + &p("끝"))));
    // 글 가운데: 문단이 나뉘고 그 사이에 든다.
    b.insert(at(0, 1), png_bytes(30, 20)).unwrap();
    let bytes = b.saved();
    let new: Vec<String> = names(&bytes).into_iter().filter(|n| !names(&b.orig).contains(n)).collect();
    assert_eq!(new.len(), 1, "{new:?}");
    assert_eq!(entry(&bytes, &new[0]), png_bytes(30, 20));
    let frame = format!("<draw:frame draw:name=\"그림1\" text:anchor-type=\"as-char\" svg:width=\"22.5pt\" svg:height=\"15pt\"><draw:image xlink:href=\"{}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\" draw:mime-type=\"image/png\"/></draw:frame>", new[0]);
    assert_eq!(body(&bytes), p("가") + &p(&frame) + &p("나") + &p("끝"));
    let line = format!("<manifest:file-entry manifest:full-path=\"{}\" manifest:media-type=\"image/png\"/></manifest:manifest>", new[0]);
    assert_eq!(text(&bytes, "META-INF/manifest.xml"), text(&b.orig, "META-INF/manifest.xml").replace("</manifest:manifest>", &line));
    // 같은 그림을 한 번 더, 다른 그림도 하나.
    b.insert(at(3, 1), png_bytes(30, 20)).unwrap();
    b.insert(at(3, 0), jpeg_bytes(20, 20, false, false)).unwrap();
    let bytes = b.saved();
    assert_eq!(names(&bytes).len(), names(&b.orig).len() + 2);
    assert_eq!(body(&bytes).matches("<draw:frame ").count(), 3);
    for n in 1..=3 {
        assert_eq!(body(&bytes).matches(&format!("draw:name=\"그림{n}\"")).count(), 1);
    }
    // 크기를 바꾸고 하나를 지운다.
    b.run(EditCmd::SetPicture { target: b.picture(1), width: Some(6_000), height: Some(4_000), natural: false, dx: 0, dy: 0, placement: None }).unwrap();
    assert!(body(&b.saved()).contains("svg:width=\"60pt\" svg:height=\"40pt\""));
    b.run(EditCmd::DeletePicture { target: b.picture(3) }).unwrap();
    assert_eq!(names(&b.saved()).len(), names(&b.orig).len() + 1);
    b.undone();
}

#[test]
fn a_new_table_is_written_and_edited() {
    let b = Bench::new(doc(&(p("가나") + &p("끝"))));
    let caret = b.run(EditCmd::TableCreate { at: at(0, 2), rows: 2, cols: 2 }).unwrap();
    assert_eq!((caret.para, caret.cell.len()), (1, 1));
    let bytes = b.saved();
    let cell = |t: &str| format!("<table:table-cell table:style-name=\"BG1\">{}</table:table-cell>", p(t));
    let row = |a: &str, b: &str| format!("<table:table-row>{}{}</table:table-row>", cell(a), cell(b));
    let table = |rows: &str, cols: usize| format!("<table:table table:name=\"표1\" table:style-name=\"BG1\"><table:table-column table:number-columns-repeated=\"{cols}\"/>{rows}</table:table>");
    assert_eq!(body(&bytes), p("가나") + &table(&(row("", "") + &row("", "")), 2) + &p("") + &p("끝"));
    assert!(text(&bytes, "content.xml").contains("style:name=\"BG1\" style:family=\"table-cell\"><style:table-cell-properties fo:padding-top="));
    // 칸에 글을 치고 줄을 넣고 뺀다.
    b.run(EditCmd::InsertText { at: b.cell(1, 0, 0), text: "하나".into() }).unwrap();
    b.run(EditCmd::InsertText { at: b.cell(1, 3, 0), text: "넷".into() }).unwrap();
    assert_eq!(body(&b.saved()), p("가나") + &table(&(row("하나", "") + &row("", "넷")), 2) + &p("") + &p("끝"));
    b.run(EditCmd::TableInsertRow { table: b.table(1), row: 0, below: true }).unwrap();
    assert_eq!(body(&b.saved()), p("가나") + &table(&(row("하나", "") + &row("", "") + &row("", "넷")), 2) + &p("") + &p("끝"));
    b.run(EditCmd::TableDeleteRows { table: b.table(1), top: 1, bottom: 2 }).unwrap();
    assert_eq!(body(&b.saved()), p("가나") + &table(&row("하나", ""), 2) + &p("") + &p("끝"));
    b.run(EditCmd::TableDelete { table: b.table(1) }).unwrap();
    assert_eq!(body(&b.saved()), p("가나") + &p("") + &p("") + &p("끝"));
    b.undone();
}

const TABLE: &str = "<table:table table:name=\"표7\"><table:table-column/><table:table-row><table:table-cell><text:p>칸</text:p></table:table-cell></table:table-row></table:table>";

/// 받은 표를 지우고, 그 자리에 새 표를 놓는다. 보호한 표는 지울 수 없다.
#[test]
fn a_received_table_is_deleted_and_replaced() {
    let b = Bench::new(doc(&(p("앞") + TABLE + &p("뒤"))));
    b.run(EditCmd::TableDelete { table: b.table(1) }).unwrap();
    assert_eq!(body(&b.saved()), p("앞") + &p("") + &p("뒤"));
    b.run(EditCmd::TableCreate { at: at(1, 0), rows: 1, cols: 1 }).unwrap();
    let got = body(&b.saved());
    assert!(got.contains("table:name=\"표8\"") && !got.contains("표7"), "{got}");
    b.undone();

    let shut = Bench::new(doc(&(p("앞") + &TABLE.replace("<table:table ", "<table:table table:protected=\"true\" ") + &p("뒤"))));
    assert_eq!(shut.run(EditCmd::TableDelete { table: shut.table(1) }), Err(ErrorCode::PartLocked));
    assert_eq!(std::fs::read(&shut.path).unwrap(), shut.orig);
}

/// 표나 그림뿐인 문서, 빈 문서, 제목과 표 칸.
#[test]
fn odd_places() {
    for given in [TABLE.to_owned(), p(FRAME), p(""), String::new()] {
        let b = Bench::new(doc(&given));
        b.run(EditCmd::TableCreate { at: at(0, 0), rows: 1, cols: 2 }).unwrap();
        b.insert(at(0, 0), png_bytes(9, 9)).unwrap();
        b.saved();
        b.undone();
    }
    let heading = "<text:h text:outline-level=\"1\">큰 제목</text:h>";
    let b = Bench::new(doc(&(heading.to_owned() + &p("글") + TABLE)));
    // 제목 끝에 넣으면 그 아래 문단은 본문이고, 가운데에 넣으면 뒤도 제목이다.
    b.run(EditCmd::TableCreate { at: at(0, 4), rows: 1, cols: 1 }).unwrap();
    let got = body(&b.saved());
    assert!(got.starts_with(heading) && got.matches("<text:h ").count() == 1, "{got}");
    b.insert(at(0, 1), png_bytes(9, 9)).unwrap();
    let got = body(&b.saved());
    assert!(got.matches("<text:h ").count() == 2 && got.contains(">큰</text:h>"), "{got}");
    let last = view(&b.m, &b.id).len() as u32 - 1;
    assert_eq!(b.insert(b.cell(last, 0, 0), png_bytes(9, 9)), Err(ErrorCode::OdtEditUnsupported));
    assert_eq!(b.run(EditCmd::TableCreate { at: b.cell(last, 0, 0), rows: 1, cols: 1 }), Err(ErrorCode::OdtEditUnsupported));
    b.undone();
}

/// 파일 목록이 없는 묶음에는 그림을 더할 수 없다. 읽을 수 없는 그림은 잠긴 빈 문단이다.
#[test]
fn a_package_without_a_list_takes_no_picture() {
    let bare = repack(&doc(&(p("글") + &p(FRAME))), &[], |name, b| (name != "META-INF/manifest.xml").then_some(b));
    let b = Bench::new(bare);
    assert_eq!(b.insert(at(0, 0), png_bytes(9, 9)), Err(ErrorCode::OdtEditUnsupported));
    b.run(EditCmd::TableCreate { at: at(0, 0), rows: 1, cols: 1 }).unwrap();
    b.saved();
    b.undone();
    let broken = repack(&doc(&(p("글") + &p(FRAME))), &[], |name, b| Some(if name == "Pictures/a.png" { b"no".to_vec() } else { b }));
    let b = Bench::new(broken);
    assert_eq!(view(&b.m, &b.id), ["글", ""]);
    assert_eq!(b.run(EditCmd::InsertText { at: at(1, 0), text: "글".into() }), Err(ErrorCode::PartLocked));
}

/// 저장본의 검사는 따로 읽어 견준다: 뜻한 것과 다르면 거절한다.
#[test]
fn a_wrong_result_is_caught() {
    let orig = doc(&(p("앞") + &p(FRAME) + &p("뒤")));
    let map = OdtMap::parse(&orig).unwrap();
    let frag: Vec<usize> = map.spans.iter().enumerate().filter(|s| matches!(s.1, Span::Frag(_))).map(|s| s.0).collect();
    let file = NewFile { name: "Pictures/b.png".into(), bytes: Arc::from(png_bytes(8, 8)) };
    let picture = Object::Picture(NewPicture { file: file.name.clone(), width: 600, height: 700, alt: "글 & \"말\"".into() });
    let cell = ShapeCell { row: 0, col: 0, row_span: 1, col_span: 1, from: None, paras: vec!["칸".into()], inks: vec![], models: vec![] };
    let table = Object::Table(TableShape { rows: 1, cols: 1, cells: vec![cell] });
    let edits = OdtEdits {
        added: vec![(Some(frag[2]), String::new()), (Some(frag[2]), String::new())],
        objects: [(Seat::Added(0), picture), (Seat::Added(1), table)].into(),
        sized: [(frag[1], (1_000, 2_000))].into(),
        files: vec![file],
        inked: true,
        ..OdtEdits::default()
    };
    let out = save(&orig, &map, &edits).unwrap();
    let wrong = |name: &'static str, from: &'static str, to: &'static str| {
        let bad = repack(&out, &[], |n, b| Some(if n == name { String::from_utf8(b).map(|s| { assert!(s.contains(from), "{s}"); s.replacen(from, to, 1).into_bytes() }).unwrap_or_else(|e| [e.into_bytes(), vec![0]].concat()) } else { b }));
        assert!(verify(&map, &orig, &bad, &edits).is_err(), "{name}: {from} → {to}");
    };
    wrong("content.xml", "svg:width=\"6pt\"", "svg:width=\"7pt\"");
    wrong("content.xml", "svg:width=\"10pt\"", "svg:width=\"11pt\"");
    wrong("content.xml", "draw:name=\"사진\"", "draw:name=\"다른\"");
    wrong("content.xml", "글 &amp; &quot;말&quot;", "글");
    wrong("content.xml", "Pictures/b.png", "Pictures/a.png");
    wrong("content.xml", ">칸</text:p>", ">간</text:p>");
    wrong("META-INF/manifest.xml", "Pictures/b.png", "Pictures/c.png");
    wrong("META-INF/manifest.xml", "<manifest:file-entry", "<!-- --><manifest:file-entry");
    wrong("Pictures/b.png", "", "");
    assert!(verify(&map, &orig, &repack(&out, &[("Pictures/z.png", b"z")], |_, b| Some(b)), &edits).is_err());
    assert!(verify(&map, &orig, &repack(&out, &[], |n, b| (n != "Pictures/b.png").then_some(b)), &edits).is_err());
    // 글이 든 문단은 그림처럼 없앨 수 없고, 그림 문단의 글은 고칠 수 없다. 같은 이름의 다른 파일은 덮어쓰지 않는다.
    let refused = |e: OdtEdits| can_write(&map, &e).unwrap_err();
    assert_eq!(refused(OdtEdits { dropped: vec![frag[0]], ..OdtEdits::default() }), ErrorCode::PartLocked);
    assert_eq!(refused(OdtEdits { removed: vec![frag[1]], ..OdtEdits::default() }), ErrorCode::PartLocked);
    assert_eq!(refused(OdtEdits { sized: [(frag[0], (1, 1))].into(), ..OdtEdits::default() }), ErrorCode::PartLocked);
    let same = OdtEdits { files: vec![NewFile { name: "Pictures/a.png".into(), bytes: Arc::from(png_bytes(8, 8)) }], ..edits };
    assert!(save(&orig, &map, &same).is_err());
}
