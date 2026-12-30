//! 마크다운에서 많은 문단을 한 번에 고치는 묶음(차례, 여러 줄 붙이기)의 빠른 길.
//!
//! rhwp는 글을 넣고 문단을 나누고 모양을 입힐 때마다 문서의 모양을 모두 풀고 줄과 뒤 문단의 자리를 다시 잰다. 문단 수천 개를 하나씩 고치면
//! 문단 수의 제곱으로 느려진다(제목 2,000개의 차례를 넣는 데 46초, 되돌리는 데 81초였다). 그래서 이런 묶음은 rhwp가 문단에 하는 일만 같은
//! 차례로 하고 조판은 배치 끝에 한 번만 한다(`DocEngine::end_batch`). 되돌리기는 처음에 뜬 문서 사본 하나다(`hold.rs`).
//!
//! 글뿐인 본문 문단만 이렇게 고친다. 표나 그림이 든 문단과 구역 정의가 든 첫 문단은, 밀린 조판을 먼저 맞추고([`catch_up`]) 본디 길로 한다.

use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::build::{self, ParaKind};
use super::edit::{self, Applied, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use super::{erase, hold, marks, page_fit};
use crate::markdown::{Mark, Rich};
use crate::protocol::{EditCmd, TextPos};

#[cfg(test)]
thread_local! {
    /// 시험: 이 스레드에서 빠른 길을 끈다(본디 길의 결과와 견준다).
    static OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 이 묶음을 빠른 길로 할 것인가: 본문의 글과 표시와 종류만 고치는 명령이 여럿이다. 모양 명령은 한 문단의 것만 받는다.
pub(super) fn fits<'a>(journal: &EditJournal, cmds: impl IntoIterator<Item = &'a EditCmd, IntoIter: ExactSizeIterator>) -> bool {
    #[cfg(test)]
    if OFF.with(std::cell::Cell::get) {
        return false;
    }
    let mut cmds = cmds.into_iter();
    journal.marked()
        && cmds.len() >= hold::WORTH
        && cmds.all(|c| match c {
            EditCmd::InsertText { at, .. } | EditCmd::SplitParagraph { at } | EditCmd::JoinWithPrevious { at } => at.cell.is_empty(),
            EditCmd::DeleteRange { from, to } => from.cell.is_empty() && to.cell.is_empty(),
            EditCmd::ReplaceRange { start, .. } => start.cell.is_empty(),
            EditCmd::FormatChars { start, end, .. } | EditCmd::SetBlockKind { start, end, .. } => start.cell.is_empty() && start.para == end.para,
            _ => false,
        })
}

/// 글뿐인 문단인가.
fn is_plain(p: &Paragraph) -> bool {
    p.controls.is_empty()
        && p.field_ranges.is_empty()
        && p.orphan_field_ends.is_empty()
        && p.title_marks.is_empty()
        && p.markpen_marks.is_empty()
        && p.range_tags.is_empty()
}

fn paras(core: &mut DocumentCore, section: u32) -> Result<&mut Vec<Paragraph>, EngineError> {
    let s = core.document_mut().sections.get_mut(section as usize).ok_or_else(EngineError::bad_position)?;
    s.raw_stream = None;
    Ok(&mut s.paragraphs)
}

/// 이 묶음이 빠른 길이고 `at`의 문단이 글뿐인가.
pub(super) fn takes(core: &DocumentCore, journal: &EditJournal, at: &TextPos) -> bool {
    journal.quick() && at.cell.is_empty() && marks::para(core, at).is_some_and(is_plain)
}

/// 문단의 줄을 버린다. 배치 끝에 새로 잰다.
fn stale(p: &mut Paragraph) {
    p.invalidate_layout_inputs();
    page_fit::clear_lines(p);
}

/// 빠른 길이 미뤄 둔 조판을 맞춘다. 본디 길로 하는 명령 앞에서 부른다.
pub(super) fn catch_up(core: &mut DocumentCore, journal: &mut EditJournal) -> Result<(), EngineError> {
    if !journal.quick() {
        return Ok(());
    }
    let late = journal.take_redraws();
    journal.redraw_once(true);
    late.into_iter().try_for_each(|s| core.refresh_section_native(s as usize).map_err(edit::rhwp_err("미룬 조판")))
}

/// 글 명령 하나. 이 길로 할 것이 아니면 None이고 문서는 그대로다. 자리는 `edit::validate`가 본 것이다.
pub(super) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Option<Applied>, EngineError> {
    if !journal.quick() {
        return Ok(None);
    }
    if edit::is_noop(cmd) {
        return Ok(Some(edit::noop(cmd)));
    }
    let (a, b) = match cmd {
        // rhwp는 줄바꿈을 `\n`으로 맞춰 넣는다.
        EditCmd::InsertText { text, .. } | EditCmd::ReplaceRange { text, .. } if text.contains('\r') => return Ok(None),
        EditCmd::InsertText { at, .. } | EditCmd::SplitParagraph { at } => (at, at.para),
        EditCmd::JoinWithPrevious { at } => (at, at.para),
        EditCmd::DeleteRange { from, to } => (from, to.para),
        EditCmd::ReplaceRange { start, .. } => (start, start.para),
        _ => return Ok(None),
    };
    let first = if matches!(cmd, EditCmd::JoinWithPrevious { .. }) { a.para.saturating_sub(1) } else { a.para };
    let range = first as usize..b as usize + 1;
    if a.section != 0 || !core.document().sections.first().and_then(|s| s.paragraphs.get(range)).is_some_and(|p| p.iter().all(is_plain)) {
        return Ok(None);
    }
    edit::touch(core, journal, a.section)?;
    journal.redraw_later(a.section);
    let to = |para: u32, offset: u32| TextPos { para, offset, ..a.clone() };
    let caret = match cmd {
        EditCmd::InsertText { at, text } => {
            let mark = marks::typed_at(core, at);
            let p = &mut paras(core, at.section)?[at.para as usize];
            p.insert_text_at(at.offset as usize, text);
            stale(p);
            let n = text.chars().count() as u32;
            settle(core, at, n, mark)?;
            to(at.para, at.offset + n)
        }
        EditCmd::ReplaceRange { start, end, text, .. } => {
            let p = &mut paras(core, start.section)?[start.para as usize];
            let (from, n) = (start.offset as usize, (end.offset - start.offset) as usize);
            if text.is_empty() {
                p.delete_text_at_removing_owned_controls(from, n);
            } else {
                p.replace_text_inheriting_char_shapes(from, n, text);
            }
            stale(p);
            to(start.para, start.offset + text.chars().count() as u32)
        }
        EditCmd::SplitParagraph { at } => {
            let ps = paras(core, at.section)?;
            let i = at.para as usize;
            let mut new = ps[i].split_at(at.offset as usize);
            stale(&mut new);
            stale(&mut ps[i]);
            ps.insert(i + 1, new);
            journal.split(at.section, at.para);
            to(at.para + 1, 0)
        }
        EditCmd::JoinWithPrevious { at } => {
            let len = join(paras(core, at.section)?, at.para as usize);
            journal.join(at.section, at.para);
            to(at.para - 1, len)
        }
        EditCmd::DeleteRange { from, to: end } => {
            let ps = paras(core, from.section)?;
            let (i, j) = (from.para as usize, end.para as usize);
            let (x, y) = (from.offset as usize, end.offset as usize);
            if i == j {
                ps[i].delete_text_at_removing_owned_controls(x, y - x);
            } else {
                ps[j].delete_text_at_removing_owned_controls(0, y);
                ps.drain(i + 1..j);
                let len = ps[i].text.chars().count();
                ps[i].delete_text_at_removing_owned_controls(x, len - x);
                join(ps, i + 1);
            }
            erase::drop_stray_runs(&mut ps[i]);
            stale(&mut ps[i]);
            journal.remove(from.section, from.para, end.para);
            from.clone()
        }
        _ => return Ok(None),
    };
    Ok(Some(Applied { forward: cmd.clone(), undo: Undo::Held, caret }))
}

/// 문단 `i`를 앞 문단에 잇는다. 앞 문단의 글 길이를 돌려준다.
fn join(ps: &mut Vec<Paragraph>, i: usize) -> u32 {
    let next = ps.remove(i);
    let prev = &mut ps[i - 1];
    let len = prev.text.chars().count() as u32;
    prev.merge_from(&next);
    stale(prev);
    len
}

/// `marks::settle`과 같다.
fn settle(core: &mut DocumentCore, at: &TextPos, n: u32, m: Mark) -> Result<(), EngineError> {
    let Some(p) = marks::para(core, at) else { return Ok(()) };
    if marks::ids(p).skip(at.offset as usize).take(n as usize).all(|id| marks::mark_by_id(core, id) == m) {
        return Ok(());
    }
    let base = marks::base_of(core, p);
    put_runs(core, at, at.offset, base, &[(n, m)])
}

/// 본문 문단에 표시 구간을 입힌다. `marks::put_runs`와 같지만 줄을 다시 재지 않는다.
pub(super) fn put_runs(core: &mut DocumentCore, at: &TextPos, from: u32, base: ParaKind, runs: &[(u32, Mark)]) -> Result<(), EngineError> {
    let mut end = from as usize;
    for (n, m) in runs {
        let id = marks::shape_id(core, base, *m).ok_or_else(marks::none)?;
        let next = end + *n as usize;
        paras(core, at.section)?[at.para as usize].apply_char_shape_range(end, next, id);
        end = next;
    }
    Ok(())
}

/// 문단 전체에 표시를 입힌다(`marks::put`과 같다).
pub(super) fn mark(core: &mut DocumentCore, journal: &mut EditJournal, at: &TextPos, new: &Rich) -> Result<(), EngineError> {
    journal.redraw_later(at.section);
    let base = marks::para(core, at).map(|p| marks::base_of(core, p)).ok_or_else(EngineError::bad_position)?;
    put_runs(core, at, 0, base, new.runs())?;
    stale(&mut paras(core, at.section)?[at.para as usize]);
    Ok(())
}

/// 문단의 종류를 바꾼다(`format::apply_one`의 `SetBlockKind`와 같다).
pub(super) fn retype(core: &mut DocumentCore, journal: &mut EditJournal, at: &TextPos, kind: ParaKind) -> Result<(), EngineError> {
    journal.redraw_later(at.section);
    let (shape, _) = build::ids_of(core, kind).ok_or_else(EngineError::bad_position)?;
    marks::rebase(core, at.section as usize, at.para as usize, kind)?;
    let p = &mut paras(core, at.section)?[at.para as usize];
    p.para_shape_id = shape;
    stale(p);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::build::{BuildBlock, ListPlace};
    use super::super::DocEngine;
    use super::*;
    use crate::protocol::{BlockKind, CharProps};

    fn at(para: u32, offset: u32) -> TextPos {
        TextPos { section: 0, para, offset, cell: Vec::new() }
    }

    /// 되풀이되는 무작위 수.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, n: u32) -> u32 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) % u64::from(n.max(1))) as u32
        }
    }

    fn doc() -> DocEngine {
        let long = "줄이 넘어가는 긴 글과 🙂 웃음\t탭. ".repeat(9);
        let blocks: Vec<BuildBlock> = (0..30u8)
            .map(|i| match i % 6 {
                0 => BuildBlock::Heading { level: i % 5 + 1, text: format!("제목 {i}") },
                1 | 2 => BuildBlock::ListItem { depth: i % 3, ordered: i % 2 == 0, text: long.clone() },
                3 => BuildBlock::Para { text: String::new() },
                _ => BuildBlock::Para { text: long.clone() },
            })
            .collect();
        let (mut e, _) = DocEngine::from_blocks(&blocks).unwrap();
        e.set_list_places(vec![ListPlace::default(); blocks.len()]);
        // 번호는 첫 고침 때 다시 센다. 떨어진 두 문단을 고치면 스스로 잰 줄도 남지 않는다(`drop_own_lines`).
        e.apply(&[4, 16].map(|p| EditCmd::InsertText { at: at(p, 0), text: "앞 ".into() }), 0).unwrap();
        e
    }

    /// 지금 문서에서 할 수 있는 명령들. 문단마다의 글자 수를 따라간다.
    fn batch(e: &DocEngine, dice: &mut Dice, n: usize) -> Vec<EditCmd> {
        let mut text: Vec<Vec<char>> = e.core.document().sections[0].paragraphs.iter().map(|p| p.text.chars().collect()).collect();
        let words = ["가", "새 글", "a_b🙂", "탭\t뒤", "\n", "\u{a0}묶음\u{2007}"];
        let mut out = Vec::new();
        while out.len() < n {
            // 첫 문단은 구역 정의가 든 문단이라 가끔만 고른다.
            let p = if dice.roll(40) == 0 { 0 } else { dice.roll(text.len() as u32) as usize };
            let len = text[p].len() as u32;
            let (a, b) = (dice.roll(len + 1), dice.roll(len + 1));
            let (a, b) = (a.min(b), a.max(b));
            let (i, j, para) = (a as usize, b as usize, p as u32);
            match dice.roll(9) {
                0 | 1 => {
                    let word = words[dice.roll(6) as usize];
                    text[p].splice(i..i, word.chars());
                    out.push(EditCmd::InsertText { at: at(para, a), text: word.into() });
                }
                2 if a < b => {
                    let word = ["", "바꿈", "긴 새 낱말로 바꿈"][dice.roll(3) as usize];
                    let expect = text[p][i..j].iter().collect();
                    text[p].splice(i..j, word.chars());
                    out.push(EditCmd::ReplaceRange { start: at(para, a), end: at(para, b), text: word.into(), expect });
                }
                3 | 4 => {
                    let tail = text[p].split_off(i);
                    text.insert(p + 1, tail);
                    out.push(EditCmd::SplitParagraph { at: at(para, a) });
                }
                5 if p > 0 => {
                    let own = text.remove(p);
                    text[p - 1].extend(own);
                    out.push(EditCmd::JoinWithPrevious { at: at(para, 0) });
                }
                6 => {
                    let q = (p + dice.roll(3) as usize).min(text.len() - 1);
                    let y = if q == p { b } else { dice.roll(text[q].len() as u32 + 1) };
                    let tail = text[q].split_off(y as usize);
                    text[p].truncate(i);
                    text[p].extend(tail);
                    text.drain(p + 1..=q);
                    out.push(EditCmd::DeleteRange { from: at(para, a), to: at(q as u32, y) });
                }
                7 => {
                    let block = [BlockKind::Body, BlockKind::Heading(2), BlockKind::Bullet, BlockKind::Nested(1), BlockKind::Number][dice.roll(5) as usize];
                    out.push(EditCmd::SetBlockKind { start: at(para, 0), end: at(para, 0), block });
                }
                8 if a < b => {
                    let on = Some(dice.roll(2) == 0);
                    let props = match dice.roll(4) {
                        0 => CharProps { bold: on, ..CharProps::default() },
                        1 => CharProps { italic: on, strike: Some(true), ..CharProps::default() },
                        2 => CharProps { code: on, ..CharProps::default() },
                        _ => CharProps { link: Some(dice.roll(5) as u16), ..CharProps::default() },
                    };
                    out.push(EditCmd::FormatChars { start: at(para, a), end: at(para, b), props });
                }
                _ => {}
            }
        }
        out
    }

    /// 문단마다의 값(원본의 어느 문단인가까지)과 쪽마다의 그림.
    fn look(e: &mut DocEngine) -> (Vec<String>, Vec<String>) {
        let paras = e.core.document().sections[0].paragraphs.iter();
        // 한 자리에 겹친 모양 구간은 뒤의 것만 쓰인다.
        let runs = |p: &Paragraph| p.char_shapes.chunk_by(|a, b| a.start_pos == b.start_pos).map(|c| c[c.len() - 1].clone()).collect::<Vec<_>>();
        let paras = (0..).zip(paras).map(|(i, p)| format!("{:?} {:?} {:?}", p.text, e.journal.origin(0, i, &[]), (p.para_shape_id, p.style_id, p.char_count, runs(p), &p.char_offsets, &p.line_segs, p.numbering_restart, &p.numbering_marker))).collect();
        let pages = (0..e.page_count()).map(|n| e.core.render_page_svg_native(n).unwrap()).collect();
        (paras, pages)
    }

    /// 두 모습이 같은가. 다르면 처음 다른 문단이나 쪽을 보인다.
    #[track_caller]
    fn same(a: &(Vec<String>, Vec<String>), b: &(Vec<String>, Vec<String>), what: &str) {
        for (kind, a, b) in [("문단", &a.0, &b.0), ("쪽", &a.1, &b.1)] {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                let at = x.bytes().zip(y.bytes()).take_while(|(x, y)| x == y).count();
                let cut = |s: &str| String::from_utf8_lossy(&s.as_bytes()[at.saturating_sub(80)..s.len().min(at + 160)]).into_owned();
                assert!(x == y, "{what}: {kind} {i}이 다름\n {}\n {}", cut(x), cut(y));
            }
            assert_eq!(a.len(), b.len(), "{what}: {kind} 수");
        }
    }

    /// 빠른 길로 한 것은 명령마다 조판하는 본디 길로 한 것과 같고, 되돌리고 다시 해도 같다. (`QUICK_ROUNDS`)
    #[test]
    fn quick_batches_match_the_plain_way() {
        let rounds = std::env::var("QUICK_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
        for seed in 0..rounds {
            let run = |off: bool| {
                OFF.with(|c| c.set(off));
                let (mut e, mut dice) = (doc(), Dice(seed));
                let mut seen = vec![look(&mut e)];
                for _ in 0..2 {
                    let cmds = batch(&e, &mut dice, 230);
                    assert_eq!(fits(&e.journal, &cmds), !off);
                    e.apply(&cmds, 0).unwrap_or_else(|x| panic!("{seed}: {} {cmds:#?}", x.detail));
                    seen.push(look(&mut e));
                }
                // 본디 길은 명령마다 되돌리므로 보이지 않는 구간이 달리 남기도 한다. 그 길은 고친 결과의 기준으로만 쓴다.
                for (redo, want) in [(false, 1), (false, 0), (true, 1), (true, 2)].into_iter().filter(|_| !off) {
                    assert!(e.history_step(redo, None, 0).unwrap().is_some());
                    same(&look(&mut e), &seen[want], &format!("{seed}: 다시 {redo}, 상태 {want}"));
                }
                OFF.with(|c| c.set(false));
                seen
            };
            let (quick, plain) = (run(false), run(true));
            for (k, (a, b)) in quick.iter().zip(&plain).enumerate() {
                same(a, b, &format!("{seed}: 묶음 {k}"));
            }
        }
    }

    /// 빠른 묶음의 가운데가 실패하면 문서가 그대로다.
    #[test]
    fn a_failed_quick_batch_leaves_the_document() {
        let mut e = doc();
        let (before, steps) = (look(&mut e), e.history.len());
        let mut cmds = batch(&e, &mut Dice(7), 230);
        cmds.push(EditCmd::InsertText { at: at(9_999, 0), text: "없는 자리".into() });
        assert!(e.apply(&cmds, 0).is_err());
        same(&look(&mut e), &before, "실패한 뒤");
        assert_eq!(e.history.len(), steps);
    }
}
