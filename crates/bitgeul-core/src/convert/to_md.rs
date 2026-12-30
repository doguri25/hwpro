//! 글의 흐름(`flow`)을 마크다운으로 적는다.
//!
//! - 문단은 제목, 목록, 본문 가운데 하나가 된다. 숫자 번호(`1.`, `2)`)는 번호 목록이 되고, `가.`나 `①` 같은 번호는 마크다운에 없어 글로 적는다.
//! - 표는 GFM 표가 된다. 합친 칸은 나뉘고 글은 첫 칸에 남는다. 칸이 하나뿐인 표(제목을 두르는 틀)는 그 안의 글만 남긴다.
//! - 각주는 `[^1]`, 수식은 `$…$`(LaTeX)로 적는다. 그림은 문서 옆 폴더의 파일을 가리킨다. 파일 이름은 저장할 자리를 안 뒤에 정하므로
//!   (`session::convert`) 여기서는 자리표를 적어 둔다([`asset_mark`]).
//! - 위첨자와 아래첨자는 마크다운에 없어 유니코드의 작은 글자로 적는다(`10⁵`, `CO₂`). 작은 글자가 없는 글자가 섞였으면 그 자리는 통째로 보통
//!   글자로 두고 센다. `<sup>`는 쓰지 않는다: 태그가 든 문단은 앱에서 고칠 수 없다.
//! - 문서 안 링크는 책갈피가 제목에 있으면 그 제목으로 가는 링크(`#제목`)가 된다. 제목의 주소는 다 적은 것을 앱의 규칙으로 읽어야 알 수
//!   있으므로 두 번 적는다([`write`]의 `goals`).
//! - 줄 안 글은 마크다운 저장과 같은 쓰기(`markdown::inline::write`)로 적고, 다 적은 것을 다시 읽어 문단마다 글이 같은지 본다.

use std::collections::BTreeMap;
use std::rc::Rc;

use rhwp::model::style::CharShape;

use super::flow::{Block, Flow, Grid, Head, Para, Pic, Run, What};
use super::Picture;
use crate::engine::build::CODE_FONT;
use crate::markdown::inline::{self, Mark, Place, Rich, MAX_LINKS, SPACES};
use crate::markdown::pic::address;
use crate::markdown::{self, escape, FragKind, GridRow, SourceMap};
use crate::protocol::{ConvertNote, ConvertThing};

/// 다 적은 뒤 원문으로 바꿔 끼울 것의 자리표(16번 평면의 쓰지 않는 글자). 줄 안 쓰기가 막거나 바꾸지 않는다.
const SLOT: u32 = 0x10_0000;
const SLOTS: usize = 0xFFFD;

/// 그림 주소의 자리표.
pub(super) fn asset_mark(k: usize) -> String {
    format!("bitgeul-asset-{k}-")
}

pub(super) struct Made {
    /// 그림 주소만 자리표인 글.
    pub text: String,
    pub pictures: Vec<Picture>,
    pub notes: Vec<ConvertNote>,
    /// 제목마다 거기 있는 책갈피의 이름.
    pub headings: Vec<Vec<Rc<str>>>,
}

/// 책갈피 이름마다 그것이 있는 제목의 주소(`#` 빼고).
pub(super) type Goals = BTreeMap<Rc<str>, String>;

/// 문서에 적을 덩어리 하나.
enum Piece {
    /// 문단. 줄마다의 글.
    Text(Kind, Vec<Rich>),
    Code(String),
    Table(markdown::Grid),
    Picture(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Body,
    Heading(u8),
    Bullet(u8),
    /// (깊이, 번호, 번호 뒤 글자).
    Number(u8, u32, char),
}

struct Writer<'a> {
    flow: &'a Flow<'a>,
    goals: &'a Goals,
    headings: Vec<Vec<Rc<str>>>,
    body: i32,
    links: Vec<String>,
    /// 자리표마다 바꿔 끼울 원문.
    slots: Vec<String>,
    pictures: Vec<Picture>,
    /// 그림 번호 → `pictures`의 차례.
    seen: BTreeMap<u16, usize>,
    pieces: Vec<Piece>,
    /// 각주 차례 → 번호.
    numbers: BTreeMap<usize, usize>,
    flat: BTreeMap<ConvertThing, u32>,
    left: BTreeMap<ConvertThing, u32>,
    unmerged: u32,
}

