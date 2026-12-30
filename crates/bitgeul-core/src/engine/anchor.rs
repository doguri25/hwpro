//! 링크를 걸고 떼며(`EditCmd::SetLink`) 책갈피를 달고 지운다(`AddBookmark`·`DropBookmark`). hwp와 hwpx의 본문과 표 칸, 머리말·꼬리말, 각주, 글상자가 받는다
//! (미주는 아니다).
//!
//! - 링크는 글의 한 범위에 걸린 필드다. 표지 한 쌍을 끼우는 일이 메모와 같아 그 길로 끼운 뒤 필드를 링크로 바꾼다(`memo_make::hang`). rhwp의
//!   링크 명령은 표나 각주가 든 문단을 받지 않고, 원래 꾸밈을 저장본에 rhwp만 아는 자리에 적으므로 쓰지 않는다.
//! - 새 링크의 글에는 파란 글자와 밑줄을 준다. 뗄 때는 그 꾸밈이 남아 있는 글만 옆 글의 색과 밑줄로 돌린다. 주소만 바꿀 때는 꾸밈을 두고 본다.
//! - 책갈피는 글 자리에 놓는 표지 하나다. 필드의 가장자리면 그 밖에 놓고(`gap::room`), 누름틀의 안에는 놓지 않는다: 표지를 품은 누름틀은 채울
//!   곳으로 보지 않는다. 여러 글자를 묶은 책갈피(한컴에서 고른 글에 단 것)는 목록에 나오고 지울 수도 있지만 새로 만들지는 않는다.
//! - 표지는 너비가 없어 줄은 그대로다. 그런데도 글자가 움직이면 하지 않는다([`Care`]).
//! - 되돌리기는 명령 전 문서 사본(`Undo::Snapshot`)이다.

use rhwp::model::control::{Bookmark, Control, Field, FieldType};
use rhwp::model::hyperlink::{bookmark_command, destination_command};
use rhwp::model::paragraph::{FieldRange, Paragraph};
use rhwp::model::style::{CharShape, CharShapeMods, UnderlineType};
use rhwp::parser::tags;
use rhwp::DocumentCore;

use super::caret::{address, has_text_at};
use super::edit::{self, positions_of, rhwp_err, Applied};
use super::journal::EditJournal;
use super::memo::{each_control, is_memo};
use super::memo_make::{closed, crossed_by, fresh, hang, highest, host, lost, restore, same_para, ties, wrap_shorter, Near};
use super::note_make::host_mut;
use super::page_break::with_snapshot_of;
use super::zone_make::keeps_lines;
use super::{brush, deco, gap, lift, zone, DocEngine, EngineError};
use crate::link::{is_hidden, openable};
use crate::preserve::PreserveBase;
use crate::protocol::{BookmarkItem, DocBookmarks, DocFormat, EditCmd, ErrorCode, TextPos, BOOKMARK_NAME_MAX};

/// 한컴 저장본의 링크가 모두 쓰는 `fieldid`(`%hlk`).
const LINK_ID: u32 = 627_272_811;
/// 링크 글자의 파랑(`0x00BBGGRR`).
const BLUE: u32 = 0x00FF_0000;
/// 한 번에 주는 책갈피 수. 넘으면 `total`이 더 크다.
const LIST_MAX: usize = 1_000;

fn bad(why: &str) -> EngineError {
    EngineError::new(ErrorCode::BadArgs, why)
}

/// 링크나 책갈피 명령인가.
pub(super) fn is_anchor(cmd: &EditCmd) -> bool {
    matches!(cmd, EditCmd::SetLink { .. } | EditCmd::AddBookmark { .. } | EditCmd::DropBookmark { .. })
}

/// 책갈피로 가는 주소면 그 이름.
fn named(address: &str) -> Option<&str> {
    address.strip_prefix('#')
}

