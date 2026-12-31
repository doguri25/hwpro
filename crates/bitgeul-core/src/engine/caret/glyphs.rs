//! 각주나 글자처럼 놓인 개체가 든 문단의 글자 네모(쪽 하나 몫).
//!
//! rhwp의 타입 있는 위치 함수(`native_*`)는 이런 문단을 받지 않는다. 옛 JSON 함수의 자리는 글자와 개체를 함께 센 칸
//! 자리인데, 문단 맨 앞 개체를 세는지와 이웃한 개체를 어떻게 세는지가 함수와 자리(본문·칸)마다 달라 글 자리로 되돌릴 수
//! 없다. 그래서 그려질 쪽의 그림 나무에서 글자 네모를 읽어 커서·누르기·선택을 직접 잰다. 글은 그 자리의 개체 앞에
//! 들어가므로(`edit::split_slot`과 같은 규칙) 커서는 앞 글자의 오른쪽, 곧 개체의 왼쪽에 선다.
//!
//! 머리말·꼬리말은 모든 문단을 이렇게 잰다(`read_margin`, N5 ③). 거기서는 쪽 번호 필드가 문단 글로는 글자 하나인데 화면에는
//! "12"처럼 여러 글자로 그려진다. 글 자리는 늘 문단 글로 세고, 너비만 화면 글로 잰다(`shown_edges`). 각주도 그렇다(`read_note`, N6
//! ①): 첫 문단의 번호가 글로는 자리표 한 글자이고 화면에는 "1)"로 그려진다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::layout::{CellContext, EmbeddedTextMeasurer, TextMeasurer};
use rhwp::renderer::render_tree::{
    BoundingBox, FieldMarkerType, PageRenderTree, RenderNode, RenderNodeType, TextRunNode,
};

use crate::engine::edit::{positions_of, split_slot, EndKeep};
use crate::protocol::{CaretRect, CellStep, PicRef, SelRect, TableRef, TextPos};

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
    /// 그 문단의 컨트롤 순번.
    control: usize,
    bbox: BoundingBox,
    line: Option<usize>,
}

