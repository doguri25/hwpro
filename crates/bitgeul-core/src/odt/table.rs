//! ODT 표 읽기. `table:table` 조각 하나를 칸마다 나눠 읽어 화면의 진짜 표로 옮기고(`build`), 고칠 수 있는 칸마다 그 안쪽만 덮는
//! 작은 지도(`OdtCell::map`)를 준다. 칸 안의 문단 고치기·더하기·빼기·다시 묶기는 본문과 같은 코드(`blocks.rs`·`write.rs`)가 이 지도
//! 위에서 한다. 표의 나머지 바이트(칸 태그, 덮인 칸, 열 정의)는 건드리지 않는다.
//!
//! 원문의 칸 요소 하나(`OdtCell`)와 화면의 칸 하나(`GridCell`)는 다르다: 되풀이(`number-rows-repeated`·`number-columns-repeated`)는
//! 요소 하나를 화면 칸 여럿으로 펴서 보인다.
//!
//! 통째로 잠그는 칸(`OdtCell::locked`):
//! - 되풀이되는 칸: 한 곳만 고칠 수 없다.
//! - 표·목록·그림 따위 문단이 아닌 것이 바로 안에 있거나, 문단 안에 그리기 개체가 든 칸.
//! - 값을 지닌 칸: `office:value-type`이 `string`이 아니거나 `office:*value`·`table:formula`가 있는 칸. 읽는 쪽은 글이 아니라 값을
//!   믿으므로(ODF 1.3 19.385) 글만 고치면 파일의 값은 옛것이다. LibreOffice 24.2는 숫자 서식이 걸린 칸과 `office:string-value`가 든
//!   칸을 열 때 고친 글을 버리고 값에서 글을 다시 만든다. 값을 글에서 지어내지도, 칸을 글 칸으로 바꾸지도 않는다(그 칸을 쓰는 셈식이
//!   달라진다).
//! - 보호된 칸·표(`table:protected`).
//!
//! 문단 하나만 잠그는 것(줄바꿈·각주·필드·책갈피가 든 문단)은 본문과 같다(`Frag::editable`).
//!
//! 표로 옮기지 않는 표(`read`가 `None`)는 예전처럼 글만 보이는 잠긴 조각이다: 칸이 어긋난 표(합친 칸 밑에 덮이지 않은 칸이 있음, 온통
//! 덮인 줄), 모르는 요소가 든 표, `MAX_COLS`·`MAX_CELL_PARAS`를 넘는 표, 빈 표. 구역(`text:section`) 안의 표도 구역과 함께 잠긴다.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use super::read::{Collect, Flow, FragKind, Head, Namespaces, OdtMap, Span};
use super::scan::{Ev, EvKind, Walker};
use crate::engine::{BuildCell, BuildTable, Columns, Wide};
use crate::protocol::ErrorCode;

/// 표로 옮기는 열 수 한도. 넘으면 글로만 보인다(A4 폭에 글자가 들어가지 않는다).
pub const MAX_COLS: usize = 64;
/// 문서의 표를 모두 합친 칸 문단 수(되풀이를 편 수) 한도. rhwp가 문서를 짓고 여는 시간이 칸 문단 수의 제곱으로 늘어 5천 개면 2초 남짓,
/// 2만 개면 40초쯤이다. 앞의 표부터 세고, 넘치는 표는 글로만 보인다.
pub const MAX_CELL_PARAS: usize = 5_000;

/// 원문의 칸 요소 하나(`table:table-cell`).
#[derive(Debug, Clone)]
pub struct OdtCell {
    /// 요소 전체.
    pub range: Range<usize>,
    /// 여는 태그(빈 요소면 `/>`까지).
    pub open_tag: Range<usize>,
    /// 여는 태그 뒤부터 닫는 태그 앞까지. 빈 요소면 `range.end`의 빈 범위다.
    pub inner_range: Range<usize>,
    pub empty_element: bool,
    pub qname: String,
    /// `table:style-name`.
    pub style: Option<String>,
    /// 칸 전체를 고칠 수 없다(머리 설명).
    pub locked: bool,
    /// 화면에 보이지 않는 것(그림, 각주, 메모)이 들었다. 그 줄이나 칸을 말없이 지우지 않는다.
    pub unseen: bool,
    /// 칸 안쪽만 덮는 지도(범위는 `content.xml` 안의 자리).
    pub map: Arc<OdtMap>,
}

