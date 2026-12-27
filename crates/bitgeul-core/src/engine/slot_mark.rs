//! 화면의 쪽 그림에서 글과 겹친 누름틀 안내문을 작은 표지로 바꾼다. 조판과 인쇄, PDF, 저장은 이것을 지나지 않는다.
//!
//! rhwp는 빈 틀의 안내문을 덧그리고 그 자리보다 오른쪽에서 시작하는 런만 안내문만큼 민다(`paragraph_layout.rs`의
//! `layout_click_here_and_bookmark_markers`). 한컴이 만든 양식은 안내문의 모양이 따로라 틀 자리에서 런이 갈리고, 안내문이 글처럼 자리를
//! 차지한다. 앞뒤 글과 안내문의 모양이 같은 문서는 런이 하나라 안내문이 뒤 글 위에 얹힌다. 폭에 맞춰 접힌 안내문의 뒷줄은 늘 아래에 얹힌다.
//!
//! 글을 밀면 커서와 고른 자리가 어긋나므로 밀지 않는다. 겹친 줄부터 안내문을 지우고 그 자리에 안내문과 글 자리를 적은 묶음을 둔다. 첫 줄부터
//! 지웠으면 틀 자리에 표지를 그린다. 커서가 그 자리에 있으면 화면이 안내문을 떠 있는 글로 보인다(`ui/src/lib/slot/slotGuide.ts`).

use rhwp::model::paragraph::Paragraph;
use rhwp::paint::{GroupKind, LayerNode, LayerNodeKind, PageLayerTree, PaintOp, RenderProfile};
use rhwp::renderer::layer_renderer::LayerRenderer;
use rhwp::renderer::render_tree::{BoundingBox, TextRunNode};
use rhwp::renderer::svg_layer::SvgLayerRenderer;
use rhwp::DocumentCore;

use super::caret::{edges, host_of};
use super::{para_at, slot};
use crate::protocol::TextPos;

/// rhwp가 안내문을 그리는 색(BGR)과 SVG에서의 꼴.
const RED: u32 = 0x00_00ff;
const FILL: &str = "#ff0000";
/// 글자의 위와 아래가 기준선에서 떨어진 만큼(글자 크기의 몇 배).
const RISE: f64 = 0.82;
const DROP: f64 = 0.14;

struct Piece<'t> {
    /// 글자와 거기에 딸린 밑줄·취소선·강조점·탭 채움.
    ops: &'t [PaintOp],
    run: &'t TextRunNode,
    ink: Vec<BoundingBox>,
}

impl Piece<'_> {
    fn bounds(&self) -> BoundingBox {
        self.ops[0].bounds()
    }
}

/// 안내문이 그려진 빈 틀과 그 줄들.
struct Shown<'t> {
    at: TextPos,
    control: usize,
    guide: String,
    pieces: Vec<Piece<'t>>,
    /// 틀의 글 자리. 첫 줄은 여기서 앞 안내문들의 폭만큼 밀려 있을 수 있다.
    x: f64,
    /// 거기에 친 글이 이 틀에 드는가. 맞붙은 앞 틀이 비었거나 이번에 채운 것이면 글이 앞 틀에 든다.
    ready: bool,
}

#[derive(Default)]
struct Seen<'t> {
    guides: Vec<Piece<'t>>,
    /// 문단의 글.
    runs: Vec<(&'t TextRunNode, &'t BoundingBox)>,
    /// 글자들이 놓인 네모.
    text: Vec<BoundingBox>,
}

/// 쪽 `page`의 그림에서 글과 겹친 안내문을 바꾼다. 지울 것을 그림에서 찾지 못하면 그대로 둔다.
pub(super) fn settle(core: &DocumentCore, page: u32, svg: String) -> String {
    if !svg.contains(FILL) {
        return svg;
    }
    // 방금 그린 나무가 남아 있어 새로 짓지 않는다.
    let Ok(tree) = core.build_page_layer_tree_shared_with_profile(page, RenderProfile::Screen) else { return svg };
    cuts(core, read(&tree)).iter().fold(svg, |svg, (s, first)| replaced(&svg, &tree, s, *first).unwrap_or(svg))
}

