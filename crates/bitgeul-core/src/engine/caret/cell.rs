//! 표가 얽힌 위아래 이동: 같은 칸의 줄, 같은 열의 아래(위) 칸, 표 밖의 차례로 간다.
//!
//! rhwp의 위아래는 줄 정보(`line_segs`)로 줄을 센다. 마크다운과 odt, 줄을 비운 hwpx의 칸에는 그것이 없고, 표의 첫 행 위와 끝 행 아래로는
//! 나가지 않는다. 바로 아래를 눌러 보면(`legacy_vertical`) 더 높은 옆 칸이나 표를 품은 문단으로 새므로, 여기서는 표의 행과 열, 그려진 줄만
//! 본다. 한 문단에 글과 표가 함께 있으면 보이는 차례로 지난다. 어느 쪽으로 가든 문서 차례로만 나아가므로 같은 자리를 돌지 않는다.

use std::iter::successors;
use std::ops::Range;

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;

use super::glyphs::ParaGlyphs;
use super::zone::whole;
use super::{attached_at, char_len, container, leaf, same_container, same_para, with_leaf, Step};
use crate::engine::error::EngineError;
use crate::engine::DocEngine;
use crate::protocol::{CaretRect, CellStep, TextPos};

/// 옮겨 간 자리와 그 줄에서 본 커서.
type Place = (TextPos, CaretRect);

/// 떠나는 줄이나 표가 그려진 쪽과 위아래.
struct From {
    page: u32,
    top: f64,
    bottom: f64,
    what: What,
}

enum What {
    /// 그 줄의 첫 글 자리.
    Row(u32),
    /// 그 문단의 몇째 컨트롤.
    Table(u32),
}

/// 문단에 그려진 줄 하나: 몇째 줄, 첫 글 자리, 위아래와 좌우.
struct Row {
    index: usize,
    start: u32,
    top: f64,
    bottom: f64,
    sides: (f64, f64),
}

fn rows(g: &ParaGlyphs) -> Vec<Row> {
    let row = |(index, (left, top, right, bottom))| Some(Row { index, start: g.row_ends(index)?.0, top, bottom, sides: (left, right) });
    g.rows().enumerate().filter_map(row).collect()
}

/// `v`가 `[a, b]`에서 떨어진 거리.
fn gap(v: f64, (a, b): (f64, f64)) -> f64 {
    (a - v).max(v - b).max(0.0)
}

/// 가는 쪽으로 `a`가 `b`이거나 그 너머인가.
fn reached(down: bool, a: (u32, f64), b: (u32, f64)) -> bool {
    if down { a >= b } else { a <= b }
}

impl From {
    fn is_past_row(&self, down: bool, page: u32, row: &Row) -> bool {
        match self.what {
            // 한 줄이 개체를 사이에 두고 나뉘면 높이가 같다. 쪽마다 되풀이되는 제목 줄은 같은 글 자리다.
            What::Row(start) if down => row.start > start && (page, row.top) > (self.page, self.top + 0.5),
            What::Row(start) => row.start < start && (page, row.top) < (self.page, self.top - 0.5),
            What::Table(_) => self.is_past(down, (page, if down { row.top } else { row.bottom })),
        }
    }

    /// 가까운 쪽 끝이 `near`인 것이 떠나는 것 너머에 있는가. 맞닿은 것도 너머다.
    fn is_past(&self, down: bool, near: (u32, f64)) -> bool {
        reached(down, near, (self.page, if down { self.bottom - 1.0 } else { self.top + 1.0 }))
    }
}

fn table_of(para: &Paragraph, control: u32) -> Option<&Table> {
    match para.controls.get(control as usize)? {
        Control::Table(t) => Some(t),
        _ => None,
    }
}

/// 문단에 놓인 표의 컨트롤 순번들.
fn tables(para: &Paragraph) -> impl Iterator<Item = u32> + '_ {
    (0u32..).zip(&para.controls).filter(|(_, c)| matches!(c, Control::Table(_))).map(|(i, _)| i)
}

/// 문단 `host`에 놓인 표의 칸 문단.
fn inside(host: &TextPos, control: u32, cell: u32, para: u32) -> TextPos {
    let mut at = TextPos { offset: 0, ..host.clone() };
    at.cell.push(CellStep { control, cell, para });
    at
}

