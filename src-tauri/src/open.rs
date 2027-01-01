//! 파일이 들어오는 모든 길(대화 상자, 끌어 놓기, 실행 인자, 두 번째 실행, macOS Opened)이 여기를 지난다.
//! 화면부는 경로를 보내지 못한다. 경로는 Rust가 받은 것만 `DocManager`로 간다. (그림 경로는 `pictures.rs`가 따로 받는다.)

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use bitgeul_core::commands::Core;
use bitgeul_core::protocol::{CmdError, DocSummary, ErrorCode, SavedAs, SavedCopy};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, Wry};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

/// 문서가 화면 밖에서 생겼을 때 화면에 알리는 이벤트(페이로드: `DocSummary[]`).
pub const DOCS_ADDED: &str = "bitgeul://docs-added";

/// 실행 인자에서 파일 경로만 고른다. 첫 인자(실행 파일)와 `-`로 시작하는 것은 뺀다.
/// 상대 경로는 `cwd` 기준이다.
pub fn paths_from_args(args: &[String], cwd: &Path) -> Vec<PathBuf> {
    args.iter()
        .skip(1)
        .filter(|a| !a.is_empty() && !a.starts_with('-'))
        .map(|a| {
            let p = PathBuf::from(a);
            if p.is_absolute() {
                p
            } else {
                cwd.join(p)
            }
        })
        .collect()
}

/// 이벤트 없이 차례로 연다. 확장자로 거르지 않는다(형식은 핵심부가 판별한다).
pub fn open_paths_in_core(core: &Core, paths: &[PathBuf]) -> Vec<DocSummary> {
    paths.iter().map(|p| core.docs.open_path(p)).collect()
}

/// 차례로 열고 결과를 `DOCS_ADDED`로 화면에 알린다.
pub fn open_paths(app: &AppHandle, core: &Core, paths: Vec<PathBuf>) -> Vec<DocSummary> {
    let opened = open_paths_in_core(core, &paths);
    if !opened.is_empty() {
        // 화면이 아직 없으면 받는 쪽이 없다. 그때는 화면이 시작하며 `doc_list`로 가져간다.
        let _ = app.emit(DOCS_ADDED, &opened);
    }
    opened
}

/// 떠 있는 파일 창의 수.
static ASKING: AtomicUsize = AtomicUsize::new(0);

/// 파일 창이 떠 있는가(맥의 메뉴가 본다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn asking() -> bool {
    ASKING.load(Ordering::SeqCst) > 0
}

/// 파일 창의 주인으로 알려 줄 앱의 창. 창의 화면 연결까지 물으면 X11에서 tao가 물을 때마다 연결을 새로 열고 닫지 않아(tao 0.38
/// `linux/event_loop.rs`), 파일 창을 이백 번쯤 띄우면 X 서버가 어느 앱의 창도 더 받지 않는다. rfd의 GTK 창은 창만 쓰므로 연결은 비워 준다.
#[cfg(target_os = "linux")]
struct Owner(tauri::WebviewWindow);

#[cfg(target_os = "linux")]
mod owner {
    use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle, XlibDisplayHandle};

    impl HasWindowHandle for super::Owner {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            self.0.window_handle()
        }
    }

    impl HasDisplayHandle for super::Owner {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            // SAFETY: 가리키는 연결이 없다(`None`). 살아 있어야 할 것이 없다.
            Ok(unsafe { DisplayHandle::borrow_raw(XlibDisplayHandle::new(None, 0).into()) })
        }
    }
}

/// 맥에 파일 창을 하나 달라고 해 보고 버린다. 주 스레드가 답할 때까지 `wait`만 기다리며, 창을 받았으면 참.
///
/// 파일 창은 앱 밖의 일꾼(`com.apple.appkit.xpc.openAndSavePanelService`)이 그린다. 일꾼을 못 만나면 `+[NSOpenPanel openPanel]`이
/// 빈 값을 주는데, rfd(0.18)와 objc2-app-kit(0.3.2)은 빈 값이 없다고 보아 주 스레드에서 패닉하고 앱이 꺼진다. 맥 15와 26에서 잰 것:
/// - 일꾼은 앱이 파일 창을 처음 부를 때 나서고, 60초 안에 나서지 않으면 빈 값이다(느린 기계).
/// - 일꾼이 나서기 앞에 켜 둔 앱의 묶음이 바뀌면(업데이트) 끌 때까지 빈 값이다. 먼저 나서 있으면 바뀐 뒤에도 된다.
#[cfg(target_os = "macos")]
fn try_panel(app: &AppHandle, save: bool, wait: std::time::Duration) -> bool {
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    let (tx, rx) = std::sync::mpsc::channel();
    let asked = app.run_on_main_thread(move || {
        let given = autoreleasepool(|_| {
            // SAFETY: 주 스레드에서, 인자 없는 두 클래스 메서드를 부른다. 빈 값도 받는다.
            let panel: Option<Retained<AnyObject>> = unsafe {
                if save {
                    msg_send![class!(NSSavePanel), savePanel]
                } else {
                    msg_send![class!(NSOpenPanel), openPanel]
                }
            };
            panel.is_some()
        });
        let _ = tx.send(given);
    });
    asked.is_ok() && rx.recv_timeout(wait).unwrap_or(false)
}

