//! 여러 문단에 걸친 필드의 끝(`orphan_field_ends`)을 넣은 글만큼 한 번만 민다.
//!
//! rhwp 0.9.2는 누름틀이나 계산식이 든 문단에 글을 넣을 때 두 단계로 한다: 글을 끼우고(이때 끝도 민다), 넣기 전의 자리에서 모든 표지를 다시
//! 놓는다(이미 민 끝을 또 민다). 글자의 칸과 글자 모양 구간 따위도 그 틀린 끝에 맞춰 다시 센다. 그대로 두면 링크가 뒤의 글까지 품은 채
//! 저장되거나, 끝이 문단의 글을 넘어 저장이 막힌다. 지우기는 한 번만 당기므로 되돌려도 남고, 조합은 걸음마다 쌓인다. 화면의 모형과 저장본이
//! 똑같이 틀리면 저장 검증은 알지 못한다. 걸친 필드가 문단의 끝에서 끝나면 거기에 친 글의 칸을 그 끝보다 앞에서 세는 것도 여기서 맞춘다.
//!
//! rhwp의 글 넣기를 부르는 곳은 모두 [`once`]로 감싼다. rhwp가 스스로 고치면 할 일이 없다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::edit::positions_of;
use super::error::EngineError;
use super::swap::width;
use super::{look, para_at};
use crate::protocol::TextPos;

/// `at`에 `text`를 넣는 `put`을 하고, 그 뒤에 있던 걸친 필드의 끝을 '옛 자리 + 넣은 글자 수'에 둔다. 바로잡았으면 `true`다: 줄은 틀린
/// 자리로 잰 것이니 부르는 쪽이 다시 잰다.
pub(super) fn once(
    core: &mut DocumentCore,
    at: &TextPos,
    text: &str,
    put: impl FnOnce(&mut DocumentCore) -> Result<(), EngineError>,
) -> Result<bool, EngineError> {
    let a = at.offset as usize;
    let was = para_at(core, at)?;
    if !text.is_empty() && ends_here(was, a) {
        let first = was.char_count - 1;
        put(core)?;
        return Ok(behind(look::paragraph_mut(core, at)?, a, text, first));
    }
    if text.is_empty() || !was.orphan_field_ends.iter().any(|e| e.char_idx > a) {
        let touches = !text.is_empty() && was.orphan_field_ends.iter().any(|e| e.char_idx == a);
        put(core)?;
        return Ok(touches && past_ends(look::paragraph_mut(core, at)?, a, text));
    }
    let was = was.clone();
    put(core)?;
    Ok(mend(&was, look::paragraph_mut(core, at)?, a, text))
}

/// 문단의 끝 `a`에 걸친 필드의 끝만 있는가. 여기에 친 글을 rhwp는 필드의 밖으로 치면서 칸은 그 끝보다 앞에서 센다.
fn ends_here(p: &Paragraph, a: usize) -> bool {
    let defines = |c: &Control| matches!(c, Control::SectionDef(_) | Control::ColumnDef(_));
    a == p.char_offsets.len()
        && p.char_count > 0
        && p.orphan_field_ends.iter().any(|e| e.char_idx == a)
        && !p.field_ranges.iter().any(|r| r.start_char_idx == a || r.end_char_idx == a)
        && positions_of(p).into_iter().zip(&p.controls).all(|(at, c)| at < a || defines(c))
}

/// 문단의 끝 `a`에 넣은 `text`를 걸친 필드의 끝 뒤(`first`칸)에 놓는다. 이미 거기면 `false`다.
fn behind(p: &mut Paragraph, a: usize, text: &str, first: u32) -> bool {
    let outside = p.orphan_field_ends.iter().all(|e| e.char_idx <= a) && p.char_offsets.len() == a + text.chars().count();
    if !outside || p.char_offsets.get(a).is_none_or(|x| *x >= first) {
        return false;
    }
    p.char_offsets.truncate(a);
    p.char_offsets.extend(text.chars().scan(first, |at, c| Some(std::mem::replace(at, *at + width(c)))));
    p.char_count = first + text.chars().map(width).sum::<u32>() + 1;
    true
}

/// 걸친 필드의 끝 바로 뒤에 넣은 `text`의 칸을 그 끝 뒤로 옮긴다. 뒤에 번호나 책갈피, 다른 필드가 이어 있으면 rhwp는 넣은 글을 끝의 밖으로 치면서
/// 칸은 그 앞에서 센다. 뒤 글자의 칸은 이미 맞다.
fn past_ends(p: &mut Paragraph, a: usize, text: &str) -> bool {
    let n = text.chars().count();
    let ends = 8 * p.orphan_field_ends.iter().filter(|e| e.char_idx == a).count() as u32;
    let before = a.checked_sub(1).map_or(Some(0), |i| Some(p.char_offsets.get(i)? + width(p.text.chars().nth(i)?)));
    let grown: u32 = text.chars().map(width).sum();
    let next = p.char_offsets.get(a + n).copied().or_else(|| p.char_count.checked_sub(1));
    let room = next.is_some_and(|next| before.is_some_and(|b| b + ends + grown <= next));
    if ends == 0 || !room || p.char_offsets.get(a).copied() != before {
        return false;
    }
    p.char_offsets[a..a + n].iter_mut().for_each(|o| *o += ends);
    true
}

