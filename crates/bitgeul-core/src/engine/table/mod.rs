//! 표 명령(M3e): 줄·칸 넣기·지우기, 합치기·나누기, 금 옮기기, 배경·테두리, 새 표·표 지우기.
//!
//! 표 명령 처리 차례(계획 "표 모형", T3): `resolve`(표 찾기, `BAD_POSITION`) → 잠금 질의(`DocEngine::check_locks`의
//! 표 갈래) → 명령별 검사 → `Guard::begin`(조각·사본·문단 수·DocInfo 지문, 지도 `touch`) → rhwp 부르기 → 지도 갱신
//! (`forget_cell_lists`, 문단 수 차이) → `Guard::finish`(되돌리기 고르기) → 결과 커서·`cells`.
//! rhwp가 거절하면 `Guard::abort`가 사본으로 되돌리고 `BAD_ARGS`(rhwp 글은 로그)로 답한다.
//! 문서를 보지 않는 값 검사(`precheck`)와 표 자리·좌표 검사(`validate`)도 여기서 한다.
//! 명령별 실행은 하위 모듈이 한다(T3 `rows`, T4 `merge`, T5 `width`, T6 `paint`, T7 `create`, 칸 글의 자리는 `look`).

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;

use super::edit::{Applied, Undo};
use super::error::EngineError;
use super::host_row::HostRow;
use super::journal::{EditJournal, JournalSnapshot};
use crate::protocol::{
    CellRange, CellSel, CellStep, EditCmd, EqualAxis, ErrorCode, TableRef, TextPos, ROW_HEIGHT_HU, SPLIT_MAX, TABLE_MAX_COLS,
    TABLE_MAX_ROWS,
};

mod caption;
pub(crate) mod clip;
pub(crate) mod create;
mod edges;
pub(crate) mod grid;
pub(crate) mod height;
pub(crate) mod look;
pub(crate) mod merge;
pub(crate) mod paint;
pub(crate) mod rows;
pub(crate) mod seat;
pub(crate) mod width;

/// 표 명령인가.
pub(crate) fn is_table_cmd(cmd: &EditCmd) -> bool {
    matches!(
        cmd,
        EditCmd::TableInsertRow { .. }
            | EditCmd::TableInsertCol { .. }
            | EditCmd::TableDeleteRows { .. }
            | EditCmd::TableDeleteCols { .. }
            | EditCmd::TableMerge { .. }
            | EditCmd::TableSplit { .. }
            | EditCmd::TableMoveLine { .. }
            | EditCmd::TableFill { .. }
            | EditCmd::TableBorder { .. }
            | EditCmd::TableAlign { .. }
            | EditCmd::TablePad { .. }
            | EditCmd::TableTitle { .. }
            | EditCmd::TableRowHeight { .. }
            | EditCmd::TableEqualize { .. }
            | EditCmd::TableCreate { .. }
            | EditCmd::TableDelete { .. }
            | EditCmd::TablePaste { .. }
            | EditCmd::TablePasteNew { .. }
            | EditCmd::TableSet { .. }
            | EditCmd::TableCaption { .. }
            | EditCmd::TableMove { .. }
    )
}

/// 표 명령이 가리키는 표(`TableCreate`는 표가 아직 없으니 None).
pub(crate) fn table_of(cmd: &EditCmd) -> Option<&TableRef> {
    match cmd {
        EditCmd::TableInsertRow { table, .. }
        | EditCmd::TableInsertCol { table, .. }
        | EditCmd::TableDeleteRows { table, .. }
        | EditCmd::TableDeleteCols { table, .. }
        | EditCmd::TableMerge { table, .. }
        | EditCmd::TableSplit { table, .. }
        | EditCmd::TableMoveLine { table, .. }
        | EditCmd::TableFill { table, .. }
        | EditCmd::TableBorder { table, .. }
        | EditCmd::TableAlign { table, .. }
        | EditCmd::TablePad { table, .. }
        | EditCmd::TableTitle { table, .. }
        | EditCmd::TableRowHeight { table, .. }
        | EditCmd::TableEqualize { table, .. }
        | EditCmd::TablePaste { table, .. }
        | EditCmd::TableSet { table, .. }
        | EditCmd::TableCaption { table, .. }
        | EditCmd::TableMove { table, .. }
        | EditCmd::TableDelete { table } => Some(table),
        _ => None,
    }
}

