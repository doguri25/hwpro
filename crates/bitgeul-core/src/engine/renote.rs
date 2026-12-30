//! 각주나 미주, 또는 그 새 번호가 없어지거나 자리를 옮긴 뒤 남은 번호를 다시 세는 일(docs/dev/M5-글자리-넓히기.md 20절).
//!
//! 문단을 걸쳐 지우거나 표, 줄, 칸을 지우면 거기 달린 각주와 미주도 함께 사라진다. 그대로 두면 번호에 빈 곳이 나고, 번호를 다시 매긴 적이
//! 있는 구역이면 저장도 막힌다(`preserve::unit_check`). 새 번호로 시작하는 컨트롤이 사라져도 뒤의 번호가 앞에서 이어져야 한다. 넣기와
//! 지우기(`note_make.rs`)는 스스로 세므로 여기 오지 않는다.
//!
//! - 어느 명령이 그러는지 하나씩 적지 않는다. 처음 하는 명령(`DocEngine::exec_one`)과 다시 하는 명령(`history::again`)이 모두
//!   [`keeping`]을 지나고, 거기서 하기 앞뒤의 번호를 견준다. 그럴 수 없는 명령만 적어 두었다(`never`).
//! - 세는 것은 요청의 끝에 한 번이다([`recount`], 배치 끝).
//! - 번호를 다시 세면 그 문단 밖도 바뀐다. 그래서 그런 명령은 문서 사본으로 되돌린다. 없앨 만한 것이 닿는 문단에 있을 때만 미리 뜨고,
//!   해 보니 번호가 그대로면 버린다. 뒤의 명령은 그 사본이 함께 되돌린다(`Undo::Held`).
//! - 받은 때부터 번호가 우리 셈과 다른 구역(`EditJournal::counted`)에서는 아무것도 하지 않는다. 다만 뒤 구역의 번호를 다시 매긴 적이 있으면
//!   저장이 그 번호가 앞에서 이어지기를 요구하므로, 앞 구역의 마지막 번호를 바꾸는 요청은 되돌리고 거절한다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::edit::{self, positions_of, Applied};
use super::error::EngineError;
use super::journal::{EditJournal, Hold, NoteKind};
use super::note_make::Mark;
use super::picture::{visit_held, Held};
use super::{format, hold, note_make, zone, zone_make};
use crate::protocol::{EditCmd, TextPos};

const KINDS: [NoteKind; 2] = [NoteKind::Foot, NoteKind::End];

/// 각주나 미주, 그 새 번호를 없애지도 옮기지도 않는 명령: 넣기, 나누기, 잇기, 모양과 쪽. 여기 없는 명령은 그럴 수 있다고 본다.
fn never(cmd: &EditCmd) -> bool {
    let keeps = matches!(
        cmd,
        EditCmd::InsertText { .. }
            | EditCmd::InsertTextAfter { .. }
            | EditCmd::SplitParagraph { .. }
            | EditCmd::JoinWithPrevious { .. }
            | EditCmd::InsertPicture { .. }
            | EditCmd::SetPicture { .. }
            | EditCmd::ShapePicture { .. }
            | EditCmd::PictureCaption { .. }
            | EditCmd::SetBox { .. }
            | EditCmd::InsertZoneField { .. }
            | EditCmd::PageBreak { .. }
            | EditCmd::SetPageNumber { .. }
            | EditCmd::SetPage { .. }
            | EditCmd::TableMoveLine { .. }
            | EditCmd::TableFill { .. }
            | EditCmd::TableBorder { .. }
            | EditCmd::TableAlign { .. }
            | EditCmd::TablePad { .. }
            | EditCmd::TableTitle { .. }
            | EditCmd::TableSet { .. }
            | EditCmd::TableCaption { .. }
            | EditCmd::TableRowHeight { .. }
            | EditCmd::TableEqualize { .. }
    );
    keeps || format::is_look(cmd) || note_make::is_note_cmd(cmd) || zone_make::is_arrange(cmd)
}

/// 컨트롤이 각주나 미주, 그 새 번호이거나 어디엔가(표 칸, 글상자, 캡션) 품었는가.
fn holds(c: &Control) -> bool {
    let mut any = note_make::restarts(c);
    visit_held(std::slice::from_ref(c), &mut |h| any |= matches!(h, Held::Note(..)));
    any
}

/// 명령이 각주나 미주, 그 새 번호를 없애거나 옮길 수 있는가. 지우는 범위의 첫 문단과 끝 문단에 바로 달린 번호는 글을 지워도 남는다. 그
/// 문단들에서는 범위에 든 표 따위가 품은 것과 새 번호만 본다.
fn may_drop(core: &DocumentCore, cmd: &EditCmd) -> bool {
    let ends = edit::positions(cmd);
    let (false, Some(from), Some(to)) = (never(cmd), ends.first(), ends.last()) else { return false };
    let leaf = |p: &TextPos| p.cell.last().map_or(p.para, |s| s.para) as usize;
    let (first, last) = (leaf(from), leaf(to));
    let Some(paras) = zone::paragraphs(core, from).ok().and_then(|p| p.get(first..=last)) else { return false };
    let erases = matches!(cmd, EditCmd::DeleteRange { .. } | EditCmd::ReplaceRange { .. });
    let hit = |(i, p): (usize, &Paragraph)| {
        let i = i + first;
        let start = if i == first { from.offset as usize } else { 0 };
        let end = if i == last { to.offset as usize } else { usize::MAX };
        let whole = !erases || (first < i && i < last);
        let in_reach = |(c, at): (&Control, usize)| (whole || ((start..=end).contains(&at) && note_make::number_of(c).is_none())) && holds(c);
        !p.controls.is_empty() && p.controls.iter().zip(positions_of(p)).any(in_reach)
    };
    paras.iter().enumerate().any(hit)
}

