//! 문서 차례로 가는 위아래 이동: 문단의 다음 줄, 이웃 문단, 칸이면 같은 열의 아래(위) 칸, 표 밖의 차례다.
//!
//! rhwp의 위아래는 줄 정보(`line_segs`)로 줄을 센다. 마크다운과 odt, 줄을 비운 한글 문서에는 그것이 없고, 글자처럼 놓인 개체가 든 문단에는
//! 답하지 않으며, 표의 첫 행 위와 끝 행 아래로는 나가지 않는다. 바로 아래를 눌러 보면 글상자에 막히거나 더 높은 옆 칸, 표를 품은 문단, 건너
//! 쪽으로 새므로, 여기서는 표의 행과 열, 그려진 줄만 본다. 한 문단에 글과 표가 함께 있으면 보이는 차례로 지난다. 어느 쪽으로 가든 문서
//! 차례로만 나아가므로 같은 자리를 돌지 않는다.

use std::cell::RefCell;
use std::iter::successors;
use std::ops::Range;
use std::rc::Rc;

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::renderer::render_tree::PageRenderTree;

use super::glyphs::ParaGlyphs;
use super::zone::whole;
use super::{attached_at, char_len, container, container_end, leaf, next_boundary, para_text, same_container, same_line, same_para, with_leaf, Step};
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
    /// 그 줄의 첫 글 자리와 단, 그 쪽에서 읽은 문단(글자 네모를 읽지 못하면 None).
    Row(u32, usize, Option<ParaGlyphs>),
    /// 그 문단의 몇째 컨트롤.
    Table(u32),
}

/// 문단에 그려진 줄 하나: 몇째 줄, 첫 글 자리, 놓인 단이나 칸, 위아래와 좌우. 한 줄이 개체나 글자 크기로 나뉘어 있으면 그 한 조각이다.
struct Row {
    index: usize,
    start: u32,
    area: usize,
    top: f64,
    bottom: f64,
    sides: (f64, f64),
}

/// 들어설 줄: 거기 선 자리와, 그 줄의 쪽과 위아래와 좌우.
struct Line {
    to: Place,
    page: u32,
    top: f64,
    bottom: f64,
    sides: (f64, f64),
}

/// 떠 있는 표가 한 쪽에서 차지하는 곳.
struct Held {
    page: u32,
    top: f64,
    bottom: f64,
    sides: (f64, f64),
}

fn rows(g: &ParaGlyphs) -> Vec<Row> {
    let row = |(index, (left, top, right, bottom))| Some(Row { index, start: g.row_ends(index)?.0, area: g.area_of(index), top, bottom, sides: (left, right) });
    g.rows().enumerate().filter_map(row).collect()
}

/// `v`가 `[a, b]`에서 떨어진 거리.
fn gap(v: f64, (a, b): (f64, f64)) -> f64 {
    (a - v).max(v - b).max(0.0)
}

/// 위아래가 `a`와 `b`인 조각이 나란한가. 크기가 다른 글이나 높은 개체가 든 조각끼리도 한 줄이면 작은 쪽이 거의 다 겹친다.
fn beside(a: (f64, f64), b: (f64, f64)) -> bool {
    a.1.min(b.1) - a.0.max(b.0) > (a.1 - a.0).min(b.1 - b.0) / 2.0
}

/// 위아래가 `a`와 `b`인 커서가 한 줄에 있는가.
fn level(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 + a.1 - b.0 - b.1).abs() < (a.1 - a.0).min(b.1 - b.0)
}

