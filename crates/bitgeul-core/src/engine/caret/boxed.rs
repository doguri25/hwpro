//! 본문과 표 칸에 붙은 글상자의 커서·누르기·선택·이동(docs/dev/M5-글자리-넓히기.md).
//!
//! 글상자는 그림 나무에 `TextBox` 마디 하나로 그려지고, 그 안의 런마다 (도형을 품은 본문 문단, 표 칸이면 그 길, 컨트롤, 글상자 순번, 안쪽
//! 문단)이 적혀 있다. 그 마디에서 글자 네모를 읽는다(`ParaGlyphs::read_box`). 글상자 안 표의 칸도 같은 마디 안에 있고 길만 한 걸음 길다.
//!
//! 넘친 글은 rhwp가 그리는 대로 둔다. 글상자 아래로 넘어가 그려지지 않는 줄에는 커서 네모가 없다(`seen`). 화면은 고친 뒤 네모가 없는
//! 것으로 글이 잘린 것을 안다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::TextWrap;
use rhwp::renderer::render_tree::{BoundingBox, PageRenderTree, RenderNode, RenderNodeType};
use rhwp::DocumentCore;

use super::glyphs::{self, ParaGlyphs};
use super::zone::{gaps, nearer, whole, Trees, View};
use super::{container, with_leaf};
use crate::engine::error::EngineError;
use crate::engine::place::page_range;
use crate::engine::slot_mark::{self, Under};
use crate::engine::zone::{self, caret_zone, Zone};
use crate::engine::DocEngine;
use crate::protocol::{Caret, CaretRect, CellStep, Motion, Moved, PicRef, SelRect, TextPos};

/// 도형이 달린 문단의 쪽에서 이만큼 뒤까지 찾는다(자리가 모자라면 도형이 다음 쪽에 놓인다).
const LATER_PAGES: u32 = 2;

/// 글상자의 글 자리인가(그 안 표의 칸도).
pub(super) fn is_in(core: &DocumentCore, pos: &TextPos) -> bool {
    matches!(zone::zone_of(core, pos), Ok(Zone::Box | Zone::BoxCell))
}

/// 빈 틀이 있는가(표의 칸도 본다).
fn has_empty_slot(paras: &[Paragraph]) -> bool {
    let inner = |c: &Control| matches!(c, Control::Table(t) if t.cells.iter().any(|c| has_empty_slot(&c.paragraphs)));
    paras.iter().any(|p| p.field_ranges.iter().any(|r| r.start_char_idx == r.end_char_idx) || p.controls.iter().any(inner))
}

/// 도형까지의 걸음이 `steps`인 글상자 자리 `a`와 같은 글상자의 자리인가.
fn same_box(steps: usize, a: &TextPos, b: &TextPos) -> bool {
    let Some((shape, outer)) = a.cell.get(..steps).and_then(<[_]>::split_last) else { return false };
    let hits = |s: &CellStep| (s.control, s.cell) == (shape.control, shape.cell);
    (a.section, a.para) == (b.section, b.para) && b.cell.get(..steps - 1) == Some(outer) && b.cell.get(steps - 1).is_some_and(hits)
}

/// 글상자 마디에 바로 그려진 첫 런의 자리(안에 든 다른 글상자의 것은 보지 않는다).
fn first_place(node: &RenderNode) -> Option<TextPos> {
    node.children.iter().find_map(|c| match &c.node_type {
        RenderNodeType::TextBox => None,
        RenderNodeType::TextRun(run) => glyphs::place_of(run),
        _ => first_place(c),
    })
}

/// 쪽의 글상자 마디마다 (그 도형의 마디, 글상자 마디). 그린 차례. 머리말·바탕쪽·각주 안의 것은 보지 않는다.
fn boxes(tree: &PageRenderTree) -> Vec<(&RenderNode, &RenderNode)> {
    fn walk<'t>(node: &'t RenderNode, out: &mut Vec<(&'t RenderNode, &'t RenderNode)>) {
        for c in &node.children {
            if matches!(c.node_type, RenderNodeType::TextBox) {
                out.push((node, c));
            } else if glyphs::is_apart(c) {
                continue;
            }
            walk(c, out);
        }
    }
    let mut out = Vec::new();
    walk(&tree.root, &mut out);
    out
}

