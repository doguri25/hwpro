//! 한 요청에서 문단 조각이나 문서 사본 나눠 쓰기.
//!
//! 컨트롤이 든 문단을 지우는 명령은 되돌리기를 위해 최상위 문단 하나를 통째로 베껴 둔다(`Undo::Fragment`). 표의 칸 여럿을 한 번에
//! 고치면 칸마다 표 전체를 베끼게 된다. 그래서 한 요청(배치 하나) 안에서는 그 문단의 조각을 이미 잡았으면 다시 잡지 않는다.
//!
//! - 조각을 잡은 뒤 **그 최상위 문단 안에서만 움직이는** 명령([`stays`])은 역연산이 없다(`Undo::Held`). 되돌릴 때 건너뛰고, 앞의
//!   조각 하나가 그 문단을 명령들 전으로 되살린다. 조각은 문단을 통째로 갈아 끼우므로 사이에 무엇이 바뀌었는지 보지 않는다.
//! - 그 문단 밖을 건드리는 명령이 오면 놓는다([`release`](EditJournal::hold)). 최상위 문단 수가 바뀌면 조각의 자리가 어긋나기
//!   때문이다. 그 뒤 같은 문단을 다시 고치면 새로 잡는다.
//! - 명령이 많으면([`plan`]) 컨트롤이 없어도 처음에 하나 잡는다: 칸마다 되돌리면 rhwp가 그때마다 표 전체의 칸 너비를 다시 세어
//!   칸 수의 제곱으로 느려진다. 모양 명령뿐이면 잡지 않는다: 갈무리 하나를 함께 쓴다(`engine/format.rs`의 `Run`).
//! - 모두 바꾸기(두 곳부터)는 처음에 잡는다: 글을 도로 바꿔도 rhwp가 다시 잰 것은 남는다. 칸이면 표의 크기가 남아 되돌린 저장본이
//!   받은 파일과 달라지고, 본문이면 뒤 문단의 줄 자리에서 자리차지 표의 높이가 빠져 그 뒤의 고침이 틀린 자리를 저장한다. 표
//!   하나면 조각이고, 나머지는 문서 사본(`Undo::Snapshot`)이다. 한 곳만 바꾸는 것은 칸일 때만 잡는다(하나씩 고칠 때마다 사본을
//!   쌓으면 되돌리기 기록이 짧아진다).
//!
//! 잡고 있는 문단은 편집 지도가 배치가 끝날 때까지 들고 있다(`DocEngine::begin_batch`·`end_batch`가 비운다). 요청이 중간에
//! 실패하면 앞 명령까지 모두 되돌리므로(`roll_back`), `Held` 명령이 하다 만 것도 조각이 되살린다.

use rhwp::DocumentCore;

use super::edit::{self, Applied, Undo};
use super::error::EngineError;
use super::journal::{EditJournal, Hold};
use super::{format, zone_edit};
use crate::protocol::{EditCmd, TextPos};

/// 한 문단의 명령이 이만큼이면 컨트롤이 없어도 조각으로 되돌린다. 조각은 되살릴 때 문서 전체를 다시 조판하므로 적으면 손해다.
pub(super) const WORTH: usize = 200;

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

/// 명령들을 처음부터 무엇으로 함께 되돌릴 것인가.
pub(crate) fn plan<'a>(core: &DocumentCore, cmds: impl IntoIterator<Item = &'a EditCmd, IntoIter: ExactSizeIterator>) -> Hold {
    let mut cmds = cmds.into_iter();
    let n = cmds.len();
    let many = n >= WORTH;
    let Some(first) = cmds.next() else { return Hold::None };
    let top = stays(core, first);
    let (mut same, mut swaps, mut looks, mut cells) = (true, true, true, false);
    for c in std::iter::once(first).chain(cmds) {
        same &= stays(core, c) == top;
        swaps &= matches!(c, EditCmd::ReplaceRange { .. });
        looks &= format::is_look(c);
        cells |= !edit::start_pos(c).cell.is_empty() && stays(core, c).is_some();
    }
    match top {
        Some(top) if same && cells && (swaps || (many && !looks)) => Hold::Top(top),
        _ if swaps && (cells || n > 1) => Hold::All,
        _ => Hold::None,
    }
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
    /// 이 명령 앞에서 조각이나 사본을 잡았다.
    Took(Box<Undo>),
}

