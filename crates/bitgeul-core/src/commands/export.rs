//! PDF 내보내기·인쇄(`pdf_*`·`print_*`·`doc_print`). B1·B2가 채운다.
//! 새 명령은 `dispatch`에 `match name { "이름" => Some(…), _ => None }` 꼴로 더한다
//! (설정·비밀 값 저장소·실행기·캐시 폴더는 `core.config()`, 인자는 `super::parse`, 결과는 `super::json`/`super::json_short`, 오류는 `CmdError::new(ErrorCode::…)`).
//! 자기 이름이 아니면 `None`을 돌려준다 — 그러면 `UNKNOWN_COMMAND`가 된다.

use serde_json::Value;

use super::Core;
use crate::protocol::CmdError;

/// 인자·응답 타입(B1). `commands.rs`를 건드리지 않으려고 이 모듈 아래에 둔다(파일은 `commands/export_types.rs`).
#[path = "export_types.rs"]
pub mod export_types;

use export_types::{PdfExportArgs, PdfExported};

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    match name {
        "pdf_export" => Some(pdf_export(core, args)),
        _ => None,
    }
}

/// `pdf_export { docId, range? }` → `PdfExported`. 문서 옆에 쓰거나, 둘 곳이 없으면 `needsPlace: true`.
fn pdf_export(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: PdfExportArgs = super::parse(args)?;
    let out = core.docs.export_pdf(&a.doc_id, a.range.as_deref()).map_err(CmdError::new)?;
    super::json(&out.map(PdfExported::from).unwrap_or_else(PdfExported::needs_place))
}
