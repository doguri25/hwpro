//! 표의 자리와 크기: 크기 바꾸기·밀기·글과 어울리는 방식(`TableSet`), 다른 문단 사이로 옮기기(`TableMove`).
//!
//! - 너비는 금의 자리를 모두 같은 비율로 옮긴다(칸 넣기 뒤의 너비 맞추기와 같은 셈). 높이는 그려진 줄 높이를 같은 비율로 바꾸고 줄 높이 명령과 같은 길로
//!   적는다. 글이 다 들어가지 않는 줄은 글 높이에 머문다. 여러 쪽에 걸친 표의 높이는 재지 않는다.
//! - 가운데나 오른쪽에 맞춘 표를 밀면 지금 그려진 자리를 용지에서 센 자리로 바꾸고 나서 민다. 맞춤을 둔 채 거리만 바꾸면 오른쪽 맞춤에서는 거꾸로 간다.
//! - 옮기기는 표가 든 문단을 통째로 옮긴다. 그 문단에 다른 글이나 개체, 쪽 나눔이 있으면 표만 새 문단으로 뺀다. 다른 문단의 줄은 다시 재지 않고 세로
//!   자리만 민다. 저장은 그 문단을 새로 쓰고 나머지는 받은 대로 둔다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRef, ColumnBreakType, Paragraph};
use rhwp::model::shape::{HorzAlign, HorzRelTo, TextWrap, VertAlign, VertRelTo};
use rhwp::model::table::Table;
use rhwp::DocumentCore;
use serde_json::{json, Map, Value};

use super::paint::unchanged;
use super::{bad_args, cell_start, create, height, model, resolve, rhwp_refused, run_as, width, Guard, TableAt};
use crate::engine::edit::Applied;
use crate::engine::error::EngineError;
use crate::engine::format::{seg_end, shift_following};
use crate::engine::journal::EditJournal;
use crate::engine::table_query::drawn_box;
use crate::engine::{note_make, zone_make};
use crate::protocol::{CellRange, CellSel, EditCmd, TablePlacement, TableRef, TextPos, HU_PER_PX};

/// 표 전체의 너비나 높이로 받는 값(HU). 위는 2미터쯤이다.
const SIZE_HU: std::ops::RangeInclusive<u32> = 400..=600_000;
/// 이만큼 다르지 않으면 같은 크기다(HU). 그려진 높이는 0.1px로 반올림돼 온다.
const SAME_HU: u32 = 20;

pub(crate) fn placement_of(t: &Table) -> TablePlacement {
    match t.common.text_wrap {
        _ if t.common.treat_as_char => TablePlacement::Inline,
        TextWrap::TopAndBottom => TablePlacement::Block,
        _ => TablePlacement::Wrap,
    }
}

pub(super) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    match cmd {
        EditCmd::TableSet { width, height, .. } if [width, height].into_iter().flatten().any(|v| !SIZE_HU.contains(v)) => Err(bad_args("표 크기")),
        EditCmd::TableMove { table, .. } if !table.cell.is_empty() => Err(bad_args("칸 안의 표는 문단 사이로 옮기지 않음")),
        _ => Ok(()),
    }
}

fn hu(px: f32) -> i32 {
    (f64::from(px) * f64::from(HU_PER_PX)).round() as i32
}

