//! 각주·미주 넣기·지우기와, 번호 뒤에 이어 쓰기(두 번째 바퀴 N6 ②, docs/dev/M5-글자리-넓히기.md 12절과 19절).
//!
//! - rhwp의 각주 넣기·지우기를 부르지 않는다. 그 함수들은 구역의 모든 각주의 번호 모양과 장식 글자를 구역 정의 값으로 다시 쓰고
//!   (고치지 않은 곳이 달라진다), 글자 모양 구간을 잘못 밀고, 같은 자리의 컨트롤을 늘 다 지나서 넣는다. 그래서 머리말 만들기와 같은
//!   길(`zone_make`의 자리 열고 닫기)로 모형을 고치고, 품은 문단의 줄만 rhwp가 다시 재게 한다.
//! - 번호는 여기서 센다(`counted`): 이어 세기, 구역마다·쪽마다 새로 세기, 시작 번호, 새 번호 컨트롤. 받은 파일의 번호가 우리가
//!   세는 것과 다른 문서(`counts`)에서는 넣지도 지우지도 않는다. 그런 문서에서 다시 세면 손대지 않은 번호까지 달라진다.
//! - 번호는 글자로 세지 않아 번호 앞뒤의 `offset`이 같다. 앞에 넣는 것은 `InsertText`, 뒤에 넣는 것은 `InsertTextAfter`다.
//! - 각주는 표 칸(본문 최상위 표, 한 겹)에서도 같다(15절). 칸이 든 최상위 문단이 통째로 열려 있어야 넣고 지운다.
//! - 미주는 같은 길을 종류(`NoteKind`)만 바꾸어 간다. 번호는 각주와 따로 세고, 글을 고칠 수 있는 문서(`zone::opens_endnotes`)의 본문 문단에만
//!   넣는다.
//! - 되돌리기는 명령 전 문서 사본이다. 번호가 바뀔 수 있는 뒤 구역(`reach`)의 지도까지 함께 잡는다.

use rhwp::model::control::{AutoNumber, AutoNumberType, Bookmark, Control};
use rhwp::model::document::{Document, Section};
use rhwp::model::footnote::{Endnote, Footnote, FootnoteNumbering, FootnoteShape, NumberFormat};
use rhwp::model::paragraph::{CharShapeRef, LineSeg, Paragraph};
use rhwp::model::style::Style;
use rhwp::DocumentCore;
use serde::Deserialize;

use super::edit::{self, positions_of, Applied};
use super::error::EngineError;
use super::history::Group;
use super::host_row::{self, Before};
use super::journal::{EditJournal, NoteKind};
use super::page_break::with_snapshot_of;
use super::picture::{visit_held, Held};
use super::place::page_range;
use super::seam::Seam;
use super::zone::{self, Zone};
use super::zone_make::{close_slot, open_slot, slot_of, text_end, SLOT};
use super::{far_ends, slot, zone_edit, DocEngine};
use crate::preserve::PreserveBase;
use crate::protocol::{CellStep, EditCmd, EditResult, NoEndnote, NoNote, TextPos};

/// 문단이 각주·미주를 품었다는 표지.
const HAS_NOTE: u32 = 1 << 0x11;
/// 쪽마다 새로 세는 구역에서 번호와 쪽 나눔을 서로 맞추는 횟수의 끝.
const PAGE_ROUNDS: usize = 3;

