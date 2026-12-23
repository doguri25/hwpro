//! 녹음 메모: 소리 받기와 보관(첫 바퀴 E1). 전사는 E2, 요약·화면은 E3.
//!
//! 핵심부는 마이크를 모른다. 소리는 [`AudioSource`]가 콜백으로 밀어 넣고(앱은 `src-tauri/src/audio.rs`의 `CpalSource`,
//! 시험·개발 서버는 [`SineSource`]), [`Recorder`]가 받아 16kHz 한 채널 16비트 WAV로
//! `recordings/<recId>/audio.wav`에 쓴다(보관 규칙은 [`store`]).
//!
//! 스레드와 잠금:
//! - **소리 콜백**은 바꾸기([`resample::Resampler`])를 하고, 미리 잡아 둔 버퍼에 덧붙이는 동안만 짧은 잠금을 쥔다.
//!   파일 쓰기·큰 할당을 하지 않는다.
//! - **쓰기 스레드**(녹음마다 하나)가 [`FLUSH_EVERY`](1초)마다 버퍼를 바꿔치기해 가져가 WAV에 쓰고 `flush`한다
//!   (hound의 `flush`는 머리의 길이도 그때까지로 고친다 → 앱이 죽어도 마지막 내려쓰기까지의 소리는 읽힌다).
//!   멈출 때 남은 것을 쓰고 머리를 고쳐 닫고(`finalize`) `meta.json`에 길이를 적는다.
//! - 문서 작업 스레드·문서 관리자 잠금과는 아무것도 나누지 않는다.
//! - **녹음 상태**([`Phase`]: 쉼 → 여는 중 → 녹음 중 → 멈추는 중 → 쉼)의 잠금은 상태를 보거나 바꿀 때만 짧게 쥔다.
//!   장치 열기(맥의 첫 권한 창은 60초까지)와 멈춤(남은 전사 20초까지)은 잠금 밖에서 한다 — 그동안에도 `rec_status`와
//!   [`Recorder::is_recording`]은 바로 답하고, 또 온 시작은 `REC_BUSY`, 멈춤은 `BAD_ARGS`다.
//! - 멈춘 뒤에도 방금 녹음의 번호·길이·줄은 다음 녹음이 시작될 때까지 `rec_status`로 준다(멈추는 사이 나온 마지막 줄).
//!   `transcribing`이 참인 동안 줄이 더 오거나 통째로 바뀐다(`rev`). 받아 적은 글을 아직 쓰고 있는지는 번호가 아니라
//!   [`Recorder::is_writing`]으로 본다(요약이 쓴다).
//! - **전사 스레드**([`transcribe`], [`Recorder::start_transcribed`]·[`Recorder::transcribe`]): 쓰기 스레드가 내려 쓴 데까지
//!   소리 파일에서 읽어 받아 적고, 멈춘 뒤 처음부터 다시 듣고 줄을 바꿔 놓는다. 모델이 없으면 기다린다. 전사가 밀리거나
//!   실패하거나 멈춰도(패닉 포함) 녹음·소리 파일은 그대로다. 한 번에 하나만 듣는다: 새 녹음이 시작되면 앞 녹음의 정밀
//!   전사는 그만두고 그 녹음은 실시간 줄로 남는다.
//! - [`Recorder::start`]의 `tap`은 5초 조각([`Chunk`])을 그대로 흘려보낸다(시험이 쓴다. 제한 없는 통로).
//! - **받아 적은 글 고치기**([`Recorder::edit`]): 쓰는 스레드가 없는 녹음만, 상태 잠금을 쥔 채 파일과 보이는 줄을 함께 바꾼다.
//!   낱말을 고쳤으면 다른 줄의 같은 낱말도 바꾼다([`spread`]). 낱말 목록([`vocab`])은 받아 적기를 시작할 때 한 번 읽는다.
//! - **목소리 크기**([`level`])는 소리 콜백이 원자 값에 적고 [`Recorder::level`]이 읽기만 한다(잠금 없음).

pub mod audio;
mod cut;
pub mod level;
mod live;
#[cfg(all(test, feature = "stt-whisper"))]
mod measure;
pub mod resample;
pub mod store;
pub(crate) mod talk;
mod spread;
mod transcribe;
pub mod vocab;
mod words;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::archive::ArchiveId;
use crate::protocol::ErrorCode;
use crate::stt::Voice;
use level::{Level, Meter};
use resample::{to_i16, Resampler};
pub use store::RecId;
use transcribe::{Job, Jobs, Tape, Track};
pub use transcribe::{Stage, Tail, VoiceAsk};

/// 보관 빠르기(Hz). 한 채널.
pub const SAMPLE_RATE: u32 = 16_000;
/// 내려쓰기 간격. 앱이 갑자기 꺼지면 많아야 이만큼을 잃고, 전사도 이만큼씩 새 소리를 받는다.
pub const FLUSH_EVERY: Duration = Duration::from_secs(1);
/// 녹음을 따라가며 받아 적는 조각 하나의 표본 수(5초).
pub const CHUNK_SAMPLES: usize = SAMPLE_RATE as usize * 5;
/// `rec_stop`이 남은 조각의 전사를 기다리는 한도. 넘으면 기다리지 않고 돌아오고, 줄은 `rec_status`로 이어서 온다.
pub const STOP_TRANSCRIBE_WAIT: Duration = Duration::from_secs(20);
/// `rec_stop`이 정밀 전사까지 끝나는지 보는 짧은 틈(아주 짧은 녹음은 이 안에 끝난다).
const REFINE_GRACE: Duration = Duration::from_millis(500);
/// 이만큼(표본, 3초) 넘게 0만 들어오면 소리가 들어오지 않는 것으로 본다.
const SILENT_FRAMES: u64 = SAMPLE_RATE as u64 * 3;

/// 소리 콜백: (사이사이 섞인 표본 -1..1, 빠르기 Hz, 채널 수). 소리 스레드에서 불린다.
pub type AudioSink = Box<dyn FnMut(&[f32], u32, u16) + Send>;

/// 소리 공급자. `start`가 돌아온 뒤부터 `stop`이 돌아올 때까지 `sink`를 부른다.
/// `stop`이 돌아온 뒤에는 `sink`를 부르지 않아야 한다(쓰기 스레드가 그 뒤 파일을 닫는다).
pub trait AudioSource: Send {
    /// 장치가 없거나 열지 못하면 `NO_MIC`, 시스템이 마이크를 막아 두었으면 `MIC_DENIED`.
    fn start(&mut self, sink: AudioSink) -> Result<(), ErrorCode>;
    fn stop(&mut self);
}

/// 녹음을 시작할 때마다 새 공급자를 만든다. `CoreConfig::recorder`가 쥔다. 녹음 폴더를 만들기 앞서 부르므로
/// 마이크 권한은 여기서 묻고 기다린다(막혔으면 `MIC_DENIED`).
pub type AudioOpener = Arc<dyn Fn() -> Result<Box<dyn AudioSource>, ErrorCode> + Send + Sync>;

// ---- 사인파 공급자(시험·개발 서버) ----