/// `range`에서 `test`가 처음 참인 곳. 없으면 끝이다. 참이 된 뒤로는 줄곧 참이어야 한다.
fn search(range: Range<u32>, test: impl Fn(u32) -> bool) -> u32 {
    let Range { start: mut low, end: mut high } = range;
    while low < high {
        let middle = low + (high - low) / 2;
        if test(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

/// 가는 쪽으로 `a`가 `b`이거나 그 너머인가.
fn reached(down: bool, a: (u32, f64), b: (u32, f64)) -> bool {
    if down { a >= b } else { a <= b }
}

impl From {
    fn is_past_row(&self, down: bool, page: u32, row: &Row) -> bool {
        match self.what {
            // 쪽마다 되풀이되는 제목 줄은 같은 글 자리다. 다음 단에는 같은 높이의 줄이 있을 수 있다.
            What::Row(start, area, _) => {
                let same = page == self.page && row.area == area && beside((row.top, row.bottom), (self.top, self.bottom));
                (if down { row.start > start } else { row.start < start }) && !same
            }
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

    /// rhwp가 `from`의 위아래로 준 `to`를 쓰지 않고 `step_in_order`로 정할 것인가.
    pub(super) fn crosses_table(&self, from: &TextPos, to: &TextPos) -> bool {
        if from.cell.is_empty() && to.cell.is_empty() {
            return self.hosts_table(from) || self.hosts_table(to);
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

    /// `pos`의 줄에서 아래로(위로) 떠난다. 갈 데가 없으면 본문에서는 그 문단의 끝(처음)이고 칸에서는 제자리다. `extend`면 `pos`의 목록에서만
    /// 가고, 갈 데가 없으면 그 목록의 끝(처음)이다.
    pub(super) fn step_in_order(&self, pos: &TextPos, down: bool, preferred_x: Option<f32>, extend: bool) -> Result<Step, EngineError> {
        let rect = self.drawn(pos)?.map(|g| g.rect);
        let x = preferred_x.or(rect.map(|r| r.x)).unwrap_or(0.0);
        let walk = Walk { doc: self, down, extend, x: f64::from(x), trees: RefCell::default() };
        let next = match walk.leave(pos, rect.as_ref()) {
            // rhwp가 글 자리를 어긋나게 세는 문단에서는 다음 줄에서 찾은 자리의 커서가 떠난 줄에 그려진다. 그 줄도 떠난다.
            Some((at, seen)) if at == *pos && !self.starts_line(&at, &seen) => walk.leave(&at, Some(&seen)),
            next => next,
        };
        let (to, rect, read) = match next {
            Some((to, rect)) => (to, Some(rect), true),
            None if extend => (if down { container_end(&self.core, pos)? } else { with_leaf(pos, 0, 0) }, None, false),
            // 문서의 첫 줄 위와 끝 줄 아래는 문단의 처음과 끝이다(rhwp의 답과 같다).
            None if pos.cell.is_empty() => (with_leaf(pos, leaf(pos), if down { char_len(para_text(&self.core, pos)?) } else { 0 }), None, false),
            None => (pos.clone(), rect, false),
        };
        Ok((to, Some(x), rect, read))
    }

    /// `rect`의 줄이 `at`에서 시작하는가. 접힌 곳은 앞줄의 끝이기도 하므로 다음 글자의 커서로 안다.
    fn starts_line(&self, at: &TextPos, rect: &CaretRect) -> bool {
        let next = para_text(&self.core, at).ok().and_then(|text| next_boundary(text, at.offset));
        next.and_then(|o| self.geo(&with_leaf(at, leaf(at), o)).ok().flatten()).is_some_and(|g| same_line(&g.rect, rect))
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
}

/// 걸음 하나. 가는 쪽과 선택을 넓히는지, 가로 자리, 이 걸음에서 지은 쪽 그림 나무들.
struct Walk<'a> {
    doc: &'a DocEngine,
    down: bool,
    extend: bool,
    x: f64,
    trees: RefCell<Vec<(u32, Option<Rc<PageRenderTree>>)>>,
}

impl Walk<'_> {
    /// `rect`가 없으면(그려지지 않은 문단) 그 문단을 통째로 떠난다.
    fn leave(&self, pos: &TextPos, rect: Option<&CaretRect>) -> Option<Place> {
        let mut at = pos.clone();
        let mut from = rect.map(|r| self.row_under(pos, r));
        loop {
            let beyond = from.as_ref().and_then(|f| self.go_on(&at, Some(f)));
            let stays = |p: &TextPos| !self.extend || same_container(p, pos);
            let next = || successors(self.doc.neighbor(&at, self.down), |p| self.doc.neighbor(p, self.down)).take_while(stays).find_map(|p| self.go_on(&p, None));
            if let Some(to) = beyond.or_else(next) {
                return Some(to);
            }
            if self.extend {
                return None;
            }
            let step = *at.cell.last()?;
            let host = attached_at(&self.doc.core, &at, at.cell.len() - 1)?;
            let table = table_of(self.doc.para_at(&host)?, step.control)?;
            let cell = table.cells.get(step.cell as usize)?;
            let cols = cell.col..cell.col + cell.col_span.max(1);
            let mut rows: Box<dyn Iterator<Item = u16>> =
                if self.down { Box::new(cell.row + cell.row_span.max(1)..table.row_count) } else { Box::new((0..cell.row).rev()) };
            if let Some(to) = rows.find_map(|row| self.enter_row(&host, step.control, row, &cols)) {
                return Some(to);
            }
            let bounds = self.doc.geo(&at).ok().flatten().and_then(|g| Some((g.rect.page, g.cell_bounds?)));
            from = bounds.map(|(page, (_, y, _, height))| From { page, top: f64::from(y), bottom: f64::from(y + height), what: What::Table(step.control) });
            at = host;
        }
    }

    /// 커서 `rect`가 선 줄.
    fn row_under(&self, pos: &TextPos, rect: &CaretRect) -> From {
        let (x, top, bottom) = (f64::from(rect.x), f64::from(rect.y), f64::from(rect.y + rect.height));
        let middle = (top + bottom) / 2.0;
        let read = self.doc.para_at(pos).and_then(|p| self.read_on(pos, p, rect.page));
        let lines = read.as_ref().map_or_else(Vec::new, rows);
        let far = |r: &Row| (gap(middle, (r.top, r.bottom)), gap(x, r.sides));
        let on = lines.into_iter().map(|r| (far(&r), r)).min_by(|(a, _), (b, _)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let (top, bottom, start, area) = on.map_or((top, bottom, pos.offset, 0), |(_, r)| (r.top, r.bottom, r.start, r.area));
        From { page: rect.page, top, bottom, what: What::Row(start, area, read) }
    }

    fn read_on(&self, at: &TextPos, para: &Paragraph, page: u32) -> Option<ParaGlyphs> {
        let known = self.trees.borrow().iter().find(|(p, _)| *p == page).map(|(_, tree)| tree.clone());
        let tree = known.unwrap_or_else(|| {
            let tree = self.doc.core.build_page_render_tree(page).ok().map(Rc::new);
            self.trees.borrow_mut().push((page, tree.clone()));
            tree
        });
        ParaGlyphs::read(tree.as_deref()?, page, at, para)
    }

    /// 문단 `at`에서 `from` 너머의 첫 줄이나 표로 간다. `from`이 없으면 그 문단에 들어서는 것이다. 글자처럼 놓인 표는 그 줄보다 먼저다.
    fn go_on(&self, at: &TextPos, from: Option<&From>) -> Option<Place> {
        let para = self.doc.para_at(at)?;
        let mut held = tables(para).peekable();
        // 넓힐 때 표는 글과 함께 통째로 지난다. 표만 든 문단에는 한 번 선다.
        if self.extend || held.peek().is_none() {
            return self.enter_line(at, para, from).map(|l| l.to);
        }
        // 글 없이 표만 든 문단에는 서지 않는다. 거기 선 커서는 표의 왼쪽 위나(글자처럼 놓인 표면) 왼쪽 아래에 있다. 아래는 늘 표 속이다.
        let bare = para.text.is_empty();
        let line = if bare { None } else { self.enter_line(at, para, from) };
        let mut near: Vec<(u32, (u32, f64))> = held.filter_map(|i| Some((i, self.table_edge(at, i)?))).collect();
        near.retain(|(i, edge)| {
            from.is_none_or(|f| match f.what {
                What::Table(own) if own == *i => false,
                What::Row(..) if bare && self.down => true,
                _ => f.is_past(self.down, *edge),
            })
        });
        near.sort_by(|a, b| a.1 .0.cmp(&b.1 .0).then(a.1 .1.total_cmp(&b.1 .1)));
        if !self.down {
            near.reverse();
        }
        let first = |edge: &(u32, f64)| line.as_ref().is_none_or(|l| reached(!self.down, *edge, (l.page, if self.down { l.bottom - 1.0 } else { l.top + 1.0 })));
        let mut ahead: Vec<u32> = near.iter().filter(|(_, edge)| first(edge)).map(|(i, _)| *i).collect();
        // 떠 있는 표 옆에는 글이 흐르거나 다른 표가 놓인다. 나란한 것 가운데서는 가로 자리에 가까운 것으로 간다.
        let text = line.as_ref().filter(|_| !para.text.trim().is_empty());
        if let Some(lead) = ahead.first().filter(|_| near.len() > 1 || text.is_some()).and_then(|i| self.float_at(at, *i)) {
            let along = |page: u32, top: f64, bottom: f64| page == lead.page && top < lead.bottom - 1.0 && lead.top < bottom - 1.0;
            let held = near.iter().filter_map(|(i, _)| self.float_at(at, *i).filter(|h| along(h.page, h.top, h.bottom)).map(|h| (gap(self.x, h.sides), *i)));
            let mut beside: Vec<(f64, u32)> = held.collect();
            beside.sort_by(|a, b| a.0.total_cmp(&b.0));
            let nearest = beside.first().map_or(f64::MAX, |b| b.0);
            if text.is_some_and(|l| along(l.page, l.top, l.bottom) && gap(self.x, l.sides) < nearest) {
                return line.map(|l| l.to);
            }
            ahead.retain(|i| beside.iter().all(|(_, b)| b != i));
            ahead.splice(..0, beside.into_iter().map(|(_, i)| i));
        }
        ahead.into_iter().find_map(|i| self.enter_table(at, i)).or(line.map(|l| l.to))
    }

    /// 떠 있는 표가 가는 쪽의 끝 행이 놓인 쪽에서 차지하는 곳. 글자처럼 놓인 표면 None. 표가 쪽을 넘으면 그 쪽의 남은 곳을 모두 차지한다.
    fn float_at(&self, host: &TextPos, control: u32) -> Option<Held> {
        let table = table_of(self.doc.para_at(host)?, control).filter(|t| !t.common.treat_as_char)?;
        let bounds = |row: u16| {
            let cells = (0u32..).zip(&table.cells).filter(move |(_, c)| (c.row..c.row + c.row_span.max(1)).contains(&row));
            cells.filter_map(|(i, _)| self.doc.geo(&inside(host, control, i, 0)).ok()?.and_then(|g| Some((g.rect.page, g.cell_bounds?))))
        };
        let last = table.row_count.checked_sub(1)?;
        let (near, far) = if self.down { (0, last) } else { (last, 0) };
        let mut held: Option<Held> = None;
        for (page, (x, y, width, height)) in bounds(near).chain(bounds(far)) {
            let (left, right, top, bottom) = (f64::from(x), f64::from(x + width), f64::from(y), f64::from(y + height));
            match &mut held {
                None => held = Some(Held { page, top, bottom, sides: (left, right) }),
                Some(h) if h.page == page => {
                    (h.top, h.bottom) = (h.top.min(top), h.bottom.max(bottom));
                    h.sides = (h.sides.0.min(left), h.sides.1.max(right));
                }
                Some(h) if self.down => h.bottom = f64::MAX,
                Some(h) => h.top = f64::MIN,
            }
        }
        held
    }

    /// 표에서 먼저 만나는 끝(아래로 가면 위 끝)의 쪽과 높이.
    fn table_edge(&self, host: &TextPos, control: u32) -> Option<(u32, f64)> {
        let table = table_of(self.doc.para_at(host)?, control)?;
        let row = if self.down { 0 } else { table.row_count.checked_sub(1)? };
        let cell = table.cells.iter().position(|c| (c.row..c.row + c.row_span.max(1)).contains(&row))?;
        let last = u32::try_from(table.cells[cell].paragraphs.len()).ok()?.checked_sub(1)?;
        let geo = self.doc.geo(&inside(host, control, cell as u32, if self.down { 0 } else { last })).ok()??;
        let (_, y, _, height) = geo.cell_bounds?;
        Some((geo.rect.page, f64::from(if self.down { y } else { y + height })))
    }

    fn enter_table(&self, host: &TextPos, control: u32) -> Option<Place> {
        let table = table_of(self.doc.para_at(host)?, control)?;
        ordered(u32::from(table.row_count), self.down).find_map(|row| self.enter_row(host, control, row as u16, &(0..table.col_count)))
    }

    /// `row`행에서 `cols`열에 걸친 칸 가운데 `x`에 가장 가까운 것의 첫(끝) 줄.
    fn enter_row(&self, host: &TextPos, control: u32, row: u16, cols: &Range<u16>) -> Option<Place> {
        let table = table_of(self.doc.para_at(host)?, control)?;
        let on = |c: &rhwp::model::table::Cell| {
            (c.row..c.row + c.row_span.max(1)).contains(&row) && c.col < cols.end && cols.start < c.col + c.col_span.max(1)
        };
        let mut cells: Vec<(u32, f64)> = (0u32..).zip(&table.cells).filter(|(_, c)| on(c)).map(|(i, _)| (i, 0.0)).collect();
        if cells.len() > 1 {
            for (i, far) in &mut cells {
                let bounds = self.doc.geo(&inside(host, control, *i, 0)).ok().flatten().and_then(|g| g.cell_bounds);
                *far = bounds.map_or(f64::MAX, |(left, _, width, _)| gap(self.x, (f64::from(left), f64::from(left + width))));
            }
            cells.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
        cells.into_iter().find_map(|(cell, _)| {
            let count = u32::try_from(table.cells[cell as usize].paragraphs.len()).ok()?;
            ordered(count, self.down).find_map(|p| self.go_on(&inside(host, control, cell, p), None))
        })
    }

    /// 문단 글에서 `from` 너머의 첫(끝) 줄에서 `x`에 가장 가까운 자리. 그런 줄이 없으면 None.
    fn enter_line(&self, at: &TextPos, para: &Paragraph, from: Option<&From>) -> Option<Line> {
        let len = char_len(&para.text);
        let edge = with_leaf(at, leaf(at), if self.down { 0 } else { len });
        let on = |page: u32, g: &ParaGlyphs| {
            let lines: Vec<Row> = rows(g).into_iter().filter(|r| from.is_none_or(|f| f.is_past_row(self.down, page, r))).collect();
            let first = if self.down { lines.first() } else { lines.last() }?;
            let beside = |r: &&Row| r.area == first.area && beside((r.top, r.bottom), (first.top, first.bottom));
            let level: Vec<&Row> = if self.down { lines.iter().take_while(beside).collect() } else { lines.iter().rev().take_while(beside).collect() };
            let row = level.into_iter().min_by(|a, b| gap(self.x, a.sides).total_cmp(&gap(self.x, b.sides)))?;
            let offset = whole(&para.text, g.on_line(row.index, self.x)?);
            let rect = g.caret_on(offset, row.index)?.rect;
            Some(Line { to: (with_leaf(at, leaf(at), offset), rect), page, top: row.top, bottom: row.bottom, sides: row.sides })
        };
        let Some(f) = from else {
            let drawn = self.doc.pages_near(&edge, para).find_map(|page| Some((page, self.read_on(at, para, page)?)));
            return drawn.and_then(|(page, g)| on(page, &g)).or_else(|| self.enter_unread(at, para, None));
        };
        let read = matches!(f.what, What::Table(_)).then(|| self.read_on(at, para, f.page)).flatten();
        let Some(here) = (if let What::Row(_, _, g) = &f.what { g.as_ref() } else { read.as_ref() }) else {
            return self.enter_unread(at, para, from);
        };
        if let Some(to) = on(f.page, here) {
            return Some(to);
        }
        // 이 쪽에서 끝나는 문단이면 다음 쪽을 보지 않는다.
        let ends = |g: &ParaGlyphs| if self.down { g.next().is_none_or(|n| n >= len) } else { rows(g).first().is_none_or(|r| r.start == 0) };
        if ends(here) {
            return None;
        }
        let page = if self.down { f.page.checked_add(1).filter(|p| *p < self.doc.page_count()) } else { f.page.checked_sub(1) }?;
        self.read_on(at, para, page).and_then(|g| on(page, &g))
    }

    /// 글자 네모를 읽지 못하는 문단(옛 기호, 세로쓰기 등)의 `enter_line`. 커서 네모는 글 차례로 놓이므로 줄의 처음과 끝을 반씩 좁혀 찾는다.
    fn enter_unread(&self, at: &TextPos, para: &Paragraph, from: Option<&From>) -> Option<Line> {
        let len = char_len(&para.text);
        let rect = |k: u32| self.doc.geo(&with_leaf(at, leaf(at), k)).ok().flatten().map(|g| g.rect);
        let sides = |r: &CaretRect| (f64::from(r.y), f64::from(r.y + r.height));
        let past = |f: &From, r: &CaretRect| match f.what {
            What::Row(..) => r.page != f.page || !level(sides(r), (f.top, f.bottom)),
            What::Table(_) => f.is_past(self.down, (r.page, if self.down { sides(r).0 } else { sides(r).1 })),
        };
        // 가는 쪽으로 센 `i`번째 글 자리.
        let nth = |i: u32| if self.down { i } else { len - i };
        let after = match from.map(|f| &f.what) {
            Some(What::Row(start, ..)) => nth((*start).min(len)) + 1,
            _ => 0,
        };
        let first = search(after..len + 1, |i| from.is_none_or(|f| rect(nth(i)).is_some_and(|r| past(f, &r))));
        if first > len {
            return None;
        }
        let edge = rect(nth(first))?;
        let end = search(first + 1..len + 1, |i| rect(nth(i)).is_none_or(|r| r.page != edge.page || !level(sides(&r), sides(&edge))));
        let row = if self.down { first..end } else { len + 1 - end..len + 1 - first };
        let far = |k: u32| rect(k).map_or(f64::MAX, |r| (f64::from(r.x) - self.x).abs());
        let right = search(row.clone(), |k| rect(k).is_some_and(|r| f64::from(r.x) >= self.x));
        let offset = [right.checked_sub(1), Some(right)].into_iter().flatten().filter(|k| row.contains(k)).min_by(|a, b| far(*a).total_cmp(&far(*b)))?;
        let to = with_leaf(at, leaf(at), whole(&para.text, offset));
        let (top, bottom) = sides(&edge);
        let on = rect(to.offset)?;
        Some(Line { to: (to, on), page: edge.page, top, bottom, sides: (f64::from(on.x), f64::from(on.x)) })
    }
}
