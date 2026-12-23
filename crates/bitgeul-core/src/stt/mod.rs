//! 전사(소리 → 글)와 음성 모델(첫 바퀴 E2).
//!
//! - [`Transcriber`]: 16kHz 한 채널 소리 한 조각을 글 조각([`Seg`]) 목록으로. 앱은 whisper(기능 `stt-whisper`,
//!   [`whisper::WhisperTranscriber`]), 시험·개발 서버는 [`fake::FakeTranscriber`].
//! - [`TranscriberFactory`]: 녹음을 시작할 때 전사기를 만들 수 있는지 보고(가볍게), 전사 스레드 안에서 만든다(무겁게).
//! - [`Stt`]: `CoreConfig::stt`가 쥐는 것 — 전사기 공장 자리와 음성 모델 내려받기 상태(`model`).
//!
//! 전사 스레드는 `rec::transcribe`가 돌린다(쓰고 있는 소리 파일에서 읽어 차례로 글로 바꾸고, 멈춘 뒤 처음부터 다시 듣는다).
//! 소리·전사 글·경로는 어디에도 기록(로그)으로 남기지 않는다.

pub mod fake;
pub mod model;
#[cfg(feature = "stt-whisper")]
pub mod whisper;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use crate::net::NetPolicy;
use crate::protocol::ErrorCode;
use model::{ModelSpec, ModelStatus, Resume};

/// 전사 조각 하나. 시각은 넘겨받은 소리 조각의 처음부터(ms).
#[derive(Clone, PartialEq, Eq)]
pub struct Seg {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// 글 내용은 `Debug`에 싣지 않는다(개수·길이만).
impl std::fmt::Debug for Seg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Seg")
            .field("start_ms", &self.start_ms)
            .field("end_ms", &self.end_ms)
            .field("chars", &self.text.chars().count())
            .finish()
    }
}

/// 무엇을 하려고 듣는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// 녹음을 따라가며(빨라야 한다).
    Live,
    /// 멈춘 뒤 처음부터 다시(정확해야 한다).
    Refine,
}

/// 조각 하나를 어떻게 들을지.
pub struct Hear<'a> {
    /// 조각의 처음이 녹음의 어디인가(ms).
    pub at_ms: u64,
    pub pass: Pass,
    /// 참이 되면 하던 인식을 멈추고 돌아온다(결과는 버려진다).
    pub quit: &'a AtomicBool,
    /// 이 녹음에 나올 만한 이름과 용어(낱말 목록, 넣은 차례). 사람 이름일 수 있으니 기록으로 남기지 않는다.
    pub words: &'a [String],
}

/// 소리 → 글. 전사 스레드 하나가 쥐고 차례로 부른다.
pub trait Transcriber: Send {
    /// 16kHz 한 채널 표본(-1..1) 한 조각을 전사한다. 실패하면 그 조각의 줄만 빠진다(녹음은 그대로).
    fn transcribe(&mut self, pcm16k: &[f32]) -> Result<Vec<Seg>, ErrorCode>;

    /// 전사 스레드가 부르는 길: 조각의 자리와 쓰임을 함께 받는다. 따로 볼 것이 없으면 [`Transcriber::transcribe`]다.
    fn hear(&mut self, pcm16k: &[f32], _how: &Hear) -> Result<Vec<Seg>, ErrorCode> {
        self.transcribe(pcm16k)
    }
}

/// 전사 스레드 안에서 불러 전사기를 만드는 일(모델 읽기는 무거울 수 있다).
pub type TranscriberLoad = Box<dyn FnOnce() -> Result<Box<dyn Transcriber>, ErrorCode> + Send>;

/// 지금 전사기를 얻을 수 있는가.
pub enum Voice {
    Ready(TranscriberLoad),
    /// 음성 모델을 받는 중이다. 기다리면 된다.
    Waiting,
    /// 모델이 없고 받는 중도 아니다.
    Off,
}

