//! 되돌리기·다시 하기(우리 명령 기록, 계획서 "편집 모형"·T5).
//!
//! 부르는 쪽(`DocEngine`, `engine/mod.rs`)의 약속:
//! - `apply`는 명령을 모두 실행하고 `end_batch_native`까지 마친 뒤 `record`를 부른다.
//!   `before`/`after`는 요청이 건드린 구역들의 편집 지도 사본(실행 전/후), `caret_before`는 첫 명령의 시작 위치.
//!   아무것도 바꾸지 않은 요청(모두 할 일 없는 명령)은 기록하지 않는다.
//! - `undo`/`redo`는 `DocEngine`이 조합 칸을 비우고 `begin_batch_native`를 연 **안에서** 부르고,
//!   돌아오면 `end_batch_native` → (Some이거나 Err이면) `after_change()`를 한다. 그래서 여기서는
//!   배치를 열거나 닫지 않고 `after_change`도 부르지 않는다. 기록이 비었으면(`len()`이 0) 배치를 열지 않고
//!   바로 `None`으로 답한다.
//! - 지도와 글자처럼 놓인 표의 높이(`host_row.rs`): 역연산 실행(`edit::exec_undo`) 뒤 `group.before.restore`(undo) /
//!   `journal.restore(&group.after)`(redo)로 맞춘다(`exec_undo`는 지도를 정확히 되살리지 못한다).
//! - 기록에서 빠지는 `Undo::Fragment`·`Undo::PicRestore`(그림 명령 전 조각)·`Undo::Snapshot`(표 명령 전 문서 사본, M3e)은
//!   `edit::discard_undo`로 rhwp 저장소에서 버린다.
//! - 문서 사본은 문서를 통째로 복제하므로 사본 수 상한을 문서 크기로 정한다(`snapshot_cap`). 넘으면 조각 상한과 같이
//!   가장 오래된 묶음부터 버린다.
//! - 명령을 다시 실행할 때(다시 하기, 실패 뒤 다시 맞추기)는 `picture::exec_cmd`를 쓴다(그림 넣기는 그림 표의 바이트를 쓴다).
//!   그래서 `undo`·`redo`는 그림 표(`pics`)를 받는다.
//!
//! 조각의 수명: 되돌릴 묶음(`undo`)의 `Undo::Fragment`·`Undo::PicRestore`만 rhwp 저장소에 살아 있다. 되돌리면
//! `restore_delete_fragment_native`가 조각을 소비하므로, 다시 할 묶음(`redo`)이 들고 있는 조각 번호는
//! 이미 없는 것이다(버려도 해가 없다). 다시 하기는 앞 명령을 새로 실행하므로 조각도 새로 잡힌다.
//! rhwp 조각 번호는 늘기만 해서 지난 번호를 버려도 새 것을 건드리지 않는다.
//!
//! 실패 뒤처리(계획서: "그 묶음을 버리고 `EDIT_FAILED`"):
//! - 다시 하기 도중 실패: 이미 다시 한 명령을 거꾸로 되돌리고 지도를 `before`로 맞춘다. 그 묶음과
//!   그 아래 다시 할 묶음(이 묶음 뒤 상태를 전제로 한다)을 버린다. 되돌릴 묶음은 그대로 쓸 수 있다.
//! - 되돌리기 도중 실패: 이미 되돌린 명령을 다시 실행해 묶음 뒤 상태로 맞추고 지도를 `after`로 맞춘다.
//!   이 묶음을 되돌릴 수 없으면 그 아래 묶음도 차례(LIFO)상 되돌릴 수 없으므로 기록을 모두 버린다.
//! - 위 맞추기마저 실패하면 기록을 모두 버린다(지도는 역연산이 따라간 데까지 둔다).
//! - 버리는 묶음의 조각은 모두 `discard`한다(누수 없음).

use rhwp::DocumentCore;

use super::deco;
use super::edit::{self, Applied, Undo};
use super::error::EngineError;
use super::format;
#[cfg(feature = "testkit")]
use super::format::Saves;
use super::held;
use super::hold;
use super::host_row::Before;
use super::journal::{EditJournal, JournalSnapshot};
use super::picture::exec_cmd;
use super::picture_store::PictureStore;
use super::quick;
use super::renote;
use super::rich::{Carry, NextLook};
use super::seam::{self, Seam};
use super::spill::{self, Spilt};
use crate::protocol::{CaretSpot, ControlShift, EditCmd, ErrorCode, PicName, TextPos};

pub const UNDO_MAX_GROUPS: usize = 200;
pub const UNDO_MAX_FRAGMENTS: usize = 32;
pub const COALESCE_MS: u64 = 1000;

/// 되돌리기 기록의 문서 사본에 쓸 메모리 어림 상한(M3e).
pub const UNDO_SNAPSHOT_BUDGET: usize = 256 << 20;
pub const UNDO_SNAPSHOTS_MIN: usize = 2;
/// rhwp 사본 저장소 상한(`MAX_SNAPSHOTS = 100`)보다 작다.
pub const UNDO_SNAPSHOTS_MAX: usize = 32;

/// 사본 하나가 `copy` 바이트(`weigh::copy_of`)인 문서에서 되돌리기 기록이 들 수 있는 문서 사본 수.
/// 8MB까지는 32개, 32MB는 8개, 128MB부터는 2개다.
pub fn snapshot_cap(copy: usize) -> usize {
    (UNDO_SNAPSHOT_BUDGET / copy.max(1)).clamp(UNDO_SNAPSHOTS_MIN, UNDO_SNAPSHOTS_MAX)
}

#[derive(Debug)]
pub(crate) struct UndoStack {
    undo: Vec<Group>,
    redo: Vec<Group>,
    /// 다음 기록을 앞 묶음에 붙이지 않는가: 마지막 동작이 되돌리기·다시 하기였거나 다른 채울 곳으로 옮겨 갔다.
    parted: bool,
    /// 되돌릴 묶음이 들 수 있는 문서 사본 수(`snapshot_cap`).
    snapshot_cap: usize,
    /// 조각이나 사본이 한도를 넘어 버린 되돌릴 묶음 수. 화면에 말할 때까지 모은다(`take_forgot`).
    forgot: u32,
    /// 시험용: 다음 undo/redo에서 명령 n개를 처리한 뒤 실패를 흉내 낸다(한 번만).
    #[cfg(test)]
    fail_after: Option<usize>,
}