pub(super) fn write(flow: &Flow, goals: &Goals) -> Made {
    let mut w = Writer {
        flow,
        goals,
        headings: Vec::new(),
        body: flow.body_size(),
        links: Vec::new(),
        slots: Vec::new(),
        pictures: Vec::new(),
        seen: BTreeMap::new(),
        pieces: Vec::new(),
        numbers: BTreeMap::new(),
        flat: flow.flat.clone(),
        left: flow.left.clone(),
        unmerged: 0,
    };
    for s in &flow.sections {
        w.blocks(&s.blocks);
        let parts = (s.heads.len() + s.feet.len()) as u32;
        w.lose(ConvertThing::HeadFoot, parts);
        w.lose(ConvertThing::Number, u32::from(s.number.is_some()));
    }
    // 제목이 아닌 곳으로 가는 링크, 그리고 아무 링크도 가지 않는 책갈피.
    w.flatten(ConvertThing::Link, flow.inner.iter().filter(|n| !goals.contains_key(*n)).count() as u32);
    w.lose(ConvertThing::Bookmark, flow.names.iter().filter(|n| !goals.contains_key(*n) || !flow.inner.contains(n)).count() as u32);
    let (mut text, wrong) = w.text();
    w.define_notes(&mut text);
    let mut notes = Vec::new();
    if wrong > 0 {
        notes.push(ConvertNote::Text { count: wrong });
    }
    notes.extend(w.left.iter().filter(|x| *x.1 > 0).map(|(what, count)| ConvertNote::Lost { what: *what, count: *count }));
    notes.extend(w.flat.iter().filter(|x| *x.1 > 0).map(|(what, count)| ConvertNote::Flat { what: *what, count: *count }));
    if flow.reshaped > 0 {
        notes.push(ConvertNote::Moved { what: ConvertThing::Picture, count: flow.reshaped });
    }
    if w.unmerged > 0 {
        notes.push(ConvertNote::Unmerged { count: w.unmerged });
    }
    // 마크다운에는 자리가 없는 것들이라 문서가 무엇이든 빠진다.
    notes.push(ConvertNote::Dropped { what: ConvertThing::Font });
    notes.push(ConvertNote::Dropped { what: ConvertThing::Page });
    if !w.pictures.is_empty() {
        notes.push(ConvertNote::Beside { count: w.pictures.len() as u32 });
    }
    Made { text: w.fill(&text), pictures: w.pictures, notes, headings: w.headings }
}

/// 보통 글자와 그 위첨자, 아래첨자. 앞의 둘은 어느 글꼴에나 있는 유니코드 첨자 묶음(U+2070~209C와 `¹²³`)의 것뿐이다.
const SMALL: [(&str, &str); 2] = [("0123456789+-=()in−", "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁱⁿ⁻"), ("0123456789+-=()aeoxhklmnpst−", "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₒₓₕₖₗₘₙₚₛₜ₋")];

/// 글자 `c`의 위첨자(`way`가 1)나 아래첨자(-1). 빈칸과 이미 작은 글자는 그대로다. 작은 글자가 없으면 `None`.
fn small(c: char, way: i8) -> Option<char> {
    let (from, to) = match way {
        1 => SMALL[0],
        -1 => SMALL[1],
        _ => return Some(c),
    };
    if c.is_whitespace() || to.contains(c) {
        return Some(c);
    }
    from.chars().zip(to.chars()).find(|x| x.0 == c).map(|x| x.1)
}

fn is_mono(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [CODE_FONT, "Consolas", "Courier New", "Menlo", "Monaco", "나눔고딕코딩", "NanumGothicCoding"].iter().any(|m| m.to_ascii_lowercase() == name)
}

impl<'a> Writer<'a> {
    fn lose(&mut self, what: ConvertThing, n: u32) {
        *self.left.entry(what).or_default() += n;
    }