/// 맥이 파일 창을 내주는가. 띄우기 앞에 본다.
#[cfg(target_os = "macos")]
fn panel_given(app: &AppHandle, save: bool) -> bool {
    try_panel(app, save, std::time::Duration::from_secs(120))
}

/// 켜 둔 앱을 새 판으로 바꾸기 앞에 파일 창의 일꾼을 깨운다. 바꾼 뒤에도 이름 없는 문서를 저장할 자리를 물어야 한다.
#[cfg(target_os = "macos")]
pub fn wake_panels(app: &AppHandle) {
    if !try_panel(app, true, std::time::Duration::from_secs(20)) {
        eprintln!("빛글: 바꾸기 앞에 맥의 파일 창을 깨우지 못함");
    }
}

#[cfg(not(target_os = "macos"))]
fn panel_given(_app: &AppHandle, _save: bool) -> bool {
    true
}

/// 여는 창을 띄우고 답을 기다린다. 맥이 창을 내주지 않으면 `NO_FILE_PANEL`.
pub fn ask<T>(app: &AppHandle, show: impl FnOnce(FileDialogBuilder<Wry>) -> T) -> Result<T, CmdError> {
    ask_with(app, false, show)
}

/// 파일 창을 앱의 창에 붙여 띄운다. 붙이지 않으면 우분투에서 앱의 창 뒤로 숨을 수 있다.
fn ask_with<T>(app: &AppHandle, save: bool, show: impl FnOnce(FileDialogBuilder<Wry>) -> T) -> Result<T, CmdError> {
    struct Down;
    impl Drop for Down {
        fn drop(&mut self) {
            ASKING.fetch_sub(1, Ordering::SeqCst);
        }
    }
    ASKING.fetch_add(1, Ordering::SeqCst);
    let _down = Down;
    if !panel_given(app, save) {
        return Err(CmdError::new(ErrorCode::NoFilePanel));
    }
    let dialog = app.dialog().file();
    let main = app.get_webview_window("main");
    #[cfg(target_os = "linux")]
    let main = main.map(Owner);
    Ok(show(match main {
        Some(w) => dialog.set_parent(&w),
        None => dialog,
    }))
}

/// 저장할 자리를 묻는다(`dir`에서 시작하고 이름 `name`을 채워 둔다). 취소하면 `None`.
pub fn ask_save(app: &AppHandle, label: &str, exts: &[&str], name: String, dir: Option<PathBuf>) -> Result<Option<PathBuf>, CmdError> {
    let picked = ask_with(app, true, |d| {
        let d = d.add_filter(label, exts).set_file_name(name);
        match dir {
            Some(dir) => d.set_directory(dir),
            None => d,
        }
        .blocking_save_file()
    })?;
    picked.map(|p| p.into_path().map_err(|_| CmdError::new(ErrorCode::WriteFailed))).transpose()
}

/// 여는 창의 거르개 묶음(이름, 확장자). 우분투의 창(GTK)은 확장자의 대소문자를 가려 `IMG_0001.JPG`를 감추므로 대문자 꼴을
/// 함께 넣고, 섞어 쓴 이름(`.Jpg`)도 고를 수 있게 "모든 파일"을 둔다. 맥의 창은 가리지 않으므로 그대로다.
fn open_filters(label: &str, exts: &[&str], gtk: bool) -> Vec<(String, Vec<String>)> {
    let mut all: Vec<String> = exts.iter().map(|e| e.to_string()).collect();
    if !gtk {
        return vec![(label.into(), all)];
    }
    all.extend(exts.iter().map(|e| e.to_ascii_uppercase()));
    vec![(label.into(), all), ("모든 파일".into(), vec!["*".into()])]
}

/// 여는 창에 거르개를 건다. 형식은 고른 뒤에 내용으로 다시 본다.
pub fn filtered<R: Runtime>(dialog: FileDialogBuilder<R>, label: &str, exts: &[&str]) -> FileDialogBuilder<R> {
    open_filters(label, exts, cfg!(target_os = "linux")).into_iter().fold(dialog, |d, (name, exts)| {
        d.add_filter(name, &exts.iter().map(String::as_str).collect::<Vec<_>>())
    })
}