/// 화면의 칸 하나. 줄 차례, 줄 안에서는 열 차례다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridCell {
    pub row: u16,
    pub col: u16,
    pub row_span: u16,
    pub col_span: u16,
    /// 이 칸을 그린 칸 요소(`OdtTable::cells` 안의 자리). 모자란 자리를 채운 빈 칸이면 `None`.
    pub cell: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct OdtTable {
    pub rows: u16,
    pub cols: u16,
    pub grid: Vec<GridCell>,
    pub cells: Vec<OdtCell>,
    /// 열마다의 너비(HU). 하나라도 모르면 빈 목록.
    widths: Vec<u32>,
    /// 표의 너비와, 정의가 있는 열마다의 너비(모두 비율로 적혔으면 비율).
    wide: Wide,
    defined: Vec<Option<u32>>,
    /// 줄과 열의 정의가 원문의 어디에 있는가(`reshape.rs`).
    pub(super) frame: Frame,
}

/// 표의 짜임을 이루는 요소들의 자리(`content.xml` 안, 문서 차례).
#[derive(Debug, Clone, Default)]
pub(super) struct Frame {
    pub columns: Vec<Part>,
    pub rows: Vec<RowPart>,
    /// 줄이나 열 정의를 묶는 요소(`table:table-header-rows` 따위). 안이 모두 없어지면 함께 없앤다.
    pub groups: Vec<Group>,
    /// 셈식이 든 칸이 있는가. 줄이나 칸이 밀리면 셈식이 다른 칸을 가리키므로 짜임을 바꾸지 않는다.
    pub formula: bool,
    /// 보호된 표나 칸이 있는가. 줄이나 칸을 지우면 보호된 것이 없어지므로 짜임을 바꾸지 않는다.
    pub guarded: bool,
}

/// 되풀이될 수 있는 요소 하나.
#[derive(Debug, Clone)]
pub(super) struct Part {
    pub range: Range<usize>,
    pub open_tag: Range<usize>,
    pub repeat: usize,
    /// 안쪽 묶음(`Frame::groups`).
    pub group: Option<usize>,
}

#[derive(Debug, Clone)]
pub(super) struct RowPart {
    pub row: Part,
    pub qname: String,
    /// 칸 요소들(덮인 칸까지)과 그 칸(`OdtTable::cells`. 덮인 칸이면 `None`).
    pub slots: Vec<(Part, Option<usize>)>,
}

#[derive(Debug, Clone)]
pub(super) struct Group {
    pub range: Range<usize>,
    pub parent: Option<usize>,
}

impl OdtTable {
    pub(super) fn set_rewritable(&mut self, yes: bool) {
        for m in self.cells.iter_mut().filter_map(|c| Arc::get_mut(&mut c.map)) {
            m.set_rewritable(yes);
        }
    }

    /// 화면에 지을 표.
    pub(super) fn build(&self) -> BuildTable {
        let paras = |c: usize| self.cells[c].map.blocks().into_iter().map(|(_, b)| b).collect();
        let cells = self.grid.iter().map(|g| BuildCell {
            row: g.row,
            col: g.col,
            row_span: g.row_span,
            col_span: g.col_span,
            paras: g.cell.map(paras).unwrap_or_default(),
            runs: Vec::new(),
            align: Default::default(),
        });
        BuildTable { rows: self.rows, cols: self.cols, widths: self.widths.clone(), cells: cells.collect(), marked: false }
    }

    /// 표의 너비와 열 정의.
    pub(crate) fn columns(&self) -> Columns {
        Columns { wide: self.wide, cols: self.defined.clone(), starts: self.grid.iter().map(|g| g.col).collect() }
    }
}

/// 문서 머리의 자동 스타일에서 읽은 표와 열의 너비.
#[derive(Default)]
pub(super) struct Widths {
    /// 지금 열린 열이나 표 스타일의 이름.
    open: Option<String>,
    by_style: HashMap<String, u32>,
    /// 열 스타일의 `style:rel-column-width`(`1000*`). 너비보다 앞선다.
    ratios: HashMap<String, u32>,
    tables: HashMap<String, Wide>,
}

impl Widths {
    /// 머리의 여는 태그마다 부른다.
    pub fn note(&mut self, name: &str, attrs: &[(String, String)]) {
        match name {
            "style:style" => {
                self.open = attr(attrs, "style:name").filter(|_| matches!(attr(attrs, "style:family"), Some("table-column" | "table"))).map(str::to_owned);
            }
            "style:table-column-properties" => {
                if let (Some(n), Some(w)) = (&self.open, attr(attrs, "style:column-width").and_then(length)) {
                    self.by_style.insert(n.clone(), w);
                }
                let ratio = attr(attrs, "style:rel-column-width").and_then(|v| v.strip_suffix('*')?.trim().parse().ok()).filter(|r| (1..=10_000_000).contains(r));
                if let (Some(n), Some(r)) = (&self.open, ratio) {
                    self.ratios.insert(n.clone(), r);
                }
            }
            "style:table-properties" => self.tables.extend(self.open.clone().map(|n| (n, wide(attrs)))),
            _ => {}
        }
    }
}