#[derive(Debug)]
pub(crate) struct Group {
    pub items: Vec<Applied>,
    pub before: Before,
    pub after: JournalSnapshot,
    pub caret_before: TextPos,
    pub last_ms: u64,
    /// 커서를 지키는 묶음(`held.rs`).
    pub held: bool,
    /// 서식까지 붙인 묶음이면 이어 칠 글의 자리와 모양. 이런 묶음은 앞뒤 어느 것과도 합치지 않는다.
    pub next: Option<NextLook>,
    /// 고른 글을 지우며 시작한 묶음이면 번호의 어느 쪽에서부터 골랐는가(`note_make::chosen_side`). 기록에는 빈 넣기가 남지 않아 따로 적는다.
    pub chosen: Option<Option<u32>>,
    /// 앞 묶음에서 물려받은 `next`: 붙인 뒤 친 글을 지우고 그 자리로 돌아와도 이어 칠 모양을 안다. `record`가 정한다.
    pub carry: Option<Carry>,
    /// 요청이 시작하는 명령의 차례와 그때 이어 넣던 자리(`seam.rs`). 요청 사이에 잊은 것(누르기)을 다시 하기도 잊는다.
    /// `record`가 적는다.
    pub starts: Vec<(usize, Option<Seam>)>,
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::with_snapshot_cap(UNDO_SNAPSHOTS_MAX)
    }
}

impl Group {
    fn fragments(&self) -> usize {
        self.items.iter().filter(|a| matches!(a.undo, Undo::Fragment { .. } | Undo::PicRestore { .. })).count()
    }

    fn snapshots(&self) -> usize {
        self.items.iter().filter(|a| matches!(a.undo, Undo::Snapshot { .. })).count()
    }

    fn all_inserts(&self) -> bool {
        all_inserts(&self.items)
    }

    fn look(&self) -> Option<&NextLook> {
        self.next.as_ref().or(self.carry.as_ref().map(|c| &c.look))
    }

    /// 서식까지 붙인 바로 뒤의 자리를 떠나지 않았는가(`Carry::stays`).
    fn stays(&self) -> bool {
        self.next.is_some() || self.carry.as_ref().is_some_and(|c| c.stays)
    }

    /// 머리말·꼬리말을 만들고(`MakeZone`) 거기에 이어 친 글뿐인가.
    fn made_zone(&self) -> bool {
        self.made_page().is_some() && all_inserts(&self.items[1..])
    }

    fn made_page(&self) -> Option<u32> {
        match self.items.first()?.forward {
            EditCmd::MakeZone { page, .. } => Some(page),
            _ => None,
        }
    }
}

/// 이어 친 글인가: 넣기만, 또는 넣기 바로 뒤에 그 넣은 글만 덮는 글자 모양(다음 글 모양, T15)이 붙은 것. 꾸밈과 다른 값이 섞인 다음
/// 글 모양은 모양 기록 둘이 된다(`deco::split`).
/// 넣은 글 밖을 덮거나 넣기 없이 온 모양 명령, 그 밖의 명령이 섞이면 아니다.
fn all_inserts(items: &[Applied]) -> bool {
    // 바로 앞 넣기가 넣은 범위(같은 그릇, 글자 순번). 모양 명령이 둘일 수 있다(서식까지 붙인 뒤에 칠 글의 모양과 다음 글 모양).
    let mut last: Option<(&TextPos, u32)> = None;
    items.iter().all(|a| match &a.forward {
        EditCmd::InsertText { at, text } | EditCmd::InsertTextAfter { at, text, .. } => {
            last = Some((at, text.chars().count() as u32));
            // 줄 나눔은 이어 친 글에서 따로 되돌아간다(문단 나누기처럼).
            text != super::edit::LINE_BREAK
        }
        EditCmd::FormatChars { start, end, .. } => last.is_some_and(|(at, n)| {
            start == at && *end == TextPos { offset: at.offset.saturating_add(n), ..at.clone() }
        }),
        _ => false,
    })
}

/// 앞에서 지운 자리에 이어서 지우는가: 모두 글자 하나를 지운 것이고, 새것이 앞의 자리에서 끝나거나(Backspace) 시작한다(Delete).
/// 낱말이나 고른 글을 지운 것은 저마다 되돌린다.
fn erases_on(top: &[Applied], items: &[Applied]) -> bool {
    fn range(a: &Applied) -> Option<(&TextPos, &TextPos)> {
        match &a.forward {
            EditCmd::DeleteRange { from, to } if (from.para, &from.cell, from.offset + 1) == (to.para, &to.cell, to.offset) => Some((from, to)),
            _ => None,
        }
    }
    let [new] = items else { return false };
    let Some((from, to)) = range(new) else { return false };
    top.iter().all(|a| range(a).is_some()) && top.last().and_then(range).is_some_and(|(last, _)| last == to || last == from)
}

/// 묶음의 `i`번 명령을 다시 한다.
fn again(core: &mut DocumentCore, journal: &mut EditJournal, pics: &PictureStore, group: &Group, i: usize) -> Result<Applied, EngineError> {
    if let Some((_, seam)) = group.starts.iter().find(|(k, _)| *k == i) {
        journal.start_seam(seam.clone());
    }
    seam::meet_front(core, journal, &group.items[i].forward, group.items[i + 1..].iter().map(|a| &a.forward));
    let cmd = &group.items[i].forward;
    renote::keeping(core, journal, cmd, |core, journal| Ok((exec_cmd(core, journal, pics, cmd)?, ()))).map(|(a, ())| a)
}

fn discard_items(core: &mut DocumentCore, items: &[Applied]) {
    for a in items {
        edit::discard_undo(core, &a.undo);
    }
}

fn discard_groups(core: &mut DocumentCore, groups: Vec<Group>) {
    for g in groups {
        discard_items(core, &g.items);
    }
}

/// 실패는 늘 `EDIT_FAILED`로 답한다(칸 길의 `BAD_POSITION` 등도 여기서는 편집 실패다).
fn as_edit_failed(e: EngineError) -> EngineError {
    if e.code == ErrorCode::EditFailed {
        e
    } else {
        EngineError::edit_failed(format!("되돌리기 기록: {}", e.detail))
    }
}

impl UndoStack {
    /// 빈 기록. 문서 사본은 `cap`개까지 든다.
    pub(crate) fn with_snapshot_cap(cap: usize) -> Self {
        UndoStack {
            undo: Vec::new(),
            redo: Vec::new(),
            parted: false,
            snapshot_cap: cap,
            forgot: 0,
            #[cfg(test)]
            fail_after: None,
        }
    }