/// `node`의 자식을 rhwp가 그리는 차례로(뒤엣것이 위에 보인다). 나무의 차례와 다를 수 있다: 글 뒤로, 본문, 글 앞으로의 차례로 그리고 같은
/// 층에서는 도형의 앞뒤 차례(`z_order`)를 따른다. 단 안에서는 본문 글을 먼저 그리고 그 문단에 붙은 도형을 그린다. rhwp `svg.rs`의
/// `node_z_sort_key`, `paint_order.rs`와 같은 셈이다.
fn painted(node: &RenderNode) -> Vec<&RenderNode> {
    let column = matches!(node.node_type, RenderNodeType::Column(_));
    let key = |c: &RenderNode| {
        let own = match &c.node_type {
            RenderNodeType::Image(i) => i.text_wrap.filter(|w| matches!(w, TextWrap::BehindText | TextWrap::InFrontOfText)),
            _ => None,
        };
        let plane = match (&c.node_type, c.layer.and_then(|l| l.text_wrap).or(own)) {
            (RenderNodeType::PageBackground(_), _) => 0,
            (RenderNodeType::MasterPage, _) if c.layer.is_some_and(|l| l.master_front) => 6,
            (RenderNodeType::MasterPage, _) => 1,
            (_, Some(TextWrap::BehindText)) => 2,
            (_, Some(TextWrap::InFrontOfText)) => 5,
            (_, Some(_)) if column => 4,
            _ if column => return (3, 0, 0),
            _ => 3,
        };
        c.layer.map_or((plane, 0, 0), |l| (plane, l.z_order, l.stable_index))
    };
    let mut out: Vec<_> = node.children.iter().collect();
    if out.iter().any(|c| key(c).0 != 3) {
        out.sort_by_key(|c| key(c));
    }
    out
}

/// 본문에 놓인 그림이나 표 하나와 그 위에 그려진 글상자들.
pub(in crate::engine) struct Covered {
    pub at: PicRef,
    /// 왼쪽 위(한 그림이 쪽에 두 번 그려질 수 있고, 표는 단마다 나뉠 수 있다).
    pub corner: (f64, f64),
    /// 고칠 수 있는 글상자의 네모 `[x, y, width, height]`.
    pub over: Vec<[f32; 4]>,
}

impl Covered {
    /// 목록에 `at`·`(x, y)`로 적힌 것인가. 목록의 자리는 0.1px까지만 적혀 있다.
    pub fn is(&self, at: &PicRef, x: f32, y: f32) -> bool {
        self.at == *at && (f64::from(x) - self.corner.0).abs().max((f64::from(y) - self.corner.1).abs()) < 0.2
    }
}

fn covered(core: &DocumentCore, tree: &PageRenderTree, which: fn(&RenderNode) -> Option<PicRef>) -> Vec<Covered> {
    type Which = fn(&RenderNode) -> Option<PicRef>;
    fn walk(core: &DocumentCore, node: &RenderNode, which: Which, out: &mut Vec<(BoundingBox, Covered)>) {
        for c in painted(node) {
            if matches!(c.node_type, RenderNodeType::TextBox) {
                if first_place(c).is_some_and(|p| is_in(core, &p)) {
                    let (a, b) = (&node.bbox, &c.bbox);
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    let (right, bottom) = ((a.x + a.width).max(b.x + b.width), (a.y + a.height).max(b.y + b.height));
                    let meets = |p: &BoundingBox| p.x < right && x < p.x + p.width && p.y < bottom && y < p.y + p.height;
                    for (_, under) in out.iter_mut().filter(|(p, _)| meets(p)) {
                        under.over.push([x as f32, y as f32, (right - x) as f32, (bottom - y) as f32]);
                    }
                }
            } else if glyphs::is_apart(c) {
                continue;
            } else if let Some(at) = which(c) {
                out.push((c.bbox, Covered { at, corner: (c.bbox.x, c.bbox.y), over: Vec::new() }));
            }
            walk(core, c, which, out);
        }
    }
    let mut out = Vec::new();
    walk(core, &tree.root, which, &mut out);
    out.into_iter().map(|(_, c)| c).collect()
}

