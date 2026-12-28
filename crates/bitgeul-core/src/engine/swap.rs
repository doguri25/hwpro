//! 붙어 있는 것 곁의 글 바꾸기: 새 글은 옛 글이 있던 바로 그 자리에 놓인다.
//!
//! rhwp의 바꾸기는 지우고 넣기다. 글을 지우면 앞뒤의 것이 한 자리에 모이고, 넣기는 정해진 규칙대로 그 가운데 한 곳에 넣는다. 그러면
//! "빛¹글"의 "글"을 바꿀 때 번호가 새 글 뒤로 가고, 링크 글의 끝을 바꾸면 새 글이 링크 밖으로 나가며, 누름틀 바로 뒤의 글을 바꾸면
//! 새 글이 누름틀의 값이 된다. 되돌려도 돌아오지 않는다. 그래서 그런 자리에서는 글자만 갈아 끼우고 나머지는 그대로 둔다.
//!
//! 새 글이 비었고 메모에 걸린 글이 모두 사라지면 지우기로 한다([`erasing_memo`]).
//!
//! 되돌리기는 바꾸기 전 문단의 사본이다. 붙어 있는 자리에서만 잡으므로 모두 바꾸기에서도 사본이 쌓이지 않는다.

use rhwp::model::control::{Control, FieldType};
use rhwp::model::hyperlink_format;
use rhwp::model::paragraph::{CharShapeRef, Paragraph, TAB_EXT_PLACEHOLDER};
use rhwp::DocumentCore;

