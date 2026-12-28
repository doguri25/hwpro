//! 찾기(M3b T3, 계획서 "찾기·바꾸기 모형"). 문서의 글을 문서 순서로 걷고 문단 하나 안에서 부분 문자열을 찾는다. 찾은
//! 자리(`start`·`end`)는 그대로 `ReplaceRange`에 넣을 수 있는 `TextPos`다(칸은 바깥부터의 `cell` 경로, 깊이 제한 없음).
//!
//! - 걷는 곳: 본문, 표 칸, 머리말·꼬리말, 각주·미주, 글상자, 캡션(모든 깊이). 글을 고칠 수 없는 곳은 잠긴 곳으로 답한다. 바탕쪽,
//!   메모, 숨은 설명, 수식은 걷지 않는다. 차례는 문단 글 → 그 문단의 컨트롤마다 그 안의 글이다.
//! - 글 하나가 한 곳이다: 머리말이 쪽마다 보여도 하나다.
//! - 견주는 글자(`Needle::key`): 묶음·고정폭 빈칸은 빈칸, 대소문자를 가리지 않으면 소문자(글자 하나일 때만). 길이가 변하지 않아
//!   견주는 열의 번호가 스칼라 번호다.
//! - 글자 묶음(확장 묶음)을 가르는 자리는 버린다(세지도 않는다). 버리면 그 시작 다음 글자부터 다시 찾는다.
//! - 한 번에 2,000곳(`FIND_MAX_MATCHES`)까지만 자리를 만들고 그 뒤로는 수만 센다. 그 뒤의 것은 건너뛸 수(`skip`)를 주고 이어 받는다.
//! - 잠김은 그 자리에 `ReplaceRange`를 보냈을 때와 같은 검사로 정한다. 어긋나면 모두 바꾸기가 한 곳 때문에 통째로 막힌다.
//! - 쪽 길잡이: 쪽마다 첫 최상위 문단 표(`PageIndex`)를 수정 번호마다 한 번 만들어 이분 탐색한다. 머리말은 그려진 쪽을 본다.
//!   길잡이일 뿐이고 참 네모는 `find_rects`(범위마다 `select`)가 준다.

use std::collections::HashMap;

use rhwp::model::document::Document;
use rhwp::model::control::{AutoNumberType, Control};
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::{Caption, ShapeObject};
use rhwp::DocumentCore;
use unicode_segmentation::UnicodeSegmentation;

use super::caret::{drawn_in, Pages, Trees};
use super::edit::{self, control_inside, range_text};
use super::place::{first_page, page_range};
use super::{zone, DocEngine, EngineError};
use crate::preserve::PreserveBase;
use crate::protocol::{
    CellStep, EditCmd, ErrorCode, FindMatch, FindOptions, FindRange, FindRects, FindResult, FindZone, TextPos, CAPTION_STEP, FIND_MAX_MATCHES,
};

