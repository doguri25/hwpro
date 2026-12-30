//! 형광펜 뒤에 있는 필드의 자리를 바로잡는다(hwpx).
//!
//! rhwp 0.9.2는 hwpx 문단의 필드(링크, 메모, 누름틀) 자리를 셀 때 형광펜 표지(`<hp:markpenBegin color="#FFFF00"/>`)의 속 조각
//! (표시 두 글자와 색 이름)까지 글자로 센다. 그래서 한 쌍 뒤의 필드는 11글자 뒤로 읽힌다. 그대로 고치면 필드의 끝이 시작보다 앞에
//! 적히거나 엉뚱한 글이 링크에 든다. 표지 자신의 자리(`MarkpenMark`)는 맞게 읽으므로 그것으로 되돌릴 수 있다.
//!
//! 채우지 않은 누름틀이 형광펜보다 앞에 있으면 거꾸로다. rhwp는 그 안내문을 글에서 걷으면서 뒤의 형광펜 표지는 두고 간다. 표지를 걷힌 글만큼
//! 당기고([`pulled`]) 나서 필드의 자리를 센다.
//!
//! 자리가 밀린 채로 안내문과 맞아떨어진 글이 있으면 rhwp는 틀이 아니라 그 글을 걷는다. 걷힌 것으로 셈할 수 없는 문단은 걷기 전의 파일을 다시 읽어
//! 바로잡는다([`put_back`]).
//!
//! 자리가 밀린 동안 rhwp가 하지 못한 일이 하나 있다: 채우지 않은 누름틀의 안내문을 글에서 걷고 `guide_residue`에 두는 것. 그것도 이어서
//! 한다([`blank_guides`]).
//!
//! 문서를 여는 길 하나(`verify::open_core`)에서만 부른다. rhwp가 스스로 고치면 두 번 당기므로 그때는 걷는다
//! (`tests/pen_fields.rs`의 `rhwp_alone_still_reads_them_too_far`가 알린다). hwp는 바르게 읽는다.

use rhwp::model::control::{Control, GuideResidue};
use rhwp::model::document::Document;
use rhwp::model::paragraph::{FieldRange, MarkpenMark, Paragraph};
use rhwp::model::shape::{Caption, DrawingObjAttr, ShapeObject};

/// rhwp가 막 읽은 hwpx 문서의 필드 자리를 바로잡는다. 바꾼 문단이 있으면 참이다(글자 사이 개체의 자리가 필드 끝에 달려 있으므로 다시
/// 조판해야 한다). 걷힌 안내문 때문에 셈할 수 없는 문단이 있으면 `reread`로 걷기 전의 문서를 다시 읽어 그 문단만 옮겨 온다.
pub(super) fn unpen(doc: &mut Document, reread: impl FnOnce() -> Option<Document>) -> bool {
    let mut moved = false;
    let mut unsure = Vec::new();
    for s in &mut doc.sections {
        let mut nth = 0;
        let mut lost = Vec::new();
        list(&mut s.paragraphs, &mut |p| {
            match settle(p) {
                Some(true) => {
                    moved = true;
                    blank_guides(p);
                }
                Some(false) => {}
                None if took_a_guide(p) => lost.push(nth),
                None => {}
            }
            nth += 1;
        });
        // rhwp는 구역이 따로 든 바탕쪽의 안내문은 걷지 않는다.
        s.section_def.master_pages.iter_mut().for_each(|m| list(&mut m.paragraphs, &mut |p| moved |= settle(p) == Some(true)));
        unsure.push(lost);
    }
    if unsure.iter().all(Vec::is_empty) {
        return moved;
    }
    let Some(raw) = reread().filter(|r| r.sections.len() == doc.sections.len()) else { return moved };
    for ((s, r), lost) in doc.sections.iter_mut().zip(&raw.sections).zip(unsure) {
        let mut wanted = lost.iter().peekable();
        let (mut nth, mut before) = (0, Vec::new());
        read::list(&r.paragraphs, &mut |p| {
            if wanted.next_if_eq(&&nth).is_some() {
                before.push(p.clone());
            }
            nth += 1;
        });
        let (mut nth, mut before) = (0, lost.iter().zip(before).peekable());
        list(&mut s.paragraphs, &mut |p| {
            if let Some((_, raw)) = before.next_if(|x| *x.0 == nth) {
                moved |= put_back(p, raw);
            }
            nth += 1;
        });
    }
    moved
}

/// rhwp가 이 문단의 안내문을 걷었는가.
fn took_a_guide(p: &Paragraph) -> bool {
    p.controls.iter().any(|c| matches!(c, Control::Field(f) if f.guide_residue.is_some()))
}

