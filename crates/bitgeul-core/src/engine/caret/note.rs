//! 각주의 커서·누르기·선택·이동(두 번째 바퀴 N6 ①, docs/dev/M5-글자리-넓히기.md 5절).
//!
//! 각주 하나는 한 번만 그려진다. 다만 길면 다음 단이나 쪽으로 이어지므로 조각(`View`) 여럿을 차례로 잇는다. 어느 조각이 이
//! 각주인지는 rhwp 쪽 나눔의 각주 목록(`get_page_footnote_info_native`)으로 안다. 그 목록의 순번이 그림 나무의 런에도 적혀 있다.
//! `hit_test_footnote_native`의 `footnoteIndex`는 누른 자리와 상관없이 그 영역의 마지막 각주라 쓰지 않는다.
//!
//! 첫 문단의 번호 앞(`zone::floor`)에는 커서가 서지 않는다. 그 앞의 자리를 물으면 번호 바로 뒤로 옮겨 답한다.

use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::render_tree::{PageRenderTree, RenderNode, RenderNodeType};
use rhwp::DocumentCore;
use serde::Deserialize;

use super::glyphs::{self, ParaGlyphs, Spot};
use super::zone::{gaps, nearer, whole, View};
use super::{char_len, cmp_pos, container, container_end, leaf, with_leaf};
use crate::engine::edit;
use crate::engine::error::EngineError;
use crate::engine::place::page_range;
use crate::engine::zone::{self, Zone};
use crate::engine::DocEngine;
use crate::protocol::{Caret, CaretRect, CaretZone, CellStep, Motion, Moved, SelRect, TextPos};

/// 각주가 달린 문단의 쪽에서 이만큼 뒤까지 찾는다(자리가 모자라면 rhwp가 각주를 다음 쪽으로 넘긴다).
const LATER_PAGES: u32 = 3;

/// 본문 문단이나 본문 최상위 표의 칸 문단에 달린 각주 하나.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Note {
    section: u32,
    para: u32,
    /// 표 칸에 달렸으면 그 칸 문단.
    cell: Option<CellStep>,
    control: u32,
}

/// 그림 나무의 각주 영역(단마다 하나).
fn areas(tree: &PageRenderTree) -> impl Iterator<Item = &RenderNode> {
    tree.root.children.iter().filter(|n| matches!(n.node_type, RenderNodeType::FootnoteArea))
}

/// 각주 영역에 그려진 것들: 그 쪽 각주의 순번(차례대로, 하나씩).
fn indices(area: &RenderNode) -> Vec<usize> {
    fn walk(n: &RenderNode, out: &mut Vec<usize>) {
        if let RenderNodeType::TextRun(run) = &n.node_type {
            if let Some(i) = glyphs::note_of(run).filter(|i| !out.contains(i)) {
                out.push(i);
            }
        }
        n.children.iter().for_each(|c| walk(c, out));
    }
    let mut out = Vec::new();
    walk(area, &mut out);
    out
}

/// 그 쪽 `index`째 각주의 런 가운데 가장 가까운 것까지의 거리(`gaps`).
fn run_gap(n: &RenderNode, index: usize, x: f64, y: f64) -> Option<[f64; 3]> {
    let own = match &n.node_type {
        RenderNodeType::TextRun(run) if glyphs::note_of(run) == Some(index) => {
            let b = &n.bbox;
            Some(gaps((x, y), (b.x, b.y, b.x + b.width, b.y + b.height)))
        }
        _ => None,
    };
    own.into_iter().chain(n.children.iter().filter_map(|c| run_gap(c, index, x, y))).min_by(nearer)
}

/// 그 쪽 `index`째 각주의 번호가 끝나는 곳: 번호 런의 오른쪽 위와 글자 높이. 글이 비어 번호만 따로 그린 각주에 쓴다.
fn number_end(n: &RenderNode, index: usize) -> Option<(f64, f64, f64)> {
    if let RenderNodeType::TextRun(run) = &n.node_type {
        if run.char_start.is_none() && glyphs::note_of(run) == Some(index) {
            let size = run.style.font_size;
            return Some((n.bbox.x + n.bbox.width, n.bbox.y + run.baseline - size * 0.8, size));
        }
    }
    n.children.iter().find_map(|c| number_end(c, index))
}

