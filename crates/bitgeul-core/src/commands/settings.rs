//! 설정·모두 제거(`wipe_*`·`settings_*`). A3가 채운다.
//! 새 명령은 `dispatch`에 `match name { "이름" => Some(…), _ => None }` 꼴로 더한다
//! (설정·비밀 값 저장소·실행기·캐시 폴더는 `core.config()`, 인자는 `super::parse`, 결과는 `super::json`/`super::json_short`, 오류는 `CmdError::new(ErrorCode::…)`).
//! 자기 이름이 아니면 `None`을 돌려준다 — 그러면 `UNKNOWN_COMMAND`가 된다.
//!
//! 모두 제거(A3, 규칙은 `crate::wipe`):
//! - `wipe_plan {}` → `WipePlan { items: [{ kind, count, bytes }], untitledDocs, blocked, reason }` — 경로 없음.
//! - `wipe_run {}` → `WipeDone { removedBytes, keysRemoved, leftover }`. 지우기 전에 막히면 `WIPE_BLOCKED`.

use serde_json::Value;

use super::Core;
use crate::protocol::CmdError;

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    // 두 명령 모두 인자를 쓰지 않는다(`{}`·`null` 모두 받는다).
    let _ = args;
    Some(match name {
        "wipe_plan" => super::json(&crate::wipe::plan(&core.docs)),
        "wipe_run" => crate::wipe::run(&core.docs).map_err(CmdError::new).and_then(|d| super::json(&d)),
        _ => return None,
    })
}
