//! 고른 글에 메모를 단다(`EditCmd::AddMemo`). hwp와 hwpx의 본문과 본문 최상위 표의 칸만 받는다. 고치기와 지우기는 `memo_change.rs`다.
//!
//! - 넣기는 rhwp가 한다(`insert_memo_at`). 그런데 rhwp는 걸린 문단의 줄을 다시 접고 뒤 문단들의 자리까지 옮긴다. 메모는 너비가 없어 줄이
//!   바뀔 까닭이 없으므로, 떠 둔 줄 배치를 되살린다(`restore`): 걸린 문단은 줄 시작만 밀고 뒤 문단은 그대로 둔다. 그래야 고치지 않은
//!   문단이 저장본에서 원본 바이트로 남는다.
//! - 넣은 메모의 칸들은 한컴 저장본의 값에 맞춘다(`dress`).
//! - 줄이 그대로여도 rhwp가 문단에 컨트롤이 있는지에 따라 글자를 다르게 놓는 문서가 있다. 넣기 앞뒤의 글자 자리를 견줘(`Near`) 하나라도
//!   움직이면 되돌리고 `PART_LOCKED`로 답한다(`DocEngine::apply_held`).
//! - 줄이 저장본에 남지 않는 문단(파일에 줄이 없거나 방금 고친 것)은 다시 열 때 rhwp가 메모의 표지까지 넣고 줄을 나눈다. 그런 문단이면
//!   저장해 보고 다시 연 모습도 견준다.
//! - 되돌리기는 명령 전 문서 사본(`Undo::Snapshot`)이다. 시각은 처음 실행할 때 명령에 적어(`stamp`) 다시 하기가 같은 메모를 만든다.

use rhwp::model::control::{Bookmark, Control, Field};
use rhwp::model::paragraph::{CharShapeRef, FieldRange, Paragraph};
use rhwp::DocumentCore;

use super::edit::{self, rhwp_err, Applied};
use super::journal::EditJournal;
use super::memo::is_memo;
use super::note_make::host_mut;
use super::page_break::with_snapshot_of;
use super::place::{may_be_on, page_range};
use super::zone::{self, Zone};
use super::zone_make::keeps_lines;
use super::{ends, gap, zone_edit, DocEngine, EngineError};
use crate::preserve::unpen;
use crate::preserve::verify::{look_pages, looks_alike, on_the_same_lines, PageLook};
use crate::preserve::{Highest, PreserveBase};
use crate::protocol::{DocFormat, EditCmd, ErrorCode, NoMemo, TextPos};

/// 메모 글의 길이(글자). 목록이 보여 주는 만큼이다(`memo.rs`의 `TEXT_MAX`).
pub(super) const TEXT_MAX: usize = 4_000;
/// 글쓴이의 길이(UTF-16). rhwp의 상한과 같다.
const AUTHOR_MAX: usize = 64;
/// 한컴 저장본의 메모가 모두 쓰는 `fieldid`.
const FIELD_ID: u32 = 623_209_829;
/// 메모 모양을 따로 정하지 않았다는 값(명령의 둘째 칸). 한컴 저장본이 모두 이 값이다.
const NO_SHAPE: &str = "65535";
/// 번호를 가린 표지의 이름. 파일에는 남지 않는다.
const VEIL: &str = "\u{1}번호";
/// 1601년(FILETIME의 처음)부터 1970년까지의 ms.
const EPOCH_MS: u64 = 11_644_473_600_000;

fn bad(why: &str) -> EngineError {
    EngineError::new(ErrorCode::BadArgs, why)
}

/// 앞뒤의 빈 줄(빈칸뿐인 줄도)을 뗀 글.
pub(super) fn trimmed(text: &str) -> &str {
    let mut lines = text.split_inclusive('\n').scan(0, |at, line| {
        let from = *at;
        *at += line.len();
        Some((from, line.trim_end_matches('\n')))
    });
    let mut full = lines.by_ref().filter(|(_, line)| !line.trim().is_empty());
    let Some((from, first)) = full.next() else { return "" };
    let (last, line) = full.last().unwrap_or((from, first));
    &text[from..last + line.len()]
}

/// 처음 실행할 명령: 글의 앞뒤 빈 줄을 떼고, 다는 것이면 시각을 적는다. 기록에 이 명령이 남는다. 메모를 달거나 고치는 명령 하나가 아니면 `None`.
pub(super) fn stamp(cmds: &[EditCmd], now_ms: u64) -> Option<EditCmd> {
    if let [EditCmd::SetMemo { at, number, text }] = cmds {
        return Some(EditCmd::SetMemo { at: at.clone(), number: *number, text: trimmed(text).to_string() });
    }
    let [EditCmd::AddMemo { start, end, text, author, time }] = cmds else { return None };
    let (start, end, text, author) = (start.clone(), end.clone(), trimmed(text).to_string(), author.clone());
    Some(EditCmd::AddMemo { start, end, text, author, time: time.or(Some(now_ms)) })
}