/// 지금 문서의 사본. 되돌리면 모든 구역의 지도까지 돌아온다.
pub(crate) fn copy(core: &mut DocumentCore, journal: &EditJournal) -> Undo {
    let id = core.save_snapshot_native();
    let sections: Vec<u32> = (0u32..).zip(&core.document().sections).map(|(i, _)| i).collect();
    Undo::Snapshot { id, journal: journal.snapshot(&sections) }
}

pub(crate) fn before(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Ready, EngineError> {
    if journal.held() == Hold::All {
        return Ok(Ready::Covered);
    }
    let idle = edit::is_noop(cmd);
    if journal.plan() == Hold::All && !idle {
        let undo = copy(core, journal);
        journal.hold(Hold::All);
        return Ok(Ready::Took(Box::new(undo)));
    }
    let top = stays(core, cmd);
    if top.is_some_and(|t| journal.held() == Hold::Top(t)) {
        return Ok(Ready::Covered);
    }
    journal.hold(Hold::None);
    let Some(at) = top else { return Ok(Ready::Free) };
    if journal.plan() == Hold::None || idle {
        return Ok(Ready::Watch(at));
    }
    let (section, para) = at;
    let frag = core
        .capture_delete_range_native(section as usize, para as usize, para as usize)
        .map_err(edit::rhwp_err("조각 잡기"))?;
    journal.hold(Hold::Top(at));
    Ok(Ready::Took(Box::new(Undo::Fragment { section, frag })))
}

/// 한 번에 할 여러 명령 앞의 준비([`before`]와 같다). 한 최상위 문단 안의 것이 아니면 나눠 쓰지 않는다.
pub(crate) fn before_run<'a>(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmds: impl IntoIterator<Item = &'a EditCmd>,
) -> Result<Ready, EngineError> {
    let mut cmds = cmds.into_iter();
    let Some(first) = cmds.next() else { return Ok(Ready::Free) };
    let top = stays(core, first);
    let whole = [journal.held(), journal.plan()].contains(&Hold::All);
    if whole || cmds.all(|c| stays(core, c) == top) {
        return before(core, journal, first);
    }
    journal.hold(Hold::None);
    Ok(Ready::Free)
}

impl Ready {
    /// 명령이 끝났다: 되돌리기를 조각 하나로 맞춘다. `applied`는 이 명령이 한 일들(바꾼 것이 없으면 비었거나 할 일 없는 명령).
    pub(crate) fn done(self, core: &mut DocumentCore, journal: &mut EditJournal, applied: &mut [Applied]) {
        let mut real = applied.iter_mut().filter(|a| !edit::is_noop(&a.forward));
        match self {
            Ready::Free => {}
            Ready::Watch(top) => {
                if real.any(|a| matches!(a.undo, Undo::Fragment { .. })) {
                    journal.hold(Hold::Top(top));
                }
            }
            Ready::Covered => real.for_each(|a| cover(core, a)),
            Ready::Took(undo) => match real.next() {
                Some(first) => {
                    edit::discard_undo(core, &first.undo);
                    first.undo = *undo;
                    real.for_each(|a| cover(core, a));
                }
                None => {
                    edit::discard_undo(core, &undo);
                    journal.hold(Hold::None);
                }
            },
        }
    }

    /// 명령이 실패했다. 하다 만 것까지 되돌린다(`Covered`는 요청 전체를 되돌릴 때 앞의 조각이 되살린다).
    pub(crate) fn failed(self, core: &mut DocumentCore, journal: &mut EditJournal) {
        let Ready::Took(undo) = self else { return };
        if let Undo::Fragment { frag, .. } = *undo {
            edit::restore_after_failure(core, frag);
        } else if let Err(e) = edit::exec_undo(core, journal, &undo) {
            eprintln!("빛글: 실패한 명령 되살리기 실패: {}", e.detail);
        }
        edit::discard_undo(core, &undo);
        journal.hold(Hold::None);
    }
}

fn cover(core: &mut DocumentCore, a: &mut Applied) {
    edit::discard_undo(core, &a.undo);
    a.undo = Undo::Held;
}