/// 쪽 `page`의 그 점에 안내문이 보이지 않는가: 지운 줄이거나 빈칸뿐인 줄이거나, 안내문의 빈칸 밑에 놓인 글이다. rhwp의 누르기는 보이지 않는
/// 안내문도 글보다 먼저 골라 그 틀로 보낸다.
pub(super) fn hides(core: &DocumentCore, page: u32, x: f64, y: f64) -> bool {
    let Ok(tree) = core.build_page_layer_tree_shared_with_profile(page, RenderProfile::Screen) else { return false };
    let on = |b: &BoundingBox| (b.x..=b.x + b.width).contains(&x) && (b.y..=b.y + b.height).contains(&y);
    let seen = read(&tree);
    let mut under = seen.guides.iter().filter(|p| on(&p.bounds())).peekable();
    if under.peek().is_none() {
        return false;
    }
    let on_text = seen.text.iter().any(on);
    let clear = under.all(|p| p.run.text.trim().is_empty() || (on_text && !p.ink.iter().any(on)));
    clear || cuts(core, seen).iter().any(|(s, first)| s.pieces[*first..].iter().any(|p| on(&p.bounds())))
}

fn read(tree: &PageLayerTree) -> Seen<'_> {
    let mut seen = Seen::default();
    walk(&tree.root, &mut seen);
    seen
}

/// 글과 겹쳐 지우는 안내문들과, 저마다 몇째 줄부터 지우는가. 첫 줄은 틀의 글 자리로 옮겨 놓고 견주고, 같은 줄의 앞 안내문을 지웠으면 함께 지운다:
/// 앞 안내문의 폭만큼 떨어진 곳에 저 혼자 남는다. 접힌 뒷줄은 다른 틀의 첫 줄과 겹쳐도 지운다.
fn cuts<'t>(core: &DocumentCore, seen: Seen<'t>) -> Vec<(Shown<'t>, usize)> {
    let Seen { guides, runs, text } = seen;
    let slots = slots_of(core, guides, &runs);
    let heads: Vec<_> = slots.iter().map(|s| s.pieces[0].ink.clone()).collect();
    let mut out: Vec<(Shown, usize)> = Vec::new();
    for (n, s) in slots.into_iter().enumerate() {
        let b = s.pieces[0].bounds();
        let others: Vec<_> = heads.iter().enumerate().filter(|(i, _)| *i != n).flat_map(|(_, ink)| ink).collect();
        let covers = |(i, p): (usize, &Piece)| match i {
            0 => p.ink.iter().any(|a| text.iter().any(|t| meets(&BoundingBox { x: a.x + s.x - b.x, ..*a }, t))),
            _ => p.ink.iter().any(|a| text.iter().chain(others.iter().copied()).any(|t| meets(a, t))),
        };
        let follows = out.iter().any(|(o, first)| {
            let a = o.pieces[0].bounds();
            *first == 0 && host_of(o.pieces[0].run) == host_of(s.pieces[0].run) && (a.y - b.y).abs() < 1.0 && a.x < b.x
        });
        let first = if follows { Some(0) } else { s.pieces.iter().enumerate().position(covers) };
        out.extend(first.map(|first| (s, first)));
    }
    out
}

/// 문단 `p`에서 그 안내문의 줄에 놓인 글 자리 `at`의 x: 앞 글자의 오른쪽. 그 줄에 앞 글자가 없으면 안내문이 놓인 곳이다.
fn place_of(piece: &Piece, p: &Paragraph, at: usize, runs: &[(&TextRunNode, &BoundingBox)]) -> f64 {
    let (b, host) = (piece.bounds(), host_of(piece.run));
    let x = |(run, r): &(&TextRunNode, &BoundingBox)| {
        let (start, n) = (run.char_start?, run.text.chars().count());
        let i = at.checked_sub(start).filter(|i| (1..=n).contains(i))?;
        // 앞에 개체가 있으면 시작 자리가 그만큼 밀려 적히기도 한다.
        p.text.chars().skip(start).take(n).eq(run.text.chars()).then_some(())?;
        let on_line = (r.y..=r.y + r.height).contains(&(b.y + b.height / 2.0)) && host_of(run) == host;
        on_line.then(|| edges(run, r.width)).flatten().map(|e| r.x + e[i])
    };
    runs.iter().find_map(x).unwrap_or(b.x)
}

