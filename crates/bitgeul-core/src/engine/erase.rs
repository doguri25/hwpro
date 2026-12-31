//! 본문 글 지우기와 바꾸기. 글자와 나란히 놓인 그림·도형의 곁에서도 된다.
//!
//! rhwp는 그런 개체 곁의 글을 고칠 때 곁의 줄들을 한 벌로 다시 짠다. 고친 뒤 그 줄들이 개체의 끝에 닿지 못하고 글도 없으면(그 뒤로 글이 없는
//! 자리의 마지막 글을 지우면) 짤 수 없다고 거절하고 문서는 그대로 둔다. 처음부터 글이 없는 그런 문서는 보통 줄로 짠다. 그래서 거절되면
//! 글을 모형에서 먼저 고친 뒤 줄을 다시 재게 한다.
//!
//! rhwp는 뒤 문단에 위아래 간격 따위가 있어 줄을 이어 짤 수 없을 때도 거절한다. 그때 다시 잰 줄은 본문 폭 전체라 남은 글이 개체와 겹친다.
//! 그래서 글이 있는 이웃 문단의 줄은 건드리지 않고, 고친 문단의 글이 개체 밑으로 퍼지면 새 고침은 거절한다([`Spread`]).

use rhwp::model::control::{Control, FieldType};
use rhwp::model::paragraph::{FieldRange, LineSeg, Paragraph};
use rhwp::model::shape::TextWrap;
use rhwp::{DocumentCore, HwpError};

use super::memo::is_memo;
use super::{band, leaf, look, para_at};
use crate::protocol::TextPos;

/// 고친 문단에 남은 글이 개체와 겹치게 퍼질 때.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Spread {
    /// 거절하고 문서를 그대로 둔다(사람이 시킨 새 고침).
    Refuse,
    /// 받는다. 되돌리기와 조합의 임시 글은 막히면 안 된다.
    Allow,
}

/// 본문 `at`부터 `n`글자를 지운다. 같은 자리의 개체는 남는다.
pub(crate) fn delete(core: &mut DocumentCore, at: &TextPos, n: u32, spread: Spread) -> Result<(), HwpError> {
    let (s, p, from, n) = (at.section as usize, at.para as usize, at.offset as usize, n as usize);
    core.delete_text_native(s, p, from, n).map(drop).or_else(|refused| {
        by_hand(core, at, n, spread, |q| q.delete_text_at_removing_owned_controls(from, n)).then_some(()).ok_or(refused)
    })
}

/// `from`부터 `to`까지의 글을 지우는 `run`. 여러 문단이면 첫 문단의 앞과 끝 문단의 뒤가 한 문단이 된다. rhwp는 글과 함께 사라지는 컨트롤(걸린 글이
/// 모두 없어진 메모, 자동 번호)을 빼면서 그것을 품던 필드의 품은 수를 줄이지 않아, 필드의 끝이 뒤의 것을 그만큼 더 품는다. 그래서 지우기 전에
/// 남을 수를 세어 두고 지운 뒤에 놓는다. 남은 것이 센 것과 다르면 두고 본다.
pub(super) fn letting_go<T, E>(core: &mut DocumentCore, from: &TextPos, to: &TextPos, run: impl FnOnce(&mut DocumentCore) -> Result<T, E>) -> Result<T, E> {
    let (a, b) = (from.offset as usize, to.offset as usize);
    let left = |at: &TextPos, a: usize, b: usize| para_at(core, at).map(|p| Left::of(p, a, b)).unwrap_or_default();
    let left = if leaf(from) == leaf(to) { left(from, a, b) } else { left(from, a, usize::MAX).then(left(to, 0, b)) };
    let done = run(core)?;
    if left.fields.iter().any(|f| f.was != f.now) {
        if let Some(p) = look::paragraph_mut(core, from).ok().filter(|p| p.controls.len() == left.controls) {
            for f in &left.fields {
                p.field_ranges.iter_mut().filter(|r| (r.control_idx, r.inner_slot_count) == (f.control, f.was)).for_each(|r| r.inner_slot_count = f.now);
            }
        }
    }
    Ok(done)
}

