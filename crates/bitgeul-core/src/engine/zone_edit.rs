//! 머리말·꼬리말의 글과 모양 고치기(두 번째 바퀴 N5 ②·⑤), 각주의 글과 모양 고치기(N6 ①·③), 본문에 붙은 글상자의 글과 모양
//! 고치기, 본문에 바로 달린 미주의 글 고치기. docs/dev/M5-글자리-넓히기.md.
//!
//! - 고침과 줄 배치는 rhwp의 머리말 함수가 한다. 그 함수는 컨트롤을 (머리말인가, 적용 쪽)으로만 부르고 구역에서 맞는 **첫** 것을
//!   고친다. 그래서 같은 이름의 뒤엣것은 `is_first`로 걸러 `zone::check`가 거절한다. 여러 문단 지우기와 바꾸기는 맞는 함수가
//!   없어 모형의 문단을 같은 rhwp 문단 연산으로 고친 뒤 빈 글을 넣어(글은 그대로) 줄만 다시 재게 한다.
//! - 각주는 rhwp 각주 함수가 고친다. 그 함수는 컨트롤을 바로 가리켜 다른 각주를 고칠 수 없다. 첫 문단의 번호와 그 자리표(`zone::floor`
//!   앞)를 건드리는 고침은 `BAD_POSITION`이다: 자리표를 지우면 rhwp가 번호 컨트롤도 지운다.
//! - 미주(18절)도 같은 함수가 고친다. 줄의 폭과 뒤 문단의 자리, 첫 문단의 번호 폭은 `endnote_lines`가 맞춘다.
//! - 표 칸의 각주(15절)는 rhwp 각주 함수가 가리키지 못한다. 부르는 동안만 그 각주를 표를 품은 본문 문단의 마지막 컨트롤로 옮겨 놓고,
//!   돌아오면 제자리에 놓는다(`on_note`). 고침은 늘 묶음 안이라 그 사이에 쪽을 나누지 않는다.
//! - 글상자(그 안 표의 칸도)는 rhwp 칸 함수(`*_in_cell_by_path`)가 고친다. 그 함수는 길 `(컨트롤, 글상자 순번, 문단)`으로 글상자도
//!   가리킨다. 줄은 글상자 폭으로 다시 재고 도형의 크기는 건드리지 않는다.
//! - 뜻은 본문과 같다. 다른 것은 둘이다. 범위 안(두 끝에 붙은 것은 빼고)에 표·그림 같은 개체가 있으면 지우지 않고
//!   `ZONE_UNSUPPORTED`로 거절한다(머리말의 표·그림 명령을 아직 열지 않았다). 쪽 번호 필드는 글자 하나처럼 넣고 지우되 바꾸지는 않는다.
//! - 모양은 `format.rs`가 값과 문단마다의 할 일을 정하고 여기서 입힌다(`restyle`). rhwp에는 각주의 글자 모양을 바꾸는 함수가 없어
//!   본문의 것을 빌린다(`note_chars`).
//! - 되돌리기는 고치기 전 문단 목록의 사본이다(`ParasSave`). 옛 값을 다시 계산하지 않으므로 줄 배치까지 그대로 돌아온다.
//! - 편집 지도에는 구역을 손댄 것만 적는다. 저장은 머리말·각주를 하위 나무째 받으므로 안쪽 문단의 지도가 필요 없다. 글상자는 다르다:
//!   저장이 도형의 나머지를 원본 바이트로 두고 문단만 바꿔 끼우므로 표 칸처럼 문단 목록의 지도를 함께 적는다.

use std::collections::BTreeSet;

use rhwp::model::control::{AutoNumber, AutoNumberType, Bookmark, Control};
use rhwp::model::header_footer::HeaderFooterApply;
use rhwp::model::paragraph::Paragraph;
use rhwp::{DocumentCore, HwpError};

use super::edit::{self, Applied, EndKeep, Undo};
use super::error::EngineError;
use super::format::{Executed, Job};
use super::journal::EditJournal;
use super::seam::Seam;
use super::zone::Zone;
use super::{endnote_lines, ends, format, left_marks, page_fit, pens, picture, save, slot, swap, zone, zone_make};
use crate::protocol::{CellStep, EditCmd, TextPos, ZoneField};

/// rhwp 머리말 함수가 컨트롤을 부르는 이름: (머리말인가, 적용 쪽 번호). 머리말·꼬리말이 아니면 `None`.
fn name_of(c: &Control) -> Option<(bool, u8)> {
    let (header, apply) = match c {
        Control::Header(h) => (true, h.apply_to),
        Control::Footer(f) => (false, f.apply_to),
        _ => return None,
    };
    let apply = match apply {
        HeaderFooterApply::Both => 0,
        HeaderFooterApply::Even => 1,
        HeaderFooterApply::Odd => 2,
    };
    Some((header, apply))
}

/// 자리가 든 머리말·꼬리말의 이름. 그 밖의 자리면 `None`.
fn name_at(core: &DocumentCore, pos: &TextPos) -> Option<(bool, u8)> {
    let step = pos.cell.first()?;
    let para = core.document().sections.get(pos.section as usize)?.paragraphs.get(pos.para as usize)?;
    name_of(para.controls.get(step.control as usize)?)
}

/// 머리말·꼬리말 안의 자리인가(그 안의 표 칸도).
pub(crate) fn is_margin(core: &DocumentCore, pos: &TextPos) -> bool {
    name_at(core, pos).is_some()
}

/// 머리말·꼬리말이나 각주·미주, 글상자의 글 자리인가(그 글과 모양 명령은 이 파일이 맡는다).
pub(crate) fn is_in(core: &DocumentCore, pos: &TextPos) -> bool {
    place_at(core, pos).is_some()
}

