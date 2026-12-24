//! 쪽을 새로 그리기 전에 rhwp의 묵은 셈을 버린다.
//!
//! rhwp 0.9.2의 놓기 엔진(`LayoutEngine`)은 칸과 표의 줄 높이 셈을 **메모리 주소**로 기억한다(`cell_units_cache`,
//! `table_nested_text_flag_cache`, `nested_table_body_height_cache` 들). 그런데 쪽을 그릴 때마다 어떤 문단은 통째로 베껴서 그린다:
//! 머리말·꼬리말의 문단(저장된 줄이 없는 것이 하나라도 있으면), 미주가 있는 구역의 모든 문단, 각주와 글상자의 문단. 베낀 표는 다
//! 그리면 풀리지만 그 주소로 적은 셈은 남고, 다음 쪽을 그리며 베낀 다른 표가 같은 주소를 받으면 남의 높이를 물려받는다. 그러면 칸
//! 글이 위아래로 밀려 그려지고(가운데 맞춤이 남의 높이로 셈해진다) 저장 검증이 멀쩡한 저장본을 거절한다. 주소가 겹치는지는 할당기에
//! 달려 같은 문서라도 어떤 때만 그렇다.
//!
//! 셈은 쪽 나눔을 다시 할 때만 비워지므로, 쪽을 새로 그리게 하는 우리 길은 모두 그 직전에 `settle`을 지난다. 버리는 것은 언제든 다시
//! 셈할 수 있는 것뿐이다. 칸 글을 고친 표의 표식(`text_reflowed_tables`)도 주소로 기억하지만 저장할 때 쓰는 **지켜야 할** 것이고,
//! 여기서 건드리지 않는다(`engine::zone_edit::keep_tables`가 지킨다).

use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

/// 놓기 엔진의 셈과 그려 둔 쪽 나무를 모두 버린다. 그림은 달라지지 않는다.
pub(crate) fn forget(core: &mut DocumentCore) {
    // rhwp 0.9.2에 공개 캐시 비우기가 없어 전체 무효화를 부르는 공개 setter를 두 번 부른다. 기본값이 false라 true로 바꿀 때 무효화가
    // 일어나고, 곧바로 false로 되돌린다.
    core.set_print_bmp_full_color(true);
    core.set_print_bmp_full_color(false);
}

/// 쪽을 새로 그리게 하기 직전에 부른다. 베껴 그리는 표가 있는 문서에서만 버린다: 나머지 문서의 표는 제자리에 있어 주소가 겹치지
/// 않고, 큰 표를 쪽마다 다시 셈하면 느리다.
pub(crate) fn settle(core: &mut DocumentCore) {
    if copies_tables(core.document()) {
        forget(core);
    }
}

/// rhwp가 그릴 때 베끼는 문단에 표가 있는가: 본문(과 본문 표의 칸)이 아닌 곳의 표, 또는 미주가 있는 문서의 모든 표.
fn copies_tables(doc: &Document) -> bool {
    let mut seen = Seen::default();
    for s in &doc.sections {
        seen.walk(&s.paragraphs, false);
        s.section_def.master_pages.iter().for_each(|m| seen.walk(&m.paragraphs, true));
    }
    seen.copied || (seen.endnote && seen.table)
}

#[derive(Default)]
struct Seen {
    table: bool,
    endnote: bool,
    copied: bool,
}

impl Seen {
    fn walk(&mut self, paras: &[Paragraph], apart: bool) {
        for c in paras.iter().flat_map(|p| &p.controls) {
            match c {
                Control::Table(t) => {
                    self.table = true;
                    self.copied |= apart;
                    t.cells.iter().for_each(|c| self.walk(&c.paragraphs, apart));
                }
                Control::Header(h) => self.walk(&h.paragraphs, true),
                Control::Footer(f) => self.walk(&f.paragraphs, true),
                Control::Footnote(n) => self.walk(&n.paragraphs, true),
                Control::Endnote(n) => {
                    self.endnote = true;
                    self.walk(&n.paragraphs, true);
                }
                Control::Shape(s) => {
                    let boxes = (0..s.textbox_shape_count()).filter_map(|i| s.textbox_shape_at(i)?.drawing()?.text_box.as_ref());
                    boxes.for_each(|t| self.walk(&t.paragraphs, true));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::copies_tables;
    use crate::testkit::{big_table_fixture, margin_table_fixture, zone_fixture};
    use rhwp::DocumentCore;

    /// 본문 표만 있는 문서는 쪽마다 다시 셈하지 않는다.
    #[test]
    fn only_copied_tables_are_measured_again() {
        let copied = |o: Vec<u8>| copies_tables(DocumentCore::from_bytes(&o).expect("열기").document());
        for hwpx in [false, true] {
            assert!(copied(margin_table_fixture(hwpx)), "hwpx {hwpx}: 머리말·꼬리말의 표");
            assert!(copied(zone_fixture(hwpx)), "hwpx {hwpx}: 머리말의 표와 미주");
            assert!(!copied(big_table_fixture(hwpx, 20)), "hwpx {hwpx}: 본문 표");
        }
    }
}
