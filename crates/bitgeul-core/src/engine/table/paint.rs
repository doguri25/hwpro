//! 칸 배경·테두리(M3e T6). 범위와 겹치는 칸마다 rhwp `set_cell_properties_native`(칸 안 표는
//! `set_cell_properties_by_path_native`)로 바꾼다.
//!
//! - 배경: `{"fillType":"solid","fillColor":"#rrggbb"}`, 없애기는 `{"fillType":"none"}`. 이미 같은 값인 칸은 건너뛴다.
//! - 테두리 선 `L`(`common_line`): 그 표의 모든 칸 네 변에서 가장 많이 쓰인 (종류, 굵기, 색)(종류 0 제외, 같으면 먼저
//!   만난 것). 없으면 실선 0.12mm 검정(굵기 번호 1, rhwp `css_border_width_to_hwp`의 표: 0 = 0.1mm, 1 = 0.12mm).
//!   `All`은 네 변을 `L`로, `Outside`는 범위 가장자리에 놓인 변만 `L`로, `None`은 네 변을 선 없음으로 한다.
//!   지금 값과 다른 변만 보낸다. rhwp는 보낸 변을 함께 쓰는 이웃 칸의 테두리 id도 바꾼다(table_ops.rs:1814-1842,
//!   보이는 선은 같다. 계획 "지시와 다르게 정한 것" 9).
//! - 바꿀 칸이 하나도 없으면 할 일이 없다(기록 없음, 수정 번호 그대로).
//! - rhwp 자체 테두리 되돌리기 보관(`borderPaintUndoId`)은 쓰지 않는다. `capture_inverse = false` 길
//!   (`set_cell_properties_at_path_native`)은 `pub(crate)`이라 부를 수 없어서, 응답에 id가 오면
//!   `discard_border_paint_undo_native`로 바로 버린다. 되돌리기는 `Guard`의 조각·사본이 한다(정의가 늘면 사본).

use rhwp::model::document::DocInfo;
use rhwp::model::style::{BorderFill, FillType};
use rhwp::model::table::Table;
use rhwp::DocumentCore;

use super::grid::GridCell;
use super::{model, resolve, rhwp_refused, run, TableAt};
use crate::engine::edit::{Applied, Undo};
use crate::engine::error::EngineError;
use crate::engine::journal::EditJournal;
use crate::protocol::{BorderKind, CellRange, CellSel, EditCmd, ErrorCode, TableRef};

/// 테두리 변 하나: 선 종류 번호(rhwp `BorderLineType` 차례, 0 = 없음), 굵기 번호, 색(0xBBGGRR).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Side {
    pub kind: u8,
    pub width: u8,
    pub color: u32,
}

impl Side {
    /// 선 없음.
    pub(crate) const NONE: Side = Side { kind: 0, width: 0, color: 0 };
    /// 표에 선이 하나도 없을 때의 `L`: 실선 0.12mm 검정.
    pub(crate) const DEFAULT: Side = Side { kind: 1, width: 1, color: 0 };

    fn json(&self) -> String {
        format!("{{\"type\":{},\"width\":{},\"color\":\"{}\"}}", self.kind, self.width, css(self.color))
    }
}

/// rhwp 테두리 변 키(왼, 오른, 위, 아래 — `BorderFill::borders` 차례).
const SIDE_KEYS: [&str; 4] = ["borderLeft", "borderRight", "borderTop", "borderBottom"];

fn css(c: u32) -> String {
    format!("#{:02x}{:02x}{:02x}", c & 0xff, (c >> 8) & 0xff, (c >> 16) & 0xff)
}

/// `#rrggbb` → 0xBBGGRR(`precheck`가 모양을 보았다).
fn color_ref(hex: &str) -> Option<u32> {
    let v = u32::from_str_radix(hex.get(1..7)?, 16).ok()?;
    Some(((v >> 16) & 0xff) | (v & 0xff00) | ((v & 0xff) << 16))
}

fn border_fill(doc: &DocInfo, id: u16) -> Option<&BorderFill> {
    usize::from(id).checked_sub(1).and_then(|i| doc.border_fills.get(i))
}

/// 칸 배경의 뜻: 없음, 단색, 그 밖(그러데이션·그림·무늬).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FillV {
    Nothing,
    Color(u32),
    Other,
}

fn fill_of(doc: &DocInfo, id: u16) -> FillV {
    let Some(bf) = border_fill(doc, id) else { return FillV::Nothing };
    match (bf.fill.fill_type, bf.fill.solid) {
        (FillType::None, _) | (FillType::Solid, None) => FillV::Nothing,
        // 상위 바이트가 있는 색은 '색 없음'(한컴 0xFFFFFFFF)이다.
        (FillType::Solid, Some(s)) if (0..=5).contains(&s.pattern_type) => FillV::Other,
        (FillType::Solid, Some(s)) if s.background_color >> 24 != 0 => FillV::Nothing,
        (FillType::Solid, Some(s)) => FillV::Color(s.background_color),
        _ => FillV::Other,
    }
}

