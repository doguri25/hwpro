//! 마크다운 표의 편집 검사: 칸 안의 글과 줄·칸·표 명령.
//!
//! - 칸 안의 Enter는 줄 나눔(`<br>`)이다. 칸은 문단 하나뿐이라 나누면 저장할 자리가 없다(`spell`).
//! - 가로 맞춤은 세로줄마다 하나다(정렬 줄). 칸 하나에 준 맞춤은 그 세로줄의, 칸 여럿에 걸친 맞춤은 걸친 세로줄마다의 모든 칸에 준다. 양쪽 맞춤은 "정하지 않음"이다.
//! - 줄·칸 넣고 지우기, 새 표, 표 지우기는 한 뒤의 모습을 미리 만들어 저장까지 해 본다(`md_blocks::can_save`). 적을 수 없으면 받지 않는다.
//! - 합치기, 나누기, 배경, 테두리, 크기처럼 마크다운에 적을 자리가 없는 표 명령은 `MD_EDIT_UNSUPPORTED`다.

use std::collections::BTreeSet;

use crate::engine::journal::Origin;
use crate::engine::{DocEngine, EngineError};
use crate::markdown::{Align as MdAlign, Grid, GridRow, Rich};
use crate::protocol::{Align, CellStep, EditCmd, ErrorCode, ParaProps, TableRef, TextPos};

use super::md_blocks::{self, Row};
use super::source::{unsupported, MdDoc};

/// 글 명령이 표 칸에서 시작하면 그 자리.
pub(super) fn cell_of(cmd: &EditCmd) -> Option<&TextPos> {
    let at = match cmd {
        EditCmd::InsertText { at, .. } | EditCmd::SplitParagraph { at } | EditCmd::JoinWithPrevious { at } => at,
        EditCmd::DeleteRange { from: a, .. }
        | EditCmd::ReplaceRange { start: a, .. }
        | EditCmd::FormatChars { start: a, .. }
        | EditCmd::FormatParas { start: a, .. }
        | EditCmd::SetBlockKind { start: a, .. } => a,
        _ => return None,
    };
    (!at.cell.is_empty()).then_some(at)
}

/// 칸의 가로 맞춤만 바꾸는 명령인가.
pub(super) fn is_align(cmd: &EditCmd) -> bool {
    let EditCmd::FormatParas { start, end, props } = cmd else { return false };
    let known = matches!(props.align, Some(Align::Left | Align::Center | Align::Right | Align::Justify));
    known && !start.cell.is_empty() && !end.cell.is_empty() && *props == ParaProps { align: props.align, ..ParaProps::default() }
}

/// 나누기를 줄 나눔으로 푼 뒤에 온 명령의 자리를 첫 문단으로 옮긴다. `starts`는 나누기마다 그 뒤 글이 시작하는 자리다.
fn unfold(cmd: &mut EditCmd, starts: &[TextPos]) {
    let (a, b) = match cmd {
        EditCmd::InsertText { at, .. } | EditCmd::SplitParagraph { at } => (at, None),
        EditCmd::FormatChars { start, end, .. } => (start, Some(end)),
        _ => return,
    };
    for at in [Some(a), b].into_iter().flatten() {
        let [step] = &at.cell[..] else { continue };
        let Some(start) = step.para.checked_sub(1).and_then(|k| starts.get(k as usize)) else { continue };
        let [first] = &start.cell[..] else { continue };
        if (at.section, at.para, first.control, first.cell) == (start.section, start.para, step.control, step.cell) {
            *at = TextPos { offset: start.offset + at.offset, ..start.clone() };
        }
    }
}