/// 글 자리가 든 컨트롤을 rhwp 함수가 부르는 꼴.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// (머리말인가, 적용 쪽 번호). 구역의 첫 것을 가리킨다(`is_first`).
    Margin(bool, u8),
    /// 머리말·꼬리말 안 표의 칸. rhwp의 칸 길 함수가 첫 걸음으로 머리말을 받는다. 컨트롤을 바로 가리키지만, 같은 이름의 뒤엣것은
    /// 머리말 글과 같이 받지 않는다(한 띠 안에서 되는 곳과 안 되는 곳이 갈리지 않게).
    MarginCell,
    /// 각주(본문이나 표 칸)와 미주(본문). 부를 이름은 `on_note`가 준다.
    Note,
    /// 글상자와 그 안 표의 칸. 길은 자리의 `cell` 그대로다.
    Box,
}

fn place_at(core: &DocumentCore, pos: &TextPos) -> Option<Place> {
    match zone::zone_of(core, pos).ok()? {
        Zone::Body | Zone::Cell => None,
        Zone::Header | Zone::Footer => name_at(core, pos).map(|(header, apply)| Place::Margin(header, apply)),
        Zone::HeaderCell | Zone::FooterCell => Some(Place::MarginCell),
        Zone::Footnote | Zone::CellFootnote | Zone::Endnote => Some(Place::Note),
        Zone::Box | Zone::BoxCell => Some(Place::Box),
    }
}

/// rhwp 각주 함수 `f(core, 본문 문단, 컨트롤 순번)`를 각주 자리 `pos`의 각주(미주)에 부른다. 표 칸의 각주면 부르는 동안만 표를 품은 본문
/// 문단의 마지막 컨트롤이 된다(제자리에는 자리만 차지하는 컨트롤). 실패해도 제자리로 돌려놓는다.
fn on_note<T>(
    core: &mut DocumentCore,
    pos: &TextPos,
    f: impl FnOnce(&mut DocumentCore, usize, usize) -> Result<T, HwpError>,
) -> Result<T, EngineError> {
    let bad = EngineError::bad_position;
    let what = failed("각주");
    let (s, para) = (pos.section as usize, pos.para as usize);
    let (note, host) = pos.cell.split_last().ok_or_else(bad)?;
    if host.is_empty() {
        return f(core, para, note.control as usize).map_err(what);
    }
    fn seat<'a>(core: &'a mut DocumentCore, pos: &TextPos, host: &[CellStep], control: u32) -> Option<&'a mut Control> {
        let paras = &mut core.document_mut().sections.get_mut(pos.section as usize)?.paragraphs;
        let (list, at) = walk_mut(paras, pos.para, host)?;
        list.get_mut(at as usize)?.controls.get_mut(control as usize)
    }
    let live = seat(core, pos, host, note.control).filter(|c| matches!(c, Control::Footnote(_))).ok_or_else(bad)?;
    let lent = std::mem::replace(live, Control::Bookmark(Bookmark::default()));
    let top = &mut core.document_mut().sections[s].paragraphs[para].controls;
    top.push(lent);
    let at = top.len() - 1;
    let done = f(core, para, at);
    let back = core.document_mut().sections[s].paragraphs[para].controls.pop();
    if let (Some(live), Some(back)) = (seat(core, pos, host, note.control), back) {
        *live = back;
    }
    done.map_err(what)
}

/// 글상자(그 안 표의 칸도)의 글 자리인가. 저장이 문단마다 견주므로 잠금도 문단마다 묻고 문단 목록의 지도를 적는다.
pub(crate) fn is_box(core: &DocumentCore, pos: &TextPos) -> bool {
    matches!(place_at(core, pos), Some(Place::Box))
}

fn is_endnote(core: &DocumentCore, pos: &TextPos) -> bool {
    zone::zone_of(core, pos) == Ok(Zone::Endnote)
}

/// 구역에서 이 이름의 첫 머리말·꼬리말인가. rhwp `find_header_footer_control`과 같은 차례(문단, 그 안의 컨트롤)로 본다.
pub(crate) fn is_first(core: &DocumentCore, pos: &TextPos) -> bool {
    let Some(name) = name_at(core, pos) else { return false };
    let paras = &core.document().sections[pos.section as usize].paragraphs;
    let found = paras.iter().enumerate().find_map(|(p, x)| {
        x.controls.iter().position(|c| name_of(c) == Some(name)).map(|c| (p, c))
    });
    found == Some((pos.para as usize, pos.cell[0].control as usize))
}

/// 안쪽 문단 번호.
fn leaf(p: &TextPos) -> usize {
    p.cell.last().map_or(0, |s| s.para as usize)
}

/// 같은 그릇(머리말, 각주, 글상자, 머리말이나 글상자 안 표의 한 칸)의 문단 `para`, 글자 `offset`.
fn spot(p: &TextPos, para: usize, offset: usize) -> TextPos {
    let mut at = TextPos { offset: offset as u32, ..p.clone() };
    if let Some(s) = at.cell.last_mut() {
        s.para = para as u32;
    }
    at
}

/// 자리가 든 머리말·꼬리말·각주·글상자 컨트롤의 처음 자리.
fn root(core: &DocumentCore, p: &TextPos) -> TextPos {
    // 표 칸의 각주는 끝 걸음이, 머리말이나 글상자 안 표의 칸은 첫 걸음이 그 컨트롤이다.
    let steps = if zone::zone_of(core, p) == Ok(Zone::CellFootnote) { p.cell.len() } else { 1 };
    let mut at = TextPos { offset: 0, cell: p.cell.iter().take(steps).copied().collect(), ..*p };
    if let Some(s) = at.cell.last_mut() {
        s.para = 0;
    }
    at
}

