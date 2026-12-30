//! 마크다운 표(GFM): 원문에서 읽기와 고친 표 쓰기.
//!
//! 표 하나가 조각 하나다(`FragKind::Table`). 조각 안에서는 줄마다, 줄 안에서는 칸마다 원문 바이트를 알고(`Cell`), 고친 칸의 글만 바꿔 끼운다.
//! 줄을 넣거나 지우면 그 줄만 생기거나 없어지고, 칸(세로줄)을 넣거나 지우면 모든 줄을 다시 잇되 남은 칸의 바이트는 그대로 가져온다.
//!
//! 칸 안의 줄 나눔은 `<br>`이다(화면 글은 `\n`). 칸 안의 `|`는 코드 안에서도 `\|`로 막는다(GFM이 정한 꼴이다).
//!
//! 쓴 표는 그 표만 다시 파싱해 화면의 표(`Grid`)와 같은지 본다(`write`). 원래 꼴로 써서 어긋나면(줄 앞 `|`가 없는 표의 첫 칸이 비는 따위) 모든 줄에
//! `|`를 갖춘 꼴로 다시 쓰고, 그래도 어긋나면 적을 수 없는 고침이다. 편집 전 검사와 저장이 같은 함수를 부른다.
//!
//! 칸 너비를 맞춰 쓴 원문이면 고친 칸도 그 너비 안에서 맞춘다. 글이 더 길면 그 줄만 길어지고 다른 줄은 건드리지 않는다.
//!
//! 고칠 수 없는 표(조각이 잠긴다): 머리보다 칸이 많은 줄이 있는 표(남는 칸은 보이지 않아 지켜 줄 수 없다), 원문의 칸을 우리가 센 것이 파서와 다른 표.
//! 칸 하나만 잠기는 것: 그림·HTML·참조 링크처럼 줄 안 내용을 읽지 못한 칸.

use std::ops::Range;

use pulldown_cmark::Alignment;

use super::inline::{self, Mark, Read, Rich, CELL};
use super::map::{self, LinkSpan};

/// 칸 글의 가로 자리(세로줄마다).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Align {
    #[default]
    None,
    Left,
    Center,
    Right,
}

impl From<Alignment> for Align {
    fn from(a: Alignment) -> Align {
        match a {
            Alignment::None => Align::None,
            Alignment::Left => Align::Left,
            Alignment::Center => Align::Center,
            Alignment::Right => Align::Right,
        }
    }
}

/// 원문의 칸 하나. 자리는 원문 전체 안의 것이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// `|` 사이의 바이트 전부(앞뒤 빈칸까지). 원문에 없는 칸(줄이 짧다)이면 줄 끝의 빈 범위다.
    pub seg: Range<usize>,
    /// 앞뒤 빈칸을 뗀 내용.
    pub range: Range<usize>,
    /// 화면 글. 줄 나눔은 `\n`이다.
    pub text: String,
    /// 글의 모양 구간. 읽지 못한 칸은 비었다.
    pub runs: Vec<(u32, Mark)>,
    /// 읽지 못한 칸의 링크.
    pub links: Vec<LinkSpan>,
    pub editable: bool,
}

impl Cell {
    pub fn rich(&self) -> Rich {
        Rich::new(self.text.clone(), &self.runs).unwrap_or_else(|| Rich::from(self.text.as_str()))
    }
}

/// 원문의 줄 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// 줄 처음(들여쓰기까지. 첫 줄은 조각의 처음)부터 줄바꿈 앞까지.
    pub line: Range<usize>,
    /// 칸들. 늘 세로줄 수만큼이다.
    pub cells: Vec<Cell>,
    /// 원문에 있는 칸 수.
    written: usize,
    /// 줄 앞과 뒤의 `|`.
    lead: bool,
    trail: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub aligns: Vec<Align>,
    pub rows: Vec<Row>,
    /// 정렬 줄.
    rule: Row,
}

/// 화면의 표: 저장할 모습.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Grid {
    /// 세로줄마다 원본 세로줄(None = 새 줄)과 자리.
    pub cols: Vec<(Option<usize>, Align)>,
    pub rows: Vec<GridRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GridRow {
    /// 원본 줄(None = 새 줄).
    pub from: Option<usize>,
    pub cells: Vec<Rich>,
}

impl Table {
    /// 고치지 않은 모습.
    pub fn grid(&self) -> Grid {
        Grid {
            cols: self.aligns.iter().enumerate().map(|(i, a)| (Some(i), *a)).collect(),
            rows: (0..).zip(&self.rows).map(|(i, r)| GridRow { from: Some(i), cells: r.cells.iter().map(Cell::rich).collect() }).collect(),
        }
    }
}

