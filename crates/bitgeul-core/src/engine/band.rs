//! 둘러싸기로 놓인 그림이나 도형(여기서는 개체라 한다) 옆의 줄을 배치 끝 한곳에서 맞춘다.
//!
//! rhwp는 본문에 글을 넣고 바꿀 때만 개체를 비켜 가는 줄을 새로 잰다. 그때 개체 옆의 모든 문단을 함께 바꾸고, 잰 줄마다 "rhwp가 잰 줄"
//! 표지(`LineSeg` 비트 31)를 단다. 지우기, 나누기, 합치기, 모양 바꾸기는 줄을 전폭으로 접는다. 그대로 두면 세 가지가 어긋난다.
//! - 용지나 쪽에서 자리를 센 개체는 개체 문단의 표지 없는 줄에서 자리를 셈하므로, 한 번 잰 뒤에는 틀린 자리를 비켜 간다.
//! - 저장본을 다시 읽으면 표지가 없다. rhwp는 표지에 따라 쪽을 다르게 나누므로 화면과 저장본의 쪽이 갈려 저장이 거절될 수 있다.
//! - 고치지 않은 옆 문단의 줄까지 바뀐다.
//!
//! 그래서 글을 고치는 배치마다([`span`]) 고칠 문단 둘레의 문단들을 잡아 두었다가([`Beside`]), 배치 끝에서 고치기 전과 뒤의 자리를 작은 문서에서 따로 재어
//! ([`Bench`]) 맞춘다([`Watched::settle`]). 고치지 않은 문단은 잰 자리가 달라졌을 때만 줄을 바꾸고, 아니면 받은 줄을 그대로 두고 세로로만
//! 민다. 줄 없이 받은 문단(다른 도구가 만든 hwpx)에는 줄을 적지 않는다. 되돌릴 때는 잡아 둔 줄을 그대로 놓는다([`Beside::put`]).
//!
//! 자리차지 표는 개체 옆의 글을 둘로 가른다. 표는 개체 아래로 밀려 그려질 수 있고 줄의 세로 자리에는 표의 높이가 들지 않을 수 있다. 그래서
//! 표 앞과 뒤를 따로 재고, 표가 든 문단과 그 뒤 문단의 자리는 그려진 데서 읽는다. 글 앞이나 뒤에 놓인 개체는 줄을 비키게 하지 않으므로 없는
//! 것으로 보고 잰다.

use std::collections::BTreeMap;
use std::ops::Range;

use rhwp::model::control::{Bookmark, Control};
use rhwp::model::document::{DocInfo, Document, Section};
use rhwp::model::image::Picture;
use rhwp::model::page::{ColumnDef, PageAreas};
use rhwp::model::paragraph::{CharShapeRef, ColumnBreakType, LineSeg, Paragraph};
use rhwp::model::shape::{CommonObjAttr, HorzAlign, HorzRelTo, TextWrap, VertAlign, VertRelTo};
use rhwp::model::style::{Alignment, HeadType, ParaShape};
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::renderer::{format_number, NumberFormat};
use rhwp::DocumentCore;

use super::clash::{self, Area, Look};
use super::deco;
use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::{seg_advance, seg_end, Frame};
use super::host_row::line_of;
use super::journal::EditJournal;
use super::like_saved::{came_bare, came_lines, came_offset, kept, loses_marks, omitted, reopened, writes_lines};
use super::note_make;
use super::place::page_range;
use super::spill;
use crate::protocol::{EditCmd, Placement, TextPos, HU_PER_PX};

/// 한 쪽에 든 문단보다 넉넉한 수.
pub(super) const FAR: usize = 200;

/// 깎인 줄로 볼 너비의 차이(rhwp `row_is_carved_from_box`와 같다).
pub(super) const CARVED: i32 = 200;

/// 한 문단에서 줄의 너비가 이보다 더 다르면 rhwp가 개체를 비킨 줄로 본다(`para_has_mixed_segment_widths`).
const MIXED: i32 = 1_000;

const MADE: u32 = LineSeg::TAG_IMPLEMENTATION_PROPERTY;

/// 글을 고치는 명령이 고치는 본문 문단들: (구역, 처음, 끝). 개체 옆의 줄을 맞추지 않는 명령은 `None`이다. 새 명령이 생기면 여기서 정하도록
/// 갈래를 모두 적는다.
pub(super) fn span(cmd: &EditCmd) -> Option<(u32, u32, u32)> {
    let body = |from: &TextPos, to: &TextPos| (from.cell.is_empty() && to.cell.is_empty()).then_some((from.section, from.para, to.para));
    match cmd {
        cmd if deco::only(cmd) => None,
        EditCmd::InsertText { at, .. }
        | EditCmd::InsertTextAfter { at, .. }
        | EditCmd::SplitParagraph { at }
        | EditCmd::PageBreak { at, .. }
        | EditCmd::PasteRich { at, .. }
        | EditCmd::MakeNote { at, .. }
        | EditCmd::MakeEndnote { at, .. } => body(at, at),
        // 커서가 각주나 미주 안이면 `at`은 그것을 단 문단이다. 표 칸에 달린 각주는 길이 더 깊다.
        EditCmd::DropNote { at, control } | EditCmd::DropEndnote { at, control } => {
            let on_body = at.cell.is_empty() || control.is_none() && at.cell.len() == 1;
            on_body.then_some((at.section, at.para, at.para))
        }
        EditCmd::JoinWithPrevious { at } => body(at, at).map(|(s, _, para)| (s, para.saturating_sub(1), para)),
        EditCmd::DeleteRange { from: start, to: end }
        | EditCmd::ReplaceRange { start, end, .. }
        | EditCmd::FormatChars { start, end, .. }
        | EditCmd::FormatParas { start, end, .. }
        | EditCmd::ApplyStyle { start, end, .. }
        | EditCmd::PasteFormat { start, end, .. }
        | EditCmd::SetBlockKind { start, end, .. } => body(start, end),
        // 글자처럼 넣은 그림은 곧 둘러싸기로 바꾸는 일이 많다. 여기서 맞추면 rhwp가 그 뒤에 새 그림의 옆을 비우지 못하는 문서가 있다.
        EditCmd::InsertPicture { placement: Placement::Inline, .. } => None,
        EditCmd::InsertPicture { at, .. } | EditCmd::InsertBox { at, .. } | EditCmd::TableCreate { at, .. } | EditCmd::TablePasteNew { at, .. } => body(at, at),
        EditCmd::SetPicture { target: r, .. } | EditCmd::ShapePicture { target: r, .. } | EditCmd::PictureCaption { target: r, .. } | EditCmd::DeletePicture { target: r } | EditCmd::TableDelete { table: r } | EditCmd::TableSet { table: r, .. } | EditCmd::TableCaption { table: r, .. } => {
            r.cell.is_empty().then_some((r.section, r.para, r.para))
        }
        // 표 안만 고친다. 표의 높이가 달라져 뒤 문단이 개체 옆에 들거나 나는 것은 맞추지 않는다.
        EditCmd::TableInsertRow { .. }
        | EditCmd::TableInsertCol { .. }
        | EditCmd::TableDeleteRows { .. }
        | EditCmd::TableDeleteCols { .. }
        | EditCmd::TableMerge { .. }
        | EditCmd::TableSplit { .. }
        | EditCmd::TableMoveLine { .. }
        | EditCmd::TableFill { .. }
        | EditCmd::TableBorder { .. }
        | EditCmd::TableAlign { .. }
        | EditCmd::TablePad { .. }
        | EditCmd::TableTitle { .. }
        | EditCmd::TablePaste { .. }
        | EditCmd::TableMove { .. }
        | EditCmd::TableRowHeight { .. }
        | EditCmd::TableEqualize { .. } => None,
        // 용지를 바꾸면 `page_fit`이 구역을 통째로 다시 접는다. 나머지는 머리말·꼬리말과 쪽 번호다.
        EditCmd::SetPage { .. }
        | EditCmd::MakeToc { .. }
        | EditCmd::SetPageNumber { .. }
        | EditCmd::MakeZone { .. }
        | EditCmd::DropZone { .. }
        | EditCmd::SplitOddEven { .. }
        | EditCmd::HideOnFirst { .. }
        | EditCmd::InsertZoneField { .. } => None,
        // 메모는 너비가 없고 줄을 그대로 둔다(`memo_make.rs`). 글상자의 선과 배경도 자리를 바꾸지 않는다.
        EditCmd::SetBox { .. } | EditCmd::AddMemo { .. } | EditCmd::SetMemo { .. } | EditCmd::DropMemo { .. } => None,
        EditCmd::SetLink { .. } | EditCmd::AddBookmark { .. } | EditCmd::DropBookmark { .. } => None,
    }
}

/// 개체나 표를 놓고 바꾸고 지우는 명령. 둘레를 맞추면 글이나 다른 개체가 그림과 새로 겹치는 문서가 있어(`tests/beside_gate.rs`), 맞춘 것과 rhwp가
/// 놓은 것을 그려 보고 고른다([`Watched::weigh`]). 이 명령들은 한 요청에 혼자 온다.
fn places(cmd: &EditCmd) -> Option<Weigh> {
    match cmd {
        // 개체가 새로 옆을 차지하는 일은 rhwp가 놓은 것이 저장본과 더 잘 맞는다. 비켜 주는 일은 맞추지 않으면 옆의 글이 좁은 채로 남는다.
        EditCmd::SetPicture { placement: Some(Placement::Wrap), .. } => Some(Weigh::Better),
        EditCmd::SetPicture { .. } | EditCmd::ShapePicture { .. } | EditCmd::PictureCaption { .. } | EditCmd::DeletePicture { .. } => Some(Weigh::NoWorse),
        EditCmd::InsertPicture { .. } | EditCmd::InsertBox { .. } | EditCmd::TableCreate { .. } | EditCmd::TablePasteNew { .. } | EditCmd::TableDelete { .. } | EditCmd::TableSet { .. } | EditCmd::TableCaption { .. } => Some(Weigh::Better),
        _ => None,
    }
}

/// 맞춘 줄을 언제 쓰는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Weigh {
    /// rhwp가 놓은 것보다 더 겹치지 않으면.
    NoWorse,
    /// 덜 겹칠 때만.
    Better,
}

pub(super) fn common(c: &Control) -> Option<&CommonObjAttr> {
    match c {
        Control::Picture(p) => Some(&p.common),
        Control::Shape(s) => Some(s.common()),
        Control::Table(t) => Some(&t.common),
        Control::Equation(e) => Some(&e.common),
        _ => None,
    }
}

/// 글자처럼 놓이지 않은 개체의 놓임.
fn wrap(c: &Control) -> Option<TextWrap> {
    common(c).filter(|c| !c.treat_as_char).map(|c| c.text_wrap)
}

/// 줄을 비키게 하는 개체인가. rhwp는 그림과 도형만 비켜 간다.
pub(super) fn floats(c: &Control) -> bool {
    matches!(c, Control::Picture(_) | Control::Shape(_)) && matches!(wrap(c), Some(TextWrap::Square | TextWrap::Tight | TextWrap::Through))
}

pub(super) fn hosts(p: &Paragraph) -> bool {
    p.controls.iter().any(floats)
}

/// 제자리를 차지해 앞뒤의 글을 가르는 개체가 있는가.
fn parts(p: &Paragraph) -> bool {
    p.controls.iter().any(|c| wrap(c) == Some(TextWrap::TopAndBottom))
}

/// 가르는 개체 하나가 차지하는 높이: (높이, 위 여백, 아래 여백).
type Wall = (u32, i16, i16);

fn walls_of(p: &Paragraph) -> Vec<Wall> {
    let of = |c: &Control| {
        let (own, apart) = (common(c)?, wrap(c) == Some(TextWrap::TopAndBottom));
        apart.then_some(match c {
            Control::Table(t) => (own.height, t.outer_margin_top, t.outer_margin_bottom),
            _ => (own.height, own.margin.top, own.margin.bottom),
        })
    };
    p.controls.iter().filter_map(of).collect()
}

/// `paras`의 `k`번이, 줄에 적힌 자리로는 어디에 놓이는지 알 수 없는 문단인가: 가르는 개체가 든 문단과 그 바로 뒤.
fn parted(paras: &[Paragraph], k: usize) -> bool {
    parts(&paras[k]) || k.checked_sub(1).is_some_and(|k| parts(&paras[k]))
}

pub(super) fn top(p: &Paragraph) -> Option<i32> {
    p.line_segs.first().map(|l| l.vertical_pos)
}

/// 문단 처음에서 둘러싸기 개체의 아래 끝까지. 세로 자리가 용지에서 센 것이면 실제보다 멀다. 그런 개체가 없으면 `None`이다.
pub(super) fn reach_down(p: &Paragraph) -> Option<i64> {
    let far = |c: &CommonObjAttr| i64::from((c.vertical_offset as i32).max(0)) + i64::from(c.height) + i64::from(c.margin.top) + i64::from(c.margin.bottom);
    p.controls.iter().filter(|c| floats(c)).filter_map(common).map(far).max()
}

/// `para`번 문단이 옆에 놓였을 수 있는 개체의 문단(앞이나 자신). 비켜 가는 자리는 나중에 재므로 넉넉하게 본다.
pub(super) fn host_near(paras: &[Paragraph], para: usize) -> Option<usize> {
    let here = top(paras.get(para)?).map(i64::from);
    for (i, host) in paras[..=para].iter().enumerate().rev().take(FAR) {
        let down = here.zip(top(host)).map(|(here, from)| here - i64::from(from));
        if down.is_some_and(|d| d < 0) {
            // 그 사이에서 쪽이나 단이 바뀌었다.
            return None;
        }
        if let Some(far) = reach_down(host) {
            return down.is_none_or(|d| d < far).then_some(i);
        }
    }
    None
}