/// 본문이나 표 칸에 붙은 도형이 있는 문서인가(없으면 그림 나무를 짓지 않는다).
fn has_shapes(core: &DocumentCore) -> bool {
    fn within(p: &Paragraph) -> bool {
        p.controls.iter().any(|c| match c {
            Control::Shape(_) => true,
            Control::Table(t) => t.cells.iter().any(|c| c.paragraphs.iter().any(within)),
            _ => false,
        })
    }
    core.document().sections.iter().any(|s| s.paragraphs.iter().any(within))
}

fn holds(b: &BoundingBox, x: f64, y: f64) -> bool {
    (b.x..=b.x + b.width).contains(&x) && (b.y..=b.y + b.height).contains(&y)
}

/// 글상자가 놓인 점에서 눈에 보이는 것.
enum Top<'t> {
    Box(&'t RenderNode),
    /// 글상자 위에 그려진 본문 글자(글 뒤로 놓인 글상자).
    Text,
}

/// `(x, y)`에 글상자가 있으면 맨 위에 그려진 것.
fn box_under(tree: &PageRenderTree, x: f64, y: f64) -> Option<Top<'_>> {
    // 글상자 안의 글자는 그 글상자의 것이다(`inside`). 그 안 표의 런에는 `in_textbox`가 서지 않는다.
    fn walk<'t>(node: &'t RenderNode, inside: bool, (x, y): (f64, f64), out: &mut Option<Top<'t>>) {
        for c in painted(node) {
            let boxed = matches!(c.node_type, RenderNodeType::TextBox);
            if !boxed && glyphs::is_apart(c) {
                continue;
            }
            match &c.node_type {
                RenderNodeType::TextBox if holds(&node.bbox, x, y) || holds(&c.bbox, x, y) => *out = Some(Top::Box(c)),
                RenderNodeType::TextRun(run) if out.is_some() && !inside && !run.text.is_empty() && holds(&c.bbox, x, y) => {
                    *out = Some(Top::Text);
                }
                _ => {}
            }
            walk(c, inside || boxed, (x, y), out);
        }
    }
    let mut out = None;
    walk(&tree.root, false, (x, y), &mut out);
    out
}

/// `(x, y)`를 덮는 가장 안쪽 표 칸.
fn cell_under(node: &RenderNode, x: f64, y: f64) -> Option<&RenderNode> {
    node.children.iter().rev().filter(|c| !matches!(c.node_type, RenderNodeType::TextBox)).find_map(|c| {
        let own = matches!(c.node_type, RenderNodeType::TableCell(_)) && holds(&c.bbox, x, y);
        cell_under(c, x, y).or(own.then_some(c))
    })
}

/// `node` 안의 런 가운데 `(x, y)`에 가장 가까운 것의 자리(offset 0).
fn nearest(node: &RenderNode, x: f64, y: f64) -> Option<TextPos> {
    fn walk(node: &RenderNode, at: (f64, f64), out: &mut Option<([f64; 3], TextPos)>) {
        if let RenderNodeType::TextRun(run) = &node.node_type {
            let b = &node.bbox;
            let far = gaps(at, (b.x, b.y, b.x + b.width, b.y + b.height));
            if out.as_ref().is_none_or(|o| nearer(&far, &o.0).is_lt()) {
                if let Some(p) = glyphs::place_of(run) {
                    *out = Some((far, p));
                }
            }
        }
        node.children.iter().filter(|c| !matches!(c.node_type, RenderNodeType::TextBox)).for_each(|c| walk(c, at, out));
    }
    let mut out = None;
    walk(node, (x, y), &mut out);
    out.map(|(_, p)| p)
}

/// 글상자 하나의 그림에서 `pos`가 든 문단 목록을 읽은 것과, 글이 보이는 위아래.
struct Shown {
    view: View,
    clip: (f64, f64),
}