    /// 사본 수 상한을 바꾸고 지금 기록에 맞춘다(넘치면 오래된 묶음을 버린다).
    #[cfg(feature = "testkit")]
    pub(crate) fn set_snapshot_cap(&mut self, core: &mut DocumentCore, cap: usize) {
        self.snapshot_cap = cap;
        self.enforce_limits(core);
    }

    /// 기록(되돌릴 묶음, 다시 할 묶음 차례)이 든 문서 사본 번호들.
    #[cfg(feature = "testkit")]
    pub(crate) fn snapshot_ids(&self) -> Vec<u32> {
        self.undo
            .iter()
            .chain(self.redo.iter())
            .flat_map(|g| g.items.iter())
            .filter_map(|a| match a.undo {
                Undo::Snapshot { id, .. } => Some(id),
                _ => None,
            })
            .collect()
    }

    /// 되돌리기·다시 하기 기록의 `InsertPicture`가 가리키는 그림 이름(그림 표가 늘 둔다, M3c).
    pub(crate) fn picture_names(&self) -> impl Iterator<Item = &PicName> {
        self.undo.iter().chain(self.redo.iter()).flat_map(|g| g.items.iter()).filter_map(|a| match &a.forward {
            EditCmd::InsertPicture { name, .. } => Some(name),
            _ => None,
        })
    }

    /// 요청 하나(실행한 명령들, `last_ms`는 지금)를 기록한다. 새 기록은 다시 할 묶음을 비운다(그 조각은 버림).
    /// 연달아 친 글자(모두 넣기 — 그 글만 덮는 글자 모양이 붙어도 된다, 이어진 자리, `COALESCE_MS` 안)는 앞 묶음에 붙인다.
    /// 만든 머리말·꼬리말에 바로 이어 친 글은 시간과 상관없이 만든 것과 한 묶음이다(N5: 되돌리기 한 번에 함께 사라진다).
    /// 연달아 하나씩 지운 글자(한 문단, 이어진 자리, `COALESCE_MS` 안)도 한 묶음이다. 컨트롤이 든 문단은 지울 때마다 문단 조각을 잡는데, 묶음의
    /// 첫 조각이 문단을 통째로 되살리므로 나머지는 버린다. 누르고 있는 Backspace가 조각 한도를 채워 앞의 기록을 밀어내지 않는다.
    /// 서식까지 붙인 것(`next`)은 합치지 않는다: 치자마자 붙여도 되돌리면 붙인 것만 사라진다.
    /// 한도(`UNDO_MAX_GROUPS`, `UNDO_MAX_FRAGMENTS`)를 넘으면 가장 오래된 묶음부터 버린다. 방금 넣은 묶음은 버리지 않는다.
    pub fn record(&mut self, core: &mut DocumentCore, mut new: Group) {
        if new.items.is_empty() {
            return;
        }
        new.carry = self.carried(&new);
        let redo = std::mem::take(&mut self.redo);
        discard_groups(core, redo);

        // 문서 사본을 든 것(각주나 미주가 사라져 번호를 다시 센 것)은 앞 묶음의 조각이 되살리지 못한다.
        let coalesce = !self.parted
            && new.next.is_none()
            && new.snapshots() == 0
            && self.undo.last().is_some_and(|top| {
                let soon = new.last_ms.saturating_sub(top.last_ms) <= COALESCE_MS;
                let typed_on = || {
                    new.all_inserts()
                        && (top.made_zone() || (top.all_inserts() && soon))
                        && top.items.last().map(|a| &a.caret) == Some(&edit::start_pos(&new.items[0].forward))
                };
                top.next.is_none() && ((soon && !top.held && erases_on(&top.items, &new.items)) || typed_on())
            });
        self.parted = false;
        match self.undo.last_mut() {
            Some(top) if coalesce => {
                if matches!(top.items[0], Applied { forward: EditCmd::DeleteRange { .. }, undo: Undo::Fragment { .. }, .. }) {
                    discard_items(core, &new.items);
                    new.items.iter_mut().for_each(|a| a.undo = Undo::Held);
                }
                top.starts.push((top.items.len(), new.before.seam().cloned()));
                top.items.extend(new.items);
                spill::absorb(&mut top.before.spilt, new.before.spilt);
                (top.after, top.carry) = (new.after, new.carry);
                top.last_ms = new.last_ms;
            }
            _ => {
                new.starts = vec![(0, new.before.seam().cloned())];
                self.undo.push(new);
            }
        }
        self.enforce_limits(core);
    }

    /// 다음에 친 글을 앞 묶음에 붙이지 않는다. 글 자리는 같아도 다른 곳에 친 것이다(이름표를 치고 바로 옆 틀로 옮겨 간 값).
    pub(crate) fn part(&mut self) {
        self.parted = true;
    }

    /// 방금 되돌린(`redo`면 다시 한) 묶음이 커서를 지키는 것이면, 그 전에 `spot`에 있던 커서가 이제 있을 자리. `shifts`는 그 일이 민
    /// 컨트롤 순번이다.
    pub(crate) fn held_caret(&self, redo: bool, spot: &CaretSpot, shifts: &[ControlShift]) -> Option<CaretSpot> {
        let g = if redo { self.undo.last() } else { self.redo.last() }.filter(|g| g.held)?;
        let cmds = g.items.iter().map(|a| &a.forward);
        Some(if redo { held::follow(spot, cmds, shifts, false) } else { held::follow(spot, cmds.rev(), shifts, true) })
    }

    /// 앞의 답 뒤로 메모리 때문에 버린 되돌릴 묶음 수. 묶음이 많아(`UNDO_MAX_GROUPS`) 밀려난 것은 세지 않는다.
    pub(crate) fn take_forgot(&mut self) -> u32 {
        std::mem::take(&mut self.forgot)
    }

    /// 서식까지 붙인 바로 뒤가 `at`이고 그 자리를 떠나지 않았으면(`Carry::stays`), 거기에 칠 글의 모양.
    pub(super) fn next_look(&self, at: &TextPos) -> Option<&NextLook> {
        let top = self.undo.last().filter(|g| g.stays())?;
        top.look().filter(|n| n.at == *at)
    }

    /// `next_look`과 같되, 붙인 바로 뒤의 글을 골라 지우고 그 자리에 넣는 요청의 것.
    pub(super) fn look_over(&self, from: &TextPos) -> Option<&NextLook> {
        self.undo.last()?.look().filter(|n| n.at == *from)
    }

