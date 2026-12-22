//! whisper.cpp 전사기(기능 `stt-whisper`, 첫 바퀴 E2). 앱(`src-tauri`)만 이 기능을 켠다(G4).
//!
//! - 언어는 한국어로 고정(`ko`). 조각마다 **새 상태**로 전사한다(앞 조각 글에 끌려가지 않게).
//! - 그만두라고 하면(`Hear::quit`) whisper.cpp의 멈춤 콜백으로 하던 계산을 끊는다(30초 조각도 곧 돌아온다).
//! - whisper.cpp·ggml의 기록은 `install_logging_hooks`로 우리 쪽으로 돌린다. `log`·`tracing` 기능을 켜지 않았으므로
//!   어디에도 찍히지 않는다(모델 경로가 표준 오류에 나가지 않게).
//! - 말소리가 없는 조각은 돌리지 않고, `[BLANK_AUDIO]`·`(음악)` 같은 꼬리표 줄은 버린다.

use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use super::{Hear, Pass, Seg, Transcriber};
use crate::protocol::ErrorCode;
use crate::rec::{talk, SAMPLE_RATE};

pub struct WhisperTranscriber {
    ctx: WhisperContext,
    threads: i32,
}

impl WhisperTranscriber {
    /// 모델 파일을 읽는다. 읽지 못하면 `MODEL_MISSING`.
    pub fn load(model_path: &Path) -> Result<Self, ErrorCode> {
        whisper_rs::install_logging_hooks();
        let params = WhisperContextParameters::default();
        let ctx = WhisperContext::new_with_params(model_path, params).map_err(|_| ErrorCode::ModelMissing)?;
        // 문서 작업과 소리 스레드 몫을 남긴다.
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).clamp(1, 8) as i32;
        Ok(WhisperTranscriber { ctx, threads })
    }
}

/// whisper.cpp가 계산 사이사이에 묻는다: 그만둘까.
///
/// # Safety
/// `quit`는 전사가 도는 동안 살아 있는 `AtomicBool`을 가리킨다([`WhisperTranscriber::hear`]가 빌린 것).
unsafe extern "C" fn should_quit(quit: *mut c_void) -> bool {
    unsafe { (*quit.cast::<AtomicBool>()).load(Ordering::Relaxed) }
}

impl Transcriber for WhisperTranscriber {
    fn transcribe(&mut self, pcm16k: &[f32]) -> Result<Vec<Seg>, ErrorCode> {
        self.run(pcm16k, Pass::Live, &AtomicBool::new(false))
    }

    fn hear(&mut self, pcm16k: &[f32], how: &Hear) -> Result<Vec<Seg>, ErrorCode> {
        self.run(pcm16k, how.pass, how.quit)
    }
}