/// 칸 안의 Enter와 가로 맞춤을 마크다운의 표에 맞게 푼다(머리 주석). 다른 명령은 그대로 둔다.
pub(super) fn spell(engine: &DocEngine, cmds: Vec<EditCmd>) -> Vec<EditCmd> {
    let mut out = Vec::with_capacity(cmds.len());
    let mut lined = BTreeSet::new();
    // 나눈 뒤의 명령(여러 줄 붙이기)은 새 칸 문단에 온다. 나누지 않았으므로 줄 나눔 뒤의 자리로 옮긴다: 문단마다 그 첫 글자가 온 자리.
    let mut folded: Vec<TextPos> = Vec::new();
    for mut cmd in cmds {
        if !folded.is_empty() {
            unfold(&mut cmd, &folded);
        }
        match &cmd {
            EditCmd::SplitParagraph { at } if !at.cell.is_empty() => {
                if at.cell.len() == 1 {
                    folded.push(TextPos { offset: at.offset + 1, ..at.clone() });
                }
                out.push(EditCmd::InsertText { at: at.clone(), text: crate::engine::edit::LINE_BREAK.to_owned() });
            }
            EditCmd::FormatParas { start, end, props } if is_align(&cmd) => {
                let whole = engine.md_table(start.para).filter(|_| start.para == end.para && start.cell.len() == 1 && end.cell.len() == 1);
                let Some(t) = whole.filter(|t| t.control == start.cell[0].control) else {
                    out.push(cmd);
                    continue;
                };
                let cols = [start.cell[0].cell, end.cell[0].cell].map(|c| c as usize % t.cols);
                for col in cols[0].min(cols[1])..=cols[0].max(cols[1]) {
                    if !lined.insert((start.para, col)) {
                        continue;
                    }
                    out.extend((col..t.cells.len()).step_by(t.cols).map(|cell| {
                        let cell = vec![CellStep { cell: cell as u32, ..start.cell[0] }];
                        let at = TextPos { offset: 0, cell, ..start.clone() };
                        EditCmd::FormatParas { start: at.clone(), end: at, props: props.clone() }
                    }));
                }
            }
            _ => out.push(cmd),
        }
    }
    out
}

/// 문단 `p`에 고칠 수 있는 표가 들었는가.
pub(super) fn open_table(md: &MdDoc, engine: &DocEngine, p: u32) -> bool {
    engine.has_table(p) && !host_locked(md, engine, p)
}

/// 표를 품은 문단이 원문의 잠긴 조각인가.
fn host_locked(md: &MdDoc, engine: &DocEngine, p: u32) -> bool {
    match engine.journal().origin(0, p, &[]) {
        Origin::New => false,
        Origin::Orig { para, .. } if md.frags.is_empty() => para != 0,
        Origin::Orig { para, .. } => md.locked.get(para as usize) != Some(&false),
        Origin::Unknown => true,
    }
}

/// 이 칸의 글을 고칠 수 있는가. 잠긴 표나 읽지 못한 칸이면 `PART_LOCKED`.
pub(super) fn need(md: &MdDoc, engine: &DocEngine, at: &TextPos) -> Result<(), EngineError> {
    let denied = || Err(EngineError::part_locked(at.section, at.para));
    let [step] = &at.cell[..] else { return denied() };
    if at.section != 0 || step.para != 0 || !engine.has_table(at.para) || host_locked(md, engine, at.para) {
        return denied();
    }
    let Origin::Orig { para, .. } = engine.journal().origin(0, at.para, &[]) else { return Ok(()) };
    let was = md.tables.get(&(para as usize)).zip(engine.md_cell_origin(para, step.control, step.cell));
    match was {
        Some((t, cell)) if t.locked.get(cell as usize) != Some(&false) => denied(),
        _ => Ok(()),
    }
}

