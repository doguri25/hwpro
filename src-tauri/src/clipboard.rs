//! 운영체제 클립보드의 글 읽고 쓰기(종이의 오른쪽 단추 메뉴). 웹뷰는 메뉴에서 `navigator.clipboard.readText()`를
//! 막거나(WebKitGTK) 따로 묻는다(맥). 클립보드 글은 기록에 남기지 않는다. 화면은 붙여넣기를 고른 순간에만 받는다.
//!
//! 늦게 끝나는 복사가 그 사이 다른 앱에서 복사한 글을 덮지 않게, 글 대신 바뀐 횟수를 주는 명령(`clip_mark`)이 있다.
//! 횟수를 셀 수 없는 웨이랜드에서는 든 글의 지문(해시)을 준다.

use std::hash::{BuildHasher, RandomState};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;
use tauri::AppHandle;

/// 주 스레드의 답(다른 앱이 가진 클립보드의 답 포함)을 기다리는 한도.
const WAIT: Duration = Duration::from_secs(1);

/// `f`를 주 스레드에서 부르고 답을 기다린다(GTK는 주 스레드에서만 부른다). 부를 수 없거나 한도를 넘으면 None.
pub(crate) async fn on_main<T: Send + 'static>(app: AppHandle, f: impl FnOnce(SyncSender<T>) + Send + 'static) -> Option<T> {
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
    use gtk::gdk;
    use gtk::prelude::*;
    use std::sync::atomic::{AtomicI64, Ordering};

    /// 다른 앱이 클립보드를 가져간 횟수. 음수면 세지 못한다.
    static CHANGES: AtomicI64 = AtomicI64::new(-1);

    /// 주 스레드에서 한 번 부른다. 웨이랜드는 창이 초점을 얻을 때마다 바뀌었다고 알려 와 셀 수 없다.
    pub fn watch() {
        let board = &gdk::SELECTION_CLIPBOARD;
        let countable = |d: &gdk::Display| d.supports_selection_notification() && !d.type_().name().contains("Wayland");
        if !gdk::Display::default().is_some_and(|d| countable(&d)) {
            return;
        }
        CHANGES.store(0, Ordering::Relaxed);
        gtk::Clipboard::get(board).connect_owner_change(|_, e| {
            // 이 앱의 창이 가졌으면(웹뷰의 복사와 `write`) 밖에서 바뀐 것이 아니다.
            let ours = e.owner().is_some_and(|w| w.window_type() != gdk::WindowType::Foreign);
            if e.reason() == gdk::OwnerChange::NewOwner && !ours {
                CHANGES.fetch_add(1, Ordering::Relaxed);
            }
        });
    }

    pub fn changes() -> Option<i64> {
        Some(CHANGES.load(Ordering::Relaxed)).filter(|n| *n >= 0)
    }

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

    pub fn watch() {}

    pub fn changes() -> Option<i64> {
        i64::try_from(NSPasteboard::generalPasteboard().changeCount()).ok()
    }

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

/// 클립보드가 바뀌는 것을 세기 시작한다(앱을 켤 때 주 스레드에서 한 번).
pub fn watch() {
    os::watch();
}

/// 글의 지문. 같은 글이면 같고, 앱을 켤 때마다 달라져 글을 짐작하는 데 쓸 수 없다. 글이 없으면 빈 글이다.
fn mark(text: Option<&str>) -> String {
    static KEY: OnceLock<RandomState> = OnceLock::new();
    let hash = |t| format!("{:016x}", KEY.get_or_init(RandomState::new).hash_one(t));
    text.filter(|t| !t.is_empty()).map(hash).unwrap_or_default()
}

/// 클립보드의 지금. 글은 내보내지 않는다. 앞의 답과 다르면 그 사이 바뀌었다. 바뀐 횟수(수)이고(맥은 이 앱이 쓴 것도 세고, 리눅스는
/// 다른 앱의 것만 센다), 셀 수 없는 웨이랜드에서는 든 글의 지문(글)이다. 1초 안에 답이 없으면 None.
#[tauri::command]
pub async fn clip_mark(app: AppHandle) -> Option<Value> {
    let count = on_main(app.clone(), |tx| {
        let _ = tx.send(os::changes());
    });
    if let Some(n) = count.await? {
        return Some(n.into());
    }
    on_main(app, os::read).await.map(|t| mark(t.as_deref()).into())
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

#[cfg(test)]
mod tests {
    use super::mark;

    #[test]
    fn a_mark_tells_texts_apart_without_the_text() {
        assert_eq!(mark(Some("어제 복사한 글")), mark(Some("어제 복사한 글")));
        assert_ne!(mark(Some("어제 복사한 글")), mark(Some("어제 복사한 글 ")));
        assert_eq!(mark(Some("어제 복사한 글")).len(), 16);
        assert_eq!([mark(None), mark(Some(""))], ["", ""]);
    }
}
