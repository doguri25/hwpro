//! 블록으로 짓는 표(ODT). `build.rs`가 표 블록 자리에 빈 문단을 두면, 그 문단을 표만 든 문단으로 바꾸고 칸 글을 넣는다.
//!
//! 표는 rhwp 새 표 명령으로 짓는다(테두리·안 여백은 새 표의 기본값). 받은 문서의 열 너비는 본문 너비 안에서 지키고(`fit`), 합친 칸은
//! 모형에서 합친다. 칸 문단은 원문의 블록마다 하나이고 모양은 늘 본문이다: 칸 안에서는 종류(제목)를 바꿀 수 없으므로 제목도 본문으로
//! 보인다. 긴 표는 줄 가운데서도 다음 쪽으로 이어진다.

use rhwp::document_core::{TableColumnWidths, TableCreationOptions};
use rhwp::model::control::Control;
use rhwp::model::table::{Table, VerticalAlign};
use rhwp::DocumentCore;

use super::build::{clean_text, fail, BuildBlock};
use super::looks::{CellLook, Dress};
use super::{md_table, DocEngine};
use crate::markdown::{Align, Mark};
use crate::protocol::{ErrorCode, CELL_MIN_TEXT_HU, NEW_TABLE_SIDE_GAP_HU};

/// 표의 칸 하나: [줄, 열, 줄 합침, 열 합침]과 원본 칸(새 칸이면 None).
pub(crate) type GridSpot = ([u16; 4], Option<u32>);

/// 지을 표. 칸은 줄 차례(줄 안에서는 열 차례)이고, 합친 칸이 덮은 자리는 없다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildTable {
    pub rows: u16,
    pub cols: u16,
    /// 열 너비(HU). 비었으면 고르게 나눈다.
    pub widths: Vec<u32>,
    pub cells: Vec<BuildCell>,
    /// 마크다운 표: 첫 줄이 머리이고(바탕을 칠한다, `md_table.rs`) 칸마다 글자 표시와 가로 자리가 있다.
    pub marked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildCell {
    pub row: u16,
    pub col: u16,
    pub row_span: u16,
    pub col_span: u16,
    /// 칸 문단들. 비었으면 빈 문단 하나가 된다. 표 블록은 올 수 없다.
    pub paras: Vec<BuildBlock>,
    /// 마크다운 칸의 글자 표시 구간. 문단은 하나다.
    pub runs: Vec<(u32, Mark)>,
    pub align: Align,
}

/// 새 표 칸의 왼쪽·오른쪽 안 여백과 글자가 들어갈 폭.
const MIN_COL_HU: u32 = 1_020 + CELL_MIN_TEXT_HU;

/// 열 너비를 놓일 너비 `room`에 맞춘다: 들어가면 그대로, 넘치거나 너무 좁은 열이 있으면 가장 좁은 너비를 뺀 나머지를 비율대로 나눈다.
fn fit(widths: &[u32], cols: u16, room: u32) -> Vec<u32> {
    let n = u32::from(cols.max(1));
    let total: u64 = widths.iter().map(|w| u64::from(*w)).sum();
    if widths.len() != usize::from(cols) || total == 0 || n * MIN_COL_HU > room {
        let mut even = vec![room / n; n as usize];
        even[0] += room % n;
        return even;
    }
    if total <= u64::from(room) && widths.iter().all(|w| *w >= MIN_COL_HU) {
        return widths.to_vec();
    }
    let spare = u64::from(room - n * MIN_COL_HU);
    widths.iter().map(|w| MIN_COL_HU + (spare * u64::from(*w) / total) as u32).collect()
}

/// 문단의 첫 표와 그 컨트롤 번호(구역 첫 문단에는 구역·단 정의가 앞에 있다).
fn table_of(core: &DocumentCore, para: usize) -> Option<(usize, &Table)> {
    let p = core.document().sections.first()?.paragraphs.get(para)?;
    p.controls.iter().enumerate().find_map(|(i, c)| match c {
        Control::Table(t) => Some((i, &**t)),
        _ => None,
    })
}

