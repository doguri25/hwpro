//! ODT의 글자·문단 모양을 화면에 옮기기(`odt/look.rs`, `engine/looks.rs`). 저장 바이트와는 상관없다.
//! `cargo test -p bitgeul-core --all-features --test odt_look`

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::protocol::{BlockKind, CellStep, CharProps, DocStatus, EditCmd, ErrorCode, PicRef, Placement, SaveState, TableRef, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{make_odt_with_styles, odt_content_xml, png_bytes};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{LineSpacingType, UnderlineType};
use rhwp::DocumentCore;
use tempfile::TempDir;

mod odt_kit;

const LONG: Duration = Duration::from_secs(60);

fn env() -> (DocManager, TempDir, TempDir) {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    (DocManager::with_config(Arc::new(cfg)), dir, data)
}

fn open(m: &DocManager, path: &Path) -> String {
    let s = m.open_path(path);
    let s = m.wait_settled(&s.doc_id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
    s.doc_id
}

fn with<T: Send + 'static>(m: &DocManager, id: &str, f: impl FnOnce(&DocumentCore) -> T + Send + 'static) -> T {
    let out = Arc::new(Mutex::new(None));
    let o = out.clone();
    m.engine_for_test(id, move |e| *o.lock().unwrap() = Some(f(e.core_for_test()))).unwrap();
    let v = out.lock().unwrap().take();
    v.unwrap()
}

/// 문단 하나의 모양: `왼쪽 여백,들여쓰기 정렬 줄간격|글{크기 표시 색 글꼴}…`.
fn para(core: &DocumentCore, p: &Paragraph) -> String {
    let info = &core.document().doc_info;
    let ps = &info.para_shapes[usize::from(p.para_shape_id)];
    let line = match ps.line_spacing_type {
        LineSpacingType::Percent => format!("{}%", ps.line_spacing),
        t => format!("{t:?}{}", ps.line_spacing / 2),
    };
    let mut out = format!("{},{} {:?} {line} {}/{}|", ps.margin_left / 2, ps.indent / 2, ps.alignment, ps.spacing_before / 2, ps.spacing_after / 2);
    let mut last = None;
    let name = |id: u32| {
        let c = &info.char_shapes[id as usize];
        let mut s = format!("{{{}", c.base_size);
        for (on, mark) in [
            (c.bold, "굵"),
            (c.italic, "기"),
            (c.underline_type == UnderlineType::Bottom, "밑"),
            (c.strikethrough, "취"),
            (c.superscript, "위"),
            (c.subscript, "아래"),
        ] {
            s += if on { mark } else { "" };
        }
        if c.text_color != 0 {
            s += &format!(" #{:06x}", c.text_color);
        }
        if let Some(v) = rhwp::model::color::char_shade(c.shade_color) {
            s += &format!(" 음{v:06x}");
        }
        if (c.ratios[0], c.spacings[0]) != (100, 0) {
            s += &format!(" {}%{:+}", c.ratios[0], c.spacings[0]);
        }
        s + " " + &info.font_faces[0][usize::from(c.font_ids[0])].name + "}"
    };
    for (i, ch) in p.text.chars().enumerate() {
        let id = p.char_shapes.iter().take_while(|r| r.start_pos <= p.char_offsets[i]).last().unwrap().char_shape_id;
        if last.is_some_and(|l| name(l) != name(id)) {
            out += &name(last.unwrap());
        }
        out.push(ch);
        last = Some(id);
    }
    out + &last.map_or(String::new(), name)
}

/// 문단마다, 표면 칸 문단마다.
fn view(core: &DocumentCore) -> Vec<String> {
    let mut out = Vec::new();
    for p in &core.document().sections[0].paragraphs {
        match p.controls.iter().find_map(|c| if let Control::Table(t) = c { Some(t) } else { None }) {
            Some(t) => t.cells.iter().flat_map(|c| &c.paragraphs).for_each(|p| out.push(format!("칸 {}", para(core, p)))),
            None => out.push(para(core, p)),
        }
    }
    out
}

/// 문단마다 든 표의 짜임과 그림의 크기, 대체 글.
fn things(core: &DocumentCore) -> Vec<String> {
    let of = |p: &Paragraph| {
        let each = p.controls.iter().filter_map(|c| match c {
            Control::Table(t) => Some(format!("표 {}x{} {:?}", t.row_count, t.col_count, t.cells.iter().map(|c| (c.row, c.col, c.row_span, c.col_span)).collect::<Vec<_>>())),
            Control::Picture(p) => Some(format!("그림 {}x{} {:?} {}", p.common.width, p.common.height, p.common.description, p.common.treat_as_char)),
            _ => None,
        });
        each.collect::<Vec<_>>().join("+")
    };
    core.document().sections[0].paragraphs.iter().map(of).collect()
}

const NS: &str = "xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\"";

fn style(family: &str, name: &str, parent: &str, text: &str, more: &str) -> String {
    let parent = if parent.is_empty() { String::new() } else { format!(" style:parent-style-name=\"{parent}\"") };
    format!("<style:style {NS} style:family=\"{family}\" style:name=\"{name}\"{parent}>{more}<style:text-properties {text}/></style:style>")
}

fn styles() -> String {
    [
        &format!("<office:font-face-decls><style:font-face {NS} style:name=\"F1\" svg:font-family=\"&apos;함초롬돋움&apos;, sans\"/></office:font-face-decls><office:styles>"),
        &format!("<style:default-style {NS} style:family=\"paragraph\"><style:paragraph-properties fo:line-height=\"150%\"/><style:text-properties fo:font-size=\"12pt\" style:font-size-asian=\"10.5pt\" style:font-name-asian=\"함초롬바탕\"/></style:default-style>"),
        &style("paragraph", "Standard", "", "", ""),
        &style("paragraph", "Body", "Standard", "", "<style:paragraph-properties fo:margin-left=\"1in\" fo:text-indent=\"-0.5in\" fo:text-align=\"center\" fo:margin-bottom=\"10pt\"/>"),
        &style("paragraph", "Heading", "Standard", "fo:font-size=\"140%\" style:font-size-asian=\"200%\" style:font-weight-asian=\"bold\" style:font-name-asian=\"F1\"", ""),
        &style("text", "Strong", "", "fo:font-weight=\"bold\" style:font-weight-asian=\"bold\"", ""),
        "</office:styles>",
        &format!("<office:automatic-styles {NS}><style:page-layout style:name=\"pm\"><style:page-layout-properties fo:page-width=\"18cm\" fo:page-height=\"25cm\" fo:margin=\"2cm\" fo:margin-left=\"3cm\"/></style:page-layout></office:automatic-styles>"),
        "<office:master-styles><style:master-page style:name=\"Standard\" style:page-layout-name=\"pm\"/></office:master-styles>",
    ]
    .concat()
}

fn autos() -> String {
    [
        style("paragraph", "P1", "Body", "fo:color=\"#ff0000\"", ""),
        style("text", "T1", "Strong", "style:text-underline-style=\"solid\"", ""),
        style("text", "T2", "", "style:font-style-asian=\"italic\" style:text-line-through-style=\"solid\"", ""),
        style("text", "T3", "", "style:text-position=\"super 58%\" style:use-window-font-color=\"true\"", ""),
    ]
    .concat()
}

/// `even`이면 한글과 영문의 기본 크기가 같다.
fn doc_of(body: &str, even: bool) -> Vec<u8> {
    doc_with(body, even, "")
}

/// 위와 같고 자동 스타일에 `more`를 더한다.
fn doc_with(body: &str, even: bool, more: &str) -> Vec<u8> {
    let styles = if even { styles().replace("10.5pt", "12pt").replace("200%", "140%") } else { styles() };
    let bytes = make_odt_with_styles("@", &styles);
    // `content.xml`만 자동 스타일을 넣은 것으로 바꾼다.
    let xml = odt_content_xml(body).replace("<office:automatic-styles/>", &format!("<office:automatic-styles>{}{more}</office:automatic-styles>", autos()));
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let f = z.by_index_raw(i).unwrap();
        if f.name().is_ok_and(|n| n == "content.xml") {
            w.start_file("content.xml", zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut w, xml.as_bytes()).unwrap();
        } else {
            w.raw_copy_file(f).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

/// `Pictures/a.png`를 담고 파일 목록에도 적은 묶음.
fn with_picture(bytes: Vec<u8>) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let plain = zip::write::SimpleFileOptions::default;
    for i in 0..z.len() {
        let name = z.name_for_index(i).unwrap().unwrap().to_string();
        let mut s = String::new();
        if name == "META-INF/manifest.xml" || name == "content.xml" {
            std::io::Read::read_to_string(&mut z.by_index(i).unwrap(), &mut s).unwrap();
            let entry = "<manifest:file-entry manifest:full-path=\"Pictures/a.png\" manifest:media-type=\"image/png\"/></manifest:manifest>";
            let s = s.replace("</manifest:manifest>", entry).replace("<office:document-content ", &format!("<office:document-content {DRAW} "));
            w.start_file(name, plain()).unwrap();
            std::io::Write::write_all(&mut w, s.as_bytes()).unwrap();
        } else {
            w.raw_copy_file(z.by_index_raw(i).unwrap()).unwrap();
        }
    }
    w.start_file("Pictures/a.png", plain()).unwrap();
    std::io::Write::write_all(&mut w, &png_bytes(60, 40)).unwrap();
    w.finish().unwrap().into_inner()
}

const DRAW: &str = "xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\"";

fn doc(body: &str) -> Vec<u8> {
    doc_of(body, false)
}

fn p(style: &str, inner: &str) -> String {
    format!("<text:p text:style-name=\"{style}\">{inner}</text:p>")
}

fn span(style: &str, inner: &str) -> String {
    format!("<text:span text:style-name=\"{style}\">{inner}</text:span>")
}

fn sample() -> String {
    let table = format!(
        "<table:table table:name=\"t\"><table:table-column table:number-columns-repeated=\"2\"/><table:table-row><table:table-cell>{}{}</table:table-cell><table:table-cell>{}</table:table-cell></table:table-row></table:table>",
        p("P1", &(span("T1", "이름") + " 칸")),
        p("Standard", "둘째"),
        p("Standard", ""),
    );
    "<text:h text:style-name=\"Heading\" text:outline-level=\"2\">큰 제목</text:h>".to_owned()
        + &p("P1", &format!("앞 {} 사이 {}<text:s/>끝", span("T1", &format!("굵은 {}", span("T2", "안쪽"))), span("T3", "2")))
        + &table
        + &p("Standard", "English only")
        + &p("모르는스타일", "보통 글")
}

#[test]
fn styles_reach_the_screen() {
    let (m, dir, _data) = env();
    let path = dir.path().join("글.odt");
    std::fs::write(&path, doc(&sample())).unwrap();
    let id = open(&m, &path);
    let body = "7200,-3600 Center 150% 0/1000|";
    assert_eq!(
        with(&m, &id, view),
        [
            "0,0 Justify 150% 1000/300|큰 제목{2100굵 함초롬돋움}".to_owned(),
            format!("{body}앞 {{1050 #0000ff 함초롬바탕}}굵은 {{1050굵밑 #0000ff 함초롬바탕}}안쪽{{1050굵기밑취 #0000ff 함초롬바탕}} 사이 {{1050 #0000ff 함초롬바탕}}2{{1200위 함초롬바탕}} {{1200 #0000ff 함초롬바탕}}끝{{1050 #0000ff 함초롬바탕}}"),
            format!("칸 {body}이름{{1050굵밑 #0000ff 함초롬바탕}} 칸{{1050 #0000ff 함초롬바탕}}"),
            "칸 0,0 Justify 150% 0/0|둘째{1050 함초롬바탕}".to_owned(),
            "칸 0,0 Justify 150% 0/0|".to_owned(),
            "0,0 Justify 150% 0/0|English only{1200 함초롬바탕}".to_owned(),
            "0,0 Justify 150% 0/0|보통 글{1050 함초롬바탕}".to_owned(),
        ]
    );
    let page = with(&m, &id, |c| {
        let p = &c.document().sections[0].section_def.page_def;
        [p.width, p.height, p.margin_left, p.margin_right, p.margin_top, p.margin_bottom].map(|v| (f64::from(v) / 7200.0 * 25.4).round() as u32)
    });
    assert_eq!(page, [180, 250, 30, 20, 20, 20]);
    // 화면의 모양은 파일에 가지 않는다.
    let at = TextPos { section: 0, para: 1, offset: 0, cell: vec![] };
    m.edit(&id, vec![EditCmd::InsertText { at, text: "맨 ".into() }]).unwrap();
    assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
    m.undo(&id).unwrap();
    assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), doc(&sample()));
}

