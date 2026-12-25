//! 본문 글 지우기와 바꾸기. 글자와 나란히 놓인 그림·도형의 곁에서도 된다.
//!
//! rhwp는 그런 개체 곁의 글을 고칠 때 곁의 줄들을 한 벌로 다시 짠다. 고친 뒤 그 줄들이 개체의 끝에 닿지 못하고 글도 없으면(그 뒤로 글이 없는
//! 자리의 마지막 글을 지우면) 짤 수 없다고 거절하고 문서는 그대로 둔다. 처음부터 글이 없는 그런 문서는 보통 줄로 짠다. 그래서 거절되면
//! 글을 모형에서 먼저 고친 뒤 줄을 다시 재게 한다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::TextWrap;
use rhwp::{DocumentCore, HwpError};

use super::memo::is_memo;
use crate::protocol::TextPos;

/// 본문 `at`부터 `n`글자를 지운다. 같은 자리의 개체는 남는다.
pub(crate) fn delete(core: &mut DocumentCore, at: &TextPos, n: u32) -> Result<(), HwpError> {
    let (s, p, from, n) = (at.section as usize, at.para as usize, at.offset as usize, n as usize);
    core.delete_text_native(s, p, from, n).map(drop).or_else(|refused| {
        by_hand(core, at, n, |q| q.delete_text_at_removing_owned_controls(from, n)).then_some(()).ok_or(refused)
    })
}

/// 본문 `at`부터 `n`글자를 `text`로 바꾼다. 새 글은 옛 글의 글자 모양을 잇는다.
pub(crate) fn replace(core: &mut DocumentCore, at: &TextPos, n: u32, text: &str) -> Result<(), HwpError> {
    let (s, p, from, n) = (at.section as usize, at.para as usize, at.offset as usize, n as usize);
    core.replace_text_inheriting_char_shapes_native(s, p, from, n, text).map(drop).or_else(|refused| {
        by_hand(core, at, n, |q| q.replace_text_inheriting_char_shapes(from, n, text)).then_some(()).ok_or(refused)
    })
}

/// `at`부터 `n`글자를 모형에서 고치고, 그 문단과 개체 곁의 줄로 짜 둔 문단들의 줄을 다시 잰다. 못 하면 문단들을 되돌려 놓고 거짓.
fn by_hand(core: &mut DocumentCore, at: &TextPos, n: usize, edit: impl FnOnce(&mut Paragraph) -> usize) -> bool {
    let (s, p) = (at.section as usize, at.para as usize);
    let Some(section) = core.document_mut().sections.get_mut(s) else { return false };
    let paras = &mut section.paragraphs;
    let Some(host) = paras.get(..=p).and_then(|x| x.iter().rposition(|q| q.controls.iter().any(sits_beside_text))) else { return false };
    if paras[p].text.chars().count() < at.offset as usize + n {
        return false;
    }
    let banded = (host..paras.len()).filter(|&i| i != p && paras[i].layout_float_band);
    let before: Vec<(usize, Paragraph)> = std::iter::once(p).chain(banded).map(|i| (i, paras[i].clone())).collect();
    before.iter().filter(|(_, q)| q.layout_float_band).for_each(|&(i, _)| whole_rows(&mut paras[i]));
    edit(&mut paras[p]);
    // 걸린 글이 없어진 메모는 rhwp의 지우기만 함께 지운다. 메모만 남기느니 거절한다.
    let lost = bare_memos(&paras[p]) > bare_memos(&before[0].1);
    if !lost && before.iter().all(|&(i, _)| core.delete_text_native(s, i, 0, 0).is_ok()) {
        return true;
    }
    let paras = &mut core.document_mut().sections[s].paragraphs;
    before.into_iter().for_each(|(i, q)| paras[i] = q);
    false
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