impl Shown {
    fn read(core: &DocumentCore, node: &RenderNode, page: u32, pos: &TextPos) -> Option<Shown> {
        let paras = container(core, pos).ok()?;
        let read = |(i, p)| ParaGlyphs::read_box(node, page, &with_leaf(pos, i, 0), p);
        let view = View { paras: (0u32..).zip(paras).map(read).collect() };
        Some(Shown { view, clip: (node.bbox.y, node.bbox.y + node.bbox.height) })
    }

    /// 글상자 밖으로 넘쳐 그려지지 않는 줄이 아닌가.
    fn seen(&self, y: f32, height: f32) -> bool {
        f64::from(y) < self.clip.1 && f64::from(y + height) > self.clip.0
    }
}

/// 글상자가 붙은 글 자리(본문이나 표 칸). `pos`가 글상자 자리가 아니면 None.
pub(super) fn mark(core: &DocumentCore, pos: &TextPos) -> Option<TextPos> {
    super::attached_at(core, pos, zone::box_steps(core, pos)? - 1)
}

impl DocEngine {
    /// `which`가 고르는 것(`picture_of`·`table_of`)마다 그 위에 그려진 글상자(`box_under`가 받는 네모). 머리말·바탕쪽·각주 안의 것은 보지
    /// 않는다.
    pub(in crate::engine) fn covered(&mut self, page: u32, which: fn(&RenderNode) -> Option<PicRef>) -> Vec<Covered> {
        if !has_shapes(&self.core) {
            return Vec::new();
        }
        self.page_tree(page).map_or_else(Vec::new, |tree| covered(&self.core, &tree, which))
    }

    /// `pos`의 글상자가 그려진 쪽에서 읽은 것들. 글이 이어진 다른 글상자로 넘친 것이면 여럿이다.
    fn box_shown(&mut self, pos: &TextPos, trees: &mut Trees) -> Vec<Shown> {
        let Some(steps) = zone::box_steps(&self.core, pos) else { return Vec::new() };
        let (first, last) = page_range(&self.core, pos.section, pos.para);
        let end = self.page_count().min(last.saturating_add(LATER_PAGES + 1));
        for page in first..end {
            let Some(tree) = trees.get(&mut self.core, page) else { continue };
            let ours = |n: &&RenderNode| first_place(n).is_some_and(|p| same_box(steps, pos, &p));
            let nodes = boxes(tree).into_iter().map(|(_, n)| n).filter(ours);
            let out: Vec<Shown> = nodes.filter_map(|n| Shown::read(&self.core, n, page, pos)).collect();
            if !out.is_empty() {
                return out;
            }
        }
        Vec::new()
    }

    /// 글상자 자리의 커서 네모. 글상자 밖으로 넘쳐 그려지지 않는 줄이면 None.
    pub(super) fn box_rect(&mut self, pos: &TextPos) -> Option<CaretRect> {
        let shown = self.box_shown(pos, &mut Trees::default());
        let (i, spot) = View::spot(shown.iter().map(|s| &s.view), pos)?;
        shown[i].seen(spot.rect.y, spot.rect.height).then_some(spot.rect)
    }

    /// `[a, b)`(순서는 상관없다) 글자의 네모 가운데 보이는 것. 둘 다 같은 문단 목록의 자리다.
    pub(super) fn box_boxes(&mut self, a: &TextPos, b: &TextPos, trees: &mut Trees) -> Vec<SelRect> {
        if a == b {
            return Vec::new();
        }
        let boxes = |s: Shown| View::boxes(std::iter::once(&s.view), a, b).into_iter().filter(|r| s.seen(r.y, r.height)).collect::<Vec<_>>();
        self.box_shown(a, trees).into_iter().flat_map(boxes).collect()
    }

    /// 글상자 안의 이동. 모든 이동이 그 문단 목록(글상자, 또는 그 안 표의 칸 하나) 안에서 멈춘다.
    pub(super) fn box_move(&mut self, pos: &TextPos, motion: Motion, preferred_x: Option<f32>) -> Result<Moved, EngineError> {
        let (views, clips): (Vec<View>, Vec<(f64, f64)>) = self.box_shown(pos, &mut Trees::default()).into_iter().map(|s| (s.view, s.clip)).unzip();
        let (to, preferred_x) = self.move_within(&views, pos, motion, preferred_x)?;
        let seen = |(i, r): &(usize, CaretRect)| f64::from(r.y) < clips[*i].1 && f64::from(r.y + r.height) > clips[*i].0;
        let rect = View::spot(views.iter(), &to).map(|(i, s)| (i, s.rect)).filter(seen).map(|(_, r)| r);
        Ok(Moved { zone: caret_zone(&self.core, &to), pos: to, rect, preferred_x, after: None })
    }