/// 문단 목록에서 칸 길을 따라간 (문단 목록, 그 안의 문단 번호).
pub(crate) fn walk_mut<'a>(mut paras: &'a mut Vec<Paragraph>, mut at: u32, cell: &[CellStep]) -> Option<(&'a mut Vec<Paragraph>, u32)> {
    for step in cell {
        paras = match paras.get_mut(at as usize)?.controls.get_mut(step.control as usize)? {
            Control::Table(t) => &mut t.cells.get_mut(step.cell as usize)?.paragraphs,
            Control::Header(h) => &mut h.paragraphs,
            Control::Footer(f) => &mut f.paragraphs,
            Control::Footnote(n) => &mut n.paragraphs,
            Control::Endnote(n) => &mut n.paragraphs,
            Control::Shape(s) => &mut s.textbox_shape_at_mut(step.cell as usize)?.drawing_mut()?.text_box.as_mut()?.paragraphs,
            _ => return None,
        };
        at = step.para;
    }
    Some((paras, at))
}

/// 표 칸이나 글상자로 한 걸음 들어간 문단들. 다른 컨트롤이면 `None`.
pub(crate) fn step_in(c: &Control, cell: u32) -> Option<&[Paragraph]> {
    match c {
        Control::Table(t) => t.cells.get(cell as usize).map(|c| &c.paragraphs[..]),
        Control::Shape(s) => Some(&s.textbox_shape_at(cell as usize)?.drawing()?.text_box.as_ref()?.paragraphs),
        _ => None,
    }
}

/// 표 칸과 글상자를 따라간 가장 안쪽 문단.
pub(crate) fn walk<'a>(core: &'a DocumentCore, section: u32, para: u32, cell: &[CellStep]) -> Option<&'a Paragraph> {
    let top = core.document().sections.get(section as usize)?.paragraphs.get(para as usize)?;
    cell.iter().try_fold(top, |p, s| step_in(p.controls.get(s.control as usize)?, s.cell)?.get(s.para as usize))
}

/// 컨트롤의 문단 목록 `paras`에서, 그 컨트롤의 걸음부터 적은 칸 길 `cell`을 따라간 칸이나 글상자의 문단들.
fn inside<'a>(mut paras: &'a [Paragraph], cell: &[CellStep]) -> Option<&'a [Paragraph]> {
    for (up, step) in cell.iter().zip(cell.iter().skip(1)) {
        paras = step_in(paras.get(up.para as usize)?.controls.get(step.control as usize)?, step.cell)?;
    }
    Some(paras)
}

/// rhwp 칸 길 `(control, cell, para)`.
pub(crate) fn path_of(p: &TextPos) -> Vec<(usize, usize, usize)> {
    p.cell.iter().map(|s| (s.control as usize, s.cell as usize, s.para as usize)).collect()
}

fn chars(p: &Paragraph) -> usize {
    p.text.chars().count()
}

pub(crate) fn paras_mut<'a>(core: &'a mut DocumentCore, pos: &TextPos) -> Result<&'a mut Vec<Paragraph>, EngineError> {
    let bad = EngineError::bad_position;
    if pos.cell.is_empty() {
        return Err(bad());
    }
    let section = core.document_mut().sections.get_mut(pos.section as usize).ok_or_else(bad)?;
    walk_mut(&mut section.paragraphs, pos.para, &pos.cell).map(|x| x.0).ok_or_else(bad)
}

/// 고치기 전 머리말·꼬리말·각주·글상자 하나의 문단 목록(글, 글자 모양 구간, 줄 배치, 안의 개체까지). 안의 표 칸을 고칠 때도 컨트롤
/// 하나를 통째로 잡는다: 칸을 고치면 rhwp가 표의 높이까지 다시 잴 수 있다.
#[derive(Clone)]
pub(crate) struct ParasSave {
    /// 그 컨트롤의 처음 자리.
    at: TextPos,
    paras: Vec<Paragraph>,
}

/// 되살릴 문단들(`fresh`)의 표를 지금 문단들(`live`)의 것으로 바꾼다. 표는 rhwp가 상자 주소로 기억하는 것이 있어 지금 상자에 값만 넣는다.
/// 글 명령은 표를 지우거나 차례를 바꾸지 않는다.
pub(crate) fn keep_tables(live: Vec<Paragraph>, fresh: &mut [Paragraph]) {
    let mut old = live.into_iter().flat_map(|p| p.controls).filter_map(|c| if let Control::Table(t) = c { Some(t) } else { None });
    for c in fresh.iter_mut().flat_map(|p| &mut p.controls) {
        if let Control::Table(saved) = c {
            if let Some(mut kept) = old.next() {
                format::put_table(&mut kept, saved);
                *saved = kept;
            }
        }
    }
}

impl std::fmt::Debug for ParasSave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParasSave").field("at", &self.at).field("paras", &self.paras.len()).finish()
    }
}

impl PartialEq for ParasSave {
    fn eq(&self, o: &Self) -> bool {
        // rhwp `Paragraph`는 `PartialEq`가 없다. 시험 보기에만 쓰이므로 `Debug` 글로 견준다(`format::LayoutSave`와 같다).
        self.at == o.at && format!("{:?}", self.paras) == format!("{:?}", o.paras)
    }
}

impl Eq for ParasSave {}

impl ParasSave {
    pub(crate) fn of(core: &DocumentCore, pos: &TextPos) -> Result<ParasSave, EngineError> {
        let at = root(core, pos);
        let paras = zone::paragraphs(core, &at)?.to_vec();
        Ok(ParasSave { at, paras })
    }

    pub(crate) fn at(&self) -> &TextPos {
        &self.at
    }

    /// `pos`가 든 그릇의 지금 문단들의 글자·문단 모양이 잡아 둔 것과 같은가. rhwp는 같은 모양이 이어지는 구간을 나누기도 하므로 이웃한 같은 모양은
    /// 하나로 본다.
    fn same_shapes(&self, core: &DocumentCore, pos: &TextPos) -> Result<bool, EngineError> {
        let shapes = |p: &Paragraph| {
            let mut runs: Vec<_> = p.char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect();
            runs.dedup_by_key(|r| r.1);
            (p.para_shape_id, runs)
        };
        let rest = pos.cell.get(self.at.cell.len() - 1..).ok_or_else(EngineError::bad_position)?;
        let old = inside(&self.paras, rest).ok_or_else(EngineError::bad_position)?;
        Ok(zone::paragraphs(core, pos)?.iter().map(shapes).eq(old.iter().map(shapes)))
    }