/// 저장본에 적을 수 없는 글자인가.
pub(super) fn lost(c: char) -> bool {
    matches!(c, '\u{FFFC}' | '\u{FFFE}' | '\u{FFFF}')
}

/// 메모 글의 검사. 저장본에 적을 수 없는 글자는 받지 않는다: 저장할 때 빠지면 저장본의 메모가 화면의 것과 다르다.
pub(super) fn check_text(text: &str) -> Result<(), EngineError> {
    let text = trimmed(text);
    if text.is_empty() || text.chars().count() > TEXT_MAX {
        return Err(bad("메모의 글은 1~4,000자"));
    }
    if text.chars().any(|c| lost(c) || (c.is_control() && !matches!(c, '\n' | '\t'))) {
        return Err(bad("메모에 적을 수 없는 글자"));
    }
    Ok(())
}

/// 문서를 보지 않는 검사.
pub(super) fn precheck(start: &TextPos, end: &TextPos, text: &str, author: &str) -> Result<(), EngineError> {
    if !same_para(start, end) || start.offset >= end.offset {
        return Err(bad("메모는 한 문단 안의 글에 단다"));
    }
    check_text(text)?;
    if author.chars().any(|c| lost(c) || c.is_control()) {
        return Err(bad("메모를 단 사람의 이름에 적을 수 없는 글자"));
    }
    // rhwp는 이 글자들을 버린다(명령의 칸을 나누는 글자다).
    if author.trim().chars().filter(|c| !matches!(c, '/' | '\\' | ';')).map(char::len_utf16).sum::<usize>() > AUTHOR_MAX {
        return Err(bad("메모를 단 사람의 이름이 너무 김"));
    }
    Ok(())
}

/// 문서에 맞는 명령인가(`edit::validate`가 자리의 종류를 본 뒤).
pub(super) fn validate(core: &DocumentCore, start: &TextPos, end: &TextPos) -> Result<(), EngineError> {
    if !holds(core, start) {
        // 없는 자리가 아니라 메모를 달지 않는 자리면(안쪽 표의 칸) 그렇게 답한다.
        zone::zone_of(core, start)?;
        return Err(EngineError::zone_unsupported());
    }
    let len = host(core, start).ok_or_else(EngineError::bad_position)?.text.chars().count();
    if end.offset as usize > len { Err(EngineError::bad_position()) } else { Ok(()) }
}

pub(super) fn same_para(a: &TextPos, b: &TextPos) -> bool {
    TextPos { offset: b.offset, ..a.clone() } == *b
}

/// 메모를 다는 자리인가: 본문이나 본문 최상위 표의 칸.
pub(super) fn holds(core: &DocumentCore, pos: &TextPos) -> bool {
    match zone::zone_of(core, pos) {
        Ok(Zone::Body) => true,
        Ok(Zone::Cell) => pos.cell.len() == 1,
        _ => false,
    }
}

pub(super) fn host<'a>(core: &'a DocumentCore, pos: &TextPos) -> Option<&'a Paragraph> {
    zone::paragraphs(core, pos).ok()?.get(pos.cell.last().map_or(pos.para, |s| s.para) as usize)
}

/// 문단의 `[start, end)`가 이미 달린 메모와 겹치는가. 맞닿은 것은 겹치지 않는다.
fn taken(p: &Paragraph, start: u32, end: u32) -> bool {
    p.field_ranges.iter().any(|r| {
        let memo = matches!(p.controls.get(r.control_idx), Some(Control::Field(f)) if is_memo(f));
        memo && (start as usize) < r.end_char_idx && r.start_char_idx < end as usize
    })
}

/// 문단의 `[start, end)`가 어느 필드와 엇갈리는가(한쪽만 물린다). hwp의 끝 표지는 어느 필드의 것인지 적지 않고 가장 가까운 시작을 닫으므로,
/// 엇갈린 메모는 다시 열 때 다른 필드와 짝이 바뀐다. 다른 문단에서 끝나는 필드가 그 안에서 시작해도 그렇다.
fn crossed(p: &Paragraph, start: u32, end: u32) -> bool {
    crossed_by(p, start, end, |_| true)
}