/// 스타일이 잘못되거나 서로를 가리켜도 문서는 열린다.
#[test]
fn broken_styles_do_not_stop_the_document() {
    let (m, dir, _data) = env();
    let path = dir.path().join("글.odt");
    let odd = [style("paragraph", "가", "나", "fo:font-size=\"-3pt\" fo:color=\"#zz\"", ""), style("paragraph", "나", "가", "style:font-size-asian=\"99999%\"", "")].concat();
    std::fs::write(&path, make_odt_with_styles(&p("가", "글"), &format!("<office:styles>{odd}</office:styles><bad"))).unwrap();
    let id = open(&m, &path);
    assert_eq!(with(&m, &id, view).len(), 1);
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// 고친 뒤의 화면은 저장한 파일을 다시 연 화면과 모양까지 같다.
#[test]
fn the_screen_matches_the_saved_file() {
    let (m, dir, _data) = env();
    let rounds: u64 = std::env::var("LOOK_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
    let mut took = 0;
    for seed in 1..=rounds {
        let path = dir.path().join(format!("{seed}.odt"));
        std::fs::write(&path, doc_of(&sample(), true)).unwrap();
        let id = open(&m, &path);
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ seed);
        let mut log: Vec<String> = Vec::new();
        for step in 0..15 {
            let lens = with(&m, &id, |c| c.document().sections[0].paragraphs.iter().map(|p| (p.text.chars().count(), !p.controls.iter().all(|c| !matches!(c, Control::Table(_))))).collect::<Vec<_>>());
            let k = rng.below(lens.len());
            let spot = |o: usize| TextPos { section: 0, para: k as u32, offset: o as u32, cell: vec![] };
            let cmd = if lens[k].1 {
                let table = TableRef { section: 0, para: k as u32, cell: vec![], control: 0 };
                match rng.below(3) {
                    0 => EditCmd::TableInsertRow { table, row: 0, below: rng.below(2) > 0 },
                    1 => EditCmd::TableInsertCol { table, col: rng.below(2) as u16, right: true },
                    _ => {
                        let at = TextPos { cell: vec![CellStep { control: 0, cell: 0, para: 0 }], ..spot(rng.below(3)) };
                        EditCmd::InsertText { at, text: "새".into() }
                    }
                }
            } else {
                let (a, b) = (rng.below(lens[k].0 + 1), rng.below(lens[k].0 + 1));
                match rng.below(7) {
                    0..=2 => EditCmd::InsertText { at: spot(a), text: ["새", "글 ", "A"][rng.below(3)].into() },
                    3 => EditCmd::DeleteRange { from: spot(a.min(b)), to: spot(a.max(b)) },
                    4 | 5 => EditCmd::SplitParagraph { at: spot(a) },
                    _ => EditCmd::JoinWithPrevious { at: spot(0) },
                }
            };
            log.push(format!("{step}: {cmd:?}"));
            match m.edit(&id, vec![cmd]) {
                Ok(_) => took += 1,
                Err(ErrorCode::PartLocked | ErrorCode::OdtEditUnsupported | ErrorCode::BadPosition) => continue,
                Err(e) => panic!("{e:?}\n{}", log.join("\n")),
            }
            assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
            let copy = dir.path().join(format!("{seed}-{step}.odt"));
            std::fs::copy(&path, &copy).unwrap();
            let again = open(&m, &copy);
            assert_eq!(with(&m, &id, view), with(&m, &again, view), "{}", log.join("\n"));
            m.close(&again).unwrap();
        }
    }
    assert!(took > rounds, "받은 {took}");
}

/// 표나 제목 바로 뒤의 새 문단은 저장본이 잇는 본문의 모양으로 보인다: 거리가 같으면 뒤의 본문이다.
#[test]
fn a_new_paragraph_after_a_table_looks_as_saved() {
    let heading = "<text:h text:style-name=\"Heading\" text:outline-level=\"2\">제목</text:h>";
    let body = sample() + &p("P1", "가운데") + heading + &p("Standard", "끝");
    let (m, dir, _data) = env();
    let path = dir.path().join("글.odt");
    std::fs::write(&path, doc_of(&body, true)).unwrap();
    for (para, offset) in [(3, 0), (6, 2)] {
        let id = open(&m, &path);
        m.edit(&id, vec![EditCmd::SplitParagraph { at: TextPos { section: 0, para, offset, cell: vec![] } }]).unwrap();
        assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
        let copy = dir.path().join(format!("{para}.odt"));
        std::fs::copy(&path, &copy).unwrap();
        let again = open(&m, &copy);
        assert_eq!(with(&m, &id, view), with(&m, &again, view), "{para}");
        m.undo(&id).unwrap();
        assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
        m.close(&id).unwrap();
        m.close(&again).unwrap();
    }
}

fn at(para: usize, offset: usize) -> TextPos {
    TextPos { section: 0, para: para as u32, offset: offset as u32, cell: vec![] }
}

fn ink(start: TextPos, end: TextPos, props: CharProps) -> EditCmd {
    EditCmd::FormatChars { start, end, props }
}

fn bold(on: bool) -> CharProps {
    CharProps { bold: Some(on), ..CharProps::default() }
}

fn content(bytes: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name("content.xml").unwrap(), &mut s).unwrap();
    s
}