/// 이 파일이 맡는 명령이 하는 일.
enum Order<'a> {
    Make { at: &'a TextPos, after: Option<u32> },
    Drop { at: &'a TextPos, control: Option<u32> },
}

fn order(cmd: &EditCmd) -> Option<(NoteKind, Order<'_>)> {
    Some(match cmd {
        EditCmd::MakeNote { at, after } => (NoteKind::Foot, Order::Make { at, after: *after }),
        EditCmd::MakeEndnote { at, after } => (NoteKind::End, Order::Make { at, after: *after }),
        EditCmd::DropNote { at, control } => (NoteKind::Foot, Order::Drop { at, control: *control }),
        EditCmd::DropEndnote { at, control } => (NoteKind::End, Order::Drop { at, control: *control }),
        _ => return None,
    })
}

/// 이 파일이 맡는 명령인가. 저마다 혼자 온다(`InsertTextAfter`는 글 명령이라 여기 들지 않는다).
pub(crate) fn is_note_cmd(cmd: &EditCmd) -> bool {
    order(cmd).is_some()
}

// ---- 각주와 미주 ----

impl NoteKind {
    fn number_type(self) -> AutoNumberType {
        match self {
            NoteKind::Foot => AutoNumberType::Footnote,
            NoteKind::End => AutoNumberType::Endnote,
        }
    }

    /// 문단의 스타일(한/글의 이름). 문서에 없으면 있는 각주(미주)나 품은 문단의 것을 쓴다.
    fn style(self) -> (&'static str, &'static str) {
        match self {
            NoteKind::Foot => ("각주", "Footnote"),
            NoteKind::End => ("미주", "Endnote"),
        }
    }

    fn shape(self, s: &Section) -> &FootnoteShape {
        match self {
            NoteKind::Foot => &s.section_def.footnote_shape,
            NoteKind::End => &s.section_def.endnote_shape,
        }
    }

    /// 문서의 시작 번호.
    fn start(self, doc: &Document) -> u16 {
        match self {
            NoteKind::Foot => doc.doc_properties.footnote_start_num,
            NoteKind::End => doc.doc_properties.endnote_start_num,
        }
        .max(1)
    }

    /// 새 각주(미주) 컨트롤. rhwp의 두 타입은 칸이 같다.
    fn control(self, n: Footnote) -> Control {
        match self {
            NoteKind::Foot => Control::Footnote(Box::new(n)),
            NoteKind::End => Control::Endnote(Box::new(Endnote {
                number: n.number,
                paragraphs: n.paragraphs,
                before_decoration_letter: n.before_decoration_letter,
                after_decoration_letter: n.after_decoration_letter,
                number_shape: n.number_shape,
                instance_id: n.instance_id,
                list_header_property: n.list_header_property,
                decoration_is_user_char: n.decoration_is_user_char,
            })),
        }
    }
}

fn kind_of(c: &Control) -> Option<NoteKind> {
    match c {
        Control::Footnote(_) => Some(NoteKind::Foot),
        Control::Endnote(_) => Some(NoteKind::End),
        _ => None,
    }
}

/// 각주나 미주의 번호.
pub(super) fn number_of(c: &Control) -> Option<u16> {
    match c {
        Control::Footnote(n) => Some(n.number),
        Control::Endnote(n) => Some(n.number),
        _ => None,
    }
}

/// 각주나 미주의 사본. 미주는 칸이 같은 각주에 옮겨 담는다.
fn copy_of(c: &Control) -> Option<Footnote> {
    match c {
        Control::Footnote(n) => Some((**n).clone()),
        Control::Endnote(n) => Some(Footnote {
            number: n.number,
            paragraphs: n.paragraphs.clone(),
            before_decoration_letter: n.before_decoration_letter,
            after_decoration_letter: n.after_decoration_letter,
            number_shape: n.number_shape,
            instance_id: n.instance_id,
            list_header_property: n.list_header_property,
            decoration_is_user_char: n.decoration_is_user_char,
        }),
        _ => None,
    }
}

// ---- 각주 찾기 ----

/// 구역 안 각주(미주) 하나의 자리. `path`는 표 칸과 글상자의 길.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NoteAt {
    #[serde(rename = "paraIdx")]
    para: usize,
    #[serde(rename = "notePath")]
    path: Vec<Step>,
    #[serde(rename = "noteControlIdx")]
    control: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Step {
    control_index: usize,
    cell_index: usize,
    cell_para_index: usize,
}

/// 번호를 셀 때 만나는 것.
enum Seen<'a> {
    /// 각주(미주) 컨트롤.
    Note(NoteAt, &'a Control),
    /// 그 종류의 새 번호 컨트롤.
    Restart(u16),
}

/// 표 칸이나 글상자의 문단들.
fn inside(c: &Control) -> Vec<&[Paragraph]> {
    match c {
        Control::Table(t) => t.cells.iter().map(|c| c.paragraphs.as_slice()).collect(),
        Control::Shape(s) => s.drawing().and_then(|d| d.text_box.as_ref()).map(|t| t.paragraphs.as_slice()).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// 문단들의 각주(미주)와 그 새 번호를 문서 차례로 만난다(표 칸과 글상자 속까지. rhwp와 같은 차례다).
fn walk<'a>(kind: NoteKind, paras: &'a [Paragraph], top: Option<usize>, path: &[Step], f: &mut dyn FnMut(Seen<'a>)) {
    for (p, para) in paras.iter().enumerate() {
        let path = |last: Option<Step>| {
            let mut out = path.to_vec();
            if let (Some(step), Some(_)) = (out.last_mut(), top) {
                step.cell_para_index = p;
            }
            out.extend(last);
            out
        };
        for (i, c) in para.controls.iter().enumerate() {
            match c {
                c if kind_of(c) == Some(kind) => f(Seen::Note(NoteAt { para: top.unwrap_or(p), path: path(None), control: i }, c)),
                Control::NewNumber(n) if n.number_type == kind.number_type() => f(Seen::Restart(n.number)),
                _ => {
                    for (cell, inner) in inside(c).into_iter().enumerate() {
                        let step = Step { control_index: i, cell_index: cell, cell_para_index: 0 };
                        walk(kind, inner, Some(top.unwrap_or(p)), &path(Some(step)), f);
                    }
                }
            }
        }
    }
}

fn each(core: &DocumentCore, kind: NoteKind, s: usize, f: &mut dyn FnMut(Seen)) {
    if let Some(sec) = core.document().sections.get(s) {
        walk(kind, &sec.paragraphs, None, &[], f);
    }
}

impl NoteAt {
    /// 그 각주(미주)의 번호와 문단들.
    fn of<'a>(&self, paras: &'a mut [Paragraph]) -> Option<(&'a mut u16, &'a mut [Paragraph])> {
        let mut p = paras.get_mut(self.para)?;
        for step in &self.path {
            let inner = match p.controls.get_mut(step.control_index)? {
                Control::Table(t) => &mut t.cells.get_mut(step.cell_index)?.paragraphs,
                Control::Shape(s) => &mut s.drawing_mut()?.text_box.as_mut()?.paragraphs,
                _ => return None,
            };
            p = inner.get_mut(step.cell_para_index)?;
        }
        match p.controls.get_mut(self.control)? {
            Control::Footnote(n) => Some((&mut n.number, &mut n.paragraphs)),
            Control::Endnote(n) => Some((&mut n.number, &mut n.paragraphs)),
            _ => None,
        }
    }
}

/// 각주를 달 수 있는 자리(`zone::holds_notes`)의 문단.
fn host<'a>(core: &'a DocumentCore, pos: &TextPos) -> Option<&'a Paragraph> {
    let at = pos.cell.last().map_or(pos.para, |s| s.para);
    zone::paragraphs(core, pos).ok().filter(|_| zone::holds_notes(core, pos))?.get(at as usize)
}

pub(super) fn host_mut<'a>(core: &'a mut DocumentCore, pos: &TextPos) -> Result<&'a mut Paragraph, EngineError> {
    let bad = EngineError::bad_position;
    let section = core.document_mut().sections.get_mut(pos.section as usize).ok_or_else(bad)?;
    let (paras, at) = zone_edit::walk_mut(&mut section.paragraphs, pos.para, &pos.cell).ok_or_else(bad)?;
    paras.get_mut(at as usize).ok_or_else(bad)
}

/// `pos`의 문단에 달린 컨트롤 `c`의 번호에 앞뒤가 있는가: 각주와, 본문 문단에 바로 달린 미주.
pub(super) fn sided(pos: &TextPos, c: &Control) -> bool {
    kind_of(c).is_some_and(|k| k == NoteKind::Foot || pos.cell.is_empty())
}

/// 본문이나 표 칸의 `pos`에 달린 각주와 미주들(그 문단의 컨트롤 순번, 차례대로). 그 밖이거나 없는 자리면 비었다.
pub(crate) fn notes_at(core: &DocumentCore, pos: &TextPos) -> Vec<u32> {
    let Some(p) = host(core, pos) else { return Vec::new() };
    let len = p.text.chars().count();
    let here = |(i, (c, at)): (usize, (&Control, usize))| (sided(pos, c) && at.min(len) == pos.offset as usize).then_some(i as u32);
    p.controls.iter().zip(positions_of(p)).enumerate().filter_map(here).collect()
}

