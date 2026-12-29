//! 걷힌 안내문 뒤에 남은 표지를 당긴다(hwp, hwpx).
//!
//! rhwp 0.9.2는 문서를 열며 채우지 않은 누름틀의 안내문을 글에서 걷고 뒤에 있는 필드의 자리를 그만큼 당긴다(`initial_fields.rs`). 그런데 앞 문단에서
//! 온 필드의 끝(`orphan_field_ends`)과 제목 표지, 고정폭 빈칸의 자리는 두고 간다. 그러면 여러 문단에 걸친 링크가 화면에서는 안내문의 길이만큼 뒤까지
//! 이어진 것으로 읽히고, 그 문단을 고치면 끝이 엉뚱한 글자 뒤에 적히며, 바르게 적은 저장본도 다시 읽으면 달라 저장이 거절된다.
//!
//! 걷힌 글은 필드에 남아 있으므로(`guide_residue`) 얼마나 당길지 셈할 수 있다. 형광펜이 있는 문단은 하지 않는다: 거기서는 `unpen`이 걷기 전의 문단을
//! 다시 읽어 표지까지 함께 옮긴다. 문서를 여는 길 하나(`verify::open_core`)에서만 부른다. rhwp가 스스로 당기면 두 번 당기므로 그때는 걷는다
//! (`tests/spanning_fields.rs`의 `rhwp_alone_leaves_the_end_behind`가 알린다).

use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;

use super::unpen;

/// rhwp가 막 읽은 문서에서 걷힌 안내문 뒤의 표지를 당긴다. 바꾼 문단이 있으면 참이다(다시 조판해야 한다).
pub(super) fn unguide(doc: &mut Document) -> bool {
    let mut moved = false;
    // rhwp는 구역이 따로 든 바탕쪽의 안내문은 걷지 않는다.
    doc.sections.iter_mut().for_each(|s| unpen::list_mut(&mut s.paragraphs, &mut |p| moved |= pull(p)));
    moved
}

/// 문단 하나. 바꾸었는지를 답한다.
fn pull(p: &mut Paragraph) -> bool {
    if !p.markpen_marks.is_empty() || (p.orphan_field_ends.is_empty() && p.title_marks.is_empty() && p.literal_figure_spaces.is_empty()) {
        return false;
    }
    // 걷힌 안내문의 지금 자리와 글자 수. 같은 자리에 걷힌 것이 여럿이면 적힌 차례다.
    let mut taken: Vec<(usize, usize, usize)> = p
        .field_ranges
        .iter()
        .filter_map(|r| match p.controls.get(r.control_idx)? {
            Control::Field(f) => Some((r.start_char_idx, r.control_idx, f.guide_residue.as_ref()?.text.chars().count())),
            _ => None,
        })
        .collect();
    if taken.is_empty() {
        return false;
    }
    taken.sort_unstable();
    let mut moved = false;
    let mut back = |x: &mut usize| {
        // `was`는 걷기 전의 자리에서 본 안내문의 처음이다.
        let (mut gone, mut cut) = (0, 0);
        for &(at, _, len) in &taken {
            let was = at + gone;
            cut += len.min(x.saturating_sub(was));
            gone += len;
        }
        moved |= cut > 0;
        *x -= cut;
    };
    p.orphan_field_ends.iter_mut().for_each(|e| back(&mut e.char_idx));
    p.title_marks.iter_mut().for_each(|t| back(&mut t.char_idx));
    p.literal_figure_spaces.iter_mut().for_each(&mut back);
    moved
}

#[cfg(test)]
mod tests {
    use super::*;
    use rhwp::model::control::{Field, GuideResidue};
    use rhwp::model::paragraph::{FieldRange, OrphanFieldEnd, TitleMark};

    /// 글에서 `guides`(지금 자리와 걷힌 글)를 걷은 문단. 앞 문단에서 온 끝은 걷기 전의 자리 `end`에 있다.
    fn taken(guides: &[(usize, &str)], end: usize) -> Paragraph {
        let field = |text: &str| Control::Field(Field { guide_residue: Some(GuideResidue { text: text.into(), char_shape_id: 0 }), ..Default::default() });
        Paragraph {
            text: "가나다라".into(),
            controls: guides.iter().map(|g| field(g.1)).collect(),
            field_ranges: guides.iter().enumerate().map(|(i, g)| FieldRange { start_char_idx: g.0, end_char_idx: g.0, control_idx: i, ..Default::default() }).collect(),
            orphan_field_ends: vec![OrphanFieldEnd { char_idx: end, ..Default::default() }],
            title_marks: vec![TitleMark { char_idx: end, ignore: false }],
            literal_figure_spaces: vec![end],
            ..Paragraph::default()
        }
    }

    #[test]
    fn marks_after_a_guide_come_back() {
        for (guides, end, want) in [
            (&[(1, "안내")][..], 0, 0),
            (&[(1, "안내")], 1, 1),
            (&[(1, "안내")], 3, 1),
            (&[(1, "안내")], 5, 3),
            // 둘이 맞붙어 있거나 떨어져 있다.
            (&[(1, "안내"), (1, "이름을")], 3, 1),
            (&[(1, "안내"), (1, "이름을")], 6, 1),
            (&[(1, "안내"), (2, "이름을")], 4, 2),
            (&[(1, "안내"), (2, "이름을")], 8, 3),
        ] {
            let mut p = taken(guides, end);
            assert_eq!(pull(&mut p), want != end, "{guides:?} {end}");
            assert_eq!((p.orphan_field_ends[0].char_idx, p.title_marks[0].char_idx, p.literal_figure_spaces[0]), (want, want, want), "{guides:?} {end}");
        }
        assert!(!pull(&mut taken(&[], 3)));
    }
}