use super::edit::{self, positions_of, rhwp_err, Applied, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use super::look::{looks_of, paragraph_mut, put_looks};
use super::{cell, zone, zone_edit};
use crate::protocol::{EditCmd, TextPos};

/// 바꾸기 전 문단의 사본.
#[derive(Debug, Clone)]
pub(crate) struct Before(Box<Paragraph>);

impl PartialEq for Before {
    fn eq(&self, o: &Self) -> bool {
        // rhwp `Paragraph`는 `PartialEq`가 없다. 시험 보기에만 쓰인다(`zone_edit::ParasSave`와 같다).
        format!("{:?}", self.0) == format!("{:?}", o.0)
    }
}

/// `[a, b)`를 바꿀 때 자리를 지켜 주어야 할 것이 닿아 있는가: 컨트롤, 필드(링크·누름틀·메모)의 글, 여러 문단에 걸친 필드의 끝, 제목 차례
/// 표시, 형광펜 따위의 경계.
fn is_beside(p: &Paragraph, a: usize, b: usize) -> bool {
    let near = |at: usize| (a..=b).contains(&at);
    let raw = |at: u32| raw_span(p, a, b).is_some_and(|(first, last)| (first..=last).contains(&at));
    // 글자를 차지하지 않는 것(구역 정의, 책갈피)이 a에 붙어 있으면 rhwp의 넣기도 그 뒤에 넣지만 둘은 다르다: 앞 글이 있는 문단의 끝에서는 그
    // 앞에 넣고, 다른 문단에서 닫히는 블록 책갈피의 시작이면 블록 밖에 넣는다.
    let at_end = a > 0 && b == p.char_offsets.len();
    let opens_block = |i: usize| {
        matches!(&p.controls[i], Control::Field(f) if f.field_type == FieldType::Bookmark) && !p.field_ranges.iter().any(|r| r.control_idx == i)
    };
    let kept_in_front = |i: usize| at_end || edit::is_split_movable(&p.controls[i]) || opens_block(i);
    p.field_ranges.iter().any(|f| f.start_char_idx <= b && f.end_char_idx >= a)
        || positions_of(p).into_iter().enumerate().any(|(i, at)| at == b || (at == a && kept_in_front(i)))
        || p.orphan_field_ends.iter().any(|e| near(e.char_idx))
        || p.title_marks.iter().any(|m| near(m.char_idx))
        || p.markpen_marks.iter().any(|m| near(m.char_idx))
        || p.range_tags.iter().any(|t| raw(t.start) || raw(t.end))
}

/// 글자 하나가 문단 글줄에서 차지하는 칸(rhwp `Paragraph::char_stream_len`과 같다). 자동 번호의 자리표는 바꿀 글이 아니다
/// (`edit::check_replace`).
pub(super) fn width(c: char) -> u32 {
    if c == '\t' { 8 } else { c.len_utf16() as u32 }
}

/// 글자 `[a, b)`의 첫 칸과 끝 칸(끝 글자의 바로 뒤).
fn raw_span(p: &Paragraph, a: usize, b: usize) -> Option<(u32, u32)> {
    let last = b.checked_sub(1).filter(|&last| last >= a)?;
    Some((*p.char_offsets.get(a)?, p.char_offsets.get(last)? + width(p.text.chars().nth(last)?)))
}

/// 글자마다의 칸이 글과 맞지 않아 닿아 있는 것의 자리를 지킬 수 없는가. 그런 곳은 바꾸지 않는다(`edit::control_inside`).
pub(crate) fn is_adrift(p: &Paragraph, a: usize, b: usize) -> bool {
    is_beside(p, a, b) && slots(p, a, b).is_none()
}

/// 글자 `[a, b)`의 첫 칸과 끝 칸, 그 사이에 낀 표지(필드의 끝 따위)의 칸 수. 글자의 칸이 글과 맞지 않으면 `None`이다.
fn slots(p: &Paragraph, a: usize, b: usize) -> Option<(u32, u32, u32)> {
    if p.char_offsets.len() != p.text.chars().count() || !p.char_offsets.is_sorted() {
        return None;
    }
    let (first, last) = raw_span(p, a, b)?;
    let letters = p.text.chars().skip(a).take(b - a).map(width).sum();
    Some((first, last, (last - first).checked_sub(letters)?))
}

/// 문단의 `[a, b)`를 `text`로 바꾼다. 새 글의 모양은 rhwp `replace_text_inheriting_char_shapes`의 규칙이다. 줄은 다시 재지 않는다.
/// 닿아 있는 것이 뜻대로 놓이지 않으면 문단을 그대로 두고 거절한다.
pub(crate) fn put(p: &mut Paragraph, a: usize, b: usize, text: &str) -> Result<(), EngineError> {
    if !is_beside(p, a, b) {
        p.replace_text_inheriting_char_shapes(a, b - a, text);
        return Ok(());
    }
    let before = p.clone();
    if swap_letters(p, a, b, text).is_none() || !is_laid(&before, p, a, b, text) {
        put_back(p, before);
        return Err(EngineError::edit_failed("바꾸기: 붙어 있는 것의 자리를 지키지 못함"));
    }
    Ok(())
}

/// 글자만 갈아 끼운다. 옛 글 앞에 있던 것은 앞에, 뒤에 있던 것은 뒤에 남는다. 옛 글 안에서 끝나던 필드는 새 글의 끝에서 끝난다: 새 글은
/// 첫 글자가 있던 쪽의 것이고, 옛 글자 사이에 낀 표지(필드의 끝 따위)는 새 글 뒤로 간다. 글자의 칸을 모르면 바꾸지 않고 `None`이다.
fn swap_letters(p: &mut Paragraph, a: usize, b: usize, text: &str) -> Option<()> {
    let (first, last, slots) = slots(p, a, b)?;
    let old: Vec<char> = p.text.chars().collect();
    let (gone, n) = (old.get(a..b)?, text.chars().count());
    let grown: u32 = text.chars().map(width).sum();
    let end = first + grown + slots;
    let spot = |i: usize| if i <= a { i } else { a + n + i.saturating_sub(b) };
    let raw = |r: u32| match r {
        r if r <= first => r,
        r if r < last => first + grown,
        r => end + (r - last),
    };

    let offsets = p.char_offsets[a..b].to_vec();
    let shapes = shapes_after(p, (a, b), (first, last), text, raw);
    let bound: Vec<usize> = (0..old.len()).filter(|&i| old[i] == '\u{A0}' && p.nb_space_is_control_at(i)).collect();
    hyperlink_format::text_edit(p, a, b, n);
    let kept = |spots: &[usize]| spots.iter().filter(|i| !(a..b).contains(*i)).map(|&i| spot(i)).collect::<Vec<_>>();
    let mut figures = kept(&p.literal_figure_spaces);
    figures.extend(text.chars().enumerate().filter(|&(_, c)| c == '\u{2007}').map(|(i, _)| a + i));
    figures.sort_unstable();
    p.literal_figure_spaces = figures;
    let bound = kept(&bound);
    if bound.is_empty() {
        p.control_mask &= !(1 << 0x1e);
    }
    p.nb_space_control_indices = Some(bound);
    if !p.tab_extended.is_empty() {
        let tabs = |chars: &[char]| chars.iter().filter(|&&c| c == '\t').count();
        let at = tabs(&old[..a]).min(p.tab_extended.len());
        let to = (at + tabs(gone)).min(p.tab_extended.len());
        p.tab_extended.splice(at..to, text.chars().filter(|&c| c == '\t').map(|_| TAB_EXT_PLACEHOLDER));
    }

    p.text = old[..a].iter().copied().chain(text.chars()).chain(old[b..].iter().copied()).collect();
    let new = text.chars().scan(first, |at, c| Some(std::mem::replace(at, *at + width(c))));
    p.char_offsets = p.char_offsets[..a].iter().copied().chain(new).chain(p.char_offsets[b..].iter().map(|&r| raw(r))).collect();
    p.char_count = p.char_count + grown + slots - (last - first);
    p.char_shapes = shapes;
    p.line_segs.iter_mut().for_each(|l| l.text_start = raw(l.text_start));
    for t in &mut p.range_tags {
        (t.start, t.end) = (raw(t.start), raw(t.end));
    }
    // 옛 글 가운데의 형광펜은 새 글 뒤로 가되, 거기 낀 표지들 사이의 제 차례를 지킨다.
    let ahead = |at: u32| -> u32 { gone.iter().zip(&offsets).filter(|x| *x.1 < at).map(|x| width(*x.0)).sum() };
    let pen = |r: u32| if first < r && r < last { first + grown + (r - first).saturating_sub(ahead(r)) } else { raw(r) };
    for m in &mut p.markpen_marks {
        (m.char_idx, m.utf16_pos) = (spot(m.char_idx), m.utf16_pos.map(pen));
    }
    for f in &mut p.field_ranges {
        (f.start_char_idx, f.end_char_idx) = (spot(f.start_char_idx), spot(f.end_char_idx));
    }
    p.orphan_field_ends.iter_mut().for_each(|e| e.char_idx = spot(e.char_idx));
    p.title_marks.iter_mut().for_each(|m| m.char_idx = spot(m.char_idx));
    if p.text.is_empty() && p.controls.is_empty() && p.title_marks.is_empty() && p.orphan_field_ends.iter().all(|e| e.begin_ctrl_id == 0) {
        // 빈 문단에 글이 있다는 표지를 남기면 한글이 그 hwp를 열지 못한다(rhwp `forget_para_text_if_emptied`).
        p.has_para_text = false;
    }
    Some(())
}

/// 바꾼 뒤의 글자 모양 구간: i번째 새 글자는 i번째 옛 글자의 모양이고, 옛 글자 수를 넘으면 마지막 옛 글자의 모양이다.
fn shapes_after(p: &Paragraph, (a, b): (usize, usize), (first, last): (u32, u32), text: &str, raw: impl Fn(u32) -> u32) -> Vec<CharShapeRef> {
    let mut out: Vec<CharShapeRef> = p.char_shapes.iter().filter(|r| r.start_pos < first).cloned().collect();
    let push = |out: &mut Vec<CharShapeRef>, start_pos: u32, id: Option<u32>| {
        if let Some(char_shape_id) = id.filter(|&id| out.last().is_none_or(|r| r.char_shape_id != id)) {
            out.push(CharShapeRef { start_pos, char_shape_id });
        }
    };
    let mut at = first;
    for (i, c) in text.chars().enumerate() {
        push(&mut out, at, p.char_shape_id_at((a + i).min(b - 1)));
        at += width(c);
    }
    let rest: Vec<CharShapeRef> = p.char_shapes.iter().filter(|r| r.start_pos >= last).map(|r| CharShapeRef { start_pos: raw(r.start_pos), ..r.clone() }).collect();
    let more = b < p.char_offsets.len() || positions_of(p).into_iter().any(|at| at >= b);
    if more && rest.first().is_none_or(|r| r.start_pos > raw(last)) {
        // 뒤에 남은 글자와 개체는 제 모양을 잇는다.
        push(&mut out, raw(last), p.char_shapes.iter().rfind(|r| r.start_pos <= last).or(p.char_shapes.first()).map(|r| r.char_shape_id));
    }
    out.extend(rest);
    if out.is_empty() {
        // 글이 하나도 남지 않은 문단도 옛 글의 모양을 지킨다(빈 구간은 0번 모양으로 읽히고 저장된다).
        push(&mut out, 0, p.char_shape_id_at(a));
    }
    out
}

/// 글과 컨트롤이 바라던 자리에 있고, 필드마다 그 글이 새 글로 바뀐 것 말고는 같은가.
fn is_laid(before: &Paragraph, p: &Paragraph, a: usize, b: usize, text: &str) -> bool {
    let n = text.chars().count();
    let part = |p: &Paragraph, from: usize, to: usize| p.text.chars().skip(from).take(to.saturating_sub(from)).collect::<String>();
    let spot = |at: usize| if at <= a { at } else { a + n + at.saturating_sub(b) };
    let fields = before.field_ranges.iter().zip(&p.field_ranges).all(|(old, now)| {
        let (from, to) = (old.start_char_idx, old.end_char_idx);
        let inside = if from <= a && to > a { text } else { "" };
        part(p, now.start_char_idx, now.end_char_idx) == part(before, from, to.min(a)) + inside + &part(before, from.max(b), to)
    });
    fields
        && p.field_ranges.len() == before.field_ranges.len()
        && p.text == part(before, 0, a) + text + &part(before, b, usize::MAX)
        && positions_of(p).into_iter().eq(positions_of(before).into_iter().map(spot))
}

/// 메모가 걸린 글을 빈 글로 모두 바꾸는 명령이면 그 범위를 지우는 명령. 사용자가 그 글을 지운 것과 같아야 한다: 걸린 글이 없는 메모를
/// 남기지 않고, 되돌리면 메모가 내용째 돌아온다.
pub(crate) fn erasing_memo(core: &DocumentCore, cmd: &EditCmd) -> Result<Option<EditCmd>, EngineError> {
    let EditCmd::ReplaceRange { start, end, text, .. } = cmd else { return Ok(None) };
    let para = start.cell.last().map_or(start.para, |s| s.para) as usize;
    let p = zone::paragraphs(core, start)?.get(para).ok_or_else(EngineError::bad_position)?;
    let is_memo = |i: usize| matches!(p.controls.get(i), Some(Control::Field(f)) if f.field_type == FieldType::Memo);
    let gone = |from: usize, to: usize| start.offset as usize <= from && from < to && to <= end.offset as usize;
    let erases = text.is_empty() && p.field_ranges.iter().any(|f| is_memo(f.control_idx) && gone(f.start_char_idx, f.end_char_idx));
    Ok(erases.then(|| EditCmd::DeleteRange { from: start.clone(), to: end.clone() }))
}

/// 본문이나 표 칸의 `ReplaceRange`. 붙어 있는 것이 없으면 `None`(부르는 쪽의 길로 한다).
pub(crate) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, start: &TextPos, end: &TextPos, text: &str) -> Result<Option<Applied>, EngineError> {
    let (a, b) = (start.offset as usize, end.offset as usize);
    let para = start.cell.last().map_or(start.para, |s| s.para) as usize;
    let p = zone::paragraphs(core, start)?.get(para).ok_or_else(EngineError::bad_position)?;
    if !is_beside(p, a, b) {
        return Ok(None);
    }
    let (before, expect) = (Before(Box::new(p.clone())), edit::range_text(p, start.offset, end.offset));
    touch(core, journal, start)?;
    let undo = Undo::Paragraph { at: end.clone(), before };
    put(paragraph_mut(core, start)?, a, b, text)?;
    if let Err(e) = reflow(core, start) {
        if let Err(back) = restore(core, journal, &undo) {
            eprintln!("빛글: 실패한 바꾸기 되살리기 실패: {}", back.detail);
        }
        return Err(e);
    }
    let forward = EditCmd::ReplaceRange { start: start.clone(), end: end.clone(), text: text.to_string(), expect };
    let caret = TextPos { offset: (a + text.chars().count()) as u32, ..start.clone() };
    Ok(Some(Applied { forward, undo, caret }))
}

