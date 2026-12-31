//! 본문 문단에 바로 달린 미주의 커서·누르기·선택·이동(docs/dev/M5-글자리-넓히기.md 18절).
//!
//! 미주에는 각주 영역 같은 마디가 없다. rhwp는 미주의 문단들을 구역 끝 본문 단 안에 이어 그리고, 그림 나무에는 본문 문단 다음 번호들을
//! 적는다(여기서 "그린 번호"). 그 번호가 어느 미주의 몇째 문단인지는 쪽 나눔이 안다(`get_endnote_source_at_native`).
//!
//! 첫 문단은 번호를 글에 섞어 그린다. 번호를 넣은 사본(`endnote_lines::drawn`)으로 글자 네모를 읽고 문단 글의 자리로 되돌린다
//! (`ParaGlyphs::after_prefix`). 각주처럼 번호 앞에는 커서가 서지 않는다.
//!
//! 첫 문단을 고친 뒤 rhwp가 다음 문단을 그 위에 겹쳐 놓는 것도 여기서 그린 쪽을 보고 푼다(`part_endnotes`).

use rhwp::model::shape::TextWrap;
use rhwp::renderer::render_tree::{BoundingBox, PageRenderTree, RenderNode, RenderNodeType};
use rhwp::DocumentCore;
use serde::Deserialize;

use super::glyphs::{self, ParaGlyphs};
use super::note::after_number;
use super::zone::{gaps, whole, Trees, View};
use super::{area_hit, attached_at, container, leaf, with_leaf};
use crate::engine::endnote_lines;
use crate::engine::error::EngineError;
use crate::engine::place::first_page;
use crate::engine::zone::{self, Zone};
use crate::engine::{edit, page_fit, zone_edit, DocEngine};
use crate::preserve::Need;
use crate::protocol::{Caret, CaretRect, CaretZone, CellStep, EditCmd, EndnoteShut, Motion, Moved, SelRect, TextPos};

/// 본문 문단에 바로 달린 미주 하나.
#[derive(Debug, Clone, Copy)]
pub(super) struct Endnote {
    section: u32,
    para: u32,
    control: u32,
}

/// 그린 번호 하나가 온 곳: 그 미주 문단의 처음(칸에 달린 미주면 칸 길 뒤에 미주의 걸음이 온다).
fn source(core: &DocumentCore, section: u32, drawn: u32) -> Option<TextPos> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Info {
        section_idx: u32,
        para_idx: u32,
        note_path: Vec<Step>,
        note_control_idx: u32,
        note_para_idx: u32,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Step {
        control_index: u32,
        cell_index: u32,
        cell_para_index: u32,
    }
    // 본문 문단이거나 없는 번호면 `{"ok":false}`라 읽히지 않는다.
    let i: Info = serde_json::from_str(&core.get_endnote_source_at_native(section as usize, drawn as usize).ok()?).ok()?;
    let host = i.note_path.iter().map(|s| CellStep { control: s.control_index, cell: s.cell_index, para: s.cell_para_index });
    let own = CellStep { control: i.note_control_idx, cell: 0, para: i.note_para_idx };
    Some(TextPos { section: i.section_idx, para: i.para_idx, offset: 0, cell: host.chain([own]).collect() })
}

/// 구역에 그려진 미주 문단들: (그린 번호, 그 문단의 처음). 그린 차례.
pub(in crate::engine) fn drawn_in(core: &DocumentCore, section: u32) -> impl Iterator<Item = (u32, TextPos)> + '_ {
    let from = core.document().sections.get(section as usize).map_or(u32::MAX, |s| s.paragraphs.len() as u32);
    (from..u32::MAX).map_while(move |v| Some((v, source(core, section, v)?)))
}

impl Endnote {
    /// `pos`가 글을 고칠 수 있는 미주의 자리면 그 미주.
    pub(super) fn of(core: &DocumentCore, pos: &TextPos) -> Option<Endnote> {
        let is = zone::zone_of(core, pos) == Ok(Zone::Endnote);
        let step = pos.cell.first().filter(|_| is)?;
        Some(Endnote { section: pos.section, para: pos.para, control: step.control })
    }

