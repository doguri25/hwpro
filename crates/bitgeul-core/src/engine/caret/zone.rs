//! 머리말·꼬리말의 커서·누르기·선택·이동(두 번째 바퀴 N5 ③, docs/dev/M5-글자리-넓히기.md 4-2).
//!
//! 머리말 하나는 여러 쪽에 그려지므로 글 자리만으로는 네모가 정해지지 않는다. 들어온 쪽(`DocEngine::zone_page`)을 기억해 그
//! 쪽의 네모를 주고, 그 쪽에 더는 보이지 않으면 보이는 가장 가까운 쪽의 것을 준다. 기억한 쪽 번호는 그대로 두므로 되돌려서
//! 다시 보이면 그 쪽으로 돌아온다. 본문이나 칸의 자리를 물으면 잊는다.
//!
//! 머리말에 바로 놓인 표의 칸(14절)은 그 칸의 문단들이 목록이다. 누르기는 점을 덮는 칸을 먼저 보고, 이동은 칸을 넘지 않는다.
//!
//! 네모는 그 쪽 그림 나무의 머리말 마디에서 잰다(`glyphs`). rhwp의 머리말 커서 함수는 쓰지 않는다: 컨트롤이 아니라 (구역,
//! 적용 쪽)으로 가리켜 같은 것이 둘이면 다른 머리말을 주고, 필드 뒤의 x를 표지 글자의 너비로 잰다.

use rhwp::model::control::Control;
use rhwp::model::header_footer::HeaderFooterApply;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::renderer::pagination::{ActiveHeaderFooter, HeaderFooterRef, HeaderFooterTableStep};
use rhwp::renderer::render_tree::{PageRenderTree, RenderNode, RenderNodeType};
use rhwp::DocumentCore;
use serde::Deserialize;
use std::collections::VecDeque;

use super::glyphs::{self, ParaGlyphs, Spot};
use super::linked::link_on;
use super::{char_len, cmp_pos, container, container_end, leaf, next_boundary, with_leaf};
use crate::engine::error::EngineError;
use crate::engine::pages;
use crate::engine::place::page_range;
use crate::engine::zone::{self, Zone};
use crate::engine::zone_edit;
use crate::engine::zone_make;
use crate::engine::DocEngine;
use crate::protocol::{
    ApplyPages, BodyBox, Caret, CaretRect, CaretZone, CellStep, EditCmd, ErrorCode, FirstHidden, MarginKind, Motion, SelRect, TextPos, ZoneInfo,
    HU_PER_PX,
};

/// 보이는 쪽을 찾을 때 그림 나무를 지어 보는 최대 쪽 수. 나무를 짓기 전에 (구역, 적용 쪽)으로 거르므로, 같은 적용 쪽의 머리말이
/// 한 구역에 여럿이거나 감춘 쪽이 이어질 때만 여러 번 짓는다.
const TREES_MAX: u32 = 16;

/// 한 물음 안에서 나눠 쓰는 쪽 그림 나무들. rhwp는 나무를 물을 때마다 새로 짓는다. 문서를 고친 뒤에는 쓰지 않는다. 한 물음이 여러 쪽을
/// 이어 지으므로 지을 때마다 앞 쪽의 셈을 버린다(`redraw`).
#[derive(Default)]
pub(crate) struct Trees {
    kept: VecDeque<(u32, Option<PageRenderTree>)>,
    /// 지금까지 지은 수.
    pub(in crate::engine) built: u32,
}

/// `Trees`가 한꺼번에 드는 쪽 수(찾은 곳은 쪽 차례로 묻는다).
const TREES_KEPT: usize = 4;

impl Trees {
    pub(super) fn get(&mut self, core: &mut DocumentCore, page: u32) -> Option<&PageRenderTree> {
        let at = match self.kept.iter().position(|(p, _)| *p == page) {
            Some(at) => at,
            None => {
                self.kept.truncate(TREES_KEPT - 1);
                crate::redraw::settle(core);
                self.kept.push_front((page, core.build_page_render_tree(page).ok()));
                self.built += 1;
                0
            }
        };
        self.kept.get(at)?.1.as_ref()
    }
}

/// 머리말·꼬리말이 그려지는 쪽.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pages {
    /// 처음 보이는 쪽과 끝으로 보일 쪽(끝은 걸린 종류로만 어림한다).
    On(u32, u32),
    /// 어느 쪽에도 그려지지 않는다.
    Nowhere,
    /// 다 보지 못했다.
    Unknown,
}

/// 머리말·꼬리말 컨트롤 하나의 글, 또는 거기 바로 놓인 표의 칸 하나.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Margin {
    kind: MarginKind,
    section: u32,
    para: u32,
    control: u32,
    apply: ApplyPages,
    /// 칸이면 표가 놓인 안쪽 문단과 그 칸(문단은 0).
    cell: Option<(u32, CellStep)>,
}

