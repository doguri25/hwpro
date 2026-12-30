//! 한글 문서를 글의 흐름으로 읽는다: 문단, 표, 그림, 각주. 마크다운과 odt로 적는 두 길(`to_md`, `to_odt`)이 함께 쓴다.
//!
//! 모양은 풀지 않고 문서의 모양 번호로 둔다. 자리를 옮기거나 버린 것은 부르는 쪽이 셀 수 있게 여기서 지우지 않는다: 글로 옮길 수 없는 개체는
//! [`Flow::left`]에 종류마다 센다.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use rhwp::model::control::{AutoNumber, AutoNumberType, Control, FieldType};
use rhwp::model::document::Document;
use rhwp::model::header_footer::HeaderFooterApply;
use rhwp::model::hyperlink::{classify_destination, command_bookmark, command_uri};
use rhwp::model::image::Picture;
use rhwp::model::page::PageDef;
use rhwp::model::paragraph::{ColumnBreakType, Paragraph};
use rhwp::model::shape::{Caption, CaptionDirection, CommonObjAttr, DrawingObjAttr, ShapeObject};
use rhwp::model::style::{CharShape, HeadType};
use rhwp::model::table::Table;
use rhwp::renderer::{format_number, NumberFormat};
use rhwp::DocumentCore;

use crate::engine::crop::{seen_of, shape_of, Seen};
use crate::engine::edit::positions_of;
use crate::protocol::ConvertThing;

/// 표와 글상자를 이보다 깊이 따라가지 않는다.
const MAX_DEPTH: u8 = 24;

pub(super) struct Flow<'a> {
    pub doc: &'a Document,
    pub sections: Vec<Section<'a>>,
    /// 각주와 미주. 글에서는 차례(0부터)로 가리킨다.
    pub notes: Vec<Note<'a>>,
    /// 옮길 자리가 없는 것의 수.
    pub left: BTreeMap<ConvertThing, u32>,
    /// 글은 남지만 하던 일은 하지 않는 것의 수.
    pub flat: BTreeMap<ConvertThing, u32>,
    /// 돌리거나 뒤집은 그림의 수. 바로 선 그림으로 나간다.
    pub turned: u32,
    /// `Para.names`에 있는 책갈피 이름들.
    pub names: BTreeSet<Rc<str>>,
    /// 문서 안으로 가는 링크마다 그 책갈피 이름(`names`에 있는 것만).
    pub inner: Vec<Rc<str>>,
}

pub(super) struct Section<'a> {
    pub page: &'a PageDef,
    pub blocks: Vec<Block<'a>>,
    pub heads: Vec<(HeaderFooterApply, Vec<Block<'a>>)>,
    pub feet: Vec<(HeaderFooterApply, Vec<Block<'a>>)>,
    /// 쪽 번호 자리(`PageNumberPos.position`)와 앞뒤 줄표.
    pub number: Option<(u8, String)>,
    pub columns: u16,
}

pub(super) struct Note<'a> {
    pub end: bool,
    pub blocks: Vec<Block<'a>>,
}

pub(super) enum Block<'a> {
    Para(Para<'a>),
    Table(Grid<'a>),
}

pub(super) struct Para<'a> {
    pub of: &'a Paragraph,
    pub head: Head,
    /// 앞에서 쪽을 나눈다.
    pub breaks: bool,
    pub runs: Vec<Run<'a>>,
    /// 책갈피마다 (그 앞에 놓일 `runs`의 차례, 이름). 이름은 문서에서 하나뿐이다.
    pub names: Vec<(usize, Rc<str>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Head {
    None,
    Bullet(char),
    /// 그려지는 번호 글(`1.`, `가.`).
    Number(String),
}

pub(super) struct Run<'a> {
    pub what: What<'a>,
    /// 글자 모양 번호.
    pub look: u32,
    /// 주소. 책갈피로 가는 링크는 `#이름`이다.
    pub link: Option<Rc<str>>,
}

pub(super) enum What<'a> {
    /// 줄바꿈과 탭도 글자로 들어 있다.
    Text(String),
    Note(usize),
    Picture(Pic<'a>),
    Box(Boxed<'a>),
    Equation(&'a str),
    /// 쪽 번호와 모두 몇 쪽인지. 머리말과 꼬리말에서만 뜻이 있다.
    PageNumber,
    PageCount,
}

pub(super) struct Pic<'a> {
    pub of: &'a Picture,
    pub place: &'a CommonObjAttr,
    /// 자른 그림이면 보이는 네모.
    pub seen: Option<Seen>,
}

pub(super) struct Boxed<'a> {
    pub place: &'a CommonObjAttr,
    pub draw: &'a DrawingObjAttr,
    pub blocks: Vec<Block<'a>>,
}

pub(super) struct Grid<'a> {
    pub of: &'a Table,
    /// `Table.cells`와 같은 차례.
    pub cells: Vec<Vec<Block<'a>>>,
}