/// 칸의 네 변(종류 0이면 굵기·색은 보지 않는다).
fn sides_of(doc: &DocInfo, id: u16) -> [Side; 4] {
    let Some(bf) = border_fill(doc, id) else { return [Side::NONE; 4] };
    bf.borders.map(|b| {
        let kind = b.line_type as u8;
        if kind == 0 {
            Side::NONE
        } else {
            Side { kind, width: b.width, color: b.color & 0x00ff_ffff }
        }
    })
}

/// 테두리 선 `L`: 표의 모든 칸 네 변에서 가장 많이 쓰인 선(종류 0 제외, 같으면 먼저 만난 것). 없으면 `Side::DEFAULT`.
pub(crate) fn common_line(doc: &DocInfo, table: &Table) -> Side {
    let mut seen: Vec<(Side, usize)> = Vec::new();
    for c in &table.cells {
        for s in sides_of(doc, c.border_fill_id) {
            if s.kind == 0 {
                continue;
            }
            match seen.iter_mut().find(|(x, _)| *x == s) {
                Some((_, n)) => *n += 1,
                None => seen.push((s, 1)),
            }
        }
    }
    let mut best: Option<(Side, usize)> = None;
    for (s, n) in seen {
        if best.is_none_or(|(_, m)| n > m) {
            best = Some((s, n));
        }
    }
    best.map_or(Side::DEFAULT, |(s, _)| s)
}

/// 범위와 겹치는 칸(줄 우선 모형 차례).
pub(super) fn overlapping<'a>(cells: &'a [GridCell], r: &'a CellRange) -> impl Iterator<Item = &'a GridCell> + 'a {
    cells.iter().filter(move |g| {
        let (r1, c1) = (g.row.saturating_add(g.row_span).saturating_sub(1), g.col.saturating_add(g.col_span).saturating_sub(1));
        g.row <= r.bottom && r.top <= r1 && g.col <= r.right && r.left <= c1
    })
}

/// 본문 표의 칸 속성을 바꾼 뒤 줄 높이를 다시 재게 한다. rhwp는 묶음 안에서 칸 속성을 바꾸면 그 문단을 '바뀜'으로 적지 않아,
/// 묶음이 끝나도 앞서 잰 줄 높이를 그대로 쓴다. 바꿀 것이 없는 테두리 번호 대입이 구역을 다시 짜기만 한다. 칸 안 표는 칸마다 이미 다시 짠다.
pub(super) fn remeasure(core: &mut DocumentCore, at: &TableAt) -> Result<(), EngineError> {
    if !at.in_body() {
        return Ok(());
    }
    core.apply_cell_border_fill_ids_native(at.section as usize, at.para as usize, at.control(), "{}")
        .map(drop)
        .map_err(rhwp_refused("줄 높이 다시 재기"))
}

/// 칸 하나에 rhwp 칸 속성 JSON을 입힌다. rhwp 자체 테두리 되돌리기 보관이 생기면 버린다.
pub(super) fn set_props(core: &mut DocumentCore, at: &TableAt, idx: usize, json: &str) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    let answer = if at.in_body() {
        core.set_cell_properties_native(s, p, at.control(), idx, json)
    } else {
        core.set_cell_properties_by_path_native(s, p, &at.path, idx, json)
    }
    .map_err(rhwp_refused("칸 속성"))?;
    let undo_id = serde_json::from_str::<serde_json::Value>(&answer)
        .ok()
        .and_then(|v| v.get("borderPaintUndoId").and_then(serde_json::Value::as_u64));
    if let Some(id) = undo_id.and_then(|id| u32::try_from(id).ok()) {
        core.discard_border_paint_undo_native(id);
    }
    Ok(())
}

/// 할 일이 없는 명령의 결과: `exec_one`이 기록하지 않는 빈 글 넣기로 답한다(문서·지도 그대로, 수정 번호 그대로).
pub(super) fn unchanged(table: &TableRef, grid: &super::grid::Grid, range: &CellRange) -> Applied {
    let caret = super::cell_start(table, grid, range.top, range.left);
    let none = Undo::Delete { from: caret.clone(), to: caret.clone() };
    Applied { forward: EditCmd::InsertText { at: caret.clone(), text: String::new() }, undo: none, caret }
}

