//! 각주나 글자처럼 놓인 개체가 든 문단의 글자 네모(쪽 하나 몫).
//!
//! rhwp의 타입 있는 위치 함수(`native_*`)는 이런 문단을 받지 않는다. 옛 JSON 함수의 자리는 글자와 개체를 함께 센 칸
//! 자리인데, 문단 맨 앞 개체를 세는지와 이웃한 개체를 어떻게 세는지가 함수와 자리(본문·칸)마다 달라 글 자리로 되돌릴 수
//! 없다. 그래서 그려질 쪽의 그림 나무에서 글자 네모를 읽어 커서·누르기·선택을 직접 잰다. 글은 그 자리의 개체 앞에
//! 들어가므로(`edit::split_slot`과 같은 규칙) 커서는 앞 글자의 오른쪽, 곧 개체의 왼쪽에 선다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::layout::{EmbeddedTextMeasurer, TextMeasurer};
use rhwp::renderer::render_tree::{
    BoundingBox, FieldMarkerType, PageRenderTree, RenderNode, RenderNodeType, TextRunNode,
};

use crate::engine::edit::{positions_of, split_slot, EndKeep};
use crate::protocol::{CaretRect, CellStep, SelRect, TextPos};

/// 글자 하나, 또는 글이 없는 줄의 빈 자리(`x0 == x1`).
#[derive(Debug, Clone, Copy)]
struct Glyph {
    /// 글 자리(스칼라 순번).
    index: usize,
    x0: f64,
    x1: f64,
    /// 커서 위 끝과 높이.
    y: f64,
    height: f64,
    line: usize,
}

/// 줄 하나.
#[derive(Debug, Clone, Copy)]
struct Line {
    top: f64,
    bottom: f64,
    x0: f64,
    x1: f64,
    area: usize,
}

/// 줄에 놓인 개체(각주 번호, 글자처럼 놓인 그림·표).
#[derive(Debug, Clone, Copy)]
struct Object {
    index: usize,
    bbox: BoundingBox,
    line: Option<usize>,
}

/// 커서 하나와 그 줄의 위아래.
#[derive(Debug, Clone, Copy)]
pub(super) struct Spot {
    pub rect: CaretRect,
    pub line: (f32, f32),
}

/// 한 쪽에 그려진 문단 하나.
#[derive(Debug)]
pub(super) struct ParaGlyphs {
    page: u32,
    /// 글 차례. 같은 자리는 하나.
    glyphs: Vec<Glyph>,
    /// 글이 없는 줄.
    blanks: Vec<Glyph>,
    lines: Vec<Line>,
    objects: Vec<Object>,
    /// 단이나 칸의 네모(`Line::area`).
    areas: Vec<BoundingBox>,
    in_cell: bool,
}

/// 나무에서 모은 것. `area`는 그것이 든 단이나 칸.
struct Found<'t> {
    runs: Vec<(&'t RenderNode, &'t TextRunNode, usize)>,
    objects: Vec<(&'t RenderNode, usize)>,
    areas: Vec<BoundingBox>,
}

/// 본문이 아닌 글(머리말·꼬리말·바탕쪽·각주 글·글상자).
fn is_apart(node: &RenderNode) -> bool {
    matches!(
        node.node_type,
        RenderNodeType::Header
            | RenderNodeType::Footer
            | RenderNodeType::MasterPage
            | RenderNodeType::FootnoteArea
            | RenderNodeType::TextBox
    )
}

/// 런이 놓인 문단(offset 0). 번호·글머리표와 글상자 글이면 None.
fn para_of(run: &TextRunNode) -> Option<TextPos> {
    run.char_start?;
    let n = |v: usize| u32::try_from(v).ok();
    let (para, cell) = match &run.cell_context {
        None => (run.para_index?, Vec::new()),
        Some(c) if c.in_textbox => return None,
        Some(c) => (
            c.parent_para_index,
            c.path
                .iter()
                .map(|e| {
                    let (control, cell) = (n(e.control_index)?, n(e.cell_index)?);
                    Some(CellStep { control, cell, para: n(e.cell_para_index)? })
                })
                .collect::<Option<Vec<_>>>()?,
        ),
    };
    Some(TextPos { section: n(run.section_index?)?, para: n(para)?, offset: 0, cell })
}

