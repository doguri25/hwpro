//! whisper.cpp 전사기(기능 `stt-whisper`, 첫 바퀴 E2). 앱(`src-tauri`)만 이 기능을 켠다(G4).
//!
//! - 언어는 한국어로 고정(`ko`). 조각마다 **새 상태**로 전사한다(앞 조각 글에 끌려가지 않게).
//! - 그만두라고 하면(`Hear::quit`) whisper.cpp의 멈춤 콜백으로 하던 계산을 끊는다(30초 조각도 곧 돌아온다).
//! - whisper.cpp·ggml의 기록은 `install_logging_hooks`로 우리 쪽으로 돌린다. `log`·`tracing` 기능을 켜지 않았으므로
//!   어디에도 찍히지 않는다(모델 경로가 표준 오류에 나가지 않게).
//! - 낱말 목록은 실시간과 정밀 전사 모두에 첫 지시문으로 넣는다(`prompt`. 잰 값은 `docs/dev/녹음-전사-측정.md`). 말이 없는
//!   소리에서 지시문을 되뇐 줄은 `listen`이 가려낸다. 온도를 올려 다시 풀 때와 조각의 마지막 5초 안에서는 whisper.cpp가 지시문을 뺀다.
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
        self.run(pcm16k, &Hear { at_ms: 0, pass: Pass::Live, quit: &AtomicBool::new(false), words: &[] })
    }

    fn hear(&mut self, pcm16k: &[f32], how: &Hear) -> Result<Vec<Seg>, ErrorCode> {
        self.listen(pcm16k, how)
    }
}

impl WhisperTranscriber {
    /// 낱말 목록과 함께 듣는다. 말이 없는 소리에서는 whisper가 지시문을 그대로 되뇌곤 하므로, 목록의 낱말이 거의 전부인 줄이
    /// 나오면 목록 없이 한 번 더 들어 본다. 거기에 비슷한 말이 없으면 지어낸 줄이라 목록 없이 들은 것을 쓴다.
    /// (이름을 차례로 부르는 진짜 말이면 목록 없이 들어도 비슷하게 들리므로 그대로 둔다.)
    fn listen(&self, pcm16k: &[f32], how: &Hear) -> Result<Vec<Seg>, ErrorCode> {
        let heard = self.run(pcm16k, how)?;
        let odd: Vec<&Seg> = heard.iter().filter(|s| mostly_listed(&s.text, how.words)).collect();
        if odd.is_empty() {
            return Ok(heard);
        }
        let plain = self.run(pcm16k, &Hear { words: &[], ..*how })?;
        let said: String = plain.iter().map(|s| s.text.as_str()).collect();
        if odd.iter().all(|s| sounds_in(&s.text, &said)) {
            return Ok(heard);
        }
        Ok(plain)
    }

    fn run(&self, pcm16k: &[f32], how: &Hear) -> Result<Vec<Seg>, ErrorCode> {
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
        let prompt = self.prompt(how.words);
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        p.set_tokens(&prompt);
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
        if how.pass == Pass::Live {
            p.set_audio_ctx(audio_ctx(pcm16k.len()));
        }
        // whisper-rs 0.16의 `set_abort_callback_safe`는 가리키는 것의 형이 어긋나(상자를 닫힘으로 읽는다) 쓰지 않는다.
        // SAFETY: `quit`는 아래 `full`이 돌아올 때까지 빌려 있고, 콜백은 읽기만 한다.
        unsafe {
            p.set_abort_callback(Some(should_quit));
            p.set_abort_callback_user_data(std::ptr::from_ref(how.quit).cast_mut().cast());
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

    /// 낱말 목록을 첫 지시문의 토큰으로("가, 나, 다"). 한도를 넘으면 뒤에 넣은 낱말부터 담는다.
    /// (`set_initial_prompt`는 글의 사본을 풀지 않고 흘리므로 쓰지 않는다.)
    fn prompt(&self, words: &[String]) -> Vec<i32> {
        // whisper.cpp는 글 문맥의 절반까지만 지시문으로 쓰고, 한 자리는 시작 표가 쓴다.
        let max = (self.ctx.n_text_ctx() / 2 - 1).max(0) as usize;
        let mut picked: Vec<Vec<i32>> = Vec::new();
        let mut used = 0;
        for w in words.iter().rev() {
            let Ok(tokens) = self.ctx.tokenize(&format!(" {w},"), max) else { break };
            used += tokens.len();
            if used > max {
                break;
            }
            picked.push(tokens);
        }
        picked.into_iter().rev().flatten().collect()
    }
}

fn letters(s: &str) -> Vec<char> {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// 글자의 절반 넘게가 목록의 낱말인 줄.
fn mostly_listed(text: &str, words: &[String]) -> bool {
    let all: String = letters(text).into_iter().collect();
    let mut rest = all.clone();
    for w in words {
        let w: String = letters(w).into_iter().collect();
        if !w.is_empty() {
            // 낱말을 뺀 자리의 앞뒤 글자가 붙어 다른 낱말이 되지 않게 빈칸을 남긴다.
            rest = rest.replace(&w, " ");
        }
    }
    letters(&rest).len() * 2 < all.chars().count()
}

/// `text`와 비슷한 데가 `said`에 있는가: 가장 닮은 자리와 견줘 글자의 절반까지만 다르다.
fn sounds_in(text: &str, said: &str) -> bool {
    let (text, said) = (letters(text), letters(said));
    // 어디서 시작하고 끝나든 되므로 첫 줄은 모두 0이고, 끝 줄에서 가장 작은 것을 고른다.
    let mut row = vec![0; said.len() + 1];
    for (i, t) in text.iter().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, s) in said.iter().enumerate() {
            let next = (corner + usize::from(t != s)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row.into_iter().min().unwrap_or(text.len()) * 2 <= text.len()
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

    /// 재 보니 소음에서 "사바다, 리긴스, 주기율표,"처럼 지시문을 되뇌었다(`docs/dev/녹음-전사-측정.md`).
    #[test]
    fn echo_of_the_word_list_is_told_from_names_being_called() {
        let words = ["사바나", "리긴스", "주기율표", "김가온", "이나래", "늘봄 학교"].map(String::from);
        assert!(mostly_listed("사바다, 리긴스, 주기율표,", &words));
        assert!(mostly_listed("늘봄학교요.", &words));
        assert!(!mostly_listed("주기율표는 화학 시간에 배웁니다.", &words));
        assert!(!mostly_listed("다음 영상에서 만나요.", &words));
        assert!(!mostly_listed("가", &[]));
        // 소음: 목록 없이 들으면 딴 글이거나 아무 글도 없다.
        assert!(!sounds_in("사바다, 리긴스, 주기율표,", "다음 영상에서 만나요."));
        assert!(!sounds_in("사바다, 리긴스, 주기율표,", ""));
        // 출석 부르기: 이름이 조금 틀렸을 뿐 같은 말이 들린다.
        assert!(sounds_in("김가온, 이나래.", "그럼 부르겠습니다. 김가운, 이나래. 네."));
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