    fn flatten(&mut self, what: ConvertThing, n: u32) {
        *self.flat.entry(what).or_default() += n;
    }

    fn blocks(&mut self, blocks: &[Block]) {
        for b in blocks {
            match b {
                Block::Para(p) => self.para(p),
                Block::Table(t) => self.table(t),
            }
        }
    }

    fn slot(&mut self, raw: String) -> Option<char> {
        let c = char::from_u32(SLOT + self.slots.len() as u32).filter(|_| self.slots.len() < SLOTS)?;
        self.slots.push(raw);
        Some(c)
    }

    fn is_code(&self, c: &CharShape) -> bool {
        let face = |lang: usize| self.flow.doc.doc_info.font_faces.get(lang)?.get(usize::from(c.font_ids[lang])).map(|f| f.name.as_str());
        face(0).is_some_and(is_mono) && face(1).is_some_and(is_mono)
    }

    /// 토막마다, 위첨자나 아래첨자면 작은 글자로 옮긴 글. 이어진 첨자는 한 곳으로 보고, 한 글자라도 옮길 수 없으면 그대로 두고 센다.
    fn raised(&mut self, runs: &[Run]) -> Vec<Option<String>> {
        let flow = self.flow;
        // 글이 아닌 것은 첨자가 아니다.
        let side = |r: &Run| match (&r.what, flow.char_shape(r.look)) {
            (What::Text(_), Some(c)) => i8::from(c.superscript) - i8::from(c.subscript),
            _ => 0,
        };
        let one_of = |r: &Run, way: i8| match &r.what {
            What::Text(t) => t.chars().map(|c| small(c, way)).collect::<Option<String>>(),
            _ => Some(String::new()),
        };
        let mut out = Vec::with_capacity(runs.len());
        let mut left = 0;
        for one in runs.chunk_by(|a, b| side(a) == side(b)) {
            let way = side(&one[0]);
            let made: Option<Vec<String>> = one.iter().map(|r| one_of(r, way)).collect();
            left += u32::from(made.is_none());
            match made.filter(|_| way != 0) {
                Some(made) => out.extend(made.into_iter().map(Some)),
                None => out.extend(one.iter().map(|_| None)),
            }
        }
        self.flatten(ConvertThing::Raised, left);
        out
    }

    /// 글 토막들을 줄 안 글로. 그림과 글상자는 `after`에 모아 문단 뒤에 둔다.
    fn rich<'b>(&mut self, runs: &'b [Run<'b>], bare: bool, after: &mut Vec<&'b What<'b>>) -> Rich {
        let mut out: Vec<(char, Mark)> = Vec::new();
        let small = self.raised(runs);
        for (r, small) in runs.iter().zip(&small) {
            let mut mark = Mark::default();
            if let Some(c) = self.flow.char_shape(r.look) {
                if self.is_code(c) {
                    mark.code = 1;
                } else {
                    (mark.bold, mark.italic) = (u8::from(c.bold && !bare), u8::from(c.italic));
                }
                mark.strike = u8::from(c.strikethrough);
            }
            if let Some(uri) = &r.link {
                mark.link = match uri.strip_prefix('#') {
                    Some(name) => self.goals.get(name).map_or(0, |slug| self.link(&format!("#{slug}"))),
                    None => self.link(uri),
                };
            }
            match &r.what {
                What::Text(t) => out.extend(small.as_ref().unwrap_or(t).chars().map(|c| match c {
                    '\n' => ('\n', Mark::default()),
                    '\t' => (' ', mark),
                    c if c.is_control() || c as u32 >= SLOT => ('\u{FFFD}', mark),
                    c => (c, mark),
                })),
                What::Note(k) => {
                    let next = self.numbers.len() + 1;
                    let n = *self.numbers.entry(*k).or_insert(next);
                    out.extend(self.slot(format!("[^{n}]")).map(|c| (c, Mark::default())));
                }
                What::Equation(script) => {
                    let raw = equation(script);
                    out.extend(self.slot(raw).map(|c| (c, Mark::default())));
                }
                What::PageNumber | What::PageCount => self.lose(ConvertThing::Number, 1),
                w @ (What::Picture(_) | What::Box(_)) => after.push(w),
            }
        }
        out.into_iter().collect()
    }