pub(super) fn bad_args(why: &'static str) -> EngineError {
    EngineError::new(ErrorCode::BadArgs, why)
}

/// 범위가 `top ≤ bottom`, `left ≤ right`인가.
fn range_ordered(r: &CellRange) -> bool {
    r.top <= r.bottom && r.left <= r.right
}

/// `#rrggbb`(소문자·대문자 16진)인가.
pub(super) fn color_ok(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
}

/// 문서를 보지 않는 검사. 범위 순서·분할 수·색 모양은 `BAD_ARGS`, 새 표 크기는 `TABLE_SIZE`.
pub(crate) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    match cmd {
        EditCmd::TableDeleteRows { top, bottom, .. } if top > bottom => Err(bad_args("줄 범위 순서")),
        EditCmd::TableDeleteCols { left, right, .. } if left > right => Err(bad_args("칸 범위 순서")),
        EditCmd::TableMerge { range, .. }
        | EditCmd::TableBorder { range, .. }
        | EditCmd::TableAlign { range, .. }
        | EditCmd::TablePad { range, .. }
            if !range_ordered(range) =>
        {
            Err(bad_args("칸 범위 순서"))
        }
        EditCmd::TableFill { range, color, .. } => {
            if !range_ordered(range) || color.as_deref().is_some_and(|c| !color_ok(c)) {
                return Err(bad_args("칸 범위 순서 또는 색"));
            }
            Ok(())
        }
        EditCmd::TablePaste { range, .. } if !range_ordered(range) => Err(bad_args("칸 범위 순서")),
        EditCmd::TablePaste { .. } | EditCmd::TablePasteNew { .. } => clip::precheck(cmd),
        EditCmd::TableSet { .. } | EditCmd::TableMove { .. } => seat::precheck(cmd),
        EditCmd::TableCaption { table, caption } => caption::precheck(table, caption.as_ref()),
        EditCmd::TablePad { pad, .. } => look::check_pad(pad),
        EditCmd::TableBorder { line: Some(line), .. } => paint::check_line(line),
        EditCmd::TableRowHeight { top, bottom, height, .. } if top > bottom || !ROW_HEIGHT_HU.contains(height) => {
            Err(bad_args("줄 범위 순서 또는 높이"))
        }
        EditCmd::TableEqualize { range, axis, .. } => {
            let many = match axis {
                EqualAxis::Width => range.left < range.right,
                EqualAxis::Height => range.top < range.bottom,
            };
            if range_ordered(range) && many { Ok(()) } else { Err(bad_args("같게 나눌 칸이 하나")) }
        }
        // 나누기 수는 1~10, 둘 다 1이면 나눌 것이 없다(합침 풀기는 `into: None`).
        EditCmd::TableSplit { into: Some([n, m]), .. } if *n < 1 || *m < 1 || *n > SPLIT_MAX || *m > SPLIT_MAX || (*n == 1 && *m == 1) => {
            Err(bad_args("나누기 수"))
        }
        EditCmd::TableCreate { rows, cols, .. } => {
            if *rows < 1 || *cols < 1 || *rows > TABLE_MAX_ROWS || *cols > TABLE_MAX_COLS {
                Err(EngineError::new(ErrorCode::TableSize, "표 크기 밖"))
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

/// 표 명령 실행(`DocEngine::exec_one`·되돌리기 기록의 다시 하기). `validate`와 잠금 검사를 지난 명령만 온다.
/// 결과의 둘째 값은 화면이 고를 칸(`EditResult.cells`).
pub(crate) fn exec_table(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    match cmd {
        EditCmd::TableInsertRow { .. }
        | EditCmd::TableInsertCol { .. }
        | EditCmd::TableDeleteRows { .. }
        | EditCmd::TableDeleteCols { .. } => rows::exec(core, journal, cmd),
        EditCmd::TableMerge { .. } | EditCmd::TableSplit { .. } => merge::exec(core, journal, cmd),
        EditCmd::TableMoveLine { .. } | EditCmd::TableEqualize { axis: EqualAxis::Width, .. } => width::exec(core, journal, cmd),
        EditCmd::TableRowHeight { .. } | EditCmd::TableEqualize { axis: EqualAxis::Height, .. } => {
            height::exec(core, journal, cmd)
        }
        EditCmd::TableFill { .. } | EditCmd::TableBorder { .. } => paint::exec(core, journal, cmd),
        EditCmd::TableAlign { .. } | EditCmd::TablePad { .. } | EditCmd::TableTitle { .. } => look::exec(core, journal, cmd),
        EditCmd::TableCreate { .. } => create::exec_create(core, journal, cmd),
        EditCmd::TableDelete { .. } => create::exec_delete(core, journal, cmd),
        EditCmd::TablePaste { .. } => clip::exec_paste(core, journal, cmd),
        EditCmd::TablePasteNew { .. } => clip::exec_new(core, journal, cmd),
        EditCmd::TableSet { .. } => seat::exec_set(core, journal, cmd),
        EditCmd::TableCaption { table, caption } => caption::exec(core, journal, cmd, table, caption.as_ref()),
        EditCmd::TableMove { .. } => seat::exec_move(core, journal, cmd),
        _ => Err(EngineError::bad_position()),
    }
}

// ---- 표 찾기 ----

/// 찾은 표. `path`는 rhwp 경로(칸 길 + 마지막에 `(표 컨트롤, 0, 0)`), `grid`는 지금 격자.
#[derive(Debug, Clone)]
pub(crate) struct TableAt {
    pub section: u32,
    pub para: u32,
    pub path: Vec<(usize, usize, usize)>,
    pub grid: grid::Grid,
}

impl TableAt {
    /// 본문 표인가(칸 안 표가 아닌가).
    pub(crate) fn in_body(&self) -> bool {
        self.path.len() == 1
    }

    /// 본문 표의 컨트롤 순번(칸 안 표면 경로 마지막 단계의 컨트롤).
    pub(crate) fn control(&self) -> usize {
        self.path.last().map_or(0, |s| s.0)
    }
}

/// `TableRef`가 가리키는 모형 표. 문단·칸·컨트롤이 없거나 표가 아니면 `BAD_POSITION`.
pub(crate) fn model<'a>(core: &'a DocumentCore, r: &TableRef) -> Result<&'a Table, EngineError> {
    let mut p: &Paragraph = core
        .document()
        .sections
        .get(r.section as usize)
        .and_then(|s| s.paragraphs.get(r.para as usize))
        .ok_or_else(EngineError::bad_position)?;
    for step in &r.cell {
        let Some(Control::Table(t)) = p.controls.get(step.control as usize) else {
            return Err(EngineError::bad_position());
        };
        p = t
            .cells
            .get(step.cell as usize)
            .and_then(|c| c.paragraphs.get(step.para as usize))
            .ok_or_else(EngineError::bad_position)?;
    }
    match p.controls.get(r.control as usize) {
        Some(Control::Table(t)) => Ok(t),
        _ => Err(EngineError::bad_position()),
    }
}

/// 고칠 모형 표. rhwp에 없는 고침만 여기로 하고, 그 뒤 다시 짜게 하는 것은 부른 쪽이 한다.
pub(super) fn model_mut<'a>(core: &'a mut DocumentCore, r: &TableRef) -> Result<&'a mut Table, EngineError> {
    let bad = EngineError::bad_position;
    let section = core.document_mut().sections.get_mut(r.section as usize).ok_or_else(bad)?;
    let mut p = section.paragraphs.get_mut(r.para as usize).ok_or_else(bad)?;
    for s in &r.cell {
        let Some(Control::Table(t)) = p.controls.get_mut(s.control as usize) else { return Err(bad()) };
        let cell = t.cells.get_mut(s.cell as usize).ok_or_else(bad)?;
        p = cell.paragraphs.get_mut(s.para as usize).ok_or_else(bad)?;
    }
    match p.controls.get_mut(r.control as usize) {
        Some(Control::Table(t)) => Ok(t),
        _ => Err(bad()),
    }
}

