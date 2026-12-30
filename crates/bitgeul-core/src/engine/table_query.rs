//! `doc_tables`: 쪽 위 표와 칸 네모(M3e T8, 계획서 Task 8). 화면은 보이는 쪽이 바뀔 때마다·편집할 때마다 묻는다.
//!
//! - 목록은 rhwp 쪽 개체 목록(`get_page_control_layout_native`)의 `table` 항목에서 만든다. 머리말·꼬리말·바탕쪽 표시가
//!   있거나, 자리 번호가 없거나, 칸 길이 표 칸으로 풀리지 않거나(글상자 안), 가리키는 컨트롤이 `Control::Table`이
//!   아니면 뺀다. 바깥 표가 안쪽 표보다 먼저 온다(rhwp 목록 차례).
//! - 칸은 목록 항목의 `row`·`col`로 모형 칸을 찾는다(항목의 `cellIdx`는 자식 차례라 모형 칸 번호와 다를 수 있다).
//!   모형에서 찾지 못한 칸은 뺀다. 쪽을 넘는 표는 쪽마다 그 쪽에 보이는 칸만 싣는다.
//! - `locked`: 보기 전용 문서는 모두 참. 아니면 실을 표가 하나라도 있을 때 병합 기준을 만들고(못 만들면 보기 전용으로
//!   바뀌고 모두 참) 표를 품은 최상위 문단이 통째로 열려 있는지(`Need::Whole`) 묻는다. 표 없는 쪽만 묻는 동안에는
//!   기준을 만들지 않는다.
//! - `over`: 그 표 위에 그려진 글상자의 네모(`DocEngine::covered`). 그림 목록의 것과 같다.
//! - 단위: 자리·크기는 쪽 px, 안 여백·칸 너비는 HU를 `HU_PER_PX`(75)로 나눈다.

use std::collections::HashMap;

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;
use serde_json::Value;

use super::caret::table_of;
use super::error::EngineError;
use super::picture::anchor_of;
use super::place;
use super::table::grid::grid_of;
use super::table::{look, paint::overlapping};
use super::{zone, zone_edit, DocEngine};
use crate::ai::{ParaRef, ParaText};
use crate::preserve::PreserveBase;
use crate::protocol::{
    CellSel, CellStep, DocTables, ErrorCode, PageTables, TableCellBox, TableItem, TableRef, TextPos, HU_PER_PX,
};
use crate::redraw;

/// 쪽 하나에 싣는 표 수의 상한.
pub const TABLES_PER_PAGE_MAX: usize = 200;

fn num(v: &Value, k: &str) -> Option<u32> {
    v.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
}

fn num16(v: &Value, k: &str) -> Option<u16> {
    v.get(k).and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok())
}

fn float(v: &Value, k: &str) -> Option<f32> {
    v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x as f32)
}

/// 쪽 개체 목록 항목의 표 자리. 표 항목이 아니거나 목록에 넣지 않는 자리면 None(칸 길이 표 칸으로 풀리는지는 모형으로
/// 따로 본다).
fn table_ref_of(c: &Value) -> Option<TableRef> {
    if c.get("type")?.as_str()? != "table" || c.get("headerFooter").is_some() {
        return None;
    }
    let section = num(c, "secIdx")?;
    let control = num(c, "controlIdx")?;
    match c.get("cellPath").and_then(Value::as_array) {
        None => Some(TableRef { section, para: num(c, "paraIdx")?, cell: Vec::new(), control }),
        Some(path) => {
            let cell = path
                .iter()
                .map(|e| Some(CellStep { control: num(e, "controlIndex")?, cell: num(e, "cellIndex")?, para: num(e, "cellParaIndex")? }))
                .collect::<Option<Vec<_>>>()?;
            if cell.is_empty() {
                return None;
            }
            Some(TableRef { section, para: num(c, "parentParaIdx")?, cell, control })
        }
    }
}