/// 구역이 첫 쪽에서만 다르게 하는 것.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Opening {
    /// 앞 쪽에서 이어지지 않는 쪽 번호.
    pub number: Option<u32>,
    pub hide: Hide,
}

/// 한 쪽에서 감추는 것.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Hide {
    pub head: bool,
    pub foot: bool,
    pub number: bool,
}

/// 쪽마다의 번호와 감추기.
#[derive(Debug, Default)]
pub(super) struct Openings {
    /// 구역마다 첫 쪽의 것.
    pub first: Vec<Opening>,
    /// 구역 가운데서 감추는 쪽마다 (구역, 감추는 것).
    pub hidden: Vec<(usize, Hide)>,
    /// 구역 가운데서 번호가 새로 시작하는 쪽의 수.
    pub jumps: u32,
}

/// 새 번호, 감추기, 구역의 시작 번호는 글의 자리로 적혀 있어 어느 쪽의 것인지는 조판이 안다. 그래서 쪽마다 물어 읽는다.
pub(super) fn openings(core: &DocumentCore) -> Openings {
    let sections = &core.document().sections;
    let mut out = Openings { first: vec![Opening::default(); sections.len()], ..Openings::default() };
    let json = |r: Result<String, _>| r.ok().and_then(|s: String| serde_json::from_str::<serde_json::Value>(&s).ok());
    // 앞 쪽의 (구역, 번호).
    let mut last: Option<(usize, u64)> = None;
    for page in 0..core.page_count() {
        let Some(info) = json(core.get_page_info_native(page)) else { continue };
        let (Some(section), Some(number)) = (info["sectionIndex"].as_u64().map(|s| s as usize), info["pageNumber"].as_u64()) else { continue };
        let first = last.is_none_or(|l| l.0 != section);
        let jump = number != last.map_or(1, |l| l.1 + 1);
        last = Some((section, number));
        // 한 쪽에 여럿이면 마지막 것이 정한다.
        let hides = json(core.get_page_hides_on_page_native(page));
        let on = |key: &str| hides.as_ref().and_then(|h| h["hides"].as_array()?.last()?[key].as_bool()).unwrap_or(false);
        let mut hide = Hide { head: on("hideHeader"), foot: on("hideFooter"), number: on("hidePageNum") };
        match (first, out.first.get_mut(section)) {
            (true, Some(opening)) => {
                let def = &sections[section].section_def;
                hide.head |= def.hide_header;
                hide.foot |= def.hide_footer;
                *opening = Opening { number: jump.then_some(number as u32), hide };
            }
            _ => {
                out.jumps += u32::from(jump);
                out.hidden.extend((hide != Hide::default()).then_some((section, hide)));
            }
        }
    }
    out
}

/// 문단 하나를 읽으며 그 뒤에 이을 것을 모은다.
struct Reader<'a> {
    core: &'a DocumentCore,
    doc: &'a Document,
    turned: u32,
    notes: Vec<Note<'a>>,
    left: BTreeMap<ConvertThing, u32>,
    flat: BTreeMap<ConvertThing, u32>,
    names: BTreeSet<Rc<str>>,
    inner: Vec<Rc<str>>,
    page: PageParts<'a>,
}