    /// 새 묶음 `new`가 맨 위 묶음에서 물려받을 이어 칠 모양.
    fn carried(&self, new: &Group) -> Option<Carry> {
        let top = self.undo.last()?;
        let look = top.look().filter(|_| new.next.is_none())?;
        let (was, first, last) = (&top.items.last()?.caret, &new.items.first()?.forward, &new.items.last()?.caret);
        let start = edit::start_pos(first);
        // 다른 데서 쓰다가 돌아와 앞 글자의 모양으로 이은 것이면 그 뒤도 그 모양을 잇는다.
        let erases = matches!(first, EditCmd::DeleteRange { .. } | EditCmd::DropNote { .. } | EditCmd::DropEndnote { .. });
        let kept = start != look.at || erases || top.stays();
        if !kept || !new.items.iter().enumerate().all(|(k, a)| look.survives(k, &a.forward)) {
            return None;
        }
        // 번호 뒤에서 나누는 것(화면의 `behindNote`)은 빈칸을 지우며 끝나지만 커서는 새 문단에 있다.
        let splits = new.items.iter().any(|a| matches!(a.forward, EditCmd::SplitParagraph { .. }));
        // 그 자리에 단 각주나 미주를 이어 쓰는 것은 떠난 것이 아니다. 머리말이나 표 칸, 다른 각주로 간 것은 떠난 것이다.
        let makes = matches!(first, EditCmd::MakeNote { .. } | EditCmd::MakeEndnote { .. }) && start == look.at;
        let writes = look.hung(was).is_some_and(|c| [&start, last].iter().all(|p| look.hung(p) == Some(c)));
        let stays = (*last == look.at && !splits) || (top.stays() && (makes || writes));
        Some(Carry { look: look.clone(), stays })
    }

    /// 한도를 넘으면 가장 오래된 되돌릴 묶음부터 버린다(조각·사본은 `discard`). 마지막 묶음은 혼자 한도를 넘어도 남긴다: 방금 한
    /// 일을 되돌릴 수 없으면 안 된다.
    fn enforce_limits(&mut self, core: &mut DocumentCore) {
        while self.undo.len() > 1 {
            let heavy = self.fragments() > UNDO_MAX_FRAGMENTS || self.snapshots() > self.snapshot_cap;
            if !heavy && self.undo.len() <= UNDO_MAX_GROUPS {
                break;
            }
            self.forgot += u32::from(heavy);
            let oldest = self.undo.remove(0);
            discard_items(core, &oldest.items);
        }
    }

    /// 기록을 모두 버린다(조각도).
    fn clear_all(&mut self, core: &mut DocumentCore) {
        let undo = std::mem::take(&mut self.undo);
        let redo = std::mem::take(&mut self.redo);
        discard_groups(core, undo);
        discard_groups(core, redo);
    }

    /// 시험 고리: 명령 `k`개를 처리한 뒤 실패를 흉내 낼 때인가.
    #[cfg(test)]
    fn injected_failure(&mut self, k: usize) -> Option<EngineError> {
        match self.fail_after {
            Some(n) if k >= n => {
                self.fail_after = None;
                Some(EngineError::edit_failed("시험 고리: 되돌리기 실패 흉내"))
            }
            _ => None,
        }
    }

    #[cfg(not(test))]
    #[inline]
    fn injected_failure(&mut self, _k: usize) -> Option<EngineError> {
        None
    }

    /// 마지막 되돌릴 묶음이 머리말·꼬리말을 만들었으면 그때 보던 쪽.
    pub fn made_page(&self) -> Option<u32> {
        self.undo.last()?.made_page()
    }

    /// 다음에 되돌릴(`redo`면 다시 할) 묶음이 글을 건드리지 않는가(`EditResult.keep_caret`).
    pub fn next_keeps_caret(&self, redo: bool) -> bool {
        let next = if redo { self.redo.last() } else { self.undo.last() };
        next.is_some_and(|g| {
            g.items.iter().all(|a| matches!(a.forward, EditCmd::SetPageNumber { .. }) || edit::keeps_caret(&a.forward))
        })
    }

    /// 다음에 되돌릴(`redo`면 다시 할) 묶음의 명령들.
    pub fn next_cmds(&self, redo: bool) -> impl Iterator<Item = &EditCmd> {
        let next = if redo { self.redo.last() } else { self.undo.last() };
        next.into_iter().flat_map(|g| &g.items).map(|a| &a.forward)
    }

    /// 다음에 되돌린(`redo`면 다시 한) 뒤 커서를 정하는 명령: 그 묶음의 첫(마지막) 명령.
    pub fn next_edge(&self, redo: bool) -> Option<&EditCmd> {
        let edge = if redo { self.redo.last()?.items.last() } else { self.undo.last()?.items.first() };
        edge.map(|a| &a.forward)
    }

    /// 다음에 되돌릴 묶음이 고른 글을 지우며 시작했으면 어느 쪽에서부터 골랐는가(`Group::chosen`).
    pub fn next_chosen(&self) -> Option<Option<u32>> {
        self.undo.last()?.chosen
    }

    /// 다음에 다시 할 묶음이 용지를 바꾸는가.
    pub fn redo_sets_page(&self) -> bool {
        self.redo.last().is_some_and(|g| g.items.iter().any(|a| matches!(a.forward, EditCmd::SetPage { .. })))
    }