/// 열기 대화 상자. 취소하면 `[]`. 결과는 호출한 화면이 직접 받는다(이벤트는 보내지 않는다).
#[tauri::command]
pub async fn open_dialog(
    app: AppHandle,
    core: State<'_, Arc<Core>>,
) -> Result<Vec<DocSummary>, CmdError> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let picked = ask(&app, |d| filtered(d, "문서", &["hwp", "hwpx", "hml", "md", "markdown", "odt"]).blocking_pick_files())?;
        let paths: Vec<PathBuf> = picked
            .unwrap_or_default()
            .into_iter()
            .filter_map(|f| f.into_path().ok())
            .collect();
        Ok(open_paths_in_core(&core, &paths))
    })
    .await
    .unwrap_or_else(|_| Err(CmdError::new(ErrorCode::EngineGone)))
}

/// 저장 대화 상자의 확장자 필터. 지금 이름의 확장자가 마크다운·ODT면 그 형식만 보이게 한다
/// (맥은 필터에 없는 확장자를 붙여 `.md`가 `.hwp`로 바뀔 수 있다). 그 밖에는 한글 문서 둘.
fn save_filter(name: &str) -> (&'static str, &'static [&'static str]) {
    let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        Some("md" | "markdown") => ("마크다운 문서", &["md", "markdown"]),
        Some("odt") => ("ODT 문서", &["odt"]),
        _ => ("한글 문서", &["hwp", "hwpx"]),
    }
}

/// 다른 곳에 저장 대화 상자(`save_as_dialog { docId }`). 지금 이름을 채우고, 임시 폴더가 아니면 지금 폴더에서 시작한다.
/// 고른 경로는 Rust 안에서만 쓴다(화면부로 가지 않는다). 취소하면 `null`, 저장하면 새 요약(이름·저장 상태가 바뀜).
/// 실패하면 `WRITE_FAILED`(고칠 수 없는 문서는 `NOT_EDITABLE`, 확장자를 붙인 이름이 이미 있으면 `NAME_TAKEN`), 문서의 자리·상태는 그대로다.
#[tauri::command]
pub async fn save_as_dialog(
    app: AppHandle,
    core: State<'_, Arc<Core>>,
    doc_id: String,
) -> Result<Option<SavedAs>, CmdError> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (name, dir) = core.docs.save_as_hint(&doc_id).map_err(CmdError::new)?;
        let (label, exts) = save_filter(&name);
        let Some(path) = ask_save(&app, label, exts, name, dir)? else {
            return Ok(None);
        };
        core.docs.save_as_told(&doc_id, &path).map(Some).map_err(CmdError::new)
    })
    .await
    .unwrap_or_else(|_| Err(CmdError::new(ErrorCode::EngineGone)))
}

/// 사본에 권할 이름: `보고.hwpx` → `보고 (사본).hwpx`.
fn copy_name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} (사본).{ext}"),
        _ => format!("{name} (사본)"),
    }
}

/// 사본 저장 대화 상자(`save_copy_dialog { docId }`). 원본 문서의 자리·이름·저장 상태는 그대로다.
/// 답은 `{ copy, name }`(경로는 가지 않는다, 열기는 `doc_open_copy`). 취소하면 `null`.
#[tauri::command]
pub async fn save_copy_dialog(
    app: AppHandle,
    core: State<'_, Arc<Core>>,
    doc_id: String,
) -> Result<Option<SavedCopy>, CmdError> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (name, dir) = core.docs.save_as_hint(&doc_id).map_err(CmdError::new)?;
        let (label, exts) = save_filter(&name);
        let Some(path) = ask_save(&app, label, exts, copy_name(&name), dir)? else {
            return Ok(None);
        };
        core.docs.save_copy(&doc_id, &path).map(Some).map_err(CmdError::new)
    })
    .await
    .unwrap_or_else(|_| Err(CmdError::new(ErrorCode::EngineGone)))
}