#[derive(Default)]
struct PageParts<'a> {
    heads: Vec<(HeaderFooterApply, Vec<Block<'a>>)>,
    feet: Vec<(HeaderFooterApply, Vec<Block<'a>>)>,
    number: Option<(u8, String)>,
    columns: u16,
}

pub(super) fn read(core: &DocumentCore) -> Flow<'_> {
    let doc = core.document();
    let mut r = Reader { core, doc, turned: 0, notes: Vec::new(), left: BTreeMap::new(), flat: BTreeMap::new(), names: BTreeSet::new(), inner: Vec::new(), page: PageParts::default() };
    let mut sections = Vec::new();
    for s in &doc.sections {
        let blocks = r.blocks(&s.paragraphs, 0);
        let sheets = s.section_def.master_pages.len() as u32;
        if sheets > 0 {
            *r.left.entry(ConvertThing::MasterPage).or_default() += sheets;
        }
        let PageParts { heads, feet, number, columns } = std::mem::take(&mut r.page);
        sections.push(Section { page: &s.section_def.page_def, blocks, heads, feet, number, columns: columns.max(1) });
    }
    let Reader { notes, left, mut flat, turned, names, mut inner, .. } = r;
    // 책갈피가 없는 링크는 어디로도 가지 않는다.
    let all = inner.len();
    inner.retain(|n| names.contains(n));
    *flat.entry(ConvertThing::Link).or_default() += (all - inner.len()) as u32;
    Flow { doc, sections, notes, left, flat, turned, names, inner }
}

