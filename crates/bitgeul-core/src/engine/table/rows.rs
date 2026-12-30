//! 줄·칸 넣기·지우기(M3e T3). 본문 표는 `*_native`, 칸 안 표는 `*_by_path_native`(경로가 한 단계면 rhwp가
//! 본문 판으로 넘긴다). 지우기는 한 줄(칸)씩 아래(오른쪽)부터 지운다. 모든 줄(칸)을 지우는 것은 `LAST_ROW`(`LAST_COL`).

use rhwp::DocumentCore;

use super::{rhwp_refused, run, TableAt};
use crate::engine::edit::Applied;
use crate::engine::error::EngineError;
use crate::engine::journal::EditJournal;
use crate::protocol::{CellSel, EditCmd, ErrorCode};

/// 줄 넣기: 본문·칸 안.
fn insert_row(core: &mut DocumentCore, at: &TableAt, row: u16, below: bool) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    if at.in_body() {
        core.insert_table_row_native(s, p, at.control(), row, below)
    } else {
        core.insert_table_row_by_path_native(s, p, &at.path, row, below)
    }
    .map(drop)
    .map_err(rhwp_refused("줄 넣기"))
}

fn insert_col(core: &mut DocumentCore, at: &TableAt, col: u16, right: bool) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    if at.in_body() {
        core.insert_table_column_native(s, p, at.control(), col, right)
    } else {
        core.insert_table_column_by_path_native(s, p, &at.path, col, right)
    }
    .map(drop)
    .map_err(rhwp_refused("칸 넣기"))
}

fn delete_row(core: &mut DocumentCore, at: &TableAt, row: u16) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    if at.in_body() {
        core.delete_table_row_native(s, p, at.control(), row)
    } else {
        core.delete_table_row_by_path_native(s, p, &at.path, row)
    }
    .map(drop)
    .map_err(rhwp_refused("줄 지우기"))
}

fn delete_col(core: &mut DocumentCore, at: &TableAt, col: u16) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    if at.in_body() {
        core.delete_table_column_native(s, p, at.control(), col)
    } else {
        core.delete_table_column_by_path_native(s, p, &at.path, col)
    }
    .map(drop)
    .map_err(rhwp_refused("칸 지우기"))
}

/// 줄·칸 명령 하나. 결과 커서(계획 "결과 커서와 칸 선택"):
/// - 줄 넣기: 새 줄의 칸 0 첫 자리(명령에 커서 열이 없어 열은 0이다).
/// - 칸 넣기: 새 칸의 줄 0 첫 자리.
/// - 줄·칸 지우기: 지운 범위 다음 줄(칸)의 칸(줄) 0. 다음이 없으면 앞 줄(칸).
pub(super) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let a = match cmd {
        EditCmd::TableInsertRow { table, row, below } => {
            let (row, below) = (*row, *below);
            let new_row = if below { row + 1 } else { row };
            run(core, journal, cmd, table, |core, at| insert_row(core, at, row, below), |_| (new_row, 0))?
        }
        EditCmd::TableInsertCol { table, col, right } => {
            let (col, right) = (*col, *right);
            let new_col = if right { col + 1 } else { col };
            // 넣은 뒤 표가 놓일 자리보다 넓으면 맞춘다(T5). 같은 명령·같은 되돌리기 안이다. ODT의 표는 너비를 따로 정한다(`build_table::settle`).
            let ruled = journal.sourced() && !journal.marked();
            let op = |core: &mut DocumentCore, at: &TableAt| {
                insert_col(core, at, col, right)?;
                if ruled { Ok(()) } else { super::width::fit_to_place(core, table) }
            };
            run(core, journal, cmd, table, op, |_| (0, new_col))?
        }
        EditCmd::TableDeleteRows { table, top, bottom } => {
            let (top, bottom) = (*top, *bottom);
            let rows = super::resolve(core, table)?.grid.rows;
            if top == 0 && bottom + 1 >= rows {
                return Err(EngineError::new(ErrorCode::LastRow, "모든 줄을 지울 수 없음"));
            }
            let op = |core: &mut DocumentCore, at: &TableAt| (top..=bottom).rev().try_for_each(|r| delete_row(core, at, r));
            run(core, journal, cmd, table, op, |g| (if top < g.rows { top } else { top.saturating_sub(1) }, 0))?
        }
        EditCmd::TableDeleteCols { table, left, right } => {
            let (left, right) = (*left, *right);
            let cols = super::resolve(core, table)?.grid.cols;
            if left == 0 && right + 1 >= cols {
                return Err(EngineError::new(ErrorCode::LastCol, "모든 칸을 지울 수 없음"));
            }
            let op = |core: &mut DocumentCore, at: &TableAt| (left..=right).rev().try_for_each(|c| delete_col(core, at, c));
            run(core, journal, cmd, table, op, |g| (0, if left < g.cols { left } else { left.saturating_sub(1) }))?
        }
        _ => return Err(EngineError::bad_position()),
    };
    Ok((a, None))
}