/// 전사기 공장. `CoreConfig::stt`에 넣는다.
pub trait TranscriberFactory: Send + Sync {
    /// 지금 전사기를 만들 수 있는가(가볍게: 모델 파일이 있는지 정도). 전사 스레드가 기다리는 동안 되풀이해 부른다.
    fn ready(&self, data_dir: &Path) -> bool;
    /// 전사기를 만든다(무거울 수 있다 — 전사 스레드에서 부른다).
    fn open(&self, data_dir: &Path) -> Result<Box<dyn Transcriber>, ErrorCode>;
}

/// 전사기 없음: 녹음은 되고 줄은 늘 비어 있다.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTranscriber;

impl TranscriberFactory for NoTranscriber {
    fn ready(&self, _: &Path) -> bool {
        false
    }
    fn open(&self, _: &Path) -> Result<Box<dyn Transcriber>, ErrorCode> {
        Err(ErrorCode::ModelMissing)
    }
}

/// 전사기 공장 자리와 음성 모델 내려받기 상태(`CoreConfig::stt`).
///
/// 기본([`Stt::new`]): 공장은 "음성 모델 파일이 있고 `stt-whisper` 기능이 켜져 있으면 whisper, 아니면 전사기 없음",
/// 모델은 [`model::MODEL`], 내려받기 허용 목록은 그 모델의 `policy()`(정확한 호스트 + 넘겨 보낸 곳의 `.hf.co`).
/// 설정을 복제하면 같은 내려받기 상태를 나눠 쓴다(모두 제거가 받는 중인 것을 멈춘다).
pub struct Stt {
    /// `None`이면 모델 파일로 whisper를 만드는 기본 공장.
    factory: Option<Arc<dyn TranscriberFactory>>,
    model: Option<ModelSpec>,
    policy: NetPolicy,
    downloads: Arc<model::Downloads>,
    resume: Resume,
}

impl Default for Stt {
    fn default() -> Self {
        Stt::new()
    }
}

impl Stt {
    /// 앱 기본값(위 설명).
    pub fn new() -> Self {
        Stt::with_model(model::MODEL, model::MODEL.map_or_else(|| NetPolicy::for_hosts(&[]), |m| m.policy()))
    }

    /// 모델과 내려받기 허용 목록을 정해서 만든다(시험: 가짜 서버 `NetPolicy::with_test_base`/`plus_test_base`).
    /// 공장은 기본(모델 파일로 whisper)이다.
    pub fn with_model(model: Option<ModelSpec>, policy: NetPolicy) -> Self {
        Stt { factory: None, model, policy, downloads: Arc::new(model::Downloads::default()), resume: Resume::default() }
    }

    /// 공장을 바꾼다(시험·개발 서버: `fake::FakeTranscriber::factory`, 전사기 없음: `NoTranscriber`).
    pub fn with_factory(mut self, factory: Arc<dyn TranscriberFactory>) -> Self {
        self.factory = Some(factory);
        self
    }

    /// 이어 받기의 손잡이를 바꾼다(시험: 쉬는 시간 등).
    pub fn with_resume(mut self, resume: Resume) -> Self {
        self.resume = resume;
        self
    }

    /// 정해 둔 음성 모델(없으면 "아직 준비 중").
    pub fn model(&self) -> Option<&ModelSpec> {
        self.model.as_ref()
    }

    /// 지금 전사기를 얻을 수 있는가(`rec_start`·`rec_transcribe`와, 모델을 기다리는 전사 스레드가 부른다).
    pub fn voice(&self, data_dir: &Path) -> Voice {
        // 받는 중인지 먼저 본다: 모델은 받기가 끝났다고 적히기 앞서 제자리에 놓이므로 그 사이를 "없음"으로 읽지 않는다.
        let coming = self.is_downloading();
        match self.transcriber_load(data_dir) {
            Some(load) => Voice::Ready(load),
            None if coming => Voice::Waiting,
            None => Voice::Off,
        }
    }