/// 책갈피의 이름으로 쓸 수 있는가: 앞뒤에 빈칸이 없는 1~`BOOKMARK_NAME_MAX`자이고, 저장본에 남지 않거나 보이지 않는 글자가 없다.
pub(crate) fn name_ok(name: &str) -> bool {
    let odd = |c: char| c.is_control() || lost(c) || is_hidden(c);
    !name.is_empty() && name.trim() == name && name.chars().count() <= BOOKMARK_NAME_MAX && !name.chars().any(odd)
}

/// 주소를 문서에 적는 꼴(필드의 명령). 걸지 않는 주소면 `None`.
fn command(address: &str) -> Option<String> {
    match named(address) {
        Some(name) => bookmark_command(name).ok().filter(|_| name_ok(name)),
        None => openable(address).and_then(|_| destination_command(address).ok()).filter(|_| !address.contains(char::is_whitespace)),
    }
}

/// 문서를 보지 않는 검사.
pub(super) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    match cmd {
        EditCmd::SetLink { start, end, address } => {
            if !same_para(start, end) || start.offset > end.offset {
                return Err(bad("링크는 한 문단 안의 글에 건다"));
            }
            if address.as_ref().is_some_and(|a| command(a).is_none()) {
                return Err(bad("걸 수 없는 주소"));
            }
            Ok(())
        }
        EditCmd::AddBookmark { name, .. } if !name_ok(name) => Err(bad("책갈피로 쓸 수 없는 이름")),
        _ => Ok(()),
    }
}

/// 링크와 책갈피를 다는 글 자리인가: 미주만 빼고 커서가 서는 모든 곳. 미주의 글은 문서 끝에 모여 따로 놓이므로 그 표지까지 견주지 못한다.
fn holds(core: &DocumentCore, pos: &TextPos) -> bool {
    zone::zone_of(core, pos).is_ok_and(|z| z != zone::Zone::Endnote)
}

/// 문서에 맞는 명령인가(`edit::validate`가 자리의 종류를 본 뒤).
pub(super) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    let (at, last) = match cmd {
        EditCmd::SetLink { start, end, .. } => (start, end.offset),
        EditCmd::AddBookmark { at, .. } | EditCmd::DropBookmark { at, .. } => (at, at.offset),
        _ => return Err(EngineError::bad_position()),
    };
    if !holds(core, at) {
        zone::zone_of(core, at)?;
        return Err(EngineError::zone_unsupported());
    }
    let p = host(core, at).filter(|p| last as usize <= p.text.chars().count()).ok_or_else(EngineError::bad_position)?;
    if at.offset < zone::floor(core, at) {
        return Err(EngineError::bad_position());
    }
    match cmd {
        EditCmd::SetLink { address: Some(a), .. } if named(a).is_some_and(|name| !exists(core, name)) => Err(bad("문서에 없는 책갈피")),
        EditCmd::AddBookmark { name, .. } if exists(core, name) => Err(bad("이미 있는 책갈피의 이름")),
        EditCmd::DropBookmark { name, .. } => bookmark_at(p, at.offset, name).map(drop).ok_or_else(EngineError::bad_position),
        _ => Ok(()),
    }
}

// ---- 링크 ----

/// 한 문단 안에서 끝나는, 글이 있는 링크들.
fn links(p: &Paragraph) -> impl Iterator<Item = (&FieldRange, &Field)> {
    p.field_ranges.iter().filter_map(|r| match p.controls.get(r.control_idx)? {
        Control::Field(f) if f.field_type == FieldType::Hyperlink && r.start_char_idx < r.end_char_idx => Some((r, f)),
        _ => None,
    })
}

/// 글자 `[start, end)`에 닿은 링크들(컨트롤 순번). 커서면 그 자리의 링크 하나이고, 두 링크 사이면 뒤의 것이다.
fn touched(p: &Paragraph, start: u32, end: u32) -> Vec<usize> {
    let (a, b) = (start as usize, end as usize);
    if a < b {
        return links(p).filter(|(r, _)| r.start_char_idx < b && a < r.end_char_idx).map(|(r, _)| r.control_idx).collect();
    }
    let on = || links(p).filter(|(r, _)| r.start_char_idx <= a && a <= r.end_char_idx);
    on().find(|(r, _)| a < r.end_char_idx).or_else(|| on().next()).map(|(r, _)| r.control_idx).into_iter().collect()
}

