//! 칸 배경·테두리(M3e T6). 범위와 겹치는 칸마다 rhwp `set_cell_properties_native`(칸 안 표는
//! `set_cell_properties_by_path_native`)로 바꾼다.
//!
//! - 배경: `{"fillType":"solid","fillColor":"#rrggbb"}`, 없애기는 `{"fillType":"none"}`. 이미 같은 값인 칸은 건너뛴다.
//! - 테두리 선 `L`: 명령이 정한 종류·굵기·색(`BorderLine`)이고, 정하지 않은 것은 `common_line`에서 온다: 그 표의 모든 칸 네 변에서 가장 많이 쓰인 (종류, 굵기, 색)(종류 0 제외, 같으면 먼저
//!   만난 것). 없으면 실선 0.12mm 검정(굵기 번호 1, rhwp `css_border_width_to_hwp`의 표: 0 = 0.1mm, 1 = 0.12mm).
//!   `All`은 네 변을 `L`로, `Outside`는 범위 가장자리에 놓인 변만 `L`로, `None`은 네 변을 선 없음으로 한다.
//!   지금 값과 다른 변만 보낸다. rhwp는 보낸 변을 함께 쓰는 이웃 칸의 테두리 id도 바꾼다(table_ops.rs:1814-1842).
//!   맞닿은 두 변은 굵은 쪽이 보이므로, 제 변은 이미 맞아도 이웃의 변이 다르면 그 변도 보낸다.
//! - 바꿀 칸이 하나도 없으면 할 일이 없다(기록 없음, 수정 번호 그대로).
//! - rhwp 자체 테두리 되돌리기 보관(`borderPaintUndoId`)은 쓰지 않는다. `capture_inverse = false` 길
//!   (`set_cell_properties_at_path_native`)은 `pub(crate)`이라 부를 수 없어서, 응답에 id가 오면
//!   `discard_border_paint_undo_native`로 바로 버린다. 되돌리기는 `Guard`의 조각·사본이 한다(정의가 늘면 사본).

use rhwp::model::document::DocInfo;
use rhwp::model::style::{BorderFill, BorderLineType, FillType};
use rhwp::model::table::Table;
use rhwp::DocumentCore;

use super::edges::{Edges, Lines, Sides};
use super::grid::GridCell;
use super::{bad_args, color_ok, model, model_mut, resolve, rhwp_refused, run, TableAt};
use crate::engine::edit::{Applied, Undo};
use crate::engine::error::EngineError;
use crate::engine::journal::EditJournal;
use crate::protocol::{
    BorderKind, BorderLine, CellRange, CellSel, EditCmd, ErrorCode, LineStyle, TableRef, BORDER_WIDTHS,
};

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

pub(in crate::engine) fn css(c: u32) -> String {
    format!("#{:02x}{:02x}{:02x}", c & 0xff, (c >> 8) & 0xff, (c >> 16) & 0xff)
}

/// `#rrggbb` → 0xBBGGRR(`precheck`가 모양을 보았다).
pub(in crate::engine) fn color_ref(hex: &str) -> Option<u32> {
    let v = u32::from_str_radix(hex.get(1..7)?, 16).ok()?;
    Some(((v >> 16) & 0xff) | (v & 0xff00) | ((v & 0xff) << 16))
}

/// 화면이 고르는 선의 종류와 그 번호(표의 테두리와 글상자의 선이 같다).
const STYLES: [(LineStyle, u8); 8] = [
    (LineStyle::Solid, 1),
    (LineStyle::Dash, 2),
    (LineStyle::Dot, 3),
    (LineStyle::DashDot, 4),
    (LineStyle::DashDotDot, 5),
    (LineStyle::LongDash, 6),
    (LineStyle::Double, 8),
    (LineStyle::Triple, 11),
];

pub(in crate::engine) fn style_code(style: LineStyle) -> u8 {
    STYLES.iter().find(|x| x.0 == style).map_or(1, |x| x.1)
}

