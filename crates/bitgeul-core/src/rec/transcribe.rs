//! 전사 스레드(녹음마다 하나, `rec_transcribe`마다 하나).
//!
//! 차례: 전사기를 기다린다([`Voice`]) → 녹음을 따라가며 받아 적는다([`follow`]) → 멈춘 뒤 처음부터 다시 듣고 줄을
//! 바꿔 놓는다([`refine`], 정밀 전사).
//!
//! - **소리는 쓰고 있는 파일에서 읽는다.** 쓰기 스레드는 어디까지 내려 썼는지만 [`Tape`]로 알린다. 그래서 모델이 한 시간
//!   늦게 와도 메모리에 쌓이는 것이 없고, 처음 소리부터 이어 받아 적는다.
//! - **정밀 전사는 이미 들은 글을 잃지 않는다.** 인식기는 긴 조각에서 말이 있는 자리를 글 없이 넘길 때가 있다. 그런 자리는
//!   앞 줄로 메우고, 앞 줄도 없으면 짧은 조각으로 다시 듣는다([`fill`]).
//! - 따라가는 동안의 판단은 [`live`](super::live), 말하는 구간 찾기는 [`talk`](super::talk), 결과를 견주고 줄로 묶는 일은
//!   [`words`](super::words)가 한다.
//! - 멈춘 뒤 정밀 전사를 하기 앞서 실시간 줄을 `transcript.json`에 써 둔다. 도중에 앱이 꺼지거나 실패·패닉해도 그 줄은 남는다.
//! - **그만두기 셋**: `quit`(새 녹음 — 정밀 전사만 그만두고 하던 실시간 조각은 마쳐 남긴다), `halt`(앱 끄기 — 하던 조각도 끊고
//!   지금까지의 줄을 남긴다), `seal`(모두 제거 — 그 뒤로는 아무것도 쓰지 않는다. 쓰기는 `sealed` 잠금 안에서만 하므로 `seal`이
//!   돌아온 뒤에는 늦게 끝나도 파일이 되살아나지 않는다).
//! - 소리·글·경로를 기록으로 남기지 않는다.

use std::ops::Range;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::audio::Pcm;
use super::cut::quiet_cut;
use super::live::{Booth, Live};
use super::words::Word;
use super::{frames_to_ms, store, talk, words, RecId, RecLine, Transcript, CHUNK_SAMPLES, SAMPLE_RATE};
use crate::protocol::ErrorCode;
use crate::stt::{Hear, Pass, Seg, Transcriber, TranscriberLoad, Voice};

/// 전사기를 얻을 수 있는지 묻는 일. 기다리는 동안 되풀이해 부른다(가벼워야 한다).
pub type VoiceAsk = Box<dyn Fn() -> Voice + Send>;

/// 한 번에 인식하는 가장 긴 조각(30초 — whisper의 창)과, 끊을 자리를 찾기 시작하는 곳.
pub(super) const PIECE_MAX: usize = SAMPLE_RATE as usize * 30;
pub(super) const PIECE_MIN: usize = SAMPLE_RATE as usize * 15;
/// 정밀 전사가 이만큼 넘게 글 없이 넘긴 자리에 말소리가 있으면 메운다(2초).
const GAP: usize = SAMPLE_RATE as usize * 2;
/// 이만큼(표본) 넘게 밀리면 따라잡는 중이라고 알린다. 멈춘 때 이만큼 밀려 있으면 남은 것은 정밀 전사에 맡긴다.
const BEHIND: u64 = SAMPLE_RATE as u64 * 10;
/// 모델·새 소리·그만두기를 살피는 간격.
const LOOK_EVERY: Duration = Duration::from_millis(200);
/// 새 소리가 이만큼 쌓이면 바로 살핀다(0.2초).
const LOOK_FRAMES: u64 = SAMPLE_RATE as u64 / 5;
/// 앞 녹음의 전사가 모델을 내려놓기를 기다리는 한도(모델 둘을 함께 올리지 않으려고).
const OTHERS_WAIT: Duration = Duration::from_secs(10);

/// 전사가 어디까지 왔나(`rec_status`의 `stage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    /// 전사기가 없다(모델이 없고 받는 중도 아니다).
    #[default]
    Off,
    /// 모델을 받는 중이라 기다린다.
    Waiting,
    /// 따라가며 받아 적는다.
    Live,
    /// 밀린 소리를 따라잡는다.
    Catchup,
    /// 멈춘 뒤 처음부터 다시 듣고 바로잡는다.
    Refine,
    Done,
    /// 전사기가 망가졌다. 그때까지의 줄은 남아 있다.
    Failed,
}

