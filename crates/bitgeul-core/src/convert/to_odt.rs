//! 글의 흐름(`flow`)을 odt로 적는다.
//!
//! 글자와 문단의 모양, 표(합친 칸, 테두리, 배경), 그림, 글상자, 각주, 링크, 머리말과 꼬리말, 쪽 크기와 여백을 옮긴다. 모양은 쓰인 것마다
//! 자동 스타일 하나로 적는다. 줄 간격은 글자 크기의 몇 %인지로 정하는 한글과 달리 odt는 글꼴 높이의 %라, 가장 큰 글자에서 잰 길이로 적고
//! 더 높은 것(그림)이 있으면 늘어나게 한다(`style:line-height-at-least`).
//!
//! 구역의 첫 쪽에서만 감추는 머리말, 꼬리말, 쪽 번호는 첫 쪽만의 마스터(`First1`)로, 구역이 새로 시작하는 쪽 번호는 첫 문단의
//! `style:page-number`로 적는다. 구역 가운데에서 바뀌는 것은 적을 자리가 없어 센다.
//!
//! 번호와 글머리표는 그려지던 글자로 적는다. `가.`나 `①` 같은 번호를 odt의 목록으로 옮기면 프로그램마다 다르게 보인다.
//! 원문에서 읽은 글은 모두 [`esc`]를 거친다.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::sync::Arc;

use rhwp::model::header_footer::HeaderFooterApply;
use rhwp::model::shape::{CommonObjAttr, DrawingObjAttr, HorzAlign, HorzRelTo, TextWrap, VertAlign, VertRelTo};
use rhwp::model::style::{border_width_mm_str, Alignment, BorderLine, BorderLineType, FillType, LineSpacingType, UnderlineType};
use rhwp::model::table::{Cell, VerticalAlign};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use super::flow::{Block, Boxed, Flow, Grid, Head, Hide, Openings, Para, Pic, Run, Section, What};
use super::{About, Picture};
use crate::odt::read::{CONTENT_XML, MANIFEST_XML, MIMETYPE, ODT_MIME};
use crate::protocol::{ConvertNote, ConvertThing, ErrorCode};

const XML_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const NS: &str = concat!(
    " xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"",
    " xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\"",
    " xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\"",
    " xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\"",
    " xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\"",
    " xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\"",
    " xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\"",
    " xmlns:xlink=\"http://www.w3.org/1999/xlink\"",
    " office:version=\"1.3\"",
);

pub(super) struct Made {
    pub bytes: Vec<u8>,
    pub notes: Vec<ConvertNote>,
    /// 적은 문단의 글(빈 문단 빼고, 적은 차례). 다시 읽은 것과 견준다.
    pub texts: Vec<String>,
}

/// 같은 모양에 이름 하나를 준다.
#[derive(Default)]
struct Styles {
    names: BTreeMap<String, String>,
    xml: String,
}

impl Styles {
    /// `body`는 `<style:style style:name="…"` 뒤에 올 글 전부다.
    fn name(&mut self, prefix: &str, body: String) -> String {
        if let Some(n) = self.names.get(&body) {
            return n.clone();
        }
        let name = format!("{prefix}{}", self.names.len() + 1);
        let _ = write!(self.xml, "<style:style style:name=\"{name}\"{body}");
        self.names.insert(body, name.clone());
        name
    }
}

struct Writer<'a> {
    flow: &'a Flow<'a>,
    body: i32,
    styles: Styles,
    pictures: Vec<Picture>,
    seen: BTreeMap<u16, usize>,
    left: BTreeMap<ConvertThing, u32>,
    flat: BTreeMap<ConvertThing, u32>,
    texts: Vec<String>,
    tables: usize,
    frames: usize,
    notes: usize,
    /// 지금 적는 곳에 쓸 수 있는 너비(HU).
    room: i64,
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\u{FFFE}' | '\u{FFFF}' => out.push('\u{FFFD}'),
            c if c.is_control() && !matches!(c, '\t' | '\n') => {}
            c => out.push(c),
        }
    }
    out
}

/// HU를 mm로.
fn mm(hu: i64) -> String {
    format!("{:.2}mm", hu as f64 * 25.4 / 7200.0)
}

/// rhwp의 색(파랑이 위)을 `#rrggbb`로. 색 없음이면 `None`.
fn color(c: u32) -> Option<String> {
    (c >> 24 == 0).then(|| format!("#{:02x}{:02x}{:02x}", c & 0xFF, c >> 8 & 0xFF, c >> 16 & 0xFF))
}

fn line(b: &BorderLine) -> String {
    let kind = match b.line_type {
        BorderLineType::None => return "none".into(),
        BorderLineType::Solid => "solid",
        BorderLineType::Dash | BorderLineType::LongDash | BorderLineType::DashDot | BorderLineType::DashDotDot => "dashed",
        BorderLineType::Dot | BorderLineType::Circle => "dotted",
        _ => "double",
    };
    format!("{}mm {kind} {}", border_width_mm_str(b.width), color(b.color).unwrap_or_else(|| "#000000".into()))
}

/// 구역의 쪽에 놓이는 것. 머리말과 꼬리말은 (홀수 쪽, 짝수 쪽)이다.
#[derive(Default, Clone, Copy)]
struct Sheet<'a> {
    heads: [Option<&'a [Block<'a>]>; 2],
    feet: [Option<&'a [Block<'a>]>; 2],
    number: Option<&'a (u8, String)>,
}

