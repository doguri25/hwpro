//! 누름틀(받은 양식의 채울 곳): 친 글이 드는 자리, 글을 지워도 틀이 남는 것, 저장할 때 안내문의 모양.
//!
//! 누름틀은 `Control::Field`(ClickHere)와 문단의 `field_ranges` 한 쌍이다. 여기서는 한 문단 안에서 끝나는 틀만 다룬다(여러 문단에 걸친
//! 틀에는 범위가 없다). rhwp는 글이 든 틀의 양 끝에 친 글을 틀 밖에 두므로, 넣는 동안 그 틀을 "활성"으로 둔다([`typed`]).

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use rhwp::document_core::queries::BookmarkPlace;
use rhwp::model::control::{Control, Field, FieldType, GuideResidue};
use rhwp::model::paragraph::{CharShapeRef, FieldRange, OrphanFieldEnd, Paragraph, TitleMark};
use rhwp::DocumentCore;

use super::cell::path_of;
use super::edit::{self, positions_of, rhwp_err, Applied, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use super::seam::{self, Seam};
use super::{gap, look, note_make, para_at, pens, swap, zone_edit};
use crate::preserve::slot_bit;
use crate::protocol::{CellStep, DocFormat, EditCmd, TextPos};

/// 표지 하나가 문단 글줄에서 차지하는 칸.
const MARK: u32 = 8;

/// 한 문단 안에서 끝나는 누름틀들.
fn slots(p: &Paragraph) -> impl Iterator<Item = (&FieldRange, &Field)> {
    p.field_ranges.iter().filter_map(|r| match p.controls.get(r.control_idx)? {
        Control::Field(f) if f.field_type == FieldType::ClickHere => Some((r, f)),
        _ => None,
    })
}

/// 열 때 글에서 빠진 안내문.
fn guide(f: &Field) -> Option<&GuideResidue> {
    f.guide_residue.as_ref().filter(|g| !g.text.is_empty())
}

fn is_empty(r: &FieldRange) -> bool {
    r.start_char_idx == r.end_char_idx
}

/// 글 없이 표나 그림만 품은 틀인가.
fn holds_object(r: &FieldRange) -> bool {
    is_empty(r) && r.inner_slot_count > 0
}

// ---- 친 글이 드는 자리 ----

/// 글 자리 `offset`에 친 글이 들 틀(컨트롤 순번). 틀의 양 끝도 안으로 본다. 표만 든 틀에는 들지 않는다.
///
/// 틀 둘이 맞붙으면 그 사이의 자리는 둘 다의 것이다. 받을 때 비어 있어 이번에 치던 틀이 먼저이고(이름을 치는데 둘째 글자가 옆 틀로
/// 넘어가지 않는다), 그다음은 빈 틀, 그다음은 앞의 틀이다. 겹친 틀은 안쪽이다. 받을 때 비어 있던 틀에는 안내문이 남아 있거나, 안내문이
/// 없었으면 [`typed`]가 글 없는 안내문을 둔다.
pub(crate) fn slot_at(p: &Paragraph, offset: u32) -> Option<usize> {
    first_of(p, offset, |r| r.start_char_idx <= offset as usize && offset as usize <= r.end_char_idx)
}

/// `offset`에 닿는(`near`) 틀 가운데 친 글이 들 틀.
pub(crate) fn first_of(p: &Paragraph, offset: u32, near: impl Fn(&FieldRange) -> bool) -> Option<usize> {
    let at = offset as usize;
    let mut near: Vec<_> = slots(p).filter(|(r, _)| near(r) && !holds_object(r)).collect();
    near.sort_by_key(|(r, _)| r.control_idx);
    let being_filled = near.iter().filter(|(r, f)| !is_empty(r) && r.end_char_idx == at && f.guide_residue.is_some());
    innermost(being_filled.map(|x| x.0))
        .or_else(|| near.iter().map(|x| x.0).find(|r| is_empty(r)))
        .or_else(|| innermost(near.iter().map(|x| x.0)))
        .map(|r| r.control_idx)
}

/// 사람이 채울 틀 하나: 글 자리와 안내문.
pub(super) struct Blank<'a> {
    pub start: usize,
    pub end: usize,
    pub guide: &'a str,
}

/// `control`이 사람이 채울 틀이면 그것. 표나 그림을 품은 틀(통째로 고르면 그것까지 지워진다)과, 비었는데 안내문이 없어 화면에 보이지 않는 틀은
/// 아니다.
pub(super) fn blank(p: &Paragraph, control: usize) -> Option<Blank<'_>> {
    let (r, f) = slots(p).find(|(r, _)| r.control_idx == control)?;
    let guide = f.guide_text().unwrap_or_default().trim();
    let shown = r.inner_slot_count == 0 && !(is_empty(r) && guide.is_empty());
    shown.then_some(Blank { start: r.start_char_idx, end: r.end_char_idx, guide })
}

/// `keep`인 틀 가운데 가장 안쪽 것(컨트롤 순번).
pub(crate) fn innermost_where(p: &Paragraph, keep: impl Fn(&FieldRange) -> bool) -> Option<usize> {
    let mut near: Vec<_> = slots(p).map(|x| x.0).filter(|r| keep(r)).collect();
    near.sort_by_key(|r| r.control_idx);
    innermost(near.into_iter()).map(|r| r.control_idx)
}

/// 친 글이 드는 틀을 살피는 자리인가: 본문·칸·글상자. 머리말·꼬리말·각주는 보지 않는다.
pub(crate) fn reaches(core: &DocumentCore, at: &TextPos) -> bool {
    !zone_edit::is_in(core, at) || zone_edit::is_box(core, at)
}

/// `at`(`after`가 있으면 그 각주의 번호 뒤)에 치면 누름틀 안에 드는가.
pub(crate) fn takes(core: &DocumentCore, journal: &EditJournal, at: &TextPos, after: Option<u32>) -> bool {
    let home = |p| journal.seam_for(core, at, after).map_or_else(|| slot_at(p, at.offset), |s| s.home(p));
    reaches(core, at) && para_at(core, at).is_ok_and(|p| home(p).is_some())
}

/// 글 자리 `offset`이 틀의 안이거나 끝인가.
pub(crate) fn touches(p: &Paragraph, offset: u32) -> bool {
    let at = offset as usize;
    slots(p).any(|(r, _)| r.start_char_idx <= at && at <= r.end_char_idx)
}

/// `offset`에서 나누면 틀의 값이 갈라지는가. 누름틀의 값은 한 문단이라, 나누면 뒤의 글이 틀 밖으로 나간다.
pub(crate) fn splits(p: &Paragraph, offset: u32) -> bool {
    let at = offset as usize;
    slots(p).any(|(r, _)| r.start_char_idx < at && at < r.end_char_idx)
}

/// 문단이 글이 든 틀로 시작하는가.
pub(crate) fn starts_filled(p: &Paragraph) -> bool {
    slots(p).any(|(r, _)| r.start_char_idx == 0 && !is_empty(r))
}

/// 시작한 차례로 늘어선 틀 가운데 가장 안쪽 것. 겹치지 않으면 앞의 것.
fn innermost<'a>(ranges: impl Iterator<Item = &'a FieldRange>) -> Option<&'a FieldRange> {
    ranges.reduce(|out, r| if out.start_char_idx <= r.start_char_idx && r.end_char_idx <= out.end_char_idx { r } else { out })
}