impl Note {
    /// `pos`가 글을 고칠 수 있는 각주의 자리면 그 각주.
    pub(super) fn of(core: &DocumentCore, pos: &TextPos) -> Option<Note> {
        let is = zone::zone_of(core, pos).is_ok_and(Zone::is_footnote);
        let (note, host) = pos.cell.split_last().filter(|_| is)?;
        Some(Note { section: pos.section, para: pos.para, cell: host.first().copied(), control: note.control })
    }

    /// 번호가 달린 문단의 처음.
    fn host(&self) -> TextPos {
        TextPos { section: self.section, para: self.para, offset: 0, cell: self.cell.into_iter().collect() }
    }

    /// 안쪽 문단 0의 처음(번호 바로 뒤).
    fn start(&self, core: &DocumentCore) -> TextPos {
        let mut pos = self.host();
        pos.cell.push(CellStep { control: self.control, cell: 0, para: 0 });
        after_number(core, &pos)
    }

    /// 그 쪽 `index`째 각주. 없거나 글을 고칠 수 없는 각주(글상자, 표 안 표의 칸, 다단 구역의 칸)면 None.
    fn on_page(core: &DocumentCore, page: u32, index: usize) -> Option<Note> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Info {
            section_idx: u32,
            para_idx: u32,
            note_path: Vec<Step>,
            note_control_idx: u32,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Step {
            control_index: u32,
            cell_index: u32,
            cell_para_index: u32,
        }
        let i: Info = serde_json::from_str(&core.get_page_footnote_info_native(page, index).ok()?).ok()?;
        let mut path: Vec<_> =
            i.note_path.iter().map(|s| CellStep { control: s.control_index, cell: s.cell_index, para: s.cell_para_index }).collect();
        path.push(CellStep { control: i.note_control_idx, cell: 0, para: 0 });
        Note::of(core, &TextPos { section: i.section_idx, para: i.para_idx, offset: 0, cell: path })
    }

    /// 이 각주가 `page`에서 몇째인가(단을 넘어 이어지면 여럿).
    fn indices_on(&self, core: &DocumentCore, page: u32) -> Vec<usize> {
        // 없는 순번을 물으면 오류다.
        (0..).take_while(|&i| core.get_page_footnote_info_native(page, i).is_ok()).filter(|&i| Self::on_page(core, page, i) == Some(*self)).collect()
    }

    /// 이 각주가 그려진 (쪽, 그 쪽의 순번)들. 차례대로.
    fn pages(&self, core: &DocumentCore) -> Vec<(u32, usize)> {
        let count = core.page_count();
        let (first, last) = page_range(core, self.section, self.para);
        let on = |page: u32| self.indices_on(core, page);
        // 문단이 여러 쪽에 걸치면 각주는 `first`보다 앞 쪽에 있을 수 있다.
        let ahead = (first..count.min(last.saturating_add(LATER_PAGES + 1))).chain((0..first).rev().take(LATER_PAGES as usize));
        let Some(at) = ahead.into_iter().find(|&p| !on(p).is_empty()) else { return Vec::new() };
        let from = (0..at).rev().take_while(|&p| !on(p).is_empty()).last().unwrap_or(at);
        (from..count).map(|p| (p, on(p))).take_while(|(_, i)| !i.is_empty()).flat_map(|(p, i)| i.into_iter().map(move |i| (p, i))).collect()
    }
}

/// 번호 앞의 자리면 번호 바로 뒤.
pub(super) fn after_number(core: &DocumentCore, pos: &TextPos) -> TextPos {
    TextPos { offset: pos.offset.max(zone::floor(core, pos)), ..pos.clone() }
}