/// `para`번 문단의 그림을 넣거나 바꿀 때 rhwp가 줄을 다시 잴 수 있는 첫 문단. rhwp는 앞에서 가장 가까운, 글자처럼 놓이지 않은 그림이나 글이
/// 비켜 가는 도형을 찾아(`control_owns_body_band`) 그 문단부터 다시 잰다. 없으면 `para`다.
pub(super) fn first_redone(paras: &[Paragraph], para: usize) -> usize {
    let owns = |c: &Control| floats(c) || matches!(c, Control::Picture(p) if !p.common.treat_as_char);
    let before = paras.iter().enumerate().take(para).rev().take(FAR);
    before.filter(|(_, p)| p.controls.iter().any(owns)).map(|(k, _)| k).next().unwrap_or(para)
}

/// 본문의 위아래 자리(용지에서 센 HWPUNIT).
pub(super) fn body_rows(section: &Section) -> (i32, i32) {
    let body = PageAreas::from_page_def_for_page(&section.section_def.page_def, 1).body_area;
    (body.top, body.bottom)
}

/// 본문의 너비.
pub(super) fn body_width(section: &Section) -> i32 {
    let body = PageAreas::from_page_def_for_page(&section.section_def.page_def, 1).body_area;
    body.right - body.left
}

/// 글자처럼 놓인 표의 위아래 바깥 여백이 음수인 문단인가. rhwp는 이런 문단에 저장된 줄이 없으면(스스로 잰 줄도 그렇다) 쪽을 나누다 멈춘다
/// (`tac_table_outer_margin_shortfall_px`).
pub(super) fn fragile(p: &Paragraph) -> bool {
    p.controls.iter().any(|c| matches!(c, Control::Table(t) if t.common.treat_as_char && i32::from(t.common.margin.top) + i32::from(t.common.margin.bottom) < 0))
}

/// `first`번 문단과 같은 쪽에 이어진 문단들의 끝(적어도 `last`번까지).
pub(super) fn flow_end(section: &Section, first: usize, last: usize) -> usize {
    let paras = &section.paragraphs;
    let (above, below) = body_rows(section);
    let bottom = top(&paras[first]).map(|t| t.saturating_add(below - above));
    let mut end = seg_end(&paras[last]);
    for (i, p) in paras.iter().enumerate().skip(last + 1) {
        let Some(t) = top(p) else { continue };
        if i - last > FAR || end.is_some_and(|e| t < e) || bottom.is_some_and(|b| t >= b) {
            return i;
        }
        end = seg_end(p);
    }
    paras.len()
}

/// 개체 옆일 수 있는 문단들의 줄 배치. 고치기 전에 잡는다.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Beside {
    section: u32,
    first: u32,
    /// 구역의 문단 수.
    count: usize,
    frames: Vec<Frame>,
    /// 그 뒤 두 쪽 높이만큼의 문단들([`beyond`]). 되돌리는 역연산도 rhwp가 하므로 거기까지 깎일 수 있다.
    beyond: Vec<Frame>,
    /// 바로 뒤 문단의 세로 자리.
    next: Option<i32>,
    /// 그 뒤 문단들이 따로 지닌 받은 자리와 줄의 자리의 차이([`offset`]). 그런 구역이 아니면 비어 있다.
    stored: Vec<Option<i32>>,
    /// 줄에 적힌 세로 자리에 더하면 쪽 맨 위에서 센 자리가 되는 값.
    lift: i32,
    /// 적힌 자리로는 알 수 없는 문단([`parted`])이 그려진 자리.
    drawn: BTreeMap<usize, i32>,
    /// 개체나 표를 놓는 명령이면 맞춘 줄을 쓰는 규칙.
    weigh: Option<Weigh>,
}

impl Beside {
    /// `cmds`가 고칠 본문 문단 가까이에 개체가 있으면 그 둘레를 잡는다. 쪽이 나뉘어 있을 때 부른다.
    pub(super) fn of<'a>(core: &DocumentCore, cmds: impl IntoIterator<Item = &'a EditCmd>) -> Vec<Beside> {
        let mut found: Vec<(u32, usize, usize)> = Vec::new();
        let mut weigh = None;
        for cmd in cmds {
            let Some((s, from, to)) = span(cmd) else { continue };
            weigh = weigh.or(places(cmd));
            let (from, to) = (from as usize, to as usize);
            let inside = |(z, first, end): &(u32, usize, usize)| *z == s && *first <= from && to < *end;
            let Some(section) = core.document().sections.get(s as usize).filter(|_| !found.iter().any(inside)) else { continue };
            let Some(changed) = section.paragraphs.get(from..=to) else { continue };
            // rhwp가 줄을 잰 문서는 세로 자리를 구역의 처음부터 이어 세어, 앞 쪽의 개체도 가까워 보인다.
            let apart = |h: &usize| page_range(core, s, *h as u32).1 < page_range(core, s, from as u32).0;
            let near = host_near(&section.paragraphs, from).filter(|h| *h == from || !apart(h));
            if let Some((first, end)) = (near.is_none() && !hangs(cmd)).then(|| spill::carried(core, s, from, to)).flatten() {
                found.push((s, first, end));
                continue;
            }
            if near.is_none() && !changed.iter().any(hosts) && !hangs(cmd) {
                continue;
            }
            let first = near.map_or(from, |h| h.min(from));
            found.push((s, first, flow_end(section, first, to)));
        }
        found.sort_unstable();
        found.dedup_by(|next, kept| {
            let joined = next.0 == kept.0 && next.1 <= kept.2;
            if joined {
                kept.2 = kept.2.max(next.2);
            }
            joined
        });
        found.into_iter().filter_map(|(s, first, end)| Some(Beside { weigh, ..Beside::seen(core, s, first, end)? })).collect()
    }

    /// 본문의 `at`에 글을 넣기 전.
    pub(super) fn at(core: &DocumentCore, at: &TextPos) -> Option<Beside> {
        Beside::of(core, [&EditCmd::InsertText { at: at.clone(), text: String::new() }]).pop()
    }

    fn seen(core: &DocumentCore, s: u32, first: usize, end: usize) -> Option<Beside> {
        let section = core.document().sections.get(s as usize)?;
        let paras = section.paragraphs.get(first..end)?;
        let host = paras.iter().position(hosts);
        let mut lost = (0..paras.len()).filter(|k| host.is_some_and(|h| h < *k) && parted(paras, *k)).peekable();
        let seats = lost.peek().map(|_| Seats::of(core, s, first..end)).unwrap_or_default();
        let beyond: Vec<Frame> = beyond(section, end).iter().map(Frame::of).collect();
        Some(Beside {
            drawn: lost.filter_map(|k| Some((k, seats.beside(first, paras, k)?))).collect(),
            section: s,
            first: first as u32,
            count: section.paragraphs.len(),
            frames: paras.iter().map(Frame::of).collect(),
            next: section.paragraphs.get(end + beyond.len()).and_then(top),
            stored: if on_axis(section) { section.paragraphs[end + beyond.len()..].iter().map(offset).collect() } else { Vec::new() },
            beyond,
            lift: lift(core, section, s, first),
            weigh: None,
        })
    }

    pub(super) fn holds(&self, at: &TextPos) -> bool {
        at.cell.is_empty() && self.section == at.section && (self.first..self.first + self.frames.len() as u32).contains(&at.para)
    }

    /// 고칠 문단들을 지켜본다(`cmds`를 하는 배치, 또는 다시 하는 배치).
    pub(super) fn watch(&self, core: &DocumentCore) -> Option<Watched> {
        let (first, end) = (self.first as usize, self.first as usize + self.frames.len());
        let was = core.document().sections.get(self.section as usize)?.paragraphs.get(first..end)?.to_vec();
        let now = (self.first..end as u32).map(Some).collect();
        let section = &core.document().sections[self.section as usize];
        Some(Watched { section: self.section, first: self.first, end: end as u32, lift: self.lift, drawn: self.drawn.clone(), now, was: Kept(was), beyond: Kept(beyond(section, end)), weigh: self.weigh })
    }

    /// 되돌린 문단들에 잡아 둔 줄을 그대로 놓고, 뒤 문단을 그만큼 되민다. 다시 재지 않는다.
    pub(super) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let (s, first) = (self.section as usize, self.first as usize);
        let sec = core.document().sections.get(s).filter(|sec| sec.paragraphs.len() == self.count).ok_or_else(EngineError::bad_position)?;
        let frames = || self.frames.iter().chain(&self.beyond);
        let end = first + frames().count();
        let next = sec.paragraphs.get(end).and_then(top);
        let held = |paras: &[Paragraph]| paras.iter().zip(&self.stored).all(|(p, was)| offset(p) == *was);
        if next == self.next && frames().zip(&sec.paragraphs[first..]).all(|(f, p)| f.same(p)) && held(&sec.paragraphs[end..]) {
            return Ok(());
        }
        let paras = &mut core.document_mut().sections[s].paragraphs;
        frames().zip(&mut paras[first..]).for_each(|(f, p)| f.put(p));
        follow(&mut paras[end..], next, self.next);
        for (p, was) in paras[end..].iter_mut().zip(&self.stored) {
            let Some(by) = was.zip(offset(p)).map(|(was, now)| was.saturating_sub(now)) else { continue };
            pull(p, by);
        }
        core.refresh_section_native(s).map_err(rhwp_err("되돌리기: 그림 옆 줄"))
    }
}

/// 개체를 놓거나 바꾸기 전, 구역에서 "rhwp가 잰 줄" 표지가 달린 문단들.
///
/// rhwp는 본문에 개체를 놓을 때 둘러싸기 개체 옆의 받은 줄을 모두 다시 재며 표지를 단다. 한/글이 쓴 hwp에는 표지를 적을 데가 없어 저장본에서는
/// 받은 줄로 읽히고, rhwp는 두 줄을 놓고 쪽을 다르게 나눈다. 꽉 찬 쪽에서는 화면과 저장본의 쪽 수가 갈려 저장이 거절되었다. 그래서 고치지 않은
/// 문단에 새로 달린 표지는 떼어, 화면도 저장본처럼 놓는다(rhwp가 만든 hwp에는 표지가 저장되므로 하지 않는다: `EditJournal::signed`). 개체가 든 문단은 저장할 때 줄을 빼므로(`preserve/hwp.rs`) 그대로 둔다.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Marked {
    section: u32,
    /// 명령이 고치는 문단.
    own: usize,
    marked: Vec<bool>,
    /// 고치기 전에 그 문단이 놓인 쪽들에서 둘러싸기 개체에 겹쳐 있던 넓이(px²).
    clash: f64,
}

impl Marked {
    pub(super) fn of(core: &DocumentCore, cmd: &EditCmd) -> Option<Marked> {
        let (s, own) = match cmd {
            EditCmd::InsertPicture { at, .. } | EditCmd::InsertBox { at, .. } if at.cell.is_empty() => (at.section, at.para),
            EditCmd::SetPicture { target: r, .. } | EditCmd::ShapePicture { target: r, .. } | EditCmd::PictureCaption { target: r, .. } | EditCmd::DeletePicture { target: r } => {
                r.cell.is_empty().then_some((r.section, r.para))?
            }
            _ => return None,
        };
        let paras = &core.document().sections.get(s as usize)?.paragraphs;
        Some(Marked { section: s, own: own as usize, marked: paras.iter().map(marked).collect(), clash: overlap(core, s, own, own) })
    }

    pub(super) fn section(&self) -> u32 {
        self.section
    }

    /// 새로 달린 표지를 뗀다. 그래서 고치기 전보다 둘러싸기 개체와 더 겹치면 도로 붙인다. 바꾸었거나 쪽을 나누어 보았으면 참.
    pub(super) fn settle(&self, core: &mut DocumentCore) -> Result<bool, EngineError> {
        let s = self.section as usize;
        let Some(section) = core.document().sections.get(s).filter(|x| x.paragraphs.len() == self.marked.len()) else { return Ok(false) };
        let fresh: Vec<usize> = section.paragraphs.iter().enumerate().filter(|(i, p)| *i != self.own && !self.marked[*i] && marked(p)).map(|(i, _)| i).collect();
        let (Some(first), Some(last)) = (fresh.first().copied(), fresh.last().copied()) else { return Ok(false) };
        let clash = |core: &mut DocumentCore| -> Result<f64, EngineError> {
            core.end_batch_native().and_then(|_| core.begin_batch_native()).map_err(rhwp_err("옆 줄의 표지: 쪽 나누기"))?;
            Ok(overlap(core, self.section, first as u32, last as u32))
        };
        let theirs: Vec<(Frame, bool)> = fresh.iter().map(|i| &section.paragraphs[*i]).map(|p| (Frame::of(p), p.layout_float_band)).collect();
        let tabled: Vec<bool> = fresh.iter().map(|i| by_table(&section.paragraphs, *i) && !fragile(&section.paragraphs[*i])).collect();
        // `keep`이면 표지를 둔다. 뗄 때는 개체 옆이라는 것도 저장본을 다시 연 것과 같게 한다([`Frame::stamped`]). `bare`이면 표에 딸린 문단의 줄을 비운다.
        type Keep = fn(bool) -> bool;
        let turn = |core: &mut DocumentCore, keep: Keep, bare: bool| {
            let paras = &mut core.document_mut().sections[s].paragraphs;
            for ((i, (t, band)), tabled) in fresh.iter().zip(&theirs).zip(&tabled) {
                if keep(*band) { t.put(&mut paras[*i]) } else { t.clone().stamped(false).put(&mut paras[*i]) };
                if bare && *tabled {
                    paras[*i].line_segs.clear();
                }
            }
            core.refresh_section_native(s).map_err(rhwp_err("옆 줄의 표지"))
        };
        let was = clash(core)?.max(self.clash);
        // 개체 옆의 문단은 하나씩 다시 본다([`keep_beside`]). 표는 rhwp가 스스로 잰 줄이어야 그림 아래로 밀리는데 표지는 저장되지 않으므로, 줄을 비워 다시 열 때도
        // 스스로 재게 한다(`table/create.rs`의 `unline`과 같다).
        let ways: [(Keep, bool); 4] = [(|_| false, false), (|_| false, true), (|band| band, true), (|band| band, false)];
        for (keep, bare) in ways.into_iter().filter(|w| !w.1 || tabled.contains(&true)) {
            turn(core, keep, bare)?;
            if clash(core)? <= was + SLACK {
                return Ok(true);
            }
        }
        turn(core, |_| true, false)?;
        Ok(true)
    }
}