/// 저장하고 파일의 본문과, 문서 머리에 새로 생긴 스타일들을 준다. 다시 연 화면이 지금 화면과 같은지도 본다.
#[track_caller]
fn saved(m: &DocManager, id: &str, path: &Path) -> (String, String) {
    assert_eq!(m.save_now(id).unwrap(), SaveState::Saved);
    let copy = path.with_extension("copy.odt");
    std::fs::copy(path, &copy).unwrap();
    let again = open(m, &copy);
    assert_eq!(with(m, id, view), with(m, &again, view));
    m.close(&again).unwrap();
    let xml = content(&std::fs::read(path).unwrap());
    let (head, body) = xml.split_once("<office:text>").unwrap();
    let new = head.find("<style:style xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" style:name=\"BG");
    let new = new.map_or("", |i| &head[i..head.find("</office:automatic-styles>").unwrap()]);
    let new = new.replace(" xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\"", "");
    (body.split_once("</office:text>").unwrap().0.to_owned(), new)
}

/// 모양을 바꾸면 그 글만 새 자동 스타일로 한 겹 감싸고, 나머지 바이트는 그대로다. 되돌리면 받은 바이트로 돌아간다.
#[test]
fn a_look_is_saved_as_an_automatic_style() {
    let (m, dir, _data) = env();
    let path = dir.path().join("글.odt");
    let orig = doc_of(&(p("Standard", "가나 다라") + &p("P1", &format!("앞 {} 뒤", span("T1", "굵은 글")))), true);
    std::fs::write(&path, &orig).unwrap();
    let id = open(&m, &path);
    let run = |cmds: Vec<EditCmd>| m.edit(&id, cmds).unwrap();
    run(vec![ink(at(0, 3), at(0, 5), bold(true))]);
    let (body, new) = saved(&m, &id, &path);
    assert_eq!(body, p("Standard", "가나 <text:span text:style-name=\"BG1\">다라</text:span>") + &p("P1", &format!("앞 {} 뒤", span("T1", "굵은 글"))));
    assert!(new.contains("<style:style style:name=\"BG1\" style:family=\"text\"><style:text-properties fo:font-weight=\"bold\" style:font-weight-asian=\"bold\" style:font-weight-complex=\"bold\"/></style:style>"), "{new}");
    // 이미 굵은 글의 일부를 얇게, 크기와 색까지: 제 스타일 안에 한 겹 더.
    let more = CharProps { bold: Some(false), size: Some(1650), color: Some("#12ab34".into()), underline: Some(false), ..CharProps::default() };
    run(vec![ink(at(1, 1), at(1, 4), more)]);
    let (body, new) = saved(&m, &id, &path);
    let want = p("P1", "앞<text:span text:style-name=\"BG2\"> </text:span><text:span text:style-name=\"T1\"><text:span text:style-name=\"BG3\">굵은</text:span> 글</text:span> 뒤");
    assert!(body.ends_with(&want), "{body}");
    assert_eq!(new.matches("<style:style ").count(), 3, "{new}");
    // 이미 그 모양이면 고칠 것이 없다.
    let before = std::fs::read(&path).unwrap();
    run(vec![ink(at(0, 3), at(0, 5), bold(true))]);
    saved(&m, &id, &path);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    while m.undo(&id).unwrap().is_some() {}
    assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), orig);
}