    /// 안쪽 문단 0의 처음(글자 0).
    fn start(&self) -> TextPos {
        TextPos { section: self.section, para: self.para, offset: 0, cell: vec![CellStep { control: self.control, cell: 0, para: 0 }] }
    }

    /// 첫 문단의 그린 번호.
    fn first(&self, core: &DocumentCore) -> Option<u32> {
        let start = self.start();
        drawn_in(core, self.section).find(|(_, at)| *at == start).map(|(v, _)| v)
    }

    /// `page`에 그려진 이 미주의 몇째 문단. `first`는 첫 문단의 그린 번호.
    fn read_para(&self, core: &DocumentCore, tree: &PageRenderTree, page: u32, first: u32, i: u32) -> Option<ParaGlyphs> {
        let para = container(core, &self.start()).ok()?.get(i as usize)?;
        let at = TextPos { section: self.section, para: first.checked_add(i)?, offset: 0, cell: Vec::new() };
        if i > 0 {
            return ParaGlyphs::read(tree, page, &at, para);
        }
        let (shown, len) = endnote_lines::drawn(endnote_lines::note_at(core, &self.start())?)?;
        Some(ParaGlyphs::read(tree, page, &at, &shown)?.after_prefix(len, endnote_lines::lead(para)))
    }

    fn read(&self, core: &DocumentCore, tree: &PageRenderTree, page: u32, first: u32) -> View {
        let count = container(core, &self.start()).map_or(0, |p| p.len() as u32);
        View { paras: (0..count).map(|i| self.read_para(core, tree, page, first, i)).collect() }
    }
}

/// 줄이나 표, 런의 문단: (구역, 그린 번호나 본문 문단).
fn owner(n: &RenderNode) -> Option<(u32, u32)> {
    match &n.node_type {
        RenderNodeType::Table(_) => glyphs::table_of(n).map(|t| (t.section, t.para)),
        RenderNodeType::TextLine(l) => pair(l.section_index, l.para_index),
        RenderNodeType::TextRun(run) => glyphs::place_of(run).map(|p| (p.section, p.para)),
        _ => None,
    }
}

fn pair(s: Option<usize>, p: Option<usize>) -> Option<(u32, u32)> {
    Some((u32::try_from(s?).ok()?, u32::try_from(p?).ok()?))
}

