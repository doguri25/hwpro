//! 글과 글자처럼 놓인 표가 한 줄에 있는 문단에 각주나 그림도 있을 때의 줄.
//!
//! rhwp는 그런 문단을 고치면 줄의 높이와 나눔에서 표를 빼고 잰다. 줄이 글자 높이가 되어 뒤 문단이 표와 겹치고, 저장본에도 그 줄이 적힌다.
//! 표와 글만 있는 문단은 바로 재므로, 배치 끝에서 각주를 너비 없는 표식으로 바꾼 채 줄 없는 문단으로 다시 재고 뒤 문단을 민다. 재도
//! 모자라면(글자처럼 놓인 글상자가 함께 있을 때) 줄의 높이만 표에 맞춘다. 되돌릴 때는 고치기 전의 줄을 그대로 놓는다.

use rhwp::model::control::{Bookmark, Control};
use rhwp::model::paragraph::{LineSeg, Paragraph};
use rhwp::DocumentCore;

use super::band::{slide, span};
use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::{seg_end, shift_following, Frame};
use super::host_row::{around, inline, line_of};
use crate::protocol::{EditCmd, TextPos};

/// 고칠 본문 문단들과, 그 가운데 글자처럼 놓인 표가 있는 문단의 줄.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tall {
    section: usize,
    /// 고칠 문단들의 앞과 뒤에 있는 문단 수.
    head: usize,
    tail: usize,
    was: Vec<(usize, Frame)>,
}

impl Tall {
    pub(super) fn of<'a>(core: &DocumentCore, cmds: impl IntoIterator<Item = &'a EditCmd>) -> Vec<Tall> {
        let mut found: Vec<Tall> = Vec::new();
        for (n, cmd) in cmds.into_iter().enumerate() {
            let at = match cmd {
                EditCmd::InsertPicture { at, .. } if at.cell.is_empty() => Some((at.section, at.para, at.para)),
                _ => span(cmd),
            };
            let Some(new) = at.and_then(|(s, from, to)| Tall::seen(core, s, from, to, n)) else { continue };
            match found.iter_mut().find(|t| t.section == new.section) {
                // 뒤의 명령은 앞의 명령을 한 문서의 번호로 온다. 넉넉히 본다.
                Some(t) => {
                    (t.head, t.tail) = (t.head.min(new.head), t.tail.min(new.tail));
                    t.was.extend(new.was.into_iter().filter(|(k, _)| t.was.iter().all(|(own, _)| own != k)).collect::<Vec<_>>());
                }
                None => found.push(new),
            }
        }
        found
    }

    /// 본문의 `at`에 글을 넣기 전.
    pub(super) fn at(core: &DocumentCore, at: &TextPos) -> Option<Tall> {
        at.cell.is_empty().then(|| Tall::seen(core, at.section, at.para, at.para, 0))?
    }

    /// `slack`: 앞서 온 명령의 수. 문단을 합쳤으면 뒤의 번호가 그만큼 당겨져 있다.
    fn seen(core: &DocumentCore, s: u32, from: u32, to: u32, slack: usize) -> Option<Tall> {
        let (section, head, to) = (s as usize, from as usize, to as usize);
        let paras = &core.document().sections.get(section)?.paragraphs;
        let last = paras.len().checked_sub(1)?;
        let tail = last.saturating_sub(to.saturating_add(slack));
        let held = paras.iter().enumerate().take(last - tail + 1).skip(head);
        let was: Vec<_> = held.filter(|(_, p)| p.controls.iter().any(|c| inline(c).is_some())).map(|(k, p)| (k, Frame::of(p))).collect();
        (!was.is_empty()).then_some(Tall { section, head, tail, was })
    }

    pub(super) fn section(&self) -> u32 {
        self.section as u32
    }

    /// 고친 문단에서 표보다 낮아진 줄을 맞춘다. 바꾼 것이 있으면 `true`.
    pub(super) fn fit(&self, core: &mut DocumentCore) -> Result<bool, EngineError> {
        let s = self.section;
        let count = core.document().sections.get(s).map_or(0, |sec| sec.paragraphs.len());
        let mut changed = false;
        for k in self.head..count.saturating_sub(self.tail) {
            let paras = &core.document().sections[s].paragraphs;
            if paras[k].controls.len() < 2 || paras[k].text.is_empty() || !low(&paras[k]) || self.was.iter().any(|(_, was)| was.same(&paras[k])) {
                continue;
            }
            let (top, end) = (paras[k].line_segs[0].vertical_pos, seg_end(&paras[k]));
            remeasure(core, s, k)?;
            let (live, rest) = core.document_mut().sections[s].paragraphs[k..].split_first_mut().ok_or_else(EngineError::bad_position)?;
            slide(live, top);
            raise(live);
            shift_following(rest, end, seg_end(live));
            changed = true;
        }
        if changed {
            core.refresh_section_native(s).map_err(rhwp_err("표가 놓인 줄 맞추기"))?;
        }
        Ok(changed)
    }

    /// 되돌린 문단들에 고치기 전의 줄을 놓고, 뒤 문단을 그만큼 되민다.
    pub(super) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let Some(sec) = core.document_mut().sections.get_mut(self.section) else { return Ok(()) };
        let mut changed = false;
        for (k, was) in &self.was {
            let Some((live, rest)) = sec.paragraphs.get_mut(*k..).and_then(<[_]>::split_first_mut) else { continue };
            // 줄만 낮아진 것이다: 글이나 개체가 다르면 이 문단이 아니다.
            if was.same(live) || !low(live) {
                continue;
            }
            let end = seg_end(live);
            was.put(live);
            shift_following(rest, end, seg_end(live));
            changed = true;
        }
        if changed {
            core.refresh_section_native(self.section).map_err(rhwp_err("되돌리기: 표가 놓인 줄"))?;
        }
        Ok(())
    }
}

