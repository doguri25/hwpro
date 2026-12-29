//! 메모와 링크, 책갈피를 문단에서 표지째 뺀다. 걸린 글은 남는다.
//!
//! rhwp도 글과 함께 메모를 지우지만 두 가지가 어긋난다(0.9.2). 한 자리에 표지가 여럿이면 어느 것이 빠졌는지 가리지 않아 글자 모양의 구간이
//! 옆 표지로 밀리고, "새 번호로 시작"이나 자동 번호가 있는 문단에서는 표지의 자리를 모른다고 보고 글자의 칸을 새로 세다가 뒤의 각주와 표를 앞으로
//! 옮긴다. 그래서 글이 모두 없어질 메모는 rhwp가 글을 지우기 전에 여기서 먼저 뺀다([`before_wiping`]).

use rhwp::model::control::{Control, Field};
use rhwp::model::paragraph::{OrphanFieldEnd, Paragraph};
use rhwp::DocumentCore;

use super::look::container_mut;
use super::memo::is_memo;
use super::{erase, gap, leaf, swap, zone_edit, zone_make};
use crate::protocol::TextPos;

/// 표지 하나가 문단 글줄에서 차지하는 칸.
const MARK: u32 = 8;

/// 컨트롤 `c`인 메모를 뺀다. 표지의 자리를 모르면(여러 문단에 걸친 메모 따위) `None`이고 문단은 그대로다. 줄은 시작하는 칸만 당긴다: 메모는
/// 너비가 없어 줄이 바뀔 까닭이 없다.
pub(super) fn memo(p: &mut Paragraph, c: usize) -> Option<()> {
    if matches!(&p.controls[c], Control::Field(f) if is_memo(f)) { field(p, c) } else { None }
}

/// 컨트롤 `c`인 필드의 시작과 끝 표지를 뺀다. 나머지는 [`memo`]와 같다.
pub(super) fn field(p: &mut Paragraph, c: usize) -> Option<()> {
    let [begin, end] = p.field_ranges.iter().find(|r| r.control_idx == c).and_then(|r| gap::raw_of(p, r))?;
    if begin + MARK > end {
        return None;
    }
    pulled(p, c, &[begin, end]);
    Some(())
}

/// 표지 하나뿐인 컨트롤 `c`(책갈피)를 뺀다. 나머지는 [`memo`]와 같다.
pub(super) fn single(p: &mut Paragraph, c: usize) -> Option<()> {
    let at = gap::raw_at(p, c)?;
    pulled(p, c, &[at]);
    // 끝 표시뿐인 문단의 글 레코드는 한컴이 깨진 파일로 본다(rhwp `forget_para_text_if_emptied`).
    p.has_para_text &= !p.text.is_empty() || !p.controls.is_empty() || !p.title_marks.is_empty();
    Some(())
}

/// 컨트롤 `c`와 칸 `marks`에 놓인 그 표지들을 뺀다.
fn pulled(p: &mut Paragraph, c: usize, marks: &[u32]) {
    erase::let_go(p, c);
    pull_marks(p, marks);
    p.field_ranges.retain(|r| r.control_idx != c);
    p.controls.remove(c);
    if c < p.ctrl_data_records.len() {
        p.ctrl_data_records.remove(c);
    }
    p.field_ranges.iter_mut().filter(|r| r.control_idx > c).for_each(|r| r.control_idx -= 1);
}