/// 다른 형식으로 저장하는 대화 상자(`save_convert_dialog { docId, ticket }`). `ticket`은 `doc_convert`가 준 번호다. 원본 문서의
/// 자리·이름·저장 상태는 그대로다. 답은 사본 저장과 같다. 그사이 문서를 고쳤으면 쓰지 않고 `CONVERT_STALE`.
#[tauri::command]
pub async fn save_convert_dialog(
    app: AppHandle,
    core: State<'_, Arc<Core>>,
    doc_id: String,
    ticket: u32,
) -> Result<Option<SavedCopy>, CmdError> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (name, dir) = core.docs.convert_hint(&doc_id, ticket).map_err(CmdError::new)?;
        // 다른 형식의 확장자를 함께 보이면 그 이름을 고를 수 있어, 바꾼 형식 하나만 보인다.
        let ext = name.rsplit_once('.').map_or("hwpx", |(_, e)| e).to_owned();
        let kind = match ext.as_str() {
            "md" => "마크다운",
            "odt" => "ODT 문서",
            _ => "한글 문서",
        };
        let Some(path) = ask_save(&app, kind, &[ext.as_str()], name, dir)? else {
            return Ok(None);
        };
        core.docs.save_converted(&doc_id, ticket, &path).map(Some).map_err(CmdError::new)
    })
    .await
    .unwrap_or_else(|_| Err(CmdError::new(ErrorCode::EngineGone)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bitgeul_core::commands::dispatch;
    use bitgeul_core::testkit::write_fixture_dir;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn paths_from_args_skips_exe_and_flags_and_resolves_relative() {
        let got = paths_from_args(
            &s(&["bitgeul", "a.hwp", "--flag", "/abs/b.hwpx"]),
            Path::new("/home/u"),
        );
        assert_eq!(got, vec![PathBuf::from("/home/u/a.hwp"), PathBuf::from("/abs/b.hwpx")]);
    }

    #[test]
    fn gtk_dialogs_show_upper_case_names_too() {
        let gtk = open_filters("그림", &["jpg", "heic"], true);
        assert_eq!(gtk, vec![("그림".into(), s(&["jpg", "heic", "JPG", "HEIC"])), ("모든 파일".into(), s(&["*"]))]);
        assert_eq!(open_filters("그림", &["jpg", "heic"], false), vec![("그림".into(), s(&["jpg", "heic"]))]);
    }

    #[test]
    fn save_filter_follows_the_name_extension() {
        assert_eq!(save_filter("메모.md").1, &["md", "markdown"]);
        assert_eq!(save_filter("메모.MARKDOWN").1, &["md", "markdown"]);
        assert_eq!(save_filter("a.odt").1, &["odt"]);
        assert_eq!(save_filter("a.hwpx").1, &["hwp", "hwpx"]);
        assert_eq!(save_filter("새 문서 1").1, &["hwp", "hwpx"]);
        assert_eq!(save_filter("새 문서 1.md").1, &["md", "markdown"]);
        assert_eq!(save_filter("새 문서 1.odt").1, &["odt"]);
    }

    #[test]
    fn copy_name_keeps_the_extension() {
        assert_eq!(copy_name("보고.hwpx"), "보고 (사본).hwpx");
        assert_eq!(copy_name("2.차 보고.hwp"), "2.차 보고 (사본).hwp");
        assert_eq!(copy_name("새 문서 1"), "새 문서 1 (사본)");
    }

    #[test]
    fn paths_from_args_without_files_is_empty() {
        assert!(paths_from_args(&s(&["bitgeul"]), Path::new("/x")).is_empty());
        assert!(paths_from_args(&s(&["bitgeul", "-psn_0_1", "-"]), Path::new("/x")).is_empty());
        assert!(paths_from_args(&[], Path::new("/x")).is_empty());
    }

    #[test]
    fn startup_args_are_listed_by_doc_list() {
        let dir = std::env::temp_dir().join(format!("bitgeul-open-{}", std::process::id()));
        let files = write_fixture_dir(&dir).unwrap();
        let four = files.iter().find(|p| p.ends_with("four-pages.hwpx")).unwrap().clone();
        let core = Core::new();
        let args = s(&["bitgeul", four.to_str().unwrap()]);
        let opened = open_paths_in_core(&core, &paths_from_args(&args, &dir));
        assert_eq!(opened.len(), 1);
        let list = dispatch(&core, "doc_list", serde_json::Value::Null).unwrap();
        let list = list.as_array().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["docId"], opened[0].doc_id);
        assert_eq!(list[0]["name"], "four-pages.hwpx");
        // 같은 파일을 한 번 더(두 번째 실행)는 새 문서를 만들지 않는다.
        let again = open_paths_in_core(&core, &[four]);
        assert_eq!(again[0].doc_id, opened[0].doc_id);
        assert!(again[0].existing);
        assert_eq!(core.docs.list().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_becomes_a_failed_doc_not_a_panic() {
        let core = Core::new();
        let r = open_paths_in_core(&core, &[PathBuf::from("/nonexistent/없는.hwp")]);
        assert_eq!(r.len(), 1);
        assert_eq!(core.docs.list().len(), 1);
    }
}