/// 글자처럼 놓인 표보다 낮은 줄: (줄, 모자라지 않을 높이).
fn short(p: &Paragraph) -> Option<(usize, i32)> {
    p.controls.iter().enumerate().find_map(|(k, c)| {
        let t = inline(c).filter(|t| t.caption.is_none())?;
        let high = i32::try_from(i64::from(t.common.height) + around(t)).ok()?;
        let row = line_of(p, k)?;
        (p.line_segs[row].line_height < high).then_some((row, high))
    })
}

fn low(p: &Paragraph) -> bool {
    short(p).is_some()
}

/// `k`번 문단을 줄 없는 문단으로 다시 잰다.
fn remeasure(core: &mut DocumentCore, s: usize, k: usize) -> Result<(), EngineError> {
    let p = &mut core.document_mut().sections[s].paragraphs[k];
    let (controls, lines) = (p.controls.clone(), Frame::of(p));
    // 각주의 글은 쪽 아래에 있고, 본문에는 작은 번호만 있다.
    let notes = |c: &&mut Control| matches!(c, Control::Footnote(_) | Control::Endnote(_));
    p.controls.iter_mut().filter(notes).for_each(|c| *c = Control::Bookmark(Bookmark::default()));
    p.line_segs.clear();
    let done = core.reflow_body_paragraph_range_native(s, k..k + 1);
    let p = &mut core.document_mut().sections[s].paragraphs[k];
    p.controls = controls;
    if done.is_err() || p.line_segs.is_empty() {
        lines.put(p);
    }
    // 표지가 남으면 hwpx 저장본에 줄이 적히지 않고, 다시 열 때 rhwp가 표를 빼고 잰다.
    Frame::of(p).stamped(false).put(p);
    Ok(())
}

/// 아직 낮은 줄을 표의 높이로 올린다.
fn raise(p: &mut Paragraph) {
    while let Some((row, high)) = short(p) {
        let y = p.line_segs[row].vertical_pos;
        let by = high - p.line_segs[row].line_height;
        for l in p.line_segs.iter_mut().filter(|l| l.vertical_pos == y) {
            (l.line_height, l.text_height, l.baseline_distance) = (high, high, high / 20 * 17);
        }
        p.line_segs.iter_mut().skip(row).filter(|l: &&mut LineSeg| l.vertical_pos > y).for_each(|l| l.vertical_pos += by);
    }
}
