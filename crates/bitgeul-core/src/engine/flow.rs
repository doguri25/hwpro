//! 받은 여러 쪽 문서를 고쳐 쪽의 내용이 넘치거나 모자라면, 뒤 쪽의 글을 한/글처럼 밀거나 당긴다.
//!
//! 한/글은 줄의 세로 자리를 쪽마다 처음부터 다시 센다(되감김). rhwp는 받은 되감김을 쪽이 시작하는 데로 읽고 늘 지키므로, 앞쪽의 글을 지우거나 더해도 뒤 쪽은
//! 그 자리에서 시작한다: 지우면 쪽 아래가 비고, 더하면 넘친 몇 줄만 든 쪽이 끼어든다. 여기서는 고친 쪽부터의 되감김을 배치 끝마다 다시 정한다.
//!
//! - 앞 쪽의 내용 높이가 받은 그대로이거나, 늘었어도 그 쪽에 담기거나, 줄었어도 다음 쪽의 첫 줄이 들어갈 만큼은 아니면 받은 되감김을 지킨다([`Page::holds`]).
//! - 아니면 그 뒤를 모두 이어 붙이고 rhwp가 쪽을 나누게 해 본다([`Flow::trial`]). 나뉜 쪽마다 되감아 두고, 쪽이 받은 문서와 처음 같은 줄에서 시작하는 데부터는
//!   받은 자리를 되살린다. rhwp의 쪽 나눔이 한/글과 다른 문서가 있어, 고치지 않은 뒤 쪽까지 rhwp가 다시 나누게 두지 않는다.
//! - 사용자가 나눈 쪽은 넘지 않는다. 되감겼지만 쪽의 시작이 아닌 줄(여러 쪽에 걸친 표의 뒤)은 그대로 둔다.
//!
//! 여러 단 구역과, 줄 없는 문단이 섞여 rhwp가 자리를 새로 매긴 구역(`band::on_axis`)은 다루지 않는다. 되돌리면 배치 전의 자리를 그대로 놓는다([`Kept`]).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use rhwp::model::control::Control;
use rhwp::model::document::Section;
use rhwp::model::paragraph::{ColumnBreakType, LineSeg, Paragraph, SpaceMetric};
use rhwp::model::shape::TextWrap;
use rhwp::model::style::ParaShape;
use rhwp::DocumentCore;

use super::band::{body_rows, common, on_axis};
use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::seg_advance;
use super::journal::EditJournal;
use super::page_fit::MADE;
use super::page_lines::{page_starts, Start};
use super::zone::has_columns;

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
    /// 앞 문단과의 간격. 문단의 첫 줄에만 있다.
    gap: i32,
    /// 문단의 첫 줄이면, 글과 따로 자리를 차지하는 개체들과 각주들의 높이.
    objects: i64,
    notes: i64,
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

/// 되돌릴 때 놓을, 한 구역의 줄마다의 자리.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Kept {
    section: u32,
    tops: Vec<i32>,
}

/// 사용자가 나눈 쪽인가. 한 단짜리 구역에서 단 설정만 바꾸는 나눔은 쪽을 넘기지 않는다.
fn hard(p: &Paragraph, shapes: &[ParaShape]) -> bool {
    !matches!(p.column_type, ColumnBreakType::None | ColumnBreakType::MultiColumn) || shapes.get(usize::from(p.para_shape_id)).is_some_and(|s| s.attr1 >> 19 & 1 != 0)
}

/// 문단 위와 아래의 간격. 문단 모양은 간격을 두 배로 적는다.
fn gaps(p: &Paragraph, shapes: &[ParaShape]) -> (i32, i32) {
    shapes.get(usize::from(p.para_shape_id)).map_or((0, 0), |s| (s.spacing_before / 2, s.spacing_after / 2))
}

