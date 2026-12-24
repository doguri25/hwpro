//! 설정·모두 제거(`wipe_*`·`settings_*`). A3가 채운다.
//! 새 명령은 `dispatch`에 `match name { "이름" => Some(…), _ => None }` 꼴로 더한다
//! (설정·비밀 값 저장소·실행기·캐시 폴더는 `core.config()`, 인자는 `super::parse`, 결과는 `super::json`/`super::json_short`, 오류는 `CmdError::new(ErrorCode::…)`).
//! 자기 이름이 아니면 `None`을 돌려준다 — 그러면 `UNKNOWN_COMMAND`가 된다.
//!
//! 모두 제거(A3, 규칙은 `crate::wipe`):
//! - `wipe_plan {}` → `WipePlan { items: [{ kind, count, bytes }], untitledDocs, blocked, reason }` — 경로 없음.
//! - `wipe_run {}` → `WipeDone { removedBytes, keysRemoved, leftover }`. 지우기 전에 막히면 `WIPE_BLOCKED`.
//!
//! 앱이 쓰는 폴더 보기(규칙은 `crate::desktop`. 목록과 크기는 `wipe_plan`의 것을 쓴다):
//! - `data_open {}` → `{ opened }`. 데이터 폴더를 파일 관리자로 연다. 폴더가 없으면 만들지 않고 `false`. 열지 못하면 `READ_FAILED`.
//!   인자는 보지 않고 답에 경로가 없다.

use serde_json::Value;

use super::Core;
use crate::protocol::CmdError;

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    // 이 명령들은 모두 인자를 쓰지 않는다(`{}`·`null` 모두 받는다).
    let _ = args;
    Some(match name {
        "data_open" => crate::desktop::open_data(core.config())
            .map_err(CmdError::new)
            .and_then(|opened| super::json(&crate::desktop::DataOpened { opened })),
        "wipe_plan" => super::json(&crate::wipe::plan(&core.docs)),
        "wipe_run" => crate::wipe::run(&core.docs).map_err(CmdError::new).and_then(|d| super::json(&d)),
        _ => return None,
    })
}