/// `at`에 글을 넣는 `put`을 하되 그 자리의 누름틀 안에 들게 한다. 틀이 친 만큼 늘지 않았으면 문단을 되살리고 거절한다.
/// 본문·칸·글상자만 본다(머리말·꼬리말·각주는 `put` 그대로).
///
/// `seam`이 있으면 `at`이 이어 넣는 자리다: 그 안팎을 따른다(`seam.rs`).
pub(crate) fn typed(
    core: &mut DocumentCore,
    at: &TextPos,
    text: &str,
    seam: Option<&Seam>,
    put: impl FnOnce(&mut DocumentCore) -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    let put = |core: &mut DocumentCore| {
        // 누름틀이 있는 문단에서는 걸친 필드의 끝이 두 번 밀리고, 형광펜은 덜 밀린다.
        if pens::typing(core, at, text, put)? { swap::reflow(core, at) } else { Ok(()) }
    };
    if text.is_empty() || !reaches(core, at) {
        return put(core);
    }
    if resumed(core, at, text, seam)? {
        return Ok(());
    }
    let p = para_at(core, at)?;
    let Some(slot) = slot_at(p, at.offset) else { return beside(core, at, text, None, put, swap::reflow) };
    // 번호와 틀이 맞붙었으면 `gap.rs`가 자리를 정한다. 그것이 모르는 자리(형광펜의 경계 따위)만 여기로 온다. 번호 뒤에서 시작하는 틀에는 번호
    // 앞의 커서가 닿지 않는다.
    let note = note_make::notes_at(core, at).first().map(|&k| k as usize);
    let chosen = note.is_none_or(|k| slot < k);
    let was = p.clone();
    let look = empty_look(p, slot).filter(|_| chosen);
    let place = BookmarkPlace { section: at.section as usize, para: at.para as usize, cell_path: path_of(at), header_footer: None };
    if chosen {
        core.set_active_field_at(&place, slot).map_err(rhwp_err("누름틀 고르기"))?;
    }
    let done = put(core);
    core.clear_active_field();
    done?;
    let span = |p: &Paragraph| slots(p).find(|(r, _)| r.control_idx == slot).map(|(r, _)| (r.start_char_idx, r.end_char_idx));
    let (a, n) = (at.offset as usize, text.chars().count());
    let p = para_at(core, at)?;
    let want = span(&was).map(|(start, end)| if chosen { (start, end + n) } else { (start + n, end + n) });
    let beside = note.is_none_or(|k| positions_of(p).get(k) == Some(&(a + n)));
    if p.controls.len() != was.controls.len() || span(p) != want || !beside {
        *look::paragraph_mut(core, at)? = was;
        core.refresh_section_native(at.section as usize).map_err(rhwp_err("누름틀에 넣기: 되살리기"))?;
        return Err(EngineError::edit_failed("누름틀에 넣기: 글이 틀 밖에 놓임"));
    }
    if chosen && span(&was).is_some_and(|(start, end)| start == end) {
        filling(look::paragraph_mut(core, at)?, slot, a);
    }
    // 문단 끝의 빈 틀에 넣은 글은 앞글의 모양을, 값 끝에 넣은 글은 뒤에 글이 있으면 끝 표지의 모양을 잇는다. 빈 틀이면 틀의 모양으로, 값이 있으면 그
    // 앞 글자의 모양으로 바로잡고, 글자 폭이 달라졌으니 줄을 다시 잰다. 앞 글자와 친 글 사이에 표지가 남았으면 앞 글자는 다른 것에 든 글이다(값의
    // 끝까지 걸린 링크, 날짜 코드). 그러면 rhwp가 준 모양 그대로다.
    let p = look::paragraph_mut(core, at)?;
    let end = |i: usize| Some(*p.char_offsets.get(i)? + swap::width(p.text.chars().nth(i)?));
    let follows = a.checked_sub(1).is_some_and(|i| end(i).is_some_and(|end| p.char_offsets.get(a) == Some(&end)));
    let mine = look.or_else(|| span(&was).filter(|(start, _)| follows && *start < a).and_then(|_| was.char_shape_id_at(a - 1)));
    let settled = chosen && seam::settle_shapes(&was, p, (a, n), mine);
    let look = look.filter(|&look| (a..a + n).any(|i| p.char_shape_id_at(i) != Some(look)));
    if let Some(look) = look {
        p.apply_char_shape_range(a, a + n, look);
    }
    if settled || look.is_some() {
        swap::reflow(core, at)?;
    }
    Ok(())
}

/// 누름틀에 들지 않는 글을 넣는다(머리말·각주도 이것을 부른다). `seam`이 있으면 거기에 이어 넣는다. rhwp가 필드의 범위와 글자의 칸을 어긋나게 둘
/// 자리면 그 자리를 정해 끼우고(`gap::plain`), 아니면 `put`에 맡긴 뒤 어긋났는지 본다. 어긋났으면 문단을 되살리고 거절한다: 그대로 두면 뒤의 번호나
/// 표가 친 글 앞으로 옮겨 저장된다.
pub(super) fn beside(
    core: &mut DocumentCore,
    at: &TextPos,
    text: &str,
    seam: Option<&Seam>,
    put: impl FnOnce(&mut DocumentCore) -> Result<(), EngineError>,
    reflow: impl FnOnce(&mut DocumentCore, &TextPos) -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    let p = para_at(core, at)?;
    if text.is_empty() || p.field_ranges.is_empty() {
        return put(core);
    }
    let was = p.clone();
    if seam.cloned().or_else(|| gap::plain(&was, at)).map_or(Ok(false), |seam| fitted(core, at, text, &seam, reflow))? {
        return Ok(());
    }
    put(core)?;
    if gap::steady(&was, para_at(core, at)?, at.offset as usize, text.chars().count()) {
        return Ok(());
    }
    *look::paragraph_mut(core, at)? = was;
    core.refresh_section_native(at.section as usize).map_err(rhwp_err("필드 옆에 넣기: 되살리기"))?;
    Err(EngineError::edit_failed("필드 옆에 넣기: 뒤의 컨트롤이 자리를 옮김"))
}

/// 이어 넣는 자리면(`seam`) 거기에 끼운다. 끼웠으면 `true`다.
pub(crate) fn resumed(core: &mut DocumentCore, at: &TextPos, text: &str, seam: Option<&Seam>) -> Result<bool, EngineError> {
    seam.map_or(Ok(false), |seam| fitted(core, at, text, seam, swap::reflow))
}

/// 글을 `seam`이 말하는 자리에 끼우고 `reflow`로 줄을 다시 잰다. 그 자리를 지킬 수 없으면 문단을 그대로 두고 `false`다. 끼운 뒤 표지가 어긋났으면
/// 문단을 되살리고 거절한다.
fn fitted(
    core: &mut DocumentCore,
    at: &TextPos,
    text: &str,
    seam: &Seam,
    reflow: impl FnOnce(&mut DocumentCore, &TextPos) -> Result<(), EngineError>,
) -> Result<bool, EngineError> {
    let p = look::paragraph_mut(core, at)?;
    let was = p.clone();
    let home = seam.home(&was);
    if !seam.put(p, text) {
        *p = was;
        return Ok(false);
    }
    if !gap::steady(&was, p, at.offset as usize, text.chars().count()) {
        *p = was;
        return Err(EngineError::edit_failed("이어 넣기: 표지가 자리를 옮김"));
    }
    if let Some(slot) = home.filter(|&slot| slots(&was).any(|(r, _)| r.control_idx == slot && is_empty(r))) {
        filling(p, slot, at.offset as usize);
    }
    if let Err(e) = reflow(core, at) {
        *look::paragraph_mut(core, at)? = was;
        return Err(e);
    }
    Ok(true)
}

