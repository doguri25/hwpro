//! 커서·선택·이동·글 꺼내기(T4).
//!
//! 이 파일의 `impl DocEngine` 메서드는 `DocEngine`의 공개 API다(시그니처는 계획서 그대로).
//! 질의는 조합 중 임시 글이 있는 지금 문서를 본다. 위치 검사·컨테이너 비교는 `edit.rs`도 쓴다.
//!
//! rhwp 타입 있는 위치 함수(`native_*`)를 먼저 쓰고, 그 문단에 글자처럼 취급하는 개체(각주 등)가 있어
//! `Unsupported`가 나면 그려질 쪽의 글자 네모에서 직접 잰다(`glyphs`). 그것도 못 하면(세로쓰기 등) 지원 검사가 없는
//! 옛 JSON 함수로 물러선다. 좌표는 모두 쪽 px@96dpi, offset은 컨트롤을 뺀 `para.text`의 유니코드 스칼라 순번이다
//! (rhwp 위치 함수도 같은 단위. 옛 JSON 함수는 개체도 한 칸으로 세어 다르다).
//! 글쇠마다 불리므로 문서 전체를 훑지 않는다(물러선 선택 사각형만 4,096자까지 잰다).

mod boxed;
mod cell;
mod endnote;
mod glyphs;
mod linked;

pub(super) use linked::address;
mod mark;
mod note;
mod word;
mod zone;

pub(super) use endnote::drawn_in;
pub(super) use glyphs::{edges, host_of, picture_of, table_of};

use std::cmp::Ordering;
use std::collections::HashMap;

use rhwp::document_core::native_interaction::{
    NativeCaretRect, NativeCellPathEntry, NativeInteractionError, NativeTextPosition,
    NativeTextSelection, NativeVerticalDirection, NativeVerticalMove,
};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::render_tree::PageRenderTree;
use rhwp::DocumentCore;
use serde::Deserialize;
use unicode_segmentation::UnicodeSegmentation;

use self::endnote::Endnote;
use self::glyphs::ParaGlyphs;
use self::note::Note;
use super::edit::{positions_of, split_slot, EndKeep};
use super::error::EngineError;
use super::memo_make::same_para;
use super::place::{may_be_on, page_range};
use self::zone::Margin;
pub(crate) use self::zone::{Pages, Trees};
use super::{note_make, slot};
use super::slot_mark::{self, Under};
use super::zone::{caret_zone, paragraphs};
use super::DocEngine;
use crate::protocol::{
    Caret, CaretAt, CaretRect, CaretZone, CellStep, ErrorCode, Motion, Moved, SelRect, Selection, TextPos,
};
use crate::redraw;

/// 물러선 선택 사각형 계산이 보는 최대 글자 수.
pub const SELECTION_FALLBACK_MAX: u32 = 4096;

/// 두 위치가 같은 컨테이너(본문 구역 하나, 또는 칸 하나)에 있는가.
/// 칸이면 최상위 문단과 칸 길이 마지막 `para`만 빼고 모두 같아야 한다.
pub(crate) fn same_container(a: &TextPos, b: &TextPos) -> bool {
    if a.section != b.section || a.cell.len() != b.cell.len() {
        return false;
    }
    let Some((a_last, a_outer)) = a.cell.split_last() else {
        return true; // 둘 다 본문, 같은 구역
    };
    let (b_last, b_outer) = b.cell.split_last().expect("길이가 같다");
    a.para == b.para
        && a_outer == b_outer
        && a_last.control == b_last.control
        && a_last.cell == b_last.cell
}

/// 같은 컨테이너 안 문서 순서. 다른 컨테이너면 뜻이 없다(구역·문단 순으로 비교만 한다).
pub(crate) fn cmp_pos(a: &TextPos, b: &TextPos) -> Ordering {
    let para = |p: &TextPos| p.cell.last().map_or(p.para, |s| s.para);
    (a.section, para(a), a.offset).cmp(&(b.section, para(b), b.offset))
}


// ---- 컨테이너 ----

/// 가장 안쪽 문단 번호(본문이면 최상위 문단, 칸이면 마지막 `CellStep.para`).
fn leaf(p: &TextPos) -> u32 {
    p.cell.last().map_or(p.para, |s| s.para)
}

/// 같은 컨테이너의 다른 문단·offset.
fn with_leaf(p: &TextPos, para: u32, offset: u32) -> TextPos {
    let mut out = p.clone();
    match out.cell.last_mut() {
        Some(step) => step.para = para,
        None => out.para = para,
    }
    out.offset = offset;
    out
}

/// `pos`의 컨테이너 문단들(본문 구역, 칸, 또는 머리말·꼬리말·각주·미주 하나). 없는 자리면 `BAD_POSITION`.
fn container<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<&'a [Paragraph], EngineError> {
    // 칸의 미주, 각주·미주 안의 표, 머리말 안 표의 칸보다 깊은 곳에는 커서가 없다.
    paragraphs(core, pos).map_err(|_| EngineError::bad_position())
}

/// `pos`가 가리키는 문단 글. offset이 길이를 넘으면 `BAD_POSITION`.
fn para_text<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<&'a str, EngineError> {
    let para = container(core, pos)?.get(leaf(pos) as usize).ok_or_else(EngineError::bad_position)?;
    if pos.offset as usize > para.text.chars().count() {
        return Err(EngineError::bad_position());
    }
    Ok(&para.text)
}

/// 글 자리로 쓸 수 있는가(커서가 갈 수 있는 자리).
pub(super) fn has_text_at(core: &DocumentCore, pos: &TextPos) -> bool {
    para_text(core, pos).is_ok()
}

/// 글자와 함께 한 칸을 차지하는 개체(각주, 글자처럼 놓인 그림·표)가 든 문단인가.
fn has_inline(p: &Paragraph) -> bool {
    p.controls.iter().any(Control::is_logical_inline)
}

fn char_len(s: &str) -> u32 {
    s.chars().count() as u32
}

/// 컨테이너의 끝(마지막 문단 끝).
fn container_end(core: &DocumentCore, pos: &TextPos) -> Result<TextPos, EngineError> {
    let paras = container(core, pos)?;
    let last = paras.len().checked_sub(1).ok_or_else(EngineError::bad_position)?;
    Ok(with_leaf(pos, last as u32, char_len(&paras[last].text)))
}

/// `pos`의 `depth`째 걸음이 가리키는 컨트롤이 붙은 글 자리(0이면 본문). 없는 컨트롤이면 None.
fn attached_at(core: &DocumentCore, pos: &TextPos, depth: usize) -> Option<TextPos> {
    let step = pos.cell.get(depth)?;
    let host = TextPos { offset: 0, cell: pos.cell[..depth].to_vec(), ..*pos };
    let para = container(core, &host).ok()?.get(leaf(&host) as usize)?;
    let at = *positions_of(para).get(step.control as usize)? as u32;
    Some(TextPos { offset: at.min(char_len(&para.text)), ..host })
}

/// 문서 순서 열쇠. 같은 최상위 문단 안에서는 본문 위치가 그 문단의 칸 글보다 앞이다.
fn doc_key(p: &TextPos) -> Vec<u32> {
    let mut key = vec![p.section, p.para];
    for s in &p.cell {
        key.extend([1, s.control, s.cell, s.para]);
    }
    key.extend([0, p.offset]);
    key
}

/// `focus`의 컨테이너가 `anchor` 컨테이너의 안쪽(어떤 문단 P에 든 표의 칸, 그 칸 안의 표 …)이면
/// anchor 컨테이너에서의 그 문단 P.
fn inner_host_para(anchor: &TextPos, focus: &TextPos) -> Option<u32> {
    let k = anchor.cell.len();
    if focus.section != anchor.section || focus.cell.len() <= k {
        return None;
    }
    let Some((a_last, a_outer)) = anchor.cell.split_last() else {
        return Some(focus.para); // anchor 본문: 같은 구역의 칸이면 모두 안쪽
    };
    let f_last = &focus.cell[k - 1];
    let inside = focus.para == anchor.para
        && focus.cell[..k - 1] == *a_outer
        && f_last.control == a_last.control
        && f_last.cell == a_last.cell;
    inside.then_some(f_last.para)
}