    /// 묶음 하나를 되돌린다. 할 것이 없으면 `None`. 돌려주는 커서는 그 묶음의 `caret_before`.
    pub fn undo(
        &mut self,
        core: &mut DocumentCore,
        journal: &mut EditJournal,
        pics: &PictureStore,
    ) -> Result<Option<TextPos>, EngineError> {
        let Some(group) = self.undo.pop() else {
            return Ok(None);
        };
        self.parted = true;
        journal.redraw_once(group.items.iter().all(|a| matches!(a.undo, Undo::Restyle { .. })));
        // 여기부터 뒤가 되돌린 명령이다. 앞의 것이 되살리거나(`Undo::Held`) 덮어쓸 것(`edit::overwritten`)은 건너뛰고 그것과 함께
        // 되돌린다.
        let mut undone = group.items.len();
        for (k, a) in group.items.iter().rev().enumerate() {
            let i = group.items.len() - 1 - k;
            let step = match self.injected_failure(k) {
                Some(e) => Err(e),
                None if a.undo == Undo::Held || (i > 0 && edit::overwritten(&a.undo, &group.items[i - 1].undo)) => continue,
                None => edit::exec_undo(core, journal, &a.undo).map(drop),
            };
            if let Err(e) = step {
                // 되돌린 명령을 다시 실행해 묶음 뒤 상태로 맞춘다.
                let mut ok = true;
                journal.watch = group.before.watch(core, group.items[undone..].iter().map(|a| &a.forward));
                for i in undone..group.items.len() {
                    journal.watch.see(core, &group.items[i].forward);
                    match again(core, journal, pics, &group, i) {
                        Ok(again) => edit::discard_undo(core, &again.undo),
                        Err(re) => {
                            eprintln!("빛글: 되돌리기 실패 뒤 다시 맞추기 실패: {}", re.detail);
                            ok = false;
                            break;
                        }
                    }
                }
                if ok {
                    journal.restore(&group.after);
                }
                discard_items(core, &group.items);
                self.clear_all(core);
                return Err(as_edit_failed(e));
            }
            undone = i;
        }
        group.before.restore(core, journal);
        let caret = group.caret_before.clone();
        self.redo.push(group);
        Ok(Some(caret))
    }

    /// 되돌린 묶음 하나를 다시 한다. 할 것이 없으면 `None`. 앞 명령을 새로 실행하므로 역연산(조각)도
    /// 새로 잡힌다. 돌려주는 커서는 마지막 명령의 결과 커서이고, 서식까지 붙인 것이면 붙인 글 뒤다.
    pub fn redo(
        &mut self,
        core: &mut DocumentCore,
        journal: &mut EditJournal,
        pics: &PictureStore,
    ) -> Result<Option<TextPos>, EngineError> {
        let Some(group) = self.redo.pop() else {
            return Ok(None);
        };
        self.parted = true;
        journal.watch = group.before.watch(core, group.items.iter().map(|a| &a.forward));
        journal.set_plan(hold::plan(core, group.items.iter().map(|a| &a.forward)));
        journal.redraw_once(group.items.iter().all(|a| deco::only(&a.forward)));
        journal.set_quick(quick::fits(journal, group.items.iter().map(|a| &a.forward)));
        let mut fresh: Vec<Applied> = Vec::with_capacity(group.items.len());
        let looks_at = |core: &DocumentCore, k: usize| format::run_of_looks(core, group.items[k..].iter().map(|a| &a.forward));
        // 넣은 글에 입힌 모양들은 처음처럼 한 번에 입힌다. 모양으로 시작하는 묶음은 있던 글에 입힌 것이다(`PasteFormat`).
        let typed = looks_at(core, 0) == 0;
        let mut k = 0;
        while k < group.items.len() {
            let looks = if typed { looks_at(core, k) } else { 0 };
            let run = &group.items[k..k + looks.max(1)];
            let stop = (0..run.len()).find_map(|i| Some((i, self.injected_failure(k + i)?)));
            run.iter().for_each(|a| journal.watch.see(core, &a.forward));
            let step = match stop {
                stop if looks > 0 => redo_looks(core, journal, run, stop.map(|(i, _)| i)),
                Some((_, e)) => Err(e),
                None => again(core, journal, pics, &group, k).map(|a| vec![a]),
            };
            k += run.len();
            match step {
                Ok(applied) if group.next.is_some() => applied.into_iter().for_each(|a| format::gather(&mut fresh, a)),
                Ok(applied) => fresh.extend(applied),
                Err(e) => {
                    // 다시 한 명령을 거꾸로 되돌려 다시 하기 전 상태로 맞춘다.
                    let undone = edit::undo_all(core, journal, &fresh);
                    if let Err(ue) = &undone {
                        eprintln!("빛글: 다시 하기 실패 뒤 되돌리기 실패: {}", ue.detail);
                    }
                    discard_items(core, &fresh);
                    discard_items(core, &group.items);
                    if undone.is_ok() {
                        group.before.restore(core, journal);
                        let rest = std::mem::take(&mut self.redo);
                        discard_groups(core, rest);
                    } else {
                        self.clear_all(core);
                    }
                    return Err(as_edit_failed(e));
                }
            }
        }
        // 늘인 표는 배치 끝에서 다시 한 명령의 앞 상태부터 새로 셈한다(`host_row`).
        let grown = std::mem::take(&mut journal.grown);
        journal.restore(&group.after);
        journal.grown = grown;
        // 서식까지 붙인 것은 마지막에 입힌 모양이 붙인 글 가운데에서 끝날 수 있다.
        let end = group.next.as_ref().map(|n| &n.at).or(fresh.last().map(|a| &a.caret));
        let caret = end.unwrap_or(&group.caret_before).clone();
        // 옛 역연산의 조각은 되돌릴 때 이미 소비됐다(버려도 해가 없다). 새로 잡은 것을 둔다.
        discard_items(core, &group.items);
        self.undo.push(Group { items: fresh, ..group });
        self.enforce_limits(core);
        Ok(Some(caret))
    }

    /// 방금 다시 한 묶음이 쪽을 넘겨 다시 접은 줄들의 앞 모습(`spill.rs`). 되돌린 뒤에는 비어 있다.
    pub(crate) fn keep_spilt(&mut self, spilt: Vec<Spilt>) {
        if let Some(top) = self.undo.last_mut() {
            spill::absorb(&mut top.before.spilt, spilt);
        }
    }

    /// 방금 되돌린 묶음(다시 할 묶음의 맨 위)을 기록에서 뺀다(그려 볼 수 없는 그림 넣기를 거둘 때, M3c).
    pub(crate) fn drop_redo_top(&mut self, core: &mut DocumentCore) {
        if let Some(g) = self.redo.pop() {
            discard_items(core, &g.items);
        }
    }

    /// (되돌릴 묶음 수, 다시 할 묶음 수).
    pub fn len(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }

    /// 시험용: `DocEngine::look_copies_for_test`.
    #[cfg(feature = "testkit")]
    pub fn look_copies(&self) -> (usize, usize) {
        let looks = self.undo.last().into_iter().flat_map(|g| &g.items).filter_map(|a| if let Undo::Restyle { saves } = &a.undo { Some(saves) } else { None });
        let mut own: Vec<&Saves> = looks.collect();
        own.dedup_by(|a, b| a.shares(b));
        let hosts: Vec<usize> = own.iter().filter_map(|s| s.copied()).collect();
        (hosts.len(), hosts.iter().sum())
    }

