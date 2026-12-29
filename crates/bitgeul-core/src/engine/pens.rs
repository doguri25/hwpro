//! 글을 지우거나 누름틀 옆에 넣은 뒤의 형광펜 자리. 지운 뒤의 글자 모양 구간과 영역 표지(hwp의 형광펜)도 여기서 놓는다.
//!
//! rhwp의 지우기는 지운 폭을 글자의 폭으로만 세어 이것들의 칸을 당긴다. 지운 글 사이에 필드의 표지(여덟 칸씩)가 남아 있으면 그 뒤의 것이 덜
//! 당겨진다. 그러면 칠의 끝이 시작보다 먼저 적히거나 남은 글의 칠이 사라진 채 조용히 저장되고, 글자 모양 구간의 차례가 뒤바뀌면 저장이 거절된다.
//! 그래서 지우기 전에 저마다 앞에 무엇이 남을지 세어 두고, 지운 뒤 그 자리에 놓는다. 글이 모두 없어질 메모는 먼저 뺀다(`lift.rs`).
//!
//! 누름틀이 있는 문단에 글을 넣을 때는 필드의 표지를 다시 놓으면서 형광펜의 칸을 여덟 칸쯤 모자라게 둔다([`typing`]).

use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::DocumentCore;

use super::error::EngineError;
use super::look::{self, container_mut};
use super::memo::is_memo;
use super::swap::width;
use super::{ends, erase, far_ends, gap, leaf, lift, para_at};
use crate::protocol::TextPos;

/// 글자 `[a, b)`를 지운 뒤의 문단.
#[derive(Debug, PartialEq)]
struct Cut {
    /// 형광펜마다의 칸.
    pens: Vec<Option<u32>>,
    /// 글자 모양 구간(시작 칸, 모양).
    runs: Vec<(u32, u32)>,
    /// 영역 표지마다의 시작과 끝.
    tags: Vec<(u32, u32)>,
    /// 지운 글자 사이에 남은 표지가 있는가. 없으면 rhwp가 구간과 영역을 맞게 당긴다.
    torn: bool,
    /// 글자 `b`의 칸. 없으면 문단의 끝이다.
    next: u32,
    end: u32,
    controls: usize,
}

/// `from`부터 `to`까지의 글을 `run`으로 지우고 형광펜을 제자리에 놓는다. 여러 문단이면 첫 문단의 앞과 끝 문단의 뒤가 한 문단이 된다. 사람이 시킨
/// 글 지우기는 모두 여기를 지나므로 필드의 품은 수도 여기서 맞춘다([`erase::letting_go`]).
pub(super) fn along<T, E>(core: &mut DocumentCore, from: &TextPos, to: &TextPos, run: impl FnOnce(&mut DocumentCore) -> Result<T, E>) -> Result<T, E> {
    let (a, b) = (from.offset as usize, to.offset as usize);
    let (lifted, gone) = lift::before_wiping(core, from, to);
    let cut = |at: &TextPos, a: usize, b: usize| para_at(core, at).ok().and_then(|p| Cut::of(p, a, b));
    let cuts = if leaf(from) == leaf(to) { cut(from, a, b).map(|x| vec![x]) } else { cut(from, a, usize::MAX).zip(cut(to, 0, b)).map(|x| vec![x.0, x.1]) };
    let done = match erase::letting_go(core, from, to, run) {
        Ok(done) => done,
        Err(e) => {
            lift::put_back(core, from, lifted);
            return Err(e);
        }
    };
    if let Some(p) = container_mut(core, from).ok().and_then(|paras| paras.get_mut(leaf(from) as usize)) {
        if leaf(from) != leaf(to) {
            ends::joined(p);
        }
        if !gone.is_empty() {
            lift::drop_ends(p, a, &gone);
        }
        erase::drop_stray_runs(p);
        if let Some(cuts) = cuts {
            put(p, a, &cuts);
        }
    }
    Ok(done)
}