/// `TableFill`: 범위 칸 배경을 `color`(None = 없애기)로.
pub(crate) fn exec_fill(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    table: &TableRef,
    range: &CellRange,
    color: Option<&str>,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let want = match color {
        Some(c) => FillV::Color(color_ref(c).ok_or_else(|| EngineError::new(ErrorCode::BadArgs, "색"))?),
        None => FillV::Nothing,
    };
    let at = resolve(core, table)?;
    let tbl = model(core, table)?;
    let doc = &core.document().doc_info;
    let todo: Vec<usize> = overlapping(&at.grid.cells, range)
        .filter(|g| tbl.cells.get(g.idx).is_some_and(|c| fill_of(doc, c.border_fill_id) != want))
        .map(|g| g.idx)
        .collect();
    if todo.is_empty() {
        return Ok((unchanged(table, &at.grid, range), None));
    }
    let json = match want {
        FillV::Color(c) => format!("{{\"fillType\":\"solid\",\"fillColor\":\"{}\"}}", css(c)),
        _ => "{\"fillType\":\"none\"}".to_owned(),
    };
    let op = |core: &mut DocumentCore, at: &TableAt| todo.iter().try_for_each(|&i| set_props(core, at, i, &json));
    let (top, left) = (range.top, range.left);
    let a = run(core, journal, cmd, table, op, |_| (top, left))?;
    Ok((a, Some(CellSel { table: table.clone(), range: *range })))
}

/// 칸 `g`가 가져야 할 네 변. 바꾸지 않는 변은 None.
fn wanted(kind: BorderKind, line: Side, g: &GridCell, r: &CellRange) -> [Option<Side>; 4] {
    match kind {
        BorderKind::All => [Some(line); 4],
        BorderKind::None => [Some(Side::NONE); 4],
        BorderKind::Outside => {
            let (r1, c1) = (g.row.saturating_add(g.row_span).saturating_sub(1), g.col.saturating_add(g.col_span).saturating_sub(1));
            let edge = [g.col <= r.left, c1 >= r.right, g.row <= r.top, r1 >= r.bottom];
            edge.map(|e| e.then_some(line))
        }
    }
}

/// 칸 하나의 테두리 JSON(지금 값과 다른 변만). 다를 것이 없으면 None.
fn border_json(doc: &DocInfo, tbl: &Table, g: &GridCell, want: &[Option<Side>; 4]) -> Option<String> {
    let now = sides_of(doc, tbl.cells.get(g.idx)?.border_fill_id);
    let parts: Vec<String> = (0..4)
        .filter_map(|i| want[i].filter(|w| *w != now[i]).map(|w| format!("\"{}\":{}", SIDE_KEYS[i], w.json())))
        .collect();
    (!parts.is_empty()).then(|| format!("{{{}}}", parts.join(",")))
}

/// `TableBorder`: 범위 칸 테두리를 `kind`대로.
pub(crate) fn exec_border(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    table: &TableRef,
    range: &CellRange,
    kind: BorderKind,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let at = resolve(core, table)?;
    let tbl = model(core, table)?;
    let doc = &core.document().doc_info;
    let line = common_line(doc, tbl);
    let cells: Vec<GridCell> = overlapping(&at.grid.cells, range).copied().collect();
    if !cells.iter().any(|g| border_json(doc, tbl, g, &wanted(kind, line, g, range)).is_some()) {
        return Ok((unchanged(table, &at.grid, range), None));
    }
    // 앞 칸을 칠하면 rhwp가 이웃 칸의 공유 변도 바꾸므로, 칸마다 지금 값을 다시 읽어 다른 변만 보낸다.
    let op = |core: &mut DocumentCore, at: &TableAt| {
        for g in &cells {
            let json = {
                let tbl = model(core, table)?;
                border_json(&core.document().doc_info, tbl, g, &wanted(kind, line, g, range))
            };
            if let Some(json) = json {
                set_props(core, at, g.idx, &json)?;
            }
        }
        Ok(())
    };
    let (top, left) = (range.top, range.left);
    let a = run(core, journal, cmd, table, op, |_| (top, left))?;
    Ok((a, Some(CellSel { table: table.clone(), range: *range })))
}

/// 배경·테두리 명령 하나.
pub(super) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    match cmd {
        EditCmd::TableFill { table, range, color } => exec_fill(core, journal, cmd, table, range, color.as_deref()),
        EditCmd::TableBorder { table, range, kind } => exec_border(core, journal, cmd, table, range, *kind),
        _ => Err(EngineError::bad_position()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_ref_is_bgr() {
        assert_eq!(color_ref("#fff2cc"), Some(0x00cc_f2ff));
        assert_eq!(css(0x00cc_f2ff), "#fff2cc");
        assert_eq!(color_ref("#ABCDEF").map(css).as_deref(), Some("#abcdef"));
    }

    #[test]
    fn side_json() {
        assert_eq!(Side::DEFAULT.json(), "{\"type\":1,\"width\":1,\"color\":\"#000000\"}");
    }
}