    /// 기록이 들고 있는(rhwp 저장소에 살아 있는) 문단 조각 수. 되돌릴 묶음의 것만 센다.
    pub fn fragments(&self) -> usize {
        self.undo.iter().map(Group::fragments).sum()
    }

    /// 되돌릴 묶음이 든 문서 사본 수(M3e). 다시 할 묶음의 사본은 되돌릴 때 이미 소비됐다.
    pub fn snapshots(&self) -> usize {
        self.undo.iter().map(Group::snapshots).sum()
    }
}

/// 넣은 글에 잇달아 입힌 모양들을 다시 한 번에 입힌다(잠긴 문단은 처음 할 때 이미 걸렀다).
fn redo_looks(core: &mut DocumentCore, journal: &mut EditJournal, run: &[Applied], stop: Option<usize>) -> Result<Vec<Applied>, EngineError> {
    let cmds = run.iter().map(|a| Ok((&a.forward, format::targets(core, &a.forward)?)));
    let runs = cmds.collect::<Result<Vec<_>, EngineError>>()?;
    format::close(core, journal)?;
    let ready = hold::before_run(core, journal, run.iter().map(|a| &a.forward))?;
    let mut done = format::exec_looks(core, journal, &runs, stop);
    match &mut done {
        Ok(applied) => ready.done(core, journal, applied),
        Err(_) => ready.failed(core, journal),
    }
    done
}

/// 공개 API로 닿지 않는 것(묶음·조각 수, 되돌리기·다시 하기 도중 실패)을 엔진 안에서 본다.
/// 통합 시험은 `tests/history.rs`.
#[cfg(all(test, feature = "testkit"))]
mod tests {
    use super::*;
    use crate::engine::journal::Hold;
    use crate::engine::DocEngine;
    use crate::testkit::{edit_fixture, EditFixture};

    fn plain() -> DocEngine {
        DocEngine::open(&edit_fixture(EditFixture::Plain { pages: 3 })).expect("열기")
    }

    fn pos(para: u32, offset: u32) -> TextPos {
        TextPos { section: 0, para, offset, cell: Vec::new() }
    }

    fn insert(para: u32, offset: u32, text: &str) -> EditCmd {
        EditCmd::InsertText { at: pos(para, offset), text: text.to_string() }
    }

    fn delete(from: (u32, u32), to: (u32, u32)) -> EditCmd {
        EditCmd::DeleteRange { from: pos(from.0, from.1), to: pos(to.0, to.1) }
    }

    fn texts(e: &DocEngine) -> Vec<String> {
        let n = e.core.get_paragraph_count_native(0).unwrap();
        (0..n)
            .map(|p| {
                let len = e.core.get_paragraph_length_native(0, p).unwrap();
                e.core.get_text_range_native(0, p, 0, len).unwrap()
            })
            .collect()
    }

    /// 지금 기록이 들고 있는 조각 번호들(되돌릴 묶음과 다시 할 묶음 모두).
    fn frag_ids(e: &DocEngine) -> Vec<u32> {
        e.history
            .undo
            .iter()
            .chain(e.history.redo.iter())
            .flat_map(|g| g.items.iter())
            .filter_map(|a| match a.undo {
                Undo::Fragment { frag, .. } => Some(frag),
                _ => None,
            })
            .collect()
    }

    /// 조각이 rhwp 저장소에 남아 있지 않은가. 남아 있으면 복원이 성공하므로 실패(=없음)를 바란다.
    fn assert_gone(e: &mut DocEngine, ids: &[u32]) {
        for &id in ids {
            let r = e.core.restore_delete_fragment_native(id);
            assert!(r.is_err(), "조각 {id}가 남아 있음(누수)");
        }
    }

    #[test]
    fn fragment_counts_follow_undo_redo() {
        let mut e = plain();
        e.apply(&[delete((0, 0), (0, 2))], 0).unwrap();
        assert_eq!(e.history.fragments(), 1);
        e.undo(10).unwrap().expect("되돌림");
        assert_eq!(e.history.fragments(), 0);
        assert_eq!(e.history.len(), (0, 1));
        e.redo(20).unwrap().expect("다시 함");
        assert_eq!(e.history.fragments(), 1, "다시 하면 조각을 새로 잡는다");
        assert_eq!(e.history.len(), (1, 0));
    }

    #[test]
    fn limits_drop_oldest_groups_and_fragments() {
        let mut e = plain();
        for i in 0..(UNDO_MAX_GROUPS as u64 + 1) {
            // 2초씩 떨어뜨려 묶이지 않게 한다.
            e.apply(&[insert(1, 0, "가")], i * 2000).unwrap();
        }
        assert_eq!(e.history.len(), (UNDO_MAX_GROUPS, 0));

        let mut e = plain();
        e.apply(&[insert(0, 0, &"나".repeat(40))], 0).unwrap();
        e.apply(&[delete((0, 0), (0, 1))], 2000).unwrap();
        let first_frag_group_ids = frag_ids(&e);
        assert_eq!(first_frag_group_ids.len(), 1);
        for i in 1..(UNDO_MAX_FRAGMENTS as u64 + 1) {
            e.apply(&[delete((0, 0), (0, 1))], (i + 1) * 2000).unwrap();
        }
        // 조각 33개째에서 가장 오래된 묶음들(넣기 묶음, 첫 조각 묶음)이 빠진다.
        assert_eq!(e.history.fragments(), UNDO_MAX_FRAGMENTS);
        assert_eq!(e.history.len(), (UNDO_MAX_FRAGMENTS, 0));
        assert!(!frag_ids(&e).contains(&first_frag_group_ids[0]));
        assert_gone(&mut e, &first_frag_group_ids);
    }