/// `crossed`와 같되 `of`가 고른 컨트롤의 필드만 본다.
pub(super) fn crossed_by(p: &Paragraph, start: u32, end: u32, of: impl Fn(usize) -> bool) -> bool {
    let (a, b) = (start as usize, end as usize);
    let half = |x: usize, y: usize| (x < a && a < y && y < b) || (a < x && x < b && b < y);
    let open = |c: usize| matches!(p.controls[c], Control::Field(_)) && !p.field_ranges.iter().any(|r| r.control_idx == c);
    p.field_ranges.iter().filter(|r| of(r.control_idx)).any(|r| half(r.start_char_idx, r.end_char_idx))
        || edit::positions_of(p).into_iter().enumerate().any(|(c, x)| open(c) && of(c) && half(x, usize::MAX))
}

/// 자동 번호(각주의 번호, 머리말의 쪽 번호)를 글자 없는 표지로 바꾼 문단과, 있던 번호들(글자의 자리, 컨트롤). 번호는 글자 하나를 차지하며 8칸을
/// 쓰므로 그 글자만 빼면 여느 컨트롤과 같고, 글 흐름의 칸은 하나도 바뀌지 않는다. rhwp는 번호가 든 문단에 표지를 끼우지 않는다.
fn veil(p: &Paragraph) -> (Paragraph, Vec<(usize, Control)>) {
    let mut p = p.clone();
    let spots = edit::positions_of(&p);
    let mut numbers = Vec::new();
    for (c, at) in p.controls.iter_mut().zip(spots) {
        if matches!(c, Control::AutoNumber(_)) && at < p.char_offsets.len() {
            numbers.push((at, std::mem::replace(c, Control::Bookmark(Bookmark { name: VEIL.into() }))));
        }
    }
    for (at, _) in numbers.iter().rev() {
        p.text = p.text.chars().enumerate().filter(|(i, _)| i != at).map(|(_, c)| c).collect();
        p.char_offsets.remove(*at);
        shift(&mut p, |x| x - usize::from(x > *at));
    }
    (p, numbers)
}

/// `veil`을 물린다.
fn unveil(p: &mut Paragraph, numbers: Vec<(usize, Control)>) {
    let mut veils: Vec<usize> = (0..p.controls.len()).filter(|&c| matches!(&p.controls[c], Control::Bookmark(b) if b.name == VEIL)).collect();
    veils.truncate(numbers.len());
    for ((at, number), c) in numbers.into_iter().zip(veils) {
        // 글자의 칸은 바로 앞 글자의 끝에 그 앞의 표지들을 더한 자리다. 표지는 저마다 8칸이고 번호의 것이 마지막이다.
        let next = p.char_offsets.get(at).copied().unwrap_or(p.char_count.saturating_sub(1));
        let after = edit::positions_of(p).iter().skip(c + 1).take_while(|x| **x <= at).count() as u32;
        let ends = p.field_ranges.iter().filter(|r| r.end_char_idx == at && r.start_char_idx < at).count() as u32;
        p.controls[c] = number;
        p.text = p.text.chars().take(at).chain([' ']).chain(p.text.chars().skip(at)).collect();
        p.char_offsets.insert(at, next.saturating_sub(8 * (after + ends + 1)));
        shift(p, |x| x + usize::from(x > at));
    }
}

/// 필드의 범위(글자 순번)를 옮긴다.
fn shift(p: &mut Paragraph, to: impl Fn(usize) -> usize) {
    for r in &mut p.field_ranges {
        (r.start_char_idx, r.end_char_idx) = (to(r.start_char_idx), to(r.end_char_idx));
    }
}

/// 링크를 거는 문단인가: `takes`와 같되 자동 번호가 있어도 된다([`veil`]).
pub(super) fn ties(p: &Paragraph) -> bool {
    takes(p) || takes(&veil(p).0)
}

/// rhwp가 메모를 넣는 문단인가. rhwp의 `raw_slot_gaps`가 밖에서 부를 수 없어 옮겨 적었다: 글자 사이의 빈 데가 개체와 필드 끝의 자리(8칸씩)로만
/// 차 있고, 그 수가 필드의 범위와 맞아야 끼울 자리를 안다. 표본에서 rhwp의 답과 견준다(`tests/memo_gate.rs`).
pub(super) fn takes(p: &Paragraph) -> bool {
    let odd = |c: &Control| {
        matches!(
            c,
            Control::Hyperlink(_) | Control::AutoNumber(_) | Control::NewNumber(_) | Control::Ruby(_) | Control::CharOverlap(_) | Control::Unknown(_)
        )
    };
    if !p.title_marks.is_empty()
        || !p.orphan_field_ends.is_empty()
        || p.text.contains('\u{FFFC}')
        || p.char_offsets.len() != p.text.chars().count()
        || p.controls.iter().any(odd)
    {
        return false;
    }
    let mut end = 0u32;
    let mut gaps = Vec::with_capacity(p.char_offsets.len() + 1);
    for (&at, c) in p.char_offsets.iter().zip(p.text.chars()) {
        let Some(gap) = at.checked_sub(end).filter(|n| n % 8 == 0) else { return false };
        gaps.push(gap as usize / 8);
        end = at + if c == '\t' { 8 } else { c.len_utf16() as u32 };
    }
    let Some(tail) = (p.controls.len() + p.field_ranges.len()).checked_sub(gaps.iter().sum()) else { return false };
    gaps.push(tail);
    let (mut slots, mut placed) = (0, 0);
    gaps.into_iter().enumerate().all(|(at, n)| {
        slots += n;
        let ranges = || p.field_ranges.iter();
        let ends = ranges().filter(|r| r.end_char_idx <= at).count();
        let begun = ranges().filter(|r| r.start_char_idx <= at).map(|r| r.control_idx + 1).max().unwrap_or(0);
        let next = ranges().filter(|r| r.start_char_idx > at).map(|r| r.control_idx).min().unwrap_or(p.controls.len());
        let was = placed;
        slots.checked_sub(ends).is_some_and(|now| {
            placed = now;
            now >= was && begun <= now && now <= next
        })
    })
}

