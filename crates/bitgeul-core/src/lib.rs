//! 빛글 핵심부. 화면(GUI) 의존성이 없다. rhwp 문서 엔진을 `engine`에서 감싼다.

pub mod ai;
pub mod archive;
pub mod blank;
pub mod check;
pub mod clock;
pub mod commands;
pub mod config;
pub mod engine;
pub mod env;
pub mod fsio;
pub mod net;
pub mod history;
pub mod markdown;
pub mod odt;
pub mod pages_range;
pub mod preserve;
pub mod print;
pub mod protocol;
pub mod rec;
pub mod runner;
pub mod secret;
pub mod session;
pub mod stt;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod wipe;

use serde::{Deserialize, Serialize};

/// 앱 이름과 버전.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

pub fn app_info() -> AppInfo {
    AppInfo {
        name: "빛글".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_info_has_name_and_version() {
        let info = app_info();
        assert_eq!(info.name, "빛글");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    }
}
