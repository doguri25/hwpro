//! 한 글 자리에 모인 표지들의 차례: 각주나 미주의 번호와 누름틀이 맞붙은 자리에서 친 글이 놓일 곳.
//!
//! 번호도 틀의 표지도 글자로 세지 않는다. 그래서 `가¹[값]`의 번호 앞, 번호 뒤, 값의 처음이 모두 같은 글 자리다. rhwp의 넣기는 그 가운데 한
//! 곳을 스스로 고르고(첫 개체 앞, 고른 틀 안, 첫 빈 틀 안) 번호의 어느 쪽인지는 묻지 않는다. 여기서는 표지를 놓인 차례로 늘어놓고, 커서가 닿는
//! 곳(이웃한 두 번호의 사이)에서 한 규칙으로 고른다.
//!
//! - 거기에 누름틀이 닿으면 틀 안이다. 여럿이면 번호가 없는 자리와 같은 차례로 고른다(`slot::first_of`).
//! - 없으면 번호 뒤에서는 번호 바로 뒤, 앞에서는 첫 개체 앞이다.
//!
//! 고른 자리는 [`Seam`]으로 내고, 넣기는 그것이 한다(`seam.rs`).

use rhwp::model::control::Control;
use rhwp::model::paragraph::{FieldRange, Paragraph};
use rhwp::DocumentCore;

use super::edit::positions_of;
use super::seam::{Ahead, Seam};
use super::swap::width;
use super::{note_make, para_at, slot};
use crate::protocol::TextPos;

/// 표지 하나가 문단 글줄에서 차지하는 칸.
const MARK: u32 = 8;

/// 표지: 컨트롤, 또는 그 컨트롤이 연 필드의 끝.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mark {
    Control(usize),
    End(usize),
}

/// 글 자리 하나에 모인 표지들과 첫 표지의 칸.
struct Gap<'a> {
    p: &'a Paragraph,
    pos: &'a TextPos,
    at: usize,
    marks: Vec<Mark>,
    raw: u32,
}

impl<'a> Gap<'a> {
    /// 문단 `p`의 `pos`에 있는 표지들. 차례를 다 알지 못하면(여러 문단에 걸친 틀, 제목 표시, 칸을 차지하지 않는 컨트롤) `None`이다.
    fn of(p: &'a Paragraph, pos: &'a TextPos) -> Option<Gap<'a>> {
        let at = pos.offset as usize;
        let len = p.text.chars().count();
        let unknown = p.orphan_field_ends.iter().any(|e| e.char_idx == at) || p.title_marks.iter().any(|m| m.char_idx == at);
        if unknown || at > len || p.char_offsets.len() != len {
            return None;
        }
        let here: Vec<usize> = (0..).zip(positions_of(p)).filter(|x| x.1.min(len) == at).map(|x| x.0).collect();
        // 필드의 끝은 그 안의 마지막 컨트롤 바로 뒤에 있다. 그 컨트롤이 여기 없으면 여기의 첫 표지다.
        let last_inside = |r: &FieldRange| r.control_idx + r.inner_slot_count;
        let mut ends: Vec<&FieldRange> = p.field_ranges.iter().filter(|r| r.end_char_idx == at).collect();
        ends.sort_by_key(|r| std::cmp::Reverse(r.control_idx));
        let end = |r: &&FieldRange| Mark::End(r.control_idx);
        let mut marks: Vec<Mark> = ends.iter().filter(|r| !here.contains(&last_inside(r))).map(end).collect();
        for &c in &here {
            marks.push(Mark::Control(c));
            marks.extend(ends.iter().filter(|r| last_inside(r) == c).map(end));
        }
        let raw = match at.checked_sub(1) {
            Some(i) => p.char_offsets[i] + p.text.chars().nth(i).map(width)?,
            None => 0,
        };
        let next = p.char_offsets.get(at).copied().or_else(|| p.char_count.checked_sub(1))?;
        (raw + MARK * marks.len() as u32 == next).then_some(Gap { p, pos, at, marks, raw })
    }

    fn is(&self, mark: &Mark, what: impl Fn(&Control) -> bool) -> bool {
        matches!(mark, Mark::Control(c) if what(&self.p.controls[*c]))
    }

    /// 앞뒤를 가리는 번호인가: 각주와, 본문 문단에 바로 달린 미주.
    fn is_note(&self, mark: &Mark) -> bool {
        self.is(mark, |c| note_make::sided(self.pos, c))
    }

    /// 커서가 닿는 곳: 표지 몇 개의 뒤부터 몇 개의 뒤까지. `after`는 이 자리에 달린 각주나 미주다.
    fn reach(&self, after: Option<u32>) -> Option<std::ops::RangeInclusive<usize>> {
        let from = match after {
            Some(k) => self.marks.iter().position(|m| *m == Mark::Control(k as usize))? + 1,
            None => 0,
        };
        let to = self.marks[from..].iter().position(|m| self.is_note(m)).map_or(self.marks.len(), |n| from + n);
        Some(from..=to)
    }

    /// 앞의 표지 `n`개 뒤에 넣는 자리.
    fn seam(&self, n: usize) -> Seam {
        let before = |mark: Mark, x: usize| match self.marks.iter().position(|m| *m == mark) {
            Some(i) => i < n,
            None => x < self.at,
        };
        let spots = positions_of(self.p);
        let one = |c: usize| {
            let end = self.p.field_ranges.iter().find(|r| r.control_idx == c).map(|r| before(Mark::End(c), r.end_char_idx));
            let start = before(Mark::Control(c), spots[c]);
            (start, end.unwrap_or(start))
        };
        Seam::new(self.pos, Ahead((0..spots.len()).map(one).collect()), self.raw + MARK * n as u32)
    }

    /// `n`개 뒤가 드는 누름틀(표만 든 것도).
    fn home(&self, n: usize) -> Option<usize> {
        self.seam(n).home(self.p)
    }
}