/// 글과 따로 자리를 차지하는 개체의 높이.
fn objects(p: &Paragraph) -> i64 {
    let tall = |c: &Control| common(c).filter(|c| !c.treat_as_char && c.text_wrap == TextWrap::TopAndBottom).map(|c| i64::from(c.height));
    p.controls.iter().filter_map(tall).sum()
}

/// 문단에 달린 각주들의 높이.
fn notes(p: &Paragraph) -> i64 {
    let notes = p.controls.iter().filter_map(|c| if let Control::Footnote(n) = c { Some(n) } else { None });
    notes.flat_map(|n| &n.paragraphs).flat_map(|p| &p.line_segs).map(|l| i64::from(seg_advance(l))).sum()
}

fn rows(section: &Section, shapes: &[ParaShape]) -> Vec<Row> {
    let mut out = Vec::new();
    let mut below = 0;
    for (para, p) in section.paragraphs.iter().enumerate().filter(|(_, p)| !p.line_segs.is_empty()) {
        let (above, after) = gaps(p, shapes);
        let hard = hard(p, shapes);
        let row = |(line, l): (usize, &LineSeg)| {
            let first = line == 0;
            let (gap, objects, notes) = if first { (below + above, objects(p), notes(p)) } else { (0, 0, 0) };
            Row { para, line, top: l.vertical_pos, left: l.column_start, step: seg_advance(l), high: l.line_height, gap, objects, notes, made: l.tag & MADE != 0, hard: first && hard }
        };
        out.extend(p.line_segs.iter().enumerate().map(row));
        below = after;
    }
    out
}

/// 앞 줄에 이어지지 않고 위로 되감긴 줄인가. 그림의 양옆에 놓인 줄은 한 문단에서 같은 높이다.
fn back(rows: &[Row], i: usize) -> bool {
    let Some(was) = i.checked_sub(1).map(|k| rows[k]) else { return false };
    let now = rows[i];
    !now.made && (now.top < was.top || now.top == was.top && was.step > 0 && (now.line == 0 || now.left <= was.left))
}

/// 이어진 줄들의 높이. 되감긴 데는 앞 줄에 이어진 것으로 센다.
fn height(rows: &[Row]) -> i64 {
    let step = |i: usize| i64::from(if back(rows, i) || rows[i].top < rows[i - 1].top { rows[i - 1].step + rows[i].gap } else { rows[i].top - rows[i - 1].top });
    (1..rows.len()).map(step).sum::<i64>() + rows.last().map_or(0, |r| i64::from(r.step))
}

fn find(rows: &[Row], (para, line): Start) -> Option<usize> {
    rows.binary_search_by_key(&(para, line), |r| (r.para, r.line)).ok()
}

/// 받은 문서의 쪽 시작들을 적는다. `starts`는 구역마다 쪽의 첫 줄이다([`page_starts`]).
pub(super) fn received(core: &DocumentCore, starts: &[Vec<Option<Start>>]) -> Received {
    let doc = core.document();
    let shapes = &doc.doc_info.para_shapes;
    let many = (0u32..).zip(doc.sections.iter().zip(starts)).filter(|(_, (sec, starts))| starts.len() > 1 && !has_columns(sec) && !on_axis(sec));
    many.filter_map(|(s, (sec, starts))| {
        let rows = rows(sec, shapes);
        rows.first()?;
        let turn = |i: usize, page: Page| {
            let (r, p) = (rows[i], &sec.paragraphs[rows[i].para]);
            let above = if r.line == 0 { gaps(p, shapes).0 } else { 0 };
            Turn { para: r.para as u32, line: r.line, hard: i == 0 || r.hard, back: back(&rows, i), top: r.top - above, page }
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
            let (end, low) = (i64::from(last.top) + i64::from(last.step), i64::from(last.top) + i64::from(last.high));
            list.push(turn(i, Page { height: height(here), end, low, objects: here.iter().map(|r| r.objects).sum(), notes: here.iter().map(|r| r.notes).sum(), more }));
            turned.insert(i);
            (from, more) = (i, 0);
        }
        let soft = || (0..rows.len()).filter(|i| back(&rows, *i) && !turned.contains(i)).map(|i| (i, rows[i]));
        let piled = soft().filter(|(i, r)| r.line == 0 && r.top == rows[i - 1].top).map(|(_, r)| (r.para as u32, r.top)).collect();
        let soft = soft().map(|(_, r)| (r.para as u32, r.line)).collect();
        (list.len() > 1).then_some((s, Turns { list, tail: more, soft, piled }))
    })
    .collect()
}

