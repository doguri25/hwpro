//! 빛글 핵심부. 화면(GUI) 의존성이 없다. rhwp 문서 엔진을 `engine`에서 감싼다.

pub mod ai;
pub mod archive;
pub mod blank;
pub mod brief;
pub mod check;
pub mod clock;
pub mod commands;
pub mod config;
pub mod convert;
pub mod defaults;
pub mod desktop;
pub mod docfonts;
pub mod engine;
pub mod env;
pub mod form;
pub mod fsio;
pub mod net;
pub mod history;
pub mod link;
pub mod markdown;
pub mod odt;
pub mod pages_range;
pub mod power;
pub mod preserve;
pub mod print;
pub mod protocol;
pub mod rec;
pub mod recent;
mod redraw;
pub mod runner;
pub mod secret;
pub mod session;
pub mod stt;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod update;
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
        version: pick_version(option_env!("BITGEUL_VERSION"), env!("CARGO_PKG_VERSION")),
    }
}

/// 보일 버전: 묶을 때 넣은 데모 이름표(`BITGEUL_VERSION`)가 있고 비어 있지 않으면 그것, 아니면 크레이트 버전.
/// `option_env!`는 cargo가 추적해서 이 값이 바뀌면 다시 짓는다(`build.rs`가 따로 필요 없다).
fn pick_version(label: Option<&str>, package: &str) -> String {
    label.filter(|v| !v.is_empty()).unwrap_or(package).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_label_wins_only_when_present() {
        assert_eq!(pick_version(Some("0.1.0-demo.3"), "0.1.0"), "0.1.0-demo.3");
        assert_eq!(pick_version(Some(""), "0.1.0"), "0.1.0");
        assert_eq!(pick_version(None, "0.1.0"), "0.1.0");
    }

    #[test]
    fn app_info_has_name_and_version() {
        let info = app_info();
        assert_eq!(info.name, "빛글");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    }
}