/// `at`에 `text`를 넣는 `put`을 하고, 걸친 필드의 끝([`far_ends::once`])과 형광펜을 제자리에 놓는다. 바로잡았으면 `true`다: 부르는 쪽이 줄을 다시
/// 잰다.
pub(super) fn typing(
    core: &mut DocumentCore,
    at: &TextPos,
    text: &str,
    put: impl FnOnce(&mut DocumentCore) -> Result<(), EngineError>,
) -> Result<bool, EngineError> {
    let was = Some(para_at(core, at)?).filter(|p| !text.is_empty() && !p.markpen_marks.is_empty()).cloned();
    let moved = far_ends::once(core, at, text, put)?;
    let Some(was) = was else { return Ok(moved) };
    Ok(beside(&was, look::paragraph_mut(core, at)?, at.offset as usize, text) || moved)
}

/// 글자 `a`에 `text`를 넣은 문단 `p`의 형광펜을 넣기 전(`was`)의 제 쪽에 놓는다. 움직였으면 `true`다. 넣은 글의 첫 칸에 있던 것은 어느 쪽의 것인지
/// 모르므로 rhwp가 둔 대로 둔다(`Seam::put`과 같다).
fn beside(was: &Paragraph, p: &mut Paragraph, a: usize, text: &str) -> bool {
    let (n, grown) = (text.chars().count(), text.chars().map(width).sum::<u32>());
    let same = p.markpen_marks.len() == was.markpen_marks.len() && p.char_offsets.len() == was.char_offsets.len() + n && p.char_count == was.char_count + grown;
    let Some(&raw) = p.char_offsets.get(a).filter(|_| same) else { return false };
    let mut moved = false;
    for (m, old) in p.markpen_marks.iter_mut().zip(&was.markpen_marks) {
        let Some(at) = old.utf16_pos.filter(|&at| at != raw) else { continue };
        let (n, grown) = if at > raw { (n, grown) } else { (0, 0) };
        moved |= m.utf16_pos.replace(at + grown) != Some(at + grown);
        moved |= std::mem::replace(&mut m.char_idx, old.char_idx + n) != old.char_idx + n;
    }
    moved
}

/// 지운 뒤의 문단 `p`에 형광펜을 놓는다. 남은 것이 센 것과 다르면 두고 본다.
fn put(p: &mut Paragraph, a: usize, cuts: &[Cut]) {
    let base = if cuts.len() > 1 { cuts[0].end } else { 0 };
    let last = &cuts[cuts.len() - 1];
    let end = p.char_count.saturating_sub(1);
    let next = p.char_offsets.get(a).copied().unwrap_or(end);
    let pens: Vec<Option<u32>> = match cuts {
        [first, last] => first.pens.iter().copied().chain(last.pens.iter().map(|at| at.map(|at| base + at))).collect(),
        _ => last.pens.clone(),
    };
    let same = (next, end) == (base + last.next, base + last.end) && p.controls.len() == cuts.iter().map(|c| c.controls).sum::<usize>();
    if !same {
        return;
    }
    if p.markpen_marks.len() == pens.len() {
        for (m, at) in p.markpen_marks.iter_mut().zip(pens) {
            m.utf16_pos = at;
        }
    }
    if !cuts.iter().any(|c| c.torn) {
        return;
    }
    let bases = || cuts.iter().zip([0, base]).map(|(c, own)| (c, if cuts.len() > 1 { own } else { 0 }));
    let mut runs: Vec<CharShapeRef> = Vec::new();
    for (c, base) in bases() {
        for &(at, char_shape_id) in &c.runs {
            // 이은 자리의 구간은 뒤 문단의 것이다.
            runs.pop_if(|last| last.start_pos == base + at);
            runs.push(CharShapeRef { start_pos: base + at, char_shape_id });
        }
    }
    p.char_shapes = runs;
    let tags: Vec<(u32, u32)> = bases().flat_map(|(c, base)| c.tags.iter().map(move |t| (base + t.0, base + t.1))).collect();
    if tags.len() == p.range_tags.len() {
        p.range_tags.iter_mut().zip(tags).for_each(|(t, at)| (t.start, t.end) = at);
    }
}