/// 자리를 차지하는 표가 든 문단이거나 그 바로 뒤의 문단인가.
fn by_table(paras: &[Paragraph], i: usize) -> bool {
    paras[i.saturating_sub(1)..=i].iter().any(|p| p.controls.iter().any(|c| matches!(c, Control::Table(t) if !t.common.treat_as_char)))
}

/// 본문 문단들(`first..=last`)이 놓인 쪽들에서 둘러싸기 개체에 겹쳐 그려진 넓이(px²).
fn overlap(core: &DocumentCore, s: u32, first: u32, last: u32) -> f64 {
    let mut sum = [0.0; 3];
    (page_range(core, s, first).0..=page_range(core, s, last).1).for_each(|page| clash::on_page(core, s as usize, page, &mut sum));
    sum.iter().sum()
}

/// `end`번부터 두 쪽 높이만큼의 문단. rhwp는 쪽의 끝을 보지 않고 개체의 높이가 다할 때까지 뒤 문단을 비켜 놓고, 그림 문단의 줄이 모두 rhwp가
/// 잰 것이면 비켜 갈 자리를 그림 문단의 자리만큼 더 아래로 셈한다.
fn beyond(section: &Section, end: usize) -> Vec<Paragraph> {
    let (above, below) = body_rows(section);
    let mut room = 2 * i64::from(below - above);
    let rows = |p: &Paragraph| p.line_segs.iter().map(|l| i64::from(seg_advance(l))).sum::<i64>();
    let within = |p: &&Paragraph| {
        let more = room > 0;
        room -= rows(p);
        more
    };
    section.paragraphs[end..].iter().take(FAR).take_while(within).cloned().collect()
}

/// `first`번 문단의 줄에 적힌 자리에 더하면 쪽 맨 위에서 센 자리가 되는 값. 한/글이 적은 줄은 이미 그 자리다. rhwp가 줄을 잰 문서는 구역의
/// 처음부터 이어 세므로, 화면에 놓인 줄에서 잰다.
pub(super) fn lift(core: &DocumentCore, section: &Section, s: u32, first: usize) -> i32 {
    let (above, below) = body_rows(section);
    let Some(line) = section.paragraphs[first].line_segs.first() else { return 0 };
    if line.tag & MADE == 0 && (0..below - above).contains(&line.vertical_pos) {
        return 0;
    }
    Seats::of(core, s, first..first + 1).0.get(&first).map_or(0, |(_, y)| y - line.vertical_pos)
}

/// 본문 문단들의 첫 줄마다 (문단, 위 자리)를 넘긴다. 자리는 쪽에서 센 HWPUNIT이다.
fn first_lines(node: &RenderNode, section: usize, f: &mut dyn FnMut(usize, i32)) {
    match &node.node_type {
        RenderNodeType::TextLine(l) if l.section_index == Some(section) && l.line_index == Some(0) => {
            l.para_index.into_iter().for_each(|p| f(p, (node.bbox.y * f64::from(HU_PER_PX)).round() as i32));
        }
        // 칸과 글상자의 줄도 자기 순번을 적는다.
        RenderNodeType::Table(_) | RenderNodeType::TextBox | RenderNodeType::Header | RenderNodeType::Footer | RenderNodeType::FootnoteArea => {}
        _ => node.children.iter().for_each(|c| first_lines(c, section, f)),
    }
}

/// 문단들의 첫 줄이 그려진 곳: 문단마다 (쪽, 본문 맨 위에서 센 자리).
#[derive(Default)]
struct Seats(BTreeMap<usize, (u32, i32)>);

/// 다른 쪽에 놓인 문단의 자리: 어느 개체의 아래 끝보다도 멀다.
const ELSEWHERE: i32 = i32::MAX / 2;

impl Seats {
    fn of(core: &DocumentCore, s: u32, paras: Range<usize>) -> Seats {
        let mut seats = Seats::default();
        let Some(section) = core.document().sections.get(s as usize) else { return seats };
        let above = body_rows(section).0;
        let pages = page_range(core, s, paras.start as u32).0..=page_range(core, s, paras.end as u32 - 1).1;
        for page in pages {
            let Ok(tree) = core.build_page_render_tree(page) else { continue };
            first_lines(&tree.root, s as usize, &mut |p, y| {
                if paras.contains(&p) {
                    seats.0.entry(p).or_insert((page, y - above));
                }
            });
        }
        seats
    }

    /// `first`번부터 놓인 `paras`의 `k`번이 그려진 자리. 앞의 개체 문단과 다른 쪽이면 [`ELSEWHERE`]다.
    fn beside(&self, first: usize, paras: &[Paragraph], k: usize) -> Option<i32> {
        let (page, y) = *self.0.get(&(first + k))?;
        let host = paras[..k].iter().rposition(hosts)?;
        let home = self.0.range(first + host..).next()?.1 .0;
        Some(if page == home { y } else { ELSEWHERE })
    }
}

/// 고치기 전의 문단들. rhwp `Paragraph`는 `PartialEq`가 없다. 시험 보기에만 쓰이므로 `Debug` 글로 견준다(`look::Whole`과 같다).
#[derive(Debug, Clone)]
pub(super) struct Kept(pub(super) Vec<Paragraph>);

impl PartialEq for Kept {
    fn eq(&self, o: &Self) -> bool {
        format!("{:?}", self.0) == format!("{:?}", o.0)
    }
}

/// 배치 하나 동안 지켜보는, 개체 둘레의 문단들.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Watched {
    section: u32,
    /// 지금의 자리(`end`는 끝 바로 뒤).
    first: u32,
    end: u32,
    lift: i32,
    drawn: BTreeMap<usize, i32>,
    /// `was`의 문단마다 지금 번호. 사라졌으면 `None`이다.
    now: Vec<Option<u32>>,
    was: Kept,
    /// `end`부터의 문단들([`beyond`]). 개체 옆이 아니므로 재지 않고, rhwp가 줄을 바꾸었으면 도로 놓는다.
    beyond: Kept,
    weigh: Option<Weigh>,
}

impl Watched {
    pub(super) fn section(&self) -> u32 {
        self.section
    }

    /// rhwp가 줄을 바꾸었을 수 있는 문단들.
    pub(super) fn reach(&self) -> (u32, Range<usize>) {
        (self.section, self.first as usize..self.end as usize + self.beyond.0.len())
    }

    /// 둘레가 구역의 첫 문단부터이면, 고치기 전 그 문단에 매긴 자리에 더하면 받은 자리가 되는 값.
    fn first_by(&self) -> Option<i32> {
        let p = self.was.0.first().filter(|_| self.first == 0)?;
        offset(p)
    }

    /// `i`번 문단의 줄 나눔이 배치 전 그대로인가.
    fn stayed(&self, i: usize, p: &Paragraph) -> bool {
        let was = self.now.iter().position(|n| *n == Some(i as u32)).map(|k| &self.was.0[k]);
        let was = was.or_else(|| self.beyond.0.get(i.checked_sub(self.end as usize)?));
        was.is_some_and(|was| cuts(was) == cuts(p))
    }

    /// 새로 잰 줄 가운데, 표지를 떼면 rhwp가 개체 옆의 줄로 보지 않고 단이나 여백에서부터 그려 개체에 겹치는 것을 [`steered`]로 바꾼다. 겹침이 줄 때만
    /// 바꾸고, 그래서 표지가 남아 있던 문단은 표지를 뗀다.
    fn steer(&self, core: &mut DocumentCore, by: &BTreeMap<usize, i32>) -> Result<(), EngineError> {
        let (section, range) = self.reach();
        let s = section as usize;
        let Some(sec) = core.document().sections.get(s) else { return Ok(()) };
        let held = |p: &Paragraph| p.layout_float_band && marked(p);
        let ours = |i: &usize| sec.paragraphs.get(*i).is_some_and(|p| (held(p) || !marked(p)) && !self.stayed(*i, p));
        let led: Vec<(usize, bool, Paragraph)> = range.filter(ours).filter_map(|i| Some((i, held(&sec.paragraphs[i]), steered(core.document(), s, i)?))).collect();
        let clash = |core: &DocumentCore, from: usize, to: usize| {
            let pages = page_range(core, section, from as u32).0..=page_range(core, section, to as u32).1;
            (core.page_count(), pages.map(|page| clash::crowd(&clash::look(core, s, page, None))[1]).sum::<f64>())
        };
        let (Some(first), Some(last)) = (led.first(), led.last()) else { return Ok(()) };
        let clean = clash(core, first.0, last.0).1 <= SLACK;
        for (i, held, led) in led {
            if held {
                unmark(core, section, &[(i, unmarked(&led, by.get(&i).copied()))], None)?;
                continue;
            }
            if clean {
                continue;
            }
            let before = clash(core, i, i);
            if before.1 <= SLACK {
                continue;
            }
            let was = Frame::of(&core.document().sections[s].paragraphs[i]);
            put_lines(core, section, &[(i, Frame::of(&led))])?;
            let after = clash(core, i, i);
            if after.0 != before.0 || after.1 + SLACK > before.1 {
                put_lines(core, section, &[(i, was)])?;
            }
        }
        Ok(())
    }

    /// 최상위 문단 `gone`개가 `at`에서 사라지고 그 자리에 `new`개가 생겼다. 첫 문단이 앞 문단에 합쳐졌으면 그 문단부터 본다.
    pub(super) fn shift(&mut self, section: u32, at: u32, gone: u32, new: u32) {
        if self.section != section {
            return;
        }
        if at > self.end {
            self.beyond.0.truncate((at - self.end) as usize);
            return;
        }
        let past = at + gone;
        let over = (past.saturating_sub(self.end) as usize).min(self.beyond.0.len());
        self.beyond.0.drain(..over);
        let moved = |k: u32| k - gone + new;
        for k in &mut self.now {
            *k = k.filter(|k| !(at..past).contains(k)).map(|k| if k >= past { moved(k) } else { k });
        }
        self.end = moved(self.end.max(past));
        self.first = match self.first {
            first if first >= past => moved(first),
            first if first >= at => at.saturating_sub(1),
            first => first,
        };
    }

    /// 개체 옆의 줄을 맞춘다. 바꾼 것이 있거나 쪽을 나누어 보았으면 `true`를 돌려준다. 개체나 표를 놓은 뒤면 rhwp가 놓은 줄과 견주어 고른다.
    /// `flows`는 배치 끝에서 쪽을 다시 정하는 구역인가이다(`flow.rs`).
    pub(super) fn settle(&self, core: &mut DocumentCore, flows: bool) -> Result<bool, EngineError> {
        let Some(weigh) = self.weigh else { return self.fit(core) };
        let (s, first) = (self.section as usize, self.first as usize);
        let frames = |core: &DocumentCore| core.document().sections[s].paragraphs[first..].iter().map(Frame::of).collect::<Vec<_>>();
        let theirs = frames(core);
        if !self.fit(core)? {
            return Ok(false);
        }
        let ours = frames(core);
        if theirs.iter().zip(&core.document().sections[s].paragraphs[first..]).all(|(f, p)| f.same(p)) {
            return Ok(true);
        }
        let (mine, pages) = (self.clash(core)?, core.page_count());
        // 글상자나 도형이 든 문단이 쪽을 넘으면 rhwp는 개체를 마지막 조각 뒤에 그리므로 겹친 넓이로는 견줄 수 없다. rhwp의 줄은 표지가 있어 저장본에 적히지
        // 않고, 다시 열면 좁게 재어져 화면과 달라진다. 한/글이 그릴 자리에 맞춘 줄을 쓴다.
        let astray = (first..self.end as usize).any(|i| {
            let p = &core.document().sections[s].paragraphs[i];
            let shape = p.controls.iter().any(|c| floats(c) && matches!(c, Control::Shape(_)));
            let (from, to) = if shape { page_range(core, self.section, i as u32) } else { (0, 0) };
            from != to && theirs[i - first].made() && !theirs[i - first].same(p)
        });
        put_frames(core, s, first, &theirs)?;
        let rhwp = self.clash(core)?;
        // 쪽 수가 달라지는 자리에서는 저장본을 다시 열었을 때 쪽이 달리 갈리는 문서가 있다. 쪽을 다시 정하는 구역(`flows`)은 쪽마다 되감겨 저장되므로 그렇지
        // 않다. 그림을 지우거나 옮기거나 둘러싸기를 풀 때(`NoWorse`)는 다른 구역에서도 받는다: 받지 않으면 그림이 떠난 자리에 좁은 줄과 늘어난 쪽이 남는다.
        // rhwp의 줄대로면 글이 그림에 깔리는데 맞춘 줄은 그렇지 않을 때도 받는다.
        let buried = |v: &[f64; 3]| v[1] > SLACK;
        let as_many = flows || pages == core.page_count() || weigh == Weigh::NoWorse || buried(&rhwp) && !buried(&mine);
        // 크게 나아지면 한 가지가 조금 더 겹치는 것(그림 끝이 표에 1px 닿는 따위)은 견딘다.
        let give = SLACK.max((rhwp.iter().sum::<f64>() - mine.iter().sum::<f64>()) / 10.0);
        let no_worse = as_many && mine.iter().zip(&rhwp).all(|(a, b)| *a <= b + give);
        // rhwp의 줄은 표지가 있을 때 그릴 때마다 다시 맞춘 모습으로 보인다. 줄에 적힌 값으로는 그림에 겹치거나 옆이 아닌 문단이 좁을 수 있고,
        // 저장본과 한/글에는 그 값이 간다.
        let less = |rhwp: &[f64; 3]| mine.iter().sum::<f64>() + SLACK < rhwp.iter().sum();
        let mut better = no_worse && (weigh == Weigh::NoWorse || less(&rhwp) || theirs.iter().zip(&ours).any(|(t, o)| t.pinches(o)));
        if no_worse && !better && theirs.iter().any(Frame::made) {
            put_frames(core, s, first, &theirs.iter().map(|f| f.clone().stamped(false)).collect::<Vec<_>>())?;
            better = less(&self.clash(core)?);
        }
        better |= as_many && astray;
        put_frames(core, s, first, if better { &ours } else { &theirs })?;
        // 쪽 수 때문에 맞춘 줄을 쓰지 못하는데 rhwp의 줄이 더 겹치면, 새로 잰 줄에 표지를 달아 본다. 앞 명령의 끝에서 표지를 뗀 줄(`keep_own`)은 rhwp가 받은
        // 줄로 보고 옆을 다시 재지 않는다. 앱은 그림을 글자처럼 넣은 뒤 둘러싸기로 바꾼다.
        if !better && less(&rhwp) {
            let paras = &core.document().sections[s].paragraphs[first..];
            let again: Vec<Frame> = paras.iter().map(|p| Frame::of(p).stamped(marked(p) || !p.layout_space_metrics.is_empty())).collect();
            put_frames(core, s, first, &again)?;
            let turned = self.clash(core)?;
            if worse(&rhwp, &turned) || turned.iter().sum::<f64>() + SLACK >= rhwp.iter().sum() {
                put_frames(core, s, first, &theirs)?;
            }
        }
        Ok(true)
    }

