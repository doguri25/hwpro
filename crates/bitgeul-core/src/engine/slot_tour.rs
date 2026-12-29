//! 채울 곳 옮겨 다니기(`doc_slot`): 문서 차례로 다음이나 앞의 누름틀을 찾는다. 문서를 바꾸지 않고 병합 기준도 만들지 않는다.
//!
//! 본문과 표 칸(깊이 상관없이), 본문에 바로 붙은 글상자와 그 안의 표를 본다. 여러 문단에 걸친 틀은 범위가 없어 세지 않는다. 커서는 글 자리만
//! 알고 맞붙은 두 틀의 어느 쪽인지는 모르므로, 거기에 친 글이 앞 틀에 드는 빈 틀로는 옮기지 않는다([`Stop::ready`]). 각주나 미주 번호의 바로
//! 뒤에서 시작하는 틀이면 그 번호를 함께 준다([`Stop::after`]).

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::caret::has_text_at;
use super::edit::positions_of;
use super::error::EngineError;
use super::{gap, note_make, para_at, slot, DocEngine};
use crate::protocol::{CellStep, SlotAt, TextPos};

/// 칸 안의 칸을 이보다 깊이 들어가지 않는다.
const DEPTH_MAX: usize = 32;
/// 안내문을 이만큼까지만 준다(글자).
const GUIDE_MAX: usize = 200;

/// 문서 차례를 견주는 값: 겹마다 (문단, 그 문단의 글 자리, 컨트롤 순번 + 1, 칸). 글 자리에서 끝나면 뒤가 없어 그 자리의 표보다 앞이다.
type Order = Vec<u32>;

struct Stop {
    order: Order,
    at: TextPos,
    end: u32,
    slot: usize,
    guide: String,
    /// 비었고, 거기에 친 글이 이 틀에 드는가. 맞붙은 앞 틀이 비었거나 이번에 채운 것이면 글이 앞 틀에 든다(`slot::slot_at`). 값이 든 틀은 통째로
    /// 골라 갈아 끼우므로 앞 틀과 맞붙어도 갈 수 있다([`Stop::opens`]).
    ready: bool,
    /// 이 틀의 앞에 맞붙은 각주나 미주. 커서가 그 뒤에 서야 친 글이 틀 안에 든다(`gap::landing`).
    after: Option<u32>,
}

impl Stop {
    fn opens(&self) -> bool {
        self.ready || !self.is_empty()
    }

    fn is_empty(&self) -> bool {
        self.at.offset == self.end
    }
}