/// 실제 시간에 맞춰 사인파(440Hz, 크기 0.3)를 20ms씩 밀어 넣는 공급자. 늘 컴파일된다(개발 서버가 쓴다).
pub struct SineSource {
    rate: u32,
    channels: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl SineSource {
    pub fn new(rate: u32, channels: u16) -> Self {
        SineSource { rate, channels, stop: Arc::new(AtomicBool::new(false)), thread: None }
    }

    /// 녹음마다 새 `SineSource`를 만드는 공급자 자리.
    pub fn opener(rate: u32, channels: u16) -> AudioOpener {
        Arc::new(move || Ok(Box::new(SineSource::new(rate, channels)) as Box<dyn AudioSource>))
    }
}

impl AudioSource for SineSource {
    fn start(&mut self, mut sink: AudioSink) -> Result<(), ErrorCode> {
        if self.thread.is_some() || self.rate == 0 || self.channels == 0 {
            return Err(ErrorCode::NoMic);
        }
        self.stop.store(false, Ordering::SeqCst);
        let (rate, ch, stop) = (self.rate, self.channels, self.stop.clone());
        let thread = std::thread::Builder::new()
            .name("bitgeul-rec-sine".into())
            .spawn(move || {
                let frames = (rate / 50).max(1) as usize; // 20ms
                let mut buf = vec![0f32; frames * ch as usize];
                let w = 2.0 * std::f64::consts::PI * 440.0 / rate as f64;
                let begin = Instant::now();
                let mut n: u64 = 0;
                while !stop.load(Ordering::SeqCst) {
                    for (i, f) in buf.chunks_exact_mut(ch as usize).enumerate() {
                        let v = ((n + i as u64) as f64 * w).sin() as f32 * 0.3;
                        f.fill(v);
                    }
                    n += frames as u64;
                    sink(&buf, rate, ch);
                    // 실제 시간에 맞춘다(밀리지 않게 시작 시각 기준).
                    let due = begin + Duration::from_secs_f64(n as f64 / rate as f64);
                    if let Some(wait) = due.checked_duration_since(Instant::now()) {
                        std::thread::sleep(wait);
                    }
                }
            })
            .map_err(|_| ErrorCode::NoMic)?;
        self.thread = Some(thread);
        Ok(())
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for SineSource {
    fn drop(&mut self) {
        AudioSource::stop(self);
    }
}

/// 장치 없음: 늘 `NO_MIC`. `CoreConfig`의 기본값.
pub fn no_mic_opener() -> AudioOpener {
    Arc::new(|| Err(ErrorCode::NoMic))
}

// ---- 녹음기 ----

/// 전사(E2)에 넘기는 조각: 녹음 시작부터의 자리(ms)와 16kHz 한 채널 표본. 마지막 조각은 5초보다 짧을 수 있다.
#[derive(Debug, Clone, PartialEq)]
pub struct Chunk {
    pub start_ms: u64,
    pub pcm: Vec<f32>,
}

/// 전사 한 줄(E2). 시각은 녹음 시작부터(ms).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecLine {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// 글 내용은 `Debug`에 싣지 않는다(개수·길이만).
impl std::fmt::Debug for RecLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecLine")
            .field("start_ms", &self.start_ms)
            .field("end_ms", &self.end_ms)
            .field("chars", &self.text.chars().count())
            .finish()
    }
}

/// `rec_status`의 답. 멈춘 뒤에는 `recording: false`이고 나머지는 방금 녹음(또는 `rec_transcribe`한 녹음)의 것이다
/// (다음 녹음이 시작될 때까지).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecStatus {
    /// 녹음 중(멈추는 중 포함). 장치를 여는 중에는 아직 거짓이다.
    pub recording: bool,
    /// 녹음 중인 것(또는 방금 멈춘 것)의 번호. 한 번도 녹음하지 않았으면 `null`.
    pub rec_id: Option<RecId>,
    /// 지금까지 받은 길이(ms).
    pub ms: u64,
    /// 이 녹음의 전사가 아직 도는가. 멈춘 뒤에도 참이면 줄이 더 오거나 바뀔 수 있다. 거짓이면 이 답의 `lines`가 마지막이다.
    pub transcribing: bool,
    pub lines: Vec<RecLine>,
    /// 줄 목록이 통째로 바뀐 횟수. 앞서 본 값과 다르면 줄을 비우고 `since` 0으로 다시 묻는다.
    pub rev: u32,
    /// 아직 확정되지 않은 글(다음 답에서 바뀔 수 있다).
    pub tail: Option<Tail>,
    /// 녹음 중에 3초 넘게 0만 들어왔다(마이크가 꺼져 있거나 막혀 있다).
    pub silent: bool,
    pub stage: Stage,
    /// 글로 바꾼 소리의 끝(ms). `ms`와 견주면 따라잡기·정밀 전사의 진행이다.
    pub transcribed_ms: u64,
}

/// `rec_stop`·`rec_transcribe`의 답. `doc_id`는 이번 실행의 문서 번호이고, 모르면 빈 글이다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecInfo {
    pub rec_id: RecId,
    pub doc_id: String,
    pub ms: u64,
    pub has_transcript: bool,
}

/// 지난 녹음 한 건(`rec_list`·`rec_open`).
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecItem {
    pub rec_id: RecId,
    pub started_at_ms: u64,
    pub ms: u64,
    pub has_transcript: bool,
    pub has_summary: bool,
    /// 받아 적은 첫 글(40자까지). 없으면 빈 글.
    pub first_text: String,
    /// 물은 문서의 녹음인가(문서를 말하지 않았으면 false).
    pub mine: bool,
}

/// 글 내용은 `Debug`에 싣지 않는다.
impl std::fmt::Debug for RecItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecItem").field("rec_id", &self.rec_id).field("ms", &self.ms).field("mine", &self.mine).finish_non_exhaustive()
    }
}

/// 지난 녹음 한 건과 그 글.
pub fn item(data_dir: &std::path::Path, meta: &store::RecMeta, mine: bool) -> (RecItem, Vec<RecLine>) {
    let dir = store::root(data_dir).join(&meta.rec_id);
    let lines = read_transcript(data_dir, &meta.rec_id).map_or_else(Vec::new, |t| t.lines);
    let first = lines.iter().map(|l| l.text.trim()).find(|t| !t.is_empty());
    // 녹음 중 앱이 꺼졌으면 메타에 길이가 없다: 소리 파일에서 잰다.
    let ms = if meta.finished { meta.ms } else { audio::Pcm::open(&dir).map_or(meta.ms, |(_, n)| frames_to_ms(n)) };
    let item = RecItem {
        rec_id: meta.rec_id.clone(),
        started_at_ms: meta.started_at_ms,
        ms,
        has_transcript: first.is_some(),
        has_summary: std::fs::symlink_metadata(dir.join(store::SUMMARY_FILE)).is_ok_and(|m| m.is_file()),
        first_text: first.map_or_else(String::new, |t| t.chars().take(40).collect()),
        mine,
    };
    (item, lines)
}

/// `transcript.json`(E2가 쓰고 E3 요약이 읽는다). 경로 없음.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub version: u32,
    pub lines: Vec<RecLine>,
}

