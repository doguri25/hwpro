//! ODT 표의 줄과 칸을 넣고 뺀 모습 쓰기.
//!
//! 화면의 표(`TableShape`)는 지금 칸마다 원본 화면 칸(`OdtTable::grid` 안의 자리)을 안다. 새 `table:table` 요소는 원문을 앞에서부터 옮기며
//! 짓는다: 열 정의와 줄 요소만 다시 놓고 그 사이의 바이트(여는 태그, 묶음 태그, 빈칸, 설명)는 그대로다.
//!
//! - 칸이 하나도 달라지지 않은 줄은 원문 바이트 그대로다. 되풀이되는 줄에서 일부만 남으면 되풀이 수만 고친다.
//! - 달라진 줄(칸을 넣거나 뺐거나 합친 칸이 늘고 준 줄)은 여는 태그를 두고 칸을 다시 늘어놓는다. 남은 칸은 여는 태그와 안쪽을 그대로 쓰고 합친
//!   수만 고친다. 되풀이되던 칸은 이어진 것끼리 다시 되풀이로 묶는다.
//! - 새 칸은 가장 가까운 칸의 칸 스타일과 첫 문단의 스타일을 이어받는다. 값(`office:value`)은 베끼지 않는다. 새 줄은 이웃 줄의 줄 스타일을 쓴다.
//! - 새 열은 왼쪽 열의 정의를 함께 쓴다(되풀이 수가 는다). 표의 너비는 표 스타일에 있어, 읽는 프로그램이 열 너비를 그 안에 맞춘다.
//! - 묶음(제목 줄 따위)은 안의 줄이 모두 없어지면 함께 없앤다.
//!
//! 짓고 나면 그 표만 다시 읽어 화면의 표와 견준다(`check`). 셈식이 든 표는 받지 않는다: 줄이 밀리면 셈식이 다른 칸을 가리킨다.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::blocks::{cell_bytes, ids, new_cell_paras, open_cell, Model, OdtEdits};
use super::ink::{self, Dyes, Inks};
use super::look::Styles;
use super::read::{Frag, OdtMap};
use super::scan::{attr_spans, local};
use super::table::{Frame, OdtTable, Part, RowPart};
use crate::engine::grid;
use crate::protocol::ErrorCode;

const UNSUPPORTED: ErrorCode = ErrorCode::OdtEditUnsupported;

/// 화면의 표: 줄과 칸을 넣고 뺀 뒤의 모습.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableShape {
    pub rows: u16,
    pub cols: u16,
    /// 칸들. 줄 차례, 줄 안에서는 열 차례다.
    pub cells: Vec<ShapeCell>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeCell {
    pub row: u16,
    pub col: u16,
    pub row_span: u16,
    pub col_span: u16,
    /// 원본 화면 칸(`OdtTable::grid`). 새 칸이면 `None`.
    pub from: Option<usize>,
    /// 새 칸의 문단 글들.
    pub paras: Vec<String>,
    /// 새 칸의 문단마다 글자의 모양. 모르면 비었다.
    pub inks: Vec<Inks>,
    /// 새 표의 칸 문단마다 화면에 보이는 문단 스타일. 모르면 `None`이거나 비었다(줄이나 칸을 넣은 표의 새 칸은 이웃 칸을 따른다).
    pub models: Vec<Option<Model>>,
}

impl TableShape {
    /// 고치지 않은 모습.
    pub fn of(t: &OdtTable) -> TableShape {
        let cells = t.grid.iter().enumerate().map(|(i, g)| ShapeCell {
            row: g.row,
            col: g.col,
            row_span: g.row_span,
            col_span: g.col_span,
            from: Some(i),
            paras: Vec::new(),
            inks: Vec::new(),
            models: Vec::new(),
        });
        TableShape { rows: t.rows, cols: t.cols, cells: cells.collect() }
    }

    /// 자리마다 그곳을 덮는 칸.
    pub(super) fn cover(&self) -> Option<Vec<usize>> {
        let (rows, cols) = (usize::from(self.rows), usize::from(self.cols));
        let mut out = vec![usize::MAX; rows * cols];
        for (i, c) in self.cells.iter().enumerate() {
            for r in usize::from(c.row)..usize::from(c.row) + usize::from(c.row_span) {
                for k in usize::from(c.col)..usize::from(c.col) + usize::from(c.col_span) {
                    let at = out.get_mut(r * cols + k).filter(|_| k < cols)?;
                    if std::mem::replace(at, i) != usize::MAX {
                        return None;
                    }
                }
            }
        }
        out.iter().all(|i| *i != usize::MAX).then_some(out)
    }
}