    /// 쪽을 나누어, 둘레가 놓인 쪽들에서 둘러싸기 개체에 겹쳐 그려진 [표, 글줄, 다른 개체]의 넓이(px²)를 잰다.
    fn clash(&self, core: &mut DocumentCore) -> Result<[f64; 3], EngineError> {
        core.end_batch_native().and_then(|_| core.begin_batch_native()).map_err(rhwp_err("그림 옆 줄 견주기: 쪽 나누기"))?;
        let (from, to) = (page_range(core, self.section, self.first).0, page_range(core, self.section, self.end.saturating_sub(1).max(self.first)).1);
        let mut sum = [0.0; 3];
        for page in from..=to {
            clash::on_page(core, self.section as usize, page, &mut sum);
        }
        Ok(sum)
    }

    fn fit(&self, core: &mut DocumentCore) -> Result<bool, EngineError> {
        let (s, first, end) = (self.section as usize, self.first as usize, self.end as usize);
        let section = core.document().sections.get(s).ok_or_else(EngineError::bad_position)?;
        let live = section.paragraphs.get(first..end).ok_or_else(EngineError::bad_position)?;
        let was = &self.was.0;
        let origin = |k: usize| self.now.iter().position(|n| *n == Some((first + k) as u32));
        let whole = live.len() == was.len();
        let spilled = self.spilled(&section.paragraphs);
        if whole && spilled == 0 && live.iter().zip(was).enumerate().all(|(k, (p, was))| origin(k) == Some(k) && same_words(was, p) && Frame::of(was).same(p)) {
            return Ok(false);
        }
        if !live.iter().chain(was).any(hosts) {
            return Ok(false);
        }
        let Some(mut before) = Bench::of(core, s, first, was) else { return Ok(false) };
        let Some(mut after) = Bench::of(core, s, first, live) else { return Ok(false) };
        let mut lift = self.lift;
        for (b, p) in was.iter().enumerate() {
            let (at, drawn) = (top(p).map(|t| t.saturating_add(lift)), self.drawn.get(&b));
            if let Some((t, y)) = top(p).zip(drawn).filter(|_| before.unsure(b, at)) {
                lift = y.saturating_sub(t);
            }
            before.measure(b, if before.unsure(b, at) { drawn.copied() } else { at });
        }
        let mut settled = live.to_vec();
        // 앞 문단과의 틈: 받은 문서에서 이웃이던 두 문단은 받은 틈 그대로다. 문단 모양이 바뀌었으면 위아래 간격도 바뀌었을 수 있다.
        let shapes: Vec<u16> = settled.iter().map(|p| p.para_shape_id).collect();
        // 가르는 개체가 없어졌거나 달라졌으면 받은 틈에 그 높이가 들어 있을 수 있다. 그때는 rhwp가 이은 틈을 쓴다.
        let walls: Vec<Vec<Wall>> = settled.iter().map(walls_of).collect();
        let looks = |k: usize, b: usize| shapes[k] == was[b].para_shape_id && walls[k] == walls_of(&was[b]);
        let gap = |k: usize| {
            let (a, b) = (origin(k.checked_sub(1)?)?, origin(k)?);
            let next = a + 1 == b && looks(k - 1, a) && looks(k, b);
            next.then(|| Some(top(&was[b])?.saturating_sub(seg_end(&was[a])?))).flatten()
        };
        // 받은 줄에는 rhwp가 잰 줄이라는 표지가 없다. 새로 잰 줄도 둘레에 받은 줄이 있으면 표지를 달지 않는다.
        let made = !was.iter().flat_map(|p| &p.line_segs).any(|l| l.tag & MADE == 0);
        // 바로 앞 줄 있는 문단의 끝: (맞추기 전, 맞춘 뒤).
        let mut prev: Option<(i32, i32)> = None;
        let (mut lift, mut drew) = (self.lift, false);
        for k in 0..settled.len() {
            let old = origin(k).map(|b| (b, &was[b]));
            // 줄 없이 받은 문단은 rhwp가 열 때마다 스스로 놓는다. 고치지 않았으면 줄을 적지 않는다: 저장본에는 없는 줄이라 쪽이 갈린다.
            if let Some((_, bare)) = old.filter(|(_, was)| was.line_segs.is_empty() && same_words(was, &settled[k])) {
                Frame::of(bare).put(&mut settled[k]);
            }
            let Some(was_top) = top(&settled[k]) else {
                after.measure(k, None);
                continue;
            };
            let was_end = seg_end(&settled[k]).unwrap_or(was_top);
            let to = match prev {
                None => was_top,
                Some((old, new)) => match gap(k).unwrap_or(was_top.saturating_sub(old)) {
                    // 새 쪽이나 단에서 시작한다.
                    g if g < 0 || was_top < old => was_top,
                    g => new.saturating_add(g),
                },
            };
            // 개체의 자리는 개체 문단이 놓일 자리에서 셈하므로, 앞 문단들의 줄을 다 정한 뒤에 잰다.
            let mut at = Some(to.saturating_add(lift));
            if after.unsure(k, at) {
                at = None;
                if after.drawable(k) {
                    at = self.draw(core, &settled[..k], to)?.beside(first, &settled, k);
                    drew = true;
                }
                lift = at.map_or(lift, |y| y.saturating_sub(to));
            }
            after.measure(k, at);
            let p = &mut settled[k];
            if let Some(row) = choose(p, k, old, &before, &mut after, made, self.weigh.is_some()) {
                row.put(p);
            }
            slide(p, to);
            prev = Some((was_end, seg_end(p).unwrap_or(to)));
        }
        let paras = &mut core.document_mut().sections[s].paragraphs;
        let (head, rest) = paras.split_at_mut(end);
        let changed = spilled > 0 || settled.iter().zip(&head[first..]).any(|(new, old)| !Frame::of(new).same(old));
        if changed {
            head[first..].iter_mut().zip(&settled).for_each(|(p, new)| Frame::of(new).put(p));
        }
        if let Some((old, new)) = prev {
            let (spilt, rest) = rest.split_at_mut(spilled);
            // 도로 놓은 문단들은 받은 자리에서, 그 뒤는 rhwp가 이은 자리에서 민다.
            let last = |list: &[Paragraph], end: i32| list.iter().rev().find_map(seg_end).unwrap_or(end);
            let from = last(spilt, old);
            spilt.iter_mut().zip(&self.beyond.0).for_each(|(p, was)| Frame::of(was).put(p));
            follow(spilt, Some(last(was, new)), Some(new));
            let to = last(spilt, new);
            follow(rest, Some(from), Some(to));
        }
        if changed {
            core.refresh_section_native(s).map_err(rhwp_err("그림 옆 줄 맞추기"))?;
        }
        Ok(changed || drew)
    }

    /// [`beyond`]에서 rhwp가 줄이나 쪽 나눔을 바꾼 문단까지의 수. 세로로 밀기만 했으면 0이다.
    fn spilled(&self, paras: &[Paragraph]) -> usize {
        let end = self.end as usize;
        let flat = |p: &Paragraph| p.line_segs.iter().map(|l| LineSeg { vertical_pos: l.vertical_pos - p.line_segs[0].vertical_pos, ..l.clone() }).collect::<Vec<_>>();
        let gap = |before: Option<&Paragraph>, p: &Paragraph| Some(top(p)?.saturating_sub(seg_end(before?)?));
        let mut spilled = 0;
        let mut prev = (self.was.0.last(), end.checked_sub(1).and_then(|k| paras.get(k)));
        for (k, (was, now)) in self.beyond.0.iter().zip(paras.get(end..).unwrap_or_default()).enumerate() {
            if !same_words(was, now) {
                break;
            }
            // 새 쪽에서 시작하던 문단은 앞 문단의 끝이 달라져도 그 자리다.
            let turned = |g: Option<i32>| g.is_some_and(|g| g < 0);
            let (a, b) = (gap(prev.0, was), gap(prev.1, now));
            if flat(was) != flat(now) || turned(a) != turned(b) || !turned(a) && a != b && k > 0 {
                spilled = k + 1;
            }
            prev = (Some(was), Some(now));
        }
        spilled
    }

    /// 앞 문단들(`ready`)을 정한 대로 놓고 다음 문단을 `to`에 이은 뒤 쪽을 나누어, 문단들이 그려진 자리를 본다.
    fn draw(&self, core: &mut DocumentCore, ready: &[Paragraph], to: i32) -> Result<Seats, EngineError> {
        let (s, first, end) = (self.section as usize, self.first as usize, self.end as usize);
        let paras = &mut core.document_mut().sections[s].paragraphs[first..end];
        let (head, rest) = paras.split_at_mut(ready.len());
        head.iter_mut().zip(ready).for_each(|(p, new)| Frame::of(new).put(p));
        let by = to.saturating_sub(rest.first().and_then(top).unwrap_or(to));
        rest.iter_mut().filter_map(|p| Some((top(p)?.saturating_add(by), p))).for_each(|(y, p)| slide(p, y));
        core.refresh_section_native(s)
            .and_then(|()| core.end_batch_native())
            .and_then(|_| core.begin_batch_native())
            .map_err(rhwp_err("그림 옆 줄 맞추기: 쪽 나누기"))?;
        Ok(Seats::of(core, self.section, first..end))
    }
}

/// 개체를 비켜 가는 문단들(`bands`의 둘레)의 줄에서 "rhwp가 잰 줄" 표지를 떼어, 화면의 줄이 저장본에 적히게 한다. 쪽이 나뉘어 있을 때
/// 부르고, 바꾼 구역은 쪽을 다시 나눈다.
///
/// 표지가 달린 줄은 저장본에 남지 않는다: hwpx에는 rhwp가 적지 않고, 한/글이 쓴 hwp에서는 그림이 든 문단이면 병합이 뺀다(`preserve/hwp.rs`의
/// `rewrite_how`). 줄이 없는 문단은 다시 열 때 rhwp가 새로 재는데, 번호나 개요, 글머리표가 붙은 문단과 쪽의 끝이나 뒤쪽에 놓인 문단에서는 개체를
/// 비키지 않아 글이 그림 밑에 깔린다. rhwp가 만든 hwp에는 표지째 저장되지만, 다시 열면 개체 옆이라는 것(`layout_float_band`)을 잃어 마찬가지다.
pub(super) fn keep_beside(core: &mut DocumentCore, journal: &EditJournal, bands: &[Watched], own: &[TextPos]) -> Result<(), EngineError> {
    // 줄이 하나도 없이 온 hwp에서는 글을 고치지 않은 이웃의 줄이 저장본에 적히지 않는다. 그림 문단의 줄만 적히면 rhwp가 다시 열 때 이웃을 개체 옆으로
    // 재지 않으므로 모두 두고 다시 재게 한다.
    let alone = |s: u32| loses_marks(journal, s) && !journal.lined.contains_key(&s);
    for band in bands.iter().filter(|b| !journal.refolded(b.section) && !journal.flat.contains(&b.section) && !alone(b.section)) {
        let by = write_band(core, journal, band)?;
        if !journal.hwpx || journal.lined.contains_key(&band.section) {
            band.steer(core, &by)?;
        }
    }
    let apart = own.iter().filter(|at| journal.hwpx && !bands.iter().any(|b| b.section == at.section) && !journal.refolded(at.section));
    let mut first: BTreeMap<u32, u32> = BTreeMap::new();
    for at in apart {
        first.entry(at.section).and_modify(|p| *p = at.para.min(*p)).or_insert(at.para);
    }
    for (section, para) in first {
        let Some(sec) = core.document().sections.get(section as usize).filter(|sec| on_axis(sec)) else { continue };
        let was: Vec<(usize, Frame)> = sec.paragraphs.iter().map(Frame::of).enumerate().collect();
        let turn = next_page(core, section, para as usize).filter(|t| t.1);
        if !rejoin(core, journal, section, para as usize, None) {
            continue;
        }
        put_lines(core, section, &[])?;
        // 화면은 그 문단에서 새 쪽을 시작하는데, 이어 적으면 다시 연 rhwp는 새 쪽으로 보지 않는다. 받은 자리대로 둔다.
        let starts = |core: &DocumentCore, i: usize| i.checked_sub(1).is_some_and(|k| page_range(core, section, k as u32) != page_range(core, section, i as u32));
        if turn.is_some_and(|(i, _)| starts(core, i)) && next_page(core, section, para as usize).is_some_and(|t| !t.1) {
            put_lines(core, section, &was)?;
        }
    }
    Ok(())
}