/// 표 명령을 본다. 혼자 온 것만 받는다(엔진도 그렇다).
pub(super) fn check_table(md: &MdDoc, engine: &DocEngine, cmds: &[EditCmd]) -> Result<(), EngineError> {
    let [cmd] = cmds else { return Err(unsupported()) };
    let mut rows = md_blocks::rows(md, engine);
    if let EditCmd::TableCreate { at, rows: n, cols } = cmd {
        let p = at.para as usize;
        if !at.cell.is_empty() {
            return Err(unsupported());
        }
        let Some(row) = rows.get(p).filter(|_| at.section == 0) else { return Ok(()) }; // 엔진이 거절한다.
        if !row.open() {
            return Err(EngineError::part_locked(0, at.para));
        }
        let cells = vec![Rich::default(); usize::from(*cols)];
        let grid = Grid {
            cols: vec![(None, MdAlign::None); usize::from(*cols)],
            rows: vec![GridRow { from: None, cells }; usize::from(*n)],
        };
        // 엔진은 글 가운데면 문단을 나누고 그 사이에 표와 빈 문단을 둔다.
        // 빈 문단이면 그 문단이 표를 품는다.
        if row.is_empty() {
            rows[p] = rows[p].clone().body().with_grid(Some(grid));
            rows.insert(p + 1, rows[p].blank_after());
            return save(md, &rows);
        }
        let tail = if row.grid.is_none() { rows[p].split_after(at.offset) } else { row.blank_after() };
        let table = tail.blank_after().with_grid(Some(grid));
        rows.splice(p + 1..p + 1, [table, tail]);
        return save(md, &rows);
    }
    let table: &TableRef = match cmd {
        EditCmd::TableInsertRow { table, .. }
        | EditCmd::TableInsertCol { table, .. }
        | EditCmd::TableDeleteRows { table, .. }
        | EditCmd::TableDeleteCols { table, .. }
        | EditCmd::TableDelete { table } => table,
        _ => return Err(unsupported()),
    };
    let p = table.para as usize;
    let Some(row) = rows.get(p).filter(|_| table.section == 0 && table.cell.is_empty()) else {
        return Ok(()); // 엔진이 거절한다.
    };
    let Some(grid) = row.grid.as_ref().filter(|_| row.open()) else { return Err(EngineError::part_locked(0, table.para)) };
    let mut g = grid.clone();
    let cut = |a: u16, b: u16, n: usize| usize::from(a).min(n)..(usize::from(b) + 1).min(n);
    match cmd {
        EditCmd::TableInsertRow { row, below, .. } => {
            let at = (usize::from(*row) + usize::from(*below)).min(g.rows.len());
            g.rows.insert(at, GridRow { from: None, cells: vec![Rich::default(); g.cols.len()] });
        }
        EditCmd::TableInsertCol { col, right, .. } => {
            let align = g.cols.get(usize::from(*col)).map_or(MdAlign::None, |c| c.1);
            let at = (usize::from(*col) + usize::from(*right)).min(g.cols.len());
            g.cols.insert(at, (None, align));
            g.rows.iter_mut().for_each(|r| r.cells.insert(at, Rich::default()));
        }
        EditCmd::TableDeleteRows { top, bottom, .. } => {
            g.rows.drain(cut(*top, *bottom, g.rows.len()));
        }
        EditCmd::TableDeleteCols { left, right, .. } => {
            let gone = cut(*left, *right, g.cols.len());
            g.cols.drain(gone.clone());
            g.rows.iter_mut().for_each(|r| drop(r.cells.drain(gone.clone())));
        }
        _ => {
            rows[p] = rows[p].clone().with_grid(None);
            return save(md, &rows);
        }
    }
    if g.rows.is_empty() || g.cols.is_empty() {
        return Ok(()); // 엔진이 까닭을 대며 거절한다(`LAST_ROW`·`LAST_COL`).
    }
    rows[p] = rows[p].clone().with_grid(Some(g));
    save(md, &rows)
}

fn save(md: &MdDoc, rows: &[Row]) -> Result<(), EngineError> {
    if md_blocks::can_save(md, rows) {
        Ok(())
    } else {
        Err(EngineError::new(ErrorCode::MdEditUnsupported, "마크다운으로 적을 수 없는 표"))
    }
}