/// 짓는 데 드는 것.
struct Maker<'a> {
    map: &'a OdtMap,
    dyes: &'a Dyes<'a>,
    xml: &'a str,
    t: &'a OdtTable,
    edits: &'a OdtEdits,
    frag: usize,
    shape: &'a TableShape,
    cover: Vec<usize>,
    /// 지금 줄마다 원본 화면 줄, 지금 열마다 원본 열. 새 것이면 `None`.
    rows: Vec<Option<usize>>,
    cols: Vec<Option<usize>>,
    /// 원본 화면 줄마다 줄 요소(`Frame::rows`)의 자리.
    row_of: Vec<usize>,
    /// 원본 화면 줄마다 (열 → 칸 요소).
    slot_of: Vec<Vec<Option<usize>>>,
}

/// 한 방향의 지금 자리마다 원본 자리(`grid::lineage`).
fn lineage(n: usize, cells: &[ShapeCell], now: impl Fn(&ShapeCell) -> usize, was: impl Fn(usize) -> usize) -> Vec<Option<usize>> {
    grid::lineage(n, cells.iter().filter_map(|c| Some((now(c), was(c.from?)))))
}

/// 태그의 속성 `name`(접두어 뺀 이름)의 값을 바꾸거나 뺀다. 없던 속성은 접두어 `prefix`로 더한다.
fn with_attr(tag: &str, prefix: &str, name: &str, value: Option<usize>) -> String {
    let old = attr_spans(tag).into_iter().find(|(n, _)| {
        let n = &tag[n.clone()];
        local(n) == name && n.split_once(':').map(|x| x.0) == Some(prefix)
    });
    let new = value.map(|v| format!("{prefix}:{name}=\"{v}\""));
    match (old, new) {
        (Some((_, r)), Some(new)) => format!("{}{new}{}", &tag[..r.start], &tag[r.end..]),
        (Some((_, r)), None) => format!("{}{}", tag[..r.start].trim_end(), &tag[r.end..]),
        (None, Some(new)) => {
            let end = tag.trim_end_matches('>').trim_end_matches('/').trim_end().len();
            format!("{} {new}{}", &tag[..end], &tag[end..])
        }
        (None, None) => tag.to_owned(),
    }
}

/// `<a:b …/>`이면 여는 태그 `<a:b …>`로.
fn opening(tag: &str) -> String {
    match tag.strip_suffix("/>") {
        Some(t) => format!("{}>", t.trim_end()),
        None => tag.to_owned(),
    }
}

/// 원래 여러 번 놓인 것의 이어진 되풀이 하나를 적는다: `n`번.
fn repeated(xml: &str, p: &Part, prefix: &str, name: &str, n: usize) -> String {
    let (tag, rest) = (&xml[p.open_tag.clone()], &xml[p.open_tag.end..p.range.end]);
    format!("{}{rest}", with_attr(tag, prefix, name, (n > 1).then_some(n)))
}

impl<'a> Maker<'a> {
    fn new(map: &'a OdtMap, frag: usize, edits: &'a OdtEdits, shape: &'a TableShape, dyes: &'a Dyes<'a>) -> Result<Maker<'a>, ErrorCode> {
        let t = map.table(frag).ok_or(UNSUPPORTED)?;
        let f = &t.frame;
        if f.formula || f.guarded || f.rows.is_empty() || shape.cells.iter().any(|c| c.from.is_some_and(|g| g >= t.grid.len())) {
            return Err(UNSUPPORTED);
        }
        let cover = shape.cover().ok_or(UNSUPPORTED)?;
        let (n_rows, n_cols) = (usize::from(shape.rows), usize::from(shape.cols));
        let rows = lineage(n_rows, &shape.cells, |c| c.row.into(), |g| t.grid[g].row.into());
        let cols = lineage(n_cols, &shape.cells, |c| c.col.into(), |g| t.grid[g].col.into());
        let row_of: Vec<usize> = f.rows.iter().enumerate().flat_map(|(i, r)| std::iter::repeat_n(i, r.row.repeat)).collect();
        let slots = |r: &RowPart| -> Vec<Option<usize>> {
            let own = r.slots.iter().enumerate().flat_map(|(i, s)| std::iter::repeat_n(Some(i), s.0.repeat));
            own.chain(std::iter::repeat(None)).take(usize::from(t.cols)).collect()
        };
        let each: Vec<_> = f.rows.iter().map(slots).collect();
        let slot_of = row_of.iter().map(|r| each[*r].clone()).collect();
        if row_of.len() != usize::from(t.rows) || rows.iter().all(Option::is_none) {
            return Err(UNSUPPORTED);
        }
        Ok(Maker { map, dyes, xml: map.xml(), t, edits, frag, shape, cover, rows, cols, row_of, slot_of })
    }

    fn frame(&self) -> &'a Frame {
        &self.t.frame
    }