/// 표를 찾아 경로와 격자를 만든다.
pub(crate) fn resolve(core: &DocumentCore, r: &TableRef) -> Result<TableAt, EngineError> {
    let table = model(core, r)?;
    let mut path: Vec<(usize, usize, usize)> =
        r.cell.iter().map(|s| (s.control as usize, s.cell as usize, s.para as usize)).collect();
    path.push((r.control as usize, 0, 0));
    Ok(TableAt { section: r.section, para: r.para, path, grid: grid::grid_of(table) })
}

/// 표 자리와 좌표가 지금 문서에 맞는가(`edit::validate`가 부른다, 잠금 검사 전). 아니면 `BAD_POSITION`.
/// 새 표(`TableCreate`)는 그 글 자리가 문서 안인가(`create::validate_at`).
pub(crate) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    if let EditCmd::TableCreate { at, .. } | EditCmd::TablePasteNew { at, .. } = cmd {
        return create::validate_at(core, at);
    }
    let Some(r) = table_of(cmd) else { return Ok(()) };
    let at = resolve(core, r)?;
    let (rows, cols) = (at.grid.rows, at.grid.cols);
    let in_range = |g: &CellRange| g.bottom < rows && g.right < cols;
    let ok = match cmd {
        EditCmd::TableInsertRow { row, .. } => *row < rows,
        EditCmd::TableInsertCol { col, .. } => *col < cols,
        EditCmd::TableDeleteRows { bottom, .. } => *bottom < rows,
        EditCmd::TableDeleteCols { right, .. } => *right < cols,
        EditCmd::TableMerge { range, .. }
        | EditCmd::TableFill { range, .. }
        | EditCmd::TableBorder { range, .. }
        | EditCmd::TableAlign { range, .. }
        | EditCmd::TablePad { range, .. }
        | EditCmd::TablePaste { range, .. }
        | EditCmd::TableEqualize { range, .. } => in_range(range),
        EditCmd::TableSplit { at: c, .. } => c.row < rows && c.col < cols,
        EditCmd::TableTitle { rows: n, .. } => *n <= rows,
        EditCmd::TableRowHeight { bottom, .. } => *bottom < rows,
        EditCmd::TableMoveLine { line, .. } => (1..=cols).contains(line),
        EditCmd::TableMove { table, para, .. } => (*para as usize) < core.document().sections[table.section as usize].paragraphs.len(),
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(EngineError::bad_position())
    }
}