/// 본문이나 표 칸에서 각주 번호가 달린 글 자리. `pos`가 각주 자리가 아니면 None.
pub(super) fn mark(core: &DocumentCore, pos: &TextPos) -> Option<TextPos> {
    let n = Note::of(core, pos)?;
    let start = n.host();
    let host = container(core, &start).ok()?.get(leaf(&start) as usize)?;
    let at = *edit::positions_of(host).get(n.control as usize)? as u32;
    Some(TextPos { offset: at.min(char_len(&host.text)), ..start })
}

/// `area`에 그려진, 그 쪽 `index`째 각주의 조각. `floor`는 첫 문단에서 번호가 끝나는 글자.
fn read(area: &RenderNode, page: u32, index: usize, paras: &[Paragraph], floor: u32) -> View {
    let read = |(i, p): (usize, &Paragraph)| {
        ParaGlyphs::read_note(area, page, index, i, p).or_else(|| {
            let (x, y, size) = number_end(area, index).filter(|_| i == 0 && char_len(&p.text) == floor)?;
            Some(ParaGlyphs::point(area, page, floor as usize, (x, y), size))
        })
    };
    View { paras: paras.iter().enumerate().map(read).collect() }
}

impl DocEngine {
    /// 각주의 조각들(차례대로).
    fn note_views(&self, n: &Note) -> Vec<View> {
        let start = n.start(&self.core);
        let Ok(paras) = container(&self.core, &start) else { return Vec::new() };
        let mut out = Vec::new();
        let mut tree: Option<(u32, PageRenderTree)> = None;
        for (page, index) in n.pages(&self.core) {
            if tree.as_ref().is_none_or(|t| t.0 != page) {
                tree = self.core.build_page_render_tree(page).ok().map(|t| (page, t));
            }
            let Some((_, tree)) = &tree else { continue };
            if let Some(area) = areas(tree).find(|a| indices(a).contains(&index)) {
                out.push(read(area, page, index, paras, start.offset));
            }
        }
        out
    }

    /// `at`의 커서가 선 조각과 자리. 조각이 바뀌는 자리는 앞 조각의 끝이다.
    fn note_spot(views: &[View], at: &TextPos) -> Option<(usize, Spot)> {
        let mut spare = None;
        for (i, v) in views.iter().enumerate() {
            match v.para(leaf(at)).and_then(|g| g.caret(at.offset)) {
                Some((spot, true)) => return Some((i, spot)),
                Some((spot, false)) => spare = spare.or(Some((i, spot))),
                None => {}
            }
        }
        spare
    }

    /// 각주 자리의 커서 네모.
    pub(super) fn note_rect(&self, n: &Note, pos: &TextPos) -> Option<CaretRect> {
        Self::note_spot(&self.note_views(n), &after_number(&self.core, pos)).map(|(_, s)| s.rect)
    }

    /// `[a, b)`(순서는 상관없다) 글자의 네모. 둘 다 `n` 안의 번호 뒤 자리다.
    pub(super) fn note_boxes(&self, n: &Note, a: &TextPos, b: &TextPos) -> Vec<SelRect> {
        let (start, end) = if cmp_pos(a, b).is_le() { (a, b) } else { (b, a) };
        if start == end {
            return Vec::new();
        }
        let views = self.note_views(n);
        let mut out = Vec::new();
        for p in leaf(start)..=leaf(end) {
            let from = if p == leaf(start) { start.offset } else { 0 };
            let to = if p == leaf(end) { end.offset } else { u32::MAX };
            out.extend(views.iter().filter_map(|v| v.para(p)).flat_map(|g| g.boxes(from, to)));
        }
        out
    }

