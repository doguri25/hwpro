mod ime;
mod open;

use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{CmdError, ErrorCode};
use serde_json::Value;
use tauri::Manager;

/// 앱을 끝낼 때 남은 저장을 기다리는 한도.
const EXIT_FLUSH: Duration = Duration::from_secs(60);

/// 앱 데이터 폴더(우분투 `~/.local/share/kr.bitgeul.editor/`, 맥 `~/Library/Application Support/kr.bitgeul.editor/`)에
/// 보관함을 두고, 기본 임시 폴더 규칙(메일 첨부 등은 그 자리에 저장하지 않음)을 쓴다.
fn make_core(app: &tauri::App) -> Result<Core, Box<dyn std::error::Error>> {
    let mut cfg = CoreConfig::new(app.path().app_data_dir()?);
    cfg.temp_roots = bitgeul_core::fsio::default_temp_roots();
    Ok(Core::with_config(cfg))
}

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
            // `Core`는 setup에서 만든다. 그 전에 온 두 번째 실행은 창만 앞으로 가져온다.
            if let Some(core) = app.try_state::<Arc<Core>>() {
                let paths = open::paths_from_args(&argv, Path::new(&cwd));
                open::open_paths(app, &core, paths);
            }
            focus_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![cmd, open::open_dialog, open::save_as_dialog])
        .setup(|app| {
            app.manage(Arc::new(make_core(app)?));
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
                if let Some(core) = window.try_state::<Arc<Core>>() {
                    open::open_paths(window.app_handle(), &core, paths.clone());
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");
    // 앱 종료: 처음 한 번은 막고(남은 저장을 끝낸 뒤 스스로 끝낸다), 그 뒤 요청(우리의 exit 포함)은 막지 않는다.
    let flushing = AtomicBool::new(false);
    app.run(move |app, event| {
        if let tauri::RunEvent::ExitRequested { api, .. } = &event {
            if !flushing.swap(true, Ordering::SeqCst) {
                api.prevent_exit();
                let app = app.clone();
                std::thread::spawn(move || {
                    if let Some(core) = app.try_state::<Arc<Core>>() {
                        if !core.docs.flush_all(EXIT_FLUSH) {
                            eprintln!("빛글: 종료 전 저장을 {EXIT_FLUSH:?} 안에 끝내지 못함");
                        }
                    }
                    app.exit(0);
                });
            }
        }
        // macOS: Finder에서 문서를 더블클릭하거나 Dock에 놓았을 때.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = &event {
            let paths: Vec<PathBuf> = urls.iter().filter_map(|u| u.to_file_path().ok()).collect();
            if let Some(core) = app.try_state::<Arc<Core>>() {
                open::open_paths(app, &core, paths);
            }
            focus_main(app);
        }
    });
}