pub(in crate::engine) fn style_of(code: u8) -> Option<LineStyle> {
    STYLES.iter().find(|x| x.1 == code).map(|x| x.0)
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

fn line_type(kind: u8) -> BorderLineType {
    use BorderLineType::*;
    const ALL: [BorderLineType; 18] = [
        None, Solid, Dash, Dot, DashDot, DashDotDot, LongDash, Circle, Double, ThinThickDouble, ThickThinDouble, ThinThickThinTriple, Wave,
        DoubleWave, Thick3D, Thick3DReverse, Thin3D, Thin3DReverse,
    ];
    ALL.get(usize::from(kind)).copied().unwrap_or(None)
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
pub(in crate::engine) fn overlapping<'a>(cells: &'a [GridCell], r: &'a CellRange) -> impl Iterator<Item = &'a GridCell> + 'a {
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
        return Ok((unchanged(table, &at.grid, range), Some(CellSel { table: table.clone(), range: *range })));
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

pub(super) fn check_line(line: &BorderLine) -> Result<(), EngineError> {
    if line.width.is_some_and(|w| w >= BORDER_WIDTHS) || line.color.as_deref().is_some_and(|c| !color_ok(c)) {
        return Err(bad_args("테두리 굵기나 색"));
    }
    Ok(())
}

/// 그을 선: `line`이 정한 값, 정하지 않은 값은 `base`.
fn line_of(line: Option<&BorderLine>, base: Side) -> Side {
    let Some(l) = line else { return base };
    let kind = l.style.map_or(base.kind, style_code);
    Side {
        kind,
        width: l.width.unwrap_or(base.width),
        color: l.color.as_deref().and_then(color_ref).unwrap_or(base.color),
    }
}

/// 칸 `g`의 변 `i`와 맞닿은 이웃 칸과 그 칸에서의 변 번호(rhwp가 함께 바꾸는 칸과 같다).
pub(super) fn touching<'a>(cells: &'a [GridCell], g: &'a GridCell, i: usize) -> impl Iterator<Item = (usize, usize)> + 'a {
    let end = |at: u16, span: u16| at.saturating_add(span);
    let meet = move |a: u16, an: u16, b: u16, bn: u16| a < end(b, bn) && b < end(a, an);
    let hit = move |o: &GridCell| match i {
        0 => end(o.col, o.col_span) == g.col && meet(o.row, o.row_span, g.row, g.row_span),
        1 => o.col == end(g.col, g.col_span) && meet(o.row, o.row_span, g.row, g.row_span),
        2 => end(o.row, o.row_span) == g.row && meet(o.col, o.col_span, g.col, g.col_span),
        _ => o.row == end(g.row, g.row_span) && meet(o.col, o.col_span, g.col, g.col_span),
    };
    cells.iter().filter(move |o| o.idx != g.idx && hit(o)).map(move |o| (o.idx, [1, 0, 3, 2][i]))
}

/// 칸 하나의 테두리 JSON(지금 값과 다르거나, 풀이가 같은 선으로 맞추라는 이웃의 변과 다른 변만). 다를 것이 없으면 None.
fn border_json(doc: &DocInfo, tbl: &Table, cells: &[GridCell], g: &GridCell, want: &[Option<Side>; 4], plan: &Lines) -> Option<String> {
    let now = sides_of(doc, tbl.cells.get(g.idx)?.border_fill_id);
    let send: [Option<&Side>; 4] = std::array::from_fn(|i| {
        want[i].as_ref().filter(|w| {
            // 테두리 번호가 없는 이웃은 rhwp가 건드리지 않는다.
            let id = |n: usize| tbl.cells.get(n).map_or(0, |c| c.border_fill_id);
            **w != now[i] || touching(cells, g, i).any(|(n, j)| id(n) != 0 && plan.cells[n][j] == **w && sides_of(doc, id(n))[j] != **w)
        })
    });
    if send.iter().all(Option::is_none) {
        return None;
    }
    let parts: String = send.iter().zip(SIDE_KEYS).filter_map(|(s, k)| s.map(|s| format!("\"{k}\":{},", s.json()))).collect();
    // 네 변을 다 보내면 rhwp는 값이 바뀐 변만 이웃에 옮긴다. 보낸 변을 모두 옮기라고 따로 적는다.
    Some(format!("{{{parts}\"borderPaintSides\":{:?}}}", send.map(|s| s.is_some())))
}

/// 표의 칸과 셀 영역이 지금 긋는 변.
pub(super) fn lines_of(doc: &DocInfo, tbl: &Table) -> Lines {
    Lines {
        cells: tbl.cells.iter().map(|c| sides_of(doc, c.border_fill_id)).collect(),
        zones: tbl.zones.iter().map(|z| sides_of(doc, z.border_fill_id)).collect(),
    }
}

/// `base` 정의에서 네 변만 `sides`로 바꾼 테두리 번호. 같은 정의가 있으면 그것을, 없으면 뒤에 덧붙여 쓴다.
fn fill_with(doc: &mut DocInfo, base: u16, sides: &Sides) -> Result<u16, EngineError> {
    let mut fill = border_fill(doc, base).cloned().unwrap_or_default();
    fill.raw_data = None;
    for (b, s) in fill.borders.iter_mut().zip(sides) {
        *b = rhwp::model::style::BorderLine { line_type: line_type(s.kind), width: s.width, color: s.color };
    }
    let same = |f: &BorderFill| BorderFill { raw_data: None, ..f.clone() } == fill;
    if let Some(i) = doc.border_fills.iter().position(same) {
        return Ok(i as u16 + 1);
    }
    let id = u16::try_from(doc.border_fills.len() + 1).map_err(|_| bad_args("테두리 정의가 너무 많음"))?;
    doc.border_fills.push(fill);
    doc.raw_stream_dirty = true;
    Ok(id)
}

/// rhwp가 옮긴 뒤에도 풀이와 다른 변을 바로 적는다: 이웃한 합친 칸의 변, 고르지 않은 칸이 넘겨받는 선, 셀 영역의 변.
/// `old`는 고치기 전의 테두리 번호(칸, 영역)다.
pub(super) fn settle_lines(core: &mut DocumentCore, at: &TableAt, table: &TableRef, plan: &Lines, was: &Lines, old: &(Vec<u16>, Vec<u16>)) -> Result<(), EngineError> {
    let now = lines_of(&core.document().doc_info, model(core, table)?);
    let differ = |now: &[Sides], plan: &[Sides]| -> Vec<usize> { (0..plan.len()).filter(|i| now[*i] != plan[*i]).collect() };
    let (cells, zones) = (differ(&now.cells, &plan.cells), differ(&now.zones, &plan.zones));
    if cells.is_empty() && zones.is_empty() {
        return Ok(());
    }
    let doc = &mut core.document_mut().doc_info;
    let mut id = |i: usize, plan: &[Sides], was: &[Sides], old: &[u16]| if plan[i] == was[i] { Ok(old[i]) } else { fill_with(doc, old[i], &plan[i]) };
    let cells = cells.into_iter().map(|i| Ok((i, id(i, &plan.cells, &was.cells, &old.0)?))).collect::<Result<Vec<_>, EngineError>>()?;
    let zones = zones.into_iter().map(|i| Ok((i, id(i, &plan.zones, &was.zones, &old.1)?))).collect::<Result<Vec<_>, EngineError>>()?;
    let tbl = model_mut(core, table)?;
    cells.into_iter().for_each(|(i, id)| tbl.cells[i].border_fill_id = id);
    zones.into_iter().for_each(|(i, id)| tbl.zones[i].border_fill_id = id);
    // 바깥 표의 빈 번호 대입은 선 모양을 다시 읽고 구역을 다시 짜기만 한다.
    let outer = at.path.first().map_or(0, |s| s.0);
    core.apply_cell_border_fill_ids_native(at.section as usize, at.para as usize, outer, "{}").map(drop).map_err(rhwp_refused("테두리"))
}

/// `TableBorder`: 범위 칸 테두리를 `kind`대로. 고르지 않은 자리의 선은 그대로 보인다.
pub(crate) fn exec_border(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    table: &TableRef,
    range: &CellRange,
    kind: BorderKind,
    line: Option<&BorderLine>,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let at = resolve(core, table)?;
    let tbl = model(core, table)?;
    let doc = &core.document().doc_info;
    let line = line_of(line, common_line(doc, tbl));
    let all = &at.grid.cells;
    let cells: Vec<GridCell> = overlapping(all, range).copied().collect();
    let was = lines_of(doc, tbl);
    let want: Vec<(usize, usize, Side)> = cells
        .iter()
        .flat_map(|g| wanted(kind, line, g, range).into_iter().enumerate().filter_map(|(i, s)| s.map(|s| (g.idx, i, s))))
        .collect();
    let plan = Edges::new(tbl, all).plan(&was, &want).ok_or_else(|| bad_args("고르지 않은 칸의 선이 바뀌는 테두리"))?;
    if plan == was {
        return Ok((unchanged(table, &at.grid, range), Some(CellSel { table: table.clone(), range: *range })));
    }
    let old = (tbl.cells.iter().map(|c| c.border_fill_id).collect(), tbl.zones.iter().map(|z| z.border_fill_id).collect());
    // 앞 칸을 칠하면 rhwp가 이웃 칸의 공유 변도 바꾸므로, 칸마다 지금 값을 다시 읽어 다른 변만 보낸다.
    let op = |core: &mut DocumentCore, at: &TableAt| {
        for g in &cells {
            let json = {
                let tbl = model(core, table)?;
                border_json(&core.document().doc_info, tbl, &at.grid.cells, g, &wanted(kind, line, g, range), &plan)
            };
            if let Some(json) = json {
                set_props(core, at, g.idx, &json)?;
            }
        }
        settle_lines(core, at, table, &plan, &was, &old)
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
        EditCmd::TableBorder { table, range, kind, line } => {
            exec_border(core, journal, cmd, table, range, *kind, line.as_ref())
        }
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