/// 칸 (r, c)를 덮는 칸의 첫 글 자리(칸 문단 0, 글자 0). 격자 밖이면 표를 품은 최상위 문단 처음.
pub(crate) fn cell_start(table: &TableRef, grid: &grid::Grid, r: u16, c: u16) -> TextPos {
    let mut pos = TextPos { section: table.section, para: table.para, offset: 0, cell: table.cell.clone() };
    if let Some(idx) = grid::cell_at(grid, r, c) {
        pos.cell.push(CellStep { control: table.control, cell: idx as u32, para: 0 });
    } else {
        pos.cell.clear();
    }
    pos
}

// ---- 되돌리기 잡기 ----

/// DocInfo 지문: 테두리·글자 모양·문단 모양·글꼴 수와 DocInfo raw 더러움. 실행 앞뒤가 다르면 사본으로 되돌린다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DocInfoMark {
    border_fills: usize,
    char_shapes: usize,
    para_shapes: usize,
    fonts: usize,
    pictures: usize,
    raw_dirty: bool,
    raw_present: bool,
}

impl DocInfoMark {
    pub(crate) fn of(core: &DocumentCore) -> DocInfoMark {
        let d = &core.document().doc_info;
        DocInfoMark {
            border_fills: d.border_fills.len(),
            char_shapes: d.char_shapes.len(),
            para_shapes: d.para_shapes.len(),
            fonts: d.font_faces.iter().map(Vec::len).sum(),
            pictures: core.document().bin_data_content.len(),
            raw_dirty: d.raw_stream_dirty,
            raw_present: d.raw_stream.is_some(),
        }
    }
}

/// 표 명령 하나의 되돌리기 잡기. 실행 **전에** 최상위 문단 조각과 문서 사본을 둘 다 잡고(지도 `touch`도 한다),
/// 실행 뒤 `finish`가 하나를 고르고 다른 하나를 버린다. 실패면 `abort`가 사본으로 되돌린다.
#[derive(Debug)]
pub(crate) struct Guard {
    section: u32,
    top: u32,
    frag: u32,
    snap: u32,
    count: u32,
    mark: DocInfoMark,
    journal: JournalSnapshot,
    /// 다른 문단의 줄과 자리까지 바꾸는 명령: 늘 사본으로 되돌린다.
    whole: bool,
}

