//! 받은 여러 쪽 문서를 고쳐 쪽의 내용이 넘치거나 모자라면, 뒤 쪽의 글을 한/글처럼 밀거나 당긴다.
//!
//! 한/글은 줄의 세로 자리를 쪽마다 처음부터 다시 센다(되감김). rhwp는 받은 되감김을 쪽이 시작하는 데로 읽고 늘 지키므로, 앞쪽의 글을 지우거나 더해도 뒤 쪽은
//! 그 자리에서 시작한다: 지우면 쪽 아래가 비고, 더하면 넘친 몇 줄만 든 쪽이 끼어든다. 여기서는 고친 쪽부터의 되감김을 배치 끝마다 다시 정한다.
//!
//! - 줄의 높이가 모두 받은 그대로이면 받은 자리를 그대로 놓는다([`Turns::came`]). 친 것을 지운 문서가 받은 것과 같아진다.
//! - 앞 쪽의 내용 높이가 받은 그대로이거나, 늘었어도 그 쪽에 담기거나, 줄었어도 다음 쪽의 첫 줄이 들어갈 만큼은 아니면 받은 되감김을 지킨다([`Page::holds`]).
//! - 아니면 줄의 높이를 더해 쪽의 끝을 정한다([`Flow::reckon`]). 한/글은 줄의 아래가 본문을 넘으면 넘긴다: 글만 있는 받은 쪽 1,004곳 가운데 936곳의 끝이 이 셈과
//!   꼭 같았고, 각주까지 있는 쪽은 59곳 가운데 47곳이 같았다. 옆에 글이 흐르는 개체가 있거나 표가 쪽 끝에 걸리면 셈하지 않고, 그 쪽 뒤를 이어 붙여 rhwp가 나누게 해 본다([`Flow::trial`]).
//! - 쪽이 받은 문서와 처음 같은 줄에서 시작하는 데부터는 받은 자리를 되살린다. rhwp의 쪽 나눔이 한/글과 다른 문서가 있어, 고치지 않은 뒤 쪽까지 rhwp가 다시
//!   나누게 두지 않는다.
//! - 사용자가 나눈 쪽은 넘지 않는다. 되감겼지만 쪽의 시작이 아닌 줄(여러 쪽에 걸친 표의 뒤)은 그대로 둔다.
//! - 그렇게 하고도 글이 종이 아래로 떨어지거나, 바닥을 넘은 글이 줄지도 않았는데 쪽이 늘면 물린다([`Flow::back_out`]).
//!
//! 여러 단 구역과, 줄 없는 문단이 섞여 rhwp가 자리를 새로 매긴 구역(`band::on_axis`)은 다루지 않는다. 되돌리면 배치 전의 자리를 그대로 놓는다([`Kept`]).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use rhwp::model::control::Control;
use rhwp::model::document::Section;
use rhwp::model::paragraph::{ColumnBreakType, LineSeg, Paragraph, SpaceMetric};
use rhwp::model::shape::{TextWrap, VertRelTo};
use rhwp::model::style::ParaShape;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;

use super::band::{body_rows, common, on_axis, span};
use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::{seg_advance, Frame};
use super::host_row::{around, line_of};
use super::journal::EditJournal;
use super::like_saved::print;
use super::page_fit::MADE;
use super::page_lines::{Start, Starts};
use super::zone::has_columns;
use crate::protocol::{EditCmd, HU_PER_PX};

/// 쪽이 둘 이상인 받은 구역마다, 받은 쪽의 시작들.
pub(super) type Received = BTreeMap<u32, Turns>;

/// 한 구역의 받은 쪽 시작들. 첫째는 구역의 첫 줄이다. 문단 번호는 원본의 것이다.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Turns {
    list: Vec<Turn>,
    /// 마지막 시작 뒤에 rhwp가 따로 나눈 쪽의 수.
    tail: usize,
    /// 되감겨 적혔지만 쪽의 시작이 아닌 줄.
    soft: BTreeSet<(u32, usize)>,
    /// 그 가운데 앞 문단과 같은 자리에 적힌 문단과 그 자리. 한/글은 쪽 끝을 넘은 빈 문단들을 다음 쪽으로 넘기지 않고 한자리에 겹쳐 적는다.
    piled: BTreeMap<u32, i32>,
    /// 받은 줄들과 문단들.
    rows: Vec<Row>,
    paras: Vec<Para>,
}

/// 받은 문단 하나.
#[derive(Debug, Clone, PartialEq)]
struct Para {
    /// 글과 모양을 줄인 지문([`stamp`]).
    stamp: u64,
    /// 줄 배치와 글자 모양의 수.
    frame: Frame,
    shapes: usize,
}

impl Para {
    fn of(p: &Paragraph) -> Para {
        Para { stamp: stamp(p), frame: Frame::of(p), shapes: p.char_shapes.len() }
    }

    /// 줄 배치까지 받은 그대로인가.
    fn stands(&self, p: &Paragraph) -> bool {
        self.frame.same(p) && self.shapes == p.char_shapes.len()
    }

    /// 지문이 같은 문단을 받은 대로 놓는다.
    fn put(&self, p: &mut Paragraph) {
        self.frame.put(p);
        // 받은 글자 모양에는 없던 되풀이만 걷는다.
        if p.char_shapes.chunk_by(|a, b| a.char_shape_id == b.char_shape_id).count() == self.shapes {
            p.char_shapes.dedup_by_key(|r| r.char_shape_id);
        }
    }
}

/// 되감겨 적혔고 rhwp도 쪽을 나누는 줄.
#[derive(Debug, Clone, PartialEq)]
struct Turn {
    para: u32,
    line: usize,
    /// 사용자가 나눈 쪽인가.
    hard: bool,
    /// 되감겨 적혔는가. 사용자가 나눈 쪽에는 되감지 않은 것도 있다.
    back: bool,
    /// 적힌 자리에서 문단 위 간격을 뺀 것.
    top: i32,
    page: Page,
}

/// 앞 시작부터 이 시작 앞까지.
#[derive(Debug, Clone, Default, PartialEq)]
struct Page {
    height: i64,
    /// 마지막 줄의 끝(줄 간격까지)과 바닥이 쪽의 맨 위에서 내려온 만큼.
    end: i64,
    low: i64,
    /// 글과 따로 자리를 차지하는 개체들의 높이.
    objects: i64,
    /// 각주들의 높이.
    notes: i64,
    /// 그 사이에 rhwp가 따로 나눈 쪽의 수.
    more: usize,
}

/// 본문 줄 하나.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Row {
    para: usize,
    line: usize,
    top: i32,
    left: i32,
    /// 다음 줄까지와, 줄의 높이.
    step: i32,
    high: i32,
    /// 앞 문단과의 간격과, 그 가운데 문단 위의 것. 문단의 첫 줄에만 있다.
    gap: i32,
    above: i32,
    /// 문단의 개체가 첫 줄 위에 놓였으면 그만큼과, 문단의 끝 줄이면 그 줄 아래로 개체가 더 차지하는 높이.
    lead: i32,
    room: i32,
    /// 문단의 첫 줄이면, 글과 따로 자리를 차지하는 개체들과 각주들의 높이.
    objects: i64,
    /// 이 줄에 달린 각주들의 높이([`notes`]).
    notes: i64,
    /// 옆으로 글이 흐르거나 쪽에 매인 개체가 있는 문단인가. 그런 쪽은 줄의 높이로 끝을 셈하지 못한다.
    odd: bool,
    /// rhwp가 스스로 잰 줄이라는 표지가 있는가. rhwp는 그런 줄을 되감김으로 읽지 않는다.
    made: bool,
    /// 사용자가 나눈 쪽의 첫 줄인가.
    hard: bool,
}