fn apply_of(a: HeaderFooterApply) -> ApplyPages {
    match a {
        HeaderFooterApply::Both => ApplyPages::Both,
        HeaderFooterApply::Odd => ApplyPages::Odd,
        HeaderFooterApply::Even => ApplyPages::Even,
    }
}

fn head_foot(c: &Control) -> Option<(MarginKind, HeaderFooterApply)> {
    match c {
        Control::Header(h) => Some((MarginKind::Header, h.apply_to)),
        Control::Footer(f) => Some((MarginKind::Footer, f.apply_to)),
        _ => None,
    }
}

impl Margin {
    /// `pos`가 머리말·꼬리말(그 안의 표 칸까지) 자리면 그 컨트롤과 칸.
    pub(super) fn of(core: &DocumentCore, pos: &TextPos) -> Option<Margin> {
        if !matches!(zone::zone_of(core, pos), Ok(Zone::Header | Zone::Footer | Zone::HeaderCell | Zone::FooterCell)) {
            return None;
        }
        let first = pos.cell.first()?;
        let cell = pos.cell.get(1).map(|s| (first.para, CellStep { para: 0, ..*s }));
        Self::at(core, pos.section, pos.para, first.control).map(|m| Margin { cell, ..m })
    }

    /// 본문 문단에 바로 붙은 컨트롤이 머리말·꼬리말이면 그것.
    fn at(core: &DocumentCore, section: u32, para: u32, control: u32) -> Option<Margin> {
        let p = core.document().sections.get(section as usize)?.paragraphs.get(para as usize)?;
        let (kind, apply) = head_foot(p.controls.get(control as usize)?)?;
        Some(Margin { kind, section, para, control, apply: apply_of(apply), cell: None })
    }

    /// 안쪽 문단 0(칸이면 그 칸의 문단 0)의 처음.
    fn start(&self) -> TextPos {
        let first = CellStep { control: self.control, cell: 0, para: self.cell.map_or(0, |c| c.0) };
        let cell = std::iter::once(first).chain(self.cell.map(|c| c.1)).collect();
        TextPos { section: self.section, para: self.para, offset: 0, cell }
    }
}

/// 그림 나무의 머리말(꼬리말) 마디. 머리말은 감추기 컨트롤이 있는 쪽에 없다.
fn node_of(tree: &PageRenderTree, kind: MarginKind) -> Option<&RenderNode> {
    tree.root.children.iter().find(|n| match n.node_type {
        RenderNodeType::Header => kind == MarginKind::Header,
        RenderNodeType::Footer => kind == MarginKind::Footer,
        _ => false,
    })
}

/// 마디에 그려진 컨트롤의 (구역, 문단, 컨트롤). 걸린 것이 없으면 None.
fn source_of(node: &RenderNode) -> Option<(u32, u32, u32)> {
    let (section, r) = node.header_footer_source.as_ref()?;
    let n = |v: usize| u32::try_from(v).ok();
    Some((n(*section)?, n(r.outer_para_index)?, n(r.outer_control_index)?))
}

/// 한 쪽에 그려진 머리말·꼬리말 하나, 또는 각주의 한 조각(`note.rs`), 글상자 하나(`boxed.rs`).
pub(super) struct View {
    /// 안쪽 문단마다. 이 쪽에 없거나 글자 자리를 못 맞춘 문단(세로쓰기 등)은 None.
    pub(super) paras: Vec<Option<ParaGlyphs>>,
}

impl View {
    /// `m`(머리말·꼬리말이나 그 안의 칸)이 `node`에 그려진 것. `area`는 여백 상자.
    fn of(core: &DocumentCore, node: &RenderNode, page: u32, m: &Margin, area: &BodyBox) -> Option<View> {
        let paras = container(core, &m.start()).ok()?;
        let Some((host, cell)) = m.cell else { return Some(View::read(core, node, page, paras, area)) };
        let bounds = glyphs::margin_cell_box(node, host, &cell)?;
        let mut below = bounds.y;
        let mut out = Vec::with_capacity(paras.len());
        for (i, p) in (0u32..).zip(paras) {
            let at = CellStep { para: i, ..cell };
            let read = ParaGlyphs::read_margin_cell(node, page, host, at, p).or_else(|| {
                // 런이 없는 문단(그림만 있는 칸 따위): 칸의 왼쪽, 앞 문단 아래에 선다.
                let size = letter_height(core, p).filter(|_| p.text.is_empty())?;
                Some(ParaGlyphs::point(node, page, 0, (bounds.x, below), size))
            });
            below = read.iter().flat_map(|g| g.rows()).fold(below, |y, r| y.max(r.3));
            out.push(read);
        }
        Some(View { paras: out })
    }

