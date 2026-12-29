//! 한자리에서 끝나는 필드들의 끝 표지 차례.
//!
//! rhwp는 끝 표지를 필드의 목록(`field_ranges`) 차례로 적는다. 연 문서의 목록은 끝난 차례라 안쪽 것이 앞에 있는데, 문단을 합치거나 메모를 끼우면
//! 시작한 차례로 다시 늘어놓는다(0.9.2). 그러면 링크 안의 메모처럼 함께 끝나는 필드가 바깥 것부터 닫힌 채 저장되고(hwp는 끝 표지를 안쪽부터 짝지어
//! 읽는다), 되돌린 저장본도 받은 바이트와 달라진다. 그래서 그런 고침 뒤에 다시 끝난 차례로 놓는다.

use std::cmp::Reverse;

use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::edit::positions_of;
use super::look::paragraph_mut;
use crate::protocol::TextPos;

/// 필드의 목록을 끝나는 차례로 놓는다.
pub(super) fn order(p: &mut Paragraph) {
    p.field_ranges.sort_by_key(|r| (r.end_char_idx, r.control_idx + r.inner_slot_count, Reverse(r.control_idx)));
}

/// 이은 문단 `at`의 필드들을 바로잡는다([`joined`]).
pub(super) fn settle(core: &mut DocumentCore, at: &TextPos) {
    if let Ok(p) = paragraph_mut(core, at) {
        joined(p);
    }
}

/// 두 문단을 이은 `p`의 필드들을 끝나는 차례로 놓는다. 글이 없는 문단에서 시작해 이제 닫힌 필드는 시작한 자리도 바로잡는다: rhwp는 글 대신 앞에
/// 놓인 각주나 그림의 수를 적는다(0.9.2).
pub(super) fn joined(p: &mut Paragraph) {
    let (spots, len) = (positions_of(p), p.text.chars().count());
    for r in &mut p.field_ranges {
        r.start_char_idx = spots.get(r.control_idx).map_or(r.start_char_idx, |&x| r.start_char_idx.min(x).min(len));
    }
    order(p);
}

#[cfg(test)]
mod tests {
    use rhwp::model::paragraph::FieldRange;

    use super::*;

    #[test]
    fn inner_fields_close_first() {
        let r = |start_char_idx, end_char_idx, control_idx, inner_slot_count| FieldRange { start_char_idx, end_char_idx, control_idx, inner_slot_count, ..Default::default() };
        // `{A{B가}}{C}{D}나{E{F다}라}`: 겹친 것은 안쪽부터, 이어진 빈 것은 앞의 것부터 끝난다.
        let mut p = Paragraph { field_ranges: vec![r(0, 1, 0, 1), r(0, 1, 1, 0), r(1, 1, 2, 0), r(1, 1, 3, 0), r(2, 4, 4, 1), r(2, 3, 5, 0)], ..Default::default() };
        order(&mut p);
        assert_eq!(p.field_ranges.iter().map(|r| r.control_idx).collect::<Vec<_>>(), [1, 0, 2, 3, 5, 4]);
    }
}