impl Grid {
    /// 같은 문서의 두 모습이 화면에서 같고 줄과 칸의 원본도 같은가.
    pub(crate) fn same_look(&self, o: &Grid) -> bool {
        self.cols == o.cols
            && self.rows.len() == o.rows.len()
            && self.rows.iter().zip(&o.rows).all(|(a, b)| {
                a.from == b.from && a.cells.len() == b.cells.len() && a.cells.iter().zip(&b.cells).all(|(x, y)| x.same_look(y))
            })
    }

    /// 저장할 때 떼는 모양을 뗀 것(`Rich::tidy`).
    pub fn tidy(&self) -> Grid {
        let rows = self.rows.iter().map(|r| GridRow { from: r.from, cells: r.cells.iter().map(Rich::tidy).collect() }).collect();
        Grid { cols: self.cols.clone(), rows }
    }
}

/// 두 표가 화면에서 같은가(어느 원본에서 왔는지는 보지 않는다).
pub(crate) fn same(a: &Grid, a_links: &[String], b: &Grid, b_links: &[String]) -> bool {
    a.cols.iter().map(|c| c.1).eq(b.cols.iter().map(|c| c.1))
        && a.rows.len() == b.rows.len()
        && a.rows.iter().zip(&b.rows).all(|(x, y)| {
            x.cells.len() == y.cells.len() && x.cells.iter().zip(&y.cells).all(|(p, q)| inline::same(p, a_links, q, b_links))
        })
}

// ───────────────────────── 읽기 ─────────────────────────

/// 파서가 읽은 칸 하나: 화면 글과 줄 안 내용을 읽는 것.
pub(super) struct RawCell {
    pub text: String,
    pub links: Vec<LinkSpan>,
    pub reader: Option<inline::Reader>,
}

/// 읽은 표와 칸마다의 줄 안 내용(고칠 수 있는 칸만).
pub(super) struct Parsed {
    pub table: Table,
    pub reads: Vec<Vec<Option<Read>>>,
    /// 표 전체를 고칠 수 있는가.
    pub sound: bool,
}

fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

fn trim(src: &[u8], r: Range<usize>) -> Range<usize> {
    let (mut a, mut b) = (r.start, r.end);
    while a < b && is_ws(src[a]) {
        a += 1;
    }
    while b > a && is_ws(src[b - 1]) {
        b -= 1;
    }
    a..b
}

/// 줄 하나를 `|`로 나눈다. 앞의 역빗금이 막은 것은 가르지 않는다(파서와 같은 규칙).
fn split_row(src: &str, line: Range<usize>) -> Row {
    let bytes = src.as_bytes();
    let body = trim(bytes, line.clone());
    let bars: Vec<usize> = body.clone().filter(|i| bytes[*i] == b'|' && (*i == 0 || bytes[i - 1] != b'\\')).collect();
    let lead = bars.first() == Some(&body.start) && !body.is_empty();
    let trail = bars.last().is_some_and(|b| b + 1 == body.end && !(lead && bars.len() == 1));
    let mut at = body.start + usize::from(lead);
    let mut segs = Vec::new();
    for b in bars.iter().skip(usize::from(lead)) {
        segs.push(at..*b);
        at = b + 1;
    }
    if !trail && at < body.end {
        segs.push(at..body.end);
    }
    let cell = |seg: Range<usize>| Cell { range: trim(bytes, seg.clone()), seg, text: String::new(), runs: Vec::new(), links: Vec::new(), editable: true };
    Row { line, written: segs.len(), cells: segs.into_iter().map(cell).collect(), lead, trail }
}