/// 글상자에 든 표의 자리. rhwp는 이런 표에 칸 길을 적지 않고 본문의 문단과 표 번호만 적어 다른 표와 헷갈린다. 온전한 길은 `stableIndex`
/// (구역, 문단, 컨트롤 뒤에 칸·문단·컨트롤이 되풀이된다)에 있다. 길이 글상자를 지나고 거기에 표가 있을 때만 준다.
fn boxed_table(core: &DocumentCore, c: &Value) -> Option<TableRef> {
    let all: Vec<u32> = c.get("stableIndex")?.as_array()?.iter().map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok())).collect::<Option<_>>()?;
    let [section, para, first, rest @ ..] = &all[..] else { return None };
    let (mut control, mut cell) = (*first, Vec::new());
    for [c, para, next] in rest.as_chunks::<3>().0 {
        cell.push(CellStep { control, cell: *c, para: *para });
        control = *next;
    }
    let at = TableRef { section: *section, para: *para, cell, control };
    let host = TextPos { section: at.section, para: at.para, offset: 0, cell: at.cell.clone() };
    (zone::box_steps(core, &host).is_some() && resolve_table(core, &at).is_some()).then_some(at)
}

/// 쪽 개체 목록의 항목이 가리키는 표. 글상자 안의 것도 안다.
fn table_on(core: &DocumentCore, c: &Value) -> Option<TableRef> {
    let flat = table_ref_of(c)?;
    Some(boxed_table(core, c).unwrap_or(flat))
}

/// `r`이 가리키는 표. 문단·칸·컨트롤이 없거나 `Control::Table`이 아니면 None.
fn resolve_table<'a>(core: &'a DocumentCore, r: &TableRef) -> Option<&'a Table> {
    let p = zone_edit::walk(core, r.section, r.para, &r.cell)?;
    match p.controls.get(r.control as usize) {
        Some(Control::Table(t)) => Some(t),
        _ => None,
    }
}

impl DocEngine {
    /// AI 문맥: 고른 칸들의 문단 가운데 글이 있는 것(칸 차례). 합친 칸은 조금만 걸쳐도 넣고, 칸 안에 든 표의 글도 넣는다. 범위가
    /// 뒤집혔으면 `BAD_ARGS`, 없는 표나 칸이면 `BAD_POSITION`. 잠긴 문단인지는 채우지 않는다(`session::ai_prep`).
    pub fn ai_cells(&self, sel: &CellSel) -> Result<Vec<ParaText>, EngineError> {
        let CellSel { table: at, range } = sel;
        if range.top > range.bottom || range.left > range.right {
            return Err(EngineError::new(ErrorCode::BadArgs, "칸 범위 순서"));
        }
        let table = resolve_table(&self.core, at).ok_or_else(EngineError::bad_position)?;
        let grid = grid_of(table);
        if range.bottom >= grid.rows || range.right >= grid.cols {
            return Err(EngineError::bad_position());
        }
        let host = ParaRef { section: at.section, para: at.para, cell: at.cell.clone() };
        let mut out = Vec::new();
        for g in overlapping(&grid.cells, range) {
            texts_in(&table.cells[g.idx].paragraphs, &host, (at.control, g.idx as u32), &mut out);
        }
        Ok(out)
    }
}

/// 칸 하나의 글이 있는 문단과, 그 안에 든 표의 것(문서 차례).
fn texts_in(paras: &[Paragraph], host: &ParaRef, (control, cell): (u32, u32), out: &mut Vec<ParaText>) {
    for (para, p) in (0u32..).zip(paras) {
        let mut at = host.clone();
        at.cell.push(CellStep { control, cell, para });
        if !p.text.chars().all(char::is_whitespace) {
            out.push(ParaText { at: at.clone(), text: p.text.clone(), locked: false });
        }
        for (control, c) in (0u32..).zip(&p.controls) {
            let Control::Table(t) = c else { continue };
            for (cell, c) in (0u32..).zip(&t.cells) {
                texts_in(&c.paragraphs, &at, (control, cell), out);
            }
        }
    }
}

/// 표 `at`가 놓일 자리 너비(px). 본문은 그 쪽의 단 너비, 칸 안은 품은 칸의 너비 − 안 여백(`place`, M3e T5).
fn place_width(core: &DocumentCore, at: &TableRef, page: u32) -> Option<f32> {
    let hu = if at.cell.is_empty() {
        place::column_width_hu(core, page)?
    } else {
        let host = TextPos { section: at.section, para: at.para, offset: 0, cell: at.cell.clone() };
        place::place_width(core, &host).ok()?
    };
    Some(hu as f32 / HU_PER_PX as f32)
}

