//! 표 칸을 모양째 복사하고 붙이기(`doc_copy_cells`, `EditCmd::TablePaste`, `EditCmd::TablePasteNew`).
//!
//! 복사는 고른 칸들의 모형을 통째로 뜬다: 글과 모양, 안쪽 표, 그림, 배경과 테두리, 안 여백, 글의 세로 자리. 옮길 수 없는 것(각주, 메모 따위)은 뜰 때
//! 빼고 센다(`graft.rs`).
//!
//! 있는 표에 붙이면 그 칸이 뜬 칸과 같아진다. 뜬 자리에 도로 붙이면 아무것도 바뀌지 않는다. 칸의 자리와 너비, 합친 모양은 붙는 표의 것을 지킨다. 칸 하나를 떴으면 고른 칸마다 넣고, 고른 줄·칸이 뜬 것의
//! 몇 배면 되풀이하고, 아니면 고른 왼쪽 위부터 한 번 넣는다(화면의 `planFill`과 같은 규칙). 붙인 묶음의 바깥 변에 선이 있으면 맞닿은 이웃 칸의 변도 그
//! 선으로 맞춘다: 맞닿은 두 변은 굵은 쪽이 보이기 때문이다. 선이 없으면 이웃의 선을 지우지 않는다.
//!
//! 본문이나 칸 안에 새로 붙이면 뜬 칸들만 한 새 표를 만든다. 합친 칸과 너비 비율을 그대로 두고, 놓일 자리보다 넓을 때만 같은 비율로 줄인다.

use std::sync::Arc;

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::{Cell, Table};
use rhwp::model::Padding;
use rhwp::DocumentCore;

use super::edges::Edges;
use super::grid::{Grid, GridCell};
use super::paint::{lines_of, overlapping, remeasure, settle_lines, unchanged, Side};
use super::{bad_args, create, height, model, model_mut, resolve, run, width, TableAt};
use crate::engine::edit::Applied;
use crate::engine::error::EngineError;
use crate::engine::format;
use crate::engine::graft::{Lost, Soil};
use crate::engine::journal::EditJournal;
use crate::engine::place::place_width;
use crate::engine::DocEngine;
use crate::protocol::{CellRange, CellSel, CellStep, Dropped, EditCmd, ErrorCode, TableRef, TextPos, NEW_TABLE_SIDE_GAP_HU, TABLE_MAX_COLS, TABLE_MAX_ROWS};

/// 뜬 칸들. 화면에는 가지 않는다(`EditCmd::TablePaste`의 숨은 값).
#[derive(Debug, Clone)]
pub struct Cells {
    clip: Arc<Clip>,
    /// 뜬 그 문서에 붙이는가.
    here: bool,
}

impl PartialEq for Cells {
    fn eq(&self, o: &Self) -> bool {
        self.here == o.here && Arc::ptr_eq(&self.clip, &o.clip)
    }
}

impl Eq for Cells {}

impl Cells {
    /// 다른 문서에 붙일 것.
    pub fn away(&self) -> Cells {
        Cells { here: false, ..self.clone() }
    }

    /// 칸 안에 표나 그림, 도형 같은 개체가 들었는가.
    pub fn objects(&self) -> bool {
        let object = |c: &Control| matches!(c, Control::Table(_) | Control::Picture(_) | Control::Shape(_) | Control::Equation(_) | Control::Form(_));
        self.clip.cells.iter().flat_map(|c| &c.paragraphs).any(|p| p.controls.iter().any(object))
    }

    /// 줄과 칸의 수.
    pub fn size(&self) -> (u16, u16) {
        (self.clip.rows, self.clip.cols)
    }
}

#[derive(Debug)]
struct Clip {
    rows: u16,
    cols: u16,
    /// 왼쪽 위가 (0, 0)인 자리로 옮긴 칸들. 줄 우선 차례다.
    cells: Vec<Cell>,
    /// 표의 안 여백, 칸 사이 간격, 표의 테두리·배경 번호.
    pad: Padding,
    spacing: i16,
    border: u16,
    soil: Soil,
}