/// 한 단 안에서 `next`의 첫 줄이 `own`의 마지막 줄 맨 위에서 `advance`(px)만큼 내려오지 못하고 그 위에 놓였는가.
fn covered(n: &RenderNode, own: (u32, u32), next: (u32, u32), advance: f64) -> bool {
    fn tops(n: &RenderNode, of: (u32, u32), out: &mut Vec<f64>) {
        match owner(n) {
            Some(o) if o == of => out.push(n.bbox.y),
            Some(_) => {}
            None => n.children.iter().for_each(|c| tops(c, of, out)),
        }
    }
    if !matches!(n.node_type, RenderNodeType::Column(_)) {
        return n.children.iter().any(|c| covered(c, own, next, advance));
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    tops(n, own, &mut a);
    tops(n, next, &mut b);
    let (low, high) = (a.into_iter().reduce(f64::max), b.into_iter().reduce(f64::min));
    low.zip(high).is_some_and(|(low, high)| high < low + advance - 1.0)
}

/// 그 점에서 가장 가까운 줄이나 표의 문단: (구역, 그린 번호나 본문 문단). 점이 든 단을 먼저 고르고(옆 단으로 튀지 않게) 그 안에서 세로로
/// 가까운 것을 고른다. 줄 위가 아니고 그림 같은 개체 위면 그 개체의 문단이다. 떠 있는 표는 rhwp가 단이 아니라 쪽에 바로 붙이므로 따로 본다:
/// 점을 덮으면 그 표의 문단이고, 글 뒤로 놓인 표만 줄에게 진다.
fn nearest(tree: &PageRenderTree, x: f64, y: f64) -> Option<(u32, u32)> {
    type Owner = (u32, u32);
    #[derive(Default)]
    struct Found {
        best: Option<([f64; 4], Owner)>,
        object: Option<Owner>,
        /// 점을 덮은 떠 있는 표의 문단과, 글 뒤에 놓였는가.
        table: Option<(Owner, bool)>,
    }
    fn far(b: &BoundingBox, x: f64, y: f64) -> [f64; 3] {
        gaps((x, y), (b.x, b.y, b.x + b.width, b.y + b.height))
    }
    fn walk(n: &RenderNode, column: Option<&BoundingBox>, (x, y): (f64, f64), out: &mut Found) {
        if glyphs::is_apart(n) {
            return;
        }
        let column = if matches!(n.node_type, RenderNodeType::Column(_)) { Some(&n.bbox) } else { column };
        if let Some((column, own)) = column.zip(owner(n)) {
            let [dy, dx, mid] = far(&n.bbox, x, y);
            let key = [far(column, x, y)[1], dy, dx, mid];
            let closer = |old: &[f64; 4]| key.iter().zip(old).map(|(a, b)| a.total_cmp(b)).find(|o| o.is_ne()).is_some_and(|o| o.is_lt());
            if out.best.as_ref().is_none_or(|(old, _)| closer(old)) {
                out.best = Some((key, own));
            }
            return;
        }
        if matches!(n.node_type, RenderNodeType::Table(_)) {
            if far(&n.bbox, x, y)[..2] == [0.0, 0.0] {
                let behind = n.layer.as_ref().is_some_and(|l| l.text_wrap == Some(TextWrap::BehindText));
                out.table = owner(n).map(|own| (own, behind)).or(out.table);
            }
            return;
        }
        if out.object.is_none() && far(&n.bbox, x, y)[..2] == [0.0, 0.0] {
            out.object = match &n.node_type {
                RenderNodeType::Image(o) => pair(o.section_index, o.para_index),
                RenderNodeType::Equation(o) => pair(o.section_index, o.para_index),
                RenderNodeType::Rectangle(o) => pair(o.section_index, o.para_index),
                RenderNodeType::Ellipse(o) => pair(o.section_index, o.para_index),
                RenderNodeType::Path(o) => pair(o.section_index, o.para_index),
                RenderNodeType::Group(o) => pair(o.section_index, o.para_index),
                _ => None,
            };
        }
        n.children.iter().for_each(|c| walk(c, column, (x, y), out));
    }
    let mut out = Found::default();
    walk(&tree.root, None, (x, y), &mut out);
    let (key, line) = out.best?;
    let on_line = key[..3] == [0.0; 3];
    if let Some((own, _)) = out.table.filter(|(_, behind)| !(on_line && *behind)) {
        return Some(own);
    }
    Some(if on_line { line } else { out.object.unwrap_or(line) })
}

impl DocEngine {
    /// 첫 문단을 고친 미주에서 다음 문단이 그 위에 겹쳐 놓였으면 첫 문단의 줄을 비우고 다시 놓는다. `after_change` 뒤에 부른다.
    ///
    /// rhwp는 미주의 첫 문단에 줄이 있으면 다음 문단을 저장된 세로 자리로 되당기는데, 그 기준이 첫 문단이 놓인 곳보다 위에 있으면 겹친다.
    /// 구분선이 없는 두 단 문서의 첫 미주에서 보았다. 줄이 없으면 차례대로 놓는다. 늘 비우지 않는 까닭: 비우면 뒤 문단들이 몇 px 움직이는
    /// 문서가 있다(18절).
    pub(in crate::engine) fn part_endnotes<'a>(&mut self, cmds: impl IntoIterator<Item = &'a EditCmd>) {
        let mut notes: Vec<TextPos> = Vec::new();
        for cmd in cmds {
            let at = edit::start_pos(cmd);
            // 합치기는 앞 문단을 고친다.
            let first = leaf(&at) <= u32::from(matches!(cmd, EditCmd::JoinWithPrevious { .. }));
            if let Some(n) = Endnote::of(&self.core, &at).filter(|_| first).map(|n| n.start()).filter(|n| !notes.contains(n)) {
                notes.push(n);
            }
        }
        notes.retain(|at| self.is_covered(at) == Some(true));
        if notes.is_empty() {
            return;
        }
        for at in &notes {
            if let Ok(paras) = zone_edit::paras_mut(&mut self.core, at) {
                page_fit::clear_lines(&mut paras[0]);
            }
        }
        let again = self.begin_batch().and_then(|()| {
            let mut sections: Vec<u32> = notes.iter().map(|at| at.section).collect();
            sections.dedup();
            let placed = sections.into_iter().try_for_each(|s| self.core.refresh_section_native(s as usize).map(drop));
            self.end_batch()?;
            placed.map_err(|e| EngineError::edit_failed(format!("미주 다시 놓기: {e}")))
        });
        if let Err(e) = again {
            eprintln!("빛글: {}", e.detail);
        }
        self.repaint();
    }

    /// 다음 문단이 미주 `at`의 첫 문단 위에 겹쳐 그려졌는가. 줄이 없거나 다음 문단이 다른 단에 있으면 아니다.
    fn is_covered(&mut self, at: &TextPos) -> Option<bool> {
        let line = container(&self.core, at).ok()?.first()?.line_segs.last()?;
        let advance = f64::from(line.line_height + line.line_spacing.min(0)) / 75.0;
        let first = Endnote::of(&self.core, at)?.first(&self.core)?;
        source(&self.core, at.section, first + 1)?;
        let page = first_page(&self.core, (at.section, first + 1))?;
        let tree = self.page_tree(page)?;
        Some(covered(&tree.root, (at.section, first), (at.section, first + 1), advance))
    }

    /// 미주의 조각들(쪽마다 하나, 차례대로).
    fn endnote_views(&mut self, n: &Endnote, trees: &mut Trees) -> Vec<View> {
        let Some(first) = n.first(&self.core) else { return Vec::new() };
        let count = container(&self.core, &n.start()).map_or(0, |p| p.len() as u32);
        let last = self.core.page_count().saturating_sub(1);
        let page = |drawn: u32| source(&self.core, n.section, drawn).and_then(|_| first_page(&self.core, (n.section, drawn)));
        // 다음 미주가 시작하는 쪽까지 본다. 없으면 문서 끝까지다.
        let (from, to) = (page(first).unwrap_or(0), page(first + count).unwrap_or(last));
        let mut out = Vec::new();
        for p in from..=to {
            if let Some(tree) = trees.get(&mut self.core, p) {
                out.push(n.read(&self.core, tree, p, first));
            }
        }
        out
    }

    /// 미주 자리의 커서 네모.
    pub(super) fn endnote_rect(&mut self, n: &Endnote, pos: &TextPos) -> Option<CaretRect> {
        let views = self.endnote_views(n, &mut Trees::default());
        self.stood(views.iter(), &after_number(&self.core, pos)).map(|(_, s)| s.rect)
    }

    /// `[a, b)`(순서는 상관없다) 글자의 네모. 둘 다 `n` 안의 번호 뒤 자리다.
    pub(super) fn endnote_boxes(&mut self, n: &Endnote, a: &TextPos, b: &TextPos, trees: &mut Trees) -> Vec<SelRect> {
        if a == b {
            return Vec::new();
        }
        View::boxes(self.endnote_views(n, trees).iter(), a, b)
    }

    /// 미주 안의 이동. 각주처럼 모든 이동이 그 미주 안에서 멈춘다(`note_move`).
    pub(super) fn endnote_move(&mut self, n: &Endnote, pos: &TextPos, motion: Motion, preferred_x: Option<f32>) -> Result<Moved, EngineError> {
        let views = self.endnote_views(n, &mut Trees::default());
        self.moved_in_note(&views, pos, motion, preferred_x)
    }

    /// 쪽 좌표가 미주의 글이면 그 글 자리(못 정하면 `Some(None)`), 본문이나 여백이면 None. 고칠 수 없는 미주면 까닭(`Caret.shut`)을 붙이고,
    /// 커서가 설 수 없는 미주면 본문의 그 번호 자리를 준다.
    pub(super) fn endnote_hit(&mut self, page: u32, x: f64, y: f64) -> Option<Option<Caret>> {
        // 미주는 끝쪽들에만 그려진다. 그 앞 쪽이면 나무를 짓지 않는다.
        let starts = |s: u32| drawn_in(&self.core, s).next().and_then(|(v, _)| first_page(&self.core, (s, v)));
        let sections = 0..self.core.document().sections.len() as u32;
        if !(x.is_finite() && y.is_finite()) || !sections.filter_map(starts).any(|first| first <= page) {
            return None;
        }
        if area_hit(self.core.hit_test_header_footer_native(page, x, y)) {
            return None;
        }
        let tree = self.page_tree(page)?;
        let (section, drawn) = nearest(&tree, x, y)?;
        let at = source(&self.core, section, drawn)?;
        Some(self.endnote_in(&tree, page, drawn, &at, (x, y)))
    }

    /// 그린 번호 `drawn`(온 곳은 `at`)의 문단을 누른 자리.
    fn endnote_in(&mut self, tree: &PageRenderTree, page: u32, drawn: u32, at: &TextPos, (x, y): (f64, f64)) -> Option<Caret> {
        let n = Endnote::of(&self.core, at);
        let shut = match &n {
            _ if !self.editability.editable => None,
            None if at.cell.len() > 1 => Some(EndnoteShut::Place),
            None => Some(EndnoteShut::Layout),
            Some(_) if self.is_locked(at) => Some(EndnoteShut::Locked),
            Some(_) => zone::is_shut_note(&self.core, at).then_some(EndnoteShut::Object),
        };
        let read = || {
            let (n, i) = (n?, leaf(at));
            let glyphs = n.read_para(&self.core, tree, page, drawn.checked_sub(i)?, i)?;
            let (offset, row) = glyphs.hit(x, y)?;
            let text = &container(&self.core, at).ok()?.get(i as usize)?.text;
            let pos = after_number(&self.core, &with_leaf(at, i, whole(text, offset)));
            let rect = glyphs.caret_on(pos.offset, row)?.rect;
            Some(Caret { pos, rect: Some(rect), zone: Some(CaretZone::Endnote), after: None, shut })
        };
        read().or_else(|| {
            let shut = Some(shut?);
            let host = attached_at(&self.core, at, at.cell.len() - 1);
            let pos = host.unwrap_or_else(|| TextPos { offset: 0, cell: Vec::new(), ..*at });
            Some(Caret { pos, rect: None, zone: None, after: None, shut })
        })
    }

    /// 시험용: 구역 `section`의 미주를 접는 단들의 폭(px)과, 미주를 여는 문서인가.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn endnote_columns_for_test(&self, section: usize) -> (Vec<f64>, bool) {
        let doc = self.core.document();
        (doc.sections.get(section).map(endnote_lines::columns).unwrap_or_default(), zone::opens_endnotes(doc))
    }

    /// 원본 서식을 지키려고 잠긴 문단인가.
    fn is_locked(&mut self, at: &TextPos) -> bool {
        self.ensure_base().map_or(true, |base| !self.skips_locks() && self.pos_locked(&base, at, Need::Text))
    }
}

