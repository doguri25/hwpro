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
    /// 놓인 줄(`walk`가 센 순번).
    line: usize,
    /// 그림이 잘리는 범위(칸, 본문). 칸보다 길게 접힌 뒷줄은 그 밖으로 나간다.
    clip: Option<BoundingBox>,
}

impl Piece<'_> {
    fn bounds(&self) -> BoundingBox {
        self.ops[0].bounds()
    }

    /// `(x, y)`가 잘려 나간 곳인가.
    fn clipped(&self, x: f64, y: f64) -> bool {
        self.clip.is_some_and(|c| !holds(&c, x, y))
    }
}

/// 안내문이 그려진 빈 틀과 그 줄들.
struct Shown<'t> {
    at: TextPos,
    control: usize,
    guide: String,
    pieces: Vec<Piece<'t>>,
    line: usize,
    /// 앞 안내문들에 밀리지 않았다면 첫 줄이 놓일 x. 접힌 뒷줄은 밀리지 않고 여기에 놓인다.
    from: f64,
    /// 틀의 글 자리. 첫 줄은 여기서 앞 안내문들의 폭만큼 밀려 있을 수 있다.
    x: f64,
    /// 거기에 친 글이 이 틀에 드는가. 맞붙은 앞 틀이 비었거나 이번에 채운 것이면 글이 앞 틀에 든다.
    ready: bool,
}

/// 빈 틀의 자리를 적은 폭 없는 런과 그 줄.
type Anchor<'t> = (usize, &'t TextRunNode, &'t BoundingBox);

#[derive(Default)]
struct Seen<'t> {
    lines: usize,
    guides: Vec<Piece<'t>>,
    anchors: Vec<Anchor<'t>>,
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
    let Seen { guides, anchors, runs, text, .. } = read(&tree);
    let slots = slots_of(core, guides, &anchors, &runs);
    let cuts = cuts(&slots, &text);
    slots.iter().zip(cuts).filter_map(|(s, first)| Some((s, first?))).fold(svg, |svg, (s, first)| replaced(&svg, &tree, s, first).unwrap_or(svg))
}

/// 누른 점에 놓인 안내문.
pub(super) enum Under {
    /// 보이지 않는다: 지운 줄이거나 칸 밖으로 잘린 줄이거나 빈칸뿐인 줄이거나, 안내문의 빈칸 밑에 글이 있다. rhwp의 누르기는 이런 안내문도 글보다
    /// 먼저 골라 그 틀로 보낸다.
    Hidden,
    /// 보인다. 그 안내문의 틀이 있는 글 자리와, 누른 줄의 네모다.
    Slot(TextPos, BoundingBox),
}

/// 쪽 `page`의 그 점에 놓인 안내문. 없거나 어느 틀의 것인지 가를 수 없으면 None.
pub(super) fn under(core: &DocumentCore, page: u32, x: f64, y: f64) -> Option<Under> {
    let tree = core.build_page_layer_tree_shared_with_profile(page, RenderProfile::Screen).ok()?;
    let on = |b: &BoundingBox| holds(b, x, y);
    let Seen { guides, anchors, runs, text, .. } = read(&tree);
    let mut here = guides.iter().filter(|p| on(&p.bounds())).peekable();
    here.peek()?;
    let on_text = text.iter().any(on);
    if here.filter(|p| !p.clipped(x, y)).all(|p| p.run.text.trim().is_empty() || (on_text && !p.ink.iter().any(on))) {
        return Some(Under::Hidden);
    }
    let slots = slots_of(core, guides, &anchors, &runs);
    let cuts = cuts(&slots, &text);
    let lines = slots.iter().zip(cuts).flat_map(|(s, first)| s.pieces.iter().enumerate().map(move |(i, p)| (s, p, first.is_some_and(|n| i >= n))));
    let here: Vec<_> = lines.filter(|(_, p, _)| on(&p.bounds()) && !p.clipped(x, y)).collect();
    // 지운 뒷줄은 보이는 안내문 위를 지나기도 한다. 보이는 것을 먼저 본다.
    let left = || here.iter().filter(|(.., cut)| !cut);
    let dropped = left().count() < here.len();
    let found = left().find(|(_, p, _)| p.ink.iter().any(on)).or_else(|| left().next().filter(|_| !(dropped && on_text)));
    match found {
        Some((slot, piece, _)) => Some(Under::Slot(slot.at.clone(), piece.bounds())),
        None => dropped.then_some(Under::Hidden),
    }
}

fn read(tree: &PageLayerTree) -> Seen<'_> {
    let mut seen = Seen::default();
    walk(&tree.root, 0, None, &mut seen);
    seen
}