/// 녹음 한 건의 전사를 읽는다(없거나 읽지 못하면 `None`).
pub fn read_transcript(data_dir: &std::path::Path, rec_id: &str) -> Option<Transcript> {
    let dir = store::rec_dir(data_dir, rec_id)?;
    let bytes = std::fs::read(dir.join(store::TRANSCRIPT_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// 한 줄을 이렇게 바꾼다(`rec_edit`). `was`는 화면이 보고 있던 글이다: 그사이 달라졌으면 그 줄은 바꾸지 않는다.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineEdit {
    pub line: u32,
    pub was: String,
    pub text: String,
}

/// 글 내용은 `Debug`에 싣지 않는다.
impl std::fmt::Debug for LineEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LineEdit").field("line", &self.line).finish_non_exhaustive()
    }
}

/// 고친 낱말과 바뀐 곳의 수(손수 고친 곳까지).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordFix {
    pub from: String,
    pub to: String,
    pub count: u32,
}

/// 낱말은 사람 이름일 수 있어 `Debug`에 싣지 않는다.
impl std::fmt::Debug for WordFix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WordFix").field("count", &self.count).finish_non_exhaustive()
    }
}

/// `rec_edit`의 답.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecEdited {
    pub rec_id: RecId,
    /// 고친 뒤의 모든 줄(줄 번호는 그대로다. 비운 줄은 빈 글로 남는다).
    pub lines: Vec<RecLine>,
    /// 낱말을 고친 것이면 그 낱말. 아니면 `null`.
    pub word: Option<WordFix>,
    /// 함께 바꾼 줄을 되돌리는 고침(손수 고친 것은 남는다). `edits`로 그대로 보내면 된다.
    pub undo: Vec<LineEdit>,
}

/// 고친 줄 하나의 길이 한도(글자 수).
pub const MAX_LINE_CHARS: usize = 2000;

/// 줄바꿈·제어 문자·겹친 빈칸을 빈칸 하나로.
fn one_line(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 줄들을 고친다. `spread`면 고친 낱말을 다른 곳에도 퍼뜨린다. 맞는 고침이 하나도 없으면 `BAD_ARGS`.
fn edit_lines(lines: &mut [RecLine], edits: &[LineEdit], spread: bool) -> Result<(Option<WordFix>, Vec<LineEdit>), ErrorCode> {
    if edits.iter().any(|e| e.text.chars().count() > MAX_LINE_CHARS) {
        return Err(ErrorCode::BadArgs);
    }
    let before: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
    let mut hit = Vec::new();
    for e in edits {
        if let Some(l) = lines.get_mut(e.line as usize).filter(|l| l.text == e.was) {
            l.text = one_line(&e.text);
            hit.push(e.line as usize);
        }
    }
    // 낱말 하나를 손수 고친 것만 퍼뜨린다.
    let &[first, ..] = hit.as_slice() else { return Err(ErrorCode::BadArgs) };
    if !spread || hit.len() > 1 {
        return Ok((None, Vec::new()));
    }
    let all: Vec<&str> = before.iter().map(String::as_str).collect();
    let Some(found) = spread::find(&before[first], &lines[first].text, &all) else { return Ok((None, Vec::new())) };
    let mut count = found.done.len();
    let mut undo = Vec::new();
    for (i, l) in lines.iter_mut().enumerate() {
        let done = if i == first { found.done.as_slice() } else { &[] };
        if let Some((text, n)) = spread::swap(&l.text, &found.pair, done) {
            count += n;
            undo.push(LineEdit { line: i as u32, was: text.clone(), text: std::mem::replace(&mut l.text, text) });
        }
    }
    Ok((Some(WordFix { from: found.pair.from, to: found.pair.to, count: count as u32 }), undo))
}

/// 소리 콜백과 쓰기 스레드가 나누는 것.
struct Shared {
    /// 16kHz 한 채널 표본. 쓰기 스레드가 바꿔치기로 비운다.
    buf: Mutex<Vec<f32>>,
    /// 지금까지 받은 표본 수(16kHz).
    frames: AtomicU64,
    /// 0이 아닌 표본이 마지막으로 온 자리(표본 수).
    sound_at: AtomicU64,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Vec<f32>> {
        self.buf.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn silent(&self) -> bool {
        self.frames.load(Ordering::Relaxed).saturating_sub(self.sound_at.load(Ordering::Relaxed)) > SILENT_FRAMES
    }
}

/// 녹음 중·멈추는 중인 것의 보이는 부분(`rec_status`가 읽는다).
#[derive(Clone)]
struct Live {
    rec_id: RecId,
    shared: Arc<Shared>,
    /// 받아 적은 글(전사 스레드가 쌓는다).
    track: Arc<Track>,
}

impl Live {
    fn ms(&self) -> u64 {
        frames_to_ms(self.shared.frames.load(Ordering::Relaxed))
    }
}

struct Active {
    live: Live,
    doc_id: String,
    source: Box<dyn AudioSource>,
    /// 떨어뜨리면 쓰기 스레드가 남은 것을 쓰고 닫는다.
    wake: Sender<()>,
    writer: JoinHandle<Result<u64, ErrorCode>>,
}

impl Active {
    /// 소리를 멈추고 파일을 닫는다. 돌려주는 값은 쓴 길이(ms).
    fn hang_up(mut self) -> Result<u64, ErrorCode> {
        self.source.stop();
        drop(self.wake);
        self.writer.join().unwrap_or(Err(ErrorCode::WriteFailed))
    }
}

/// 방금 멈춘(또는 다시 듣는) 녹음. 글은 늦게 끝나는 전사 스레드가 더 바꿀 수 있다.
struct Last {
    rec_id: RecId,
    ms: u64,
    track: Arc<Track>,
}

/// 녹음기가 지금 하는 일.
enum Phase {
    /// 쉼.
    Idle,
    /// 장치를 여는 중(잠금 밖에서).
    Opening,
    /// 녹음 중.
    Recording(Active),
    /// 멈추는 중(잠금 밖에서 파일을 닫고 남은 실시간 전사를 기다린다).
    Stopping(Live),
}

struct State {
    phase: Phase,
    /// 방금 멈춘 녹음(다음 녹음이 시작되면 비운다).
    last: Option<Last>,
    /// 살아 있는 [`StartHold`] 수. 0이 아니면 시작을 받지 않는다.
    holds: u32,
}

/// 녹음 상태 하나(핵심부마다 하나, `CoreConfig::recorder`). 한 번에 녹음 하나.
pub struct Recorder {
    open: AudioOpener,
    /// 상태를 보거나 바꿀 때만 짧게 쥔다(쥔 채 장치·파일·다른 스레드를 기다리지 않는다).
    state: Mutex<State>,
    /// 아직 끝나지 않은 전사 스레드들(모델을 기다리는 것, 멈춘 뒤 다시 듣는 것 포함).
    jobs: Jobs,
    /// 목소리 크기. 소리 콜백이 적고 `rec_level`이 읽는다(상태 잠금과 상관없다).
    level: Arc<Level>,
    /// `stop`이 남은 전사를 기다리는 한도([`STOP_TRANSCRIBE_WAIT`], 시험은 줄인다).
    stop_wait: Duration,
}

/// 쥐고 있는 동안 새 녹음과 다시 듣기를 막는 표([`Recorder::hold_start`]). 떨어뜨리면 풀린다.
pub struct StartHold<'a>(&'a Recorder);

impl StartHold<'_> {
    /// 방금 녹음의 번호·줄을 잊는다(모두 제거가 녹음 폴더를 지운 뒤).
    pub fn forget_last(&self) {
        self.0.state().last = None;
    }

    /// 도는 전사를 모두 그만두게 하고 더는 쓰지 못하게 한다(모두 제거가 지우기 앞서). 늦게 끝나도 파일이 되살아나지 않는다.
    pub fn stop_transcribing(&self, wait: Duration) {
        self.0.jobs.seal_all();
        self.0.jobs.wait_idle(None, wait);
    }
}

