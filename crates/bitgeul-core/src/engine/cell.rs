//! 표 칸 안 편집. T2는 자리만 만들고 T3가 채운다.
//!
//! `edit::validate`·`edit::exec`·`edit::exec_undo`·`edit::container_len`은 위치에 `cell`이 있으면
//! (명령의 모든 위치가 칸 안일 때) 여기로 넘긴다. 칸 안 명령의 정규화·결과 커서·역연산 규칙은
//! 본문과 같다(계획서 "편집 모형", T3 Interfaces). 편집 지도는 `journal.touch`만 한다.
//! `Undo::Fragment`(부모 문단 조각) 되돌리기는 본문 길(`edit::exec_undo`)이 한다.

use rhwp::DocumentCore;

use super::edit::{Applied, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use crate::protocol::{EditCmd, TextPos};

/// 칸 안 명령의 위치 검사(모든 위치가 같은 칸, 범위 안). 틀리면 `BAD_POSITION`.
pub(crate) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    let _ = (core, cmd);
    Err(EngineError::unsupported())
}

/// 칸 안 명령 하나를 실행하고 역연산을 돌려준다. `validate`를 통과한 명령만 온다.
pub(crate) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<Applied, EngineError> {
    let _ = (core, journal, cmd);
    Err(EngineError::unsupported())
}

/// 칸 안 역연산 하나(`Delete`·`Reinsert`·`Join`·`Split`)를 실행하고 커서를 돌려준다.
pub(crate) fn exec_undo(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    u: &Undo,
) -> Result<TextPos, EngineError> {
    let _ = (core, journal, u);
    Err(EngineError::unsupported())
}

/// `pos`가 가리키는 칸 문단의 길이(스칼라 수).
pub(crate) fn para_len(core: &DocumentCore, pos: &TextPos) -> Result<u32, EngineError> {
    let _ = (core, pos);
    Err(EngineError::unsupported())
}

/// `pos`가 가리키는 칸의 문단 수.
pub(crate) fn para_count(core: &DocumentCore, pos: &TextPos) -> Result<u32, EngineError> {
    let _ = (core, pos);
    Err(EngineError::unsupported())
}