/// `pos`의 문단(본문이나 표 칸)에 달린 각주나 미주 `control`이 선 글 자리. 그 순번이 그런 것이 아니면 `None`이다.
pub(crate) fn place_of(core: &DocumentCore, pos: &TextPos, control: u32) -> Option<u32> {
    let p = host(core, pos)?;
    let i = control as usize;
    p.controls.get(i).filter(|c| sided(pos, c))?;
    positions_of(p).get(i).map(|at| (*at).min(p.text.chars().count()) as u32)
}

/// `pos`에 달린 `control`이 미주의 번호인가.
pub(crate) fn is_endnote_at(core: &DocumentCore, pos: &TextPos, control: u32) -> bool {
    notes_at(core, pos).contains(&control) && host(core, pos).and_then(|p| p.controls.get(control as usize)).and_then(kind_of) == Some(NoteKind::End)
}

/// 지우거나 이은 뒤 커서가 서는 자리에 이미 달려 있던 마지막 각주나 미주. 번호 뒤의 글을 지우거나 번호로 끝나는 문단에 다음 문단을
/// 이으면(`JoinWithPrevious`) 커서는 번호 뒤에 남는다. 잇는 문단의 컨트롤은 뒤에 붙으므로 순번은 그대로다.
pub(crate) fn before_cut(core: &DocumentCore, cmd: &EditCmd) -> Option<u32> {
    match cmd {
        EditCmd::DeleteRange { from, .. } => notes_at(core, from).pop(),
        EditCmd::JoinWithPrevious { at } => {
            let mut end = at.clone();
            let para = end.cell.last_mut().map_or(&mut end.para, |s| &mut s.para);
            *para = para.checked_sub(1)?;
            end.offset = host(core, &end)?.text.chars().count() as u32;
            notes_at(core, &end).pop()
        }
        _ => None,
    }
}

/// 다시 할 묶음이 잇기 하나이거나 모두 지우기일 때, 그 뒤 커서가 서는 자리에 이미 달려 있는 마지막 각주나 미주(`before_cut`).
pub(crate) fn before_cuts<'a>(core: &DocumentCore, cmds: impl Iterator<Item = &'a EditCmd>) -> Option<u32> {
    let cmds: Vec<_> = cmds.collect();
    let cuts = matches!(cmds[..], [EditCmd::JoinWithPrevious { .. }]) || cmds.iter().all(|c| matches!(c, EditCmd::DeleteRange { .. }));
    before_cut(core, cmds.last().filter(|_| cuts)?)
}

// ---- 번호 세기 ----

fn numbering(core: &DocumentCore, kind: NoteKind, s: usize) -> Option<FootnoteNumbering> {
    core.document().sections.get(s).map(|x| kind.shape(x).numbering)
}

/// 구역 `s`의 각주(미주)가 늘거나 줄면 번호가 바뀔 수 있는 구역들: 그 구역과, 바로 이어 세는 뒤 구역들.
pub(super) fn reach(core: &DocumentCore, kind: NoteKind, s: u32) -> Vec<u32> {
    let rest = s + 1..core.document().sections.len() as u32;
    std::iter::once(s).chain(rest.take_while(|n| numbering(core, kind, *n as usize) == Some(FootnoteNumbering::Continue))).collect()
}

/// 세는 것 하나: 각주(미주)의 번호나, 새 번호로 시작하라는 값.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Mark {
    Note(Option<u16>),
    Restart(u16),
}

/// 구역 `s`에서 세는 것들(문서 차례).
pub(super) fn marks(core: &DocumentCore, kind: NoteKind, s: u32) -> Vec<Mark> {
    let mut out = Vec::new();
    each(core, kind, s as usize, &mut |x| {
        out.push(match x {
            Seen::Note(_, c) => Mark::Note(number_of(c)),
            Seen::Restart(n) => Mark::Restart(n),
        });
    });
    out
}

/// 컨트롤이 각주나 미주의 새 번호이거나, 우리가 세는 곳(표 칸, 글상자)에 그것을 품었는가.
pub(super) fn restarts(c: &Control) -> bool {
    match c {
        Control::NewNumber(n) => matches!(n.number_type, AutoNumberType::Footnote | AutoNumberType::Endnote),
        _ => inside(c).into_iter().flatten().flat_map(|p| &p.controls).any(restarts),
    }
}

/// 구역 `s`의 마지막 번호.
fn last_of(core: &DocumentCore, kind: NoteKind, s: usize) -> Option<u16> {
    let mut last = None;
    each(core, kind, s, &mut |x| {
        if let Seen::Note(_, c) = x {
            last = number_of(c);
        }
    });
    last
}

/// 구역 `s` 앞의 마지막 번호. 없으면 문서의 시작 번호 앞. 저장의 검사(`preserve::unit_check`)처럼 우리가 세지 않는 곳의 것까지 본다.
pub(super) fn last_before(core: &DocumentCore, kind: NoteKind, s: usize) -> u16 {
    let last = |s| numbers_anywhere(core, kind, s).pop();
    (0..s).rev().find_map(last).unwrap_or(kind.start(core.document()) - 1)
}

/// 구역 `s`의 각주(미주)와 그 번호가 되어야 할 값(문서 차례). `last`는 앞의 번호. 셀 수 없으면 `None`.
fn counted(core: &DocumentCore, kind: NoteKind, s: usize, last: u16) -> Option<Vec<(NoteAt, u16)>> {
    let shape = kind.shape(core.document().sections.get(s)?);
    let mut next = match (shape.numbering, kind) {
        (FootnoteNumbering::Continue, _) => last.saturating_add(1),
        (FootnoteNumbering::RestartSection, _) => shape.start_number.max(1),
        (FootnoteNumbering::RestartPage, NoteKind::Foot) => return per_page(core, s),
        // 미주는 문서 끝에 모이므로 쪽마다 세는 값에는 뜻이 없다.
        (FootnoteNumbering::RestartPage, NoteKind::End) => return None,
    };
    let mut out = Vec::new();
    each(core, kind, s, &mut |x| match x {
        Seen::Restart(n) => next = n.max(1),
        Seen::Note(at, _) => {
            out.push((at, next));
            next = next.saturating_add(1);
        }
    });
    Some(out)
}

