//! 형광펜 뒤에 있는 필드의 자리를 바로잡는다(hwpx).
//!
//! rhwp 0.9.2는 hwpx 문단의 필드(링크, 메모, 누름틀) 자리를 셀 때 형광펜 표지(`<hp:markpenBegin color="#FFFF00"/>`)의 속 조각
//! (표시 두 글자와 색 이름)까지 글자로 센다. 그래서 한 쌍 뒤의 필드는 11글자 뒤로 읽힌다. 그대로 고치면 필드의 끝이 시작보다 앞에
//! 적히거나 엉뚱한 글이 링크에 든다. 표지 자신의 자리(`MarkpenMark`)는 맞게 읽으므로 그것으로 되돌릴 수 있다.
//!
//! 문서를 여는 길 하나(`verify::open_core`)에서만 부른다. rhwp가 스스로 고치면 두 번 당기므로 그때는 걷는다
//! (`tests/pen_fields.rs`의 `rhwp_alone_still_reads_them_too_far`가 알린다). hwp는 바르게 읽는다.

use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::{MarkpenMark, Paragraph};
use rhwp::model::shape::{Caption, DrawingObjAttr, ShapeObject};

/// rhwp가 막 읽은 hwpx 문서의 필드 자리를 바로잡는다. 바꾼 문단이 있으면 참이다(글자 사이 개체의 자리가 필드 끝에 달려 있으므로 다시
/// 조판해야 한다).
pub(super) fn unpen(doc: &mut Document) -> bool {
    let mut moved = false;
    let mut visit = |p: &mut Paragraph| moved |= settle(p);
    for s in &mut doc.sections {
        list(&mut s.paragraphs, &mut visit);
        s.section_def.master_pages.iter_mut().for_each(|m| list(&mut m.paragraphs, &mut visit));
    }
    moved
}

/// 문단 하나. 모든 자리의 답이 나올 때만 바꾼다.
fn settle(p: &mut Paragraph) -> bool {
    if p.markpen_marks.is_empty() || (p.field_ranges.is_empty() && p.orphan_field_ends.is_empty()) {
        return false;
    }
    // 누름틀의 안내문을 rhwp가 이미 걷은 문단: 걷은 뒤의 표지 자리는 줄어든 글과 맞지 않아 셈할 수 없다.
    if p.controls.iter().any(|c| matches!(c, Control::Field(f) if f.guide_residue.is_some())) {
        return false;
    }
    let len = p.text.chars().count();
    let real = |at: usize| written_at(&p.markpen_marks, at).filter(|x| *x <= len);
    let ranges: Option<Vec<_>> = p.field_ranges.iter().map(|r| Some((real(r.start_char_idx)?, real(r.end_char_idx)?))).collect();
    let ends: Option<Vec<_>> = p.orphan_field_ends.iter().map(|e| real(e.char_idx)).collect();
    let (Some(ranges), Some(ends)) = (ranges, ends) else { return false };
    let mut moved = false;
    let mut put = |to: &mut usize, x: usize| moved |= std::mem::replace(to, x) != x;
    for (r, (start, end)) in p.field_ranges.iter_mut().zip(ranges) {
        put(&mut r.start_char_idx, start);
        put(&mut r.end_char_idx, end);
    }
    p.orphan_field_ends.iter_mut().zip(ends).for_each(|(e, x)| put(&mut e.char_idx, x));
    moved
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

// ---- 모든 문단 ----

/// rhwp의 `model::identity::walk`(밖에서 부를 수 없다)가 도는 목록: 칸, 캡션, 글상자, 머리말·꼬리말, 각주·미주, 숨은 설명, 메모 글, 바탕쪽.
fn list(paras: &mut [Paragraph], visit: &mut impl FnMut(&mut Paragraph)) {
    for p in paras {
        visit(p);
        p.controls.iter_mut().for_each(|c| control(c, visit));
    }
}

fn control(c: &mut Control, visit: &mut impl FnMut(&mut Paragraph)) {
    match c {
        Control::Table(t) => {
            caption(&mut t.caption, visit);
            t.cells.iter_mut().for_each(|c| list(&mut c.paragraphs, visit));
        }
        Control::Shape(s) => shape(s, visit),
        Control::Picture(p) => caption(&mut p.caption, visit),
        Control::Header(h) => list(&mut h.paragraphs, visit),
        Control::Footer(f) => list(&mut f.paragraphs, visit),
        Control::Footnote(n) => list(&mut n.paragraphs, visit),
        Control::Endnote(n) => list(&mut n.paragraphs, visit),
        Control::HiddenComment(c) => list(&mut c.paragraphs, visit),
        Control::Field(f) => list(&mut f.memo_paragraphs, visit),
        Control::SectionDef(s) => s.master_pages.iter_mut().for_each(|m| list(&mut m.paragraphs, visit)),
        _ => {}
    }
}

fn shape(s: &mut ShapeObject, visit: &mut impl FnMut(&mut Paragraph)) {
    match s {
        ShapeObject::Group(g) => {
            caption(&mut g.caption, visit);
            g.children.iter_mut().for_each(|s| shape(s, visit));
        }
        ShapeObject::Picture(p) => caption(&mut p.caption, visit),
        ShapeObject::Chart(c) => {
            caption(&mut c.caption, visit);
            drawing(&mut c.drawing, visit);
        }
        ShapeObject::Ole(o) => {
            caption(&mut o.caption, visit);
            drawing(&mut o.drawing, visit);
        }
        _ => {
            if let Some(d) = s.drawing_mut() {
                drawing(d, visit);
            }
        }
    }
}

fn drawing(d: &mut DrawingObjAttr, visit: &mut impl FnMut(&mut Paragraph)) {
    caption(&mut d.caption, visit);
    if let Some(b) = &mut d.text_box {
        list(&mut b.paragraphs, visit);
    }
}

fn caption(c: &mut Option<Caption>, visit: &mut impl FnMut(&mut Paragraph)) {
    if let Some(c) = c {
        list(&mut c.paragraphs, visit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rhwp::model::control::{Field, GuideResidue, HiddenComment};
    use rhwp::model::document::Section;
    use rhwp::model::footnote::{Endnote, Footnote};
    use rhwp::model::header_footer::{Footer, Header, MasterPage};
    use rhwp::model::image::Picture;
    use rhwp::model::paragraph::{FieldRange, OrphanFieldEnd};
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
        let mut own = rhwp::model::document::SectionDef::default();
        own.master_pages = master();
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
        assert!(unpen(&mut doc));
        let all = format!("{:?}", doc.sections);
        let (total, moved) = (all.matches("start_char_idx: ").count(), all.matches("start_char_idx: 2, end_char_idx: 4").count());
        assert_eq!((total, moved), (17, 17));
    }

    /// 셈이 맞지 않거나, 안내문을 이미 걷었거나, 형광펜이나 필드가 없으면 그대로 둔다. 다른 문단으로 이어진 필드의 끝도 옮긴다.
    #[test]
    fn only_paragraphs_that_add_up_are_changed() {
        let mut p = far();
        assert!(settle(&mut p) && right(&p));
        let mut p = far();
        p.orphan_field_ends = vec![OrphanFieldEnd { char_idx: 9, ..Default::default() }];
        assert!(settle(&mut p) && right(&p));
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
            assert!(!settle(&mut p));
            assert_eq!(format!("{p:?}"), was);
        }
    }
}