/// 배치를 시작하기 전의 한 구역의 줄들.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Was {
    section: u32,
    rows: Vec<Row>,
}

impl Was {
    pub(super) fn section(&self) -> u32 {
        self.section
    }
}

/// 되돌릴 때 놓을, 한 구역의 줄마다의 자리와 고칠 본문 문단들의 줄 배치. 글을 되돌려도 rhwp가 그 문단의 줄을 새로 재어, 받은 것과 줄 수가 다를 수 있다.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Kept {
    section: u32,
    /// 쪽을 잇는 구역인가([`settle`]).
    flows: bool,
    tops: Vec<i32>,
    own: Vec<(usize, Frame)>,
}

/// 사용자가 나눈 쪽인가. 한 단짜리 구역에서 단 설정만 바꾸는 나눔은 쪽을 넘기지 않는다.
fn hard(p: &Paragraph, shapes: &[ParaShape]) -> bool {
    !matches!(p.column_type, ColumnBreakType::None | ColumnBreakType::MultiColumn) || shapes.get(usize::from(p.para_shape_id)).is_some_and(|s| s.attr1 >> 19 & 1 != 0)
}

/// 문단 위와 아래의 간격. 문단 모양은 간격을 두 배로 적는다.
fn gaps(p: &Paragraph, shapes: &[ParaShape]) -> (i32, i32) {
    shapes.get(usize::from(p.para_shape_id)).map_or((0, 0), |s| (s.spacing_before / 2, s.spacing_after / 2))
}

/// 글과 따로 자리를 차지하는 개체들의 높이.
fn objects(p: &Paragraph) -> i64 {
    let apart = |c: &&Control| common(c).is_some_and(|c| !c.treat_as_char && c.text_wrap == TextWrap::TopAndBottom);
    p.controls.iter().filter(apart).map(tall).sum()
}

/// 개체가 바깥 여백까지 차지하는 높이.
fn tall(c: &Control) -> i64 {
    match c {
        Control::Table(t) => i64::from(t.common.height) + around(t),
        c => common(c).map_or(0, |c| i64::from(c.height) + i64::from(c.margin.top) + i64::from(c.margin.bottom)),
    }
}

/// 글과 겹치지 않으려고 글의 자리를 옮기지만, 문단 바로 아래에 놓이지는 않는 개체가 있는가.
fn odd(p: &Paragraph) -> bool {
    p.controls.iter().filter_map(common).filter(|c| !c.treat_as_char).any(|c| match c.text_wrap {
        TextWrap::BehindText | TextWrap::InFrontOfText => false,
        TextWrap::TopAndBottom => c.vert_rel_to != VertRelTo::Para,
        _ => true,
    })
}

/// 문단의 글과 모양과 쪽 나눔을 줄인 지문.
fn stamp(p: &Paragraph) -> u64 {
    let mut h = DefaultHasher::new();
    (print(p), std::mem::discriminant(&p.column_type)).hash(&mut h);
    h.finish()
}

/// 컨트롤에 달린 각주들의 높이. 각주마다 다음 각주와의 간격 `between`까지 센다. 표의 칸에 달린 것도 그 쪽의 아래에 놓인다.
fn notes(c: &Control, between: i64) -> i64 {
    match c {
        Control::Footnote(n) => {
            let lines = || n.paragraphs.iter().flat_map(|p| &p.line_segs);
            lines().map(|l| i64::from(seg_advance(l))).sum::<i64>() - lines().last().map_or(0, |l| i64::from(seg_advance(l) - l.line_height)) + between
        }
        Control::Table(t) => t.cells.iter().flat_map(|c| &c.paragraphs).flat_map(|p| &p.controls).map(|c| notes(c, between)).sum(),
        _ => 0,
    }
}

/// 각주의 [`notes`]를 더한 값이 `notes`인 쪽에서 각주가 차지하는 높이. 구분선 위아래의 여백에서 끝 각주 뒤의 간격을 뺀 것이 `edge`다.
fn foot(notes: i64, edge: i64) -> i64 {
    if notes > 0 { notes + edge } else { 0 }
}

fn rows(section: &Section, shapes: &[ParaShape]) -> Vec<Row> {
    let mut out = Vec::new();
    let mut below = 0;
    let between = i64::from(section.section_def.footnote_shape.between_notes_margin_hu());
    for (para, p) in section.paragraphs.iter().enumerate().filter(|(_, p)| !p.line_segs.is_empty()) {
        let (above, after) = gaps(p, shapes);
        let (hard, odd, apart) = (hard(p, shapes), odd(p), objects(p));
        let row = |(line, l): (usize, &LineSeg)| {
            let first = line == 0;
            let (gap, above, objects) = if first { (below + above, above, apart) } else { (0, 0, 0) };
            let step = seg_advance(l);
            // 글 없는 문단의 줄은 개체의 옆에 숨고, 글이 있으면 개체는 글줄 아래에 놓인다.
            let under = apart - if p.text.trim().is_empty() { i64::from(step) } else { 0 };
            let room = if line + 1 == p.line_segs.len() { i32::try_from(under.max(0)).unwrap_or(0) } else { 0 };
            Row { para, line, top: l.vertical_pos, left: l.column_start, step, high: l.line_height, gap, above, lead: 0, room, objects, notes: 0, odd, made: l.tag & MADE != 0, hard: first && hard }
        };
        let from = out.len();
        out.extend(p.line_segs.iter().enumerate().map(row));
        below = after;
        for (k, notes) in p.controls.iter().map(|c| notes(c, between)).enumerate().filter(|(_, notes)| *notes > 0) {
            out[from + line_of(p, k).unwrap_or(0).min(p.line_segs.len() - 1)].notes += notes;
        }
        // rhwp는 글자처럼 놓인 표를 키워도 그 줄에 적힌 높이를 그대로 둔다.
        for (k, c) in p.controls.iter().enumerate() {
            if matches!(c, Control::Table(t) if t.common.treat_as_char) {
                let r = &mut out[from + line_of(p, k).unwrap_or(0).min(p.line_segs.len() - 1)];
                let more = i32::try_from(tall(c)).unwrap_or(0).saturating_sub(r.high).max(0);
                (r.high, r.step) = (r.high.saturating_add(more), r.step.saturating_add(more));
            }
        }
        if apart > 0 {
            // 개체의 아래에 적힌 줄인가: 앞 줄에서(되감겼으면 쪽의 위에서) 개체만큼 더 내려왔다.
            let (r, last) = (out[from], from.checked_sub(1).map(|i| out[i]).filter(|last| last.top <= out[from].top));
            let lead = r.top.saturating_sub(last.map_or(r.above, |last| last.top.saturating_add(last.step).saturating_add(last.room).saturating_add(r.gap)));
            if i64::from(lead) + NEAR >= apart {
                out[from].lead = lead;
                out.last_mut().into_iter().for_each(|r| r.room = 0);
            }
        }
    }
    out
}

/// 개체의 높이와 줄이 비켜선 높이의 차이가 이 안이면 같은 것으로 본다(바깥 여백).
const NEAR: i64 = 1200;

/// 앞 줄에 이어지지 않고 위로 되감긴 줄인가. 그림의 양옆에 놓인 줄은 한 문단에서 같은 높이다.
fn back(rows: &[Row], i: usize) -> bool {
    let Some(was) = i.checked_sub(1).map(|k| rows[k]) else { return false };
    let now = rows[i];
    !now.made && (now.top < was.top || now.top == was.top && was.step > 0 && (now.line == 0 || now.left <= was.left))
}