// ---- 줄 지키기 ----

/// 줄 배치와 그에 딸린 칸들. rhwp의 `Paragraph::invalidate_layout_inputs`와 줄 접기가 바꾸는 것 모두다.
fn put_layout(p: &mut Paragraph, was: &Paragraph) {
    p.line_segs = was.line_segs.clone();
    p.stored_text_partition_dirty = was.stored_text_partition_dirty;
    p.hwpx_axis_shift = was.hwpx_axis_shift;
    p.layout_space_metrics = was.layout_space_metrics.clone();
    p.layout_float_band = was.layout_float_band;
    p.hwp3_saved_space_corrections = was.hwp3_saved_space_corrections.clone();
    p.layout_object_projection = was.layout_object_projection;
    p.layout_only_fill_lines = was.layout_only_fill_lines;
    p.source_line_seg_vertical_pos = was.source_line_seg_vertical_pos.clone();
    p.rebuilt_source_line_frame = was.rebuilt_source_line_frame;
    p.layout_stored_first_origin = was.layout_stored_first_origin;
    p.layout_rebased_body_axis = was.layout_rebased_body_axis;
    p.layout_field_values = was.layout_field_values.clone();
    p.stored_flow_shifted = was.stored_flow_shifted;
    p.cell_format_vpos_dirty = was.cell_format_vpos_dirty;
    p.cell_vpos_reset = was.cell_vpos_reset;
    p.cell_lines_edited = was.cell_lines_edited;
}

/// 옛 글 흐름의 칸 `marks`에 8칸짜리 표지를 하나씩 끼웠을 때, `x`에서 시작하던 줄이 시작하는 칸. 표지는 그 자리에서 시작하는 줄의
/// 앞 줄에 남고, 첫 줄의 맨 앞에 끼우면 첫 줄에 든다(`zone_make.rs`의 `push`와 같다).
fn moved(was: &Paragraph, x: u32, marks: &[u32]) -> u32 {
    let real = was.line_seg_text_start_of(x);
    x + 8 * marks.iter().filter(|&&at| real > at || (real == at && real > 0)).count() as u32
}

/// 칸 `marks`에 표지를 끼운 문단 `p`의 줄 배치를 끼우기 전(`was`)의 것으로 되살리고, 줄 시작만 끼운 만큼 민다.
pub(super) fn restore(p: &mut Paragraph, was: &Paragraph, marks: &[u32]) {
    let push = |x: &mut u32| *x = moved(was, *x, marks);
    put_layout(p, was);
    p.line_segs.iter_mut().for_each(|l| push(&mut l.text_start));
    p.layout_space_metrics.iter_mut().for_each(|m| push(&mut m.0));
    p.hwp3_saved_space_corrections.iter_mut().for_each(|m| push(&mut m.0));
}

// ---- 넣기 ----

/// 메모 글의 (스타일 번호, 문단 모양, 글자 모양): 문서의 '메모' 스타일, 없으면 첫 스타일(바탕글). 스타일이 가리키는 모양이 문서에 없으면 첫
/// 모양을 쓴다: 없는 번호가 들면 rhwp가 문서를 내보내지 않는다.
fn memo_style(core: &DocumentCore) -> (u8, u16, u32) {
    let info = &core.document().doc_info;
    let styles = &info.styles;
    let at = styles.iter().position(|s| s.local_name == "메모" || s.english_name == "Memo").and_then(|i| u8::try_from(i).ok()).unwrap_or(0);
    styles.get(usize::from(at)).map_or((0, 0, 0), |s| {
        let para = if usize::from(s.para_shape_id) < info.para_shapes.len() { s.para_shape_id } else { 0 };
        let char = if usize::from(s.char_shape_id) < info.char_shapes.len() { s.char_shape_id } else { 0 };
        (at, para, u32::from(char))
    })
}