    /// 쪽 좌표가 고칠 수 있는 글상자 안이면 그 글 자리(못 정하면 `Some(None)`). 아니면 None.
    pub(super) fn box_hit(&mut self, page: u32, x: f64, y: f64) -> Option<Option<Caret>> {
        if !(x.is_finite() && y.is_finite()) || !has_shapes(&self.core) {
            return None;
        }
        let tree = self.page_tree(page)?;
        let node = match box_under(&tree, x, y)? {
            Top::Box(node) => node,
            // rhwp의 누르기는 그 뒤의 글상자를 고른다.
            Top::Text => {
                let at = glyphs::para_at(&tree, x, y).0?;
                let caret = self.para_hit(&tree, page, (x, y), &at)?;
                self.settle_marks(&caret.pos);
                return Some(Some(self.side_of_hit(caret, x)));
            }
        };
        let home = first_place(node).filter(|p| is_in(&self.core, p))?;
        let near = self.box_in(node, &home, page, x, y);
        // 글자 네모도 그 틀을 골랐으면 그 커서를 둔다. rhwp는 글상자 안 표의 칸을 자르지 않아 접힌 안내문의 뒷줄이 아랫칸을 덮는데, 누른 칸이
        // 먼저다.
        let list = |p: &TextPos| with_leaf(p, 0, 0);
        let free = cell_under(node, x, y).is_none();
        let other = |c: &Caret| near.as_ref().is_none_or(|n| n.pos != c.pos && (free || list(&n.pos) == list(&c.pos)));
        Some(self.box_slot(node, &home, page, x, y).filter(other).or(near))
    }

    /// 그 점에 보이는 안내문의 틀. 안내문 밑의 빈칸도 글자라 글자 네모로는 가리지 못한다.
    fn box_slot(&mut self, node: &RenderNode, home: &TextPos, page: u32, x: f64, y: f64) -> Option<Caret> {
        let steps = zone::box_steps(&self.core, home)?;
        let paras = container(&self.core, &TextPos { cell: home.cell[..steps].to_vec(), ..home.clone() }).ok()?;
        if !has_empty_slot(paras) {
            return None;
        }
        let under = self.look(Some(page), |e| slot_mark::under(&e.core, page, x, y));
        self.kept.mark(page);
        let Some(Under::Slot(pos, _)) = under else { return None };
        if !(same_box(steps, home, &pos) && is_in(&self.core, &pos)) {
            return None;
        }
        let shown = Shown::read(&self.core, node, page, &pos)?;
        let rect = View::spot(std::iter::once(&shown.view), &pos)?.1.rect;
        Some(Caret { zone: caret_zone(&self.core, &pos), pos, rect: Some(rect), after: None, shut: None })
    }

    fn box_in(&self, node: &RenderNode, home: &TextPos, page: u32, x: f64, y: f64) -> Option<Caret> {
        let steps = zone::box_steps(&self.core, home)?;
        let near = nearest(cell_under(node, x, y).unwrap_or(node), x, y).or_else(|| nearest(node, x, y));
        let at = near.filter(|p| same_box(steps, home, p) && is_in(&self.core, p))?;
        let shown = Shown::read(&self.core, node, page, &at)?;
        let (p, offset, row) = shown.view.hit(x, y)?;
        let text = &container(&self.core, &at).ok()?.get(p as usize)?.text;
        let pos = with_leaf(&at, p, whole(text, offset));
        let rect = shown.view.para(p)?.caret_on(pos.offset, row)?.rect;
        Some(Caret { zone: caret_zone(&self.core, &pos), pos, rect: Some(rect), after: None, shut: None })
    }
}