/// 필드가 품은 컨트롤의 수. `inner_slot_count`는 열 때 센 것이라 그 뒤에 넣은 각주나 그림이 들어 있지 않다. 필드의 글 안에 놓인 것은 자리로 세고,
/// 글 끝에 놓여 자리로는 안팎을 모르는 것만 그 수를 따른다. `positions`는 컨트롤마다의 글 자리.
fn held(r: &FieldRange, positions: &[usize]) -> usize {
    let after = positions.get(r.control_idx + 1..).unwrap_or_default();
    let (sure, most) = (after.iter().take_while(|at| **at < r.end_char_idx).count(), after.iter().take_while(|at| **at <= r.end_char_idx).count());
    r.inner_slot_count.clamp(sure, most)
}

/// 컨트롤마다의 글 자리. 글이 없는 문단에서 rhwp는 자리 대신 컨트롤의 차례를 답하므로 글의 끝을 넘지 않게 한다.
fn spots(p: &Paragraph) -> Vec<usize> {
    let len = p.text.chars().count();
    p.control_text_positions().into_iter().map(|at| at.min(len)).collect()
}

/// 문단을 나눈 뒤, 옆 문단으로 간 것을 아직 세고 있는 필드의 품은 수를 맞춘다.
pub(super) fn recount(p: &mut Paragraph) {
    let positions = spots(p);
    for r in &mut p.field_ranges {
        r.inner_slot_count = held(r, &positions);
    }
}

/// 컨트롤 `c`를 빼기 전에, 그것을 품은 필드들의 품은 수를 하나씩 줄인다.
pub(super) fn let_go(p: &mut Paragraph, c: usize) {
    let positions = spots(p);
    for r in p.field_ranges.iter_mut().filter(|r| r.control_idx < c) {
        let held = held(r, &positions);
        if c <= r.control_idx + held {
            r.inner_slot_count = held - 1;
        }
    }
}

/// 문단의 끝을 넘었거나 뒤의 구간보다 뒤에서 시작하는 글자 모양 구간을 뺀다. rhwp는 문단의 끝까지 지울 때 지운 글 앞에 표지가 남아 있으면 지운 글의
/// 구간을 옛 자리에 둔다. 거기에 문단을 이으면 구간의 차례가 뒤바뀌고, 뒤바뀐 구간은 읽는 쪽마다 다르게 읽어 저장 검증이 거절한다.
pub(super) fn drop_stray_runs(p: &mut Paragraph) {
    let mut next = p.char_count.saturating_sub(1);
    for i in (1..p.char_shapes.len()).rev() {
        if p.char_shapes[i].start_pos > next {
            p.char_shapes.remove(i);
        } else {
            next = p.char_shapes[i].start_pos;
        }
    }
}

/// 글을 지운 뒤 문단에 남을 컨트롤의 수와 필드들.
#[derive(Default)]
struct Left {
    controls: usize,
    fields: Vec<Holder>,
}

/// 지운 뒤의 필드: 순번, 지우기 전과 뒤의 품은 수.
struct Holder {
    control: usize,
    was: usize,
    now: usize,
}

impl Left {
    /// 글자 `[a, b)`를 지울 때.
    fn of(p: &Paragraph, a: usize, b: usize) -> Left {
        let positions = spots(p);
        let within = |r: &FieldRange| a <= r.start_char_idx && r.start_char_idx < r.end_char_idx && r.end_char_idx <= b;
        let gone: Vec<usize> = (0..p.controls.len())
            .filter(|&c| match &p.controls[c] {
                Control::Field(f) if is_memo(f) => p.field_ranges.iter().any(|r| r.control_idx == c && within(r)),
                // 자동 번호는 글자 하나를 차지해 그 글자와 함께 사라진다. 새 번호로 시작은 차지하지 않아 남는다.
                Control::AutoNumber(_) => positions.get(c).is_some_and(|at| (a..b).contains(at)),
                _ => false,
            })
            .collect();
        let among = |from: usize, to: usize| gone.iter().filter(|c| (from..to).contains(*c)).count();
        let kept = p.field_ranges.iter().filter(|r| !gone.contains(&r.control_idx));
        let fields = kept.map(|r| {
            let (c, was) = (r.control_idx, r.inner_slot_count);
            let held = if gone.is_empty() { was } else { held(r, &positions) };
            Holder { control: c - among(0, c), was, now: held - among(c + 1, c + 1 + held) }
        });
        Left { controls: p.controls.len() - gone.len(), fields: fields.collect() }
    }

