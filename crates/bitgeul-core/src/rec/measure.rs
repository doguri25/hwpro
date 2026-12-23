//! 진짜 모델로 글자 오류율을 잰다(사람이 돌린다 — 늘 `#[ignore]`). 결과와 표본은 `docs/dev/녹음-전사-측정.md`.
//!
//! `BITGEUL_WHISPER_MODEL=<모델> BITGEUL_WHISPER_WAV=<16kHz 한 채널 16비트 WAV> BITGEUL_WHISPER_REF=<맞는 글>
//! cargo test -p bitgeul-core --all-features --lib -- --ignored error_rates --nocapture`
//! `BITGEUL_WHISPER_ONLY=chunk,live,refine` 가운데 몇만 고를 수 있다. `BITGEUL_WHISPER_WORDS=<한 줄에 한 낱말인 파일>`을 주면
//! 그 낱말 목록을 지시문으로 주고(5초 토막은 빼고), 맞는 글에 나온 만큼 받아 적었는지도 센다.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::live::{Booth, Live};
use super::transcribe::{refine, Job, Tape, Track};
use super::{store, RecLine, CHUNK_SAMPLES, SAMPLE_RATE};
use crate::protocol::ErrorCode;
use crate::stt::whisper::WhisperTranscriber;
use crate::stt::{Hear, Pass, Seg, Transcriber, Voice};

/// 글자 오류율(%): 띄어쓰기·문장부호를 뺀 글자끼리의 편집 거리 ÷ 맞는 글의 글자 수.
fn error_rate(want: &str, got: &str) -> f64 {
    let letters = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<Vec<char>>();
    let (want, got) = (letters(want), letters(got));
    let mut row: Vec<usize> = (0..=got.len()).collect();
    for (i, w) in want.iter().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, g) in got.iter().enumerate() {
            let next = (corner + usize::from(w != g)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[got.len()] as f64 * 100.0 / want.len() as f64
}

#[test]
fn error_rate_counts_letters() {
    assert_eq!(error_rate("가나 다라.", "가나다라"), 0.0);
    assert_eq!(error_rate("가나다라", "가다라마"), 50.0);
    assert_eq!(error_rate("가나", ""), 100.0);
}

/// 인식 한 번이 이만큼 걸린다고 치고(그래픽 장치가 있는 컴퓨터를 넉넉히 어림) 실시간을 흉내 낸다. 이 기계의 CPU로는
/// 실시간이 되지 않아 진짜 시계로는 되풀이를 잴 수 없다.
const PRETEND: Duration = Duration::from_millis(1_600);

struct Pretend<'a> {
    pcm: &'a [f32],
    t: &'a mut WhisperTranscriber,
    words: &'a [String],
    /// 방금 인식했다(시계를 그만큼 돌린다).
    heard: bool,
    times: usize,
}

impl Booth for Pretend<'_> {
    fn read(&mut self, at: u64, frames: usize, out: &mut Vec<f32>) -> Result<(), ErrorCode> {
        out.clear();
        out.extend_from_slice(&self.pcm[at as usize..(at as usize + frames).min(self.pcm.len())]);
        Ok(())
    }
    fn hear(&mut self, at: u64, pcm: &[f32]) -> (Option<Vec<Seg>>, Duration) {
        (self.heard, self.times) = (true, self.times + 1);
        // 오래 걸리므로 어디까지 왔는지 보인다.
        eprintln!("{}: {}~{}ms", self.times, super::frames_to_ms(at), super::frames_to_ms(at + pcm.len() as u64));
        let how = Hear { at_ms: super::frames_to_ms(at), pass: Pass::Live, quit: &AtomicBool::new(false), words: self.words };
        (self.t.hear(pcm, &how).ok(), PRETEND)
    }
}

#[test]
#[ignore = "음성 모델, 긴 WAV, 그 맞는 글이 있어야 한다"]
fn error_rates() {
    let var = |name: &str| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("{name}")));
    let (model, wav) = (var("BITGEUL_WHISPER_MODEL"), var("BITGEUL_WHISPER_WAV"));
    let want = std::fs::read_to_string(var("BITGEUL_WHISPER_REF")).unwrap();
    let only = std::env::var("BITGEUL_WHISPER_ONLY").unwrap_or_else(|_| "chunk,live,refine".into());
    let words: Vec<String> = std::env::var_os("BITGEUL_WHISPER_WORDS")
        .map(|p| std::fs::read_to_string(p).unwrap().lines().map(str::to_string).collect())
        .unwrap_or_default();
    let mut r = hound::WavReader::open(&wav).unwrap();
    let pcm: Vec<f32> = r.samples::<i16>().map(|s| f32::from(s.unwrap()) / 32768.0).collect();
    let secs = pcm.len() as f64 / f64::from(SAMPLE_RATE);
    let mut t = WhisperTranscriber::load(&model).unwrap();
    let tell = |name: &str, lines: &[String], begun: Instant| {
        let text = lines.join("\n");
        let took = begun.elapsed().as_secs_f64() / secs;
        println!("== {name}: 글자 오류율 {:.1}%, 줄 {}, 소리 길이의 {took:.2}배\n{text}", error_rate(&want, &text), lines.len());
        // 띄어쓰기를 빼고 센다(맞는 글에 나온 번수까지만).
        let bare = |s: &str| s.split_whitespace().collect::<String>();
        for w in &words {
            let (w, had) = (bare(w), bare(&text));
            let due = bare(&want).matches(&w).count();
            println!("낱말 {w}: 맞는 글 {due}번, 받아 적은 글 {}번", had.matches(&w).count());
        }
    };
    let texts = |lines: &[RecLine]| lines.iter().map(|l| format!("{:>6} {}", l.start_ms, l.text)).collect::<Vec<_>>();
    let plain = |lines: &[RecLine]| lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>();

    if only.contains("chunk") {
        let begun = Instant::now();
        let lines: Vec<String> = pcm.chunks(CHUNK_SAMPLES).flat_map(|c| t.transcribe(c).unwrap()).map(|s| s.text).collect();
        tell("5초 토막", &lines, begun);
    }
    if only.contains("live") {
        let begun = Instant::now();
        let (mut live, track) = (Live::new(), Track::default());
        let mut booth = Pretend { pcm: &pcm, t: &mut t, words: &words, heard: false, times: 0 };
        let mut end = 0u64;
        loop {
            let step = if std::mem::take(&mut booth.heard) { PRETEND } else { Duration::from_millis(200) };
            end = (end + step.as_millis() as u64 * u64::from(SAMPLE_RATE) / 1000).min(pcm.len() as u64);
            let closed = end == pcm.len() as u64;
            if !live.advance(end, closed, &mut booth, &track).unwrap() && closed {
                break;
            }
        }
        println!("(실시간 인식 {}번)", booth.times);
        let lines = track.text().lines.clone();
        tell("실시간 확정 글", &plain(&lines), begun);
        println!("{}", texts(&lines).join("\n"));
    }
    if only.contains("refine") {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::copy(&wav, tmp.path().join(store::AUDIO_FILE)).unwrap();
        let job = Job {
            ask: Box::new(|| Voice::Off),
            tape: Arc::new(Tape::finished(pcm.len() as u64)),
            track: Arc::new(Track::default()),
            dir: tmp.path().into(),
            follow: false,
            words: words.clone(),
        };
        let begun = Instant::now();
        refine(&job, &mut t).unwrap();
        let lines = job.track.text().lines.clone();
        tell("정밀 전사", &plain(&lines), begun);
        println!("{}", texts(&lines).join("\n"));
    }
}
