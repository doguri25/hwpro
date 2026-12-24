//! 둘러싸기로 놓인 그림이나 도형(여기서는 개체라 한다) 옆의 줄을 배치 끝 한곳에서 맞춘다.
//!
//! rhwp는 본문에 글을 넣고 바꿀 때만 개체를 비켜 가는 줄을 새로 잰다. 그때 개체 옆의 모든 문단을 함께 바꾸고, 잰 줄마다 "rhwp가 잰 줄"
//! 표지(`LineSeg` 비트 31)를 단다. 지우기, 나누기, 합치기, 모양 바꾸기는 줄을 전폭으로 접는다. 그대로 두면 세 가지가 어긋난다.
//! - 용지나 쪽에서 자리를 센 개체는 개체 문단의 표지 없는 줄에서 자리를 셈하므로, 한 번 잰 뒤에는 틀린 자리를 비켜 간다.
//! - 저장본을 다시 읽으면 표지가 없다. rhwp는 표지에 따라 쪽을 다르게 나누므로 화면과 저장본의 쪽이 갈려 저장이 거절될 수 있다.
//! - 고치지 않은 옆 문단의 줄까지 바뀐다.
//!
//! 그래서 배치마다 고칠 문단 둘레의 문단들을 잡아 두었다가([`Beside`]), 배치 끝에서 고치기 전과 뒤의 자리를 작은 문서에서 따로 재어
//! ([`Bench`]) 맞춘다([`Watched::settle`]). 고치지 않은 문단은 잰 자리가 달라졌을 때만 줄을 바꾸고, 아니면 받은 줄을 그대로 두고 세로로만
//! 민다. 줄 없이 받은 문단(다른 도구가 만든 hwpx)에는 줄을 적지 않는다. 되돌릴 때는 잡아 둔 줄을 그대로 놓는다([`Beside::put`]).

use rhwp::model::control::Control;
use rhwp::model::document::{Document, Section};
use rhwp::model::page::{ColumnDef, PageAreas};
use rhwp::model::paragraph::{ColumnBreakType, LineSeg, Paragraph};
use rhwp::model::shape::{CommonObjAttr, TextWrap, VertAlign, VertRelTo};
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;

use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::{seg_end, shift_following, Frame};
use super::place::page_range;
use crate::protocol::{EditCmd, PicRef, TextPos};

/// 한 쪽에 든 문단보다 넉넉한 수.
const FAR: usize = 200;

/// 깎인 줄로 볼 너비의 차이(rhwp `row_is_carved_from_box`와 같다).
const CARVED: i32 = 200;

const MADE: u32 = LineSeg::TAG_IMPLEMENTATION_PROPERTY;

/// 명령이 고치는 본문 문단들: (구역, 처음, 끝). 표와 칸, 머리말·꼬리말·각주, 용지의 명령은 `None`이다.
fn span(cmd: &EditCmd) -> Option<(u32, u32, u32)> {
    let body = |from: &TextPos, to: &TextPos| (from.cell.is_empty() && to.cell.is_empty()).then_some((from.section, from.para, to.para));
    let picture = |r: &PicRef| r.cell.is_empty().then_some((r.section, r.para, r.para));
    match cmd {
        EditCmd::InsertText { at, .. }
        | EditCmd::InsertTextAfter { at, .. }
        | EditCmd::SplitParagraph { at }
        | EditCmd::PageBreak { at, .. }
        | EditCmd::InsertPicture { at, .. }
        | EditCmd::PasteRich { at, .. }
        | EditCmd::MakeNote { at, .. }
        | EditCmd::DropNote { at, .. } => body(at, at),
        EditCmd::JoinWithPrevious { at } => body(at, at).map(|(s, _, para)| (s, para.saturating_sub(1), para)),
        EditCmd::DeleteRange { from: start, to: end }
        | EditCmd::ReplaceRange { start, end, .. }
        | EditCmd::FormatChars { start, end, .. }
        | EditCmd::FormatParas { start, end, .. }
        | EditCmd::ApplyStyle { start, end, .. }
        | EditCmd::PasteFormat { start, end, .. }
        | EditCmd::SetBlockKind { start, end, .. } => body(start, end),
        EditCmd::SetPicture { target, .. } | EditCmd::DeletePicture { target } => picture(target),
        _ => None,
    }
}