    fn link(&mut self, uri: &str) -> u16 {
        // 주소를 끊는 글자만 퍼센트로 적는다. 나머지는 주소의 것이라 그대로 둔다.
        let safe: String = uri.chars().flat_map(|c| {
            let odd = c.is_whitespace() || c.is_control() || matches!(c, '(' | ')' | '<' | '>' | '\\' | '"' | '|');
            if odd { c.to_string().bytes().map(|b| format!("%{b:02X}")).collect::<String>().chars().collect::<Vec<_>>() } else { vec![c] }
        }).collect();
        // `&`는 뒤가 문자 참조로 읽힐 때만 막는다.
        let plain = format!("]({safe})");
        let same = markdown::link_address(&plain).is_some_and(|a| a == safe);
        let tail = if same { plain } else { format!("]({})", safe.replace('&', "&amp;")) };
        let at = self.links.iter().position(|l| *l == tail).unwrap_or_else(|| {
            self.links.push(tail);
            self.links.len() - 1
        });
        if at < MAX_LINKS { (at + 1) as u16 } else { 0 }
    }

    fn para(&mut self, p: &Para) {
        let level = p.heading(self.flow, self.body);
        let mut after = Vec::new();
        let said = |r: &&Run| matches!(&r.what, What::Text(t) if !t.trim().is_empty());
        let coded = p.runs.iter().filter(said).all(|r| r.link.is_none() && self.flow.char_shape(r.look).is_some_and(|c| self.is_code(c)));
        if coded && p.head == Head::None && p.runs.iter().any(|r| said(&r)) && p.runs.iter().all(|r| matches!(r.what, What::Text(_))) {
            let small = self.raised(&p.runs);
            let text = p.runs.iter().zip(small).filter_map(|(r, small)| if let What::Text(t) = &r.what { Some(small.unwrap_or_else(|| t.clone())) } else { None });
            return self.pieces.push(Piece::Code(text.collect()));
        }
        let mut text = self.rich(&p.runs, level.is_some(), &mut after);
        let depth = self.flow.doc.doc_info.para_shapes.get(usize::from(p.of.para_shape_id)).map_or(0, |s| s.para_level.min(8));
        let kind = match (&p.head, level) {
            (head, Some(level)) => {
                if let Head::Number(n) = head {
                    text = lead(n, text);
                }
                Kind::Heading(level)
            }
            _ if text.text.trim().is_empty() => Kind::Body,
            (Head::Bullet(_), None) => Kind::Bullet(depth),
            (Head::Number(n), None) => match counted(n) {
                Some((k, mark)) => Kind::Number(depth, k, mark),
                None => {
                    text = lead(n, text);
                    Kind::Body
                }
            },
            (Head::None, None) => Kind::Body,
        };
        let lines: Vec<Rich> = lines(&text);
        if kind == Kind::Body {
            // 빈 줄은 문단을 나눈다.
            for part in lines.split(|l| l.is_empty()).filter(|p| !p.is_empty()) {
                self.pieces.push(Piece::Text(kind, part.to_vec()));
            }
        } else {
            let lines: Vec<Rich> = lines.into_iter().filter(|l| !l.is_empty()).collect();
            if !lines.is_empty() {
                if let Kind::Heading(_) = kind {
                    self.headings.push(p.names.iter().map(|n| n.1.clone()).collect());
                }
                self.pieces.push(Piece::Text(kind, lines));
            }
        }
        self.after(after);
    }

    fn after(&mut self, after: Vec<&What>) {
        for w in after {
            match w {
                What::Picture(p) => {
                    if let Some(k) = self.picture(p) {
                        self.pieces.push(Piece::Picture(k));
                    }
                }
                What::Box(b) => {
                    self.flatten(ConvertThing::Box, 1);
                    self.blocks(&b.blocks);
                }
                _ => {}
            }
        }
    }

