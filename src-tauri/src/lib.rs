mod open;

use std::sync::Arc;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::protocol::{CmdError, ErrorCode};
use serde_json::Value;

/// 화면의 모든 명령은 이 하나로 들어와 핵심부의 `dispatch`로 간다(개발 서버와 같은 길).
/// 주 스레드를 막지 않도록 `spawn_blocking` 안에서 부른다. (제대로 된 연결은 Task 10)
#[tauri::command]
async fn cmd(
    core: tauri::State<'_, Arc<Core>>,
    name: String,
    args: Option<Value>,
) -> Result<Value, CmdError> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || dispatch(&core, &name, args.unwrap_or(Value::Null)))
        .await
        .unwrap_or_else(|_| Err(CmdError::new(ErrorCode::EngineGone)))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    bitgeul_core::env::scrub_rhwp_env();
    tauri::Builder::default()
        .manage(Arc::new(Core::new()))
        .invoke_handler(tauri::generate_handler![cmd])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
