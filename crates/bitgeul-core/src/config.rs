//! 핵심부 설정. 데이터 폴더, 개발용 픽스처 폴더, 임시 폴더 규칙, 시계, 저장 시간.
//! T1이 만들고 T9가 `Core::with_config`·`DocManager::with_config`에 연결했다.

use std::path::PathBuf;
use std::sync::Arc;

use crate::clock::{Clock, SystemClock};

/// 자동 저장 시간. 고친 뒤 `quiet_ms` 동안 조용하면 저장하고, 계속 고치는 중이면 처음 고친 때부터
/// `max_interval_ms`마다 저장한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveTiming {
    pub quiet_ms: u64,
    pub max_interval_ms: u64,
}

impl Default for SaveTiming {
    fn default() -> Self {
        SaveTiming { quiet_ms: 1500, max_interval_ms: 30000 }
    }
}

#[derive(Clone)]
pub struct CoreConfig {
    /// 보관함(`history/`) 등을 두는 앱 데이터 폴더.
    pub data_dir: PathBuf,
    /// 개발 서버의 픽스처 폴더. 있을 때만 `dev_*` 명령이 움직인다.
    pub fixture_root: Option<PathBuf>,
    /// 이 아래 파일은 "임시 폴더"로 보고 그 자리에 저장하지 않는다.
    pub temp_roots: Vec<PathBuf>,
    pub clock: Arc<dyn Clock>,
    pub save: SaveTiming,
}

impl CoreConfig {
    /// 기본 설정. 시계는 `SystemClock`, 저장 시간은 기본값, 픽스처 폴더 없음, `temp_roots`는 빈 목록.
    /// 앱(Tauri)과 `Core::new`는 `temp_roots`에 `fsio::default_temp_roots()`를 넣는다(`session::default_config`).
    /// 시험은 빈 목록 그대로 쓰거나 시험 폴더를 넣는다.
    pub fn new(data_dir: PathBuf) -> Self {
        CoreConfig {
            data_dir,
            fixture_root: None,
            temp_roots: Vec::new(),
            clock: Arc::new(SystemClock),
            save: SaveTiming::default(),
        }
    }
}

impl std::fmt::Debug for CoreConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CoreConfig")
            .field("data_dir", &self.data_dir)
            .field("fixture_root", &self.fixture_root)
            .field("temp_roots", &self.temp_roots)
            .field("now_ms", &self.clock.now_ms())
            .field("save", &self.save)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    #[test]
    fn defaults() {
        let c = CoreConfig::new(PathBuf::from("/data"));
        assert_eq!(c.data_dir, PathBuf::from("/data"));
        assert_eq!(c.fixture_root, None);
        assert!(c.temp_roots.is_empty());
        assert_eq!(c.save, SaveTiming { quiet_ms: 1500, max_interval_ms: 30000 });
    }

    #[test]
    fn clock_can_be_replaced() {
        let manual = Arc::new(ManualClock::new(10));
        let mut c = CoreConfig::new(PathBuf::from("/data"));
        c.clock = manual.clone();
        manual.advance(5);
        assert_eq!(c.clock.now_ms(), 15);
    }
}