/// 아직 확정되지 않은 글.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tail {
    pub start_ms: u64,
    pub text: String,
}

/// 글 내용은 `Debug`에 싣지 않는다(길이만).
impl std::fmt::Debug for Tail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tail").field("start_ms", &self.start_ms).field("chars", &self.text.chars().count()).finish()
    }
}

// ---- 소리 파일이 자란 만큼 ----

/// 소리 파일에 내려 쓴 표본 수와 닫혔는가. 쓰기 스레드가 올리고 전사 스레드가 기다린다.
#[derive(Default)]
pub(super) struct Tape {
    at: Mutex<(u64, bool)>,
    grown: Condvar,
}

impl Tape {
    /// 이미 다 쓴 소리(저장된 녹음).
    pub fn finished(frames: u64) -> Self {
        Tape { at: Mutex::new((frames, true)), grown: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, (u64, bool)> {
        self.at.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn grow(&self, frames: u64) {
        self.lock().0 = frames;
        self.grown.notify_all();
    }

    pub fn close(&self) {
        self.lock().1 = true;
        self.grown.notify_all();
    }

    fn frames(&self) -> u64 {
        self.lock().0
    }

    /// `want` 표본까지 쌓이거나, 닫히거나, `limit`이 지날 때까지 기다린 뒤의 (표본 수, 닫힘).
    fn wait(&self, want: u64, limit: Duration) -> (u64, bool) {
        *self.grown.wait_timeout_while(self.lock(), limit, |a| !a.1 && a.0 < want).unwrap_or_else(|e| e.into_inner()).0
    }
}

/// 떨어질 때 닫는다(쓰기 스레드가 쥔다).
pub(super) struct CloseOnDrop(pub Arc<Tape>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close();
    }
}

// ---- 보이는 상태 ----

#[derive(Default)]
pub(super) struct Text {
    pub lines: Vec<RecLine>,
    pub rev: u32,
    pub tail: Option<Tail>,
    pub stage: Stage,
    /// 글로 바꾼 소리의 끝(ms).
    pub upto_ms: u64,
    /// 실시간 줄을 다 내고 파일에 남겼다(남은 일은 정밀 전사뿐이다).
    settled: bool,
}

/// 전사 한 건: `rec_status`가 읽는 글과 그만두기 표.
#[derive(Default)]
pub(super) struct Track {
    text: Mutex<Text>,
    /// 정밀 전사를 그만둔다. 실시간 줄은 하던 조각까지 마치고 남긴다.
    quit: AtomicBool,
    /// 하던 조각도 끊는다.
    halt: AtomicBool,
    sealed: Mutex<bool>,
}

impl Track {
    /// 저장된 녹음을 다시 듣기 시작할 때: 있던 줄을 보이다가 끝나면 바꿔 놓는다.
    pub fn stored(lines: Vec<RecLine>, rev: u32) -> Self {
        let text = Text { lines, rev, stage: Stage::Refine, ..Text::default() };
        Track { text: Mutex::new(text), ..Track::default() }
    }

    pub fn text(&self) -> MutexGuard<'_, Text> {
        self.text.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_stage(&self, stage: Stage) {
        self.text().stage = stage;
    }

    /// 처음 물은 답으로 단계를 정한다.
    pub fn greet(&self, voice: &Voice, follow: bool) {
        self.set_stage(match voice {
            Voice::Ready(_) if follow => Stage::Live,
            Voice::Ready(_) => Stage::Refine,
            Voice::Waiting => Stage::Waiting,
            Voice::Off => Stage::Off,
        });
    }

    /// 멈춘 녹음을 `rec_stop`이 얼마나 더 기다릴까: 실시간 줄을 다 냈거나 모델이 없으면 짧은 틈, 모델을 기다리는 중이면
    /// 기다리지 않는다. 아직 실시간 조각을 듣고 있으면 `None`.
    pub fn rest(&self) -> Option<Duration> {
        let t = self.text();
        match t.stage {
            Stage::Waiting => Some(Duration::ZERO),
            Stage::Off => Some(super::REFINE_GRACE),
            _ => t.settled.then_some(super::REFINE_GRACE),
        }
    }

    /// 정밀 전사를 그만두게 한다(기다리지 않는다). 실시간 줄은 남는다.
    pub fn quit(&self) {
        self.quit.store(true, Ordering::SeqCst);
    }

    fn quitting(&self) -> bool {
        self.quit.load(Ordering::SeqCst)
    }

    /// 하던 조각까지 끊고 그만두게 한다. 지금까지의 줄은 남는다.
    pub fn halt(&self) {
        self.quit();
        self.halt.store(true, Ordering::SeqCst);
    }

    /// 그만두게 하고, 이 뒤로는 아무것도 쓰지 못하게 한다(쓰고 있던 것이 있으면 그것만 기다린다).
    pub fn seal(&self) {
        self.halt();
        *self.sealed.lock().unwrap_or_else(|e| e.into_inner()) = true;
    }
}

// ---- 도는 전사들 ----

type Running = Vec<(RecId, Arc<Track>)>;

/// 살아 있는 전사 스레드들(기다림·정밀 전사 포함).
#[derive(Clone, Default)]
pub(super) struct Jobs(Arc<Mutex<Running>>);

impl Jobs {
    fn all(&self) -> MutexGuard<'_, Running> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn has(&self, rec_id: &str) -> bool {
        self.all().iter().any(|(id, _)| id == rec_id)
    }

    pub fn is_empty(&self) -> bool {
        self.all().is_empty()
    }

    /// 정밀 전사를 모두 그만두게 한다(새 녹음).
    pub fn quit_all(&self) {
        self.all().iter().for_each(|(_, t)| t.quit());
    }

    /// 하던 조각까지 모두 끊는다(앱 끄기).
    pub fn halt_all(&self) {
        self.all().iter().for_each(|(_, t)| t.halt());
    }

    /// 모두 그만두게 하고 더 쓰지 못하게 한다(모두 제거).
    pub fn seal_all(&self) {
        let tracks: Vec<_> = self.all().iter().map(|(_, t)| t.clone()).collect();
        tracks.iter().for_each(|t| t.seal());
    }

    /// `but`(없으면 아무도) 말고 다 끝나기를 `limit`까지 기다린다.
    pub fn wait_idle(&self, but: Option<&str>, limit: Duration) {
        let end = Instant::now() + limit;
        while self.all().iter().any(|(id, _)| Some(id.as_str()) != but) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// 전사 하나를 올린다. 표를 쥔 스레드가 끝나면(패닉으로 끝나도) 내린다.
    pub fn enter(&self, rec_id: &RecId, track: &Arc<Track>) -> Pending {
        self.all().push((rec_id.clone(), track.clone()));
        Pending(self.clone(), rec_id.clone())
    }
}

pub(super) struct Pending(Jobs, RecId);

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.all().retain(|(id, _)| *id != self.1);
    }
}