/// 표 `at`와 그것을 품은 표가 모두 쪽에서 나뉘는가(품은 표가 안 나뉘면 안쪽 표도 안 나뉜다).
fn splits(core: &DocumentCore, at: &TableRef) -> bool {
    let outer = (0..at.cell.len()).map(|n| TableRef { cell: at.cell[..n].to_vec(), control: at.cell[n].control, ..at.clone() });
    outer.chain([at.clone()]).all(|r| resolve_table(core, &r).is_some_and(look::splits))
}

/// 표 `at`의 칸마다 지금 그려진 높이(px, 열쇠는 칸의 줄·칸 번호). 쪽이나 단에서 나뉜 표는 조각마다의 높이를 더하고,
/// 다음 조각에 되풀이된 제목 줄은 세지 않는다. 앞 조각이 제목 줄에서 끝났으면 이 조각의 그 줄은 이어진 몫일 수도 있으므로, 다음 줄이 함께
/// 있고 높이까지 같을 때만 되풀이로 본다. 표가 그려진 쪽을 못 찾으면 비어 있다.
pub(crate) fn drawn_cells(core: &mut DocumentCore, at: &TableRef) -> HashMap<(u16, u16), f32> {
    let mut cells: HashMap<(u16, u16), f32> = HashMap::new();
    let Some(table) = resolve_table(core, at) else { return cells };
    let titles = look::title_rows(table);
    let first = core.get_page_of_position_native(at.section as usize, at.para as usize).ok();
    let first = first.and_then(|j| serde_json::from_str::<Value>(&j).ok()).and_then(|v| num(&v, "page"));
    let mut seen = false;
    let (mut last, mut shown) = (None, HashMap::new());
    for page in first.unwrap_or(u32::MAX)..core.page_count() {
        redraw::settle(core);
        let layout = core.get_page_control_layout_native(page).ok().and_then(|j| serde_json::from_str::<Value>(&j).ok());
        let controls = layout.as_ref().and_then(|v| v.get("controls")).and_then(Value::as_array);
        let before = seen;
        for part in controls.into_iter().flatten().filter(|c| table_on(core, c).as_ref() == Some(at)) {
            let list = part.get("cells").and_then(Value::as_array).into_iter().flatten();
            let here: HashMap<(u16, u16), f32> =
                list.filter_map(|c| Some(((num16(c, "row")?, num16(c, "col")?), float(c, "h")?))).collect();
            let end = here.keys().map(|(row, _)| *row).max();
            let same = |row| here.iter().filter(|(at, _)| at.0 == row).all(|(at, h)| shown.get(at).is_some_and(|s: &f32| (s - h).abs() < 0.5));
            let repeated = |row| row < titles && (last > Some(row) || (last == Some(row) && end > last && same(row)));
            for (at, h) in &here {
                if !repeated(at.0) {
                    *cells.entry(*at).or_insert(0.0) += h;
                }
            }
            (last, shown, seen) = (last.max(end), here, true);
        }
        if before && controls.into_iter().flatten().all(|c| table_on(core, c).as_ref() != Some(at)) {
            break;
        }
    }
    cells
}

/// 표가 한 덩이로 그려졌으면 그 네모 `[x, y, w, h]`(쪽 px). 쪽이나 단에서 나뉘었거나 못 찾으면 `None`.
pub(crate) fn drawn_box(core: &mut DocumentCore, at: &TableRef) -> Option<[f32; 4]> {
    let (first, last) = place::page_range(core, at.section, at.para);
    let mut found = None;
    for page in first..=(last + 1).min(core.page_count().saturating_sub(1)) {
        redraw::settle(core);
        let layout: Value = serde_json::from_str(&core.get_page_control_layout_native(page).ok()?).ok()?;
        for part in layout.get("controls")?.as_array()?.iter().filter(|c| table_on(core, c).as_ref() == Some(at)) {
            let rect = [float(part, "x")?, float(part, "y")?, float(part, "w")?, float(part, "h")?];
            if found.replace(rect).is_some() {
                return None;
            }
        }
    }
    found
}