    /// 방금 한 일은 혼자 조각 한도를 넘어도 되돌릴 수 있다. 다음 일을 하면 그때 한도에 맞춘다.
    #[test]
    fn the_last_group_survives_every_limit() {
        let mut e = plain();
        e.apply(&[insert(0, 0, &"나".repeat(40))], 0).unwrap();
        let before = texts(&e);
        // 문단 0과 1을 번갈아 고쳐 조각을 나눠 쓰지 못하게 한다.
        let cmds: Vec<EditCmd> = (0..UNDO_MAX_FRAGMENTS + 1).flat_map(|_| [delete((0, 0), (0, 1)), insert(1, 0, "가")]).collect();
        e.apply(&cmds, 5000).unwrap();
        let after = texts(&e);
        assert_eq!((e.history.fragments(), e.history.len()), (UNDO_MAX_FRAGMENTS + 1, (1, 0)), "앞 묶음은 한도 때문에 빠진다");
        let ids = frag_ids(&e);
        e.undo(6000).unwrap().expect("되돌림");
        assert_eq!(texts(&e), before);
        e.redo(7000).unwrap().expect("다시 함");
        assert_eq!(texts(&e), after);
        assert_eq!(e.history.len(), (1, 0), "다시 한 묶음도 남는다");
        assert_gone(&mut e, &ids);
        let ids = frag_ids(&e);
        e.apply(&[insert(3, 0, "새")], 20_000).unwrap();
        assert_eq!((e.history.fragments(), e.history.len()), (0, (1, 0)), "새 묶음이 오면 넘친 묶음이 빠진다");
        assert_gone(&mut e, &ids);
    }

    /// 같은 문단을 거듭 고치면 조각은 하나다. 문단 밖을 고치면 놓고, 돌아오면 새로 잡는다.
    #[test]
    fn a_request_captures_each_paragraph_once() {
        let mut e = plain();
        e.apply(&[insert(0, 0, &"나".repeat(40))], 0).unwrap();
        let before = texts(&e);
        let cmds: Vec<EditCmd> = (0..50).flat_map(|_| [delete((0, 0), (0, 1)), insert(0, 3, "가")]).collect();
        e.apply(&cmds, 5000).unwrap();
        assert_eq!((e.history.fragments(), e.history.len()), (1, (2, 0)));
        assert_eq!(e.journal().held(), Hold::None, "요청이 끝나면 놓는다");
        e.undo(6000).unwrap().expect("되돌림");
        assert_eq!(texts(&e), before);
        e.redo(7000).unwrap().expect("다시 함");
        assert_eq!(e.history.fragments(), 1);
        e.undo(8000).unwrap().expect("되돌림");
        let split = |para, offset| EditCmd::SplitParagraph { at: pos(para, offset) };
        e.apply(&[delete((0, 0), (0, 1)), delete((0, 0), (0, 1)), split(1, 1), delete((0, 0), (0, 1)), delete((0, 0), (0, 1))], 20_000).unwrap();
        assert_eq!(e.history.fragments(), 2);
        e.undo(21_000).unwrap().expect("되돌림");
        assert_eq!(texts(&e), before);
    }

    /// 조각을 나눠 쓰는 묶음이 되돌리기나 다시 하기 도중 어디서 실패해도 하기 전 그대로다.
    #[test]
    fn a_shared_fragment_survives_failing_undo_and_redo() {
        let split = |para, offset| EditCmd::SplitParagraph { at: pos(para, offset) };
        let cmds = [insert(3, 0, "앞"), delete((0, 0), (0, 1)), insert(0, 0, "덮"), delete((0, 1), (0, 2)), split(2, 1), delete((0, 0), (0, 1)), insert(0, 0, "끝")];
        for redo in [false, true] {
            for k in 0..cmds.len() {
                let why = format!("redo={redo} {k}");
                let mut e = plain();
                let received = texts(&e);
                e.apply(&cmds, 0).unwrap();
                assert_eq!(e.history.fragments(), 2);
                if redo {
                    e.undo(10_000).unwrap().unwrap();
                    assert_eq!(texts(&e), received, "{why}");
                }
                let (before, was, journal) = (e.export_for_save().unwrap().r1, texts(&e), e.journal().clone());
                let ids = frag_ids(&e);
                e.history.fail_after = Some(k);
                let err = if redo { e.redo(20_000) } else { e.undo(20_000) }.unwrap_err();
                assert_eq!(err.code, ErrorCode::EditFailed, "{why}");
                assert_eq!(texts(&e), was, "{why}");
                assert!(e.export_for_save().unwrap().r1 == before, "{why}: 하기 전 그대로");
                assert_eq!((e.journal(), e.history.len(), e.history.fragments()), (&journal, (0, 0), 0), "{why}");
                assert_gone(&mut e, &ids);
            }
        }
    }

