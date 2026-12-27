//! 채울 곳 옮겨 다니기(`doc_slot`): 문서 차례로 다음이나 앞의 누름틀을 찾는다. 문서를 바꾸지 않고 병합 기준도 만들지 않는다.
//!
//! 본문과 표 칸(깊이 상관없이), 본문에 바로 붙은 글상자와 그 안의 표를 본다. 여러 문단에 걸친 틀은 범위가 없어 세지 않는다. 커서는 글 자리만
//! 알고 맞붙은 두 틀의 어느 쪽인지는 모르므로, 지금 자리에서 시작하는 빈 틀로는 옮기지 않는다(옮겨도 커서가 그대로다).

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::caret::has_text_at;
use super::edit::positions_of;
use super::error::EngineError;
use super::{para_at, slot, DocEngine};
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
}

impl Stop {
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
                        out.push(Stop { order: order(&[b.start as u32]), at, end: b.end as u32, slot: k, guide });
                    }
                }
                Control::Table(t) if here.cell.len() < DEPTH_MAX => t.cells.iter().enumerate().for_each(|(c, cell)| inside(c, &cell.paragraphs)),
                Control::Shape(s) if here.cell.is_empty() => {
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

impl DocEngine {
    /// `from`에서 `back`이면 앞, 아니면 뒤의 채울 곳. `from`이 없으면 문서의 처음(`back`이면 끝)이다.
    ///
    /// - `empty`면 빈 곳만 보고, 끝까지 없으면 처음부터 다시 찾는다. 빈 곳이 없으면 `None`.
    /// - 아니면 `from`이 채울 곳의 안(양 끝도)일 때만 답한다. 더 갈 곳이 없으면 지금 있는 곳을 준다. 밖이면 `None`.
    pub fn slot_from(&self, from: Option<&TextPos>, back: bool, empty: bool) -> Result<Option<SlotAt>, EngineError> {
        let core = &self.core;
        if let Some(at) = from {
            let len = para_at(core, at)?.text.chars().count();
            if at.offset as usize > len {
                return Err(EngineError::bad_position());
            }
        }
        let all = stops(core);
        let ends = |keep: &dyn Fn(&Stop) -> bool| if back { all.iter().rposition(keep) } else { all.iter().position(keep) };
        let found = match from {
            None => ends(&|x| !empty || x.is_empty()).map(|i| (i, true)),
            Some(at) if empty => {
                let here = order_of(core, at)?;
                let past = |x: &Stop| x.is_empty() && if back { x.order < here } else { x.order > here };
                ends(&past).or_else(|| ends(&Stop::is_empty)).map(|i| (i, all[i].at != *at))
            }
            Some(at) => {
                let home = slot::reaches(core, at).then(|| slot::slot_at(para_at(core, at).ok()?, at.offset)).flatten();
                let start = TextPos { offset: 0, ..at.clone() };
                let now = home.and_then(|slot| all.iter().position(|x| x.slot == slot && TextPos { offset: 0, ..x.at.clone() } == start));
                now.map(|now| {
                    let moves = |i: &usize| !(all[*i].is_empty() && all[*i].at == *at);
                    let next = if back { (0..now).rev().find(moves) } else { (now + 1..all.len()).find(moves) };
                    next.map_or((now, false), |i| (i, true))
                })
            }
        };
        let left = all.iter().filter(|x| x.is_empty()).count() as u32;
        Ok(found.map(|(i, moved)| {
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
            }
        }))
    }
}