    /// `area`는 여백 상자.
    fn read(core: &DocumentCore, node: &RenderNode, page: u32, paras: &[Paragraph], area: &BodyBox) -> View {
        let (x, mut below, limit) = (f64::from(area.x), f64::from(area.y), f64::from(area.y + area.height));
        let mut out = Vec::with_capacity(paras.len());
        for (i, p) in paras.iter().enumerate() {
            let read = ParaGlyphs::read_margin(node, page, i, p).or_else(|| {
                let size = letter_height(core, p).filter(|_| p.text.is_empty())?;
                Some(ParaGlyphs::bare(node, page, i, p, (x, below, limit), size))
            });
            below = read.iter().flat_map(|g| g.rows()).fold(below, |y, r| y.max(r.3));
            out.push(read);
        }
        View { paras: out }
    }

    pub(super) fn para(&self, para: u32) -> Option<&ParaGlyphs> {
        self.paras.get(para as usize)?.as_ref()
    }

    /// 차례로 이어지는 조각들에서 `at`의 커서가 선 조각과 자리. 조각이 바뀌는 자리는 앞 조각의 끝이다.
    pub(super) fn spot<'v>(views: impl Iterator<Item = &'v View>, at: &TextPos) -> Option<(usize, Spot)> {
        let mut spare = None;
        for (i, v) in views.enumerate() {
            match v.para(leaf(at)).and_then(|g| g.caret(at.offset)) {
                Some((spot, true)) => return Some((i, spot)),
                Some((spot, false)) => spare = spare.or(Some((i, spot))),
                None => {}
            }
        }
        spare
    }

    /// 조각들에서 `[a, b)`(순서는 상관없다) 글자의 네모. 둘 다 같은 문단 목록의 자리다.
    pub(super) fn boxes<'v>(views: impl Iterator<Item = &'v View> + Clone, a: &TextPos, b: &TextPos) -> Vec<SelRect> {
        let (start, end) = if cmp_pos(a, b).is_le() { (a, b) } else { (b, a) };
        let mut out = Vec::new();
        for p in leaf(start)..=leaf(end) {
            let from = if p == leaf(start) { start.offset } else { 0 };
            let to = if p == leaf(end) { end.offset } else { u32::MAX };
            out.extend(views.clone().filter_map(|v| v.para(p)).flat_map(|g| g.boxes(from, to)));
        }
        out
    }

    fn caret(&self, at: &TextPos) -> Option<Spot> {
        self.para(leaf(at))?.caret(at.offset).map(|(spot, _)| spot)
    }

    /// 모든 줄: (문단, 그 문단의 몇째 줄, 네모). 문서 차례.
    fn rows(&self) -> impl Iterator<Item = (u32, usize, (f64, f64, f64, f64))> + '_ {
        (0u32..)
            .zip(&self.paras)
            .filter_map(|(p, g)| Some((p, g.as_ref()?)))
            .flat_map(|(p, g)| g.rows().enumerate().map(move |(i, b)| (p, i, b)))
    }

    /// `(x, y)`에 가장 가까운 줄의 글 자리: (문단, offset, 줄).
    pub(super) fn hit(&self, x: f64, y: f64) -> Option<(u32, u32, usize)> {
        let far = |b: &(f64, f64, f64, f64)| gaps((x, y), *b);
        let (para, row, _) = self.rows().min_by(|a, b| nearer(&far(&a.2), &far(&b.2)))?;
        let (offset, row) = self.para(para)?.hit_row(x, y, row)?;
        Some((para, offset, row))
    }
}

/// 문단 첫 글자 모양의 글자 높이(px).
fn letter_height(core: &DocumentCore, p: &Paragraph) -> Option<f64> {
    let shape = core.document().doc_info.char_shapes.get(p.char_shape_id_at(0)? as usize)?;
    Some(f64::from(shape.base_size) / f64::from(HU_PER_PX)).filter(|size| *size > 0.0)
}

/// 점에서 줄(왼쪽, 위, 오른쪽, 아래)까지의 거리: 세로, 가로, 줄 가운데까지. 차례대로 견준다(`nearer`).
pub(super) fn gaps((x, y): (f64, f64), b: (f64, f64, f64, f64)) -> [f64; 3] {
    let gap = |v: f64, a: f64, b: f64| (a - v).max(v - b).max(0.0);
    [gap(y, b.1, b.3), gap(x, b.0, b.2), (y - (b.1 + b.3) / 2.0).abs()]
}

pub(super) fn nearer(a: &[f64; 3], b: &[f64; 3]) -> std::cmp::Ordering {
    a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])).then(a[2].total_cmp(&b[2]))
}

/// 글자 묶음 가운데면 묶음 뒤.
pub(super) fn whole(text: &str, offset: u32) -> u32 {
    offset.checked_sub(1).and_then(|o| next_boundary(text, o)).unwrap_or(offset)
}

