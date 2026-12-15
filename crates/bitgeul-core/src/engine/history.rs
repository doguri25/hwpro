//! 되돌리기·다시 하기(우리 명령 기록). T2는 자리만 만들고 T5가 채운다.
//!
//! 부르는 쪽(`DocEngine`, `engine/mod.rs`)의 약속:
//! - `apply`는 명령을 모두 실행하고 `end_batch_native`까지 마친 뒤 `record`를 부른다.
//!   `before`/`after`는 요청이 건드린 구역들의 편집 지도 사본(실행 전/후), `caret_before`는 첫 명령의 시작 위치.
//!   아무것도 바꾸지 않은 요청(모두 할 일 없는 명령)은 기록하지 않는다.
//! - `undo`/`redo`는 `DocEngine`이 조합 칸을 비우고 `begin_batch_native`를 연 **안에서** 부르고,
//!   돌아오면 `end_batch_native` → (Some이거나 Err이면) `after_change()`를 한다. 그래서 여기서는
//!   배치를 열거나 닫지 않고 `after_change`도 부르지 않는다. 기록이 비었으면(`len()`이 0) 배치를 열지 않고
//!   바로 `None`으로 답한다.
//! - 지도: 역연산 실행(`edit::exec_undo`) 뒤 `journal.restore(&group.before)`(undo) /
//!   `journal.restore(&group.after)`(redo)로 맞춘다(`exec_undo`는 지도를 정확히 되살리지 못한다).
//! - 기록에서 빠지는 `Undo::Fragment`는 `edit::discard_undo`로 rhwp 조각을 버린다.

use rhwp::DocumentCore;

use super::edit::{self, Applied};
use super::error::EngineError;
use super::journal::{EditJournal, JournalSnapshot};
use crate::protocol::TextPos;

pub const UNDO_MAX_GROUPS: usize = 200;
pub const UNDO_MAX_FRAGMENTS: usize = 32;
pub const COALESCE_MS: u64 = 1000;

#[derive(Debug, Default)]
pub(crate) struct UndoStack {
    undo: Vec<Group>,
    redo: Vec<Group>,
}

#[derive(Debug)]
#[allow(dead_code)] // T5가 채운다.
pub(crate) struct Group {
    pub items: Vec<Applied>,
    pub before: JournalSnapshot,
    pub after: JournalSnapshot,
    pub caret_before: TextPos,
    pub last_ms: u64,
}

impl UndoStack {
    /// 요청 하나(실행한 명령들)를 기록한다. T5 전까지는 기록하지 않고 버린다(조각은 풀어 준다).
    pub fn record(
        &mut self,
        core: &mut DocumentCore,
        items: Vec<Applied>,
        before: JournalSnapshot,
        after: JournalSnapshot,
        caret_before: TextPos,
        now_ms: u64,
    ) {
        let _ = (before, after, caret_before, now_ms, &self.undo, &self.redo);
        for a in &items {
            edit::discard_undo(core, &a.undo);
        }
    }

    /// 묶음 하나를 되돌린다. 할 것이 없으면 `None`. 돌려주는 커서는 그 묶음의 `caret_before`.
    pub fn undo(
        &mut self,
        core: &mut DocumentCore,
        journal: &mut EditJournal,
    ) -> Result<Option<TextPos>, EngineError> {
        let _ = (core, journal);
        Ok(None)
    }

    /// 되돌린 묶음 하나를 다시 한다. 할 것이 없으면 `None`.
    pub fn redo(
        &mut self,
        core: &mut DocumentCore,
        journal: &mut EditJournal,
    ) -> Result<Option<TextPos>, EngineError> {
        let _ = (core, journal);
        Ok(None)
    }

    /// (되돌릴 묶음 수, 다시 할 묶음 수).
    pub fn len(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }

    /// 기록이 들고 있는 rhwp 문단 조각 수.
    #[allow(dead_code)] // T5가 시험 고리로 내보낸다.
    pub fn fragments(&self) -> usize {
        0
    }
}