fn ordered(n: u32, down: bool) -> impl Iterator<Item = u32> {
    (0..n).map(move |i| if down { i } else { n - 1 - i })
}

impl DocEngine {
    fn para_at(&self, at: &TextPos) -> Option<&Paragraph> {
        container(&self.core, at).ok()?.get(leaf(at) as usize)
    }

    /// 표가 놓인 문단인가.
    fn hosts_table(&self, at: &TextPos) -> bool {
        self.para_at(at).is_some_and(|p| tables(p).next().is_some())
    }

    /// `pos`의 줄에서 떠날 때 표를 지나거나 표에 드는가.
    pub(super) fn near_table(&self, pos: &TextPos, down: bool) -> bool {
        !pos.cell.is_empty() || self.hosts_table(pos) || self.neighbor(pos, down).is_some_and(|p| self.hosts_table(&p))
    }

    /// rhwp가 `from`의 위아래로 준 `to`를 쓰지 않고 `step_by_table`로 정할 것인가. 표 끝에서는 `from`을 그대로 준다.
    pub(super) fn crosses_table(&self, from: &TextPos, to: &TextPos) -> bool {
        if from.cell.is_empty() && to.cell.is_empty() {
            return !same_para(from, to) && self.hosts_table(from);
        }
        if to == from {
            return true;
        }
        if same_para(from, to) {
            return false;
        }
        let table = |p: &TextPos| p.cell.split_last().map(|(s, outer)| (p.section, p.para, outer.to_vec(), s.control));
        table(from) != table(to)
            || self.is_unlined(to)
            || self.hosts_table(from)
            || self.hosts_table(to)
            || (!same_container(from, to) && self.is_wide_cell(from))
    }

    /// 여러 열을 합친 칸인가. 그 아래(위)에는 칸이 여럿일 수 있다.
    fn is_wide_cell(&self, at: &TextPos) -> bool {
        let cell = || {
            let step = at.cell.last()?;
            table_of(self.para_at(&attached_at(&self.core, at, at.cell.len() - 1)?)?, step.control)?.cells.get(step.cell as usize)
        };
        cell().is_some_and(|c| c.col_span > 1)
    }

    /// `pos`의 줄에서 아래로(위로) 떠난다. 갈 데가 없으면 제자리다.
    pub(super) fn step_by_table(&self, pos: &TextPos, down: bool, preferred_x: Option<f32>) -> Result<Step, EngineError> {
        let rect = self.drawn(pos)?.map(|g| g.rect);
        let x = preferred_x.or(rect.map(|r| r.x)).unwrap_or(0.0);
        let (to, rect) = self.leave(pos, rect.as_ref(), down, f64::from(x)).map_or_else(|| (pos.clone(), rect), |(to, rect)| (to, Some(rect)));
        Ok((to, Some(x), rect))
    }

    /// `rect`가 없으면(그려지지 않은 문단) 그 문단을 통째로 떠난다.
    fn leave(&self, pos: &TextPos, rect: Option<&CaretRect>, down: bool, x: f64) -> Option<Place> {
        let mut at = pos.clone();
        let mut from = rect.map(|r| self.row_under(pos, r));
        loop {
            let beyond = from.as_ref().and_then(|f| self.go_on(&at, Some(f), down, x));
            let next = || successors(self.neighbor(&at, down), |p| self.neighbor(p, down)).find_map(|p| self.go_on(&p, None, down, x));
            if let Some(to) = beyond.or_else(next) {
                return Some(to);
            }
            let step = *at.cell.last()?;
            let host = attached_at(&self.core, &at, at.cell.len() - 1)?;
            let table = table_of(self.para_at(&host)?, step.control)?;
            let cell = table.cells.get(step.cell as usize)?;
            let cols = cell.col..cell.col + cell.col_span.max(1);
            let mut rows: Box<dyn Iterator<Item = u16>> =
                if down { Box::new(cell.row + cell.row_span.max(1)..table.row_count) } else { Box::new((0..cell.row).rev()) };
            if let Some(to) = rows.find_map(|row| self.enter_row(&host, step.control, row, &cols, down, x)) {
                return Some(to);
            }
            let bounds = self.geo(&at).ok().flatten().and_then(|g| Some((g.rect.page, g.cell_bounds?)));
            from = bounds.map(|(page, (_, y, _, height))| From { page, top: f64::from(y), bottom: f64::from(y + height), what: What::Table(step.control) });
            at = host;
        }
    }