/// 대소문자 접기. 소문자가 글자 하나면 그것, 아니면 `c` 그대로(접은 열의 번호가 원래 스칼라 번호와 같다).
fn fold(c: char) -> char {
    let mut low = c.to_lowercase();
    match (low.next(), low.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// 묶음 빈칸(U+00A0)과 고정폭 빈칸(U+2007)은 보통 빈칸이다.
fn plain_space(c: char) -> char {
    if matches!(c, '\u{a0}' | '\u{2007}') {
        ' '
    } else {
        c
    }
}

/// 숫자나 로마자인가(온 낱말의 경계를 가른다. 한글은 조사가 붙으므로 가르지 않는다).
fn is_latin(c: char) -> bool {
    c.is_ascii_alphanumeric() || (('\u{c0}'..='\u{24f}').contains(&c) && c.is_alphabetic())
}

/// 찾을 말과 찾는 법.
struct Needle {
    keys: Vec<char>,
    opts: FindOptions,
}

impl Needle {
    /// 찾을 것이 없으면(빈 말, 줄바꿈이 든 말, 빈칸을 무시하는데 빈칸뿐인 말) None.
    fn new(query: &str, opts: FindOptions) -> Option<Needle> {
        let mut n = Needle { keys: Vec::new(), opts };
        n.keys = query.chars().map(|c| n.key(c)).filter(|c| n.counts(*c)).collect();
        (!n.keys.is_empty() && !query.contains(['\n', '\r'])).then_some(n)
    }

    fn key(&self, c: char) -> char {
        let c = plain_space(c);
        if self.opts.match_case {
            c
        } else {
            fold(c)
        }
    }

    /// 견주는 글자인가.
    fn counts(&self, key: char) -> bool {
        !(self.opts.ignore_space && key == ' ')
    }

    /// `text`의 글자 `from`부터 나오는 겹치지 않는 [시작, 끝) 스칼라 범위. 글자 묶음이나 낱말(`whole_word`)을 가르는 것은 뺀다.
    /// 뺀 곳은 그 시작 다음 글자부터 다시 찾고, 받은 곳은 끝부터 다시 찾는다.
    fn ranges(&self, text: &str, from: u32) -> Vec<(u32, u32)> {
        let q = self.keys.len();
        let mut out = Vec::new();
        let hay: Vec<(char, u32)> =
            (0u32..).zip(text.chars()).skip(from as usize).map(|(i, c)| (self.key(c), i)).filter(|(c, _)| self.counts(*c)).collect();
        // 글자 묶음 경계(스칼라 번호). 맞은 것이 처음 나올 때 한 번만 모은다.
        let mut bounds: Option<Vec<bool>> = None;
        let mut i = 0;
        while i + q <= hay.len() {
            let found = &hay[i..i + q];
            i += 1;
            if !found.iter().map(|(c, _)| c).eq(&self.keys) {
                continue;
            }
            let (a, b) = (found[0].1, found[q - 1].1 + 1);
            let edges = bounds.get_or_insert_with(|| grapheme_bounds(text));
            if edges[a as usize] && edges[b as usize] && self.is_whole(text, a, b) {
                out.push((a, b));
                i += q - 1;
            }
        }
        out
    }

    /// 온 낱말을 찾는다면, `[a, b)`의 끝에 이어진 숫자·로마자가 없는가.
    fn is_whole(&self, text: &str, a: u32, b: u32) -> bool {
        if !self.opts.whole_word {
            return true;
        }
        let at = |i: Option<u32>| i.and_then(|i| text.chars().nth(i as usize)).is_some_and(is_latin);
        !(at(a.checked_sub(1)) && at(Some(a))) && !(at(Some(b - 1)) && at(Some(b)))
    }
}

/// `b[k]` = 스칼라 번호 k가 확장 글자 묶음 경계인가(0과 끝 포함).
fn grapheme_bounds(text: &str) -> Vec<bool> {
    let mut b = vec![true];
    for g in text.graphemes(true) {
        b.resize(b.len() + g.chars().count() - 1, false);
        b.push(true);
    }
    b
}

/// 쪽마다 첫 최상위 문단(구역, 문단). 못 만들었으면 `None`.
type PageStarts = Option<Vec<(u32, u32)>>;

/// 쪽 길잡이 표. 만든 때의 수정 번호와 그때의 `PageStarts`.
#[derive(Debug, Default)]
pub(crate) struct PageIndex {
    built: Option<(u64, PageStarts)>,
    /// 머리말·꼬리말(구역, 문단, 컨트롤)이 그려지는 쪽. 찾은 것이 든 것만 그 수정 번호에서 한 번 본다.
    margins: HashMap<(u32, u32, u32), Pages>,
    /// 표로는 앞 쪽에서 넘어왔는지 모르는 문단(구역, 문단)의 첫 쪽.
    firsts: HashMap<(u32, u32), Option<u32>>,
    /// 미주에서 찾은 것이 있는 구역의, 미주 문단(그 처음 자리)마다 그린 번호(`caret::drawn_in`).
    endnotes: HashMap<u32, HashMap<TextPos, u32>>,
}

/// 찾기 한 번에 머리말이 보이는 쪽을 가리려고 짓는 그림 나무 수.
const FIND_TREES: u32 = 16;

/// 걷기에서 모은 찾은 곳(잠김·쪽은 뒤에 채운다).
struct Found {
    start: TextPos,
    end: TextPos,
    text: String,
    over_control: bool,
    zone: Option<FindZone>,
}

/// 걷기 상태: 찾을 말, 모은 곳(`skip`째 뒤부터 상한까지), 전체 수.
struct Walk<'q> {
    needle: &'q Needle,
    skip: u64,
    found: Vec<Found>,
    total: u64,
    section: u32,
    top: u32,
    path: Vec<CellStep>,
    /// 본문과 표 칸 밖(글상자, 머리말·꼬리말, 각주·미주, 캡션)에서 글이 있는 문단 수.
    aside: u32,
}

impl Walk<'_> {
    /// 문단 글 → 그 문단의 컨트롤마다 그 안의 문단(재귀). 표 칸만 보면 `text_walk`(preserve/verify.rs)와 같은 순서다. `from`은 글이
    /// 시작하는 글자다.
    fn para(&mut self, zone: Option<FindZone>, from: u32, p: &Paragraph) {
        if zone.is_some() && p.text.chars().any(|c| !c.is_whitespace() && !c.is_control()) {
            self.aside += 1;
        }
        for (a, b) in self.needle.ranges(&p.text, from) {
            self.total += 1;
            if self.total > self.skip && self.found.len() < FIND_MAX_MATCHES {
                let at = |offset| TextPos { section: self.section, para: self.top, offset, cell: self.path.clone() };
                self.found.push(Found {
                    start: at(a),
                    end: at(b),
                    text: range_text(p, a, b),
                    over_control: control_inside(p, a, b),
                    zone,
                });
            }
        }
        let margin = matches!(zone, Some(FindZone::Header | FindZone::Footer));
        for (ci, control) in (0u32..).zip(&p.controls) {
            match control {
                Control::Table(table) => {
                    for (i, cell) in (0u32..).zip(&table.cells) {
                        self.list((ci, i), zone, 0, &cell.paragraphs);
                    }
                    self.list((ci, CAPTION_STEP), zone.or(Some(FindZone::Caption)), 0, texts(&table.caption));
                }
                Control::Picture(picture) => self.list((ci, CAPTION_STEP), zone.or(Some(FindZone::Caption)), 0, texts(&picture.caption)),
                Control::Shape(shape) => {
                    for i in 0..shape.textbox_shape_count() {
                        let text = shape.textbox_shape_at(i).and_then(|s| s.drawing()?.text_box.as_ref());
                        self.list((ci, i as u32), zone.or(Some(FindZone::TextBox)), 0, text.iter().flat_map(|t| &t.paragraphs));
                    }
                    let mut captions = Vec::new();
                    captions_of(shape, &mut captions);
                    self.list((ci, CAPTION_STEP), zone.or(Some(FindZone::Caption)), 0, captions);
                }
                Control::Header(h) => self.list((ci, 0), zone.or(Some(FindZone::Header)), 0, &h.paragraphs),
                Control::Footer(f) => self.list((ci, 0), zone.or(Some(FindZone::Footer)), 0, &f.paragraphs),
                Control::Footnote(n) => {
                    let from = n.paragraphs.first().map_or(0, |p| zone::after_number(p, AutoNumberType::Footnote));
                    self.list((ci, 0), zone.filter(|_| margin).or(Some(FindZone::Footnote)), from, &n.paragraphs);
                }
                Control::Endnote(n) => {
                    let from = n.paragraphs.first().map_or(0, |p| zone::after_number(p, AutoNumberType::Endnote));
                    self.list((ci, 0), zone.filter(|_| margin).or(Some(FindZone::Endnote)), from, &n.paragraphs);
                }
                _ => {}
            }
        }
    }

    fn document(&mut self, doc: &Document) {
        for (si, section) in (0u32..).zip(&doc.sections) {
            for (pi, p) in (0u32..).zip(&section.paragraphs) {
                (self.section, self.top) = (si, pi);
                self.para(None, 0, p);
            }
        }
    }

    /// 컨트롤 안 그릇 하나의 문단들. `from`은 첫 문단에서 글이 시작하는 글자다(각주 번호 뒤).
    fn list<'p>(&mut self, (control, cell): (u32, u32), zone: Option<FindZone>, from: u32, paras: impl IntoIterator<Item = &'p Paragraph>) {
        for (para, p) in (0u32..).zip(paras) {
            self.path.push(CellStep { control, cell, para });
            self.para(zone, if para == 0 { from } else { 0 }, p);
            self.path.pop();
        }
    }
}

