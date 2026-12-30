//! odt·마크다운 시험이 함께 쓰는 것: 문서를 열고, 화면의 문서와 저장본을 새로 연 문서를 통째로 견준다.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, DocStatus, EditCmd, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{make_odt_with_styles, odt_content_xml, svgs};
use rhwp::model::control::Control;
use rhwp::model::paragraph::{ColumnBreakType, Paragraph};
use rhwp::model::style::{LineSpacingType, UnderlineType};
use rhwp::DocumentCore;
use tempfile::TempDir;

/// 문서 하나와 그 파일.
pub struct Bench {
    pub m: DocManager,
    pub id: String,
    pub path: PathBuf,
    pub orig: Vec<u8>,
    _dirs: [TempDir; 2],
}

pub fn open(m: &DocManager, path: &Path) -> String {
    let s = m.open_path(path);
    let s = m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
    s.doc_id
}

impl Bench {
    pub fn new(name: &str, bytes: &[u8]) -> Bench {
        let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut cfg = CoreConfig::new(data.path().to_path_buf());
        cfg.clock = Arc::new(ManualClock::new(1_000_000));
        cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
        cfg.temp_roots = Vec::new();
        let m = DocManager::with_config(Arc::new(cfg));
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let id = open(&m, &path);
        Bench { m, id, path, orig: bytes.to_vec(), _dirs: [dir, data] }
    }

    #[track_caller]
    pub fn run(&self, cmd: EditCmd) {
        self.m.edit(&self.id, vec![cmd.clone()]).unwrap_or_else(|e| panic!("{e:?}: {cmd:?}"));
    }

    fn of<T: Send + 'static>(&self, id: &str, f: impl FnOnce(&mut DocEngine) -> T + Send + 'static) -> T {
        let out = Arc::new(Mutex::new(None));
        let o = out.clone();
        self.m.engine_for_test(id, move |e| *o.lock().unwrap() = Some(f(e))).unwrap();
        let v = out.lock().unwrap().take();
        v.unwrap()
    }

    pub fn now<T: Send + 'static>(&self, f: impl FnOnce(&mut DocEngine) -> T + Send + 'static) -> T {
        self.of(&self.id, f)
    }

    /// 저장하고 그 파일을 새로 열어 본다.
    #[track_caller]
    pub fn again<T: Send + 'static>(&self, f: impl FnOnce(&mut DocEngine) -> T + Send + 'static) -> T {
        assert_eq!(self.m.save_now(&self.id).unwrap(), SaveState::Saved);
        let copy = self.path.with_file_name(format!("다시-{}", self.path.file_name().unwrap().to_str().unwrap()));
        std::fs::copy(&self.path, &copy).unwrap();
        let id = open(&self.m, &copy);
        let v = self.of(&id, f);
        self.m.close(&id).unwrap();
        v
    }

    /// 화면의 문서와 저장본을 새로 연 문서가 통째로 같은가. 다르면 다른 곳들을 글로 준다.
    #[track_caller]
    pub fn off(&self) -> Option<String> {
        let see = |e: &mut DocEngine| (whole(e.core_for_test()), rows(e));
        let ((now, seen), (then, saw)) = (self.now(see), self.again(see));
        let list = |v: &[String], i: usize| v.get(i).cloned().unwrap_or_default();
        let bad: Vec<String> = (0..now.len().max(then.len())).filter(|i| now.get(*i) != then.get(*i)).map(|i| format!("  화면 {}\n  저장 {}", list(&now, i), list(&then, i))).collect();
        match bad.is_empty() {
            true => moved(&seen, &saw),
            false => Some(bad.join("\n")),
        }
    }

    #[track_caller]
    pub fn same(&self, what: &str) {
        if let Some(why) = self.off() {
            panic!("{what}: 화면과 저장본이 다르다\n{why}\n{}", self.body());
        }
    }

    /// 저장된 odt의 본문.
    pub fn body(&self) -> String {
        let xml = part(&std::fs::read(&self.path).unwrap(), "content.xml");
        let from = xml.find("<office:automatic-styles").or_else(|| xml.find("<office:text")).unwrap_or(0);
        xml[from..].to_owned()
    }

    /// 모두 되돌려 저장하면 받은 바이트다.
    #[track_caller]
    pub fn back(&self) {
        while self.m.undo(&self.id).unwrap().is_some() {}
        assert_eq!(self.m.save_now(&self.id).unwrap(), SaveState::Saved);
        assert!(std::fs::read(&self.path).unwrap() == self.orig, "되돌린 바이트가 받은 것과 다르다");
    }
}