    /// 커서 `rect`가 선 줄.
    fn row_under(&self, pos: &TextPos, rect: &CaretRect) -> From {
        let (top, bottom) = (f64::from(rect.y), f64::from(rect.y + rect.height));
        let middle = (top + bottom) / 2.0;
        let lines = self.para_at(pos).and_then(|p| self.read_on(pos, p, rect.page)).map_or_else(Vec::new, |g| rows(&g));
        let on = lines.into_iter().min_by(|a, b| gap(middle, (a.top, a.bottom)).total_cmp(&gap(middle, (b.top, b.bottom))));
        let (top, bottom, start) = on.map_or((top, bottom, pos.offset), |r| (r.top, r.bottom, r.start));
        From { page: rect.page, top, bottom, what: What::Row(start) }
    }

    fn read_on(&self, at: &TextPos, para: &Paragraph, page: u32) -> Option<ParaGlyphs> {
        ParaGlyphs::read(&self.core.build_page_render_tree(page).ok()?, page, at, para)
    }

    /// 같은 목록의 다음(앞) 문단. 본문에서는 구역을 넘는다.
    fn neighbor(&self, at: &TextPos, down: bool) -> Option<TextPos> {
        let count = |p: &TextPos| container(&self.core, p).ok().and_then(|ps| u32::try_from(ps.len()).ok());
        let next = if down { leaf(at).checked_add(1).filter(|n| count(at).is_some_and(|c| *n < c)) } else { leaf(at).checked_sub(1) };
        if let Some(n) = next {
            return Some(with_leaf(at, n, 0));
        }
        if !at.cell.is_empty() {
            return None;
        }
        let section = if down { at.section.checked_add(1) } else { at.section.checked_sub(1) }?;
        let first = TextPos { section, para: 0, offset: 0, cell: Vec::new() };
        let last = count(&first)?.saturating_sub(1);
        Some(if down { first } else { TextPos { para: last, ..first } })
    }

    /// 문단 `at`에서 `from` 너머의 첫 줄이나 표로 간다. `from`이 없으면 그 문단에 들어서는 것이다. 표와 나란한 줄보다 표가 먼저다.
    fn go_on(&self, at: &TextPos, from: Option<&From>, down: bool, x: f64) -> Option<Place> {
        let para = self.para_at(at)?;
        let mut held = tables(para).peekable();
        if held.peek().is_none() {
            return self.enter_line(at, para, from, down, x).map(|(to, ..)| to);
        }
        // 글 없이 표만 든 문단에는 서지 않는다.
        let line = if para.text.is_empty() { None } else { self.enter_line(at, para, from, down, x) };
        let mut near: Vec<(u32, (u32, f64))> = held.filter_map(|i| Some((i, self.table_edge(at, i, down)?))).collect();
        near.retain(|(i, edge)| from.is_none_or(|f| !matches!(f.what, What::Table(own) if own == *i) && f.is_past(down, *edge)));
        near.sort_by(|a, b| a.1 .0.cmp(&b.1 .0).then(a.1 .1.total_cmp(&b.1 .1)));
        if !down {
            near.reverse();
        }
        let first = |edge: &(u32, f64)| line.as_ref().is_none_or(|(_, page, top, bottom)| reached(!down, *edge, (*page, if down { *bottom - 1.0 } else { *top + 1.0 })));
        let table = near.iter().filter(|(_, edge)| first(edge)).find_map(|(i, _)| self.enter_table(at, *i, down, x));
        table.or(line.map(|(to, ..)| to))
    }

    /// 표에서 먼저 만나는 끝(아래로 가면 위 끝)의 쪽과 높이.
    fn table_edge(&self, host: &TextPos, control: u32, down: bool) -> Option<(u32, f64)> {
        let table = table_of(self.para_at(host)?, control)?;
        let row = if down { 0 } else { table.row_count.checked_sub(1)? };
        let cell = table.cells.iter().position(|c| (c.row..c.row + c.row_span.max(1)).contains(&row))?;
        let last = u32::try_from(table.cells[cell].paragraphs.len()).ok()?.checked_sub(1)?;
        let geo = self.geo(&inside(host, control, cell as u32, if down { 0 } else { last })).ok()??;
        let (_, y, _, height) = geo.cell_bounds?;
        Some((geo.rect.page, f64::from(if down { y } else { y + height })))
    }