/// 안내문 없이 비어 있던 틀은 글 없는 안내문으로 적어 둔다(`slot_at`). 글 없는 안내문은 저장본에 나가지 않는다.
fn filling(p: &mut Paragraph, slot: usize, at: usize) {
    let char_shape_id = p.char_shape_id_at(at).unwrap_or_default();
    if let Some(Control::Field(f)) = p.controls.get_mut(slot) {
        f.guide_residue.get_or_insert(GuideResidue { text: String::new(), char_shape_id });
    }
}

/// `offset`에서 `slot`에 드는 첫 글의 모양. 틀의 끝이면 `None`이고 앞 글자를 잇는다.
pub(crate) fn look_inside(p: &Paragraph, slot: usize, offset: u32) -> Option<u32> {
    let starts = slots(p).any(|(r, _)| r.control_idx == slot && !is_empty(r) && r.start_char_idx == offset as usize);
    if starts { p.char_shape_id_at(offset as usize) } else { empty_look(p, slot) }
}

/// 커서가 `at`(`after`가 있으면 그 각주의 번호 뒤)에 있을 때 칠 첫 글자의 모양이 누름틀 때문에 정해지면 그것. 아니면 `None`이고 여느 자리처럼 앞
/// 글자를 잇는다.
pub(crate) fn place_look(core: &DocumentCore, journal: &EditJournal, at: &TextPos, after: Option<u32>) -> Option<u32> {
    let p = reaches(core, at).then(|| para_at(core, at).ok()).flatten()?;
    match journal.seam_for(core, at, after) {
        Some(s) => s.look(),
        None => empty_look(p, slot_at(p, at.offset)?),
    }
}

/// 빈 틀 안의 글자 모양. 안내문이 있으면 안내문이 아니라 그 뒤의 모양이다. 글이 든 틀이거나 표지의 자리를 모르면 `None`이다.
fn empty_look(p: &Paragraph, slot: usize) -> Option<u32> {
    let (r, f) = slots(p).find(|(r, _)| r.control_idx == slot && is_empty(r))?;
    let u = guide_start(p, r)?;
    let id = |i: usize| p.char_shapes.get(i).map(|c| c.char_shape_id);
    let end = p.char_shapes.partition_point(|c| c.start_pos <= u);
    let inside = id(end.checked_sub(1)?)?;
    let is_guide = |id: u32| guide(f).is_some_and(|g| g.char_shape_id == id);
    if !is_guide(inside) {
        return Some(inside);
    }
    // 안내문의 모양이 표지 뒤까지 이어지면 끝 표지 뒤의 것을 본다.
    let after = p.char_shapes.get(end).filter(|c| c.start_pos <= u + MARK)?;
    Some(after.char_shape_id).filter(|&id| !is_guide(id))
}

/// `at`이 표나 그림만 든 틀의 자리이고, 거기에 친 글을 저장할 수 없는가. rhwp는 친 글을 틀 안의 개체 앞에 넣고 끝 표지를 글 바로
/// 뒤에 쓴다. 그러면 개체가 틀 밖으로 나가 병합이 거절한다. hwp는 틀이 문단 끝에 있으면 끝 표지가 제자리에 남는다.
pub(crate) fn shuts_out(p: &Paragraph, offset: u32, hwpx: bool) -> bool {
    let at = offset as usize;
    let held = slots(p).any(|(r, _)| r.start_char_idx == at && holds_object(r));
    held && (hwpx || at < p.text.chars().count()) && slot_at(p, offset).is_none()
}

/// 글 자리 `offset`이 문단의 글 끝이고 거기에 빈 틀이 있는가. rhwp는 그 자리에서 나누면 틀을 새 문단으로 보낸다. 줄을 바꾸는 사람은 틀을
/// 두고 가려는 것이고, 틀이 따라가면 다음 줄에 쓰는 글이 틀에 든다. 그래서 앞 문단을 그대로 둔다(`left_marks::carrying`).
pub(crate) fn ends_empty(p: &Paragraph, offset: u32) -> bool {
    let at = offset as usize;
    at == p.text.chars().count() && slots(p).any(|(r, _)| is_empty(r) && r.start_char_idx == at)
}

/// 글 자리 `offset`이 문단의 글 끝이고 거기서 틀이 끝나는가.
pub(crate) fn ends(p: &Paragraph, offset: u32) -> bool {
    let at = offset as usize;
    at == p.text.chars().count() && slots(p).any(|(r, _)| r.end_char_idx == at)
}

// ---- 글 지우기 ----

/// `control`이 글을 지워도 남는 누름틀인가. rhwp의 글 지우기는 필드를 지우지 않는다. 다만 메모는 함께 지우므로 누름틀만 그렇게 본다.
pub(crate) fn stays(p: &Paragraph, control: usize) -> bool {
    slots(p).any(|(r, _)| r.control_idx == control)
}

/// 한 문단의 글을 지우거나 바꾸는 명령 뒤에 틀이 모두 남았는지 본다. 남지 않았으면 되살리고 거절한다.
pub(crate) fn keeping(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    run: impl FnOnce(&mut DocumentCore, &mut EditJournal) -> Result<Applied, EngineError>,
) -> Result<Applied, EngineError> {
    let (EditCmd::DeleteRange { from, to } | EditCmd::ReplaceRange { start: from, end: to, .. }) = cmd else { return run(core, journal) };
    if (from.para, &from.cell) != (to.para, &to.cell) {
        return run(core, journal);
    }
    let count = |core: &DocumentCore| para_at(core, from).map(|p| slots(p).count());
    let was = count(core)?;
    let done = run(core, journal)?;
    if was == 0 || count(core)? == was {
        return Ok(done);
    }
    // `Held`는 요청을 되돌릴 때 앞의 조각이 되살린다.
    if done.undo != Undo::Held {
        edit::exec_undo(core, journal, &done.undo)?;
        edit::discard_undo(core, &done.undo);
    }
    Err(EngineError::edit_failed("지우기: 누름틀이 함께 지워짐"))
}

// ---- 저장할 때 안내문의 모양 ----

/// 받은 누름틀 문단들의 글자 모양 구간. 열 때 한 번 적는다.
///
/// rhwp는 열 때 안내문을 글에서 빼고 "안내문의 모양"과 "그 뒤의 모양" 두 구간을 한 자리에 겹쳐 두었다가, 저장할 때 앞 구간으로 안내문을
/// 되살린다. 그런데 그 문단 어디든 글을 넣거나 지우면 표지 사이의 구간들이 밀리고 겹친 것은 뒤의 것만 남는다. 되돌려도 돌아오지 않는다.
#[derive(Default)]
pub(crate) struct ReceivedLooks {
    runs: Vec<(TextPos, Content, Vec<CharShapeRef>)>,
    bare: Bare,
    /// 글이 들었는데 "고쳤음" 비트가 0인 틀이 받을 때 있었는가. 그런 문서에는 비트를 세우지 않는다: 손대지 않은 틀까지 바뀐다.
    unmarked: bool,
}

/// 받을 때부터 안내문 글 없이 비어 있던 틀들의 (번호, 명령). 이런 틀은 저장할 때도 받은 꼴 그대로 둔다.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Bare(Arc<Vec<(u32, String)>>);

impl ReceivedLooks {
    pub(crate) fn of(core: &DocumentCore) -> ReceivedLooks {
        let mut all = ReceivedLooks::default();
        let mut bares = Vec::new();
        for (s, section) in core.document().sections.iter().enumerate() {
            each_para(&section.paragraphs, s, &mut |at, p| {
                if slots(p).next().is_some() {
                    all.runs.push((at.clone(), Content::of(p), p.char_shapes.clone()));
                }
                let bare = slots(p).filter(|(r, f)| is_empty(r) && guide(f).is_none());
                bares.extend(bare.map(|(_, f)| (f.field_id, f.command.clone())));
                all.unmarked |= unmarked_in(p).next().is_some() && reaches(core, at);
            });
        }
        all.bare = Bare(Arc::new(bares));
        all
    }