/// 줄마다의 범위(줄바꿈 빼고)로 원문의 표를 읽는다. `rows`는 파서가 읽은 줄의 칸들이다. 정렬 줄은 둘째 줄이다.
pub(super) fn read(src: &str, range: Range<usize>, aligns: &[Alignment], rows: Vec<Vec<RawCell>>) -> Option<Parsed> {
    let mut lines = Vec::new();
    let mut at = range.start;
    for line in src.get(range)?.split_inclusive('\n') {
        // 홀로 쓴 CR로 줄을 나눈 표는 읽지 않는다.
        let body = line.trim_end_matches(['\n', '\r']);
        if body.contains('\r') {
            return None;
        }
        lines.push(at..at + body.len());
        at += line.len();
    }
    if lines.len() != rows.len() + 1 {
        return None;
    }
    let mut lines = lines.into_iter().map(|l| split_row(src, l));
    let (head, rule) = (lines.next()?, lines.next()?);
    let n = aligns.len();
    let mut sound = rule.written == n && head.written == n;
    let mut table = Table { aligns: aligns.iter().map(|a| Align::from(*a)).collect(), rows: Vec::with_capacity(rows.len()), rule };
    let mut reads = Vec::with_capacity(rows.len());
    for (mut row, raw) in std::iter::once(head).chain(lines).zip(rows) {
        sound &= row.written <= n && raw.len() == n;
        let end = row.line.end;
        row.cells.truncate(n);
        row.cells.resize(n, Cell { seg: end..end, range: end..end, text: String::new(), runs: Vec::new(), links: Vec::new(), editable: true });
        let mut read = Vec::with_capacity(n);
        for (cell, raw) in row.cells.iter_mut().zip(raw) {
            (cell.text, cell.links) = (raw.text, raw.links);
            if cell.range.is_empty() {
                // 빈 칸. 파서도 비었다고 해야 한다.
                sound &= cell.text.is_empty();
                read.push(Some(Read::default()));
                continue;
            }
            let r = raw.reader.and_then(|r| r.finish(src, &cell.range)).filter(|r| r.rich.text == cell.text && clean(&cell.text));
            cell.editable = r.is_some();
            read.push(r);
        }
        table.rows.push(row);
        reads.push(read);
    }
    Some(Parsed { table, reads, sound })
}

/// 화면에 그대로 보일 수 있는 글인가(줄 나눔과 탭 말고 제어 문자가 없다).
fn clean(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() && c != '\t' && c != '\n')
}

// ───────────────────────── 쓰기 ─────────────────────────

/// 칸 너비를 재는 법: 한글을 두 칸으로 세거나 한 칸으로 센다.
type Measure = fn(&str) -> usize;

fn wide(c: char) -> bool {
    matches!(u32::from(c), 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xA960..=0xA97F | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1FAFF | 0x20000..=0x3FFFD)
}

/// 화면에서 차지하는 너비(한글과 한자는 둘).
pub(crate) fn columns(s: &str) -> usize {
    s.chars().map(|c| 1 + usize::from(wide(c))).sum()
}

fn letters(s: &str) -> usize {
    s.chars().count()
}

/// 맞춰 쓴 표의 세로줄 너비.
struct Fit {
    of: Measure,
    /// 원본 세로줄마다 `|` 사이의 너비.
    widths: Vec<usize>,
}

impl Table {
    /// 모든 줄의 칸 너비가 같게 쓴 표면 그 너비.
    fn fit(&self, src: &str) -> Option<Fit> {
        let rows = || self.rows.iter().chain([&self.rule]);
        if rows().any(|r| r.written != self.aligns.len() || !r.lead || !r.trail) {
            return None;
        }
        [columns as Measure, letters as Measure].into_iter().find_map(|of| {
            let widths: Vec<usize> = self.rule.cells.iter().map(|c| of(&src[c.seg.clone()])).collect();
            rows().all(|r| r.cells.iter().zip(&widths).all(|(c, w)| of(&src[c.seg.clone()]) == *w)).then_some(Fit { of, widths })
        })
    }
}

/// 새로 쓸 칸 하나.
enum Piece<'a> {
    /// 원문 바이트(앞뒤 빈칸까지).
    Kept(&'a str),
    New(String),
}

/// 내용의 앞뒤에 빈칸을 두어 너비 `want`에 맞춘다. 앞뒤로 적어도 한 칸은 둔다.
fn pad(text: &str, want: Option<(Measure, usize)>, align: Align) -> String {
    let have = want.map_or(0, |(of, w)| w.saturating_sub(of(text) + 2));
    let left = match align {
        Align::Right => have,
        Align::Center => have / 2,
        _ => 0,
    };
    format!(" {}{text}{} ", " ".repeat(left), " ".repeat(have - left))
}

fn rule_of(align: Align, width: usize) -> String {
    let dash = |n: usize| "-".repeat(width.saturating_sub(n).max(3));
    match align {
        Align::None => dash(0),
        Align::Left => format!(":{}", dash(1)),
        Align::Right => format!("{}:", dash(1)),
        Align::Center => format!(":{}:", dash(2)),
    }
}

/// 표 하나를 쓰는 데 드는 것.
struct Writer<'a> {
    src: &'a str,
    /// 원래 표(새 표면 없음).
    was: Option<&'a Table>,
    links: &'a [String],
    /// 줄마다 `|`를 앞뒤로 갖춘다.
    full: bool,
    fit: Option<Fit>,
}