/// 줄 `i`를 앞 줄에 이을 때 앞 줄에서 내려오는 만큼.
fn joined(rows: &[Row], i: usize) -> i32 {
    rows[i - 1].step.saturating_add(rows[i - 1].room).saturating_add(rows[i].gap).saturating_add(rows[i].lead)
}

/// 줄 `i`가 앞 줄에서 내려온 만큼. 되감긴 데는 앞 줄에 이어진 것으로 센다. rhwp는 새로 만들거나 키운 표의 높이를 뒤 줄의 자리에 더하지 않으므로, 그만큼 내려오지
/// 않은 줄도 그렇게 센다.
fn by(rows: &[Row], i: usize) -> i32 {
    let (was, now) = (rows[i - 1], rows[i]);
    let by = now.top.saturating_sub(was.top);
    let beside = by == 0 && now.line > 0 && now.left > was.left;
    if back(rows, i) || !beside && by < was.high.max(was.room) { joined(rows, i) } else { by }
}

/// 이어진 줄들의 높이.
fn height(rows: &[Row]) -> i64 {
    (1..rows.len()).map(|i| i64::from(by(rows, i))).sum::<i64>() + rows.last().map_or(0, |r| i64::from(r.step))
}

fn find(rows: &[Row], (para, line): Start) -> Option<usize> {
    rows.binary_search_by_key(&(para, line), |r| (r.para, r.line)).ok()
}

/// 받은 문서의 쪽 시작들을 적는다. `starts`는 구역마다 쪽의 첫 줄이다([`Starts`]).
pub(super) fn received(core: &DocumentCore, starts: &[Vec<Option<Start>>]) -> Received {
    let doc = core.document();
    let shapes = &doc.doc_info.para_shapes;
    let many = (0u32..).zip(doc.sections.iter().zip(starts)).filter(|(_, (sec, starts))| starts.len() > 1 && !has_columns(sec) && !on_axis(sec));
    many.filter_map(|(s, (sec, starts))| {
        let rows = rows(sec, shapes);
        rows.first()?;
        let turn = |i: usize, page: Page| {
            let r = rows[i];
            Turn { para: r.para as u32, line: r.line, hard: i == 0 || r.hard, back: back(&rows, i), top: r.top - r.above, page }
        };
        let mut list = vec![turn(0, Page::default())];
        let (mut from, mut more) = (0, 0);
        let mut turned = BTreeSet::new();
        for start in starts.iter().skip(1) {
            let Some(i) = start.and_then(|s| find(&rows, s)).filter(|i| *i > from && (back(&rows, *i) || rows[*i].hard)) else {
                more += 1;
                continue;
            };
            let (here, last) = (&rows[from..i], rows[i - 1]);
            // 사이에 rhwp가 나눈 쪽이 있으면 끝 줄은 적힌 자리에 있다.
            let end = if more > 0 { i64::from(last.top) + i64::from(last.step) } else { i64::from(here[0].top) + height(here) };
            let low = end - i64::from(last.step) + i64::from(last.high);
            list.push(turn(i, Page { height: height(here), end, low, objects: here.iter().map(|r| r.objects).sum(), notes: here.iter().map(|r| r.notes).sum(), more }));
            turned.insert(i);
            (from, more) = (i, 0);
        }
        let soft = || (0..rows.len()).filter(|i| back(&rows, *i) && !turned.contains(i)).map(|i| (i, rows[i]));
        let piled = soft().filter(|(i, r)| r.line == 0 && r.top == rows[i - 1].top).map(|(_, r)| (r.para as u32, r.top)).collect();
        let soft = soft().map(|(_, r)| (r.para as u32, r.line)).collect();
        let paras = sec.paragraphs.iter().map(Para::of).collect();
        (list.len() > 1).then_some((s, Turns { list, tail: more, soft, piled, rows, paras }))
    })
    .collect()
}

impl Turns {
    /// 받은 자리를 그대로 놓아도 되는 구역이면, 받은 줄 배치까지 되놓을 문단들을 준다. 구역이 모두 받은 글과 모양이면 배치가 달라진 문단들이고, 고친 데가 있어도
    /// 줄들이 받은 그대로이면 글은 받은 것인데 줄이 달리 재어진 문단들이다. `origin`은 지금 문단의 받은 번호다.
    fn came(&self, sec: &Section, rows: &[Row], origin: impl Fn(usize) -> Option<u32>) -> Option<Vec<usize>> {
        if sec.paragraphs.len() != self.paras.len() || (0..self.paras.len()).any(|i| origin(i) != Some(i as u32)) {
            return None;
        }
        let paras = || sec.paragraphs.iter().zip(&self.paras).enumerate();
        let own = || paras().filter(|(_, (p, came))| !came.stands(p));
        let same = |(_, (p, came)): (usize, (&Paragraph, &Para))| stamp(p) == came.stamp;
        if own().all(same) && paras().all(same) {
            return Some(own().map(|(i, _)| i).collect());
        }
        let alike = |a: &Row, b: &Row| (a.line, a.step, a.high, a.gap, a.objects, a.notes, a.hard) == (b.line, b.step, b.high, b.gap, b.objects, b.notes, b.hard);
        let (mut now, mut was) = (rows.chunk_by(|a, b| a.para == b.para).peekable(), self.rows.chunk_by(|a, b| a.para == b.para).peekable());
        let (mut own, mut pairs) = (Vec::new(), Vec::new());
        for (i, (p, came)) in paras() {
            let (a, b) = (now.next_if(|r| r[0].para == i).unwrap_or_default(), was.next_if(|r| r[0].para == i).unwrap_or_default());
            if a.len() == b.len() && a.iter().zip(b).all(|(a, b)| alike(a, b)) {
                pairs.extend(a.iter().zip(b));
            } else if stamp(p) == came.stamp {
                own.push(i);
            } else {
                return None;
            }
        }
        // 그림을 옮기면 줄의 높이는 그대로인데 옆의 글이 비켜 내려간다.
        let steady = |w: &[(&Row, &Row)]| {
            let ((a, b), (c, d)) = (w[0], w[1]);
            c.para > a.para + 1 || c.top < a.top || d.top < b.top || c.top - a.top == d.top - b.top
        };
        pairs.windows(2).all(steady).then_some(own)
    }

    /// 문단들 `own`의 줄과 구역의 자리를 받은 대로 놓는다.
    fn put(&self, core: &mut DocumentCore, section: usize, own: Vec<usize>) -> Result<(), EngineError> {
        let paras = &core.document().sections[section].paragraphs;
        let tops = |i: usize| self.paras[i].frame.lines().iter().map(|l| l.vertical_pos);
        let there = |(i, p): (usize, &Paragraph)| p.line_segs.iter().map(|l| l.vertical_pos).eq(tops(i));
        if own.is_empty() && paras.iter().enumerate().all(there) {
            return Ok(());
        }
        #[cfg(feature = "testkit")]
        RUNS_FOR_TEST.with(|c| c.set(c.get() + 1));
        core.begin_batch_native().map_err(rhwp_err("쪽 잇기: 배치"))?;
        let list = &mut core.document_mut().sections[section].paragraphs;
        own.iter().for_each(|i| self.paras[*i].put(&mut list[*i]));
        let tops: Vec<i32> = (0..list.len()).flat_map(tops).collect();
        let mut bent = bent(list, &tops);
        bent.extend(own);
        bent.sort_unstable();
        bent.dedup();
        list.iter_mut().flat_map(|p| &mut p.line_segs).zip(tops).for_each(|(l, v)| l.vertical_pos = v);
        let done = refresh(core, section, bent);
        done.and(core.end_batch_native().map(drop).map_err(rhwp_err("쪽 잇기: 쪽 나누기")))
    }
}