/// 묶음 안 파일 하나의 글.
pub fn part(zip: &[u8], name: &str) -> String {
    let mut s = String::new();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut s).unwrap();
    s
}

/// 묶음의 파일들을 바꾸거나 더한 것.
pub fn with_parts(zip: &[u8], parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let name = z.name_for_index(i).unwrap().unwrap().to_string();
        if parts.iter().all(|(n, _)| *n != name) {
            w.raw_copy_file(z.by_index_raw(i).unwrap()).unwrap();
        }
    }
    for (name, bytes) in parts {
        w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut w, bytes).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// hwpx의 줄 배치를 모두 뗀 것(다른 도구가 만든 문서가 그렇다).
pub fn unlined(bytes: &[u8]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let name = z.name_for_index(i).unwrap().unwrap().to_string();
        if !name.contains("section") {
            out.raw_copy_file(z.by_index_raw(i).unwrap()).unwrap();
            continue;
        }
        let mut s = String::new();
        std::io::Read::read_to_string(&mut z.by_index(i).unwrap(), &mut s).unwrap();
        const END: &str = "</hp:linesegarray>";
        while let Some(from) = s.find("<hp:linesegarray") {
            let to = from + s[from..].find(END).unwrap() + END.len();
            s.replace_range(from..to, "");
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut out, s.as_bytes()).unwrap();
    }
    out.finish().unwrap().into_inner()
}

const NS: &str = concat!(
    "xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\"",
    " xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\"",
);

/// 문단이나 글자 스타일 하나. `para`는 문단 속성, `text`는 글자 속성.
pub fn style(family: &str, name: &str, parent: &str, para: &str, text: &str) -> String {
    let parent = if parent.is_empty() { String::new() } else { format!(" style:parent-style-name=\"{parent}\"") };
    let para = if para.is_empty() { String::new() } else { format!("<style:paragraph-properties {para}/>") };
    let text = if text.is_empty() { String::new() } else { format!("<style:text-properties {text}/>") };
    format!("<style:style {NS} style:name=\"{name}\" style:family=\"{family}\"{parent}>{para}{text}</style:style>")
}

/// LibreOffice가 새로 만드는 문서처럼 영문은 12pt, 한글은 10.5pt이고 바탕 스타일이 굵기를 말하지 않는 odt.
pub fn lo_odt(autos: &str, body: &str) -> Vec<u8> {
    let styles = [
        format!("<office:styles><style:default-style {NS} style:family=\"paragraph\"><style:paragraph-properties style:tab-stop-distance=\"0.4925in\"/><style:text-properties style:use-window-font-color=\"true\" fo:font-size=\"12pt\" style:font-size-asian=\"10.5pt\" style:font-name-asian=\"Noto Serif CJK KR\"/></style:default-style>"),
        style("paragraph", "Standard", "", "", ""),
        style("paragraph", "Heading", "Standard", "fo:margin-top=\"0.1665in\" fo:margin-bottom=\"0.0835in\" fo:keep-with-next=\"always\"", "fo:font-size=\"14pt\" style:font-size-asian=\"14pt\""),
        style("paragraph", "Heading_20_1", "Heading", "", "fo:font-size=\"18pt\" fo:font-weight=\"bold\" style:font-size-asian=\"18pt\" style:font-weight-asian=\"bold\""),
        style("paragraph", "Heading_20_2", "Heading", "", "fo:font-size=\"16pt\" fo:font-weight=\"bold\" style:font-size-asian=\"16pt\" style:font-weight-asian=\"bold\""),
        style("paragraph", "Text_20_body", "Standard", "fo:margin-top=\"0in\" fo:margin-bottom=\"0.0972in\" fo:line-height=\"115%\"", ""),
        style("paragraph", "Title", "Heading", "fo:text-align=\"center\"", "fo:font-size=\"28pt\" fo:font-weight=\"bold\" style:font-size-asian=\"28pt\" style:font-weight-asian=\"bold\""),
        "</office:styles>".to_owned(),
    ]
    .concat();
    let xml = odt_content_xml(body).replace("<office:automatic-styles/>", &format!("<office:automatic-styles>{autos}</office:automatic-styles>")).replacen("<office:document-content ", &format!("<office:document-content {NS} "), 1);
    with_parts(&make_odt_with_styles("@", &styles), &[("content.xml", xml.as_bytes())])
}