    pub(super) fn bare(&self) -> Bare {
        self.bare.clone()
    }

    /// 받은 문단과 내용이 같은 문단의 구간들. 같은 내용의 문단이 여럿이면 제자리의 것을 먼저 본다(앞에 문단이 늘면 자리는 밀린다).
    fn runs(&self, at: &TextPos, p: &Paragraph) -> Option<&Vec<CharShapeRef>> {
        let now = Content::of(p);
        let same = |x: &&(TextPos, Content, Vec<CharShapeRef>)| x.1 == now && only_shifted(&x.2, &p.char_shapes);
        self.runs.iter().filter(same).min_by_key(|x| x.0 != *at).map(|x| &x.2)
    }
}

/// `now`가 `was`에서 밀리거나 빠지기만 한 구간들일 수 있는가. 글자가 없는 문단에 모양을 입히면 글자마다의 모양에는 드러나지 않는다.
fn only_shifted(was: &[CharShapeRef], now: &[CharShapeRef]) -> bool {
    let id = |c: Option<&CharShapeRef>| c.map(|c| c.char_shape_id);
    let known = |c: &CharShapeRef| was.iter().any(|w| w.char_shape_id == c.char_shape_id);
    id(was.first()) == id(now.first()) && id(was.last()) == id(now.last()) && now.iter().all(known)
}

/// 글자 모양 구간의 자리를 뺀, 문단의 내용. 글자마다의 모양은 든다.
#[derive(PartialEq)]
struct Content {
    text: String,
    offsets: Vec<u32>,
    count: u32,
    controls: usize,
    /// 필드의 (처음, 끝, 컨트롤, 품은 개체 수).
    fields: Vec<(usize, usize, usize, usize)>,
    guides: Vec<Option<GuideResidue>>,
    shapes: Vec<Option<u32>>,
}

impl Content {
    fn of(p: &Paragraph) -> Content {
        let shape = |&o: &u32| p.char_shapes.iter().take_while(|c| c.start_pos <= o).last().map(|c| c.char_shape_id);
        Content {
            text: p.text.clone(),
            offsets: p.char_offsets.clone(),
            count: p.char_count,
            controls: p.controls.len(),
            fields: p.field_ranges.iter().map(|r| (r.start_char_idx, r.end_char_idx, r.control_idx, r.inner_slot_count)).collect(),
            guides: slots(p).map(|(_, f)| guide(f).cloned()).collect(),
            shapes: p.char_offsets.iter().map(shape).collect(),
        }
    }
}

/// 열 때 안내문이 글에서 빠진 누름틀이 있는가(지금 채웠는지는 보지 않는다).
fn guided(p: &Paragraph) -> bool {
    slots(p).any(|(_, f)| guide(f).is_some())
}

/// 내보내는 동안 누름틀 문단에 받은 글자 모양 구간을 되돌려 두는 보호자. 놓을 때 모형을 되돌린다(실패·패닉에도).
///
/// 받을 때 값이 들어 있었는데 지금은 빈 틀은 한/글의 미기입 꼴로 내보낸다: 안내문을 글로 담고 "고쳤음" 비트(15)를 내린다. 화면은 그런
/// 틀에도 안내문을 그리므로 그러지 않으면 저장본이 화면과 다르다. 거꾸로 채운 틀은 그 비트를 세워 내보낸다: 그러지 않으면 안내문과 똑같은
/// 값을 다시 열 때 안내문으로 읽는다. 비트가 바뀐 필드는 병합이 따로 살핀다(`preserve/slot_bit.rs`).
///
/// 되돌리거나 비워서 받은 내용이 된 문단은 받은 구간 그대로, 아직 고친 채인 문단은 채우지 않은 안내문의 모양만 되살린다. 편집마다
/// 고치지 않고 모든 저장이 지나는 여기서 한 번 고친다. 고칠 것이 없으면 `document_mut`을 부르지 않는다(`save::TagsHidden`과 같은 까닭).
/// 받은 바이트로 나가는 구역은 두고 본다.
pub(crate) struct GuideLooks<'a> {
    core: &'a mut DocumentCore,
    /// 고친 문단과 그 전의 구간들.
    saved: Vec<(TextPos, Vec<CharShapeRef>)>,
    /// 안내문을 담은 빈 틀(컨트롤 순번)과 그 전의 속성과 안내문.
    emptied: Vec<(TextPos, usize, u32, Option<GuideResidue>)>,
    /// 비트를 세운 채운 틀(컨트롤 순번).
    marked: Vec<(TextPos, usize)>,
}

impl<'a> GuideLooks<'a> {
    pub(crate) fn new(core: &'a mut DocumentCore, received: &ReceivedLooks) -> GuideLooks<'a> {
        let mut guard = GuideLooks { core, saved: Vec::new(), emptied: Vec::new(), marked: Vec::new() };
        for (at, slot) in if received.unmarked { Vec::new() } else { unmarked(guard.core) } {
            if let Ok(Some(Control::Field(f))) = look::paragraph_mut(guard.core, &at).map(|p| p.controls.get_mut(slot)) {
                f.properties |= DIRTY;
                guard.marked.push((at, slot));
            }
        }
        for (at, slot, guide) in emptied(guard.core, received) {
            if let Ok(Some(Control::Field(f))) = look::paragraph_mut(guard.core, &at).map(|p| p.controls.get_mut(slot)) {
                let was = (f.properties, f.guide_residue.replace(guide));
                f.properties &= !DIRTY;
                guard.emptied.push((at, slot, was.0, was.1));
            }
        }
        for (at, runs) in fixes(guard.core, received) {
            if let Ok(p) = look::paragraph_mut(guard.core, &at) {
                let old = std::mem::replace(&mut p.char_shapes, runs);
                guard.saved.push((at, old));
            }
        }
        guard
    }

    /// 저장에 실을 편집 지도: 안내문을 담은 문단의 줄 수를 적어 둔다([`LinesOut`]).
    pub(crate) fn journal(&self, journal: &EditJournal) -> EditJournal {
        let lines = |at| para_at(self.core, at).ok().map(|p| (at, p.line_segs.len()));
        journal.without_lines(self.emptied.iter().filter_map(|e| lines(&e.0)))
    }
}

/// 안내문을 담은 문단([`GuideLooks`]의 `emptied`)의 줄 배치를 내보내는 동안만 빼 두는 보호자. 놓을 때 되돌린다(실패·패닉에도).
///
/// 그 문단의 줄은 안내문이 없는 글로 잰 것인데 저장본의 글에는 안내문이 있다. 줄이 없으면 한/글이 스스로 잰다. rhwp의 "줄이 글보다
/// 낡았다"는 깃발을 켜면 rhwp가 줄 배치를 빼고 적는다(hwp는 문단 머리의 줄 수도 0). 저장이 견줄 걷기(`format_expect` 따위)는 줄이 있는
/// 모형에서 떠야 하므로 내보내기만 감싼다. 병합은 화면의 줄 수를 따로 받는다([`GuideLooks::journal`]). 받을 때부터 빈 틀이 있던 문단은
/// 건드리지 않는다.
pub(crate) struct LinesOut<'a, 'b> {
    looks: &'a mut GuideLooks<'b>,
    /// 깃발을 켠 문단들.
    marked: Vec<TextPos>,
}

impl<'a, 'b> LinesOut<'a, 'b> {
    pub(crate) fn new(looks: &'a mut GuideLooks<'b>) -> LinesOut<'a, 'b> {
        #[cfg(feature = "testkit")]
        let keep = KEEP_LINES.with(std::cell::Cell::get);
        #[cfg(not(feature = "testkit"))]
        let keep = false;
        let filled: Vec<TextPos> = looks.emptied.iter().filter(|_| !keep).map(|e| e.0.clone()).collect();
        let mut guard = LinesOut { looks, marked: Vec::new() };
        for at in filled {
            if let Some(p) = look::paragraph_mut(guard.looks, &at).ok().filter(|p| !p.stored_text_partition_dirty) {
                p.stored_text_partition_dirty = true;
                guard.marked.push(at);
            }
        }
        guard
    }
}

/// 내보내는 동안만 새 캡션의 번호를 보이는 번호로 적어 두고(`caption::Numbered`), hwpx면 빈 틀의 안내문을 글로 넣어 두는 보호자. 저장 기준(R0', `base.rs`)도 이것으로 뜬다.
///
/// rhwp의 hwpx 저장기는 빈 틀에 안내문을 되살리며 그 길이만큼 자리를 더 세지만 뒤 글자의 자리(`char_offsets`)에는 그 길이가 없다. 그래서 그 뒤의
/// 컨트롤이 제자리를 얻지 못하고 다음 글자 뒤로 밀린다: `[안내]¹글`이 `[안내]글¹`이 된다. 안내문이 글이면 그런 셈이 없다. 틀 뒤에 다른 컨트롤이 있고
/// 그 뒤에 글이 있는 문단만 그렇게 한다.
pub(crate) struct Spelled<'a> {
    core: &'a mut DocumentCore,
    saved: Vec<(TextPos, Paragraph)>,
    numbers: super::caption::Numbered,
}

