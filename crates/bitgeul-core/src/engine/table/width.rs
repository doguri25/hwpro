//! 칸 너비(M3e T5): 세로 금 옮기기(`TableMoveLine`), 너비 같게(`TableEqualize`), 칸 넣기 뒤 놓일 자리에 맞추기(`fit_to_place`).
//!
//! 너비는 칸마다 변화량 목록 하나로 `resize_table_cells_by_cell_path_native`를 한 번 부른다(경로가 한 단계면 rhwp가
//! 본문 판으로 넘긴다). `set_table_column_widths_native`는 모든 칸 너비를 열 너비 합으로 다시 정하므로 쓰지 않는다
//! (계획 "지시와 다르게 정한 것" 3). 고치는 칸이 최소 너비(`grid::min_width`)보다 좁아지면 `TABLE_TOO_NARROW`이고
//! 아무것도 바꾸지 않는다.

use std::collections::BTreeMap;

use rhwp::model::table::Table;
use rhwp::DocumentCore;

use super::grid::{self, Grid};
use super::paint::unchanged;
use super::{bad_args, model, rhwp_refused, run, TableAt};
use crate::engine::edit::Applied;
use crate::engine::error::EngineError;
use crate::engine::journal::EditJournal;
use crate::engine::place::place_width;
use crate::protocol::{CellRange, CellSel, EditCmd, ErrorCode, TableRef, TextPos};

/// 줄마다 이만큼(0.1mm) 안에서 어긋난 금은 같은 금으로 본다.
const LINE_SAME_HU: i64 = 28;

fn too_narrow() -> EngineError {
    EngineError::new(ErrorCode::TableTooNarrow, "칸이 최소 너비보다 좁아짐")
}

/// 칸 `idx`의 너비를 `width`에서 `new`로 바꿔도 되는가: 줄어들면서 최소 너비보다 좁아지면 안 된다.
fn check_min(table: &Table, idx: usize, width: u32, new: i64) -> Result<(), EngineError> {
    let Some(cell) = table.cells.get(idx) else { return Err(EngineError::bad_position()) };
    if new < i64::from(width) && new < i64::from(grid::min_width(table, cell)) {
        return Err(too_narrow());
    }
    Ok(())
}

/// 금 `line`을 `delta`만큼 옮길 때 칸마다 변화량(모형 칸 순번, HU).
/// 오른쪽 끝이 그 금인 칸은 `+delta`, 오른쪽 끝 금이 아니면 왼쪽 끝이 그 금인 칸은 `−delta`. 금을 가로지르는 칸은 그대로.
fn line_updates(table: &Table, grid: &Grid, line: u16, delta: i32) -> Result<Vec<(usize, i32)>, EngineError> {
    let mut out = Vec::new();
    for g in &grid.cells {
        let d = if g.col.saturating_add(g.col_span) == line {
            delta
        } else if line < grid.cols && g.col == line {
            -delta
        } else {
            continue;
        };
        check_min(table, g.idx, g.width, i64::from(g.width) + i64::from(d))?;
        out.push((g.idx, d));
    }
    Ok(out)
}

/// 세로줄 `left..=right`를 같은 너비로 나눌 때 칸마다 변화량. 금은 모든 줄에서 함께 움직이고 양끝 금은 그대로다.
/// 줄마다 금의 자리가 다른 표는 어느 금을 맞출지 알 수 없어 `BAD_ARGS`다. 모두 합친 칸에 덮여 보이지 않는 금은 세지 않는다.
fn equal_updates(table: &Table, grid: &Grid, left: u16, right: u16) -> Result<Vec<(usize, i32)>, EngineError> {
    let uneven = || bad_args("줄마다 다른 세로 금");
    let (edges, _) = spans(grid);
    let mut lines: BTreeMap<u16, i64> = BTreeMap::new();
    for (g, (l, r)) in grid.cells.iter().zip(edges) {
        for (line, x) in [(g.col, l), (g.col.saturating_add(g.col_span), r)] {
            let x = i64::try_from(x).map_err(|_| uneven())?;
            if (*lines.entry(line).or_insert(x) - x).abs() > LINE_SAME_HU {
                return Err(uneven());
            }
        }
    }
    let end = right.saturating_add(1);
    let (Some(&from), Some(&to)) = (lines.get(&left), lines.get(&end)) else { return Err(uneven()) };
    let n = lines.range(left..=end).count() as i64 - 1;
    let moved: BTreeMap<u16, i64> =
        (0..).zip(lines.range(left..=end)).map(|(k, (line, x))| (*line, from + (to - from) * k / n.max(1) - x)).collect();
    let by = |line: u16| moved.get(&line).copied().unwrap_or(0);
    let mut out = Vec::new();
    for g in &grid.cells {
        let d = by(g.col.saturating_add(g.col_span)) - by(g.col);
        check_min(table, g.idx, g.width, i64::from(g.width) + d)?;
        if d != 0 {
            out.push((g.idx, i32::try_from(d).map_err(|_| too_narrow())?));
        }
    }
    Ok(out)
}

