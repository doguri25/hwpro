//! 방금 만든 사본 열기. 사본 저장 자체는 대화 상자(`save_copy_dialog`)를 거치므로 앱 쪽에 있다.
//!
//! - `doc_open_copy { copy }` → `DocSummary`. `copy`는 사본 저장이 준 번호(경로는 주고받지 않는다). 파일이 없으면 `NOT_FOUND`.

use serde::Deserialize;
use serde_json::Value;

use super::Core;
use crate::protocol::CmdError;

#[derive(Deserialize)]
struct CopyArgs {
    copy: u32,
}

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    Some(match name {
        "doc_open_copy" => super::parse::<CopyArgs>(args)
            .and_then(|a| core.docs.open_copy(a.copy).map_err(CmdError::new))
            .and_then(|d| super::json(&d)),
        _ => return None,
    })
}