    /// 문단 목록을 되살리고 그 구역을 줄을 다시 재지 않고 다시 조판하게 한다(배치 안이면 쪽 나누기는 배치 끝에서).
    pub(crate) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let live = paras_mut(core, &self.at)?;
        let mut fresh = self.paras.clone();
        keep_tables(std::mem::take(live), &mut fresh);
        *live = fresh;
        let s = self.at.section as usize;
        core.document_mut().sections[s].raw_stream = None;
        core.refresh_section_native(s).map_err(failed("되돌리기: 머리말·꼬리말·각주·글상자"))
    }
}

fn failed(what: &'static str) -> impl Fn(HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("{what}: {e}"))
}

/// 지금 문서에 맞는지 본다. `zone::check`와 `edit::precheck`를 지난 글과 모양 명령만 온다.
pub(crate) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    let at = edit::positions(cmd);
    let paras = zone::paragraphs(core, &at[0])?;
    for p in &at {
        let para = paras.get(leaf(p)).ok_or_else(EngineError::bad_position)?;
        // 합치기는 그 문단의 처음(0)만 받고 앞 문단 끝에 붙이고, 문단 모양은 글자를 가리지 않으므로 각주 번호를 건드리지 않는다.
        let any = matches!(cmd, EditCmd::JoinWithPrevious { .. } | EditCmd::FormatParas { .. });
        let floor = if any { 0 } else { zone::floor(core, p) };
        if p.offset < floor || p.offset as usize > chars(para) {
            return Err(EngineError::bad_position());
        }
    }
    match cmd {
        EditCmd::ReplaceRange { start, end, expect, .. } => {
            let para = &paras[leaf(start)];
            edit::check_replace(para, start.offset, end.offset, expect)?;
            let range = start.offset as usize..end.offset as usize;
            let number = |(c, at): (&Control, usize)| matches!(c, Control::AutoNumber(_)) && range.contains(&at);
            if para.controls.iter().zip(edit::positions_of(para)).any(number) {
                return Err(EngineError::bad_position());
            }
            Ok(())
        }
        EditCmd::DeleteRange { from, to } if deletes_object(paras, from, to) => Err(EngineError::zone_unsupported()),
        _ => Ok(()),
    }
}

/// 범위를 지우면 표·그림이나, 통째로 사라질 사이 문단의 다른 개체를 함께 지우게 되는가. 범위의 두 끝에 붙은 것은 남는다
/// (`edit::plan_protected_delete`의 안쪽과 같다). 자동 번호는 글자로 센다.
fn deletes_object(paras: &[Paragraph], from: &TextPos, to: &TextPos) -> bool {
    let ((p1, a), (p2, b)) = ((leaf(from), from.offset as usize), (leaf(to), to.offset as usize));
    paras.iter().enumerate().take(p2 + 1).skip(p1).any(|(p, para)| {
        let middle = p != p1 && p != p2;
        para.controls.iter().zip(edit::positions_of(para)).any(|(c, at)| {
            let gone = edit::is_object(c) || (middle && edit::is_split_movable(c) && !matches!(c, Control::AutoNumber(_)));
            gone && (p > p1 || at > a) && (p < p2 || at < b)
        })
    })
}

/// 머리말·꼬리말 표의 칸이나 글상자면 줄 배치가 없는 문단들의 줄을 재어 둔 채로 `f`를 한다. rhwp는 칸의 문단 하나를 고치면 그 아래
/// 문단들의 자리를 다시 세는데, 줄이 없는 문단은 높이 0으로 센다. 그러면 아래 문단이 위로 올라와 겹치고 그 값이 저장된다. 다 하면
/// `touched`(고치는 문단들. 순서대로) 밖의 문단은 도로 비운다. 본문 표의 칸은 rhwp가 열 때 줄을 채운다.
///
/// 글상자는 고친 문단도 줄 없이 받았으면 비운다. rhwp는 글상자의 모든 문단에 줄이 없어야 글 높이를 흐름대로 세고, 하나라도 있으면 줄이
/// 있는 마지막 문단의 아래 끝까지만 센다. 고친 문단에만 줄이 남으면 가운데·아래로 맞춘 글이 통째로 밀려 상자 밖으로 나간다. hwpx의 글상자 안 표 칸은
/// 본문 칸과 같이 고친 문단의 줄을 남긴다([`lines_as_saved`]).
///
/// 미주면 `endnote_lines`가 줄을 맞추고, 저장본과 같게 두는 일은 그 뒤에 한다.
fn with_lines<T>(
    core: &mut DocumentCore,
    at: &TextPos,
    touched: &[usize],
    f: impl FnOnce(&mut DocumentCore) -> Result<T, EngineError>,
) -> Result<T, EngineError> {
    if is_endnote(core, at) {
        let out = endnote_lines::keeping(core, at, touched, f)?;
        return lines_as_saved(core, at).map(|()| out);
    }
    let (old, boxed): (Vec<_>, _) = match place_at(core, at) {
        Some(place @ (Place::MarginCell | Place::Box)) => {
            let cell = zone::zone_of(core, at) == Ok(Zone::BoxCell) && writes_no_own_lines(core);
            (zone::paragraphs(core, at)?.iter().map(|p| p.line_segs.clone()).collect(), matches!(place, Place::Box) && !cell)
        }
        _ => return f(core),
    };
    let bare = |i: usize| old.get(i).is_some_and(Vec::is_empty);
    if !(0..old.len()).any(bare) || (!boxed && old.len() < 2) {
        return f(core);
    }
    // 글상자의 줄을 다 비울 것이면 잴 것도 없다.
    if !(boxed && (0..old.len()).all(bare)) {
        for i in (0..old.len()).filter(|&i| bare(i)) {
            core.insert_text_in_cell_by_path(at.section as usize, at.para as usize, &path_of(&spot(at, i, 0)), 0, "")
                .map_err(failed("칸의 줄 재기"))?;
        }
        // 재는 동안에도 아래 문단이 밀리므로 받은 줄은 받은 값으로 되돌려 놓고 시작한다.
        for (p, l) in paras_mut(core, at)?.iter_mut().zip(&old).filter(|(_, l)| !l.is_empty()) {
            p.line_segs.clone_from(l);
        }
    }
    let out = f(core)?;
    let paras = paras_mut(core, at)?;
    let (n, first, last) = (paras.len(), touched.first().copied().unwrap_or(0), touched.last().copied().unwrap_or(0));
    for (i, p) in paras.iter_mut().enumerate() {
        // 받은 문단의 순번. 고친 문단 아래는 늘거나 준 문단만큼 밀렸고, 나누거나 합친 문단은 첫 문단을 따른다.
        let was = if n == old.len() || i < first {
            i
        } else if i + old.len() > last + n {
            i + old.len() - n
        } else {
            first
        };
        if bare(was) && (boxed || !touched.contains(&was)) {
            page_fit::clear_lines(p);
        }
    }
    Ok(out)
}

