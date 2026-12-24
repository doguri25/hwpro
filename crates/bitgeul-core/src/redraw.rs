//! 쪽을 새로 그리기 전에 rhwp의 묵은 셈을 버린다.
//!
//! rhwp 0.9.2의 놓기 엔진(`LayoutEngine`)은 칸과 표의 줄 높이 셈을 **메모리 주소**로 기억한다(`cell_units_cache`,
//! `table_nested_text_flag_cache`, `nested_table_body_height_cache` 들). 그런데 쪽을 그릴 때마다 어떤 문단은 통째로 베껴서 그린다:
//! 줄이 없는 문단이 하나라도 있는 머리말·꼬리말의 모든 문단, 미주를 놓는 구역의 모든 문단, 글상자의 문단(늘은 아니다). 베낀 표는 다
//! 그리면 풀리지만 그 주소로 적은 셈은 남고, 다음 쪽을 그리며 베낀 다른 표가 같은 주소를 받으면 남의 높이를 물려받는다. 그러면 칸
//! 글이 위아래로 밀려 그려지고(가운데 맞춤이 남의 높이로 셈해진다) 저장 검증이 멀쩡한 저장본을 거절한다. 주소가 겹치는지는 할당기에
//! 달려 같은 문서라도 어떤 때만 그렇다.
//!
//! 셈은 쪽 나눔을 다시 할 때만 비워지므로, 쪽을 새로 그리게 하는 우리 길은 모두 그 직전에 `settle`을 지난다(엔진은 답을 기억하는
//! `DocEngine::settle`). 버리는 것은 언제든 다시 셈할 수 있는 것뿐이다. 칸 글을 고친 표의 표식(`text_reflowed_tables`)도 주소로
//! 기억하지만 저장할 때 쓰는 **지켜야 할** 것이고, 여기서 건드리지 않는다(`engine::zone_edit::keep_tables`가 지킨다).
//!
//! 버리면 rhwp가 그려 둔 쪽 나무도 함께 사라져(셈만 비우는 공개 함수가 없다) 같은 쪽을 물을 때마다 새로 짓게 된다. 그래서 엔진은 버리지
//! 않아도 되는 것을 `Kept`에 적어 둔다.
//!
//! 남는 것: 한 번에 그리는 동안에는 버리지 못한다. 여러 쪽을 이어 그리는 PDF와, 한 쪽 안에서 머리말과 꼬리말을 모두 베끼고 둘 다 칸 안에
//! 표가 든 경우는 앞에서 풀린 표의 셈을 뒤의 표가 물려받을 수 있다.

use std::sync::Arc;

use rhwp::diagnostics::perf_counters::page_tree_builds;
use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::render_tree::PageRenderTree;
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

/// 쪽 개체 목록을 기억하는 쪽 수. 화면은 한 번에 8쪽까지 묻는다.
const LAYOUTS_MAX: usize = 8;

/// 베껴 그리는 문서에서 버리지 않고 다시 쓸 수 있는 것. 문서가 바뀔 수 있는 곳마다 `clear`로 지우고, 배치 안에서는 아무것도 적지 않는다.
///
/// rhwp에 남은 쪽 나무는 마지막 `forget` 뒤 맨 처음 지은 것 하나만 믿는다: 두 번째부터는 앞의 셈을 물려받았을 수 있다. 그래서 그 뒤로 쪽을
/// **한 번만** 지었을 때만 남은 것으로 치고, rhwp가 세는 쪽 짓기 수(프로세스 전체)가 그대로인지로 확인한다. 다른 길이 이 문서를
/// 그렸거나 다른 스레드가 다른 문서를 그렸으면 수가 달라져 버리는 쪽으로 기운다.
#[derive(Default)]
pub(crate) struct Kept {
    /// 마지막 `forget` 때의 짓기 수.
    forgot: Option<u64>,
    /// 나무가 남은 쪽과 그때의 짓기 수.
    page: Option<(u32, u64)>,
    /// 버린 직후에 지은 쪽 개체 목록(`get_page_control_layout_native`). 오래된 것부터 지운다.
    layouts: Vec<(u32, Arc<str>)>,
    /// 버린 직후에 우리가 지은 나무 하나. rhwp는 `build_page_render_tree`의 나무를 남기지 않는다.
    tree: Option<(u32, Arc<PageRenderTree>)>,
    /// 배치 안이라 적지 않는다.
    pub shut: bool,
}