/// 안내문마다 몇째 줄부터 지우는가(글과 겹치지 않으면 None). 첫 줄은 그려진 곳과 틀의 글 자리로 옮긴 곳에서 다 견주고, 같은 줄의 앞 안내문을
/// 지웠으면 함께 지운다: 앞 안내문의 폭만큼 떨어진 곳에 저 혼자 남는다. 접힌 뒷줄은 다른 틀의 첫 줄과 겹쳐도 지운다.
fn cuts(slots: &[Shown], text: &[BoundingBox]) -> Vec<Option<usize>> {
    let mut out: Vec<Option<usize>> = Vec::new();
    for (n, s) in slots.iter().enumerate() {
        let b = s.pieces[0].bounds();
        let others: Vec<_> = slots.iter().enumerate().filter(|(i, _)| *i != n).flat_map(|(_, o)| &o.pieces[0].ink).collect();
        let covers = |(i, p): (usize, &Piece)| match i {
            0 => p.ink.iter().any(|a| text.iter().any(|t| meets(a, t) || meets(&BoundingBox { x: a.x + s.x - b.x, ..*a }, t))),
            _ => p.ink.iter().any(|a| text.iter().chain(others.iter().copied()).any(|t| meets(a, t))),
        };
        let follows = slots.iter().zip(&out).any(|(o, first)| *first == Some(0) && o.line == s.line && o.pieces[0].bounds().x < b.x);
        out.push(if follows { Some(0) } else { s.pieces.iter().enumerate().position(covers) });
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

fn walk<'t>(node: &'t LayerNode, line: usize, clip: Option<BoundingBox>, out: &mut Seen<'t>) {
    match &node.kind {
        // 돌리거나 늘여 그리는 묶음 안은 자리를 견줄 수 없다.
        LayerNodeKind::Group { group_kind: GroupKind::Group(g), .. } if g.paint_transform.is_some() => {}
        LayerNodeKind::Group { children, group_kind, .. } => {
            let own = matches!(group_kind, GroupKind::TextLine(_));
            out.lines += usize::from(own);
            let line = if own { out.lines } else { line };
            children.iter().for_each(|c| walk(c, line, clip, out));
        }
        LayerNodeKind::ClipRect { clip: own, child, .. } => walk(child, line, Some(clip.map_or(*own, |c| common(&c, own))), out),
        LayerNodeKind::ClipPath { child, .. } => walk(child, line, clip, out),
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
                    out.guides.push(Piece { ops: &ops[i..=i + more], run, ink, line, clip });
                } else if run.text.is_empty() {
                    out.anchors.push((line, run, bbox));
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

/// 네모가 그 점을 덮는가.
fn holds(b: &BoundingBox, x: f64, y: f64) -> bool {
    (b.x..=b.x + b.width).contains(&x) && (b.y..=b.y + b.height).contains(&y)
}

/// 두 네모가 겹친 곳. 겹치지 않으면 어느 점도 덮지 않는다.
fn common(a: &BoundingBox, b: &BoundingBox) -> BoundingBox {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    BoundingBox { x, y, width: (a.x + a.width).min(b.x + b.width) - x, height: (a.y + a.height).min(b.y + b.height) - y }
}

fn meets(a: &BoundingBox, b: &BoundingBox) -> bool {
    let over = |a: f64, w: f64, b: f64, v: f64| (a + w).min(b + v) - a.max(b);
    over(a.x, a.width, b.x, b.width) > 1.0 && over(a.y, a.height, b.y, b.height) > 0.25 * a.height.min(b.height)
}

/// 안내문의 줄들을 틀마다 위에서부터 모은다. rhwp는 글줄마다 접힌 뒷줄들을 먼저 두고, 첫 줄들을 왼쪽부터 앞의 것의 폭만큼 밀어 놓는다. 밀기 전의
/// 자리가 빈 틀의 자리와 같으면 그 틀의 것이다. 글 없이 가운데나 오른쪽으로 맞춘 줄은 자리가 달라 그 줄의 틀 가운데 안내문의 글과 차례로
/// 고른다. 그런 틀이 없으면(빨간 기울임 번호 따위) 뺀다.
fn slots_of<'t>(core: &DocumentCore, guides: Vec<Piece<'t>>, anchors: &[Anchor], runs: &[(&TextRunNode, &BoundingBox)]) -> Vec<Shown<'t>> {
    let near = |a: f64, b: f64| (a - b).abs() < 0.5;
    let mut out: Vec<Shown> = Vec::new();
    let mut folded = Vec::new();
    // 그 줄에 앞서 놓인 안내문들의 폭.
    let (mut line, mut before) = (0, 0.0);
    for piece in guides {
        let b = piece.bounds();
        let marks: Vec<_> = anchors.iter().filter(|a| a.0 == piece.line).collect();
        if !marks.iter().any(|a| near(a.2.y, b.y)) {
            folded.push(piece);
            continue;
        }
        if line != piece.line {
            (line, before) = (piece.line, 0.0);
        }
        let from = b.x - before;
        before += b.width;
        let Some(host) = host_of(piece.run).filter(|_| !piece.ink.is_empty()) else { continue };
        let Ok(p) = para_at(core, &host) else { continue };
        let blanks = (0..p.controls.len()).filter_map(|k| Some((k, slot::blank(p, k).filter(|b| b.start == b.end)?)));
        let text = piece.run.text.trim();
        let on_line = |at: usize| marks.iter().any(|a| a.1.char_start == Some(at));
        let used = |k: usize| out.iter().any(|s| s.line == line && s.control == k);
        let free: Vec<_> = blanks.filter(|(k, b)| b.guide.starts_with(text) && on_line(b.start) && !used(*k)).collect();
        let stands = |at: usize| marks.iter().any(|a| a.1.char_start == Some(at) && near(a.2.x, from));
        let own = free.iter().find(|(_, b)| stands(b.start)).or_else(|| free.iter().find(|(_, b)| b.guide == text));
        let Some((control, blank)) = own.or(free.first()) else { continue };
        let at = TextPos { offset: blank.start as u32, ..host };
        let (x, ready) = (place_of(&piece, p, blank.start, runs), slot::slot_at(p, at.offset) == Some(*control));
        out.push(Shown { at, control: *control, guide: blank.guide.to_string(), pieces: vec![piece], line, from, x, ready });
    }
    for piece in folded.into_iter().filter(|p| !p.ink.is_empty()) {
        let b = piece.bounds();
        let fits = |s: &Shown| s.line == piece.line && near(s.from, b.x) && s.guide.contains(piece.run.text.trim());
        // 맞붙은 틀 둘의 뒷줄은 같은 자리에 놓인다. 앞 틀의 것이 먼저 온다.
        if let Some(s) = out.iter_mut().find(|s| fits(s) && !s.pieces.iter().any(|q| near(q.bounds().y, b.y))) {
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