/// 걷기 전의 문단 `raw`에서 글과 표지를 옮겨 와 처음부터 바로잡는다. 자리가 밀린 채 걷은 것은 엉뚱한 글일 수 있다(뒤에 안내문과 똑같은 말이 있으면
/// 틀이 아니라 그 말이 없어진다). 두 문단이 같은 문단이 아니거나 그래도 셈할 수 없으면 바꾸지 않는다.
///
/// 줄 배치는 화면의 것을 둔다: rhwp도 걷기 전의 글로 줄을 재고 나서 걷는다.
fn put_back(p: &mut Paragraph, mut raw: Paragraph) -> bool {
    let taken: usize = p.controls.iter().map(|c| if let Control::Field(f) = c { f.guide_residue.as_ref().map_or(0, |g| g.text.chars().count()) } else { 0 }).sum();
    if raw.controls.len() != p.controls.len() || raw.field_ranges.len() != p.field_ranges.len() || raw.text.chars().count() != p.text.chars().count() + taken {
        return false;
    }
    if settle(&mut raw).is_none() {
        return false;
    }
    for c in &mut p.controls {
        if let Control::Field(f) = c {
            f.guide_residue = None;
        }
    }
    if !raw.char_shapes.is_empty() {
        p.char_shapes = raw.char_shapes;
    }
    (p.text, p.char_offsets, p.char_count) = (raw.text, raw.char_offsets, raw.char_count);
    (p.field_ranges, p.orphan_field_ends) = (raw.field_ranges, raw.orphan_field_ends);
    (p.markpen_marks, p.title_marks) = (raw.markpen_marks, raw.title_marks);
    (p.literal_figure_spaces, p.nb_space_control_indices) = (raw.literal_figure_spaces, raw.nb_space_control_indices);
    p.control_mask |= raw.control_mask & (1 << 0x1E);
    blank_guides(p);
    true
}

/// 문단 하나. 모든 자리의 답이 나올 때만 바꾼다. 바꾸었는지를 답하고, 셈할 수 없으면 `None`이다.
fn settle(p: &mut Paragraph) -> Option<bool> {
    if p.markpen_marks.is_empty() || (p.field_ranges.is_empty() && p.orphan_field_ends.is_empty()) {
        return Some(false);
    }
    let marks = pulled(p)?;
    let len = p.text.chars().count();
    let real = |at: usize| written_at(&marks, at).filter(|x| *x <= len);
    let ranges: Vec<_> = p.field_ranges.iter().map(|r| Some((real(r.start_char_idx)?, real(r.end_char_idx)?))).collect::<Option<_>>()?;
    let ends: Vec<_> = p.orphan_field_ends.iter().map(|e| real(e.char_idx)).collect::<Option<_>>()?;
    let mut moved = marks != p.markpen_marks;
    p.markpen_marks = marks;
    let mut put = |to: &mut usize, x: usize| moved |= std::mem::replace(to, x) != x;
    for (r, (start, end)) in p.field_ranges.iter_mut().zip(ranges) {
        put(&mut r.start_char_idx, start);
        put(&mut r.end_char_idx, end);
    }
    p.orphan_field_ends.iter_mut().zip(ends).for_each(|(e, x)| put(&mut e.char_idx, x));
    Some(moved)
}

/// 형광펜 표지들의 바른 자리. 누름틀의 안내문을 rhwp가 이미 걷은 문단이면 걷힌 글자 수와 칸만큼 당긴 것이다. 형광펜 뒤의 누름틀은 자리가 밀려
/// 읽혀 안내문과 맞지 않으므로, 걷힌 틀은 모두 형광펜보다 앞이다. 그렇지 않은 답이 나오면(칠한 안내문 뒤에 빈칸이 이어져 함께 걷혔거나, 안내문에
/// 다른 표지가 섞였다) `None`이다. 짝 없는 필드 끝과 제목 표지도 rhwp가 두고 가는데 얼마나 밀렸는지 알 수 없으므로 셈하지 않는다.
fn pulled(p: &Paragraph) -> Option<Vec<MarkpenMark>> {
    let taken = |r: &FieldRange| match p.controls.get(r.control_idx) {
        Some(Control::Field(f)) => f.guide_residue.as_ref().map(|g| (g.text.as_str(), r.start_char_idx)),
        _ => None,
    };
    let taken: Vec<(&str, usize)> = p.field_ranges.iter().filter_map(taken).collect();
    if taken.is_empty() {
        return Some(p.markpen_marks.clone());
    }
    if !p.orphan_field_ends.is_empty() || !p.title_marks.is_empty() {
        return None;
    }
    let count: usize = taken.iter().map(|(text, _)| text.chars().count()).sum();
    let width: u32 = taken.iter().flat_map(|(text, _)| text.chars()).map(|c| if c == '\t' { 8 } else { c.len_utf16() as u32 }).sum();
    let last = taken.iter().map(|x| x.1).max()?;
    let len = p.text.chars().count();
    let back = |m: &MarkpenMark| {
        let char_idx = m.char_idx.checked_sub(count).filter(|x| (last..=len).contains(x))?;
        Some(MarkpenMark { char_idx, utf16_pos: Some(m.utf16_pos?.checked_sub(width)?), ..m.clone() })
    };
    p.markpen_marks.iter().map(back).collect()
}