impl Page {
    /// 내용의 높이가 `now`가 되었을 때(마지막 줄의 줄 간격은 `gap`) 다음 쪽이 그대로 시작하는가. `need`는 다음 쪽의 첫 줄이 이 쪽에 들어오려면 드는
    /// 높이이고, `body`는 본문의 높이다.
    fn holds(&self, now: i64, gap: i64, need: i64, body: i64) -> bool {
        let end = self.end + now - self.height;
        if now >= self.height {
            return now == self.height || end - gap <= body.max(self.low);
        }
        // 쪽을 넘는 표의 뒤가 되감기지 않은 채 적혀 왔으면 `end`가 이 쪽에서 내려온 만큼이 아니다.
        if self.more > 0 && self.low > body {
            return false;
        }
        // 받을 때에도 들어갈 자리가 있었는데 한/글이 넘긴 것이면(묶인 문단, 한/글과 다른 높이 셈) 그 한 줄만큼은 줄어야 당긴다.
        end + need > body || self.end + need <= body && self.height - now < need
    }

    /// 다음 쪽의 첫 줄까지 더 담을 수 있더라도, 여기까지는 이 쪽에 담기는가.
    fn fits(&self, now: i64, gap: i64, body: i64) -> bool {
        now <= self.height || self.end + now - self.height - gap <= body.max(self.low)
    }
}

impl Kept {
    /// 자리를 새로 매긴 구역이면 없다.
    pub(super) fn of<'a>(core: &DocumentCore, journal: &EditJournal, section: u32, cmds: impl IntoIterator<Item = &'a EditCmd>) -> Option<Kept> {
        if journal.refolded(section) {
            return None;
        }
        let paras = &core.document().sections.get(section as usize)?.paragraphs;
        let spans = cmds.into_iter().filter_map(span).filter(|(s, ..)| *s == section).map(|(_, from, to)| from as usize..paras.len().min(to as usize + 1));
        let own: BTreeSet<usize> = spans.flatten().collect();
        let own = own.into_iter().map(|i| (i, Frame::of(&paras[i]))).collect();
        Some(Kept { section, flows: journal.turns.contains_key(&section), tops: paras.iter().flat_map(|p| &p.line_segs).map(|l| l.vertical_pos).collect(), own })
    }

    /// 쪽을 잇는 구역인가.
    pub(super) fn flows(&self) -> bool {
        self.flows
    }

    /// 배치를 시작하기 전의 그 구역. 쪽을 잇지 않는 구역이면 없다.
    pub(super) fn watch(&self, core: &DocumentCore) -> Option<Was> {
        let doc = self.flows.then_some(core.document())?;
        Some(Was { section: self.section, rows: rows(doc.sections.get(self.section as usize)?, &doc.doc_info.para_shapes) })
    }

    /// 되돌린 문서의 줄을 그때 자리에 놓는다.
    pub(super) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let section = self.section as usize;
        let Some(sec) = core.document().sections.get(section) else { return Ok(()) };
        let mut count: usize = sec.paragraphs.iter().map(|p| p.line_segs.len()).sum();
        let mut own = Vec::new();
        for (i, was) in &self.own {
            let Some(p) = sec.paragraphs.get(*i) else { return Ok(()) };
            if !was.same(p) {
                count = count + was.lines().len() - p.line_segs.len();
                own.push((*i, was));
            }
        }
        let now = sec.paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| l.vertical_pos);
        if count != self.tops.len() || own.is_empty() && now.eq(self.tops.iter().copied()) {
            return Ok(());
        }
        let paras = &mut core.document_mut().sections[section].paragraphs;
        own.into_iter().for_each(|(i, was)| was.put(&mut paras[i]));
        paras.iter_mut().flat_map(|p| &mut p.line_segs).zip(&self.tops).for_each(|(l, v)| l.vertical_pos = *v);
        core.refresh_section_native(section).map_err(rhwp_err("쪽의 자리 되돌리기"))
    }
}

/// 배치를 끝낸 뒤에 부른다. `was`는 배치를 시작하기 전의 줄들이고, `starts`는 지금의 쪽들이다.
pub(super) fn settle(core: &mut DocumentCore, journal: &EditJournal, was: &[Was], starts: &Starts) -> Result<(), EngineError> {
    for w in was.iter().filter(|w| !journal.refolded(w.section)) {
        let Some(turns) = journal.turns.get(&w.section) else { continue };
        let section = w.section as usize;
        let doc = core.document();
        let Some(sec) = doc.sections.get(section).filter(|sec| !has_columns(sec)) else { continue };
        let rows = rows(sec, &doc.doc_info.para_shapes);
        let (map, changed) = (journal.section(w.section), changed(&w.rows, &rows));
        // 줄이 그대로인 고침으로도 글이 받은 것과 같아질 수 있다(친 글자를 지움).
        if changed.is_none() && rows.iter().map(|r| r.top).eq(turns.rows.iter().map(|r| r.top)) {
            continue;
        }
        match (turns.came(sec, &rows, |para| origin(map, para)), changed) {
            (Some(own), _) => {
                starts.forget();
                turns.put(core, section, own)?;
            }
            (None, Some(changed)) => Flow::new(core, map, (section, turns, starts), rows, (&w.rows, &changed)).settle(core, &changed)?,
            _ => {}
        }
    }
    Ok(())
}

/// 지금 문단의 받은 번호.
fn origin(map: Option<&[Option<u32>]>, para: usize) -> Option<u32> {
    map.map_or(Some(para as u32), |m| m.get(para).copied().flatten())
}

/// 배치 앞뒤로 달라진 지금의 줄들. 자리까지 본다.
fn changed(was: &[Row], now: &[Row]) -> Option<Range<usize>> {
    let same = |a: &Row, b: &Row| (a.top, a.step, a.high, a.gap, a.objects, a.notes, a.hard) == (b.top, b.step, b.high, b.gap, b.objects, b.notes, b.hard);
    let head = was.iter().zip(now).take_while(|(a, b)| same(a, b)).count();
    if head == was.len() && head == now.len() {
        return None;
    }
    let most = was.len().min(now.len()) - head;
    let tail = was.iter().rev().zip(now.iter().rev()).take(most).take_while(|(a, b)| same(a, b)).count();
    Some(head..now.len() - tail)
}

/// 줄들을 `tops`로 옮길 때 다시 짜야 하는 문단: 줄들이 함께 옮겨 가지 않는 문단과, 앞이나 뒤 문단과 달리 옮겨 가는 개체가 든 문단.
fn bent(paras: &[Paragraph], tops: &[i32]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut from = 0;
    let mut last: Option<(usize, i32)> = None;
    for (i, p) in paras.iter().enumerate().filter(|(_, p)| !p.line_segs.is_empty()) {
        let by = |(l, top): (&LineSeg, &i32)| top.wrapping_sub(l.vertical_pos);
        let mut moved = p.line_segs.iter().zip(&tops[from..]).map(by);
        let first = moved.next().unwrap_or(0);
        let apart = last.filter(|(_, by)| *by != first).map(|(k, _)| k);
        out.extend(apart.filter(|k| !paras[*k].controls.is_empty()));
        if moved.any(|by| by != first) || apart.is_some() && !p.controls.is_empty() {
            out.push(i);
        }
        from += p.line_segs.len();
        last = Some((i, tops[from - 1].wrapping_sub(p.line_segs[p.line_segs.len() - 1].vertical_pos)));
    }
    out.dedup();
    out
}