/// 글자 `[start, end)`에 닿은 링크가 하나뿐이면 그 주소.
pub(super) fn link_here(p: &Paragraph, start: u32, end: u32) -> Option<String> {
    let [c] = touched(p, start, end)[..] else { return None };
    links(p).find(|(r, _)| r.control_idx == c).map(|(_, f)| address(f)).filter(|a| !a.is_empty())
}

/// `SetLink`가 지금 문서에서 할 일.
#[derive(Debug, PartialEq)]
enum Task {
    Nothing,
    /// 이 링크의 주소만 바꾼다.
    Readdress(usize),
    /// 이 링크들을 떼고 새로 건다.
    Tie(Vec<usize>),
    /// 이 링크들을 뗀다.
    Untie(Vec<usize>),
    /// 반만 걸친 링크가 있다.
    Half,
    /// 걸 글이 없다.
    Empty,
}

fn task(p: &Paragraph, start: u32, end: u32, to: Option<&str>) -> Task {
    let found = touched(p, start, end);
    let Some(to) = to else { return if found.is_empty() { Task::Nothing } else { Task::Untie(found) } };
    let (a, b) = (start as usize, end as usize);
    let of = |c: usize| links(p).find(|(r, _)| r.control_idx == c);
    if let Some((r, f)) = found.first().and_then(|&c| of(c)).filter(|(r, _)| found.len() == 1 && r.start_char_idx <= a && b <= r.end_char_idx) {
        return if address(f) == to { Task::Nothing } else { Task::Readdress(r.control_idx) };
    }
    if a == b {
        return Task::Empty;
    }
    let inside = |c: &usize| of(*c).is_some_and(|(r, _)| a <= r.start_char_idx && r.end_char_idx <= b);
    if found.iter().all(inside) { Task::Tie(found) } else { Task::Half }
}

/// 새 링크의 필드. hwpx만 `fieldid`를 적는다.
fn link_field(command: String, field_id: u32, hwpx: bool) -> Field {
    Field {
        field_type: FieldType::Hyperlink,
        ctrl_id: tags::FIELD_HYPERLINK,
        command,
        field_id,
        instance_id: hwpx.then_some(LINK_ID),
        ..Field::default()
    }
}

/// 링크답게 꾸민 글자인가.
fn is_dressed(s: &CharShape) -> bool {
    s.text_color == BLUE && s.underline_type == UnderlineType::Bottom
}

/// 링크 `[start, end)`의 바로 앞 글자, 없으면 바로 뒤 글자의 모양 번호. 그것도 링크의 글이면 그다음을 본다.
fn beside(core: &DocumentCore, p: &Paragraph, start: u32, end: u32) -> Option<CharShape> {
    let len = p.char_offsets.len() as u32;
    let linked = |i: u32| links(p).any(|(r, _)| (r.start_char_idx..r.end_char_idx).contains(&(i as usize)));
    let one = |i: u32| brush::runs(p, i, i + 1).first().and_then(|r| core.document().doc_info.char_shapes.get(r.2 as usize)).cloned();
    let before = (0..start).rev().find(|&i| !linked(i));
    before.or_else(|| (end..len).find(|&i| !linked(i))).and_then(one)
}