fn para_count(core: &DocumentCore, section: u32) -> Result<u32, EngineError> {
    core.get_paragraph_count_native(section as usize)
        .map(|n| n as u32)
        .map_err(|e| EngineError::edit_failed(format!("문단 수: {e}")))
}

impl Guard {
    pub(crate) fn begin(
        core: &mut DocumentCore,
        journal: &mut EditJournal,
        section: u32,
        top: u32,
    ) -> Result<Guard, EngineError> {
        let count = para_count(core, section)?;
        let mark = DocInfoMark::of(core);
        let snapshot = journal.snapshot(&[section]);
        let frag = core
            .capture_delete_range_native(section as usize, top as usize, top as usize)
            .map_err(|e| EngineError::edit_failed(format!("조각 잡기: {e}")))?;
        let snap = core.save_snapshot_native();
        journal.touch(section, count);
        if journal.sourced() {
            tag_cells(core, section, top);
        }
        Ok(Guard { section, top, frag, snap, count, mark, journal: snapshot, whole: false })
    }

    /// rhwp를 부른 뒤 지도를 맞춘다: 그 최상위 문단의 칸 목록 지도를 버리고(칸 순번이 바뀐다), 최상위 문단 수가
    /// 늘었으면 그만큼 나누기, 줄었으면 그 뒤 문단 지우기로 적는다(새 표·표 지우기만 해당).
    ///
    /// 원문을 따로 지키는 문서면 칸 목록 지도를 버리지 않고, 칸마다 바꾸기 전의 번호를 적는다(`EditJournal::regrid`).
    pub(crate) fn map(&self, core: &mut DocumentCore, journal: &mut EditJournal) -> Result<(), EngineError> {
        let now = para_count(core, self.section)?;
        if journal.sourced() {
            for p in self.top..now.saturating_sub(self.count) + self.top + 1 {
                for (control, from) in untag_cells(core, self.section, p) {
                    if now == self.count {
                        journal.regrid(self.section, p, control, &from);
                    }
                }
            }
        } else {
            journal.forget_cell_lists(self.section, self.top);
        }
        if now > self.count {
            for _ in 0..now - self.count {
                journal.split(self.section, self.top);
            }
        } else if now < self.count {
            journal.remove(self.section, self.top, self.top + (self.count - now));
        }
        Ok(())
    }

    /// 실행 뒤: 최상위 문단 수와 DocInfo 지문이 그대로면 조각(`Undo::Fragment`), 아니면 사본(`Undo::Snapshot`).
    pub(crate) fn finish(self, core: &mut DocumentCore) -> Undo {
        let same = !self.whole && para_count(core, self.section).ok() == Some(self.count) && DocInfoMark::of(core) == self.mark;
        if same {
            core.discard_snapshot_native(self.snap);
            Undo::Fragment { section: self.section, frag: self.frag }
        } else {
            core.discard_delete_fragment_native(self.frag);
            Undo::Snapshot { id: self.snap, journal: self.journal }
        }
    }

    /// 실패: 사본으로 문서를 되돌리고 지도를 되살린 뒤 조각·사본을 버린다.
    pub(crate) fn abort(self, core: &mut DocumentCore, journal: &mut EditJournal) {
        if let Err(e) = core.restore_snapshot_native(self.snap) {
            eprintln!("빛글: 실패한 표 명령 되살리기 실패: {e}");
        }
        journal.restore(&self.journal);
        core.discard_snapshot_native(self.snap);
        core.discard_delete_fragment_native(self.frag);
    }
}

fn tables_of(core: &mut DocumentCore, section: u32, para: u32) -> impl Iterator<Item = (u32, &mut Table)> {
    let p = core.document_mut().sections.get_mut(section as usize).and_then(|s| s.paragraphs.get_mut(para as usize));
    let controls = p.map_or(&mut [][..], |p| &mut p.controls);
    controls.iter_mut().zip(0..).filter_map(|(c, i)| if let Control::Table(t) = c { Some((i, &mut **t)) } else { None })
}