/// rhwp가 `at`으로 읽은 필드 표지의 바른 자리. 앞에 형광펜 표지가 `k`개 있으면 그 조각들의 길이만큼 밀려 있다. 뺀 자리가 `k`번째
/// 표지와 그다음 표지 사이에 드는 `k`가 답이다. 뺄 길이는 `k`를 따라 늘기만 하고 표지의 자리는 줄지 않으므로 답은 많아야 하나다.
fn written_at(marks: &[MarkpenMark], at: usize) -> Option<usize> {
    let mut extra = 0;
    for k in 0..=marks.len() {
        let before = k.checked_sub(1).map(|i| &marks[i]);
        extra += before.map_or(0, part_len);
        let x = at.checked_sub(extra)?;
        if before.is_none_or(|m| m.char_idx <= x) && marks.get(k).is_none_or(|m| x <= m.char_idx) {
            return Some(x);
        }
    }
    None
}

/// rhwp의 읽기 속에서 표지 하나가 차지하는 글자 수(`MARKPEN_BEGIN_PART_PREFIX`와 색, `MARKPEN_END_PART`).
fn part_len(m: &MarkpenMark) -> usize {
    2 + m.color.as_ref().map_or(0, |c| c.chars().count())
}

// ---- 안내문 ----

/// 채우지 않은 누름틀의 안내문을 글에서 걷는다. rhwp가 열 때 하는 일(`initial_fields.rs`의 `process_para`)을 옮겨 적은 것이고, 자리를
/// 바로잡은 문단에서만 부른다. 걷은 글과 그 글자 모양은 `guide_residue`에 남아 저장할 때 제자리에 다시 적힌다.
///
/// rhwp와 다른 것은 둘이다. 뒤에 있는 형광펜 표지와 그 밖의 표지도 함께 당긴다(rhwp는 필드의 자리만 당겨, 표지는 뒤로 밀린다). 안내문에
/// 다른 것이 섞였으면(칠한 형광펜, 탭, 개체, 다른 필드의 시작이나 끝) 걷지 않는다: 걷은 뒤에는 그것을 적을 자리가 없어 문단이 받은 것과
/// 달라진다. 그런 안내문은 글로 보이지만 자리가 바르고 저장된다.
///
/// 안내문의 끝과 틀의 끝 사이에 걸린 형광펜 표지는 섞인 것으로 보지 않고 틀 뒤로 보낸다. rhwp가 다시 내보낼 때 거기에 적으므로, 받은 것만 글로
/// 두면 두 글이 갈려 그런 표가 있는 문서는 손대지 않아도 저장되지 않는다. 문단은 받은 것과 적는 차례가 달라 잠긴 채이고 받은 바이트로 남는다.
fn blank_guides(p: &mut Paragraph) {
    let chars: Vec<char> = p.text.chars().collect();
    if p.char_offsets.len() != chars.len() || p.markpen_marks.iter().any(|m| m.utf16_pos.is_none()) {
        return;
    }
    let found: Vec<(usize, usize, usize)> = p
        .field_ranges
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let Some(Control::Field(f)) = p.controls.get(r.control_idx) else { return None };
            let guide = f.guide_text().filter(|_| !f.is_dirty())?;
            let text: String = chars.get(r.start_char_idx..r.end_char_idx)?.iter().collect();
            (!text.is_empty() && (text == guide || text.trim_end() == guide)).then_some((i, r.start_char_idx, r.end_char_idx))
        })
        .collect();
    // 뒤에서부터 걷으면 앞의 자리는 그대로다.
    for (i, start, end) in found.into_iter().rev() {
        if end > p.text.chars().count() {
            continue;
        }
        let from = p.char_offsets[start];
        let to = p.char_offsets[end - 1] + chars[end - 1].len_utf16() as u32;
        let (count, width) = (end - start, to - from);
        let painted = p.markpen_marks.iter().any(|m| m.utf16_pos.is_some_and(|at| (from..to).contains(&at)));
        let marks = p.field_ranges.iter().flat_map(|r| [r.start_char_idx, r.end_char_idx]);
        let mut marks = marks.chain(p.orphan_field_ends.iter().map(|e| e.char_idx)).chain(p.title_marks.iter().map(|t| t.char_idx));
        // 글자가 빈 데 없이 이어지지 않으면(탭은 8칸이다) 다른 것이 섞였다.
        let mixed = width as usize != chars[start..end].iter().map(|c| c.len_utf16()).sum::<usize>() || chars[start..end].contains(&'\t');
        if painted || mixed || marks.any(|x| start < x && x < end) {
            continue;
        }
        let shape = p.char_shapes.iter().rev().find(|c| c.start_pos <= from).map_or(0, |c| c.char_shape_id);
        let Some(Control::Field(f)) = p.controls.get_mut(p.field_ranges[i].control_idx) else { continue };
        f.guide_residue = Some(GuideResidue { text: chars[start..end].iter().collect(), char_shape_id: shape });
        p.text = p.text.chars().take(start).chain(p.text.chars().skip(end)).collect();
        p.char_offsets.drain(start..end);
        p.char_offsets[start..].iter_mut().for_each(|x| *x -= width);
        p.char_count = p.char_count.saturating_sub(width);
        for c in &mut p.char_shapes {
            // 안내문 안에서 시작하던 모양은 걷은 자리에 글 없이 남는다.
            c.start_pos = if c.start_pos >= to { c.start_pos - width } else { c.start_pos.min(from) };
        }
        p.field_ranges[i].end_char_idx = start;
        let back = |x: &mut usize| *x -= if *x >= end { count } else { 0 };
        for r in p.field_ranges.iter_mut().enumerate().filter(|(k, _)| *k != i).map(|x| x.1) {
            back(&mut r.start_char_idx);
            back(&mut r.end_char_idx);
        }
        p.orphan_field_ends.iter_mut().for_each(|e| back(&mut e.char_idx));
        p.title_marks.iter_mut().for_each(|t| back(&mut t.char_idx));
        for m in p.markpen_marks.iter_mut().filter(|m| m.utf16_pos >= Some(to)) {
            back(&mut m.char_idx);
            m.utf16_pos = m.utf16_pos.map(|x| if x == to { x + 8 } else { x } - width);
        }
        for spaces in [Some(&mut p.literal_figure_spaces), p.nb_space_control_indices.as_mut()].into_iter().flatten() {
            spaces.retain(|x| !(start..end).contains(x));
            spaces.iter_mut().for_each(back);
        }
        if p.nb_space_control_indices.as_ref().is_some_and(Vec::is_empty) {
            p.control_mask &= !(1 << 0x1E);
        }
    }
}