impl Page {
    /// 내용의 높이가 `now`가 되었을 때(마지막 줄의 줄 간격은 `gap`) 다음 쪽이 그대로 시작하는가. `need`는 다음 쪽의 첫 줄이 이 쪽에 들어오려면 드는
    /// 높이이고, `body`는 본문의 높이다.
    fn holds(&self, now: i64, gap: i64, need: i64, body: i64) -> bool {
        let end = self.end + now - self.height;
        if now >= self.height {
            return now == self.height || end - gap <= body.max(self.low);
        }
        // 받을 때에도 들어갈 자리가 있었는데 한/글이 넘긴 것이면(묶인 문단, 한/글과 다른 높이 셈) 그 한 줄만큼은 줄어야 당긴다.
        end + need > body || self.end + need <= body && self.height - now < need
    }
}

impl Kept {
    /// 다루지 않는 구역이면 없다.
    pub(super) fn of(core: &DocumentCore, journal: &EditJournal, section: u32) -> Option<Kept> {
        journal.turns.get(&section).filter(|_| !journal.refolded(section))?;
        let paras = &core.document().sections.get(section as usize)?.paragraphs;
        Some(Kept { section, tops: paras.iter().flat_map(|p| &p.line_segs).map(|l| l.vertical_pos).collect() })
    }

    /// 배치를 시작하기 전의 그 구역.
    pub(super) fn watch(&self, core: &DocumentCore) -> Option<Was> {
        let doc = core.document();
        Some(Was { section: self.section, rows: rows(doc.sections.get(self.section as usize)?, &doc.doc_info.para_shapes) })
    }

    /// 되돌린 문서의 줄을 그때 자리에 놓는다.
    pub(super) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let Some(sec) = core.document().sections.get(self.section as usize) else { return Ok(()) };
        let now: Vec<i32> = sec.paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| l.vertical_pos).collect();
        if now.len() != self.tops.len() || now == self.tops {
            return Ok(());
        }
        let paras = &mut core.document_mut().sections[self.section as usize].paragraphs;
        paras.iter_mut().flat_map(|p| &mut p.line_segs).zip(&self.tops).for_each(|(l, v)| l.vertical_pos = *v);
        core.refresh_section_native(self.section as usize).map_err(rhwp_err("쪽의 자리 되돌리기"))
    }
}