/// 빈 문단 `para`를 표로 바꾼다. 문단 수는 그대로다.
pub(super) fn place(core: &mut DocumentCore, para: usize, t: &BuildTable, looks: Option<(&mut Dress, &[CellLook])>) -> Result<(), ErrorCode> {
    let page = &core.document().sections[0].section_def.page_def;
    let room = page.width.saturating_sub(page.margin_left + page.margin_right + NEW_TABLE_SIDE_GAP_HU);
    let widths = fit(&t.widths, t.cols, room);
    let options = TableCreationOptions {
        column_widths: Some(TableColumnWidths::Absolute(widths.clone())),
        repeat_header: Some(false),
        ..Default::default()
    };
    core.create_table_with_options_native(0, para, 0, t.rows, t.cols, &options).map_err(fail)?;
    // 새 표 명령이 표 뒤에 붙인 빈 문단은 원문에 없다.
    core.delete_paragraph_native(0, para + 1).map_err(fail)?;
    let control = table_of(core, para).ok_or(ErrorCode::EditFailed)?.0;
    let Some(Control::Table(table)) = core.document_mut().sections[0].paragraphs[para].controls.get_mut(control) else {
        return Err(ErrorCode::EditFailed);
    };
    for c in t.cells.iter().filter(|c| c.row_span > 1 || c.col_span > 1) {
        table.merge_cells(c.row, c.col, c.row + c.row_span - 1, c.col + c.col_span - 1).map_err(|e| {
            eprintln!("빛글: 지은 표 칸 합치기 실패: {e}");
            ErrorCode::EditFailed
        })?;
    }
    for c in &mut table.cells {
        c.vertical_align = VerticalAlign::Top;
    }
    if !table.cells.iter().map(|c| (c.row, c.col)).eq(t.cells.iter().map(|c| (c.row, c.col))) {
        return Err(ErrorCode::EditFailed);
    }
    // 글은 모형에 바로 넣고 줄 배치는 표마다 한 번만 잰다: 칸 글 넣기 명령은 부를 때마다 표 전체를 다시 봐서 큰 표에서 몇 분이 걸린다.
    for (c, b) in table.cells.iter_mut().zip(&t.cells) {
        let Some(empty) = c.paragraphs.first().cloned() else { return Err(ErrorCode::EditFailed) };
        c.paragraphs = vec![empty; b.paras.len().max(1)];
        for (p, b) in c.paragraphs.iter_mut().zip(&b.paras) {
            // 줄바꿈은 원문에 줄바꿈이 있다는 뜻이고 그런 문단은 잠겨 있다. 칸에서는 줄이 뜻을 가르므로 그대로 보인다.
            let text = clean_text(b.text());
            if !text.is_empty() {
                p.insert_text_at(0, &text);
            }
        }
    }
    if t.marked {
        md_table::dress_cells(core, para, control, t)?;
    }
    if let Some((dress, cells)) = looks {
        dress.table(core, para, control, cells)?;
    }
    core.set_table_column_widths_native(0, para, control, widths).map_err(fail)?;
    stack(core, para, control);
    Ok(())
}

/// 칸마다 문단들의 줄을 위에서부터 차례로 놓는다(위의 명령은 줄만 나눈다).
fn stack(core: &mut DocumentCore, para: usize, control: usize) {
    let doc = core.document_mut();
    let shapes = &doc.doc_info.para_shapes;
    let Some(Control::Table(table)) = doc.sections[0].paragraphs[para].controls.get_mut(control) else { return };
    for c in &mut table.cells {
        let mut top = 0;
        for p in &mut c.paragraphs {
            // 문단 간격은 HU의 두 배로 적혀 있다.
            let (above, below) = shapes.get(usize::from(p.para_shape_id)).map_or((0, 0), |s| (s.spacing_before / 2, s.spacing_after / 2));
            top += if top > 0 { above } else { 0 };
            let from = p.line_segs.first().map_or(0, |l| l.vertical_pos);
            for l in &mut p.line_segs {
                l.vertical_pos += top - from;
            }
            top = p.line_segs.last().map_or(top, |l| l.vertical_pos + l.line_height + l.line_spacing) + below;
        }
    }
}

impl DocEngine {
    /// 원문을 따로 지키는 문서의 최상위 문단 `para`(원본 블록 `block`)의 표의 지금 짜임: (컨트롤, 줄 수, 열 수, 칸마다 (자리와 합친 수, 원본 칸)).
    pub(crate) fn grid_now(&self, para: u32, block: u32) -> Option<(u32, u16, u16, Vec<GridSpot>)> {
        let (control, t) = table_of(&self.core, para as usize)?;
        let control = control as u32;
        let from = |i: usize| self.journal.cell_origin(0, block, control, i as u32);
        let spots = t.cells.iter().enumerate().map(|(i, c)| ([c.row, c.col, c.row_span, c.col_span], from(i)));
        Some((control, t.row_count, t.col_count, spots.collect()))
    }

    /// 최상위 문단 `para`의 표의 컨트롤 번호.
    pub(crate) fn table_control(&self, para: u32) -> Option<u32> {
        table_of(&self.core, para as usize).map(|t| t.0 as u32)
    }

    /// 최상위 문단 `para`의 표가 원본 블록 `block`의 표인가(원본 칸이 하나라도 남았는가).
    pub(crate) fn keeps_table(&self, para: u32, block: u32) -> bool {
        self.grid_now(para, block).is_some_and(|g| g.3.iter().any(|c| c.1.is_some()))
    }

    /// 지은 문서에서 최상위 문단 `para`의 표: 컨트롤 번호와 칸마다의 (줄, 열).
    pub(crate) fn built_table(&self, para: usize) -> Option<(u32, Vec<(u16, u16)>)> {
        let (control, t) = table_of(&self.core, para)?;
        Some((control as u32, t.cells.iter().map(|c| (c.row, c.col)).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_fit_the_page() {
        // 들어가면 그대로.
        assert_eq!(fit(&[5_000, 9_000], 2, 45_000), [5_000, 9_000]);
        // 넘치면 비율대로, 좁은 열도 글자가 들어간다.
        let w = fit(&[300, 60_000, 30_000], 3, 45_000);
        assert!(w[0] >= MIN_COL_HU && w[1] > w[2] && w.iter().sum::<u32>() <= 45_000, "{w:?}");
        // 모르면 고르게.
        assert_eq!(fit(&[], 3, 10_000), [3_334, 3_333, 3_333]);
        assert_eq!(fit(&[1; 64], 64, 45_000).len(), 64);
    }
}