/// 글을 넣는다(조합도 이것을 부른다). 빈 글이면 글은 그대로 두고 그 문단의 줄만 다시 잰다.
pub(crate) fn insert(core: &mut DocumentCore, at: &TextPos, text: &str) -> Result<(), EngineError> {
    insert_along(core, at, text, None)
}

/// [`insert`]와 같다. `seam`은 누름틀의 안팎을 아는 자리다(`seam.rs`).
pub(crate) fn insert_along(core: &mut DocumentCore, at: &TextPos, text: &str, seam: Option<&Seam>) -> Result<(), EngineError> {
    with_lines(core, at, &[leaf(at)], |core| insert_lined(core, at, text, seam))
}

/// [`insert`]에서 줄 없이 받은 문단을 챙기는 일을 뺀 것(부르는 쪽이 이미 [`with_lines`] 안에 있다).
pub(super) fn insert_lined(core: &mut DocumentCore, at: &TextPos, text: &str, seam: Option<&Seam>) -> Result<(), EngineError> {
    let (s, p, a) = (at.section as usize, leaf(at), at.offset as usize);
    let place = place_at(core, at).ok_or_else(EngineError::bad_position)?;
    let put = |core: &mut DocumentCore, text: &str| match place {
        Place::Margin(header, apply) => core.insert_text_in_header_footer_native(s, header, apply, p, a, text).map(drop).map_err(failed("머리말·꼬리말 넣기")),
        Place::MarginCell | Place::Box => core.insert_text_in_cell_by_path(s, at.para as usize, &path_of(at), a, text).map(drop).map_err(failed("글상자·칸 넣기")),
        Place::Note => note_insert(core, at, text),
    };
    if matches!(place, Place::Box) {
        slot::typed(core, at, text, seam, |core| put(core, text))?;
    } else {
        // 빈 글을 넣으면 줄만 다시 잰다.
        let once = |core: &mut DocumentCore| if pens::typing(core, at, text, |core| put(core, text))? { put(core, "") } else { Ok(()) };
        slot::beside(core, at, text, seam, once, |core, _| put(core, ""))?;
    }
    as_saved(core, at)
}

/// rhwp 각주 함수로 글을 넣기만 한다.
pub(super) fn note_insert(core: &mut DocumentCore, at: &TextPos, text: &str) -> Result<(), EngineError> {
    let (s, p, a) = (at.section as usize, leaf(at), at.offset as usize);
    on_note(core, at, |core, para, control| core.insert_text_in_footnote_native(s, para, control, p, a, text)).map(drop)
}

/// 고친 모형을 저장본을 다시 연 모형과 같게 둔다.
/// - 글이 들 폭이 없는 문단은 rhwp가 줄을 다시 재지 않고 옛 줄에 "글과 맞지 않음"만 적는다. 내보내기는 그 줄을 쓰지 않으므로 비운다.
/// - hwpx와, rhwp가 hwpx에서 만들어 그 줄 규칙을 지니는 hwp의 내보내기는 rhwp가 스스로 잰 줄도 쓰지 않는다. 저장본의 그 문단에는 줄이
///   없고, 줄이 없는 꼬리말은 아래 맞춤을 다른 띠로 한다(`textHeight`가 아니라 그 쪽 구역의 꼬리말 여백). 줄이 없는 글상자와 그 안의
///   표도 다른 높이에 놓인다. 그래서 모형에서도 그 줄을 비운다(그릴 때 rhwp가 같은 줄을 다시 잰다).
///   글상자 안 표의 칸만은 rhwp가 다시 재지 않아 긴 글이 한 줄로 칸 밖까지 나간다. 그 칸의 줄은 표지를 떼어 파일에도 적는다.
/// - 줄 배치 표지가 없는 hwp(한/글이 쓴 문서)의 글상자와 미주: 잰 줄은 저장본에 남지만 "스스로 잼"은 rhwp가 열 때 지운다. rhwp는 그 표지에
///   따라 글자의 가로 자리를 달리 잡으므로 모형에서도 지운다(표 칸의 `page_fit::settle_pages`와 같다).
///
/// 미주는 줄을 다 맞춘 뒤 `with_lines`가 한다: 여기서 비우면 뒤 문단을 얼마나 밀지 모른다.
pub(crate) fn as_saved(core: &mut DocumentCore, at: &TextPos) -> Result<(), EngineError> {
    if is_endnote(core, at) { Ok(()) } else { lines_as_saved(core, at) }
}