    fn picture(&mut self, p: &Pic) -> Option<usize> {
        let id = p.of.image_attr.bin_data_id;
        if let Some(k) = self.seen.get(&id) {
            return Some(*k);
        }
        let Some(pic) = Picture::of(self.flow.doc, id) else {
            self.lose(ConvertThing::Picture, 1);
            return None;
        };
        self.pictures.push(pic);
        self.seen.insert(id, self.pictures.len() - 1);
        Some(self.pictures.len() - 1)
    }

    fn table(&mut self, t: &Grid) {
        let (rows, cols) = (usize::from(t.of.row_count), usize::from(t.of.col_count));
        if t.of.cells.len() <= 1 || cols == 0 {
            self.flatten(ConvertThing::Table, 1);
            return t.cells.iter().for_each(|c| self.blocks(c));
        }
        let mut grid = vec![vec![Rich::default(); cols]; rows];
        let mut after = Vec::new();
        for (c, blocks) in t.of.cells.iter().zip(&t.cells) {
            self.unmerged += u32::from(c.col_span > 1 || c.row_span > 1);
            let text = self.cell(blocks, &mut after);
            if let Some(slot) = grid.get_mut(usize::from(c.row)).and_then(|r| r.get_mut(usize::from(c.col))) {
                *slot = text;
            }
        }
        let rows = grid.into_iter().map(|cells| GridRow { from: None, cells }).collect();
        self.pieces.push(Piece::Table(markdown::Grid { cols: vec![(None, markdown::Align::None); cols], rows }));
        self.after(after);
    }

    /// 칸의 글: 문단마다 한 줄. 안의 표는 칸마다 한 줄로 편다.
    fn cell<'b>(&mut self, blocks: &'b [Block<'b>], after: &mut Vec<&'b What<'b>>) -> Rich {
        let mut all: Vec<Rich> = Vec::new();
        for b in blocks {
            match b {
                Block::Para(p) => {
                    let text = self.rich(&p.runs, false, after);
                    let text = match &p.head {
                        _ if text.text.trim().is_empty() => text,
                        Head::Number(n) => lead(n, text),
                        Head::Bullet(c) => lead(&bullet(*c).to_string(), text),
                        Head::None => text,
                    };
                    all.extend(lines(&text));
                }
                Block::Table(t) => {
                    self.flatten(ConvertThing::Table, 1);
                    for c in &t.cells {
                        let inner = self.cell(c, after);
                        all.extend(lines(&inner));
                    }
                }
            }
        }
        all.retain(|l| !l.is_empty());
        let mut out: Vec<(char, Mark)> = Vec::new();
        for (i, l) in all.iter().enumerate() {
            if i > 0 {
                out.push(('\n', Mark::default()));
            }
            out.extend(l.chars());
        }
        out.into_iter().collect()
    }

    // ───────── 적기 ─────────

    fn line(&self, head: &str, text: &Rich) -> String {
        let at = Place { head, eol: "\n", indent: "", brk: SPACES, links: &self.links };
        inline::write(&text.tidy(), None, &at).unwrap_or_else(|| {
            // 모양을 적을 수 없으면 글만 적는다.
            let plain = Rich::from(text.text.as_str());
            inline::write(&plain, None, &at).unwrap_or_else(|| escape(&text.text))
        })
    }

