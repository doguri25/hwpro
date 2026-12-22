//! 마이크 권한. 맥은 권한이 없어도 장치가 열리고 0인 표본만 온다(그래서 소리 없는 녹음이 남는다). 그러므로 녹음 폴더를 만들기
//! 앞서 묻는다: 허락돼 있으면 바로 지나가고, 아직 묻지 않았으면 시스템 물음 창의 답을 기다리고, 막혀 있으면 `MIC_DENIED`.
//! 우분투에는 이런 권한이 없다(늘 지나간다).

use std::time::Duration;

use bitgeul_core::protocol::{CmdError, ErrorCode};

/// 시스템 물음 창의 답을 기다리는 한도.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const ASK_WAIT: Duration = Duration::from_secs(60);

/// 시스템이 말하는 지금의 권한.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    Allowed,
    NotAsked,
    /// 사용자가 거절했거나 관리 정책이 막는다.
    Blocked,
}

/// `ask`는 사용자에게 묻고 답을 준다(한도 안에 답이 없으면 `None`).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn decide(now: Access, ask: impl FnOnce() -> Option<bool>) -> Result<(), ErrorCode> {
    let allowed = match now {
        Access::Allowed => true,
        Access::NotAsked => ask() == Some(true),
        Access::Blocked => false,
    };
    if allowed { Ok(()) } else { Err(ErrorCode::MicDenied) }
}

/// 마이크를 써도 되는가(필요하면 묻고 기다린다). 주 스레드에서 부르지 않는다.
pub fn allow() -> Result<(), ErrorCode> {
    #[cfg(target_os = "macos")]
    return decide(os::access(), || os::ask(ASK_WAIT));
    #[cfg(not(target_os = "macos"))]
    Ok(())
}

#[cfg(target_os = "macos")]
mod os {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio};

    use super::Access;

    /// 소리를 뜻하는 상수(AVFoundation이 늘 내놓는다).
    fn audio() -> Option<&'static AVMediaType> {
        // SAFETY: AVFoundation이 내놓는 바뀌지 않는 상수 문자열이다.
        unsafe { AVMediaTypeAudio }
    }

    pub fn access() -> Access {
        let Some(kind) = audio() else { return Access::Blocked };
        // SAFETY: 받는 값은 소리·영상 상수뿐이라는 조건을 지킨다. 아무 스레드에서나 부를 수 있다.
        match unsafe { AVCaptureDevice::authorizationStatusForMediaType(kind) } {
            AVAuthorizationStatus::Authorized => Access::Allowed,
            AVAuthorizationStatus::NotDetermined => Access::NotAsked,
            _ => Access::Blocked,
        }
    }

    pub fn ask(wait: Duration) -> Option<bool> {
        let kind = audio()?;
        let (tx, rx) = channel();
        let answered = RcBlock::new(move |granted: Bool| {
            let _ = tx.send(granted.as_bool());
        });
        // SAFETY: 위와 같다. 답은 시스템의 다른 스레드에서 오고, 블록이 쥔 것은 통로뿐이다(블록은 시스템이 복사해 간다).
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(kind, &answered) };
        rx.recv_timeout(wait).ok()
    }
}

/// 운영체제의 마이크 권한 화면을 연다(`mic_settings`). 맥이 아니면 그런 화면이 없으므로 `UNKNOWN_COMMAND`(열지 못해도 같다).
#[tauri::command]
pub async fn mic_settings() -> Result<(), CmdError> {
    #[cfg(target_os = "macos")]
    {
        const PANE: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";
        let open = || std::process::Command::new("/usr/bin/open").arg(PANE).status();
        if matches!(tauri::async_runtime::spawn_blocking(open).await, Ok(Ok(s)) if s.success()) {
            return Ok(());
        }
    }
    Err(CmdError::new(ErrorCode::UnknownCommand))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_only_when_not_asked_yet() {
        let never = || -> Option<bool> { panic!("묻지 않는다") };
        assert_eq!(decide(Access::Allowed, never), Ok(()));
        assert_eq!(decide(Access::Blocked, never), Err(ErrorCode::MicDenied));
        assert_eq!(decide(Access::NotAsked, || Some(true)), Ok(()));
        assert_eq!(decide(Access::NotAsked, || Some(false)), Err(ErrorCode::MicDenied));
        assert_eq!(decide(Access::NotAsked, || None), Err(ErrorCode::MicDenied), "답이 없으면 녹음하지 않는다");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn only_the_mac_has_the_settings_pane() {
        assert_eq!(allow(), Ok(()));
        let e = tauri::async_runtime::block_on(mic_settings()).unwrap_err();
        assert_eq!(e.code, ErrorCode::UnknownCommand);
    }
}