fn common(c: &Control) -> Option<&CommonObjAttr> {
    match c {
        Control::Picture(p) => Some(&p.common),
        Control::Shape(s) => Some(s.common()),
        Control::Table(t) => Some(&t.common),
        Control::Equation(e) => Some(&e.common),
        _ => None,
    }
}

/// rhwp가 줄을 비키게 하는 개체인가(rhwp `control_owns_body_band`와 같다). 그림은 배치를 보지 않는다: 글 앞뒤에 놓인 그림이 가까이 있으면
/// rhwp는 그 앞의 둘러싸기 그림을 보지 못한다.
fn floats(c: &Control) -> bool {
    match c {
        Control::Picture(p) => !p.common.treat_as_char,
        Control::Shape(s) => !s.common().treat_as_char && matches!(s.common().text_wrap, TextWrap::Square | TextWrap::Tight | TextWrap::Through),
        _ => false,
    }
}

fn hosts(p: &Paragraph) -> bool {
    p.controls.iter().any(floats)
}

fn top(p: &Paragraph) -> Option<i32> {
    p.line_segs.first().map(|l| l.vertical_pos)
}

/// `para`번 문단이 옆에 놓였을 수 있는 개체의 문단(앞이나 자신). 비켜 가는 자리는 나중에 재므로 넉넉하게 본다.
fn host_near(paras: &[Paragraph], para: usize) -> Option<usize> {
    // 문단 처음에서 개체의 아래 끝까지. 세로 자리가 용지에서 센 것이면 실제보다 멀다.
    let reach = |c: &Control| {
        let c = common(c).filter(|_| floats(c))?;
        Some(i64::from((c.vertical_offset as i32).max(0)) + i64::from(c.height) + i64::from(c.margin.top) + i64::from(c.margin.bottom))
    };
    let here = top(paras.get(para)?).map(i64::from);
    for (i, host) in paras[..=para].iter().enumerate().rev().take(FAR) {
        let down = here.zip(top(host)).map(|(here, from)| here - i64::from(from));
        if down.is_some_and(|d| d < 0) {
            // 그 사이에서 쪽이나 단이 바뀌었다.
            return None;
        }
        if let Some(far) = host.controls.iter().filter_map(reach).max() {
            return down.is_none_or(|d| d < far).then_some(i);
        }
    }
    None
}

/// 본문의 위아래 자리(용지에서 센 HWPUNIT).
pub(super) fn body_rows(section: &Section) -> (i32, i32) {
    let body = PageAreas::from_page_def_for_page(&section.section_def.page_def, 1).body_area;
    (body.top, body.bottom)
}

/// `first`번 문단과 같은 쪽에 이어진 문단들의 끝(적어도 `last`번까지).
fn flow_end(section: &Section, first: usize, last: usize) -> usize {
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
    /// 바로 뒤 문단의 세로 자리.
    next: Option<i32>,
    /// 줄에 적힌 세로 자리에 더하면 쪽 맨 위에서 센 자리가 되는 값.
    lift: i32,
}

