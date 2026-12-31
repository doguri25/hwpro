//! 본문과 표 칸(한 겹)의 각주 번호, 본문의 미주 번호의 앞뒤(두 번째 바퀴 N6 ②, docs/dev/M5-글자리-넓히기.md 12절).
//!
//! 번호는 글자로 세지 않아 번호 바로 앞과 바로 뒤의 `TextPos`가 같다. 뒤에 섰는지는 그것의 컨트롤 순번(`Caret.after`)으로 따로
//! 적는다. 여기서 번호 뒤 커서의 네모를 재고, 이동과 누르기의 답에 앞뒤를 붙인다. `move_caret`은 예전처럼 `pos`만 본다.
//! 칸에 달린 미주와 더 깊은 칸의 각주에는 앞뒤를 두지 않는다. rhwp는 미주의 번호도 `FootnoteMarker`로 그린다.

use rhwp::renderer::render_tree::{BoundingBox, RenderNode, RenderNodeType};

use super::glyphs::ParaGlyphs;
use super::{container, leaf};
use crate::engine::error::EngineError;
use crate::engine::note_make::notes_at;
use crate::engine::DocEngine;
use crate::protocol::{Caret, CaretRect, Motion, Moved, TextPos};

/// 그려진 번호 하나.
struct Mark {
    control: u32,
    /// 번호 바로 뒤에 선 커서.
    rect: CaretRect,
    /// 번호의 가운데.
    middle: f64,
}

/// 본문 문단 `para`의 컨트롤 `control`이 그린 번호.
fn marker(n: &RenderNode, para: usize, control: usize) -> Option<BoundingBox> {
    match &n.node_type {
        RenderNodeType::FootnoteMarker(m) if (m.para_index, m.control_index) == (para, control) => Some(n.bbox),
        _ => n.children.iter().find_map(|c| marker(c, para, control)),
    }
}

/// 두 커서가 같은 줄에 있는가.
fn same_row(a: &CaretRect, b: &CaretRect) -> bool {
    a.page == b.page && a.y < b.y + b.height && b.y < a.y + a.height
}

impl DocEngine {
    /// `pos`에 달린 각주와 미주의 번호들(차례대로). 그려지지 않은 것은 뺀다.
    fn marks(&mut self, pos: &TextPos) -> Vec<Mark> {
        let notes = notes_at(&self.core, pos);
        if notes.is_empty() {
            return Vec::new();
        }
        let plain = self.rect_of(pos).ok().flatten();
        let Some(para) = container(&self.core, pos).ok().and_then(|p| p.get(leaf(pos) as usize)) else { return Vec::new() };
        for page in self.pages_near(pos, para) {
            let Ok(tree) = self.core.build_page_render_tree(page) else { continue };
            let glyphs = ParaGlyphs::read(&tree, page, pos, para);
            let read = |&control: &u32| {
                if let Some((spot, middle)) = glyphs.as_ref().and_then(|g| g.beside(control as usize)) {
                    return Some(Mark { control, rect: spot.rect, middle });
                }
                // 글이 없는 문단은 글자 네모가 없다. 커서의 높이를 빌린다. 칸 안 번호는 문단 번호만으로 가릴 수 없다.
                let plain = plain.filter(|r| r.page == page && pos.cell.is_empty())?;
                let (r, b) = (plain, marker(&tree.root, pos.para as usize, control as usize)?);
                Some(Mark { control, rect: CaretRect { x: (b.x + b.width) as f32, ..r }, middle: b.x + b.width / 2.0 })
            };
            let found: Vec<Mark> = notes.iter().filter_map(read).collect();
            if !found.is_empty() {
                return found;
            }
        }
        Vec::new()
    }

    /// `pos`의 커서 네모. `after`가 `pos`에 달린 각주면 그 번호의 오른쪽이다(못 재면 `pos`의 것).
    pub fn caret_beside(&mut self, pos: &TextPos, after: Option<u32>) -> Result<Option<CaretRect>, EngineError> {
        let plain = self.caret_rect(pos)?;
        let Some(after) = after else { return Ok(plain) };
        self.settle();
        Ok(self.marks(pos).into_iter().find(|m| m.control == after).map(|m| m.rect).or(plain))
    }

    /// `pos`에 각주 번호가 달려 `mark_before`가 쪽을 그리게 되면 먼저 버린다.
    pub(super) fn settle_marks(&mut self, pos: &TextPos) {
        if !notes_at(&self.core, pos).is_empty() {
            self.settle();
        }
    }