impl<'a> Writer<'a> {
    fn cell(&self, row: Option<usize>, col: Option<usize>) -> Option<&'a Cell> {
        self.was?.rows.get(row?)?.cells.get(col?)
    }

    /// 칸 글을 적는다. 원래 칸의 글이 그대로면 `None`.
    fn text(&self, new: &Rich, old: Option<&Cell>) -> Option<Option<String>> {
        let was = old.map(|c| (c.rich(), &self.src[c.range.clone()]));
        if let Some((rich, _)) = &was {
            if inline::same(rich, self.links, new, self.links) {
                return Some(None);
            }
        }
        if new.is_empty() {
            return Some(Some(String::new()));
        }
        let at = inline::Place { head: CELL, eol: "\n", indent: "", brk: inline::SPACES, links: self.links };
        let was = was.as_ref().filter(|(r, _)| !r.is_empty());
        inline::write(new, was.map(|(r, s)| (r, *s)), &at).map(Some)
    }

    fn width(&self, col: Option<usize>) -> Option<(Measure, usize)> {
        let f = self.fit.as_ref()?;
        f.widths.get(col?).map(|w| (f.of, *w))
    }

    /// 칸들을 한 줄로 잇는다.
    fn line(&self, pieces: &[Piece], lead: bool, trail: bool) -> String {
        let mut out = String::new();
        let last = pieces.len().saturating_sub(1);
        for (i, p) in pieces.iter().enumerate() {
            let text = match p {
                Piece::Kept(s) => s,
                Piece::New(s) => s.as_str(),
            };
            if i > 0 || lead {
                out.push('|');
            }
            // 가장자리에 있던 칸은 빈칸 없이 썼을 수 있다. 가운데로 오면 읽기 좋게 띄운다.
            let bare = text.is_empty() || !text.starts_with([' ', '\t']) || !text.ends_with([' ', '\t']);
            let edge = (i == 0 && !lead, i == last && !trail);
            if edge.0 || edge.1 || (bare && matches!(p, Piece::New(_))) {
                let t = text.trim_matches([' ', '\t']);
                out.push_str(&match edge {
                    (true, true) => t.to_owned(),
                    (true, false) => format!("{t} "),
                    (false, true) => format!(" {t}"),
                    _ => pad(t, None, Align::None),
                });
            } else {
                out.push_str(text);
            }
        }
        if trail {
            out.push('|');
        }
        out
    }

    /// 원본의 줄 `r`에서 바뀐 칸만 바꿔 끼운다. 칸 수와 차례가 그대로일 때만.
    fn patched(&self, r: &Row, row: usize, new: &GridRow) -> Option<String> {
        let mut out = String::new();
        let mut at = r.line.start;
        for (i, text) in new.cells.iter().enumerate() {
            let cell = &r.cells[i];
            let Some(text) = self.text(text, self.cell(Some(row), Some(i)))? else { continue };
            if i >= r.written {
                return None; // 원문에 없던 칸이 생겼다: 줄을 새로 잇는다.
            }
            out.push_str(&self.src[at..cell.seg.start]);
            let (lead, tail) = (&self.src[cell.seg.start..cell.range.start], &self.src[cell.range.end..cell.seg.end]);
            match self.width(Some(i)) {
                Some(w) => out.push_str(&pad(&text, Some(w), self.was?.aligns[i])),
                // 비어 있던 칸은 앞의 빈칸이 곧 칸 전체다.
                None if cell.range.is_empty() => {
                    let (first, last) = (i == 0 && !r.lead, i + 1 == r.written && !r.trail);
                    out.push_str(&format!("{}{text}{}", if first { "" } else { " " }, if last { "" } else { " " }));
                }
                None => {
                    out.push_str(lead);
                    out.push_str(&text);
                    out.push_str(tail);
                }
            }
            at = cell.seg.end;
        }
        out.push_str(&self.src[at..r.line.end]);
        Some(out)
    }

    fn row(&self, g: &Grid, row: &GridRow, same_cols: bool) -> Option<String> {
        let was = row.from.and_then(|r| self.was?.rows.get(r));
        if let (Some(r), true, false) = (was, same_cols, self.full) {
            if let Some(line) = self.patched(r, row.from?, row) {
                return Some(line);
            }
        }
        let mut pieces = Vec::with_capacity(row.cells.len());
        for (text, (col, align)) in row.cells.iter().zip(&g.cols) {
            let cell = self.cell(row.from, *col);
            pieces.push(match (self.text(text, cell)?, cell) {
                (None, Some(c)) if !c.seg.is_empty() && !(self.full && self.tight(&c.seg)) => Piece::Kept(&self.src[c.seg.clone()]),
                (None, Some(c)) => Piece::New(pad(&self.src[c.range.clone()], self.width(*col), *align)),
                (t, _) => Piece::New(pad(&t.unwrap_or_default(), self.width(*col), *align)),
            });
        }
        let (lead, trail) = self.bars();
        Some(self.line(&pieces, lead, trail))
    }

    /// 앞이나 뒤에 빈칸 없이 쓴 칸인가.
    fn tight(&self, seg: &Range<usize>) -> bool {
        let s = &self.src[seg.clone()];
        !s.starts_with([' ', '\t']) || !s.ends_with([' ', '\t'])
    }

    /// 줄 앞뒤에 `|`를 두는가: 원래 표의 머리를 따른다.
    fn bars(&self) -> (bool, bool) {
        match self.was.and_then(|t| t.rows.first()).filter(|_| !self.full) {
            Some(r) => (r.lead, r.trail),
            None => (true, true),
        }
    }

    fn rule(&self, g: &Grid, same_cols: bool) -> String {
        let same = |i: usize| self.was.is_some_and(|t| t.aligns.get(i) == g.cols.get(i).map(|c| &c.1));
        if let (Some(t), true, false) = (self.was, same_cols && (0..g.cols.len()).all(same), self.full) {
            return self.src[t.rule.line.clone()].to_owned();
        }
        let pieces: Vec<Piece> = g
            .cols
            .iter()
            .map(|(from, align)| {
                let kept = from.and_then(|c| self.was?.rule.cells.get(c).filter(|_| self.was.is_some_and(|t| t.aligns[c] == *align)));
                match kept {
                    Some(c) if !(self.full && self.tight(&c.seg)) => Piece::Kept(&self.src[c.seg.clone()]),
                    _ => {
                        // 원래 `|---|`처럼 붙여 쓴 표면 붙여 쓴다.
                        let tight = self.was.is_some_and(|t| t.rule.cells.iter().all(|c| c.seg == c.range) && t.rule.lead);
                        let width = self.width(*from).map_or(3, |(_, w)| w);
                        let text = rule_of(*align, if tight { width } else { width.saturating_sub(2) });
                        if tight { Piece::New(text) } else { Piece::New(format!(" {text} ")) }
                    }
                }
            })
            .collect();
        let (lead, trail) = self.was.filter(|_| !self.full).map_or((true, true), |t| (t.rule.lead, t.rule.trail));
        let mut out = self.line(&pieces, lead, trail);
        // `line`은 새 칸에 빈칸을 두른다. 붙여 쓴 정렬 줄이면 뗀다.
        if self.was.is_some_and(|t| t.rule.cells.iter().all(|c| c.seg == c.range) && t.rule.lead) {
            out.retain(|c| c != ' ');
        }
        out
    }

    fn table(&self, g: &Grid, eol: &str) -> Option<String> {
        let same_cols = self.was.is_some_and(|t| t.aligns.len() == g.cols.len() && g.cols.iter().enumerate().all(|(i, c)| c.0 == Some(i)));
        let mut lines = Vec::with_capacity(g.rows.len() + 1);
        for r in &g.rows {
            lines.push(self.row(g, r, same_cols)?);
        }
        lines.insert(1, self.rule(g, same_cols));
        // 조각은 첫 줄의 들여쓰기 뒤에서 시작한다. 첫 줄이 바뀌었을 수 있으므로 그 줄의 들여쓰기를 뗀다.
        lines[0] = lines[0].trim_start_matches([' ', '\t']).to_owned();
        Some(lines.join(eol))
    }
}

/// 이 원문(표 하나)을 읽으면 화면의 표 `g`와 같은가.
fn reads_as(text: &str, g: &Grid, links: &[String]) -> bool {
    map::table_alone(text).is_some_and(|(t, own)| same(&t.grid(), &own, g, links))
}

/// 고친 표를 적는다. `was`는 원래 표와 그것이 든 원문 전체다(새 표면 없음). 적을 수 없으면 `None`.
pub(crate) fn write(g: &Grid, was: Option<(&Table, &str)>, links: &[String], eol: &str) -> Option<String> {
    if g.cols.is_empty() || g.rows.is_empty() || g.rows.iter().any(|r| r.cells.len() != g.cols.len()) {
        return None;
    }
    let src = was.map_or("", |w| w.1);
    [false, true].into_iter().find_map(|full| {
        let was = was.map(|w| w.0);
        let w = Writer { src, was, links, full, fit: was.and_then(|t| t.fit(src)) };
        w.table(g, eol).filter(|out| reads_as(out, g, links))
    })
}