/// 표기 검사·기한 찾기의 걷기(`walk.rs`)가 보지 않는 곳에 글이 있는 문단 수.
pub(super) fn unwalked_paras(doc: &Document) -> u32 {
    // 어떤 글에도 맞지 않는 말.
    let Some(needle) = Needle::new("\u{1}", FindOptions::default()) else { return 0 };
    let mut w = Walk { needle: &needle, skip: 0, found: Vec::new(), total: 0, section: 0, top: 0, path: Vec::new(), aside: 0 };
    w.document(doc);
    w.aside
}

fn texts(c: &Option<Caption>) -> &[Paragraph] {
    c.as_ref().map_or(&[], |c| &c.paragraphs)
}

/// 도형의 캡션 문단들(묶음이면 자식의 것도. 글 자리가 아니라 하나로 이어 센다).
fn captions_of<'s>(s: &'s ShapeObject, out: &mut Vec<&'s Paragraph>) {
    match s {
        ShapeObject::Group(g) => {
            g.children.iter().for_each(|c| captions_of(c, out));
            out.extend(texts(&g.caption));
        }
        ShapeObject::Picture(p) => out.extend(texts(&p.caption)),
        ShapeObject::Chart(c) => out.extend(texts(&c.caption)),
        ShapeObject::Ole(o) => out.extend(texts(&o.caption)),
        _ => {}
    }
    out.extend(s.drawing().into_iter().flat_map(|d| texts(&d.caption)));
}