/// 표와 그림의 스타일: 표 T8(너비 8cm)과 T6(6cm), 열 A3·A5·B07·B53(너비 cm), 칸 C(노란 바탕, 붉은 선), 가운데 문단 PC, 새 쪽 문단 PB, 그림 G.
pub const THINGS: &str = concat!(
    "<style:style style:name=\"PC\" style:family=\"paragraph\" style:parent-style-name=\"Standard\"><style:paragraph-properties fo:text-align=\"center\"/></style:style>",
    "<style:style style:name=\"PB\" style:family=\"paragraph\" style:parent-style-name=\"Standard\"><style:paragraph-properties fo:break-before=\"page\"/></style:style>",
    "<style:style style:name=\"C\" style:family=\"table-cell\"><style:table-cell-properties fo:background-color=\"#ffee99\" fo:padding=\"0.1cm\" fo:border=\"2pt solid #cc0000\"/></style:style>",
    "<style:style style:name=\"T8\" style:family=\"table\"><style:table-properties style:width=\"8cm\" table:align=\"left\"/></style:style>",
    "<style:style style:name=\"T6\" style:family=\"table\"><style:table-properties style:width=\"6cm\" table:align=\"left\"/></style:style>",
    "<style:style style:name=\"A3\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"3cm\"/></style:style>",
    "<style:style style:name=\"A5\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"5cm\"/></style:style>",
    "<style:style style:name=\"B07\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"0.7cm\"/></style:style>",
    "<style:style style:name=\"B53\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"5.3cm\"/></style:style>",
    "<style:style style:name=\"G\" style:family=\"graphic\"><style:graphic-properties style:wrap=\"none\"/></style:style>",
);

/// 스타일이 `style`이고 열이 `cols`인 표. 칸은 문단들이다.
pub fn table(style: &str, cols: &[&str], rows: &[&[&str]]) -> String {
    let cell = |x: &&str| format!("<table:table-cell table:style-name=\"C\" office:value-type=\"string\">{x}</table:table-cell>");
    let rows: String = rows.iter().map(|r| format!("<table:table-row>{}</table:table-row>", r.iter().map(cell).collect::<String>())).collect();
    let cols: String = cols.iter().map(|c| format!("<table:table-column table:style-name=\"{c}\"/>")).collect();
    format!("<table:table table:name=\"표\" table:style-name=\"{style}\">{cols}{rows}</table:table>")
}

/// 스타일이 `style`인 그림 틀(너비 3cm, 높이 2cm). `more`는 틀의 속성, `images`는 그림 파일들.
pub fn frame(style: &str, more: &str, images: &[&str]) -> String {
    let images: String = images.iter().map(|h| format!("<draw:image xlink:href=\"{h}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>")).collect();
    format!("<draw:frame draw:style-name=\"{style}\" draw:name=\"사진\" text:anchor-type=\"as-char\" svg:width=\"3cm\" svg:height=\"2cm\"{more}>{images}</draw:frame>")
}

/// 묶음에 그림 파일들을 (이름, 매체 종류, 바이트)로 더한 것.
pub fn with_media(zip: &[u8], files: &[(&str, &str, &[u8])]) -> Vec<u8> {
    let list: String = files.iter().map(|f| format!("<manifest:file-entry manifest:full-path=\"{}\" manifest:media-type=\"{}\"/>", f.0, f.1)).collect();
    let manifest = part(zip, "META-INF/manifest.xml").replace("</manifest:manifest>", &format!("{list}</manifest:manifest>"));
    let mut parts: Vec<(&str, &[u8])> = vec![("META-INF/manifest.xml", manifest.as_bytes())];
    parts.extend(files.iter().map(|f| (f.0, f.2)));
    with_parts(zip, &parts)
}

pub fn p(style: &str, inner: &str) -> String {
    format!("<text:p text:style-name=\"{style}\">{inner}</text:p>")
}

pub fn h(level: u8, inner: &str) -> String {
    format!("<text:h text:style-name=\"Heading_20_{level}\" text:outline-level=\"{level}\">{inner}</text:h>")
}