/// 받은 파일과 지금 문서에서 가장 큰 번호들. 글상자나 머리말의 글에 달 때 rhwp는 그것을 품은 본문 문단을 보지 못한 채 번호를 준다(`hang`).
/// 그 문단에 이미 달린 것과 번호가 겹치면 저장 병합이 새 필드로 보지 않는다.
pub(super) fn highest(core: &DocumentCore, journal: &EditJournal) -> Highest {
    let mut out = journal.highest;
    unpen::each(core.document(), &mut |p| {
        for c in &p.controls {
            let Control::Field(f) = c else { continue };
            // `u32`의 끝은 번호가 아니다(`fresh`).
            out.field = out.field.max(if f.field_id == u32::MAX { 0 } else { f.field_id });
            if is_memo(f) {
                out.memo = out.memo.max(super::memo_change::number(f));
            }
        }
    });
    out
}

/// 새 메모의 번호: rhwp가 준 것과 받은 파일의 가장 큰 번호(`received`) + 1 가운데 큰 것. 받은 파일이 쓴 번호는 그 필드가 지워졌어도 쓰지
/// 않는다(저장 병합이 새 메모로 보지 않는다). rhwp의 번호는 지금 문서의 가장 큰 번호 + 1이라 남은 것과도 겹치지 않는다. `u32`의 끝은 rhwp가 더
/// 더할 수 없어 되풀이하는 값이므로 쓰지 않는다.
pub(super) fn fresh(given: u32, received: u32) -> Option<u32> {
    Some(given.max(received.checked_add(1)?)).filter(|n| *n < u32::MAX)
}

/// 메모(컨트롤 `at`)와 같은 자리에서 시작해 먼저 끝나는 필드가 있으면 메모의 시작을 그 앞으로 옮기고 새 순번을 준다. rhwp는 그 자리의 표지들
/// 뒤에 끼워, 링크로 시작하는 글에 단 메모가 링크 안에서 시작해 밖에서 끝난다. hwp는 끝 표지를 안쪽부터 짝지으므로 그러면 짝이 바뀐다.
pub(super) fn wrap_shorter(p: &mut Paragraph, at: usize) -> Option<usize> {
    let memo = p.field_ranges.iter().find(|r| r.control_idx == at)?.clone();
    let shorter = |r: &&FieldRange| r.start_char_idx == memo.start_char_idx && r.start_char_idx < r.end_char_idx && r.end_char_idx < memo.end_char_idx;
    let Some(to) = p.field_ranges.iter().filter(shorter).map(|r| r.control_idx).filter(|&c| c < at).min() else { return Some(at) };
    // 표지들은 글자 없이 맞붙어 있어 차례만 바뀐다.
    let [begin, _] = gap::raw_of(p, &memo)?;
    let first = begin.checked_sub(8 * (at - to) as u32)?;
    let ends = |r: &FieldRange| r.start_char_idx == r.end_char_idx && r.start_char_idx == memo.start_char_idx && r.control_idx >= to;
    if p.field_ranges.iter().any(ends) {
        return None;
    }
    let push = |x: &mut u32| {
        if (first..begin).contains(x) && *x > 0 {
            *x += 8;
        }
    };
    p.char_shapes.iter_mut().for_each(|r| push(&mut r.start_pos));
    p.range_tags.iter_mut().for_each(|t| {
        push(&mut t.start);
        push(&mut t.end);
    });
    p.markpen_marks.iter_mut().filter_map(|m| m.utf16_pos.as_mut()).for_each(push);
    p.controls[to..=at].rotate_right(1);
    if let Some(records) = p.ctrl_data_records.get_mut(to..=at) {
        records.rotate_right(1);
    }
    for r in &mut p.field_ranges {
        r.control_idx = match r.control_idx {
            c if c == at => to,
            c if (to..at).contains(&c) => c + 1,
            c => c,
        };
    }
    Some(to)
}