fn walk<'t>(node: &'t LayerNode, out: &mut Seen<'t>) {
    match &node.kind {
        // 돌리거나 늘여 그리는 묶음 안은 자리를 견줄 수 없다.
        LayerNodeKind::Group { group_kind: GroupKind::Group(g), .. } if g.paint_transform.is_some() => {}
        LayerNodeKind::Group { children, .. } => children.iter().for_each(|c| walk(c, out)),
        LayerNodeKind::ClipRect { child, .. } | LayerNodeKind::ClipPath { child, .. } => walk(child, out),
        LayerNodeKind::Leaf { ops } => {
            for (i, op) in ops.iter().enumerate() {
                let PaintOp::TextRun { bbox, run, paint_transform: None, .. } = op else { continue };
                if run.rotation != 0.0 || run.is_vertical {
                    continue;
                }
                let ink = ink(run, bbox);
                let guide = run.char_start.is_none() && run.char_shape_id.is_none() && run.style.color == RED && run.style.italic;
                if guide {
                    let more = ops[i + 1..].iter().take_while(|op| !matches!(op, PaintOp::TextRun { .. })).count();
                    out.guides.push(Piece { ops: &ops[i..=i + more], run, ink });
                } else {
                    out.text.extend(ink);
                    out.runs.push((run, bbox));
                }
            }
        }
    }
}

/// 보이는 글자마다의 네모.
fn ink(run: &TextRunNode, bbox: &BoundingBox) -> Vec<BoundingBox> {
    let size = run.style.font_size;
    let Some(x) = edges(run, bbox.width) else { return Vec::new() };
    let (top, height) = (bbox.y + run.baseline - size * RISE, size * (RISE + DROP));
    // 배분 정렬로 벌어진 자리는 글자가 아니다.
    let one = |(i, _): (usize, char)| BoundingBox::new(bbox.x + x[i], top, (x[i + 1] - x[i]).min(size * 1.1), height);
    run.text.chars().enumerate().filter(|(_, c)| !c.is_whitespace() && !c.is_control()).map(one).collect()
}

fn meets(a: &BoundingBox, b: &BoundingBox) -> bool {
    let over = |a: f64, w: f64, b: f64, v: f64| (a + w).min(b + v) - a.max(b);
    over(a.x, a.width, b.x, b.width) > 1.0 && over(a.y, a.height, b.y, b.height) > 0.25 * a.height.min(b.height)
}

/// 안내문의 줄들을 틀마다 위에서부터 모은다. 문단에 그런 안내문의 빈 틀이 없으면(빨간 기울임 번호 따위) 뺀다. 접힌 뒷줄은 첫 줄보다 먼저 온다.
fn slots_of<'t>(core: &DocumentCore, guides: Vec<Piece<'t>>, runs: &[(&TextRunNode, &BoundingBox)]) -> Vec<Shown<'t>> {
    let mut out: Vec<Shown> = Vec::new();
    let mut folded = Vec::new();
    let here = |s: &Shown, host: &TextPos| TextPos { offset: 0, ..s.at.clone() } == *host;
    for piece in guides.into_iter().filter(|p| !p.ink.is_empty()) {
        let Some(host) = host_of(piece.run) else { continue };
        let Ok(p) = para_at(core, &host) else { continue };
        let blanks = (0..p.controls.len()).filter_map(|k| Some((k, slot::blank(p, k).filter(|b| b.start == b.end)?)));
        let starts = |guide: &str| guide.starts_with(piece.run.text.trim());
        match blanks.into_iter().find(|(k, b)| starts(b.guide) && !out.iter().any(|s| here(s, &host) && s.control == *k)) {
            Some((control, b)) => {
                let at = TextPos { offset: b.start as u32, ..host };
                let (x, ready) = (place_of(&piece, p, b.start, runs), slot::slot_at(p, at.offset) == Some(control));
                out.push(Shown { at, control, guide: b.guide.to_string(), pieces: vec![piece], x, ready });
            }
            None => folded.push((host, piece)),
        }
    }
    for (host, piece) in folded {
        if let Some(s) = out.iter_mut().find(|s| here(s, &host) && s.guide.contains(piece.run.text.trim())) {
            s.pieces.push(piece);
        }
    }
    out.iter_mut().for_each(|s| s.pieces.sort_by(|a, b| a.bounds().y.total_cmp(&b.bounds().y)));
    out
}