/// `focus`를 `anchor`의 컨테이너 안으로 자른다. 같은 컨테이너면 그대로(범위 검사만).
/// focus가 anchor 컨테이너 안쪽(문단 P에 든 표의 칸 …)이면 문단 P로 내린다: anchor가 (P, 0)보다
/// 앞이거나 같으면 (P, 0), 뒤면 (P, 길이). 본문 문단의 각주·미주면 그 번호가, 글상자면 그 도형이 달린 글 자리로 내린다(화면이 각주와
/// 글상자에서 본문으로 나올 자리를 이것으로 안다). 그 밖(바깥·옆 컨테이너)은 문서 순서로 focus가 뒤면
/// 컨테이너 끝, 앞이면 컨테이너 처음. `anchor`가 머리말·꼬리말이면 같은 머리말 안(글과 표 칸 사이)에서만 그렇게 자르고, 그 밖과
/// 각주·미주·글상자는 자르지 않는다: 다른 컨테이너면 `BAD_POSITION`.
pub(crate) fn clamp_to_container(
    core: &DocumentCore,
    anchor: &TextPos,
    focus: &TextPos,
) -> Result<TextPos, EngineError> {
    para_text(core, anchor)?;
    if same_container(anchor, focus) {
        para_text(core, focus)?;
        return Ok(focus.clone());
    }
    if let Some(zone) = caret_zone(core, anchor) {
        // 표 칸의 글상자면 그 도형까지의 길이 같아야 한다.
        let steps = crate::engine::zone::box_steps(core, anchor).unwrap_or(1);
        let list = |p: &TextPos| p.cell.get(..steps).and_then(<[_]>::split_last).map(|(s, outer)| (p.section, p.para, outer.to_vec(), s.control));
        if matches!(zone, CaretZone::Footnote | CaretZone::Endnote) || list(anchor) != list(focus) {
            return Err(EngineError::bad_position());
        }
        para_text(core, focus)?;
    }
    let mark = note::mark(core, focus).or_else(|| boxed::mark(core, focus));
    if let Some(mark) = mark.filter(|m| same_container(m, anchor)) {
        return Ok(mark);
    }
    if let Some(p) = inner_host_para(anchor, focus) {
        let start = with_leaf(anchor, p, 0);
        if cmp_pos(anchor, &start).is_le() {
            para_text(core, &start)?;
            return Ok(start);
        }
        let len = char_len(para_text(core, &start)?);
        return Ok(with_leaf(anchor, p, len));
    }
    if doc_key(focus) > doc_key(anchor) {
        container_end(core, anchor)
    } else {
        Ok(with_leaf(anchor, 0, 0))
    }
}

// ---- 글자 묶음 ----

/// `offset` 뒤 첫 글자 묶음 경계(스칼라 순번). 없으면 None.
fn next_boundary(text: &str, offset: u32) -> Option<u32> {
    let mut at = 0u32;
    for g in text.graphemes(true) {
        at += char_len(g);
        if at > offset {
            return Some(at);
        }
    }
    None
}

/// `offset` 앞 마지막 글자 묶음 경계. `offset`이 0이면 None.
fn prev_boundary(text: &str, offset: u32) -> Option<u32> {
    if offset == 0 {
        return None;
    }
    let mut at = 0u32;
    let mut prev = 0u32;
    for g in text.graphemes(true) {
        if at >= offset {
            break;
        }
        prev = at;
        at += char_len(g);
    }
    Some(prev)
}

// ---- rhwp 형 바꾸기 ----

fn to_native(p: &TextPos) -> NativeTextPosition {
    NativeTextPosition {
        section: p.section,
        paragraph: p.para,
        scalar_offset: p.offset,
        cell_path: p
            .cell
            .iter()
            .map(|s| NativeCellPathEntry { control: s.control, cell: s.cell, paragraph: s.para })
            .collect(),
    }
}

fn from_native(n: NativeTextPosition) -> TextPos {
    TextPos {
        section: n.section,
        para: n.paragraph,
        offset: n.scalar_offset,
        cell: n
            .cell_path
            .into_iter()
            .map(|e| CellStep { control: e.control, cell: e.cell, para: e.paragraph })
            .collect(),
    }
}

/// 커서 사각형과 (칸이면) 칸 경계 `(x, y, w, h)`, (글자 네모에서 쟀으면) 줄의 위·아래.
#[derive(Debug, Clone, Copy)]
struct Geo {
    rect: CaretRect,
    cell_bounds: Option<(f32, f32, f32, f32)>,
    line: Option<(f32, f32)>,
}

fn geo_from_native(r: &NativeCaretRect) -> Geo {
    Geo {
        rect: CaretRect { page: r.page, x: r.x as f32, y: r.y as f32, height: r.height as f32 },
        cell_bounds: r
            .cell_bounds
            .map(|b| (b.x as f32, b.y as f32, b.width as f32, b.height as f32)),
        line: None,
    }
}

/// 위치가 문서에 맞지 않는다는 rhwp 오류인가(물러서지 않고 `BAD_POSITION`으로 답한다).
fn is_bad_input(e: &NativeInteractionError) -> bool {
    matches!(e, NativeInteractionError::InvalidPosition(_) | NativeInteractionError::InvalidInput(_))
}

// 물러설 때 읽는 rhwp JSON(`get_cursor_rect_*`, `hit_test_native`, 영역 판정).

