//! 문단을 나눌 때 rhwp가 두고 가는 표시(책갈피, 찾아보기, 숨은 설명, 새 번호, 머리말 따위) 옮기기.
//!
//! rhwp의 나누기(0.9.2 `Paragraph::split_at`)는 표·그림·각주 따위(`edit::is_split_movable`)와 필드만 뒤 글과 함께 새 문단으로 옮긴다.
//! 나머지는 커서 뒤에 있어도 앞 문단 끝에 남기면서, 그것이 차지하던 8칸은 새 문단에 주인 없이 남긴다. 그러면 책갈피가 제 글을 떠나고,
//! 저장본에서는 그 칸이 사라져 뒤 글자의 모양이 밀린다(hwp는 저장본 검증에 걸리고 hwpx는 틀린 채 저장된다).
//!
//! 한/글에서 이 표시들은 글자 사이에 놓인 글자와 같으므로 제 글을 따라 새 문단으로 간다. 다만 문단이 놓인 쪽에 뜻이 매인 것([`page_bound`])은
//! 새 문단이 다음 쪽으로 넘어가면 그 쪽부터 듣게 되므로 앞 문단에 남기고 새 문단의 빈칸만 닫는다.
//!
//! 용지나 쪽에서 자리를 센 둘러싸기 개체도 앞 문단에 남긴다([`pinned`]). 개체는 어느 문단에 달렸든 같은 곳에 놓이는데, rhwp는 개체가 달린 문단보다
//! 앞의 줄을 깎지 못한다. 뒤 문단으로 보내면 앞 문단의 글이 개체 뒤로 들어가 읽을 수 없다.

use rhwp::model::control::{AutoNumberType, Control, FieldType};
use rhwp::model::paragraph::{CharShapeRef, FieldRange, Paragraph};
use rhwp::model::shape::VertRelTo;
use rhwp::DocumentCore;

use super::band::{common, floats};
use super::edit::{is_split_movable, positions_of, rhwp_err, EndKeep};
use super::error::EngineError;
use super::look::{container, container_mut, sibling};
use super::zone_make::{close_slot, seat, SLOT};
use super::{ends, erase, note_make, slot, zone_edit};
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
pub(super) fn behind(p: &Paragraph, offset: u32) -> Vec<usize> {
    let at = positions_of(p);
    (0..at.len()).filter(|&i| at[i] > offset as usize && left_by_split(p, i)).collect()
}

/// `offset`에서 나누고 다시 합치는 것만으로는 처음으로 돌아오지 않는 문단인가. 표시가 커서 뒤에 있거나, 커서 자리에서 표시보다 앞에 놓인
/// 표·각주 따위가 뒤 문단으로 가면(다시 합칠 때 표시 뒤에 선다) 그렇다.
pub(super) fn strays(p: &Paragraph, offset: u32) -> bool {
    let at = positions_of(p);
    let here = |i: &usize| at[*i] == offset as usize;
    let crossed = (0..at.len()).filter(here).skip_while(|&i| left_by_split(p, i)).any(|i| left_by_split(p, i));
    crossed || !behind(p, offset).is_empty() || !pinned(p, offset).is_empty()
}

/// `offset`에서 나누면 뒤 문단으로 갈, 용지나 쪽에서 자리를 센 둘러싸기 개체의 순번. 필드(그림에 건 링크 따위)가 품은 것은 필드를 따라간다.
fn pinned(p: &Paragraph, offset: u32) -> Vec<usize> {
    let on_page = |c: &Control| floats(c) && common(c).is_some_and(|c| matches!(c.vert_rel_to, VertRelTo::Paper | VertRelTo::Page));
    if !p.controls.iter().any(on_page) {
        return Vec::new();
    }
    let at = positions_of(p);
    let held = |i: usize| p.field_ranges.iter().any(|r| r.control_idx < i && (i <= r.control_idx + r.inner_slot_count || r.start_char_idx <= at[i] && at[i] < r.end_char_idx));
    (0..at.len()).filter(|&i| at[i] >= offset as usize && on_page(&p.controls[i]) && !held(i)).collect()
}

/// 두 문단에 걸칠 수 있는 필드(블록 책갈피)인가.
fn spans(c: &Control) -> bool {
    matches!(c, Control::Field(f) if f.field_type == FieldType::Bookmark && f.field_id != 0)
}

/// `at`에서 나눌 때 뒤로 갈 필드가 품은 빈 블록 책갈피를 rhwp가 블록 책갈피로 보지 않게 한다. 그 번호들을 돌려준다.
fn veil(core: &mut DocumentCore, at: &TextPos) -> Result<Vec<u32>, EngineError> {
    let para = at.cell.last().map_or(at.para, |step| step.para) as usize;
    let p = container_mut(core, at)?.get_mut(para).ok_or_else(EngineError::bad_position)?;
    let cut = at.offset as usize;
    let empty = |r: &FieldRange| [r.start_char_idx, r.end_char_idx] == [cut; 2];
    let goes = |r: &FieldRange| r.start_char_idx == cut && !(empty(r) && spans(&p.controls[r.control_idx]));
    let held = |c: usize| p.field_ranges.iter().any(|r| r.control_idx < c && c <= r.control_idx + r.inner_slot_count && goes(r));
    let inner: Vec<usize> = p.field_ranges.iter().filter(|r| empty(r) && spans(&p.controls[r.control_idx]) && held(r.control_idx)).map(|r| r.control_idx).collect();
    let hide = |c: usize| match &mut p.controls[c] {
        Control::Field(f) => {
            f.field_type = FieldType::Unknown;
            Some(f.field_id)
        }
        _ => None,
    };
    Ok(inner.into_iter().filter_map(hide).collect())
}