/// 짧은 글 옆에 친 글도 화면에 보이는 모양대로 저장된다. 여러 서식에 걸친 고침도 받는다.
#[test]
fn text_beside_short_words_keeps_its_own_look() {
    let (m, dir, _data) = env();
    let path = dir.path().join("글.odt");
    std::fs::write(&path, doc_of(&(p("Standard", &format!("{}나 다{}", span("T1", "가"), span("T2", "라"))) + &p("Standard", "끝")), true)).unwrap();
    let id = open(&m, &path);
    // 굵은 한 글자를 지우고 보통 글자 뒤에 같은 글자를 친다: 굵어지지 않는다.
    m.edit(&id, vec![EditCmd::DeleteRange { from: at(0, 0), to: at(0, 1) }]).unwrap();
    m.edit(&id, vec![EditCmd::InsertText { at: at(0, 1), text: "가".into() }]).unwrap();
    assert_eq!(saved(&m, &id, &path).0, p("Standard", &format!("나가 다{}", span("T2", "라"))) + &p("Standard", "끝"));
    // 두 서식에 걸친 글을 한꺼번에 바꾼다.
    m.edit(&id, vec![EditCmd::ReplaceRange { start: at(0, 3), end: at(0, 5), text: "새 글".into(), expect: "다라".into() }]).unwrap();
    assert!(saved(&m, &id, &path).0.starts_with(&p("Standard", &format!("나가 새{}", span("T2", " 글")))));
}

/// 문단 스타일이 다른 문단과 합치면, 옮겨 온 글은 화면에 보이던 모양을 지닌다.
#[test]
fn joined_text_keeps_the_look_it_had() {
    let (m, dir, _data) = env();
    let path = dir.path().join("글.odt");
    std::fs::write(&path, doc_of(&(p("Standard", "검은 글") + &p("P1", &format!("붉은 {}", span("T1", "글")))), true)).unwrap();
    let id = open(&m, &path);
    m.edit(&id, vec![EditCmd::JoinWithPrevious { at: at(1, 0) }]).unwrap();
    let (body, new) = saved(&m, &id, &path);
    assert_eq!(body, p("Standard", "검은 글<text:span text:style-name=\"BG1\">붉은 </text:span><text:span text:style-name=\"T1\"><text:span text:style-name=\"BG1\">글</text:span></text:span>"));
    assert!(new.contains("fo:color=\"#ff0000\"") && new.matches("<style:style ").count() == 1, "{new}");
}

/// 목록이나 표처럼 잠긴 것은 건너뛰고 그 수를 알린다. 모두 잠겼으면 거절한다.
#[test]
fn locked_paragraphs_are_skipped() {
    let list = "<text:list><text:list-item><text:p text:style-name=\"Standard\">목록</text:p></text:list-item></text:list>";
    let (m, dir, _data) = env();
    let path = dir.path().join("글.odt");
    std::fs::write(&path, doc_of(&(p("Standard", "앞") + list + &p("Standard", "뒤")), true)).unwrap();
    let id = open(&m, &path);
    let r = m.edit(&id, vec![ink(at(0, 0), at(2, 1), bold(true))]).unwrap();
    assert_eq!((r.skipped, r.caret.pos), (1, at(2, 1)));
    let one = |t: &str| p("Standard", &span("BG1", t));
    assert_eq!(saved(&m, &id, &path).0, one("앞") + list + &one("뒤"));
    assert_eq!(m.edit(&id, vec![ink(at(1, 0), at(1, 2), bold(true))]).unwrap_err(), ErrorCode::PartLocked);
    // 글자 도구는 잠긴 글에 뜨지 않는다.
    let shut = |a: TextPos, b: TextPos| m.format_state(&id, a, b).unwrap().locked;
    assert_eq!([shut(at(1, 0), at(1, 2)), shut(at(0, 0), at(2, 1)), shut(at(0, 0), at(0, 1)), shut(at(0, 0), at(0, 0))], [true, false, false, false]);
    assert!(m.catalog(&id).unwrap().font_addable);
    m.undo(&id).unwrap();
    assert_eq!(saved(&m, &id, &path).0, p("Standard", "앞") + list + &p("Standard", "뒤"));
}