fn contains(b: &BoundingBox, x: f64, y: f64) -> bool {
    (b.x..=b.x + b.width).contains(&x) && (b.y..=b.y + b.height).contains(&y)
}

/// `(x, y)`를 덮는 줄의 문단(offset 0)과, 그 점을 덮는 표가 몇 겹인지. 겹친 표에서는 가장 안쪽 칸의 문단이다.
pub(super) fn para_at(tree: &PageRenderTree, x: f64, y: f64) -> (Option<TextPos>, usize) {
    type Under = (Option<TextPos>, usize);
    fn walk(node: &RenderNode, line: Option<&BoundingBox>, tables: usize, at: (f64, f64), out: &mut Under) {
        if is_apart(node) {
            return;
        }
        let (mut line, mut tables) = (line, tables);
        match &node.node_type {
            RenderNodeType::TextLine(_) => line = Some(&node.bbox),
            RenderNodeType::Table(_) if contains(&node.bbox, at.0, at.1) => {
                tables += 1;
                out.1 = out.1.max(tables);
            }
            RenderNodeType::TableCell(_) => line = None,
            RenderNodeType::TextRun(run) if contains(line.unwrap_or(&node.bbox), at.0, at.1) => {
                if let Some(p) = para_of(run) {
                    if out.0.as_ref().is_none_or(|o| p.cell.len() > o.cell.len()) {
                        out.0 = Some(p);
                    }
                }
            }
            _ => {}
        }
        node.children.iter().for_each(|c| walk(c, line, tables, at, out));
    }
    let mut out = (None, 0);
    walk(&tree.root, None, 0, (x, y), &mut out);
    out
}

fn collect<'t>(node: &'t RenderNode, area: usize, want: &TextPos, out: &mut Found<'t>) {
    if is_apart(node) {
        return;
    }
    let mut area = area;
    match &node.node_type {
        RenderNodeType::Column(_) | RenderNodeType::TableCell(_) => {
            area = out.areas.len();
            out.areas.push(node.bbox);
        }
        RenderNodeType::TextRun(run) => {
            if para_of(run).as_ref() == Some(want) {
                out.runs.push((node, run, area));
            }
        }
        RenderNodeType::TextLine(_) | RenderNodeType::Line(_) => {}
        _ => out.objects.push((node, area)),
    }
    node.children.iter().for_each(|c| collect(c, area, want, out));
}

/// 노드가 그린 컨트롤: (최상위 문단 또는 칸 문단 번호, 컨트롤 번호).
fn control_of(node: &RenderNode) -> Option<(Option<usize>, usize)> {
    let (para, control) = match &node.node_type {
        RenderNodeType::FootnoteMarker(n) => (Some(n.para_index), Some(n.control_index)),
        RenderNodeType::FormObject(n) => (Some(n.para_index), Some(n.control_index)),
        RenderNodeType::Table(n) => (n.para_index, n.control_index),
        RenderNodeType::Image(n) => (n.para_index, n.control_index),
        RenderNodeType::Equation(n) => (n.para_index, n.control_index),
        RenderNodeType::Rectangle(n) => (n.para_index, n.control_index),
        RenderNodeType::Ellipse(n) => (n.para_index, n.control_index),
        RenderNodeType::Path(n) => (n.para_index, n.control_index),
        RenderNodeType::Group(n) => (n.para_index, n.control_index),
        _ => return None,
    };
    Some((para, control?))
}

/// 노드와 컨트롤이 같은 종류인가(칸 안에서는 노드의 문단 번호를 믿을 수 없어 함께 본다).
fn same_kind(node: &RenderNode, c: &Control) -> bool {
    match node.node_type {
        RenderNodeType::FootnoteMarker(_) => matches!(c, Control::Footnote(_) | Control::Endnote(_)),
        RenderNodeType::Table(_) => matches!(c, Control::Table(_)),
        _ => !matches!(c, Control::Footnote(_) | Control::Endnote(_) | Control::Table(_)),
    }
}