/// 칸 하나의 항목. 모형 칸을 못 찾으면 None.
fn cell_box(c: &Value, at: &TableRef, table: &Table, by_pos: &HashMap<(u16, u16), usize>) -> Option<TableCellBox> {
    let (row, col) = (num16(c, "row")?, num16(c, "col")?);
    let idx = *by_pos.get(&(row, col))?;
    let model = table.cells.get(idx)?;
    let (x, y, w, h) = (float(c, "x")?, float(c, "y")?, float(c, "w")?, float(c, "h")?);
    let mut path = at.cell.clone();
    path.push(CellStep { control: at.control, cell: u32::try_from(idx).ok()?, para: 0 });
    let start = TextPos { section: at.section, para: at.para, offset: 0, cell: path.clone() };
    let last_para = model.paragraphs.len().checked_sub(1)?;
    path.last_mut()?.para = u32::try_from(last_para).ok()?;
    let end_offset = model.paragraphs.get(last_para)?.text.chars().count();
    let end = TextPos { section: at.section, para: at.para, offset: u32::try_from(end_offset).ok()?, cell: path };
    let min_w = super::table::grid::min_width(table, model) as f32 / HU_PER_PX as f32;
    Some(TableCellBox {
        row,
        col,
        row_span: num16(c, "rowSpan").unwrap_or(1),
        col_span: num16(c, "colSpan").unwrap_or(1),
        x,
        y,
        w,
        h,
        min_w,
        align: look::align_of(model),
        start,
        end,
    })
}

/// 쪽 `page`의 표 목록. `layout`은 그 쪽의 개체 목록이다. `locked`는 모두 참으로 채운다(부른 쪽이 기준을 만든 뒤 고친다).
fn page_items(core: &DocumentCore, page: u32, layout: &str) -> Vec<TableItem> {
    let mut out = Vec::new();
    let Ok(v) = serde_json::from_str::<Value>(layout) else { return out };
    let Some(controls) = v.get("controls").and_then(Value::as_array) else { return out };
    for c in controls {
        if out.len() >= TABLES_PER_PAGE_MAX {
            break;
        }
        let Some(at) = table_on(core, c) else { continue };
        let Some(table) = resolve_table(core, &at) else { continue };
        let (Some(x), Some(y), Some(w), Some(h)) = (float(c, "x"), float(c, "y"), float(c, "w"), float(c, "h")) else { continue };
        let by_pos: HashMap<(u16, u16), usize> = table.cells.iter().enumerate().map(|(i, m)| ((m.row, m.col), i)).collect();
        let cells: Vec<TableCellBox> = c
            .get("cells")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|cc| cell_box(cc, &at, table, &by_pos)).collect())
            .unwrap_or_default();
        let anchor = anchor_of(core, &at);
        let place_w = place_width(core, &at, page).unwrap_or(w);
        let depth = u8::try_from(at.cell.len()).unwrap_or(u8::MAX);
        let splits = splits(core, &at);
        let placement = super::table::seat::placement_of(table);
        out.push(TableItem {
            in_box: zone::box_steps(core, &anchor).is_some(),
            at,
            anchor,
            page,
            x,
            y,
            w,
            h,
            rows: table.row_count,
            cols: table.col_count,
            depth,
            place_w,
            locked: true,
            title_rows: look::title_rows(table),
            splits,
            placement,
            caption: super::caption::info_of(table.caption.as_ref()),
            cells,
            over: Vec::new(),
        });
    }
    out
}