/// 배치를 끝낸 뒤에 부른다. `was`는 배치를 시작하기 전의 줄들이다.
pub(super) fn settle(core: &mut DocumentCore, journal: &EditJournal, was: &[Was]) -> Result<(), EngineError> {
    for w in was.iter().filter(|w| !journal.refolded(w.section)) {
        let Some(turns) = journal.turns.get(&w.section) else { continue };
        let section = w.section as usize;
        let doc = core.document();
        let Some(sec) = doc.sections.get(section).filter(|sec| !has_columns(sec)) else { continue };
        let rows = rows(sec, &doc.doc_info.para_shapes);
        let Some(changed) = changed(&w.rows, &rows) else { continue };
        Flow::new(core, journal.section(w.section), section, turns, rows, (&w.rows, &changed)).settle(core, &changed)?;
    }
    Ok(())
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

/// 고친 구역 하나. 줄의 번호는 `rows`의 것이다.
struct Flow<'a> {
    section: usize,
    turns: &'a Turns,
    rows: Vec<Row>,
    /// 받은 쪽 시작이 지금도 그 자리에 있는 줄: 줄 → 몇째 시작.
    at: BTreeMap<usize, usize>,
    /// 사용자가 나눈 쪽의 첫 줄들과 구역의 첫 줄, 구역의 끝.
    walls: Vec<usize>,
    /// 앞 문단과 같은 자리에 적혀 온 문단의 첫 줄과 그 자리([`Turns::piled`]).
    piled: BTreeMap<usize, i32>,
    /// 되감겨 있는 줄들. 받은 것도, 우리가 나뉜 쪽에 맞추어 되감은 것도 있다.
    old: BTreeSet<usize>,
    /// 그 가운데 고친 줄들 뒤에서, 고치기 전에도 쪽의 시작이던 줄들. 거기서 쪽이 시작하면 그 뒤는 고치기 전과 같다.
    stood: BTreeSet<usize>,
    body: i64,
    /// 지금의 쪽은 나누어 본 것이라([`Flow::trial`]) 같은 자리라도 다시 나누어야 하는가.
    tried: Cell<bool>,
}

/// 한 토막(사용자가 나눈 쪽 사이)에서 정한 것.
#[derive(Default)]
struct Plan {
    /// 되감을 줄들.
    turns: BTreeSet<usize>,
    /// 그 가운데, 앞 쪽의 내용이 달라졌는데도 지키기로 한 받은 시작들.
    held: Vec<usize>,
}