/// 링크 `c`를 떼고 꾸밈을 옆 글의 것으로 돌린다. 표지의 자리를 모르면 거절한다.
fn untie(core: &mut DocumentCore, at: &TextPos, c: usize) -> Result<(), EngineError> {
    let p = host(core, at).ok_or_else(EngineError::bad_position)?;
    let r = p.field_ranges.iter().find(|r| r.control_idx == c).ok_or_else(EngineError::bad_position)?;
    let (start, end) = (r.start_char_idx as u32, r.end_char_idx as u32);
    let near = beside(core, p, start, end);
    let near = near.as_ref();
    let plain = CharShapeMods {
        text_color: Some(near.map_or(0, |s| s.text_color)),
        underline_type: Some(near.map_or(UnderlineType::None, |s| s.underline_type)),
        underline_color: Some(near.map_or(0, |s| s.underline_color)),
        underline_shape: near.map(|s| s.underline_shape),
        ..CharShapeMods::default()
    };
    lift::field(host_mut(core, at)?, c).ok_or_else(|| EngineError::edit_failed("링크 떼기: 표지의 자리를 모름"))?;
    deco::restyle(core, at, (start, end), |s| is_dressed(s).then(|| plain.clone()))
}

/// `SetLink`를 실행한다.
fn set_link(core: &mut DocumentCore, journal: &mut EditJournal, start: &TextPos, end: &TextPos, to: Option<&str>) -> Result<(), EngineError> {
    let p = host(core, start).ok_or_else(EngineError::bad_position)?;
    let todo = task(p, start.offset, end.offset, to);
    let command = || to.and_then(command).ok_or_else(|| bad("걸 수 없는 주소"));
    match todo {
        Task::Nothing => {}
        Task::Empty => return Err(bad("링크를 걸 글이 없음")),
        Task::Half => return Err(EngineError::not_editable()),
        Task::Readdress(c) => {
            let command = command()?;
            if let Control::Field(f) = &mut host_mut(core, start)?.controls[c] {
                *f = Field { properties: f.properties, extra_properties: f.extra_properties, instance_id: f.instance_id, ..link_field(command, f.field_id, false) };
            }
        }
        Task::Untie(mut old) => {
            old.sort_unstable();
            // 뒤의 것부터 떼야 앞의 순번이 그대로다.
            old.iter().rev().try_for_each(|&c| untie(core, start, c))?;
        }
        Task::Tie(mut old) => {
            let command = command()?;
            old.sort_unstable();
            old.iter().rev().try_for_each(|&c| untie(core, start, c))?;
            let blue = CharShapeMods {
                text_color: Some(BLUE),
                underline_type: Some(UnderlineType::Bottom),
                underline_color: Some(BLUE),
                underline_shape: Some(0),
                ..CharShapeMods::default()
            };
            deco::restyle(core, start, (start.offset, end.offset), |_| Some(blue.clone()))?;
            let (received, hwpx) = (highest(core, journal), journal.hwpx);
            // rhwp는 이미 달린 메모와 겹치게 메모를 끼우지 않는다. 링크는 겹쳐도 되므로 그동안 그 메모들을 메모가 아닌 필드로 둔다.
            let mut memos = masked(host_mut(core, start)?);
            hang(core, journal, start, end, ["", "링크"], |p, id| {
                let at = p.controls.iter().position(|c| matches!(c, Control::Field(f) if f.field_id == id && is_memo(f)))?;
                let at = wrap_shorter(p, at)?;
                p.controls[at] = Control::Field(link_field(command, fresh(id, received.field)?, hwpx));
                for (c, kind, command) in memos.drain(..) {
                    let Some(Control::Field(f)) = p.controls.get_mut(c + usize::from(c >= at)) else { return None };
                    (f.field_type, f.command) = (kind, command);
                }
                closed(p, at, if hwpx { LINK_ID } else { 0 })
            })?;
        }
    }
    Ok(())
}

/// 문단의 메모들을 이름 없는 책갈피 필드로 바꾸고, 있던 값(컨트롤 순번, 종류, 명령)을 준다.
fn masked(p: &mut Paragraph) -> Vec<(usize, FieldType, String)> {
    let memos = p.controls.iter_mut().enumerate().filter_map(|(c, x)| match x {
        Control::Field(f) if is_memo(f) => Some((c, std::mem::replace(&mut f.field_type, FieldType::Bookmark), std::mem::take(&mut f.command))),
        _ => None,
    });
    memos.collect()
}