impl DocEngine {
    /// `pages`(0~8개)의 쪽 표 목록. 쪽 밖은 빈 목록, 같은 쪽을 거듭 주면 한 번만 싣는다. 결과의 `doc_id`는 비워 둔다.
    pub fn tables(&mut self, pages: &[u32]) -> Result<DocTables, EngineError> {
        let mut seen: Vec<u32> = Vec::new();
        let mut result = Vec::new();
        self.read_kept_layout(pages);
        for &page in pages {
            if seen.contains(&page) {
                continue;
            }
            seen.push(page);
            let layout = self.page_layout(page);
            let mut tables = layout.map_or_else(Vec::new, |l| page_items(&self.core, page, &l));
            for under in if tables.is_empty() { Vec::new() } else { self.covered(page, table_of) } {
                if let Some(item) = tables.iter_mut().find(|i| under.is(&i.at, i.x, i.y)) {
                    item.over = under.over;
                }
            }
            result.push(PageTables { page, tables });
        }
        // 잠금: 보기 전용이면 모두 참 그대로. 고칠 수 있고 표가 하나라도 있을 때만 기준을 만든다(표 없는 쪽만 보는
        // 동안에는 기준을 만들지 않는다). 기준을 못 만들면 이 문서는 보기 전용으로 바뀌고 모두 잠김이다.
        if self.editability.editable && result.iter().any(|p| !p.tables.is_empty()) {
            if let Ok(base) = self.ensure_base() {
                let base: &PreserveBase = &base;
                for item in result.iter_mut().flat_map(|p| p.tables.iter_mut()) {
                    item.locked = self.picture_locked(base, &item.at);
                }
            }
        }
        Ok(DocTables { doc_id: String::new(), revision: self.revision, pages: result })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn table_ref_of_filters_items() {
        let body = json!({"type":"table","secIdx":0,"paraIdx":3,"controlIdx":1});
        assert_eq!(table_ref_of(&body), Some(TableRef { section: 0, para: 3, cell: vec![], control: 1 }));
        // 머리말·꼬리말 표시, 다른 종류, 자리 번호 없음, 빈 칸 길은 뺀다.
        let hf = json!({"type":"table","secIdx":0,"paraIdx":0,"controlIdx":0,"headerFooter":{"kind":"header","outerParaIdx":0,"outerControlIdx":0}});
        assert_eq!(table_ref_of(&hf), None);
        assert_eq!(table_ref_of(&json!({"type":"image","secIdx":0,"paraIdx":0,"controlIdx":0})), None);
        assert_eq!(table_ref_of(&json!({"type":"table","secIdx":0})), None);
        assert_eq!(table_ref_of(&json!({"type":"table","secIdx":0,"controlIdx":0,"parentParaIdx":1,"cellPath":[]})), None);
        let nested = json!({"type":"table","secIdx":0,"controlIdx":2,"parentParaIdx":6,
            "cellPath":[{"controlIndex":0,"cellIndex":1,"cellParaIndex":0}]});
        let r = table_ref_of(&nested).unwrap();
        assert_eq!((r.para, r.control, r.cell.len()), (6, 2, 1));
    }

    /// 보기 전용 문서는 표가 모두 잠김이고, 병합 기준을 만들지 않는다.
    #[cfg(feature = "testkit")]
    #[test]
    fn view_only_marks_every_table_locked() {
        use crate::protocol::{Editability, NotEditableReason};
        use crate::testkit::{edit_fixture, EditFixture};
        let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).unwrap();
        e.editability = Editability { editable: false, reason: Some(NotEditableReason::NotPreservable) };
        let r = e.tables(&[0]).unwrap();
        assert_eq!(r.pages[0].tables.len(), 2);
        assert!(r.pages[0].tables.iter().all(|t| t.locked));
    }

    /// 배치 안에서는 수정 번호가 오르지 않은 채 문서가 바뀐다. 그 앞이나 그때 읽은 목록을 뒤에 다시 쓰지 않는다. 배치 밖에서 바뀐 뒤에도 같다.
    #[cfg(feature = "testkit")]
    #[test]
    fn a_list_is_not_kept_past_a_change() {
        let mut e = DocEngine::open(&crate::testkit::zone_fixture(true)).unwrap();
        assert!(e.copies_tables(), "베끼는 표가 있는 문서에서만 기억한다");
        let list = |e: &mut DocEngine| format!("{:?}", e.tables(&[0]).unwrap().pages);
        // 칸 하나를 세 줄 늘려 표가 커지게 한다.
        let split = |e: &mut DocEngine| {
            for _ in 0..3 {
                e.core.split_paragraph_in_cell_by_path(0, 1, &[(0, 1, 0)], 1, None).unwrap();
            }
        };
        let mut last = list(&mut e);
        for batch in [true, false] {
            if batch {
                e.begin_batch().unwrap();
                split(&mut e);
                list(&mut e);
                split(&mut e);
                e.end_batch().unwrap();
            } else {
                split(&mut e);
                e.after_change();
            }
            let after = list(&mut e);
            e.trim_caches();
            e.kept.clear();
            assert_eq!(after, list(&mut e), "배치 {batch}");
            assert_ne!(last, after, "배치 {batch}");
            last = after;
        }
    }
}