/// 줄의 자리를 옮긴 구역의 쪽을 다시 나누게 한다. 배치 안에서 부른다.
///
/// 구역을 모두 다시 짜고 재면(`refresh_section_native`) 쪽을 나누는 것보다 더 드는 문서가 있다. rhwp는 글을 넣을 때 뒤 문단의 줄을 옮기고도 고친 문단만 다시
/// 짜므로, 여기서도 `bent`만 다시 짜게 한다. 그것만 하는 공개 명령이 없어, 빈 범위의 글자 모양을 바꾸라고 한다. 그 명령은 부를 때마다 문서의 모양을 모두 다시
/// 풀므로, 그 품이 더 들면 구역을 모두 다시 짠다.
fn refresh(core: &mut DocumentCore, section: usize, mut bent: Vec<usize>) -> Result<(), EngineError> {
    let doc = core.document();
    let paras = &doc.sections[section].paragraphs;
    let (shapes, all) = (doc.doc_info.char_shapes.len(), doc.doc_info.char_shapes.len() + doc.doc_info.para_shapes.len());
    if bent.is_empty() {
        bent.push(0);
    }
    // 없는 모양을 가리키는 글 없는 문단에서는 그 명령이 모양을 새로 만든다.
    let known = |i: &usize| !paras[*i].text.is_empty() || paras[*i].char_shapes.iter().all(|c| (c.char_shape_id as usize) < shapes);
    if !bent.iter().all(known) || bent.len() * (all + paras.len() / 8) > paras.len() * 10 {
        return core.refresh_section_native(section).map_err(rhwp_err("쪽 잇기"));
    }
    for i in bent {
        // 글 없는 문단에서는 범위가 문단 전체라, 값이 같은 앞 모양의 번호로 바뀔 수 있다. 받은 번호를 되놓는다.
        let refs = core.document().sections[section].paragraphs[i].char_shapes.clone();
        core.apply_char_format_native(section, i, 0, 0, "{}").map_err(rhwp_err("쪽 잇기: 문단 다시 짜기"))?;
        core.document_mut().sections[section].paragraphs[i].char_shapes = refs;
    }
    Ok(())
}

/// 나누어 본 것: 토막의 첫 줄과 되감은 줄들 → 그렇게 나뉜 쪽들의 첫 줄.
type Tries = BTreeMap<(usize, BTreeSet<usize>), Vec<usize>>;

/// 고친 구역 하나. 줄의 번호는 `rows`의 것이다.
struct Flow<'a> {
    section: usize,
    turns: &'a Turns,
    starts: &'a Starts,
    rows: Vec<Row>,
    /// 받은 쪽 시작이 지금도 그 자리에 있는 줄: 줄 → 몇째 시작.
    at: BTreeMap<usize, usize>,
    /// 사용자가 나눈 쪽의 첫 줄들과 구역의 첫 줄, 구역의 끝.
    walls: Vec<usize>,
    /// 앞 문단과 같은 자리에 적혀 온 문단의 첫 줄과 그 자리([`Turns::piled`]).
    piled: BTreeMap<usize, i32>,
    /// 되감겨 있는 줄들. 받은 것도, 우리가 나뉜 쪽에 맞추어 되감은 것도 있다.
    old: BTreeSet<usize>,
    /// 되감겨 있지만 쪽의 시작이 아닌 줄들([`Turns::soft`]).
    soft: BTreeSet<usize>,
    /// 되감겨 있는 줄 가운데 고친 줄들 뒤에서, 고치기 전에도 쪽의 시작이던 줄들. 거기서 쪽이 시작하면 그 뒤는 고치기 전과 같다.
    stood: BTreeSet<usize>,
    body: i64,
    /// 쪽에 각주가 있으면 각주 말고 더 드는 높이([`foot`]).
    edge: i64,
    /// 내용이 늘지 않은 고침인가.
    less: bool,
    /// 지금의 쪽은 나누어 본 것이라([`Flow::trial`]) 같은 자리라도 다시 나누어야 하는가.
    tried: Cell<bool>,
    /// 이 고침에서 쪽을 나눈 횟수와, 나누어 본 것들([`Flow::trial`]).
    spent: Cell<usize>,
    known: RefCell<Tries>,
}

/// 어느 쪽의 끝.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    /// 다음 쪽이 이 줄에서 시작한다.
    At(usize),
    /// 남은 줄이 모두 이 쪽에 든다.
    Rest,
    /// 줄의 높이로는 모른다.
    Ask,
}

/// 한 토막(사용자가 나눈 쪽 사이)에서 정한 것.
#[derive(Default)]
struct Plan {
    /// 되감을 줄들.
    turns: BTreeSet<usize>,
    /// 그 가운데 rhwp에게 나누어 보게 하지 않고 정한 것들.
    own: Vec<usize>,
    /// 남은 줄이 모두 든다고 셈한 쪽의 첫 줄.
    last: Option<usize>,
}

/// 정한 대로 되감았는데 rhwp가 달리 나눈 데.
#[derive(Default)]
struct Doubt {
    /// 지키지 못한 시작들.
    broken: BTreeSet<usize>,
    /// 끝을 rhwp에게 물어야 하는 쪽들의 첫 줄.
    ask: BTreeSet<usize>,
}

/// 한 번의 고침에서 rhwp에게 쪽의 끝을 하나씩 묻는 횟수. 넘으면 남은 쪽을 한꺼번에 묻는다.
const ASKS: usize = 3;

/// 정한 것과 rhwp의 쪽이 다를 때 다시 정하는 횟수.
const ROUNDS: usize = 6;

/// 한 번의 고침에서 쪽을 나누는 횟수. 넘으면 남은 쪽을 한꺼번에 묻고, 달라도 다시 정하지 않는다.
const MOST: usize = 8;

/// 글이 종이 아래로 떨어지지 않았는지 그려 보는 쪽의 수.
const LOOKS: usize = 8;

