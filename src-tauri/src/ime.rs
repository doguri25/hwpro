//! 우분투 한글 입력기 연결.

/// 리눅스: wry 0.58.2가 끈 WebKitGTK 조합 미리보기를 main 창에서 다시 켠다(docs/dev/M2-조사.md 7.1).
/// 다른 운영체제: 아무것도 안 함.
///
/// 의존성(wry·tauri)을 올릴 때 `wry/src/webkitgtk/mod.rs`에서 `set_enable_preedit`을 grep해
/// 다시 끄는 시점이 바뀌지 않았는지 볼 것.
pub fn enable_preedit(app: &tauri::AppHandle) {
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager;
        use webkit2gtk::{InputMethodContextExt, WebViewExt};

        let Some(window) = app.get_webview_window("main") else {
            eprintln!("[입력기] main 창을 찾지 못해 조합 미리보기를 켜지 못했습니다");
            return;
        };
        let result = window.with_webview(|pv| match pv.inner().input_method_context() {
            Some(ctx) => {
                ctx.set_enable_preedit(true);
                // WebKitGTK에 값을 읽는 함수가 없어 켰다는 사실만 디버그 빌드에서 남긴다.
                #[cfg(debug_assertions)]
                eprintln!("[입력기] 조합 미리보기를 켰습니다");
            }
            None => eprintln!("[입력기] 입력기 문맥이 없어 조합 미리보기를 켜지 못했습니다"),
        });
        if let Err(e) = result {
            eprintln!("[입력기] 조합 미리보기를 켜지 못했습니다: {e}");
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}
