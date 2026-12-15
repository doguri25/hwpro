use serde_json::Value;

/// 화면의 모든 명령은 이 하나로 들어와 핵심부의 `dispatch`로 간다(개발 서버와 같은 길).
#[tauri::command]
fn cmd(name: String, args: Option<Value>) -> Result<Value, String> {
    bitgeul_core::commands::dispatch(&name, args.unwrap_or(Value::Null))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![cmd])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
