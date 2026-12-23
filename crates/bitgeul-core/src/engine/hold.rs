//! 한 요청에서 문단 조각 나눠 쓰기.
//!
//! 컨트롤이 든 문단을 지우는 명령은 되돌리기를 위해 최상위 문단 하나를 통째로 베껴 둔다(`Undo::Fragment`). 표의 칸 여럿을 한 번에
//! 고치면 칸마다 표 전체를 베끼게 된다. 그래서 한 요청(배치 하나) 안에서는 그 문단의 조각을 이미 잡았으면 다시 잡지 않는다.
//!
//! - 조각을 잡은 뒤 **그 최상위 문단 안에서만 움직이는** 명령([`stays`])은 역연산이 없다(`Undo::Held`). 되돌릴 때 건너뛰고, 앞의
//!   조각 하나가 그 문단을 명령들 전으로 되살린다. 조각은 문단을 통째로 갈아 끼우므로 사이에 무엇이 바뀌었는지 보지 않는다.
//! - 그 문단 밖을 건드리는 명령이 오면 놓는다([`release`](EditJournal::hold)). 최상위 문단 수가 바뀌면 조각의 자리가 어긋나기
//!   때문이다. 그 뒤 같은 문단을 다시 고치면 새로 잡는다.
//! - 명령이 많으면([`worth`]) 컨트롤이 없어도 처음에 하나 잡는다: 칸마다 되돌리면 rhwp가 그때마다 표 전체의 칸 너비를 다시 세어
//!   칸 수의 제곱으로 느려진다.
//!
//! 잡고 있는 문단은 편집 지도가 배치가 끝날 때까지 들고 있다(`DocEngine::begin_batch`·`end_batch`가 비운다). 요청이 중간에
//! 실패하면 앞 명령까지 모두 되돌리므로(`roll_back`), `Held` 명령이 하다 만 것도 조각이 되살린다.

use rhwp::DocumentCore;

use super::edit::{self, Applied, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use super::zone_edit;
use crate::protocol::{EditCmd, TextPos};

/// 한 문단의 명령이 이만큼이면 컨트롤이 없어도 조각으로 되돌린다. 조각은 되살릴 때 문서 전체를 다시 조판하므로 적으면 손해다.
const WORTH: usize = 200;

/// 명령이 그 안에서만 움직이는 최상위 문단(구역, 문단). 최상위 문단 수를 바꾸거나 다른 문단에 걸치면 `None`.
fn stays(core: &DocumentCore, cmd: &EditCmd) -> Option<(u32, u32)> {
    let (a, b): (&TextPos, &TextPos) = match cmd {
        EditCmd::InsertText { at, .. } => (at, at),
        EditCmd::DeleteRange { from, to } => (from, to),
        EditCmd::ReplaceRange { start, end, .. }
        | EditCmd::PasteFormat { start, end, .. }
        | EditCmd::FormatChars { start, end, .. }
        | EditCmd::FormatParas { start, end, .. } => (start, end),
        // 본문 문단을 나누고 합치면 최상위 문단 수가 바뀐다.
        EditCmd::SplitParagraph { at } | EditCmd::JoinWithPrevious { at } if !at.cell.is_empty() => (at, at),
        _ => return None,
    };
    // 머리말·꼬리말·각주는 그 글만 따로 되살린다(`Undo::Paras`).
    let inside = (a.section, a.para) == (b.section, b.para) && !zone_edit::is_in(core, a);
    inside.then_some((a.section, a.para))
}

/// 명령들이 모두 한 문단의 칸 안이고, 하나씩 되돌리는 것보다 조각 하나로 되살리는 편이 나을 만큼 많은가.
pub(crate) fn worth<'a>(core: &DocumentCore, mut cmds: impl ExactSizeIterator<Item = &'a EditCmd>) -> bool {
    let n = cmds.len();
    let Some(first) = cmds.next() else { return false };
    let top = stays(core, first).filter(|_| n >= WORTH && !edit::start_pos(first).cell.is_empty());
    top.is_some() && cmds.all(|c| stays(core, c) == top)
}

/// 명령 하나를 실행하기 전의 준비. 실행한 뒤 [`Ready::done`], 실패하면 [`Ready::failed`]를 부른다.
#[derive(Debug)]
#[must_use]
pub(crate) enum Ready {
    /// 조각을 나눠 쓰지 않는 명령.
    Free,
    /// 이 명령이 조각을 잡으면 뒤 명령들이 나눠 쓴다.
    Watch((u32, u32)),
    /// 이미 잡은 조각이 되돌린다.
    Covered,
    /// 이 명령 앞에서 조각을 잡았다.
    Took { section: u32, frag: u32 },
}

pub(crate) fn before(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Ready, EngineError> {
    let top = stays(core, cmd);
    if top.is_some() && journal.held() == top {
        return Ok(Ready::Covered);
    }
    journal.hold(None);
    let Some(at) = top else { return Ok(Ready::Free) };
    if !journal.many() || edit::is_noop(cmd) {
        return Ok(Ready::Watch(at));
    }
    let (section, para) = at;
    let frag = core
        .capture_delete_range_native(section as usize, para as usize, para as usize)
        .map_err(edit::rhwp_err("조각 잡기"))?;
    journal.hold(top);
    Ok(Ready::Took { section, frag })
}

impl Ready {
    /// 명령이 끝났다: 되돌리기를 조각 하나로 맞춘다. `applied`는 이 명령이 한 일들(바꾼 것이 없으면 비었거나 할 일 없는 명령).
    pub(crate) fn done(self, core: &mut DocumentCore, journal: &mut EditJournal, applied: &mut [Applied]) {
        let mut real = applied.iter_mut().filter(|a| !edit::is_noop(&a.forward));
        match self {
            Ready::Free => {}
            Ready::Watch(top) => {
                if real.any(|a| matches!(a.undo, Undo::Fragment { .. })) {
                    journal.hold(Some(top));
                }
            }
            Ready::Covered => real.for_each(|a| cover(core, a)),
            Ready::Took { section, frag } => match real.next() {
                Some(first) => {
                    first.undo = Undo::Fragment { section, frag };
                    real.for_each(|a| cover(core, a));
                }
                None => {
                    core.discard_delete_fragment_native(frag);
                    journal.hold(None);
                }
            },
        }
    }

    /// 명령이 실패했다. 하다 만 것까지 되돌린다(`Covered`는 요청 전체를 되돌릴 때 앞의 조각이 되살린다).
    pub(crate) fn failed(self, core: &mut DocumentCore, journal: &mut EditJournal) {
        if let Ready::Took { frag, .. } = self {
            edit::restore_after_failure(core, frag);
            core.discard_delete_fragment_native(frag);
            journal.hold(None);
        }
    }
}

fn cover(core: &mut DocumentCore, a: &mut Applied) {
    edit::discard_undo(core, &a.undo);
    a.undo = Undo::Held;
}
