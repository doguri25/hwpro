//! 새 표·표 지우기와 연산 때 막기(M3e T7).
//!
//! - 새 표(`TableCreate`): 놓일 자리 너비 `W`(`place::place_width`)에서 `NEW_TABLE_SIDE_GAP_HU`를 뺀 너비를 칸 수로
//!   고르게 나눈다(나머지는 마지막 칸). 칸 하나가 최소 너비(새 표 안 여백 510 + 510 + `CELL_MIN_TEXT_HU`)보다 좁으면
//!   `TABLE_TOO_NARROW`이고 문서는 그대로다. 본문은 rhwp `create_table_with_options_native`(`Absolute` 너비), 칸 안은
//!   `create_table_in_cell_by_path_native`(같은 너비, 글자처럼 취급)다. 본문 새 표는 한컴 새 표처럼 쪽에서 줄 단위로
//!   나뉜다. 결과 커서는 새 표 (0,0) 칸 첫 자리.
//!   본문 새 표는 최상위 문단 수를 바꾼다(빈 문단이면 +1, 표만 든 문단 끝이면 +2, 글 가운데면 앞 글·표·빈 문단·뒤 글로 +3).
//!   지도는 `Guard::map`이 그만큼 나누기로 적는다. 빈 누름틀로 끝나는 문단의 끝이면 틀을 그 문단에 남긴다(`past_slot`).
//! - 표 지우기(`TableDelete`): 본문은 `delete_table_control_native`, 칸 안은 `delete_cell_table_control_by_path_native`.
//!   문단 수는 그대로다. 결과 커서는 표가 있던 문단의 그 컨트롤 글 자리(지우기 전 자리).
//!   지운 뒤 뒤 문단 저장 줄 세로 자리가 앞 문단 줄 끝에 이어지게 민다(`shift_after`, M3c 그림 지우기와 같은 보정).
//! - 연산 때 미리 막기(`DocEngine::side_effect_check`): 기준에 `Locked`·`Inner` 단위가 있으면 실행 뒤 R1을 내보내
//!   병합을 돌려 본다. `Locked`·`InnerConflict`면 `SIDE_EFFECT_LOCKED`(`apply`가 실행 전 사본으로 되돌린다).
//!   다른 병합 오류는 여기서 막지 않는다(저장이 다룬다).

use rhwp::document_core::{TableColumnWidths, TableCreationOptions};
use rhwp::model::control::Control;
use rhwp::model::paragraph::{ColumnBreakType, LineSeg, Paragraph};
use rhwp::DocumentCore;
use serde_json::{json, Value};

use super::{cell_start, resolve, rhwp_refused, run, Guard, TableAt};
use crate::engine::left_marks;
use crate::engine::like_saved::writes_lines;
use crate::engine::look::container_mut;
use crate::engine::cell;
use crate::engine::cut_slot;
use crate::engine::edit::{self, Applied, EndKeep};
use crate::engine::error::EngineError;
use crate::engine::format;
use crate::engine::journal::EditJournal;
use crate::engine::md_table;
use crate::engine::place::{page_range, place_width};
use crate::engine::slot::{self, GuideLooks, LinesOut, Spelled};
use crate::engine::{band, boxes, build_table, clash, leaf, para_at, with_leaf, zone_edit, DocEngine};
use crate::preserve::shape_use::TrimGuard;
use crate::preserve::{self, PreserveBase, PreserveError, PreserveOptions, UnitLock};
use crate::protocol::{
    CellSel, CellStep, DocFormat, EditCmd, ErrorCode, TableRef, TextPos, CELL_MIN_TEXT_HU, NEW_TABLE_SIDE_GAP_HU,
};

/// 새 표 칸의 왼쪽·오른쪽 안 여백 합(rhwp 새 표 기본 510 + 510).
const NEW_CELL_PAD_HU: u32 = 1_020;

/// 새 표 자리 검사(`table::validate`가 부른다, 잠금 검사 전): 자리가 문서 안이 아니면 `BAD_POSITION`.
pub(crate) fn validate_at(core: &DocumentCore, at: &TextPos) -> Result<(), EngineError> {
    if at.offset as usize > para_at(core, at)?.text.chars().count() {
        return Err(EngineError::bad_position());
    }
    Ok(())
}