// ---- 전사 스레드 ----

pub(super) struct Job {
    pub ask: VoiceAsk,
    pub tape: Arc<Tape>,
    pub track: Arc<Track>,
    pub dir: PathBuf,
    /// 녹음을 따라가며 받아 적는가. 거짓이면(저장된 녹음) 곧바로 정밀 전사.
    pub follow: bool,
    /// 낱말 목록([`super::vocab`]). 전사를 시작할 때 읽어 둔 것.
    pub words: Vec<String>,
}

/// 전사 스레드 하나의 처음부터 끝까지. `first`는 띄우며 물은 답, `pending`은 끝날 때 떨어진다.
pub(super) fn run(job: &Job, first: Voice, pending: Pending) {
    let Some(load) = wait_voice(job, first) else {
        job.track.set_stage(Stage::Off);
        return;
    };
    if job.follow {
        job.track.set_stage(if job.tape.frames() > BEHIND { Stage::Catchup } else { Stage::Live });
    }
    pending.0.wait_idle(Some(&pending.1), OTHERS_WAIT);
    let done = catch_unwind(AssertUnwindSafe(|| work(job, load)));
    job.track.set_stage(if matches!(done, Ok(Ok(()))) { Stage::Done } else { Stage::Failed });
}

/// 전사기를 얻을 수 있을 때까지 기다린다. 그만두었거나, 녹음이 끝났는데 모델을 받는 중도 아니면 `None`.
fn wait_voice(job: &Job, first: Voice) -> Option<TranscriberLoad> {
    let mut voice = first;
    let mut asked_after_close = false;
    loop {
        match voice {
            Voice::Ready(load) => return Some(load),
            Voice::Waiting => job.track.set_stage(Stage::Waiting),
            Voice::Off if asked_after_close => return None,
            Voice::Off => job.track.set_stage(Stage::Off),
        }
        let (_, closed) = job.tape.wait(u64::MAX, LOOK_EVERY);
        if asked_after_close {
            // 닫힌 뒤에는 위의 기다림이 바로 돌아온다.
            std::thread::sleep(LOOK_EVERY);
        }
        if job.track.quitting() {
            return None;
        }
        voice = (job.ask)();
        asked_after_close = closed;
    }
}

