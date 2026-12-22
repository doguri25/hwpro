//! 공문 표기 검사(두 번째 바퀴 K1). 키도 인터넷도 쓰지 않는다.

use serde_json::Value;

use super::Core;
use crate::protocol::{CmdError, DocArgs};

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    match name {
        "doc_check" => Some(doc_check(core, args)),
        _ => None,
    }
}

/// `doc_check { docId }` → `CheckResult`(`revision`, `findings`). 문서를 바꾸지 않는다.
/// 고치는 일은 화면이 `doc_edit`의 `replaceRange`로 한다(찾아 바꾸기와 같은 길).
fn doc_check(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: DocArgs = super::parse(args)?;
    super::json(&core.docs.check(&a.doc_id).map_err(CmdError::new)?)
}