/// `Undo::Paragraph` 실행. 커서는 옛 글의 끝이다.
pub(crate) fn restore(core: &mut DocumentCore, journal: &mut EditJournal, undo: &Undo) -> Result<TextPos, EngineError> {
    let Undo::Paragraph { at, before } = undo else { return Err(EngineError::edit_failed("되돌리기: 문단 사본이 아님")) };
    touch(core, journal, at)?;
    put_back(paragraph_mut(core, at)?, Paragraph::clone(&before.0));
    reflow(core, at)?;
    put_looks(core, at, &looks_of(std::slice::from_ref(&before.0), at.cell.last().map_or(at.para, |s| s.para)))?;
    Ok(at.clone())
}

/// 문단을 사본으로 되돌린다. 표는 지금 상자를 그대로 쓴다(`zone_edit::keep_tables`).
fn put_back(p: &mut Paragraph, before: Paragraph) {
    let mut fresh = [before];
    zone_edit::keep_tables(vec![std::mem::take(p)], &mut fresh);
    [*p] = fresh;
}

fn touch(core: &DocumentCore, journal: &mut EditJournal, at: &TextPos) -> Result<(), EngineError> {
    if at.cell.is_empty() { edit::touch(core, journal, at.section) } else { cell::touch(core, journal, at) }
}

