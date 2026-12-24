//! 바깥에서 바뀐 파일.
//!
//! - `doc_outside { docId }` → `OutsideReport`: `{ change: "same" }`(읽어 견주어 같음) · `{ change: "changed" | "edited", mark }` ·
//!   `{ change: "busy" }`(저장이 돌아 못 봄) · `{ change: "unread", error }`(못 읽음). 창이 앞으로 오거나 탭을 바꿀 때 부른다.
//! - `doc_reload { docId }` → `DocSummary`(다시 여는 중). 저장하지 않은 고침이 있으면 `RESTORE_BLOCKED`.

use serde::Deserialize;
use serde_json::Value;

use super::Core;
use crate::protocol::CmdError;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DocArgs {
    doc_id: String,
}

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    Some(match name {
        "doc_outside" => super::parse::<DocArgs>(args)
            .and_then(|a| super::json(&core.docs.outside_change(&a.doc_id).map_err(CmdError::new)?)),
        "doc_reload" => super::parse::<DocArgs>(args)
            .and_then(|a| super::json(&core.docs.reload(&a.doc_id).map_err(CmdError::new)?)),
        _ => return None,
    })
}