impl Drop for StartHold<'_> {
    fn drop(&mut self) {
        self.0.state().holds -= 1;
    }
}

/// 여는 중 표: 녹음 중으로 넘어가지 못하고 떨어지면(오류·패닉) 쉼으로 되돌린다.
struct Opening<'a>(Option<&'a Recorder>);

impl Opening<'_> {
    /// 장치가 열렸다: 녹음 중으로 바꾸고 앞 녹음을 잊는다.
    fn done(mut self, active: Active) {
        if let Some(rec) = self.0.take() {
            let mut s = rec.state();
            s.phase = Phase::Recording(active);
            s.last = None;
        }
    }
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        if let Some(rec) = self.0 {
            rec.state().phase = Phase::Idle;
        }
    }
}

/// 멈추는 중 표: 떨어지면(패닉 포함) 쉼으로 되돌리고 방금 녹음을 남긴다.
struct Stopping<'a> {
    rec: &'a Recorder,
    live: Live,
    /// 파일에 쓴 길이(모르면 받은 길이로 적는다).
    ms: Option<u64>,
}

impl Drop for Stopping<'_> {
    fn drop(&mut self) {
        let last = Last {
            rec_id: self.live.rec_id.clone(),
            ms: self.ms.unwrap_or_else(|| self.live.ms()),
            track: self.live.track.clone(),
        };
        let mut s = self.rec.state();
        s.phase = Phase::Idle;
        s.last = Some(last);
    }
}

impl Recorder {
    pub fn new(open: AudioOpener) -> Self {
        Recorder {
            open,
            state: Mutex::new(State { phase: Phase::Idle, last: None, holds: 0 }),
            jobs: Jobs::default(),
            level: Arc::default(),
            stop_wait: STOP_TRANSCRIBE_WAIT,
        }
    }

    /// `stop`이 남은 전사를 기다리는 한도를 바꾼다(늦게 끝나는 전사를 20초 기다리지 않고 보는 시험용).
    pub fn with_stop_wait(mut self, wait: Duration) -> Self {
        self.stop_wait = wait;
        self
    }

    /// 장치 없음(기본값).
    pub fn no_mic() -> Self {
        Recorder::new(no_mic_opener())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 이 번호의 소리를 아직 받고 있는가(소리 파일의 머리가 덜 찼다): 녹음 중, 멈추는 중.
    pub fn is_capturing(&self, rec_id: &str) -> bool {
        match &self.state().phase {
            Phase::Recording(Active { live, .. }) | Phase::Stopping(live) => live.rec_id == rec_id,
            Phase::Idle | Phase::Opening => false,
        }
    }

    /// 이 번호의 녹음 폴더에 아직 쓰고 있는가: 녹음 중, 멈추는 중, 멈춘 뒤 남은 조각이나 정밀 전사를 하는 중.
    pub fn is_writing(&self, rec_id: &str) -> bool {
        self.is_capturing(rec_id) || self.jobs.has(rec_id)
    }

    /// 마이크를 쓰고 있는가: 여는 중, 녹음 중, 멈추는 중. 모두 제거와 업데이트가 본다(멈춘 뒤의 전사는 막을 까닭이 아니다).
    pub fn is_listening(&self) -> bool {
        !matches!(self.state().phase, Phase::Idle)
    }

    /// 녹음 중이거나 전사가 도는가(모델을 기다리는 것 포함).
    pub fn is_recording(&self) -> bool {
        self.is_listening() || !self.jobs.is_empty()
    }

    /// 새 녹음과 다시 듣기를 잠깐 막는다(모두 제거가 지우는 동안 쥔다). 쥔 동안 시작은 `REC_BUSY`. 마이크를 쓰고 있으면
    /// ([`Recorder::is_listening`]) 얻지 못한다(`None`).
    pub fn hold_start(&self) -> Option<StartHold<'_>> {
        let mut s = self.state();
        if !matches!(s.phase, Phase::Idle) {
            return None;
        }
        s.holds += 1;
        Some(StartHold(self))
    }

    /// 녹음을 시작한다. 이미 녹음 중(여는 중·멈추는 중 포함)이거나 막아 둔 동안([`Recorder::hold_start`])이면
    /// `REC_BUSY`, 장치가 없으면 `NO_MIC`, 마이크가 막혀 있으면 `MIC_DENIED`(폴더를 만들지 않는다).
    /// `archive`는 메타에 적을 문서 번호, `doc_id`는 이번 실행의 문서 번호(답에만 쓴다).
    /// `tap`이 있으면 5초 조각을 보낸다. 받아 적지는 않는다.
    pub fn start(
        &self,
        data_dir: &std::path::Path,
        doc_id: &str,
        archive: Option<ArchiveId>,
        now_ms: u64,
        tap: Option<Sender<Chunk>>,
    ) -> Result<RecId, ErrorCode> {
        self.start_inner(data_dir, doc_id, archive, now_ms, tap, None)
    }

    /// 녹음을 시작하고 전사 스레드 하나를 띄워 받아 적는다(`rec_start`가 부른다). `ask`가 전사기를 아직 주지 않으면
    /// 기다리다가, 주는 때부터 처음 소리로 돌아가 따라잡는다.
    pub fn start_transcribed(
        &self,
        data_dir: &std::path::Path,
        doc_id: &str,
        archive: Option<ArchiveId>,
        now_ms: u64,
        ask: VoiceAsk,
    ) -> Result<RecId, ErrorCode> {
        self.start_inner(data_dir, doc_id, archive, now_ms, None, Some(ask))
    }