    /// 뒤에 `next`를 이어 붙인 것.
    fn then(mut self, next: Left) -> Left {
        self.fields.extend(next.fields.into_iter().map(|f| Holder { control: self.controls + f.control, ..f }));
        self.controls += next.controls;
        self
    }
}

/// 넣은 글(`at`부터 `n`글자)을 도로 지우는 `run`. 그동안 바로 그 글만 걸린 메모는 메모가 아닌 필드로 둔다: rhwp의 지우기는 걸린 글이 없어진 메모를
/// 함께 지우는데, 그 메모는 글을 넣기 전부터 걸린 글이 없었다(채우지 않은 누름틀이나 그림만 감싼 메모).
pub(super) fn taking_back<T>(core: &mut DocumentCore, at: &TextPos, n: u32, run: impl FnOnce(&mut DocumentCore) -> T) -> T {
    let typed = (at.offset as usize, (at.offset + n) as usize);
    let bare = |p: &Paragraph| -> Vec<usize> {
        let memo = |c: usize| matches!(p.controls.get(c), Some(Control::Field(f)) if is_memo(f));
        p.field_ranges.iter().filter(|r| (r.start_char_idx, r.end_char_idx) == typed && memo(r.control_idx)).map(|r| r.control_idx).collect()
    };
    let bare = para_at(core, at).map(bare).unwrap_or_default();
    let mut kept = Vec::new();
    for c in bare {
        if let Ok(Some(Control::Field(f))) = look::paragraph_mut(core, at).map(|p| p.controls.get_mut(c)) {
            kept.push((c, std::mem::replace(&mut f.field_type, FieldType::Bookmark), std::mem::take(&mut f.command)));
        }
    }
    let done = run(core);
    for (c, kind, command) in kept {
        if let Ok(Some(Control::Field(f))) = look::paragraph_mut(core, at).map(|p| p.controls.get_mut(c)) {
            (f.field_type, f.command) = (kind, command);
        }
    }
    done
}

/// 본문 `at`부터 `n`글자를 `text`로 바꾼다. 새 글은 옛 글의 글자 모양을 잇는다.
pub(crate) fn replace(core: &mut DocumentCore, at: &TextPos, n: u32, text: &str, spread: Spread) -> Result<(), HwpError> {
    let (s, p, from, n) = (at.section as usize, at.para as usize, at.offset as usize, n as usize);
    core.replace_text_inheriting_char_shapes_native(s, p, from, n, text).map(drop).or_else(|refused| {
        by_hand(core, at, n, spread, |q| q.replace_text_inheriting_char_shapes(from, n, text)).then_some(()).ok_or(refused)
    })
}

