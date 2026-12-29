//! 문단을 나눌 때 rhwp가 두고 가는 표시(책갈피, 찾아보기, 숨은 설명, 새 번호, 머리말 따위) 옮기기.
//!
//! rhwp의 나누기(0.9.2 `Paragraph::split_at`)는 표·그림·각주 따위(`edit::is_split_movable`)와 필드만 뒤 글과 함께 새 문단으로 옮긴다.
//! 나머지는 커서 뒤에 있어도 앞 문단 끝에 남기면서, 그것이 차지하던 8칸은 새 문단에 주인 없이 남긴다. 그러면 책갈피가 제 글을 떠나고,
//! 저장본에서는 그 칸이 사라져 뒤 글자의 모양이 밀린다(hwp는 저장본 검증에 걸리고 hwpx는 틀린 채 저장된다).
//!
//! 한/글에서 이 표시들은 글자 사이에 놓인 글자와 같으므로 제 글을 따라 새 문단으로 간다. 다만 문단이 놓인 쪽에 뜻이 매인 것([`page_bound`])은
//! 새 문단이 다음 쪽으로 넘어가면 그 쪽부터 듣게 되므로 앞 문단에 남기고 새 문단의 빈칸만 닫는다.

use rhwp::model::control::{AutoNumberType, Control, FieldType};
use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::DocumentCore;

use super::edit::{is_split_movable, positions_of, rhwp_err, EndKeep};
use super::error::EngineError;
use super::look::{container, container_mut, sibling};
use super::zone_make::{close_slot, seat, SLOT};
use super::{erase, note_make, slot, zone_edit};
use crate::protocol::TextPos;

/// rhwp의 문단 나누기가 뒤 글과 함께 옮기지 않는 것인가.
fn left_by_split(p: &Paragraph, i: usize) -> bool {
    match &p.controls[i] {
        // 범위가 있는 필드와, 다른 문단에서 끝나는 블록 책갈피의 시작은 옮긴다.
        Control::Field(f) => {
            !p.field_ranges.iter().any(|r| r.control_idx == i) && !(f.field_type == FieldType::Bookmark && f.field_id != 0)
        }
        c => !is_split_movable(c),
    }
}

/// `offset`에서 나누면 앞 문단에 남을, 커서 뒤에 있는 것들의 순번. 커서와 같은 자리의 것은 앞 문단 끝에 남는 것이 맞다.
fn behind(p: &Paragraph, offset: u32) -> Vec<usize> {
    let at = positions_of(p);
    (0..at.len()).filter(|&i| at[i] > offset as usize && left_by_split(p, i)).collect()
}

/// `offset`에서 나누고 다시 합치는 것만으로는 처음으로 돌아오지 않는 문단인가. 표시가 커서 뒤에 있거나, 커서 자리에서 표시보다 앞에 놓인
/// 표·각주 따위가 뒤 문단으로 가면(다시 합칠 때 표시 뒤에 선다) 그렇다.
pub(super) fn strays(p: &Paragraph, offset: u32) -> bool {
    let at = positions_of(p);
    let here = |i: &usize| at[*i] == offset as usize;
    let crossed = (0..at.len()).filter(here).skip_while(|&i| left_by_split(p, i)).any(|i| left_by_split(p, i));
    crossed || !behind(p, offset).is_empty()
}

/// 문단이 놓인 쪽에 뜻이 매인 것인가.
fn page_bound(c: &Control) -> bool {
    match c {
        Control::NewNumber(n) => n.number_type == AutoNumberType::Page,
        Control::SectionDef(_)
        | Control::ColumnDef(_)
        | Control::Header(_)
        | Control::Footer(_)
        | Control::PageNumberPos(_)
        | Control::PageHide(_)
        | Control::PageNumCtrl(_) => true,
        _ => false,
    }
}

