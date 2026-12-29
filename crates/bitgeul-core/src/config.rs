//! 핵심부 설정. 데이터 폴더, 개발용 픽스처 폴더, 임시 폴더 규칙, 시계, 저장 시간.
//! T1이 만들고 T9가 `Core::with_config`·`DocManager::with_config`에 연결했다.
//! 첫 바퀴 P0이 비밀 값 저장소(`secret`), 바깥 프로그램 실행기(`runner`), 캐시 폴더(`cache_dir`)를 더했다.
//! 첫 바퀴 D3이 AI 제공자 자리(`ai`)를 더했다.
//! 첫 바퀴 E1이 녹음기(`recorder`: 소리 공급자를 만드는 자리 + 녹음 상태)를 더했다.
//! 첫 바퀴 E2가 전사기 공장 자리와 음성 모델 내려받기 상태(`stt`)를 더했다.
//! U2가 자동 업데이트(`update`: 이 판이 받는 데 필요한 것, `updater`: 확인·받기 상태)를 더했다.

use std::path::PathBuf;
use std::sync::Arc;

use crate::ai::AiProvider;
use crate::clock::{Clock, SystemClock};
use crate::defaults::DefaultApps;
use crate::docfonts::FontFiles;
use crate::rec::Recorder;
use crate::runner::{CmdRunner, SystemRunner};
use crate::secret::{KeyPresence, MemoryStore, SecretStore};
use crate::stt::Stt;
use crate::update::{UpdateConfig, Updater};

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
    /// 비밀 값(API 키) 저장소. 기본은 `MemoryStore`(앱은 D1에서 OS 보안 저장소를 넣는다).
    pub secret: Arc<dyn SecretStore>,
    /// 키가 있는가를 읽어 둔 답(값은 없다). 설정을 복제하면 같이 쓴다.
    pub key_presence: Arc<KeyPresence>,
    /// AI 제공자. 기본 `None`이면 쓸 때마다 `ClaudeProvider::new(secret)`을 만든다(앱).
    /// 시험과 개발 서버(`BITGEUL_AI_FAKE=1`)는 여기에 `ai::fake::FakeProvider`를 넣는다.
    pub ai: Option<Arc<dyn AiProvider>>,
    /// 바깥 프로그램 실행기. 기본은 `SystemRunner`(시험은 `FakeRunner`).
    pub runner: Arc<dyn CmdRunner>,
    /// 다시 만들 수 있는 것(내려받는 중인 파일·임시 PDF 따위)을 두는 폴더. 기본 `data_dir/cache`.
    pub cache_dir: PathBuf,
    /// 녹음기(E1). 녹음마다 소리 공급자를 새로 만드는 자리(`rec::AudioOpener`)와 지금 녹음 상태를 함께 쥔다.
    /// 기본은 장치 없음(`Recorder::no_mic()` → `NO_MIC`). 앱은 `CpalSource`, 시험·개발 서버는 `SineSource`를 넣는다:
    /// `cfg.recorder = Arc::new(Recorder::new(SineSource::opener(48_000, 2)))`.
    /// 상태를 함께 쥐는 까닭: 모두 제거(`wipe`)가 문서 관리자의 설정만 보고 녹음 중인지 알아야 한다.
    /// 설정을 복제하면 같은 녹음기를 나눠 쓴다.
    pub recorder: Arc<Recorder>,
    /// 전사기 공장 자리와 음성 모델 내려받기 상태(E2). 기본(`Stt::new()`): 음성 모델 파일이 있고 `stt-whisper` 기능이
    /// 켜져 있으면 whisper, 아니면 전사기 없음(녹음만 되고 줄은 빈 목록). 모델 상수는 `stt::model::MODEL`.
    /// 시험·개발 서버는 가짜 전사기를 넣는다: `cfg.stt = Arc::new(Stt::new().with_factory(FakeTranscriber::factory([...])))`.
    /// 설정을 복제하면 같은 내려받기 상태를 나눠 쓴다(모두 제거가 받는 중인 것을 멈춘다).
    pub stt: Arc<Stt>,
    /// 앱 식별자(`kr.bitgeul.editor`). 앱만 넣는다(기본 `None`). 데이터 폴더의 마지막 마디가 이 이름과 같으면
    /// 웹뷰가 먼저 파일을 둔 비어 있지 않은 폴더에도 모두 제거의 표식을 둔다(`wipe::ensure_marker`).
    pub own_dir_name: Option<String>,
    /// 자동 업데이트(U2). 앱만 넣는다(`UpdateConfig::from_build`). 기본 `None`이면 업데이트 기능이 꺼져 있다(`off`).
    pub update: Option<UpdateConfig>,
    /// 운영체제의 기본 앱 설정(`crate::defaults`). 앱만 넣는다. 기본 `None`이면 묻지도 바꾸지도 않는다.
    pub default_apps: Option<Arc<dyn DefaultApps>>,
    /// 업데이트 확인·받기 상태. 설정을 복제하면 같은 상태를 나눠 쓴다(모두 제거가 받는 중인 것을 멈춘다).
    pub updater: Arc<Updater>,
    /// 앱에 실린 문서 글꼴을 읽는 자리(`crate::docfonts`). PDF에 화면과 같은 글꼴을 넣는 데 쓴다. 기본 `None`이면 이 컴퓨터의
    /// 글꼴만 쓴다.
    pub doc_fonts: Option<Arc<dyn FontFiles>>,
}

impl CoreConfig {
    /// 기본 설정. 시계는 `SystemClock`, 저장 시간은 기본값, 픽스처 폴더 없음, `temp_roots`는 빈 목록.
    /// 앱(Tauri)과 `Core::new`는 `temp_roots`에 `fsio::default_temp_roots()`를 넣는다(`session::default_config`).
    /// 시험은 빈 목록 그대로 쓰거나 시험 폴더를 넣는다.
    /// 비밀 값 저장소는 `MemoryStore`, 실행기는 `SystemRunner`, 캐시 폴더는 `data_dir/cache`.
    pub fn new(data_dir: PathBuf) -> Self {
        CoreConfig {
            cache_dir: data_dir.join("cache"),
            secret: Arc::new(MemoryStore::new()),
            key_presence: Arc::new(KeyPresence::default()),
            ai: None,
            runner: Arc::new(SystemRunner),
            data_dir,
            fixture_root: None,
            temp_roots: Vec::new(),
            clock: Arc::new(SystemClock),
            save: SaveTiming::default(),
            recorder: Arc::new(Recorder::no_mic()),
            stt: Arc::new(Stt::new()),
            own_dir_name: None,
            update: None,
            updater: Arc::new(Updater::default()),
            default_apps: None,
            doc_fonts: None,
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
            .field("cache_dir", &self.cache_dir)
            // 저장소는 값을 내보내지 않는다. 쓸 수 있는지만 보인다.
            .field("secret_available", &self.secret.available())
            .field("ai_provider_set", &self.ai.is_some())
            .field("recording", &self.recorder.is_recording())
            .field("stt", &self.stt)
            .field("update_enabled", &self.update.is_some())
            .field("doc_fonts_set", &self.doc_fonts.is_some())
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
        assert_eq!(c.cache_dir, PathBuf::from("/data/cache"));
        assert!(c.secret.available());
        assert!(c.ai.is_none());
        assert!(!c.recorder.is_recording());
        assert!(c.update.is_none(), "업데이트는 앱만 켠다");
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