/// `first`번 뒤에서 처음으로, 받은 자리가 쪽의 처음(0)인 문단. rhwp가 다시 열 때 거기서 새 쪽을 시작하는지도 준다: 앞 쪽의 글이 본문 안에서 끝나야 그렇게 본다
/// (`source_plain_reset`).
fn next_page(core: &DocumentCore, section: u32, first: usize) -> Option<(usize, bool)> {
    let doc = core.document();
    let sec = &doc.sections[section as usize];
    let stored = |p: &Paragraph| p.source_line_seg_vertical_pos.as_ref().and_then(|v| v.first().copied().zip(v.last().copied()));
    let (i, _) = sec.paragraphs.iter().enumerate().skip(first + 1).find(|(_, p)| stored(p).is_some_and(|v| v.0 == 0))?;
    let before = &sec.paragraphs[i - 1];
    let end = stored(before)?.1.saturating_add(before.line_segs.last()?.line_height);
    let (above, below) = body_rows(sec);
    (!breaks(doc, &sec.paragraphs[i])).then_some((i, end <= below - above))
}

/// 둘레 `band` 하나의 [`keep_beside`]. 줄을 적으려 한 문단마다, 줄의 자리에 더하면 받은 자리가 되는 값을 돌려준다([`on_axis`]인 구역에서만).
fn write_band(core: &mut DocumentCore, journal: &EditJournal, band: &Watched) -> Result<BTreeMap<usize, i32>, EngineError> {
    let (section, range) = band.reach();
    let mut by: BTreeMap<usize, i32> = BTreeMap::new();
    let Some(sec) = core.document().sections.get(section as usize) else { return Ok(by) };
    // 이런 구역에서는 rhwp가 받은 줄의 자리가 없는 줄을 적지 않는다(`body_uses_source_line_frames`).
    let axis = journal.hwpx && on_axis(sec);
    // 받을 때 개체를 비켜 가던 문단이 그 옆을 벗어나 다시 넓어졌으면 그 줄도 적는다. 적지 않으면 저장본에는 받은 좁은 줄이 남는다.
    let lost = |i: usize, p: &Paragraph| p.layout_float_band && marked(p) || axis && p.source_line_seg_vertical_pos.is_none() && !marked(p) && (dodges(p) || narrow(came_lines(journal, section, i as u32)) || short(core.document(), section as usize, p));
    let found: Vec<usize> = range.clone().filter(|i| sec.paragraphs.get(*i).is_some_and(|p| lost(*i, p))).collect();
    if axis {
        by = found.iter().map(|i| (*i, band.first_by().filter(|_| *i == 0).unwrap_or_else(|| to_received(core, sec, section, *i)))).collect();
        if rejoin(core, journal, section, range.start, Some(&mut by)) {
            put_lines(core, section, &[])?;
        }
    }
    let Some(sec) = core.document().sections.get(section as usize).filter(|_| !found.is_empty()) else { return Ok(by) };
    let bare: Vec<(usize, Frame)> = found.into_iter().map(|i| (i, unmarked(&sec.paragraphs[i], by.get(&i).copied()))).collect();
    // 표지가 없으면 rhwp가 달리 그리는 문단이 있다(그림 양쪽으로 갈린 줄 따위). 보이는 것이 달라지면 그대로 둔다. 줄이 적힌 문단이 하나도 없는
    // hwpx에서는 개체 옆의 줄을 다 적거나 하나도 적지 않는다: 하나라도 적혀 있으면 rhwp가 다시 열 때 나머지를 개체 옆으로 재지 않는다.
    if unmark(core, section, &bare, None)? {
        return Ok(by);
    }
    if bare.len() > 1 && (!journal.hwpx || journal.lined.contains_key(&section)) {
        for one in &bare {
            unmark(core, section, std::slice::from_ref(one), None)?;
        }
    }
    // 쪽 수가 달라져 물린 줄이 있는데 저장본의 쪽 수는 적었을 때와 같으면 적는다.
    let as_saved = |core: &mut DocumentCore| reopened(core, journal, section).is_some_and(|r| r.page_count() == core.page_count());
    if journal.hwpx && !as_saved(core) {
        let was: Vec<(usize, Frame)> = bare.iter().map(|(i, _)| (*i, Frame::of(&core.document().sections[section as usize].paragraphs[*i]))).collect();
        put_lines(core, section, &bare)?;
        if !as_saved(core) {
            put_lines(core, section, &was)?;
        }
    }
    Ok(by)
}

/// 명령이 가리킨 문단들(`own`)의 줄도 화면대로 저장본에 적히게 표지를 뗀다. 떼어서 쪽 수가 달라지거나 더 겹치는 본문 문단은 그대로 둔다([`unmark`]).
/// - 글 없이 개체와 각주나 미주만 있는 문단: 줄이 없으면 다시 연 rhwp가 주 번호를 그리지 않거나 문단의 높이를 0으로 센다.
/// - 글자처럼 놓인 그림이나 도형이 든 hwp 문단(`objects`: 개체나 주를 다루는 명령일 때만 본다): 병합이 줄을 빼면(`rewrite_how`) 다시 열 때 그 줄의
///   글이 몇 px 위에 놓이고, 뒤의 쪽이 달라져 저장이 거절되기도 한다.
pub(super) fn keep_own(core: &mut DocumentCore, journal: &EditJournal, own: &[TextPos], objects: bool) -> Result<(), EngineError> {
    let drawn = |c: &Control| matches!(c, Control::Picture(_) | Control::Shape(_));
    let note = |c: &Control| matches!(c, Control::Footnote(_) | Control::Endnote(_));
    let lone = |p: &Paragraph| p.text.is_empty() && p.controls.iter().any(note) && p.controls.iter().any(|c| drawn(c) || matches!(c, Control::Table(_)));
    for at in own.iter().filter(|at| !journal.flat.contains(&at.section) && !journal.refolded(at.section)) {
        let (section, para) = (at.section, at.para);
        if !at.cell.is_empty() {
            // hwp에서는 칸의 줄이 저장본에 남는다.
            if let Some(p) = note_make::host_mut(core, at).ok().filter(|p| journal.hwpx && marked(p) && lone(p)) {
                let bare = Frame::of(p).stamped(false);
                bare.put(p);
                put_lines(core, section, &[])?;
            }
            continue;
        }
        let Some(sec) = core.document().sections.get(section as usize) else { continue };
        let Some(p) = sec.paragraphs.get(para as usize).filter(|p| !(p.layout_float_band && marked(p)) && !p.line_segs.is_empty()) else { continue };
        // 자리를 차지하는 표 바로 뒤의 문단은 표지에 따라 표에서 떨어지는 거리가 다르다. 저장본처럼 둔다: 표지 없이 적히는 줄이면 떼고(새 표를 만들 때는
        // `table/create.rs`의 `unline`이 뗀다), 너비를 셈하지 않은 탭이 있어 rhwp가 줄을 적지 않으면 단다.
        let below = (para as usize).checked_sub(1).is_some_and(|i| sec.paragraphs[i].controls.iter().any(|c| matches!(c, Control::Table(t) if !t.common.treat_as_char)));
        if below && marked(p) != omitted(p) && !came_bare(journal, section, para) && (loses_marks(journal, section) || writes_lines(journal, section, sec)) {
            let turned = Frame::of(p).stamped(omitted(p));
            put_lines(core, section, &[(para as usize, turned)])?;
            continue;
        }
        if !marked(p) {
            continue;
        }
        let row = objects && !journal.hwpx && !journal.signed.contains(&section) && p.controls.iter().any(|c| drawn(c) && common(c).is_some_and(|c| c.treat_as_char));
        // 줄이 적힌 문단이 하나도 없는 문서에 하나를 적으면 rhwp가 다시 열 때 나머지를 개체 옆으로 재지 않는다.
        let alone = !journal.lined.contains_key(&section);
        if !(lone(p) || row) || alone && sec.paragraphs.iter().any(|p| p.layout_float_band && marked(p)) {
            continue;
        }
        let bare = unmarked(p, (journal.hwpx && on_axis(sec)).then(|| to_received(core, sec, section, para as usize)));
        unmark(core, section, &[(para as usize, bare)], Some(para as usize))?;
    }
    Ok(())
}

/// 문단의 줄 배치에서 표지를 뗀 것. 받은 줄의 자리를 따로 지닌 구역([`on_axis`])이면 줄의 자리에 `by`를 더한 자리도 적는다.
fn unmarked(p: &Paragraph, by: Option<i32>) -> Frame {
    let mut p = p.clone();
    Frame::of(&p).stamped(false).put(&mut p);
    if let Some(by) = by {
        p.source_line_seg_vertical_pos = Some(p.line_segs.iter().map(|l| l.vertical_pos.saturating_add(by)).collect());
    }
    Frame::of(&p)
}

/// `i`번 문단의 개체 옆 줄을, rhwp가 표지 없이도 적힌 자리에 그리게 조금 줄인 것. rhwp는 줄이 단의 처음이나 끝에 닿지 않고 문단 안에서 줄의 너비가 1,000 넘게
/// 다를 때만 개체를 비킨 줄로 본다(`precomputed_body_wrap_line`). 단의 끝에 닿는 오른쪽 줄은 0.7mm 앞에서 끝내고, 줄이 모두 같은 너비면 글이 짧은
/// 마지막 줄을 줄인다. 어느 쪽도 한/글에서 글의 자리가 거의 달라지지 않는다. 그렇게 할 수 없으면 `None`이다.
fn steered(doc: &Document, s: usize, i: usize) -> Option<Paragraph> {
    let paras = &doc.sections[s].paragraphs;
    let end = |l: &LineSeg| l.column_start.saturating_add(l.segment_width);
    let edge = paras.iter().flat_map(|p| &p.line_segs).map(end).max()?;
    let mut p = paras[i].clone();
    let shape = doc.doc_info.para_shapes.get(usize::from(p.para_shape_id))?;
    let (left, right) = (shape.margin_left / 2, edge - shape.margin_right / 2);
    if !p.line_segs.iter().any(|l| l.column_start > left + CARVED || end(l) + CARVED < right) {
        return None;
    }
    for l in p.line_segs.iter_mut().filter(|l| l.column_start > left + CARVED && l.segment_width > 2 * CARVED && l.column_start + l.segment_width + CARVED >= edge) {
        l.segment_width = edge - CARVED - 1 - l.column_start;
    }
    let widths = |p: &Paragraph| p.line_segs.iter().map(|l| l.segment_width).fold((i32::MAX, 0), |(a, b), w| (a.min(w), b.max(w)));
    let (least, most) = widths(&p);
    if most - least <= MIXED {
        let [.., _, last] = p.line_segs.as_slice() else { return None };
        // 너비를 넉넉히 셈한다. 탭과 글자처럼 놓인 개체의 너비는 알지 못한다.
        let unknown = p.text.contains('\t') || p.controls.iter().filter_map(common).any(|c| c.treat_as_char);
        let size = |c: char| i64::from(last.text_height) * if c.is_ascii() { 6 } else { 10 } / 10;
        let words: i64 = p.text.chars().zip(&p.char_offsets).filter(|(_, at)| **at >= last.text_start).map(|(c, _)| size(c)).sum();
        let narrow = least - MIXED - 1;
        if unknown || words > i64::from(narrow) || !matches!(shape.alignment, Alignment::Justify | Alignment::Left) {
            return None;
        }
        p.line_segs.last_mut()?.segment_width = narrow;
    }
    Some(p)
}

/// 받은 줄의 자리를 따로 지닌 구역인가. rhwp는 줄 없는 본문 문단이 섞인 hwpx를 열 때 구역 전체의 자리를 새로 매기고 받은 자리를 옆에 적어 둔다.
pub(super) fn on_axis(section: &Section) -> bool {
    section.paragraphs.iter().any(|p| p.source_line_seg_vertical_pos.is_some() || p.rebuilt_source_line_frame)
}

