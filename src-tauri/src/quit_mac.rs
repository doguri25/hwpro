//! 맥이 앱을 끝내려 할 때(Cmd+Q, Dock의 종료, 로그아웃) 끝내기 문지기(exit.rs)에 잇는다.
//!
//! AppKit은 `terminate:`에서 앱 델리게이트의 `applicationShouldTerminate:`에 끝내도 되는지 묻고, 그 메서드가 없으면 바로 끝낸다.
//! tao의 델리게이트(0.38 `app_delegate.rs`)에는 없으므로 앱을 켤 때 그 클래스에 더한다. 라이브러리가 바뀌어 이미 있으면
//! 건드리지 않는다(그때는 옛 동작대로 `RunEvent::Exit`에서 남은 저장만 한다).
//!
//! 답하기를 미루는 동안(로그아웃) AppKit은 제 고리를 따로 돌린다. 웹뷰와 tao의 이벤트도 그 안에서 돌지만, 그때 `terminate:`가
//! 또 오면(Cmd+Q) 묻지 않고 끝낸다. `RunEvent::Exit`이 문지기가 끝나지 않은 것을 보고 저장을 기다린다(lib.rs).
//! 이 사실들은 맥 15·26에서 쟀다(mac-ime 가지의 `scripts/quit-check/probe.m`).

#[cfg(target_os = "macos")]
pub use os::{install, reply};

/// 맥이 아니면 미뤄 둔 답이 없다.
#[cfg(not(target_os = "macos"))]
pub fn reply(_quit: bool) {}

#[cfg(target_os = "macos")]
mod os {
    use std::ffi::{c_void, CStr};
    use std::sync::{Arc, OnceLock};

    use block2::{Block, RcBlock};
    use objc2::ffi::class_addMethod;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{msg_send, sel, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};
    use objc2_foundation::NSAppleEventManager;
    use tauri::{AppHandle, Manager};

    use crate::exit::{ExitGate, QuitAnswer};

    /// 끝내기 애플 이벤트가 온 까닭의 이름(AERegistry.h의 `kAEQuitReason`).
    const QUIT_REASON: u32 = u32::from_be_bytes(*b"why?");

    /// `NSUInteger (id, SEL, NSApplication *)`.
    const SHOULD_TERMINATE_TYPES: &CStr = c"Q@:@";

    static APP: OnceLock<AppHandle> = OnceLock::new();

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopCommonModes: *const c_void;
        fn CFRunLoopGetMain() -> *mut c_void;
        fn CFRunLoopPerformBlock(rl: *mut c_void, mode: *const c_void, block: &Block<dyn Fn()>);
        fn CFRunLoopWakeUp(rl: *mut c_void);
    }

    /// 앱 델리게이트에 `applicationShouldTerminate:`를 더한다. 앱을 지은 뒤(델리게이트가 앉은 뒤) 주 스레드에서 한 번 부른다.
    pub fn install(app: &AppHandle) {
        if !add_method(app) {
            eprintln!("빛글: 맥의 끝내기 물음을 받지 못함(끝낼 때 남은 저장만 한다)");
        }
    }

    fn add_method(app: &AppHandle) -> bool {
        let Some(delegate) = MainThreadMarker::new().and_then(|m| NSApplication::sharedApplication(m).delegate()) else {
            return false;
        };
        let name = sel!(applicationShouldTerminate:);
        let delegate: &AnyObject = (*delegate).as_ref();
        // SAFETY: `respondsToSelector:`는 모든 델리게이트(NSObjectProtocol)에 있고 인자와 돌아오는 값의 모양이 맞다.
        let taken: bool = unsafe { msg_send![delegate, respondsToSelector: name] };
        if taken || APP.set(app.clone()).is_err() {
            return false;
        }
        let imp: extern "C-unwind" fn(&AnyObject, Sel, &NSApplication) -> NSApplicationTerminateReply = should_terminate;
        let class: *const AnyClass = delegate.class();
        // SAFETY: `imp`의 모양은 AppKit이 정한 `applicationShouldTerminate:`와 같고 `SHOULD_TERMINATE_TYPES`와도 같다.
        // 앱이 돌기 전 주 스레드라 이 클래스에 메시지를 보내는 다른 곳이 없다. 클래스는 앱이 끝날 때까지 산다.
        unsafe {
            let imp = std::mem::transmute::<
                extern "C-unwind" fn(&AnyObject, Sel, &NSApplication) -> NSApplicationTerminateReply,
                Imp,
            >(imp);
            class_addMethod(class.cast_mut(), name, imp, SHOULD_TERMINATE_TYPES.as_ptr()).as_bool()
        }
    }

    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: &NSApplication) -> NSApplicationTerminateReply {
        // 앱을 켜는 중이면(문지기가 아직 없다) 지킬 것이 없다.
        let answer = APP.get().map_or(QuitAnswer::Now, |app| match app.try_state::<Arc<ExitGate>>() {
            Some(gate) => {
                let window_alive = app.get_webview_window("main").is_some();
                gate.inner().request_quit(app, window_alive, leaving())
            }
            None => QuitAnswer::Now,
        });
        match answer {
            QuitAnswer::Now => NSApplicationTerminateReply::TerminateNow,
            QuitAnswer::Cancel => NSApplicationTerminateReply::TerminateCancel,
            QuitAnswer::Later => NSApplicationTerminateReply::TerminateLater,
        }
    }

    /// 로그아웃·재시동·시스템 종료 때문에 온 끝내기인가. 그때의 애플 이벤트에는 까닭이 붙는다. Cmd+Q는 애플 이벤트가 아니고,
    /// Dock의 종료와 `osascript`의 `quit`에는 까닭이 없다. 어떤 까닭이든 답을 미루어 나쁠 것이 없어 값은 가리지 않는다.
    fn leaving() -> bool {
        let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else { return false };
        // SAFETY: 이름은 네 글자 값(u32)이고, 없으면 nil이 온다.
        let why: Option<Retained<AnyObject>> = unsafe { msg_send![&event, attributeDescriptorForKeyword: QUIT_REASON] };
        why.is_some()
    }

    /// 미뤄 둔 물음(`TerminateLater`)에 답한다. 아무 스레드에서나 부른다.
    pub fn reply(quit: bool) {
        let answer = RcBlock::new(move || {
            if let Some(m) = MainThreadMarker::new() {
                NSApplication::sharedApplication(m).replyToApplicationShouldTerminate(quit);
            }
        });
        // tauri의 `run_on_main_thread`를 쓰지 않는다: 그 안(tao의 콜백, 자물쇠를 쥔 채)에서 AppKit이 끝내기를 이으면
        // `RunEvent::Exit`이 같은 자물쇠를 기다려 멈춘다.
        // SAFETY: CoreFoundation이 내놓는 함수와 상수다. 실행 고리는 아무 스레드에서나 부를 수 있고 블록을 복사해 간다.
        // 블록이 쥔 것은 참·거짓 하나다.
        unsafe {
            let main = CFRunLoopGetMain();
            CFRunLoopPerformBlock(main, kCFRunLoopCommonModes, &answer);
            CFRunLoopWakeUp(main);
        }
    }
}