impl<'a> Spelled<'a> {
    pub(crate) fn new(core: &'a mut DocumentCore, format: DocFormat) -> Spelled<'a> {
        let numbers = super::caption::Numbered::put(core);
        let mut twisted = Vec::new();
        for (s, section) in core.document().sections.iter().enumerate().filter(|_| format == DocFormat::Hwpx) {
            each_para(&section.paragraphs, s, &mut |at, p| twisted.extend(spelled(p).map(|now| (at.clone(), now))));
        }
        let mut guard = Spelled { core, saved: Vec::new(), numbers };
        for (at, now) in twisted {
            if let Ok(p) = look::paragraph_mut(guard.core, &at) {
                let was = std::mem::replace(p, now);
                guard.saved.push((at, was));
            }
        }
        guard
    }
}

impl Deref for Spelled<'_> {
    type Target = DocumentCore;

    fn deref(&self) -> &DocumentCore {
        self.core
    }
}

impl DerefMut for Spelled<'_> {
    fn deref_mut(&mut self) -> &mut DocumentCore {
        self.core
    }
}

impl Drop for Spelled<'_> {
    fn drop(&mut self) {
        for (at, was) in self.saved.drain(..) {
            if let Ok(p) = look::paragraph_mut(self.core, &at) {
                *p = was;
            }
        }
        self.numbers.undo(self.core);
    }
}

/// 빈 틀 `slot`과 한 자리에 있는, 자리를 글자로만 아는 표지: 앞 문단에서 시작한 필드의 끝과 제목 표시. 안내문을 넣는 동안 빼 두었다가 rhwp의 hwpx
/// 저장기가 적는 차례로 되돌린다. 저장기는 필드가 아닌 것이 틀 앞에 있으면 끝을 그 앞에, 아니면 여기의 필드들 뒤에 적는다. 제목 표시는 늘 맨 뒤다.
struct Aside {
    ends: Vec<OrphanFieldEnd>,
    titles: Vec<TitleMark>,
    /// 끝이 틀 앞에 적히는가.
    front: bool,
    at: usize,
}

impl Aside {
    fn take(p: &mut Paragraph, at: usize, slot: usize) -> Aside {
        let front = positions_of(p).iter().take(slot).zip(&p.controls).any(|(&x, c)| x == at && !matches!(c, Control::Field(_)));
        let ends = p.orphan_field_ends.extract_if(.., |e| e.char_idx == at).collect();
        let titles = p.title_marks.extract_if(.., |m| m.char_idx == at).collect();
        let out = Aside { ends, titles, front, at };
        let gone = MARK * (out.ends.len() + out.titles.len()) as u32;
        p.char_offsets.iter_mut().skip(at).for_each(|o| *o = o.saturating_sub(gone));
        p.char_count = p.char_count.saturating_sub(gone);
        out
    }

    /// 틀 앞에 적히는 칸.
    fn ahead(&self) -> u32 {
        if self.front { MARK * self.ends.len() as u32 } else { 0 }
    }

    /// `end`는 넣은 안내문의 바로 뒤다.
    fn put_back(mut self, p: &mut Paragraph, end: usize) {
        let (from, ends, titles) = (if self.front { self.at } else { end }, MARK * self.ends.len() as u32, MARK * self.titles.len() as u32);
        self.ends.iter_mut().for_each(|e| e.char_idx = from);
        self.titles.iter_mut().for_each(|m| m.char_idx = end);
        p.char_offsets.iter_mut().skip(from).for_each(|o| *o += ends);
        p.char_offsets.iter_mut().skip(end).for_each(|o| *o += titles);
        p.char_count += ends + titles;
        p.orphan_field_ends.append(&mut self.ends);
        p.orphan_field_ends.sort_by_key(|e| e.char_idx);
        p.title_marks.append(&mut self.titles);
        p.title_marks.sort_by_key(|m| m.char_idx);
    }
}

/// 안내문을 글로 넣은 모습. 넣지 않아도 되는 문단이면 `None`이다.
fn spelled(p: &Paragraph) -> Option<Paragraph> {
    slots(p).next()?;
    // 하나를 넣으면 나머지도 넣는다: 안내문이 글이면 그것을 품은 필드는 빈 것이 아니라서, 저장기가 그 글 바로 뒤에서 닫는다.
    let next = |p: &Paragraph, begun: bool| {
        let len = p.text.chars().count();
        let last = positions_of(p).into_iter().rposition(|at| at < len)?;
        let open = |(r, f): &(&FieldRange, &Field)| is_empty(r) && r.inner_slot_count == 0 && (begun || r.control_idx < last) && !f.is_dirty();
        slots(p).filter(open).find_map(|(r, f)| Some((r.control_idx, r.start_char_idx, guide(f)?.clone())))
    };
    let mut out: Option<Paragraph> = None;
    while let Some((slot, at, guide)) = next(out.as_ref().unwrap_or(p), out.is_some()) {
        let now = out.get_or_insert_with(|| p.clone());
        let (runs, mut pens) = (now.char_shapes.clone(), std::mem::take(&mut now.markpen_marks));
        let set_aside = Aside::take(now, at, slot);
        let first = slots(now).find(|(r, _)| r.control_idx == slot).and_then(|(r, _)| guide_start(now, r))?;
        let (start, n) = (first + set_aside.ahead(), guide.text.chars().count());
        if !gap::within(now, at, slot)?.put(now, &guide.text) {
            return None;
        }
        set_aside.put_back(now, at + n);
        let grown: u32 = guide.text.chars().map(swap::width).sum();
        // 틀을 비우며 그 안에 접힌 형광펜은 안내문을 칠하지 않게 틀 바로 뒤로 물린다.
        for m in &mut pens {
            let after = if m.char_idx == at { m.utf16_pos? >= start } else { m.char_idx > at };
            if after {
                m.char_idx += n;
                m.utf16_pos = m.utf16_pos.map(|u| u + grown + if u == start { MARK } else { 0 });
            }
        }
        now.markpen_marks = pens;
        if let Some(Control::Field(f)) = now.controls.get_mut(slot) {
            f.guide_residue = None;
        }
        // 표지 뒤의 구간 가운데 안내문의 것까지는 안내문 앞에, 나머지는 뒤에 선다.
        let before = runs.partition_point(|c| c.start_pos + MARK <= start);
        let there = runs.partition_point(|c| c.start_pos <= start);
        let own = (before.max(1) - 1..there).find(|&i| runs[i].char_shape_id == guide.char_shape_id).unwrap_or(there.max(1) - 1);
        let moved = |(i, c): (usize, &CharShapeRef)| CharShapeRef { start_pos: if i > own { c.start_pos.max(start) + grown } else { c.start_pos }, ..c.clone() };
        now.char_shapes = runs.iter().enumerate().map(moved).collect();
    }
    out
}