impl Kept {
    pub fn clear(&mut self) {
        *self = Kept { shut: self.shut, ..Kept::default() };
    }

    /// 방금 버렸다(`forget`).
    pub fn forgot(&mut self) {
        (self.page, self.forgot) = (None, (!self.shut).then(page_tree_builds));
    }

    /// 방금 쪽 `page`를 rhwp가 나무를 남기는 길로 그렸다. 버린 뒤 지은 것이 그 하나뿐이면 남은 것으로 적는다.
    pub fn mark(&mut self, page: u32) {
        let now = page_tree_builds();
        if self.forgot.is_some_and(|n| now == n + 1) {
            self.page = Some((page, now));
        }
    }

    /// 버리지 않고 다시 볼 수 있는 쪽.
    pub fn page(&self) -> Option<u32> {
        self.page.filter(|(_, n)| *n == page_tree_builds()).map(|(p, _)| p)
    }

    pub fn layout(&self, page: u32) -> Option<Arc<str>> {
        self.layouts.iter().find(|(p, _)| *p == page).map(|(_, l)| l.clone())
    }

    pub fn put_layout(&mut self, page: u32, layout: Arc<str>) {
        if !self.shut {
            if self.layouts.len() >= LAYOUTS_MAX {
                self.layouts.remove(0);
            }
            self.layouts.push((page, layout));
        }
    }

    pub fn tree(&self, page: u32) -> Option<Arc<PageRenderTree>> {
        self.tree.as_ref().filter(|(p, _)| *p == page).map(|(_, t)| t.clone())
    }

    pub fn put_tree(&mut self, page: u32, tree: Arc<PageRenderTree>) {
        if !self.shut {
            self.tree = Some((page, tree));
        }
    }
}

/// 이제까지 쪽을 지은 횟수. 그대로면 그 사이의 답은 남은 나무에서만 나왔다.
pub(crate) fn builds() -> u64 {
    page_tree_builds()
}