impl<'a> Flow<'a> {
    fn new(core: &DocumentCore, map: Option<&[Option<u32>]>, (section, turns, starts): (usize, &'a Turns, &'a Starts), rows: Vec<Row>, (was, changed): (&[Row], &Range<usize>)) -> Flow<'a> {
        let sec = &core.document().sections[section];
        let place: BTreeMap<u32, usize> = (0..sec.paragraphs.len()).filter_map(|i| Some((origin(map, i)?, i))).collect();
        let is_wall = |i: usize| i == 0 || rows[i].hard;
        let mut at = BTreeMap::new();
        for (t, turn) in turns.list.iter().enumerate() {
            let Some(&para) = place.get(&turn.para) else { continue };
            let same = |i: &usize| turn.hard == is_wall(*i);
            let last = at.last_key_value().map(|(i, _)| *i);
            if let Some(i) = find(&rows, (para, turn.line)).filter(same).filter(|i| last.is_none_or(|l| *i > l)) {
                at.insert(i, t);
            }
        }
        let walls: Vec<usize> = (0..rows.len()).filter(|i| is_wall(*i)).chain([rows.len()]).collect();
        let is_soft = |i: &usize| rows[*i].top != 0 && origin(map, rows[*i].para).is_some_and(|p| turns.soft.contains(&(p, rows[*i].line)));
        let piled = turns.piled.iter().filter_map(|(p, top)| Some((find(&rows, (*place.get(p)?, 0))?, *top))).collect();
        let (soft, old): (BTreeSet<usize>, BTreeSet<usize>) = (0..rows.len()).filter(|i| back(&rows, *i)).partition(is_soft);
        // 뒤가 그대로여도, 쪽의 첫 줄들을 지워 그 자리에 온 줄은 고치기 전에 쪽의 시작이 아니었다.
        let stood = old.range(changed.end..).copied().filter(|i| back(was, i + was.len() - rows.len())).collect();
        let (above, below) = body_rows(sec);
        let tall = |rows: &[Row]| rows.iter().map(|r| i64::from(r.step) + i64::from(r.gap) + r.objects + r.notes).sum::<i64>();
        let less = tall(&rows) <= tall(was);
        let shape = &sec.section_def.footnote_shape;
        let edge = i64::from(shape.separator_above_margin_hu()) + i64::from(shape.separator_below_margin_hu()) - i64::from(shape.between_notes_margin_hu());
        Flow { section, turns, starts, at, walls, piled, old, soft, stood, body: i64::from(below - above), edge, less, tried: Cell::new(false), spent: Cell::new(0), known: RefCell::default(), rows }
    }

    fn settle(&self, core: &mut DocumentCore, changed: &Range<usize>) -> Result<(), EngineError> {
        let pages = core.page_count();
        for w in self.walls.windows(2) {
            let here = w[0]..w[1];
            if changed.start >= here.end || changed.end < here.start || here.is_empty() {
                continue;
            }
            let mut doubt = Doubt::default();
            for _ in 0..ROUNDS {
                let plan = self.plan(core, &here, changed, &doubt)?;
                self.turn(core, &here, &plan.turns, false)?;
                if self.agrees(core, &here, &plan, &mut doubt) || self.spent.get() >= MOST {
                    break;
                }
            }
        }
        self.back_out(core, pages, changed)
    }

    /// 토막 `here`에서 되감을 줄들을 정한다.
    fn plan(&self, core: &mut DocumentCore, here: &Range<usize>, changed: &Range<usize>, doubt: &Doubt) -> Result<Plan, EngineError> {
        let inside = here.start + 1..here.end;
        if inside.is_empty() {
            return Ok(Plan::default());
        }
        let old = |from: usize| self.old.range(from.max(inside.start)..inside.end).copied();
        // 고친 줄 앞은 그대로다. 문단의 첫 줄이나 끝 줄만 떼어 놓지 않는 규칙과 다음 문단과 묶는 규칙이 있어, 바로 앞 문단의 것은 다시 본다.
        let near = self.rows.get(changed.start).map_or(self.rows[self.rows.len() - 1].para + 1, |r| r.para);
        let mut plan = Plan { turns: old(0).take_while(|i| self.rows[*i].para + 1 < near).collect(), ..Plan::default() };
        // 마지막으로 정한 쪽의 시작.
        let mut before = plan.turns.last().copied().unwrap_or(here.start);
        let mut asked = 0;
        loop {
            if before == here.start && before >= changed.end || self.stood.contains(&before) {
                plan.turns.extend(old(before + 1));
                return Ok(plan);
            }
            if let Some(i) = self.kept(core, before, inside.end, doubt) {
                plan.turns.insert(i);
                plan.own.push(i);
                before = i;
                continue;
            }
            let end = if doubt.ask.contains(&before) { End::Ask } else { self.reckon(before, inside.end) };
            let mut lost = false;
            let mut next = match end {
                End::At(i) => i,
                End::Rest => {
                    plan.last = Some(before);
                    return Ok(plan);
                }
                End::Ask => {
                    let rest = self.at.range(before + 1..inside.end).next().is_some() || old(before + 1).next().is_some();
                    let same = !self.tried.get() && plan.turns.iter().copied().eq(old(0).take_while(|i| *i <= before));
                    if !rest && same && self.pages(&self.starts(core), before, here.end) <= self.more(before, here.end) {
                        return Ok(plan);
                    }
                    asked += 1;
                    let starts = self.trial(core, here, &plan.turns)?;
                    // rhwp는 덜 찬 쪽의 문단 가운데에서 되감긴 줄을 쪽의 시작으로 읽지 않을 때가 있다. 그러면 되감은 채 두고 다음 쪽부터 따른다.
                    lost = before > here.start && !starts.contains(&before);
                    if lost {
                        plan.own.retain(|i| *i != before);
                    }
                    let after = before;
                    let mut ahead = starts.into_iter().filter(|i| (after + 1..inside.end).contains(i));
                    let Some(next) = ahead.next() else { return Ok(plan) };
                    if asked > ASKS || self.spent.get() >= MOST {
                        plan.turns.insert(next);
                        before = next;
                        let known = |i: usize| self.at.contains_key(&i) || self.stood.contains(&i);
                        for i in ahead {
                            if known(before) {
                                break;
                            }
                            plan.turns.insert(i);
                            before = i;
                        }
                        if known(before) {
                            continue;
                        }
                        return Ok(plan);
                    }
                    next
                }
            };
            // 받은 시작까지 이 쪽에 담기면 그보다 일찍 넘기지 않는다.
            let fit = self.received(before, inside.end, doubt, |_, page, now, gap, body| page.fits(now, gap, body));
            if let Some(k) = fit.filter(|k| !lost && next <= *k) {
                next = k;
                plan.own.push(k);
            } else if end != End::Ask {
                plan.own.push(next);
            }
            plan.turns.insert(next);
            before = next;
        }
    }

    /// `before`에서 시작한 쪽이 그대로 끝나는 받은 시작. 앞이 밀리거나 당겨져 쪽이 다른 줄에서 시작해도, 남은 자리가 받아 내면 다음 쪽은 받은 그대로다.
    fn kept(&self, core: &DocumentCore, before: usize, end: usize, doubt: &Doubt) -> Option<usize> {
        self.received(before, end, doubt, |i, page, now, gap, body| page.holds(now, gap, self.need(core, i), body))
    }

    /// `before` 뒤의 받은 시작 가운데, 그 앞까지의 높이(`now`)와 마지막 줄의 줄 간격(`gap`), 각주를 뺀 본문의 높이(`body`)가 `ok`인 첫째.
    fn received(&self, before: usize, end: usize, doubt: &Doubt, ok: impl Fn(usize, &Page, i64, i64, i64) -> bool) -> Option<usize> {
        let page = |(i, t): (&usize, &usize)| (*i, &self.turns.list[*t].page);
        let holds = |(i, page): &(usize, &Page)| {
            let (rows, last) = (&self.rows[before..*i], self.rows[*i - 1]);
            let same = page.objects == rows.iter().map(|r| r.objects).sum::<i64>();
            // 각주도 쪽의 자리를 쓴다.
            let (notes, came) = (foot(rows.iter().map(|r| r.notes).sum(), self.edge), foot(page.notes, self.edge));
            same && !doubt.broken.contains(i) && ok(*i, page, height(rows) + notes - came, i64::from(last.step - last.high), self.body - came)
        };
        // 쪽보다 큰 표가 있으면 두 시작의 사이가 한 쪽보다 높다.
        self.at.range(before + 1..end).map(page).take_while(|(i, page)| height(&self.rows[before..*i]) <= self.body + page.height).find(holds)?.0.into()
    }

    /// `before`에서 시작한 쪽이 어디서 끝나는지 줄의 높이로 셈한다.
    fn reckon(&self, before: usize, end: usize) -> End {
        let (mut y, mut notes) = (i64::from(self.head(before)), 0);
        for i in before..end {
            let r = self.rows[i];
            notes += r.notes;
            let body = self.body - foot(notes, self.edge);
            if i > before {
                if self.piled.get(&i).is_some_and(|top| i64::from(*top) == y) {
                    continue;
                }
                if self.soft.contains(&i) {
                    return End::Ask;
                }
                y += i64::from(self.step(i));
            }
            let (high, room) = (i64::from(r.high), i64::from(r.room));
            if r.odd || high > body {
                return End::Ask;
            }
            if y + high > body {
                return if i > before { End::At(i) } else { End::Ask };
            }
            // 쪽 끝에 걸린 표는 나뉘거나 통째로 넘어간다.
            if room > 0 && y + high + room > body {
                return End::Ask;
            }
        }
        End::Rest
    }

    /// 줄 `i`가 앞 줄에서 내려온 만큼.
    fn step(&self, i: usize) -> i32 {
        if self.old.contains(&i) || self.piled.contains_key(&i) { joined(&self.rows, i) } else { by(&self.rows, i) }
    }

    /// 줄 `i`가 쪽의 맨 위에 올 때 쪽의 위에서 내려온 만큼.
    fn head(&self, i: usize) -> i32 {
        if i == 0 {
            return self.rows[0].top;
        }
        let r = self.rows[i];
        let top = self.at.get(&i).map(|t| &self.turns.list[*t]).filter(|t| t.back).map_or(r.lead, |t| t.top);
        top.saturating_add(r.above)
    }

    /// 받은 문서에서 `before` 뒤로 토막의 끝까지 rhwp가 따로 나눈 쪽의 수.
    fn more(&self, before: usize, end: usize) -> usize {
        let Some(t) = self.at.get(&before) else { return 0 };
        match self.turns.list.get(t + 1) {
            None if end == self.rows.len() => self.turns.tail,
            Some(next) if self.at.get(&end) == Some(&(t + 1)) => next.page.more,
            _ => 0,
        }
    }

    /// 줄 `i`에서 시작하는 쪽.
    fn page(&self, starts: &[Option<Start>], i: usize) -> Option<usize> {
        let Some(r) = self.rows.get(i) else { return Some(starts.len()) };
        if i == 0 { Some(0) } else { starts.iter().position(|s| *s == Some((r.para, r.line))) }
    }

    /// 줄 `i`에서 시작하는 쪽이거나, rhwp가 거기서 나누지 않았으면 그 줄이 든 쪽.
    fn held(&self, starts: &[Option<Start>], i: usize) -> usize {
        self.page(starts, i).unwrap_or_else(|| self.page_of(starts, i))
    }

    /// `before`가 든 쪽 다음부터 `end` 앞까지 시작하는 쪽의 수.
    fn pages(&self, starts: &[Option<Start>], before: usize, end: usize) -> usize {
        self.page(starts, end).map_or(0, |b| b.saturating_sub(self.held(starts, before) + 1))
    }

    fn starts(&self, core: &DocumentCore) -> Vec<Option<Start>> {
        self.starts.of(core, self.section as u32).starts.clone()
    }

    /// 되감은 대로 쪽이 나뉘었는가. rhwp가 그 앞에서 쪽을 더 나누었으면 그곳을 `doubt`에 적는다.
    fn agrees(&self, core: &DocumentCore, here: &Range<usize>, plan: &Plan, doubt: &mut Doubt) -> bool {
        if plan.own.is_empty() && plan.last.is_none() {
            return true;
        }
        let starts = self.starts(core);
        let before = |i: usize| plan.turns.range(..i).next_back().copied().unwrap_or(here.start);
        let more = |i: usize| self.at.get(&i).map_or(0, |t| self.turns.list[*t].page.more);
        let stands = |i: usize| self.page(&starts, i).is_some_and(|b| b <= self.held(&starts, before(i)) + more(i) + 1);
        if let Some(bad) = plan.own.iter().copied().find(|i| !stands(*i)) {
            doubt.broken.insert(bad);
            return !doubt.ask.insert(before(bad));
        }
        let over = plan.last.filter(|last| self.pages(&starts, *last, here.end) > self.more(*last, here.end));
        over.is_none_or(|last| !doubt.ask.insert(last))
    }

    /// 줄 `i`가 앞 쪽에 들어가려면 드는 높이.
    fn need(&self, core: &DocumentCore, i: usize) -> i64 {
        let r = self.rows[i];
        let p = &core.document().sections[self.section].paragraphs[r.para];
        // 표는 첫 줄만 들어가도 나뉜다.
        let first = |c: &Control| match c {
            Control::Table(t) if !t.common.treat_as_char => t.cells.iter().filter(|c| c.row == 0 && c.row_span == 1).map(|c| i64::from(c.height)).max(),
            c => common(c).filter(|c| !c.treat_as_char && c.text_wrap == TextWrap::TopAndBottom).map(|c| i64::from(c.height)),
        };
        let first = p.controls.iter().filter_map(first).min().filter(|_| r.line == 0).unwrap_or(0);
        i64::from(r.gap) + i64::from(r.high).max(first)
    }

    /// 토막 `here`에서 `turns`만 되감고 쪽을 나누어 본 쪽의 첫 줄들.
    fn trial(&self, core: &mut DocumentCore, here: &Range<usize>, turns: &BTreeSet<usize>) -> Result<Vec<usize>, EngineError> {
        let key = (here.start, turns.clone());
        if let Some(starts) = self.known.borrow().get(&key) {
            return Ok(starts.clone());
        }
        self.turn(core, here, turns, true)?;
        let starts: Vec<usize> = self.starts(core).into_iter().flatten().filter_map(|s| find(&self.rows, s)).collect();
        self.known.borrow_mut().insert(key, starts.clone());
        Ok(starts)
    }

    /// 토막 `here`의 되감김을 `turns`로 하고 쪽을 다시 나눈다. 다른 토막의 줄은 옮기지 않는다.
    fn turn(&self, core: &mut DocumentCore, here: &Range<usize>, turns: &BTreeSet<usize>, free: bool) -> Result<(), EngineError> {
        self.place(core, here, self.lay(here, turns), free)
    }

    /// 줄들 `here`를 `tops`에 놓고 쪽을 다시 나눈다.
    ///
    /// `free`이면 rhwp가 스스로 나누게 한다. rhwp는 받은 줄이 쪽의 끝에 걸리면 그 쪽 첫 문단의 첫 줄에서 내려온 만큼으로 넘침을 다시 셈하는데(뒤 문단과 묶는
    /// 규칙), 문단의 가운데에서 시작한 쪽이면 그 문단의 앞부분만큼 틀려 한두 줄을 일찍 넘긴다. 잰 줄에는 그러지 않으므로 나누어 보는 동안만 잰 줄로 보이게 한다.
    fn place(&self, core: &mut DocumentCore, here: &Range<usize>, tops: Vec<i32>, free: bool) -> Result<(), EngineError> {
        let paras = self.rows[here.start].para..=self.rows[here.end - 1].para;
        let lines = |p: &Paragraph| p.line_segs.iter().map(|l| l.vertical_pos).collect::<Vec<_>>();
        let now = core.document().sections[self.section].paragraphs[paras.clone()].iter().flat_map(lines);
        if now.eq(tops.iter().copied()) && !free && !self.tried.get() {
            return Ok(());
        }
        #[cfg(feature = "testkit")]
        RUNS_FOR_TEST.with(|c| c.set(c.get() + 1));
        self.starts.forget();
        self.tried.set(free);
        self.spent.set(self.spent.get() + 1);
        core.begin_batch_native().map_err(rhwp_err("쪽 잇기: 배치"))?;
        let list = &mut core.document_mut().sections[self.section].paragraphs[paras.clone()];
        let bent = bent(list, &tops);
        list.iter_mut().flat_map(|p| &mut p.line_segs).zip(tops).for_each(|(l, v)| l.vertical_pos = v);
        let done = refresh(core, self.section, bent.iter().map(|i| paras.start() + i).collect());
        // 표지는 쪽을 나누는 데만 보인다. 줄을 짤 때 보이면 잰 줄의 글자 폭으로 짠다.
        let mut stamped = Vec::new();
        let list = &mut core.document_mut().sections[self.section].paragraphs[paras.clone()];
        for (i, p) in list.iter_mut().enumerate().filter(|(_, p)| free && p.layout_space_metrics.is_empty() && !p.line_segs.is_empty()) {
            p.layout_space_metrics = p.line_segs.iter().map(|l| (l.text_start, SpaceMetric::HalfCell)).collect();
            stamped.push(i);
        }
        let ended = core.end_batch_native().map(drop).map_err(rhwp_err("쪽 잇기: 쪽 나누기"));
        let list = &mut core.document_mut().sections[self.section].paragraphs[paras];
        stamped.into_iter().for_each(|i| list[i].layout_space_metrics.clear());
        done.and(ended)
    }

    /// 토막 `here`의 되감김이 `turns`일 때 줄마다의 자리.
    fn lay(&self, here: &Range<usize>, turns: &BTreeSet<usize>) -> Vec<i32> {
        let mut out: Vec<i32> = Vec::with_capacity(here.len());
        let mut by = 0i32;
        for i in here.clone() {
            let r = self.rows[i];
            let last = out.last().copied();
            if last.is_none() {
                // 사용자가 나눈 쪽도 처음부터 센다. 되감지 않고 받은 것은 그대로 둔다.
                let counted = self.at.get(&i).is_none_or(|t| self.turns.list[*t].back);
                by = if i > 0 && counted { self.head(i).saturating_sub(r.top) } else { 0 };
            } else if let Some(last) = last.filter(|last| self.old.contains(&i) || turns.contains(&i) || self.piled.get(&i).is_some_and(|top| top != last)) {
                // 겹쳐 적힌 문단은 앞 문단이 그 자리를 떠나면 앞 문단에 이어진다.
                let top = if turns.contains(&i) { self.head(i) } else { last.saturating_add(joined(&self.rows, i)) };
                by = top.saturating_sub(r.top);
            } else if let Some(top) = self.piled.get(&i) {
                by = top.saturating_sub(r.top);
            } else if r.top < self.rows[i - 1].top {
                by = 0;
            }
            out.push(r.top.saturating_add(by));
        }
        out
    }

    /// 다시 정한 쪽이 그대로 둔 것보다 나쁘면 도로 놓는다: 글이 종이 아래로 더 떨어지거나, 바닥을 넘은 글이 줄지도 않았는데(또는 내용이 늘지 않았는데) 쪽이
    /// 늘었다. `pages`는 그대로 두었을 때의 쪽 수다.
    fn back_out(&self, core: &mut DocumentCore, pages: u32, changed: &Range<usize>) -> Result<(), EngineError> {
        let was: Vec<i32> = self.rows.iter().map(|r| r.top).collect();
        let now: Vec<i32> = core.document().sections[self.section].paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| l.vertical_pos).collect();
        if now == was {
            return Ok(());
        }
        let all = self.starts.of(core, self.section as u32);
        let (first, after) = (all.first, &all.starts);
        let more = core.page_count() > pages;
        let fallen: usize = self.loose(after, &now, changed).into_iter().take(LOOKS).map(|page| below(core, first + page).1).sum();
        if fallen == 0 && !more {
            return Ok(());
        }
        // 고친 줄들이 든 쪽과 그다음 쪽에서 바닥과 종이를 넘은 글.
        let look = |core: &DocumentCore, starts: &[Option<Start>]| {
            let (from, to) = (self.page_of(starts, changed.start), self.page_of(starts, changed.end.max(changed.start + 1) - 1) + 1);
            let pages = (from..(to + 1).min(starts.len())).take(LOOKS).map(|page| below(core, first + page));
            pages.fold((0, 0), |(a, b), (c, d)| (a + c, b + d))
        };
        let still = look(core, after).0;
        let whole = 0..self.rows.len();
        self.place(core, &whole, was, false)?;
        let (over, low) = look(core, &self.starts(core));
        if fallen > low || fallen == 0 && (self.less || over <= still) {
            return Ok(());
        }
        self.place(core, &whole, now, false)
    }

    /// 줄 `i`가 든 쪽(앞 쪽에서 이어진 표로 시작하는 쪽은 그 앞 쪽으로 본다).
    fn page_of(&self, starts: &[Option<Start>], i: usize) -> usize {
        let key = self.rows.get(i).map_or((usize::MAX, 0), |r| (r.para, r.line));
        starts.iter().rposition(|s| s.is_some_and(|s| s <= key)).unwrap_or(0)
    }

    /// 줄이 `tops`에 놓였을 때, 고친 줄이 든 쪽부터 글이 바닥 아래로 내려갔을 수 있는 쪽들: 앞 쪽에서 이어진 표로 시작하거나, 줄의 자리가 본문을 넘는다.
    fn loose(&self, starts: &[Option<Start>], tops: &[i32], changed: &Range<usize>) -> Vec<usize> {
        let row = |page: usize| starts[page].and_then(|s| find(&self.rows, s));
        let deep = |page: usize| {
            let Some(i) = (if page == 0 { Some(0) } else { row(page) }) else { return true };
            let end = (page + 1..starts.len()).find_map(row).unwrap_or(self.rows.len());
            let base = i64::from(tops[i]) - i64::from(self.head(i));
            (i..end).any(|k| i64::from(tops[k]) - base + i64::from(self.rows[k].high) > self.body + SLACK)
        };
        (self.page_of(starts, changed.start)..starts.len()).filter(|page| deep(*page)).collect()
    }
}