fn work(job: &Job, load: TranscriberLoad) -> Result<(), ErrorCode> {
    let track = &job.track;
    let mut t = load()?;
    if job.follow {
        let heard = catch_unwind(AssertUnwindSafe(|| follow(job, &mut *t)));
        // 망가졌거나 그만두었어도 지금까지의 글은 남긴다(확정 전 글도 줄로). 말이 없던 녹음에도 쓴다(줄이 빈 파일).
        let lines = {
            let mut text = track.text();
            if let Some(tail) = text.tail.take() {
                let end_ms = text.upto_ms.max(tail.start_ms);
                text.lines.push(RecLine { start_ms: tail.start_ms, end_ms, text: tail.text });
            }
            text.lines.clone()
        };
        save(job, &lines);
        track.text().settled = true;
        heard.unwrap_or(Err(ErrorCode::EngineGone))?;
    }
    if track.quitting() {
        return Ok(());
    }
    refine(job, &mut *t)
}

/// 녹음을 따라가며 받아 적는다(무엇을 들을지는 [`Live`]가 정한다). 닫히면 남은 소리까지 하고 돌아온다 — 많이 밀렸거나 느린
/// 컴퓨터면 남은 것은 정밀 전사에 맡긴다.
fn follow(job: &Job, t: &mut dyn Transcriber) -> Result<(), ErrorCode> {
    let mut live = Live::new();
    let mut booth = FileBooth { job, t, pcm: None };
    loop {
        let (end, closed) = job.tape.wait(live.at() + LOOK_FRAMES, LOOK_EVERY);
        let lag = end - live.at();
        if job.track.quitting() || (closed && (lag > BEHIND || live.slow())) {
            return Ok(());
        }
        job.track.set_stage(if lag > BEHIND { Stage::Catchup } else { Stage::Live });
        if !live.advance(end, closed, &mut booth, &job.track)? && closed {
            return Ok(());
        }
    }
}

/// 녹음 파일에서 읽어 전사기로 듣는다.
struct FileBooth<'a> {
    job: &'a Job,
    t: &'a mut dyn Transcriber,
    pcm: Option<Pcm>,
}

impl Booth for FileBooth<'_> {
    fn read(&mut self, at: u64, frames: usize, out: &mut Vec<f32>) -> Result<(), ErrorCode> {
        if frames == 0 {
            // 아직 한 번도 내려 쓰지 않은 파일은 머리도 없다: 열지 않는다.
            out.clear();
            return Ok(());
        }
        let pcm = match &mut self.pcm {
            Some(p) => p,
            None => self.pcm.insert(Pcm::open(&self.job.dir)?.0),
        };
        pcm.read(at, frames, out)
    }

    fn hear(&mut self, at: u64, pcm: &[f32]) -> (Option<Vec<Seg>>, Duration) {
        let begun = Instant::now();
        let segs = hear(self.job, self.t, at, pcm, Pass::Live).ok();
        (segs, begun.elapsed())
    }
}

/// 정밀 전사: 처음부터 쉬는 곳에서 끊은 긴 조각으로 다시 인식하고, 다 되면 줄을 통째로 바꿔 놓는다.
pub(super) fn refine(job: &Job, t: &mut dyn Transcriber) -> Result<(), ErrorCode> {
    let track = &job.track;
    let before = {
        let mut text = track.text();
        text.stage = Stage::Refine;
        text.upto_ms = 0;
        text.lines.clone()
    };
    let total = job.tape.frames();
    let mut said = Vec::new();
    let mut pos = 0u64;
    if total > 0 {
        let mut audio = Pcm::open(&job.dir)?.0;
        let mut buf = Vec::new();
        while pos < total {
            audio.read(pos, (total - pos).min(PIECE_MAX as u64) as usize, &mut buf)?;
            if pos + (buf.len() as u64) < total {
                buf.truncate(quiet_cut(&buf, PIECE_MIN));
            }
            let heard = hear(job, t, pos, &buf, Pass::Refine);
            if track.quitting() {
                return Ok(());
            }
            let end = pos + buf.len() as u64;
            let piece = words::words(&heard?, frames_to_ms(pos), frames_to_ms(end));
            let piece = fill(job, t, &before, piece, pos, &buf)?;
            if track.quitting() {
                return Ok(());
            }
            said.extend(piece);
            pos = end;
            track.text().upto_ms = frames_to_ms(pos);
        }
    }
    // 조각에 걸친 문장도 한 줄이 되게 낱말을 다 모은 뒤 묶는다.
    let lines = words::lines(&said);
    // 파일을 먼저 바꾼다: 화면이 새 줄을 보는 때에는 요약이 읽을 파일도 새것이다. 못 쓰면 앞 줄을 그대로 둔다.
    if !save(job, &lines) {
        return if track.quitting() { Ok(()) } else { Err(ErrorCode::WriteFailed) };
    }
    let mut text = track.text();
    text.lines = lines;
    text.rev += 1;
    Ok(())
}