impl<'a> Sheet<'a> {
    /// 앞 구역의 것(`self`)에서 이 구역이 다시 정한 것만 바꾼다.
    fn next(mut self, s: &'a Section<'a>) -> Sheet<'a> {
        for (slots, parts) in [(&mut self.heads, &s.heads), (&mut self.feet, &s.feet)] {
            let of = |want| parts.iter().rev().find(|x| x.0 == want).map(|x| x.1.as_slice());
            for (slot, side) in slots.iter_mut().zip([HeaderFooterApply::Odd, HeaderFooterApply::Even]) {
                *slot = of(side).or_else(|| of(HeaderFooterApply::Both)).or(*slot);
            }
        }
        self.number = s.number.as_ref().or(self.number);
        self
    }

    fn number(&self) -> Option<&'a (u8, String)> {
        self.number.filter(|n| (1..=10).contains(&n.0))
    }

    /// `hide`가 정말로 감추는 것이 있는가.
    fn hides(&self, hide: Hide) -> bool {
        let any = |x: &[Option<&[Block]>; 2]| x.iter().any(Option::is_some);
        hide.head && any(&self.heads) || hide.foot && any(&self.feet) || hide.number && self.number().is_some()
    }

    fn without(mut self, hide: Hide) -> Sheet<'a> {
        if hide.head {
            self.heads = [None; 2];
        }
        if hide.foot {
            self.feet = [None; 2];
        }
        if hide.number {
            self.number = None;
        }
        self
    }
}

/// 구역의 첫 문단이나 표가 정하는 것.
struct First {
    master: String,
    number: Option<u32>,
}

impl First {
    /// (스타일의 속성, 문단이나 표 모양의 속성).
    fn attrs(first: Option<First>) -> (String, String) {
        let Some(f) = first else { return (String::new(), String::new()) };
        (format!(" style:master-page-name=\"{}\"", f.master), f.number.map_or(String::new(), |n| format!(" style:page-number=\"{n}\"")))
    }
}

pub(super) fn write(flow: &Flow, openings: &Openings, about: &About) -> Result<Made, ErrorCode> {
    let mut w = Writer {
        flow,
        body: flow.body_size(),
        styles: Styles::default(),
        pictures: Vec::new(),
        seen: BTreeMap::new(),
        left: flow.left.clone(),
        flat: flow.flat.clone(),
        texts: Vec::new(),
        tables: 0,
        frames: 0,
        notes: 0,
        room: 0,
    };
    let mut text = String::new();
    let mut pages = String::new();
    let mut masters = String::new();
    let mut head_styles = Styles::default();
    let mut sheets: Vec<Sheet> = Vec::new();
    for (i, s) in flow.sections.iter().enumerate() {
        let sheet = sheets.last().copied().unwrap_or_default().next(s);
        sheets.push(sheet);
        let opening = openings.first.get(i).copied().unwrap_or_default();
        let own = sheet.hides(opening.hide);
        let p = s.page;
        w.room = (i64::from(p.width) - i64::from(p.margin_left) - i64::from(p.margin_right)).max(1000);
        // 머리말의 글은 따로 있는 styles.xml에 들어 스타일도 그 안에 있어야 한다. 읽는 글의 차례에는 넣지 않는다.
        std::mem::swap(&mut w.styles, &mut head_styles);
        let said = w.texts.len();
        w.page(i, s, &sheet, &mut pages);
        if own {
            w.master(&format!("First{}", i + 1), Some(&master(i)), i, &sheet, opening.hide, &mut masters);
        }
        w.master(&master(i), None, i, &sheet, Hide::default(), &mut masters);
        w.texts.truncate(said);
        std::mem::swap(&mut w.styles, &mut head_styles);
        let first = First { master: if own { format!("First{}", i + 1) } else { master(i) }, number: opening.number };
        w.blocks(&s.blocks, Some(first), &mut text);
        // 쪽 하나에 마스터는 하나라, 구역 가운데에서 바뀌는 머리말은 마지막 것만 남는다.
        for parts in [&s.heads, &s.feet] {
            let again = parts.iter().enumerate().filter(|(k, x)| parts[k + 1..].iter().any(|y| y.0 == x.0)).count() as u32;
            *w.left.entry(ConvertThing::HeadFoot).or_default() += again;
        }
        if s.columns > 1 {
            *w.left.entry(ConvertThing::Columns).or_default() += 1;
        }
    }
    if text.is_empty() {
        text.push_str("<text:p text:style-name=\"Standard\"/>");
    }
    let hidden = openings.hidden.iter().filter(|(i, hide)| sheets.get(*i).is_some_and(|s| s.hides(*hide))).count() as u32;
    // 번호가 어디에도 보이지 않으면 새 번호도 보이지 않던 것이다.
    let shown = |b: &[Block]| b.iter().any(|b| matches!(b, Block::Para(p) if p.runs.iter().any(|r| matches!(r.what, What::PageNumber))));
    let numbered = sheets.iter().any(|s| s.number().is_some() || s.heads.iter().chain(&s.feet).flatten().any(|b| shown(b)));
    *w.left.entry(ConvertThing::PageMark).or_default() += hidden + if numbered { openings.jumps } else { 0 };
    let mut notes: Vec<ConvertNote> = w.left.iter().filter(|x| *x.1 > 0 && *x.0 != ConvertThing::Columns).map(|(what, count)| ConvertNote::Lost { what: *what, count: *count }).collect();
    notes.extend(w.flat.iter().filter(|x| *x.1 > 0).map(|(what, count)| ConvertNote::Flat { what: *what, count: *count }));
    if flow.reshaped > 0 {
        notes.push(ConvertNote::Moved { what: ConvertThing::Picture, count: flow.reshaped });
    }
    if w.left.contains_key(&ConvertThing::Columns) {
        notes.push(ConvertNote::Dropped { what: ConvertThing::Columns });
    }
    let bytes = w.zip(&text, &head_styles.xml, &pages, &masters, about).ok_or(ErrorCode::ConvertFailed)?;
    Ok(Made { bytes, notes, texts: w.texts })
}