/// 칸 `marks`에 놓인 표지들이 차지하던 자리를 닫는다.
fn pull_marks(p: &mut Paragraph, marks: &[u32]) {
    let pull = |x: u32| {
        // 표지 안의 칸은 표지의 처음으로 본다.
        let x = marks.iter().copied().find(|&m| m < x && x < m + MARK).unwrap_or(x);
        x - MARK * marks.iter().filter(|&&m| m + MARK <= x).count() as u32
    };
    // 줄의 칸은 구역 첫 문단에서 다른 자로 잰다.
    let starts: Vec<u32> = p.line_segs.iter().map(|l| p.line_seg_text_start_of(l.text_start)).map(|x| x - pull(x)).collect();
    let spaces: Vec<u32> = p.layout_space_metrics.iter().map(|m| p.line_seg_text_start_of(m.0)).map(|x| x - pull(x)).collect();
    let saved: Vec<u32> = p.hwp3_saved_space_corrections.iter().map(|m| p.line_seg_text_start_of(m.0)).map(|x| x - pull(x)).collect();
    p.line_segs.iter_mut().zip(starts).for_each(|(l, by)| l.text_start -= by);
    p.layout_space_metrics.iter_mut().zip(spaces).for_each(|(m, by)| m.0 -= by);
    p.hwp3_saved_space_corrections.iter_mut().zip(saved).for_each(|(m, by)| m.0 -= by);

    p.char_offsets.iter_mut().for_each(|x| *x = pull(*x));
    p.char_shapes.iter_mut().for_each(|r| r.start_pos = pull(r.start_pos));
    // 표지에서 시작하던 구간은 그 뒤의 것에 자리를 내준다.
    p.char_shapes.dedup_by(|next, kept| {
        let same = next.start_pos == kept.start_pos;
        if same {
            kept.char_shape_id = next.char_shape_id;
        }
        same
    });
    p.range_tags.iter_mut().for_each(|t| (t.start, t.end) = (pull(t.start), pull(t.end)));
    p.markpen_marks.iter_mut().for_each(|m| m.utf16_pos = m.utf16_pos.map(pull));
    p.char_count -= MARK * marks.len() as u32;
}

/// 글자 `[a, b)`를 지우면 걸린 글이 모두 없어지는 메모들.
pub(super) fn wiped(p: &Paragraph, a: usize, b: usize) -> Vec<usize> {
    let memo = |c: usize| matches!(p.controls.get(c), Some(Control::Field(f)) if is_memo(f));
    let within = |a: usize, x: usize, y: usize, b: usize| a <= x && x < y && y <= b;
    let mut out: Vec<usize> =
        p.field_ranges.iter().filter(|r| within(a, r.start_char_idx, r.end_char_idx, b) && memo(r.control_idx)).map(|r| r.control_idx).collect();
    out.sort_unstable();
    out
}

/// 빼기 전의 문단들(그 그릇 안의 번호와 사본).
pub(super) type Before = Vec<(usize, Paragraph)>;

/// `from`부터 `to`까지의 글과 함께 없어질 메모를 빼고, 사이 문단에서 시작하거나 끝나는 필드를 갈무리한다([`keep_whole`]). 자리를 모르는 메모는
/// rhwp에 맡긴다. 이어서 할 지우기가 실패하면 [`put_back`]으로 되살리고, 되면 돌려준 번호의 끝을 [`drop_ends`]로 뺀다.
pub(super) fn before_wiping(core: &mut DocumentCore, from: &TextPos, to: &TextPos) -> (Before, Vec<u32>) {
    let (first, last) = (leaf(from) as usize, leaf(to) as usize);
    let (a, b) = (from.offset as usize, to.offset as usize);
    let cuts = if first == last { vec![(first, a, b)] } else { vec![(first, a, usize::MAX), (last, 0, b)] };
    let mut before = Before::new();
    let Ok(paras) = container_mut(core, from) else { return (before, Vec::new()) };
    let gone_whole = if first + 1 < last { keep_whole(paras, first, last, b, &mut before) } else { Vec::new() };
    for (i, a, b) in cuts {
        let Some(p) = paras.get_mut(i) else { continue };
        let gone = wiped(p, a, b);
        if gone.is_empty() {
            continue;
        }
        let was = p.clone();
        // 뒤의 것부터 빼야 앞의 차례가 그대로다.
        if gone.iter().rev().all(|&c| memo(p, c).is_some()) {
            before.push((i, was));
        } else {
            put_one(p, was);
        }
    }
    (before, gone_whole)
}

