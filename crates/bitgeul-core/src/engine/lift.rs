//! 메모와 링크, 책갈피를 문단에서 표지째 뺀다. 걸린 글은 남는다.
//!
//! rhwp도 글과 함께 메모를 지우지만 두 가지가 어긋난다(0.9.2). 한 자리에 표지가 여럿이면 어느 것이 빠졌는지 가리지 않아 글자 모양의 구간이
//! 옆 표지로 밀리고, "새 번호로 시작"이나 자동 번호가 있는 문단에서는 표지의 자리를 모른다고 보고 글자의 칸을 새로 세다가 뒤의 각주와 표를 앞으로
//! 옮긴다. 그래서 글이 모두 없어질 메모는 rhwp가 글을 지우기 전에 여기서 먼저 뺀다([`before_wiping`]).

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::look::container_mut;
use super::memo::is_memo;
use super::{erase, gap, leaf, zone_edit};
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

    erase::let_go(p, c);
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

    p.field_ranges.retain(|r| r.control_idx != c);
    p.controls.remove(c);
    if c < p.ctrl_data_records.len() {
        p.ctrl_data_records.remove(c);
    }
    p.field_ranges.iter_mut().filter(|r| r.control_idx > c).for_each(|r| r.control_idx -= 1);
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

/// `from`부터 `to`까지의 글과 함께 없어질 메모를 뺀다. 자리를 모르는 메모는 rhwp에 맡긴다. 이어서 할 지우기가 실패하면 [`put_back`]으로 되살린다.
pub(super) fn before_wiping(core: &mut DocumentCore, from: &TextPos, to: &TextPos) -> Before {
    let (first, last) = (leaf(from) as usize, leaf(to) as usize);
    let (a, b) = (from.offset as usize, to.offset as usize);
    let cuts = if first == last { vec![(first, a, b)] } else { vec![(first, a, usize::MAX), (last, 0, b)] };
    let mut before = Before::new();
    let Ok(paras) = container_mut(core, from) else { return before };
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
    before
}

/// 실패한 지우기 뒤에 뺀 메모를 되살린다.
pub(super) fn put_back(core: &mut DocumentCore, at: &TextPos, before: Before) {
    let Ok(paras) = container_mut(core, at) else { return };
    for (i, was) in before {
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