/// 런 안 글자 경계의 x(런 왼쪽부터). 글자 수 + 1개가 아니면 None.
fn edges(run: &TextRunNode, width: f64) -> Option<Vec<f64>> {
    let n = run.text.chars().count();
    if run.char_overlap.is_some() && n == 1 {
        return Some(vec![0.0, width]);
    }
    if let Some(p) = run.layout_positions.as_ref().filter(|p| p.len() == n + 1) {
        return Some(p.clone());
    }
    let scale = run.style.cell_advance_scale.unwrap_or(1.0);
    let p: Vec<f64> =
        EmbeddedTextMeasurer.compute_char_positions(&run.text, &run.style).into_iter().map(|x| x * scale).collect();
    (p.len() == n + 1 && p.iter().all(|x| x.is_finite())).then_some(p)
}

/// 런의 첫 글자가 문단 글의 몇째인가. rhwp가 적은 시작 자리는 앞의 개체를 센 것도 세지 않은 것도 있으므로, 그 사이에서 글이
/// 맞는 자리를 고른다. `next`는 같은 쪽에서 앞 런이 끝난 자리.
fn start_of(run: &[char], start: usize, next: Option<usize>, text: &[char], para: &Paragraph) -> Option<usize> {
    let same = |k: usize| text.get(k..k + run.len()) == Some(run);
    if let Some(k) = next.filter(|&k| same(k)) {
        return Some(k);
    }
    let inline = para.controls.iter().filter(|c| c.is_logical_inline()).count();
    // 그 자리의 개체 뒤에서 시작하는 런의 칸 자리.
    let slot = |k: usize| split_slot(para, k as u32 + 1, EndKeep::Nothing) - 1;
    (start.saturating_sub(inline).max(next.unwrap_or(0))..=start)
        .filter(|&k| same(k))
        .min_by_key(|&k| slot(k).abs_diff(start))
}

impl ParaGlyphs {
    /// `page`에 그려진 `pos` 문단. 이 쪽에 없거나 글자 자리를 맞추지 못하면(세로쓰기 등) None.
    pub(super) fn read(tree: &PageRenderTree, page: u32, pos: &TextPos, para: &Paragraph) -> Option<Self> {
        let want = TextPos { offset: 0, ..pos.clone() };
        let mut found = Found { runs: Vec::new(), objects: Vec::new(), areas: vec![tree.root.bbox] };
        collect(&tree.root, 0, &want, &mut found);

        let text: Vec<char> = para.text.chars().collect();
        let mut out = ParaGlyphs {
            page,
            glyphs: Vec::new(),
            blanks: Vec::new(),
            lines: Vec::new(),
            objects: Vec::new(),
            areas: found.areas,
            in_cell: !pos.cell.is_empty(),
        };
        let has_overlap = para.controls.iter().any(|c| matches!(c, Control::CharOverlap(_)));
        let mut next = None;
        for (node, run, area) in found.runs {
            if run.is_vertical || run.rotation != 0.0 {
                return None;
            }
            // 글자 겹침 컨트롤과 필드 표시의 글은 문단 글이 아니다.
            if (has_overlap && run.char_overlap.is_some()) || run.field_marker != FieldMarkerType::None {
                continue;
            }
            let b = &node.bbox;
            let chars: Vec<char> = run.text.chars().collect();
            let (y, height) = (b.y + run.baseline - run.style.font_size * 0.8, run.style.font_size);
            if ![b.x, b.y, b.width, b.height, y].iter().all(|v| v.is_finite()) || height.is_nan() || height <= 0.0 {
                return None;
            }
            let start = run.char_start?;
            let index = if chars.is_empty() {
                next.unwrap_or(start.min(text.len()))
            } else {
                match start_of(&chars, start, next, &text, para) {
                    Some(k) => k,
                    // 같은 쪽에 되풀이된 것(표 제목 줄)은 처음 것만 쓴다.
                    None if next == Some(text.len()) => continue,
                    None => return None,
                }
            };
            let line = out.line_for(b, area);
            if chars.is_empty() {
                out.blanks.push(Glyph { index, x0: b.x, x1: b.x, y, height, line });
            }
            let x = edges(run, b.width)?;
            out.glyphs.extend((0..chars.len()).map(|i| Glyph {
                index: index + i,
                x0: b.x + x[i],
                x1: b.x + x[i + 1],
                y,
                height,
                line,
            }));
            next = Some(index + chars.len());
        }
        if out.lines.is_empty() {
            return None;
        }
        let at = positions_of(para);
        for (node, area) in found.objects {
            let Some((para_index, i)) = control_of(node) else { continue };
            let ours = para.controls.get(i).is_some_and(|c| c.is_logical_inline() && same_kind(node, c));
            if !ours || (!out.in_cell && para_index != Some(pos.para as usize)) {
                continue;
            }
            let bbox = node.bbox;
            let overlap = |l: &Line| l.bottom.min(bbox.y + bbox.height) - l.top.max(bbox.y);
            let line = (0..out.lines.len())
                .filter(|&l| out.lines[l].area == area && overlap(&out.lines[l]) > 0.0)
                .max_by(|&a, &b| overlap(&out.lines[a]).total_cmp(&overlap(&out.lines[b])));
            // 칸에서는 같은 칸의 다른 문단 것일 수 있어 이 문단 줄에 놓인 것만 쓴다.
            if line.is_none() && out.in_cell {
                continue;
            }
            // 글이 없는 문단의 개체는 모두 자리 0에 있다.
            let index = at[i].min(text.len());
            out.objects.push(Object { index, bbox, line });
        }
        // 줄 높이에 개체를 넣는다(글 런의 높이에는 높은 그림이 빠져 있을 수 있다).
        for o in &out.objects {
            if let Some(l) = o.line.map(|l| &mut out.lines[l]) {
                l.top = l.top.min(o.bbox.y);
                l.bottom = l.bottom.max(o.bbox.y + o.bbox.height);
            }
        }
        Some(out)
    }