impl Deref for LinesOut<'_, '_> {
    type Target = DocumentCore;

    fn deref(&self) -> &DocumentCore {
        self.looks
    }
}

impl DerefMut for LinesOut<'_, '_> {
    fn deref_mut(&mut self) -> &mut DocumentCore {
        self.looks
    }
}

impl Drop for LinesOut<'_, '_> {
    fn drop(&mut self) {
        for at in self.marked.drain(..) {
            if let Ok(p) = look::paragraph_mut(self.looks, &at) {
                p.stored_text_partition_dirty = false;
            }
        }
    }
}

#[cfg(feature = "testkit")]
thread_local! {
    /// 시험 고리: 안내문을 담은 문단에도 줄 배치를 남긴다(한컴 확인 꾸러미의 견줄 파일).
    static KEEP_LINES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 이 스레드의 저장이 안내문을 담은 문단에 줄 배치를 남길지 정한다.
#[cfg(feature = "testkit")]
pub(crate) fn keep_lines_for_test(on: bool) {
    KEEP_LINES.with(|c| c.set(on));
}

/// 필드 속성에서 "고쳤음" 비트.
const DIRTY: u32 = 1 << 15;

/// 받을 때 값이 들어 있었는데 지금은 빈 틀마다 저장본에 담을 안내문. 안내문의 모양은 그 틀에 지금 치면 갖게 될 모양이다.
///
fn emptied(core: &DocumentCore, received: &ReceivedLooks) -> Vec<(TextPos, usize, GuideResidue)> {
    let mut out = Vec::new();
    for (s, section) in core.document().sections.iter().enumerate().filter(|(_, s)| s.raw_stream.is_none()) {
        each_para(&section.paragraphs, s, &mut |at, p| out.extend(emptied_in(p, &received.bare).map(|(slot, guide)| (at.clone(), slot, guide))));
    }
    out
}

/// 글이 들었는데 "고쳤음" 비트가 0인 틀(컨트롤 순번)들. 개체나 다른 틀을 품은 것은 빼고, 친 글이 드는 자리([`reaches`])만 본다.
fn unmarked(core: &DocumentCore) -> Vec<(TextPos, usize)> {
    let mut out = Vec::new();
    for (s, section) in core.document().sections.iter().enumerate().filter(|(_, s)| s.raw_stream.is_none()) {
        each_para(&section.paragraphs, s, &mut |at, p| out.extend(unmarked_in(p).map(|slot| (at.clone(), slot))));
    }
    out.retain(|(at, _)| reaches(core, at));
    out
}

fn unmarked_in(p: &Paragraph) -> impl Iterator<Item = usize> + '_ {
    slots(p).filter(|(r, f)| !is_empty(r) && r.inner_slot_count == 0 && !f.is_dirty()).map(|(r, _)| r.control_idx)
}

/// 저장이 이 문단의 줄 배치를 빼고 내보내는가([`LinesOut`]).
pub(super) fn leaves_lines_out(p: &Paragraph, bare: &Bare) -> bool {
    emptied_in(p, bare).next().is_some()
}

/// 문단 하나의 [`emptied`].
///
/// 비운 틀에 다시 쳤다가 또 비웠으면 글 없는 안내문이 남아 있다([`filling`]). 그것도 본다. 명령에서 안내문을 틀림없이 읽지 못하거나 자리를
/// 세지 못하면 두고 본다: 병합이 받지 않을 꼴을 만들지 않는다.
fn emptied_in<'a>(p: &'a Paragraph, bare: &'a Bare) -> impl Iterator<Item = (usize, GuideResidue)> + 'a {
    let known = |r: &FieldRange, f: &Field| {
        let text = slot_bit::guide_of(&f.command)?;
        let same = f
            .raw_parameters_xml
            .as_deref()
            .is_none_or(|x| slot_bit::hwpx_command(x).and_then(|c| slot_bit::guide_of(&c)).as_ref() == Some(&text));
        let u = guide_start(p, r).filter(|_| same)?;
        let run = p.char_shapes.iter().rev().find(|c| c.start_pos <= u)?;
        Some(GuideResidue { text, char_shape_id: run.char_shape_id })
    };
    slots(p)
        .filter(|(r, f)| is_empty(r) && r.inner_slot_count == 0 && guide(f).is_none())
        .filter(|(_, f)| !bare.0.iter().any(|(id, command)| *id == f.field_id && *command == f.command))
        .filter_map(move |(r, f)| Some((r.control_idx, known(r, f)?)))
}

/// 구간을 고칠 문단들과 고친 구간들.
fn fixes(core: &DocumentCore, received: &ReceivedLooks) -> Vec<(TextPos, Vec<CharShapeRef>)> {
    let key = |runs: &[CharShapeRef]| runs.iter().map(|c| (c.start_pos, c.char_shape_id)).collect::<Vec<_>>();
    let mut out = Vec::new();
    for (s, section) in core.document().sections.iter().enumerate().filter(|(_, s)| s.raw_stream.is_none()) {
        each_para(&section.paragraphs, s, &mut |at, p| {
            if slots(p).next().is_none() {
                return;
            }
            // 안내문이 없는 틀은 받은 구간만 되살린다.
            let runs = received.runs(at, p).cloned().or_else(|| guided(p).then(|| mended(p)));
            if let Some(runs) = runs.filter(|runs| key(runs) != key(&p.char_shapes)) {
                out.push((at.clone(), runs));
            }
        });
    }
    out
}

impl Deref for GuideLooks<'_> {
    type Target = DocumentCore;

    fn deref(&self) -> &DocumentCore {
        self.core
    }
}

impl DerefMut for GuideLooks<'_> {
    fn deref_mut(&mut self) -> &mut DocumentCore {
        self.core
    }
}

impl Drop for GuideLooks<'_> {
    fn drop(&mut self) {
        for (at, old) in self.saved.drain(..) {
            if let Ok(p) = look::paragraph_mut(self.core, &at) {
                p.char_shapes = old;
            }
        }
        for (at, slot) in self.marked.drain(..) {
            if let Ok(Some(Control::Field(f))) = look::paragraph_mut(self.core, &at).map(|p| p.controls.get_mut(slot)) {
                f.properties &= !DIRTY;
            }
        }
        for (at, slot, properties, guide) in self.emptied.drain(..) {
            if let Ok(Some(Control::Field(f))) = look::paragraph_mut(self.core, &at).map(|p| p.controls.get_mut(slot)) {
                (f.properties, f.guide_residue) = (properties, guide);
            }
        }
    }
}