    /// 다 적은 글과, 다시 읽어 글이 달라진 덩어리의 수.
    fn text(&mut self) -> (String, u32) {
        let mut pieces = std::mem::take(&mut self.pieces);
        for p in &mut pieces {
            if let Piece::Table(g) = p {
                *g = self.shielded(g.clone());
            }
        }
        self.pieces = pieces;
        let mut out = String::new();
        // 다시 읽었을 때의 글.
        let mut want: Vec<(Option<u8>, String)> = Vec::new();
        // 열려 있는 목록: (번호면 다음 번호와 뒤 글자, 줄머리의 너비).
        let mut open: Vec<(Option<(u32, char)>, usize)> = Vec::new();
        let mut tight = true;
        for p in &self.pieces {
            let mut head = String::new();
            let mut place = "";
            let mut level = None;
            let mut follows = false;
            match p {
                Piece::Text(Kind::Bullet(depth), _) => {
                    let d = usize::from(*depth).min(open.len());
                    follows = d == open.len() && d > 0 || open.get(d).is_some_and(|l| l.0.is_none());
                    let indent: usize = open[..d].iter().map(|l| l.1).sum();
                    open.truncate(d);
                    open.push((None, 2));
                    (head, place) = (format!("{}- ", " ".repeat(indent)), inline::ITEM);
                }
                Piece::Text(Kind::Number(depth, n, mark), _) => {
                    let d = usize::from(*depth).min(open.len());
                    let was = open.get(d).and_then(|l| l.0);
                    follows = d == open.len() && d > 0 && *n == 1 || was.is_some_and(|(next, m)| next == *n && m == *mark);
                    // 번호가 이어지지 않으면 새 목록이다. 뒤 글자가 같으면 앞 목록에 붙으므로 바꾼다.
                    let mark = match was {
                        Some((next, m)) if next != *n && m == *mark => if m == '.' { ')' } else { '.' },
                        _ => *mark,
                    };
                    let indent: usize = open[..d].iter().map(|l| l.1).sum();
                    open.truncate(d);
                    let text = format!("{n}{mark} ");
                    open.push((Some((n + 1, mark)), text.len()));
                    (head, place) = (format!("{}{text}", " ".repeat(indent)), inline::ITEM);
                }
                Piece::Text(Kind::Heading(n), _) => {
                    open.clear();
                    level = Some(*n);
                    (head, place) = (format!("{} ", "#".repeat(usize::from(*n))), inline::ATX);
                }
                _ => open.clear(),
            }
            if !out.is_empty() {
                out.push_str(if follows && tight { "\n" } else { "\n\n" });
            }
            tight = true;
            match p {
                Piece::Text(_, lines) => {
                    let indent = " ".repeat(if place == inline::ITEM { head.chars().count() } else { 0 });
                    let mut said = String::new();
                    if place == inline::ATX {
                        // 제목은 한 줄이다.
                        let mut all: Vec<(char, Mark)> = Vec::new();
                        for (i, l) in lines.iter().enumerate() {
                            all.extend((i > 0).then_some((' ', Mark::default())));
                            all.extend(l.chars());
                        }
                        let all: Rich = all.into_iter().collect();
                        out.push_str(&head);
                        out.push_str(&self.line(place, &all));
                        said = all.text;
                    } else {
                        for (i, l) in lines.iter().enumerate() {
                            if i > 0 {
                                out.push_str("\\\n");
                                out.push_str(&indent);
                                said.push('\n');
                            } else {
                                out.push_str(&head);
                            }
                            out.push_str(&self.line(if i == 0 { place } else { "" }, l));
                            said.push_str(&l.text);
                        }
                    }
                    want.push((level, said));
                }
                Piece::Code(text) => {
                    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                    let fence = "`".repeat(longest.max(2) + 1);
                    out.push_str(&format!("{fence}\n{text}\n{fence}"));
                    want.push((None, text.clone()));
                }
                Piece::Table(g) => {
                    let g = g.tidy();
                    let made = markdown::table::write(&g, None, &self.links, "\n").or_else(|| {
                        let bare = |c: &Rich| Rich::from(c.text.as_str());
                        let rows = g.rows.iter().map(|r| GridRow { from: None, cells: r.cells.iter().map(bare).collect() }).collect();
                        markdown::table::write(&markdown::Grid { cols: g.cols.clone(), rows }, None, &self.links, "\n")
                    });
                    match made {
                        Some(t) => out.push_str(&t),
                        None => {
                            for (i, c) in g.rows.iter().flat_map(|r| &r.cells).filter(|c| !c.is_empty()).enumerate() {
                                out.push_str(if i > 0 { "\n\n" } else { "" });
                                out.push_str(&escape(&c.text.replace('\n', " ")));
                            }
                        }
                    }
                    want.push((None, g.rows.iter().flat_map(|r| &r.cells).map(|c| format!("\u{1F}{}", c.text)).collect()));
                }
                Piece::Picture(k) => {
                    out.push_str(&format!("![그림{}]({})", k + 1, asset_mark(*k)));
                    want.push((None, format!("그림{}", k + 1)));
                }
            }
        }
        if !out.is_empty() {
            out.push('\n');
        }
        let wrong = differing(&out, &want);
        (out, wrong)
    }