fn master(section: usize) -> String {
    if section == 0 { "Standard".into() } else { format!("Section{}", section + 1) }
}

impl Writer<'_> {
    fn blocks(&mut self, blocks: &[Block], mut first: Option<First>, out: &mut String) {
        for b in blocks {
            match b {
                Block::Para(p) => self.para(p, first.take(), out),
                Block::Table(t) => self.table(t, first.take(), out),
            }
        }
    }

    // ───────── 글자와 문단 ─────────

    fn char_props(&self, look: u32) -> String {
        let Some(c) = self.flow.char_shape(look) else { return String::new() };
        let faces = &self.flow.doc.doc_info.font_faces;
        let face = |lang: usize| faces.get(lang).and_then(|l| l.get(usize::from(c.font_ids[lang]))).map(|f| esc(&f.name));
        let mut s = String::new();
        let pt = f64::from(c.base_size) / 100.0 * f64::from(c.relative_sizes[0]) / 100.0;
        let _ = write!(s, " fo:font-size=\"{pt}pt\" style:font-size-asian=\"{pt}pt\"");
        if let Some(f) = face(1) {
            let _ = write!(s, " fo:font-family=\"'{f}'\"");
        }
        if let Some(f) = face(0) {
            let _ = write!(s, " style:font-family-asian=\"'{f}'\"");
        }
        // 문단 스타일의 것을 물려받지 않게, 아닌 것도 적는다.
        let (weight, slant) = (if c.bold { "bold" } else { "normal" }, if c.italic { "italic" } else { "normal" });
        let _ = write!(s, " fo:font-weight=\"{weight}\" style:font-weight-asian=\"{weight}\" fo:font-style=\"{slant}\" style:font-style-asian=\"{slant}\"");
        let _ = write!(s, " fo:color=\"{}\"", color(c.text_color).unwrap_or_else(|| "#000000".into()));
        if c.underline_type != UnderlineType::None {
            let v = color(c.underline_color).unwrap_or_else(|| "font-color".into());
            let _ = write!(s, " style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"{v}\"");
        } else {
            s.push_str(" style:text-underline-style=\"none\"");
        }
        s.push_str(if c.strikethrough { " style:text-line-through-style=\"solid\" style:text-line-through-type=\"single\"" } else { " style:text-line-through-style=\"none\"" });
        let place = if c.superscript { "super 58%" } else if c.subscript { "sub 58%" } else { "0% 100%" };
        let shade = color(c.shade_color).filter(|v| v != "#ffffff").unwrap_or_else(|| "transparent".into());
        let _ = write!(s, " style:text-position=\"{place}\" fo:background-color=\"{shade}\"");
        let _ = write!(s, " style:text-scale=\"{}%\" fo:letter-spacing=\"{:.2}pt\"", c.ratios[0].max(1), pt * f64::from(c.spacings[0]) / 100.0);
        s
    }

    /// 문단 모양. 글자 크기 `size`(1/100pt)로 줄 간격을 길이로 바꾼다.
    fn para_props(&self, p: &Para, size: i32) -> String {
        let info = &self.flow.doc.doc_info;
        let Some(s) = info.para_shapes.get(usize::from(p.of.para_shape_id)) else { return String::new() };
        let mut out = String::new();
        let align = match s.alignment {
            Alignment::Left => "start",
            Alignment::Right => "end",
            Alignment::Center => "center",
            _ => "justify",
        };
        let _ = write!(out, " fo:text-align=\"{align}\"");
        // 문단의 여백은 HU의 두 배로 들어 있다.
        let half = |v: i32| mm(i64::from(v) / 2);
        for (name, v) in [("left", s.margin_left), ("right", s.margin_right), ("top", s.spacing_before), ("bottom", s.spacing_after)] {
            let _ = write!(out, " fo:margin-{name}=\"{}\"", half(v));
        }
        let _ = write!(out, " fo:text-indent=\"{}\"", half(s.indent));
        let pt = |v: f64| format!("{v:.2}pt");
        let natural = f64::from(size) / 100.0;
        let _ = match s.line_spacing_type {
            LineSpacingType::Percent => write!(out, " style:line-height-at-least=\"{}\"", pt(natural * f64::from(s.line_spacing) / 100.0)),
            LineSpacingType::Fixed => write!(out, " fo:line-height=\"{}\"", pt(f64::from(s.line_spacing) / 200.0)),
            LineSpacingType::Minimum => write!(out, " style:line-height-at-least=\"{}\"", pt(f64::from(s.line_spacing) / 200.0)),
            LineSpacingType::SpaceOnly => write!(out, " style:line-height-at-least=\"{}\"", pt(natural + f64::from(s.line_spacing) / 200.0)),
        };
        if let Some(f) = s.border_fill_id.checked_sub(1).and_then(|i| info.border_fills.get(usize::from(i))) {
            for (name, b) in ["left", "right", "top", "bottom"].iter().zip(&f.borders) {
                if b.line_type != BorderLineType::None {
                    let _ = write!(out, " fo:border-{name}=\"{}\"", line(b));
                }
            }
            if let Some(v) = f.fill.solid.as_ref().filter(|_| f.fill.fill_type == FillType::Solid).and_then(|x| color(x.background_color)) {
                let _ = write!(out, " fo:background-color=\"{v}\"");
            }
        }
        if p.breaks {
            out.push_str(" fo:break-before=\"page\"");
        }
        out
    }

    fn para(&mut self, p: &Para, first: Option<First>, out: &mut String) {
        let size_of = |look: u32| self.flow.char_shape(look).map_or(1000, |c| c.base_size);
        let plain_look = p.of.char_shapes.last().map_or(0, |r| r.char_shape_id);
        let size = p.runs.iter().filter(|r| matches!(r.what, What::Text(_))).map(|r| size_of(r.look)).max().unwrap_or_else(|| size_of(plain_look));
        let level = p.heading(self.flow, self.body);
        // 쪽 모양을 새로 정하는 문단은 그것으로 쪽이 나뉜다.
        let props = self.para_props(p, size);
        let props = if first.is_some() { props.replace(" fo:break-before=\"page\"", "") } else { props };
        let (page, start) = First::attrs(first);
        // 빈 문단의 높이는 문단 스타일의 글자 크기가 정한다.
        let look = p.runs.iter().find(|r| matches!(r.what, What::Text(_))).map_or(plain_look, |r| r.look);
        let parent = level.map_or("Standard".into(), |n| format!("Heading_20_{n}"));
        let body = format!(
            " style:family=\"paragraph\" style:parent-style-name=\"{parent}\"{page}><style:paragraph-properties{props}{start}/><style:text-properties{}/></style:style>",
            self.char_props(look)
        );
        let name = self.styles.name("P", body);
        let at = self.texts.len();
        self.texts.push(String::new());
        let mut said = String::new();
        let mut inner = String::new();
        let head = match &p.head {
            Head::None => String::new(),
            _ if p.runs.is_empty() => String::new(),
            Head::Bullet(c) => format!("{c} "),
            Head::Number(n) => format!("{} ", n.trim()),
        };
        if !head.is_empty() {
            *self.flat.entry(ConvertThing::Listing).or_default() += 1;
            self.text(&head, look, None, look, &mut inner);
            said.push_str(&head);
        }
        let mut names = p.names.iter().peekable();
        for (i, r) in p.runs.iter().enumerate() {
            while let Some((_, name)) = names.next_if(|n| n.0 <= i) {
                bookmark(name, &mut inner);
            }
            self.run(r, look, &mut inner, &mut said);
        }
        names.for_each(|(_, name)| bookmark(name, &mut inner));
        // 글상자와 각주의 글은 이 문단 글에 넣지 않는다(다시 읽을 때도 그렇다).
        self.texts[at] = said;
        match level {
            Some(n) => {
                let _ = write!(out, "<text:h text:style-name=\"{name}\" text:outline-level=\"{n}\">{inner}</text:h>");
            }
            None => {
                let _ = write!(out, "<text:p text:style-name=\"{name}\">{inner}</text:p>");
            }
        }
    }

    fn text(&mut self, t: &str, look: u32, link: Option<&str>, base: u32, out: &mut String) {
        let mut body = String::new();
        // odt는 이어진 빈칸과 글 앞의 빈칸을 하나로 줄이므로 따로 적는다.
        let mut blank = 0;
        let flush = |n: &mut usize, body: &mut String| {
            if *n > 0 {
                let _ = write!(body, "<text:s text:c=\"{n}\"/>");
            }
            *n = 0;
        };
        let mut before = None;
        for c in t.chars() {
            if c == ' ' && before.is_none_or(|b| b == ' ' || b == '\n' || b == '\t') {
                blank += 1;
            } else {
                flush(&mut blank, &mut body);
                match c {
                    '\n' => body.push_str("<text:line-break/>"),
                    '\t' => body.push_str("<text:tab/>"),
                    c => body.push_str(&esc(c.encode_utf8(&mut [0; 4]))),
                }
            }
            before = Some(c);
        }
        flush(&mut blank, &mut body);
        if let Some(uri) = link {
            body = format!("<text:a xlink:type=\"simple\" xlink:href=\"{}\">{body}</text:a>", esc(uri));
        }
        if look == base && link.is_none() {
            out.push_str(&body);
            return;
        }
        let style = self.styles.name("T", format!(" style:family=\"text\"><style:text-properties{}/></style:style>", self.char_props(look)));
        let _ = write!(out, "<text:span text:style-name=\"{style}\">{body}</text:span>");
    }

    fn run(&mut self, r: &Run, base: u32, out: &mut String, said: &mut String) {
        match &r.what {
            What::Text(t) => {
                let gone = |uri: &&str| uri.strip_prefix('#').is_some_and(|name| !self.flow.names.contains(name));
                self.text(t, r.look, r.link.as_deref().filter(|uri| !gone(uri)), base, out);
                said.push_str(t);
            }
            What::Note(k) => {
                self.notes += 1;
                let flow = self.flow;
                let n = &flow.notes[*k];
                let (class, id) = (if n.end { "endnote" } else { "footnote" }, self.notes);
                let mut body = String::new();
                let said = self.texts.len();
                self.blocks(&n.blocks, None, &mut body);
                self.texts.truncate(said);
                let _ = write!(out, "<text:note text:id=\"ftn{id}\" text:note-class=\"{class}\"><text:note-citation>{id}</text:note-citation><text:note-body>{body}</text:note-body></text:note>");
            }
            What::Equation(script) => {
                *self.flat.entry(ConvertThing::Equation).or_default() += 1;
                let t: String = script.split_whitespace().collect::<Vec<_>>().join(" ");
                self.text(&t, r.look, None, base, out);
                said.push_str(&t);
            }
            What::PageNumber => out.push_str("<text:page-number text:select-page=\"current\"/>"),
            What::PageCount => out.push_str("<text:page-count/>"),
            What::Picture(p) => self.picture(p, out),
            What::Box(b) => self.text_box(b, out),
        }
    }

    // ───────── 그림과 글상자 ─────────

    /// 개체의 놓임: (`draw:frame`의 속성, 그림 스타일의 속성).
    fn place(&self, c: &CommonObjAttr) -> (String, String) {
        if c.treat_as_char {
            return (" text:anchor-type=\"as-char\"".into(), " style:vertical-pos=\"top\" style:vertical-rel=\"baseline\"".into());
        }
        let (rel, wide) = match c.horz_rel_to {
            HorzRelTo::Paper => ("page", false),
            HorzRelTo::Page => ("page-content", true),
            HorzRelTo::Column | HorzRelTo::Para => ("paragraph", true),
        };
        let side = match c.horz_align {
            HorzAlign::Center => "center",
            HorzAlign::Right | HorzAlign::Outside => "right",
            _ => "from-left",
        };
        let vert = match c.vert_rel_to {
            VertRelTo::Paper => "page",
            VertRelTo::Page => "page-content",
            VertRelTo::Para => "paragraph",
        };
        let stand = match c.vert_align {
            VertAlign::Center => "middle",
            VertAlign::Bottom | VertAlign::Outside => "bottom",
            _ => "from-top",
        };
        let wrap = match c.text_wrap {
            TextWrap::TopAndBottom => "none\" style:number-wrapped-paragraphs=\"no-limit",
            TextWrap::BehindText => "run-through\" style:run-through=\"background",
            TextWrap::InFrontOfText => "run-through\" style:run-through=\"foreground",
            _ => "parallel\" style:number-wrapped-paragraphs=\"no-limit",
        };
        let mut at = String::from(" text:anchor-type=\"paragraph\"");
        // 음수는 32비트로 돌아 들어 있다.
        let (x, y) = (i64::from(c.horizontal_offset as i32), i64::from(c.vertical_offset as i32));
        let x = if wide { x.min(self.room) } else { x };
        let _ = write!(at, " svg:x=\"{}\" svg:y=\"{}\"", mm(x), mm(y));
        let m = &c.margin;
        let edge = [("left", m.left), ("right", m.right), ("top", m.top), ("bottom", m.bottom)];
        let mut style = format!(" style:horizontal-pos=\"{side}\" style:horizontal-rel=\"{rel}\" style:vertical-pos=\"{stand}\" style:vertical-rel=\"{vert}\" style:wrap=\"{wrap}\"");
        for (name, v) in edge {
            let _ = write!(style, " fo:margin-{name}=\"{}\"", mm(i64::from(v)));
        }
        (at, style)
    }

    fn picture(&mut self, p: &Pic, out: &mut String) {
        let id = p.of.image_attr.bin_data_id;
        let k = match self.seen.get(&id) {
            Some(k) => *k,
            None => {
                let Some(pic) = Picture::of(self.flow.doc, id) else {
                    *self.left.entry(ConvertThing::Picture).or_default() += 1;
                    return;
                };
                self.pictures.push(pic);
                self.seen.insert(id, self.pictures.len() - 1);
                self.pictures.len() - 1
            }
        };
        self.frames += 1;
        let (at, style) = self.place(p.place);
        let style = self.styles.name("G", format!(" style:family=\"graphic\" style:parent-style-name=\"Graphics\"><style:graphic-properties{style}/></style:style>"));
        let (w, h) = (mm(i64::from(p.place.width)), mm(i64::from(p.place.height)));
        let name = picture_name(k, &self.pictures[k]);
        let _ = write!(
            out,
            "<draw:frame draw:style-name=\"{style}\" draw:name=\"Picture{}\"{at} svg:width=\"{w}\" svg:height=\"{h}\"><draw:image xlink:href=\"{name}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/><svg:desc>{}</svg:desc></draw:frame>",
            self.frames,
            esc(p.place.description.lines().next().unwrap_or(""))
        );
    }

    fn box_look(&self, d: &DrawingObjAttr) -> String {
        let mut s = String::new();
        // 선의 종류는 아래 6비트다. 0은 선 없음.
        let kind = d.border_line.attr & 0x3F;
        if kind > 0 && d.border_line.width > 0 {
            let v = color(d.border_line.color).unwrap_or_else(|| "#000000".into());
            let how = match kind { 1 => "solid", 3 => "dotted", 8.. => "double", _ => "dashed" };
            let _ = write!(s, " fo:border=\"{} {how} {v}\"", mm(i64::from(d.border_line.width)));
        } else {
            s.push_str(" fo:border=\"none\"");
        }
        if let Some(v) = d.fill.solid.as_ref().filter(|_| d.fill.fill_type == FillType::Solid).and_then(|x| color(x.background_color)) {
            let _ = write!(s, " fo:background-color=\"{v}\"");
        }
        if let Some(t) = &d.text_box {
            for (name, v) in [("left", t.margin_left), ("right", t.margin_right), ("top", t.margin_top), ("bottom", t.margin_bottom)] {
                let _ = write!(s, " fo:padding-{name}=\"{}\"", mm(i64::from(v)));
            }
            let v = match t.vertical_align { VerticalAlign::Top => "top", VerticalAlign::Center => "middle", VerticalAlign::Bottom => "bottom" };
            let _ = write!(s, " draw:textarea-vertical-align=\"{v}\"");
        }
        s
    }

    fn text_box(&mut self, b: &Boxed, out: &mut String) {
        self.frames += 1;
        let n = self.frames;
        let (at, style) = self.place(b.place);
        let look = self.box_look(b.draw);
        let style = self.styles.name("G", format!(" style:family=\"graphic\" style:parent-style-name=\"Frame\"><style:graphic-properties{style}{look}/></style:style>"));
        let was = std::mem::replace(&mut self.room, i64::from(b.place.width));
        let mut body = String::new();
        let said = self.texts.len();
        self.blocks(&b.blocks, None, &mut body);
        self.texts.truncate(said);
        self.room = was;
        let (w, h) = (mm(i64::from(b.place.width)), mm(i64::from(b.place.height)));
        let _ = write!(
            out,
            "<draw:frame draw:style-name=\"{style}\" draw:name=\"Frame{n}\"{at} svg:width=\"{w}\"><draw:text-box fo:min-height=\"{h}\">{body}</draw:text-box></draw:frame>"
        );
    }

    // ───────── 표 ─────────

    fn cell_style(&mut self, c: &Cell, t: &Grid) -> String {
        let info = &self.flow.doc.doc_info;
        let mut s = String::new();
        let v = match c.vertical_align { VerticalAlign::Top => "top", VerticalAlign::Center => "middle", VerticalAlign::Bottom => "bottom" };
        let _ = write!(s, " style:vertical-align=\"{v}\"");
        let pad = if c.apply_inner_margin { &c.padding } else { &t.of.padding };
        for (name, v) in [("left", pad.left), ("right", pad.right), ("top", pad.top), ("bottom", pad.bottom)] {
            let _ = write!(s, " fo:padding-{name}=\"{}\"", mm(i64::from(v.max(0))));
        }
        if let Some(f) = c.border_fill_id.checked_sub(1).and_then(|i| info.border_fills.get(usize::from(i))) {
            for (name, b) in ["left", "right", "top", "bottom"].iter().zip(&f.borders) {
                let _ = write!(s, " fo:border-{name}=\"{}\"", line(b));
            }
            if let Some(v) = f.fill.solid.as_ref().filter(|_| f.fill.fill_type == FillType::Solid).and_then(|x| color(x.background_color)) {
                let _ = write!(s, " fo:background-color=\"{v}\"");
            }
        }
        self.styles.name("C", format!(" style:family=\"table-cell\"><style:table-cell-properties{s}/></style:style>"))
    }

    fn table(&mut self, t: &Grid, first: Option<First>, out: &mut String) {
        let (rows, cols) = (usize::from(t.of.row_count), usize::from(t.of.col_count));
        if rows == 0 || cols == 0 {
            return;
        }
        self.tables += 1;
        let n = self.tables;
        let widths = widths(t, cols);
        let total: i64 = widths.iter().sum();
        let align = match t.of.common.horz_align { HorzAlign::Center => "center", HorzAlign::Right => "right", _ => "left" };
        let (page, start) = First::attrs(first);
        let style = self.styles.name(
            "B",
            format!(
                " style:family=\"table\"{page}><style:table-properties{start} style:width=\"{}\" table:align=\"{align}\" fo:margin-top=\"{}\" fo:margin-bottom=\"{}\" table:border-model=\"collapsing\"/></style:style>",
                mm(total),
                mm(i64::from(t.of.outer_margin_top)),
                mm(i64::from(t.of.outer_margin_bottom))
            ),
        );
        let _ = write!(out, "<table:table table:name=\"Table{n}\" table:style-name=\"{style}\">");
        for w in &widths {
            let s = self.styles.name("W", format!(" style:family=\"table-column\"><style:table-column-properties style:column-width=\"{}\"/></style:style>", mm(*w)));
            let _ = write!(out, "<table:table-column table:style-name=\"{s}\"/>");
        }
        // 자리마다 그 칸(시작하는 자리면 참).
        let mut at: Vec<Vec<Option<(usize, bool)>>> = vec![vec![None; cols]; rows];
        for (k, c) in t.of.cells.iter().enumerate() {
            let (top, left) = (usize::from(c.row), usize::from(c.col));
            for (r, line) in at.iter_mut().enumerate().skip(top).take(usize::from(c.row_span.max(1))) {
                for (q, slot) in line.iter_mut().enumerate().skip(left).take(usize::from(c.col_span.max(1))) {
                    *slot = Some((k, (r, q) == (top, left)));
                }
            }
        }
        let head = t.of.repeat_header && t.of.cells.iter().any(|c| c.is_header && c.row == 0) && rows > 1;
        for (r, line) in at.iter().enumerate() {
            let tall = t.of.cells.iter().filter(|c| usize::from(c.row) == r && c.row_span <= 1).map(|c| i64::from(c.height)).max().unwrap_or(0);
            let s = self.styles.name("R", format!(" style:family=\"table-row\"><style:table-row-properties style:min-row-height=\"{}\" fo:keep-together=\"auto\"/></style:style>", mm(tall)));
            if head && r == 0 {
                out.push_str("<table:table-header-rows>");
            }
            let _ = write!(out, "<table:table-row table:style-name=\"{s}\">");
            for q in line {
                match q {
                    Some((k, true)) => {
                        let c = &t.of.cells[*k];
                        let s = self.cell_style(c, t);
                        let _ = write!(out, "<table:table-cell table:style-name=\"{s}\" office:value-type=\"string\"");
                        if c.col_span > 1 {
                            let _ = write!(out, " table:number-columns-spanned=\"{}\"", c.col_span);
                        }
                        if c.row_span > 1 {
                            let _ = write!(out, " table:number-rows-spanned=\"{}\"", c.row_span);
                        }
                        out.push('>');
                        let was = std::mem::replace(&mut self.room, i64::from(c.width));
                        let from = out.len();
                        self.blocks(&t.cells[*k], None, out);
                        if out.len() == from {
                            out.push_str("<text:p/>");
                        }
                        self.room = was;
                        out.push_str("</table:table-cell>");
                    }
                    Some(_) => out.push_str("<table:covered-table-cell/>"),
                    None => out.push_str("<table:table-cell><text:p/></table:table-cell>"),
                }
            }
            out.push_str("</table:table-row>");
            if head && r == 0 {
                out.push_str("</table:table-header-rows>");
            }
        }
        out.push_str("</table:table>");
    }

    // ───────── 쪽 ─────────

    /// 구역 하나의 쪽 모양.
    fn page(&mut self, i: usize, s: &Section, sheet: &Sheet, pages: &mut String) {
        let p = s.page;
        let at_top = sheet.number().map(|n| at_top(n.0));
        let has_head = sheet.heads.iter().any(Option::is_some) || at_top == Some(true);
        let has_foot = sheet.feet.iter().any(Option::is_some) || at_top == Some(false);
        // 한글의 본문은 위 여백과 머리말 여백을 더한 자리에서 시작한다.
        let edge = |outer: u32, inner: u32, has: bool| if has { i64::from(outer) } else { i64::from(outer) + i64::from(inner) };
        let (w, h) = (p.width.min(p.height), p.width.max(p.height));
        let (w, h, way) = if p.landscape { (h, w, "landscape") } else { (p.width, p.height, "portrait") };
        let area = |tag: &str, tall: u32, has: bool| {
            if has {
                format!("<style:{tag}-style><style:header-footer-properties fo:min-height=\"{}\" fo:margin-left=\"0mm\" fo:margin-right=\"0mm\"/></style:{tag}-style>", mm(i64::from(tall)))
            } else {
                String::new()
            }
        };
        let _ = write!(
            pages,
            "<style:page-layout style:name=\"Page{}\"><style:page-layout-properties fo:page-width=\"{}\" fo:page-height=\"{}\" style:print-orientation=\"{way}\" fo:margin-top=\"{}\" fo:margin-bottom=\"{}\" fo:margin-left=\"{}\" fo:margin-right=\"{}\"/>{}{}</style:page-layout>",
            i + 1,
            mm(i64::from(w)),
            mm(i64::from(h)),
            mm(edge(p.margin_top, p.margin_header, has_head)),
            mm(edge(p.margin_bottom, p.margin_footer, has_foot)),
            mm(i64::from(p.margin_left) + i64::from(p.margin_gutter)),
            mm(i64::from(p.margin_right)),
            area("header", p.margin_header, has_head),
            area("footer", p.margin_footer, has_foot)
        );
    }

    /// 마스터 쪽 하나: 구역 `i`의 쪽 모양에 머리말과 꼬리말. `next`가 있으면 한 쪽만 쓰고 그것으로 넘어간다.
    fn master(&mut self, name: &str, next: Option<&str>, i: usize, sheet: &Sheet, hide: Hide, masters: &mut String) {
        let next = next.map_or(String::new(), |n| format!(" style:next-style-name=\"{n}\""));
        let _ = write!(masters, "<style:master-page style:name=\"{name}\" style:page-layout-name=\"Page{}\"{next}>", i + 1);
        let left = sheet.without(hide);
        for (tag, all, sides, top) in [("header", &sheet.heads, left.heads, true), ("footer", &sheet.feet, left.feet, false)] {
            let here = |s: &Sheet| s.number().is_some_and(|n| at_top(n.0) == top);
            if all.iter().all(Option::is_none) && !here(sheet) {
                continue;
            }
            let number = left.number().filter(|_| here(&left));
            // 짝수 쪽의 것이 다를 때만 따로 적는다.
            let twice = all[0].map(<[_]>::as_ptr) != all[1].map(<[_]>::as_ptr);
            for (tail, blocks) in ["", "-left"].iter().zip(sides).take(1 + usize::from(twice)) {
                let mut body = String::new();
                if let Some(b) = blocks {
                    self.blocks(b, None, &mut body);
                }
                if let Some((at, dash)) = number {
                    let side = match at { 1 | 4 => "start", 3 | 6 => "end", _ => "center" };
                    let style = self.styles.name("N", format!(" style:family=\"paragraph\" style:parent-style-name=\"Standard\"><style:paragraph-properties fo:text-align=\"{side}\"/></style:style>"));
                    let dash = esc(dash);
                    let gap = if dash.is_empty() { "" } else { " " };
                    let _ = write!(body, "<text:p text:style-name=\"{style}\">{dash}{gap}<text:page-number text:select-page=\"current\"/>{gap}{dash}</text:p>");
                }
                // 감춘 쪽도 본문은 같은 자리에서 시작한다.
                if body.is_empty() {
                    body.push_str("<text:p/>");
                }
                let _ = write!(masters, "<style:{tag}{tail}>{body}</style:{tag}{tail}>");
            }
        }
        masters.push_str("</style:master-page>");
    }

    fn zip(&self, text: &str, head_styles: &str, pages: &str, masters: &str, about: &About) -> Option<Vec<u8>> {
        let content = format!(
            "{XML_HEAD}<office:document-content{NS}><office:automatic-styles>{}</office:automatic-styles><office:body><office:text>{text}</office:text></office:body></office:document-content>",
            self.styles.xml
        );
        let base = self.flow.doc.doc_info.styles.first().map_or(0, |s| u32::from(s.char_shape_id));
        let headings: String = (1..=6)
            .map(|n| format!("<style:style style:name=\"Heading_20_{n}\" style:display-name=\"Heading {n}\" style:family=\"paragraph\" style:parent-style-name=\"Standard\" style:default-outline-level=\"{n}\"/>"))
            .collect();
        let styles = format!(
            "{XML_HEAD}<office:document-styles{NS}><office:styles>\
             <style:default-style style:family=\"paragraph\"><style:paragraph-properties style:tab-stop-distance=\"14.11mm\"/><style:text-properties{} fo:language=\"en\" fo:country=\"US\" style:language-asian=\"ko\" style:country-asian=\"KR\"/></style:default-style>\
             <style:style style:name=\"Standard\" style:family=\"paragraph\"/>{headings}\
             <style:style style:name=\"Graphics\" style:family=\"graphic\"/>\
             <style:style style:name=\"Frame\" style:family=\"graphic\"/>\
             <text:notes-configuration text:note-class=\"footnote\" style:num-format=\"1\" text:start-value=\"0\" text:footnotes-position=\"page\" text:start-numbering-at=\"document\"/>\
             <text:notes-configuration text:note-class=\"endnote\" style:num-format=\"1\" text:start-value=\"0\"/>\
             </office:styles><office:automatic-styles>{head_styles}{pages}</office:automatic-styles><office:master-styles>{masters}</office:master-styles></office:document-styles>",
            self.char_props(base)
        );
        let meta = format!(
            "{XML_HEAD}<office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" office:version=\"1.3\"><office:meta><meta:generator>Bitgeul</meta:generator>{}</office:meta></office:document-meta>",
            about_xml(about)
        );
        let entry = |path: &str, mime: &str| format!("<manifest:file-entry manifest:full-path=\"{path}\" manifest:media-type=\"{mime}\"/>");
        let mut listed = String::new();
        for (path, mime) in [(CONTENT_XML, "text/xml"), ("styles.xml", "text/xml"), ("meta.xml", "text/xml")] {
            listed.push_str(&entry(path, mime));
        }
        for (k, p) in self.pictures.iter().enumerate() {
            listed.push_str(&entry(&picture_name(k, p), mime_of(&p.ext)));
        }
        let manifest = format!(
            "{XML_HEAD}<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.3\" manifest:media-type=\"{ODT_MIME}\"/>{listed}</manifest:manifest>"
        );
        let mut entries: Vec<(String, Arc<[u8]>)> = vec![
            (MIMETYPE.into(), ODT_MIME.as_bytes().into()),
            (CONTENT_XML.into(), content.into_bytes().into()),
            ("styles.xml".into(), styles.into_bytes().into()),
            ("meta.xml".into(), meta.into_bytes().into()),
        ];
        entries.extend(self.pictures.iter().enumerate().map(|(k, p)| (picture_name(k, p), p.bytes.clone())));
        entries.push((MANIFEST_XML.into(), manifest.into_bytes().into()));
        let mut w = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in entries {
            // `mimetype`은 첫 항목이고 압축하지 않는다(표준이 정한 꼴).
            let method = if name == MIMETYPE { CompressionMethod::Stored } else { CompressionMethod::Deflated };
            let opts = SimpleFileOptions::default().compression_method(method).last_modified_time(DateTime::default());
            w.start_file(name, opts).ok()?;
            w.write_all(&body).ok()?;
        }
        Some(w.finish().ok()?.into_inner())
    }
}

