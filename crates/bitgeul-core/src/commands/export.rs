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
        "print_list" => Some(print_list(core)),
        "print_duplex" => Some(print_duplex(core, args)),
        "doc_print" => Some(doc_print(core, args)),
        _ => None,
    }
}

/// `pdf_export { docId, range? }` → `PdfExported`. 문서 옆에 쓰거나, 둘 곳이 없으면 `needsPlace: true`.
fn pdf_export(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: PdfExportArgs = super::parse(args)?;
    let out = core.docs.export_pdf(&a.doc_id, a.range.as_deref()).map_err(CmdError::new)?;
    super::json(&out.map(PdfExported::from).unwrap_or_else(PdfExported::needs_place))
}

/// `print_list {}` → `{ "printers": [{ "name", "isDefault", "duplex" }] }`(B2). 프린터를 못 읽거나 0대면 `NO_PRINTER`,
/// 답하지 않으면 `PRINTER_SILENT`.
fn print_list(core: &Core) -> Result<Value, CmdError> {
    let printers = crate::print::list(core.config().runner.as_ref()).map_err(CmdError::new)?;
    super::json(&crate::print::Printers { printers })
}

/// `print_duplex { printer }` → `{ "duplex", "duplexNone" }`. 목록에 없는 이름은 `BAD_ARGS`.
fn print_duplex(core: &Core, args: Value) -> Result<Value, CmdError> {
    #[derive(serde::Deserialize)]
    struct Args {
        printer: String,
    }
    let a: Args = super::parse(args)?;
    let got = crate::print::duplex_of(core.config().runner.as_ref(), &a.printer).map_err(CmdError::new)?;
    super::json(&got)
}

/// `doc_print { docId, printer, range?, copies?, duplex?, duplexNone? }` → `{ "job": "프린터-12" }`(B2).
fn doc_print(core: &Core, args: Value) -> Result<Value, CmdError> {
    let a: crate::print::DocPrintArgs = super::parse(args)?;
    super::json(&crate::print::print_doc(&core.docs, &a).map_err(CmdError::new)?)
}
