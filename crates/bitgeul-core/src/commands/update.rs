//! 자동 업데이트(`update_*`, 규칙은 `crate::update`). 답은 모두 `UpdateStatus { phase, current, latest, notes, received, bytes, auto,
//! checkedAt, error, arrived, misplaced }`이고 경로가 없다.
//!
//! - `update_status {}`: 지금 상태. 이 판이 업데이트를 받지 못하면(개발 빌드, 공개 열쇠 없음) `phase: "off"`.
//! - `update_check {}`: 사람이 누른 확인. 뒤에서 돌고 곧바로 답한다. 새것이 있으면 받기까지 이어 간다. 실패는 다음 상태의 `error`로.
//! - `update_auto { on }`: 자동 업데이트 켬·끔을 `settings.json`에 남긴다. 끄면 하던 확인·받기도 그만둔다. 쓰지 못하면 `WRITE_FAILED`.
//! - `update_install {}`: 열린 문서를 저장하고 받아 둔 것을 깐다(끝날 때까지 답하지 않는다). 녹음 중이면 `UPDATE_BUSY`,
//!   받아 둔 것이 없거나 깔지 못하면 `UPDATE_*` 오류. 끝나면 `installed`.
//! - `update_relocate {}`: `misplaced`인 맥 앱을 응용 프로그램 폴더로 옮긴다(끝날 때까지 답하지 않는다). 성공한 뒤 앱이 다시 켜면
//!   옮긴 자리의 앱이 열린다. 녹음 중이면 `UPDATE_BUSY`, 그 폴더에 쓸 수 없으면 `UPDATE_MOVE_DENIED`, 나머지는 `UPDATE_*`.

use serde::Deserialize;
use serde_json::Value;

use super::Core;
use crate::protocol::CmdError;
use crate::update;

#[derive(Deserialize)]
struct AutoArgs {
    on: bool,
}

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    let cfg = core.config();
    Some(match name {
        "update_status" => super::json(&update::status(cfg)),
        "update_check" => super::json(&update::check(cfg)),
        "update_auto" => super::parse(args)
            .and_then(|a: AutoArgs| update::set_auto(cfg, a.on).map_err(CmdError::new))
            .and_then(|s| super::json(&s)),
        "update_install" => update::install(cfg, &core.docs).map_err(CmdError::new).and_then(|s| super::json(&s)),
        "update_relocate" => update::relocate(cfg).map_err(CmdError::new).and_then(|s| super::json(&s)),
        _ => return None,
    })
}