/// 고른 칸 너비: `W − 566`을 `cols`로 나눈 몫, 나머지는 마지막 칸. 몫이 최소 너비보다 작으면 `TABLE_TOO_NARROW`.
fn even_widths(place: u32, cols: u16) -> Result<Vec<u32>, EngineError> {
    let cols = u32::from(cols.max(1));
    let total = place.saturating_sub(NEW_TABLE_SIDE_GAP_HU);
    let each = total / cols;
    if each < NEW_CELL_PAD_HU + CELL_MIN_TEXT_HU {
        return Err(EngineError::new(ErrorCode::TableTooNarrow, format!("새 표 칸 너비 {each} HU")));
    }
    let mut v = vec![each; cols as usize];
    if let Some(last) = v.last_mut() {
        *last += total % cols;
    }
    Ok(v)
}

fn json_u32(v: &Value, key: &str) -> Option<u32> {
    v.get(key)?.as_u64().and_then(|n| u32::try_from(n).ok())
}

/// `TableCreate` 실행.
pub(crate) fn exec_create(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let EditCmd::TableCreate { at, rows, cols } = cmd else {
        return Err(EngineError::bad_position());
    };
    let widths = even_widths(place_width(core, at)?, *cols)?;
    let (applied, _) = make(core, journal, cmd, at, (*rows, *cols), &widths, |_, _| Ok(()))?;
    Ok((applied, None))
}

/// `at`에 새 표를 만들고 `fill`로 채운다. 만들거나 채우지 못하면 문서는 그대로다. 결과 커서는 첫 칸이다.
pub(super) fn make(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    at: &TextPos,
    (rows, cols): (u16, u16),
    widths: &[u32],
    fill: impl FnOnce(&mut DocumentCore, &TableRef) -> Result<(), EngineError>,
) -> Result<(Applied, TableRef), EngineError> {
    let guard = Guard::begin(core, journal, at.section, at.para)?;
    let made = past_slot(core, at, journal.sourced())
        .and_then(|at| create_apart(core, &at, rows, cols, widths))
        .and_then(|r| unline(core, journal, &r).map(|()| r))
        .and_then(|r| fill(core, &r).map(|()| r))
        .and_then(|r| {
            if journal.marked() && r.cell.is_empty() {
                md_table::settle_new(core, r.para as usize, r.control as usize, widths)?;
            }
            Ok(r)
        });
    let new_ref = match made {
        Ok(r) => r,
        Err(e) => {
            guard.abort(core, journal);
            return Err(e);
        }
    };
    if let Err(e) = guard.map(core, journal) {
        guard.abort(core, journal);
        return Err(e);
    }
    if journal.sourced() {
        // 원본의 표가 있던 문단에 놓였을 수 있다. 새 표의 칸은 모두 새 칸이다.
        let cells = resolve(core, &new_ref).map_or(0, |t| t.grid.cells.len());
        journal.regrid(new_ref.section, new_ref.para, new_ref.control, &vec![None; cells]);
        if let Err(e) = build_table::settle(core, journal, &new_ref, cols) {
            guard.abort(core, journal);
            return Err(e);
        }
    }
    journal.watch.made(&new_ref);
    let undo = guard.finish(core);
    let caret = match resolve(core, &new_ref) {
        Ok(t) => cell_start(&new_ref, &t.grid, 0, 0),
        Err(_) => at.clone(),
    };
    Ok((Applied { forward: cmd.clone(), undo, caret }, new_ref))
}

/// 표를 만들 자리. 빈 누름틀로 끝나는 문단의 끝이면 Enter처럼 그 아래에 빈 문단을 만들고 거기로 간다: rhwp는 그 자리에서 문단을 나누며 틀을 표 아래
/// 문단으로 보낸다. 글이 없는 본문 문단에서는 나누지 않고 뒤에 만든다. 원문의 문단에 적는 문서(`sourced`)에서는 새 쪽에서 시작하는 빈 문단도 그대로
/// 두고 그 아래에 만든다: 표는 쪽 나눔을 적을 데가 없어, 그 문단에 놓으면 저장본에서만 쪽 나눔이 사라진다.
fn past_slot(core: &mut DocumentCore, at: &TextPos, sourced: bool) -> Result<TextPos, EngineError> {
    let p = para_at(core, at)?;
    let new_page = sourced && at.cell.is_empty() && at.para > 0 && p.text.is_empty() && p.column_type == ColumnBreakType::Page;
    let slotted = slot::reaches(core, at) && slot::ends_empty(p, at.offset) && !(at.cell.is_empty() && p.text.is_empty());
    if !new_page && !slotted {
        return Ok(at.clone());
    }
    let split = if at.cell.is_empty() { edit::split_body } else { cell::split_cell };
    split(core, at, EndKeep::Inline, None, "새 표: 나누기")?;
    Ok(with_leaf(at, leaf(at) + 1))
}