/// `TableSet` 실행.
pub(super) fn exec_set(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<(Applied, Option<CellSel>), EngineError> {
    let EditCmd::TableSet { table, width: w, height: h, dx, dy, placement } = cmd else { return Err(EngineError::bad_position()) };
    let at = resolve(core, table)?;
    let drawn = drawn_box(core, table);
    let now = placement_of(model(core, table)?);
    let place = placement.filter(|p| *p != now);
    let by = if place.unwrap_or(now) == TablePlacement::Inline { (0, 0) } else { (*dx, *dy) };
    let wide = width::spans(&at.grid).1;
    let new_wide = w.map(u64::from).filter(|w| w.abs_diff(wide) > u64::from(SAME_HU));
    let new_high = h.filter(|h| drawn.is_none_or(|r| h.abs_diff(hu(r[3]).max(0) as u32) > SAME_HU));
    if place.is_none() && by == (0, 0) && new_wide.is_none() && new_high.is_none() {
        let first = CellRange { top: 0, left: 0, bottom: 0, right: 0 };
        return Ok((unchanged(table, &at.grid, &first), None));
    }
    let props = seat_props(model(core, table)?, &at, place, by, drawn)?;
    let mut watch = std::mem::take(&mut journal.watch);
    let op = |core: &mut DocumentCore, at: &TableAt| {
        if !props.is_empty() {
            core.set_table_properties_by_path_native(at.section as usize, at.para as usize, &at.path, &Value::Object(props).to_string())
                .map_err(rhwp_refused("표의 자리"))?;
        }
        if let Some(w) = new_wide {
            width::scale_to(core, table, w)?;
        }
        if let Some(h) = new_high {
            height::scale_to(core, &mut watch, &resolve(core, table)?, table, i64::from(h))?;
        }
        Ok(())
    };
    let whole = place.is_some() || by != (0, 0) || now == TablePlacement::Wrap;
    let done = run_as(core, journal, cmd, table, whole, op, |_| (0, 0));
    journal.watch = watch;
    Ok((done?, None))
}

/// 자리에 관한 속성. 바꿀 것이 없으면 비어 있다. `drawn`은 지금 그려진 네모(쪽 px)다.
fn seat_props(t: &Table, at: &TableAt, place: Option<TablePlacement>, (dx, dy): (i32, i32), drawn: Option<[f32; 4]>) -> Result<Map<String, Value>, EngineError> {
    let mut props = Map::new();
    let mut put = |k: &str, v: Value| drop(props.insert(k.into(), v));
    let c = &t.common;
    let (mut x, mut y) = (c.horizontal_offset as i32, c.vertical_offset as i32);
    let (mut x_free, mut y_free) = (c.horz_rel_to != HorzRelTo::Paper, c.vert_rel_to == VertRelTo::Para);
    let (mut left, mut top) = (c.horz_align == HorzAlign::Left, c.vert_align == VertAlign::Top);
    match place {
        Some(TablePlacement::Inline) => {
            put("treatAsChar", json!(true));
            return Ok(props);
        }
        // 떼어 놓은 표는 그 문단 바로 아래에서 시작한다.
        Some(to) => {
            put("treatAsChar", json!(false));
            put("textWrap", json!(if to == TablePlacement::Block { "TopAndBottom" } else { "Square" }));
            put("vertRelTo", json!("Para"));
            put("vertAlign", json!("Top"));
            put("vertOffset", json!(0));
            (y, y_free, top) = (0, true, true);
            if c.treat_as_char {
                put("horzRelTo", json!("Column"));
                put("horzAlign", json!("Left"));
                put("horzOffset", json!(0));
                (x, x_free, left) = (0, true, true);
            }
        }
        None => {}
    }
    let seen = || drawn.filter(|_| at.in_body()).ok_or_else(|| bad_args("표가 놓인 자리를 모름"));
    if dx != 0 {
        if !left {
            put("horzRelTo", json!("Paper"));
            put("horzAlign", json!("Left"));
            (x, x_free) = (hu(seen()?[0]), false);
        }
        let x = x.saturating_add(dx);
        put("horzOffset", json!(if x_free { x } else { x.max(0) }));
    }
    if dy != 0 {
        if !top {
            put("vertRelTo", json!("Paper"));
            put("vertAlign", json!("Top"));
            (y, y_free) = (hu(seen()?[1]), false);
        }
        // 자리를 차지하는 표를 문단 위로 올리면 앞 문단의 글을 덮는다. 위로는 옮기기(`TableMove`)로 간다.
        let block = place.unwrap_or_else(|| placement_of(t)) == TablePlacement::Block;
        let y = y.saturating_add(dy);
        put("vertOffset", json!(if y_free && !block { y } else { y.max(0) }));
    }
    Ok(props)
}

// ---- 문단 사이로 옮기기 ----

/// 옮기면 넣을 자리의 문단까지 바뀌는가: 그 앞에 넣는데 쪽 나눔이나 구역 정의를 지닌 문단이다.
pub(crate) fn touches(core: &DocumentCore, section: u32, para: u32, after: bool) -> bool {
    let p = core.document().sections.get(section as usize).and_then(|s| s.paragraphs.get(para as usize));
    !after && p.is_some_and(|p| broken(p) || holds_section(p))
}

fn broken(p: &Paragraph) -> bool {
    p.column_type != ColumnBreakType::None || p.raw_break_type != 0
}

fn holds_section(p: &Paragraph) -> bool {
    p.controls.iter().any(|c| matches!(c, Control::SectionDef(_) | Control::ColumnDef(_)))
}

/// 표만 든 문단인가: 글도 다른 컨트롤도 쪽 나눔도 없다.
fn alone(p: &Paragraph) -> bool {
    p.text.is_empty() && p.controls.len() == 1 && p.field_ranges.is_empty() && p.orphan_field_ends.is_empty() && !broken(p)
}

/// `TableMove` 실행.
pub(super) fn exec_move(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<(Applied, Option<CellSel>), EngineError> {
    let EditCmd::TableMove { table, para, after } = cmd else { return Err(EngineError::bad_position()) };
    let at = resolve(core, table)?;
    let range = CellRange { top: 0, left: 0, bottom: at.grid.rows - 1, right: at.grid.cols - 1 };
    let (from, to) = (table.para as usize, *para as usize + usize::from(*after));
    let lone = alone(&core.document().sections[table.section as usize].paragraphs[from]);
    if lone && (to == from || to == from + 1) {
        return Ok((unchanged(table, &at.grid, &range), Some(CellSel { table: table.clone(), range })));
    }
    let guard = Guard { whole: true, ..Guard::begin(core, journal, table.section, table.para)? };
    let done = carry(core, journal, table, &at, to, lone).and_then(|new| Ok((resolve(core, &new)?.grid, new)));
    let (grid, new) = match done {
        Ok(done) => done,
        Err(e) => {
            guard.abort(core, journal);
            return Err(e);
        }
    };
    let undo = guard.finish(core);
    let caret = cell_start(&new, &grid, 0, 0);
    Ok((Applied { forward: cmd.clone(), undo, caret }, Some(CellSel { table: new, range })))
}

/// 표를 `to`번 문단 앞으로 옮긴다(`to`는 옮기기 전의 번호, 문단 수면 맨 끝).
fn carry(core: &mut DocumentCore, journal: &mut EditJournal, table: &TableRef, at: &TableAt, to: usize, lone: bool) -> Result<TableRef, EngineError> {
    let (s, from) = (table.section as usize, table.para as usize);
    let host = &core.document().sections[s].paragraphs[from];
    let lined = !host.line_segs.is_empty();
    let below = hangs_below(&core.document().sections[s].paragraphs, from, at_table(host, table.control)?);
    let mut to = to;
    let new = if lone {
        let new = host.clone();
        take_out(&mut core.document_mut().sections[s].paragraphs, from);
        journal.remove_at(table.section, table.para);
        to -= usize::from(to > from);
        new
    } else {
        let new = holder(host, table.control as usize);
        create::delete(core, at, table)?;
        journal.forget_cell_lists(table.section, table.para);
        new
    };
    let paras = &mut core.document_mut().sections[s].paragraphs;
    let mut new = new;
    let first = paras.get_mut(to).filter(|p| holds_section(p));
    // 구역과 단의 정의는 구역의 첫 문단에 있어야 한다. 표를 든 문단이 첫 문단이 되면 그것들도 받는다. 저장에서도 이 문단이 받은 첫 문단이다.
    let control = first.map_or(0, |first| hand_over(first, &mut new));
    put_in(paras, to, new, below);
    if control > 0 { journal.split(table.section, to as u32) } else { journal.insert(table.section, to as u32) }
    settle(core, s)?;
    // 줄이 저장되지 않은 문서에서는 그릴 때 줄을 짓는다. 이 문단만 줄을 지니면 저장해 다시 연 것과 자리가 달라진다.
    if !lone && lined {
        note_make::reflow(core, &TextPos { section: table.section, para: to as u32, offset: 0, cell: Vec::new() })?;
    }
    Ok(TableRef { section: table.section, para: to as u32, cell: Vec::new(), control })
}

/// 문단 맨 앞의 쪽 컨트롤들(구역과 단의 정의, 머리말 따위)을 `to`의 맨 앞으로 옮기고 그 수를 준다.
fn hand_over(from: &mut Paragraph, to: &mut Paragraph) -> u32 {
    let n = zone_make::leading(from);
    for i in 0..n {
        let record = from.ctrl_data_records.first().cloned().flatten();
        let c = zone_make::close_slot(from, 0);
        zone_make::open_slot(to, i, i as u32 * zone_make::SLOT, c);
        to.ctrl_data_records[i] = record;
    }
    n as u32
}

fn settle(core: &mut DocumentCore, s: usize) -> Result<(), EngineError> {
    core.document_mut().sections[s].raw_stream = None;
    core.refresh_section_native(s).map_err(rhwp_refused("표 옮기기"))
}

/// `host`의 표 하나만 든 새 문단. 문단 모양과 글자 모양은 `host`를 잇는다.
fn holder(host: &Paragraph, control: usize) -> Paragraph {
    let char_shape_id = host.char_shapes.first().map_or(0, |r| r.char_shape_id);
    let mut p = Paragraph { para_shape_id: host.para_shape_id, style_id: host.style_id, char_count: 1, ..Paragraph::default() };
    p.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id }];
    p.line_segs = host.line_segs.first().cloned().into_iter().collect();
    p.line_segs.iter_mut().for_each(|l| l.text_start = 0);
    zone_make::open_slot(&mut p, 0, 0, host.controls[control].clone());
    p
}