    /// 표에 들 자리표를, 원문의 `|`를 막은 것으로 바꾼다. 막지 않으면 거기서 칸이 갈린다(표를 읽는 쪽이 `\|`를 `|`로 되돌린다).
    fn shielded(&mut self, mut g: markdown::Grid) -> markdown::Grid {
        for cell in g.rows.iter_mut().flat_map(|r| &mut r.cells) {
            let safe = |(c, m): (char, Mark)| {
                let raw = (c as u32).checked_sub(SLOT).and_then(|i| self.slots.get(i as usize)).filter(|raw| raw.contains('|'));
                let raw = raw.map(|raw| raw.replace('|', "\\|"));
                (raw.and_then(|raw| self.slot(raw)).unwrap_or(c), m)
            };
            *cell = cell.chars().map(safe).collect();
        }
        g
    }

    /// 각주의 글을 끝에 모은다.
    fn define_notes(&mut self, out: &mut String) {
        let mut done = 0;
        // 각주 안의 각주도 적는다.
        while let Some((k, n)) = self.numbers.iter().find(|x| *x.1 == done + 1).map(|(k, n)| (*k, *n)) {
            done += 1;
            let flow = self.flow;
            let mut after = Vec::new();
            let text = self.cell(&flow.notes[k].blocks, &mut after);
            let lines: Vec<String> = lines(&text).iter().map(|l| self.line("", l)).collect();
            out.push_str(&format!("\n[^{n}]: {}\n", lines.join("\\\n    ")));
            self.lose(ConvertThing::Picture, after.len() as u32);
        }
    }

    /// 자리표를 원문으로 바꾼다.
    fn fill(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            match (c as u32).checked_sub(SLOT).and_then(|i| self.slots.get(i as usize)) {
                Some(raw) => out.push_str(raw),
                None => out.push(c),
            }
        }
        out
    }
}

/// 숫자 번호면 그 수와 뒤 글자. 마크다운 번호 목록이 되는 것은 `1.`과 `1)`뿐이다.
fn counted(n: &str) -> Option<(u32, char)> {
    let n = n.trim();
    let mark = n.chars().last().filter(|c| matches!(c, '.' | ')'))?;
    let digits = &n[..n.len() - 1];
    let good = (1..=9).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
    good.then(|| digits.parse().ok()).flatten().map(|k| (k, mark))
}

/// 한글의 글머리표 가운데 글꼴이 있어야 보이는 글자는 가운뎃점으로 바꾼다.
fn bullet(c: char) -> char {
    if c.is_control() || matches!(c as u32, 0xE000..=0xF8FF) || c as u32 >= 0xF_0000 { '•' } else { c }
}

/// 번호 글을 앞에 붙인다. 번호의 모양은 첫 글자를 따른다.
fn lead(head: &str, text: Rich) -> Rich {
    let mark = Mark { bold: text.marks().next().map_or(0, |m| m.bold), ..Mark::default() };
    head.trim().chars().chain([' ']).map(|c| (c, mark)).chain(text.chars()).collect()
}

/// 줄바꿈마다 나누고 줄 끝의 빈칸을 뗀다.
fn lines(text: &Rich) -> Vec<Rich> {
    let all: Vec<(char, Mark)> = text.chars().collect();
    all.split(|c| c.0 == '\n')
        .map(|l| {
            let blank = |x: &&(char, Mark)| matches!(x.0, ' ' | '\u{a0}' | '\u{2007}');
            let a = l.iter().take_while(blank).count();
            let b = l[a..].iter().rev().take_while(blank).count();
            l[a..l.len() - b].iter().copied().collect()
        })
        .collect()
}

/// 수식을 LaTeX로. 옮기지 못하면 한글 수식 글을 그대로 적는다.
fn equation(script: &str) -> String {
    let made = rhwp::doclang::eqedit::convert(script).ok().map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "));
    match made.filter(|s| !s.is_empty() && !s.contains('$')) {
        Some(s) => format!("${s}$"),
        None => format!("`{}`", script.replace(['`', '\n', '\r'], " ").trim()),
    }
}