// ---- 모든 문단 ----

/// 문단 목록마다 도는 함수들. rhwp의 `model::identity::walk`(밖에서 부를 수 없다)가 도는 목록과 같다: 칸, 캡션, 글상자, 머리말·꼬리말, 각주·미주,
/// 숨은 설명, 메모 글, 바탕쪽. 읽기만 하는 것과 고치는 것을 같은 글로 짓는다.
macro_rules! walker {
    ($iter:ident, $drawing_of:ident $(, $m:tt)?) => {
        use super::*;

        pub(in crate::preserve) fn list(paras: &$($m)? [Paragraph], visit: &mut impl FnMut(&$($m)? Paragraph)) {
            for p in paras {
                visit(p);
                p.controls.$iter().for_each(|c| control(c, visit));
            }
        }

        pub(super) fn control(c: &$($m)? Control, visit: &mut impl FnMut(&$($m)? Paragraph)) {
            match c {
                Control::Table(t) => {
                    caption(&$($m)? t.caption, visit);
                    t.cells.$iter().for_each(|c| list(&$($m)? c.paragraphs, visit));
                }
                Control::Shape(s) => shape(s, visit),
                Control::Picture(p) => caption(&$($m)? p.caption, visit),
                Control::Header(h) => list(&$($m)? h.paragraphs, visit),
                Control::Footer(f) => list(&$($m)? f.paragraphs, visit),
                Control::Footnote(n) => list(&$($m)? n.paragraphs, visit),
                Control::Endnote(n) => list(&$($m)? n.paragraphs, visit),
                Control::HiddenComment(c) => list(&$($m)? c.paragraphs, visit),
                Control::Field(f) => list(&$($m)? f.memo_paragraphs, visit),
                Control::SectionDef(s) => s.master_pages.$iter().for_each(|m| list(&$($m)? m.paragraphs, visit)),
                _ => {}
            }
        }

        fn shape(s: &$($m)? ShapeObject, visit: &mut impl FnMut(&$($m)? Paragraph)) {
            match s {
                ShapeObject::Group(g) => {
                    caption(&$($m)? g.caption, visit);
                    g.children.$iter().for_each(|s| shape(s, visit));
                }
                ShapeObject::Picture(p) => caption(&$($m)? p.caption, visit),
                ShapeObject::Chart(c) => {
                    caption(&$($m)? c.caption, visit);
                    drawing(&$($m)? c.drawing, visit);
                }
                ShapeObject::Ole(o) => {
                    caption(&$($m)? o.caption, visit);
                    drawing(&$($m)? o.drawing, visit);
                }
                _ => {
                    if let Some(d) = s.$drawing_of() {
                        drawing(d, visit);
                    }
                }
            }
        }

        fn drawing(d: &$($m)? DrawingObjAttr, visit: &mut impl FnMut(&$($m)? Paragraph)) {
            caption(&$($m)? d.caption, visit);
            if let Some(b) = &$($m)? d.text_box {
                list(&$($m)? b.paragraphs, visit);
            }
        }

        fn caption(c: &$($m)? Option<Caption>, visit: &mut impl FnMut(&$($m)? Paragraph)) {
            if let Some(c) = c {
                list(&$($m)? c.paragraphs, visit);
            }
        }
    };
}

