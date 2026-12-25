
//! 글자처럼 놓인 표의 높이.
//!
//! **고치기 전의 값**([`Before`]). 칸이 자라거나 줄면 rhwp는 배치 끝에서 글자처럼 놓인 표의 높이를 **다시 잰 값**으로 적는다
//! (`tac_host_rows`). 받은 파일의 높이는 잰 값과 반올림만큼(10 HWPUNIT 안) 다를 수 있어서, 칸을 되돌려도 높이는 처음 값이 아니라 잰
//! 값이 된다. 그러면 화면은 같아도 저장본이 받은 파일과 달라진다. 그래서 고치기 전의 값을 적어 두었다가 되돌린 뒤 그대로 놓는다.
//!
//! **한 배치에서 맞추는 차례**([`HostRows`]). rhwp는 배치를 끝낼 때 고친 것으로 표시된 문단만 보고 높이와 그 줄, 뒤 문단의 자리를
//! 맞춘다. 그런데 구역을 통째로 다시 조판하면(`refresh_section_native`: 꾸밈, 모양 되돌리기) 그 표시가 지워져 맞추지 않는다. 또 모양
//! 명령은 표가 든 문단을 통째로 간직했다가 되살리므로, 맞추기 앞뒤의 값이 섞이면 뒤 문단만 밀린 채 남는다. 그래서 한 배치에서 이런
//! 일이 이어지면 사이에서 배치를 끝냈다 다시 시작한다: 요청을 하나씩 따로 한 것과 같다. 이어지는 모양 명령은 갈무리 하나를 함께
//! 쓰므로 그 끝에서 한 번만 한다(`format.rs`의 `Run`). 서식까지 붙인 글의 모양들은 사이에서 끝내지 않고 표시를 남긴다
//! (`format.rs`의 `exec_looks`). 그런 표의 칸이 아니면 하는 일이 없다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::table::Table;
use rhwp::DocumentCore;

use super::edit::rhwp_err;
use super::error::EngineError;
use super::format::{seg_end, shift_following, Frame};
use super::journal::{EditJournal, JournalSnapshot};
use super::seam::Seam;
use crate::protocol::TextPos;

/// 요청 하나를 하기 전의 상태.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Before {
    map: JournalSnapshot,
    rows: Vec<HostRow>,
}

impl Before {
    /// `at`은 요청이 고칠 자리들이다.
    pub(crate) fn of(core: &DocumentCore, map: JournalSnapshot, at: impl IntoIterator<Item = TextPos>) -> Before {
        let mut rows: Vec<HostRow> = Vec::new();
        for pos in at {
            if !rows.iter().rev().any(|r| r.holds(&pos)) {
                rows.extend(HostRow::of(core, &pos));
            }
        }
        Before { map, rows }
    }

    /// 이 요청이 시작할 때 이어 넣던 자리.
    pub(super) fn seam(&self) -> Option<&Seam> {
        self.map.seam()
    }

    /// 역연산을 모두 한 뒤에 부른다.
    pub(crate) fn restore(&self, core: &mut DocumentCore, journal: &mut EditJournal) {
        journal.restore(&self.map);
        for row in &self.rows {
            if let Err(e) = row.put(core) {
                eprintln!("빛글: 표 높이 되돌리기 실패: {}", e.detail);
            }
        }
    }
}

impl From<JournalSnapshot> for Before {
    fn from(map: JournalSnapshot) -> Before {
        Before { map, rows: Vec::new() }
    }
}

/// 글자처럼 놓인 표를 품은 최상위 문단 하나의 줄 배치와 표마다의 높이.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HostRow {
    section: u32,
    para: u32,
    frame: Frame,
    tables: Vec<Height>,
}

/// 문단의 `control`번 표에 적힌 높이. hwp는 개체 머리(`raw`)에도 같은 값이 있다.
#[derive(Debug, Clone, PartialEq)]
struct Height {
    control: usize,
    height: u32,
    raw: Vec<u8>,
}

fn inline(c: &Control) -> Option<&Table> {
    match c {
        Control::Table(t) if t.common.treat_as_char => Some(t),
        _ => None,
    }
}

fn heights(p: &Paragraph) -> Vec<Height> {
    let of = |(control, c)| inline(c).map(|t| Height { control, height: t.common.height, raw: t.raw_ctrl_data.clone() });
    p.controls.iter().enumerate().filter_map(of).collect()
}