    /// 전사기를 만들 수 있으면 전사 스레드에서 부를 일을 준다. 없으면 `None`.
    pub fn transcriber_load(&self, data_dir: &Path) -> Option<TranscriberLoad> {
        let data_dir: PathBuf = data_dir.to_path_buf();
        match &self.factory {
            Some(f) => {
                if !f.ready(&data_dir) {
                    return None;
                }
                let f = f.clone();
                Some(Box::new(move || f.open(&data_dir)))
            }
            None => default_load(self.model.as_ref(), &data_dir),
        }
    }

    /// `model_status`.
    pub fn status(&self, data_dir: &Path, cache_dir: &Path) -> ModelStatus {
        self.downloads.status(self.model.as_ref(), data_dir, cache_dir, self.resume)
    }

    /// `model_download`: 뒤에서 받기 시작하고(받아 둔 것이 있으면 이어서) 바로 돌아온다. 이미 받는 중이거나 이미 있으면
    /// 그대로 상태만 준다. 모델이 정해지지 않았으면 `MODEL_UNAVAILABLE`.
    pub fn download(&self, data_dir: &Path, cache_dir: &Path) -> Result<ModelStatus, ErrorCode> {
        let spec = self.model.ok_or(ErrorCode::ModelUnavailable)?;
        model::Downloads::start(&self.downloads, spec, self.policy.clone(), data_dir, cache_dir, self.resume)?;
        Ok(self.status(data_dir, cache_dir))
    }

    /// `model_cancel`: 받는 중이면 그만두게 한다. 받은 만큼은 남는다.
    pub fn cancel(&self, data_dir: &Path, cache_dir: &Path) -> ModelStatus {
        self.downloads.cancel();
        self.status(data_dir, cache_dir)
    }

    /// `model_delete`: 받는 중이면 그만두게 하고, 받다 만 것과 받아 둔 모델 파일을 지운다.
    pub fn delete(&self, data_dir: &Path, cache_dir: &Path) -> Result<ModelStatus, ErrorCode> {
        self.downloads.cancel();
        self.downloads.discard(cache_dir)?;
        if let Some(spec) = &self.model {
            model::remove_model(data_dir, spec)?;
        }
        Ok(self.status(data_dir, cache_dir))
    }

    /// 받는 중인가.
    pub fn is_downloading(&self) -> bool {
        self.downloads.is_running()
    }

    /// 받는 중이면 그만두게 하고 `wait`까지 끝나기를 기다린다. 끝났으면(또는 받는 중이 아니면) true.
    /// 그만두게 한 뒤에는 늦게 끝나도 모델 폴더로 옮기지 않는다(모두 제거가 부른다).
    pub fn cancel_download(&self, wait: Duration) -> bool {
        self.downloads.cancel();
        self.downloads.wait_idle(wait)
    }
}

impl std::fmt::Debug for Stt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stt")
            .field("custom_factory", &self.factory.is_some())
            .field("model_available", &self.model.is_some())
            .field("downloading", &self.is_downloading())
            .finish()
    }
}

/// 기본 공장: 모델 파일이 있고 `stt-whisper`가 켜져 있으면 whisper.
#[cfg(feature = "stt-whisper")]
fn default_load(spec: Option<&ModelSpec>, data_dir: &Path) -> Option<TranscriberLoad> {
    let path = model::model_path(data_dir, spec?)?;
    if !model::is_regular_file(&path) {
        return None;
    }
    Some(Box::new(move || {
        whisper::WhisperTranscriber::load(&path).map(|t| Box::new(t) as Box<dyn Transcriber>)
    }))
}

/// 기본 공장(`stt-whisper` 꺼짐): 전사기 없음.
#[cfg(not(feature = "stt-whisper"))]
fn default_load(_spec: Option<&ModelSpec>, _data_dir: &Path) -> Option<TranscriberLoad> {
    None
}
