//! 마크다운 표의 화면 모습(`build_table.rs`가 지은 표 위에 입힌다)과 되읽기.
//!
//! 표의 모든 값은 화면 문서에서 되읽는다. 칸 글의 표시는 글자 모양의 꼬리표(`marks.rs`)이고, 세로줄의 가로 자리(정렬)는 첫 줄 칸의 문단 모양이다.
//! 어느 칸이 원본의 어느 칸인지는 편집 지도가 안다(`EditJournal::cell_origin`). 그래서 되돌리기와 다시 하기가 따로 맞출 것이 없다.
//!
//! 첫 줄은 머리라 바탕을 옅게 칠한다. 머리 위에 줄을 넣거나 머리를 지우면 다른 줄이 첫 줄이 되므로, 배치가 끝날 때마다 다시 칠한다(`redress`).

use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::model::style::{Alignment, Fill, FillType, SolidFill};
use rhwp::model::table::{Table, VerticalAlign};
use rhwp::DocumentCore;

use super::build::{self, ParaKind};
use super::build_table::BuildTable;
use super::journal::Origin;
use super::{marks, DocEngine, EngineError};
use crate::markdown::{Align, Rich};
use crate::protocol::ErrorCode;

/// 머리 줄의 바탕색(#f2f4f7, rhwp 색은 파랑이 위).
const HEAD_FILL: u32 = 0x00F7_F4F2;

/// 화면의 마크다운 표 하나.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MdTable {
    /// 문단 안의 컨트롤 순번.
    pub control: u32,
    pub cols: usize,
    /// 세로줄마다의 가로 자리.
    pub aligns: Vec<Align>,
    /// 줄 차례로 칸마다 (원본 칸 번호, 글).
    pub cells: Vec<(Option<u32>, Rich)>,
}

fn table_in(core: &DocumentCore, para: usize) -> Option<(usize, &Table)> {
    let p = core.document().sections.first()?.paragraphs.get(para)?;
    p.controls.iter().enumerate().find_map(|(i, c)| if let Control::Table(t) = c { Some((i, &**t)) } else { None })
}

fn align_of(a: Alignment) -> Align {
    match a {
        Alignment::Left => Align::Left,
        Alignment::Center => Align::Center,
        Alignment::Right => Align::Right,
        _ => Align::None,
    }
}

/// 문단 모양 `id`에서 가로 자리만 바꾼 모양의 id. 없으면 만들어 넣는다.
fn aligned(core: &mut DocumentCore, id: u16, align: Align) -> Option<u16> {
    let want = match align {
        Align::None => return Some(id),
        Align::Left => Alignment::Left,
        Align::Center => Alignment::Center,
        Align::Right => Alignment::Right,
    };
    let shapes = &mut core.document_mut().doc_info.para_shapes;
    let mut new = shapes.get(usize::from(id))?.clone();
    if new.alignment == want {
        return Some(id);
    }
    (new.alignment, new.raw_data) = (want, None);
    let at = shapes.iter().position(|s| *s == new).unwrap_or_else(|| {
        shapes.push(new);
        shapes.len() - 1
    });
    u16::try_from(at).ok()
}

/// 지은 표의 칸 글에 표시를 달고 가로 자리를 둔다(모형만. 줄은 부르는 쪽이 잰다).
pub(super) fn dress_cells(core: &mut DocumentCore, para: usize, control: usize, t: &BuildTable) -> Result<(), ErrorCode> {
    for (i, b) in t.cells.iter().enumerate() {
        let Some((_, table)) = table_in(core, para) else { return Err(ErrorCode::EditFailed) };
        let Some(p) = table.cells.get(i).and_then(|c| c.paragraphs.first()) else { return Err(ErrorCode::EditFailed) };
        let (shape, starts, total) = (p.para_shape_id, p.char_offsets.clone(), b.runs.iter().map(|r| r.0 as usize).sum::<usize>());
        let mut refs: Vec<CharShapeRef> = Vec::new();
        if starts.len() == total {
            let mut at = 0;
            for (n, m) in &b.runs {
                let char_shape_id = marks::shape_id(core, ParaKind::Body, *m).ok_or(ErrorCode::EditFailed)?;
                refs.push(CharShapeRef { start_pos: if at == 0 { 0 } else { starts[at] }, char_shape_id });
                at += *n as usize;
            }
        }
        let shape = aligned(core, shape, b.align).ok_or(ErrorCode::EditFailed)?;
        let Some(Control::Table(table)) = core.document_mut().sections[0].paragraphs[para].controls.get_mut(control) else {
            return Err(ErrorCode::EditFailed);
        };
        let p = &mut table.cells[i].paragraphs[0];
        p.para_shape_id = shape;
        if !refs.is_empty() {
            p.char_shapes = refs;
        }
    }
    fill_heads(core, para);
    Ok(())
}