/// 쪽마다 각주를 1부터 세는 구역: 지금 쪽 배정에서 쪽마다의 차례. 어느 쪽에도 놓이지 않은 각주나 새 번호 컨트롤이 있으면 `None`.
fn per_page(core: &DocumentCore, s: usize) -> Option<Vec<(NoteAt, u16)>> {
    let mut all = Vec::new();
    let mut restarts = false;
    each(core, NoteKind::Foot, s, &mut |x| match x {
        Seen::Note(at, _) => all.push(at),
        Seen::Restart(_) => restarts = true,
    });
    if all.is_empty() || restarts {
        return (!restarts).then(Vec::new);
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Placed {
        section_idx: usize,
        #[serde(flatten)]
        at: NoteAt,
    }
    let mut numbers: Vec<(NoteAt, u16)> = Vec::new();
    for page in page_range(core, s as u32, 0).0..core.page_count() {
        let mut n = 0;
        // 없는 순번을 물으면 오류다.
        for json in (0..).map_while(|i| core.get_page_footnote_info_native(page, i).ok()) {
            let x: Placed = serde_json::from_str(&json).ok()?;
            if x.section_idx != s {
                break;
            }
            // 앞 쪽에서 이어진 조각은 다시 세지 않는다.
            if !numbers.iter().any(|(at, _)| *at == x.at) {
                n += 1;
                numbers.push((x.at, n));
            }
        }
        if numbers.len() == all.len() {
            break;
        }
    }
    all.into_iter().map(|at| numbers.iter().find(|(x, _)| *x == at).cloned()).collect()
}

/// 구역 `s`의 지금 번호가 `want`와 같은가. 각주 글 안의 번호 필드는 보지 않는다: rhwp가 hwp를 열며 제 셈으로 덮어써 파일의 값을 알 수
/// 없다(파일의 값은 `NoteGate`가 본다).
fn same(core: &DocumentCore, kind: NoteKind, s: usize, want: &[(NoteAt, u16)]) -> bool {
    let (mut want, mut ok) = (want.iter(), true);
    each(core, kind, s, &mut |x| {
        if let Seen::Note(_, c) = x {
            ok &= want.next().map(|w| w.1) == number_of(c);
        }
    });
    ok
}

/// 구역마다 지금 번호가 우리가 세는 것과 같은가. 우리가 세지 않는 곳에 각주(미주)가 있어도 거짓이다. 기준을 만들 때(고치기 전에) 한 번
/// 재어 `NoteGate::ok`에 더한다.
pub(crate) fn counts(core: &DocumentCore, kind: NoteKind) -> Vec<bool> {
    let ok = |s: usize| {
        counted(core, kind, s, last_before(core, kind, s))
            .is_some_and(|want| want.len() == anywhere(core, kind, s) && same(core, kind, s, &want))
    };
    (0..core.document().sections.len()).map(ok).collect()
}

/// 번호를 다시 매긴 뒤: `reach`의 구역들의 번호가 앞에서부터 센 것과 같은가.
fn settled(core: &DocumentCore, kind: NoteKind, reach: &[u32]) -> bool {
    let ok = |s: usize| counted(core, kind, s, last_before(core, kind, s)).is_some_and(|want| same(core, kind, s, &want));
    reach.iter().all(|s| ok(*s as usize))
}

/// 문단의 번호 칸의 수: 각주(미주)마다 하나와 그 종류의 번호 필드마다 하나(`preserve::note_num`).
pub(super) fn slots_of(p: &Paragraph, kind: NoteKind) -> usize {
    let mut n = 0;
    visit_held(&p.controls, &mut |h| {
        n += usize::from(match h {
            Held::Note(k, _) => k == kind,
            Held::Number(a) => a.number_type == kind.number_type(),
            Held::Bin(_) => false,
        });
    });
    n
}

/// 구역 `s`의 어디엔가 든 각주(미주)의 수. 여기서 세지 않는 곳(그림 캡션, 묶은 도형, 바탕쪽)의 것이 있으면 `walk`가 만난 수보다 많다.
fn anywhere(core: &DocumentCore, kind: NoteKind, s: usize) -> usize {
    numbers_anywhere(core, kind, s).len()
}

/// 구역 `s`의 어디엔가 든 각주(미주)의 번호들.
fn numbers_anywhere(core: &DocumentCore, kind: NoteKind, s: usize) -> Vec<u16> {
    let mut out = Vec::new();
    for p in core.document().sections.get(s).into_iter().flat_map(|s| &s.paragraphs) {
        visit_held(&p.controls, &mut |h| out.extend(if let Held::Note(k, n) = h { (k == kind).then_some(n) } else { None }));
    }
    out
}

/// 구역 `s`의 마지막 번호에 저장이 이어지기를 요구하는 뒤 구역이 있는가(`preserve::unit_check`의 `check_numbers`): 번호를 다시 매긴 적이 있고
/// 이어 세며, `s` 다음으로 처음 나오는 주가 새 번호 없이 그 구역에 있다.
pub(super) fn leads(core: &DocumentCore, journal: &EditJournal, kind: NoteKind, s: u32) -> bool {
    let mut follows = false;
    for n in s + 1..core.document().sections.len() as u32 {
        let on = numbering(core, kind, n as usize) == Some(FootnoteNumbering::Continue);
        follows = journal.renoted(n, kind) || (follows && on);
        if anywhere(core, kind, n as usize) > 0 {
            return follows && on && matches!(marks(core, kind, n).first(), Some(Mark::Note(_)));
        }
    }
    false
}

/// `reach`의 구역들의 번호를 다시 센다. 첫 구역은 손댄 구역이라(`touch`) 번호가 그대로여도 다시 조판한다. 다른 구역은 번호가 바뀐
/// 것만 손댄다. 배치 안에서 부른다.
pub(super) fn renumber(core: &mut DocumentCore, journal: &mut EditJournal, kind: NoteKind, reach: &[u32]) -> Result<(), EngineError> {
    let Some(&first) = reach.first() else { return Ok(()) };
    let mut last = last_before(core, kind, first as usize);
    for &s in reach {
        let i = s as usize;
        let by_page = numbering(core, kind, i) == Some(FootnoteNumbering::RestartPage);
        if by_page {
            // 쪽 배정은 배치가 끝나야 새로 난다.
            core.refresh_section_native(i).map_err(failed("번호: 다시 조판"))?;
            host_row::finish(core, journal)?;
        }
        let done = settle(core, journal, kind, i, last, s == first, if by_page { PAGE_ROUNDS } else { 1 });
        if by_page {
            core.begin_batch_native().map_err(failed("번호: 쪽 배정"))?;
        }
        let (now, changed) = done?;
        last = now;
        if changed {
            edit::touch(core, journal, s)?;
            journal.mark_renoted(s, kind);
        }
    }
    Ok(())
}

/// 구역 하나의 번호를 `rounds`번까지 다시 세어 적는다. `always`면 번호가 그대로여도 한 번은 적고 조판한다(글 안의 번호 필드가
/// 파일과 다르게 읽혔을 수 있다). (이 구역까지의 마지막 번호, 적었는가).
fn settle(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    kind: NoteKind,
    s: usize,
    last: u16,
    always: bool,
    rounds: usize,
) -> Result<(u16, bool), EngineError> {
    let mut wrote = false;
    for _ in 0..rounds {
        let want = counted(core, kind, s, last).ok_or_else(|| EngineError::edit_failed("번호를 셀 수 없음"))?;
        if same(core, kind, s, &want) && (wrote || !always) {
            break;
        }
        let paras = &mut core.document_mut().sections[s].paragraphs;
        for (at, number) in want {
            let (own, inner) = at.of(paras).ok_or_else(EngineError::bad_position)?;
            if *own != number {
                journal.renumbered.insert((s as u32, at.para as u32));
            }
            *own = number;
            set_autos(kind.number_type(), inner, number);
        }
        wrote = true;
        core.refresh_section_native(s).map_err(failed("번호: 다시 조판"))?;
    }
    Ok((last_of(core, kind, s).unwrap_or(last), wrote))
}

fn set_autos(kind: AutoNumberType, paras: &mut [Paragraph], number: u16) {
    for c in paras.iter_mut().flat_map(|p| &mut p.controls) {
        match c {
            Control::AutoNumber(a) if a.number_type == kind => (a.number, a.assigned_number) = (number, number),
            Control::Table(t) => t.cells.iter_mut().for_each(|c| set_autos(kind, &mut c.paragraphs, number)),
            Control::Shape(s) => {
                if let Some(t) = s.drawing_mut().and_then(|d| d.text_box.as_mut()) {
                    set_autos(kind, &mut t.paragraphs, number);
                }
            }
            _ => {}
        }
    }
}

fn failed(what: &'static str) -> impl Fn(rhwp::HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("{what}: {e}"))
}

// ---- 새 각주와 미주 ----

/// 구역 `s`의 첫 각주(미주). 없으면 문서의 첫 것.
fn sample(core: &DocumentCore, kind: NoteKind, s: usize) -> Option<Footnote> {
    let first = |s: usize| {
        let mut first = None;
        each(core, kind, s, &mut |x| {
            if let (Seen::Note(_, c), None) = (x, &first) {
                first = copy_of(c);
            }
        });
        first
    };
    first(s).or_else(|| (0..core.document().sections.len()).find_map(first))
}

/// 문서의 어떤 각주·미주와도 겹치지 않는 번호(hwpx의 `instId`). 아무 각주에도 번호가 없으면 0이다.
fn next_id(core: &DocumentCore) -> u32 {
    fn last(paras: &[Paragraph], out: &mut u32) {
        for c in paras.iter().flat_map(|p| &p.controls) {
            match c {
                Control::Footnote(n) => *out = n.instance_id.max(*out),
                Control::Endnote(n) => *out = n.instance_id.max(*out),
                _ => inside(c).into_iter().for_each(|inner| last(inner, out)),
            }
        }
    }
    let mut id = 0;
    core.document().sections.iter().for_each(|s| last(&s.paragraphs, &mut id));
    if id == 0 { 0 } else { id.saturating_add(1) }
}

/// 번호 뒤 장식 글자. 한/글은 모양에 적히지 않았으면 ")"를 쓴다(rhwp와 같다).
fn suffix(shape: &FootnoteShape) -> char {
    let unset = shape.suffix_char == '\0' && !shape.deco_chars_from_source && shape.number_format != NumberFormat::UserChar;
    if unset { ')' } else { shape.suffix_char }
}

/// 글이 빈 새 각주(미주). 번호는 넣은 뒤에 센다. 모양은 '각주'('미주') 스타일을 따르고, 그 스타일이 없으면 있는 각주(미주), 그것도 없으면
/// 품은 문단(`host`, 글자 `offset`)을 따른다. 번호 모양은 구역 정의의 것이다.
fn blank(core: &DocumentCore, kind: NoteKind, s: usize, host: &Paragraph, offset: usize) -> Control {
    let doc = core.document();
    let shape = kind.shape(&doc.sections[s]);
    let (name, english) = kind.style();
    // 없는 모양을 가리키는 스타일도 있다. 그 번호를 쓰면 저장이 막힌다.
    let (shapes, letters) = (doc.doc_info.para_shapes.len(), doc.doc_info.char_shapes.len());
    let usable = |x: &Style| {
        (x.local_name == name || x.english_name.eq_ignore_ascii_case(english))
            && usize::from(x.para_shape_id) < shapes
            && usize::from(x.char_shape_id) < letters
    };
    let near = sample(core, kind, s);
    let styled = doc.doc_info.styles.iter().take(256).position(usable).map(|i| {
        let x = &doc.doc_info.styles[i];
        (x.para_shape_id, i as u8, u32::from(x.char_shape_id))
    });
    let (para_shape_id, style_id, char_shape_id) = styled.unwrap_or_else(|| match near.as_ref().and_then(|n| n.paragraphs.first()) {
        Some(p) => (p.para_shape_id, p.style_id, p.char_shapes.first().map_or(0, |c| c.char_shape_id)),
        None => (host.para_shape_id, host.style_id, host.char_shape_id_at(offset).unwrap_or(0)),
    });
    let format = FootnoteShape::number_format_attr_code(shape.number_format);
    let number = AutoNumber {
        number_type: kind.number_type(),
        format: format as u8,
        superscript: shape.number_code_superscript,
        user_symbol: shape.user_char,
        prefix_char: shape.prefix_char,
        suffix_char: suffix(shape),
        ..AutoNumber::default()
    };
    // 번호의 자리표와, 번호와 글을 띄우는 빈칸(한/글이 넣는 각주와 같다). 줄은 곧 다시 잰다.
    let first = Paragraph {
        text: "  ".to_string(),
        char_count: 2 + SLOT,
        char_count_msb: true,
        control_mask: 1 << 0x12,
        char_offsets: vec![0, SLOT],
        para_shape_id,
        style_id,
        char_shapes: vec![CharShapeRef { start_pos: 0, char_shape_id }],
        controls: vec![Control::AutoNumber(number)],
        line_segs: vec![LineSeg { tag: LineSeg::TAG_SINGLE_SEGMENT_LINE, ..LineSeg::default() }],
        has_para_text: true,
        ..Paragraph::default()
    };
    // 같은 번호 모양의 이웃이 있으면 그것이 적은 대로 적는다.
    let alike = near.filter(|n| n.number_shape == format);
    kind.control(Footnote {
        number: 0,
        paragraphs: vec![first],
        before_decoration_letter: alike.as_ref().map_or(shape.prefix_char as u16, |n| n.before_decoration_letter),
        after_decoration_letter: alike.as_ref().map_or(suffix(shape) as u16, |n| n.after_decoration_letter),
        number_shape: format,
        instance_id: next_id(core),
        list_header_property: alike.as_ref().map_or(0, |n| n.list_header_property),
        decoration_is_user_char: alike.is_some_and(|n| n.decoration_is_user_char),
    })
}

/// 새 각주(미주)가 문단 `p`의 `pos`에 설 (컨트롤 순번, 글 흐름의 칸). `after`가 없으면 그 자리에 놓인 첫 개체 앞이다(친 글이 들어가는 곳과 같다).
pub(super) fn slot_for(p: &Paragraph, pos: &TextPos, after: Option<u32>) -> Result<(usize, u32), EngineError> {
    let (at, offset) = (positions_of(p), pos.offset as usize);
    let len = p.text.chars().count();
    let here = |i: &usize| at[*i].min(len) == offset;
    if let Some(k) = after.map(|k| k as usize) {
        let note = at.get(k).is_some() && here(&k) && sided(pos, &p.controls[k]);
        return if note { Ok((k + 1, slot_of(p, k) + SLOT)) } else { Err(EngineError::bad_position()) };
    }
    if let Some(i) = (0..at.len()).find(|i| here(i) && edit::is_split_movable(&p.controls[*i])) {
        return Ok((i, slot_of(p, i)));
    }
    let i = at.iter().take_while(|x| **x <= offset).count();
    let raw = match p.char_offsets.get(offset) {
        Some(next) => *next,
        None => text_end(p, &at) + (0..i).filter(here).count() as u32 * SLOT,
    };
    Ok((i, raw))
}

/// 품은 문단의 줄을 다시 잰다(글은 그대로).
pub(super) fn reflow(core: &mut DocumentCore, at: &TextPos) -> Result<(), EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    if at.cell.is_empty() { core.delete_text_native(s, p, 0, 0) } else { core.delete_text_in_cell_by_path(s, p, &zone_edit::path_of(at), 0, 0) }
        .map(drop)
        .map_err(failed("각주: 줄 다시 재기"))
}