/// 새 표를 만든다. 표 뒤로 갈 글에 책갈피처럼 rhwp의 나누기가 두고 가는 표시가 있으면 먼저 Enter처럼 나누어 표시를 글과 함께 보낸다(`left_marks`).
/// 표를 만들며 나누면 표시가 표 앞에 남고, 뒤 글의 칸이 어긋나 링크가 있는 hwp는 저장이 거절된다.
fn create_apart(core: &mut DocumentCore, at: &TextPos, rows: u16, cols: u16, widths: &[u32]) -> Result<TableRef, EngineError> {
    let body = at.cell.is_empty();
    // 본문 문단의 맨 앞이면 rhwp는 나누지 않는다.
    if (body && at.offset == 0) || left_marks::behind(para_at(core, at)?, at.offset).is_empty() {
        return create(core, at, rows, cols, widths);
    }
    let split = if body { edit::split_body } else { cell::split_cell };
    split(core, at, EndKeep::Inline, None, "새 표: 나누기")?;
    let made = create(core, at, rows, cols, widths)?;
    // 글의 끝에서도 나누므로 표 아래의 빈 문단이 하나 더 생긴다(칸은 글 맨 앞이면 표 아래에 하나가 있는 것이 보통이다).
    let extra = made.cell.last().map_or(made.para, |c| c.para) as usize + 1 + usize::from(body);
    let empty = |p: &Paragraph| p.text.is_empty() && p.controls.is_empty();
    if body {
        if core.document().sections[at.section as usize].paragraphs.get(extra).is_some_and(empty) {
            core.delete_paragraph_native(at.section as usize, extra).map_err(rhwp_refused("새 표: 빈 문단"))?;
        }
    } else if at.offset > 0 {
        let paras = container_mut(core, at)?;
        if paras.len() > extra + 1 && empty(&paras[extra]) {
            paras.remove(extra);
            edit::remeasure(core, &with_leaf(at, extra as u32));
        }
    }
    Ok(made)
}

/// rhwp로 새 표를 만들고 그 표 자리를 돌려준다.
fn create(core: &mut DocumentCore, at: &TextPos, rows: u16, cols: u16, widths: &[u32]) -> Result<TableRef, EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    // rhwp의 자리는 글자처럼 놓인 그림과 각주도 한 칸으로 센다. 글 자리를 그대로 주면 그런 것 뒤에서는 표가 그만큼 앞에 놓인다.
    let off = edit::split_slot(para_at(core, at)?, at.offset, EndKeep::Inline);
    if at.cell.is_empty() {
        // `repeat_header`를 주면 쪽에서 줄 단위로 나뉘는 표가 된다(안 주면 한 쪽을 넘는 줄이 종이 밖으로 나간다).
        let opts = TableCreationOptions {
            column_widths: Some(TableColumnWidths::Absolute(widths.to_vec())),
            repeat_header: Some(false),
            ..Default::default()
        };
        let out = edit::with_below_at(core, at, |core| core.create_table_with_options_native(s, p, off, rows, cols, &opts)).map_err(rhwp_refused("새 표"))?;
        let v: Value = serde_json::from_str(&out).map_err(|e| EngineError::edit_failed(format!("새 표 결과: {e}")))?;
        let (Some(para), Some(control)) = (json_u32(&v, "paraIdx"), json_u32(&v, "controlIdx")) else {
            return Err(EngineError::edit_failed("새 표 결과에 자리 없음"));
        };
        // 한컴 새 표는 제목 줄 되풀이가 켜 있고 제목 칸만 없다. 제목 칸이 없으면 모습은 같으니 다시 조판하지 않는다.
        let host = core.document_mut().sections.get_mut(s).and_then(|x| x.paragraphs.get_mut(para as usize));
        if let Some(Control::Table(t)) = host.and_then(|p| p.controls.get_mut(control as usize)) {
            t.repeat_header = true;
        }
        Ok(TableRef { section: at.section, para, cell: Vec::new(), control })
    } else {
        let out = boxes::as_cell(core, at, |core| {
            core.create_table_in_cell_by_path_native(s, p, &zone_edit::path_of(at), off, rows, cols, Some(widths), None, true)
                .map_err(rhwp_refused("칸 안 새 표"))
        })?;
        let v: Value = serde_json::from_str(&out).map_err(|e| EngineError::edit_failed(format!("새 표 결과: {e}")))?;
        let (Some(cell_para), Some(control)) = (json_u32(&v, "cellParaIdx"), json_u32(&v, "controlIdx")) else {
            return Err(EngineError::edit_failed("칸 안 새 표 결과에 자리 없음"));
        };
        let mut cell = at.cell.clone();
        if let Some(last) = cell.last_mut() {
            last.para = cell_para;
        }
        Ok(TableRef { section: at.section, para: at.para, cell, control })
    }
}