    /// 각주 안의 이동. 모든 이동이 그 각주 안에서 멈추고, 위로는 번호 바로 뒤까지만 간다. `preferred_x`는 위아래만 쓰고 돌려준다.
    pub(super) fn note_move(&self, n: &Note, pos: &TextPos, motion: Motion, preferred_x: Option<f32>) -> Result<Moved, EngineError> {
        let pos = &after_number(&self.core, pos);
        let len = char_len(super::para_text(&self.core, pos)?);
        // 쪽마다 그림 나무를 지으므로 한 번만 읽는다.
        let views = self.note_views(n);
        let spot = Self::note_spot(&views, pos);
        let mut keep_x = None;
        let to = match motion {
            Motion::Left => self.step_left(pos)?,
            Motion::Right => self.step_right(pos)?,
            Motion::WordLeft => self.word_left(pos)?,
            Motion::WordRight => self.word_right(pos)?,
            Motion::DocStart => n.start(&self.core),
            Motion::DocEnd => container_end(&self.core, pos)?,
            Motion::LineStart | Motion::LineEnd => {
                let edge = spot.and_then(|(v, s)| views[v].para(leaf(pos))?.row_ends(s.row));
                let (a, b) = edge.unwrap_or((0, len));
                with_leaf(pos, leaf(pos), if matches!(motion, Motion::LineEnd) { b } else { a })
            }
            Motion::Up | Motion::Down => {
                keep_x = preferred_x.filter(|x| x.is_finite()).map(|x| x.max(0.0)).or(spot.as_ref().map(|(_, s)| s.rect.x));
                let down = matches!(motion, Motion::Down);
                let next = spot.zip(keep_x).and_then(|((v, s), x)| self.next_row(&views, pos, (v, s.row), down, f64::from(x)));
                next.unwrap_or_else(|| pos.clone())
            }
        };
        let to = after_number(&self.core, &to);
        let rect = Self::note_spot(&views, &to).map(|(_, s)| s.rect);
        Ok(Moved { pos: to, rect, preferred_x: keep_x, zone: Some(CaretZone::Footnote), after: None })
    }

    /// 쪽 좌표가 각주 영역 밖이면 None, 안이면 그 각주의 글 자리(없으면 `Some(None)`).
    pub(super) fn note_hit(&self, page: u32, x: f64, y: f64) -> Option<Option<Caret>> {
        // 그림 나무를 짓기 전에 각주가 없는 쪽을 거른다.
        if !self.core.page_has_footnote_footholds_native(page) {
            return None;
        }
        let tree = self.core.build_page_render_tree(page).ok()?;
        // 커서 네모는 f32라 영역의 왼쪽 끝에서 조금 벗어날 수 있다.
        let within = |v: f64, a: f64, len: f64| (a - 0.5..=a + len + 0.5).contains(&v);
        let area = areas(&tree).find(|a| within(x, a.bbox.x, a.bbox.width) && within(y, a.bbox.y, a.bbox.height))?;
        Some(self.note_in(area, page, x, y))
    }

    /// 각주 영역 안의 `(x, y)`에 가장 가까운 글 자리. 그것이 고칠 수 없는 각주(`on_page`)이거나 rhwp의 누르기가 다른 각주를 말하면
    /// None이다(다른 각주를 고치느니 누름을 못 알아듣는다).
    fn note_in(&self, area: &RenderNode, page: u32, x: f64, y: f64) -> Option<Caret> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Hit {
            footnote_index: usize,
        }
        // 우리가 고칠 수 없는 각주도 함께 견준다. 가장 가까운 것이 그것이면 옆 각주로 튀지 않는다.
        let far = |index: usize| Some((index, run_gap(area, index, x, y)?));
        let (index, _) = indices(area).into_iter().filter_map(far).min_by(|a, b| nearer(&a.1, &b.1))?;
        let start = Note::on_page(&self.core, page, index)?.start(&self.core);
        let view = read(area, page, index, container(&self.core, &start).ok()?, start.offset);
        let (p, offset, row) = view.hit(x, y)?;
        let text = &container(&self.core, &start).ok()?.get(p as usize)?.text;
        let pos = after_number(&self.core, &with_leaf(&start, p, whole(text, offset)));
        let rect = view.para(p)?.caret_on(pos.offset, row)?.rect;
        let (cx, cy) = (f64::from(rect.x), f64::from(rect.y + rect.height / 2.0));
        let said: Hit = serde_json::from_str(&self.core.hit_test_in_footnote_native(page, cx, cy).ok()?).ok()?;
        (said.footnote_index == index).then_some(Caret { pos, rect: Some(rect), zone: Some(CaretZone::Footnote), after: None })
    }
}