impl DocEngine {
    /// `table`의 `range`와 겹치는 칸들을 모양째 뜬다(`doc_copy_cells`). 합친 칸이 걸치면 그 칸까지 넓힌다. 뜰 수 없는 문서면(마크다운·odt, 조합 중)
    /// `None`. 보기 전용 문서와 잠긴 표에서도 된다.
    pub fn copy_cells(&self, table: &TableRef, range: &CellRange) -> Result<Option<(Cells, Dropped)>, EngineError> {
        if self.has_blocks() || self.is_composing() {
            return Ok(None);
        }
        let at = resolve(&self.core, table)?;
        if range.top > range.bottom || range.left > range.right || range.bottom >= at.grid.rows || range.right >= at.grid.cols {
            return Err(EngineError::bad_position());
        }
        let t = model(&self.core, table)?;
        let range = whole(&at.grid, *range);
        let mut cells: Vec<Cell> = overlapping(&at.grid.cells, &range).filter_map(|g| t.cells.get(g.idx).cloned()).collect();
        let (mut rows, mut cols) = (range.bottom - range.top + 1, range.right - range.left + 1);
        for c in &mut cells {
            (c.row, c.col) = (c.row - range.top, c.col - range.left);
        }
        // 합친 칸 하나는 한 칸짜리다.
        if let [one] = cells.as_mut_slice() {
            (one.row_span, one.col_span, rows, cols) = (1, 1, 1, 1);
        }
        let mut dropped = Dropped::default();
        let mut lists: Vec<&mut Vec<Paragraph>> = cells.iter_mut().map(|c| &mut c.paragraphs).collect();
        let soil = Soil::take(&self.core, &mut lists, &mut dropped);
        let clip = Clip { rows, cols, cells, pad: t.padding, spacing: t.cell_spacing, border: t.border_fill_id, soil };
        Ok(Some((Cells { clip: Arc::new(clip), here: true }, dropped)))
    }
}

/// 걸친 합친 칸까지 넓힌 범위.
fn whole(grid: &Grid, mut r: CellRange) -> CellRange {
    loop {
        let was = r;
        for g in overlapping(&grid.cells, &was) {
            r.top = r.top.min(g.row);
            r.left = r.left.min(g.col);
            r.bottom = r.bottom.max(g.row + g.row_span - 1);
            r.right = r.right.max(g.col + g.col_span - 1);
        }
        if r == was {
            return r;
        }
    }
}

pub(super) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    let (EditCmd::TablePaste { cells, .. } | EditCmd::TablePasteNew { cells, .. }) = cmd else { return Ok(()) };
    let cells = cells.as_ref().ok_or_else(|| bad_args("뜬 칸이 없음"))?;
    match cmd {
        EditCmd::TablePasteNew { .. } if cells.clip.rows > TABLE_MAX_ROWS || cells.clip.cols > TABLE_MAX_COLS => Err(EngineError::new(ErrorCode::TableSize, "표 크기 밖")),
        _ => Ok(()),
    }
}

/// 붙일 자리.
struct Spots {
    /// (표의 칸 순번, 뜬 칸 순번)
    put: Vec<(usize, usize)>,
    /// 뜬 쪽에서는 합친 칸에 가린 자리인데 여기서는 따로인 칸. 옛 글이 남으면 붙인 값과 섞이므로 비운다.
    clear: Vec<usize>,
    /// 붙는 범위.
    range: CellRange,
}

fn spots(g: &Grid, r: &CellRange, clip: &Clip) -> Spots {
    let (h, w) = (clip.rows, clip.cols);
    let (sh, sw) = (r.bottom - r.top + 1, r.right - r.left + 1);
    let (down, across) = if sh % h == 0 && sw % w == 0 { (sh / h, sw / w) } else { (1, 1) };
    let anchors: std::collections::HashMap<(u16, u16), usize> = g.cells.iter().map(|c| ((c.row, c.col), c.idx)).collect();
    let (mut put, mut clear) = (Vec::new(), Vec::new());
    for i in 0..down {
        for j in 0..across {
            for (k, c) in clip.cells.iter().enumerate() {
                for (y, x) in (0..c.row_span.max(1)).flat_map(|y| (0..c.col_span.max(1)).map(move |x| (y, x))) {
                    let at = (r.top.checked_add(i * h + c.row + y), r.left.checked_add(j * w + c.col + x));
                    let Some(idx) = at.0.zip(at.1).and_then(|at| anchors.get(&at)) else { continue };
                    if (y, x) == (0, 0) {
                        put.push((*idx, k));
                    } else {
                        clear.push(*idx);
                    }
                }
            }
        }
    }
    let end = |from: u16, n: u32, all: u16| (u32::from(from) + n - 1).min(u32::from(all) - 1) as u16;
    let bottom = end(r.top, u32::from(down) * u32::from(h), g.rows);
    let right = end(r.left, u32::from(across) * u32::from(w), g.cols);
    Spots { put, clear, range: CellRange { bottom, right, ..*r } }
}

