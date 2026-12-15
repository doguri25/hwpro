//! 빛글 핵심부. 화면(GUI) 의존성이 없다. 나중에 rhwp 문서 엔진을 여기서 감싼다.

pub mod commands;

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