/// 각주(미주)의 첫 문단에서 글이 시작하는 자리.
fn head(core: &DocumentCore, at: &TextPos, control: u32) -> TextPos {
    let mut pos = TextPos { offset: 0, ..at.clone() };
    pos.cell.push(CellStep { control, cell: 0, para: 0 });
    TextPos { offset: zone::floor(core, &pos), ..pos }
}

/// 자리의 종류 `zone`이 그 종류의 글 안인가.
fn is_inside(kind: NoteKind, zone: Zone) -> bool {
    match kind {
        NoteKind::Foot => zone.is_footnote(),
        NoteKind::End => zone == Zone::Endnote,
    }
}

/// 명령이 가리키는 각주(미주): (품은 문단의 글 자리, 컨트롤 순번). 본문이나 표 칸에 달린 그것이 아니면 `BAD_POSITION`.
fn pointed(core: &DocumentCore, kind: NoteKind, at: &TextPos, control: Option<u32>) -> Result<(TextPos, u32), EngineError> {
    let bad = EngineError::bad_position;
    let mut on = at.clone();
    let i = if zone::zone_of(core, at).is_ok_and(|z| is_inside(kind, z)) {
        let i = on.cell.pop().ok_or_else(bad)?.control;
        on.offset = place_of(core, &on, i).ok_or_else(bad)?;
        i
    } else {
        control.ok_or_else(bad)?
    };
    let right = notes_at(core, &on).contains(&i) && control_at(core, &on, i).and_then(kind_of) == Some(kind);
    if right { Ok((on, i)) } else { Err(bad()) }
}