/// 문단들에 줄 배치 `bare`를 놓고 쪽을 다시 나눈다. 쪽 수가 달라지거나, 그 문단들이 있는 쪽의 모습이 달라지면서 글끼리, 글과 개체, 개체끼리 더 겹치면 물리고
/// `false`를 돌려준다. 더 겹치지 않으면 몇 px 옮겨져도 받는다: 물리면 줄이 저장본에 적히지 않아, 다시 열 때 글이 화면과 다른 자리에 놓이거나 개체 밑에
/// 깔린다.
fn unmark(core: &mut DocumentCore, section: u32, bare: &[(usize, Frame)], own: Option<usize>) -> Result<bool, EngineError> {
    let (Some((from, _)), Some((to, _))) = (bare.first(), bare.last()) else { return Ok(true) };
    let s = section as usize;
    let pages = page_range(core, section, *from as u32).0..=page_range(core, section, *to as u32).1;
    let look = |core: &DocumentCore| (core.page_count(), pages.clone().map(|p| clash::look(core, s, p, own)).collect::<Vec<_>>());
    let was: Vec<(usize, Frame)> = bare.iter().map(|(i, _)| (*i, Frame::of(&core.document().sections[s].paragraphs[*i]))).collect();
    let before = look(core);
    put_lines(core, section, bare)?;
    let after = look(core);
    let near = |a: &[f64; 4], b: &[f64; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.0);
    let alike = |a: &[Area], b: &[Area]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b));
    let clear = |a: &Look, b: &Look| clash::crowd(a).iter().zip(clash::crowd(b)).all(|(a, b)| b <= a + SLACK);
    let same = before.0 == after.0 && before.1.iter().zip(&after.1).all(|(a, b)| alike(&a.places, &b.places) || clear(a, b));
    if !same {
        put_lines(core, section, &was)?;
    }
    Ok(same)
}

/// 문단들에 줄 배치를 놓고 쪽을 다시 나눈다.
fn put_lines(core: &mut DocumentCore, section: u32, frames: &[(usize, Frame)]) -> Result<(), EngineError> {
    let s = section as usize;
    let paras = &mut core.document_mut().sections[s].paragraphs;
    frames.iter().for_each(|(i, f)| f.put(&mut paras[*i]));
    core.begin_batch_native().map_err(rhwp_err("그림 옆 줄 남기기: 배치"))?;
    let done = core.refresh_section_native(s).map_err(rhwp_err("그림 옆 줄 남기기"));
    core.end_batch_native().map_err(rhwp_err("그림 옆 줄 남기기: 쪽 나누기"))?;
    done.map(drop)
}

/// 개체가 들었거나 개체를 비켜 좁아진 줄이 있는가.
fn dodges(p: &Paragraph) -> bool {
    p.controls.iter().any(floats) || narrow(&p.line_segs)
}

/// 개체를 비켜 좁아진 줄이 있는가.
fn narrow(lines: &[LineSeg]) -> bool {
    let wide = lines.iter().map(|l| l.segment_width).max();
    lines.iter().any(|l| l.column_start > 0 || Some(l.segment_width) != wide)
}

/// 줄이 모두 오른쪽 개체 앞에서 끝나는가.
fn short(doc: &Document, s: usize, p: &Paragraph) -> bool {
    let end = |l: &LineSeg| l.column_start.saturating_add(l.segment_width);
    let edge = doc.sections[s].paragraphs.iter().flat_map(|p| &p.line_segs).map(end).max().unwrap_or(0);
    let right = doc.doc_info.para_shapes.get(usize::from(p.para_shape_id)).map_or(0, |x| x.margin_right / 2);
    !p.line_segs.is_empty() && p.line_segs.iter().all(|l| end(l) + CARVED < edge - right)
}

/// 줄의 자리에 더하면 따로 지닌 받은 자리(`source_line_seg_vertical_pos`)가 되는 값.
pub(super) fn offset(p: &Paragraph) -> Option<i32> {
    Some(p.source_line_seg_vertical_pos.as_ref()?.first()?.saturating_sub(top(p)?))
}

/// 저장본에 줄이 적힐 문단 하나([`rejoin`]).
struct Laid {
    at: usize,
    /// 줄의 자리에 더하면 저장본에 적힐 자리가 되는 값.
    by: i32,
    /// 저장본에 적힐 자리로 센 줄의 끝.
    end: i32,
    /// 받을 때의 `by`보다 더 옮겨진 만큼. 받은 문단이 아니면 없다.
    own: Option<i32>,
}

/// `first`번부터의 문단들이 따로 지닌 받은 자리를, 저장본에 줄이 적힐 앞 문단에 잇는다. `found`는 곧 줄이 적힐 문단들과, 줄의 자리에 더하면 적을 자리가 되는
/// 값이다. 이 값도 앞 문단에 잇는다. 바꾼 것이 있으면 참.
///
/// rhwp는 그림을 글자처럼 넣은 뒤 뒤 문단들의 줄만 밀고 받은 자리는 두는데, 둘러싸기로 바꾸거나 되돌리면 우리가 둘을 함께 민다([`slide`]). 저장본에는 받은
/// 자리가 적힌다. rhwp가 다시 열 때 바로 뒤 문단은 받은 자리의 틈만큼 띄우고, 줄 없는 문단이 사이에 있으면 그 높이와 틈 가운데 큰 쪽만큼 띄우며, 앞 문단보다
/// 위면 새 쪽을 시작한다. 그래서 틈을 화면의 틈과 같게 한다. `found`가 없으면(둘레에 개체가 없는 명령) 줄 없는 문단 뒤의 틈은 화면의 틈을 넘을 때만 고친다.
fn rejoin(core: &mut DocumentCore, journal: &EditJournal, section: u32, first: usize, mut found: Option<&mut BTreeMap<usize, i32>>) -> bool {
    let laid = |i: usize, p: &Paragraph, found: Option<i32>| {
        let last = p.line_segs.last()?;
        if let Some(y) = p.source_line_seg_vertical_pos.as_ref().and_then(|v| v.last()) {
            let own = offset(p).zip(came_offset(journal, section, i as u32)).map(|(now, came)| now.saturating_sub(came));
            return Some(Laid { at: i, by: y.saturating_sub(last.vertical_pos), end: y.saturating_add(seg_advance(last)), own });
        }
        if let Some(by) = found {
            return Some(Laid { at: i, by, end: seg_end(p)?.saturating_add(by), own: None });
        }
        // 줄만 다시 재어졌으면 저장이 받은 줄을 그대로 둔다.
        let (lines, by) = kept(journal, section, i as u32, p).and_then(|(lines, by)| Some((lines, by?)))?;
        let (a, b) = if turns(p) < p.line_segs.len() { (lines.last()?, last) } else { (lines.first()?, p.line_segs.first()?) };
        let end = lines.last()?;
        let now = a.vertical_pos.saturating_add(by).saturating_sub(b.vertical_pos);
        Some(Laid { at: i, by: now, end: end.vertical_pos.saturating_add(by).saturating_add(seg_advance(end)), own: Some(now.saturating_sub(by)) })
    };
    let doc = core.document();
    // 받을 때부터 쪽을 나눈 문단. 지금 나눈 문단의 받은 자리는 앞 쪽에서 이어진다.
    let headed = |i: usize| came_lines(journal, section, i as u32).first().zip(came_offset(journal, section, i as u32)).is_some_and(|(l, by)| l.vertical_pos.saturating_add(by) == 0);
    let apart: Vec<bool> = doc.sections[section as usize].paragraphs.iter().enumerate().map(|(i, p)| breaks(doc, p) && headed(i)).collect();
    let paras = &mut core.document_mut().sections[section as usize].paragraphs;
    let near = found.is_some();
    let (mut prev, mut low, mut changed) = (None::<Laid>, i32::MIN, false);
    let start = (0..first.min(paras.len())).rev().find(|i| laid(*i, &paras[*i], None).is_some()).unwrap_or(0);
    for (i, p) in paras.iter_mut().enumerate().skip(start) {
        let Some(to) = top(p) else { continue };
        // 새 쪽이나 단에서 자리를 다시 센다. 쪽을 나눈 문단은 줄의 자리가 이어져도 받은 자리는 처음부터다.
        prev = prev.filter(|_| to >= low && !apart[i]);
        let mut fresh = found.as_mut().and_then(|f| f.get_mut(&i));
        if let Some((by, a)) = fresh.as_mut().zip(prev.as_ref()) {
            **by = a.by;
        }
        let fresh = fresh.map(|by| *by);
        // 받은 자리를 잃었지만 받은 줄이 그대로 적힐 문단은 그 줄의 자리로 견준다.
        let bare = p.source_line_seg_vertical_pos.is_none();
        let pair = prev.as_ref().zip(laid(i, p, None)).filter(|_| i >= first && fresh.is_none() && !(bare && (marked(p) || !near)));
        if let Some((a, now)) = pair {
            let far = to.saturating_add(a.by);
            let was = to.saturating_add(offset(p).unwrap_or(now.by));
            let want = match () {
                _ if now.own.is_some() && now.own == a.own => was,
                _ if a.at + 1 == i || near => far,
                _ => was.clamp(a.end.min(far), far),
            };
            // 받은 줄이 쪽을 달리 넘어가면 지금의 줄을 적게 한다.
            let turned = bare && kept(journal, section, i as u32, p).is_some_and(|(lines, _)| splits(lines) != splits(&p.line_segs));
            if want != was || turned {
                if bare {
                    p.source_line_seg_vertical_pos = Some(p.line_segs.iter().map(|l| l.vertical_pos.saturating_add(now.by)).collect());
                }
                pull(p, want.saturating_sub(was));
                changed = true;
            }
        }
        low = p.line_segs.last().map_or(low, |l| l.vertical_pos);
        // 쪽을 나눈 문단은 줄이 적히지 않아도 받은 자리가 쪽의 처음이다. 뒤 문단을 거기에 잇는다.
        let head = || (apart[i] && i > 0).then(|| Laid { at: i, by: to.saturating_neg(), end: seg_end(p).unwrap_or(to).saturating_sub(to), own: None });
        prev = laid(i, p, fresh).or_else(head).or(prev).filter(|l| l.at == i || turns(p) == p.line_segs.len());
    }
    changed
}

/// 새 쪽이나 단에서 시작하게 한 문단인가.
fn breaks(doc: &Document, p: &Paragraph) -> bool {
    let shape = doc.doc_info.para_shapes.get(usize::from(p.para_shape_id));
    p.column_type != ColumnBreakType::None || shape.is_some_and(|s| s.attr1 >> 19 & 1 != 0)
}

/// 다음 쪽이나 단으로 넘어가 자리를 다시 세는 줄의 번호. 없으면 줄의 수다.
fn turns(p: &Paragraph) -> usize {
    1 + p.line_segs.windows(2).take_while(|w| w[0].vertical_pos <= w[1].vertical_pos).count()
}

/// 줄 사이에서 다음 쪽이나 단으로 넘어가는가.
fn splits(lines: &[LineSeg]) -> bool {
    lines.windows(2).any(|w| w[0].vertical_pos > w[1].vertical_pos)
}

/// 따로 지닌 받은 자리만 민다. 자리를 다시 세는 줄부터는 그대로 둔다.
fn pull(p: &mut Paragraph, by: i32) {
    let here = turns(p);
    p.source_line_seg_vertical_pos.iter_mut().flatten().take(here).for_each(|y| *y = y.saturating_add(by));
}

/// `i`번 문단의 줄에 적힌 자리에 더하면 받은 줄의 자리(`source_line_seg_vertical_pos`)와 같은 셈이 되는 값. 같은 쪽에서 가장 가까운 받은 문단을
/// 따르고, 없으면 한/글처럼 쪽 맨 위에서 센다.
fn to_received(core: &DocumentCore, section: &Section, s: u32, i: usize) -> i32 {
    let page = page_range(core, s, i as u32);
    let of = |k: usize| {
        let p = section.paragraphs.get(k)?;
        p.source_line_seg_vertical_pos.as_ref().filter(|v| v.len() == p.line_segs.len())?;
        (page_range(core, s, k as u32) == page).then_some(())?;
        offset(p)
    };
    (1..FAR).find_map(|d| i.checked_sub(d).and_then(of).or_else(|| of(i + d))).unwrap_or_else(|| lift(core, section, s, i))
}

/// 겹친 넓이가 이만큼(px²) 다르면 같다고 본다.
const SLACK: f64 = 50.0;

/// 본문 문단 `from`부터 `to`까지가 놓인 쪽들에서 둘러싸기 개체에 겹쳐 그려진 [표, 글줄, 다른 개체]의 넓이(px²). 구역에 그런 개체가 없으면 `None`이다.
pub(super) fn clash_near(core: &DocumentCore, section: u32, from: usize, to: usize) -> Option<[f64; 3]> {
    core.document().sections.get(section as usize)?.paragraphs.iter().flat_map(|p| &p.controls).any(floats).then_some(())?;
    let mut sum = [0.0; 3];
    (page_range(core, section, from as u32).0..=page_range(core, section, to as u32).1).for_each(|page| clash::on_page(core, section as usize, page, &mut sum));
    Some(sum)
}

/// 겹친 넓이의 어느 하나라도 늘었는가.
pub(super) fn worse(before: &[f64; 3], after: &[f64; 3]) -> bool {
    before.iter().zip(after).any(|(a, b)| *b > a + SLACK)
}

/// 구역 `s`의 `first`번부터 줄을 놓는다.
fn put_frames(core: &mut DocumentCore, s: usize, first: usize, frames: &[Frame]) -> Result<(), EngineError> {
    frames.iter().zip(&mut core.document_mut().sections[s].paragraphs[first..]).for_each(|(f, p)| f.put(p));
    core.refresh_section_native(s).map_err(rhwp_err("그림 옆 줄 견주기"))
}

/// 이 명령이 둘레에 개체가 없던 곳에 둘러싸기 개체를 놓을 수 있는가.
fn hangs(cmd: &EditCmd) -> bool {
    matches!(cmd, EditCmd::InsertPicture { .. } | EditCmd::InsertBox { .. } | EditCmd::SetPicture { .. } | EditCmd::ShapePicture { .. } | EditCmd::PictureCaption { .. })
}