/// 최상위 문단의 표마다 칸에 지금 번호를 적는다. rhwp의 줄·칸 명령은 있던 칸의 필드 이름을 지키고 새 칸은 비워 두므로, 명령 뒤에 읽으면 어느
/// 칸이 어디로 갔는지 안다. 지은 문서의 칸에는 필드 이름이 없고 그 문서는 파일로 쓰지 않는다.
fn tag_cells(core: &mut DocumentCore, section: u32, para: u32) {
    for (_, t) in tables_of(core, section, para) {
        t.cells.iter_mut().enumerate().for_each(|(i, c)| c.field_name = Some(i.to_string()));
    }
}

/// `tag_cells`가 적은 것을 읽고 지운다: 표(컨트롤)마다 지금 칸의 옛 번호.
fn untag_cells(core: &mut DocumentCore, section: u32, para: u32) -> Vec<(u32, Vec<Option<u32>>)> {
    let old = |c: &mut rhwp::model::table::Cell| c.field_name.take().and_then(|n| n.parse().ok());
    tables_of(core, section, para).map(|(i, t)| (i, t.cells.iter_mut().map(old).collect())).collect()
}

/// rhwp 거절을 `BAD_ARGS`로(rhwp 글은 로그에 남긴다).
pub(crate) fn rhwp_refused(what: &'static str) -> impl Fn(rhwp::HwpError) -> EngineError {
    move |e| {
        eprintln!("빛글: 표 명령 rhwp 거절({what}): {e}");
        EngineError::new(ErrorCode::BadArgs, format!("{what}: {e}"))
    }
}

/// 표 명령 하나의 틀: 찾기 → `Guard::begin` → `op` → 지도 → `finish` → 결과 커서(`caret`이 실행 뒤 격자에서 (줄, 칸)을 고른다).
/// `op`가 실패하면 `abort`하고 그 오류로 답한다.
pub(crate) fn run(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    table: &TableRef,
    op: impl FnOnce(&mut DocumentCore, &TableAt) -> Result<(), EngineError>,
    caret: impl FnOnce(&grid::Grid) -> (u16, u16),
) -> Result<Applied, EngineError> {
    run_as(core, journal, cmd, table, false, op, caret)
}

/// `run`과 같다. `whole`이면 늘 문서 사본으로 되돌린다.
fn run_as(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    table: &TableRef,
    whole: bool,
    op: impl FnOnce(&mut DocumentCore, &TableAt) -> Result<(), EngineError>,
    caret: impl FnOnce(&grid::Grid) -> (u16, u16),
) -> Result<Applied, EngineError> {
    let at = resolve(core, table)?;
    let guard = Guard { whole, ..Guard::begin(core, journal, table.section, table.para)? };
    let host = HostRow::of_table(core, table);
    if let Err(e) = op(core, &at) {
        guard.abort(core, journal);
        return Err(e);
    }
    host.into_iter().for_each(|h| h.relay(core));
    #[cfg(feature = "testkit")]
    grow_docinfo_if_hooked(core);
    if let Err(e) = guard.map(core, journal) {
        guard.abort(core, journal);
        return Err(e);
    }
    let undo = guard.finish(core);
    let pos = match resolve(core, table) {
        Ok(now) => {
            let (r, c) = caret(&now.grid);
            cell_start(table, &now.grid, r, c)
        }
        Err(_) => TextPos { section: table.section, para: table.para, offset: 0, cell: Vec::new() },
    };
    Ok(Applied { forward: cmd.clone(), undo, caret: pos })
}

// ---- 시험 고리 ----

#[cfg(feature = "testkit")]
thread_local! {
    /// 다음 표 명령 실행 때 DocInfo `border_fills`를 하나 늘린다(사본 되돌리기 길을 시험한다).
    static GROW_DOCINFO: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// 시험 고리: 이 스레드의 다음 표 명령 `n`개가 rhwp를 부른 뒤 테두리·배경 하나를 덧붙이게 한다.
#[cfg(feature = "testkit")]
pub(crate) fn grow_docinfo_for_test(n: u32) {
    GROW_DOCINFO.with(|c| c.set(n));
}

#[cfg(feature = "testkit")]
fn grow_docinfo_if_hooked(core: &mut DocumentCore) {
    let hooked = GROW_DOCINFO.with(|c| {
        let n = c.get();
        c.set(n.saturating_sub(1));
        n > 0
    });
    if hooked {
        let d = &mut core.document_mut().doc_info;
        if let Some(bf) = d.border_fills.first().cloned() {
            d.border_fills.push(bf);
            d.raw_stream_dirty = true;
        }
    }
}