fn control_at<'a>(core: &'a DocumentCore, on: &TextPos, i: u32) -> Option<&'a Control> {
    host(core, on)?.controls.get(i as usize)
}

// ---- 명령 ----

/// 고른 글을 지우며 시작하는 요청(`cmds`)이 번호의 어느 쪽에서부터 골랐는가: 지운 자리에 바로 넣는 것이 말한다. 글만 지울 때도 화면은 빈
/// 넣기를 붙인다. 번호 앞이면 `Some(None)`, 뒤면 그 번호, 말하지 않으면 `None`이다.
pub(crate) fn chosen_side(cmds: &[EditCmd]) -> Option<Option<u32>> {
    let [EditCmd::DeleteRange { from, .. }, next, ..] = cmds else { return None };
    match next {
        EditCmd::InsertText { at, .. } | EditCmd::SplitParagraph { at } if at == from => Some(None),
        EditCmd::InsertTextAfter { at, control, .. } if at == from => Some(Some(*control)),
        EditCmd::PasteRich { at, after, .. } if at == from => Some(*after),
        _ => None,
    }
}

/// 되돌린 뒤 커서(`caret`)가 번호 뒤에 서야 하는가: 묶음의 첫 명령(`cmd`)을 부를 때 커서가 섰던 자리의 `Caret.after`. `chosen`은 `Group::chosen`.
pub(crate) fn after_before(core: &DocumentCore, cmd: &EditCmd, chosen: Option<Option<u32>>, caret: &TextPos) -> Option<u32> {
    let after = match (order(cmd), cmd) {
        (Some((_, Order::Make { after, .. })), _) => after,
        (Some((_, Order::Drop { control, .. })), _) => control,
        (None, EditCmd::InsertTextAfter { control, .. }) => Some(*control),
        (None, EditCmd::DeleteRange { from, .. }) => chosen.unwrap_or_else(|| notes_at(core, from).pop()),
        _ => None,
    };
    after.filter(|k| notes_at(core, caret).contains(k))
}