    fn start_inner(
        &self,
        data_dir: &std::path::Path,
        doc_id: &str,
        archive: Option<ArchiveId>,
        now_ms: u64,
        tap: Option<Sender<Chunk>>,
        ask: Option<VoiceAsk>,
    ) -> Result<RecId, ErrorCode> {
        let opening = {
            let mut s = self.state();
            if s.holds > 0 || !matches!(s.phase, Phase::Idle) {
                return Err(ErrorCode::RecBusy);
            }
            s.phase = Phase::Opening;
            Opening(Some(self))
        };
        let mut source = (self.open)()?;
        let (rec_id, dir) = store::create_rec_dir(data_dir, now_ms)?;
        let meta = store::RecMeta {
            version: 1,
            rec_id: rec_id.clone(),
            archive_id: archive,
            started_at_ms: now_ms,
            ms: 0,
            sample_rate: SAMPLE_RATE,
            finished: false,
        };
        let opened = store::write_meta(&dir, &meta).and_then(|()| store::create_wav(&dir, SAMPLE_RATE));
        let wav = match opened {
            Ok(w) => w,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        };
        let shared = Arc::new(Shared {
            // 넉넉히 미리 잡는다(1초마다 비우므로 보통 다시 할당하지 않는다).
            buf: Mutex::new(Vec::with_capacity(SAMPLE_RATE as usize * 6)),
            frames: AtomicU64::new(0),
            sound_at: AtomicU64::new(0),
        });
        let (wake, rx) = mpsc::channel::<()>();
        let tape = Arc::new(Tape::default());
        let writer = {
            let (shared, tape, dir) = (shared.clone(), tape.clone(), dir.clone());
            std::thread::Builder::new()
                .name("bitgeul-rec-writer".into())
                .spawn(move || write_loop(wav, &shared, &rx, tap, &tape, &dir, meta))
                .map_err(|_| ErrorCode::WriteFailed)?
        };
        let sink: AudioSink = {
            let shared = shared.clone();
            let mut resampler = Resampler::new(SAMPLE_RATE);
            let mut scratch: Vec<f32> = Vec::with_capacity(4096);
            let mut meter = Meter::new(self.level.clone());
            Box::new(move |input: &[f32], rate: u32, channels: u16| {
                scratch.clear();
                resampler.push(input, rate, channels, &mut scratch);
                if scratch.is_empty() {
                    return;
                }
                meter.push(&scratch);
                shared.lock().extend_from_slice(&scratch);
                let frames = shared.frames.fetch_add(scratch.len() as u64, Ordering::Relaxed) + scratch.len() as u64;
                if input.iter().any(|x| *x != 0.0) {
                    shared.sound_at.store(frames, Ordering::Relaxed);
                }
            })
        };
        if let Err(e) = source.start(sink) {
            // 쓰기 스레드를 닫고 빈 폴더를 치운다.
            drop(wake);
            let _ = writer.join();
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        // 듣는 일은 한 번에 하나: 앞 녹음의 정밀 전사는 여기서 그만둔다(받아 적은 실시간 줄은 남는다).
        self.jobs.quit_all();
        let track = Arc::new(Track::default());
        if let Some(ask) = ask {
            let words = vocab::load(data_dir);
            self.spawn_job(&rec_id, Job { ask, tape, track: track.clone(), dir, follow: true, words });
        }
        opening.done(Active {
            live: Live { rec_id: rec_id.clone(), shared, track },
            doc_id: doc_id.to_string(),
            source,
            wake,
            writer,
        });
        Ok(rec_id)
    }

    /// 전사 스레드를 띄운다. 띄우지 못하면 `failed`로 알린다(녹음은 그대로다).
    fn spawn_job(&self, rec_id: &RecId, job: Job) {
        let track = job.track.clone();
        // 스레드가 뜨기 전에 물어 둔다: 첫 `rec_status`부터 맞는 단계를 보인다.
        let first = (job.ask)();
        track.greet(&first, job.follow);
        let pending = self.jobs.enter(rec_id, &track);
        let spawned = std::thread::Builder::new()
            .name("bitgeul-rec-transcribe".into())
            .spawn(move || transcribe::run(&job, first, pending));
        if spawned.is_err() {
            track.text().stage = Stage::Failed;
        }
    }

    /// 저장된 녹음을 처음부터 듣고 글로 만든다(`rec_transcribe`). 바로 돌아오고, 그 뒤 [`Recorder::status`]가 이 녹음의
    /// 진행을 보인다. 있던 글은 새 글이 다 될 때까지 그대로다. 이 녹음을 이미 듣고 있으면 그대로 둔다.
    /// 없는 녹음 `BAD_ARGS`, 녹음 중이거나 다른 녹음을 듣는 중 `REC_BUSY`, 모델 없음 `MODEL_MISSING`.
    pub fn transcribe(&self, data_dir: &std::path::Path, rec_id: &str, ask: VoiceAsk) -> Result<RecInfo, ErrorCode> {
        let dir = store::rec_dir(data_dir, rec_id).filter(|d| store::read_meta(d).is_some()).ok_or(ErrorCode::BadArgs)?;
        if self.is_capturing(rec_id) {
            return Err(ErrorCode::RecBusy);
        }
        let (_, frames) = audio::Pcm::open(&dir).map_err(|e| if e == ErrorCode::NotFound { ErrorCode::BadArgs } else { e })?;
        let lines = read_transcript(data_dir, rec_id).map_or_else(Vec::new, |t| t.lines);
        let ready = matches!(ask(), Voice::Ready(_));
        let ms = frames_to_ms(frames);
        let info = RecInfo {
            rec_id: rec_id.to_string(),
            doc_id: String::new(),
            ms,
            has_transcript: lines.iter().any(|l| !l.text.trim().is_empty()),
        };
        let mut s = self.state();
        if s.holds > 0 || !matches!(s.phase, Phase::Idle) {
            return Err(ErrorCode::RecBusy);
        }
        if self.jobs.has(rec_id) {
            return Ok(info);
        }
        if !self.jobs.is_empty() {
            return Err(ErrorCode::RecBusy);
        }
        if !ready {
            return Err(ErrorCode::ModelMissing);
        }
        let rev = s.last.as_ref().filter(|l| l.rec_id == rec_id).map_or(0, |l| l.track.text().rev);
        let track = Arc::new(Track::stored(lines, rev));
        s.last = Some(Last { rec_id: info.rec_id.clone(), ms, track: track.clone() });
        let words = vocab::load(data_dir);
        self.spawn_job(&info.rec_id, Job { ask, tape: Arc::new(Tape::finished(frames)), track, dir, follow: false, words });
        Ok(info)
    }

    /// 저장된 녹음을 지운다(소리·글·요약). 없는 녹음은 `NOT_FOUND`, 아직 쓰고 있으면(녹음·전사 중, 모델 기다림) `REC_BUSY`.
    pub fn delete(&self, data_dir: &std::path::Path, rec_id: &str) -> Result<(), ErrorCode> {
        let (dir, _) = store::find(data_dir, rec_id)?;
        // 지우는 동안 그 녹음을 다시 듣기 시작하지 못하게 상태를 쥔다(파일 몇 개라 잠깐이다).
        let mut s = self.state();
        let writing = match &s.phase {
            Phase::Recording(Active { live, .. }) | Phase::Stopping(live) => live.rec_id == rec_id,
            Phase::Idle | Phase::Opening => false,
        };
        if writing || self.jobs.has(rec_id) {
            return Err(ErrorCode::RecBusy);
        }
        store::delete(&dir)?;
        s.last.take_if(|l| l.rec_id == rec_id);
        Ok(())
    }

    /// 받아 적은 글을 고친다. 고치기 앞의 줄과 답을 돌려준다. 없는 녹음(글이 없는 것 포함) `NOT_FOUND`, 아직 쓰고 있거나
    /// (녹음·전사 중, 모델 기다림) 모두 제거가 지우는 중이면 `REC_BUSY`, 줄이 그사이 달라졌거나 너무 길면 `BAD_ARGS`.
    /// 쓰지 못하면 아무것도 바뀌지 않는다.
    pub fn edit(
        &self,
        data_dir: &std::path::Path,
        rec_id: &str,
        edits: &[LineEdit],
        spread: bool,
    ) -> Result<(Vec<RecLine>, RecEdited), ErrorCode> {
        let (dir, _) = store::find(data_dir, rec_id)?;
        // 지우기와 같다: 읽고 쓰는 동안 다시 듣기가 시작되거나 지워지지 못하게 상태를 쥔다.
        let s = self.state();
        let capturing = match &s.phase {
            Phase::Recording(Active { live, .. }) | Phase::Stopping(live) => live.rec_id == rec_id,
            Phase::Idle | Phase::Opening => false,
        };
        if s.holds > 0 || capturing || self.jobs.has(rec_id) {
            return Err(ErrorCode::RecBusy);
        }
        let before = read_transcript(data_dir, rec_id).ok_or(ErrorCode::NotFound)?;
        let mut after = before.clone();
        let (word, undo) = edit_lines(&mut after.lines, edits, spread)?;
        let bytes = serde_json::to_vec_pretty(&after).map_err(|_| ErrorCode::WriteFailed)?;
        store::write_private(&dir.join(store::TRANSCRIPT_FILE), &bytes)?;
        if let Some(last) = s.last.as_ref().filter(|l| l.rec_id == rec_id) {
            let mut text = last.track.text();
            text.lines = after.lines.clone();
            text.rev += 1;
        }
        Ok((before.lines, RecEdited { rec_id: rec_id.to_string(), lines: after.lines, word, undo }))
    }

    /// 낱말 목록을 바꾼다. 모두 제거가 지우는 중이면 `REC_BUSY`(지운 목록이 되살아나지 않게).
    pub fn set_words(&self, data_dir: &std::path::Path, words: &[String]) -> Result<Vec<String>, ErrorCode> {
        let s = self.state();
        if s.holds > 0 {
            return Err(ErrorCode::RecBusy);
        }
        vocab::save(data_dir, words)
    }

    /// 녹음을 멈추고 파일을 닫는다. 녹음 중이 아니면(여는 중·이미 멈추는 중 포함) `BAD_ARGS`.
    pub fn stop(&self, data_dir: &std::path::Path) -> Result<RecInfo, ErrorCode> {
        let (a, mut stopping) = {
            let mut s = self.state();
            match std::mem::replace(&mut s.phase, Phase::Idle) {
                Phase::Recording(a) => {
                    let live = a.live.clone();
                    s.phase = Phase::Stopping(live.clone());
                    (a, Stopping { rec: self, live, ms: None })
                }
                other => {
                    s.phase = other;
                    return Err(ErrorCode::BadArgs);
                }
            }
        };
        let (rec_id, doc_id) = (a.live.rec_id.clone(), a.doc_id.clone());
        let ms = a.hang_up();
        self.level.clear();
        // 남은 실시간 조각을 마치기를 기다린다. 정밀 전사는 화면이 `rec_status`로 따라가므로 짧은 틈만 준다.
        let mut until = Instant::now() + self.stop_wait;
        let mut near = false;
        while self.jobs.has(&rec_id) && Instant::now() < until {
            if let Some(more) = stopping.live.track.rest().filter(|_| !near) {
                near = true;
                until = until.min(Instant::now() + more);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let ms = ms?;
        stopping.ms = Some(ms);
        let has_transcript = store::rec_dir(data_dir, &rec_id).is_some_and(|d| store::has_transcript(&d));
        Ok(RecInfo { rec_id, doc_id, ms, has_transcript })
    }

    /// 앱을 끌 때: 녹음 중이면 멈춰 파일을 닫고, 도는 전사는 지금까지 받아 적은 줄만 남기고 그만두게 한다.
    /// 전사가 그만두기를 `wait`까지만 기다린다(정밀 전사를 마저 하지 않는다. 나중에 `rec_transcribe`로 다시 할 수 있다).
    pub fn shut_down(&self, wait: Duration) {
        let phase = {
            let mut s = self.state();
            match std::mem::replace(&mut s.phase, Phase::Idle) {
                p @ Phase::Recording(_) => p,
                other => {
                    s.phase = other;
                    Phase::Idle
                }
            }
        };
        if let Phase::Recording(a) = phase {
            let _ = a.hang_up();
        }
        self.jobs.halt_all();
        self.jobs.wait_idle(None, wait);
    }

    /// 최근 100ms의 목소리 크기(0~1, 로그). 녹음 중이 아니면 0. 어떤 잠금도 기다리지 않는다.
    pub fn level(&self) -> f32 {
        self.level.get()
    }

    /// 지금 녹음 상태(늘 바로 답한다). `lines`는 `since`번째 줄부터(앞서 받은 줄 수를 넘기면 새 줄만 온다).
    /// 쉬는 중·여는 중에는 `recording: false`와 방금 멈춘 녹음(없으면 `null`·0·빈 목록).
    pub fn status(&self, since: usize) -> RecStatus {
        let s = self.state();
        let (recording, rec_id, ms, silent, track) = match (&s.phase, &s.last) {
            (Phase::Recording(Active { live, .. }) | Phase::Stopping(live), _) => {
                (true, live.rec_id.clone(), live.ms(), live.shared.silent(), live.track.clone())
            }
            (Phase::Idle | Phase::Opening, Some(last)) => (false, last.rec_id.clone(), last.ms, false, last.track.clone()),
            (Phase::Idle | Phase::Opening, None) => return RecStatus::default(),
        };
        drop(s);
        // 글보다 먼저 본다: 거짓이면 아래 글이 마지막 것이다.
        let running = self.jobs.has(&rec_id);
        let t = track.text();
        RecStatus {
            recording,
            rec_id: Some(rec_id),
            ms,
            transcribing: running && t.stage != Stage::Off,
            lines: t.lines.iter().skip(since).cloned().collect(),
            rev: t.rev,
            tail: t.tail.clone(),
            silent,
            stage: t.stage,
            transcribed_ms: t.upto_ms,
        }
    }
}

impl Drop for Recorder {
    /// 핵심부가 사라질 때 녹음 중이면 멈추고 파일을 닫는다. 전사는 기다리지 않는다.
    fn drop(&mut self) {
        self.shut_down(Duration::ZERO);
    }
}

impl std::fmt::Debug for Recorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recorder").field("recording", &self.is_recording()).finish()
    }
}

fn frames_to_ms(frames: u64) -> u64 {
    frames * 1000 / SAMPLE_RATE as u64
}

/// 쓰기 스레드: [`FLUSH_EVERY`]마다(또는 멈출 때) 버퍼를 가져가 쓰고 내려쓴 뒤 `tape`에 알린다. 끝나면 머리를 고쳐 닫고 메타를 적는다. 돌려주는 값은 길이(ms).
fn write_loop(
    mut wav: hound::WavWriter<std::io::BufWriter<std::fs::File>>,
    shared: &Shared,
    wake: &mpsc::Receiver<()>,
    tap: Option<Sender<Chunk>>,
    tape: &Arc<Tape>,
    dir: &std::path::Path,
    mut meta: store::RecMeta,
) -> Result<u64, ErrorCode> {
    // 어떻게 끝나든(패닉 포함) 전사 스레드가 더 기다리지 않게 닫는다.
    let _close = transcribe::CloseOnDrop(tape.clone());
    let mut taken: Vec<f32> = Vec::with_capacity(SAMPLE_RATE as usize * 6);
    let mut pending: Vec<f32> = Vec::new();
    let mut written: u64 = 0;
    let mut tap_at: u64 = 0;
    let mut tap = tap;
    let mut failed = false;
    loop {
        let done = matches!(wake.recv_timeout(FLUSH_EVERY), Err(RecvTimeoutError::Disconnected));
        std::mem::swap(&mut *shared.lock(), &mut taken);
        if !failed {
            let mut ok = true;
            for &x in &taken {
                if wav.write_sample(to_i16(x)).is_err() {
                    ok = false;
                    break;
                }
            }
            failed = !(ok && wav.flush().is_ok());
            if !failed {
                written += taken.len() as u64;
                tape.grow(written);
            }
        }
        if let Some(t) = &tap {
            pending.extend_from_slice(&taken);
            let mut sent_ok = true;
            while pending.len() >= CHUNK_SAMPLES || (done && !pending.is_empty()) {
                let n = pending.len().min(CHUNK_SAMPLES);
                let pcm: Vec<f32> = pending.drain(..n).collect();
                if t.send(Chunk { start_ms: frames_to_ms(tap_at), pcm }).is_err() {
                    sent_ok = false;
                    break;
                }
                tap_at += n as u64;
            }
            if !sent_ok {
                // 받는 쪽이 사라졌다. 녹음은 계속한다.
                tap = None;
                pending = Vec::new();
            }
        }
        taken.clear();
        if done {
            break;
        }
    }
    let closed = wav.finalize().is_ok();
    store::sync_audio(dir);
    meta.ms = frames_to_ms(written);
    meta.finished = true;
    let ms = meta.ms;
    store::finish_meta(dir, meta)?;
    if failed || !closed {
        return Err(ErrorCode::WriteFailed);
    }
    Ok(ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stt::fake::FakeTranscriber;
    use crate::stt::{Seg, Transcriber};
    use std::sync::atomic::AtomicUsize;

    /// 시험이 열어 줄 때까지 일을 멈춰 두는 문(시험이 실패해도 스레드가 남지 않게 한도가 있다).
    #[derive(Default)]
    struct Gate {
        entered: AtomicBool,
        open: AtomicBool,
    }

    impl Gate {
        /// 문 앞에 왔다고 알리고 열릴 때까지 기다린다.
        fn pass(&self) {
            self.entered.store(true, Ordering::SeqCst);
            let end = Instant::now() + Duration::from_secs(10);
            while !self.open.load(Ordering::SeqCst) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn wait_entered(&self) {
            let end = Instant::now() + Duration::from_secs(10);
            while !self.entered.load(Ordering::SeqCst) {
                assert!(Instant::now() < end, "문 앞에 오지 않음");
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn open(&self) {
            self.open.store(true, Ordering::SeqCst);
        }
    }

    /// 장치 여는 데 오래 걸리는 공급자(맥의 첫 권한 창 흉내).
    struct SlowSource(Arc<Gate>, SineSource);

    impl AudioSource for SlowSource {
        fn start(&mut self, sink: AudioSink) -> Result<(), ErrorCode> {
            self.0.pass();
            self.1.start(sink)
        }
        fn stop(&mut self) {
            AudioSource::stop(&mut self.1);
        }
    }

    #[test]
    fn level_is_read_without_the_state_lock() {
        let r = Recorder::new(SineSource::opener(16_000, 1));
        let held = r.state();
        assert_eq!(r.level(), 0.0, "상태 잠금을 누가 쥐고 있어도 바로 답한다");
        drop(held);
    }

    fn slow_recorder(gate: &Arc<Gate>) -> Arc<Recorder> {
        let gate = gate.clone();
        Arc::new(Recorder::new(Arc::new(move || {
            Ok(Box::new(SlowSource(gate.clone(), SineSource::new(16_000, 1))) as Box<dyn AudioSource>)
        })))
    }

    /// 전사가 오래 걸리는 전사기.
    struct SlowTranscriber(Arc<Gate>);

    impl Transcriber for SlowTranscriber {
        fn transcribe(&mut self, _: &[f32]) -> Result<Vec<Seg>, ErrorCode> {
            self.0.pass();
            Ok(vec![Seg { start_ms: 0, end_ms: 10, text: "늦은 줄".into() }])
        }
    }

    /// 물을 때마다 이 전사기를 새로 만들어 준다.
    fn ready<T: Transcriber + 'static>(make: impl Fn() -> T + Send + Sync + 'static) -> VoiceAsk {
        let make = Arc::new(make);
        Box::new(move || {
            let make = make.clone();
            Voice::Ready(Box::new(move || Ok(Box::new(make()) as Box<dyn Transcriber>)))
        })
    }

    fn slow(gate: &Arc<Gate>) -> VoiceAsk {
        let gate = gate.clone();
        ready(move || SlowTranscriber(gate.clone()))
    }

    /// 다른 스레드에서 불러 바로 답하는지 본다(느린 기계를 봐주어 1초까지). 막히면 `None`.
    fn at_once<T: Send + 'static>(
        rec: &Arc<Recorder>,
        f: impl FnOnce(&Recorder) -> T + Send + 'static,
    ) -> Option<T> {
        let (tx, rx) = mpsc::channel();
        let rec = rec.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f(&rec));
        });
        rx.recv_timeout(Duration::from_secs(1)).ok()
    }