/// 무작위 시험의 한 걸음.
#[derive(Clone, Debug)]
enum Step {
    Edit(Vec<EditCmd>),
    /// 이만큼 되돌리고, 참이면 하나 다시 한다.
    Back(usize, bool),
}

/// 지금 문서를 저장하고 다시 연 화면과 견준다. 어긋나면 그 까닭.
fn mismatch(m: &DocManager, id: &str, path: &Path) -> Option<String> {
    let state = m.save_now(id).unwrap();
    if state != SaveState::Saved {
        return Some(format!("{state:?}\n{:#?}", with(m, id, view)));
    }
    let copy = path.with_extension("copy.odt");
    std::fs::copy(path, &copy).unwrap();
    let again = open(m, &copy);
    let (now, then) = (with(m, id, view), with(m, &again, view));
    let xml = content(&std::fs::read(&copy).unwrap());
    let (have, got) = (with(m, id, things), with(m, &again, things));
    // 글자 모양과 문단 모양, 목록의 기호와 번호, 쪽 수, 표의 너비·바탕·선·세로 자리, 그림까지 통째로, 그리고 줄마다의 자리.
    let (all, read) = (with(m, id, odt_kit::whole), with(m, &again, odt_kit::whole));
    let (seen, saw) = (rows(m, id), rows(m, &again));
    let off: Vec<_> = now.iter().zip(&then).filter(|(a, b)| a != b).collect();
    m.close(&again).unwrap();
    if have != got {
        return Some(format!("{have:#?}\n{got:#?}\n{}", &xml[xml.find("<office:text>").unwrap()..]));
    }
    if now != then {
        return Some(format!("{off:#?}\n{}", &xml[xml.find("<office:text>").unwrap()..]));
    }
    if all != read {
        let off: Vec<_> = all.iter().zip(&read).filter(|(a, b)| a != b).collect();
        return Some(format!("통째: {off:#?}\n{}", &xml[xml.find("<office:automatic-styles").unwrap()..]));
    }
    odt_kit::moved(&seen, &saw)
}

fn rows(m: &DocManager, id: &str) -> Vec<Vec<(f64, String)>> {
    let out = Arc::new(Mutex::new(Vec::new()));
    let o = out.clone();
    m.engine_for_test(id, move |e| *o.lock().unwrap() = odt_kit::rows(e)).unwrap();
    let v = out.lock().unwrap().clone();
    v
}

/// 어긋남이 남는 한 걸음을 줄여, 남은 걸음들과 까닭을 글로 준다.
fn shrink(m: &DocManager, dir: &Path, orig: &[u8], mut steps: Vec<Step>) -> String {
    let path = dir.join("줄임.odt");
    let play = |steps: &[Step]| {
        std::fs::write(&path, orig).unwrap();
        let id = open(m, &path);
        // 걸음이 놓은 그림들(`roam`).
        (40..42).for_each(|w| _ = m.put_picture_bytes(&id, png_bytes(w, 30)).unwrap());
        for s in steps {
            match s {
                Step::Edit(cmds) => _ = m.edit(&id, cmds.clone()),
                Step::Back(n, again) => {
                    (0..*n).for_each(|_| _ = m.undo(&id).unwrap());
                    if *again {
                        m.redo(&id).unwrap();
                    }
                }
            }
        }
        let bad = mismatch(m, &id, &path);
        m.close(&id).unwrap();
        bad
    };
    let mut why = play(&steps).unwrap_or_else(|| "중간에 저장한 때에만 어긋난다".into());
    let mut i = steps.len();
    while i > 0 {
        i -= 1;
        let mut fewer = steps.clone();
        fewer.remove(i);
        if let Some(bad) = play(&fewer) {
            (steps, why) = (fewer, bad);
            i = i.min(steps.len());
        }
    }
    format!("{}\n{why}", steps.iter().map(|s| format!("{s:?}")).collect::<Vec<_>>().join("\n"))
}