#[cfg(test)]
mod tests {
    use rhwp::renderer::render_tree::TextLineNode;

    use super::*;

    /// 첫 문단(그린 번호 7)의 한 줄과 다음 문단(8)의 한 줄. 줄 하나의 높이와 간격은 16px이다.
    #[test]
    fn covered_only_when_the_next_paragraph_climbs_in_the_same_column() {
        let node = |t: RenderNodeType, x: f64, y: f64, h: f64| RenderNode::new(0, t, BoundingBox::new(x, y, 270.0, h));
        let line = |para: usize, x: f64, y: f64| node(RenderNodeType::TextLine(TextLineNode::with_para(13.3, 11.0, 0, para)), x, y, 13.3);
        let page = |next: (usize, f64)| {
            let mut root = node(RenderNodeType::Body { clip_rect: None }, 0.0, 0.0, 1000.0);
            for (i, x) in [113.0, 400.0].into_iter().enumerate() {
                let mut col = node(RenderNodeType::Column(i as u16), x, 171.0, 800.0);
                if i == 0 {
                    col.children.push(line(7, x, 181.7));
                }
                if i == next.0 {
                    col.children.push(line(8, x, next.1));
                }
                root.children.push(col);
            }
            root
        };
        let is = |next| covered(&page(next), (0, 7), (0, 8), 16.0);
        assert!(is((0, 187.2)));
        assert!(!is((0, 197.7)));
        // 옆 단의 위쪽에 놓인 것은 겹친 것이 아니다.
        assert!(!is((1, 171.0)));
    }
}
