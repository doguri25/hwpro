//! 맥의 메뉴 막대. Tauri가 두는 메뉴는 영어이고 파일 메뉴에 여는 일이 없어 따로 짓는다.
//!
//! 메뉴는 일을 하지 않고 이름만 화면에 알린다. 글쇠로 한 것과 같은 길(App.svelte의 `run`)을 지나게 하려는 것이다.
//! 글쇠는 웹뷰가 먼저 받고, 화면이 막지 않은 것만 메뉴로 온다. 한 번 누른 글쇠가 두 번 일하지 않는다.
//! 편집·창·끝내기는 시스템의 것을 그대로 쓴다(입력칸의 붙여넣기, quit_mac.rs의 끝내기 물음).

use std::sync::Arc;

use bitgeul_core::commands::Core;
use objc2::{sel, MainThreadMarker};
use objc2_app_kit::NSApplication;
use tauri::menu::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem as Stock, Submenu, WINDOW_SUBMENU_ID};
use tauri::{AppHandle, Emitter, Manager};

/// 메뉴를 골랐다고 화면에 알리는 이벤트(페이로드: 아래 이름 하나. `ui/src/lib/appMenu.ts`와 같다).
const APP_MENU: &str = "bitgeul://menu";

const SETTINGS: &str = "settings";
const CLOSE: &str = "close";

pub fn build(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let ours = |id: &str, text: &str, key: Option<&str>| MenuItem::with_id(app, id, text, true, key);
    let line = || Stock::separator(app);
    let info = app.package_info();
    let about = AboutMetadata { name: Some("빛글".into()), version: Some(info.version.to_string()), ..Default::default() };
    Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                "빛글",
                true,
                &[
                    &Stock::about(app, Some("빛글에 관하여"), Some(about))?,
                    &line()?,
                    &ours(SETTINGS, "설정…", Some("Cmd+,"))?,
                    &line()?,
                    &Stock::services(app, Some("서비스"))?,
                    &line()?,
                    &Stock::hide(app, Some("빛글 가리기"))?,
                    &Stock::hide_others(app, Some("기타 가리기"))?,
                    &Stock::show_all(app, Some("모두 보기"))?,
                    &line()?,
                    &Stock::quit(app, Some("빛글 종료"))?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "파일",
                true,
                &[
                    &ours("newDoc", "새 문서", Some("Cmd+N"))?,
                    &ours("open", "열기…", Some("Cmd+O"))?,
                    &ours("recent", "최근 문서…", None)?,
                    &line()?,
                    &ours(CLOSE, "닫기", Some("Cmd+W"))?,
                    &ours("save", "저장", Some("Cmd+S"))?,
                    &ours("copy", "사본으로 저장…", Some("Cmd+Shift+S"))?,
                    &ours("pdf", "PDF로 내보내기…", Some("Cmd+Shift+E"))?,
                    &line()?,
                    &ours("print", "인쇄…", Some("Cmd+P"))?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "편집",
                true,
                &[
                    &Stock::undo(app, Some("실행 취소"))?,
                    &Stock::redo(app, Some("실행 복귀"))?,
                    &line()?,
                    &Stock::cut(app, Some("오려두기"))?,
                    &Stock::copy(app, Some("복사하기"))?,
                    &Stock::paste(app, Some("붙여넣기"))?,
                    &Stock::select_all(app, Some("전체 선택"))?,
                ],
            )?,
            &Submenu::with_items(app, "보기", true, &[&Stock::fullscreen(app, Some("전체 화면 시작"))?])?,
            &Submenu::with_id_and_items(
                app,
                WINDOW_SUBMENU_ID,
                "윈도우",
                true,
                &[&Stock::minimize(app, Some("최소화"))?, &Stock::maximize(app, Some("확대/축소"))?],
            )?,
        ],
    )
}

pub fn chosen(app: &AppHandle, event: &MenuEvent) {
    // 파일 창이 떠 있으면 그 창의 차례다: Cmd+W가 뒤의 문서를 닫지 않게 한다.
    if crate::open::asking() {
        return;
    }
    let id = event.id().as_ref();
    let main = app.get_webview_window("main");
    // "빛글에 관하여" 창이 앞에 있으면 닫기는 그 창의 것이다.
    if id == CLOSE && !main.as_ref().is_some_and(|w| w.is_focused().unwrap_or(true)) {
        close_front();
        return;
    }
    let docs = app.try_state::<Arc<Core>>().map_or(0, |core| core.docs.list().len());
    if id == CLOSE && docs == 0 {
        // 닫을 문서가 없으면 창을 닫는다. 창의 닫기 단추와 같이 끝내기 문지기(exit.rs)를 지난다.
        if let Some(w) = main {
            let _ = w.close();
        }
        return;
    }
    crate::focus_main(app);
    let _ = app.emit(APP_MENU, id);
}

/// 글쇠를 받고 있는 창이 스스로 닫히게 한다(시스템의 "닫기"와 같다). 그런 창이 없으면 아무 일도 없다.
fn close_front() {
    let Some(main) = MainThreadMarker::new() else { return };
    // SAFETY: `performClose:`는 보낸 이를 받는 `NSWindow`의 메서드이고, 받을 이가 없으면 AppKit이 버린다.
    unsafe { NSApplication::sharedApplication(main).sendAction_to_from(sel!(performClose:), None, None) };
}