    /// 지금 줄 `r`에서 시작하는 칸들.
    fn starts(&self, r: usize) -> impl Iterator<Item = &'a ShapeCell> + '_ {
        self.shape.cells.iter().filter(move |c| usize::from(c.row) == r)
    }

    /// 지금 줄이 원본 화면 줄 `w`와 칸까지 똑같은가.
    fn intact(&self, r: usize, w: usize) -> bool {
        let same = |c: &ShapeCell| {
            c.from.map(|g| &self.t.grid[g]).is_some_and(|g| (usize::from(g.row), g.col, g.row_span, g.col_span) == (w, c.col, c.row_span, c.col_span))
        };
        self.shape.cols == self.t.cols
            && self.starts(r).all(same)
            && self.starts(r).count() == self.t.grid.iter().filter(|g| usize::from(g.row) == w).count()
    }

    /// 줄 요소의 원문. 고친 칸이 있으면 그 안쪽만 바꾼다.
    fn kept_row(&self, row: &RowPart, n: usize) -> Result<String, ErrorCode> {
        let prefix = prefix_of(&row.qname);
        if n != row.row.repeat {
            return Ok(repeated(self.xml, &row.row, prefix.ok_or(UNSUPPORTED)?, "number-rows-repeated", n));
        }
        let mut out = String::new();
        let mut at = row.row.range.start;
        for (p, cell) in &row.slots {
            let Some(bytes) = cell.map(|c| self.edited(c)).transpose()?.flatten() else { continue };
            out.push_str(&self.xml[at..p.range.start]);
            out.push_str(&bytes);
            at = p.range.end;
        }
        out.push_str(&self.xml[at..row.row.range.end]);
        Ok(out)
    }

    /// 안을 고친 칸 요소의 새 바이트.
    fn edited(&self, cell: usize) -> Result<Option<String>, ErrorCode> {
        let Some(e) = self.edits.cells.get(&(self.frag, cell)).filter(|e| !e.is_empty()) else { return Ok(None) };
        cell_bytes(self.map, open_cell(self.map, (self.frag, cell))?, e, self.dyes).map(Some)
    }

    /// 다시 늘어놓은 줄 하나. `like`는 줄 스타일을 이어받을 줄 요소다.
    fn new_row(&self, r: usize, like: usize) -> Result<String, ErrorCode> {
        let row = &self.frame().rows[like];
        let prefix = prefix_of(&row.qname).ok_or(UNSUPPORTED)?;
        let mut tag = opening(&self.xml[row.row.open_tag.clone()]);
        tag = with_attr(&tag, prefix, "number-rows-repeated", None);
        if self.rows[r].is_none() {
            tag = without_ids(&tag);
        }
        let mut out = tag;
        let mut c = 0;
        // 되풀이되던 칸을 이어진 것끼리 다시 묶으려고 바로 앞의 (칸 요소, 놓은 자리, 되풀이 수)를 안다.
        let mut last: Option<(usize, usize, usize)> = None;
        while c < usize::from(self.shape.cols) {
            let i = self.cover[r * usize::from(self.shape.cols) + c];
            let cell = &self.shape.cells[i];
            if (usize::from(cell.row), usize::from(cell.col)) != (r, c) {
                out.push_str(&self.covered(r, c, prefix)?);
                last = None;
                c += 1;
                continue;
            }
            let elem = cell.from.and_then(|g| self.t.grid[g].cell);
            let part = elem.and_then(|e| self.part_of(e));
            let (Some(e), Some(part)) = (elem, part) else {
                out.push_str(&self.fresh(cell, prefix)?);
                last = None;
                c += 1;
                continue;
            };
            let again = last.filter(|l| l.0 == e && part.repeat > 1);
            let n = again.map_or(1, |l| l.2 + 1);
            if let Some((_, from, _)) = again {
                out.truncate(from);
            }
            last = Some((e, out.len(), n));
            let own = match self.edited(e)? {
                Some(s) => s,
                None => self.xml[part.range.clone()].to_owned(),
            };
            let end = attr_end(&own);
            let mut tag = with_attr(&own[..end], prefix, "number-columns-repeated", (n > 1).then_some(n));
            for (name, v) in [("number-columns-spanned", cell.col_span), ("number-rows-spanned", cell.row_span)] {
                let g = &self.t.grid[cell.from.unwrap_or_default()];
                let was = if name == "number-columns-spanned" { g.col_span } else { g.row_span };
                if was != v {
                    tag = with_attr(&tag, prefix, name, (v > 1).then_some(v.into()));
                }
            }
            out.push_str(&tag);
            out.push_str(&own[end..]);
            c += 1;
        }
        out.push_str(&format!("</{}>", row.qname));
        Ok(out)
    }