// ---- 책갈피 ----

/// 컨트롤이 책갈피면 그 이름. 이름 없는 것은 빈 글이다.
fn bookmark(c: &Control) -> Option<&str> {
    match c {
        Control::Bookmark(b) => Some(&b.name),
        Control::Field(f) if f.field_type == FieldType::Bookmark => Some(f.ctrl_data_name.as_deref().unwrap_or("")),
        _ => None,
    }
}

/// 컨트롤 `c`가 놓인 글 자리.
fn spot(p: &Paragraph, c: usize) -> u32 {
    p.field_ranges.iter().find(|r| r.control_idx == c).map_or_else(|| positions_of(p)[c], |r| r.start_char_idx) as u32
}

/// 글 자리 `offset`의 책갈피 `name`(컨트롤 순번).
fn bookmark_at(p: &Paragraph, offset: u32, name: &str) -> Option<usize> {
    (0..p.controls.len()).find(|&c| bookmark(&p.controls[c]) == Some(name) && spot(p, c) == offset)
}

/// 문서에 그 이름의 책갈피가 있는가(머리말이나 글상자의 것까지).
fn exists(core: &DocumentCore, name: &str) -> bool {
    let mut found = false;
    each_control(core, &mut |p, c, _| found |= bookmark(&p.controls[c]) == Some(name));
    found
}

/// 책갈피의 이름을 적는 hwp 레코드(ParameterSet `0x021B`의 글 항목 `0x4000`). rhwp가 새로 만들 때와 같다.
fn name_record(name: &str) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    [0x021B, 1, 0, 0x4000, 1, units.len() as u16].iter().chain(&units).flat_map(|v| v.to_le_bytes()).collect()
}

/// 책갈피를 끼운다. 놓을 자리를 모르면 `None`이고 문단은 그대로다.
pub(super) fn put(p: &mut Paragraph, at: usize, name: &str) -> Option<()> {
    let room = gap::room(p, at)?;
    let was = p.clone();
    let push = |x: &mut u32| *x += 8 * u32::from(*x >= room.raw);
    // 칠한 글의 끝은 새 표지 앞에 남는다. 글이 지워져 빈 것이면 시작과 함께 밀린다.
    let push_end = |x: &mut u32, empty: bool| *x += 8 * u32::from(*x > room.raw || empty);
    // 문단 처음의 구간은 처음에 둔다.
    let push_shape = |x: &mut u32| *x += 8 * u32::from(*x >= room.raw && *x > 0);
    p.char_offsets.iter_mut().for_each(push);
    p.char_shapes.iter_mut().for_each(|r| push_shape(&mut r.start_pos));
    p.range_tags.iter_mut().for_each(|t| {
        let empty = t.start == t.end && t.start == room.raw;
        push(&mut t.start);
        push_end(&mut t.end, empty);
    });
    let mut begun = None;
    for m in &mut p.markpen_marks {
        let (open, was) = (m.color.is_some(), m.utf16_pos);
        let empty = was == Some(room.raw) && begun == was;
        m.utf16_pos.iter_mut().for_each(|x| if open { push(x) } else { push_end(x, empty) });
        begun = was.filter(|_| open);
    }
    p.char_count += 8;
    for r in &mut p.field_ranges {
        r.inner_slot_count += usize::from(room.within.contains(&r.control_idx));
        r.control_idx += usize::from(r.control_idx >= room.control);
    }
    p.ctrl_data_records.resize(p.controls.len(), None);
    p.ctrl_data_records.insert(room.control, Some(name_record(name)));
    p.controls.insert(room.control, Control::Bookmark(Bookmark { name: name.to_string() }));
    restore(p, &was, &[room.raw]);
    Some(())
}