/// 방금 넣은 메모(필드 번호 `id`)의 칸들을 한컴 저장본에 맞춘다. rhwp는 `fieldid`를 비우고, 부른 때의 시각을 적고, 걸린 글의 모양을 메모
/// 글에 준다(제목에 달면 메모 글이 제목 모양이 된다). `received`는 받은 파일의 가장 큰 번호들이다. `fieldid`는 hwpx에만 있다.
fn dress(p: &mut Paragraph, id: u32, time: u64, style: (u8, u16, u32), received: Highest, hwpx: bool) -> Option<()> {
    let at = p.controls.iter().position(|c| matches!(c, Control::Field(f) if f.field_id == id && is_memo(f)))?;
    let at = wrap_shorter(p, at)?;
    let Some(Control::Field(Field { command, instance_id, memo_paragraphs, field_id, memo_index, .. })) = p.controls.get_mut(at) else { return None };
    let time = time.saturating_add(EPOCH_MS).saturating_mul(10_000);
    // `MEMO/<모양>/<번호>/<시각 아래 32비트>/<위 32비트>/<글쓴이>/\;;`
    let mut parts = command.splitn(6, '/');
    let (_, _, given, _, _, rest) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let number = fresh(given.parse().ok()?, received.memo)?;
    *field_id = fresh(id, received.field)?;
    *memo_index = number;
    *command = format!("MEMO/{NO_SHAPE}/{number}/{}/{}/{rest}", time as u32, time >> 32);
    *instance_id = hwpx.then_some(FIELD_ID);
    for q in memo_paragraphs {
        (q.style_id, q.para_shape_id) = (style.0, style.1);
        q.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id: style.2 }];
    }
    closed(p, at, if hwpx { FIELD_ID } else { 0 })
}

/// 끼운 필드(컨트롤 `at`)의 끝 표지에 `fieldid`를 적고, 품은 수와 끝 표지의 차례를 저장하고 다시 연 것과 같게 한다. rhwp는 메모를 끼우면서 그
/// 수를 두고 본다.
pub(super) fn closed(p: &mut Paragraph, at: usize, field_id: u32) -> Option<()> {
    let field = p.field_ranges.iter_mut().find(|r| r.control_idx == at)?;
    field.end_field_id = field_id;
    let from = field.start_char_idx;
    p.field_ranges.iter_mut().filter(|r| r.control_idx < at && from < r.end_char_idx).for_each(|r| r.inner_slot_count += 1);
    let spots = edit::positions_of(p);
    let field = p.field_ranges.iter_mut().find(|r| r.control_idx == at)?;
    field.inner_slot_count = spots[at + 1..].iter().take_while(|x| **x < field.end_char_idx).count();
    ends::order(p);
    Some(())
}

/// 명령을 실행한다. 다시 하기도 이것을 부른다. 실패하면 사본으로 되돌리고 그 오류로 답한다.
pub(super) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Applied, EngineError> {
    let EditCmd::AddMemo { start, end, text, author, time } = cmd else { return Err(EngineError::bad_position()) };
    let ((), undo) = with_snapshot_of(core, journal, &[start.section], |core, journal| {
        let (style, received, hwpx) = (memo_style(core), highest(core, journal), journal.hwpx);
        hang(core, journal, start, end, [author, text], |p, id| dress(p, id, time.unwrap_or(0), style, received, hwpx))
    })?;
    Ok(Applied { forward: cmd.clone(), undo, caret: end.clone() })
}

/// 글 `[start, end)`에 메모(쓴 이, 글)를 끼우고, 그 필드(번호)를 `finish`가 매만진 뒤 줄을 되살린다. 링크도 이것으로 건다(`anchor.rs`): 표지를 놓을
/// 자리를 고르고 자리들을 미는 일이 같다.
pub(super) fn hang(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    start: &TextPos,
    end: &TextPos,
    [author, text]: [&str; 2],
    finish: impl FnOnce(&mut Paragraph, u32) -> Option<()>,
) -> Result<(), EngineError> {
    let (s, p) = (start.section as usize, start.para as usize);
    edit::touch(core, journal, start.section)?;
    // 컨트롤 순번이 밀리므로 그 문단이 품은 칸 목록 지도를 버린다. 통째로 열린 문단이라 저장은 이 지도를 읽지 않는다.
    journal.forget_cell_lists(start.section, start.para);
    let was = core.document().sections.get(s).and_then(|x| x.paragraphs.get(p..)).ok_or_else(EngineError::bad_position)?.to_vec();
    let old = host(core, start).ok_or_else(EngineError::bad_position)?.clone();
    let (a, b) = (start.offset as usize, end.offset as usize);
    let put = match zone::zone_of(core, start)? {
        Zone::Body => core.insert_memo_at(s, p, a, b, author, text),
        Zone::Cell => core.insert_memo_by_path(s, p, &zone_edit::path_of(start), a, b, author, text),
        // rhwp의 길 함수는 머리말, 각주, 글상자를 받지 않거나 저마다 다르게 받는다. 그 문단을 잠시 품은 본문 문단의 자리에 놓고 끼운다.
        _ => {
            let seat = |core: &mut DocumentCore, q: Paragraph| std::mem::replace(&mut core.document_mut().sections[s].paragraphs[p], q);
            let (veiled, numbers) = veil(&old);
            let shown = |i: usize| i - numbers.iter().filter(|(at, _)| *at < i).count();
            let top = seat(core, veiled);
            let put = core.insert_memo_at(s, p, shown(a), shown(b), author, text);
            let mut made = seat(core, top);
            unveil(&mut made, numbers);
            *host_mut(core, start)? = made;
            put
        }
    };
    let failed = |why: &str| EngineError::edit_failed(format!("표지 끼우기: {why}"));
    let put = put.map_err(|e| failed(e.code.as_str()))?;
    let id = serde_json::from_str::<serde_json::Value>(&put).ok().and_then(|v| u32::try_from(v.get("id")?.as_u64()?).ok());
    let live = host_mut(core, start)?;
    id.and_then(|id| finish(live, id)).ok_or_else(|| failed("끼운 필드의 칸을 맞추지 못함"))?;
    // 문단 끝: 새 표지 둘(16칸)과 문단 끝 표시를 뺀 자리.
    let tail = live.char_count.saturating_sub(17);
    let slot = |i: usize| old.char_offsets.get(i).copied().unwrap_or(tail);
    restore(live, &old, &[slot(a), slot(b)]);
    let live = live.clone();
    // 칸이면 rhwp가 같은 칸의 뒤 문단까지 옮긴다. 품은 문단을 떠 둔 것으로 놓고 고친 칸 문단만 옮겨 심는다. 본문의 뒤 문단은 떠 둔 줄 그대로다.
    let paras = core.document_mut().sections.get_mut(s).and_then(|x| x.paragraphs.get_mut(p..)).ok_or_else(EngineError::bad_position)?;
    if let ([host, ..], [was, ..], false) = (&mut *paras, &was[..], start.cell.is_empty()) {
        *host = was.clone();
    }
    paras.iter_mut().zip(&was).skip(1).for_each(|(p, was)| put_layout(p, was));
    *host_mut(core, start)? = live;
    core.refresh_section_native(s).map_err(rhwp_err("표지 끼우기: 다시 맞추기"))
}