impl Beside {
    /// `cmds`가 고칠 본문 문단 가까이에 개체가 있으면 그 둘레를 잡는다. 쪽이 나뉘어 있을 때 부른다.
    pub(super) fn of<'a>(core: &DocumentCore, cmds: impl IntoIterator<Item = &'a EditCmd>) -> Vec<Beside> {
        let mut found: Vec<(u32, usize, usize)> = Vec::new();
        for cmd in cmds {
            let Some((s, from, to)) = span(cmd) else { continue };
            let (from, to) = (from as usize, to as usize);
            // 이 명령이 개체를 새로 놓는다.
            let makes = matches!(cmd, EditCmd::InsertPicture { .. });
            let inside = |(z, first, end): &(u32, usize, usize)| *z == s && *first <= from && to < *end;
            let Some(section) = core.document().sections.get(s as usize).filter(|_| !found.iter().any(inside)) else { continue };
            let Some(changed) = section.paragraphs.get(from..=to) else { continue };
            let near = host_near(&section.paragraphs, from);
            if near.is_none() && !makes && !changed.iter().any(hosts) {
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
        found.into_iter().filter_map(|(s, first, end)| Beside::seen(core, s, first, end)).collect()
    }

    /// 본문의 `at`에 글을 넣기 전.
    pub(super) fn at(core: &DocumentCore, at: &TextPos) -> Option<Beside> {
        Beside::of(core, [&EditCmd::InsertText { at: at.clone(), text: String::new() }]).pop()
    }

    fn seen(core: &DocumentCore, s: u32, first: usize, end: usize) -> Option<Beside> {
        let section = core.document().sections.get(s as usize)?;
        let paras = section.paragraphs.get(first..end)?;
        Some(Beside {
            section: s,
            first: first as u32,
            count: section.paragraphs.len(),
            frames: paras.iter().map(Frame::of).collect(),
            next: section.paragraphs.get(end).and_then(top),
            lift: lift(core, section, s, first),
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
        Some(Watched { section: self.section, first: self.first, end: end as u32, lift: self.lift, now, was: Kept(was) })
    }

    /// 되돌린 문단들에 잡아 둔 줄을 그대로 놓고, 뒤 문단을 그만큼 되민다. 다시 재지 않는다.
    pub(super) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let (s, first) = (self.section as usize, self.first as usize);
        let sec = core.document().sections.get(s).filter(|sec| sec.paragraphs.len() == self.count).ok_or_else(EngineError::bad_position)?;
        let end = first + self.frames.len();
        let next = sec.paragraphs.get(end).and_then(top);
        if next == self.next && self.frames.iter().zip(&sec.paragraphs[first..]).all(|(f, p)| f.same(p)) {
            return Ok(());
        }
        let paras = &mut core.document_mut().sections[s].paragraphs;
        self.frames.iter().zip(&mut paras[first..]).for_each(|(f, p)| f.put(p));
        shift_following(&mut paras[end..], next, self.next);
        core.refresh_section_native(s).map_err(rhwp_err("되돌리기: 그림 옆 줄"))
    }
}

/// `first`번 문단의 줄에 적힌 자리에 더하면 쪽 맨 위에서 센 자리가 되는 값. 한/글이 적은 줄은 이미 그 자리다. rhwp가 줄을 잰 문서는 구역의
/// 처음부터 이어 세므로, 화면에 놓인 줄에서 잰다.
fn lift(core: &DocumentCore, section: &Section, s: u32, first: usize) -> i32 {
    let (above, below) = body_rows(section);
    let Some(line) = section.paragraphs[first].line_segs.first() else { return 0 };
    if line.tag & MADE == 0 && (0..below - above).contains(&line.vertical_pos) {
        return 0;
    }
    let drawn = |page| {
        let tree = core.build_page_render_tree(page).ok()?;
        first_line(&tree.root, s as usize, first).map(|y| (y * 75.0).round() as i32 - above)
    };
    let (from, to) = page_range(core, s, first as u32);
    (from..=to).find_map(drawn).map_or(0, |y| y - line.vertical_pos)
}

/// 문단 첫 줄의 위 자리(쪽에서 센 px).
fn first_line(node: &RenderNode, section: usize, para: usize) -> Option<f64> {
    match &node.node_type {
        RenderNodeType::TextLine(l) if l.section_index == Some(section) && l.para_index == Some(para) && l.line_index == Some(0) => Some(node.bbox.y),
        // 칸과 글상자의 줄도 자기 순번을 적는다.
        RenderNodeType::Table(_) | RenderNodeType::TextBox | RenderNodeType::Header | RenderNodeType::Footer | RenderNodeType::FootnoteArea => None,
        _ => node.children.iter().find_map(|c| first_line(c, section, para)),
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
    /// `was`의 문단마다 지금 번호. 사라졌으면 `None`이다.
    now: Vec<Option<u32>>,
    was: Kept,
}

impl Watched {
    pub(super) fn section(&self) -> u32 {
        self.section
    }

    /// 최상위 문단 `gone`개가 `at`에서 사라지고 그 자리에 `new`개가 생겼다. 첫 문단이 앞 문단에 합쳐졌으면 그 문단부터 본다.
    pub(super) fn shift(&mut self, section: u32, at: u32, gone: u32, new: u32) {
        if self.section != section || at > self.end {
            return;
        }
        let past = at + gone;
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

    /// 개체 옆의 줄을 맞춘다. 바꾼 것이 있으면 구역을 다시 짜고 `true`를 돌려준다.
    pub(super) fn settle(&self, core: &mut DocumentCore) -> Result<bool, EngineError> {
        let (s, first, end) = (self.section as usize, self.first as usize, self.end as usize);
        let section = core.document().sections.get(s).ok_or_else(EngineError::bad_position)?;
        let live = section.paragraphs.get(first..end).ok_or_else(EngineError::bad_position)?;
        let origin = |k: usize| self.now.iter().position(|n| *n == Some((first + k) as u32));
        let whole = live.len() == self.was.0.len();
        if whole && live.iter().zip(&self.was.0).enumerate().all(|(k, (p, was))| origin(k) == Some(k) && same_words(was, p) && Frame::of(was).same(p)) {
            return Ok(false);
        }
        if !live.iter().chain(&self.was.0).any(hosts) {
            return Ok(false);
        }
        let Some(mut before) = Bench::of(core, s, first, &self.was.0, self.lift) else { return Ok(false) };
        let Some(mut after) = Bench::of(core, s, first, live, self.lift) else { return Ok(false) };
        (0..self.was.0.len()).for_each(|k| before.measure(k, None));
        // 앞 문단과의 틈: 받은 문서에서 이웃이던 두 문단은 받은 틈 그대로다. 문단 모양이 바뀌었으면 위아래 간격도 바뀌었을 수 있다.
        let looks = |k: usize, b: usize| live[k].para_shape_id == self.was.0[b].para_shape_id;
        let gap = |k: usize| {
            let (a, b) = (origin(k.checked_sub(1)?)?, origin(k)?);
            let next = a + 1 == b && looks(k - 1, a) && looks(k, b);
            next.then(|| Some(top(&self.was.0[b])?.saturating_sub(seg_end(&self.was.0[a])?))).flatten()
        };
        let mut settled = live.to_vec();
        // 바로 앞 줄 있는 문단의 끝: (맞추기 전, 맞춘 뒤).
        let mut prev: Option<(i32, i32)> = None;
        for (k, p) in settled.iter_mut().enumerate() {
            let was = origin(k).map(|b| (b, &self.was.0[b]));
            // 줄 없이 받은 문단은 rhwp가 열 때마다 스스로 놓는다. 고치지 않았으면 줄을 적지 않는다: 저장본에는 없는 줄이라 쪽이 갈린다.
            if let Some((_, bare)) = was.filter(|(_, was)| was.line_segs.is_empty() && same_words(was, p)) {
                Frame::of(bare).put(p);
            }
            let Some(was_top) = top(p) else {
                after.measure(k, None);
                continue;
            };
            let was_end = seg_end(p).unwrap_or(was_top);
            let to = match prev {
                None => was_top,
                Some((old, new)) => match gap(k).unwrap_or(was_top.saturating_sub(old)) {
                    // 새 쪽이나 단에서 시작한다.
                    g if g < 0 || was_top < old => was_top,
                    g => new.saturating_add(g),
                },
            };
            // 개체의 자리는 개체 문단이 놓일 자리에서 셈하므로, 앞 문단들의 줄을 다 정한 뒤에 잰다.
            after.measure(k, Some(to.saturating_add(self.lift)));
            // 새로 잰 줄의 표지는 그 문단이나 바로 앞 문단이 받은 줄을 따른다.
            let near = (0..=k).rev().find_map(origin).and_then(|b| self.was.0[b].line_segs.first());
            let made = near.is_none_or(|l| l.tag & MADE != 0);
            if let Some(row) = choose(p, k, was, &before, &mut after, made) {
                row.put(p);
            }
            let by = top(p).map_or(0, |t| to.saturating_sub(t));
            let stored = p.source_line_seg_vertical_pos.iter_mut().flatten();
            p.line_segs.iter_mut().map(|l| &mut l.vertical_pos).chain(stored).for_each(|y| *y = y.saturating_add(by));
            prev = Some((was_end, seg_end(p).unwrap_or(to)));
        }
        let changed = settled.iter().zip(live).any(|(new, old)| !Frame::of(new).same(old));
        let paras = &mut core.document_mut().sections[s].paragraphs;
        let (head, rest) = paras.split_at_mut(end);
        if changed {
            head[first..].iter_mut().zip(&settled).for_each(|(p, new)| Frame::of(new).put(p));
        }
        if let Some((old, new)) = prev {
            shift_following(rest, Some(old), Some(new));
        }
        if changed {
            core.refresh_section_native(s).map_err(rhwp_err("그림 옆 줄 맞추기"))?;
        }
        Ok(changed)
    }
}

/// `k`번 문단이 가질 줄 배치. 지금 것을 그대로 두려면 `None`이다. 세로 자리는 부르는 쪽이 맞춘다.
fn choose(p: &Paragraph, k: usize, was: Option<(usize, &Paragraph)>, before: &Bench, after: &mut Bench, made: bool) -> Option<Frame> {
    let fresh = |p: &Paragraph| Frame::of(p).stamped(made);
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
                (!made && p.line_segs.iter().any(|l| l.tag & MADE != 0)).then(|| fresh(p))
            }
            Side::Unknown => None,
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
        // rhwp가 옆을 재지 못하는 곳이다. rhwp가 옆 문단을 바꾸었으면 물린다.
        Side::Unknown => (p.layout_float_band && !keep.same(p)).then_some(keep),
    }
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
enum Side {
    /// 옆이고, 비켜 가는 줄을 쟀다.
    Beside,
    /// 옆이 아니다.
    Clear,
    /// rhwp가 재지 못하는 개체(한 문단에 그림 둘, 서로 겹친 개체, 위아래 간격이 있는 문단 따위)의 옆이다.
    Unknown,
}

/// 문단들만 담은 작은 문서. 살아 있는 문서를 건드리지 않고 개체 옆의 줄을 잰다. 쪽 나누기 앞과 개체 문단 앞에서 구역을 끊는다: rhwp는 한
/// 개체의 옆에서 쪽이 나뉘거나 다른 개체가 나오면 재지 않는다.
struct Bench {
    core: DocumentCore,
    slots: Vec<Slot>,
    /// 본문의 위 자리(용지에서 센 HWPUNIT).
    above: i32,
    /// 지금까지 잰 개체들의 아래 끝.
    reach: i32,
    /// 앞 개체와 겹치거나 rhwp가 재지 못한 개체의 옆이다.
    lost: bool,
}

/// `doc`의 모양 표와 갈래를 그대로 쓰는 작은 문서.
pub(super) fn stand_in(doc: &Document, sections: Vec<Section>) -> DocumentCore {
    let mut core = DocumentCore::new_empty();
    core.set_document(Document {
        header: doc.header.clone(),
        doc_properties: doc.doc_properties.clone(),
        doc_info: doc.doc_info.clone(),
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
    side: Side,
}

impl Bench {
    /// `paras`는 구역 `s`의 `first`번부터 놓일 문단들. 단의 너비가 저마다 다르면 재지 않는다.
    fn of(core: &DocumentCore, s: usize, first: usize, paras: &[Paragraph], lift: i32) -> Option<Bench> {
        let doc = core.document();
        let section = doc.sections.get(s)?;
        let columns = |p: &Paragraph| p.controls.iter().rev().find_map(|c| if let Control::ColumnDef(d) = c { Some(d.clone()) } else { None });
        let mut column: ColumnDef = section.paragraphs[..first].iter().rev().find_map(columns).unwrap_or_default();
        let breaks = |p: &Paragraph| {
            let shape = doc.doc_info.para_shapes.get(usize::from(p.para_shape_id));
            p.column_type != ColumnBreakType::None || shape.is_some_and(|s| s.attr1 >> 19 & 1 != 0)
        };
        let mut sections: Vec<Section> = Vec::new();
        let mut slots = Vec::with_capacity(paras.len());
        for (k, p) in paras.iter().enumerate() {
            let fresh = k == 0 || breaks(p);
            if fresh || hosts(p) {
                let lead = Paragraph { controls: vec![Control::ColumnDef(column.clone())], ctrl_data_records: vec![None], line_segs: Vec::new(), ..Paragraph::new_empty() };
                sections.push(Section { section_def: section.section_def.clone(), paragraphs: vec![lead], ..Section::default() });
            }
            if let Some(d) = columns(p) {
                column = d;
            }
            if column.column_count > 1 && !column.same_width {
                return None;
            }
            let mut p = p.clone();
            p.layout_float_band = false;
            p.line_segs.iter_mut().for_each(|l| l.vertical_pos = l.vertical_pos.saturating_add(lift));
            let n = sections.len() - 1;
            slots.push(Slot { section: n, para: sections[n].paragraphs.len(), fresh, side: Side::Clear });
            sections[n].paragraphs.push(p);
        }
        Some(Bench { core: stand_in(doc, sections), slots, above: body_rows(section).0, reach: i32::MIN, lost: false })
    }

    /// `k`번 문단에 개체가 달렸으면 그 옆의 줄을 재고, 이 문단이 개체 옆인지 정한다. 앞에서부터 차례로 부른다. `to`는 쪽 맨 위에서 센 이
    /// 문단의 자리다(없으면 적힌 대로).
    fn measure(&mut self, k: usize, to: Option<i32>) {
        let Slot { section: s, para: i, fresh, .. } = self.slots[k];
        if fresh {
            (self.reach, self.lost) = (i32::MIN, false);
        }
        let p = &mut self.core.document_mut().sections[s].paragraphs[i];
        let y = to.or(top(p));
        let within = y.is_none_or(|y| y < self.reach);
        if hosts(p) {
            // 용지나 쪽에서 센 개체의 자리는 개체 문단의 표지 없는 첫 줄에서 셈한다.
            if let Some(l) = p.line_segs.first_mut() {
                l.tag &= !MADE;
                l.vertical_pos = to.unwrap_or(l.vertical_pos);
            }
            let end = p.controls.iter().filter(|c| floats(c)).filter_map(common).map(|c| bottom(c, y.unwrap_or(0), self.above)).max();
            let done = !p.line_segs.is_empty() && self.core.delete_text_native(s, i, 0, 0).is_ok();
            self.lost = within || !done || !self.para(k).layout_float_band;
            self.reach = self.reach.max(end.unwrap_or(i32::MAX));
        }
        self.slots[k].side = match self.para(k).layout_float_band {
            _ if self.lost && y.is_none_or(|y| y < self.reach) => Side::Unknown,
            true => Side::Beside,
            false => Side::Clear,
        };
    }

    fn side(&self, k: usize) -> Side {
        self.slots[k].side
    }

    fn para(&self, k: usize) -> &Paragraph {
        let slot = &self.slots[k];
        &self.core.document().sections[slot.section].paragraphs[slot.para]
    }

    /// 전폭으로 접은 문단.
    fn wide(&mut self, k: usize) -> Option<Paragraph> {
        let (s, i) = (self.slots[k].section, self.slots[k].para);
        self.core.reflow_body_paragraph_range_native(s, i..i + 1).ok()?;
        Some(self.para(k).clone())
    }
}

/// 개체의 아래 끝(줄과 같이 쪽 맨 위에서 센다). `host`는 개체 문단의 자리, `above`는 본문의 위 자리다. 셈할 수 없으면 끝이 없다고 본다.
fn bottom(c: &CommonObjAttr, host: i32, above: i32) -> i32 {
    let from = match (c.vert_align, c.vert_rel_to) {
        (VertAlign::Top, VertRelTo::Paper) => -above,
        (VertAlign::Top, VertRelTo::Page) => 0,
        (VertAlign::Top, VertRelTo::Para) => host,
        _ => return i32::MAX,
    };
    let high = i64::from(c.vertical_offset as i32) + i64::from(c.height) + i64::from(c.margin.bottom);
    i32::try_from(i64::from(from) + high).unwrap_or(i32::MAX)
}