    /// 칸 요소의 자리.
    fn part_of(&self, cell: usize) -> Option<&'a Part> {
        self.frame().rows.iter().flat_map(|r| &r.slots).find(|s| s.1 == Some(cell)).map(|s| &s.0)
    }

    /// 덮인 자리. 원본에서도 덮여 있었으면 그 요소를 그대로 둔다(안에 숨은 글이 있을 수 있다).
    fn covered(&self, r: usize, c: usize, prefix: &str) -> Result<String, ErrorCode> {
        let was = self.rows[r].zip(self.cols[c]).and_then(|(w, k)| {
            let row = &self.frame().rows[self.row_of[w]];
            row.slots.get(self.slot_of[w][k]?).filter(|s| s.1.is_none() && row.row.repeat == 1)
        });
        Ok(match was {
            Some((p, _)) => repeated(self.xml, p, prefix, "number-columns-repeated", 1),
            None => format!("<{prefix}:covered-table-cell/>"),
        })
    }

    /// 새 칸. 가까운 옛 칸의 모양을 잇는다(`grid::model`. 화면의 새 칸도 같은 칸을 닮는다).
    fn fresh(&self, cell: &ShapeCell, prefix: &str) -> Result<String, ErrorCode> {
        let new_row = self.rows[usize::from(cell.row)].is_none();
        let old = self.shape.cells.iter().filter_map(|c| c.from.filter(|g| self.t.grid[*g].cell.is_some()).map(|g| ((c.row, c.col), g)));
        let near = grid::model(new_row, (cell.row, cell.col), old);
        let like = near.and_then(|g| self.t.grid[g].cell).ok_or(UNSUPPORTED)?;
        let like = &self.t.cells[like];
        let tag = &self.xml[like.open_tag.clone()];
        let style = attr_spans(tag).into_iter().find(|(n, _)| tag[n.clone()] == format!("{prefix}:style-name")).map(|(_, r)| format!(" {}", &tag[r]));
        let mut open = format!("<{}{}", like.qname, style.unwrap_or_default());
        for (name, v) in [("number-columns-spanned", cell.col_span), ("number-rows-spanned", cell.row_span)] {
            if v > 1 {
                open.push_str(&format!(" {prefix}:{name}=\"{v}\""));
            }
        }
        let paras = if cell.paras.is_empty() { vec![""] } else { cell.paras.iter().map(String::as_str).collect() };
        Ok(format!("{open}>{}</{}>", new_cell_paras(&like.map, &paras, &cell.inks, self.dyes)?, like.qname))
    }

    /// 줄 요소마다 그 자리에 놓을 바이트. `None`이면 없어졌다.
    fn rows_out(&self) -> Result<Vec<Option<String>>, ErrorCode> {
        let f = self.frame();
        let mut out: Vec<Option<String>> = vec![None; f.rows.len()];
        let mut put = |at: usize, s: &str| out[at].get_or_insert_default().push_str(s);
        let n = self.rows.len();
        let mut r = 0;
        while r < n {
            let Some(w) = self.rows[r] else {
                let at = self.beside(r)?;
                put(at, &self.new_row(r, at)?);
                r += 1;
                continue;
            };
            let e = self.row_of[w];
            if !self.intact(r, w) {
                put(e, &self.new_row(r, e)?);
                r += 1;
                continue;
            }
            // 같은 요소의 이어진 줄들.
            let more = (r + 1..n).take_while(|k| self.rows[*k].is_some_and(|w| self.row_of[w] == e && self.intact(*k, w))).count();
            put(e, &self.kept_row(&f.rows[e], more + 1)?);
            r += more + 1;
        }
        Ok(out)
    }

    /// 새 줄 `r`을 붙일 이웃 줄 요소. 앞뒤 줄의 묶음이 다르면 뒤의 것이다(제목 줄 아래에 넣은 줄은 제목이 아니다). 앞뒤가 같은 요소면(되풀이되던
    /// 줄의 가운데) 그 요소 자리에 차례대로 놓인다.
    fn beside(&self, r: usize) -> Result<usize, ErrorCode> {
        let of = |w: Option<usize>| w.map(|w| self.row_of[w]);
        let before = of(self.rows[..r].iter().rev().copied().flatten().next());
        let after = of(self.rows[r..].iter().copied().flatten().next());
        let group = |e: usize| self.frame().rows[e].row.group;
        match (before, after) {
            (Some(a), Some(b)) if group(a) != group(b) => Ok(b),
            (Some(a), _) => Ok(a),
            (None, b) => b.ok_or(UNSUPPORTED),
        }
    }

    /// 열 정의마다 그 자리에 놓을 바이트.
    fn columns_out(&self) -> Result<Vec<Option<String>>, ErrorCode> {
        let f = self.frame();
        let owner: Vec<usize> = f.columns.iter().enumerate().flat_map(|(i, c)| std::iter::repeat_n(i, c.repeat.min(usize::from(self.t.cols)))).collect();
        if owner.is_empty() {
            return Ok(Vec::new());
        }
        let first = self.cols.iter().copied().flatten().next().and_then(|w| owner.get(w)).copied().unwrap_or(0);
        let mut count = vec![0usize; f.columns.len()];
        let mut at = first;
        for c in &self.cols {
            if let Some(w) = c {
                let Some(o) = owner.get(*w) else { continue };
                at = *o;
            }
            count[at] += 1;
        }
        let each = f.columns.iter().zip(count).map(|(c, n)| {
            let tag = &self.xml[c.open_tag.clone()];
            Ok(match n {
                0 => None,
                n if n == c.repeat => Some(self.xml[c.range.clone()].to_owned()),
                n => Some(repeated(self.xml, c, tag_prefix(tag).ok_or(UNSUPPORTED)?, "number-columns-repeated", n)),
            })
        });
        each.collect()
    }

    fn table(&self) -> Result<String, ErrorCode> {
        let f = self.frame();
        let whole = self.map.frag(self.frag).ok_or(UNSUPPORTED)?.range.clone();
        let (rows, columns) = (self.rows_out()?, self.columns_out()?);
        // 안이 모두 없어진 묶음.
        let mut full: BTreeSet<usize> = BTreeSet::new();
        let mut note = |p: &Part, there: bool| {
            let mut g = p.group.filter(|_| there);
            while let Some(k) = g {
                full.insert(k);
                g = f.groups[k].parent;
            }
        };
        f.rows.iter().zip(&rows).for_each(|(r, o)| note(&r.row, o.is_some()));
        f.columns.iter().zip(&columns).for_each(|(c, o)| note(c, o.is_some()));
        let mut had = BTreeSet::new();
        f.rows.iter().map(|r| &r.row).chain(&f.columns).for_each(|p| {
            let mut g = p.group;
            while let Some(k) = g {
                had.insert(k);
                g = f.groups[k].parent;
            }
        });
        // 자리마다 바꿀 바이트(시작 → (범위, 새 바이트)). 없앤 묶음은 안의 것까지 통째로 뺀다.
        let mut ops: BTreeMap<usize, (Range<usize>, String)> = BTreeMap::new();
        for (r, o) in f.rows.iter().map(|r| &r.row).zip(rows).chain(f.columns.iter().zip(columns)) {
            ops.insert(r.range.start, (r.range.clone(), o.unwrap_or_default()));
        }
        for k in had.difference(&full) {
            ops.insert(f.groups[*k].range.start, (f.groups[*k].range.clone(), String::new()));
        }
        let mut out = String::with_capacity(whole.len() + 256);
        let mut at = whole.start;
        for (_, (r, bytes)) in ops {
            if r.start < at {
                continue; // 없앤 묶음의 안쪽.
            }
            out.push_str(&self.xml[at..r.start]);
            out.push_str(&bytes);
            at = r.end;
        }
        out.push_str(&self.xml[at..whole.end]);
        Ok(out)
    }
}