// ---- 글자가 움직였는가 ----

/// 걸린 문단이 놓인 쪽 뒤로 더 보는 쪽 수.
const AFTER: u32 = 2;

/// 달기 전의 모습: 문서의 쪽 수와, 걸린 문단이 놓인 쪽들부터 그 뒤 두 쪽까지의 글자 자리. 글은 앞에서 뒤로 놓이므로 움직임은 걸린
/// 문단이나 바로 뒤에서 드러난다. 구역을 모두 보면 큰 문서에서 넣기의 거의 전부가 이 견줌이 된다. 표본에서 구역 전체를 본 것과 견준다
/// (`tests/memo_gate.rs`).
pub(super) struct Near {
    count: u32,
    pages: Vec<PageLook>,
    /// 줄이 저장본에 남지 않는 문단이라 다시 연 저장본도 견준다.
    trial: bool,
    /// 이미 고친 문서를 그대로 저장해 다시 연 모습(쪽 수와 함께). `trial`일 때만 본다.
    saved: Option<(u32, Vec<PageLook>)>,
    /// 가로 자리는 반올림만큼 봐준다.
    ease: bool,
}

/// 문단 `(section, para)`를 달 때 견줄 쪽들. 그 문단의 쪽을 찾지 못하면 모든 쪽.
fn near(core: &DocumentCore, section: u32, para: u32) -> Vec<u32> {
    let count = core.page_count();
    let (_, last) = page_range(core, section, para);
    if !may_be_on(core, last, section, para) {
        return (0..count).collect();
    }
    let first = (0..last).rev().take_while(|&p| may_be_on(core, p, section, para)).last().unwrap_or(last);
    (first..count.min(last + AFTER + 1)).collect()
}

impl DocEngine {
    /// 고른 글(`start`~`end`)에 메모를 달 수 없는 까닭. 달 수 있으면 `None`. 고른 글이 없으면 그 자리만 보고 답한다.
    pub(crate) fn no_memo(&self, base: Option<&PreserveBase>, start: &TextPos, end: &TextPos) -> Option<NoMemo> {
        if !matches!(self.format, DocFormat::Hwp | DocFormat::Hwpx) {
            return Some(NoMemo::Format);
        }
        if !holds(&self.core, start) || !holds(&self.core, end) {
            return Some(NoMemo::Place);
        }
        if !same_para(start, end) {
            return Some(NoMemo::Many);
        }
        let open = base.is_some_and(|b| self.whole_open(b, start.section, start.para) && b.memos_open());
        let Some(p) = host(&self.core, start).filter(|p| open && takes(p)) else { return Some(NoMemo::Locked) };
        if taken(p, start.offset, end.offset) {
            return Some(NoMemo::Taken);
        }
        (self.format == DocFormat::Hwp && crossed(p, start.offset, end.offset)).then_some(NoMemo::Crossed)
    }

