//! 개체를 지울 때 rhwp가 걷어 내는 자리를 바로잡는다.
//!
//! rhwp `Paragraph::remove_control`(0.9.2 model/paragraph.rs:1614)은 글자 사이의 빈 데를 8칸씩 세어 지울 개체의 자리를 찾는다. 필드 끝과 제목 차례
//! 표시도 8칸을 차지하는데 그것을 개체로 센다. 그래서 앞에 닫힌 링크나 채운 누름틀이 있으면 그 수만큼 앞의 자리를 걷어 내, 앞의 필드가 한 글자 밀리고
//! 개체가 있던 자리는 빈 채로 남는다(hwpx에서 저장이 거절된다). 지우기 전에 참된 자리를 재어 두었다가 글자 자리와 그 좌표를 쓰는 것을 다시 맞춘다.

use rhwp::document_core::DocumentCore;
use rhwp::model::paragraph::{CharShapeRef, MarkpenMark, Paragraph, RangeTag};

use super::brush::para_mut;
use super::edit::rhwp_err;
use super::error::EngineError;
use super::para_at;
use crate::protocol::{PicRef, TextPos};

const SLOT: u32 = 8;

/// `r`의 개체를 `delete`로 지우고 바로잡는다. `host`는 그 개체가 달린 문단이다.
pub(super) fn cut(
    core: &mut DocumentCore,
    r: &PicRef,
    host: impl Fn(&DocumentCore) -> Option<&Paragraph>,
    delete: impl FnOnce(&mut DocumentCore) -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    let was = host(core).and_then(|p| before(p, r.control as usize));
    delete(core)?;
    let at = TextPos { section: r.section, para: r.para, offset: 0, cell: r.cell.clone() };
    settled(core, &at, was)
}

/// 문단 `at`의 개체 `control`을 글과 함께 지울 때의 [`cut`].
pub(super) fn cut_at<T>(
    core: &mut DocumentCore,
    at: &TextPos,
    control: usize,
    delete: impl FnOnce(&mut DocumentCore) -> Result<T, EngineError>,
) -> Result<(), EngineError> {
    let was = before(para_at(core, at)?, control);
    delete(core)?;
    settled(core, at, was)
}

fn settled(core: &mut DocumentCore, at: &TextPos, was: Option<CutSlot>) -> Result<(), EngineError> {
    if let Some(was) = was {
        if was.settle(para_mut(core, at)?) {
            core.refresh_section_native(at.section as usize).map_err(rhwp_err("지운 자리 바로잡기"))?;
        }
    }
    Ok(())
}

struct CutSlot {
    /// 지울 개체의 첫 칸.
    start: u32,
    offsets: Vec<u32>,
    shapes: Vec<CharShapeRef>,
    tags: Vec<RangeTag>,
    pens: Vec<MarkpenMark>,
}

/// `control`을 지우기 전의 문단. rhwp가 틀리지 않는 문단이거나 자리를 알 수 없으면 None.
fn before(p: &Paragraph, control: usize) -> Option<CutSlot> {
    if p.field_ranges.is_empty() && p.orphan_field_ends.is_empty() && p.title_marks.is_empty() {
        return None;
    }
    let chars: Vec<char> = p.text.chars().collect();
    if p.char_offsets.len() != chars.len() {
        return None;
    }
    let positions = p.control_text_positions();
    let at = *positions.get(control)?;
    // 앞 글자의 끝. 탭은 8칸을 쓴다.
    let from = match at.checked_sub(1) {
        None => 0,
        Some(i) => p.char_offsets.get(i)? + if chars[i] == '\t' { SLOT } else { chars[i].len_utf16() as u32 },
    };
    let here = |j: &usize| positions[*j] == at;
    let start = match p.char_offsets.get(at) {
        Some(next) => next.checked_sub(SLOT * (1 + (control + 1..positions.len()).filter(here).count() as u32))?,
        None => {
            let ends = p.field_ranges.iter().filter(|r| r.end_char_idx == at).count() + p.orphan_field_ends.iter().filter(|e| e.char_idx == at).count();
            from + SLOT * (ends + p.title_marks.iter().filter(|m| m.char_idx == at).count() + (0..control).filter(here).count()) as u32
        }
    };
    (start >= from).then(|| CutSlot {
        start,
        offsets: p.char_offsets.clone(),
        shapes: p.char_shapes.clone(),
        tags: p.range_tags.clone(),
        pens: p.markpen_marks.clone(),
    })
}

impl CutSlot {
    /// 지운 뒤의 문단을 바로잡는다. 고친 것이 있으면 true: 부르는 쪽이 다시 조판한다.
    fn settle(mut self, p: &mut Paragraph) -> bool {
        let (start, end) = (self.start, self.start + SLOT);
        let pulled = |x: u32| if x >= end { x - SLOT } else { x.min(start) };
        self.offsets.iter_mut().filter(|o| **o >= end).for_each(|o| *o -= SLOT);
        if self.offsets == p.char_offsets || self.offsets.len() != p.char_offsets.len() {
            return false;
        }
        for line in &mut p.line_segs {
            if let Some(i) = p.char_offsets.iter().position(|o| *o == line.text_start) {
                line.text_start = self.offsets[i];
            }
        }
        p.char_offsets = self.offsets;
        self.shapes.iter_mut().for_each(|s| s.start_pos = pulled(s.start_pos));
        // 같은 자리에 모인 모양은 그 자리의 글자에 쓰이는 뒤의 것만 남긴다(rhwp와 같다).
        self.shapes.dedup_by(|later, kept| {
            let same = later.start_pos == kept.start_pos;
            if same {
                kept.char_shape_id = later.char_shape_id;
            }
            same
        });
        p.char_shapes = self.shapes;
        self.tags.iter_mut().for_each(|t| (t.start, t.end) = (pulled(t.start), pulled(t.end)));
        p.range_tags = self.tags;
        self.pens.iter_mut().filter_map(|m| m.utf16_pos.as_mut()).for_each(|x| *x = pulled(*x));
        p.markpen_marks = self.pens;
        true
    }
}