impl Cut {
    /// 글자와 표지의 칸을 모르면 `None`이다.
    fn of(p: &Paragraph, a: usize, b: usize) -> Option<Cut> {
        let len = p.text.chars().count();
        let b = b.min(len);
        // 자동 번호의 자리표는 글자이면서 여덟 칸이다. 그런 문단은 rhwp에 맡긴다.
        let numbered = p.text.contains('\u{FFFC}') || p.controls.iter().any(|c| matches!(c, Control::AutoNumber(_)));
        if a > b || numbered || p.char_offsets.len() != len || !p.char_offsets.is_sorted() {
            return None;
        }
        let letters: Vec<(u32, u32)> = p.text.chars().zip(&p.char_offsets).skip(a).take(b - a).map(|(c, &at)| (at, width(c))).collect();
        // 글이 모두 없어진 메모는 함께 지워진다.
        let memo = |i: usize| matches!(p.controls.get(i), Some(Control::Field(f)) if is_memo(f));
        let gone = p.field_ranges.iter().filter(|r| a <= r.start_char_idx && r.start_char_idx < r.end_char_idx && r.end_char_idx <= b && memo(r.control_idx));
        let marks: Vec<[u32; 2]> = gone.map(|r| gap::raw_of(p, r)).collect::<Option<_>>()?;
        let after = |at: u32| -> Option<u32> {
            let text: u32 = letters.iter().filter(|l| l.0 < at).map(|l| l.1).sum();
            at.checked_sub(text + 8 * marks.iter().flatten().filter(|m| **m < at).count() as u32)
        };
        let pens = p.markpen_marks.iter().map(|m| m.utf16_pos.map(after)).map(|at| at.map_or(Some(None), |at| at.map(Some))).collect::<Option<_>>()?;
        let end = p.char_count.checked_sub(1)?;
        let last = after(end)?;
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for r in &p.char_shapes {
            let at = after(r.start_pos)?;
            // 한자리에 모인 구간은 그 뒤에 남은 것의 모양이다. 문단의 끝이면 뒤에 남은 것이 없어 앞의 것을 둔다.
            match runs.last_mut().filter(|last| last.0 == at) {
                Some(run) if at < last => run.1 = r.char_shape_id,
                Some(_) => {}
                None => runs.push((at, r.char_shape_id)),
            }
        }
        let tags = p.range_tags.iter().map(|t| Some((after(t.start)?, after(t.end)?))).collect::<Option<_>>()?;
        let torn = letters.first().zip(letters.last()).is_some_and(|(x, y)| y.0 + y.1 - x.0 != letters.iter().map(|l| l.1).sum::<u32>());
        let next = after(p.char_offsets.get(b).copied().unwrap_or(end))?;
        Some(Cut { pens, runs, tags, torn, next, end: last, controls: p.controls.len() - marks.len() })
    }
}

#[cfg(test)]
mod tests {
    use rhwp::model::paragraph::MarkpenMark;

    use super::*;

    fn pen(char_idx: usize, at: u32) -> MarkpenMark {
        MarkpenMark { char_idx, utf16_pos: Some(at), color: None }
    }

    /// `가나|다라|마바`(`|`는 표지)에서 '나다라마'를 지우면 형광펜은 표지들의 제 쪽에 남는다.
    #[test]
    fn pens_keep_their_side_of_the_marks() {
        let mut p = Paragraph {
            text: "가나다라마바".into(),
            char_offsets: vec![0, 1, 10, 11, 20, 21],
            char_count: 23,
            markpen_marks: vec![pen(1, 1), pen(2, 2), pen(2, 10), pen(4, 12), pen(4, 20), pen(5, 21), pen(6, 22)],
            ..Default::default()
        };
        let cut = Cut::of(&p, 1, 5).expect("셈");
        p.delete_text_at(1, 4);
        put(&mut p, 1, &[cut]);
        assert_eq!(p.char_offsets, [0, 17]);
        let at: Vec<(usize, u32)> = p.markpen_marks.iter().map(|m| (m.char_idx, m.utf16_pos.unwrap())).collect();
        assert_eq!(at, [(1, 1), (1, 1), (1, 9), (1, 9), (1, 17), (1, 17), (2, 18)]);
    }

    /// 셈과 다르게 남은 문단은 건드리지 않는다.
    #[test]
    fn a_paragraph_that_came_out_otherwise_is_left_alone() {
        let p = Paragraph { text: "가나다".into(), char_offsets: vec![0, 1, 2], char_count: 4, markpen_marks: vec![pen(2, 2)], ..Default::default() };
        let cut = Cut::of(&p, 0, 1).expect("셈");
        let mut same = p.clone();
        put(&mut same, 0, &[cut]);
        assert_eq!(same.markpen_marks, p.markpen_marks);
    }
}