    /// 다른 스레드에서 녹음을 시작한다.
    fn start_in_thread(rec: &Arc<Recorder>, dir: &std::path::Path) -> JoinHandle<Result<RecId, ErrorCode>> {
        let (rec, dir) = (rec.clone(), dir.to_path_buf());
        std::thread::spawn(move || rec.start(&dir, "d1", None, 7, None))
    }

    fn rec_dirs(dir: &std::path::Path) -> usize {
        std::fs::read_dir(store::root(dir)).map_or(0, |rd| rd.count())
    }

    #[test]
    fn status_answers_while_device_is_opening() {
        let tmp = tempfile::tempdir().unwrap();
        let gate = Arc::new(Gate::default());
        let rec = slow_recorder(&gate);
        let starting = start_in_thread(&rec, tmp.path());
        gate.wait_entered();
        let st = at_once(&rec, |r| r.status(0)).expect("여는 동안 상태가 바로 답한다");
        // 아직 소리를 받지 않는다. 한 번도 녹음하지 않았으니 번호도 줄도 없다.
        assert_eq!(st, RecStatus { recording: false, rec_id: None, ms: 0, transcribing: false, lines: Vec::new(), ..RecStatus::default() });
        assert_eq!(at_once(&rec, Recorder::is_recording), Some(true), "여는 중에도 모두 제거를 막는다");
        gate.open();
        let id = starting.join().unwrap().unwrap();
        let st = rec.status(0);
        assert_eq!((st.recording, st.rec_id), (true, Some(id)));
        rec.stop(tmp.path()).unwrap();
        assert!(!rec.is_recording());
    }