/// 명령을 한 뒤 본문이나 칸의 커서(`caret`)의 `Caret.after`: 지운 번호 앞에 다른 번호가 같은 자리에 남았으면 그 뒤다.
pub(crate) fn after_done(core: &DocumentCore, cmd: &EditCmd, caret: &TextPos) -> Option<u32> {
    let (_, Order::Drop { at, control }) = order(cmd)? else { return None };
    let gone = at.cell.get(caret.cell.len()).map(|s| s.control).or(control)?;
    notes_at(core, caret).into_iter().rfind(|i| *i < gone)
}

/// 명령을 실행한다. 다시 하기도 이것을 부른다. 실패하면 사본으로 되돌리고 그 오류로 답한다.
pub(crate) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Applied, EngineError> {
    let (kind, order) = order(cmd).ok_or_else(EngineError::bad_position)?;
    let at = edit::start_pos(cmd);
    let (s, p) = (at.section, at.para);
    let reach = reach(core, kind, s);
    let (caret, undo) = with_snapshot_of(core, journal, &reach, |core, journal| {
        edit::touch(core, journal, s)?;
        // 컨트롤 순번이 밀리므로 그 문단이 품은 칸 목록 지도를 버린다. 통째로 열린 문단이라 저장은 이 지도를 읽지 않는다.
        journal.forget_cell_lists(s, p);
        // (커서, 달린 자리)
        let (caret, at) = match order {
            Order::Make { at, after } => {
                let host = host_mut(core, at)?.clone();
                let (i, raw) = slot_for(&host, at, after)?;
                let note = blank(core, kind, s as usize, &host, at.offset as usize);
                let live = host_mut(core, at)?;
                open_slot(live, i, raw, note);
                live.control_mask |= HAS_NOTE;
                let caret = head(core, at, i as u32);
                zone_edit::insert(core, &caret, "")?;
                (caret, at.clone())
            }
            Order::Drop { at, control } => {
                let (body, i) = pointed(core, kind, at, control)?;
                let live = host_mut(core, &body)?;
                close_slot(live, i as usize);
                if !live.controls.iter().any(|c| kind_of(c).is_some()) {
                    live.control_mask &= !HAS_NOTE;
                }
                (body.clone(), body)
            }
        };
        reflow(core, &at)?;
        renumber(core, journal, kind, &reach)?;
        Ok(caret)
    })?;
    Ok(Applied { forward: cmd.clone(), undo, caret })
}

/// 본문이나 표 칸의 `at`에 달린 각주나 미주 `control`의 번호 바로 뒤에 글을 넣는다(조합도 이것을 부른다). rhwp의 넣기는 그 자리의 첫 개체 앞에 넣으므로,
/// 넣는 동안만 그것까지의 개체를 자리만 차지하는 컨트롤로 바꿔 둔다. 뜻대로 되지 않으면 문단을 되살리고 오류로 답한다.
/// 번호 뒤의 글을 덮어쓰는 중이면(`seam`) 지운 글이 있던 자리에 둔다: 같은 자리에 모인 누름틀의 안팎까지 그것이 안다.
pub(crate) fn put_after(core: &mut DocumentCore, at: &TextPos, control: u32, text: &str, seam: Option<&Seam>) -> Result<(), EngineError> {
    if text.is_empty() || slot::resumed(core, at, text, seam)? {
        return Ok(());
    }
    let (s, p, o) = (at.section as usize, at.para as usize, at.offset as usize);
    let para = host_mut(core, at)?;
    let saved = para.clone();
    let len = para.text.chars().count();
    let here: Vec<usize> = positions_of(para).into_iter().take(control as usize + 1).enumerate().filter(|x| x.1.min(len) == o).map(|x| x.0).collect();
    let mut hidden = Vec::new();
    for &i in here.iter().filter(|i| edit::is_split_movable(&saved.controls[**i])) {
        hidden.push((i, std::mem::replace(&mut para.controls[i], Control::Bookmark(Bookmark::default()))));
    }
    // 글 끝에서는 뒤에 늘어선 컨트롤 수만큼 더한 자리가 그것들의 뒤다. 글이 없으면 rhwp가 스스로 그 뒤에 넣는다.
    let to = if o == len && len > 0 { len + here.len() } else { o };
    // 줄은 끝에 다시 잰다.
    let put = far_ends::once(core, at, text, |core| {
        if at.cell.is_empty() { core.insert_text_native(s, p, to, text) } else { core.insert_text_in_cell_by_path(s, p, &zone_edit::path_of(at), to, text) }
            .map(drop)
            .map_err(failed("각주 번호 뒤 넣기"))
    });
    let para = host_mut(core, at)?;
    hidden.into_iter().for_each(|(i, c)| para.controls[i] = c);
    let n = text.chars().count();
    let right = put.is_ok()
        && para.controls.len() == saved.controls.len()
        && positions_of(para).get(control as usize) == Some(&o)
        && para.text.chars().skip(o).take(n).eq(text.chars())
        && para.text.chars().count() == len + n;
    if right {
        return reflow(core, at);
    }
    *para = saved;
    core.refresh_section_native(s).map_err(failed("각주 번호 뒤 넣기: 되살리기"))?;
    put.and_then(|_| Err(EngineError::edit_failed("각주 번호 뒤 넣기: 자리가 맞지 않음")))
}

/// `InsertTextAfter`의 자리가 맞는가: 본문이나 표 칸이고 그 자리에 달린 각주나 미주여야 한다.
pub(crate) fn check_after(core: &DocumentCore, at: &TextPos, control: u32) -> Result<(), EngineError> {
    if notes_at(core, at).contains(&control) { Ok(()) } else { Err(EngineError::bad_position()) }
}