/// 새 표의 문단과 그 뒤에 생긴 문단의 줄을 저장해 다시 연 것처럼 둔다.
///
/// 그 줄에는 rhwp가 스스로 잰 줄이라는 표지가 있는데, hwpx에는 그런 줄이 적히지 않아 다시 열면 줄이 없고, hwp에는 표지 없이 적혀 받은 줄로
/// 읽힌다. 새 문단의 줄도 적는 hwpx 구역([`writes_lines`])은 hwp와 같다. rhwp는 자리를 차지하는 표를 셋에서 저마다 다르게 놓으므로, 그대로 두면
/// 이어서 만든 표가 다시 열 때 몇 px 움직인다.
fn unline(core: &mut DocumentCore, journal: &EditJournal, r: &TableRef) -> Result<(), EngineError> {
    const MADE: u32 = LineSeg::TAG_IMPLEMENTATION_PROPERTY;
    let Some(section) = core.document_mut().sections.get_mut(r.section as usize).filter(|_| r.cell.is_empty()) else { return Ok(()) };
    let at = r.para as usize;
    let made = |p: &Paragraph| !p.line_segs.is_empty() && p.line_segs.iter().all(|l| l.tag & MADE != 0) && !band::fragile(p);
    if !journal.hwpx && journal.signed.contains(&r.section) {
        return Ok(());
    }
    let bare = journal.hwpx && !writes_lines(journal, r.section, section);
    let near = !bare && band::host_near(&section.paragraphs, at).is_some();
    let fresh: Vec<usize> = (at..section.paragraphs.len().min(at + 2)).filter(|i| made(&section.paragraphs[*i])).collect();
    let was = if near { over_pictures(core, r)? } else { 0.0 };
    each_line(core, r, &fresh, |p| if bare { p.line_segs.clear() } else { p.line_segs.iter_mut().for_each(|l| l.tag &= !MADE) })?;
    // 그림을 비켜 가는 자리에서는 표지가 있어야 rhwp가 표를 그림 아래로 밀 때가 있다. 표지를 떼어 겹치면 도로 붙인다. hwpx에서는
    // 표지가 달린 줄은 적히지 않으므로 비운다.
    if near && over_pictures(core, r)? > was + 50.0 {
        each_line(core, r, &fresh, |p| if journal.hwpx { p.line_segs.clear() } else { p.line_segs.iter_mut().for_each(|l| l.tag |= MADE) })?;
    }
    Ok(())
}

/// 구역의 문단들을 고치고 다시 맞춘다.
fn each_line(core: &mut DocumentCore, r: &TableRef, paras: &[usize], f: impl Fn(&mut Paragraph)) -> Result<(), EngineError> {
    let s = r.section as usize;
    let section = core.document_mut().sections.get_mut(s).ok_or_else(EngineError::bad_position)?;
    for i in paras {
        if let Some(p) = section.paragraphs.get_mut(*i) {
            f(p);
        }
    }
    core.refresh_section_native(s).map_err(rhwp_refused("새 표: 다시 맞추기"))
}

/// 표가 놓인 쪽들에서 둘러싸기 그림과 표가 겹쳐 그려진 넓이(px²).
fn over_pictures(core: &mut DocumentCore, r: &TableRef) -> Result<f64, EngineError> {
    core.end_batch_native().and_then(|_| core.begin_batch_native()).map_err(rhwp_refused("새 표: 쪽 나누기"))?;
    let (first, last) = page_range(core, r.section, r.para);
    let mut sum = [0.0; 3];
    (first..=last).for_each(|page| clash::on_page(core, r.section as usize, page, &mut sum));
    Ok(sum[0])
}