/// 쪽마다 첫 최상위 문단. 한 쪽이라도 못 읽으면 `None`.
fn page_starts(core: &DocumentCore, page_count: u32) -> PageStarts {
    let mut starts = Vec::with_capacity(page_count as usize);
    for i in 0..page_count {
        let json = core.get_position_of_page_native(i as usize).ok()?;
        let v: serde_json::Value = serde_json::from_str(&json).ok()?;
        let sec = u32::try_from(v.get("sec")?.as_u64()?).ok()?;
        let para = u32::try_from(v.get("para")?.as_u64()?).ok()?;
        starts.push((sec, para));
    }
    Some(starts)
}

/// 최상위 문단 `key`의 (첫 쪽 길잡이, 끝 쪽 길잡이). `lastPage` = `starts[i] <= key`인 가장 큰 i,
/// `page` = `starts[i] < key`인 가장 큰 i(없으면 `starts[i] == key`인 가장 작은 i).
fn page_hint(starts: &[(u32, u32)], key: (u32, u32)) -> (Option<u32>, Option<u32>) {
    let le = starts.partition_point(|s| *s <= key);
    if le == 0 {
        return (None, None);
    }
    let lt = starts.partition_point(|s| *s < key);
    let page = if lt > 0 { lt - 1 } else { 0 };
    (Some(page as u32), Some((le - 1) as u32))
}

impl PageIndex {
    /// 최상위 문단 `key`의 (첫 쪽 길잡이, 끝 쪽 길잡이). 표를 못 만들었으면 둘 다 없다.
    pub(super) fn hint(&self, key: (u32, u32)) -> (Option<u32>, Option<u32>) {
        let starts = self.built.as_ref().and_then(|(_, s)| s.as_deref());
        starts.map_or((None, None), |s| page_hint(s, key))
    }
}

impl DocEngine {
    /// 찾기. 대소문자를 가리지 않고 빈칸까지 견준다.
    pub fn find(&mut self, query: &str) -> Result<FindResult, EngineError> {
        self.find_with(query, &FindOptions::default(), 0)
    }

    /// 찾기. 순서: (찾을 것이 없는 말은 곧바로 0곳) → 조합 칸 비우기 → (고칠 수 있으면) 기준 확보
    /// (`ensure_base`, 못 만들면 보기만으로 바뀌고 계속) → 쪽 길잡이 표(수정 번호가 같으면 다시 씀) → 걷기.
    /// 찾을 말 길이(`FIND_QUERY_MAX_CHARS`)는 명령 층이 본다. 결과의 `doc_id`는 비워 둔다. 앞의 `skip`곳은 세기만 한다.
    pub fn find_with(&mut self, query: &str, opts: &FindOptions, skip: u32) -> Result<FindResult, EngineError> {
        let Some(needle) = Needle::new(query, *opts) else {
            return Ok(FindResult {
                doc_id: String::new(),
                revision: self.revision,
                total: 0,
                truncated: false,
                matches: Vec::new(),
            });
        };
        self.clear_composition()?;
        let base = if self.editability.editable {
            // 실패하면 `ensure_base`가 이 문서를 보기만으로 바꿨다. 찾기는 계속한다(모두 잠김).
            self.ensure_base().ok()
        } else {
            None
        };
        self.ensure_page_index();

        let mut w = Walk { needle: &needle, skip: skip.into(), found: Vec::new(), total: 0, section: 0, top: 0, path: Vec::new(), aside: 0 };
        w.document(self.core.document());
        let Walk { found, total, .. } = w;

        let mut trees = Trees::default();
        let mut matches = Vec::with_capacity(found.len());
        for f in found {
            let locked = f.over_control || base.as_ref().is_none_or(|b| self.refuses_replace(b, &f));
            let (page, last_page, hidden) = self.pages_of(&f, &mut trees);
            matches.push(FindMatch { start: f.start, end: f.end, text: f.text, page, last_page, locked, zone: f.zone, hidden });
        }
        // 이번에 다 보지 못한 머리말은 다음 찾기가 이어서 본다.
        self.page_index.margins.retain(|_, pages| *pages != Pages::Unknown);
        Ok(FindResult {
            doc_id: String::new(),
            revision: self.revision,
            total: u32::try_from(total).unwrap_or(u32::MAX),
            truncated: total > u64::from(skip) + FIND_MAX_MATCHES as u64,
            matches,
        })
    }