/// 구역의 머리말·꼬리말(표 칸 안에 놓인 것까지)을 rhwp가 고를 때 쓰는 꼴로 모은다.
type Entry = (usize, HeaderFooterRef, bool, HeaderFooterApply);

fn entries(section: usize, paras: &[Paragraph]) -> Vec<Entry> {
    fn add(c: &Control, top: usize, control: usize, section: usize, path: &[HeaderFooterTableStep], out: &mut Vec<Entry>) {
        if let Some((kind, apply)) = head_foot(c) {
            let r = HeaderFooterRef { para_index: top, control_index: control, source_section_index: section, table_path: path.to_vec() };
            out.push((top, r, kind == MarginKind::Header, apply));
        } else if let Control::Table(t) = c {
            in_table(t, top, control, section, path, out);
        }
    }
    fn in_table(t: &Table, top: usize, control: usize, section: usize, path: &[HeaderFooterTableStep], out: &mut Vec<Entry>) {
        for (cell_index, cell) in t.cells.iter().enumerate() {
            for (cell_para_index, p) in cell.paragraphs.iter().enumerate() {
                let mut path = path.to_vec();
                path.push(HeaderFooterTableStep { table_control_index: control, cell_index, cell_para_index });
                p.controls.iter().enumerate().for_each(|(i, c)| add(c, top, i, section, &path, out));
            }
        }
    }
    let mut out = Vec::new();
    for (top, p) in paras.iter().enumerate() {
        p.controls.iter().enumerate().for_each(|(i, c)| add(c, top, i, section, &[], &mut out));
    }
    out
}

impl DocEngine {
    /// 물은 자리가 본문이나 칸이면 들어온 쪽을 잊는다. 각주는 누를 때(`hit`) 이미 잊었고, 화면이 뒤늦게 묻기도 하므로 그대로 둔다.
    pub(super) fn note_place(&mut self, pos: &TextPos) {
        if matches!(zone::zone_of(&self.core, pos), Ok(Zone::Body | Zone::Cell)) {
            self.zone_page = None;
        }
    }

    /// `page`에 걸린 머리말(꼬리말)이 `m`과 같은 구역의 같은 적용 쪽 것인가. 나무를 짓지 않고 거른다.
    fn may_show(&self, m: &Margin, page: u32) -> bool {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Target {
            section_index: u32,
            apply_to: u8,
        }
        let json = self.core.get_header_footer_edit_target_native(page, m.kind == MarginKind::Header).ok();
        let Some(t) = json.and_then(|j| serde_json::from_str::<Target>(&j).ok()) else { return false };
        let apply = match m.apply {
            ApplyPages::Both => 0,
            ApplyPages::Even => 1,
            ApplyPages::Odd => 2,
        };
        (t.section_index, t.apply_to) == (m.section, apply)
    }

