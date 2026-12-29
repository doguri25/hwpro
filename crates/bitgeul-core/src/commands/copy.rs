//! 다른 형식으로 바꿔 보기와 방금 만든 사본 열기. 사본과 다른 형식으로 쓰는 것 자체는 대화 상자(`save_copy_dialog`, `save_convert_dialog`)를
//! 거치므로 앱 쪽에 있다.
//!
//! - `doc_convert { docId, to? }` → `ConvertReport`. 바꿔 두고 달라지는 것을 알린다(파일은 쓰지 않는다). 갈 수 있는 형식은 `convert::targets`가 정하고 그 밖은 `NOT_EDITABLE`.
//! - `doc_open_copy { copy }` → `DocSummary`. `copy`는 사본 저장이 준 번호(경로는 주고받지 않는다). 파일이 없으면 `NOT_FOUND`.

use serde::Deserialize;
use serde_json::Value;

use super::Core;
use crate::protocol::{CmdError, DocFormat};

#[derive(Deserialize)]
struct CopyArgs {
    copy: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConvertArgs {
    doc_id: String,
    /// 바꿀 형식. 없으면 그 문서에 먼저 권하는 것.
    to: Option<DocFormat>,
}

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    Some(match name {
        "doc_open_copy" => super::parse::<CopyArgs>(args)
            .and_then(|a| core.docs.open_copy(a.copy).map_err(CmdError::new))
            .and_then(|d| super::json(&d)),
        "doc_convert" => super::parse::<ConvertArgs>(args)
            .and_then(|a| core.docs.convert(&a.doc_id, a.to).map_err(CmdError::new))
            .and_then(|r| super::json(&r)),
        _ => return None,
    })
}