/// 그 문단의 줄을 다시 잰다(글은 그대로).
pub(crate) fn reflow(core: &mut DocumentCore, at: &TextPos) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    if at.cell.is_empty() { core.delete_text_native(s, p, 0, 0) } else { core.delete_text_in_cell_by_path(s, p, &cell::path_of(at), 0, 0) }
        .map(drop)
        .map_err(rhwp_err("바꾸기: 줄 다시 재기"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 탭, 묶음 빈칸(제어로 적힌 것과 글자로 적힌 것), 고정폭 빈칸, 두 칸짜리 글자가 있고 모양이 셋인 문단.
    fn mixed() -> Paragraph {
        let mut p = Paragraph::default();
        p.insert_text_at(0, "가\t나\u{A0}다\u{2007}라😀마\u{A0}바\t사아");
        p.nb_space_control_indices = Some(vec![3]);
        p.control_mask |= 1 << 0x1e;
        let raw = |i: usize| p.char_offsets[i];
        let shape = |start_pos, char_shape_id| CharShapeRef { start_pos, char_shape_id };
        p.char_shapes = vec![shape(0, 1), shape(raw(4), 2), shape(raw(7), 3), shape(raw(9), 1)];
        p
    }

    /// 닿은 것이 없는 자리에서는 rhwp의 바꾸기와 같다.
    #[test]
    fn letters_swap_the_way_rhwp_replaces_them() {
        let p = mixed();
        let len = p.text.chars().count();
        for a in 0..len {
            for b in a + 1..=len {
                for text in ["", "ㄱ", "ㄱ\tㄴ\u{A0}ㄷ\u{2007}😀ㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ"] {
                    let (mut mine, mut theirs) = (p.clone(), p.clone());
                    swap_letters(&mut mine, a, b, text).expect("칸이 맞는 문단");
                    theirs.replace_text_inheriting_char_shapes(a, b - a, text);
                    let look = |p: &Paragraph| {
                        let each: Vec<_> = (0..p.text.chars().count()).map(|i| (p.char_shape_id_at(i), p.nb_space_is_control_at(i))).collect();
                        // 글을 모두 지워도 문단의 모양은 남는다.
                        let empty = p.text.is_empty().then(|| p.char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect::<Vec<_>>());
                        (p.text.clone(), p.char_offsets.clone(), p.char_count, (each, empty), p.literal_figure_spaces.clone(), p.tab_extended.clone(), p.control_mask & (1 << 0x1e))
                    };
                    assert_eq!(look(&mine), look(&theirs), "{a}..{b} {text:?}");
                }
            }
        }
    }

    /// 거절해도, 되살려도 표의 상자는 지금 것 그대로다.
    #[test]
    fn a_table_keeps_its_box() {
        let mut p = mixed();
        p.controls = vec![Control::Table(Box::default())];
        let table = |p: &Paragraph| if let Some(Control::Table(t)) = p.controls.first() { std::ptr::from_ref(&**t) as usize } else { 0 };
        let (boxed, before) = (table(&p), p.clone());
        put_back(&mut p, before.clone());
        assert_eq!((table(&p), format!("{p:?}")), (boxed, format!("{before:?}")));
    }

    /// 글자의 칸이 글과 맞지 않으면 닿은 것의 자리를 지킬 수 없으니 바꾸지 않는다.
    #[test]
    fn a_paragraph_whose_slots_do_not_match_is_refused() {
        let mut p = mixed();
        p.markpen_marks = vec![rhwp::model::paragraph::MarkpenMark { char_idx: 2, ..Default::default() }];
        assert!(!is_adrift(&p, 1, 2));
        p.char_offsets.pop();
        assert!(is_adrift(&p, 1, 2) && !is_adrift(&p, 4, 5));
        let before = format!("{p:?}");
        assert!(put(&mut p, 1, 2, "ㄱ").is_err());
        assert_eq!(format!("{p:?}"), before);
    }
}