/// rhwp가 그릴 때 베끼는 문단에 표가 있는가: 줄이 없는 문단이 있는 머리말·꼬리말의 표, 글상자의 표, 또는 미주가 있는 문서의 모든 표.
/// 글상자는 표 칸 안이면 늘, 본문이면 줄을 다시 나눌 때만 베끼지만 가리지 않는다. 미주도 어느 구역에 놓이는지 가리지 않는다(문서 끝에
/// 놓는 미주는 마지막 구역에 모여, 미주가 없는 구역의 표도 베낀다). 바탕쪽과 각주는 제자리의 표를 그린다.
pub(crate) fn copies_tables(doc: &Document) -> bool {
    let mut seen = Seen::default();
    for s in &doc.sections {
        seen.walk(&s.paragraphs, false);
        s.section_def.master_pages.iter().for_each(|m| seen.walk(&m.paragraphs, false));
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
    /// `copied`는 이 문단들을 베껴 그리는가.
    fn walk(&mut self, paras: &[Paragraph], copied: bool) {
        // 머리말·꼬리말은 줄이 없는 문단이 하나라도 있으면 목록을 통째로 베낀다.
        let margin = |list: &[Paragraph]| copied || list.iter().any(|p| p.line_segs.is_empty());
        for c in paras.iter().flat_map(|p| &p.controls) {
            match c {
                Control::Table(t) => {
                    self.table = true;
                    self.copied |= copied;
                    t.cells.iter().for_each(|c| self.walk(&c.paragraphs, copied));
                }
                Control::Header(h) => self.walk(&h.paragraphs, margin(&h.paragraphs)),
                Control::Footer(f) => self.walk(&f.paragraphs, margin(&f.paragraphs)),
                Control::Footnote(n) => self.walk(&n.paragraphs, copied),
                Control::Endnote(n) => {
                    self.endnote = true;
                    self.walk(&n.paragraphs, copied);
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
    use rhwp::model::control::Control;
    use rhwp::model::document::Document;
    use rhwp::model::paragraph::{LineSeg, Paragraph};
    use rhwp::DocumentCore;

    use super::copies_tables;
    use crate::engine::DocEngine;
    use crate::protocol::{EditCmd, TextPos};
    use crate::testkit::{big_table_fixture, edit_fixture, margin_table_fixture, zone_fixture, EditFixture};

    fn open(o: &[u8]) -> DocumentCore {
        DocumentCore::from_bytes(o).expect("열기")
    }

    /// 머리말과 꼬리말의 문단 목록들.
    fn margins(doc: &mut Document) -> Vec<&mut Vec<Paragraph>> {
        let controls = doc.sections.iter_mut().flat_map(|s| &mut s.paragraphs).flat_map(|p| &mut p.controls);
        controls
            .filter_map(|c| match c {
                Control::Header(h) => Some(&mut h.paragraphs),
                Control::Footer(f) => Some(&mut f.paragraphs),
                _ => None,
            })
            .collect()
    }

    /// 머리말·꼬리말의 표는 그 목록에 줄이 없는 문단이 있을 때만 베낀다. 본문 표만 있는 문서도 쪽마다 다시 셈하지 않는다.
    #[test]
    fn only_copied_tables_are_measured_again() {
        for hwpx in [false, true] {
            assert!(copies_tables(open(&zone_fixture(hwpx)).document()), "hwpx {hwpx}: 미주와 표");
            assert!(!copies_tables(open(&big_table_fixture(hwpx, 20)).document()), "hwpx {hwpx}: 본문 표");

            let mut core = open(&margin_table_fixture(hwpx));
            let doc = core.document_mut();
            let mut lists = margins(doc);
            assert_eq!(lists.len(), 2, "hwpx {hwpx}: 머리말과 꼬리말");
            lists.iter_mut().flat_map(|l| l.iter_mut()).for_each(|p| p.line_segs = vec![LineSeg::default()]);
            assert!(!copies_tables(doc), "hwpx {hwpx}: 줄이 다 있는 머리말·꼬리말의 표");
            // 표가 든 문단이 아니어도 목록을 통째로 베낀다.
            margins(doc)[0][0].line_segs.clear();
            assert!(copies_tables(doc), "hwpx {hwpx}: 줄이 없는 문단이 있는 머리말의 표");
        }
    }

    /// 바탕쪽과 각주에 바로 든 표는 베끼지 않는다.
    #[test]
    fn master_page_and_footnote_tables_stay_in_place() {
        let mut core = open(&zone_fixture(true));
        let doc = core.document_mut();
        let sec = &mut doc.sections[0];
        let table = sec.paragraphs[1].clone();
        sec.section_def.master_pages = vec![rhwp::model::header_footer::MasterPage { paragraphs: vec![table.clone()], ..Default::default() }];
        for p in &mut sec.paragraphs {
            p.controls.retain(|c| matches!(c, Control::Footnote(_)));
            for c in &mut p.controls {
                if let Control::Footnote(n) = c {
                    n.paragraphs = vec![table.clone()];
                }
            }
        }
        assert!(!copies_tables(doc));
    }

    /// 여러 구역에서 문서 끝에 놓는 미주는 마지막 구역에 모인다. 표가 미주와 다른 구역에 있어도 베낀다.
    #[test]
    fn endnotes_gather_in_the_last_section() {
        let mut core = open(&zone_fixture(true));
        let doc = core.document_mut();
        let tables = open(&big_table_fixture(true, 20)).document().sections[0].clone();
        doc.sections[0].paragraphs.iter_mut().for_each(|p| p.controls.retain(|c| matches!(c, Control::Endnote(_))));
        assert!(!copies_tables(doc), "미주만");
        doc.sections.push(tables);
        assert!(copies_tables(doc), "1구역의 미주, 2구역의 표");
    }

    /// 답은 고칠 때마다(되돌리기와 다시 하기도) 새로 찾는다.
    #[test]
    fn the_answer_follows_the_edits() {
        let mut core = open(&edit_fixture(EditFixture::Plain { pages: 1 }));
        core.insert_endnote_native(0, 1, 1).expect("미주");
        let mut e = DocEngine::open(&core.export_hwp_native().expect("저장")).expect("열기");
        assert!(!e.copies_tables(), "미주만");
        let at = TextPos { section: 0, para: 1, offset: 1, cell: vec![] };
        e.apply(&[EditCmd::TableCreate { at, rows: 2, cols: 2 }], 1).expect("표");
        assert!(e.copies_tables(), "표를 만든 뒤");
        e.undo(2).expect("되돌리기");
        assert!(!e.copies_tables(), "되돌린 뒤");
        e.redo(3).expect("다시 하기");
        assert!(e.copies_tables(), "다시 한 뒤");
    }
}