/// 정밀 전사가 글 없이 넘긴 말을 메운다: 그 자리에 앞 줄(`before`)이 있으면 그 줄로, 없으면 짧은 조각으로 다시 들어서.
/// `at`은 조각(`pcm`)의 처음.
fn fill(job: &Job, t: &mut dyn Transcriber, before: &[RecLine], piece: Vec<Word>, at: u64, pcm: &[f32]) -> Result<Vec<Word>, ErrorCode> {
    let gaps = gaps(&piece, at, pcm.len());
    let mut out = Vec::new();
    let mut rest = piece.into_iter();
    let mut taken = 0;
    for (index, gap) in gaps {
        out.extend(rest.by_ref().take(index - taken));
        taken = index;
        if !talk::any(&pcm[gap.clone()]) {
            continue;
        }
        let ms = frames_to_ms(at + gap.start as u64)..frames_to_ms(at + gap.end as u64);
        let had = out.len();
        for l in before.iter().filter(|l| ms.contains(&((l.start_ms + l.end_ms) / 2))) {
            // 앞 줄은 그대로 한 줄로 남긴다.
            words::end_line(&mut out);
            let (from, to) = (l.start_ms.max(ms.start), l.end_ms.min(ms.end));
            out.extend(words::words(&[Seg { start_ms: 0, end_ms: to - from, text: l.text.clone() }], from, to));
        }
        if out.len() > had {
            words::end_line(&mut out);
            continue;
        }
        let mut from = at + gap.start as u64;
        for part in pcm[gap].chunks(CHUNK_SAMPLES) {
            let heard = hear(job, t, from, part, Pass::Refine);
            if job.track.quitting() {
                return Ok(out);
            }
            let to = from + part.len() as u64;
            out.extend(words::words(&heard?, frames_to_ms(from), frames_to_ms(to)));
            from = to;
        }
    }
    out.extend(rest);
    Ok(out)
}

/// 조각에서 글이 없는 자리(`GAP`부터)와 그 앞에 있는 낱말의 수. 낱말은 시각 차례다.
fn gaps(piece: &[Word], at: u64, frames: usize) -> Vec<(usize, Range<usize>)> {
    let place = |ms: u64| ((ms * u64::from(SAMPLE_RATE) / 1000).saturating_sub(at) as usize).min(frames);
    let mut out = Vec::new();
    let mut from = 0;
    for (i, (start, end)) in piece.iter().map(|w| (place(w.start_ms), place(w.end_ms))).chain([(frames, frames)]).enumerate() {
        if start >= from + GAP {
            out.push((i, from..start));
        }
        from = from.max(end);
    }
    out
}

fn hear(job: &Job, t: &mut dyn Transcriber, pos: u64, pcm: &[f32], pass: Pass) -> Result<Vec<Seg>, ErrorCode> {
    let quit = match pass {
        Pass::Live => &job.track.halt,
        Pass::Refine => &job.track.quit,
    };
    t.hear(pcm, &Hear { at_ms: frames_to_ms(pos), pass, quit, words: &job.words })
}

/// `transcript.json`을 원자적으로 바꿔 쓴다. 썼으면 true(막혔거나 못 쓰면 false).
fn save(job: &Job, lines: &[RecLine]) -> bool {
    let sealed = job.track.sealed.lock().unwrap_or_else(|e| e.into_inner());
    let transcript = Transcript { version: 1, lines: lines.to_vec() };
    !*sealed
        && serde_json::to_vec_pretty(&transcript)
            .is_ok_and(|bytes| store::write_private(&job.dir.join(store::TRANSCRIPT_FILE), &bytes).is_ok())
}