/// 문단 `at`을 글 자리 `at.offset`에서 나누는 `split` 뒤에, rhwp가 두고 간 표시를 제자리에 놓는다. 빈 누름틀로 끝나는 문단을 그 끝에서
/// 나누면(되돌리기가 아니면) 앞 문단은 그대로 두고 빈 문단만 뒤에 만든다.
pub(super) fn carrying<T>(
    core: &mut DocumentCore,
    at: &TextPos,
    keep: EndKeep,
    split: impl FnOnce(&mut DocumentCore) -> Result<T, EngineError>,
) -> Result<T, EngineError> {
    let para = at.cell.last().map_or(at.para, |step| step.para) as usize;
    let p = container(core, at)?.get(para).ok_or_else(EngineError::bad_position)?;
    let mut left = behind(p, at.offset);
    if !left.is_empty() && !positions_of(p).is_sorted() {
        return Err(EngineError::edit_failed("나누기: 컨트롤의 차례가 글 자리와 다름"));
    }
    // rhwp의 hwpx 읽기는 숨은 설명이 놓인 자리를 적어 두지 않는다(0.9.2 `parse_ctrl`). 그 문단에서는 다른 표시의 자리도 한 칸씩 밀려 보인다.
    let comment = |i: &usize| matches!(p.controls[*i], Control::HiddenComment(_));
    if core.document().layout_profile().hwpx_container() && (0..p.controls.len()).any(|i| comment(&i)) {
        if !left.iter().all(comment) {
            return Err(EngineError::edit_failed("나누기: 숨은 설명이 있는 문단의 표시 자리를 알 수 없음"));
        }
        left.clear();
    }
    let whole = (keep != EndKeep::Nothing && slot::ends_empty(p, at.offset)).then(|| p.clone());
    let done = split(core)?;
    if let Some(back) = container_mut(core, at)?.get_mut(para + 1) {
        erase::recount(back);
    }
    if left.is_empty() && whole.is_none() {
        return Ok(done);
    }
    let Some([front, back]) = container_mut(core, at)?.get_mut(para..para + 2) else {
        return Err(EngineError::edit_failed("나누기: 새 문단이 없음"));
    };
    match whole {
        Some(was) => stay(front, back, was),
        None => hand_over(front, back, &left)?,
    }
    // rhwp는 표시가 빠진 채 새 문단의 줄을 쟀다: 뒤에 있는 그림이나 수식이 표시의 자리에 있는 것으로 세었다.
    let next = sibling(at, para as u32 + 1);
    if zone_edit::is_in(core, at) {
        zone_edit::insert_lined(core, &next, "", None)?;
    } else {
        note_make::reflow(core, &next)?;
        if !at.cell.is_empty() {
            // 칸에서는 구역을 통째로 다시 조판하지 않는다. rhwp는 글자처럼 놓인 표의 높이와 그 줄, 뒤 문단의 자리를 배치 끝에서 맞추는데,
            // 고친 문단을 표시해 둔 때만 한다. 다시 조판하면 그 표시가 지워진다.
            return Ok(done);
        }
    }
    // 두 문단의 컨트롤 순번이 달라졌다. rhwp가 쪽마다 적어 둔 순번(머리말, 표)을 다시 모은다.
    core.refresh_section_native(at.section as usize).map_err(rhwp_err("나누기: 구역 다시 맞추기"))?;
    Ok(done)
}

/// 앞 문단을 나누기 전 모습(`was`)으로 되돌리고, 뒤 문단은 마지막 모양을 이은 빈 문단으로 만든다.
fn stay(front: &mut Paragraph, back: &mut Paragraph, was: Paragraph) {
    let char_shape_id = was.char_shapes.last().map_or(0, |run| run.char_shape_id);
    let msb = front.char_count_msb;
    *front = was;
    front.char_count_msb = msb;
    back.controls.clear();
    back.ctrl_data_records.clear();
    back.field_ranges.clear();
    // 책갈피는 rhwp가 나눈 자리에서 두 문단에 걸쳐 둔다. 앞 문단이 되찾았으므로 뒤 문단의 끝은 짝이 없다.
    back.orphan_field_ends.clear();
    back.title_marks.clear();
    back.markpen_marks.clear();
    back.range_tags.clear();
    back.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id }];
    back.char_count = 1;
    back.control_mask = 0;
    back.has_para_text = false;
}

/// `front`의 끝에 남은 것들(나누기 전 순번이 `left`)을 `back`의 제자리로 옮기고, 쪽에 매인 것은 `front` 끝에 되돌려 놓는다.
fn hand_over(front: &mut Paragraph, back: &mut Paragraph, left: &[usize]) -> Result<(), EngineError> {
    let odd = || EngineError::edit_failed("나누기: 남은 표시를 찾지 못함");
    let kept = front.controls.len().checked_sub(left.len()).ok_or_else(odd)?;
    front.align_ctrl_data_records();
    let records = front.ctrl_data_records.split_off(kept);
    let marks: Vec<_> = front.controls.drain(kept..).zip(records).collect();
    front.char_count = front.char_count.saturating_sub(SLOT * left.len() as u32);
    let mut stay = Vec::new();
    for (&i, (c, data)) in left.iter().zip(marks) {
        // 앞서 앞 문단으로 되돌리기로 한 것도 지금은 뒤 문단에 있다. 그래서 순번은 나누기 전 차례 그대로 센다.
        let to = i.checked_sub(kept).filter(|to| *to <= back.controls.len()).ok_or_else(odd)?;
        if page_bound(&c) {
            stay.push(to);
        }
        // 칸은 rhwp가 뒤 문단에 남겨 두었다. 글 끝에 있던 것은 칸이 글 뒤에 있어 자리가 필요 없다.
        seat(back, to, c);
        back.ctrl_data_records[to] = data;
        back.char_count += SLOT;
    }
    for (n, i) in stay.into_iter().enumerate() {
        let i = i - n;
        let data = back.ctrl_data_records[i].take();
        front.controls.push(close_slot(back, i));
        front.ctrl_data_records.push(data);
        front.char_count += SLOT;
    }
    // 빈 글 레코드를 남기면 한/글이 파일이 손상되었다고 한다.
    front.has_para_text = !front.text.is_empty() || !front.controls.is_empty();
    Ok(())
}