/// 글자 모양 하나를 글로.
fn look(core: &DocumentCore, id: u32) -> String {
    let info = &core.document().doc_info;
    let c = &info.char_shapes[id as usize];
    let mut s = c.base_size.to_string();
    for (on, mark) in [(c.bold, "굵"), (c.italic, "기"), (c.underline_type != UnderlineType::None, "밑"), (c.strikethrough, "취"), (c.superscript, "위"), (c.subscript, "아래")] {
        s += if on { mark } else { "" };
    }
    s += &format!(" #{:06x}", c.text_color);
    if let Some(v) = rhwp::model::color::char_shade(c.shade_color) {
        s += &format!(" 음{v:06x}");
    }
    for side in 0..2 {
        s += &format!(" {}%{:+} {}", c.ratios[side], c.spacings[side], info.font_faces[side][usize::from(c.font_ids[side])].name);
    }
    s
}

/// 문단 하나: 쪽 나눔, 문단 모양, 글자와 그 모양. 빈 문단은 커서가 이어 칠 모양을 준다.
fn para(core: &DocumentCore, p: &Paragraph) -> String {
    let info = &core.document().doc_info;
    let ps = &info.para_shapes[usize::from(p.para_shape_id)];
    let gap = if ps.line_spacing_type == LineSpacingType::Percent { format!("{}%", ps.line_spacing) } else { format!("{:?}{}", ps.line_spacing_type, ps.line_spacing) };
    let fill = info.border_fills.get(usize::from(ps.border_fill_id).wrapping_sub(1)).and_then(|b| b.fill.solid.as_ref()).map(|s| format!(" 바탕{:06x}", s.background_color));
    let fill = fill.filter(|f| !f.ends_with("ffffffff"));
    // 구역의 첫 문단이라는 표시는 쪽을 가르지 않는다.
    let cut = if matches!(p.column_type, ColumnBreakType::None | ColumnBreakType::Section) { "" } else { "쪽나눔 " };
    let mut out = format!("{cut}{},{},{} {:?} {gap} {}/{}{}|", ps.margin_left, ps.margin_right, ps.indent, ps.alignment, ps.spacing_before, ps.spacing_after, fill.unwrap_or_default());
    let ids: Vec<u32> = p.char_offsets.iter().map(|o| p.char_shapes.iter().rfind(|r| r.start_pos <= *o).unwrap().char_shape_id).collect();
    let mut last: Option<String> = None;
    for (ch, id) in p.text.chars().zip(ids) {
        let now = look(core, id);
        if let Some(last) = last.filter(|l| *l != now) {
            out += &format!("{{{last}}}");
        }
        out.push(ch);
        last = Some(now);
    }
    out + &format!("{{{}}}", last.unwrap_or_else(|| p.char_shapes.first().map_or_else(String::new, |r| look(core, r.char_shape_id))))
}

fn cells(core: &DocumentCore, t: &rhwp::model::table::Table, out: &mut Vec<String>) {
    let fills = &core.document().doc_info.border_fills;
    out.push(format!("표 {}x{} 너비{} 글자처럼{}", t.row_count, t.col_count, t.common.width, t.common.treat_as_char));
    for c in &t.cells {
        let b = &fills[usize::from(c.border_fill_id) - 1];
        let line: Vec<String> = b.borders.iter().map(|b| format!("{:?}/{}/{:x}", b.line_type, b.width, b.color)).collect();
        let fill = b.fill.solid.as_ref().map(|s| format!("{:06x}", s.background_color));
        let pad = c.apply_inner_margin.then_some((c.padding.left, c.padding.right, c.padding.top, c.padding.bottom));
        out.push(format!(" 칸 {},{} {}x{} 너비{} {:?} 안{pad:?} 바탕{fill:?} 선{}", c.row, c.col, c.row_span, c.col_span, c.width, c.vertical_align, line.join(",")));
        c.paragraphs.iter().for_each(|p| lines(core, p, "  ", out));
    }
}

