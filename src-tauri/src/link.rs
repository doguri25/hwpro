//! 문서에 든 링크를 시스템의 브라우저(메일 프로그램)로 연다. 화면이 주소를 보이고 물은 뒤에만 부른다. 화면이 준 주소도 믿지 않고
//! 핵심부의 규칙(`bitgeul_core::link::openable`: http·https·mailto만)으로 다시 가린다. 앱이 직접 잇는 연결은 없다.

use tauri::AppHandle;

use crate::clipboard::on_main;

/// 열어도 되는 주소인가. `doc_link_at`이 준 `url`은 다시 가려도 그대로다.
fn allowed(url: &str) -> bool {
    bitgeul_core::link::openable(url).as_deref() == Some(url)
}

#[cfg(target_os = "linux")]
fn open(url: &str) -> bool {
    gtk::show_uri_on_window(None::<&gtk::Window>, url, gtk::current_event_time()).is_ok()
}

#[cfg(target_os = "macos")]
fn open(url: &str) -> bool {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};
    NSURL::URLWithString(&NSString::from_str(url)).is_some_and(|u| NSWorkspace::sharedWorkspace().openURL(&u))
}

/// 링크를 연다. 열지 않는 주소이거나 시스템이 열지 못하면 거절한다(오류 값에 주소를 담지 않는다).
#[tauri::command]
pub async fn open_link(app: AppHandle, url: String) -> Result<(), ()> {
    if !allowed(&url) {
        return Err(());
    }
    let done = on_main(app, move |tx| {
        let _ = tx.send(open(&url));
    })
    .await;
    if done == Some(true) { Ok(()) } else { Err(()) }
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_addresses_the_core_cleared_are_opened() {
        for url in ["https://example.com/a?b=1#c", "http://a.kr", "mailto:a@example.com?subject=%EA%B0%80"] {
            assert!(allowed(url), "{url}");
        }
        for url in ["", " https://example.com", "HTTPS://example.com", "https://예시.한국", "file:///etc/passwd", "/etc/passwd", "javascript:alert(1)", "smb://a/b", "https://example.com%E2%81%84a.example.net/", "https://ex%D0%B0mple.com/", "https://a.com%2F.example.net/", "https://a.com@example.net/"] {
            assert!(!allowed(url), "{url}");
        }
    }
}