    #[test]
    fn second_start_while_opening_is_busy() {
        let tmp = tempfile::tempdir().unwrap();
        let gate = Arc::new(Gate::default());
        let rec = slow_recorder(&gate);
        let starting = start_in_thread(&rec, tmp.path());
        gate.wait_entered();
        let dir = tmp.path().to_path_buf();
        let second = at_once(&rec, move |r| r.start(&dir, "d2", None, 8, None));
        assert_eq!(second, Some(Err(ErrorCode::RecBusy)));
        let dir = tmp.path().to_path_buf();
        assert_eq!(at_once(&rec, move |r| r.stop(&dir)), Some(Err(ErrorCode::BadArgs)), "아직 녹음 중이 아니다");
        gate.open();
        let id = starting.join().unwrap().unwrap();
        assert_eq!(rec_dirs(tmp.path()), 1, "거절된 시작은 폴더를 만들지 않는다");
        assert_eq!(rec.stop(tmp.path()).unwrap().rec_id, id);
    }

    #[test]
    fn status_answers_while_stop_waits() {
        let tmp = tempfile::tempdir().unwrap();
        let gate = Arc::new(Gate::default());
        let rec = Arc::new(Recorder::new(SineSource::opener(16_000, 1)));
        let id = rec.start_transcribed(tmp.path(), "d1", None, 7, slow(&gate)).unwrap();
        std::thread::sleep(Duration::from_millis(60));
        let stopping = {
            let (rec, dir) = (rec.clone(), tmp.path().to_path_buf());
            std::thread::spawn(move || rec.stop(&dir))
        };
        gate.wait_entered();
        let st = at_once(&rec, |r| r.status(0)).expect("멈추는 동안 상태가 바로 답한다");
        assert_eq!((st.recording, st.rec_id.as_ref()), (true, Some(&id)));
        assert!(st.ms > 0 && st.lines.is_empty(), "{st:?}");
        assert_eq!(at_once(&rec, Recorder::is_recording), Some(true));
        let dir = tmp.path().to_path_buf();
        assert_eq!(at_once(&rec, move |r| r.start(&dir, "d2", None, 8, None)), Some(Err(ErrorCode::RecBusy)));
        let dir = tmp.path().to_path_buf();
        assert_eq!(at_once(&rec, move |r| r.stop(&dir)), Some(Err(ErrorCode::BadArgs)), "이미 멈추는 중");
        gate.open();
        let info = stopping.join().unwrap().unwrap();
        assert!(info.has_transcript && !rec.is_recording());
        // 멈추는 사이 전사된 줄도 이어서 받는다.
        let st = rec.status(0);
        assert_eq!((st.recording, st.ms, st.lines.len()), (false, info.ms, 1));
        assert_eq!(st.lines[0].text, "늦은 줄");
    }