/// 본문의 바닥을 넘었다고 보지 않는 만큼(HWPUNIT). 한/글이 쓴 쪽에도 이만큼 넘는 것이 있다.
const SLACK: i64 = 225;

/// 쪽 `page`의 본문에서, 본문의 바닥(각주가 있으면 각주의 위)을 넘은 글 토막과 종이 아래로 떨어진 글 토막의 수.
fn below(core: &DocumentCore, page: usize) -> (usize, usize) {
    fn walk(n: &RenderNode, body: Option<f64>, (foot, paper): (f64, f64), out: &mut (usize, usize)) {
        let bottom = n.bbox.y + n.bbox.height;
        let body = match &n.node_type {
            RenderNodeType::Header | RenderNodeType::Footer | RenderNodeType::MasterPage | RenderNodeType::FootnoteArea => return,
            RenderNodeType::Body { .. } => Some(bottom.min(foot)),
            _ => body,
        };
        if let (RenderNodeType::TextRun(r), Some(body)) = (&n.node_type, body) {
            if !r.text.trim().is_empty() {
                out.0 += usize::from(bottom > body + SLACK as f64 / f64::from(HU_PER_PX));
                out.1 += usize::from(n.bbox.y + n.bbox.height * 0.7 > paper);
            }
        }
        n.children.iter().for_each(|c| walk(c, body, (foot, paper), out));
    }
    fn foot(n: &RenderNode) -> f64 {
        let own = if matches!(n.node_type, RenderNodeType::FootnoteArea) && !n.children.is_empty() { n.bbox.y } else { f64::MAX };
        n.children.iter().map(foot).fold(own, f64::min)
    }
    let mut out = (0, 0);
    if let Some(tree) = u32::try_from(page).ok().and_then(|page| core.build_page_render_tree(page).ok()) {
        walk(&tree.root, None, (foot(&tree.root), tree.root.bbox.y + tree.root.bbox.height), &mut out);
    }
    out
}

#[cfg(feature = "testkit")]
thread_local! {
    static RUNS_FOR_TEST: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// 시험용: 이 스레드에서 되감김을 다시 정하느라 쪽을 나눈 횟수.
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub fn flow_runs_for_test() -> u32 {
    RUNS_FOR_TEST.with(std::cell::Cell::get)
}