/// 방금 만든 표(구역 0의 최상위 문단 `para`)를 본문의 모양으로 둔다. rhwp는 커서가 있던 문단의 모양을 표를 품은 문단과 칸과 그 아래 빈
/// 문단에 물려주는데, 제목이나 목록 항목이었으면 원문의 표와 다르게 보이고 이어 쓸 문단도 제목이 된다.
pub(super) fn settle_new(core: &mut DocumentCore, para: usize, control: usize, widths: &[u32]) -> Result<(), EngineError> {
    let missing = || EngineError::edit_failed("본문의 모양이 없음");
    let (pid, cid) = build::ids_of(core, ParaKind::Body).ok_or_else(missing)?;
    let plain = |p: &mut Paragraph| {
        p.para_shape_id = pid;
        p.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id: cid }];
    };
    let paras = &mut core.document_mut().sections[0].paragraphs;
    let below = paras.get(para + 1).is_some_and(|p| p.text.is_empty() && p.controls.is_empty());
    let host = paras.get_mut(para).ok_or_else(EngineError::bad_position)?;
    plain(host);
    if let Some(Control::Table(t)) = host.controls.get_mut(control) {
        for c in &mut t.cells {
            c.vertical_align = VerticalAlign::Top;
            c.paragraphs.iter_mut().for_each(plain);
        }
    }
    fill_heads(core, para);
    let fail = |e| EngineError::edit_failed(format!("새 표의 모양: {e}"));
    core.set_table_column_widths_native(0, para, control, widths.to_vec()).map_err(fail)?;
    core.set_para_shape_id_native(0, para, pid).map_err(fail)?;
    if below {
        plain(&mut core.document_mut().sections[0].paragraphs[para + 1]);
        core.set_para_shape_id_native(0, para + 1, pid).map_err(fail)?;
    }
    Ok(())
}

/// 테두리·배경 `id`에서 머리 바탕만 켜거나 끈 것의 id.
fn filled(core: &mut DocumentCore, id: u16, head: bool) -> Option<u16> {
    let fills = &mut core.document_mut().doc_info.border_fills;
    let is_head = |f: &Fill| f.solid.as_ref().is_some_and(|s| s.background_color == HEAD_FILL);
    // 번호는 1부터다.
    let now = fills.get(usize::from(id).checked_sub(1)?)?;
    if is_head(&now.fill) == head {
        return Some(id);
    }
    let mut new = now.clone();
    new.raw_data = None;
    new.fill = Fill::default();
    if head {
        new.fill.fill_type = FillType::Solid;
        new.fill.solid = Some(SolidFill { background_color: HEAD_FILL, pattern_type: -1, ..SolidFill::default() });
        new.fill.alpha = 0;
    }
    let same = |f: &rhwp::model::style::BorderFill| f.borders == new.borders && f.attr == new.attr && is_head(&f.fill) == head && (head || f.fill.solid.is_none());
    let at = fills.iter().position(same).unwrap_or_else(|| {
        fills.push(new);
        fills.len() - 1
    });
    u16::try_from(at + 1).ok()
}