/// 적은 것을 다시 읽어 정한 글과 견준다.
fn differing(out: &str, want: &[(Option<u8>, String)]) -> u32 {
    let Ok(map) = SourceMap::parse(out.as_bytes()) else { return want.len() as u32 };
    let got: Vec<(Option<u8>, String)> = map
        .blocks()
        .into_iter()
        .map(|b| {
            let level = if let FragKind::Heading { level, .. } = b.kind { Some(level) } else { None };
            let text = match &b.table {
                Some(t) => t.rows.iter().flat_map(|r| &r.cells).map(|c| format!("\u{1F}{}", c.text)).collect(),
                None => b.text,
            };
            (level, text)
        })
        .collect();
    let flat = |v: &[(Option<u8>, String)]| v.iter().map(|x| format!("{:?}{}", x.0, x.1)).collect::<Vec<_>>();
    super::differing(&flat(want), &flat(&got))
}

/// 그림 자리표를 저장할 자리의 주소로 바꾼다. `names`는 그림마다의 상대 경로다.
pub(crate) fn place_pictures(text: &str, names: &[String]) -> String {
    names.iter().enumerate().fold(text.to_owned(), |t, (k, n)| t.replace(&asset_mark(k), &address(n)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 작은 글자는 저마다 한 글자에서만 온다(두 빼기표만 같은 것이 된다). 그래서 옮긴 글을 읽으면 원래 글을 안다.
    #[test]
    fn a_small_letter_tells_which_letter_it_was() {
        for (way, (from, to)) in [1, -1].into_iter().zip(SMALL) {
            assert_eq!(from.chars().count(), to.chars().count());
            let mut seen = BTreeMap::new();
            for c in from.chars() {
                let s = small(c, way).unwrap();
                assert!(s != c && s as u32 != 0xFFFD && small(s, way) == Some(s), "{c}");
                assert!(seen.insert(s, c).is_none_or(|was| (was, c) == ('-', '−')), "{c}");
            }
            assert!(['주', 'z', '*', '.', '０'].iter().all(|c| small(*c, way).is_none()));
            assert_eq!(small(' ', way), Some(' '));
        }
        assert_eq!(small('5', 0), Some('5'));
    }

    /// 표 칸의 수식에 든 `|`는 칸을 가르지 않는다. 표 밖의 수식은 그대로다.
    #[test]
    fn a_bar_in_an_equation_does_not_split_its_cell() {
        let mut core = rhwp::DocumentCore::new_empty();
        core.create_blank_document_native().unwrap();
        core.insert_text_native(0, 0, 0, "밖").unwrap();
        core.insert_equation_native(0, 0, 1, "|x|", 1000, 0).unwrap();
        core.split_paragraph_native(0, 0, 2, None).unwrap();
        core.create_table_native(0, 1, 0, 2, 2).unwrap();
        let held = core.document().sections[0].paragraphs[0].clone();
        let table = core.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.controls);
        let cells = table.filter_map(|c| if let rhwp::model::control::Control::Table(t) = c { Some(&mut t.cells) } else { None }).next().unwrap();
        cells[2].paragraphs[0] = rhwp::model::paragraph::Paragraph { controls: held.controls.iter().filter(|c| matches!(c, rhwp::model::control::Control::Equation(_))).cloned().collect(), text: String::new(), ..held.clone() };
        let bytes = core.export_hwpx_native().unwrap();
        let made = crate::convert::convert_to(&bytes, crate::protocol::DocFormat::Markdown).unwrap();
        let text = String::from_utf8(made.bytes).unwrap();
        let raw = equation("|x|");
        assert!(text.contains(&format!("밖{raw}")), "{text}");
        let rows: Vec<_> = SourceMap::parse(text.as_bytes()).unwrap().blocks().into_iter().filter_map(|b| b.table).collect();
        assert_eq!(rows.len(), 1, "{text}");
        assert!(rows[0].rows.iter().all(|r| r.cells.len() == 2) && rows[0].rows[1].cells[0].text.contains(raw.trim_matches(['$', '`'])), "{text}");
    }
}