/// `slot`의 안내문을 `first`번째 줄부터 지우고 묶음을 둔 그림.
fn replaced(svg: &str, tree: &PageLayerTree, slot: &Shown, first: usize) -> Option<String> {
    let mut out = svg.to_string();
    for (i, piece) in slot.pieces.iter().enumerate().skip(first) {
        let drawn = drawn(piece.ops, tree)?;
        let at = out.find(&drawn)?;
        let mark = if i == first { mark(slot, first == 0) } else { String::new() };
        out.replace_range(at..at + drawn.len(), &mark);
    }
    Some(out)
}

/// 그것들을 그린 SVG 조각.
fn drawn(ops: &[PaintOp], tree: &PageLayerTree) -> Option<String> {
    let page = |ops: Vec<PaintOp>| {
        let root = LayerNode::leaf(tree.root.bounds, None, ops);
        let mut out = SvgLayerRenderer::new();
        out.render_page(&PageLayerTree::new(tree.page_width, tree.page_height, root).with_output_options(tree.output_options)).ok()?;
        Some(out.output().to_string())
    };
    let (blank, full) = (page(Vec::new())?, page(ops.to_vec())?);
    let (head, tail) = blank.split_at(blank.rfind("</svg>")?);
    Some(full.strip_prefix(head)?.strip_suffix(tail)?.to_string()).filter(|s| !s.is_empty())
}

/// 안내문을 적은 묶음. 친 글이 그 틀에 들면 글 자리도 적는다: 커서가 거기에 있으면 화면이 안내문을 띄운다. `drawn`이면 틀 자리에 점선과 세모를
/// 그린다.
fn mark(slot: &Shown, drawn: bool) -> String {
    let steps = slot.at.cell.iter().map(|c| format!("/{}.{}.{}", c.control, c.cell, c.para)).collect::<String>();
    let at = format!(" data-rhwp-slot=\"{}/{}/{}{steps}\"", slot.at.section, slot.at.para, slot.at.offset);
    let at = if slot.ready { at } else { String::new() };
    let title = plain(&slot.guide);
    let piece = &slot.pieces[0];
    let shape = drawn.then_some(piece.bounds()).map(|b| {
        let size = piece.run.style.font_size;
        // 뒤 글자의 첫 획을 가리지 않게 조금 앞에 둔다.
        let (x, top, bottom) = (slot.x - size * 0.08, b.y + piece.run.baseline - size * RISE, b.y + piece.run.baseline + size * DROP);
        let w = (size * 0.16).max(1.5);
        format!(
            "<path d=\"M{x:.2} {top:.2}V{bottom:.2}\" fill=\"none\" stroke=\"{FILL}\" stroke-width=\"1\" stroke-dasharray=\"2 1.5\"/>\
             <path d=\"M{:.2} {:.2}h{:.2}L{x:.2} {top:.2}z\" fill=\"{FILL}\"/>",
            x - w,
            top - w * 1.4,
            w * 2.0
        )
    });
    format!("<g{at}><title>{title}</title>{}</g>\n", shape.unwrap_or_default())
}

/// SVG에 적을 글. XML이 받지 않는 글자(제어 글자, U+FFFE)는 뺀다. 하나라도 들면 쪽 전체가 그려지지 않는다.
fn plain(s: &str) -> String {
    let allowed = |c: &char| matches!(c, '\t' | '\n' | '\r' | ' '..='\u{fffd}' | '\u{10000}'..);
    s.chars().filter(allowed).collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