/// 표를 품은 문단(본문이면 최상위 문단, 칸 안이면 칸 길 끝 문단).
fn host_para<'a>(core: &'a DocumentCore, r: &TableRef) -> Option<&'a Paragraph> {
    zone_edit::walk(core, r.section, r.para, &r.cell)
}

/// `TableDelete` 실행.
pub(crate) fn exec_delete(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let EditCmd::TableDelete { table } = cmd else {
        return Err(EngineError::bad_position());
    };
    // 결과 커서: 지우기 전 그 컨트롤의 글 자리(지운 뒤에는 그 자리가 다음 글자다).
    let offset = host_para(core, table)
        .and_then(|p| edit::positions_of(p).get(table.control as usize).copied())
        .unwrap_or(0) as u32;
    let caret = TextPos { section: table.section, para: table.para, offset, cell: table.cell.clone() };
    let applied = run(core, journal, cmd, table, |core, at| delete(core, at, table), |_| (0, 0))?;
    Ok((Applied { caret, ..applied }, None))
}

pub(super) fn delete(core: &mut DocumentCore, at: &TableAt, r: &TableRef) -> Result<(), EngineError> {
    let (s, p) = (r.section as usize, r.para as usize);
    let end_before = top_end(core, r);
    let native = |core: &mut DocumentCore| {
        if at.in_body() {
            return core.delete_table_control_native(s, p, at.control()).map(drop).map_err(rhwp_refused("표 지우기"));
        }
        let steps: Vec<Value> = r
            .cell
            .iter()
            .map(|c: &CellStep| json!({"controlIndex": c.control, "cellIndex": c.cell, "cellParaIndex": c.para}))
            .collect();
        core.delete_cell_table_control_by_path_native(s, p, &Value::Array(steps).to_string(), r.control as usize)
            .map(drop)
            .map_err(rhwp_refused("칸 안 표 지우기"))
    };
    cut_slot::cut(core, r, |c| host_para(c, r), native)?;
    shift_after(core, r, end_before)
}

/// 표를 품은 최상위 문단의 저장 줄 끝.
fn top_end(core: &DocumentCore, r: &TableRef) -> Option<i32> {
    format::seg_end(core.document().sections.get(r.section as usize)?.paragraphs.get(r.para as usize)?)
}

/// 지운 뒤 최상위 문단 줄 끝이 바뀌었는데 뒤 문단이 따라오지 않았으면 그만큼 민다(rhwp 칸 안 지우기는 뒤 최상위
/// 문단의 세로 자리를 다시 맞추지 않는다. `picture::shift_after_delete`와 같은 셈).
fn shift_after(core: &mut DocumentCore, r: &TableRef, end_before: Option<i32>) -> Result<(), EngineError> {
    let (Some(before), Some(after)) = (end_before, top_end(core, r)) else { return Ok(()) };
    let delta = after.saturating_sub(before);
    let Some(sec) = core.document_mut().sections.get_mut(r.section as usize) else { return Ok(()) };
    let Some(rest) = sec.paragraphs.get_mut(r.para as usize + 1..) else { return Ok(()) };
    // rhwp가 이미 밀었으면(본문 지우기는 `recalculate_section_vpos`를 부른다) 뒤 문단 첫 줄이 줄 끝에 붙어 있다.
    let next = rest.iter().find_map(|p| p.line_segs.first().map(|s| s.vertical_pos));
    if delta == 0 || next == Some(after) {
        return Ok(());
    }
    format::carry_vpos(rest, after, Some(before), delta);
    core.refresh_section_native(r.section as usize).map_err(rhwp_refused("표 지우기: 구역 다시 맞추기"))
}

// ---- 연산 때 미리 막기 ----

/// 기준에 `Locked`·`Inner` 단위가 있는가(없으면 부작용 검사를 하지 않는다).
pub(crate) fn needs_check(base: &PreserveBase) -> bool {
    #[cfg(feature = "testkit")]
    if FORCE_CHECK.with(std::cell::Cell::get) {
        return true;
    }
    base.locks.iter().flatten().any(|l| !matches!(l, UnitLock::Open))
}