    /// 런이 놓인 줄. 앞 런과 단·높이가 같으면 같은 줄이다.
    fn line_for(&mut self, b: &BoundingBox, area: usize) -> usize {
        let (x0, x1) = (b.x, b.x + b.width);
        if let Some(l) = self.lines.last_mut().filter(|l| l.area == area && (l.top - b.y).abs() < 0.5 && x0 >= l.x0) {
            l.bottom = l.bottom.max(b.y + b.height);
            l.x1 = l.x1.max(x1);
        } else {
            self.lines.push(Line { top: b.y, bottom: b.y + b.height, x0, x1, area });
        }
        self.lines.len() - 1
    }

    fn glyph(&self, index: usize) -> Option<&Glyph> {
        self.glyphs.binary_search_by_key(&index, |g| g.index).ok().map(|i| &self.glyphs[i])
    }

    fn spot(&self, x: f64, g: &Glyph) -> Spot {
        let l = &self.lines[g.line];
        Spot {
            rect: CaretRect { page: self.page, x: x as f32, y: g.y as f32, height: g.height as f32 },
            line: (l.top as f32, l.bottom as f32),
        }
    }

    /// `g`의 왼쪽. 같은 줄에서 그 자리에 놓인 개체가 있으면 개체의 왼쪽이다.
    fn before(&self, g: &Glyph) -> Spot {
        let x = self
            .objects
            .iter()
            .filter(|o| o.index == g.index && o.line == Some(g.line))
            .fold(g.x0, |x, o| x.min(o.bbox.x));
        self.spot(x, g)
    }

    /// 이 쪽에서 처음·마지막 글자의 자리.
    fn ends(&self) -> Option<(usize, usize)> {
        Some((self.glyphs.first()?.index, self.glyphs.last()?.index))
    }

    /// `offset`째 글자가 이 쪽에 있을 차례인가.
    pub(super) fn covers(&self, offset: u32) -> bool {
        self.ends().is_some_and(|(a, b)| (a..=b).contains(&(offset as usize)))
    }

    /// 이 쪽 마지막 글자 다음 자리.
    pub(super) fn next(&self) -> Option<u32> {
        self.ends().and_then(|(_, b)| u32::try_from(b + 1).ok())
    }