/// 첫 줄이 `to`에 오게 문단의 줄들을 민다. 다음 쪽이나 단으로 넘어가 자리를 다시 세는 줄부터는 그대로 둔다.
pub(super) fn slide(p: &mut Paragraph, to: i32) {
    let by = top(p).map_or(0, |t| to.saturating_sub(t));
    let here = turns(p);
    let stored = p.source_line_seg_vertical_pos.iter_mut().flatten().take(here);
    p.line_segs.iter_mut().take(here).map(|l| &mut l.vertical_pos).chain(stored).for_each(|y| *y = y.saturating_add(by));
}

/// 앞 문단의 줄 끝이 `was`에서 `now`로 바뀐 만큼 뒤 문단들의 줄을 민다. 새 쪽이나 단에서 시작하는 문단과, 문단 안에서 다음 쪽으로 넘어간 줄부터는 자리를
/// 다시 세므로 그대로 둔다. `format::shift_following`은 넘어간 줄까지 민다(rhwp가 표의 줄을 맞출 때 하는 셈).
pub(super) fn follow(rest: &mut [Paragraph], was: Option<i32>, now: Option<i32>) {
    let Some((mut end, by)) = was.zip(now).map(|(was, now)| (was, now.saturating_sub(was))).filter(|(_, by)| *by != 0) else { return };
    for p in rest {
        let Some((y, last)) = top(p).zip(seg_end(p)) else { continue };
        if y < end {
            return;
        }
        end = last;
        slide(p, y.saturating_add(by));
        if turns(p) < p.line_segs.len() {
            return;
        }
    }
}

/// `k`번 문단이 가질 줄 배치. 지금 것을 그대로 두려면 `None`이다. 세로 자리는 부르는 쪽이 맞춘다.
fn choose(p: &Paragraph, k: usize, was: Option<(usize, &Paragraph)>, before: &Bench, after: &mut Bench, made: bool, mend: bool) -> Option<Frame> {
    // 가르는 개체가 든 문단에 rhwp가 달아 둔 표지는 남긴다. rhwp는 그 표지가 있어야 개체를 그림 아래로 민다.
    let made = made || parts(p) && marked(p);
    let fresh = |p: &Paragraph| Frame::of(&trimmed(p)).stamped(made);
    let carved = |a: &Paragraph, wide: &Paragraph| a.line_segs.iter().zip(&wide.line_segs).any(|(a, w)| a.segment_width + CARVED < w.segment_width);
    let now = after.side(k);
    let Some((b, was)) = was.filter(|(_, was)| same_words(was, p)) else {
        // 고친 문단.
        return match now {
            Side::Beside => Some(fresh(after.para(k))),
            Side::Clear => {
                let wide = after.wide(k)?;
                if p.layout_float_band || carved(p, &wide) {
                    return Some(fresh(&wide));
                }
                // 넣을 때는 옆이었다가 아래로 밀려난 문단에는 rhwp가 잰 줄이라는 표지만 남아 있다.
                (!made && marked(p)).then(|| fresh(p))
            }
            // 재지 못하는 곳이다. rhwp가 놓은 줄은 두고 표지만 뗀다. 표지가 남으면 hwpx 저장본에 그 문단의 줄이 적히지 않는다.
            Side::Unknown => (!made && marked(p)).then(|| fresh(p)),
        };
    };
    let keep = Frame::of(was);
    let old = before.side(b);
    match now {
        Side::Beside if old == Side::Beside && cuts(before.para(b)) == cuts(after.para(k)) => Some(keep),
        Side::Beside if cuts(was) == cuts(after.para(k)) => Some(keep),
        Side::Beside => Some(fresh(after.para(k))),
        Side::Clear if old == Side::Clear => Some(keep),
        Side::Clear => {
            let wide = after.wide(k)?;
            Some(if carved(was, &wide) { fresh(&wide) } else { keep })
        }
        // rhwp가 옆을 재지 못하는 곳이다. rhwp가 옆 문단을 바꾸었거나 한 높이의 두 조각을 어긋나게 밀었으면(`torn`) 물린다.
        Side::Unknown => (mend && torn(was, p) || p.layout_float_band && !keep.same(p)).then_some(keep),
    }
}

/// 글이 끝난 뒤의 빈 조각을 뗀 문단. rhwp는 개체 양쪽으로 갈린 마지막 줄의 왼쪽에서 글이 끝나도 오른쪽 조각을 만드는데, 표지 없이 적힌 그것을 보고
/// 그리면 그 줄의 높이를 빼먹어 뒤 문단이 한 줄 위에 겹친다.
pub(super) fn trimmed(p: &Paragraph) -> Paragraph {
    let mut p = p.clone();
    let end = (p.char_count & 0x7fff_ffff).saturating_sub(1);
    while matches!(p.line_segs.as_slice(), [.., a, b] if a.vertical_pos == b.vertical_pos && b.text_start >= end) {
        p.line_segs.pop();
    }
    p.layout_space_metrics.truncate(p.line_segs.len());
    p
}

/// 줄은 그대로인데 줄끼리의 세로 자리만 달라졌는가. rhwp는 뒤 문단을 밀 때 그림 양쪽으로 갈린 한 줄의 둘째 조각을 새 쪽의 줄로 잘못 보고 첫 조각만
/// 민다(`recalculate_section_vpos`).
fn torn(was: &Paragraph, now: &Paragraph) -> bool {
    let flat = |p: &Paragraph, y: fn(&LineSeg, i32) -> i32| p.line_segs.iter().map(|l| LineSeg { vertical_pos: y(l, p.line_segs[0].vertical_pos), ..l.clone() }).collect::<Vec<_>>();
    flat(was, |_, _| 0) == flat(now, |_, _| 0) && flat(was, |l, top| l.vertical_pos - top) != flat(now, |l, top| l.vertical_pos - top)
}

/// rhwp가 잰 줄이 있는가.
pub(super) fn marked(p: &Paragraph) -> bool {
    p.line_segs.iter().any(|l| l.tag & MADE != 0)
}

/// 줄 나눔: (글 자리, 왼쪽, 너비).
fn cuts(p: &Paragraph) -> Vec<(u32, i32, i32)> {
    p.line_segs.iter().map(|l| (l.text_start, l.column_start, l.segment_width)).collect()
}

/// 줄을 정하는 것(글, 모양, 개체의 크기와 자리)이 같은 문단인가.
fn same_words(a: &Paragraph, b: &Paragraph) -> bool {
    let shapes = |p: &Paragraph| p.char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect::<Vec<_>>();
    let object = |(a, b): (&Control, &Control)| {
        std::mem::discriminant(a) == std::mem::discriminant(b) && format!("{:?}", common(a)) == format!("{:?}", common(b))
    };
    a.text == b.text
        && a.char_offsets == b.char_offsets
        && a.para_shape_id == b.para_shape_id
        && a.column_type == b.column_type
        && shapes(a) == shapes(b)
        && a.controls.len() == b.controls.len()
        && a.controls.iter().zip(&b.controls).all(object)
}

/// 문단이 개체 옆인가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    /// 옆이고, 비켜 가는 줄을 쟀다.
    Beside,
    /// 옆이 아니다.
    Clear,
    /// rhwp가 재지 못하는 개체(한 문단에 그림 둘, 서로 겹친 개체, 위아래 간격이 있는 문단 따위)의 옆이다.
    Unknown,
}

/// 문단들만 담은 작은 문서. 살아 있는 문서를 건드리지 않고 개체 옆의 줄을 잰다. 쪽 나누기 앞과 개체 문단 앞에서 구역을 끊는다: rhwp는 한
/// 개체의 옆에서 쪽이 나뉘거나 다른 개체가 나오면 재지 않는다. 가르는 개체의 앞뒤도 끊고, 뒤에는 앞의 개체를 단 대역 문단을 세운다.
pub(super) struct Bench {
    core: DocumentCore,
    slots: Vec<Slot>,
    /// 앞에서 잰 개체. 자리는 용지에서 센 것으로 바꾸었다. 그 옆을 이어 잴 수 없으면 `None`이다.
    object: Option<Control>,
    /// 단이 하나뿐인가.
    single: bool,
    /// 본문의 위 자리(용지에서 센 HWPUNIT).
    above: i32,
    /// 지금까지 잰 개체들의 아래 끝.
    reach: i32,
    /// 앞 개체와 겹치거나 rhwp가 재지 못한 개체의 옆이다.
    lost: bool,
}

/// `doc`의 모양 표와 갈래를 그대로 쓰는 작은 문서.
pub(super) fn stand_in(doc: &Document, sections: Vec<Section>) -> DocumentCore {
    dressed(doc, doc.doc_info.clone(), sections)
}

/// 모양 표가 `doc_info`인 [`stand_in`].
fn dressed(doc: &Document, doc_info: DocInfo, sections: Vec<Section>) -> DocumentCore {
    let mut core = DocumentCore::new_empty();
    core.set_document(Document {
        header: doc.header.clone(),
        doc_properties: doc.doc_properties.clone(),
        doc_info,
        sections,
        is_hwp3_variant: doc.is_hwp3_variant,
        is_hwpx_variant: doc.is_hwpx_variant,
        provenance: doc.provenance,
        ..Document::default()
    });
    core
}

/// 문단 하나가 작은 문서에서 놓인 곳.
struct Slot {
    section: usize,
    para: usize,
    /// 새 쪽이나 단에서 시작한다.
    fresh: bool,
    cut: Cut,
    side: Side,
}

/// 앞 문단과 어떻게 이어지는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cut {
    /// 바로 이어진다.
    Joined,
    /// 가르는 개체가 사이에 있다. 바로 앞에 대역 문단이 서 있다.
    Parted,
    /// 앞 문단과 여백이 다르거나 사이가 떨어져 있어 rhwp가 이어서 재지 못한다. 바로 앞에 대역 문단이 서 있다. 자리는 줄에 적힌 대로다.
    Apart,
    /// 가르는 개체가 든 빈 문단. 줄이 그려지지 않는다.
    Bare,
}

impl Bench {
    /// `paras`는 구역 `s`의 `first`번부터 놓일 문단들. 단의 너비가 저마다 다르거나 [`fragile`]한 문단이 있으면 재지 않는다.
    pub(super) fn of(core: &DocumentCore, s: usize, first: usize, paras: &[Paragraph]) -> Option<Bench> {
        if paras.iter().any(fragile) {
            return None;
        }
        let doc = core.document();
        let section = doc.sections.get(s)?;
        let columns = |p: &Paragraph| p.controls.iter().rev().find_map(|c| if let Control::ColumnDef(d) = c { Some(d.clone()) } else { None });
        let mut column: ColumnDef = section.paragraphs[..first].iter().rev().find_map(columns).unwrap_or_default();
        let breaks = |p: &Paragraph| breaks(doc, p);
        // 위아래 간격이 있는 문단은 rhwp가 재지 않는다. 자리는 우리가 정하므로 간격 없는 모양으로 바꾸어 잰다.
        let mut shapes = doc.doc_info.para_shapes.clone();
        let mut bare: BTreeMap<u16, u16> = BTreeMap::new();
        let mut plain = |id: u16| {
            *bare.entry(id).or_insert_with(|| {
                let spaced = |x: &&ParaShape| x.spacing_before != 0 || x.spacing_after != 0;
                let Some((shape, new)) = shapes.get(usize::from(id)).filter(spaced).cloned().zip(u16::try_from(shapes.len()).ok()) else { return id };
                shapes.push(ParaShape { raw_data: None, spacing_before: 0, spacing_after: 0, ..shape });
                new
            })
        };
        let shape = |p: &Paragraph| doc.doc_info.para_shapes.get(usize::from(p.para_shape_id));
        // rhwp가 글을 놓는 상자(왼쪽, 오른쪽 여백). 번호와 글머리표가 붙은 문단은 왼쪽 여백을 너비에서만 뺀다.
        let inset = |p: &Paragraph| {
            shape(p).map(|x| match x.head_type {
                HeadType::None | HeadType::Outline => (x.margin_left, x.margin_right),
                _ => (0, x.margin_left.saturating_add(x.margin_right)),
            })
        };
        let spaced = |a: &Paragraph, b: &Paragraph| shape(a).is_some_and(|x| x.spacing_after != 0) || shape(b).is_some_and(|x| x.spacing_before != 0);
        let mut sections: Vec<Section> = Vec::new();
        let mut slots = Vec::with_capacity(paras.len());
        let mut single = true;
        // 이 쪽에서 앞에 나온 개체 문단.
        let mut host: Option<&Paragraph> = None;
        for (k, p) in paras.iter().enumerate() {
            let fresh = k == 0 || breaks(p);
            host = host.filter(|_| !fresh);
            let uneven = |k: usize| inset(&paras[k]) != inset(p) || spaced(&paras[k], p);
            let apart = host.filter(|_| parted(paras, k) || k.checked_sub(1).is_some_and(uneven));
            if fresh || hosts(p) || apart.is_some() {
                // rhwp는 개체 옆이 글 있는 문단에서 끝나야 잰다.
                if let Some((end, last)) = apart.and(k.checked_sub(1)).zip(sections.last_mut()) {
                    last.paragraphs.push(Paragraph { text: "가".into(), char_offsets: vec![0], char_count: 2, has_para_text: true, ..stand(&paras[end], &mut plain) });
                }
                let lead = Paragraph { controls: vec![Control::ColumnDef(column.clone())], ctrl_data_records: vec![None], line_segs: Vec::new(), ..Paragraph::new_empty() };
                let double = apart.map(|_| stand(p, &mut plain));
                sections.push(Section { section_def: section.section_def.clone(), paragraphs: std::iter::once(lead).chain(double).collect(), ..Section::default() });
            }
            if let Some(d) = columns(p) {
                column = d;
            }
            if column.column_count > 1 && !column.same_width {
                return None;
            }
            single &= column.column_count <= 1;
            let cut = match apart {
                None => Cut::Joined,
                Some(_) if parts(p) && p.text.is_empty() => Cut::Bare,
                Some(_) if parted(paras, k) => Cut::Parted,
                Some(_) => Cut::Apart,
            };
            if hosts(p) {
                host = Some(p);
            }
            let mut p = Paragraph { para_shape_id: plain(p.para_shape_id), layout_float_band: false, ..p.clone() };
            // 가르는 개체의 자리는 따로 셈하고, 글 앞뒤에 놓인 개체는 줄과 상관없다. 자리만 지키는 표식으로 바꾼다.
            let aside = |c: &&mut Control| matches!(wrap(c), Some(TextWrap::TopAndBottom | TextWrap::InFrontOfText | TextWrap::BehindText));
            p.controls.iter_mut().filter(aside).for_each(|c| *c = Control::Bookmark(Bookmark::default()));
            // 머리말과 꼬리말은 줄에 자리가 없고, 주는 번호만큼 자리를 차지한다. rhwp는 이런 컨트롤이 든 문단을 개체 옆으로 재지 않는다. 개체 없이 각주만 든
            // 문단은 그대로 잰다.
            let plain_notes = !p.controls.iter().any(|c| matches!(c, Control::Endnote(_)) || common(c).is_some());
            for k in 0..p.controls.len() {
                match &p.controls[k] {
                    Control::Header(_) | Control::Footer(_) => p.controls[k] = Control::Bookmark(Bookmark::default()),
                    Control::Footnote(_) | Control::Endnote(_) if !plain_notes => p.controls[k] = number_room(doc, &p, k),
                    _ => {}
                }
            }
            let n = sections.len() - 1;
            slots.push(Slot { section: n, para: sections[n].paragraphs.len(), fresh, cut, side: Side::Clear });
            sections[n].paragraphs.push(p);
        }
        let doc_info = DocInfo { para_shapes: shapes, ..doc.doc_info.clone() };
        Some(Bench { core: dressed(doc, doc_info, sections), slots, object: None, single, above: body_rows(section).0, reach: i32::MIN, lost: false })
    }