    /// 이 자리를 바꾸라고 하면 거절하는가(`apply`가 지나는 자리 검사와 잠김 검사).
    fn refuses_replace(&self, base: &PreserveBase, f: &Found) -> bool {
        let cmd = EditCmd::ReplaceRange { start: f.start.clone(), end: f.end.clone(), text: String::new(), expect: f.text.clone() };
        edit::validate(&self.core, &cmd).is_err() || self.check_locks(base, &cmd).is_err()
    }

    /// 찾은 곳의 (첫 쪽 길잡이, 끝 쪽 길잡이, 어느 쪽에도 안 보이는가).
    fn pages_of(&mut self, f: &Found, trees: &mut Trees) -> (Option<u32>, Option<u32>, bool) {
        if let (Some(FindZone::Header | FindZone::Footer), Some(step)) = (f.zone, f.start.cell.first()) {
            let key = (f.start.section, f.start.para, step.control);
            let pages = match self.page_index.margins.get(&key) {
                Some(pages) => *pages,
                None => {
                    let pages = self.margin_pages(key, FIND_TREES, trees);
                    self.page_index.margins.insert(key, pages);
                    pages
                }
            };
            return match pages {
                Pages::On(a, b) => (Some(a), Some(b), false),
                Pages::Nowhere => (None, None, true),
                // 머리말이 달린 문단의 쪽으로 어림하면 눈앞의 머리말을 다른 쪽의 것이라 하게 된다.
                Pages::Unknown => (None, None, false),
            };
        }
        if f.zone == Some(FindZone::Endnote) {
            // 미주는 번호가 달린 문단이 아니라 구역 끝에 그려진다. 미주 안의 표면 그 표가 놓인 미주 문단의 쪽이다.
            let section = f.start.section;
            let read = || drawn_in(&self.core, section).map(|(v, at)| (at, v)).collect();
            let drawn = self.page_index.endnotes.entry(section).or_insert_with(read);
            let up_to = |n: usize| TextPos { offset: 0, cell: f.start.cell[..n].to_vec(), ..f.start };
            let Some(v) = (1..=f.start.cell.len()).find_map(|n| drawn.get(&up_to(n)).copied()) else { return (None, None, true) };
            let last = first_page(&self.core, (section, v + 1)).filter(|_| drawn.values().any(|d| *d == v + 1));
            return (first_page(&self.core, (section, v)), last.or(self.page_count().checked_sub(1)), false);
        }
        let key = (f.start.section, f.start.para);
        let (page, last_page) = self.page_index.hint(key);
        if page == last_page {
            return (page, last_page, false);
        }
        // 쪽 첫머리의 문단이다. 앞 쪽에서 넘어온 것인지는 표만으로 모르므로 rhwp에 묻는다.
        let first = *self.page_index.firsts.entry(key).or_insert_with(|| first_page(&self.core, key));
        (first.filter(|p| page <= Some(*p) && Some(*p) <= last_page).or(page), last_page, false)
    }

    /// 찾은 곳 네모. 범위마다 `select`. 맞지 않는 범위와 글 자리가 아닌 곳(캡션 따위)은 `[]`, 다른 오류는 그대로 올린다.
    /// 범위 수(`FIND_RECTS_MAX`)는 명령 층이 본다. 결과의 `doc_id`는 비워 둔다.
    pub fn find_rects(&mut self, ranges: &[FindRange]) -> Result<FindRects, EngineError> {
        self.find_rects_on(ranges, None)
    }