impl<'a> Flow<'a> {
    fn new(core: &DocumentCore, map: Option<&[Option<u32>]>, section: usize, turns: &'a Turns, rows: Vec<Row>, (was, changed): (&[Row], &Range<usize>)) -> Flow<'a> {
        let doc = core.document();
        let sec = &doc.sections[section];
        let origin = |para: usize| map.map_or(Some(para as u32), |m| m.get(para).copied().flatten());
        let place: BTreeMap<u32, usize> = (0..sec.paragraphs.len()).filter_map(|i| Some((origin(i)?, i))).collect();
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
        let soft = |i: usize| rows[i].top != 0 && origin(rows[i].para).is_some_and(|p| turns.soft.contains(&(p, rows[i].line)));
        let piled = turns.piled.iter().filter_map(|(p, top)| Some((find(&rows, (*place.get(p)?, 0))?, *top))).collect();
        let old: BTreeSet<usize> = (0..rows.len()).filter(|i| back(&rows, *i) && !soft(*i)).collect();
        // 뒤가 그대로여도, 쪽의 첫 줄들을 지워 그 자리에 온 줄은 고치기 전에 쪽의 시작이 아니었다.
        let stood = old.range(changed.end..).copied().filter(|i| back(was, i + was.len() - rows.len())).collect();
        let (above, below) = body_rows(sec);
        Flow { section, turns, at, walls, piled, old, stood, body: i64::from(below - above), tried: Cell::new(false), rows }
    }

    fn settle(&self, core: &mut DocumentCore, changed: &Range<usize>) -> Result<(), EngineError> {
        for w in self.walls.windows(2) {
            let here = w[0]..w[1];
            if changed.start >= here.end || changed.end < here.start || here.is_empty() {
                continue;
            }
            // 쪽을 나누어 보고 나서야 넘친 줄 아는 데(각주가 있는 쪽)가 있으면 그 되감김은 못 지키는 것으로 하고 다시 정한다.
            let mut broken = BTreeSet::new();
            for _ in 0..8 {
                let plan = self.plan(core, &here, changed, &broken)?;
                self.turn(core, &here, &plan.turns, false)?;
                let starts = if plan.held.is_empty() { break } else { self.starts(core) };
                let Some(bad) = plan.held.iter().copied().find(|i| !self.stands(&starts, here.start, &plan.turns, *i)) else { break };
                broken.insert(bad);
            }
        }
        Ok(())
    }

    /// 토막 `here`에서 되감을 줄들을 정한다.
    fn plan(&self, core: &mut DocumentCore, here: &Range<usize>, changed: &Range<usize>, broken: &BTreeSet<usize>) -> Result<Plan, EngineError> {
        let inside = here.start + 1..here.end;
        if inside.is_empty() {
            return Ok(Plan::default());
        }
        let old = |from: usize| self.old.range(from.max(inside.start)..inside.end).copied();
        // 고친 줄 앞은 그대로다. 문단의 첫 줄이나 끝 줄만 떼어 놓지 않는 규칙과 다음 문단과 묶는 규칙이 있어, 바로 앞 문단의 것은 다시 본다.
        let near = self.rows.get(changed.start).map_or(self.rows[self.rows.len() - 1].para + 1, |r| r.para);
        let mut plan = Plan { turns: old(0).take_while(|i| self.rows[*i].para + 1 < near).collect(), held: Vec::new() };
        // 마지막으로 정한 쪽의 시작.
        let mut before = plan.turns.last().copied().unwrap_or(here.start);
        loop {
            if before == here.start && before >= changed.end || self.stood.contains(&before) {
                plan.turns.extend(old(before + 1));
                return Ok(plan);
            }
            if let Some(i) = self.kept(core, before, inside.end, broken) {
                plan.turns.insert(i);
                plan.held.push(i);
                before = i;
                continue;
            }
            let rest = self.at.range(before + 1..inside.end).next().is_some() || old(before + 1).next().is_some();
            if !rest && self.pages(core, before, here.end) <= self.more(before, here.end) {
                return Ok(plan);
            }
            let starts = self.trial(core, here, &plan.turns)?;
            let mut met = false;
            let from = before + 1;
            for i in starts.into_iter().filter(|i| (from..inside.end).contains(i)) {
                plan.turns.insert(i);
                before = i;
                met = self.at.contains_key(&i) || self.stood.contains(&i) || self.kept(core, i, inside.end, broken).is_some();
                if met {
                    break;
                }
            }
            if !met {
                return Ok(plan);
            }
        }
    }

    /// `before`에서 시작한 쪽이 그대로 끝나는 받은 시작. 앞이 밀리거나 당겨져 쪽이 다른 줄에서 시작해도, 남은 자리가 받아 내면 다음 쪽은 받은 그대로다.
    fn kept(&self, core: &DocumentCore, before: usize, end: usize, broken: &BTreeSet<usize>) -> Option<usize> {
        let page = |(i, t): (&usize, &usize)| (*i, &self.turns.list[*t].page);
        let holds = |(i, page): &(usize, &Page)| {
            let (rows, last) = (&self.rows[before..*i], self.rows[*i - 1]);
            let same = page.objects == rows.iter().map(|r| r.objects).sum::<i64>();
            // 각주도 쪽의 자리를 쓴다.
            let notes = rows.iter().map(|r| r.notes).sum::<i64>() - page.notes;
            same && !broken.contains(i) && page.holds(height(rows) + notes, i64::from(last.step - last.high), self.need(core, *i), self.body)
        };
        // 쪽보다 큰 표가 있으면 두 시작의 사이가 한 쪽보다 높다.
        self.at.range(before + 1..end).map(page).take_while(|(i, page)| height(&self.rows[before..*i]) <= self.body + page.height).find(holds)?.0.into()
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

    /// `before`가 든 쪽 다음부터 `end` 앞까지 시작하는 쪽의 수.
    fn pages(&self, core: &DocumentCore, before: usize, end: usize) -> usize {
        let starts = self.starts(core);
        let page = |i: usize| self.rows.get(i).map_or(Some(starts.len()), |r| starts.iter().position(|s| *s == Some((r.para, r.line))));
        let from = if before == 0 { Some(0) } else { page(before) };
        from.zip(page(end)).map_or(0, |(a, b)| b.saturating_sub(a + 1))
    }

    fn starts(&self, core: &DocumentCore) -> Vec<Option<Start>> {
        page_starts(core).into_iter().nth(self.section).unwrap_or_default()
    }

    /// 받은 시작인 줄 `i`에서 쪽이 시작하고, 앞 시작과의 사이에 쪽이 늘지 않았는가. `first`는 토막의 첫 줄이다.
    fn stands(&self, starts: &[Option<Start>], first: usize, turns: &BTreeSet<usize>, i: usize) -> bool {
        let page = |i: usize| if i == 0 { Some(0) } else { starts.iter().position(|s| *s == Some((self.rows[i].para, self.rows[i].line))) };
        let before = page(turns.range(..i).next_back().copied().unwrap_or(first));
        page(i).is_some_and(|b| before.is_none_or(|a| b - a <= self.turns.list[self.at[&i]].page.more + 1))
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
        self.turn(core, here, turns, true)?;
        Ok(self.starts(core).into_iter().flatten().filter_map(|s| find(&self.rows, s)).collect())
    }

    /// 토막 `here`의 되감김을 `turns`로 하고 쪽을 다시 나눈다. 다른 토막의 줄은 옮기지 않는다.
    ///
    /// `free`이면 rhwp가 스스로 나누게 한다. rhwp는 받은 줄이 쪽의 끝에 걸리면 그 쪽 첫 문단의 첫 줄에서 내려온 만큼으로 넘침을 다시 셈하는데(뒤 문단과 묶는
    /// 규칙), 문단의 가운데에서 시작한 쪽이면 그 문단의 앞부분만큼 틀려 한두 줄을 일찍 넘긴다. 잰 줄에는 그러지 않으므로 나누어 보는 동안만 잰 줄로 보이게 한다.
    fn turn(&self, core: &mut DocumentCore, here: &Range<usize>, turns: &BTreeSet<usize>, free: bool) -> Result<(), EngineError> {
        let tops = self.lay(core, here, turns);
        let paras = self.rows[here.start].para..=self.rows[here.end - 1].para;
        let lines = |p: &Paragraph| p.line_segs.iter().map(|l| l.vertical_pos).collect::<Vec<_>>();
        let now = core.document().sections[self.section].paragraphs[paras.clone()].iter().flat_map(lines);
        if now.eq(tops.iter().copied()) && !free && !self.tried.get() {
            return Ok(());
        }
        #[cfg(feature = "testkit")]
        RUNS_FOR_TEST.with(|c| c.set(c.get() + 1));
        self.tried.set(free);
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
    fn lay(&self, core: &DocumentCore, here: &Range<usize>, turns: &BTreeSet<usize>) -> Vec<i32> {
        let doc = core.document();
        let paras = &doc.sections[self.section].paragraphs;
        let mut out: Vec<i32> = Vec::with_capacity(here.len());
        let mut by = 0i32;
        for i in here.clone() {
            let r = self.rows[i];
            let last = out.last().copied();
            let above = || if r.line == 0 { gaps(&paras[r.para], &doc.doc_info.para_shapes).0 } else { 0 };
            let turn = self.at.get(&i).map(|t| &self.turns.list[*t]);
            let top = || turn.map_or(0, |t| t.top).saturating_add(above());
            if last.is_none() {
                // 사용자가 나눈 쪽도 처음부터 센다. 되감지 않고 받은 것은 그대로 둔다.
                by = if i > 0 && turn.is_none_or(|t| t.back) { top().saturating_sub(r.top) } else { 0 };
            } else if let Some(last) = last.filter(|last| self.old.contains(&i) || turns.contains(&i) || self.piled.get(&i).is_some_and(|top| top != last)) {
                // 겹쳐 적힌 문단은 앞 문단이 그 자리를 떠나면 앞 문단에 이어진다.
                let top = if turns.contains(&i) { top() } else { last.saturating_add(self.rows[i - 1].step).saturating_add(r.gap) };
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