/// 내보내기가 rhwp가 스스로 잰 줄을 쓰지 않는 문서인가(hwpx와, rhwp가 hwpx에서 만든 hwp).
fn writes_no_own_lines(core: &DocumentCore) -> bool {
    let doc = core.document();
    doc.layout_profile().hwpx_container() || doc.hwpx_origin_keeps_source_lines()
}

fn lines_as_saved(core: &mut DocumentCore, at: &TextPos) -> Result<(), EngineError> {
    let unsaved = writes_no_own_lines(core);
    let doc = core.document();
    let unmarked = !unsaved && (is_box(core, at) || is_endnote(core, at)) && !doc.extra_streams.iter().any(|(n, _)| n == save::LINE_SEG_TAGS);
    let wrapped = unsaved && zone::zone_of(core, at) == Ok(Zone::BoxCell);
    for p in paras_mut(core, at)? {
        let made = !p.line_segs.is_empty() && p.line_segs.iter().all(|l| l.tag & page_fit::MADE != 0);
        if made && wrapped && !p.stored_text_partition_dirty {
            p.line_segs.iter_mut().for_each(|l| l.tag &= !page_fit::MADE);
        } else if p.stored_text_partition_dirty || (unsaved && made) {
            page_fit::clear_lines(p);
            p.stored_text_partition_dirty = false;
        } else if unmarked {
            p.line_segs.iter_mut().for_each(|l| l.tag &= !page_fit::MADE);
        }
    }
    Ok(())
}

/// 글상자에서 rhwp가 그리지 않는 끝 문단의 수. rhwp는 줄 폭이 첫 문단과 다르고 세로 자리가 앞 글의 아래 끝보다 위인 문단을 만나면
/// 거기부터를 이어진 다른 글상자의 글로 보고 그리지 않는다(`shape_layout.rs`의 "오버플로우 감지"와 같은 셈). 줄 간격이 100%보다 좁으면
/// 다음 줄은 늘 앞 줄의 아래 끝보다 위에 있으므로 문단의 폭만 달라져도 그렇게 된다.
fn hidden(core: &DocumentCore, at: &TextPos) -> usize {
    let own = matches!(zone::zone_of(core, at), Ok(Zone::Box));
    let Some(paras) = own.then(|| zone::paragraphs(core, at).ok()).flatten() else { return 0 };
    let width = paras.first().and_then(|p| p.line_segs.first()).map_or(0, |l| l.segment_width);
    let mut end = 0;
    for (i, p) in paras.iter().enumerate() {
        let (Some(top), Some(bottom)) = (p.line_segs.first(), p.line_segs.last()) else { continue };
        if i > 0 && top.segment_width != width && top.vertical_pos < end {
            return paras.len() - i;
        }
        end = end.max(bottom.vertical_pos.saturating_add(bottom.line_height));
    }
    0
}

/// `f`를 하고, 그 탓에 글상자의 그리지 않는 문단이 늘었으면 `BOX_TOO_TIGHT`로 거절한다(되살리기는 부른 쪽).
fn all_shown<T>(
    core: &mut DocumentCore,
    at: &TextPos,
    f: impl FnOnce(&mut DocumentCore) -> Result<T, EngineError>,
) -> Result<T, EngineError> {
    let before = hidden(core, at);
    let out = f(core)?;
    if hidden(core, at) > before {
        return Err(EngineError::box_too_tight());
    }
    Ok(out)
}

/// 명령 하나를 실행한다. `validate`를 통과한 명령만 온다. 실패하면 문단 목록을 되살린다.
pub(crate) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Applied, EngineError> {
    if edit::is_noop(cmd) {
        return Ok(edit::noop(cmd));
    }
    let at = edit::start_pos(cmd);
    let save = ParasSave::of(core, &at)?;
    touch(core, journal, &at)?;
    match all_shown(core, &at, |core| change(core, &at, cmd, journal.seam_at(&at))) {
        Ok(caret) => {
            if is_box(core, &at) {
                follow(journal, cmd);
            }
            Ok(Applied { forward: cmd.clone(), undo: Undo::Paras(save), caret })
        }
        Err(e) => {
            if let Err(back) = save.put(core) {
                eprintln!("빛글: 실패한 머리말·각주·글상자 고침 되살리기 실패: {}", back.detail);
            }
            Err(e)
        }
    }
}

/// 편집 지도를 처음이면 항등으로 만든다: 구역과, 글상자면 그 문단 목록(rhwp를 부르기 전에).
fn touch(core: &DocumentCore, journal: &mut EditJournal, at: &TextPos) -> Result<(), EngineError> {
    edit::touch(core, journal, at.section)?;
    if is_box(core, at) {
        journal.cell_touch(at, zone::paragraphs(core, at)?.len() as u32);
    }
    Ok(())
}

/// 문단 수를 바꾼 글 명령을 글상자 문단 목록의 지도에 옮긴다.
fn follow(journal: &mut EditJournal, cmd: &EditCmd) {
    match cmd {
        EditCmd::SplitParagraph { at } => journal.cell_split(at),
        EditCmd::JoinWithPrevious { at } => journal.cell_join(at),
        EditCmd::DeleteRange { from, to } => journal.cell_remove(from, leaf(to) as u32),
        // 그 밖의 글 명령은 문단 수를 바꾸지 않는다.
        _ => {}
    }
}