    /// `find_rects`와 같다. `pages`(처음과 끝)는 보고 있는 쪽이다: 머리말·꼬리말은 그 쪽마다의 네모를 준다.
    pub fn find_rects_on(&mut self, ranges: &[FindRange], pages: Option<(u32, u32)>) -> Result<FindRects, EngineError> {
        let mut rects = Vec::with_capacity(ranges.len());
        let mut trees = Trees::default();
        let mut on = None;
        for r in ranges {
            // 쪽이 바뀌었거나 그 사이 다른 쪽을 지었으면 앞 쪽의 셈을 버린다. 곳마다 버리면 같은 쪽을 거듭 짓는다.
            let at = (page_range(&self.core, r.start.section, r.start.para).0, trees.built);
            if on != Some(at) {
                self.settle();
            }
            let found = self.selection_of(&r.start, &r.end, pages, &mut trees);
            on = Some((at.0, trees.built));
            match found {
                Ok(sel) => rects.push(sel.rects),
                Err(e) if matches!(e.code, ErrorCode::BadPosition | ErrorCode::ZoneUnsupported) => rects.push(Vec::new()),
                Err(e) => return Err(e),
            }
        }
        Ok(FindRects { doc_id: String::new(), revision: self.revision, rects })
    }

    /// 쪽 길잡이 표가 지금 수정 번호의 것이 아니면 다시 만든다.
    pub(super) fn ensure_page_index(&mut self) {
        if matches!(&self.page_index.built, Some((rev, _)) if *rev == self.revision) {
            return;
        }
        let starts = page_starts(&self.core, self.page_count());
        self.page_index = PageIndex { built: Some((self.revision, starts)), ..PageIndex::default() };
    }

    #[cfg(feature = "testkit")]
    pub(super) fn skips_locks(&self) -> bool {
        self.skip_locks
    }

    #[cfg(not(feature = "testkit"))]
    pub(super) fn skips_locks(&self) -> bool {
        false
    }

    /// 시험용: 쪽 길잡이 표를 새로 만들어 돌려준다(만드는 시간 재기). 만들지 못하면 빈 열.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn page_starts_for_test(&mut self) -> Vec<(u32, u32)> {
        self.page_index.built = None;
        self.ensure_page_index();
        self.page_index.built.as_ref().and_then(|(_, s)| s.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches_in(text: &str, q: &str) -> Vec<(u32, u32)> {
        Needle::new(q, FindOptions::default()).map_or(Vec::new(), |n| n.ranges(text, 0))
    }

    #[test]
    fn fold_keeps_length() {
        assert_eq!(fold('A'), 'a');
        assert_eq!(fold('İ'), 'İ');
        assert_eq!(fold('가'), '가');
    }

    #[test]
    fn matches_skip_split_graphemes_and_resume_next_char() {
        assert_eq!(matches_in("e\u{301}e", "e"), vec![(2, 3)]);
        assert_eq!(matches_in("aaaa", "aa"), vec![(0, 2), (2, 4)]);
        assert_eq!(matches_in("ABab", "ab"), vec![(0, 2), (2, 4)]);
        assert!(matches_in("", "a").is_empty());
        assert!(matches_in("가", "").is_empty());
    }

    #[test]
    fn text_starts_where_we_say() {
        let n = Needle::new("가", FindOptions::default()).unwrap();
        assert_eq!(n.ranges("가 가가", 1), vec![(2, 3), (3, 4)]);
        assert!(n.ranges("가", 9).is_empty());
    }

    #[test]
    fn page_hint_rules() {
        let s = [(0, 0), (0, 9), (0, 10), (1, 0)];
        assert_eq!(page_hint(&s, (0, 0)), (Some(0), Some(0)));
        assert_eq!(page_hint(&s, (0, 5)), (Some(0), Some(0)));
        assert_eq!(page_hint(&s, (0, 9)), (Some(0), Some(1)));
        assert_eq!(page_hint(&s, (0, 12)), (Some(2), Some(2)));
        assert_eq!(page_hint(&s, (1, 0)), (Some(2), Some(3)));
        assert_eq!(page_hint(&[(0, 3)], (0, 1)), (None, None));
    }
}