fn prefix_of(qname: &str) -> Option<&str> {
    qname.split_once(':').map(|x| x.0)
}

/// 여는 태그의 접두어.
fn tag_prefix(tag: &str) -> Option<&str> {
    tag.strip_prefix('<')?.split_once(':').map(|x| x.0)
}

/// 요소 원문에서 여는 태그의 끝. 속성 값 안의 `>`는 지나간다.
fn attr_end(elem: &str) -> usize {
    let after = attr_spans(elem).last().map_or(0, |a| a.1.end);
    after + elem[after..].find('>').map_or(0, |i| i + 1)
}

fn without_ids(tag: &str) -> String {
    super::blocks::without_ids(tag)
}

/// 표 조각의 새 바이트. 적을 수 없으면 까닭.
pub(super) fn write(map: &OdtMap, frag: usize, edits: &OdtEdits, shape: &TableShape, dyes: &Dyes) -> Result<String, ErrorCode> {
    let m = Maker::new(map, frag, edits, shape, dyes)?;
    let out = m.table()?;
    let read = map.table_alone(frag, &out)?.ok_or(UNSUPPORTED)?;
    // 되풀이되던 칸을 풀어 놓으면 하나뿐이어야 하는 `xml:id`가 여럿이 될 수 있다.
    let twice = |ids: Vec<String>| ids.windows(2).filter(|w| w[0] == w[1]).count();
    if twice(ids(&read)?) > twice(ids(map)?) {
        return Err(UNSUPPORTED);
    }
    // 새 스타일은 이 표만으로는 알 수 없다. 글자의 모양은 저장본에서 본다.
    check(map, frag, edits, shape, &read).map_err(|why| {
        eprintln!("빛글: ODT 표 다시 짓기 어긋남: {why}");
        UNSUPPORTED
    })?;
    Ok(out)
}

