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

use rhwp::model::control::{Control, Field, FieldType};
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

/// 문단만 알고 문서 속 자리는 모를 때의 `at`. 번호를 가리지 않는 물음에만 쓴다.
fn spot(at: usize) -> TextPos {
    TextPos { section: 0, para: 0, offset: at as u32, cell: Vec::new() }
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

/// 글이 비워진 필드의 안. 커서가 `at`(`after`가 있으면 그 번호 뒤)에 있을 때 닿는 것만 보고, 거기에 누름틀이 있으면 그것이 먼저다. rhwp는
/// 비워진 필드의 범위만 친 글까지 늘리고 글자의 칸은 시작 표지 앞에 둔다. 그대로 저장하면 끝 표지가 시작 표지보다 앞에 온다.
///
/// 끝 표지 앞이다. 여럿이면 앞의 것이고 겹쳤으면 안쪽이다. 비워진 링크는 친 글을 품지 않고(안쪽의 링크는 지나친다), 메모는 글과 함께 없어진다. 번호나
/// 표가 남은 필드는 뺀다([`holds`]).
pub(super) fn emptied(core: &DocumentCore, at: &TextPos, after: Option<u32>) -> Option<Seam> {
    let a = at.offset as usize;
    let p = para_at(core, at).ok()?;
    let is_blank = |r: &&FieldRange| {
        let fills = |f: &Field| !matches!(f.field_type, FieldType::Hyperlink | FieldType::ClickHere | FieldType::Formula);
        r.start_char_idx == a && r.end_char_idx == a && !holds(p, r) && matches!(p.controls.get(r.control_idx), Some(Control::Field(f)) if fills(f))
    };
    let mut blanks: Vec<&FieldRange> = p.field_ranges.iter().filter(is_blank).collect();
    if blanks.is_empty() || (slot::reaches(core, at) && slot::slot_at(p, at.offset).is_some()) {
        return None;
    }
    let gap = Gap::of(p, at)?;
    let reach = gap.reach(after)?;
    let spot = |mark: Mark| gap.marks.iter().position(|m| *m == mark);
    blanks.retain(|r| spot(Mark::Control(r.control_idx)).is_some_and(|i| reach.contains(&(i + 1))));
    let deeper = |r: &FieldRange| blanks.iter().any(|x| r.control_idx < x.control_idx && x.control_idx <= r.control_idx + r.inner_slot_count);
    let c = blanks.iter().filter(|r| !deeper(r)).map(|r| r.control_idx).min()?;
    Some(gap.seam(spot(Mark::End(c))?).looking(rhwp_look(p, a)))
}

/// 글자 `a`에 rhwp가 넣은 글의 모양.
fn rhwp_look(p: &Paragraph, a: usize) -> Option<u32> {
    let mut copy = p.clone();
    copy.insert_text_at(a, "가");
    copy.char_shape_id_at(a)
}

/// 글줄에 자리를 차지하는 개체인가: 필드와 구역·단 정의가 아닌 것.
fn is_object(c: &Control) -> bool {
    !matches!(c, Control::Field(_) | Control::SectionDef(_) | Control::ColumnDef(_))
}

/// 글 없이 번호나 표만 품은 필드인가(누름틀은 빼고). 품은 것보다 앞에 글이 들면 rhwp는 저장할 때 끝 표지를 그 글 바로 뒤에 적어, 품은 것이 필드 밖으로 나간다.
fn holds(p: &Paragraph, r: &FieldRange) -> bool {
    let slot = matches!(p.controls.get(r.control_idx), Some(Control::Field(f)) if f.field_type == FieldType::ClickHere);
    let mut inside = p.controls.iter().skip(r.control_idx + 1).take(r.inner_slot_count);
    r.start_char_idx == r.end_char_idx && !slot && inside.any(is_object)
}

/// 누름틀에 들지 않는 글을 `at`에 칠 때 놓일 자리. rhwp의 넣기가 필드의 범위와 글자의 칸을 어긋나게 두는 곳에서만 답하고, 나머지는 rhwp가 맞게 놓는다.
/// 누름틀이나 계산식이 있는 문단은 rhwp가 표지를 하나씩 놓으므로 개체만 품은 필드([`holds`])의 앞에서만 답한다.
///
/// - 글이 든 필드가 여기서 끝나고 그 가운데 하나라도 친 글을 품으면(메모, 상호 참조, 문서 요약, 차례): 끝 표지들의 앞. 다만 경계에 친 글을 밖에 두는
///   필드(`shuts`)가 함께 끝나면 그 가운데 가장 바깥 것의 끝 표지 바로 뒤다.
/// - 밖에 두는 필드만 끝나고 다른 필드가 여기서 시작해도 그 끝 표지 바로 뒤다.
/// - 여기서 끝나는 필드가 없으면 다음 가운데 맨 앞의 것 앞이다: 개체만 품은 필드, 그리고 친 글을 품는 필드보다 앞에 있는 개체와 밖에 두는 필드.
pub(super) fn plain(p: &Paragraph, at: &TextPos) -> Option<Seam> {
    let a = at.offset as usize;
    let kind = |c: usize| match p.controls.get(c) {
        Some(Control::Field(f)) => Some(f.field_type),
        _ => None,
    };
    let slot = |r: &FieldRange| matches!(kind(r.control_idx), Some(FieldType::ClickHere | FieldType::Formula));
    let shuts = |c: usize| matches!(kind(c), Some(FieldType::Hyperlink | FieldType::Date | FieldType::Path | FieldType::Bookmark));
    let ends = |r: &&FieldRange| r.start_char_idx < a && r.end_char_idx == a;
    let starts = |r: &&FieldRange| r.start_char_idx == a;
    // 비워진 것은 종류를 가리지 않고 어긋난다.
    let takes = |r: &&FieldRange| starts(r) && (a == r.end_char_idx || !shuts(r.control_idx));
    let any = |what: &dyn Fn(&&FieldRange) -> bool| p.field_ranges.iter().any(|r| what(&r));
    if any(&|r| slot(r)) && (any(&|r| slot(r) && ends(r)) || !any(&|r| starts(r) && holds(p, r))) {
        return None;
    }
    let grows = any(&|r| ends(r) && !shuts(r.control_idx));
    let closes = any(&|r| ends(r)) && any(&|r| starts(r));
    if !grows && !closes && !any(&takes) {
        return None;
    }
    let gap = Gap::of(p, at)?;
    let n = if grows || closes {
        let shut = |m: &Mark| matches!(m, Mark::End(c) if shuts(*c) && any(&|r| r.control_idx == *c && ends(r)));
        gap.marks.iter().rposition(shut).map_or(0, |i| i + 1)
    } else {
        let spot = |r: &FieldRange| gap.marks.iter().position(|m| *m == Mark::Control(r.control_idx));
        let last = p.field_ranges.iter().filter(takes).filter_map(spot).max()?;
        let object = gap.marks.iter().position(|m| gap.is(m, is_object));
        let shut = p.field_ranges.iter().filter(|r| starts(r) && !takes(r)).filter_map(spot).min();
        let held = p.field_ranges.iter().filter(|r| starts(r) && holds(p, r)).filter_map(spot).min();
        [object, shut].into_iter().flatten().filter(|&n| n < last).chain(held).min()?
    };
    // 글자 모양은 rhwp가 줄 것을 따른다(링크 끝에 친 글은 링크의 모양을 잇지 않는다).
    Some(gap.seam(n).looking(rhwp_look(p, a)))
}

/// 글자 `a`에 `n`글자를 넣은 뒤에도 컨트롤이 제 글자 옆에 있고, 필드가 제 표지에서 시작하고 끝나고, 넣은 글의 앞뒤에서 표지의 수와 칸이 맞는가.
pub(super) fn steady(was: &Paragraph, now: &Paragraph, a: usize, n: usize) -> bool {
    let len = was.text.chars().count();
    let (old, new) = (positions_of(was), positions_of(now));
    let mut passed = false;
    let moved = old.iter().zip(&new).all(|(&x, &y)| {
        let x = x.min(len);
        // 넣은 자리의 컨트롤은 앞에 남거나 뒤로 밀린다. 하나가 밀렸으면 그 뒤의 것도 밀린다.
        passed |= x == a && y == a + n;
        y == if x < a || (x == a && !passed) { x } else { x + n }
    });
    let known = |p: &Paragraph, at: usize| Gap::of(p, &spot(at)).is_some();
    let begun = |p: &Paragraph, spots: &[usize]| {
        let len = p.text.chars().count();
        p.field_ranges.iter().all(|r| spots.get(r.control_idx).is_some_and(|&x| x.min(len) == r.start_char_idx))
    };
    let begun = !begun(was, &old) || begun(now, &new);
    // 개체만 품은 필드에 글이 들면 저장할 때 끝 표지가 그 글 바로 뒤에 온다. 품은 개체가 모두 그 글 앞에 남았으면 그것이 맞는 자리다.
    let in_front = |x: &FieldRange| (x.control_idx + 1..=x.control_idx + x.inner_slot_count).all(|c| !was.controls.get(c).is_some_and(is_object) || new.get(c) == Some(&a));
    let ended = |(x, y): (&FieldRange, &FieldRange)| {
        let end = x.end_char_idx;
        let there = (y.end_char_idx == end && end <= a) || (y.end_char_idx == end + n && end >= a);
        x.control_idx == y.control_idx && there && (!holds(was, x) || y.start_char_idx == y.end_char_idx || in_front(x))
    };
    let ended = was.field_ranges.len() == now.field_ranges.len() && was.field_ranges.iter().zip(&now.field_ranges).all(ended);
    old.len() == new.len() && moved && begun && ended && (!known(was, a) || (known(now, a) && known(now, a + n)))
}

/// 필드의 시작 표지와 끝 표지가 놓인 칸.
pub(super) fn raw_of(p: &Paragraph, r: &FieldRange) -> Option<[u32; 2]> {
    let one = |at: usize, mark: Mark| {
        let pos = spot(at);
        let gap = Gap::of(p, &pos)?;
        Some(gap.raw + MARK * gap.marks.iter().position(|m| *m == mark)? as u32)
    };
    Some([one(r.start_char_idx, Mark::Control(r.control_idx))?, one(r.end_char_idx, Mark::End(r.control_idx))?])
}

/// 컨트롤 `c`의 표지가 놓인 칸.
pub(super) fn raw_at(p: &Paragraph, c: usize) -> Option<u32> {
    let pos = spot(*positions_of(p).get(c)?.min(&p.text.chars().count()));
    let gap = Gap::of(p, &pos)?;
    Some(gap.raw + MARK * gap.marks.iter().position(|m| *m == Mark::Control(c))? as u32)
}

/// 표지 하나뿐인 새 컨트롤이 들 곳.
pub(super) struct Room {
    /// 표지의 칸.
    pub raw: u32,
    /// 새 컨트롤의 순번.
    pub control: usize,
    /// 이것을 품을 필드들(컨트롤 순번, 새 것을 끼우기 전).
    pub within: Vec<usize>,
}

/// 글 자리 `at`에 새 컨트롤을 놓을 곳: 앞에서 시작해 여기서 끝나는 필드와 구역·단 정의의 뒤, 여기서 시작하는 필드와 개체의 앞이다. 누름틀의 안이거나
/// 표지의 차례를 모르면 `None`이다.
pub(super) fn room(p: &Paragraph, at: usize) -> Option<Room> {
    let pos = spot(at);
    let gap = Gap::of(p, &pos)?;
    let begins = |c: usize| gap.marks.iter().position(|m| *m == Mark::Control(c));
    let first = |m: &Mark| match m {
        Mark::End(c) => begins(*c).is_none(),
        Mark::Control(c) => matches!(p.controls[*c], Control::SectionDef(_) | Control::ColumnDef(_)),
    };
    let n = gap.marks.iter().rposition(first).map_or(0, |i| i + 1);
    let spots = positions_of(p);
    let here = gap.marks[n..].iter().find_map(|m| if let Mark::Control(c) = m { Some(*c) } else { None });
    let control = here.or_else(|| spots.iter().position(|&x| x > at)).unwrap_or(spots.len());
    if gap.marks[..n].iter().any(|m| matches!(m, Mark::Control(c) if *c >= control)) {
        return None;
    }
    let holds = |r: &&FieldRange| {
        let begun = begins(r.control_idx).map_or(r.start_char_idx < at, |i| i < n);
        let ended = gap.marks.iter().position(|m| *m == Mark::End(r.control_idx)).map_or(r.end_char_idx < at, |i| i < n);
        begun && !ended
    };
    let within: Vec<usize> = p.field_ranges.iter().filter(holds).map(|r| r.control_idx).collect();
    let blank = |&c: &usize| matches!(&p.controls[c], Control::Field(f) if f.field_type == FieldType::ClickHere);
    (!within.iter().any(blank)).then_some(Room { raw: gap.raw + MARK * n as u32, control, within })
}

/// 각주나 미주 `after`의 번호 바로 뒤, 누름틀의 밖. 필드가 없는 자리거나 밖이 없으면(값 가운데의 번호) `None`이다.
pub(super) fn outside(core: &DocumentCore, at: &TextPos, after: u32) -> Option<Seam> {
    let gap = Gap::of(para(core, at)?, at)?;
    let n = gap.reach(Some(after))?.find(|&n| gap.home(n).is_none())?;
    Some(gap.seam(n))
}

/// 빈 틀 `slot`(글 자리 `at`)의 안.
pub(super) fn within(p: &Paragraph, at: usize, slot: usize) -> Option<Seam> {
    let pos = spot(at);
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