/// 할 일이 없는 명령인가: 같은 주소로 바꾸거나 링크가 없는 글에서 떼는 것. 기록하지 않는다.
pub(super) fn idle(core: &DocumentCore, cmd: &EditCmd) -> bool {
    let EditCmd::SetLink { start, end, address } = cmd else { return false };
    host(core, start).is_some_and(|p| task(p, start.offset, end.offset, address.as_deref()) == Task::Nothing)
}

/// 명령을 실행한다. 다시 하기도 이것을 부른다. 실패하면 사본으로 되돌리고 그 오류로 답한다.
pub(super) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Applied, EngineError> {
    let at = edit::start_pos(cmd);
    let s = at.section as usize;
    let ((), undo) = with_snapshot_of(core, journal, &[at.section], |core, journal| {
        edit::touch(core, journal, at.section)?;
        // 컨트롤 순번이 밀리므로 그 문단이 품은 칸 목록 지도를 버린다(`memo_make::hang`과 같다).
        journal.forget_cell_lists(at.section, at.para);
        match cmd {
            EditCmd::SetLink { start, end, address } => set_link(core, journal, start, end, address.as_deref())?,
            EditCmd::AddBookmark { at, name } => {
                put(host_mut(core, at)?, at.offset as usize, name).ok_or_else(|| EngineError::edit_failed("책갈피 달기: 표지의 자리를 모름"))?;
            }
            EditCmd::DropBookmark { at, name } => {
                let p = host_mut(core, at)?;
                let c = bookmark_at(p, at.offset, name).ok_or_else(EngineError::bad_position)?;
                let done = if matches!(p.controls[c], Control::Bookmark(_)) { lift::single(p, c) } else { lift::field(p, c) };
                done.ok_or_else(|| EngineError::edit_failed("책갈피 지우기: 표지의 자리를 모름"))?;
            }
            _ => return Err(EngineError::bad_position()),
        }
        core.refresh_section_native(s).map_err(rhwp_err("링크와 책갈피: 다시 맞추기"))
    })?;
    let caret = if let EditCmd::SetLink { end, .. } = cmd { end.clone() } else { at };
    Ok(Applied { forward: cmd.clone(), undo, caret })
}

// ---- 하기 전과 뒤에 보는 것 ----

/// 실행한 뒤에 볼 것.
pub(super) enum Care {
    /// 표지를 끼웠다: 글자가 움직였는지 견준다.
    Moves(Near),
    /// 저장해 봐야 하는가(줄이 저장본에 남지 않는 문단).
    Opens(bool),
}

impl DocEngine {
    /// 링크나 책갈피 명령을 할 수 있는지 보고, 한 뒤에 볼 것을 뜬다.
    pub(super) fn before_anchor(&mut self, base: &PreserveBase, cmd: &EditCmd) -> Result<Care, EngineError> {
        if !matches!(self.format, DocFormat::Hwp | DocFormat::Hwpx) {
            return Err(EngineError::not_editable());
        }
        let at = edit::start_pos(cmd);
        let locked = |e: &DocEngine| Err(e.memo_locked(&at));
        if !self.whole_open(base, at.section, at.para) {
            return locked(self);
        }
        let p = host(&self.core, &at).ok_or_else(EngineError::bad_position)?;
        let trial = !keeps_lines(p);
        let known = |c: &usize| p.field_ranges.iter().find(|r| r.control_idx == *c).is_some_and(|r| gap::raw_of(p, r).is_some());
        let (puts, open) = match cmd {
            EditCmd::SetLink { start, end, address } => match task(p, start.offset, end.offset, address.as_deref()) {
                Task::Nothing | Task::Readdress(_) => (false, true),
                Task::Empty => return Err(bad("링크를 걸 글이 없음")),
                Task::Half => return Err(EngineError::not_editable()),
                Task::Untie(old) => (false, old.iter().all(known)),
                Task::Tie(old) => {
                    if self.format == DocFormat::Hwp && crossed_by(p, start.offset, end.offset, |c| !old.contains(&c)) {
                        return Err(EngineError::not_editable());
                    }
                    (true, ties(p) && old.iter().all(known))
                }
            },
            EditCmd::AddBookmark { at, .. } => (true, gap::room(p, at.offset as usize).is_some()),
            EditCmd::DropBookmark { at, name } => {
                let c = bookmark_at(p, at.offset, name).ok_or_else(EngineError::bad_position)?;
                (false, droppable(p, c))
            }
            _ => return Err(EngineError::bad_position()),
        };
        if !open {
            return locked(self);
        }
        // 글자색이 달라져 글 토막이 나뉘면 가로 자리가 반올림만큼 달라진다.
        let ease = matches!(cmd, EditCmd::SetLink { .. });
        Ok(if puts { Care::Moves(self.look_near(&at, ease)) } else { Care::Opens(trial) })
    }