    fn enter_table(&self, host: &TextPos, control: u32, down: bool, x: f64) -> Option<Place> {
        let table = table_of(self.para_at(host)?, control)?;
        ordered(u32::from(table.row_count), down).find_map(|row| self.enter_row(host, control, row as u16, &(0..table.col_count), down, x))
    }

    /// `row`행에서 `cols`열에 걸친 칸 가운데 `x`에 가장 가까운 것의 첫(끝) 줄.
    fn enter_row(&self, host: &TextPos, control: u32, row: u16, cols: &Range<u16>, down: bool, x: f64) -> Option<Place> {
        let table = table_of(self.para_at(host)?, control)?;
        let on = |c: &rhwp::model::table::Cell| {
            (c.row..c.row + c.row_span.max(1)).contains(&row) && c.col < cols.end && cols.start < c.col + c.col_span.max(1)
        };
        let mut cells: Vec<(u32, f64)> = (0u32..).zip(&table.cells).filter(|(_, c)| on(c)).map(|(i, _)| (i, 0.0)).collect();
        if cells.len() > 1 {
            for (i, far) in &mut cells {
                let bounds = self.geo(&inside(host, control, *i, 0)).ok().flatten().and_then(|g| g.cell_bounds);
                *far = bounds.map_or(f64::MAX, |(left, _, width, _)| gap(x, (f64::from(left), f64::from(left + width))));
            }
            cells.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
        cells.into_iter().find_map(|(cell, _)| {
            let count = u32::try_from(table.cells[cell as usize].paragraphs.len()).ok()?;
            ordered(count, down).find_map(|p| self.go_on(&inside(host, control, cell, p), None, down, x))
        })
    }

    /// 문단 글에서 `from` 너머의 첫(끝) 줄에서 `x`에 가장 가까운 자리와, 그 줄의 쪽과 위아래. 그런 줄이 없으면 None.
    fn enter_line(&self, at: &TextPos, para: &Paragraph, from: Option<&From>, down: bool, x: f64) -> Option<(Place, u32, f64, f64)> {
        let len = char_len(&para.text);
        let edge = with_leaf(at, leaf(at), if down { 0 } else { len });
        let on = |page: u32, g: &ParaGlyphs| {
            let lines: Vec<Row> = rows(g).into_iter().filter(|r| from.is_none_or(|f| f.is_past_row(down, page, r))).collect();
            let first = if down { lines.first() } else { lines.last() }?;
            let level = lines.iter().filter(|r| (r.top - first.top).abs() <= 0.5);
            let row = level.min_by(|a, b| gap(x, a.sides).total_cmp(&gap(x, b.sides)))?;
            let offset = whole(&para.text, g.on_line(row.index, x)?);
            let rect = g.caret_on(offset, row.index)?.rect;
            Some(((with_leaf(at, leaf(at), offset), rect), page, row.top, row.bottom))
        };
        let Some(f) = from else {
            let drawn = self.pages_near(&edge, para).find_map(|page| Some((page, self.read_on(at, para, page)?)));
            return drawn.and_then(|(page, g)| on(page, &g)).or_else(|| {
                // 글자 네모를 읽지 못하는 문단(세로쓰기 등).
                let rect = self.geo(&edge).ok()??.rect;
                Some(((edge, rect), rect.page, f64::from(rect.y), f64::from(rect.y + rect.height)))
            });
        };
        let here = self.read_on(at, para, f.page);
        if let Some(to) = here.as_ref().and_then(|g| on(f.page, g)) {
            return Some(to);
        }
        // 이 쪽에서 끝나는 문단이면 다음 쪽을 보지 않는다.
        let ends = |g: &ParaGlyphs| if down { g.next().is_none_or(|n| n >= len) } else { rows(g).first().is_none_or(|r| r.start == 0) };
        if here.as_ref().is_some_and(ends) {
            return None;
        }
        let page = if down { f.page.checked_add(1).filter(|p| *p < self.page_count()) } else { f.page.checked_sub(1) }?;
        self.read_on(at, para, page).and_then(|g| on(page, &g))
    }
}