mod change {
    walker!(iter_mut, drawing_mut, mut);
}

mod read {
    walker!(iter, drawing);
}

use change::list;

/// 문단 목록의 모든 문단(안에 든 것까지)을 고친다.
pub(super) fn list_mut(paras: &mut [Paragraph], visit: &mut impl FnMut(&mut Paragraph)) {
    list(paras, visit);
}

/// `list_mut`과 같은 차례로 읽는다.
pub(super) fn list_ref(paras: &[Paragraph], visit: &mut impl FnMut(&Paragraph)) {
    read::list(paras, visit);
}

/// 문서의 모든 문단을 읽는다. 구역이 따로 든 바탕쪽도 본다.
pub(crate) fn each(doc: &Document, visit: &mut impl FnMut(&Paragraph)) {
    for s in &doc.sections {
        read::list(&s.paragraphs, visit);
        s.section_def.master_pages.iter().for_each(|m| read::list(&m.paragraphs, visit));
    }
}

/// 문서의 모든 문단을 한 번씩 읽는다. [`each`]는 바탕쪽을 구역 정의 컨트롤에서도 보고 구역에서도 보는데, 컨트롤이 든 것은 형식마다 다르다: hwp에서 연 것에는
/// 마지막 쪽과 임의 쪽의 바탕쪽이 없다. 여기서는 구역이 든 것만 본다.
pub(crate) fn once(doc: &Document, visit: &mut impl FnMut(&Paragraph)) {
    for s in &doc.sections {
        for p in &s.paragraphs {
            visit(p);
            p.controls.iter().filter(|c| !matches!(c, Control::SectionDef(_))).for_each(|c| read::control(c, visit));
        }
        s.section_def.master_pages.iter().for_each(|m| read::list(&m.paragraphs, visit));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rhwp::model::control::{Field, FieldType, HiddenComment};
    use rhwp::model::document::Section;
    use rhwp::model::footnote::{Endnote, Footnote};
    use rhwp::model::header_footer::{Footer, Header, MasterPage};
    use rhwp::model::image::Picture;
    use rhwp::model::paragraph::{CharShapeRef, OrphanFieldEnd, TitleMark};
    use rhwp::model::shape::{GroupShape, RectangleShape, TextBox};
    use rhwp::model::table::{Cell, Table};

    fn mark(char_idx: usize, color: Option<&str>) -> MarkpenMark {
        MarkpenMark { char_idx, color: color.map(String::from), utf16_pos: None }
    }

    /// 글 네 글자에 표지 셋을 놓는 모든 자리와 필드 표지의 모든 자리에서, rhwp의 셈을 그대로 흉내 낸 값이 제자리로 돌아온다.
    #[test]
    fn every_place_comes_back() {
        const LEN: usize = 4;
        for colors in [[Some("#FFFF00"), None, Some("")], [Some("#FF0000"), Some("#00FF00"), None], [None, None, None]] {
            for i in 0..=LEN {
                for j in i..=LEN {
                    for k in j..=LEN {
                        let marks = [mark(i, colors[0]), mark(j, colors[1]), mark(k, colors[2])];
                        for at in 0..=LEN {
                            // 같은 자리의 표지는 필드의 앞이거나 뒤다.
                            for before in 0..=marks.len() {
                                let fits = marks[..before].iter().all(|m| m.char_idx <= at) && marks[before..].iter().all(|m| at <= m.char_idx);
                                if fits {
                                    let read = at + marks[..before].iter().map(part_len).sum::<usize>();
                                    assert_eq!(written_at(&marks, read), Some(at), "{marks:?} {at} {before}");
                                }
                            }
                        }
                    }
                }
            }
        }
        // 나올 수 없는 값은 답하지 않는다.
        assert_eq!(written_at(&[mark(2, Some("#FFFF00"))], 5), None);
    }

    /// "가나다라": 형광펜 0~2, 필드 2~4. rhwp는 13~15로 읽는다.
    fn far() -> Paragraph {
        Paragraph {
            text: "가나다라".into(),
            markpen_marks: vec![mark(0, Some("#FFFF00")), mark(2, None)],
            field_ranges: vec![FieldRange { start_char_idx: 13, end_char_idx: 15, ..Default::default() }],
            controls: vec![Control::Field(Field::default())],
            ..Paragraph::default()
        }
    }

    fn right(p: &Paragraph) -> bool {
        (p.field_ranges[0].start_char_idx, p.field_ranges[0].end_char_idx) == (2, 4)
    }

    /// 문단 목록이 있는 곳마다 하나씩 놓고 모두 바로잡히는지 본다.
    #[test]
    fn every_list_is_walked() {
        fn host(c: Control) -> Paragraph {
            Paragraph { controls: vec![c], ..Paragraph::default() }
        }
        let list = || vec![far()];
        let boxed = || {
            let mut r = RectangleShape::default();
            r.drawing.text_box = Some(TextBox { paragraphs: list(), ..Default::default() });
            r.drawing.caption = Some(Caption { paragraphs: list(), ..Default::default() });
            ShapeObject::Rectangle(r)
        };
        let captioned = || Some(Caption { paragraphs: list(), ..Default::default() });
        let master = || vec![MasterPage { paragraphs: list(), ..Default::default() }];
        let mut section = Section::default();
        section.section_def.master_pages = master();
        let own = rhwp::model::document::SectionDef { master_pages: master(), ..Default::default() };
        section.paragraphs = vec![
            far(),
            host(Control::Table(Box::new(Table { caption: captioned(), cells: vec![Cell { paragraphs: list(), ..Default::default() }], ..Default::default() }))),
            host(Control::Shape(Box::new(boxed()))),
            host(Control::Shape(Box::new(ShapeObject::Group(GroupShape { caption: captioned(), children: vec![boxed()], ..Default::default() })))),
            host(Control::Picture(Box::new(Picture { caption: captioned(), ..Default::default() }))),
            host(Control::Header(Box::new(Header { paragraphs: list(), ..Default::default() }))),
            host(Control::Footer(Box::new(Footer { paragraphs: list(), ..Default::default() }))),
            host(Control::Footnote(Box::new(Footnote { paragraphs: list(), ..Default::default() }))),
            host(Control::Endnote(Box::new(Endnote { paragraphs: list(), ..Default::default() }))),
            host(Control::HiddenComment(Box::new(HiddenComment { paragraphs: list() }))),
            host(Control::Field(Field { memo_paragraphs: list(), ..Default::default() })),
            host(Control::SectionDef(Box::new(own))),
        ];
        let mut doc = Document { sections: vec![section], ..Default::default() };
        assert!(unpen(&mut doc, || None));
        let all = format!("{:?}", doc.sections);
        let (total, moved) = (all.matches("start_char_idx: ").count(), all.matches("start_char_idx: 2, end_char_idx: 4").count());
        assert_eq!((total, moved), (17, 17));
    }

    /// "가안내나": 글자 1~3이 안내문("안내")인 누름틀. 표지는 앞에 형광펜 하나, 뒤에 형광펜의 끝.
    fn guided() -> Paragraph {
        let slot = Field { field_type: FieldType::ClickHere, command: Field::build_clickhere_command("안내", ""), ..Default::default() };
        assert_eq!(slot.guide_text(), Some("안내"));
        Paragraph {
            text: "가안내나".into(),
            char_offsets: vec![0, 9, 10, 19],
            char_count: 21,
            char_shapes: [(0, 1), (9, 2), (10, 3), (19, 4)].map(|(start_pos, char_shape_id)| CharShapeRef { start_pos, char_shape_id }).to_vec(),
            markpen_marks: [(0, 0, Some("#FFFF00")), (4, 20, None)]
                .map(|(char_idx, at, color)| MarkpenMark { utf16_pos: Some(at), ..mark(char_idx, color) })
                .to_vec(),
            field_ranges: vec![FieldRange { start_char_idx: 1, end_char_idx: 3, ..Default::default() }],
            controls: vec![Control::Field(slot)],
            ..Paragraph::default()
        }
    }

    fn residue(p: &Paragraph) -> Option<GuideResidue> {
        let Control::Field(f) = &p.controls[0] else { panic!("필드") };
        f.guide_residue.clone()
    }

    #[test]
    fn a_guide_is_taken_out_with_everything_after_it() {
        let mut p = guided();
        p.orphan_field_ends = vec![OrphanFieldEnd { char_idx: 4, ..Default::default() }];
        p.title_marks = vec![TitleMark { char_idx: 3, ignore: false }];
        p.literal_figure_spaces = vec![0, 2, 3];
        p.nb_space_control_indices = Some(vec![1]);
        p.control_mask = 1 << 0x1E | 1;
        blank_guides(&mut p);
        assert_eq!((p.text.as_str(), p.char_offsets.as_slice(), p.char_count), ("가나", [0, 17].as_slice(), 19));
        assert_eq!(p.char_shapes.iter().map(|c| (c.start_pos, c.char_shape_id)).collect::<Vec<_>>(), [(0, 1), (9, 2), (9, 3), (17, 4)]);
        assert_eq!(p.markpen_marks.iter().map(|m| (m.char_idx, m.utf16_pos)).collect::<Vec<_>>(), [(0, Some(0)), (2, Some(18))]);
        assert_eq!((p.field_ranges[0].start_char_idx, p.field_ranges[0].end_char_idx), (1, 1));
        assert_eq!((p.orphan_field_ends[0].char_idx, p.title_marks[0].char_idx), (2, 1));
        assert_eq!((p.literal_figure_spaces.as_slice(), p.nb_space_control_indices.as_deref(), p.control_mask), ([0, 1].as_slice(), Some([].as_slice()), 1));
        assert_eq!(residue(&p), Some(GuideResidue { text: "안내".into(), char_shape_id: 2 }));
    }

    /// 틀 안의 끝(칸 11)에 걸린 표지는 틀 뒤로 간다.
    #[test]
    fn a_pen_between_the_guide_and_the_end_moves_out() {
        let mut p = guided();
        (p.markpen_marks[1].char_idx, p.markpen_marks[1].utf16_pos) = (3, Some(11));
        blank_guides(&mut p);
        assert_eq!((p.text.as_str(), p.char_offsets.as_slice()), ("가나", [0, 17].as_slice()));
        assert_eq!(p.markpen_marks.iter().map(|m| (m.char_idx, m.utf16_pos)).collect::<Vec<_>>(), [(0, Some(0)), (1, Some(17))]);
        assert!(residue(&p).is_some());
    }

    #[test]
    fn a_guide_mixed_with_other_things_stays() {
        for change in [
            (|p| p.markpen_marks[0].utf16_pos = Some(9)) as fn(&mut Paragraph),
            |p| p.markpen_marks[1].utf16_pos = Some(10),
            |p| p.markpen_marks[1].utf16_pos = None,
            |p| p.title_marks = vec![TitleMark { char_idx: 2, ignore: false }],
            |p| p.orphan_field_ends = vec![OrphanFieldEnd { char_idx: 2, ..Default::default() }],
            |p| p.field_ranges.push(FieldRange { start_char_idx: 0, end_char_idx: 2, control_idx: 9, ..Default::default() }),
            |p| p.char_offsets = vec![0, 9, 18, 27],
            |p| p.text = "가안나나".into(),
            |p| {
                let Control::Field(f) = &mut p.controls[0] else { panic!("필드") };
                f.properties = 1 << 15;
            },
        ] {
            let mut p = guided();
            change(&mut p);
            let was = format!("{p:?}");
            blank_guides(&mut p);
            assert_eq!(format!("{p:?}"), was);
        }
    }

    /// "가나다라마바": 글자 3 앞의 누름틀에서 안내문 두 글자가 걷혔고, 형광펜(4~5)과 필드(5~6)는 걷기 전 자리에 남았다.
    fn taken() -> Paragraph {
        let slot = Field { guide_residue: Some(GuideResidue { text: "안내".into(), char_shape_id: 0 }), ..Default::default() };
        let range = |start_char_idx, end_char_idx, control_idx| FieldRange { start_char_idx, end_char_idx, control_idx, ..Default::default() };
        let pen = |char_idx, at, color| MarkpenMark { utf16_pos: Some(at), ..mark(char_idx, color) };
        Paragraph {
            text: "가나다라마바".into(),
            markpen_marks: vec![pen(6, 22, Some("#FFFF00")), pen(7, 23, None)],
            field_ranges: vec![range(3, 3, 0), range(5 + 11, 6 + 11, 1)],
            controls: vec![Control::Field(slot), Control::Field(Field::default())],
            ..Paragraph::default()
        }
    }

    #[test]
    fn pens_follow_the_guides_taken_before_them() {
        let mut p = taken();
        assert_eq!(settle(&mut p), Some(true));
        assert_eq!(p.markpen_marks.iter().map(|m| (m.char_idx, m.utf16_pos)).collect::<Vec<_>>(), [(4, Some(20)), (5, Some(21))]);
        assert_eq!(p.field_ranges.iter().map(|r| (r.start_char_idx, r.end_char_idx)).collect::<Vec<_>>(), [(3, 3), (5, 6)]);
        for change in [
            // 당기면 걷힌 틀보다 앞이거나 글보다 뒤다.
            (|p| p.markpen_marks[0].char_idx = 4) as fn(&mut Paragraph),
            |p| p.markpen_marks[1].char_idx = 9,
            |p| p.markpen_marks[0].utf16_pos = None,
            |p| p.markpen_marks[0].utf16_pos = Some(1),
            |p| p.orphan_field_ends = vec![OrphanFieldEnd { char_idx: 5 + 11, ..Default::default() }],
            |p| p.title_marks = vec![TitleMark { char_idx: 5, ignore: false }],
        ] {
            let mut p = taken();
            change(&mut p);
            let was = format!("{p:?}");
            assert_ne!(settle(&mut p), Some(true));
            assert_eq!(format!("{p:?}"), was);
        }
    }

    /// 칠한 안내문 뒤에 빈칸 열한 칸이 이어져 rhwp가 빈칸까지 걷은 문단. 당긴 형광펜은 걷힌 틀보다 앞에 놓이고, 그대로 세면 그 틀까지 앞으로 간다.
    #[test]
    fn a_painted_guide_taken_with_the_spaces_after_it_is_left() {
        let mut p = taken();
        p.text = format!("{}(서명)바", "가".repeat(20));
        let Control::Field(f) = &mut p.controls[0] else { panic!("필드") };
        f.guide_residue = Some(GuideResidue { text: format!("안내말{}", " ".repeat(11)), char_shape_id: 0 });
        (p.markpen_marks[0].char_idx, p.markpen_marks[1].char_idx) = (20, 23);
        (p.markpen_marks[0].utf16_pos, p.markpen_marks[1].utf16_pos) = (Some(28), Some(31));
        (p.field_ranges[0].start_char_idx, p.field_ranges[0].end_char_idx) = (20, 20);
        (p.field_ranges[1].start_char_idx, p.field_ranges[1].end_char_idx) = (24 + 11, 25 + 11);
        let was = format!("{p:?}");
        assert_ne!(settle(&mut p), Some(true));
        assert_eq!(format!("{p:?}"), was);
    }

    /// 셈이 맞지 않거나, 걷힌 안내문만큼 당길 수 없거나, 형광펜이나 필드가 없으면 그대로 둔다. 다른 문단으로 이어진 필드의 끝도 옮긴다.
    #[test]
    fn only_paragraphs_that_add_up_are_changed() {
        let mut p = far();
        assert!(settle(&mut p) == Some(true) && right(&p));
        let mut p = far();
        p.orphan_field_ends = vec![OrphanFieldEnd { char_idx: 9, ..Default::default() }];
        assert!(settle(&mut p) == Some(true) && right(&p));
        assert_eq!(p.orphan_field_ends[0].char_idx, 0);
        for change in [
            (|p| p.field_ranges[0].end_char_idx = 16) as fn(&mut Paragraph),
            |p| p.orphan_field_ends = vec![OrphanFieldEnd { char_idx: 5, ..Default::default() }],
            |p| p.markpen_marks.clear(),
            |p| p.field_ranges.clear(),
            |p| {
                let Control::Field(f) = &mut p.controls[0] else { panic!("필드") };
                f.guide_residue = Some(GuideResidue { text: "안내".into(), char_shape_id: 0 });
            },
        ] {
            let mut p = far();
            change(&mut p);
            let was = format!("{p:?}");
            assert_ne!(settle(&mut p), Some(true));
            assert_eq!(format!("{p:?}"), was);
        }
    }
}