/// 커서 하나와 그 줄 번호.
#[derive(Debug, Clone, Copy)]
pub(super) struct Spot {
    pub rect: CaretRect,
    pub row: usize,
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

/// 어느 문단의 런을 모으는가.
enum Want<'a> {
    /// 본문이나 표 칸의 문단(offset 0).
    Body(&'a TextPos),
    /// 머리말·꼬리말 마디 안의 몇째 문단.
    Margin(usize),
    /// 머리말·꼬리말 마디 안: 몇째 문단에 놓인 표의 어느 칸의 어느 문단.
    MarginCell(u32, CellStep),
    /// 각주 영역 안에서 그 쪽의 몇째 각주의 몇째 문단.
    Note(usize, usize),
    /// 글상자(그 안 표의 칸도)의 문단(offset 0).
    Box(&'a TextPos),
}

/// 머리말 마디 안에서 rhwp가 적은 문단 번호가 `i`째 문단인가(`usize::MAX - i`나 `i`로 적는다).
fn is_margin_para(p: usize, i: usize) -> bool {
    p == i || p == usize::MAX - i
}

/// 머리말·꼬리말 마디 안의 `(x, y)`를 덮는 칸: 표가 놓인 문단과 `CellStep`(문단은 0). 칸이나 글상자 안의 표는 보지 않는다(글 자리가
/// 아니다). 글상자 안의 표에도 rhwp는 글상자가 놓인 머리말 문단의 번호를 적으므로 `cell_context`로 가른다.
pub(super) fn margin_cell_at(node: &RenderNode, x: f64, y: f64) -> Option<(u32, CellStep)> {
    /// 글상자 안의 표가 덮는가. 그 아래 깔린 표의 칸은 누른 칸이 아니다.
    fn boxed(node: &RenderNode, x: f64, y: f64) -> bool {
        match &node.node_type {
            RenderNodeType::Table(t) => t.cell_context.is_some() && contains(&node.bbox, x, y),
            _ => node.children.iter().any(|c| boxed(c, x, y)),
        }
    }
    if boxed(node, x, y) { None } else { own_cell_at(node, x, y) }
}

fn own_cell_at(node: &RenderNode, x: f64, y: f64) -> Option<(u32, CellStep)> {
    if let RenderNodeType::Table(t) = &node.node_type {
        if t.cell_context.is_some() || !contains(&node.bbox, x, y) {
            return None;
        }
        let n = |v: usize| u32::try_from(v).ok();
        let (host, control) = (t.para_index?, n(t.control_index?)?);
        let host = n(host).or_else(|| n(usize::MAX - host))?;
        let cell = node.children.iter().find_map(|c| match &c.node_type {
            RenderNodeType::TableCell(cell) if contains(&c.bbox, x, y) => cell.model_cell_index,
            _ => None,
        })?;
        return Some((host, CellStep { control, cell, para: 0 }));
    }
    node.children.iter().find_map(|c| own_cell_at(c, x, y))
}

/// 머리말·꼬리말 마디에 그려진 그 칸의 네모(글상자 안의 표는 `margin_cell_at`처럼 뺀다).
pub(super) fn margin_cell_box(node: &RenderNode, host: u32, at: &CellStep) -> Option<BoundingBox> {
    if let RenderNodeType::Table(t) = &node.node_type {
        let ours = t.cell_context.is_none()
            && t.para_index.is_some_and(|p| is_margin_para(p, host as usize))
            && t.control_index == Some(at.control as usize);
        return node.children.iter().filter(|_| ours).find_map(|c| match &c.node_type {
            RenderNodeType::TableCell(cell) if cell.model_cell_index == Some(at.cell) => Some(c.bbox),
            _ => None,
        });
    }
    node.children.iter().find_map(|c| margin_cell_box(c, host, at))
}

/// rhwp가 각주 영역 런의 `para_index`에 적는 각주 문단 번호: 이 값에서 뺀다. `section_index`에는 그 쪽 각주 가운데 순번을 적는다.
const NOTE_PARA: usize = usize::MAX - 2000;

/// 각주 영역의 런이면 그 쪽의 몇째 각주인가.
pub(super) fn note_of(run: &TextRunNode) -> Option<usize> {
    run.section_index.filter(|_| run.para_index.is_some_and(|p| (NOTE_PARA - 1000..=NOTE_PARA).contains(&p)))
}

impl Want<'_> {
    fn takes(&self, run: &TextRunNode) -> bool {
        match self {
            Want::Body(pos) => para_of(run).as_ref() == Some(*pos),
            Want::Box(pos) => place_of(run).as_ref() == Some(*pos),
            // rhwp는 머리말 문단 번호를 `usize::MAX - i`로 적고, 글자처럼 놓인 개체가 든 문단만 `i`로 적는다.
            Want::Margin(i) => {
                run.char_start.is_some() && run.cell_context.is_none() && run.para_index.is_some_and(|p| is_margin_para(p, *i))
            }
            Want::MarginCell(host, at) => run.cell_context.as_ref().is_some_and(|c| match &c.path[..] {
                [e] if run.char_start.is_some() && !c.in_textbox && is_margin_para(c.parent_para_index, *host as usize) => {
                    (e.control_index, e.cell_index, e.cell_para_index) == (at.control as usize, at.cell as usize, at.para as usize)
                }
                _ => false,
            }),
            Want::Note(note, i) => {
                run.char_start.is_some() && run.cell_context.is_none() && note_of(run) == Some(*note) && run.para_index == Some(NOTE_PARA - i)
            }
        }
    }

    /// 이 마디 안은 보지 않는가. 머리말에 놓인 글상자·표 안의 글은 문단 번호가 머리말 문단과 겹친다.
    fn skips_inside(&self, node: &RenderNode) -> bool {
        matches!(self, Want::Margin(_) | Want::Note(..)) && control_of(node).is_some()
    }
}

/// 나무에서 모은 것. `area`는 그것이 든 단이나 칸.
struct Found<'t> {
    runs: Vec<(&'t RenderNode, &'t TextRunNode, usize)>,
    objects: Vec<(&'t RenderNode, usize)>,
    areas: Vec<BoundingBox>,
}

/// 본문이 아닌 글(머리말·꼬리말·바탕쪽·각주 글·글상자).
pub(super) fn is_apart(node: &RenderNode) -> bool {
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
    if run.cell_context.as_ref().is_some_and(|c| c.in_textbox) {
        return None;
    }
    place_of(run)
}

/// `para_of`와 같고 글상자 글이면 글상자의 길을 준다. 묶음 안 글상자면 걸음의 `cell`이 글상자의 순번이다.
pub(super) fn place_of(run: &TextRunNode) -> Option<TextPos> {
    run.char_start?;
    host_of(run)
}

/// 런을 그린 문단(offset 0). 글이 아닌 것(번호, 누름틀 안내문)도 답한다.
pub(in crate::engine) fn host_of(run: &TextRunNode) -> Option<TextPos> {
    place(run.section_index, run.para_index, run.cell_context.as_ref())
}

/// 그림 마디면 그 그림의 자리.
pub(in crate::engine) fn picture_of(node: &RenderNode) -> Option<PicRef> {
    let RenderNodeType::Image(image) = &node.node_type else { return None };
    let TextPos { section, para, cell, .. } = place(image.section_index, image.para_index, image.cell_context.as_ref())?;
    Some(PicRef { section, para, cell, control: u32::try_from(image.control_index?).ok()? })
}

/// 표 마디의 자리. 표가 아니거나 자리 번호가 없으면 None.
pub(in crate::engine) fn table_of(node: &RenderNode) -> Option<TableRef> {
    let RenderNodeType::Table(table) = &node.node_type else { return None };
    let TextPos { section, para, cell, .. } = place(table.section_index, table.para_index, table.cell_context.as_ref())?;
    Some(TableRef { section, para, cell, control: u32::try_from(table.control_index?).ok()? })
}

fn place(section: Option<usize>, para: Option<usize>, within: Option<&CellContext>) -> Option<TextPos> {
    let n = |v: usize| u32::try_from(v).ok();
    let (para, cell) = match within {
        None => (para?, Vec::new()),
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
    Some(TextPos { section: n(section?)?, para: n(para)?, offset: 0, cell })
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

/// 어느 줄도 `(x, y)`를 덮지 않을 때: 그 점이 든 가장 안쪽 칸(없으면 단)에서 위아래로 가장 가까운 줄의 문단.
pub(super) fn para_near(tree: &PageRenderTree, x: f64, y: f64) -> Option<TextPos> {
    type Near = Option<(usize, f64, TextPos)>;
    fn walk(node: &RenderNode, line: Option<&BoundingBox>, depth: usize, at: (f64, f64), out: &mut Near) {
        let is_area = matches!(node.node_type, RenderNodeType::Column(_) | RenderNodeType::TableCell(_));
        if is_apart(node) || (is_area && !contains(&node.bbox, at.0, at.1)) {
            return;
        }
        let (line, depth) = match &node.node_type {
            RenderNodeType::TextLine(_) => (Some(&node.bbox), depth),
            _ if is_area => (None, depth + 1),
            _ => (line, depth),
        };
        if let RenderNodeType::TextRun(run) = &node.node_type {
            let b = line.unwrap_or(&node.bbox);
            let far = (b.y - at.1).max(at.1 - b.y - b.height).max(0.0);
            let closer = out.as_ref().is_none_or(|(d, f, _)| depth > *d || (depth == *d && far < *f));
            if let Some(p) = para_of(run).filter(|_| closer) {
                *out = Some((depth, far, p));
            }
        }
        node.children.iter().for_each(|c| walk(c, line, depth, at, out));
    }
    let mut out = None;
    walk(&tree.root, None, 0, (x, y), &mut out);
    out.map(|(_, _, p)| p)
}

fn collect<'t>(node: &'t RenderNode, area: usize, want: &Want, out: &mut Found<'t>) {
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
            if want.takes(run) {
                out.runs.push((node, run, area));
            }
        }
        RenderNodeType::TextLine(_) | RenderNodeType::Line(_) => {}
        _ => out.objects.push((node, area)),
    }
    if want.skips_inside(node) {
        return;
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
pub(in crate::engine) fn edges(run: &TextRunNode, width: f64) -> Option<Vec<f64>> {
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

/// 머리말 문단에서 쪽 번호·총 쪽수·파일 이름이 놓인 글 자리(차례대로): 표지 글자와, 자동 번호 컨트롤의 자리표.
pub(super) fn fields_of(para: &Paragraph, text: &[char]) -> Vec<usize> {
    let mark = |c: &char| ('\u{15}'..='\u{17}').contains(c);
    let mut out: Vec<usize> = (0..text.len()).filter(|&i| mark(&text[i])).collect();
    for (at, c) in positions_of(para).into_iter().zip(&para.controls) {
        // 글 끝에 놓인 번호는 자리표 뒤를 가리킨다.
        let at = if at >= text.len() { text.len().saturating_sub(1) } else { at };
        if matches!(c, Control::AutoNumber(_)) && text.get(at).is_some_and(|c| c.is_whitespace() || mark(c)) {
            out.push(at);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// 문단 글 `model`의 글자 경계가 화면 글 `shown`의 몇째 경계인가(`model.len() + 1`개, 줄지 않는다). `fields`는 `model`에서 화면
/// 글자 수가 다른 글자들. 필드 사이의 글을 화면 글에서 찾아 맞춘다. 맞지 않으면 한 글자씩 센다.
fn cuts(model: &[char], shown: &[char], fields: &[usize]) -> Vec<usize> {
    let mut out = Vec::with_capacity(model.len() + 1);
    let mut at = 0;
    for i in 0..model.len() {
        out.push(at);
        let mut end = at + 1;
        if let Some(k) = fields.iter().position(|&f| f == i) {
            let after = &model[i + 1..fields.get(k + 1).map_or(model.len(), |&f| f)];
            let fits = |e: &usize| shown.get(*e..).is_some_and(|s| s.starts_with(after));
            end = match fields.get(k + 1) {
                Some(_) => (end..=shown.len()).find(fits),
                None => shown.len().checked_sub(after.len()).filter(|e| *e >= end).filter(fits),
            }
            .unwrap_or(end);
        }
        at = end.min(shown.len());
    }
    out.push(shown.len());
    out
}

/// 머리말 런 안 글자 경계의 x(런 왼쪽부터). 화면 글로 재어 문단 글의 경계만 남긴다. `fields`는 런 안의 필드 자리.
fn shown_edges(run: &TextRunNode, width: f64, fields: &[usize]) -> Option<Vec<f64>> {
    let Some(shown) = run.display_text.as_deref().filter(|_| run.char_overlap.is_none()) else {
        return edges(run, width);
    };
    let (model, shown): (Vec<char>, Vec<char>) = (run.text.chars().collect(), shown.chars().collect());
    let p = match &run.layout_positions {
        Some(p) if p.len() == shown.len() + 1 => p.clone(),
        _ => {
            let scale = run.style.cell_advance_scale.unwrap_or(1.0);
            let text: String = shown.iter().collect();
            EmbeddedTextMeasurer.compute_char_positions(&text, &run.style).into_iter().map(|x| x * scale).collect()
        }
    };
    if p.len() != shown.len() + 1 || !p.iter().all(|x| x.is_finite()) {
        return None;
    }
    if model.len() == shown.len() {
        return Some(p);
    }
    Some(cuts(&model, &shown, fields).into_iter().map(|c| p[c]).collect())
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
        collect(&tree.root, 0, &Want::Body(&want), &mut found);
        let top = pos.cell.is_empty().then_some(pos.para as usize);
        Self::build(found, page, para, top, false, |run, width, _| edges(run, width))
    }

    /// `page`에 그려진 머리말·꼬리말(`node`)의 `index`째 문단. 그려지지 않았거나 글자 자리를 맞추지 못하면 None.
    pub(super) fn read_margin(node: &RenderNode, page: u32, index: usize, para: &Paragraph) -> Option<Self> {
        Self::read_inside(node, page, &Want::Margin(index), para, false)
    }

    /// `page`에 그려진 머리말·꼬리말(`node`)의 `host`째 문단에 놓인 표의 칸 문단 `at`. 없거나 글자 자리를 맞추지 못하면 None.
    pub(super) fn read_margin_cell(node: &RenderNode, page: u32, host: u32, at: CellStep, para: &Paragraph) -> Option<Self> {
        Self::read_inside(node, page, &Want::MarginCell(host, at), para, false)
    }

    /// `page`의 각주 영역(`area`)에 그려진, 그 쪽 `note`째 각주의 `index`째 문단. 그려지지 않았거나 글자 자리를 맞추지 못하면 None.
    /// 번호 컨트롤이 없는 각주도 rhwp는 번호를 그린다: 첫 문단 맨 앞에 문단 글에 없는 런을 하나 붙인다.
    pub(super) fn read_note(area: &RenderNode, page: u32, note: usize, index: usize, para: &Paragraph) -> Option<Self> {
        let extra = index == 0 && !para.controls.iter().any(|c| matches!(c, Control::AutoNumber(_)));
        Self::read_inside(area, page, &Want::Note(note, index), para, extra)
    }

    /// 글상자 마디 `node`에 그려진 `pos` 문단(offset은 보지 않는다). 그려지지 않았거나 글자 자리를 맞추지 못하면 None.
    pub(super) fn read_box(node: &RenderNode, page: u32, pos: &TextPos, para: &Paragraph) -> Option<Self> {
        let want = TextPos { offset: 0, ..pos.clone() };
        Self::read_inside(node, page, &Want::Box(&want), para, false)
    }

    fn read_inside(node: &RenderNode, page: u32, want: &Want, para: &Paragraph, extra: bool) -> Option<Self> {
        let mut found = Found { runs: Vec::new(), objects: Vec::new(), areas: vec![node.bbox] };
        node.children.iter().for_each(|c| collect(c, 0, want, &mut found));
        let text: Vec<char> = para.text.chars().collect();
        let fields = fields_of(para, &text);
        Self::build(found, page, para, None, extra, |run, width, from| {
            let to = from + run.text.chars().count();
            let inside: Vec<usize> = fields.iter().filter(|f| (from..to).contains(f)).map(|f| f - from).collect();
            shown_edges(run, width, &inside)
        })
    }

    /// 표나 그림만 있고 글이 없는 머리말 문단. rhwp가 런을 만들지 않아 `read_margin`이 읽지 못한다. 글자처럼 놓인 첫 개체의 왼쪽
    /// 아래(여백 상자 아래 끝 `limit`을 넘는 개체면 그 끝)에 서고, 그런 개체가 없으면 `(x, y)`(여백 상자 왼쪽, 앞 문단 아래)에
    /// 선다. `size`는 글자 높이(px).
    pub(super) fn bare(node: &RenderNode, page: u32, index: usize, para: &Paragraph, (x, y, limit): (f64, f64, f64), size: f64) -> Self {
        let mut found = Found { runs: Vec::new(), objects: Vec::new(), areas: vec![node.bbox] };
        node.children.iter().for_each(|c| collect(c, 0, &Want::Margin(index), &mut found));
        let first = found.objects.iter().find_map(|(n, _)| {
            let (p, i) = control_of(n)?;
            let ours = p.is_none_or(|p| is_margin_para(p, index));
            let c = para.controls.get(i).filter(|c| ours && c.is_logical_inline() && same_kind(n, c));
            c.is_some().then_some(n.bbox)
        });
        let line = match first {
            Some(b) => Line { top: b.y, bottom: b.y + b.height.max(size), x0: b.x, x1: b.x + b.width, area: 0 },
            None => Line { top: y, bottom: y + size, x0: x, x1: x, area: 0 },
        };
        let blank = Glyph { index: 0, x0: line.x0, x1: line.x0, y: line.bottom.min(limit).max(line.top + size) - size, height: size, line: 0 };
        ParaGlyphs { page, glyphs: Vec::new(), blanks: vec![blank], lines: vec![line], objects: Vec::new(), areas: found.areas, in_cell: true }
    }

    /// 글이 그려지지 않은 문단의 글 자리 `offset`: 왼쪽 위가 `(x, y)`이고 높이가 `size`인 커서 하나.
    pub(super) fn point(area: &RenderNode, page: u32, offset: usize, (x, y): (f64, f64), size: f64) -> Self {
        let line = Line { top: y, bottom: y + size, x0: x, x1: x, area: 0 };
        let blank = Glyph { index: offset, x0: x, x1: x, y, height: size, line: 0 };
        ParaGlyphs { page, glyphs: Vec::new(), blanks: vec![blank], lines: vec![line], objects: Vec::new(), areas: vec![area.bbox], in_cell: true }
    }

    /// 미주의 첫 문단은 번호 `len`글자를 글에 섞어 그린다. 그 글로 읽은 자리를 문단 글의 자리로 옮긴다. 문단 글에서는 앞 `lead`글자가 번호에
    /// 자리를 내주고 그려지지 않는다. 번호의 글자는 버리되, 번호가 선 줄에 다른 글이 없으면 번호 바로 뒤에 커서가 선다.
    pub(super) fn after_prefix(mut self, len: usize, lead: usize) -> Self {
        let last = self.glyphs.iter().rfind(|g| g.index < len).copied();
        self.glyphs.retain(|g| g.index >= len);
        let places = self.glyphs.iter_mut().chain(&mut self.blanks).map(|g| &mut g.index);
        for at in places.chain(self.objects.iter_mut().map(|o| &mut o.index)) {
            *at = at.saturating_sub(len) + lead;
        }
        if let Some(g) = last.filter(|l| self.glyphs.iter().all(|g| g.line != l.line)) {
            self.blanks.push(Glyph { index: lead, x0: g.x1, ..g });
        }
        self
    }

    /// 모은 것을 글 자리에 맞춘다. `top`은 본문 최상위 문단 번호(칸과 머리말이면 None). `extra`면 자리 0의 첫 런은 문단 글에 없는
    /// 것이다. `edges`는 런·너비·런이 시작하는 글 자리로 런 안 글자 경계를 잰다.
    fn build(
        found: Found,
        page: u32,
        para: &Paragraph,
        top: Option<usize>,
        extra: bool,
        edges: impl Fn(&TextRunNode, f64, usize) -> Option<Vec<f64>>,
    ) -> Option<Self> {
        let text: Vec<char> = para.text.chars().collect();
        let mut out = ParaGlyphs {
            page,
            glyphs: Vec::new(),
            blanks: Vec::new(),
            lines: Vec::new(),
            objects: Vec::new(),
            areas: found.areas,
            in_cell: top.is_none(),
        };
        let has_overlap = para.controls.iter().any(|c| matches!(c, Control::CharOverlap(_)));
        let mut next = None;
        for (i, (node, run, area)) in found.runs.into_iter().enumerate() {
            if extra && i == 0 && run.char_start == Some(0) {
                next = Some(0);
                continue;
            }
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
            let above = out.lines.len();
            let line = out.line_for(b, area);
            // 줄 나눔 글자는 그려지지 않으므로, 그 뒤의 빈 줄은 줄 나눔 다음 자리다.
            let index = index + usize::from(chars.is_empty() && above > 0 && line >= above && text.get(index) == Some(&'\n'));
            if chars.is_empty() {
                out.blanks.push(Glyph { index, x0: b.x, x1: b.x, y, height, line });
            }
            let x = edges(run, b.width, index)?;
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
            if !ours || (top.is_some() && para_index != top) {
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
            out.objects.push(Object { index, control: i, bbox, line });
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
        Spot {
            rect: CaretRect { page: self.page, x: x as f32, y: g.y as f32, height: g.height as f32 },
            row: g.line,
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

    /// 줄에 놓인 개체 `control`의 바로 오른쪽에 선 커서와 그 개체의 가운데. 커서의 높이는 앞 글자(없으면 뒤 글자)를 따른다.
    pub(super) fn beside(&self, control: usize) -> Option<(Spot, f64)> {
        let o = self.objects.iter().find(|o| o.control == control)?;
        let line = o.line?;
        let on_line = |g: &&Glyph| g.line == line;
        let g = o.index.checked_sub(1).and_then(|i| self.glyph(i)).filter(on_line);
        let g = g.or_else(|| self.glyph(o.index).filter(on_line)).or_else(|| self.blanks.iter().find(on_line))?;
        Some((self.spot(o.bbox.x + o.bbox.width, g), o.bbox.x + o.bbox.width / 2.0))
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

    /// 글 자리 `offset` 바로 앞 글자의 오른쪽.
    pub(super) fn behind(&self, offset: u32) -> Option<Spot> {
        (offset as usize).checked_sub(1).and_then(|i| self.glyph(i)).map(|g| self.spot(g.x1, g))
    }

    /// 글 자리 `offset`의 커서와, 다른 쪽을 더 볼 필요가 없는지. 줄이 넘어가는 자리는 각주 없는 문단과 같이 앞줄 끝이다.
    pub(super) fn caret(&self, offset: u32) -> Option<(Spot, bool)> {
        let k = offset as usize;
        if let Some(spot) = self.behind(offset) {
            return Some((spot, true));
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
        self.hit_row(x, y, nearest)
    }

    /// 줄 `line`에서 `(x, y)`를 누른 글 자리와 그 줄. 개체 위는 개체 앞이다.
    pub(super) fn hit_row(&self, x: f64, y: f64, line: usize) -> Option<(u32, usize)> {
        if let Some(o) = self.objects.iter().find(|o| contains(&o.bbox, x, y)) {
            return Some((u32::try_from(o.index).ok()?, o.line.unwrap_or(line)));
        }
        Some((self.on_line(line, x)?, line))
    }

    /// 줄 `line`에서 `x`에 가장 가까운 글 자리.
    pub(super) fn on_line(&self, line: usize, x: f64) -> Option<u32> {
        let mut on_line = self.glyphs.iter().filter(|g| g.line == line);
        let index = match on_line.clone().find(|g| (g.x0 + g.x1) / 2.0 > x) {
            Some(g) => g.index,
            None => match on_line.next_back() {
                Some(g) => g.index + 1,
                None => self.blanks.iter().find(|b| b.line == line)?.index,
            },
        };
        u32::try_from(index).ok()
    }

    /// 줄마다 (왼쪽, 위, 오른쪽, 아래).
    pub(super) fn rows(&self) -> impl Iterator<Item = (f64, f64, f64, f64)> + '_ {
        self.lines.iter().map(|l| (l.x0, l.top, l.x1, l.bottom))
    }

    /// 줄 `line`이 놓인 단이나 칸.
    pub(super) fn area_of(&self, line: usize) -> usize {
        self.lines[line].area
    }

    /// 줄 `line`의 첫 글자 앞과 마지막 글자 뒤의 글 자리. 글이 없는 줄이면 그 빈 자리.
    pub(super) fn row_ends(&self, line: usize) -> Option<(u32, u32)> {
        let mut on_line = self.glyphs.iter().filter(|g| g.line == line);
        let (a, b) = match (on_line.clone().next(), on_line.next_back()) {
            (Some(a), Some(b)) => (a.index, b.index + 1),
            _ => self.blanks.iter().find(|b| b.line == line).map(|b| (b.index, b.index))?,
        };
        Some((u32::try_from(a).ok()?, u32::try_from(b).ok()?))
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

#[cfg(test)]
mod tests {
    use super::cuts;

    fn at(model: &str, shown: &str, fields: &[usize]) -> Vec<usize> {
        let v = |s: &str| s.chars().collect::<Vec<_>>();
        cuts(&v(model), &v(shown), fields)
    }

    #[test]
    fn a_field_takes_all_the_characters_it_shows() {
        // 필드 하나: 앞뒤 글은 한 글자씩.
        assert_eq!(at("-   -", "- 12 -", &[2]), [0, 1, 2, 4, 5, 6]);
        assert_eq!(at("\u{15}", "12", &[0]), [0, 2]);
        // 둘: 사이 글로 가른다.
        assert_eq!(at("-   /   -", "- 3 / 128 -", &[2, 6]), [0, 1, 2, 3, 4, 5, 6, 9, 10, 11]);
        // 값이 뒤 글과 같은 글자로 끝나도 마지막 필드는 뒤에서부터 센다.
        assert_eq!(at("쪽 1", "쪽111", &[1]), [0, 1, 3, 4]);
    }

    #[test]
    fn a_text_that_does_not_fit_still_never_goes_back() {
        for (model, shown, fields) in [("가나", "다라마", vec![0]), ("가나다", "가", vec![1]), ("가", "", vec![0]), ("  ", "12", vec![0, 1])] {
            let c = at(model, shown, &fields);
            assert_eq!((c.len(), c[0], *c.last().unwrap()), (model.chars().count() + 1, 0, shown.chars().count()), "{model} {shown}");
            assert!(c.windows(2).all(|w| w[0] <= w[1]), "{model} {shown}: {c:?}");
        }
    }
}