/// 제목과 지은이. 지은이는 처음 쓴 사람과 마지막에 쓴 사람 두 자리에 적는다: LibreOffice는 앞의 것을, 다른 프로그램은 뒤의 것(`dc:creator`)을 보인다.
fn about_xml(about: &About) -> String {
    let mut out = String::new();
    for (tag, value) in [("dc:title", &about.title), ("meta:initial-creator", &about.author), ("dc:creator", &about.author)] {
        if let Some(v) = value {
            let _ = write!(out, "<{tag}>{}</{tag}>", esc(v));
        }
    }
    out
}

fn bookmark(name: &str, out: &mut String) {
    let _ = write!(out, "<text:bookmark text:name=\"{}\"/>", esc(name));
}

/// 쪽 번호 자리(`PageNumberPos.position`)가 쪽의 위인가.
fn at_top(position: u8) -> bool {
    matches!(position, 1..=3 | 7 | 9)
}

fn picture_name(k: usize, p: &Picture) -> String {
    format!("Pictures/picture{}.{}", k + 1, p.ext)
}

fn mime_of(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "wmf" => "image/x-wmf",
        "emf" => "image/x-emf",
        _ => "application/octet-stream",
    }
}

/// 세로줄마다의 너비(HU). 합치지 않은 칸에서 읽고, 없는 줄은 합친 칸의 남은 너비를 나눠 갖는다.
fn widths(t: &Grid, cols: usize) -> Vec<i64> {
    let mut out: Vec<Option<i64>> = vec![None; cols];
    let mut cells: Vec<&Cell> = t.of.cells.iter().collect();
    cells.sort_by_key(|c| c.col_span);
    for c in cells {
        let on = usize::from(c.col)..(usize::from(c.col) + usize::from(c.col_span.max(1))).min(cols);
        let known: i64 = on.clone().filter_map(|i| out[i]).sum();
        let empty: Vec<usize> = on.filter(|i| out[*i].is_none()).collect();
        for i in &empty {
            out[*i] = Some(((i64::from(c.width) - known) / empty.len() as i64).max(200));
        }
    }
    out.into_iter().map(|w| w.unwrap_or(2000)).collect()
}