fn top(p: &Paragraph) -> Option<i32> {
    p.line_segs.first().map(|l| l.vertical_pos)
}

/// `i`번 문단이 차지하는 자리의 위: 앞 문단의 끝, 새 쪽이나 단에서 시작하면 0. 자리를 차지하는 표의 문단은 줄이 표 아래에 있으므로 줄의 자리로 재지
/// 않는다.
fn head(paras: &[Paragraph], i: usize) -> i32 {
    let before = paras[..i].iter().rev().find_map(seg_end).unwrap_or(0);
    let turned = paras.get(i).is_some_and(|p| broken(p) || top(p).is_some_and(|y| y < before));
    if turned { 0 } else { before }
}

/// 문단을 빼고 뒤 문단들을 그만큼 당긴다.
fn take_out(paras: &mut Vec<Paragraph>, i: usize) -> Paragraph {
    let start = head(paras, i);
    let gone = paras.remove(i);
    shift_following(&mut paras[i..], seg_end(&gone), Some(start));
    gone
}

fn at_table(host: &Paragraph, control: u32) -> Result<&Table, EngineError> {
    match host.controls.get(control as usize) {
        Some(Control::Table(t)) => Ok(t),
        _ => Err(EngineError::bad_position()),
    }
}

/// 자리를 차지하는 표가 바깥 여백까지 쓰는 높이. 다른 배치면 0이다.
fn block_height(t: &Table) -> i32 {
    if placement_of(t) == TablePlacement::Block { t.common.height as i32 + i32::from(t.outer_margin_top) + i32::from(t.outer_margin_bottom) } else { 0 }
}