/// 표 스타일이 정하는 너비(LibreOffice와 같다): 자리(`table:align`)를 왼쪽·가운데·오른쪽으로 정한 표만 적힌 너비이고, 나머지는 글 너비를 채운다.
fn wide(attrs: &[(String, String)]) -> Wide {
    let side = |name| attr(attrs, name).or(attr(attrs, "fo:margin")).and_then(length).unwrap_or(0);
    match attr(attrs, "table:align") {
        Some("left" | "center" | "right") => {
            let part = attr(attrs, "style:rel-width").and_then(|v| v.strip_suffix('%')?.trim().parse::<f64>().ok());
            let part = part.filter(|p| (0.01..=100.0).contains(p)).map(|p| Wide::Part((p * 100.0).round() as u32));
            part.or(attr(attrs, "style:width").and_then(length).map(Wide::Hu)).unwrap_or(Wide::Fill(0))
        }
        Some("margins") => Wide::Fill(side("fo:margin-left").saturating_add(side("fo:margin-right"))),
        _ => Wide::Fill(0),
    }
}

/// ODF 길이(`2.5cm`) → HU(1인치 = 7200).
fn length(v: &str) -> Option<u32> {
    let unit = v.find(|c: char| c.is_ascii_alphabetic())?;
    let per = match &v[unit..] {
        "cm" => 7200.0 / 2.54,
        "mm" => 7200.0 / 25.4,
        "in" => 7200.0,
        "pt" => 100.0,
        "pc" => 1200.0,
        "px" => 75.0,
        _ => return None,
    };
    let hu = v[..unit].trim().parse::<f64>().ok()? * per;
    (1.0..1e7).contains(&hu).then_some(hu.round() as u32)
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.trim())
}

/// 되풀이·합치기 수(없거나 틀리면 1).
fn count(attrs: &[(String, String)], name: &str) -> usize {
    attr(attrs, name).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1)
}

fn protected(attrs: &[(String, String)]) -> bool {
    attr(attrs, "table:protected") == Some("true")
}

/// 글과 따로 노는 값을 지닌 칸인가.
fn has_value(attrs: &[(String, String)]) -> bool {
    attrs.iter().any(|(n, v)| match n.as_str() {
        "office:value-type" => v.trim() != "string",
        "office:value" | "office:date-value" | "office:time-value" | "office:boolean-value" | "office:string-value" => true,
        "table:formula" => true,
        _ => false,
    })
}

/// 줄 안의 칸 자리들.
struct Slot {
    /// 덮인 칸이면 `None`.
    cell: Option<usize>,
    repeat: usize,
    /// (줄, 열).
    span: (usize, usize),
}

struct Row {
    repeat: usize,
    slots: Vec<Slot>,
}

/// 읽고 있는 칸.
struct Open<'s> {
    start: usize,
    open_tag: Range<usize>,
    qname: String,
    style: Option<String>,
    locked: bool,
    unseen: bool,
    ns: Namespaces,
    flow: Flow<'s>,
    depth: usize,
}