/// 글과 표를 고치고 모양을 바꾸는 일을 마구 섞어도 늘 저장되고, 다시 연 화면이 같고, 모두 되돌리면 받은 바이트다. `LOOK_ROUNDS`를 주면 그만큼 돈다.
#[test]
fn random_looks_always_save_and_read_back() {
    let rounds: u64 = std::env::var("LOOK_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
    // 씨앗을 주지 않으면 앞서 어긋남을 찾아낸 것들도 돈다.
    let start: Option<u64> = std::env::var("LOOK_SEED").ok().and_then(|v| v.parse().ok());
    let found: &[u64] = if start.is_none() { &[2010, 3007, 10010, 20006, 30009, 200011] } else { &[] };
    roam(Field::Plain, (start.unwrap_or(1)..start.unwrap_or(1) + rounds).chain(found.iter().copied()).collect());
}

/// 위와 같고 그림과 새 표를 넣고 지우는 일도 섞는다. 받은 문서에도 그림이 있다.
#[test]
fn random_objects_always_save_and_read_back() {
    let rounds: u64 = std::env::var("LOOK_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
    let start: Option<u64> = std::env::var("LOOK_SEED").ok().and_then(|v| v.parse().ok());
    let found: &[u64] = &[1015];
    roam(Field::Objects, (start.unwrap_or(1)..start.unwrap_or(1) + rounds).chain(found.iter().copied()).collect());
}

/// LibreOffice의 기본값(영문 12pt, 한글 10.5pt, 굵기를 말하지 않는 바탕)으로 된 문서에서, 영문과 숫자를 섞어 치고 엔터를 치고 합치고 여러 문단을
/// 지우는 일까지 섞는다. 잘라 돌려 둔 그림과 너비가 정해진 표, 새 쪽에서 시작하는 문단도 있다.
#[test]
fn random_steps_in_a_libreoffice_document_read_back() {
    let rounds: u64 = std::env::var("LOOK_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(8);
    let start: Option<u64> = std::env::var("LOOK_SEED").ok().and_then(|v| v.parse().ok());
    let found: &[u64] = &[1028];
    roam(Field::Office, (start.unwrap_or(1)..start.unwrap_or(1) + rounds).chain(if start.is_none() { found } else { &[] }.iter().copied()).collect());
}

/// 위와 같고 글머리표와 번호 목록을 만들고 푸는 일을 섞는다. 받은 문서에도 겹 목록과 정한 번호, 풀 수 없는 목록이 있다.
#[test]
fn random_lists_always_save_and_read_back() {
    let rounds: u64 = std::env::var("LOOK_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
    let start: u64 = std::env::var("LOOK_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    roam(Field::Lists, (start..start + rounds).collect());
}

/// LibreOffice의 기본값으로 된 문서에서 목록, 그림과 표, 여러 문단을 지우는 일까지 모두 섞는다.
#[test]
fn random_steps_in_a_libreoffice_document_with_lists_read_back() {
    let rounds: u64 = std::env::var("LOOK_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
    let start: Option<u64> = std::env::var("LOOK_SEED").ok().and_then(|v| v.parse().ok());
    let found: &[u64] = if start.is_none() { &[20016, 20037] } else { &[] };
    roam(Field::Mixed, (start.unwrap_or(1)..start.unwrap_or(1) + rounds).chain(found.iter().copied()).collect());
}

/// 한글과 영문의 기본 크기가 다른 문서(LibreOffice의 새 문서가 그렇다)에서 항목에 영문과 숫자를 쳐도 저장본의 크기가 화면과 같다.
#[test]
fn latin_letters_typed_in_an_item_read_back() {
    let (m, dir, _data) = env();
    let path = dir.path().join("글.odt");
    let item = |t: &str| format!("<text:list-item>{}</text:list-item>", p("Standard", t));
    let body = format!("{}<text:list text:style-name=\"L1\">{}{}</text:list>{}", p("Standard", "앞"), item("하나"), item("둘 two"), p("Standard", "뒤"));
    std::fs::write(&path, doc_with(&body, false, &list_styles())).unwrap();
    let id = open(&m, &path);
    let same = |step: &str| assert_eq!(mismatch(&m, &id, &path), None, "{step}");
    let type_in = |k: usize, o: usize, text: &str| m.edit(&id, vec![EditCmd::InsertText { at: at(k, o), text: text.into() }]).unwrap();
    type_in(1, 2, " ab 12");
    same("항목에 친 글");
    m.edit(&id, vec![EditCmd::SplitParagraph { at: at(2, 5) }]).unwrap();
    type_in(3, 0, "c 3 다");
    same("새 항목에 친 글");
    m.edit(&id, vec![EditCmd::SetBlockKind { start: at(4, 0), end: at(4, 0), block: BlockKind::Bullet }]).unwrap();
    type_in(4, 1, "d4");
    same("새 목록에 친 글");
}

/// 글머리표와 번호가 섞인 목록 스타일. 둘째는 자리를 새 방식으로 정한다.
fn list_styles() -> String {
    let place = |n: u32| format!("<style:list-level-properties text:space-before=\"{n}cm\" text:min-label-width=\"0.6cm\"/>");
    let align = "<style:list-level-properties text:list-level-position-and-space-mode=\"label-alignment\"><style:list-level-label-alignment text:label-followed-by=\"listtab\" fo:text-indent=\"-0.6cm\" fo:margin-left=\"1.6cm\"/></style:list-level-properties>";
    let num = |n: u32, f: &str, end: &str, more: &str, at: &str| format!("<text:list-level-style-number text:level=\"{n}\" style:num-suffix=\"{end}\" style:num-format=\"{f}\"{more}>{at}</text:list-level-style-number>");
    let dot = |n: u32, c: &str, at: &str| format!("<text:list-level-style-bullet text:level=\"{n}\" text:bullet-char=\"{c}\">{at}</text:list-level-style-bullet>");
    [
        &format!("<text:list-style {NS} style:name=\"L1\">"),
        &num(1, "1", ".", "", &place(1)),
        &num(2, "가, 나, 다, ...", ")", " text:start-value=\"2\"", &place(2)),
        &format!("</text:list-style><text:list-style {NS} style:name=\"L2\">"),
        &dot(1, "•", align),
        &dot(2, "◦", align),
        "</text:list-style>",
    ]
    .concat()
}

/// 무작위 걸음이 돌아다닐 문서.
#[derive(Clone, Copy, PartialEq)]
enum Field {
    Plain,
    /// 그림과 새 표도 넣고 지운다.
    Objects,
    /// LibreOffice의 기본값으로 된 문서. 영문과 숫자를 섞어 치고 여러 문단을 지운다.
    Office,
    /// 겹 목록과 정한 번호, 풀 수 없는 목록이 있는 문서. 목록을 만들고 푼다.
    Lists,
    /// `Office`에 `Lists`의 목록들을 더한 것.
    Mixed,
}

/// 겹 목록과 정한 번호, 글머리표 목록. 가운데에 `between`이 놓인다.
fn lists_around(between: &str) -> String {
    let nest = format!(
        "<text:list text:style-name=\"L1\" xml:id=\"n1\"><text:list-item>{}{}<text:list><text:list-item>{}</text:list-item><text:list-item>{}</text:list-item></text:list></text:list-item><text:list-item text:start-value=\"4\">{}</text:list-item></text:list>",
        p("Standard", &format!("하나 {}", span("T1", "굵은"))),
        p("P1", "하나에 이어"),
        p("Standard", "안 하나"),
        p("P1", &span("T2", "안 둘")),
        p("Standard", "넷"),
    );
    let dots = format!("<text:list text:style-name=\"L2\"><text:list-item>{}</text:list-item></text:list>", p("Standard", "점 abc 12"));
    nest + between + &dots
}

/// 씨앗마다 처음 스타일의 꼴이 다르다(한글이 10.5pt나 10pt, 굵기를 말하는 문단 스타일이 있고 없고).
fn office(seed: u64, lists: bool) -> Vec<u8> {
    use odt_kit::{frame, h, lo_odt, p, style, table, with_media, THINGS};
    let autos = THINGS.to_owned()
        + &style("paragraph", "P1", "Text_20_body", "fo:text-align=\"center\"", if seed % 2 == 0 { "fo:font-weight=\"bold\" style:font-weight-asian=\"bold\"" } else { "fo:font-size=\"14pt\"" })
        + &style("paragraph", "P2", "Standard", "fo:break-before=\"page\" fo:margin-left=\"0.5in\"", "")
        + &style("text", "T1", "", "", "fo:font-weight=\"bold\" style:font-weight-asian=\"bold\"")
        + &style("text", "T2", "", "", "fo:font-size=\"16pt\" fo:color=\"#c00000\"")
        + &style("text", "T3", "", "", "fo:font-weight=\"normal\" style:font-weight-asian=\"normal\" style:font-size-asian=\"9pt\"")
        + "<style:style style:name=\"G2\" style:family=\"graphic\"><style:graphic-properties style:wrap=\"none\" fo:clip=\"rect(0.2cm, 0.3cm, 0cm, 0cm)\"/></style:style>";
    let turn = " draw:transform=\"rotate (1.5707963267949) translate (0cm 3cm)\"";
    let body = h(1, &format!("제목 One {}", span("T3", "작은 2")))
        + &p("Text_20_body", &format!("Body 글 text 12 {} 뒤 end", span("T1", "굵은 Bold 3")))
        + &p("Standard", "English only 2026")
        + &p("P1", &format!("가운데 mid {}", span("T2", "붉은 Red")))
        + &p("Standard", "")
        + &table("T8", &["A3", "A5"], &[&[&p("Standard", "칸 a1"), &(p("P1", "나 b") + &p("Standard", "둘째 2nd"))], &[&p("Standard", ""), &p("PC", "끝 z")]])
        + &p("Standard", "표 뒤 after")
        + &p("PC", &frame("G2", turn, &["media/a.png"]))
        + "<text:list><text:list-item><text:p text:style-name=\"Standard\">목록 list</text:p></text:list-item></text:list>"
        + &h(2, "작은 Two")
        + &p("P2", "새 쪽 page 2")
        + &p("Standard", &frame("G", "", &["media/a.png"]))
        + &p("Text_20_body", "끝 문단 The end.");
    let list = "<text:list><text:list-item><text:p text:style-name=\"Standard\">목록 list</text:p></text:list-item></text:list>";
    let (autos, body) = if lists { (autos + &list_styles(), body.replace(list, &lists_around(list))) } else { (autos, body) };
    let doc = lo_odt(&autos, &body);
    let doc = if seed % 3 == 0 { odt_kit::with_parts(&doc, &[("styles.xml", odt_kit::part(&doc, "styles.xml").replace("10.5pt", "10pt").as_bytes())]) } else { doc };
    with_media(&doc, &[("media/a.png", "image/png", &png_bytes(120, 80))])
}

const FRAME: &str = "<draw:frame draw:name=\"사진\" text:anchor-type=\"as-char\" svg:width=\"3cm\" svg:height=\"2cm\" draw:z-index=\"0\"><draw:image xlink:href=\"Pictures/a.png\" xlink:type=\"simple\"/><svg:desc>설명 &amp; 글</svg:desc></draw:frame>";

fn roam(field: Field, seeds: Vec<u64>) {
    let objects = matches!(field, Field::Objects | Field::Office | Field::Mixed);
    let (wide, lists) = (matches!(field, Field::Office | Field::Lists | Field::Mixed), matches!(field, Field::Lists | Field::Mixed));
    let (m, dir, _data) = env();
    let list = "<text:list><text:list-item><text:p text:style-name=\"Standard\">목록</text:p></text:list-item></text:list>";
    let heading = format!("<text:h text:style-name=\"Heading\" text:outline-level=\"2\">제목 {} 끝</text:h>", span("T2", "기운"));
    let body = sample() + list + &p("P1", &format!("{}{}", span("T1", "가"), span("T2", "나 다"))) + &heading + &p("Standard", "") + &p("Standard", &format!("끝{}", span("T1", "글")));
    let body = if objects { body.replace(list, &(p("P1", FRAME) + list + &p("Standard", FRAME))) } else { body };
    let body = if lists { body.replace(list, &lists_around(list)) } else { body };
    let (mut took, mut refused) = (0, 0);
    for seed in seeds {
        let path = dir.path().join(format!("{seed}.odt"));
        let orig = match field {
            Field::Plain => doc_of(&body, true),
            Field::Objects => with_picture(doc_of(&body, true)),
            Field::Lists => doc_with(&body, true, &list_styles()),
            Field::Office | Field::Mixed => office(seed, lists),
        };
        std::fs::write(&path, &orig).unwrap();
        let id = open(&m, &path);
        let mut rng = Rng(0x5851_F42D_4C95_7F2D ^ (seed * 7919));
        let mut steps: Vec<Step> = Vec::new();
        for step in 0..25 {
            // 문단마다 글자 수와, 표면 칸마다 문단들의 글자 수.
            let lens = with(&m, &id, |c| {
                let n = |p: &Paragraph| p.text.chars().count();
                let of = |p: &Paragraph| (n(p), p.controls.iter().find_map(|c| if let Control::Table(t) = c { Some(t.cells.iter().map(|c| c.paragraphs.iter().map(n).collect::<Vec<_>>()).collect::<Vec<_>>()) } else { None }));
                c.document().sections[0].paragraphs.iter().map(of).collect::<Vec<_>>()
            });
            let k = rng.below(lens.len());
            let mut cell = vec![];
            let mut len = lens[k].0;
            let control = with(&m, &id, move |c| c.document().sections[0].paragraphs[k].controls.iter().position(|c| matches!(c, Control::Table(_) | Control::Picture(_)))).unwrap_or(0) as u32;
            if let Some(cells) = &lens[k].1 {
                let c = rng.below(cells.len());
                let q = rng.below(cells[c].len());
                len = cells[c][q];
                cell = vec![CellStep { control, cell: c as u32, para: q as u32 }];
            }
            let spot = |o: usize| TextPos { cell: cell.clone(), ..at(k, o) };
            let (x, y) = (rng.below(len + 1), rng.below(len + 1));
            let (a, b) = (x.min(y), x.max(y));
            let on = rng.below(3) > 0;
            let table = TableRef { section: 0, para: k as u32, cell: vec![], control };
            let look = |rng: &mut Rng| match rng.below(10) {
                0 | 1 => bold(on),
                2 => CharProps { italic: Some(on), ..CharProps::default() },
                3 => CharProps { underline: Some(on), strike: Some(!on), ..CharProps::default() },
                4 => CharProps { size: Some([1000, 1650, 2400][rng.below(3)]), ..CharProps::default() },
                5 => CharProps { color: Some(["#000000", "#ff0000", "#1c5d99"][rng.below(3)].into()), ..CharProps::default() },
                6 => CharProps { shade: Some(["none", "#fff2a8"][rng.below(2)].into()), ..CharProps::default() },
                7 => CharProps { font: Some(["함초롬돋움", "함초롬바탕"][rng.below(2)].into()), ..CharProps::default() },
                8 => CharProps { spacing: Some([-7, 0, 13][rng.below(3)]), ..CharProps::default() },
                _ => CharProps { ratio: Some([80, 100, 150][rng.below(3)]), ..CharProps::default() },
            };
            let extra = if objects { rng.below(3) } else { 9 };
            let turn = lists && rng.below(4) == 0;
            let picture = PicRef { section: 0, para: k as u32, cell: vec![], control };
            let cmds = match rng.below(if wide { 24 } else { 14 }) {
                n if turn => {
                    let to = (k + rng.below(3)).min(lens.len() - 1);
                    let block = [BlockKind::Bullet, BlockKind::Number, BlockKind::Number, BlockKind::Body][n % 4];
                    vec![EditCmd::SetBlockKind { start: at(k, 0), end: at(to, 0), block }]
                }
                14..=16 => vec![EditCmd::InsertText { at: spot([a, 0, len][rng.below(3)]), text: ["Ab ", "12", "x", "나B3", "The 글", " "][rng.below(6)].into() }],
                17 | 18 => vec![EditCmd::SplitParagraph { at: spot([a, 0, len][rng.below(3)]) }],
                19 => vec![EditCmd::JoinWithPrevious { at: spot(0) }],
                // 두세 문단에 걸쳐 지운다.
                20..=22 if cell.is_empty() => {
                    let to = (k + 1 + rng.below(2)).min(lens.len() - 1);
                    let end = rng.below(lens[to].0 + 1);
                    vec![EditCmd::DeleteRange { from: at(k, a), to: at(to, if to == k { len } else { end }) }]
                }
                // 엔터를 치고 이어서 친다.
                23 => {
                    vec![EditCmd::SplitParagraph { at: spot(a) }, EditCmd::InsertText { at: { let mut t = spot(0); match t.cell.last_mut() { Some(c) => c.para += 1, None => t.para += 1 }; t }, text: "이어 on 5".into() }]
                }
                0..=2 if extra == 0 => vec![EditCmd::TableCreate { at: at(k, a.min(lens[k].0)), rows: 1 + rng.below(3) as u16, cols: 1 + rng.below(3) as u16 }],
                3..=5 if extra == 0 => {
                    let name = m.put_picture_bytes(&id, png_bytes(40 + rng.below(2) as u32, 30)).unwrap().name;
                    vec![EditCmd::InsertPicture { at: at(k, a.min(lens[k].0)), name, width: None, height: None, placement: Placement::Wrap }]
                }
                6..=8 if extra == 0 && lens[k].1.is_some() => vec![EditCmd::TableDelete { table }],
                6..=8 if extra == 0 => vec![EditCmd::DeletePicture { target: picture }],
                9..=11 if extra == 0 => vec![EditCmd::SetPicture { target: picture, width: Some(3000 + 7 * a as u32), height: Some(2000), natural: false, dx: 0, dy: 0, placement: None }],
                0 | 1 => vec![EditCmd::InsertText { at: spot(a), text: ["새", "글 ", "가", "\n"][rng.below(4)].into() }],
                2 => vec![EditCmd::DeleteRange { from: spot(a), to: spot(b) }],
                3 => vec![EditCmd::SplitParagraph { at: spot(a) }],
                4 => vec![EditCmd::JoinWithPrevious { at: spot(0) }],
                5 if lens[k].1.is_some() => vec![EditCmd::TableInsertRow { table, row: 0, below: on }],
                6 if lens[k].1.is_some() => vec![EditCmd::TableInsertCol { table, col: 0, right: on }],
                7 if lens[k].1.is_some() => vec![EditCmd::TableDeleteRows { table, top: 0, bottom: 0 }],
                5 => {
                    // 커서에서 모양을 고르고 이어 친 글.
                    let props = look(&mut rng);
                    vec![EditCmd::InsertText { at: spot(a), text: "이어".into() }, ink(spot(a), spot(a + 2), props)]
                }
                6 if lens[k].1.is_none() => {
                    let j = rng.below(lens.len());
                    let (from, to) = if j < k { (j, k) } else { (k, j) };
                    let (from, to) = (at(from, 0), at(to, lens[to].0));
                    vec![ink(from, to, look(&mut rng))]
                }
                8 => {
                    let n = 1 + rng.below(3);
                    for _ in 0..n {
                        m.undo(&id).unwrap();
                    }
                    if on {
                        m.redo(&id).unwrap();
                    }
                    steps.push(Step::Back(n, on));
                    vec![]
                }
                _ => vec![ink(spot(a), spot(b), look(&mut rng))],
            };
            if !cmds.is_empty() {
                match m.edit(&id, cmds.clone()) {
                    Ok(_) => took += 1,
                    Err(ErrorCode::PartLocked | ErrorCode::OdtEditUnsupported | ErrorCode::BadPosition | ErrorCode::BadArgs | ErrorCode::LastRow | ErrorCode::LastCol) => {
                        refused += 1;
                        continue;
                    }
                    Err(e) => panic!("{e:?}\n{steps:#?}\n{cmds:?}"),
                }
                steps.push(Step::Edit(cmds));
            }
            if step % 3 > 0 {
                continue;
            }
            if let Some(why) = mismatch(&m, &id, &path) {
                panic!("씨앗 {seed} {step}째: {}\n처음 까닭: {why}", shrink(&m, dir.path(), &orig, steps));
            }
        }
        while m.undo(&id).unwrap().is_some() {}
        assert_eq!(m.save_now(&id).unwrap(), SaveState::Saved);
        assert!(std::fs::read(&path).unwrap() == orig, "씨앗 {seed}: 모두 되돌림");
        m.close(&id).unwrap();
    }
    eprintln!("받은 {took}, 거절 {refused}");
    assert!(took > refused, "너무 많이 거절했다: {took}/{refused}");
}
