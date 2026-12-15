mod ime;
mod open;

use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::sync::Arc;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::protocol::{CmdError, ErrorCode};
use serde_json::Value;
use tauri::Manager;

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

/// 주 창을 앞으로 가져온다(두 번째 실행·열기 뒤).
fn focus_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    bitgeul_core::env::scrub_rhwp_env();
    let app = tauri::Builder::default()
        // single-instance는 다른 플러그인보다 먼저 등록한다(플러그인 문서).
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            let core = app.state::<Arc<Core>>();
            let paths = open::paths_from_args(&argv, Path::new(&cwd));
            open::open_paths(app, &core, paths);
            focus_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(Core::new()))
        .invoke_handler(tauri::generate_handler![cmd, open::open_dialog])
        .setup(|app| {
            // 시작 인자로 온 문서. 화면이 아직 없어도 `DocManager`에 들어가고, 화면이 `doc_list`로 가져간다.
            let args: Vec<String> = std::env::args().collect();
            let cwd = std::env::current_dir().unwrap_or_default();
            let core = app.state::<Arc<Core>>();
            open::open_paths(app.handle(), &core, open::paths_from_args(&args, &cwd));
            ime::enable_preedit(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                let core = window.state::<Arc<Core>>();
                open::open_paths(window.app_handle(), &core, paths.clone());
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");
    app.run(|_app, _event| {
        // macOS: Finder에서 문서를 더블클릭하거나 Dock에 놓았을 때.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = _event {
            let paths: Vec<PathBuf> = urls.iter().filter_map(|u| u.to_file_path().ok()).collect();
            let core = _app.state::<Arc<Core>>();
            open::open_paths(_app, &core, paths);
            focus_main(_app);
        }
    });
}
