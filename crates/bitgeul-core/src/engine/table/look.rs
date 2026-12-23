//! 칸 글이 칸 안에 놓이는 자리: 세로 맞춤(`TableAlign`). 배경·테두리와 같은 길(`paint::set_props`)로 칸마다 바꾼다.
//! 이미 그런 칸은 건너뛰고, 바꿀 칸이 하나도 없으면 할 일이 없다(기록 없음, 수정 번호 그대로).

use rhwp::model::table::{Cell, Table, VerticalAlign};
use rhwp::DocumentCore;

use super::grid::GridCell;
use super::paint::{overlapping, set_props, unchanged};
use super::{model, resolve, run, TableAt};
use crate::engine::edit::Applied;
use crate::engine::error::EngineError;
use crate::engine::journal::EditJournal;
use crate::protocol::{CellAlign, CellRange, CellSel, EditCmd, TableRef};

pub(crate) fn align_of(cell: &Cell) -> CellAlign {
    match cell.vertical_align {
        VerticalAlign::Top => CellAlign::Top,
        VerticalAlign::Center => CellAlign::Middle,
        VerticalAlign::Bottom => CellAlign::Bottom,
    }
}

/// 칸 하나에 보낼 rhwp 칸 속성 JSON(칸 순번과 함께). 그대로 둘 칸은 없다.
type Todo = Vec<(usize, String)>;

/// `range`와 겹치는 칸마다 `props`가 준 속성을 입힌다. 준 것이 없으면 할 일이 없다.
fn exec_cells(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    table: &TableRef,
    range: &CellRange,
    props: impl Fn(&Table, &GridCell) -> Result<Option<String>, EngineError>,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let at = resolve(core, table)?;
    let tbl = model(core, table)?;
    let mut todo: Todo = Vec::new();
    for g in overlapping(&at.grid.cells, range) {
        if let Some(json) = props(tbl, g)? {
            todo.push((g.idx, json));
        }
    }
    if todo.is_empty() {
        return Ok((unchanged(table, &at.grid, range), None));
    }
    let op = |core: &mut DocumentCore, at: &TableAt| todo.iter().try_for_each(|(i, json)| set_props(core, at, *i, json));
    let (top, left) = (range.top, range.left);
    let a = run(core, journal, cmd, table, op, |_| (top, left))?;
    Ok((a, Some(CellSel { table: table.clone(), range: *range })))
}

fn align_json(cell: &Cell, align: CellAlign) -> Option<String> {
    let n = match align {
        CellAlign::Top => 0,
        CellAlign::Middle => 1,
        CellAlign::Bottom => 2,
    };
    (align_of(cell) != align).then(|| format!("{{\"verticalAlign\":{n}}}"))
}

pub(super) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    match cmd {
        EditCmd::TableAlign { table, range, align } => exec_cells(core, journal, cmd, table, range, |t, g| {
            Ok(t.cells.get(g.idx).and_then(|c| align_json(c, *align)))
        }),
        _ => Err(EngineError::bad_position()),
    }
}