/// 통째로 없어질 사이 문단들에서 시작하거나 끝나는 걸친 필드를 갈무리한다. rhwp는 첫 문단에 있는 시작과 끝 문단에 있는 끝만 지운 자리에 남기고 사이
/// 문단의 것은 버려, 필드가 닫히지 않거나 끝만 떠돈다(0.9.2). 앞에서 온 끝은 끝 문단의 맨 앞으로, 뒤에서 끝나는 시작은 첫 문단의 맨 뒤로 옮긴다. 끝
/// 문단의 지울 글(`b`까지)에서 끝나는 것은 필드가 통째로 없어지므로 그 번호를 돌려준다([`drop_ends`]가 끝을 마저 뺀다).
fn keep_whole(paras: &mut [Paragraph], first: usize, last: usize, b: usize, before: &mut Before) -> Vec<u32> {
    let Some((head, tail)) = paras.split_at_mut_checked(last) else { return Vec::new() };
    let (Some((front, between)), Some((back, after))) = (head.get_mut(first..).and_then(<[_]>::split_first_mut), tail.split_first_mut()) else {
        return Vec::new();
    };
    let closes = |p: &Paragraph, id: u32| p.orphan_field_ends.iter().any(|e| e.begin_id_ref == id);
    let begins = |c: &Control, id: u32| matches!(c, Control::Field(f) if f.field_id == id);
    let ends: Vec<_> = between
        .iter()
        .flat_map(|p| &p.orphan_field_ends)
        .filter(|e| e.begin_id_ref != 0 && !between.iter().flat_map(|p| &p.controls).any(|c| begins(c, e.begin_id_ref)))
        .map(|e| OrphanFieldEnd { char_idx: 0, ..e.clone() })
        .collect();
    let (mut starts, mut gone) = (Vec::new(), Vec::new());
    for p in between.iter() {
        for (i, c) in p.controls.iter().enumerate() {
            let Control::Field(Field { field_id, .. }) = c else { continue };
            if *field_id == 0 || p.field_ranges.iter().any(|r| r.control_idx == i) || between.iter().any(|p| closes(p, *field_id)) {
                continue;
            }
            if back.orphan_field_ends.iter().any(|e| e.begin_id_ref == *field_id && e.char_idx <= b) {
                gone.push(*field_id);
            } else if closes(back, *field_id) || after.iter().any(|p| closes(p, *field_id)) {
                starts.push((c.clone(), p.ctrl_data_records.get(i).cloned().flatten()));
            }
        }
    }
    if !ends.is_empty() {
        before.push((last, back.clone()));
        zone_make::push(back, 0, MARK * ends.len() as u32);
        back.has_para_text = true;
        back.orphan_field_ends.splice(0..0, ends);
    }
    if !starts.is_empty() {
        before.push((first, front.clone()));
        for (c, data) in starts {
            let i = front.controls.len();
            zone_make::seat(front, i, c);
            front.ctrl_data_records[i] = data;
            front.char_count += MARK;
        }
    }
    gone
}

/// 지운 자리 `at`에 끝만 남은 필드 `ids`의 끝 표지를 뺀다.
pub(super) fn drop_ends(p: &mut Paragraph, at: usize, ids: &[u32]) {
    let raw = at.checked_sub(1).and_then(|i| Some(p.char_offsets.get(i)? + p.text.chars().nth(i).map(swap::width)?)).unwrap_or(0);
    let n = p.orphan_field_ends.extract_if(.., |e| e.char_idx == at && ids.contains(&e.begin_id_ref)).count() as u32;
    pull_marks(p, &(0..n).map(|k| raw + MARK * k).collect::<Vec<_>>());
    p.has_para_text &= !p.text.is_empty() || !p.controls.is_empty() || !p.title_marks.is_empty() || !p.orphan_field_ends.is_empty();
}

/// 실패한 지우기 뒤에 뺀 메모와 옮긴 끝을 되돌린다.
pub(super) fn put_back(core: &mut DocumentCore, at: &TextPos, before: Before) {
    let Ok(paras) = container_mut(core, at) else { return };
    for (i, was) in before.into_iter().rev() {
        if let Some(p) = paras.get_mut(i) {
            put_one(p, was);
        }
    }
}

fn put_one(p: &mut Paragraph, was: Paragraph) {
    let mut fresh = [was];
    zone_edit::keep_tables(vec![std::mem::take(p)], &mut fresh);
    [*p] = fresh;
}