/// 글도 개체도 없는 칸인가.
fn bare(c: &Cell) -> bool {
    matches!(c.paragraphs.as_slice(), [p] if p.text.is_empty() && p.controls.is_empty())
}

/// 붙여도 달라질 것이 없는가(뜬 자리에 도로 붙였다). 모형을 통째로 견준다.
fn as_it_is(t: &Table, clip: &Clip, at: &Spots) -> bool {
    let shape = |c: &Cell| {
        let (row, col) = (0, 0);
        format!("{:?}", Cell { row, col, row_span: 1, col_span: 1, width: 0, height: 0, ..c.clone() })
    };
    at.clear.iter().all(|&i| bare(&t.cells[i])) && at.put.iter().all(|&(to, from)| shape(&t.cells[to]) == shape(&clip.cells[from]))
}

/// 칸을 붙이거나 줄, 칸을 지우면 표에서 사라지는 칸들과, 그 대신 들어오는 칸들. 그런 명령이 아니면 `None`이다.
pub(crate) fn replaced<'a>(core: &'a DocumentCore, cmd: &'a EditCmd) -> Option<(Vec<&'a Cell>, Vec<&'a Cell>)> {
    let whole = |table: &TableRef, inside: &dyn Fn(&Cell) -> bool| Some((model(core, table).ok()?.cells.iter().filter(|c| inside(c)).collect(), Vec::new()));
    let (table, range, cells) = match cmd {
        EditCmd::TablePaste { table, range, cells: Some(cells), .. } => (table, range, cells),
        EditCmd::TableDeleteRows { table, top, bottom } => return whole(table, &|c| *top <= c.row && c.row + c.row_span.max(1) - 1 <= *bottom),
        EditCmd::TableDeleteCols { table, left, right } => return whole(table, &|c| *left <= c.col && c.col + c.col_span.max(1) - 1 <= *right),
        _ => return None,
    };
    let (t, grid) = (model(core, table).ok()?, resolve(core, table).ok()?.grid);
    let spots = spots(&grid, range, &cells.clip);
    let gone = spots.put.iter().map(|p| p.0).chain(spots.clear.iter().copied()).filter_map(|i| t.cells.get(i)).collect();
    // 다른 문서에서 뜬 칸의 그림 번호는 이 문서의 것이 아니다.
    let new = if cells.here { spots.put.iter().map(|p| &cells.clip.cells[p.1]).collect() } else { Vec::new() };
    Some((gone, new))
}

/// 뜬 칸 하나의 모양과 글(이 문서의 번호로 바꾼 것)을 칸 `to`에 입힌다. 자리와 크기는 그대로다.
fn put(to: &mut Cell, from: &Cell, paras: Vec<Paragraph>, border: u16, clip_pad: &Padding, own_pad: &Padding) {
    to.paragraphs = paras;
    to.border_fill_id = border;
    to.vertical_align = from.vertical_align;
    to.text_direction = from.text_direction;
    to.line_wrap = from.line_wrap;
    // 칸이 제 여백을 쓰지 않았으면 보이던 것은 뜬 표의 여백이다.
    if from.apply_inner_margin || clip_pad == own_pad {
        to.padding = from.padding;
        to.set_apply_inner_margin(from.apply_inner_margin);
    } else {
        to.padding = *clip_pad;
        to.set_apply_inner_margin(true);
    }
}

/// 새로 놓은 칸 `idx`들의 문단 줄을 그 너비로 다시 잰다.
fn relay(core: &mut DocumentCore, at: &TableAt, idx: impl Iterator<Item = usize>) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    for i in idx {
        let table = TableRef { section: at.section, para: at.para, cell: at.path[..at.path.len() - 1].iter().map(|x| CellStep { control: x.0 as u32, cell: x.1 as u32, para: x.2 as u32 }).collect(), control: at.control() as u32 };
        let shapes: Vec<u32> = model(core, &table)?.cells[i].paragraphs.iter().map(|p| p.char_shapes.first().map_or(0, |r| r.char_shape_id)).collect();
        let mut path = at.path.clone();
        for (q, shape) in shapes.into_iter().enumerate() {
            if let Some(last) = path.last_mut() {
                (last.1, last.2) = (i, q);
            }
            // 빈 범위에 모양을 주면 모양은 그대로 두고 줄만 다시 잰다(`brush::apply`).
            core.set_char_shape_id_in_cell_by_path(s, p, &path, 0, 0, shape).map_err(|e| EngineError::edit_failed(format!("붙인 칸의 줄: {e}")))?;
        }
    }
    Ok(())
}