/// 구역 `section`과 거기서 이어 세는 뒤 구역의 번호를 우리가 모두 세는가.
pub(super) fn ours(core: &DocumentCore, journal: &EditJournal, kind: NoteKind, section: u32) -> bool {
    note_make::reach(core, kind, section).into_iter().all(|s| journal.counted(s, kind))
}

/// 명령을 하기 전, 구역 `section`의 번호와 새 번호들.
struct Was {
    section: u32,
    marks: Vec<(NoteKind, Vec<Mark>)>,
    /// 우리가 세지 못하지만 다시 매긴 뒤 구역이 이어받는 종류와 그 마지막 번호.
    last: Vec<(NoteKind, u16)>,
}

impl Was {
    /// 명령이 각주나 미주를 없앨 수 있고 그 번호를 우리가 세거나 뒤 구역이 이어받으면.
    fn of(core: &DocumentCore, journal: &EditJournal, cmd: &EditCmd) -> Option<Was> {
        if !may_drop(core, cmd) {
            return None;
        }
        let section = edit::start_pos(cmd).section;
        let (ours, others): (Vec<_>, Vec<_>) = KINDS.into_iter().partition(|kind| ours(core, journal, *kind, section));
        let marks: Vec<_> = ours.into_iter().map(|kind| (kind, note_make::marks(core, kind, section))).collect();
        let led = others.into_iter().filter(|kind| note_make::leads(core, journal, *kind, section));
        let last: Vec<_> = led.map(|kind| (kind, note_make::last_before(core, kind, section as usize + 1))).collect();
        (!marks.is_empty() || !last.is_empty()).then_some(Was { section, marks, last })
    }

    /// 번호나 새 번호가 달라진 종류들.
    fn changed(&self, core: &DocumentCore) -> Vec<NoteKind> {
        self.marks.iter().filter(|(kind, was)| note_make::marks(core, *kind, self.section) != *was).map(|(kind, _)| *kind).collect()
    }

    /// 뒤 구역이 이어받는 마지막 번호가 달라진 종류들. 배치 끝에서 셀 수 없는 것으로 남아 요청을 되돌린다.
    fn moved(&self, core: &DocumentCore) -> Vec<NoteKind> {
        self.last.iter().filter(|(kind, was)| note_make::last_before(core, *kind, self.section as usize + 1) != *was).map(|(kind, _)| *kind).collect()
    }
}

/// 명령 하나를 `run`으로 한다. 각주나 미주가 없어지거나 자리를 옮겼으면 배치 끝에 다시 셀 구역으로 적고, 되돌리기를 하기 전 사본으로 바꾼다.
pub(crate) fn keeping<T>(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    run: impl FnOnce(&mut DocumentCore, &mut EditJournal) -> Result<(Applied, T), EngineError>,
) -> Result<(Applied, T), EngineError> {
    let Some(was) = Was::of(core, journal, cmd) else { return run(core, journal) };
    // 앞의 명령이 이미 떴거나 이 명령이 스스로 뜬다(`hold`).
    let covered = journal.held() == Hold::All || journal.plan() == Hold::All;
    let copy = (!covered && !was.marks.is_empty()).then(|| hold::copy(core, journal));
    let mut done = run(core, journal);
    let changed = if done.is_ok() { was.changed(core) } else { Vec::new() };
    if let Some(copy) = copy {
        match &mut done {
            Ok((a, _)) if !changed.is_empty() => {
                let own = std::mem::replace(&mut a.undo, copy);
                edit::discard_undo(core, &own);
                journal.hold(Hold::All);
            }
            _ => edit::discard_undo(core, &copy),
        }
    }
    let moved = if done.is_ok() { was.moved(core) } else { Vec::new() };
    journal.recount.extend(changed.into_iter().chain(moved).map(|kind| (was.section, kind)));
    done
}

/// 적어 둔 구역부터 번호를 다시 센다. 배치 끝에서 부른다. 셀 수 없으면 적어 둔 것을 남긴다: 그 요청은 되돌린다(`DocEngine::apply`).
pub(super) fn recount(core: &mut DocumentCore, journal: &mut EditJournal) {
    let todo = std::mem::take(&mut journal.recount);
    if todo.is_empty() {
        return;
    }
    // 구역을 통째로 다시 조판한다.
    journal.watch.lose();
    for kind in KINDS {
        let mut reached: Vec<u32> = Vec::new();
        for (s, _) in todo.iter().filter(|(_, k)| *k == kind) {
            if reached.contains(s) {
                continue;
            }
            if !ours(core, journal, kind, *s) {
                journal.recount.insert((*s, kind));
                continue;
            }
            let reach = note_make::reach(core, kind, *s);
            if let Err(e) = note_make::renumber(core, journal, kind, &reach) {
                eprintln!("빛글: 지운 뒤 번호 다시 세기 실패: {}", e.detail);
                journal.recount.insert((*s, kind));
            }
            reached.extend(reach);
        }
    }
}