/// `at`부터 `n`글자를 모형에서 고치고, 그 문단과 개체 곁의 줄로 짜 둔 빈 문단들의 줄을 다시 잰다. 못 하면 문단들을 되돌려 놓고 거짓.
fn by_hand(core: &mut DocumentCore, at: &TextPos, n: usize, spread: Spread, edit: impl FnOnce(&mut Paragraph) -> usize) -> bool {
    let (s, p) = (at.section as usize, at.para as usize);
    let Some(section) = core.document_mut().sections.get_mut(s) else { return false };
    let paras = &mut section.paragraphs;
    let Some(host) = paras.get(..=p).and_then(|x| x.iter().rposition(|q| q.controls.iter().any(sits_beside_text))) else { return false };
    if paras[p].text.chars().count() < at.offset as usize + n {
        return false;
    }
    let banded = (host..paras.len()).filter(|&i| i != p && paras[i].layout_float_band && is_blank(&paras[i]));
    let before: Vec<(usize, Paragraph)> = std::iter::once(p).chain(banded).map(|i| (i, paras[i].clone())).collect();
    // 줄을 다시 재면 뒤 문단들의 줄 자리도 옮겨 간다.
    let lines: Vec<Vec<LineSeg>> = paras[host..].iter().map(|q| q.line_segs.clone()).collect();
    before.iter().filter(|(_, q)| q.layout_float_band).for_each(|&(i, _)| whole_rows(&mut paras[i]));
    edit(&mut paras[p]);
    // 걸린 글이 없어진 메모는 rhwp의 지우기만 함께 지운다. 메모만 남기느니 거절한다.
    let lost = bare_memos(&paras[p]) > bare_memos(&before[0].1);
    if !lost && before.iter().all(|&(i, _)| core.delete_text_native(s, i, 0, 0).is_ok()) {
        let now = &core.document().sections[s].paragraphs[p];
        if spread == Spread::Allow || is_blank(now) || keeps_width(&before[0].1, now) {
            return true;
        }
    }
    let paras = &mut core.document_mut().sections[s].paragraphs;
    before.into_iter().for_each(|(i, q)| paras[i] = q);
    paras[host..].iter_mut().zip(lines).for_each(|(q, l)| q.line_segs = l);
    if let Err(e) = core.refresh_section_native(s) {
        eprintln!("빛글: 거절한 고침 뒤 구역 다시 맞추기 실패: {e}");
    }
    false
}

/// 글이 없거나 빈칸뿐인가.
fn is_blank(p: &Paragraph) -> bool {
    p.text.chars().all(char::is_whitespace)
}

/// 다시 잰 줄마다 그 차례의 앞 줄과 왼쪽, 너비가 같은가. 개체 곁의 좁은 줄이 넓어졌으면 거짓.
fn keeps_width(was: &Paragraph, now: &Paragraph) -> bool {
    let box_of = |l: &LineSeg| (l.column_start, l.segment_width);
    now.line_segs.len() <= was.line_segs.len() && now.line_segs.iter().zip(&was.line_segs).all(|(a, b)| box_of(a) == box_of(b))
}

/// 개체의 왼쪽과 오른쪽으로 나뉜 줄을 한 줄로 잇는다. 줄을 다시 재면 앞 조각의 표지(tag)를 이어받아, 줄의 끝이라는 표지가 없는 줄이 된다.
fn whole_rows(p: &mut Paragraph) {
    const FIRST: u32 = 1 << 17;
    const LAST: u32 = 1 << 18;
    p.line_segs.dedup_by(|next, row| {
        let same = next.tag & FIRST == 0;
        if same {
            row.tag |= next.tag & LAST;
        }
        same
    });
}

/// 걸린 글이 없는 메모의 수.
fn bare_memos(p: &Paragraph) -> usize {
    let memo = |i: usize| matches!(p.controls.get(i), Some(Control::Field(f)) if is_memo(f));
    p.field_ranges.iter().filter(|f| f.start_char_idx == f.end_char_idx && memo(f.control_idx)).count()
}

/// 방금 줄을 다시 잰 문단 `p`와 함께 한 벌로 짜인 문단들의 끝(그다음 번호).
pub(super) fn laid_with(paras: &[Paragraph], p: usize) -> usize {
    let along = |q: &&Paragraph| q.layout_float_band && band::marked(q) && !q.controls.iter().any(sits_beside_text);
    p + 1 + if paras[p].layout_float_band { paras[p + 1..].iter().take_while(along).count() } else { 0 }
}

/// rhwp가 곁의 줄을 한 벌로 짜는 개체인가(rhwp `control_owns_body_band`와 같은 판정).
fn sits_beside_text(c: &Control) -> bool {
    match c {
        Control::Picture(x) => !x.common.treat_as_char,
        Control::Shape(x) => {
            let common = x.common();
            !common.treat_as_char && matches!(common.text_wrap, TextWrap::Square | TextWrap::Tight | TextWrap::Through)
        }
        _ => false,
    }
}