#[derive(Deserialize)]
struct RawBounds {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCaret {
    page_index: u32,
    x: f64,
    y: f64,
    height: f64,
    cell_bounds: Option<RawBounds>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPathEntry {
    control_index: u32,
    cell_index: u32,
    cell_para_index: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawHit {
    section_index: u32,
    paragraph_index: u32,
    char_offset: u32,
    parent_para_index: Option<u32>,
    control_index: Option<u32>,
    cell_index: Option<u32>,
    cell_para_index: Option<u32>,
    cell_path: Option<Vec<RawPathEntry>>,
    #[serde(default)]
    is_text_box: bool,
    inner_control_idx: Option<u32>,
    cursor_rect: Option<RawCaret>,
}

#[derive(Deserialize)]
struct RawAreaHit {
    #[serde(default)]
    hit: bool,
}

/// 영역 판정 JSON이 `"hit":true`인가. 읽지 못하면 false.
fn area_hit(json: Result<String, rhwp::HwpError>) -> bool {
    json.ok()
        .and_then(|j| serde_json::from_str::<RawAreaHit>(&j).ok())
        .is_some_and(|a| a.hit)
}

impl RawCaret {
    fn geo(&self, page_count: u32) -> Option<Geo> {
        let ok = [self.x, self.y, self.height].iter().all(|v| v.is_finite())
            && self.height > 0.0
            && self.page_index < page_count;
        ok.then(|| Geo {
            rect: CaretRect {
                page: self.page_index,
                x: self.x as f32,
                y: self.y as f32,
                height: self.height as f32,
            },
            cell_bounds: self.cell_bounds.as_ref().map(|b| (b.x as f32, b.y as f32, b.w as f32, b.h as f32)),
            line: None,
        })
    }
}

impl RawHit {
    /// 글상자·안쪽 컨트롤이면 None. 칸 정보가 모자라면 None.
    fn position(self) -> Option<TextPos> {
        if self.is_text_box || self.inner_control_idx.is_some() {
            return None;
        }
        let cell = match (self.cell_path, self.parent_para_index) {
            (Some(path), _) if !path.is_empty() => path
                .into_iter()
                .map(|e| CellStep { control: e.control_index, cell: e.cell_index, para: e.cell_para_index })
                .collect(),
            (_, Some(_)) => vec![CellStep {
                control: self.control_index?,
                cell: self.cell_index?,
                para: self.cell_para_index?,
            }],
            _ => Vec::new(),
        };
        Some(TextPos {
            section: self.section_index,
            para: self.parent_para_index.unwrap_or(self.paragraph_index),
            offset: self.char_offset,
            cell,
        })
    }
}

/// 글 자리 `offset`에 빈 틀이 있는가.
fn on_empty_slot(para: &Paragraph, offset: u32) -> bool {
    let at = offset as usize;
    para.field_ranges.iter().any(|r| (r.start_char_idx, r.end_char_idx) == (at, at))
}

/// 문단의 줄이 `offset` 앞에서 저절로 접혔는가(줄바꿈 글자 뒤는 아니다).
fn folds_at(para: &Paragraph, offset: u32) -> bool {
    let at = offset as usize;
    let Some((before, here)) = at.checked_sub(1).and_then(|b| Some((*para.char_offsets.get(b)?, *para.char_offsets.get(at)?))) else {
        return false;
    };
    para.line_segs.iter().any(|l| before < l.text_start && l.text_start <= here) && para.text.chars().nth(at - 1) != Some('\n')
}

/// 두 커서가 한 줄에 있는가. 줄 간격이 좁아 네모가 조금 겹쳐도 다른 줄은 가른다.
fn same_line(a: &CaretRect, b: &CaretRect) -> bool {
    a.page == b.page && (a.y - b.y).abs() < a.height.min(b.height) / 2.0
}

/// 같은 자리에 선 두 커서가 한곳에 그려졌는가.
fn same_spot(a: &CaretRect, b: &CaretRect) -> bool {
    a.page == b.page && (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0
}

/// 위아래 이동의 답: 자리, 기억할 가로 자리, 그 줄에서 본 커서.
type Step = (TextPos, Option<f32>, Option<CaretRect>);

/// 물러선 위아래 이동이 한 쪽 안에서 히트 시험해 보는 최대 횟수.
const VERTICAL_PROBES: u32 = 6;

impl DocEngine {
    /// 쪽 좌표(px@96dpi)를 글 위치로. 각주 영역이면 그 각주의 자리, 본문에 붙은 글상자면 그 안의 자리, 미주면 그 미주의 자리다(`note_hit`,
    /// `box_hit`, `endnote_hit`). 머리말·꼬리말·그 밖의 글상자·빈 곳이면 `None`. 없는 쪽이면 `PAGE_OUT_OF_RANGE`. 답은 늘 머리말·꼬리말이
    /// 아니므로 자리가 있으면 거기에 들어온 쪽을 잊는다.
    pub fn hit(&mut self, page: u32, x: f32, y: f32) -> Result<Option<Caret>, EngineError> {
        let (px, py) = (f64::from(x), f64::from(y));
        // 각주가 있는 쪽은 누를 때마다 나무를 새로 짓는다.
        let notes = self.core.page_has_footnote_footholds_native(page);
        if notes {
            self.settle();
        }
        // 누른 자리에서 새로 친다. 앞서 덮어쓰던 글의 자리는 잊는다(`seam.rs`).
        self.journal.forget_seam();
        let apart = self.note_hit(page, px, py).or_else(|| self.box_hit(page, px, py)).or_else(|| self.endnote_hit(page, px, py));
        let caret = match apart {
            Some(caret) => caret,
            None => {
                let ask = |e: &mut DocEngine| Ok(e.body_hit(page, x, y)?.map(|c| e.side_of_hit(c, f64::from(x))));
                let caret = self.look((!notes).then_some(page), ask);
                self.kept.mark(page);
                caret?
            }
        };
        if let Some(c) = &caret {
            self.zone_page = None;
            self.sit(&c.pos, c.rect);
        }
        Ok(caret)
    }

    /// `hit`에서 각주와 글상자, 미주를 뺀 것(본문의 위아래·줄 끝 이동이 쓴다: 그리로 새지 않는다).
    fn body_hit(&self, page: u32, x: f32, y: f32) -> Result<Option<Caret>, EngineError> {
        if page >= self.page_count() {
            return Err(EngineError::new(
                ErrorCode::PageOutOfRange,
                format!("{page}쪽 요청, 전체 {}쪽", self.page_count()),
            ));
        }
        if !x.is_finite() || !y.is_finite() {
            return Ok(None);
        }
        let (px, py) = (f64::from(x), f64::from(y));
        // 각주 판정은 쪽 그림 나무를 새로 짓는다. 각주가 없는 쪽은 쪽 나눔 정보만 보고 건너뛴다.
        if area_hit(self.core.hit_test_header_footer_native(page, px, py))
            || (self.core.page_has_footnote_footholds_native(page)
                && area_hit(self.core.hit_test_footnote_native(page, px, py)))
        {
            return Ok(None);
        }
        let (pos, geo) = match self.core.native_hit_test(page, px, py) {
            Ok(h) => {
                let geo = h.caret.as_ref().map(geo_from_native);
                let pos = from_native(h.position);
                if let Some(c) = self.guide_hit(page, (px, py), &pos, geo) {
                    return Ok(Some(c));
                }
                // 칸 안의 글자처럼 놓인 그림을 누르면 rhwp는 표를 품은 바깥 문단을 준다. 그런 답일 때만 다시 본다.
                if self.holds_table(&pos) {
                    if let Some(c) = self.inline_hit(page, (px, py), &pos, true) {
                        return Ok(Some(c));
                    }
                }
                (pos, geo)
            }
            Err(e) => {
                // 물러서기: 지원 검사가 없는 옛 히트 시험.
                let Some(raw) = self
                    .core
                    .hit_test_native(page, px, py)
                    .ok()
                    .and_then(|j| serde_json::from_str::<RawHit>(&j).ok())
                else {
                    return Ok(None);
                };
                let geo = raw.cursor_rect.as_ref().and_then(|c| c.geo(self.page_count()));
                let Some(mut pos) = raw.position() else {
                    return Ok(None);
                };
                if let Some(c) = self.guide_hit(page, (px, py), &pos, geo) {
                    return Ok(Some(c));
                }
                // 옛 히트 시험은 개체도 센 자리를 준다. 그래서 글 끝을 눌러도 rhwp는 문단 밖이라며 물린다.
                let bad = is_bad_input(&e);
                if let Some(c) = self.inline_hit(page, (px, py), &pos, bad) {
                    return Ok(Some(c));
                }
                if bad {
                    return Ok(None);
                }
                // 옛 히트 시험이 문단 길이를 넘는 offset을 줄 수 있어 자른다.
                let Ok(para) = container(&self.core, &pos)
                    .and_then(|ps| ps.get(leaf(&pos) as usize).ok_or_else(EngineError::bad_position))
                else {
                    return Ok(None);
                };
                pos.offset = pos.offset.min(char_len(&para.text));
                (pos, geo)
            }
        };
        if !self.accepts(&pos) {
            return Ok(None);
        }
        let rect = match geo {
            Some(g) => Some(g.rect),
            None => self.geo(&pos)?.map(|g| g.rect),
        };
        Ok(Some(Caret { pos, rect, zone: None, after: None, shut: None }))
    }

    /// rhwp가 고른 `pos`가 빈 누름틀일 때 그 점의 자리(`slot_mark`). 보이는 안내문이면 그 안내문의 틀이다: rhwp는 어느 안내문을 눌러도 문단의
    /// 첫 빈 틀을 준다. 글과 겹쳐 지운 안내문이면 거기에 보이는 글의 자리다. `geo`는 rhwp가 준 커서다.
    ///
    /// 줄 사이나 칸의 여백을 누르면 rhwp는 그 줄의 폭 없는 런에서 고르는데, 둘째 틀의 것은 밀리지 않아 앞 안내문 밑에 있기도 하다. 그때는
    /// 그 줄의 높이에서 다시 본다.
    fn guide_hit(&self, page: u32, (x, y): (f64, f64), pos: &TextPos, geo: Option<Geo>) -> Option<Caret> {
        let para = container(&self.core, pos).ok()?.get(leaf(pos) as usize)?;
        if !on_empty_slot(para, pos.offset) {
            return None;
        }
        let own = |u: &Under| matches!(u, Under::Slot(p, _) if TextPos { offset: pos.offset, ..p.clone() } == *pos);
        let beside = |g: Geo| slot_mark::under(&self.core, page, x, f64::from(g.rect.y + g.rect.height / 2.0)).filter(own);
        match slot_mark::under(&self.core, page, x, y).or_else(|| beside(geo?))? {
            Under::Slot(pos, b) => {
                // rhwp가 다른 것(지운 뒷줄, 폭 없는 런)을 골랐으면 `geo`도 거기에 있고, 앞에 글이 없는 틀의 `self.geo`는 안내문의 끝이다.
                let rect = CaretRect { page, x: b.x as f32, y: b.y as f32, height: b.height as f32 };
                self.accepts(&pos).then_some(Caret { pos, rect: Some(rect), zone: None, after: None, shut: None })
            }
            Under::Hidden => {
                let tree = self.core.build_page_render_tree(page).ok()?;
                // 칸의 여백을 덮는 줄은 그 표를 품은 바깥 줄뿐이다. 누른 칸 안에서 고른다.
                let (line, tables) = glyphs::para_at(&tree, x, y);
                let line = line.filter(|p| p.cell.len() >= tables);
                let at = line.or_else(|| glyphs::para_near(&tree, x, y)).filter(|p| self.accepts(p))?;
                self.para_hit(&tree, page, (x, y), &at)
            }
        }
    }

    /// 표가 붙은 문단의 자리인가.
    fn holds_table(&self, pos: &TextPos) -> bool {
        container(&self.core, pos)
            .ok()
            .and_then(|ps| ps.get(leaf(pos) as usize))
            .is_some_and(|p| p.controls.iter().any(|c| matches!(c, Control::Table(_))))
    }

    /// 개체가 든 문단을 누른 자리: 문단은 그 점의 줄(없으면 옛 히트 시험이 고른 `raw`), 글 자리는 글자 네모로 정한다.
    /// 그런 문단이 아니거나 글자 네모를 못 읽으면 None. `bad`는 rhwp가 문단 밖 자리를 골랐는가.
    fn inline_hit(&self, page: u32, (x, y): (f64, f64), raw: &TextPos, bad: bool) -> Option<Caret> {
        let tree = self.core.build_page_render_tree(page).ok()?;
        let (under, tables) = glyphs::para_at(&tree, x, y);
        // 칸 안의 빈 곳에서 표를 품은 바깥 문단이 골라졌으면 그 문단으로 튀지 않는다.
        if under.is_none() && bad && tables > raw.cell.len() {
            return None;
        }
        let at = under.unwrap_or_else(|| raw.clone());
        container(&self.core, &at).ok()?.get(leaf(&at) as usize).filter(|p| has_inline(p))?;
        self.para_hit(&tree, page, (x, y), &at)
    }

    /// 글자 네모로 정한 `at`의 문단 안의 자리.
    fn para_hit(&self, tree: &PageRenderTree, page: u32, (x, y): (f64, f64), at: &TextPos) -> Option<Caret> {
        let para = container(&self.core, at).ok()?.get(leaf(at) as usize)?;
        let g = ParaGlyphs::read(tree, page, at, para)?;
        let (offset, line) = g.hit(x, y)?;
        // 글자 묶음 가운데면 묶음 뒤.
        let offset = offset.checked_sub(1).and_then(|o| next_boundary(&para.text, o)).unwrap_or(offset);
        let rect = g.caret_on(offset, line)?.rect;
        Some(Caret { pos: with_leaf(at, leaf(at), offset), rect: Some(rect), zone: None, after: None, shut: None })
    }

    /// 위치의 커서 사각형. 못 구하면 `None`. 위치가 문서에 맞지 않으면 `BAD_POSITION`. 머리말·꼬리말은 들어온 쪽의 것이고,
    /// 본문·칸의 자리를 물으면 들어온 쪽을 잊는다. 접힌 곳에 선 커서는 서 있는 줄의 것이다.
    pub fn caret_rect(&mut self, pos: &TextPos) -> Result<Option<CaretRect>, EngineError> {
        self.note_place(pos);
        let rect = self.look_caret(pos)?;
        // 본문 밖의 글은 `rect_of`가 이미 서 있는 줄을 본다.
        if caret_zone(&self.core, pos).is_some() {
            return Ok(rect);
        }
        Ok(self.seated(pos).filter(|s| rect.is_some_and(|r| !same_line(s, &r))).or(rect))
    }

    fn seated(&self, pos: &TextPos) -> Option<CaretRect> {
        self.seat.as_ref().filter(|(at, p, _)| *at == self.revision && p == pos).map(|s| s.2)
    }

    /// `rect_of`를 앞서 지은 쪽의 셈에 물들지 않게 묻는다.
    fn look_caret(&mut self, pos: &TextPos) -> Result<Option<CaretRect>, EngineError> {
        let rect = self.look(self.kept_for(&[pos]), |e| e.rect_of(pos));
        if let Ok(Some(r)) = &rect {
            if self.is_plain(pos) {
                self.kept.mark(r.page);
            }
        }
        rect
    }

    /// 커서와 선택을 남은 나무에서 읽는 자리인가: 본문이나 칸의, 개체가 들지 않은 문단. 나머지는 물을 때마다 나무를 새로 짓는다.
    fn is_plain(&self, pos: &TextPos) -> bool {
        let para = container(&self.core, pos).ok().and_then(|ps| ps.get(leaf(pos) as usize));
        para.is_some_and(|p| !has_inline(p)) && caret_zone(&self.core, pos).is_none()
    }

    /// 나무가 남은 쪽(`Kept::page`)이 `at`이 모두 놓일 만한 쪽이면 그 쪽. 틀려도 `look`이 알아차리고 다시 묻는다.
    fn kept_for(&self, at: &[&TextPos]) -> Option<u32> {
        let page = self.kept.page()?;
        at.iter().all(|p| self.is_plain(p) && may_be_on(&self.core, page, p.section, p.para)).then_some(page)
    }

    /// 쪽을 새로 짓지 않고 `page`에서 읽은 커서.
    fn caret_left_on(&mut self, page: u32, pos: &TextPos) -> Option<CaretRect> {
        let built = redraw::builds();
        let rect = self.rect_of(pos).ok().flatten().filter(|r| r.page == page);
        rect.filter(|_| redraw::builds() == built)
    }

    /// 버리고 `pos`가 놓인 쪽을 맨 처음 지어 그 나무를 남긴다. 그 뒤에 무엇을 짓든 그 쪽의 나무는 그대로다. 다시 읽어 확실할 때만 그 쪽을 주고,
    /// 아니면 버리기만 한다.
    fn settle_on(&mut self, pos: &TextPos) -> Option<u32> {
        self.settle();
        if !self.copies_tables() || !self.is_plain(pos) {
            return None;
        }
        let page = self.rect_of(pos).ok().flatten().map(|r| r.page);
        if let Some(page) = page {
            self.kept.mark(page);
        }
        let left = page.filter(|p| self.kept.page() == Some(*p) && self.caret_left_on(*p, pos).is_some());
        if left.is_none() {
            self.settle();
        }
        left
    }

    /// `doc_caret`의 답: `caret_rect`에 자리의 종류를 붙인다. `after`는 `Caret.after`다.
    pub fn caret_at(&mut self, pos: &TextPos, after: Option<u32>) -> Result<Option<CaretAt>, EngineError> {
        let zone = caret_zone(&self.core, pos);
        let slot = slot::takes(&self.core, &self.journal, pos, after);
        let endnote = after.is_some_and(|k| note_make::is_endnote_at(&self.core, pos, k));
        Ok(self.caret_beside(pos, after)?.map(|rect| CaretAt { rect, zone, slot, endnote }))
    }

    /// 커서 사각형. 화면이 물은 것이 아니어서(찾기, 지난 모습) 들어온 쪽을 잊지 않는다.
    pub(crate) fn rect_of(&mut self, pos: &TextPos) -> Result<Option<CaretRect>, EngineError> {
        if let Some(m) = Margin::of(&self.core, pos) {
            para_text(&self.core, pos)?;
            return Ok(self.margin_rect(&m, pos));
        }
        if let Some(n) = Note::of(&self.core, pos) {
            para_text(&self.core, pos)?;
            return Ok(self.note_rect(&n, pos));
        }
        if let Some(n) = Endnote::of(&self.core, pos) {
            para_text(&self.core, pos)?;
            return Ok(self.endnote_rect(&n, pos));
        }
        if boxed::is_in(&self.core, pos) {
            para_text(&self.core, pos)?;
            return Ok(self.box_rect(pos));
        }
        Ok(self.geo(pos)?.map(|g| g.rect))
    }

    /// 커서 사각형과 칸 경계. `native_caret_rect`가 지원하지 않으면 글자 네모에서 재고, 그것도 못 하면 옛 함수로
    /// 물러선다(본문, 칸 한 단계까지. 두 단계 이상은 None).
    fn geo(&self, pos: &TextPos) -> Result<Option<Geo>, EngineError> {
        para_text(&self.core, pos)?;
        match self.core.native_caret_rect(&to_native(pos)) {
            Ok(r) => Ok(Some(self.beside_slot(pos, geo_from_native(&r)))),
            Err(e) if is_bad_input(&e) => Err(EngineError::bad_position()),
            Err(_) => Ok(self.glyph_geo(pos).or_else(|| self.legacy_geo(pos))),
        }
    }

    /// 빈 틀의 커서는 앞 글자의 오른쪽에 세운다. rhwp는 런의 너비를 글자 수로 나눠 어림해, 빈칸이나 문장부호가 섞인 줄에서는 글자 가운데에 선다.
    fn beside_slot(&self, pos: &TextPos, mut geo: Geo) -> Geo {
        let page = geo.rect.page;
        let spot = || {
            let para = container(&self.core, pos).ok()?.get(leaf(pos) as usize).filter(|p| on_empty_slot(p, pos.offset))?;
            let tree = self.core.build_page_render_tree(page).ok()?;
            ParaGlyphs::read(&tree, page, pos, para)?.behind(pos.offset)
        };
        if let Some(x) = spot().filter(|s| (s.rect.y - geo.rect.y).abs() < 2.0).map(|s| s.rect.x) {
            geo.rect.x = x;
        }
        geo
    }

    /// `pos`가 놓였을 쪽: 옛 커서 함수가 말하는 쪽(안쪽 표의 칸이면 바깥 칸의 쪽)과 그 앞뒤.
    fn pages_near(&self, pos: &TextPos, para: &Paragraph) -> impl Iterator<Item = u32> {
        let outer = match pos.cell.as_slice() {
            [first, _, ..] => TextPos { offset: 0, cell: vec![*first], ..pos.clone() },
            _ => TextPos { offset: split_slot(para, pos.offset, EndKeep::Nothing) as u32, ..pos.clone() },
        };
        let at = match self.legacy_geo(&outer) {
            Some(g) => g.rect.page,
            None => page_range(&self.core, pos.section, pos.para).0,
        };
        let count = self.page_count();
        [Some(at), at.checked_add(1), at.checked_sub(1)].into_iter().flatten().filter(move |&p| p < count)
    }

    /// 글자 네모에서 잰 커서.
    fn glyph_geo(&self, pos: &TextPos) -> Option<Geo> {
        let para = container(&self.core, pos).ok()?.get(leaf(pos) as usize)?;
        let mut spare = None;
        for page in self.pages_near(pos, para) {
            let tree = self.core.build_page_render_tree(page).ok()?;
            let Some(g) = ParaGlyphs::read(&tree, page, pos, para) else { continue };
            let Some((spot, sure)) = g.caret(pos.offset) else { continue };
            let geo = Geo { rect: spot.rect, cell_bounds: g.cell_bounds(), line: Some(spot.line) };
            if sure {
                return Some(geo);
            }
            spare.get_or_insert(geo);
        }
        spare
    }

    /// 지원 검사가 없는 옛 커서 사각형.
    fn legacy_geo(&self, pos: &TextPos) -> Option<Geo> {
        let (s, p, o) = (pos.section as usize, pos.para as usize, pos.offset as usize);
        let json = match pos.cell.as_slice() {
            [] => self.core.get_cursor_rect_native(s, p, o),
            [c] => self.core.get_cursor_rect_in_cell_native(
                s,
                p,
                c.control as usize,
                c.cell as usize,
                c.para as usize,
                o,
            ),
            _ => return None,
        };
        let raw: RawCaret = serde_json::from_str(&json.ok()?).ok()?;
        raw.geo(self.page_count())
    }

    /// 선택 사각형. `focus`는 `anchor`의 컨테이너 안으로 잘린다. 머리말·꼬리말·각주·미주·글상자에서 시작했으면 자르지 않고, 끝이 그 밖이면
    /// `BAD_POSITION`이다. 각주·미주 번호 앞의 끝은 번호 바로 뒤로 옮긴다.
    pub fn select(&mut self, anchor: &TextPos, focus: &TextPos) -> Result<Selection, EngineError> {
        self.note_place(anchor);
        // 칸의 선택은 rhwp가 늘 새로 짓는다.
        let page = if anchor.cell.is_empty() && focus.cell.is_empty() { self.kept_for(&[anchor, focus]) } else { None };
        self.look(page, |e| e.selection_of(anchor, focus, None, &mut Trees::default()))
    }

    /// `select`에서 들어온 쪽을 잊는 일만 뺀 것(찾은 곳 네모가 쓴다). `pages`는 머리말·꼬리말의 네모를 볼 쪽이다(`margin_boxes`).
    pub(crate) fn selection_of(
        &mut self,
        anchor: &TextPos,
        focus: &TextPos,
        pages: Option<(u32, u32)>,
        trees: &mut Trees,
    ) -> Result<Selection, EngineError> {
        let focus = clamp_to_container(&self.core, anchor, focus)?;
        if let Some(m) = Margin::of(&self.core, anchor) {
            let rects = self.margin_boxes(&m, anchor, &focus, pages, trees);
            return Ok(Selection { anchor: anchor.clone(), focus, rects, zone: caret_zone(&self.core, anchor) });
        }
        let (note, endnote) = (Note::of(&self.core, anchor), Endnote::of(&self.core, anchor));
        if note.is_some() || endnote.is_some() {
            let (anchor, focus) = (note::after_number(&self.core, anchor), note::after_number(&self.core, &focus));
            let mut rects = note.map_or_else(Vec::new, |n| self.note_boxes(&n, &anchor, &focus, trees));
            if let Some(n) = endnote {
                rects = self.endnote_boxes(&n, &anchor, &focus, trees);
            }
            return Ok(Selection { zone: caret_zone(&self.core, &anchor), anchor, focus, rects });
        }
        if boxed::is_in(&self.core, anchor) {
            let rects = self.box_boxes(anchor, &focus, trees);
            return Ok(Selection { zone: caret_zone(&self.core, anchor), anchor: anchor.clone(), focus, rects });
        }
        let selection = NativeTextSelection { anchor: to_native(anchor), focus: to_native(&focus) };
        let rects = match self.core.native_selection_rects(&selection) {
            Ok(rs) => rs
                .iter()
                .map(|r| SelRect {
                    page: r.page,
                    x: r.bounds.x as f32,
                    y: r.bounds.y as f32,
                    width: r.bounds.width as f32,
                    height: r.bounds.height as f32,
                })
                .collect(),
            Err(e) if is_bad_input(&e) => return Err(EngineError::bad_position()),
            Err(_) => match self.glyph_selection_rects(anchor, &focus)? {
                rects if !rects.is_empty() => rects,
                _ => self.legacy_selection_rects(anchor, &focus)?,
            },
        };
        Ok(Selection { anchor: anchor.clone(), focus, rects, zone: None })
    }

    /// 글자 네모에서 잰 선택 사각형(글자 `SELECTION_FALLBACK_MAX`개까지, 줄마다 하나). 같은 컨테이너만 온다.
    /// 글자 네모를 못 읽은 문단은 건너뛴다.
    fn glyph_selection_rects(&self, a: &TextPos, b: &TextPos) -> Result<Vec<SelRect>, EngineError> {
        let (start, end) = if cmp_pos(a, b).is_le() { (a, b) } else { (b, a) };
        let paras = container(&self.core, start)?;
        let mut trees = HashMap::new();
        let mut read = |page: u32, at: &TextPos, para: &Paragraph| {
            let tree = trees.entry(page).or_insert_with(|| self.core.build_page_render_tree(page).ok());
            ParaGlyphs::read(tree.as_ref()?, page, at, para)
        };
        let mut out = Vec::new();
        let mut budget = SELECTION_FALLBACK_MAX;
        let mut last_page = None;
        for p in leaf(start)..=leaf(end) {
            let Some(para) = paras.get(p as usize) else { break };
            let mut from = if p == leaf(start) { start.offset } else { 0 };
            let to = if p == leaf(end) { end.offset } else { char_len(&para.text) };
            let to = to.min(from.saturating_add(budget));
            if from >= to {
                continue;
            }
            budget -= to - from;
            let at = with_leaf(start, p, from);
            // 앞 문단이 끝난 쪽에 이어지는 것이 보통이다.
            let mut find = |page: u32| read(page, &at, para).filter(|g| g.covers(from)).map(|g| (page, g));
            let Some((mut page, mut g)) =
                last_page.and_then(&mut find).or_else(|| self.pages_near(&at, para).find_map(&mut find))
            else {
                continue;
            };
            loop {
                out.extend(g.boxes(from, to));
                last_page = Some(page);
                from = g.next().map_or(to, |n| n.max(from));
                if from >= to || page + 1 >= self.page_count() {
                    break;
                }
                page += 1;
                match read(page, &at, para) {
                    Some(next) => g = next,
                    None => break,
                }
            }
        }
        Ok(out)
    }

    /// 물러선 선택 사각형: 글자마다(최대 `SELECTION_FALLBACK_MAX`) 옛 커서 사각형을 재어
    /// 같은 줄(쪽·y)끼리 묶고 x 최소~최대를 사각형으로 만든다. 같은 컨테이너만 온다.
    fn legacy_selection_rects(&self, a: &TextPos, b: &TextPos) -> Result<Vec<SelRect>, EngineError> {
        let (start, end) = if cmp_pos(a, b).is_le() { (a, b) } else { (b, a) };
        if start == end {
            return Ok(Vec::new());
        }
        let paras = container(&self.core, start)?;
        // (쪽, y, x 최소, x 최대, 높이)
        let mut lines: Vec<(u32, f32, f32, f32, f32)> = Vec::new();
        let mut budget = SELECTION_FALLBACK_MAX;
        'paras: for p in leaf(start)..=leaf(end) {
            let len = paras.get(p as usize).map_or(0, |x| char_len(&x.text));
            let from = if p == leaf(start) { start.offset } else { 0 };
            let to = if p == leaf(end) { end.offset } else { len };
            for o in from..=to {
                if budget == 0 {
                    break 'paras;
                }
                budget -= 1;
                let Some(g) = self.legacy_geo(&with_leaf(start, p, o)) else { continue };
                let r = g.rect;
                match lines.last_mut() {
                    Some(l) if l.0 == r.page && (l.1 - r.y).abs() < 0.5 => {
                        l.2 = l.2.min(r.x);
                        l.3 = l.3.max(r.x);
                        l.4 = l.4.max(r.height);
                    }
                    _ => lines.push((r.page, r.y, r.x, r.x, r.height)),
                }
            }
        }
        Ok(lines
            .into_iter()
            .filter(|l| l.3 > l.2)
            .map(|(page, y, x0, x1, height)| SelRect { page, x: x0, y, width: x1 - x0, height })
            .collect())
    }

    /// 커서 이동. 좌우는 칸 안에서 그 칸을 넘지 않고 본문에서는 구역을 넘는다. 위아래는 표를 넘나든다.
    /// 머리말·꼬리말·각주·미주·글상자에서는 모든 이동이 그 목록 안에서 멈춘다(`DocStart`·`DocEnd`도 그 목록의 처음과 끝).
    /// `preferred_x`는 위아래 이동만 쓰고 돌려준다.
    pub fn move_caret(
        &mut self,
        pos: &TextPos,
        motion: Motion,
        preferred_x: Option<f32>,
    ) -> Result<Moved, EngineError> {
        para_text(&self.core, pos)?;
        if let Some(m) = Margin::of(&self.core, pos) {
            self.settle();
            return self.margin_move(&m, pos, motion, preferred_x);
        }
        if let Some(n) = Note::of(&self.core, pos) {
            self.settle();
            return self.note_move(&n, pos, motion, preferred_x);
        }
        if let Some(n) = Endnote::of(&self.core, pos) {
            self.settle();
            return self.endnote_move(&n, pos, motion, preferred_x);
        }
        if boxed::is_in(&self.core, pos) {
            self.settle();
            return self.box_move(pos, motion, preferred_x);
        }
        // 위아래가 떠나는 쪽. 거기로 돌아오면 그 나무에서 커서를 읽는다.
        let mut from = None;
        // 찾아간 줄에서 본 커서.
        let mut seen = None;
        let (to, preferred_x) = match motion {
            Motion::Left => (self.step_left(pos)?, None),
            Motion::Right => (self.step_right(pos)?, None),
            Motion::WordLeft => (self.word_left(pos)?, None),
            Motion::WordRight => (self.word_right(pos)?, None),
            Motion::Up | Motion::Down => {
                let step = |e: &mut DocEngine| e.step_vertical(pos, motion == Motion::Down, preferred_x);
                // rhwp는 칸 안의 위아래를 남은 나무에서 찾고, 본문의 위아래는 늘 새로 지은 나무에서 찾는다.
                let (to, x, rect) = if !pos.cell.is_empty() && self.is_plain(pos) && self.copies_tables() {
                    let _ = self.look_caret(pos);
                    self.look(self.kept.page(), step)?
                } else {
                    from = self.settle_on(pos);
                    step(self)?
                };
                seen = rect;
                (to, x)
            }
            Motion::LineStart | Motion::LineEnd => {
                let page = self.kept_for(&[pos]).filter(|p| !self.core.page_has_footnote_footholds_native(*p));
                let (to, page, rect) = self.look(page, |e| e.line_edge(pos, motion == Motion::LineEnd))?;
                if let Some(page) = page {
                    self.kept.mark(page);
                }
                seen = rect;
                (to, None)
            }
            Motion::DocStart => (TextPos { section: 0, para: 0, offset: 0, cell: Vec::new() }, None),
            Motion::DocEnd => {
                let sections = &self.core.document().sections;
                let s = sections.len().checked_sub(1).ok_or_else(EngineError::bad_position)?;
                let at = TextPos { section: s as u32, para: 0, offset: 0, cell: Vec::new() };
                (container_end(&self.core, &at)?, None)
            }
        };
        self.note_place(&to);
        let rect = match from.and_then(|page| self.caret_left_on(page, &to)) {
            Some(rect) => Some(rect),
            None => self.look_caret(&to).unwrap_or(None),
        };
        let on = self.on_the_line(&to, rect, seen);
        self.sit_moved(&to, on, rect);
        Ok(Moved { pos: to, rect: on, preferred_x, zone: None, after: None })
    }

    fn sit(&mut self, pos: &TextPos, rect: Option<CaretRect>) {
        self.seat = rect.map(|r| (self.revision, pos.clone(), r));
    }

    /// 옮겨서 `pos`의 `rect`에 섰다. `plain`은 자리만 물었을 때의 네모다. 둘이 같으면 앞서 앉은 다른 자리를 잊지 않는다: 화면은 커서를
    /// 두고도 그 글의 처음과 끝(각주 띠)이나 곁의 낱말(메모)을 이동으로 묻는다.
    fn sit_moved(&mut self, pos: &TextPos, rect: Option<CaretRect>, plain: Option<CaretRect>) {
        let folded = rect.zip(plain).is_some_and(|(r, p)| !same_spot(&r, &p));
        if folded || self.seat.as_ref().is_some_and(|s| s.1 == *pos) {
            self.sit(pos, rect);
        }
    }

    /// 커서 `pos`의 네모: `seen`이 접힌 곳의 뒷줄 처음이면 그것, 아니면 `rect`(접힌 곳이면 앞줄 끝이다).
    fn on_the_line(&mut self, pos: &TextPos, rect: Option<CaretRect>, seen: Option<CaretRect>) -> Option<CaretRect> {
        let (Some(end), Some(start)) = (rect, seen.filter(|s| rect.is_some_and(|r| !same_line(&r, s)))) else { return rect };
        let next = para_text(&self.core, pos).ok().and_then(|text| next_boundary(text, pos.offset));
        let Some(next) = next else { return rect };
        let below = self.look_caret(&with_leaf(pos, leaf(pos), next)).ok().flatten();
        Some(below.filter(|b| same_line(b, &start)).map_or(end, |b| CaretRect { x: start.x, ..b }))
    }

    /// 접힌 곳 `pos`가 뒷줄의 처음으로서 갖는 네모. 그 줄의 가로 자리 `x`를 눌러 본다.
    fn after_fold(&self, pos: &TextPos, x: f32) -> Result<Option<CaretRect>, EngineError> {
        let para = container(&self.core, pos)?.get(leaf(pos) as usize).filter(|p| folds_at(p, pos.offset));
        let Some(next) = para.and_then(|p| next_boundary(&p.text, pos.offset)) else { return Ok(None) };
        let Some(below) = self.geo(&with_leaf(pos, leaf(pos), next))?.map(|g| g.rect) else { return Ok(None) };
        let hit = self.body_hit(below.page, x, below.y + below.height / 2.0)?;
        Ok(hit.filter(|c| c.pos == *pos).and_then(|c| c.rect))
    }

    /// `pos`에 선 커서의 네모와 칸 경계. 접힌 곳에서는 화면에 그려진 줄의 것이다.
    fn drawn(&self, pos: &TextPos) -> Result<Option<Geo>, EngineError> {
        Ok(self.geo(pos)?.map(|g| match self.seated(pos).filter(|s| !same_line(s, &g.rect)) {
            Some(rect) => Geo { rect, line: None, ..g },
            None => g,
        }))
    }

    /// 접힌 곳에 선 커서의 위아래를 rhwp에 물을 자리와 가로 자리. rhwp는 접힌 곳을 뒷줄로 보므로 앞줄 끝의 커서는 한 글자 앞에서 묻는다.
    fn at_fold(&self, pos: &TextPos) -> Result<Option<(TextPos, f32)>, EngineError> {
        let Some(para) = container(&self.core, pos)?.get(leaf(pos) as usize).filter(|p| folds_at(p, pos.offset)) else {
            return Ok(None);
        };
        let (Some(drawn), Some(end)) = (self.drawn(pos)?, self.geo(pos)?) else { return Ok(None) };
        let back = prev_boundary(&para.text, pos.offset).filter(|_| same_line(&drawn.rect, &end.rect));
        Ok(Some((with_leaf(pos, leaf(pos), back.unwrap_or(pos.offset)), drawn.rect.x)))
    }

    fn step_right(&self, pos: &TextPos) -> Result<TextPos, EngineError> {
        let text = para_text(&self.core, pos)?;
        if let Some(o) = next_boundary(text, pos.offset) {
            return Ok(with_leaf(pos, leaf(pos), o));
        }
        let count = container(&self.core, pos)?.len() as u32;
        if leaf(pos) + 1 < count {
            return Ok(with_leaf(pos, leaf(pos) + 1, 0));
        }
        if pos.cell.is_empty() && (pos.section as usize) + 1 < self.core.document().sections.len() {
            let next = TextPos { section: pos.section + 1, para: 0, offset: 0, cell: Vec::new() };
            if container(&self.core, &next).is_ok_and(|ps| !ps.is_empty()) {
                return Ok(next);
            }
        }
        Ok(pos.clone())
    }

    fn step_left(&self, pos: &TextPos) -> Result<TextPos, EngineError> {
        let text = para_text(&self.core, pos)?;
        if let Some(o) = prev_boundary(text, pos.offset) {
            return Ok(with_leaf(pos, leaf(pos), o));
        }
        if leaf(pos) > 0 {
            let prev = with_leaf(pos, leaf(pos) - 1, 0);
            let len = char_len(para_text(&self.core, &prev)?);
            return Ok(with_leaf(pos, leaf(pos) - 1, len));
        }
        if pos.cell.is_empty() && pos.section > 0 {
            let at = TextPos { section: pos.section - 1, para: 0, offset: 0, cell: Vec::new() };
            if let Ok(end) = container_end(&self.core, &at) {
                return Ok(end);
            }
        }
        Ok(pos.clone())
    }

    /// 낱말 하나 오른쪽. 문단 끝이면 `step_right`와 같다.
    fn word_right(&self, pos: &TextPos) -> Result<TextPos, EngineError> {
        para_text(&self.core, pos)?;
        let to = word::right(&container(&self.core, pos)?[leaf(pos) as usize], pos.offset);
        to.map_or_else(|| self.step_right(pos), |o| Ok(with_leaf(pos, leaf(pos), o)))
    }

    /// 낱말 하나 왼쪽. 문단 처음이면 `step_left`와 같다.
    fn word_left(&self, pos: &TextPos) -> Result<TextPos, EngineError> {
        para_text(&self.core, pos)?;
        let to = word::left(&container(&self.core, pos)?[leaf(pos) as usize], pos.offset);
        to.map_or_else(|| self.step_left(pos), |o| Ok(with_leaf(pos, leaf(pos), o)))
    }

    /// 위아래 이동 결과를 받아들이는가: 유효한 편집 위치(본문이나 표 칸 길)면 컨테이너가 달라도
    /// 받는다(본문↔칸, 칸↔칸. 공문은 표가 많아 화살표가 표 앞에서 막히면 안 된다).
    /// 각주·글상자는 `body_hit`이 이미 None으로 거른다. 머리말·꼬리말·각주·글상자로는 넘어가지 않는다. 미주는 본문에 없는 문단 번호로 와서
    /// 여기서 걸린다.
    fn accepts(&self, to: &TextPos) -> bool {
        para_text(&self.core, to).is_ok() && caret_zone(&self.core, to).is_none()
    }

    fn step_vertical(&self, pos: &TextPos, down: bool, preferred_x: Option<f32>) -> Result<Step, EngineError> {
        let preferred_x = preferred_x.filter(|x| x.is_finite()).map(|x| x.max(0.0));
        if self.is_unlined(pos) {
            if self.near_table(pos, down) {
                return self.step_by_table(pos, down, preferred_x);
            }
            let aim = || Some(from_native(self.native_vertical(pos, down, preferred_x).ok()?.position));
            return self.legacy_vertical(pos, down, preferred_x, &aim);
        }
        let fold = self.at_fold(pos)?;
        let (from, x) = fold.as_ref().map_or((pos, preferred_x), |(at, x)| (at, preferred_x.or(Some(*x))));
        match self.native_vertical(from, down, x) {
            Ok(m) => {
                let to = from_native(m.position);
                let x = Some(m.preferred_x as f32);
                if self.crosses_table(from, &to) {
                    return self.step_by_table(pos, down, x);
                }
                if !self.accepts(&to) {
                    return Ok((pos.clone(), x, self.drawn(pos)?.map(|g| g.rect)));
                }
                if self.is_unlined(&to) {
                    return self.legacy_vertical(pos, down, x, &|| Some(to.clone()));
                }
                // 앞 문단의 끝 줄로 올라간 것인데 그 줄의 처음이 접힌 곳이면, rhwp의 네모는 그 앞줄 끝이다.
                let last = if !down && !same_para(&to, pos) { self.after_fold(&to, m.preferred_x as f32)? } else { None };
                Ok((to, x, last.or(m.caret.map(|c| geo_from_native(&c).rect))))
            }
            // `pos`는 이미 맞는 자리다. 문단 밖이라는 답은 옮겨 갈 문단에 개체가 있어 자리가 글 길이를 넘은 것이다.
            Err(_) if self.near_table(pos, down) => self.step_by_table(pos, down, preferred_x),
            Err(_) => self.legacy_vertical(pos, down, preferred_x, &|| None),
        }
    }

    fn native_vertical(&self, pos: &TextPos, down: bool, x: Option<f32>) -> Result<NativeVerticalMove, NativeInteractionError> {
        let dir = if down { NativeVerticalDirection::Down } else { NativeVerticalDirection::Up };
        self.core.native_move_vertical(&to_native(pos), dir, x.map(f64::from))
    }

    /// 글은 있는데 줄 정보가 없는 문단인가. 마크다운과 odt는 모두 그렇고, 줄을 비운 한글 문서에도 있다. rhwp는 그런 문단을 한 줄로 센다.
    fn is_unlined(&self, pos: &TextPos) -> bool {
        let para = container(&self.core, pos).ok().and_then(|ps| ps.get(leaf(pos) as usize));
        para.is_some_and(|p| p.line_segs.is_empty() && !p.text.is_empty())
    }

    /// 같은 컨테이너의 아래(위) 문단에 개체가 들었으면 그 처음(끝) 커서.
    fn inline_neighbor(&self, pos: &TextPos, down: bool) -> Result<Option<CaretRect>, EngineError> {
        let paras = container(&self.core, pos)?;
        let next = if down { leaf(pos).checked_add(1) } else { leaf(pos).checked_sub(1) };
        let Some((n, para)) = next.and_then(|n| Some((n, paras.get(n as usize).filter(|p| has_inline(p))?))) else {
            return Ok(None);
        };
        let at = with_leaf(pos, n, if down { 0 } else { char_len(&para.text) });
        Ok(self.geo(&at)?.map(|g| g.rect))
    }

    /// 물러선 위아래 이동: 지금 줄 바로 아래(위)를 히트 시험하고(같은 줄이 나오면 조금씩 더),
    /// 쪽 밖이거나 같은 줄·빈 곳뿐이면 다음 쪽 y=1(앞 쪽 y=높이−1)로 한 번 더. `aim`은 줄이 멀리 떨어졌을 때 볼 이웃 문단의 자리다.
    /// 본문끼리만 쓴다(표가 얽히면 `step_by_table`).
    fn legacy_vertical(
        &self,
        pos: &TextPos,
        down: bool,
        preferred_x: Option<f32>,
        aim: &dyn Fn() -> Option<TextPos>,
    ) -> Result<Step, EngineError> {
        let Some(g) = self.drawn(pos)? else {
            return Ok((pos.clone(), preferred_x, None));
        };
        let r = g.rect;
        let x = preferred_x.unwrap_or(r.x);
        // 높은 개체가 든 줄은 커서보다 높다. 줄 밖부터 본다.
        let (top, bottom) = g.line.unwrap_or((r.y, r.y + r.height));
        let y = if down { bottom.max(r.y + r.height) + 2.0 } else { top.min(r.y) - 2.0 };
        let page_height = |e: &Self, p: u32| e.pages.get(p as usize).map_or(0.0, |b| b.height);

        // 가려던 쪽(아래·위)으로 실제로 줄이 바뀌었는가. 사각형이 없으면 위치만 본다. 누르기가 준 사각형은 같은 줄이라도
        // 커서와 0.6px쯤 다를 수 있어(칸) 커서 높이의 4분의 1까지는 같은 줄로 본다.
        let same = r.height / 4.0;
        let moved = |c: &Caret| {
            c.pos != *pos
                && c.rect.is_none_or(|cr| match cr.page.cmp(&r.page) {
                    Ordering::Equal if down => cr.y > r.y + same,
                    Ordering::Equal => cr.y < r.y - same,
                    Ordering::Greater => down,
                    Ordering::Less => !down,
                })
        };
        // 줄 간격이 넓으면 바로 아래(위)는 줄 사이 빈 곳이라 같은 줄이 다시 나온다.
        // 그때는 커서 높이의 절반씩 더 가 본다(최대 `VERTICAL_PROBES`번).
        let step = if down { r.height / 2.0 } else { -r.height / 2.0 };
        let mut found = None;
        let mut y = y;
        for _ in 0..VERTICAL_PROBES {
            if !(0.0..=page_height(self, r.page)).contains(&y) {
                break;
            }
            found = self.body_hit(r.page, x, y)?.filter(moved);
            if found.is_some() {
                break;
            }
            y += step;
        }
        // 이웃 문단 줄에 높은 그림이 있으면 그 그림 옆은 아직 이 문단으로 나온다. 그 문단의 글 높이를 바로 본다.
        if found.is_none() {
            if let Some(cr) = self.inline_neighbor(pos, down)? {
                found = self.body_hit(cr.page, x, cr.y + cr.height / 2.0)?.filter(moved);
            }
        }
        // 문단 사이가 넓으면 다음 줄은 더 멀다. 이웃의 첫 줄(끝 줄)을 바로 본다. 쪽을 넘기기 전에는 같은 쪽의 것만이다.
        let far = if found.is_none() { self.far_line(pos, down, aim)? } else { None };
        if let Some(cr) = far.filter(|cr| cr.page == r.page) {
            found = self.body_hit(cr.page, x, cr.y + cr.height / 2.0)?.filter(moved);
        }
        if found.is_none() {
            let next = if down {
                (r.page + 1 < self.page_count()).then(|| (r.page + 1, 1.0))
            } else {
                r.page.checked_sub(1).map(|p| (p, page_height(self, p) - 1.0))
            };
            if let Some((p, ny)) = next {
                found = self.body_hit(p, x, ny)?.filter(moved);
            }
        }
        if let (None, Some(cr)) = (&found, far) {
            found = self.body_hit(cr.page, x, cr.y + cr.height / 2.0)?.filter(moved);
        }
        // 줄 사이 빈 곳을 누르면 rhwp가 한 글자 옆을 주기도 한다. 찾은 줄의 가운데를 다시 본다.
        if let Some(cr) = found.as_ref().and_then(|c| c.rect) {
            found = self.body_hit(cr.page, x, cr.y + cr.height / 2.0)?.filter(moved).or(found);
        }
        Ok(match found {
            Some(c) if self.accepts(&c.pos) => (c.pos, Some(x), c.rect),
            // 문서의 첫 줄 위와 끝 줄 아래는 문단의 처음과 끝이다(rhwp의 답과 같다).
            _ => match aim().filter(|to| same_para(to, pos)) {
                Some(edge) => (edge, Some(x), None),
                None => (pos.clone(), Some(x), Some(r)),
            },
        })
    }

    /// `aim`이 다른 문단이면 그 첫 줄(위로 가면 끝 줄)의 커서.
    fn far_line(&self, pos: &TextPos, down: bool, aim: &dyn Fn() -> Option<TextPos>) -> Result<Option<CaretRect>, EngineError> {
        let Some(to) = aim().filter(|to| self.accepts(to) && !same_para(to, pos)) else {
            return Ok(None);
        };
        let offset = if down { 0 } else { char_len(para_text(&self.core, &to)?) };
        Ok(self.geo(&with_leaf(&to, leaf(&to), offset))?.map(|g| g.rect))
    }

    /// 줄 처음·끝: 같은 줄 가운데 높이에서 칸이면 칸 왼쪽+1/오른쪽−1, 본문이면 x=0/쪽 너비로 히트 시험.
    /// 결과가 같은 문단이 아니면 문단 처음/끝. 본 쪽과 그 줄에서 본 커서를 함께 준다.
    fn line_edge(&self, pos: &TextPos, end: bool) -> Result<(TextPos, Option<u32>, Option<CaretRect>), EngineError> {
        let len = char_len(para_text(&self.core, pos)?);
        let fallback = with_leaf(pos, leaf(pos), if end { len } else { 0 });
        let Some(g) = self.drawn(pos)? else {
            return Ok((fallback, None, None));
        };
        let r = g.rect;
        let y = r.y + r.height / 2.0;
        let x = if pos.cell.is_empty() {
            if end {
                self.pages.get(r.page as usize).map_or(0.0, |b| b.width)
            } else {
                0.0
            }
        } else {
            match g.cell_bounds {
                Some((bx, _, bw, _)) if end => bx + bw - 1.0,
                Some((bx, _, _, _)) => bx + 1.0,
                None => return Ok((fallback, Some(r.page), None)),
            }
        };
        Ok(match self.body_hit(r.page, x, y)? {
            Some(c) if same_para(&c.pos, pos) => (c.pos, Some(r.page), c.rect),
            _ => (fallback, Some(r.page), None),
        })
    }

    /// 같은 컨테이너 안 글(문단 사이 `\n`, 탭 `\t`). `to`는 `from`의 컨테이너 안으로 잘린다.
    /// 순서는 상관없다(앞 위치부터 꺼낸다). 머리말·꼬리말의 필드 표지 글자는 공백으로 준다: 자동 번호의 자리표와 같고, 글자
    /// 수는 그대로다(표지 글자를 본문에 붙여 넣으면 문서에 제어 글자가 들어간다).
    pub fn text(&mut self, from: &TextPos, to: &TextPos) -> Result<String, EngineError> {
        let (start, end) = &self.text_range(from, to)?;
        let paras = container(&self.core, start)?;
        let margin = caret_zone(&self.core, start).is_some();
        let shown = |c: char| if margin && ('\u{15}'..='\u{17}').contains(&c) { ' ' } else { c };
        let mut out = String::new();
        for p in leaf(start)..=leaf(end) {
            let text = &paras.get(p as usize).ok_or_else(EngineError::bad_position)?.text;
            let skip = if p == leaf(start) { start.offset as usize } else { 0 };
            let take = if p == leaf(end) { (end.offset as usize).saturating_sub(skip) } else { usize::MAX };
            if p != leaf(start) {
                out.push('\n');
            }
            out.extend(text.chars().skip(skip).take(take).map(shown));
        }
        Ok(out)
    }

    /// `text`가 꺼내는 글의 처음과 끝(문서 차례).
    pub(super) fn text_range(&self, from: &TextPos, to: &TextPos) -> Result<(TextPos, TextPos), EngineError> {
        let to = clamp_to_container(&self.core, from, to)?;
        // 각주·미주의 번호는 글이 아니다.
        let (from, to) = (note::after_number(&self.core, from), note::after_number(&self.core, &to));
        Ok(if cmp_pos(&from, &to).is_le() { (from, to) } else { (to, from) })
    }

    /// AI 문맥(첫 바퀴 D3): 고른 범위의 문단과 그 앞뒤 한 문단의 글(컨트롤을 뺀 문단 글, `TextPos::offset`과 같은 단위).
    /// `to`는 `text`처럼 `from`의 컨테이너(본문 구역 하나 또는 칸 하나) 안으로 자른다. 돌려주는 범위는 문서 차례(앞, 뒤).
    /// 잠긴 문단인지는 채우지 않는다(`session::ai_prep`).
    pub fn ai_paras(
        &self,
        from: &TextPos,
        to: &TextPos,
    ) -> Result<(Vec<crate::ai::ParaText>, TextPos, TextPos), EngineError> {
        // 머리말·꼬리말·각주·미주의 글은 AI에 보내지 않는다.
        if caret_zone(&self.core, from).is_some() {
            return Err(EngineError::bad_position());
        }
        let to = clamp_to_container(&self.core, from, to)?;
        let (start, end) = if cmp_pos(from, &to).is_le() { (from.clone(), to) } else { (to, from.clone()) };
        let paras = container(&self.core, &start)?;
        let lo = leaf(&start).saturating_sub(1);
        let hi = (leaf(&end) + 1).min(u32::try_from(paras.len()).unwrap_or(u32::MAX).saturating_sub(1));
        let mut out = Vec::with_capacity((hi - lo + 1) as usize);
        for k in lo..=hi {
            let p = paras.get(k as usize).ok_or_else(EngineError::bad_position)?;
            out.push(crate::ai::ParaText {
                at: crate::ai::ParaRef::of(&with_leaf(&start, k, 0)),
                text: p.text.clone(),
                locked: false,
            });
        }
        Ok((out, start, end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(section: u32, para: u32, offset: u32) -> TextPos {
        TextPos { section, para, offset, cell: Vec::new() }
    }

    fn cell(para: u32, steps: &[(u32, u32, u32)], offset: u32) -> TextPos {
        TextPos {
            section: 0,
            para,
            offset,
            cell: steps.iter().map(|&(control, cell, para)| CellStep { control, cell, para }).collect(),
        }
    }

    #[test]
    fn containers() {
        assert!(same_container(&body(0, 1, 0), &body(0, 9, 3)));
        assert!(!same_container(&body(0, 1, 0), &body(1, 1, 0)));
        assert!(!same_container(&body(0, 1, 0), &cell(1, &[(0, 0, 0)], 0)));
        assert!(same_container(&cell(1, &[(0, 0, 0)], 0), &cell(1, &[(0, 0, 2)], 1)));
        assert!(!same_container(&cell(1, &[(0, 0, 0)], 0), &cell(1, &[(0, 1, 0)], 0)));
        assert!(!same_container(&cell(1, &[(0, 0, 0)], 0), &cell(2, &[(0, 0, 0)], 0)));
        assert!(same_container(&cell(1, &[(0, 0, 1), (0, 0, 0)], 0), &cell(1, &[(0, 0, 1), (0, 0, 3)], 0)));
        assert!(!same_container(&cell(1, &[(0, 0, 1), (0, 0, 0)], 0), &cell(1, &[(0, 0, 2), (0, 0, 0)], 0)));
    }

    #[test]
    fn order() {
        assert_eq!(cmp_pos(&body(0, 1, 5), &body(0, 2, 0)), Ordering::Less);
        assert_eq!(cmp_pos(&body(0, 2, 3), &body(0, 2, 3)), Ordering::Equal);
        assert_eq!(cmp_pos(&cell(1, &[(0, 0, 2)], 0), &cell(1, &[(0, 0, 1)], 9)), Ordering::Greater);
    }
}