/// 모양 명령을 입힌다(`format::exec_targets`의 머리말·꼬리말·각주 갈래). `targets`는 한 머리말(각주)의 문단들(비지 않음), `jobs`는
/// 문단마다 할 일이고 할 일이 없는 문단은 `None`이다. 실패하거나 같은 값이면 문단 목록을 되살린다.
pub(crate) fn restyle(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    targets: &[format::Target],
    jobs: &[Option<Job>],
) -> Result<(Undo, Executed), EngineError> {
    let at = &targets.first().ok_or_else(EngineError::bad_position)?.pos;
    let save = ParasSave::of(core, at)?;
    touch(core, journal, at)?;
    let work: Vec<_> = targets.iter().zip(jobs).filter_map(|(t, job)| Some((t, job.as_ref()?))).collect();
    let touched: Vec<usize> = work.iter().map(|(t, _)| leaf(&t.pos)).collect();
    let run = |core: &mut DocumentCore| {
        with_lines(core, at, &touched, |core| work.iter().try_for_each(|(t, job)| format_one(core, cmd, t, job)))?;
        if save.same_shapes(core, at)? {
            // 모양은 같아도 줄은 다시 쟀을 수 있다.
            save.put(core)?;
            return Ok(Executed::Unchanged);
        }
        if matches!(place_at(core, at), Some(Place::Note)) || work.iter().any(|(_, job)| matches!(job, Job::Look(_))) {
            // `note_chars`가 구역을 잠깐 바꿔 끼웠고, 새 모양은 아직 풀지 않았다. 옮긴 서식도 모형의 번호만 바꾼 것이 있다.
            core.refresh_section_native(at.section as usize).map_err(failed("각주 모양: 구역 다시 맞추기"))?;
        }
        as_saved(core, at)?;
        Ok(Executed::Changed)
    };
    match all_shown(core, at, run) {
        Ok(executed) => Ok((Undo::Paras(save), executed)),
        Err(e) => {
            if let Err(back) = save.put(core) {
                eprintln!("빛글: 실패한 머리말·각주·글상자 모양 되살리기 실패: {}", back.detail);
            }
            Err(e)
        }
    }
}

pub(super) fn format_one(core: &mut DocumentCore, cmd: &EditCmd, t: &format::Target, job: &Job) -> Result<(), EngineError> {
    let place = place_at(core, &t.pos).ok_or_else(EngineError::bad_position)?;
    let json = match job {
        Job::Json(json) => json,
        // 머리말 글과 각주는 모형의 번호를 바꾸고, 줄은 글을 넣을 때의 길로 잰다.
        Job::Look(stroke) if matches!(place, Place::Margin(..) | Place::Note) => {
            stroke.put(paras_mut(core, &t.pos)?.get_mut(leaf(&t.pos)).ok_or_else(EngineError::bad_position)?);
            return if stroke.flows() { insert(core, &t.pos, "") } else { Ok(()) };
        }
        Job::Look(_) | Job::Frame(..) => return format::apply_job(core, cmd, t, job),
    };
    let (s, p, (a, b)) = (t.pos.section as usize, leaf(&t.pos), t.span);
    match (cmd, place) {
        (EditCmd::FormatChars { .. }, Place::Margin(header, apply)) => {
            core.apply_char_format_in_header_footer_native(s, header, apply, p, a as usize, p, b as usize, json)
        }
        // 칸 함수가 글상자도 받는다.
        (EditCmd::FormatChars { .. } | EditCmd::FormatParas { .. }, Place::MarginCell | Place::Box) => {
            return format::apply_one(core, cmd, t, json);
        }
        (EditCmd::FormatChars { .. }, Place::Note) => return note_chars(core, cmd, t, json),
        (EditCmd::FormatParas { .. }, Place::Margin(header, apply)) => core.apply_para_format_in_hf_native(s, header, apply, p, json),
        (EditCmd::FormatParas { .. }, Place::Note) => {
            let format = |core: &mut DocumentCore, para, control| core.apply_para_format_in_footnote_native(s, para, control, p, json);
            return on_note(core, &t.pos, format).map(drop);
        }
        _ => return Err(EngineError::zone_unsupported()),
    }
    .map(drop)
    .map_err(failed("머리말·꼬리말·글상자 모양"))
}

/// 각주 문단 하나의 글자 모양. rhwp에는 그 함수가 없고, 글꼴을 문서에 더하는 일은 rhwp 안에서만 된다. 그래서 그 문단의 사본만 구역에
/// 잠깐 세워 본문의 길(`format::apply_one`)로 입히고(값·글꼴·범위의 뜻이 본문과 같다) 글자 모양 구간만 옮긴다. 구역은 `restyle`이
/// 끝에 한 번 다시 맞춘다.
///
/// 사본은 줄을 비워 둔다. 본문 함수는 글의 폭이나 높이가 바뀔 때만 줄을 다시 재므로, 줄이 생겼으면 각주도 다시 재야 한다. 사본의 줄은
/// 본문 폭으로 잰 것이라 쓰지 않고 rhwp 각주 함수가 각주 폭으로 재게 한다.
fn note_chars(core: &mut DocumentCore, cmd: &EditCmd, t: &format::Target, json: &str) -> Result<(), EngineError> {
    let (s, p) = (t.pos.section as usize, leaf(&t.pos));
    let mut copy = paras_mut(core, &t.pos)?.get(p).ok_or_else(EngineError::bad_position)?.clone();
    page_fit::clear_lines(&mut copy);
    let alone = format::Target { pos: TextPos { section: t.pos.section, para: 0, offset: 0, cell: Vec::new() }, span: t.span };
    let all = std::mem::replace(&mut core.document_mut().sections[s].paragraphs, vec![copy]);
    let done = format::apply_one(core, cmd, &alone, json);
    // 실패했어도 되돌려 끼운다.
    let shaped = std::mem::replace(&mut core.document_mut().sections[s].paragraphs, all).pop();
    done?;
    let shaped = shaped.ok_or_else(|| EngineError::edit_failed("각주 모양: 사본이 사라짐"))?;
    paras_mut(core, &t.pos)?[p].char_shapes = shaped.char_shapes;
    if !shaped.line_segs.is_empty() {
        insert(core, &t.pos, "")?;
    }
    Ok(())
}

/// 문서를 고치고 결과 커서를 돌려준다.
fn change(core: &mut DocumentCore, at: &TextPos, cmd: &EditCmd, seam: Option<&Seam>) -> Result<TextPos, EngineError> {
    let p = leaf(at);
    let touched: Vec<usize> = match cmd {
        EditCmd::DeleteRange { to, .. } => (p..=leaf(to)).collect(),
        EditCmd::JoinWithPrevious { .. } => (p.saturating_sub(1)..=p).collect(),
        _ => vec![p],
    };
    with_lines(core, at, &touched, |core| change_lined(core, at, cmd, seam))
}