/// 칸마다 변화량을 rhwp에 한 번에 준다.
fn resize(core: &mut DocumentCore, at: &TableAt, updates: &[(usize, i32)]) -> Result<(), EngineError> {
    if updates.is_empty() {
        return Ok(());
    }
    let json = serde_json::Value::Array(
        updates.iter().map(|(i, d)| serde_json::json!({ "cellIdx": i, "widthDelta": d })).collect(),
    )
    .to_string();
    core.resize_table_cells_by_cell_path_native(at.section as usize, at.para as usize, &at.path, &json)
        .map(drop)
        .map_err(rhwp_refused("칸 너비"))
}

/// 칸마다 (왼쪽 끝, 오른쪽 끝) HU 자리: 칸의 첫 줄에서 왼쪽에 있는 칸 너비의 합부터. 표 너비는 줄 합 가운데 가장 큰 것.
pub(super) fn spans(grid: &Grid) -> (Vec<(u64, u64)>, u64) {
    let row_cells = |r: u16| grid.cells.iter().filter(move |g| g.row <= r && r < g.row.saturating_add(g.row_span));
    let total = (0..grid.rows).map(|r| row_cells(r).map(|g| u64::from(g.width)).sum::<u64>()).max().unwrap_or(0);
    let edges = grid
        .cells
        .iter()
        .map(|g| {
            let left: u64 = row_cells(g.row).filter(|o| o.col < g.col).map(|o| u64::from(o.width)).sum();
            (left, left + u64::from(g.width))
        })
        .collect();
    (edges, total)
}

/// 칸 넣기 뒤 너비 맞추기: 표 너비 `T`가 놓일 자리 너비 `W`보다 크면 금 자리를 모두 `W/T` 비율로 옮긴다.
/// 칸마다 새 너비 = 비례한 오른쪽 금 − 비례한 왼쪽 금. 어느 칸이 최소보다 좁아지면 `TABLE_TOO_NARROW`(바꾸기 전에 막는다).
/// 놓일 자리 너비를 못 읽으면 맞추지 않는다(로그).
pub(super) fn fit_to_place(core: &mut DocumentCore, table: &TableRef) -> Result<(), EngineError> {
    let place = TextPos { section: table.section, para: table.para, offset: 0, cell: table.cell.clone() };
    let w = match place_width(core, &place) {
        Ok(w) => u64::from(w),
        Err(e) => {
            eprintln!("빛글: 칸 넣기 뒤 너비 맞추기 건너뜀: {}", e.detail);
            return Ok(());
        }
    };
    let total = spans(&super::resolve(core, table)?.grid).1;
    if total <= w { Ok(()) } else { scale_to(core, table, w) }
}

/// 표의 너비를 `w`로: 금의 자리를 모두 같은 비율로 옮긴다. 줄이다가 최소 너비보다 좁아지는 칸이 있으면 `TABLE_TOO_NARROW`이고 아무것도 바꾸지 않는다.
pub(super) fn scale_to(core: &mut DocumentCore, table: &TableRef, w: u64) -> Result<(), EngineError> {
    let at = super::resolve(core, table)?;
    let (edges, total) = spans(&at.grid);
    if total == 0 {
        return Ok(());
    }
    let t = model(core, table)?;
    let scale = |x: u64| (x * w + total / 2) / total;
    let mut updates = Vec::new();
    for (g, (l, r)) in at.grid.cells.iter().zip(edges) {
        let new = scale(r).saturating_sub(scale(l));
        let new = i64::try_from(new).unwrap_or(i64::MAX);
        check_min(t, g.idx, g.width, new)?;
        let d = i32::try_from(new - i64::from(g.width)).map_err(|_| too_narrow())?;
        if d != 0 {
            updates.push((g.idx, d));
        }
    }
    resize(core, &at, &updates)
}

/// 금 옮기기. 결과 커서는 (0, 0) 칸 첫 자리, `cells`는 None. `delta == 0`은 `edit::is_noop`이 먼저 걸러 여기 오지 않는다.
pub(super) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let (EditCmd::TableMoveLine { table, .. } | EditCmd::TableEqualize { table, .. }) = cmd else {
        return Err(EngineError::bad_position());
    };
    let at = super::resolve(core, table)?;
    let tbl = model(core, table)?;
    let updates = match cmd {
        EditCmd::TableMoveLine { line, delta, .. } => line_updates(tbl, &at.grid, *line, *delta)?,
        EditCmd::TableEqualize { range, .. } => equal_updates(tbl, &at.grid, range.left, range.right)?,
        _ => return Err(EngineError::bad_position()),
    };
    if updates.is_empty() {
        let first = CellRange { top: 0, left: 0, bottom: 0, right: 0 };
        return Ok((unchanged(table, &at.grid, &first), None));
    }
    let a = run(core, journal, cmd, table, |core, at| resize(core, at, &updates), |_| (0, 0))?;
    Ok((a, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::table::grid::GridCell;

    fn g(row: u16, col: u16, col_span: u16, width: u32, idx: usize) -> GridCell {
        GridCell { row, col, row_span: 1, col_span, width, idx }
    }

    #[test]
    fn spans_follow_rows() {
        let grid = Grid { rows: 2, cols: 3, cells: vec![g(0, 0, 2, 300, 0), g(0, 2, 1, 100, 1), g(1, 0, 1, 100, 2), g(1, 1, 1, 200, 3), g(1, 2, 1, 100, 4)] };
        let (edges, total) = spans(&grid);
        assert_eq!(total, 400);
        assert_eq!(edges, vec![(0, 300), (300, 400), (0, 100), (100, 300), (300, 400)]);
    }
}