/// 문단의 표의 첫 줄만 머리 바탕을 칠한다. 바뀐 것이 있으면 참.
fn fill_heads(core: &mut DocumentCore, para: usize) -> bool {
    let Some((control, t)) = table_in(core, para) else { return false };
    let now: Vec<(u16, bool)> = t.cells.iter().map(|c| (c.border_fill_id, c.row == 0)).collect();
    let mut last = None;
    let mut want = Vec::with_capacity(now.len());
    for key in now.iter().copied() {
        let id = match last {
            Some((k, id)) if k == key => id,
            _ => filled(core, key.0, key.1).unwrap_or(key.0),
        };
        last = Some((key, id));
        want.push(id);
    }
    if want.iter().zip(&now).all(|(a, b)| *a == b.0) {
        return false;
    }
    if let Some(Control::Table(t)) = core.document_mut().sections[0].paragraphs[para].controls.get_mut(control) {
        t.cells.iter_mut().zip(want).for_each(|(c, id)| c.border_fill_id = id);
    }
    true
}

/// 문서의 모든 표의 머리를 다시 칠한다(배치 끝). 바뀐 것이 있으면 참.
pub(super) fn redress(core: &mut DocumentCore) -> bool {
    let n = core.document().sections.first().map_or(0, |s| s.paragraphs.len());
    let mut any = false;
    for p in 0..n {
        any |= fill_heads(core, p);
    }
    any
}

impl DocEngine {
    /// 시험: 그 문단의 표의 칸마다 글.
    #[cfg(feature = "testkit")]
    pub fn table_texts(&self, para: u32) -> Vec<String> {
        self.md_table(para).map_or_else(Vec::new, |t| t.cells.into_iter().map(|c| c.1.text).collect())
    }

    /// 시험: 그 문단의 표의 (컨트롤, 세로줄 수).
    #[cfg(feature = "testkit")]
    pub fn table_shape(&self, para: u32) -> Option<(u32, usize)> {
        self.md_table(para).map(|t| (t.control, t.cols))
    }

    /// 구역 0의 최상위 문단 `para`에 표가 들었는가.
    pub(crate) fn has_table(&self, para: u32) -> bool {
        table_in(&self.core, para as usize).is_some()
    }

    /// 지금 표의 칸 `cell`의 원본 칸. `block`은 표를 품은 문단의 원본 번호다.
    pub(crate) fn md_cell_origin(&self, block: u32, control: u32, cell: u32) -> Option<u32> {
        self.journal.cell_origin(0, block, control, cell)
    }

    /// 구역 0의 최상위 문단 `para`의 마크다운 표. 표가 없거나 칸이 가지런하지 않으면 `None`.
    pub(crate) fn md_table(&self, para: u32) -> Option<MdTable> {
        let (control, t) = table_in(&self.core, para as usize)?;
        let cols = usize::from(t.col_count);
        if cols == 0 || t.cells.len() != cols * usize::from(t.row_count) {
            return None;
        }
        let control = control as u32;
        let host = self.journal.origin(0, para, &[]);
        let origin = |i: usize| match &host {
            Origin::Orig { para, .. } => self.journal.cell_origin(0, *para, control, i as u32),
            _ => None,
        };
        let shapes = &self.core.document().doc_info.para_shapes;
        let aligns = t.cells[..cols].iter().map(|c| c.paragraphs.first().and_then(|p| shapes.get(usize::from(p.para_shape_id))).map_or(Align::None, |s| align_of(s.alignment)));
        let aligns = aligns.collect();
        let mut cells = Vec::with_capacity(t.cells.len());
        for (i, c) in t.cells.iter().enumerate() {
            if (usize::from(c.row), usize::from(c.col)) != (i / cols, i % cols) {
                return None;
            }
            let mut text = Rich::default();
            for (k, p) in c.paragraphs.iter().enumerate() {
                if k > 0 {
                    text.splice(u32::MAX, u32::MAX, &"\n".into());
                }
                text.splice(u32::MAX, u32::MAX, &marks::rich_of(&self.core, p));
            }
            cells.push((origin(i), text));
        }
        Some(MdTable { control, cols, aligns, cells })
    }
}