    /// 글자처럼 놓인 표를 키운 묶음이 되돌리기나 다시 하기 도중에 실패해도 표의 높이와 그 줄, 뒤 문단의 자리가 하기 전 그대로다. 모양을
    /// 되돌리면 표가 든 문단이 통째로 옛 값이 되므로 다시 맞춰야 한다.
    #[test]
    fn a_grown_table_survives_failing_undo_and_redo() {
        use crate::protocol::{CellStep, CharProps};
        use crate::testkit::inline_table;
        use rhwp::model::{control::Control, paragraph::Paragraph};
        let o = inline_table(&edit_fixture(EditFixture::Table), false);
        let at = |cell, offset| TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell, para: 0 }] };
        let props = |props| EditCmd::FormatChars { start: at(2, 0), end: at(2, 2), props };
        let cmds = [
            EditCmd::InsertText { at: at(3, 1), text: "긴 글 ".repeat(40) },
            props(CharProps { size: Some(3000), ..CharProps::default() }),
            props(CharProps { strike: Some(true), ..CharProps::default() }),
            EditCmd::InsertText { at: at(2, 1), text: "끝말".into() },
        ];
        // 표의 높이와 본문 문단마다의 줄 자리.
        let placed = |e: &DocEngine| {
            let paras = &e.core.document().sections[0].paragraphs;
            let Control::Table(t) = &paras[1].controls[0] else { panic!("표") };
            let rows = |p: &Paragraph| p.line_segs.iter().map(|l| (l.vertical_pos, l.line_height)).collect::<Vec<_>>();
            (t.common.height, paras.iter().map(rows).collect::<Vec<_>>())
        };
        for redo in [false, true] {
            for k in 0..cmds.len() {
                let mut e = DocEngine::open(&o).expect("열기");
                let received = placed(&e);
                e.apply(&cmds, 0).expect("고침");
                assert!(placed(&e).0 > received.0 + 1000, "표가 자란다");
                if redo {
                    e.undo(10_000).unwrap().unwrap();
                    assert_eq!(placed(&e), received);
                }
                let was = placed(&e);
                e.history.fail_after = Some(k);
                let failed = if redo { e.redo(20_000) } else { e.undo(20_000) };
                assert_eq!(failed.unwrap_err().code, ErrorCode::EditFailed);
                assert_eq!(placed(&e), was, "redo={redo} {k}");
            }
        }
    }

    #[test]
    fn new_record_discards_redo_fragments() {
        let mut e = plain();
        e.apply(&[delete((0, 0), (0, 2))], 0).unwrap();
        e.apply(&[delete((0, 0), (0, 1))], 2000).unwrap();
        e.undo(3000).unwrap().unwrap();
        e.undo(3100).unwrap().unwrap();
        // 되돌린 조각은 소비됐다. 다시 하기 → 새 조각 → 되돌리기로 다시 할 묶음을 만든다.
        e.redo(3200).unwrap().unwrap();
        let live = frag_ids(&e);
        e.apply(&[insert(3, 0, "새")], 9000).unwrap();
        assert_eq!(e.history.len(), (2, 0));
        // 다시 했던 묶음의 조각은 되돌릴 묶음에 그대로 살아 있다.
        assert_eq!(e.history.fragments(), 1);
        assert!(frag_ids(&e).iter().all(|id| live.contains(id)));
    }

    #[test]
    fn redo_failure_drops_group_and_rolls_back() {
        let mut e = plain();
        let start = texts(&e);
        e.apply(&[insert(1, 0, "앞")], 0).unwrap();
        let after_first = texts(&e);
        // 두 명령 묶음: 넣기 + 조각 지우기(문단 0).
        e.apply(&[insert(2, 0, "둘"), delete((0, 0), (0, 2))], 5000).unwrap();
        e.undo(6000).unwrap().unwrap();
        assert_eq!(texts(&e), after_first);
        let rev = e.revision();

        e.history.fail_after = Some(1); // 첫 명령은 다시 하고 둘째에서 실패
        let err = e.redo(7000).unwrap_err();
        assert_eq!(err.code, ErrorCode::EditFailed);
        assert!(e.revision() > rev, "실패해도 다시 그리게 수정 번호를 올린다");
        assert_eq!(texts(&e), after_first, "다시 한 명령을 되돌려 다시 하기 전으로");
        assert_eq!(e.history.len(), (1, 0), "그 묶음만 버림");
        assert_eq!(e.history.fragments(), 0);
        assert!(e.redo(7100).unwrap().is_none());

        // 남은 되돌릴 묶음은 그대로 쓸 수 있다.
        e.undo(8000).unwrap().unwrap();
        assert_eq!(texts(&e), start);
        assert!(e.journal().section(0).is_none(), "처음 묶음 전 지도(손대지 않음)로 돌아감");
    }

    #[test]
    fn undo_failure_clears_history_without_leak() {
        let mut e = plain();
        e.apply(&[delete((0, 0), (0, 1))], 0).unwrap();
        e.apply(&[insert(3, 0, "셋"), delete((0, 0), (0, 2))], 5000).unwrap();
        let after = texts(&e);
        let journal_after = e.journal().clone();
        let ids = frag_ids(&e);
        assert_eq!(ids.len(), 2);

        e.history.fail_after = Some(1); // 조각 지우기 하나를 되돌린 뒤 넣기에서 실패
        let err = e.undo(6000).unwrap_err();
        assert_eq!(err.code, ErrorCode::EditFailed);
        assert_eq!(texts(&e), after, "되돌린 명령을 다시 실행해 묶음 뒤 상태로");
        assert_eq!(e.journal(), &journal_after);
        assert_eq!(e.history.len(), (0, 0), "이 묶음을 되돌릴 수 없으면 아래 묶음도 못 쓴다");
        assert_eq!(e.history.fragments(), 0);
        assert_gone(&mut e, &ids);
        assert!(e.undo(7000).unwrap().is_none());
    }

    #[test]
    fn undo_failure_at_first_step_keeps_document() {
        let mut e = plain();
        e.apply(&[delete((0, 0), (0, 2))], 0).unwrap();
        let after = texts(&e);
        let ids = frag_ids(&e);
        e.history.fail_after = Some(0);
        assert_eq!(e.undo(10).unwrap_err().code, ErrorCode::EditFailed);
        assert_eq!(texts(&e), after);
        assert_eq!(e.history.len(), (0, 0));
        assert_gone(&mut e, &ids);
    }

    #[test]
    fn insert_after_undo_does_not_coalesce() {
        let mut e = plain();
        e.apply(&[insert(1, 0, "가")], 0).unwrap();
        e.apply(&[insert(5, 0, "나")], 100).unwrap();
        e.undo(200).unwrap().unwrap();
        // 남은 묶음의 끝 커서(1,1)에 이어 치더라도 되돌리기 뒤라 따로 묶는다.
        e.apply(&[insert(1, 1, "다")], 300).unwrap();
        assert_eq!(e.history.len(), (2, 0));
    }

    /// 만들고 이어 친 글 묶음(`MakeZone`은 스냅샷, 글은 문단 사본)도 도중에 실패하면 제자리로 돌아가고 되살릴 것을 버린다.
    #[test]
    fn a_made_header_with_text_survives_failing_undo_and_redo() {
        for (redo, k) in [(false, 0), (false, 1), (false, 2), (true, 0), (true, 1), (true, 2)] {
            let mut e = plain();
            let received = e.export_for_save().unwrap().r1;
            let make = EditCmd::MakeZone { page: 1, which: crate::protocol::MarginKind::Header, spot: None };
            let mut at = e.apply(&[make], 0).unwrap().caret.pos;
            for (i, t) in ["가", "나"].into_iter().enumerate() {
                at = e.apply(&[EditCmd::InsertText { at, text: t.into() }], 60_000 * (i as u64 + 1)).unwrap().caret.pos;
            }
            assert_eq!((e.history.len(), e.history.made_page()), ((1, 0), Some(1)), "시간과 상관없이 한 묶음");
            if redo {
                e.undo(200_000).unwrap().unwrap();
            }
            let (before, journal) = (e.export_for_save().unwrap().r1, e.journal().clone());
            assert_eq!(before == received, redo);

            e.history.fail_after = Some(k);
            let err = if redo { e.redo(300_000) } else { e.undo(300_000) }.unwrap_err();
            assert_eq!(err.code, ErrorCode::EditFailed, "redo={redo} {k}");
            assert!(e.export_for_save().unwrap().r1 == before, "redo={redo} {k}: 하기 전 그대로");
            assert_eq!((e.journal(), e.history.len()), (&journal, (0, 0)), "redo={redo} {k}");
            assert_eq!(e.snapshot_ids_for_test().len(), 0, "redo={redo} {k}: 스냅샷이 남지 않는다");
        }
    }
}