/// `at`에 닿는 문단. 머리말·꼬리말·각주는 보지 않는다.
fn para<'a>(core: &'a DocumentCore, at: &TextPos) -> Option<&'a Paragraph> {
    slot::reaches(core, at).then(|| para_at(core, at).ok()).flatten().filter(|p| !p.field_ranges.is_empty())
}

/// 커서가 `at`(`after`가 있으면 그 번호 뒤)에 있을 때 친 글이 놓일 자리. 번호와 필드의 표지가 함께 있는 자리에서만 답한다: 나머지는 rhwp의
/// 넣기가 맞게 고른다.
pub(super) fn landing(core: &DocumentCore, at: &TextPos, after: Option<u32>) -> Option<Seam> {
    let p = para(core, at)?;
    let gap = Gap::of(p, at)?;
    let field = |m: &Mark| matches!(m, Mark::End(_)) || gap.is(m, |c| matches!(c, Control::Field(_)));
    // 번호 앞에서는 누름틀만 살핀다: 다른 필드의 안팎은 rhwp가 고른다.
    let ours = if after.is_some() { gap.marks.iter().any(field) } else { slot::touches(p, at.offset) };
    if !ours || !gap.marks.iter().any(|m| gap.is_note(m)) {
        return None;
    }
    let reach = gap.reach(after)?;
    let homes: Vec<(usize, Option<usize>)> = reach.clone().map(|n| (n, gap.home(n))).collect();
    let near = |r: &FieldRange| homes.iter().any(|(_, home)| *home == Some(r.control_idx));
    // 번호 앞에서는 첫 개체 앞이다.
    let object = |n: &usize| gap.marks.get(*n).is_some_and(|m| gap.is(m, |c| !matches!(c, Control::Field(_))));
    let want = if after.is_some() { *reach.start() } else { reach.clone().find(object).unwrap_or(*reach.end()) };
    let closest = |home: Option<usize>| homes.iter().filter(|x| x.1 == home).map(|x| x.0).min_by_key(|n| n.abs_diff(want));
    if let Some(slot) = slot::first_of(p, at.offset, near) {
        let look = slot::look_inside(p, slot, at.offset);
        return Some(gap.seam(closest(Some(slot))?).looking(look));
    }
    closest(None).map(|n| gap.seam(n))
}

/// 각주나 미주 `after`의 번호 바로 뒤, 누름틀의 밖. 필드가 없는 자리거나 밖이 없으면(값 가운데의 번호) `None`이다.
pub(super) fn outside(core: &DocumentCore, at: &TextPos, after: u32) -> Option<Seam> {
    let gap = Gap::of(para(core, at)?, at)?;
    let n = gap.reach(Some(after))?.find(|&n| gap.home(n).is_none())?;
    Some(gap.seam(n))
}

/// 빈 틀 `slot`(글 자리 `at`)의 안.
pub(super) fn within(p: &Paragraph, at: usize, slot: usize) -> Option<Seam> {
    let pos = TextPos { section: 0, para: 0, offset: at as u32, cell: Vec::new() };
    let gap = Gap::of(p, &pos)?;
    let n = gap.marks.iter().position(|m| *m == Mark::Control(slot))? + 1;
    Some(gap.seam(n))
}

/// 문단이 글이 든 누름틀로 시작할 때, 커서와 그 틀 사이. 구역 정의 따위는 넣을 글보다 앞에 남는다.
pub(super) fn front(core: &DocumentCore, at: &TextPos, after: Option<u32>) -> Option<Seam> {
    let p = para(core, at).filter(|p| at.offset == 0 && slot::starts_filled(p))?;
    let gap = Gap::of(p, at).filter(|g| !g.marks.iter().any(|m| matches!(m, Mark::End(_))))?;
    let reach = gap.reach(after)?;
    let field = |n: &usize| gap.marks.get(*n).is_some_and(|m| gap.is(m, |c| matches!(c, Control::Field(_))));
    let n = if after.is_some() { *reach.start() } else { reach.clone().find(field).unwrap_or(*reach.end()) };
    Some(gap.seam(n))
}