/// 글자 `a`에 `text`를 넣은 문단 `p`를 바로잡는다. 넣은 자리의 표지들은 rhwp가 놓은 그대로 두고, 그 뒤의 것은 모두 넣기 전 값(`was`)에서 넣은
/// 만큼 민다.
fn mend(was: &Paragraph, p: &mut Paragraph, a: usize, text: &str) -> bool {
    let (len, n) = (was.char_offsets.len(), text.chars().count());
    let grown: u32 = text.chars().map(width).sum();
    let known = p.char_offsets.len() == len + n && p.orphan_field_ends.len() == was.orphan_field_ends.len();
    // 넣은 글 바로 뒤 글자의 넣기 전 칸.
    let Some(&from) = was.char_offsets.get(a).filter(|_| known) else { return false };
    let mut moved = false;
    for (e, old) in p.orphan_field_ends.iter_mut().zip(&was.orphan_field_ends).filter(|(_, old)| old.char_idx > a) {
        moved |= std::mem::replace(&mut e.char_idx, old.char_idx + n) != old.char_idx + n;
    }
    if !moved {
        return false;
    }
    let wrong = p.char_offsets.clone();
    let rest = was.char_offsets[a..].iter().map(|o| o + grown);
    p.char_offsets.truncate(a + n);
    p.char_offsets.extend(rest);
    p.char_count = was.char_count + grown;
    p.char_shapes.retain(|r| r.start_pos <= from + grown);
    p.char_shapes.extend(was.char_shapes.iter().filter(|r| r.start_pos > from).cloned().map(|mut r| {
        r.start_pos += grown;
        r
    }));
    let past = |now: &mut u32, old: u32| {
        if old > from {
            *now = old + grown;
        }
    };
    for (t, old) in p.range_tags.iter_mut().zip(&was.range_tags) {
        past(&mut t.start, old.start);
        past(&mut t.end, old.end);
    }
    for (m, old) in p.markpen_marks.iter_mut().zip(&was.markpen_marks) {
        if let (Some(now), Some(old)) = (&mut m.utf16_pos, old.utf16_pos) {
            past(now, old);
        }
    }
    // 줄은 rhwp가 이미 다시 쟀을 수 있다: 그 줄의 첫 글자를 따른다.
    for l in p.line_segs.iter_mut().filter(|l| l.text_start > 0) {
        if let Some(i) = wrong.partition_point(|&o| o <= l.text_start).checked_sub(1) {
            l.text_start = l.text_start - wrong[i] + p.char_offsets[i];
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rhwp::model::paragraph::{CharShapeRef, LineSeg, MarkpenMark, OrphanFieldEnd, RangeTag};

    /// "가나다라마": 걸친 필드의 끝이 글자 2 앞(칸 2)에 있고, 글자 3부터 다른 모양과 다음 줄이 시작한다.
    fn before() -> Paragraph {
        let pen = |char_idx, utf16_pos| MarkpenMark { char_idx, utf16_pos: Some(utf16_pos), ..Default::default() };
        Paragraph {
            text: "가나다라마".into(),
            char_offsets: vec![0, 1, 10, 11, 12],
            char_count: 14,
            char_shapes: [(0, 1), (11, 2)].map(|(start_pos, char_shape_id)| CharShapeRef { start_pos, char_shape_id }).to_vec(),
            line_segs: [0, 11].map(|text_start| LineSeg { text_start, ..Default::default() }).to_vec(),
            range_tags: vec![RangeTag { start: 1, end: 12, tag: 7 }],
            markpen_marks: vec![pen(0, 0), pen(3, 11)],
            orphan_field_ends: vec![OrphanFieldEnd { char_idx: 2, ..Default::default() }],
            ..Default::default()
        }
    }

    /// 맨 앞에 "새"를 넣은 뒤의 모습. `end`가 걸친 필드의 끝이고, 글자 `2 + 1..=end`의 칸이 끝을 따라 앞당겨진다.
    fn after(end: usize) -> Paragraph {
        let was = before();
        let raw = |i: usize| was.char_offsets[i] + 1 - if i + 1 < end && i >= 2 { 8 } else { 0 };
        Paragraph {
            text: "새가나다라마".into(),
            char_offsets: std::iter::once(0).chain((0..5).map(raw)).collect(),
            char_count: 15,
            char_shapes: vec![was.char_shapes[0].clone(), CharShapeRef { start_pos: raw(3), char_shape_id: 2 }],
            line_segs: [0, raw(3)].map(|text_start| LineSeg { text_start, ..Default::default() }).to_vec(),
            range_tags: vec![RangeTag { start: 2, end: raw(4), tag: 7 }],
            markpen_marks: [(1, 1), (4, raw(3))].map(|(char_idx, at)| MarkpenMark { char_idx, utf16_pos: Some(at), ..Default::default() }).to_vec(),
            orphan_field_ends: vec![OrphanFieldEnd { char_idx: end, ..Default::default() }],
            ..was
        }
    }

    #[test]
    fn everything_after_the_text_moves_by_the_text() {
        for end in [4, 5, 6] {
            let mut p = after(end);
            assert!(mend(&before(), &mut p, 0, "새"));
            assert_eq!(format!("{p:?}"), format!("{:?}", after(3)), "{end}");
        }
    }

    #[test]
    fn a_paragraph_already_right_is_left_alone() {
        let mut p = after(3);
        assert!(!mend(&before(), &mut p, 0, "새"));
        assert_eq!(format!("{p:?}"), format!("{:?}", after(3)));
    }
}
