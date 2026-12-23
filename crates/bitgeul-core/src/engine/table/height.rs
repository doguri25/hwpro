//! 줄 높이: 정한 값으로(`TableRowHeight`), 고른 줄을 같게(`TableEqualize`).
//! 고른 줄의 칸에 같은 높이를 적고, 그 줄에 걸친 합친 칸은 달라진 만큼 늘리거나 줄인다.
//!
//! 적은 높이는 '적어도 이만큼'이다. 글이 더 높으면 rhwp는 글에 맞춰 그린다. 글의 높이는 그려 봐야 알 수 있으므로, 같게 할 때는
//! 먼저 평균을 적고 그려서 더 높은 줄이 있으면 모두 그 높이로 다시 적는다.

use rhwp::model::table::Table;
use rhwp::DocumentCore;

use super::grid::Grid;
use super::paint::unchanged;
use super::{bad_args, model, resolve, rhwp_refused, run, TableAt};
use crate::engine::edit::Applied;
use crate::engine::error::EngineError;
use crate::engine::journal::EditJournal;
use crate::engine::table_query::drawn_rows;
use crate::protocol::{CellRange, CellSel, EditCmd, TableRef, HU_PER_PX, ROW_HEIGHT_HU};

/// 이만큼(px)보다 가까운 두 높이는 같다.
const SAME_PX: f32 = 0.5;

/// 칸마다 높이 변화량(모형 칸 순번, HU). 그대로 둘 칸은 없다.
fn updates(table: &Table, grid: &Grid, top: u16, bottom: u16, height: u32) -> Vec<(usize, i64)> {
    let now = table.get_row_heights();
    let height = i64::from(height);
    let row = |r: u16| height - now.get(usize::from(r)).map_or(height, |h| i64::from(*h));
    let of = |g: &super::grid::GridCell| {
        let last = g.row.saturating_add(g.row_span).saturating_sub(1);
        if g.row_span > 1 {
            return (g.row.max(top)..=last.min(bottom)).map(row).sum();
        }
        // rhwp는 적힌 값을 부호 있는 수로 읽어 더한다.
        table.cells.get(g.idx).map_or(0, |c| height - i64::from(c.height as i32))
    };
    let hit = grid.cells.iter().filter(|g| g.row <= bottom && top < g.row.saturating_add(g.row_span));
    hit.map(|g| (g.idx, of(g))).filter(|(_, d)| *d != 0).collect()
}

fn set_rows(core: &mut DocumentCore, at: &TableAt, table: &TableRef, top: u16, bottom: u16, height: u32) -> Result<(), EngineError> {
    let all = updates(model(core, table)?, &at.grid, top, bottom, height);
    if all.is_empty() {
        return Ok(());
    }
    let json: serde_json::Value = all.iter().map(|(i, d)| serde_json::json!({ "cellIdx": i, "heightDelta": d })).collect();
    core.resize_table_cells_by_cell_path_native(at.section as usize, at.para as usize, &at.path, &json.to_string())
        .map(drop)
        .map_err(rhwp_refused("줄 높이"))
}

/// 고른 줄마다 그려진 높이(px). 합친 칸뿐이라 잴 수 없는 줄이 있으면 `BAD_ARGS`.
fn drawn(core: &DocumentCore, table: &TableRef, top: u16, bottom: u16) -> Result<Vec<f32>, EngineError> {
    let all = drawn_rows(core, table);
    (top..=bottom).map(|r| all.get(usize::from(r)).copied().flatten()).collect::<Option<_>>().ok_or_else(|| bad_args("높이를 잴 수 없는 줄"))
}

fn tallest(rows: &[f32]) -> f32 {
    rows.iter().copied().fold(0.0, f32::max)
}

fn to_hu(px: f32) -> u32 {
    ((px * HU_PER_PX as f32).ceil() as u32).clamp(*ROW_HEIGHT_HU.start(), *ROW_HEIGHT_HU.end())
}

/// 배치 안에서 부른다. 쪽 배정은 배치가 끝나야 새로 나므로 재는 동안만 배치를 닫는다.
fn equal_rows(core: &mut DocumentCore, at: &TableAt, table: &TableRef, top: u16, bottom: u16, mean: f32) -> Result<(), EngineError> {
    set_rows(core, at, table, top, bottom, to_hu(mean))?;
    core.end_batch_native().map_err(rhwp_refused("줄 높이 재기"))?;
    let now = drawn(core, table, top, bottom);
    core.begin_batch_native().map_err(rhwp_refused("줄 높이 재기"))?;
    let most = tallest(&now?);
    if most > mean + SAME_PX {
        set_rows(core, at, table, top, bottom, to_hu(most))?;
    }
    Ok(())
}

pub(super) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let nothing = |table: &TableRef, grid: &Grid| {
        let first = CellRange { top: 0, left: 0, bottom: 0, right: 0 };
        Ok((unchanged(table, grid, &first), None))
    };
    match cmd {
        EditCmd::TableRowHeight { table, top, bottom, height } => {
            let at = resolve(core, table)?;
            if updates(model(core, table)?, &at.grid, *top, *bottom, *height).is_empty() {
                return nothing(table, &at.grid);
            }
            let op = |core: &mut DocumentCore, at: &TableAt| set_rows(core, at, table, *top, *bottom, *height);
            Ok((run(core, journal, cmd, table, op, |_| (0, 0))?, None))
        }
        EditCmd::TableEqualize { table, range, .. } => {
            let at = resolve(core, table)?;
            let now = drawn(core, table, range.top, range.bottom)?;
            let mean = now.iter().sum::<f32>() / now.len() as f32;
            if tallest(&now) <= mean + SAME_PX {
                return nothing(table, &at.grid);
            }
            let op = |core: &mut DocumentCore, at: &TableAt| equal_rows(core, at, table, range.top, range.bottom, mean);
            Ok((run(core, journal, cmd, table, op, |_| (0, 0))?, None))
        }
        _ => Err(EngineError::bad_position()),
    }
}