    /// 메모를 달 수 있는지 보고, 달기 전의 글자 자리를 뜬다(`memo_moves`가 견준다).
    pub(super) fn before_memo(&mut self, base: &PreserveBase, start: &TextPos, end: &TextPos) -> Result<Near, EngineError> {
        match self.no_memo(Some(base), start, end) {
            None => Ok(self.look_near(start, false)),
            Some(NoMemo::Place) => Err(EngineError::zone_unsupported()),
            Some(NoMemo::Many) => Err(bad("메모는 한 문단 안의 글에 단다")),
            Some(NoMemo::Locked) => Err(self.memo_locked(start)),
            Some(NoMemo::Taken | NoMemo::Crossed | NoMemo::Format) => Err(EngineError::not_editable()),
        }
    }

    /// `at`의 문단에 표지를 끼우기 전의 글자 자리(`memo_moves`가 견준다). `ease`면 가로 자리의 반올림을 봐준다.
    pub(super) fn look_near(&mut self, at: &TextPos, ease: bool) -> Near {
        let pages = near(&self.core, at.section, at.para);
        let trial = !host(&self.core, at).is_some_and(keeps_lines);
        let saved = if trial && self.revision > 0 { self.saved_and_opened(|_, core| (core.page_count(), look_pages(core, &pages))) } else { None };
        Near { count: self.core.page_count(), pages: look_pages(&mut self.core, &pages), trial, saved, ease }
    }

    /// 방금 단 메모가 글자를 움직였거나, 저장본을 다시 열면 움직이는가. `was`는 달기 전의 모습이다. 같은 쪽들을 다시 본다. 이미 고친
    /// 문서는 메모가 없어도 다시 연 자리가 조금 다를 수 있어 저장 검사만큼 봐준다. 달기 전에 다시 연 것과 같아도 메모 탓이 아니다.
    pub(super) fn memo_moves(&mut self, was: &Near) -> bool {
        let pages: Vec<u32> = was.pages.iter().map(|p| p.page).collect();
        let edited = self.revision > 0;
        let alike = |now: &[PageLook], old: &[PageLook]| now == old || was.ease && on_the_same_lines(now, old);
        if self.core.page_count() != was.count || !alike(&look_pages(&mut self.core, &pages), &was.pages) {
            return true;
        }
        let same = |core: &mut DocumentCore| {
            let (count, now) = (core.page_count(), look_pages(core, &pages));
            count == was.count && (alike(&now, &was.pages) || edited && looks_alike(&now, &was.pages))
                || was.saved.as_ref().is_some_and(|(n, old)| count == *n && (alike(&now, old) || looks_alike(&now, old)))
        };
        was.trial && self.saved_and_opened(|_, saved| same(saved)) != Some(true)
    }

    /// 시험용: `at`의 문단에 달 때 견주는 쪽들.
    #[doc(hidden)]
    #[cfg(feature = "testkit")]
    pub fn memo_pages_for_test(&self, at: &TextPos) -> Vec<u32> {
        near(&self.core, at.section, at.para)
    }

    pub(super) fn memo_locked(&self, at: &TextPos) -> EngineError {
        EngineError::part_locked(at.section, self.orig_para(at.section, at.para).ok().flatten().unwrap_or(at.para))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 줄의 처음에 끼운 표지는 앞 줄에 남아 그 줄이 표지만큼 뒤에서 시작한다. 첫 줄은 앞 줄이 없어 그대로다.
    #[test]
    fn marks_at_the_start_of_a_line_stay_on_the_line_before() {
        let was = Paragraph { text: "가나다라마바".into(), char_offsets: (0..6).collect(), ..Paragraph::default() };
        for (begin, end, want) in [(0, 1, [0, 18, 20]), (0, 2, [0, 18, 20]), (1, 3, [0, 10, 20]), (2, 4, [0, 10, 20]), (2, 5, [0, 10, 12]), (4, 6, [0, 2, 12]), (5, 6, [0, 2, 4])] {
            assert_eq!([0, 2, 4].map(|x| moved(&was, x, &[begin, end])), want, "{begin}~{end}");
        }
    }

    #[test]
    fn a_new_number_is_above_the_received_ones() {
        for (given, received, want) in [(1, 0, Some(1)), (3, 5, Some(6)), (6, 5, Some(6)), (9, 5, Some(9)), (1, u32::MAX, None), (1, u32::MAX - 1, None), (u32::MAX, 5, None)] {
            assert_eq!(fresh(given, received), want, "{given} {received}");
        }
    }

    #[test]
    fn blank_lines_around_the_text_are_dropped() {
        for (text, want) in [
            ("글", "글"),
            ("\n \n  글\n\n둘 \n\t\n", "  글\n\n둘 "),
            ("글\n", "글"),
            ("", ""),
            (" \n\n\t", ""),
        ] {
            assert_eq!(trimmed(text), want, "{text:?}");
        }
    }
}
