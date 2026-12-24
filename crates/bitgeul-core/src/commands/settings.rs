//! 설정·모두 제거(`wipe_*`·`settings_*`). A3가 채운다.
//! 새 명령은 `dispatch`에 `match name { "이름" => Some(…), _ => None }` 꼴로 더한다
//! (설정·비밀 값 저장소·실행기·캐시 폴더는 `core.config()`, 인자는 `super::parse`, 결과는 `super::json`/`super::json_short`, 오류는 `CmdError::new(ErrorCode::…)`).
//! 자기 이름이 아니면 `None`을 돌려준다 — 그러면 `UNKNOWN_COMMAND`가 된다.
//!
//! 모두 제거(A3, 규칙은 `crate::wipe`):
//! - `wipe_plan {}` → `WipePlan { items: [{ kind, count, bytes }], untitledDocs, blocked, reason }` — 경로 없음.
//! - `wipe_run {}` → `WipeDone { removedBytes, keysRemoved, leftover }`. 지우기 전에 막히면 `WIPE_BLOCKED`.
//!
//! 기본 앱(규칙은 `crate::defaults`). 답은 모두 `DefaultsStatus { supported, isDefault, canUndo, ask, manual }`:
//! - `defaults_status {}`: 지금 상태. · `defaults_asked {}`: 물음을 보였다(다시 묻지 않는다).
//! - `defaults_set {}`: hwp·hwpx를 빛글로. · `defaults_unset {}`: 우리가 바꾼 것을 되돌린다. 못 바꾸면 `WRITE_FAILED`.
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
        "defaults_status" => super::json(&crate::defaults::status(core.config())),
        "defaults_asked" => crate::defaults::asked(core.config()).map_err(CmdError::new).and_then(|s| super::json(&s)),
        "defaults_set" => crate::defaults::set(core.config()).map_err(CmdError::new).and_then(|s| super::json(&s)),
        "defaults_unset" => crate::defaults::unset(core.config()).map_err(CmdError::new).and_then(|s| super::json(&s)),
        "data_open" => crate::desktop::open_data(core.config())
            .map_err(CmdError::new)
            .and_then(|opened| super::json(&crate::desktop::DataOpened { opened })),
        "wipe_plan" => super::json(&crate::wipe::plan(&core.docs)),
        "wipe_run" => crate::wipe::run(&core.docs).map_err(CmdError::new).and_then(|d| super::json(&d)),
        _ => return None,
    })
}