/// 표 조각(`range`)을 읽는다. 표로 옮길 수 없으면 `None`(머리 설명). `room`은 문서에 남은 칸 문단 수다.
pub(super) fn read(
    head: &Head,
    ns: &Namespaces,
    range: Range<usize>,
    widths: &Widths,
    room: &mut usize,
) -> Result<Option<OdtTable>, ErrorCode> {
    let base = range.start;
    let src = head.xml.get(range).ok_or(ErrorCode::Corrupt)?;
    let mut w = Walker::with_ns(src, ns);
    let mut columns: Vec<Option<u32>> = Vec::new();
    let mut ratios: Vec<Option<u32>> = Vec::new();
    let mut wide = Wide::Fill(0);
    let mut rows: Vec<Row> = Vec::new();
    let mut cells: Vec<OdtCell> = Vec::new();
    let mut all_locked = false;
    let mut open: Option<Open> = None;
    // 읽지 않고 지나가는 요소의 깊이와, 그것이 열 정의나 덮인 칸인가.
    let mut skip: Option<(usize, bool)> = None;
    let mut frame = Frame::default();
    // 열려 있는 줄과 묶음의 (깊이, 묶음 번호. 줄이면 None).
    let mut inside: Vec<(usize, Option<usize>)> = Vec::new();
    while let Some(ev) = w.next_ev()? {
        let ev = shift(ev, base);
        if let Some((d, part)) = skip {
            if matches!(ev.kind, EvKind::Close { .. }) && ev.depth == d {
                skip = None;
                if part {
                    frame.end_part(ev.range.end);
                }
            }
            continue;
        }
        if let Some(o) = open.as_mut() {
            if ev.depth > o.depth {
                // 문단 안의 그림도 칸을 잠근다. 문단이 아닌 것이 바로 안에 있는지는 다 읽고 본다.
                if let EvKind::Open { name, .. } = &ev.kind {
                    o.locked |= name.starts_with("draw:") || name.starts_with("dr3d:");
                    o.unseen |= Collect::skipped(name);
                }
                o.flow.take(&head.xml, &ev)?;
                continue;
            }
            if let Some(o) = open.take() {
                frame.end_part(ev.range.end);
                cells.push(close(head, o, ev.range));
            }
            continue;
        }
        if matches!(ev.kind, EvKind::Close { .. }) {
            if let Some((_, group)) = inside.pop_if(|(d, _)| *d == ev.depth) {
                match group {
                    Some(g) => frame.groups[g].range.end = ev.range.end,
                    None => frame.rows.iter_mut().next_back().into_iter().for_each(|r| r.row.range.end = ev.range.end),
                }
            }
            continue;
        }
        let EvKind::Open { qname, name, attrs, empty } = &ev.kind else { continue };
        let group = inside.iter().rev().find_map(|(_, g)| *g);
        let part = |repeat| Part { range: ev.range.clone(), open_tag: ev.range.clone(), repeat, group };
        match name.as_str() {
            _ if ev.depth == 0 => {
                all_locked = protected(attrs);
                frame.guarded = all_locked;
                wide = attr(attrs, "table:style-name").and_then(|s| widths.tables.get(s)).copied().unwrap_or(wide);
            }
            "table:table-columns" | "table:table-header-columns" | "table:table-column-group" | "table:table-rows"
            | "table:table-header-rows" | "table:table-row-group" => {
                if !*empty {
                    inside.push((ev.depth, Some(frame.groups.len())));
                }
                frame.groups.push(Group { range: ev.range.clone(), parent: group });
            }
            "table:table-column" => {
                let n = count(attrs, "table:number-columns-repeated").min(MAX_COLS + 1);
                let of = |by: &HashMap<String, u32>| attr(attrs, "table:style-name").and_then(|s| by.get(s)).copied();
                if columns.len() <= MAX_COLS {
                    columns.extend(std::iter::repeat_n(of(&widths.by_style), n));
                    ratios.extend(std::iter::repeat_n(of(&widths.ratios), n));
                }
                skip = (!*empty).then_some((ev.depth, true));
                frame.columns.push(part(count(attrs, "table:number-columns-repeated")));
            }
            "table:table-row" => {
                let repeat = count(attrs, "table:number-rows-repeated");
                rows.push(Row { repeat, slots: Vec::new() });
                frame.rows.push(RowPart { row: part(repeat), qname: qname.clone(), slots: Vec::new() });
                if !*empty {
                    inside.push((ev.depth, None));
                }
            }
            "table:covered-table-cell" | "table:table-cell" => {
                let Some(row) = rows.last_mut() else { return Ok(None) };
                let repeat = count(attrs, "table:number-columns-repeated");
                let mut slot = Slot { cell: None, repeat, span: (1, 1) };
                let covered = name == "table:covered-table-cell";
                if let Some(r) = frame.rows.last_mut() {
                    r.slots.push((part(repeat), (!covered).then_some(cells.len())));
                }
                frame.formula |= attr(attrs, "table:formula").is_some();
                frame.guarded |= protected(attrs);
                if covered {
                    skip = (!*empty).then_some((ev.depth, true));
                    row.slots.push(slot);
                    continue;
                }
                slot.cell = Some(cells.len());
                slot.span = (count(attrs, "table:number-rows-spanned"), count(attrs, "table:number-columns-spanned"));
                row.slots.push(slot);
                let here = w.ns_in_scope();
                let o = Open {
                    start: ev.range.start,
                    open_tag: ev.range.clone(),
                    qname: qname.clone(),
                    style: attr(attrs, "table:style-name").map(str::to_owned),
                    locked: all_locked || row.repeat > 1 || repeat > 1 || protected(attrs) || has_value(attrs),
                    unseen: false,
                    // 이름공간은 쌓이기만 하므로 수가 같으면 같은 것이다.
                    ns: if here.len() == ns.len() { ns.clone() } else { here.into() },
                    flow: Flow::new(ev.range.end, ev.depth + 1),
                    depth: ev.depth,
                };
                if *empty {
                    let end = o.open_tag.end;
                    cells.push(close(head, o, end..end));
                } else {
                    open = Some(o);
                }
            }
            "text:soft-page-break" | "table:title" | "table:desc" | "office:forms" => skip = (!*empty).then_some((ev.depth, false)),
            _ => return Ok(None),
        }
    }
    let Some((n_rows, n_cols, grid)) = grid(&rows) else { return Ok(None) };
    let shown = |c: &OdtCell| c.map.spans.iter().filter(|s| matches!(s, Span::Frag(f) if f.shown)).count();
    let paras: usize = grid.iter().map(|g| g.cell.map_or(1, |c| shown(&cells[c]).max(1))).sum();
    let Some(left) = room.checked_sub(paras) else { return Ok(None) };
    *room = left;
    let widths: Option<Vec<u32>> = (0..n_cols).map(|c| columns.get(c).copied().flatten()).collect();
    let mut defined = if ratios.iter().all(Option::is_some) { ratios } else { columns };
    defined.truncate(n_cols);
    Ok(Some(OdtTable { rows: n_rows as u16, cols: n_cols as u16, grid, cells, widths: widths.unwrap_or_default(), wide, defined, frame }))
}