    #[test]
    fn last_lines_available_after_stop() {
        let tmp = tempfile::tempdir().unwrap();
        let rec = Recorder::new(SineSource::opener(16_000, 1));
        let first = rec.start_transcribed(tmp.path(), "d1", None, 7, ready(|| FakeTranscriber::new(["마지막 줄"]))).unwrap();
        std::thread::sleep(Duration::from_millis(60));
        assert!(rec.status(0).lines.is_empty(), "5초가 안 되었으니 줄은 멈출 때 나온다");
        let info = rec.stop(tmp.path()).unwrap();
        let st = rec.status(0);
        assert_eq!((st.recording, st.rec_id.as_ref(), st.ms), (false, Some(&first), info.ms));
        assert_eq!(st.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["마지막 줄"]);
        assert!(rec.status(1).lines.is_empty(), "`since`는 멈춘 뒤에도 같다");
        assert!(!rec.is_recording());
        // 다음 녹음이 시작되면 앞 녹음의 줄은 사라진다.
        let second = rec.start(tmp.path(), "d1", None, 7, None).unwrap();
        let st = rec.status(0);
        assert_eq!((st.recording, st.rec_id), (true, Some(second)));
        assert!(st.lines.is_empty());
        rec.stop(tmp.path()).unwrap();
    }

    #[test]
    fn late_lines_come_while_transcribing() {
        let tmp = tempfile::tempdir().unwrap();
        let gate = Arc::new(Gate::default());
        let rec = Recorder::new(SineSource::opener(16_000, 1)).with_stop_wait(Duration::from_millis(20));
        let id = rec.start_transcribed(tmp.path(), "d1", None, 7, slow(&gate)).unwrap();
        std::thread::sleep(Duration::from_millis(60));
        let info = rec.stop(tmp.path()).unwrap();
        gate.wait_entered();
        // 멈춤은 돌아왔는데 줄은 아직이다: 이어서 물으라고 알린다.
        assert!(!info.has_transcript);
        let st = rec.status(0);
        assert_eq!((st.recording, st.transcribing, st.rec_id.as_ref(), st.lines.len()), (false, true, Some(&id), 0));
        assert!(rec.is_writing(&id) && rec.is_recording() && !rec.is_writing("1-0"));
        gate.open();
        let end = Instant::now() + Duration::from_secs(10);
        let st = loop {
            let st = rec.status(0);
            if !st.transcribing {
                break st;
            }
            assert!(Instant::now() < end, "전사가 끝나지 않음");
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(st.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["늦은 줄"]);
        assert!(!rec.is_writing(&id) && !rec.is_recording());
        assert!(store::has_transcript(&store::rec_dir(tmp.path(), &id).unwrap()), "끝났으면 파일도 있다");
    }

    /// 여는 도중 `Err`를 주거나 패닉하는 공급자.
    struct BadSource(bool);

    impl AudioSource for BadSource {
        fn start(&mut self, _: AudioSink) -> Result<(), ErrorCode> {
            assert!(!self.0, "시험: 장치를 여는 도중 패닉");
            Err(ErrorCode::NoMic)
        }
        fn stop(&mut self) {}
    }

    #[test]
    fn failed_open_returns_to_idle() {
        let tmp = tempfile::tempdir().unwrap();
        let tries = AtomicUsize::new(0);
        let rec = Recorder::new(Arc::new(move || match tries.fetch_add(1, Ordering::SeqCst) {
            0 | 5 => Ok(Box::new(SineSource::new(16_000, 1)) as Box<dyn AudioSource>),
            1 => Err(ErrorCode::NoMic),
            2 => Ok(Box::new(BadSource(false)) as Box<dyn AudioSource>),
            3 => Ok(Box::new(BadSource(true)) as Box<dyn AudioSource>),
            _ => panic!("시험: 공급자를 만들다 패닉"),
        }));
        let start = || rec.start(tmp.path(), "d1", None, 7, None);
        let first = start().unwrap();
        rec.stop(tmp.path()).unwrap();
        for what in ["공급자 오류", "장치 오류"] {
            assert_eq!(start(), Err(ErrorCode::NoMic), "{what}");
            assert!(!rec.is_recording(), "{what}");
            // 시작하지 못했으니 방금 녹음은 그대로 보인다.
            assert_eq!(rec.status(0).rec_id.as_ref(), Some(&first), "{what}");
            assert_eq!(rec_dirs(tmp.path()), 1, "{what}: 폴더를 남기지 않는다");
        }
        for what in ["장치 패닉", "공급자 패닉"] {
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(start)).is_err(), "{what}");
            assert!(!rec.is_recording() && !rec.status(0).recording, "{what}");
        }
        start().unwrap();
        rec.stop(tmp.path()).unwrap();
    }
}
