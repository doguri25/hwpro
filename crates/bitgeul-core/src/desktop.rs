//! 운영체제의 바깥 프로그램으로 하는 일. 셸을 거치지 않고, 프로그램은 정해진 절대 경로, 인자는 핵심부가 정한다.
//!
//! - 기본 앱(`crate::defaults`)의 `xdg-mime`도 같은 환경으로 부른다.
//! - [`open_data`]: 앱 데이터 폴더를 파일 관리자로 연다(맥 `/usr/bin/open`, 우분투 `/usr/bin/xdg-open`).

use std::time::Duration;

use crate::config::CoreConfig;
use crate::protocol::ErrorCode;

#[cfg(target_os = "macos")]
const OPENER: &str = "/usr/bin/open";
#[cfg(not(target_os = "macos"))]
const OPENER: &str = "/usr/bin/xdg-open";

/// 창을 띄우는 프로그램에 넘기는 환경 변수. 지금 사람의 화면·세션을 알아보는 데 쓰는 것만이고, 웹뷰·번들이 넣는 `LD_*` 따위는
/// 넘기지 않는다(`runner`가 환경을 비운다).
pub(crate) const DESKTOP_ENV: &[&str] = &[
    "HOME", "USER", "LOGNAME", "LANG", "LANGUAGE", "LC_ALL", "LC_CTYPE", "LC_MESSAGES", "DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY",
    "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS",
    // 새로 뜨는 파일 관리자(KDE, i3 따위)에서 한글이 쳐지게.
    "GTK_IM_MODULE",
    "QT_IM_MODULE",
    "XMODIFIERS",
    "SSH_AUTH_SOCK",
    "KDE_FULL_SESSION", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "DESKTOP_SESSION", "KDE_SESSION_VERSION",
    "GNOME_DESKTOP_SESSION_ID", "XDG_CONFIG_HOME", "XDG_CONFIG_DIRS", "XDG_DATA_HOME", "XDG_DATA_DIRS",
];

/// 여는 프로그램이 이 안에 끝나지 않으면 띄운 것으로 본다(파일 관리자가 그 프로세스인 데스크톱).
const OPEN_WAIT: Duration = Duration::from_secs(5);

/// `data_open`의 답. 경로가 없다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct DataOpened {
    /// 열었다. 거짓이면 아직 데이터 폴더가 없다.
    pub opened: bool,
}

/// 데이터 폴더를 연다. 폴더가 없으면 만들지 않고 `false`. 여는 프로그램이 없거나 실패하면 `READ_FAILED`.
pub fn open_data(cfg: &CoreConfig) -> Result<bool, ErrorCode> {
    if !cfg.data_dir.is_dir() {
        return Ok(false);
    }
    // 상대 경로는 넘기지 않는다(`-`로 시작하는 인자가 선택지로 읽히지 않게).
    let dir = cfg.data_dir.to_str().filter(|_| cfg.data_dir.is_absolute()).ok_or(ErrorCode::ReadFailed)?;
    match cfg.runner.launch(OPENER, &[dir], DESKTOP_ENV, OPEN_WAIT) {
        Ok(true) => Ok(true),
        _ => Err(ErrorCode::ReadFailed),
    }
}