impl Frame {
    /// 마지막에 연 열 정의나 칸이 `end`에서 닫혔다.
    fn end_part(&mut self, end: usize) {
        let slot = self.rows.last_mut().and_then(|r| r.slots.last_mut()).map(|s| &mut s.0);
        if let Some(p) = slot.or(self.columns.last_mut()) {
            p.range.end = end;
        }
    }
}

/// 표 조각 안의 자리를 `content.xml` 안의 자리로.
fn shift(mut ev: Ev, base: usize) -> Ev {
    let up = |r: &Range<usize>| r.start + base..r.end + base;
    ev.range = up(&ev.range);
    if let EvKind::CData { inner } = &mut ev.kind {
        *inner = up(inner);
    }
    ev
}

/// 다 읽은 칸. `tail`은 닫는 태그(빈 요소면 빈 범위).
fn close(head: &Head, o: Open, tail: Range<usize>) -> OdtCell {
    let map = OdtMap::cell(head, o.ns, o.flow, tail.start);
    let other = map.spans.iter().any(|s| matches!(s, Span::Frag(f) if f.shown && f.kind == FragKind::Locked));
    OdtCell {
        range: o.start..tail.end,
        inner_range: o.open_tag.end..tail.start,
        empty_element: tail.is_empty(),
        open_tag: o.open_tag,
        qname: o.qname,
        style: o.style,
        locked: o.locked || other,
        unseen: o.unseen,
        map: Arc::new(map),
    }
}

/// 줄들을 화면 칸으로 편다: (줄 수, 열 수, 칸들).
fn grid(rows: &[Row]) -> Option<(usize, usize, Vec<GridCell>)> {
    let n_rows = rows.iter().fold(0usize, |n, r| n.saturating_add(r.repeat));
    let n_cols = rows.iter().map(|r| r.slots.iter().fold(0usize, |n, s| n.saturating_add(s.repeat))).max()?;
    if n_cols == 0 || n_cols > MAX_COLS || n_rows.saturating_mul(n_cols) > MAX_CELL_PARAS {
        return None;
    }
    let mut taken = vec![false; n_rows * n_cols];
    let mut out = Vec::new();
    let mut r = 0;
    for row in rows {
        for _ in 0..row.repeat {
            let before = out.len();
            let slots = row.slots.iter().flat_map(|s| std::iter::repeat_n(Some(s), s.repeat));
            for (c, slot) in slots.chain(std::iter::repeat(None)).take(n_cols).enumerate() {
                let covered = taken[r * n_cols + c];
                let (cell, span) = match slot.map(|s| (s.cell, s.span)) {
                    // 합친 칸 밑에 또 칸이 있다.
                    Some((Some(_), _)) if covered => return None,
                    Some((Some(i), span)) => (Some(i), span),
                    _ if covered => continue,
                    _ => (None, (1, 1)),
                };
                let (rs, cs) = (span.0.min(n_rows - r), span.1.min(n_cols - c));
                for y in r..r + rs {
                    for t in &mut taken[y * n_cols + c..y * n_cols + c + cs] {
                        if std::mem::replace(t, true) {
                            return None;
                        }
                    }
                }
                out.push(GridCell { row: r as u16, col: c as u16, row_span: rs as u16, col_span: cs as u16, cell });
            }
            if out.len() == before {
                return None;
            }
            r += 1;
        }
    }
    Some((n_rows, n_cols, out))
}
