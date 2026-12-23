//! 개체 곁의 글 바꾸기: 바꿀 글 바로 앞에 붙은 것(각주 번호, 그림, 표)은 새 글 앞에, 바로 뒤에 붙은 것은 새 글 뒤에 남긴다.
//!
//! rhwp의 바꾸기는 지우고 넣기다. 글을 지우면 앞뒤의 것이 한 자리에 모이고, 넣기는 그 자리의 첫 개체 앞에(개체가 없으면 책갈피와
//! 필드의 시작 뒤에) 넣는다. 그러면 "빛¹글"의 "글"을 바꿀 때 번호가 새 글 뒤로 가고, 되돌려도 돌아오지 않는다. 그래서 바꾸는 동안만
//! 앞의 개체는 자리만 차지하는 책갈피로, 뒤의 첫 컨트롤은 개체로 바꿔 두어 그 사이에 넣게 한다.
//!
//! 되돌리기는 바꾸기 전 문단의 사본이다. 컨트롤마다 많아야 두 곳(앞과 뒤)이라 모두 바꾸기에서도 사본이 쌓이지 않는다.

use rhwp::model::control::{Bookmark, CharOverlap, Control};
use rhwp::model::paragraph::{FieldRange, Paragraph};
use rhwp::DocumentCore;

use super::edit::{self, is_split_movable, positions_of, rhwp_err, Applied, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use super::look::{looks_of, paragraph_mut, put_looks};
use super::{cell, zone};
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

/// `[a, b)`를 바꿀 때 자리를 지켜 주어야 할 것이 붙어 있는가: 앞의 개체나 뒤의 컨트롤.
fn is_beside(p: &Paragraph, a: usize, b: usize) -> bool {
    positions_of(p).iter().zip(&p.controls).any(|(&at, c)| at == b || (at == a && is_split_movable(c)))
}

/// 문단의 `[a, b)`를 `text`로 바꾼다. 새 글의 모양은 rhwp `replace_text_inheriting_char_shapes`의 규칙이다. 줄은 다시 재지 않는다.
pub(crate) fn put(p: &mut Paragraph, a: usize, b: usize, text: &str) {
    if is_beside(p, a, b) {
        let before = p.clone();
        put_between(p, a, b, text);
        if is_laid(&before, p, a, b, text) {
            return;
        }
        // 뜻대로 놓이지 않으면 rhwp의 자리를 따른다(되돌리기는 사본이라 그대로 돌아온다).
        *p = before;
    }
    p.replace_text_inheriting_char_shapes(a, b - a, text);
}

fn put_between(p: &mut Paragraph, a: usize, b: usize, text: &str) {
    let (spots, len, n) = (positions_of(p), p.text.chars().count(), text.chars().count());
    let fields = p.field_ranges.clone();
    let mut hidden = Vec::new();
    for (i, _) in spots.iter().enumerate().filter(|(_, at)| **at == a) {
        if is_split_movable(&p.controls[i]) {
            hidden.push((i, std::mem::replace(&mut p.controls[i], Control::Bookmark(Bookmark::default()))));
        }
    }
    let after = spots.iter().position(|&at| at == b);
    if let Some(i) = after.filter(|&i| !is_split_movable(&p.controls[i])) {
        hidden.push((i, std::mem::replace(&mut p.controls[i], Control::CharOverlap(CharOverlap::default()))));
    }
    // 글이 모두 지워진 끝에서는 넣기가 앞의 것보다도 앞에 넣는다. 그동안 끝에 글자를 하나 둔다.
    let prop = b == len && after.is_none();
    if prop {
        p.insert_text_at(len, ".");
    }
    p.replace_text_inheriting_char_shapes(a, b - a, text);
    if prop {
        p.delete_text_at(a + n, 1);
    }
    hidden.into_iter().for_each(|(i, c)| p.controls[i] = c);
    if p.field_ranges.len() == fields.len() {
        for (now, old) in p.field_ranges.iter_mut().zip(&fields) {
            *now = moved(now, old, (a, b), n);
        }
    }
}

/// `[a, b)`가 글자 `n`개가 된 뒤의 필드 자리. 범위 안쪽에서 시작하거나 끝나는 것은 rhwp가 정한 `now` 그대로다.
fn moved(now: &FieldRange, old: &FieldRange, (a, b): (usize, usize), n: usize) -> FieldRange {
    let to = |now: usize, old: usize| match old {
        o if o <= a => o,
        o if o >= b => o - (b - a) + n,
        _ => now,
    };
    FieldRange { start_char_idx: to(now.start_char_idx, old.start_char_idx), end_char_idx: to(now.end_char_idx, old.end_char_idx), ..now.clone() }
}

/// 글과 컨트롤이 바라던 자리에 있는가.
fn is_laid(before: &Paragraph, p: &Paragraph, a: usize, b: usize, text: &str) -> bool {
    let n = text.chars().count();
    let right = before.text.chars().take(a).chain(text.chars()).chain(before.text.chars().skip(b));
    let spots: Vec<usize> = positions_of(before).into_iter().map(|at| if at >= b { at - (b - a) + n } else { at }).collect();
    p.text.chars().eq(right) && positions_of(p) == spots && p.controls.len() == before.controls.len() && p.char_offsets[..a] == before.char_offsets[..a]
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
    put(paragraph_mut(core, start)?, a, b, text);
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
    *paragraph_mut(core, at)? = Paragraph::clone(&before.0);
    reflow(core, at)?;
    put_looks(core, at, &looks_of(std::slice::from_ref(&before.0), at.cell.last().map_or(at.para, |s| s.para)))?;
    Ok(at.clone())
}

fn touch(core: &DocumentCore, journal: &mut EditJournal, at: &TextPos) -> Result<(), EngineError> {
    if at.cell.is_empty() { edit::touch(core, journal, at.section) } else { cell::touch(core, journal, at) }
}

/// 그 문단의 줄을 다시 잰다(글은 그대로).
fn reflow(core: &mut DocumentCore, at: &TextPos) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    if at.cell.is_empty() { core.delete_text_native(s, p, 0, 0) } else { core.delete_text_in_cell_by_path(s, p, &cell::path_of(at), 0, 0) }
        .map(drop)
        .map_err(rhwp_err("바꾸기: 줄 다시 재기"))
}
