//! AI 도움과 키 보관(`ai_*`·`secret_*`). D1·D2·D3·E3가 채운다. 비밀 값은 응답·오류에 싣지 않는다.
//! 새 명령은 `dispatch`에 `match name { "이름" => Some(…), _ => None }` 꼴로 더한다
//! (설정·비밀 값 저장소·실행기·캐시 폴더는 `core.config()`, 인자는 `super::parse`, 결과는 `super::json`/`super::json_short`, 오류는 `CmdError::new(ErrorCode::…)`).
//! 자기 이름이 아니면 `None`을 돌려준다 — 그러면 `UNKNOWN_COMMAND`가 된다.

use serde_json::Value;

use super::Core;
use crate::protocol::CmdError;

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    // 아직 명령이 없다.
    let _ = (core, name, args);
    None
}