    /// `m`이 `page`에 그려졌으면 그 마디.
    fn margin_node<'t>(&mut self, m: &Margin, page: u32, trees: &'t mut Trees) -> Option<&'t RenderNode> {
        if !self.may_show(m, page) {
            return None;
        }
        let node = node_of(trees.get(&mut self.core, page)?, m.kind)?;
        (source_of(node)? == (m.section, m.para, m.control)).then_some(node)
    }

    /// `m`이 `page`에 그려졌으면 그 그림.
    fn margin_on(&mut self, m: &Margin, page: u32, trees: &mut Trees) -> Option<View> {
        let node = self.margin_node(m, page, trees)?;
        let area = pages::margin_of(&self.page_info(page).ok()?, m.kind).ok()?;
        View::of(&self.core, node, page, m, &area)
    }

    /// `m`이 보이는 쪽의 그림: 들어온 쪽에서 가장 가까운 쪽(같은 거리면 앞쪽), 기억이 없으면 처음 보이는 쪽.
    fn margin_view(&mut self, m: &Margin, trees: &mut Trees) -> Option<View> {
        if let Some(v) = self.zone_page.and_then(|p| self.margin_near(m, p, trees)) {
            return Some(v);
        }
        // 머리말은 그 컨트롤이 놓인 문단의 쪽부터 그려진다.
        let stop = trees.built + TREES_MAX;
        for page in page_range(&self.core, m.section, m.para).0..self.page_count() {
            if let Some(v) = self.margin_on(m, page, trees) {
                return Some(v);
            }
            if trees.built >= stop {
                break;
            }
        }
        None
    }

    /// `page`에서 가장 가까운, `m`이 보이는 쪽의 그림(같은 거리면 앞쪽).
    fn margin_near(&mut self, m: &Margin, page: u32, trees: &mut Trees) -> Option<View> {
        let count = self.page_count();
        let at = page.min(count.saturating_sub(1));
        let stop = trees.built + TREES_MAX;
        for d in 0..count {
            let near = [at.checked_sub(d), at.checked_add(d).filter(|_| d > 0)];
            for page in near.into_iter().flatten().filter(|&p| p < count) {
                if let Some(v) = self.margin_on(m, page, trees) {
                    return Some(v);
                }
            }
            if trees.built >= stop {
                break;
            }
        }
        None
    }

    /// 본문 문단에 바로 붙은 머리말·꼬리말 컨트롤이 그려지는 쪽. 나무는 `trees`가 모두 `most`개 지을 때까지만 짓는다.
    pub(in crate::engine) fn margin_pages(&mut self, (section, para, control): (u32, u32, u32), most: u32, trees: &mut Trees) -> Pages {
        let Some(m) = Margin::at(&self.core, section, para, control) else { return Pages::Unknown };
        let (from, count) = (page_range(&self.core, section, para).0, self.page_count());
        for page in from..count {
            if trees.built >= most && self.may_show(&m, page) {
                return Pages::Unknown;
            }
            if self.margin_node(&m, page, trees).is_some() {
                let last = (page..count).rev().find(|&p| self.may_show(&m, p)).unwrap_or(page);
                return Pages::On(page, last);
            }
        }
        Pages::Nowhere
    }

    /// 그 점에 그려진 머리말·꼬리말(거기 바로 놓인 표의 칸까지) 글자의 링크 주소(`linked.rs`).
    pub(super) fn margin_link(&self, tree: &PageRenderTree, page: u32, x: f64, y: f64) -> Option<String> {
        [MarginKind::Header, MarginKind::Footer].into_iter().find_map(|kind| {
            let node = node_of(tree, kind)?;
            let (section, para, control) = source_of(node)?;
            let m = Margin { cell: glyphs::margin_cell_at(node, x, y), ..Margin::at(&self.core, section, para, control)? };
            let paras = container(&self.core, &m.start()).ok()?;
            paras.iter().enumerate().find_map(|(i, p)| {
                link_on(p, (x, y), || match m.cell {
                    Some((host, cell)) => ParaGlyphs::read_margin_cell(node, page, host, CellStep { para: i as u32, ..cell }, p),
                    None => ParaGlyphs::read_margin(node, page, i, p),
                })
            })
        })
    }

    /// 머리말·꼬리말 자리의 커서 네모.
    pub(super) fn margin_rect(&mut self, m: &Margin, pos: &TextPos) -> Option<CaretRect> {
        self.margin_view(m, &mut Trees::default())?.caret(pos).map(|s| s.rect)
    }

    /// `[a, b)`(순서는 상관없다) 글자의 네모. 둘 다 `m` 안이다. `pages`(처음과 끝)가 있으면 그 쪽들에 보이는 것을 모두 주고, 거기
    /// 없으면 가장 가까운 쪽의 것을 준다.
    pub(super) fn margin_boxes(&mut self, m: &Margin, a: &TextPos, b: &TextPos, pages: Option<(u32, u32)>, trees: &mut Trees) -> Vec<SelRect> {
        if a == b {
            return Vec::new();
        }
        let views: Vec<View> = match pages {
            None => self.margin_view(m, trees).into_iter().collect(),
            Some((lo, hi)) => {
                let last = hi.min(self.page_count().saturating_sub(1)).min(lo.saturating_add(TREES_MAX - 1));
                let mut on: Vec<View> = (lo..=last).filter_map(|page| self.margin_on(m, page, trees)).collect();
                if on.is_empty() {
                    on.extend(self.margin_near(m, lo, trees));
                }
                on
            }
        };
        views.iter().flat_map(|v| View::boxes(std::iter::once(v), a, b)).collect()
    }

    /// 위아래·줄 처음과 끝·목록 처음과 끝(좌우와 낱말은 `step_*`·`word_*`가 목록 안에서 움직인다). 돌려주는 x는 위아래만.
    pub(super) fn margin_move(
        &mut self,
        m: &Margin,
        pos: &TextPos,
        motion: Motion,
        preferred_x: Option<f32>,
    ) -> Result<(TextPos, Option<f32>), EngineError> {
        let end = match motion {
            Motion::Left => return Ok((self.step_left(pos)?, None)),
            Motion::Right => return Ok((self.step_right(pos)?, None)),
            Motion::WordLeft => return Ok((self.word_left(pos)?, None)),
            Motion::WordRight => return Ok((self.word_right(pos)?, None)),
            Motion::DocStart => return Ok((m.start(), None)),
            Motion::DocEnd => return Ok((container_end(&self.core, pos)?, None)),
            Motion::Down | Motion::LineEnd => true,
            Motion::Up | Motion::LineStart => false,
        };
        let view = self.margin_view(m, &mut Trees::default());
        let spot = view.as_ref().and_then(|v| Some((v, v.caret(pos)?)));
        if matches!(motion, Motion::LineStart | Motion::LineEnd) {
            let edge = spot.and_then(|(v, s)| v.para(leaf(pos))?.row_ends(s.row));
            let len = char_len(super::para_text(&self.core, pos)?);
            let (a, b) = edge.unwrap_or((0, len));
            return Ok((with_leaf(pos, leaf(pos), if end { b } else { a }), None));
        }
        let preferred_x = preferred_x.filter(|x| x.is_finite()).map(|x| x.max(0.0));
        let Some((view, spot)) = spot else { return Ok((pos.clone(), preferred_x)) };
        let x = preferred_x.unwrap_or(spot.rect.x);
        let to = self.next_row(std::slice::from_ref(view), pos, (0, spot.row), end, f64::from(x));
        Ok((to.unwrap_or_else(|| pos.clone()), Some(x)))
    }

    /// 각주나 글상자 하나의 문단 목록 안에서 옮긴다. 모든 이동이 그 목록 안에서 멈춘다. `views`는 그 목록이 그려진 조각들이다.
    /// `preferred_x`는 위아래만 쓰고 돌려준다.
    pub(super) fn move_within(&self, views: &[View], pos: &TextPos, motion: Motion, preferred_x: Option<f32>) -> Result<(TextPos, Option<f32>), EngineError> {
        let len = char_len(super::para_text(&self.core, pos)?);
        let spot = View::spot(views.iter(), pos);
        let mut keep_x = None;
        let to = match motion {
            Motion::Left => self.step_left(pos)?,
            Motion::Right => self.step_right(pos)?,
            Motion::WordLeft => self.word_left(pos)?,
            Motion::WordRight => self.word_right(pos)?,
            Motion::DocStart => with_leaf(pos, 0, 0),
            Motion::DocEnd => container_end(&self.core, pos)?,
            Motion::LineStart | Motion::LineEnd => {
                let edge = spot.and_then(|(v, s)| views[v].para(leaf(pos))?.row_ends(s.row));
                let (a, b) = edge.unwrap_or((0, len));
                with_leaf(pos, leaf(pos), if matches!(motion, Motion::LineEnd) { b } else { a })
            }
            Motion::Up | Motion::Down => {
                keep_x = preferred_x.filter(|x| x.is_finite()).map(|x| x.max(0.0)).or(spot.as_ref().map(|(_, s)| s.rect.x));
                let down = matches!(motion, Motion::Down);
                let next = spot.zip(keep_x).and_then(|((v, s), x)| self.next_row(views, pos, (v, s.row), down, f64::from(x)));
                next.unwrap_or_else(|| pos.clone())
            }
        };
        Ok((to, keep_x))
    }

    /// 아래(위) 줄에서 `x`에 가장 가까운 자리. 끝 줄이면 None. `views`는 차례로 이어지는 조각들(머리말은 하나, 쪽을 넘는 각주는
    /// 쪽마다 하나)이고 지금 줄은 (몇째 조각, 그 문단의 몇째 줄)이다.
    pub(super) fn next_row(&self, views: &[View], pos: &TextPos, now: (usize, usize), down: bool, x: f64) -> Option<TextPos> {
        let rows: Vec<_> = views.iter().enumerate().flat_map(|(v, view)| view.rows().map(move |(p, r, b)| (v, p, r, b.1))).collect();
        let now = rows.iter().position(|&(v, p, r, _)| (v, p, r) == (now.0, leaf(pos), now.1))?;
        // 한 줄이 개체를 사이에 두고 나뉘면 높이가 같다. 높이가 다른 줄까지 간다.
        let other = |r: &&(usize, u32, usize, f64)| r.0 != rows[now].0 || (r.3 - rows[now].3).abs() > 0.5;
        let &(v, para, row, _) = if down { rows[now + 1..].iter().find(other) } else { rows[..now].iter().rev().find(other) }?;
        let g = views[v].para(para)?;
        let text = &container(&self.core, pos).ok()?.get(para as usize)?.text;
        let mut offset = whole(text, g.on_line(row, x)?);
        // 줄이 넘어가는 자리의 커서는 앞줄 끝에 선다. 그 줄 처음으로 가려면 한 글자 뒤에 선다(안 그러면 더 내려가지 못한다).
        if offset > 0 && g.row_ends(row)?.0 == offset && g.caret(offset)?.0.row != row {
            offset = next_boundary(text, offset).unwrap_or(offset);
        }
        Some(with_leaf(pos, para, offset))
    }

    /// `page`쪽이 홀수 쪽인가.
    pub(in crate::engine) fn is_odd(&self, page: u32) -> bool {
        self.pages.get(page as usize).is_none_or(|p| p.page_number % 2 == 1)
    }

    /// `page`쪽에 그려진 머리말(꼬리말)의 (구역, 문단, 컨트롤).
    pub(in crate::engine) fn margin_shown(&self, page: u32, which: MarginKind) -> Option<(u32, u32, u32)> {
        node_of(&self.core.build_page_render_tree(page).ok()?, which).and_then(source_of)
    }

    /// `page`쪽에 머리말(꼬리말)이 있는가(감춘 것과 앞 구역에서 이어받은 것까지). `here`는 그 쪽의 구역. `zone_info`의 `exists`와 같다.
    pub(in crate::engine) fn margin_there(&self, page: u32, here: u32, which: MarginKind) -> Result<bool, EngineError> {
        let tree = self
            .core
            .build_page_render_tree(page)
            .map_err(|e| EngineError::new(ErrorCode::RenderFailed, format!("{page}쪽 그림: {e}")))?;
        let node = node_of(&tree, which);
        Ok(node.and_then(source_of).is_some()
            || (self.hides_margin(node, page, here, which) && self.margin_under(page, here, self.is_odd(page), which).is_some()))
    }

    /// `page`쪽에 걸린 머리말(꼬리말, 감춘 것까지)의 처음 자리. 표 칸 안에 놓인 것이면 `None`.
    pub(in crate::engine) fn margin_start(&self, page: u32, which: MarginKind) -> Option<TextPos> {
        let page = page.min(self.core.page_count().checked_sub(1)?);
        let here = pages::section_of(&self.core.get_page_info_native(page).ok()?).ok()?;
        let r = self.margin_under(page, here, self.is_odd(page), which).filter(|r| r.table_path.is_empty())?;
        let n = |v: usize| u32::try_from(v).ok();
        Margin::at(&self.core, n(r.source_section_index)?, n(r.para_index)?, n(r.control_index)?).map(|m| m.start())
    }

    /// 감춘 쪽인가: 감추기 컨트롤이 있으면 머리말은 마디가 없고 꼬리말은 마디가 비었다(쪽 번호가 들어갈 자리다). 구역의 "첫 쪽
    /// 감추기"면 둘 다 비었다.
    fn hides_margin(&self, node: Option<&RenderNode>, page: u32, here: u32, which: MarginKind) -> bool {
        node.is_none() || self.first_page_hides(page, here, which) || zone_make::hidden_by_control(&self.core, page, here, which)
    }

    /// 감추지 않았으면 이 쪽에 걸렸을 머리말·꼬리말. rhwp가 쪽마다 고르는 규칙(`ActiveHeaderFooter`와 앞 구역 이어받기)을 따른다.
    pub(in crate::engine) fn margin_under(&self, page: u32, section: u32, odd: bool, kind: MarginKind) -> Option<HeaderFooterRef> {
        let header = kind == MarginKind::Header;
        let sections = &self.core.document().sections;
        let (mut carry_odd, mut carry_even) = (None, None);
        for (i, s) in sections.iter().enumerate().take(section as usize) {
            for (_, r, h, apply) in entries(i, &s.paragraphs) {
                if h != header {
                    continue;
                }
                if apply != HeaderFooterApply::Even {
                    carry_odd = Some(r.clone());
                }
                if apply != HeaderFooterApply::Odd {
                    carry_even = Some(r);
                }
            }
        }
        let mut active = ActiveHeaderFooter::default();
        active.accumulate(&entries(section as usize, &sections.get(section as usize)?.paragraphs), self.last_para(page, section));
        let (h, f) = active.active(u32::from(odd));
        (if header { h } else { f }).or(if odd { carry_odd } else { carry_even })
    }

    /// `page`에 놓인 마지막 최상위 문단(구역의 마지막 쪽이면 끝까지).
    fn last_para(&self, page: u32, section: u32) -> usize {
        #[derive(Deserialize)]
        struct At {
            sec: u32,
            para: usize,
        }
        #[derive(Deserialize)]
        struct Page {
            page: u32,
        }
        let next = self.core.get_position_of_page_native(page as usize + 1).ok().and_then(|j| serde_json::from_str::<At>(&j).ok());
        let Some(next) = next.filter(|n| n.sec == section) else { return usize::MAX };
        // 다음 쪽 첫 문단이 이 쪽에서 이어진 것이면 이 쪽에도 있다.
        let first = self.core.get_page_of_position_native(section as usize, next.para).ok().and_then(|j| serde_json::from_str::<Page>(&j).ok());
        if first.is_some_and(|f| f.page <= page) { next.para } else { next.para.saturating_sub(1) }
    }

    /// `page`쪽의 머리말(꼬리말)을 묻는다(`doc_zone`). `at`은 누른 곳(쪽 px)이고 없으면 처음 자리를 준다. 있으면 그 쪽을 들어온
    /// 쪽으로 기억한다. `doc_id`는 비워 둔다.
    pub fn zone_info(&mut self, page: u32, which: MarginKind, at: Option<(f32, f32)>) -> Result<ZoneInfo, EngineError> {
        let info = self.page_info(page)?;
        let here = pages::section_of(&info)?;
        let rect = pages::margin_of(&info, which)?;
        self.settle();
        let tree = self
            .core
            .build_page_render_tree(page)
            .map_err(|e| EngineError::new(ErrorCode::RenderFailed, format!("{page}쪽 그림: {e}")))?;
        let node = node_of(&tree, which);
        let shown = node.and_then(source_of);
        let mut out = ZoneInfo {
            doc_id: String::new(),
            revision: self.revision,
            page,
            which,
            exists: false,
            caret: None,
            rect,
            apply: None,
            section: here,
            inherited: false,
            hidden: false,
            locked: !self.editability.editable,
            later: false,
            can_make: false,
            odd_even: false,
            first_hidden: FirstHidden::Off,
            can_arrange: false,
        };
        let hides = shown.is_none() && self.hides_margin(node, page, here, which);
        let source = match shown {
            Some(s) => Some((s, None)),
            None if hides => {
                let odd = self.is_odd(page);
                let n = |v: usize| u32::try_from(v).ok();
                self.margin_under(page, here, odd, which)
                    .and_then(|r| Some(((n(r.source_section_index)?, n(r.para_index)?, n(r.control_index)?), Some(r))))
            }
            None => None,
        };
        let Some(((section, para, control), under)) = source else {
            self.tell_arrange(&mut out, None, hides);
            return Ok(out);
        };
        let in_cell = under.as_ref().is_some_and(|r| !r.table_path.is_empty());
        let margin = Margin::at(&self.core, section, para, control).filter(|m| m.kind == which && !in_cell);
        (out.exists, out.section) = (true, section);
        (out.inherited, out.hidden) = (section != here, shown.is_none());
        let Some(m) = margin else {
            // 표 칸 안에 놓인 머리말은 우리 글 자리로 가리키지 못한다.
            out.locked = true;
            self.tell_arrange(&mut out, None, hides);
            return Ok(out);
        };
        out.apply = Some(m.apply);
        self.zone_page = Some(page);
        let start = m.start();
        let hit = node.filter(|_| shown.is_some()).zip(at).and_then(|(node, (x, y))| {
            let (x, y) = (f64::from(x), f64::from(y));
            let on = |m: Margin| {
                let start = m.start();
                let view = View::of(&self.core, node, page, &m, &out.rect)?;
                let (p, offset, row) = view.hit(x, y)?;
                let offset = whole(&container(&self.core, &start).ok()?.get(p as usize)?.text, offset);
                Some((with_leaf(&start, p, offset), view.para(p)?.caret_on(offset, row)?.rect))
            };
            // 표 위를 눌렀으면 그 칸이다. 그 칸의 글을 읽지 못하면 머리말의 가장 가까운 글로 간다.
            glyphs::margin_cell_at(node, x, y).and_then(|c| on(Margin { cell: Some(c), ..m })).or_else(|| on(m))
        });
        let (pos, rect) = match hit {
            Some((pos, rect)) => (pos, Some(rect)),
            None => (start.clone(), self.margin_rect(&m, &start)),
        };
        out.later = !zone_edit::is_first(&self.core, &pos);
        out.locked = out.later || !self.margin_open(&pos);
        let zone = match which {
            MarginKind::Header => CaretZone::Header,
            MarginKind::Footer => CaretZone::Footer,
        };
        out.caret = Some(Caret { pos, rect, zone: Some(zone), after: None, shut: None });
        self.tell_arrange(&mut out, Some(para), hides);
        Ok(out)
    }

    /// 구역의 "첫 쪽 감추기"가 켜진 구역의 첫 쪽인가.
    fn first_page_hides(&self, page: u32, section: u32, which: MarginKind) -> bool {
        let Some(s) = self.core.document().sections.get(section as usize) else { return false };
        let hides = match which {
            MarginKind::Header => s.section_def.hide_header,
            MarginKind::Footer => s.section_def.hide_footer,
        };
        let before = page.checked_sub(1).and_then(|p| self.page_info(p).ok()).and_then(|j| pages::section_of(&j).ok());
        hides && before != Some(section)
    }

    /// 이 자리에 글을 넣을 수 있게 열려 있나(글 넣기가 묻는 잠금 그대로).
    fn margin_open(&mut self, at: &TextPos) -> bool {
        if !self.editability.editable {
            return false;
        }
        let Ok(base) = self.ensure_base() else { return false };
        self.check_locks(&base, &EditCmd::InsertText { at: at.clone(), text: " ".into() }).is_ok()
    }
}