/// [`veil`]로 가린 것을 되돌린다.
fn unveil(core: &mut DocumentCore, at: &TextPos, ids: &[u32]) -> Result<(), EngineError> {
    if ids.is_empty() {
        return Ok(());
    }
    let para = at.cell.last().map_or(at.para, |step| step.para) as usize;
    for c in container_mut(core, at)?.iter_mut().skip(para).take(2).flat_map(|p| &mut p.controls) {
        match c {
            Control::Field(f) if f.field_type == FieldType::Unknown && ids.contains(&f.field_id) => f.field_type = FieldType::Bookmark,
            _ => {}
        }
    }
    Ok(())
}

/// 첫 글자 앞의 칸이 거기 놓인 표지들보다 모자라면 그만큼 늘린다.
fn open_front(p: &mut Paragraph) {
    let Some(&first) = p.char_offsets.first() else { return };
    let begins = |c: usize| p.field_ranges.iter().find(|r| r.control_idx == c).map(|r| r.start_char_idx);
    let marks = positions_of(p).into_iter().enumerate().filter(|&(c, at)| begins(c).unwrap_or(at) == 0).count()
        + p.field_ranges.iter().filter(|r| r.end_char_idx == 0).count()
        + p.orphan_field_ends.iter().filter(|e| e.char_idx == 0).count()
        + p.title_marks.iter().filter(|m| m.char_idx == 0).count();
    let short = (SLOT * marks as u32).saturating_sub(first);
    let push = |x: &mut u32| *x += short * u32::from(*x > 0);
    p.char_offsets.iter_mut().for_each(|x| *x += short);
    p.char_shapes.iter_mut().for_each(|r| push(&mut r.start_pos));
    p.range_tags.iter_mut().for_each(|t| {
        push(&mut t.start);
        push(&mut t.end);
    });
    p.markpen_marks.iter_mut().filter_map(|m| m.utf16_pos.as_mut()).for_each(push);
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
    // Enter로 나눌 때만 남긴다. 되돌리며 나눌 때는 받은 자리로 가야 하고, 쪽을 나누면 앞 문단의 글이 개체와 다른 쪽에 있어 가리지 않는다.
    // 표지가 갈린 문단에서는 순번을 믿을 수 없어 두고 본다.
    let stays = if keep != EndKeep::Inline || !at.cell.is_empty() || !left.is_empty() || whole.is_some() { Vec::new() } else { pinned(p, at.offset) };
    let last = p.controls.len();
    // 글이 비워진 블록 책갈피는 시작이 앞에, 끝이 뒤에 간다. 그 안에 있던 것까지 뒤로 가면 rhwp는 끝의 칸을 빼놓는다.
    let hollow = p.field_ranges.iter().any(|r| [r.start_char_idx, r.end_char_idx] == [at.offset as usize; 2] && r.inner_slot_count > 0 && spans(&p.controls[r.control_idx]));
    // 뒤로 갈 필드가 품은 빈 블록 책갈피는 그 필드와 함께 간다. rhwp는 그런 것도 시작만 앞에 남겨 바깥 필드의 시작이 앞 문단의 책갈피보다 뒤로 간다.
    let veiled = veil(core, at)?;
    let done = split(core);
    unveil(core, at, &veiled)?;
    let done = done?;
    // rhwp는 갈린 필드가 품은 수를 0으로 둔다. 링크와 그 안의 메모처럼 함께 끝나게 되면 바깥 것부터 닫혀 적힌다.
    if let Some(front) = container_mut(core, at)?.get_mut(para) {
        erase::recount(front);
        ends::order(front);
    }
    if let Some(back) = container_mut(core, at)?.get_mut(para + 1) {
        erase::recount(back);
        if hollow {
            open_front(back);
        }
    }
    if left.is_empty() && whole.is_none() && stays.is_empty() {
        return Ok(done);
    }
    let Some([front, back]) = container_mut(core, at)?.get_mut(para..para + 2) else {
        return Err(EngineError::edit_failed("나누기: 새 문단이 없음"));
    };
    match whole {
        Some(was) => stay(front, back, was),
        None if stays.is_empty() => hand_over(front, back, &left)?,
        None => {
            // 뒤 문단의 것은 나누기 전 목록의 끝에서부터 센 자리가 같다.
            let gone = last.checked_sub(back.controls.len()).ok_or_else(|| EngineError::edit_failed("나누기: 개체의 차례"))?;
            let here: Vec<usize> = stays.iter().filter_map(|i| i.checked_sub(gone)).filter(|i| back.controls.get(*i).is_some_and(floats)).collect();
            bring_back(front, back, here);
        }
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
    bring_back(front, back, stay);
    Ok(())
}

/// `back`의 컨트롤 `list`(오름차순)를 `front`의 끝으로 옮긴다.
fn bring_back(front: &mut Paragraph, back: &mut Paragraph, list: Vec<usize>) {
    front.align_ctrl_data_records();
    back.align_ctrl_data_records();
    for (n, i) in list.into_iter().enumerate() {
        let i = i - n;
        let data = back.ctrl_data_records[i].take();
        front.controls.push(close_slot(back, i));
        front.ctrl_data_records.push(data);
        front.char_count += SLOT;
    }
    // 빈 글 레코드를 남기면 한/글이 파일이 손상되었다고 한다.
    front.has_para_text = !front.text.is_empty() || !front.controls.is_empty();
}