impl HostRow {
    /// `pos`가 표의 칸이고 그 최상위 문단에 글자처럼 놓인 표가 있을 때만.
    pub(crate) fn of(core: &DocumentCore, pos: &TextPos) -> Option<HostRow> {
        let step = pos.cell.first()?;
        let p = core.document().sections.get(pos.section as usize)?.paragraphs.get(pos.para as usize)?;
        inline(p.controls.get(step.control as usize)?)?;
        Some(HostRow { section: pos.section, para: pos.para, frame: Frame::of(p), tables: heights(p) })
    }

    pub(crate) fn holds(&self, pos: &TextPos) -> bool {
        (self.section, self.para) == (pos.section, pos.para)
    }

    /// 높이가 달라져 있으면 적어 둔 높이와 줄을 놓고, 그만큼 뒤 문단을 되민다. 다시 재지 않는다.
    pub(crate) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let (s, p) = (self.section as usize, self.para as usize);
        let live = core.document().sections.get(s).and_then(|sec| sec.paragraphs.get(p)).ok_or_else(EngineError::bad_position)?;
        if heights(live) == self.tables {
            return Ok(());
        }
        let sec = core.document_mut().sections.get_mut(s).ok_or_else(EngineError::bad_position)?;
        let Some((live, rest)) = sec.paragraphs.get_mut(p..).and_then(<[_]>::split_first_mut) else {
            return Err(EngineError::bad_position());
        };
        for saved in &self.tables {
            let Some(Control::Table(t)) = live.controls.get_mut(saved.control) else {
                return Err(EngineError::edit_failed("되돌리기: 표가 제자리에 없음"));
            };
            t.common.height = saved.height;
            t.raw_ctrl_data.clone_from(&saved.raw);
        }
        let was = seg_end(live);
        self.frame.put(live);
        shift_following(rest, was, seg_end(live));
        core.refresh_section_native(s).map_err(rhwp_err("되돌리기: 구역 다시 맞추기"))
    }
}

/// 지금 배치에서 높이를 맞추는 일이 어디까지 왔는가.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum HostRows {
    /// 맞출 것이 없고, 고치면 표시된다.
    #[default]
    Settled,
    /// 칸을 고쳤다. 배치를 끝내면 맞춘다.
    Moved,
    /// 구역을 통째로 다시 조판했다. 배치를 끝냈다 다시 시작해야 고친 것이 표시된다.
    Redrawn,
}

/// 본문에 글자처럼 놓인 표의 칸(그 안쪽 표까지)인가.
pub(super) fn in_inline_table(core: &DocumentCore, at: &TextPos) -> bool {
    let host = |c: u32| core.document().sections.get(at.section as usize)?.paragraphs.get(at.para as usize)?.controls.get(c as usize);
    at.cell.first().is_some_and(|step| host(step.control).is_some_and(|c| inline(c).is_some()))
}

#[cfg(feature = "testkit")]
thread_local! {
    /// 시험용: `settle`을 부른 횟수.
    pub(super) static SETTLES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// 배치를 끝냈다 다시 시작해 지금 높이를 맞춘다.
pub(super) fn settle(core: &mut DocumentCore, journal: &mut EditJournal) -> Result<(), EngineError> {
    #[cfg(feature = "testkit")]
    SETTLES.set(SETTLES.get() + 1);
    let failed = |e| EngineError::edit_failed(format!("표 높이 맞추기: {e}"));
    core.end_batch_native().map_err(failed)?;
    core.begin_batch_native().map_err(failed)?;
    journal.set_host_rows(HostRows::Settled);
    Ok(())
}

/// `at`의 줄을 바꿀 수 있는 일 앞에 부른다(`None`은 어디를 고치는지 모르는 것: 문단 조각 되살리기 따위).
pub(super) fn before_edit(core: &mut DocumentCore, journal: &mut EditJournal, at: Option<&TextPos>) -> Result<(), EngineError> {
    if at.is_none_or(|at| in_inline_table(core, at)) {
        if journal.host_rows() == HostRows::Redrawn {
            settle(core, journal)?;
        }
        journal.set_host_rows(HostRows::Moved);
    }
    Ok(())
}

/// 문단을 통째로 간직하거나 되살리기 앞에 부른다.
pub(super) fn before_save(core: &mut DocumentCore, journal: &mut EditJournal) -> Result<(), EngineError> {
    if journal.host_rows() == HostRows::Moved { settle(core, journal) } else { Ok(()) }
}