/// 구역 `section`에서 글을 고칠 수 있는 그릇의 문단마다: 본문, 칸, 글상자, 머리말·꼬리말·각주·미주(안쪽까지).
fn each_para(paras: &[Paragraph], section: usize, f: &mut impl FnMut(&TextPos, &Paragraph)) {
    fn rec(paras: &[Paragraph], at: &TextPos, f: &mut impl FnMut(&TextPos, &Paragraph)) {
        for (i, p) in paras.iter().enumerate() {
            let mut at = at.clone();
            match at.cell.last_mut() {
                Some(step) => step.para = i as u32,
                None => at.para = i as u32,
            }
            f(&at, p);
            for (k, c) in p.controls.iter().enumerate() {
                let mut inside = |cell: usize, inner: &[Paragraph]| {
                    let mut at = at.clone();
                    at.cell.push(CellStep { control: k as u32, cell: cell as u32, para: 0 });
                    rec(inner, &at, f);
                };
                match c {
                    Control::Table(t) => t.cells.iter().enumerate().for_each(|(i, c)| inside(i, &c.paragraphs)),
                    Control::Shape(s) => {
                        for b in 0..s.textbox_shape_count() {
                            if let Some(t) = s.textbox_shape_at(b).and_then(|s| s.drawing()?.text_box.as_ref()) {
                                inside(b, &t.paragraphs);
                            }
                        }
                    }
                    Control::Header(h) => inside(0, &h.paragraphs),
                    Control::Footer(h) => inside(0, &h.paragraphs),
                    Control::Footnote(n) => inside(0, &n.paragraphs),
                    Control::Endnote(n) => inside(0, &n.paragraphs),
                    _ => {}
                }
            }
        }
    }
    rec(paras, &TextPos { section: section as u32, para: 0, offset: 0, cell: Vec::new() }, f);
}

/// 관문이 센다: 안내문 자리가 빈 틀, 그 자리를 세지 못한 틀, 저장할 때 고칠 문단.
#[cfg(feature = "testkit")]
pub(crate) fn guides_for_test(core: &DocumentCore, received: &ReceivedLooks) -> [usize; 3] {
    let mut n = [0, 0, fixes(core, received).len()];
    for (s, section) in core.document().sections.iter().enumerate() {
        each_para(&section.paragraphs, s, &mut |_, p| {
            let empty = || slots(p).filter(|(r, f)| is_empty(r) && r.inner_slot_count == 0 && guide(f).is_some());
            n[0] += empty().count();
            n[1] += empty().filter(|(r, _)| guide_start(p, r).is_none()).count();
        });
    }
    n
}

/// 고친 문단의 구간들: 채우지 않은 틀마다 안내문의 모양과 그 뒤의 모양을 표지 뒤에 겹쳐 둔다.
fn mended(p: &Paragraph) -> Vec<CharShapeRef> {
    let mut runs = tidied(p);
    for (r, f) in slots(p).filter(|(r, f)| is_empty(r) && r.inner_slot_count == 0 && !f.is_dirty()) {
        let Some(guide) = guide(f) else { continue };
        let Some(u) = guide_start(p, r) else { continue };
        let (first, end) = (runs.partition_point(|c| c.start_pos < u), runs.partition_point(|c| c.start_pos <= u));
        // 저장이 안내문에 쓰는 것: 그 자리의 구간 가운데 안내문의 것, 없으면 앞 구간.
        let before = first.checked_sub(1).map(|i| runs[i].char_shape_id);
        if runs[first..end].iter().any(|c| c.char_shape_id == guide.char_shape_id) || before == Some(guide.char_shape_id) {
            continue;
        }
        let run = |char_shape_id| CharShapeRef { start_pos: u, char_shape_id };
        // 뒤엣것이 없으면 뒤의 글까지 안내문의 모양이 된다.
        let after = before.filter(|_| first == end).map(run);
        runs.splice(first..first, std::iter::once(run(guide.char_shape_id)).chain(after));
    }
    runs
}

/// 글자를 하나도 덮지 않으면서 앞 구간과 모양이 같은 구간을 뺀 것, 문단 끝을 넘은 구간은 끝으로 당긴 것. 글자의 모양은 바뀌지 않는다.
/// rhwp는 글 끝에 글자가 드나들 때마다 끝 표지 뒤의 구간을 뒤로 밀어, 되돌리고 다시 하면 문단 끝을 넘는다.
fn tidied(p: &Paragraph) -> Vec<CharShapeRef> {
    let last = p.char_count.saturating_sub(1);
    let mut out: Vec<CharShapeRef> = Vec::with_capacity(p.char_shapes.len());
    for (i, run) in p.char_shapes.iter().enumerate() {
        let end = p.char_shapes.get(i + 1).map_or(u32::MAX, |next| next.start_pos);
        let covers = p.char_offsets.iter().any(|&o| run.start_pos <= o && o < end);
        if covers || out.last().is_none_or(|before| before.char_shape_id != run.char_shape_id) {
            out.push(CharShapeRef { start_pos: run.start_pos.min(last), char_shape_id: run.char_shape_id });
        }
    }
    out
}