    /// `at`(줄에 적힌 대로 센 자리)만으로는 `k`번 문단이 개체 옆인지 알 수 없는가. 적힌 자리에는 표의 높이가 빠져 있을 수 있으므로, 적힌
    /// 자리가 이미 개체 아래면 틀림없이 아래다.
    pub(super) fn unsure(&self, k: usize, at: Option<i32>) -> bool {
        matches!(self.slots[k].cut, Cut::Parted | Cut::Bare) && at.is_none_or(|y| y < self.reach)
    }

    /// 그려 보면 자리를 알 수 있는가.
    fn drawable(&self, k: usize) -> bool {
        self.slots[k].cut == Cut::Parted && self.single
    }

    /// `k`번 문단에 개체가 달렸으면 그 옆의 줄을 재고, 이 문단이 개체 옆인지 정한다. 앞에서부터 차례로 부른다. `y`는 쪽 맨 위에서 센 이
    /// 문단의 자리다(모르면 `None`).
    pub(super) fn measure(&mut self, k: usize, y: Option<i32>) {
        let Slot { section: s, para: i, fresh, cut, .. } = self.slots[k];
        if fresh {
            (self.reach, self.lost, self.object) = (i32::MIN, false, None);
        }
        let within = y.is_none_or(|y| y < self.reach);
        if cut != Cut::Joined && within {
            self.lost = !y.is_some_and(|y| self.stand_above(s, i, y));
        }
        let above = self.above;
        let shape = self.para(k).para_shape_id;
        let left = self.core.document().doc_info.para_shapes.get(usize::from(shape)).map_or(0, |x| x.margin_left);
        let p = &mut self.core.document_mut().sections[s].paragraphs[i];
        if hosts(p) {
            // 용지나 쪽에서 센 개체의 자리는 개체 문단의 표지 없는 첫 줄에서 셈한다.
            if let Some(l) = p.line_segs.first_mut() {
                l.tag &= !MADE;
                l.vertical_pos = y.unwrap_or(l.vertical_pos);
            }
            let end = p.controls.iter().filter(|c| floats(c)).filter_map(common).map(|c| bottom(c, y.unwrap_or(0), above)).max();
            let object = y.filter(|_| !within).and_then(|y| fixed(p, y, above, left));
            let done = !p.line_segs.is_empty() && self.lay(s, i, i);
            self.lost = within || !done || !self.para(k).layout_float_band;
            self.reach = self.reach.max(end.unwrap_or(i32::MAX));
            self.object = object;
        }
        self.slots[k].side = match self.para(k).layout_float_band {
            _ if self.lost && y.is_none_or(|y| y < self.reach) => Side::Unknown,
            true => Side::Beside,
            false => Side::Clear,
        };
    }

    /// 개체가 달린 `d`번 문단부터 옆의 줄을 잰다. `i`번 문단의 번호와 개체 사이처럼 글자 넷이 못 들어가는 왼쪽 틈에 글이 놓이면, 틈까지 개체로 보고 다시
    /// 잰다: rhwp는 번호의 너비를 빼지 않고 재므로 거기 놓인 글자는 개체 밑에 그려진다.
    fn lay(&mut self, s: usize, d: usize, i: usize) -> bool {
        let from = top(&self.core.document().sections[s].paragraphs[d]);
        let mut done = self.core.delete_text_native(s, d, 0, 0).is_ok();
        let doc = self.core.document();
        let p = &doc.sections[s].paragraphs[i];
        let headed = doc.doc_info.para_shapes.get(usize::from(p.para_shape_id)).is_some_and(|x| x.head_type != HeadType::None);
        let slit = |w: &[LineSeg]| (w[0].vertical_pos == w[1].vertical_pos && w[0].segment_width < 4 * w[0].text_height).then_some(w[0].segment_width);
        let slit = p.line_segs.windows(2).find_map(slit).filter(|_| done && headed);
        if let Some(wide) = slit.and_then(|w| i16::try_from(w).ok()) {
            let host = &mut self.core.document_mut().sections[s].paragraphs[d];
            let mut margins: Vec<(usize, i16)> = Vec::new();
            for (k, c) in host.controls.iter_mut().enumerate().filter(|(_, c)| floats(c)) {
                if let Some(c) = common_mut(c) {
                    margins.push((k, c.margin.left));
                    c.margin.left = c.margin.left.saturating_add(wide);
                }
            }
            host.line_segs.iter_mut().for_each(|l| l.tag &= !MADE);
            from.into_iter().for_each(|y| slide(host, y));
            done = self.core.delete_text_native(s, d, 0, 0).is_ok();
            let host = &mut self.core.document_mut().sections[s].paragraphs[d];
            for (k, left) in margins {
                host.controls.get_mut(k).and_then(common_mut).into_iter().for_each(|c| c.margin.left = left);
            }
        }
        done
    }

    /// 앞의 개체를 단 대역 문단을 `i`번 문단 바로 위에 세워 `y`부터의 줄을 잰다.
    fn stand_above(&mut self, s: usize, i: usize, y: i32) -> bool {
        let Some(d) = i.checked_sub(1).filter(|d| *d > 0) else { return false };
        let Some(object) = self.object.clone() else { return false };
        // 대역의 줄은 전폭으로 접어 그 높이를 안다.
        if self.core.reflow_body_paragraph_range_native(s, d..d + 1).is_err() {
            return false;
        }
        let double = &mut self.core.document_mut().sections[s].paragraphs[d];
        let Some(high) = top(double).and_then(|t| Some(seg_end(double)?.saturating_sub(t))) else { return false };
        (double.controls, double.ctrl_data_records) = (vec![object], vec![None]);
        double.char_count = 9;
        double.line_segs.iter_mut().for_each(|l| l.tag &= !MADE);
        slide(double, y.saturating_sub(high));
        self.lay(s, d, i) && self.core.document().sections[s].paragraphs[d].layout_float_band
    }

    pub(super) fn side(&self, k: usize) -> Side {
        self.slots[k].side
    }

    pub(super) fn para(&self, k: usize) -> &Paragraph {
        let slot = &self.slots[k];
        &self.core.document().sections[slot.section].paragraphs[slot.para]
    }

    /// 전폭으로 접은 문단.
    pub(super) fn wide(&mut self, k: usize) -> Option<Paragraph> {
        let (s, i) = (self.slots[k].section, self.slots[k].para);
        self.core.reflow_body_paragraph_range_native(s, i..i + 1).ok()?;
        Some(self.para(k).clone())
    }
}

/// `p`의 `k`번 컨트롤인 주의 번호가 줄에서 차지하는 너비로, 글자처럼 놓인 낮은 그림. 번호의 크기는 글의 3/4이고(rhwp `FootnoteMarkerNode::font_size`), 너비는
/// 넉넉히 잡는다: 줄이 조금 먼저 접힐 뿐 번호가 개체 밑으로 밀리지 않는다.
fn number_room(doc: &Document, p: &Paragraph, k: usize) -> Control {
    let (number, format, before, after) = match &p.controls[k] {
        Control::Footnote(n) => (n.number, n.number_shape, n.before_decoration_letter, n.after_decoration_letter),
        Control::Endnote(n) => (n.number, n.number_shape, n.before_decoration_letter, n.after_decoration_letter),
        _ => return Control::Bookmark(Bookmark::default()),
    };
    let at = p.control_text_positions().get(k).copied().unwrap_or(0);
    let shape = p.char_shape_id_at(at).and_then(|id| doc.doc_info.char_shapes.get(id as usize));
    let size = shape.map_or(1_000, |x| i64::from(x.base_size) * i64::from(x.ratios[0].max(100)) / 100);
    let letter = |c: u16| char::from_u32(u32::from(c)).filter(|c| *c != '\0');
    let number = format_number(number, NumberFormat::from_hwp_format(format as u8));
    let hundredths: i64 = letter(before).into_iter().chain(number.chars()).chain(letter(after).or(Some(')'))).map(|c| if c.is_ascii() { 60 } else { 100 }).sum();
    let common = CommonObjAttr { treat_as_char: true, width: (size * 3 / 4 * hundredths / 100).clamp(1, 20_000) as u32, height: 100, ..CommonObjAttr::default() };
    Control::Picture(Box::new(Picture { common, ..Picture::default() }))
}

/// 개체의 아래 끝(줄과 같이 쪽 맨 위에서 센다). `host`는 개체 문단의 자리, `above`는 본문의 위 자리다. 셈할 수 없으면 끝이 없다고 본다.
pub(super) fn bottom(c: &CommonObjAttr, host: i32, above: i32) -> i32 {
    let from = match (c.vert_align, c.vert_rel_to) {
        (VertAlign::Top, VertRelTo::Paper) => -above,
        (VertAlign::Top, VertRelTo::Page) => 0,
        (VertAlign::Top, VertRelTo::Para) => host,
        _ => return i32::MAX,
    };
    let high = i64::from(c.vertical_offset as i32) + i64::from(c.height) + i64::from(c.margin.bottom);
    i32::try_from(i64::from(from) + high).unwrap_or(i32::MAX)
}

/// `p`와 같은 모양의 빈 문단.
fn stand(p: &Paragraph, plain: &mut impl FnMut(u16) -> u16) -> Paragraph {
    let shape = p.char_shapes.first().map(|r| CharShapeRef { start_pos: 0, char_shape_id: r.char_shape_id });
    Paragraph { para_shape_id: plain(p.para_shape_id), style_id: p.style_id, char_shapes: shape.into_iter().collect(), ..Paragraph::new_empty() }
}

fn common_mut(c: &mut Control) -> Option<&mut CommonObjAttr> {
    match c {
        Control::Picture(p) => Some(&mut p.common),
        Control::Shape(s) => Some(s.common_mut()),
        _ => None,
    }
}

/// `y`에 놓인 개체 문단의 개체를, 세로 자리는 용지에서, 문단에서 세던 가로 자리는 단에서 센 것으로 바꾼다. `left`는 개체 문단에 적힌 왼쪽 여백이다.
/// 개체가 둘이면 rhwp가 재지 못한다.
fn fixed(host: &Paragraph, y: i32, above: i32, left: i32) -> Option<Control> {
    let mut found = host.controls.iter().enumerate().filter(|(_, c)| floats(c));
    let (at, object) = found.next().filter(|_| found.next().is_none())?;
    let mut object = object.clone();
    let c = common_mut(&mut object)?;
    if c.vert_rel_to == VertRelTo::Para {
        // 문단에서 센 개체는 개체가 놓인 줄에서 센다.
        let down = host.line_segs.get(line_of(host, at)?)?.vertical_pos.saturating_sub(top(host)?);
        let from = y.saturating_add(down).saturating_add(above);
        c.vertical_offset = from.saturating_add(c.vertical_offset as i32) as u32;
        c.vert_rel_to = VertRelTo::Paper;
    }
    if c.horz_rel_to == HorzRelTo::Para && left != 0 {
        // 적힌 여백은 HWPUNIT의 두 배고, 홀수는 글자 단위다. 문단의 오른쪽 끝은 단의 끝으로 센다.
        match c.horz_align {
            _ if left % 2 != 0 => return None,
            HorzAlign::Left | HorzAlign::Inside => c.horizontal_offset = (c.horizontal_offset as i32).saturating_add(left / 2) as u32,
            HorzAlign::Right | HorzAlign::Outside => {}
            HorzAlign::Center => return None,
        }
        c.horz_rel_to = HorzRelTo::Column;
    }
    Some(object)
}