/// 다시 읽은 표가 화면의 표와 같은가: 짜임, 남은 칸의 여는 태그(합친 수와 되풀이 수 말고)와 안쪽, 새 칸의 글. 표의 여는 태그와 셈식 없음도 본다.
/// `new`는 `map`과 다른 문서에서 읽었을 수 있다(저장본).
pub(super) fn check(map: &OdtMap, frag: usize, edits: &OdtEdits, shape: &TableShape, new: &OdtMap) -> Result<(), &'static str> {
    let at = new.spans.iter().position(|s| matches!(s, super::read::Span::Frag(_))).ok_or("표가 사라짐")?;
    check_at(map, frag, edits, shape, new, at, None)
}

/// `check`와 같다. 새 표는 `new`의 `spans[at]`다.
pub(super) fn check_at(map: &OdtMap, frag: usize, edits: &OdtEdits, shape: &TableShape, new: &OdtMap, at: usize, styles: Option<&Styles>) -> Result<(), &'static str> {
    let (Some(a), Some(b), Some(f), Some(g)) = (map.table(frag), new.table(at), map.frag(frag), new.frag(at)) else { return Err("표가 사라짐") };
    if (b.rows, b.cols) != (shape.rows, shape.cols) || b.grid.len() != shape.cells.len() {
        return Err("표 크기");
    }
    let (x, y) = (map.xml(), new.xml());
    if x[f.open_tag.clone()] != y[g.open_tag.clone()] {
        return Err("표의 여는 태그");
    }
    let bare = |tag: &str| -> String {
        let counts = ["number-columns-repeated", "number-columns-spanned", "number-rows-spanned"];
        let own = attr_spans(tag).into_iter().filter(|(n, _)| !counts.contains(&local(&tag[n.clone()])));
        own.map(|(_, r)| format!("{} ", &tag[r])).collect()
    };
    // 남은 줄은 줄 스타일을 지킨다.
    let row_tag = |t: &OdtTable, xml: &str, r: usize| {
        let row = t.frame.rows.iter().flat_map(|r| std::iter::repeat_n(r, r.row.repeat)).nth(r)?;
        let tag = &xml[row.row.open_tag.clone()];
        let own = attr_spans(tag).into_iter().filter(|(n, _)| local(&tag[n.clone()]) != "number-rows-repeated");
        Some(own.map(|(_, r)| format!("{} ", &tag[r])).collect::<String>())
    };
    let rows = lineage(usize::from(shape.rows), &shape.cells, |c| c.row.into(), |g| a.grid[g].row.into());
    if rows.iter().enumerate().any(|(r, w)| w.is_some_and(|w| row_tag(a, x, w) != row_tag(b, y, r))) {
        return Err("줄의 여는 태그");
    }
    // 남은 줄은 제목 줄이면 제목 줄로 남고, 새 줄은 제목 줄이 아니거나 제목 줄 사이에 든다.
    let head = |t: &OdtTable, xml: &str, r: usize| -> Option<bool> {
        let row = t.frame.rows.iter().flat_map(|r| std::iter::repeat_n(r, r.row.repeat)).nth(r)?;
        let up = std::iter::successors(row.row.group, |g| t.frame.groups[*g].parent);
        Some(up.into_iter().any(|g| xml[t.frame.groups[g].range.start..].starts_with("<table:table-header-rows")))
    };
    if rows.iter().enumerate().any(|(r, w)| w.is_some_and(|w| head(a, x, w) != head(b, y, r))) {
        return Err("제목 줄");
    }
    // 남은 열은 열 정의의 속성을 지킨다.
    let col_tag = |t: &OdtTable, xml: &str, c: usize| {
        let col = t.frame.columns.iter().flat_map(|p| std::iter::repeat_n(p, p.repeat)).nth(c)?;
        Some(bare(&xml[col.open_tag.clone()]))
    };
    let cols = lineage(usize::from(shape.cols), &shape.cells, |c| c.col.into(), |g| a.grid[g].col.into());
    if cols.iter().enumerate().any(|(c, w)| w.is_some_and(|w| col_tag(a, x, w).is_some_and(|t| Some(t) != col_tag(b, y, c)))) {
        return Err("열 정의");
    }
    for (s, now) in shape.cells.iter().zip(&b.grid) {
        if (s.row, s.col, s.row_span, s.col_span) != (now.row, now.col, now.row_span, now.col_span) {
            return Err("칸 자리");
        }
        let was = s.from.map(|w| &a.grid[w]).and_then(|w| w.cell);
        let cell = now.cell.map(|c| &b.cells[c]);
        match (was.map(|c| (c, &a.cells[c])), cell) {
            (Some((k, old)), Some(cell)) => {
                if bare(&x[old.open_tag.clone()]) != bare(&y[cell.open_tag.clone()]) {
                    return Err("칸의 여는 태그");
                }
                match edits.cells.get(&(frag, k)).filter(|e| !e.is_empty()) {
                    Some(e) => super::write::verify_flow(&old.map, &cell.map, e, None, styles).map_err(|m| m.0)?,
                    None if x[old.inner_range.clone()] != y[cell.inner_range.clone()] => return Err("안 고친 칸"),
                    None => {}
                }
            }
            (None, None) if s.from.is_some() => {}
            (_, Some(cell)) => {
                let frags: Vec<&Frag> = cell.map.spans.iter().filter_map(|s| if let super::read::Span::Frag(f) = s { Some(f) } else { None }).collect();
                let texts: Vec<&str> = frags.iter().map(|f| f.plain_text.as_str()).collect();
                let want: Vec<&str> = if s.paras.is_empty() { vec![""] } else { s.paras.iter().map(String::as_str).collect() };
                if cell.locked || texts != want {
                    return Err("새 칸");
                }
                if let Some(styles) = styles {
                    let shown = |(f, i): (&&Frag, &Inks)| i.is_empty() || ink::matches(styles, f, &ink::settle(map.styles(), f.style.as_deref(), i));
                    if !frags.iter().zip(&s.inks).all(shown) {
                        return Err("새 칸의 모양");
                    }
                }
            }
            _ => return Err("칸이 사라짐"),
        }
    }
    Ok(())
}