    /// 한 것을 물려야 하는가: 글자가 움직였거나 저장할 수 없다.
    pub(super) fn regrets(&mut self, care: &Care) -> bool {
        match care {
            Care::Moves(was) => self.memo_moves(was),
            Care::Opens(trial) => *trial && self.saved_and_opened(|_, _| ()).is_none(),
        }
    }

    /// 문서의 책갈피를 문서 차례로. 문서를 바꾸지 않는다. 결과의 `doc_id`는 비워 둔다.
    pub fn bookmarks(&mut self) -> Result<DocBookmarks, EngineError> {
        let mut found: Vec<(String, TextPos, bool)> = Vec::new();
        each_control(&self.core, &mut |p, c, here| {
            if let Some(name) = bookmark(&p.controls[c]) {
                found.push((name.to_string(), TextPos { offset: spot(p, c), ..here.clone() }, droppable(p, c)));
            }
        });
        Ok(self.bookmark_list(found))
    }

    /// 찾은 것(이름, 자리, 지울 수 있는 표지인가)들의 쪽을 찾아 목록으로.
    pub(crate) fn bookmark_list(&mut self, mut found: Vec<(String, TextPos, bool)>) -> DocBookmarks {
        let total = found.len() as u32;
        found.truncate(LIST_MAX);
        let base = if self.editability.editable && !found.is_empty() { self.ensure_base().ok() } else { None };
        let whole = |at: &TextPos| base.as_deref().is_some_and(|b| self.whole_open(b, at.section, at.para));
        let mut bookmarks: Vec<BookmarkItem> = found
            .into_iter()
            .map(|(name, at, droppable)| {
                let fixed = !droppable || !holds(&self.core, &at) || !whole(&at);
                BookmarkItem { name, page: None, fixed, at: Some(at).filter(|at| has_text_at(&self.core, at)) }
            })
            .collect();
        if !bookmarks.is_empty() {
            self.ensure_page_index();
            let mut on = None;
            for b in &mut bookmarks {
                b.page = b.at.as_ref().and_then(|at| self.memo_page(at, &mut on));
            }
        }
        DocBookmarks { doc_id: String::new(), revision: self.revision, total, bookmarks }
    }

    /// 책갈피 `name`의 자리. 없거나 커서를 둘 수 없는 자리면 `None`.
    pub fn bookmark_named(&self, name: &str) -> Option<TextPos> {
        let mut found = None;
        each_control(&self.core, &mut |p, c, here| {
            if found.is_none() && bookmark(&p.controls[c]) == Some(name) {
                found = Some(TextPos { offset: spot(p, c), ..here.clone() });
            }
        });
        found.filter(|at| has_text_at(&self.core, at))
    }
}

/// 책갈피 `c`를 뺄 수 있는가(표지의 자리를 아는가).
fn droppable(p: &Paragraph, c: usize) -> bool {
    match &p.controls[c] {
        Control::Bookmark(_) => gap::raw_at(p, c).is_some(),
        _ => p.field_ranges.iter().find(|r| r.control_idx == c).is_some_and(|r| gap::raw_of(p, r).is_some()),
    }
}