fn lines(core: &DocumentCore, p: &Paragraph, pad: &str, out: &mut Vec<String>) {
    let mut own = para(core, p);
    // 표만 든 문단의 글자 모양은 보이지 않는다.
    if p.text.is_empty() && p.controls.iter().any(|c| matches!(c, Control::Table(_))) {
        own.truncate(own.find('|').unwrap_or(0));
    }
    out.push(format!("{pad}{own}"));
    for c in &p.controls {
        match c {
            Control::Table(t) => cells(core, t, out),
            Control::Picture(p) => {
                let c = &p.crop;
                let bytes = core.document().bin_data_content.get(usize::from(p.image_attr.bin_data_id).wrapping_sub(1)).map(|b| b.data.load_shared().len());
                out.push(format!(
                    "{pad}그림 {}x{} {:?} 글자처럼{} 자름{:?} 돌림{} 뒤집음{}/{} {:?} {bytes:?}바이트",
                    p.common.width, p.common.height, p.common.text_wrap, p.common.treat_as_char, (c.left, c.top, c.right, c.bottom), p.shape_attr.rotation_angle, p.shape_attr.horz_flip, p.shape_attr.vert_flip, p.common.description
                ));
            }
            _ => {}
        }
    }
}

/// 문서를 통째로 글로: 쪽 수, 문단과 그 기호나 번호, 표와 그림의 모양.
pub fn whole(core: &DocumentCore) -> Vec<String> {
    let mut out = vec![format!("{}쪽", core.page_count())];
    let heads = bitgeul_core::testkit::outline(core);
    for (i, (p, (head, _))) in core.document().sections[0].paragraphs.iter().zip(heads).enumerate() {
        lines(core, p, &format!("{i} {}", head.map_or_else(String::new, |(mark, depth)| format!("[{mark} {depth}] "))), &mut out);
    }
    out
}

pub fn at(para: usize, offset: usize) -> TextPos {
    TextPos { section: 0, para: para as u32, offset: offset as u32, cell: vec![] }
}

/// 표 문단 `para`의 칸 `cell`, 그 칸의 `inner`번 문단.
pub fn cell(para: usize, cell: usize, inner: usize, offset: usize) -> TextPos {
    TextPos { cell: vec![CellStep { control: 0, cell: cell as u32, para: inner as u32 }], ..at(para, offset) }
}

/// 본문 문단마다 글자 수.
pub fn lens(e: &mut DocEngine) -> Vec<usize> {
    e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.chars().count()).collect()
}

/// 쪽마다 줄의 (세로 자리, 글).
pub fn rows(e: &mut DocEngine) -> Vec<Vec<(f64, String)>> {
    let page = |svg: &String| {
        let mut out: Vec<(f64, String)> = Vec::new();
        for part in svg.split("<text ").skip(1) {
            let y = part.split(" y=\"").nth(1).and_then(|r| r.split('"').next()).and_then(|y| y.parse().ok());
            // 장평이 있는 글자는 옮긴 자리로 적힌다.
            let moved = || part.split_once("translate(").and_then(|r| r.1.split(')').next()?.split([',', ' ']).filter(|v| !v.is_empty()).nth(1)?.parse().ok());
            let y = y.or_else(moved).unwrap_or(f64::NAN);
            let text = part.split('>').nth(1).and_then(|r| r.split('<').next()).unwrap_or("").to_owned();
            match out.last_mut() {
                Some((at, line)) if *at == y => line.push_str(&text),
                _ => out.push((y, text)),
            }
        }
        out
    };
    svgs(e).iter().map(page).collect()
}

/// 두 화면의 쪽과 줄이 다르면 그 까닭. 자리는 1픽셀까지 같은 것으로 본다: 칸을 고친 표에는 고치기 전에 잰 높이가 적혀 있어 뒤의 줄 하나가
/// 그 안에서 어긋날 수 있다.
pub fn moved(now: &[Vec<(f64, String)>], then: &[Vec<(f64, String)>]) -> Option<String> {
    if now.len() != then.len() {
        return Some(format!("쪽 수: 화면 {} 저장본 {}", now.len(), then.len()));
    }
    let same = |a: &(f64, String), b: &(f64, String)| a.1 == b.1 && (a.0 - b.0).abs() < 1.0;
    let page = now.iter().zip(then).position(|(a, b)| a.len() != b.len() || !a.iter().zip(b).all(|(a, b)| same(a, b)))?;
    let off = now[page].iter().zip(&then[page]).find(|(a, b)| !same(a, b));
    Some(format!("{page}쪽 줄: 화면 {}줄 저장본 {}줄, 처음 다른 줄 {off:?}", now[page].len(), then[page].len()))
}

pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}
