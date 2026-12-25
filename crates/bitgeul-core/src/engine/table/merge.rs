//! 칸 합치기·나누기(M3e T4). 본문 표는 `*_native`, 칸 안 표는 `*_by_path_native`(경로가 한 단계면 rhwp가 본문 판으로
//! 넘긴다).
//!
//! - 합치기 `TableMerge{range}`: 범위가 네모(`grid::is_rect`)가 아니면 `CELLS_NOT_RECT`, 범위 안 칸이 하나뿐이면
//!   `BAD_ARGS`. rhwp가 왼쪽 위 칸을 남기고 나머지 칸의 (빈 칸이 아닌) 문단을 줄 우선 차례로 그 칸 끝에 옮긴다.
//! - 합침 풀기 `TableSplit{into: None}`: `split_table_cell_native`. 합친 칸이 아니면 `BAD_ARGS`. 풀린 칸은 비었다.
//! - 나누기 `TableSplit{into: Some([n, m])}`: `split_table_cell_into_native(.., n, m, equal_row_height = true,
//!   merge_first = false)`(rhwp model/table.rs `split_cell_into`를 읽고 정함).
//!   - `merge_first = true`면 합친 칸을 먼저 풀고 왼쪽 위 1×1 칸만 나눈다. 풀린 나머지 칸은 남고 표에 줄·칸이 더
//!     생긴다. 그래서 쓰지 않는다. `false`면 합친 칸이 덮던 자리 안에서 나눈다: 서브칸 자리 수는
//!     `max(n, 합친 줄) × max(m, 합친 칸)`이고, 모자라는 만큼만 표에 줄·칸이 더해진다(그 줄·칸을 지나는 다른 칸은 합친
//!     수가 늘어난다).
//!   - `equal_row_height`는 rhwp에서 `n > 1`이면 어차피 높이를 고르게 나눈다. `n == 1`이면 높이를 그대로 둔다(같은 결과).
//!   - 서브칸 너비는 원래 칸 너비 / `m`(나머지는 첫 칸)이다. 이것이 그 칸의 최소 너비(`grid::min_width`)보다 좁으면
//!     rhwp를 부르기 전에 `TABLE_TOO_NARROW`.
//!
//! 나누기의 `at`은 칸이 덮는 아무 격자 점이어도 된다(그 칸의 왼쪽 위로 바꾼다).
//! 결과(계획 "결과 커서와 칸 선택"): 합치기는 합친 칸 첫 자리와 `Some(범위)`, 나누기는 나뉜 첫 칸 첫 자리와
//! `Some(나뉜 칸 모두의 범위)`.

use rhwp::DocumentCore;

use super::grid::{self, GridCell};
use super::{bad_args, height, model, resolve, rhwp_refused, run, TableAt};
use crate::engine::edit::Applied;
use crate::engine::error::EngineError;
use crate::engine::journal::EditJournal;
use crate::protocol::{CellAt, CellRange, CellSel, EditCmd, ErrorCode, TableRef};

fn merge_cells(core: &mut DocumentCore, at: &TableAt, r: CellRange) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    if at.in_body() {
        core.merge_table_cells_native(s, p, at.control(), r.top, r.left, r.bottom, r.right)
    } else {
        core.merge_table_cells_by_path_native(s, p, &at.path, r.top, r.left, r.bottom, r.right)
    }
    .map(drop)
    .map_err(rhwp_refused("칸 합치기"))
}

fn unmerge(core: &mut DocumentCore, at: &TableAt, row: u16, col: u16) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    if at.in_body() {
        core.split_table_cell_native(s, p, at.control(), row, col)
    } else {
        core.split_table_cell_by_path_native(s, p, &at.path, row, col)
    }
    .map(drop)
    .map_err(rhwp_refused("합침 풀기"))
}

fn split_into(core: &mut DocumentCore, at: &TableAt, table: &TableRef, (row, col): (u16, u16), [n, m]: [u16; 2]) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    let was = model(core, table).map(|t| (t.row_count, t.common.height))?;
    if at.in_body() {
        core.split_table_cell_into_native(s, p, at.control(), row, col, n, m, true, false)
    } else {
        core.split_table_cell_into_by_path_native(s, p, &at.path, row, col, n, m, true, false)
    }
    .map(drop)
    .map_err(rhwp_refused("칸 나누기"))?;
    height::after_split(core, table, was)
}

/// 격자 점을 덮는 칸.
fn covering(g: &grid::Grid, at: CellAt) -> Result<GridCell, EngineError> {
    grid::cell_at(g, at.row, at.col)
        .and_then(|idx| g.cells.iter().find(|c| c.idx == idx).copied())
        .ok_or_else(EngineError::bad_position)
}

fn sel(table: &TableRef, range: CellRange) -> Option<CellSel> {
    Some(CellSel { table: table.clone(), range })
}

fn exec_merge(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    table: &TableRef,
    range: CellRange,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    if range.top == range.bottom && range.left == range.right {
        return Err(bad_args("한 칸은 합칠 수 없음"));
    }
    let g = resolve(core, table)?.grid;
    if !grid::is_rect(&g, &range) {
        return Err(EngineError::new(ErrorCode::CellsNotRect, "네모가 아닌 범위"));
    }
    let inside = g
        .cells
        .iter()
        .filter(|c| range.top <= c.row && c.row <= range.bottom && range.left <= c.col && c.col <= range.right)
        .count();
    if inside < 2 {
        return Err(bad_args("한 칸은 합칠 수 없음"));
    }
    let a = run(core, journal, cmd, table, |core, at| merge_cells(core, at, range), |_| (range.top, range.left))?;
    Ok((a, sel(table, range)))
}

fn exec_split(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    table: &TableRef,
    at: CellAt,
    into: Option<[u16; 2]>,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let g = resolve(core, table)?.grid;
    let cell = covering(&g, at)?;
    let (row, col) = (cell.row, cell.col);
    let (rows, cols) = match into {
        None => {
            if cell.row_span <= 1 && cell.col_span <= 1 {
                return Err(bad_args("합친 칸이 아님"));
            }
            (cell.row_span, cell.col_span)
        }
        Some([n, m]) => {
            let t = model(core, table)?;
            let min = t.cells.get(cell.idx).map_or(0, |c| grid::min_width(t, c));
            if cell.width / u32::from(m.max(1)) < min {
                return Err(EngineError::new(ErrorCode::TableTooNarrow, "나뉜 칸이 최소 너비보다 좁음"));
            }
            (n.max(cell.row_span), m.max(cell.col_span))
        }
    };
    let op = |core: &mut DocumentCore, t: &TableAt| match into {
        None => unmerge(core, t, row, col),
        Some(parts) => split_into(core, t, table, (row, col), parts),
    };
    let a = run(core, journal, cmd, table, op, |_| (row, col))?;
    let range = CellRange { top: row, left: col, bottom: row.saturating_add(rows).saturating_sub(1), right: col.saturating_add(cols).saturating_sub(1) };
    Ok((a, sel(table, range)))
}

/// 합치기·나누기 명령 하나.
pub(super) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    match cmd {
        EditCmd::TableMerge { table, range } => exec_merge(core, journal, cmd, table, *range),
        EditCmd::TableSplit { table, at, into } => exec_split(core, journal, cmd, table, *at, *into),
        _ => Err(EngineError::bad_position()),
    }
}