/// `insert`로 끝나지 않는 갈래는 `as_saved`를 스스로 부른다.
fn change_lined(core: &mut DocumentCore, at: &TextPos, cmd: &EditCmd, seam: Option<&Seam>) -> Result<TextPos, EngineError> {
    let place = place_at(core, at).ok_or_else(EngineError::bad_position)?;
    let (s, p, a) = (at.section as usize, leaf(at), at.offset as usize);
    // 미주의 줄은 이 함수를 감싼 `with_lines`가 한 번만 맞춘다.
    let put = if is_endnote(core, at) { insert_lined } else { insert_along };
    let insert = |core: &mut DocumentCore, at: &TextPos, text: &str| put(core, at, text, None);
    match cmd {
        EditCmd::InsertText { text, .. } => {
            put(core, at, text, seam)?;
            Ok(spot(at, p, a + text.chars().count()))
        }
        EditCmd::DeleteRange { to, .. } if leaf(to) == p => {
            let n = to.offset as usize - a;
            pens::along(core, at, to, |core| {
                match place {
                    Place::Margin(header, apply) => core.delete_text_in_header_footer_native(s, header, apply, p, a, n),
                    Place::MarginCell | Place::Box => core.delete_text_in_cell_by_path(s, at.para as usize, &path_of(at), a, n),
                    Place::Note => return on_note(core, at, |core, para, control| core.delete_text_in_footnote_native(s, para, control, p, a, n)).map(drop),
                }
                .map(drop)
                .map_err(failed("머리말·꼬리말·글상자 지우기"))
            })?;
            as_saved(core, at)?;
            Ok(at.clone())
        }
        EditCmd::DeleteRange { to, .. } => {
            pens::along(core, at, to, |core| {
                let paras = paras_mut(core, at)?;
                let mut last = paras.drain(p + 1..=leaf(to)).next_back().ok_or_else(EngineError::bad_position)?;
                last.delete_text_at_removing_owned_controls(0, to.offset as usize);
                let first = &mut paras[p];
                first.delete_text_at_removing_owned_controls(a, chars(first) - a);
                first.merge_from(&last);
                Ok(())
            })?;
            insert(core, at, "")?;
            Ok(at.clone())
        }
        EditCmd::ReplaceRange { end, text, .. } => {
            swap::put(&mut paras_mut(core, at)?[p], a, end.offset as usize, text)?;
            insert(core, at, "")?;
            Ok(spot(at, p, a + text.chars().count()))
        }
        EditCmd::SplitParagraph { .. } => {
            let slot = edit::split_slot(&paras_mut(core, at)?[p], at.offset, EndKeep::Inline);
            left_marks::carrying(core, at, EndKeep::Inline, |core| {
                match place {
                    Place::Margin(header, apply) => core.split_paragraph_in_header_footer_native(s, header, apply, p, slot, None),
                    Place::MarginCell | Place::Box => core.split_paragraph_in_cell_by_path(s, at.para as usize, &path_of(at), slot, None),
                    Place::Note => {
                        return on_note(core, at, |core, para, control| core.split_paragraph_in_footnote_native(s, para, control, p, slot, None)).map(drop);
                    }
                }
                .map(drop)
                .map_err(failed("머리말·꼬리말·글상자 나누기"))
            })?;
            as_saved(core, at)?;
            Ok(spot(at, p + 1, 0))
        }
        EditCmd::JoinWithPrevious { .. } => {
            let end = chars(&paras_mut(core, at)?[p - 1]);
            match place {
                Place::Margin(header, apply) => core.merge_paragraph_in_header_footer_native(s, header, apply, p),
                Place::MarginCell | Place::Box => core.merge_paragraph_in_cell_by_path(s, at.para as usize, &path_of(at)),
                Place::Note => {
                    on_note(core, at, |core, para, control| core.merge_paragraph_in_footnote_native(s, para, control, p))?;
                    ends::settle(core, &spot(at, p - 1, end));
                    return as_saved(core, at).map(|()| spot(at, p - 1, end));
                }
            }
            .map_err(failed("머리말·꼬리말·글상자 합치기"))?;
            ends::settle(core, &spot(at, p - 1, end));
            as_saved(core, at)?;
            Ok(spot(at, p - 1, end))
        }
        EditCmd::InsertZoneField { kind, .. } => {
            let number_type = match kind {
                ZoneField::Page => AutoNumberType::Page,
                ZoneField::Pages => AutoNumberType::TotalPage,
            };
            // 저장이 번호마다 원본의 것과 짝을 짓는다. 이 머리말에 있는 번호와 겹치지 않는 값을 준다. 화면과 한/글은 이 값을 쓰지
            // 않고 쪽마다 센다.
            let number = free_number(zone::paragraphs(core, &root(core, at))?);
            insert(core, at, " ")?;
            let field = AutoNumber { number_type, number, assigned_number: number, ..AutoNumber::default() };
            zone_make::into_field(&mut paras_mut(core, at)?[p], a, Control::AutoNumber(field))?;
            insert(core, at, "")?;
            Ok(spot(at, p, a + 1))
        }
        _ => Err(EngineError::zone_unsupported()),
    }
}

/// 이 문단들의 번호 필드가 쓰지 않는 가장 작은 번호. 글상자와 캡션 안의 번호도 센다.
fn free_number(paras: &[Paragraph]) -> u16 {
    let mut taken = BTreeSet::new();
    for p in paras {
        picture::visit_held(&p.controls, &mut |h| {
            if let picture::Held::Number(n) = h {
                taken.extend([n.number, n.assigned_number]);
            }
        });
    }
    (1..=u16::MAX).find(|n| !taken.contains(n)).unwrap_or(1)
}