    /// `rect` 줄에서 가운데가 `x`보다 왼쪽인 마지막 번호.
    fn mark_before(&mut self, pos: &TextPos, rect: Option<&CaretRect>, x: f64) -> Option<Mark> {
        self.marks(pos).into_iter().rfind(|m| m.middle < x && rect.is_none_or(|r| same_row(r, &m.rect)))
    }

    /// 누른 자리에 번호의 앞뒤를 붙인다: 번호의 오른쪽 반이나 그 뒤를 누르면 번호 뒤다.
    pub(super) fn side_of_hit(&mut self, caret: Caret, x: f64) -> Caret {
        match self.mark_before(&caret.pos, caret.rect.as_ref(), x) {
            Some(m) => Caret { rect: Some(m.rect), after: Some(m.control), ..caret },
            None => caret,
        }
    }

    /// 번호의 앞뒤를 아는 커서 이동(`doc_move`). `after`는 지금 커서의 `Caret.after`다. 좌우와 낱말은 번호 하나를 한 걸음으로 지나고, 줄 끝과
    /// 문서 끝은 번호 뒤에 서고, 위아래는 `x`를 따라 앞뒤를 고른다.
    pub fn move_from(&mut self, pos: &TextPos, after: Option<u32>, motion: Motion, preferred_x: Option<f32>) -> Result<Moved, EngineError> {
        self.go_from(pos, after, motion, preferred_x, false)
    }

    /// 선택을 넓히는(Shift) `move_from`. 위아래는 `pos`의 목록(본문이면 구역, 칸이면 그 칸)을 떠나지 않고, 거기 놓인 표를 통째로 지난다. 고른
    /// 끝은 닻의 목록 안에 있으므로, 표 속으로 들어가면 표 앞에서 더 가지 못한다.
    pub fn extend_from(&mut self, pos: &TextPos, after: Option<u32>, motion: Motion, preferred_x: Option<f32>) -> Result<Moved, EngineError> {
        self.go_from(pos, after, motion, preferred_x, true)
    }

    fn go_from(&mut self, pos: &TextPos, after: Option<u32>, motion: Motion, preferred_x: Option<f32>, extend: bool) -> Result<Moved, EngineError> {
        let here = notes_at(&self.core, pos);
        let after = after.filter(|a| here.contains(a));
        let step = match motion {
            Motion::Right | Motion::WordRight => here.iter().find(|c| after.is_none_or(|a| **c > a)).map(|c| Some(*c)),
            Motion::Left | Motion::WordLeft => after.map(|a| here.iter().rev().find(|c| **c < a).copied()),
            _ => None,
        };
        if let Some(after) = step {
            let rect = self.caret_beside(pos, after)?;
            return Ok(Moved { pos: pos.clone(), rect, preferred_x: None, zone: None, after });
        }
        let vertical = matches!(motion, Motion::Up | Motion::Down);
        let preferred_x = match (preferred_x, after) {
            (None, Some(_)) if vertical => self.caret_beside(pos, after)?.map(|r| r.x),
            (x, _) => x,
        };
        let mut m = self.go(pos, motion, preferred_x, extend)?;
        let limit = match motion {
            // 뒤에서 오면 번호 뒤에 먼저 닿는다.
            Motion::Left | Motion::WordLeft if m.pos != *pos => return self.behind(m),
            Motion::LineEnd | Motion::DocEnd => f64::INFINITY,
            Motion::Up | Motion::Down if m.pos == *pos => {
                m.after = after;
                m.rect = self.caret_beside(pos, after)?;
                return Ok(m);
            }
            Motion::Up | Motion::Down => match m.preferred_x {
                Some(x) => f64::from(x),
                None => return Ok(m),
            },
            _ => return Ok(m),
        };
        self.settle_marks(&m.pos);
        if let Some(mark) = self.mark_before(&m.pos, m.rect.as_ref(), limit) {
            (m.rect, m.after) = (Some(mark.rect), Some(mark.control));
        }
        Ok(m)
    }

    fn behind(&mut self, mut m: Moved) -> Result<Moved, EngineError> {
        m.after = notes_at(&self.core, &m.pos).pop();
        if m.after.is_some() {
            m.rect = self.caret_beside(&m.pos, m.after)?;
        }
        Ok(m)
    }
}