impl WhisperTranscriber {
    fn run(&self, pcm16k: &[f32], pass: Pass, quit: &AtomicBool) -> Result<Vec<Seg>, ErrorCode> {
        // 말소리가 없는 조각은 돌리지 않는다(whisper는 무음과 소음에서 "감사합니다." 같은 글을 지어내고, 시간도 아낀다).
        // 평균 크기로만 가리면 작은 목소리나 긴 쉼에 묻힌 짧은 말이 통째로 빠지므로 바닥 소음에 견줘 본다.
        if pcm16k.is_empty() || rms(pcm16k) < SILENCE_RMS {
            return Ok(Vec::new());
        }
        // 말의 앞뒤에 붙은 긴 쉼도 떼어 낸다: 조각이 몇 초의 쉼으로 시작하면 whisper가 뒤따르는 말까지 빈 글로 넘기곤 한다.
        let Some(span) = talk::span(pcm16k) else { return Ok(Vec::new()) };
        let [skipped_ms, last_ms] = [span.start, span.end].map(|n| n as u64 * 1000 / u64::from(SAMPLE_RATE));
        let pcm16k = &pcm16k[span];
        let mut state = self.ctx.create_state().map_err(|_| ErrorCode::ModelMissing)?;
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        p.set_language(Some("ko"));
        p.set_n_threads(self.threads);
        p.set_no_context(true);
        p.set_print_special(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        p.set_suppress_blank(true);
        // 인코더는 기본으로 30초 창(1500칸)을 통째로 돈다. 5초 조각이면 그 길이만큼(초당 50칸 + 여유 64칸)만 돌려
        // 이 기계(4코어)에서 조각 하나에 약 50초 걸리던 것을 줄인다(whisper.cpp의 실험 옵션 — 정확도는 사람이 확인).
        // 정밀 전사는 창을 줄이지 않는다: 줄이면 같은 문장을 두 번 적곤 했다(`docs/dev/녹음-전사-측정.md`).
        if pass == Pass::Live {
            p.set_audio_ctx(audio_ctx(pcm16k.len()));
        }
        // whisper-rs 0.16의 `set_abort_callback_safe`는 가리키는 것의 형이 어긋나(상자를 닫힘으로 읽는다) 쓰지 않는다.
        // SAFETY: `quit`는 아래 `full`이 돌아올 때까지 빌려 있고, 콜백은 읽기만 한다.
        unsafe {
            p.set_abort_callback(Some(should_quit));
            p.set_abort_callback_user_data(std::ptr::from_ref(quit).cast_mut().cast());
        }
        state.full(p, pcm16k).map_err(|_| ErrorCode::EngineGone)?;
        let mut out = Vec::new();
        for seg in state.as_iter() {
            let Ok(text) = seg.to_str_lossy() else { continue };
            let text = text.trim();
            if !text.chars().any(char::is_alphanumeric) || is_tag(text) {
                continue;
            }
            // whisper 시각은 10ms 단위이고, 들려준 소리보다 뒤를 가리키기도 한다.
            let place = |t: i64| (skipped_ms + t.max(0) as u64 * 10).min(last_ms);
            let (start_ms, end_ms) = (place(seg.start_timestamp()), place(seg.end_timestamp()));
            out.push(Seg { start_ms, end_ms: end_ms.max(start_ms), text: text.to_string() })
        }
        Ok(out)
    }
}

/// 이보다 조용한 조각(제곱평균제곱근, -1..1 기준 약 -80dBFS)은 마이크가 꺼진 것으로 본다.
const SILENCE_RMS: f32 = 0.0001;

fn rms(pcm: &[f32]) -> f32 {
    (pcm.iter().map(|x| x * x).sum::<f32>() / pcm.len() as f32).sqrt()
}

/// 표본 수에 맞춘 인코더 창 크기(최대 1500 = 30초).
fn audio_ctx(samples: usize) -> i32 {
    let secs_x50 = samples.div_ceil(320); // 16kHz에서 20ms마다 한 칸
    (secs_x50 + 64).min(1500) as i32
}

/// `[BLANK_AUDIO]`·`(박수)`·`*음악*` 같은 꼬리표만 있는 줄.
fn is_tag(t: &str) -> bool {
    let wrapped = |o: char, c: char| t.starts_with(o) && t.ends_with(c) && t.len() >= 2;
    wrapped('[', ']') || wrapped('(', ')') || wrapped('*', '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_dropped() {
        assert!(is_tag("[BLANK_AUDIO]"));
        assert!(is_tag("(음악)"));
        assert!(!is_tag("회의를 시작합니다."));
    }

    #[test]
    fn audio_ctx_follows_length() {
        assert_eq!(audio_ctx(80_000), 250 + 64);
        assert_eq!(audio_ctx(16_000 * 60), 1500);
    }

    #[test]
    fn silence_is_quiet() {
        assert!(rms(&[0.0; 100]) < SILENCE_RMS);
        assert!(rms(&[0.3; 100]) > SILENCE_RMS);
    }
}