/// 빈 틀의 시작 표지 바로 뒤(글자 모양 구간의 자리와 같은 utf16 자리). 표지는 저마다 여덟 칸을 차지하고 글자 사이에 rhwp가 저장하는
/// 차례로 놓인다. 셈이 글자 자리와 맞지 않으면 `None`이다.
fn guide_start(p: &Paragraph, r: &FieldRange) -> Option<u32> {
    let at = r.start_char_idx;
    let positions = positions_of(p);
    let chars: Vec<char> = p.text.chars().collect();
    // 개체 글자나 번호 자리의 빈칸은 컨트롤 자신이라 표지를 따로 두지 않고 여덟 칸을 차지한다.
    let is_char = |c: usize| {
        let i = positions[c];
        let own = match chars.get(i) {
            Some('\u{FFFC}') => true,
            Some(' ') => matches!(p.controls[c], Control::AutoNumber(_) | Control::NewNumber(_)),
            _ => false,
        };
        let room = |&o: &u32| p.char_offsets.get(i + 1).is_none_or(|&next| next >= o + MARK);
        own && p.char_offsets.get(i).is_some_and(room)
    };
    let stands_here = |c: usize| match p.field_ranges.iter().find(|x| x.control_idx == c) {
        Some(x) => x.start_char_idx == at,
        None => positions[c] == at && !is_char(c),
    };
    // 컨트롤보다 앞서는 것: 짝 없는 끝 표지, 제목 표시, 앞에서 시작해 여기서 끝나는 필드의 끝 표지.
    let ahead = p.orphan_field_ends.iter().filter(|x| x.char_idx == at).count()
        + p.title_marks.iter().filter(|x| x.char_idx == at).count()
        + p.field_ranges.iter().filter(|x| x.start_char_idx < at && x.end_char_idx == at).count();
    // 컨트롤 `c`보다 앞선 표지의 수. 빈 필드의 끝 표지는 품은 개체 바로 뒤에 온다.
    let until = |c: usize| {
        let closed = |x: &&FieldRange| x.start_char_idx == at && is_empty(x) && x.control_idx + x.inner_slot_count < c;
        let marks = ahead + (0..c).filter(|&k| stands_here(k)).count() + p.field_ranges.iter().filter(closed).count();
        MARK * marks as u32
    };
    let start = match at.checked_sub(1) {
        None => 0,
        Some(prev) => {
            let c = *chars.get(prev)?;
            let wide = c == '\t' || (0..p.controls.len()).any(|i| positions[i] == prev && is_char(i));
            p.char_offsets.get(prev)? + if wide { MARK } else { c.len_utf16() as u32 }
        }
    };
    let next = p.char_offsets.get(at).copied().or_else(|| p.char_count.checked_sub(1))?;
    (start + until(p.controls.len()) == next).then(|| start + until(r.control_idx) + MARK)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 문단 0이 "가나다라"이고 그 뒤에 틀을 둔 문서. 틀마다 (글 자리, 안내문).
    fn doc(guides: &[(usize, &str)]) -> DocumentCore {
        let mut core = DocumentCore::new_empty();
        core.create_blank_document_native().expect("빈 문서");
        core.insert_text_native(0, 0, 0, "가나다라").expect("글");
        for (i, (at, guide)) in guides.iter().enumerate() {
            core.insert_click_here_field_at(0, 0, *at, guide, "", &format!("틀{i}"), true).expect("누름틀");
        }
        core
    }

    fn para(core: &mut DocumentCore) -> &mut Paragraph {
        &mut core.document_mut().sections[0].paragraphs[0]
    }

    fn fields(p: &Paragraph) -> Vec<usize> {
        (0..p.controls.len()).filter(|&i| matches!(p.controls[i], Control::Field(_))).collect()
    }

    fn range(p: &mut Paragraph, control: usize) -> &mut FieldRange {
        p.field_ranges.iter_mut().find(|r| r.control_idx == control).expect("틀")
    }

    #[test]
    fn a_slot_takes_what_is_typed_at_either_end() {
        let mut core = doc(&[(1, "안내")]);
        let p = para(&mut core);
        let slot = fields(p)[0];
        range(p, slot).end_char_idx = 3;
        assert_eq!((0..=4).map(|o| slot_at(p, o)).collect::<Vec<_>>(), [None, Some(slot), Some(slot), Some(slot), None]);
        // 표나 그림만 든 틀에는 들지 않는다.
        let r = range(p, slot);
        (r.end_char_idx, r.inner_slot_count) = (1, 1);
        assert_eq!(slot_at(p, 1), None);
    }

    #[test]
    fn between_two_slots_the_one_being_filled_comes_first_then_the_empty_one() {
        let mut core = doc(&[(1, "안내"), (3, "안내")]);
        let p = para(&mut core);
        let (a, b) = (fields(p)[0], fields(p)[1]);
        range(p, a).end_char_idx = 3;
        assert_eq!(slot_at(p, 3), Some(b), "받을 때부터 글이 있던 틀보다 빈 틀이 먼저다");
        if let Control::Field(f) = &mut p.controls[a] {
            f.guide_residue = Some(GuideResidue { text: "안내".into(), char_shape_id: 0 });
        }
        assert_eq!(slot_at(p, 3), Some(a), "이번에 치던 틀이 먼저다");
        range(p, b).end_char_idx = 4;
        assert_eq!(slot_at(p, 4), Some(b));
        // 겹친 틀은 안쪽이다.
        (range(p, a).start_char_idx, range(p, a).end_char_idx) = (0, 4);
        if let Control::Field(f) = &mut p.controls[a] {
            f.guide_residue = None;
        }
        assert_eq!((slot_at(p, 2), slot_at(p, 3), slot_at(p, 4)), (Some(a), Some(b), Some(b)));
    }

    /// 안내문의 모양을 잃은 문서와, 그 문단의 구간들.
    fn lost() -> (DocumentCore, Vec<(u32, u32)>) {
        let mut core = doc(&[(4, "안내")]);
        let p = para(&mut core);
        let slot = fields(p)[0];
        if let Control::Field(f) = &mut p.controls[slot] {
            f.guide_residue = Some(GuideResidue { text: "안내".into(), char_shape_id: 3 });
        }
        core.document_mut().sections[0].raw_stream = None;
        let was = runs(&core);
        (core, was)
    }

    fn runs(core: &DocumentCore) -> Vec<(u32, u32)> {
        core.document().sections[0].paragraphs[0].char_shapes.iter().map(|c| (c.start_pos, c.char_shape_id)).collect()
    }

    /// 보호자가 있는 동안만 안내문의 모양이 있고, 내보내다 실패하거나 패닉해도 모형은 그대로다.
    #[test]
    fn the_guard_puts_the_model_back_even_after_a_panic() {
        let (mut core, was) = lost();
        {
            let held = GuideLooks::new(&mut core, &ReceivedLooks::default());
            let now = runs(&held);
            let at = now.iter().position(|r| r.1 == 3).expect("안내문의 구간");
            assert_eq!(now[at + 1], (now[at].0, was.last().expect("구간").1), "같은 자리에 그 뒤의 모양이 온다");
        }
        assert_eq!(runs(&core), was, "놓은 뒤");
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let held = GuideLooks::new(&mut core, &ReceivedLooks::default());
            assert_ne!(runs(&held), was);
            panic!("내보내기 실패");
        }));
        assert!(panicked.is_err());
        assert_eq!(runs(&core), was, "패닉한 뒤");
    }

    /// 받은 내용으로 돌아온 문단은 구간이 어떻게 밀려 있어도 받은 구간으로 나간다. 고친 채면 그러지 않는다.
    #[test]
    fn a_paragraph_that_came_back_gets_its_received_runs() {
        let (mut core, _) = lost();
        let plain = para(&mut core).char_shapes[0].char_shape_id;
        let end = para(&mut core).char_count - 1;
        let run = |start_pos, char_shape_id| CharShapeRef { start_pos, char_shape_id };
        para(&mut core).char_shapes = vec![run(0, plain), run(end - 16, plain + 1), run(end - 8, 3), run(end - 8, plain + 1)];
        let (received, was) = (ReceivedLooks::of(&core), runs(&core));
        para(&mut core).char_shapes = vec![run(0, plain), run(end - 8, plain + 1), run(end, plain + 1)];
        assert_eq!(runs(&GuideLooks::new(&mut core, &received)), was);
        // 앞에 문단이 늘어 자리가 밀려도.
        core.document_mut().sections[0].paragraphs.insert(0, Paragraph::default());
        let held = GuideLooks::new(&mut core, &received);
        let now: Vec<_> = held.document().sections[0].paragraphs[1].char_shapes.iter().map(|c| (c.start_pos, c.char_shape_id)).collect();
        assert_eq!(now, was);
    }

    /// 받은 바이트로 나가는 구역은 두고 본다.
    #[test]
    fn the_guard_leaves_received_sections_alone() {
        let (mut core, was) = lost();
        core.document_mut().sections[0].raw_stream = Some(Vec::new());
        assert_eq!(runs(&GuideLooks::new(&mut core, &ReceivedLooks::default())), was);
    }

    /// 문단 끝을 넘은 구간과 아무 글자도 덮지 않는 같은 모양의 구간은 저장본에 나가지 않는다.
    #[test]
    fn runs_pushed_past_the_end_are_not_saved() {
        let (mut core, _) = lost();
        let p = para(&mut core);
        let slot = fields(p)[0];
        (range(p, slot).start_char_idx, range(p, slot).end_char_idx) = (3, 4);
        let (plain, last) = (p.char_shapes[0].char_shape_id, p.char_count - 1);
        p.char_shapes.push(CharShapeRef { start_pos: last + 8, char_shape_id: plain });
        p.char_shapes.push(CharShapeRef { start_pos: last + 9, char_shape_id: plain + 1 });
        let held = GuideLooks::new(&mut core, &ReceivedLooks::default());
        assert_eq!(runs(&held).last(), Some(&(last, plain + 1)));
        assert_eq!(runs(&held).iter().filter(|r| r.0 > last || r.1 == plain).count(), 1);
    }
}