fn walk(paras: &[Paragraph], at: &TextPos, before: &[u32], out: &mut Vec<Stop>) {
    for (i, p) in paras.iter().enumerate() {
        let i = i as u32;
        let mut here = TextPos { offset: 0, ..at.clone() };
        match here.cell.last_mut() {
            Some(step) => step.para = i,
            None => here.para = i,
        }
        let order = |more: &[u32]| [before, &[i], more].concat();
        let spots = positions_of(p);
        for (k, control) in p.controls.iter().enumerate() {
            let mut inside = |cell: usize, inner: &[Paragraph]| {
                let mut at = here.clone();
                at.cell.push(CellStep { control: k as u32, cell: cell as u32, para: 0 });
                walk(inner, &at, &order(&[spots[k] as u32, k as u32 + 1, cell as u32]), out);
            };
            match control {
                Control::Field(_) => {
                    if let Some(b) = slot::blank(p, k) {
                        let guide = b.guide.chars().take(GUIDE_MAX).collect();
                        let at = TextPos { offset: b.start as u32, ..here.clone() };
                        let ready = b.start == b.end && slot::slot_at(p, at.offset) == Some(k);
                        out.push(Stop { order: order(&[b.start as u32]), at, end: b.end as u32, slot: k, guide, ready, after: None });
                    }
                }
                Control::Table(t) if here.cell.len() < DEPTH_MAX => t.cells.iter().enumerate().for_each(|(c, cell)| inside(c, &cell.paragraphs)),
                Control::Shape(s) if here.cell.len() < DEPTH_MAX => {
                    for b in 0..s.textbox_shape_count() {
                        if let Some(t) = s.textbox_shape_at(b).and_then(|s| s.drawing()?.text_box.as_ref()) {
                            inside(b, &t.paragraphs);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn stops(core: &DocumentCore) -> Vec<Stop> {
    let mut all = Vec::new();
    for (s, section) in core.document().sections.iter().enumerate() {
        walk(&section.paragraphs, &TextPos { section: s as u32, para: 0, offset: 0, cell: Vec::new() }, &[s as u32], &mut all);
    }
    // 커서가 갈 수 없는 자리(묶은 개체 따위)는 뺀다.
    all.retain(|x| has_text_at(core, &x.at));
    for x in &mut all {
        x.after = note_make::notes_at(core, &x.at).into_iter().rfind(|n| (*n as usize) < x.slot);
        if let (true, Some(_), Ok(p)) = (x.ready, x.after, para_at(core, &x.at)) {
            x.ready = gap::landing(core, &x.at, x.after).and_then(|s| s.home(p)) == Some(x.slot);
        }
    }
    all
}

/// 글 자리 `at`의 [`Order`].
fn order_of(core: &DocumentCore, at: &TextPos) -> Result<Order, EngineError> {
    let mut order = vec![at.section];
    for depth in 0..=at.cell.len() {
        let host = TextPos { section: at.section, para: at.para, offset: 0, cell: at.cell[..depth].to_vec() };
        order.push(host.cell.last().map_or(host.para, |step| step.para));
        match at.cell.get(depth) {
            None => order.push(at.offset),
            Some(step) => {
                let spot = positions_of(para_at(core, &host)?).get(step.control as usize).copied().ok_or_else(EngineError::bad_position)?;
                order.extend([spot as u32, step.control + 1, step.cell]);
            }
        }
    }
    Ok(order)
}

/// 표의 칸 `from`에서 `to`로 가면 칸의 차례를 어기는가: 되돌아가거나(`wrapped`), `from`이 마지막 칸이 아닌데 `to`가 그 표 밖이다. 화면은 칸을
/// 줄, 자리의 차례로 옮긴다(`stepCell`). 칸이 하나뿐인 표는 글을 두른 상자라 차례가 없다.
fn skips(core: &DocumentCore, from: &TextPos, to: &TextPos, wrapped: bool) -> bool {
    let Some((step, up)) = from.cell.split_last() else { return false };
    let host = TextPos { offset: 0, cell: up.to_vec(), ..from.clone() };
    let Some(Control::Table(t)) = para_at(core, &host).ok().and_then(|p| p.controls.get(step.control as usize)) else { return false };
    let inside = (to.section, to.para) == (from.section, from.para)
        && to.cell.starts_with(up)
        && to.cell.get(up.len()).is_some_and(|x| x.control == step.control);
    let last = (0..t.cells.len()).max_by_key(|&i| (t.cells[i].row, t.cells[i].col));
    t.cells.len() > 1 && (wrapped || !inside && last != Some(step.cell as usize))
}

impl DocEngine {
    /// [`DocEngine::slot_from`]의 답으로 커서를 옮기겠다는 물음. 옮겨 가면 앞서 덮어쓰던 글의 자리를 잊는다: 거기에 친 글은 채울 곳에 들고, 앞서 친
    /// 글과 따로 되돌아간다.
    pub fn slot_to(&mut self, from: Option<&TextPos>, start: Option<&TextPos>, back: bool, empty: bool) -> Result<Option<SlotAt>, EngineError> {
        let to = self.slot_from(from, start, back, empty)?;
        if to.as_ref().is_some_and(|x| x.moved) {
            self.journal.forget_seam();
            self.history.part();
        }
        Ok(to)
    }

    /// `from`에서 `back`이면 앞, 아니면 뒤의 채울 곳. `from`이 없으면 문서의 처음(`back`이면 끝)이다.
    ///
    /// `start`는 고른 글의 시작이고 그때 `from`은 끝이다. 둘이 어느 틀의 값과 똑같으면 그 틀에 있는 것이다: 값이 있는 곳에 가면 화면은 값을 통째로
    /// 골라 커서를 끝에 두는데, 거기에서 맞붙은 뒤 틀이 시작하기도 한다.
    ///
    /// - `empty`면 빈 곳만 보고, 끝까지 없으면 처음부터 다시 찾는다. 남은 것이 지금은 칠 수 없는 빈 곳뿐이면(`SlotAt::ready`가 0) 그것을 주되
    ///   옮기지 않는다. 빈 곳이 없으면 `None`.
    /// - 아니면 `from`이 채울 곳의 안(양 끝도)일 때만 답한다. 더 갈 곳이 없으면 지금 있는 곳을 준다. 밖이면 `None`.
    pub fn slot_from(&self, from: Option<&TextPos>, start: Option<&TextPos>, back: bool, empty: bool) -> Result<Option<SlotAt>, EngineError> {
        let core = &self.core;
        if let Some(at) = from {
            let len = para_at(core, at)?.text.chars().count();
            if at.offset as usize > len {
                return Err(EngineError::bad_position());
            }
        }
        let all = stops(core);
        let ends = |keep: &dyn Fn(&Stop) -> bool| if back { all.iter().rposition(keep) } else { all.iter().position(keep) };
        let go = |i| (i, true, false);
        let held = || ends(&Stop::is_empty).map(|i| (i, false, false));
        // (어느 것, 옮겨 가는가, 처음부터 다시 찾았는가)
        let found = match from {
            None if empty => ends(&|x| x.ready).map(go).or_else(held),
            None => ends(&Stop::opens).map(go),
            Some(at) => {
                let picked = start.and_then(|s| all.iter().position(|x| x.at == *s && !x.is_empty() && TextPos { offset: x.end, ..s.clone() } == *at));
                let here = picked.map_or_else(|| order_of(core, at), |i| Ok(all[i].order.clone()))?;
                let p = para_at(core, at)?;
                let seam = self.journal.seam_kept(core, at, None).filter(|_| picked.is_none());
                let home = seam.map_or_else(|| slot::slot_at(p, at.offset), |s| s.home(p)).filter(|_| slot::reaches(core, at));
                // 틀에 맞붙은 글을 덮어쓰는 중이면 커서는 틀 밖이다. 그 자리에서 시작하는 틀도 앞이나 뒤에 있다.
                let outside = seam.filter(|_| home.is_none());
                let beyond = |x: &Stop| match outside {
                    Some(seam) if x.order == here => seam.passed(x.slot) == back,
                    _ if back => x.order < here,
                    _ => x.order > here,
                };
                let para = TextPos { offset: 0, ..at.clone() };
                let mine = |x: &Stop| TextPos { offset: 0, ..x.at.clone() } == para;
                let now = picked.or_else(|| home.and_then(|slot| all.iter().position(|x| x.slot == slot && mine(x))));
                if empty {
                    let around = || ends(&|x| x.ready).map(|i| (i, now != Some(i), true));
                    ends(&|x| x.ready && beyond(x)).map(go).or_else(around).or_else(held)
                } else if let Some(now) = now {
                    let opens = |i: &usize| all[*i].opens();
                    let next = if back { (0..now).rev().find(opens) } else { (now + 1..all.len()).find(opens) };
                    Some(next.map_or((now, false, false), go))
                } else {
                    // 그쪽으로 더 없으면 맞붙은 틀을 준다.
                    let beside = |x: &Stop| mine(x) && x.at.offset <= at.offset && at.offset <= x.end;
                    let beside = outside.and_then(|_| all.iter().position(beside));
                    beside.map(|now| ends(&|x| x.opens() && beyond(x)).map_or((now, false, false), go))
                }
            }
        };
        let left = all.iter().filter(|x| x.is_empty()).count() as u32;
        let ready = all.iter().filter(|x| x.ready).count() as u32;
        Ok(found.map(|(i, moved, wrapped)| {
            let x = &all[i];
            SlotAt {
                start: x.at.clone(),
                end: TextPos { offset: x.end, ..x.at.clone() },
                moved,
                guide: x.guide.clone(),
                filled: !x.is_empty(),
                index: i as u32 + 1,
                total: all.len() as u32,
                left,
                ready,
                skips: from.is_some_and(|from| skips(core, from, &x.at, wrapped)),
                after: x.after,
            }
        }))
    }
}