impl<'a> Reader<'a> {
    fn blocks(&mut self, paras: &'a [Paragraph], depth: u8) -> Vec<Block<'a>> {
        let mut out = Vec::new();
        for p in paras {
            self.para(p, depth, &mut out);
        }
        out
    }

    fn lose(&mut self, what: ConvertThing) {
        *self.left.entry(what).or_default() += 1;
    }

    fn flatten(&mut self, what: ConvertThing) {
        *self.flat.entry(what).or_default() += 1;
    }

    fn para(&mut self, p: &'a Paragraph, depth: u8, out: &mut Vec<Block<'a>>) {
        let at = positions_of(p);
        let links = links_of(p);
        self.inner.extend(links.iter().filter_map(|l| l.2.as_deref()?.strip_prefix('#').map(Rc::from)));
        *self.flat.entry(ConvertThing::Link).or_default() += links.iter().filter(|l| l.2.is_none()).count() as u32;
        // 표는 글 사이에 둘 수 없어 문단을 나눈다. 다른 것은 글 사이에 그대로 둔다.
        let mut order: Vec<usize> = (0..p.controls.len()).collect();
        order.sort_by_key(|i| at[*i]);
        let mut now = self.open(p, true);
        let mut last = 0;
        let mut split = false;
        for i in order {
            text(p, &links, last, at[i], &mut now.runs);
            last = last.max(at[i]);
            let look = p.char_shape_id_at(at[i]).unwrap_or(0);
            let what = match &p.controls[i] {
                Control::Table(t) if depth < MAX_DEPTH => {
                    let cells = t.cells.iter().map(|c| self.blocks(&c.paragraphs, depth + 1)).collect();
                    let caption = self.caption(t.caption.as_ref(), depth);
                    let above = t.caption.as_ref().is_some_and(|c| c.direction == CaptionDirection::Top);
                    let breaks = std::mem::take(&mut now.breaks);
                    if !now.runs.is_empty() {
                        now.breaks = breaks;
                        out.push(Block::Para(std::mem::replace(&mut now, self.open(p, false))));
                    } else {
                        now.breaks = breaks;
                    }
                    let grid = Block::Table(Grid { of: t, cells });
                    let (first, second) = if above { (caption, vec![grid]) } else { (vec![grid], caption) };
                    if now.breaks {
                        // 표에는 쪽 나눔을 달 자리가 마땅치 않아 빈 문단이 대신 나눈다.
                        out.push(Block::Para(std::mem::replace(&mut now, self.open(p, false))));
                    }
                    out.extend(first);
                    out.extend(second);
                    split = true;
                    None
                }
                Control::Picture(pic) => {
                    let what = Some(self.pic(pic));
                    self.with_caption(pic.caption.as_ref(), depth, what, look, &mut now, out);
                    None
                }
                Control::Shape(s) => {
                    self.shape(s, depth, look, &mut now, out);
                    None
                }
                Control::Equation(e) => Some(What::Equation(&e.script)),
                Control::Footnote(n) => {
                    let blocks = self.blocks(&n.paragraphs, depth + 1);
                    self.notes.push(Note { end: false, blocks });
                    Some(What::Note(self.notes.len() - 1))
                }
                Control::Endnote(n) => {
                    let blocks = self.blocks(&n.paragraphs, depth + 1);
                    self.notes.push(Note { end: true, blocks });
                    Some(What::Note(self.notes.len() - 1))
                }
                Control::Header(h) => {
                    let blocks = self.blocks(&h.paragraphs, depth + 1);
                    self.page.heads.push((h.apply_to, blocks));
                    None
                }
                Control::Footer(h) => {
                    let blocks = self.blocks(&h.paragraphs, depth + 1);
                    self.page.feet.push((h.apply_to, blocks));
                    None
                }
                Control::PageNumberPos(n) => {
                    let dash = if n.dash_char == '\0' { String::new() } else { n.dash_char.to_string() };
                    self.page.number = Some((n.position, dash));
                    None
                }
                Control::ColumnDef(c) => {
                    self.page.columns = self.page.columns.max(c.column_count);
                    None
                }
                Control::AutoNumber(n) => auto_number(n),
                Control::Ruby(r) => {
                    self.flatten(ConvertThing::Ruby);
                    Some(What::Text(format!("{}({})", r.main_text, r.ruby_text)))
                }
                Control::CharOverlap(c) => {
                    self.flatten(ConvertThing::Ruby);
                    Some(What::Text(c.chars.iter().collect()))
                }
                Control::Hyperlink(h) => Some(What::Text(h.text.clone())),
                Control::Field(f) => {
                    match f.field_type {
                        // 이 문단에 자리가 없는 링크(여러 문단에 걸친 것)는 옮기지 못한다.
                        FieldType::Hyperlink if !p.field_ranges.iter().any(|r| r.control_idx == i) => self.flatten(ConvertThing::Link),
                        FieldType::Hyperlink => {}
                        FieldType::Memo => self.lose(ConvertThing::Memo),
                        _ if f.command.starts_with("MEMO/") => self.lose(ConvertThing::Memo),
                        FieldType::ClickHere => self.flatten(ConvertThing::Slot),
                        FieldType::Bookmark => self.name(f.ctrl_data_name.as_deref().unwrap_or(""), &mut now),
                        _ => self.flatten(ConvertThing::Field),
                    }
                    None
                }
                Control::Bookmark(b) => {
                    self.name(&b.name, &mut now);
                    None
                }
                Control::Form(f) => {
                    self.flatten(ConvertThing::Form);
                    let said = if f.text.is_empty() { &f.caption } else { &f.text };
                    Some(What::Text(said.clone()))
                }
                Control::Table(_) => {
                    self.lose(ConvertThing::Table);
                    None
                }
                Control::HiddenComment(_) | Control::IndexMark(_) | Control::Unknown(_) => {
                    self.lose(ConvertThing::Other);
                    None
                }
                Control::SectionDef(_) | Control::NewNumber(_) | Control::PageNumCtrl(_) | Control::PageHide(_) => None,
            };
            if let Some(what) = what {
                now.runs.push(Run { what, look, link: None });
            }
        }
        text(p, &links, last, p.text.chars().count(), &mut now.runs);
        // 표만 든 문단은 표가 그 자리를 차지한다.
        if !split || !now.runs.is_empty() {
            out.push(Block::Para(now));
        } else if !now.names.is_empty() {
            // 그 문단의 책갈피는 표의 첫 글로 옮긴다.
            let names = now.names.into_iter().map(|n| (0, n.1));
            match out.iter_mut().rev().find_map(|b| if let Block::Table(t) = b { first_para(t) } else { None }) {
                Some(p) => drop(p.names.splice(0..0, names)),
                None => names.for_each(|n| {
                    self.names.remove(&n.1);
                    self.lose(ConvertThing::Bookmark);
                }),
            }
        }
    }

    /// 책갈피를 지금 자리에 둔다. 이름이 비었거나 앞에 같은 것이 있으면 링크가 갈 수 없는 것이라 센다.
    fn name(&mut self, name: &str, now: &mut Para) {
        let name: Rc<str> = name.into();
        if name.trim().is_empty() || !self.names.insert(name.clone()) {
            return self.lose(ConvertThing::Bookmark);
        }
        now.names.push((now.runs.len(), name));
    }

    fn pic(&mut self, pic: &'a Picture) -> What<'a> {
        let turned = shape_of(self.core, pic).angle > 0 || pic.shape_attr.horz_flip || pic.shape_attr.vert_flip;
        self.turned += u32::from(turned);
        // 그림에 걸린 링크를 적는 쓰기는 없다.
        if pic.href.as_deref().is_some_and(|h| !h.trim().is_empty()) {
            self.lose(ConvertThing::Link);
        }
        What::Picture(Pic { of: pic, place: &pic.common, seen: seen_of(self.core, pic) })
    }

    fn open(&self, p: &'a Paragraph, first: bool) -> Para<'a> {
        let shape = self.doc.doc_info.para_shapes.get(usize::from(p.para_shape_id));
        let head = match shape {
            Some(s) if first => match s.head_type {
                HeadType::Bullet => {
                    let c = s.numbering_id.checked_sub(1).and_then(|i| self.doc.doc_info.bullets.get(usize::from(i))).map_or('•', |b| b.bullet_char);
                    Head::Bullet(c)
                }
                HeadType::Number | HeadType::Outline => p.numbering_marker.text().map_or(Head::None, |t| Head::Number(t.to_owned())),
                HeadType::None => Head::None,
            },
            _ => Head::None,
        };
        let breaks = first && matches!(p.column_type, ColumnBreakType::Page | ColumnBreakType::Section);
        Para { of: p, head, breaks, runs: Vec::new(), names: Vec::new() }
    }

    fn caption(&mut self, c: Option<&'a Caption>, depth: u8) -> Vec<Block<'a>> {
        c.map_or_else(Vec::new, |c| self.blocks(&c.paragraphs, depth + 1))
    }

    /// 개체를 글 사이에 두고 그 캡션은 위나 아래의 문단으로 옮긴다.
    fn with_caption(&mut self, c: Option<&'a Caption>, depth: u8, what: Option<What<'a>>, look: u32, now: &mut Para<'a>, out: &mut Vec<Block<'a>>) {
        let above = c.is_some_and(|c| c.direction == CaptionDirection::Top);
        let caption = self.caption(c, depth);
        let run = what.map(|what| Run { what, look, link: None });
        if caption.is_empty() {
            now.runs.extend(run);
            return;
        }
        let p = now.of;
        if above {
            if !now.runs.is_empty() || now.breaks {
                out.push(Block::Para(std::mem::replace(now, self.open(p, false))));
            }
            out.extend(caption);
            now.runs.extend(run);
        } else {
            now.runs.extend(run);
            out.push(Block::Para(std::mem::replace(now, self.open(p, false))));
            out.extend(caption);
        }
    }

    fn shape(&mut self, s: &'a ShapeObject, depth: u8, look: u32, now: &mut Para<'a>, out: &mut Vec<Block<'a>>) {
        match s {
            ShapeObject::Picture(pic) => {
                let what = Some(self.pic(pic));
                self.with_caption(pic.caption.as_ref(), depth, what, look, now, out);
            }
            ShapeObject::Group(g) if depth < MAX_DEPTH => {
                self.lose(ConvertThing::Shape);
                g.children.iter().for_each(|c| self.shape(c, depth + 1, look, now, out));
                out.extend(self.caption(g.caption.as_ref(), depth));
            }
            ShapeObject::Chart(_) => self.lose(ConvertThing::Chart),
            ShapeObject::Ole(_) => self.lose(ConvertThing::Ole),
            s => {
                let Some((draw, text)) = s.drawing().and_then(|d| Some((d, d.text_box.as_ref()?))).filter(|_| depth < MAX_DEPTH) else {
                    self.lose(ConvertThing::Shape);
                    return;
                };
                let blocks = self.blocks(&text.paragraphs, depth + 1);
                let what = Some(What::Box(Boxed { place: s.common(), draw, blocks }));
                self.with_caption(draw.caption.as_ref(), depth, what, look, now, out);
            }
        }
    }
}

/// 문단의 링크: (처음, 끝, 주소). 문서 안 책갈피로 가는 것은 `#이름`이다. 열 수 없는 주소는 `None`이고 글만 남긴다.
fn links_of(p: &Paragraph) -> Vec<(usize, usize, Option<Rc<str>>)> {
    let of = |r: &rhwp::model::paragraph::FieldRange| {
        let Control::Field(f) = p.controls.get(r.control_idx)? else { return None };
        if f.field_type != FieldType::Hyperlink || r.start_char_idx >= r.end_char_idx {
            return None;
        }
        let uri = match command_bookmark(&f.command) {
            Some(name) => Some(format!("#{name}")),
            None => Some(command_uri(&f.command)).filter(|uri| classify_destination(uri).is_some()),
        };
        Some((r.start_char_idx, r.end_char_idx, uri.map(Rc::from)))
    };
    p.field_ranges.iter().filter_map(of).collect()
}

/// 문단 글의 `from..to`를 모양과 링크마다 나눠 더한다.
fn text(p: &Paragraph, links: &[(usize, usize, Option<Rc<str>>)], from: usize, to: usize, runs: &mut Vec<Run>) {
    if from >= to {
        return;
    }
    for (i, c) in p.text.chars().enumerate().skip(from).take(to - from) {
        let look = p.char_shape_id_at(i).unwrap_or(0);
        let link = links.iter().find(|l| (l.0..l.1).contains(&i)).and_then(|l| l.2.clone());
        match runs.last_mut() {
            Some(Run { what: What::Text(t), look: l, link: k }) if *l == look && *k == link => t.push(c),
            _ => runs.push(Run { what: What::Text(c.to_string()), look, link }),
        }
    }
}

/// 표에서 글이 처음 놓이는 문단.
fn first_para<'t, 'a>(t: &'t mut Grid<'a>) -> Option<&'t mut Para<'a>> {
    t.cells.iter_mut().flatten().find_map(|b| match b {
        Block::Para(p) => Some(p),
        Block::Table(t) => first_para(t),
    })
}

fn auto_number(n: &AutoNumber) -> Option<What<'static>> {
    match n.number_type {
        AutoNumberType::Page => Some(What::PageNumber),
        AutoNumberType::TotalPage => Some(What::PageCount),
        // 각주 번호는 적는 쪽이 스스로 매긴다.
        AutoNumberType::Footnote | AutoNumberType::Endnote => None,
        AutoNumberType::Picture | AutoNumberType::Table | AutoNumberType::Equation => {
            let k = if n.assigned_number > 0 { n.assigned_number } else { n.number };
            Some(What::Text(format_number(k, NumberFormat::from_hwp_format(n.format))))
        }
    }
}

impl Flow<'_> {
    pub fn char_shape(&self, id: u32) -> Option<&CharShape> {
        self.doc.doc_info.char_shapes.get(id as usize)
    }

    /// 본문에서 가장 많이 쓴 글자 크기.
    pub fn body_size(&self) -> i32 {
        let mut sizes: BTreeMap<i32, usize> = BTreeMap::new();
        for p in self.doc.sections.iter().flat_map(|s| &s.paragraphs) {
            for i in 0..p.text.chars().count().min(200) {
                let size = p.char_shape_id_at(i).and_then(|id| self.char_shape(id)).map_or(1000, |c| c.base_size);
                *sizes.entry(size).or_default() += 1;
            }
        }
        sizes.into_iter().max_by_key(|(_, n)| *n).map_or(1000, |(s, _)| s)
    }
}

impl Para<'_> {
    /// 사람이 읽는 글(머리와 개체 빼고).
    pub fn plain(&self) -> String {
        self.runs.iter().filter_map(|r| if let What::Text(t) = &r.what { Some(t.as_str()) } else { None }).collect()
    }

    /// 제목이면 그 수준(1~6). 개요 스타일이나 개요 번호가 붙은 짧은 문단 가운데 본문보다 크거나 굵은 것이다: 공문은 본문의 항목에도 개요 번호를
    /// 쓴다.
    pub fn heading(&self, flow: &Flow, body: i32) -> Option<u8> {
        let info = &flow.doc.doc_info;
        let style = info.styles.get(usize::from(self.of.style_id));
        let shape = info.para_shapes.get(usize::from(self.of.para_shape_id))?;
        let named = style.and_then(|s| level_of(&s.local_name).or_else(|| level_of(&s.english_name)));
        let level = named.or_else(|| (shape.head_type == HeadType::Outline).then_some(shape.para_level + 1))?;
        let text = self.plain();
        let n = text.trim().chars().count();
        let looks = |r: &Run| matches!(&r.what, What::Text(t) if !t.trim().is_empty());
        let stands = self.runs.iter().filter(|r| looks(r)).all(|r| flow.char_shape(r.look).is_some_and(|c| c.bold || c.base_size > body));
        (n > 0 && n <= 100 && !text.contains('\n') && stands).then_some(level.clamp(1, 6))
    }
}

/// 스타일 이름이 말하는 제목 수준.
pub(crate) fn level_of(name: &str) -> Option<u8> {
    let name = name.trim();
    if matches!(name, "제목" | "Title") {
        return Some(1);
    }
    let tail = ["개요", "Outline", "제목", "Heading", "heading"].iter().find_map(|w| name.strip_prefix(w))?;
    tail.trim().parse().ok().filter(|n| (1..=10).contains(n))
}
