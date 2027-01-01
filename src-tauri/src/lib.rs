#[cfg(target_os = "macos")]
mod app_menu;
mod audio;
mod clipboard;
#[cfg(target_os = "macos")]
mod defaults_mac;
mod exit;
mod ime;
mod link;
mod mic;
mod open;
mod pdf_place;
mod pictures;
mod quit_mac;
mod relaunch;
mod secret_os;
mod update;

use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{CmdError, ErrorCode};
use bitgeul_core::update::handover;
use serde_json::Value;
use tauri::{Emitter, Manager};

use exit::{ExitGate, EXIT_FLUSH};

/// 앱을 끝낼 때 돌던 전사가 그만두기를 기다리는 한도.
const EXIT_REC: Duration = Duration::from_secs(1);

/// 앱 데이터 폴더(우분투 `~/.local/share/kr.bitgeul.editor/`, 맥 `~/Library/Application Support/kr.bitgeul.editor/`)에
/// 보관함을 두고, 기본 임시 폴더 규칙(메일 첨부 등은 그 자리에 저장하지 않음)을 쓴다.
fn make_core(app: &tauri::App) -> Result<Core, Box<dyn std::error::Error>> {
    let mut cfg = CoreConfig::new(app.path().app_data_dir()?);
    cfg.temp_roots = bitgeul_core::fsio::default_temp_roots();
    cfg.secret = Arc::new(secret_os::OsStore::new());
    // 우분투에서는 웹뷰가 같은 데이터 폴더를 먼저 쓴다. 폴더 이름이 앱 식별자와 같으면 비어 있지 않아도 모두 제거의 표식을 둔다.
    cfg.own_dir_name = Some(app.config().identifier.clone());
    cfg.recorder = Arc::new(bitgeul_core::rec::Recorder::new(audio::CpalSource::opener()));
    // 입력기 점검(scripts/check-ime.sh)이 제안 카드를 띄울 때 쓰는 가짜 AI 제공자. 배포하는 빌드에는 들어가지 않는다.
    #[cfg(debug_assertions)]
    if std::env::var_os("BITGEUL_AI_FAKE").is_some_and(|v| v == "1") {
        cfg.ai = Some(Arc::new(bitgeul_core::ai::fake::FakeProvider::append_to_selection(" (고침)")));
    }
    // 자동 업데이트. 새 버전을 깐 뒤에는 실행 파일 경로가 달라 보일 수 있으므로 켤 때 붙잡는다.
    cfg.update = std::env::current_exe().ok().and_then(bitgeul_core::update::UpdateConfig::from_build);
    // 기본 앱으로 쓸지 묻고 바꾸는 일. 설치한 앱에서만 된다(각 구현의 `usable`).
    #[cfg(target_os = "linux")]
    {
        cfg.default_apps = std::env::current_exe().ok().and_then(|exe| {
            let apps = bitgeul_core::defaults::XdgDefaults::from_env(cfg.runner.clone(), &exe)?;
            Some(Arc::new(apps) as Arc<dyn bitgeul_core::defaults::DefaultApps>)
        });
    }
    #[cfg(target_os = "macos")]
    {
        cfg.default_apps = std::env::current_exe().ok().map(|exe| {
            Arc::new(defaults_mac::MacDefaults::new(&exe)) as Arc<dyn bitgeul_core::defaults::DefaultApps>
        });
    }
    cfg.doc_fonts = Some(Arc::new(BundledFonts(app.handle().clone())));
    Ok(Core::with_config(cfg))
}

/// 실행 파일에 담긴 화면 묶음에서 문서 글꼴을 읽는다. 자리는 `ui/vite.config.ts`의 `assetFileNames`가 정한다.
/// `pnpm dev`로 띄운 창에는 화면 묶음이 없어 읽지 못하고, PDF는 이 컴퓨터의 글꼴로 나온다.
struct BundledFonts(tauri::AppHandle);