impl DocEngine {
    /// 새 표·표 지우기를 실행한 뒤(`end_batch` 뒤, 기록 전): R1을 내보내 병합을 돌려 본다. 잠긴 단위가 바뀌어
    /// 병합이 `Locked`·`InnerConflict`로 거절하면 `SIDE_EFFECT_LOCKED`. 내보내기 실패·다른 병합 오류는 막지 않는다.
    pub(crate) fn side_effect_check(&mut self, base: &PreserveBase) -> Result<(), EngineError> {
        let started = std::time::Instant::now();
        #[cfg(feature = "testkit")]
        self.side_effect_hook(base);
        let (r1, journal) = {
            // 저장과 같은 모형을 내보낸다(`save::export_for_save`).
            let mut core = GuideLooks::new(&mut self.core, &self.guides);
            let journal = core.journal(&self.journal);
            let mut lines = LinesOut::new(&mut core);
            let mut spelled = Spelled::new(&mut lines, self.format);
            let doc = TrimGuard::new(&mut spelled, base.o_counts.as_ref());
            let r1 = match self.format {
                DocFormat::Hwpx => preserve::export_hwpx(&doc),
                _ => doc.export_hwp_native(),
            };
            (r1, journal)
        };
        let verdict = match r1 {
            Ok(r1) => match preserve::merge(base, &r1, &journal, &PreserveOptions::default()) {
                Err(PreserveError::Locked { section }) => {
                    Err(EngineError::new(ErrorCode::SideEffectLocked, format!("잠긴 단위가 바뀜(구역 {section})")))
                }
                Err(PreserveError::InnerConflict { section, why }) => {
                    Err(EngineError::new(ErrorCode::SideEffectLocked, format!("단위 안 충돌(구역 {section}, {why})")))
                }
                _ => Ok(()),
            },
            Err(e) => {
                eprintln!("빛글: 표 부작용 검사 내보내기 실패(막지 않음): {e}");
                Ok(())
            }
        };
        let us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        #[cfg(feature = "testkit")]
        CHECKS.with(|c| {
            let (n, _) = c.get();
            c.set((n + 1, us));
        });
        #[cfg(not(feature = "testkit"))]
        let _ = us;
        verdict
    }

    /// 시험 고리: `force_side_effect_for_test`면 병합 전에 첫 잠긴 단위(`Locked`, 없으면 `Inner`) 문단을 고친다(지금 번호
    /// = 원본 번호로 본다) 처음에 글자 하나를 넣는다(Inner 단위면 칸 밖 자기 부분이 바뀐다). 용지 바꾸기의 시험 저장도 쓴다.
    #[cfg(feature = "testkit")]
    pub(crate) fn side_effect_hook(&mut self, base: &PreserveBase) {
        if !FORCE_SIDE.with(|c| c.replace(false)) {
            return;
        }
        let first = |want: fn(&UnitLock) -> bool| {
            base.locks.iter().zip(&base.paras).enumerate().find_map(|(s, (locks, n))| {
                locks.iter().take(*n).position(want).map(|p| (s, p))
            })
        };
        let found = first(|l| matches!(l, UnitLock::Locked)).or_else(|| first(|l| matches!(l, UnitLock::Inner(_))));
        let Some((s, p)) = found else { return };
        let done = self.core.insert_text_native(s, p, 0, "부").map(drop);
        if let Err(e) = done {
            eprintln!("빛글: 부작용 시험 고리 실패: {e}");
        }
    }
}

// ---- 시험 고리 ----

#[cfg(feature = "testkit")]
thread_local! {
    /// 다음 부작용 검사가 병합 전에 잠긴 문단 하나를 고친다(한 번).
    static FORCE_SIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// 잠김이 없어도 부작용 검사를 한다(측정).
    static FORCE_CHECK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// (부작용 검사 수, 마지막 검사 시간 µs).
    static CHECKS: std::cell::Cell<(u32, u64)> = const { std::cell::Cell::new((0, 0)) };
}

#[cfg(feature = "testkit")]
pub(crate) fn force_side_effect_for_test() {
    FORCE_SIDE.with(|c| c.set(true));
}

#[cfg(feature = "testkit")]
pub(crate) fn force_check_for_test() {
    FORCE_CHECK.with(|c| c.set(true));
}

#[cfg(feature = "testkit")]
pub(crate) fn checks_for_test() -> (u32, u64) {
    CHECKS.with(std::cell::Cell::get)
}
