//! 운영체제 클립보드의 글 읽고 쓰기(종이의 오른쪽 단추 메뉴). 웹뷰는 메뉴에서 `navigator.clipboard.readText()`를
//! 막거나(WebKitGTK) 따로 묻는다(맥). 클립보드 글은 기록에 남기지 않는다. 화면은 붙여넣기를 고른 순간에만 읽는다.

use std::sync::mpsc::{sync_channel, SyncSender};
use std::time::Duration;

use tauri::AppHandle;

/// 주 스레드의 답(다른 앱이 가진 클립보드의 답 포함)을 기다리는 한도.
const WAIT: Duration = Duration::from_secs(1);

/// `f`를 주 스레드에서 부르고 답을 기다린다(GTK는 주 스레드에서만 부른다). 부를 수 없거나 한도를 넘으면 None.
async fn on_main<T: Send + 'static>(app: AppHandle, f: impl FnOnce(SyncSender<T>) + Send + 'static) -> Option<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let (tx, rx) = sync_channel(1);
        app.run_on_main_thread(move || f(tx)).ok()?;
        rx.recv_timeout(WAIT).ok()
    })
    .await
    .ok()
    .flatten()
}

#[cfg(target_os = "linux")]
mod os {
    use super::SyncSender;

    pub fn read(tx: SyncSender<Option<String>>) {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).request_text(move |_, text| {
            let _ = tx.send(text.map(str::to_owned));
        });
    }

    pub fn write(text: &str) -> bool {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(text);
        true
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::SyncSender;
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    use objc2_foundation::NSString;

    pub fn read(tx: SyncSender<Option<String>>) {
        // SAFETY: AppKit이 내놓는 상수 문자열이다.
        let kind = unsafe { NSPasteboardTypeString };
        let _ = tx.send(NSPasteboard::generalPasteboard().stringForType(kind).map(|s| s.to_string()));
    }

    pub fn write(text: &str) -> bool {
        // SAFETY: AppKit이 내놓는 상수 문자열이다.
        let kind = unsafe { NSPasteboardTypeString };
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        board.setString_forType(&NSString::from_str(text), kind)
    }
}

/// 클립보드의 글. 글이 없거나 1초 안에 답이 없으면 None.
#[tauri::command]
pub async fn clip_read(app: AppHandle) -> Option<String> {
    on_main(app, os::read).await.flatten()
}

/// 클립보드에 글을 쓴다. 오류 값에는 글을 담지 않는다.
#[tauri::command]
pub async fn clip_write(app: AppHandle, text: String) -> Result<(), ()> {
    let done = on_main(app, move |tx| {
        let _ = tx.send(os::write(&text));
    })
    .await;
    if done == Some(true) {
        Ok(())
    } else {
        Err(())
    }
}