impl bitgeul_core::docfonts::FontFiles for BundledFonts {
    fn read(&self, file: &str) -> Option<Vec<u8>> {
        self.0.asset_resolver().get(format!("assets/fonts/{file}")).map(|a| a.bytes)
    }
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

/// 시작할 때 문서를 여는 차례: 실행 인자로 온 문서를 먼저, 그다음 이름 없는 폴더의 문서를 되살린다(한 번만).
/// 지난번에 열어 둔 탭은 화면이 뜬 뒤 `session_restore`로 연다(끊긴 드라이브의 파일이 창 띄우기를 붙들지 않게).
/// 두 번째 실행에서 넘어온 인자(single-instance)에는 쓰지 않는다 — 이미 되살린 뒤다.
fn startup_docs(core: &Core, paths: &[std::path::PathBuf]) -> Vec<bitgeul_core::protocol::DocSummary> {
    let mut docs = open::open_paths_in_core(core, paths);
    docs.extend(core.docs.restore_untitled());
    docs
}

/// 주 창을 앞으로 가져온다(두 번째 실행·열기 뒤).
fn focus_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// 첫 인자가 맥의 심부름이면 그 일을 하고 끝 코드를 준다. 보통 실행이면 `None`.
fn side_job(first: Option<&std::ffi::OsStr>) -> Option<i32> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    match first?.to_str()? {
        relaunch::WAIT_ARG => Some(relaunch::helper_main()),
        handover::TAKE_ARG => {
            let taken = handover::take(&secret_os::OsStore::new(), std::io::stdin(), std::io::stdout());
            Some(i32::from(!taken))
        }
        _ => None,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 창 없이 한 가지 일만 하고 끝나는 실행. 창·single-instance·스레드가 생기기 전에 갈라진다.
    if let Some(code) = side_job(std::env::args_os().nth(1).as_deref()) {
        std::process::exit(code);
    }
    bitgeul_core::env::scrub_rhwp_env();
    // 답하지 않는 세션 버스는 GTK·single-instance를 끝없이 기다리게 한다. 스레드가 생기기 전에 본다.
    #[cfg(target_os = "linux")]
    bitgeul_core::env::drop_silent_session_bus();
    let app = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let app = app.menu(app_menu::build).on_menu_event(|app, event| app_menu::chosen(app, &event));
    let app = app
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
        .invoke_handler(tauri::generate_handler![
            cmd,
            open::open_dialog,
            open::save_as_dialog,
            open::save_copy_dialog,
            open::save_convert_dialog,
            pdf_place::pdf_save_dialog,
            pictures::picture_dialog,
            pictures::pictures_from_drop,
            pictures::picture_read,
            pictures::pictures_done,
            exit::exit_busy,
            exit::exit_cancelled,
            exit::exit_confirmed,
            exit::exit_settled,
            exit::restart_app,
            mic::mic_settings,
            clipboard::clip_mark,
            clipboard::clip_read,
            clipboard::clip_write,
            link::open_link
        ])
        .setup(|app| {
            app.manage(Arc::new(make_core(app)?));
            app.manage(Arc::new(ExitGate::default()));
            app.manage(Arc::new(pictures::PickStore::default()));
            // 시작 인자로 온 문서. 화면이 아직 없어도 `DocManager`에 들어가고, 화면이 `doc_list`로 가져간다.
            let args: Vec<String> = std::env::args().collect();
            let cwd = std::env::current_dir().unwrap_or_default();
            let core = app.state::<Arc<Core>>();
            // 인자 문서 → 다시 켜기 앞의 문서 → 이름 없는 문서 차례(화면이 `doc_list`로 가져가는 순서가 된다).
            let opened = startup_docs(&core, &open::paths_from_args(&args, &cwd));
            if !opened.is_empty() {
                let _ = app.emit(open::DOCS_ADDED, &opened);
            }
            update::start(app.handle(), &core);
            ime::connect(app.handle());
            clipboard::watch();
            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, position }) => {
                // 그림 확장자는 문서로 열지 않고 묶음으로 들고 있다가 화면이 놓은 자리에 넣게 한다(pictures.rs). 사진을 먼저 알린다:
                // 문서를 먼저 열면 새 탭이 앞에 와, 사진이 놓은 문서가 아니라 그 탭으로 간다.
                let (pics, docs) = pictures::split_dropped(paths.clone());
                if let Some(store) = window.try_state::<Arc<pictures::PickStore>>() {
                    let at = position.to_logical::<f64>(window.scale_factor().unwrap_or(1.0));
                    pictures::announce_pictures(window.app_handle(), &store, pics, docs.len(), at.x, at.y);
                }
                if let Some(core) = window.try_state::<Arc<Core>>() {
                    open::open_paths(window.app_handle(), &core, docs);
                }
            }
            // 창 닫기: 남은 저장을 끝내고, 저장할 곳 필요·문제인 문서가 있으면 화면에 묻는다(exit.rs).
            tauri::WindowEvent::CloseRequested { api, .. } => {
                if let Some(gate) = window.try_state::<Arc<ExitGate>>() {
                    if gate.inner().request(window.app_handle(), true) {
                        api.prevent_close();
                    }
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");
    // 맥의 Cmd+Q·Dock의 종료·로그아웃도 문지기를 거치게 한다. 델리게이트는 위에서 앱을 지을 때 앉는다.
    #[cfg(target_os = "macos")]
    quit_mac::install(app.handle());
    // 앱 끝내기: 창 닫기와 같은 문지기(exit.rs). 창이 이미 없으면(마지막 창이 사라진 뒤) 묻지 않고 저장만 한 뒤 끝낸다.
    app.run(move |app, event| {
        if let tauri::RunEvent::ExitRequested { api, code, .. } = &event {
            let window_alive = code.is_some() && app.get_webview_window("main").is_some();
            match app.try_state::<Arc<ExitGate>>() {
                Some(gate) if gate.inner().request(app, window_alive) => api.prevent_exit(),
                _ => {}
            }
        }
        // 문지기가 끝내기로 하지 않았는데 온 끝내기(맥이 물음 없이 끝낼 때, quit_mac.rs)는 막을 수 없다. 남은 저장만 한다. 끝내기로
        // 한 뒤 여기까지 오는 사이에 들어온 고침도 저장한다.
        if let tauri::RunEvent::Exit = &event {
            let gate = app.try_state::<Arc<ExitGate>>();
            if let Some(core) = app.try_state::<Arc<Core>>() {
                let limit = gate.as_ref().map_or(Some(EXIT_FLUSH), |g| g.last_flush(|| exit::unsaved(&core)));
                if let Some(limit) = limit.filter(|l| !core.docs.flush_all(*l)) {
                    eprintln!("빛글: 종료 전 저장을 {limit:?} 안에 끝내지 못함");
                }
                // 녹음 중이면 멈춰 소리 파일을 닫는다. 멈춘 뒤의 정밀 전사는 마저 하지 않는다(받아 적은 줄은 남는다).
                core.config().recorder.shut_down(EXIT_REC);
                // 저장이 끝난 뒤: 다시 열 문서 남기기, 맥에서 새 버전으로 바꿔 넣기(update.rs).
                let restarting = gate.is_some_and(|g| g.restarting());
                update::on_exit(&core, restarting);
                if restarting {
                    relaunch::at_exit(app, &core);
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use bitgeul_core::protocol::{DocFormat, EditCmd, TextPos};
    use bitgeul_core::testkit::write_fixture_dir;

    #[test]
    fn startup_order_args_then_untitled() {
        let base = std::env::temp_dir().join(format!("bitgeul-startup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("data");
        let files = write_fixture_dir(&base.join("fix")).unwrap();
        let four = files.iter().find(|p| p.ends_with("four-pages.hwpx")).unwrap().clone();
        // 이전 실행: 글을 쓴 이름 없는 문서 하나를 남기고 끝낸다.
        let first = Core::with_config(CoreConfig::new(data.clone()));
        let s = first.docs.new_doc(DocFormat::Hwpx).unwrap();
        first.docs.wait_settled(&s.doc_id, Duration::from_secs(30)).unwrap();
        let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
        first.docs.edit(&s.doc_id, vec![EditCmd::InsertText { at, text: "남음".into() }]).unwrap();
        assert!(first.docs.flush_all(Duration::from_secs(30)));
        drop(first);
        // 이번 실행: 인자 문서 뒤에 이름 없는 문서가 이어진다.
        let core = Core::with_config(CoreConfig::new(data));
        let docs = startup_docs(&core, &[four]);
        let names: Vec<&str> = docs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["four-pages.hwpx", "새 문서 1"]);
        assert_eq!(core.docs.list().len(), 2);
        // 두 번째 실행에서 넘어온 인자는 `open_paths_in_core`만 쓰므로 되살리지 않는다(이미 열려 있어 겹치지도 않는다).
        assert_eq!(core.docs.restore_untitled().len(), 0);
        let _ = std::fs::remove_dir_all(&base);
    }

}
