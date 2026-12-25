//! 우분투 한글 입력기 연결.

/// 리눅스: wry 0.58.2가 끈 WebKitGTK 조합 미리보기를 main 창에서 다시 켜고(docs/dev/M2-조사.md 7.1),
/// 조합하던 글이 두 번 확정되지 않게 한다(`commit_once`).
/// 다른 운영체제: 아무것도 안 함.
///
/// 의존성(wry·tauri)을 올릴 때 `wry/src/webkitgtk/mod.rs`에서 `set_enable_preedit`을 grep해
/// 다시 끄는 시점이 바뀌지 않았는지 볼 것.
pub fn connect(app: &tauri::AppHandle) {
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
                commit_once(&pv.inner(), &ctx);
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

/// 조합하던 글을 웹킷이 아니라 입력기가 끝맺게 한다.
///
/// 웹킷은 종이를 누르거나 창을 떠날 때 조합하던 글을 스스로 확정한 뒤 입력기를 되돌리거나(reset) 초점을 뺀다
/// (InputMethodFilter::cancelComposition). 그때 입력기도 같은 글을 확정해 한 글자가 두 번 들어간다. fcitx5는 두 때 모두,
/// ibus는 창을 떠날 때 그렇다. 게다가 웹킷은 아직 화면에 닿지 않은 입력기 글쇠를 함께 버려 앞 글자가 빠진다.
/// 입력기가 먼저 확정하면 웹킷에는 끝맺을 글이 남지 않는다. 왼쪽 단추는 입력기 모듈이 스스로 듣지만 다른 단추는 듣지 않는다.
/// 근거와 사건 차례: docs/dev/M2-조사.md 7.6.
#[cfg(target_os = "linux")]
fn commit_once(view: &webkit2gtk::WebView, ctx: &webkit2gtk::InputMethodContext) {
    use gtk::{glib::Propagation, prelude::*};
    use std::{cell::Cell, rc::Rc};
    use webkit2gtk::InputMethodContextExt;

    // 조합 중인가. 문맥에 물을 길이 없어 신호로 센다.
    let composing = Rc::new(Cell::new(false));
    let on = composing.clone();
    ctx.connect_preedit_changed(move |_| on.set(true));
    let off = composing.clone();
    ctx.connect_preedit_finished(move |_| off.set(false));
    let off = composing.clone();
    ctx.connect_committed(move |_, _| off.set(false));

    // 아래 두 손잡이는 웹킷이 같은 사건을 다루기 전에 불린다.
    let (im, now) = (ctx.clone(), composing.clone());
    view.connect_button_press_event(move |_, _| {
        if now.get() {
            // 두 입력기 모두 초점을 뺄 때 조합하던 글을 확정한다. 웹뷰의 초점은 그대로이니 곧 돌려준다.
            im.notify_focus_out();
            im.notify_focus_in();
        }
        Propagation::Proceed
    });
    let (im, now) = (ctx.clone(), composing);
    view.connect_focus_out_event(move |_, _| {
        if now.get() {
            im.notify_focus_out();
        }
        Propagation::Proceed
    });
}