    /// 글 자리 `offset`의 커서와, 다른 쪽을 더 볼 필요가 없는지. 줄이 넘어가는 자리는 각주 없는 문단과 같이 앞줄 끝이다.
    pub(super) fn caret(&self, offset: u32) -> Option<(Spot, bool)> {
        let k = offset as usize;
        if let Some(g) = k.checked_sub(1).and_then(|i| self.glyph(i)) {
            return Some((self.spot(g.x1, g), true));
        }
        // 앞 글자가 그려지지 않았다(줄 바꿈 글자이거나 앞 쪽에 있다).
        let first = self.ends().map(|(a, _)| a);
        if let Some(g) = self.glyph(k).or_else(|| self.blanks.iter().find(|b| b.index == k)) {
            return Some((self.before(g), k == 0 || first.is_some_and(|a| a < k)));
        }
        self.glyphs.iter().rev().find(|g| g.index < k).map(|g| (self.spot(g.x1, g), false))
    }

    /// `(x, y)`를 누른 글 자리와 그 줄. 글자의 왼쪽 반은 앞, 오른쪽 반은 뒤, 개체 위는 개체 앞이다.
    pub(super) fn hit(&self, x: f64, y: f64) -> Option<(u32, usize)> {
        let gap = |v: f64, a: f64, b: f64| (a - v).max(v - b).max(0.0);
        let far = |l: &Line| {
            let area = &self.areas[l.area];
            (gap(x, area.x, area.x + area.width), gap(y, l.top, l.bottom), gap(x, l.x0, l.x1))
        };
        let nearest = (0..self.lines.len()).min_by(|&a, &b| {
            let (a, b) = (far(&self.lines[a]), far(&self.lines[b]));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2))
        })?;
        if let Some(o) = self.objects.iter().find(|o| contains(&o.bbox, x, y)) {
            return Some((u32::try_from(o.index).ok()?, o.line.unwrap_or(nearest)));
        }
        let mut on_line = self.glyphs.iter().filter(|g| g.line == nearest);
        let index = match on_line.clone().find(|g| (g.x0 + g.x1) / 2.0 > x) {
            Some(g) => g.index,
            None => match on_line.next_back() {
                Some(g) => g.index + 1,
                None => self.blanks.iter().find(|b| b.line == nearest)?.index,
            },
        };
        Some((u32::try_from(index).ok()?, nearest))
    }

    /// 누른 줄에 보일 커서. 줄이 넘어가는 자리를 아랫줄에서 눌렀으면 아랫줄 처음이다.
    pub(super) fn caret_on(&self, offset: u32, line: usize) -> Option<Spot> {
        let k = offset as usize;
        if let Some(g) = k.checked_sub(1).and_then(|i| self.glyph(i)).filter(|g| g.line == line) {
            return Some(self.spot(g.x1, g));
        }
        self.glyph(k)
            .filter(|g| g.line == line)
            .or_else(|| self.blanks.iter().find(|b| b.index == k && b.line == line))
            .map(|g| self.before(g))
            .or_else(|| self.caret(offset).map(|(s, _)| s))
    }

    /// `[from, to)` 글자의 네모(줄마다 하나). 처음과 끝에 붙은 개체는 넣지 않는다(지워도 남는다).
    pub(super) fn boxes(&self, from: u32, to: u32) -> Vec<SelRect> {
        // (줄, x 최소, x 최대, 위, 아래)
        let mut rows: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
        for g in self.glyphs.iter().filter(|g| (from as usize..to as usize).contains(&g.index)) {
            match rows.last_mut().filter(|r| r.0 == g.line) {
                Some(r) => {
                    r.1 = r.1.min(g.x0);
                    r.2 = r.2.max(g.x1);
                    r.3 = r.3.min(g.y);
                    r.4 = r.4.max(g.y + g.height);
                }
                None => rows.push((g.line, g.x0, g.x1, g.y, g.y + g.height)),
            }
        }
        rows.into_iter()
            .filter(|r| r.2 > r.1)
            .map(|(_, x0, x1, top, bottom)| SelRect {
                page: self.page,
                x: x0 as f32,
                y: top as f32,
                width: (x1 - x0) as f32,
                height: (bottom - top) as f32,
            })
            .collect()
    }

    /// 칸이면 칸 네모 `(x, y, w, h)`.
    pub(super) fn cell_bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let b = self.areas.get(self.lines.first()?.area)?;
        self.in_cell.then_some((b.x as f32, b.y as f32, b.width as f32, b.height as f32))
    }
}