/// 문서에 맞는 명령인가(`edit::validate`가 자리의 종류를 본 뒤).
pub(crate) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    match order(cmd) {
        Some((kind, Order::Make { at, after })) => {
            // 없는 자리가 아니라 달지 않는 자리면(안쪽 표의 칸 따위) 그렇게 답한다.
            zone::zone_of(core, at)?;
            let p = host(core, at).filter(|_| takes(core, kind, at)).ok_or_else(EngineError::zone_unsupported)?;
            if at.offset as usize > p.text.chars().count() {
                return Err(EngineError::bad_position());
            }
            slot_for(p, at, after).map(drop)
        }
        Some((kind, Order::Drop { at, control })) => pointed(core, kind, at, control).map(drop),
        None => Ok(()),
    }
}

/// `pos`의 문단에 그 종류를 달 수 있는가: 각주는 `zone::holds_notes`, 미주는 미주의 글을 고칠 수 있는 문서의 본문.
fn takes(core: &DocumentCore, kind: NoteKind, pos: &TextPos) -> bool {
    match kind {
        NoteKind::Foot => zone::holds_notes(core, pos),
        NoteKind::End => zone::zone_of(core, pos) == Ok(Zone::Body) && zone::opens_endnotes(core.document()),
    }
}

impl DocEngine {
    /// 이 자리에 각주를 넣을(각주 안이면 그 각주를 지울) 수 없는 까닭. 할 수 있으면 `None`.
    pub(crate) fn no_note(&self, base: Option<&PreserveBase>, pos: &TextPos) -> Option<NoNote> {
        Some(match self.barred(NoteKind::Foot, base, pos)? {
            NoEndnote::Place | NoEndnote::Layout => NoNote::Place,
            NoEndnote::Locked => NoNote::Locked,
            NoEndnote::Numbers => NoNote::Numbers,
        })
    }

    /// `no_note`와 같은 물음을 미주에. 미주 안이면 그 안의 그림까지 본다.
    pub(crate) fn no_endnote(&self, base: Option<&PreserveBase>, pos: &TextPos) -> Option<NoEndnote> {
        self.barred(NoteKind::End, base, pos).or_else(|| {
            // 안에 선 미주를 지우면 잠긴 그림의 번호가 당겨지는가(`change_note`가 거절한다).
            let (on, i) = pointed(&self.core, NoteKind::End, pos, None).ok()?;
            self.check_gone(base?, control_at(&self.core, &on, i)?).is_err().then_some(NoEndnote::Locked)
        })
    }

    fn barred(&self, kind: NoteKind, base: Option<&PreserveBase>, pos: &TextPos) -> Option<NoEndnote> {
        let zone = zone::zone_of(&self.core, pos);
        if !takes(&self.core, kind, pos) && !zone.as_ref().is_ok_and(|z| is_inside(kind, *z)) {
            return Some(if kind == NoteKind::End && zone == Ok(Zone::Body) { NoEndnote::Layout } else { NoEndnote::Place });
        }
        let Some(base) = base.filter(|b| self.whole_open(b, pos.section, pos.para)) else { return Some(NoEndnote::Locked) };
        let counts = reach(&self.core, kind, pos.section).into_iter().all(|s| base.notes_open(s, kind));
        (!counts).then_some(NoEndnote::Numbers)
    }

    /// 각주·미주 넣기·지우기 하나(`apply`가 혼자 온 것을 넘긴다). 할 수 있는지 → 실행 → 조판 → 번호가 맞는지 → 기록. 어디서든 막히면
    /// 문서·기록·수정 번호가 그대로다.
    pub(super) fn change_note(&mut self, cmd: &EditCmd, base: &PreserveBase, now_ms: u64) -> Result<EditResult, EngineError> {
        let (kind, order) = order(cmd).ok_or_else(EngineError::bad_position)?;
        let start = edit::start_pos(cmd);
        let (s, p) = (start.section, start.para);
        match self.barred(kind, Some(base), &start) {
            None => {}
            Some(NoEndnote::Place | NoEndnote::Layout) => return Err(EngineError::zone_unsupported()),
            Some(NoEndnote::Locked) => return Err(EngineError::part_locked(s, self.orig_para(s, p).ok().flatten().unwrap_or(p))),
            Some(NoEndnote::Numbers) => return Err(EngineError::not_editable()),
        }
        if let Order::Drop { at, control } = order {
            let (on, i) = pointed(&self.core, kind, at, control)?;
            self.check_gone(base, control_at(&self.core, &on, i).ok_or_else(EngineError::bad_position)?)?;
        }
        self.injected_failure(0)?;
        let reach = reach(&self.core, kind, s);
        let before = Before::of(&self.core, self.journal.snapshot(&reach), [cmd]);
        self.begin_batch()?;
        self.journal.watch = before.watch(&self.core, [cmd]);
        self.journal.watch.lose();
        let done = exec(&mut self.core, &mut self.journal, cmd);
        if let Err(e) = self.end_batch() {
            eprintln!("빛글: 배치 끝내기 실패: {}", e.detail);
        }
        let done = done?;
        if !settled(&self.core, kind, &reach) {
            self.take_back(std::slice::from_ref(&done), &before);
            return Err(EngineError::not_editable());
        }
        if self.renumbered_short_table(base) {
            if let Err(e) = self.side_effect_check(base) {
                self.take_back(std::slice::from_ref(&done), &before);
                return Err(e);
            }
        }
        #[cfg(feature = "testkit")]
        {
            self.last_applied = vec![done.view()];
        }
        let caret = done.caret.clone();
        let after = after_done(&self.core, cmd, &caret);
        let journal = self.journal.snapshot(&reach);
        self.history.record(&mut self.core, Group { items: vec![done], before, after: journal, caret_before: start, last_ms: now_ms, held: false, next: None, chosen: None, carry: None, starts: Vec::new() });
        self.after_change();
        self.pictures.retain(self.history.picture_names());
        Ok(self.edit_result_at(caret, after))
    }

    /// 지울 각주(미주) 안에 그림이 있으면 뒤 그림 묶음의 번호가 당겨진다(hwp). 그 번호를 쓰는 잠긴 문단이 있으면 `PART_LOCKED`.
    fn check_gone(&self, base: &PreserveBase, note: &Control) -> Result<(), EngineError> {
        #[cfg(feature = "testkit")]
        if self.skip_locks {
            return Ok(());
        }
        self.check_dropped(base, note)
    }
}