/// `TablePaste` 실행.
pub(super) fn exec_paste(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<(Applied, Option<CellSel>), EngineError> {
    let EditCmd::TablePaste { table, range, cells: Some(cells), .. } = cmd else { return Err(bad_args("뜬 칸이 없음")) };
    let clip = &*cells.clip;
    let at = resolve(core, table)?;
    let spots = spots(&at.grid, range, clip);
    if spots.put.is_empty() {
        return Err(bad_args("붙일 칸이 없음"));
    }
    let own = model(core, table)?;
    if cells.here && clip.pad == own.padding && as_it_is(own, clip, &spots) && clip.soil.still(core) {
        return Ok((unchanged(table, &at.grid, &spots.range), Some(CellSel { table: table.clone(), range: spots.range })));
    }
    let Spots { put: todo, clear, range } = spots;
    let mut lost = Lost::default();
    let above = journal.highest.field;
    let op = |core: &mut DocumentCore, at: &TableAt| {
        let own = model(core, table)?.padding;
        for &(to, from) in &todo {
            let from = &clip.cells[from];
            let first = model(core, table)?.cells[to].paragraphs.first();
            let base = first.map_or((0, 0), |p| (p.char_shapes.first().map_or(0, |r| r.char_shape_id), p.para_shape_id));
            let mut paras = from.paragraphs.clone();
            clip.soil.plant(core, cells.here, above, base, &mut [&mut paras], &mut lost);
            let border = clip.soil.plant_border(core, cells.here, from.border_fill_id, &mut lost);
            put(&mut model_mut(core, table)?.cells[to], from, paras, border, &clip.pad, &own);
        }
        for &i in &clear {
            let c = &mut model_mut(core, table)?.cells[i];
            c.paragraphs = vec![c.paragraphs.first().map_or_else(Paragraph::new_empty, |p| Paragraph { char_shapes: p.char_shapes.first().cloned().into_iter().collect(), ..Paragraph::new_empty_like(p) })];
        }
        core.document_mut().sections[at.section as usize].raw_stream = None;
        core.refresh_section_native(at.section as usize).map_err(super::rhwp_refused("칸 붙이기"))?;
        meet(core, at, table, &todo)?;
        relay(core, at, todo.iter().map(|t| t.0).chain(clear.iter().copied()))?;
        remeasure(core, at)
    };
    let mut a = run(core, journal, cmd, table, op, |_| (range.top, range.left))?;
    to_end(core, &mut a.caret);
    journal.left_out.append(&mut lost.left_out);
    Ok((a, Some(CellSel { table: table.clone(), range })))
}

/// 칸의 처음을 가리키는 자리를 그 칸 글의 끝으로: 이어 치는 글이 붙인 글 뒤에 붙는다.
fn to_end(core: &DocumentCore, pos: &mut TextPos) {
    let Some(last) = pos.cell.last().cloned() else { return };
    let table = TableRef { section: pos.section, para: pos.para, cell: pos.cell[..pos.cell.len() - 1].to_vec(), control: last.control };
    let Some(cell) = model(core, &table).ok().and_then(|t| t.cells.get(last.cell as usize)) else { return };
    let Some((i, p)) = cell.paragraphs.iter().enumerate().next_back() else { return };
    pos.cell.pop();
    pos.cell.push(CellStep { para: i as u32, ..last });
    pos.offset = p.text.chars().count() as u32;
}

/// 붙인 칸들의 바깥 변에 그은 선으로, 맞닿은 이웃 칸의 변을 맞춘다. 엇갈려 합친 칸이라 그럴 수 없으면 두고 본다.
fn meet(core: &mut DocumentCore, at: &TableAt, table: &TableRef, todo: &[(usize, usize)]) -> Result<(), EngineError> {
    let tbl = model(core, table)?;
    let was = lines_of(&core.document().doc_info, tbl);
    let all = &at.grid.cells;
    let ours: std::collections::HashSet<usize> = todo.iter().map(|t| t.0).collect();
    let mut want: Vec<(usize, usize, Side)> = Vec::new();
    for g in all.iter().filter(|g| ours.contains(&g.idx)) {
        for (i, line) in was.cells[g.idx].iter().enumerate() {
            let outer = super::paint::touching(all, g, i).all(|(n, _)| !ours.contains(&n));
            if outer && line.kind != 0 {
                want.push((g.idx, i, *line));
            }
        }
    }
    let Some(plan) = Edges::new(tbl, all).plan(&was, &want).filter(|p| *p != was) else { return Ok(()) };
    let old = (tbl.cells.iter().map(|c| c.border_fill_id).collect(), tbl.zones.iter().map(|z| z.border_fill_id).collect());
    settle_lines(core, at, table, &plan, &was, &old)
}

/// `TablePasteNew` 실행.
pub(super) fn exec_new(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<(Applied, Option<CellSel>), EngineError> {
    let EditCmd::TablePasteNew { at, cells: Some(cells), .. } = cmd else { return Err(bad_args("뜬 칸이 없음")) };
    let clip = &*cells.clip;
    let widths = fitted(clip, place_width(core, at)?)?;
    let total: u32 = widths.iter().zip(&clip.cells).filter(|(_, c)| c.row == 0).map(|(w, _)| *w).sum();
    let mut lost = Lost::default();
    let above = journal.highest.field;
    let fill = |core: &mut DocumentCore, table: &TableRef| {
        let base = format::paragraph(core, at).map_or((0, 0), |p| (p.char_shapes.first().map_or(0, |r| r.char_shape_id), p.para_shape_id));
        let mut new = clip.cells.clone();
        let mut lists: Vec<&mut Vec<Paragraph>> = new.iter_mut().map(|c| &mut c.paragraphs).collect();
        clip.soil.plant(core, cells.here, above, base, &mut lists, &mut lost);
        for (c, w) in new.iter_mut().zip(&widths) {
            c.border_fill_id = clip.soil.plant_border(core, cells.here, c.border_fill_id, &mut lost);
            c.shift_text_area_width(i64::from(*w) - i64::from(c.width));
            c.width = *w;
        }
        let border = clip.soil.plant_border(core, cells.here, clip.border, &mut lost);
        let t = model_mut(core, table)?;
        (t.cells, t.padding, t.cell_spacing, t.border_fill_id) = (new, clip.pad, clip.spacing, border);
        t.row_sizes = (0..clip.rows).map(|r| clip.cells.iter().filter(|c| c.row == r).count() as i16).collect();
        t.repeat_header = true;
        t.rebuild_grid();
        t.update_ctrl_dimensions();
        core.document_mut().sections[at.section as usize].raw_stream = None;
        core.refresh_section_native(at.section as usize).map_err(super::rhwp_refused("칸 붙이기"))?;
        let now = resolve(core, table)?;
        relay(core, &now, 0..clip.cells.len())?;
        remeasure(core, &now)
    };
    let even = even(total, clip.cols);
    let (mut a, table) = create::make(core, journal, cmd, at, (clip.rows, clip.cols), &even, fill)?;
    if !table.cell.is_empty() {
        height::grow(core, &mut journal.watch, &table)?;
    }
    to_end(core, &mut a.caret);
    journal.left_out.append(&mut lost.left_out);
    let range = CellRange { top: 0, left: 0, bottom: clip.rows - 1, right: clip.cols - 1 };
    Ok((a, Some(CellSel { table, range })))
}

fn even(total: u32, cols: u16) -> Vec<u32> {
    let cols = u32::from(cols.max(1));
    (0..cols).map(|i| (total * (i + 1)) / cols - (total * i) / cols).collect()
}

/// 새 표에서의 칸마다의 너비: 뜬 그대로, 놓일 자리보다 넓으면 같은 비율로 줄인 것. 어느 칸이 너무 좁아지면 `TABLE_TOO_NARROW`.
fn fitted(clip: &Clip, place: u32) -> Result<Vec<u32>, EngineError> {
    let cells = clip
        .cells
        .iter()
        .enumerate()
        .map(|(idx, c)| GridCell { row: c.row, col: c.col, row_span: c.row_span.max(1), col_span: c.col_span.max(1), width: c.width, idx })
        .collect();
    let (edges, total) = width::spans(&Grid { rows: clip.rows, cols: clip.cols, cells });
    let room = u64::from(place.saturating_sub(NEW_TABLE_SIDE_GAP_HU));
    if total <= room {
        return Ok(clip.cells.iter().map(|c| c.width).collect());
    }
    let scale = |x: u64| (x * room + total / 2) / total.max(1);
    let sizes = edges.iter().zip(&clip.cells).map(|((l, r), c)| {
        let w = (scale(*r) - scale(*l)) as u32;
        let pad = if c.apply_inner_margin { &c.padding } else { &clip.pad };
        let min = u32::from(pad.left.max(0) as u16) + u32::from(pad.right.max(0) as u16) + crate::protocol::CELL_MIN_TEXT_HU;
        if w < min.min(c.width) { Err(EngineError::new(ErrorCode::TableTooNarrow, "붙일 표가 놓일 자리보다 넓음")) } else { Ok(w) }
    });
    sizes.collect()
}
