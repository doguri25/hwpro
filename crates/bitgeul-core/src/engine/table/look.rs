//! 칸 글이 칸 안에 놓이는 자리: 세로 맞춤(`TableAlign`)과 안 여백(`TablePad`). 배경·테두리와 같은 길
//! (`paint::set_props`)로 칸마다 바꾼다.
//! 이미 그런 칸은 건너뛰고, 바꿀 칸이 하나도 없으면 할 일이 없다(기록 없음, 수정 번호 그대로).
//!
//! 안 여백은 네 변을 늘 실제로 쓰는 값으로 채워 보낸다. 칸이 제 여백을 쓰지 않으면(대부분의 문서가 그렇다) 표의 여백이
//! 보이는 값인데, 한 변만 적고 제 여백을 켜면 칸에 남아 있던 다른 세 값이 갑자기 드러난다.

use rhwp::model::table::{Cell, Table, VerticalAlign};
use rhwp::DocumentCore;

use super::grid::GridCell;
use super::paint::{overlapping, remeasure, set_props, unchanged};
use super::{bad_args, model, resolve, run, TableAt};
use crate::engine::edit::Applied;
use crate::engine::error::EngineError;
use crate::engine::journal::EditJournal;
use crate::protocol::{
    CellAlign, CellPad, CellRange, CellSel, EditCmd, ErrorCode, TableRef, CELL_MIN_TEXT_HU, CELL_PAD_MAX_HU,
};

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
    let op = |core: &mut DocumentCore, at: &TableAt| {
        todo.iter().try_for_each(|(i, json)| set_props(core, at, *i, json))?;
        remeasure(core, at)
    };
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

pub(super) fn check_pad(p: &CellPad) -> Result<(), EngineError> {
    let sides = [p.left, p.right, p.top, p.bottom];
    if sides.iter().all(Option::is_none) || sides.iter().flatten().any(|v| *v > CELL_PAD_MAX_HU) {
        return Err(bad_args("안 여백"));
    }
    Ok(())
}

/// 칸 하나의 네 변. 글 자리가 `CELL_MIN_TEXT_HU`보다 좁아지면 `TABLE_TOO_NARROW`(이미 더 좁던 칸을 넓히는 것은 된다).
fn pad_json(table: &Table, cell: &Cell, pad: &CellPad) -> Result<Option<String>, EngineError> {
    let now = cell.effective_padding(&table.padding);
    let now = [now.left, now.right, now.top, now.bottom].map(|v| i32::from(v.max(0)));
    let [l, r, t, b] = [(pad.left, now[0]), (pad.right, now[1]), (pad.top, now[2]), (pad.bottom, now[3])]
        .map(|(want, now)| want.map_or(now, i32::from));
    if [l, r, t, b] == now {
        return Ok(None);
    }
    if l + r > now[0] + now[1] && i64::from(l + r) + i64::from(CELL_MIN_TEXT_HU) > i64::from(cell.width) {
        return Err(EngineError::new(ErrorCode::TableTooNarrow, "안 여백이 칸보다 넓음"));
    }
    Ok(Some(format!(
        "{{\"paddingLeft\":{l},\"paddingRight\":{r},\"paddingTop\":{t},\"paddingBottom\":{b},\"applyInnerMargin\":true}}"
    )))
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
        EditCmd::TablePad { table, range, pad } => exec_cells(core, journal, cmd, table, range, |t, g| {
            t.cells.get(g.idx).map_or(Ok(None), |c| pad_json(t, c, pad))
        }),
        _ => Err(EngineError::bad_position()),
    }
}