/// 자리를 차지하는 표가 든 `i`번 문단의 줄이 표 아래에 적혀 있는가. 한/글이 저장한 줄은 그렇고, 앱에서 만든 표(rhwp)의 줄은 표의 위와 같은 자리에 있다.
/// 다시 열 때 rhwp는 이것으로 그 줄이 자리를 차지하는지 가리므로, 옮겨도 적던 대로 적어야 화면과 다시 연 것이 같다.
fn hangs_below(paras: &[Paragraph], i: usize, t: &Table) -> bool {
    let high = block_height(t);
    high > 0 && top(&paras[i]).is_some_and(|y| y - head(paras, i) >= high / 2)
}

/// `i`번 자리에 문단을 놓고 뒤 문단들을 그만큼 민다. 그 자리의 문단이 새 쪽을 열었으면 새 문단이 연다. `below`면 줄을 표 아래에 적는다.
fn put_in(paras: &mut Vec<Paragraph>, i: usize, mut new: Paragraph, below: bool) {
    let start = head(paras, i);
    let block = new.controls.iter().map(|c| if let Control::Table(t) = c { block_height(t) } else { 0 }).max().filter(|_| below).unwrap_or(0);
    if let Some(y) = top(&new) {
        let by = start + block - y;
        let stored = new.source_line_seg_vertical_pos.iter_mut().flatten();
        new.line_segs.iter_mut().map(|l| &mut l.vertical_pos).chain(stored).for_each(|y| *y += by);
    }
    if let Some(next) = paras.get_mut(i).filter(|p| broken(p)) {
        (new.column_type, new.raw_break_type) = (std::mem::take(&mut next.column_type), std::mem::take(&mut next.raw_break_type));
    }
    let end = seg_end(&new);
    paras.insert(i, new);
    shift_following(&mut paras[i + 1..], Some(start), end);
}
