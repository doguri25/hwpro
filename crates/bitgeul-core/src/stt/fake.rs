//! 가짜 전사기(첫 바퀴 E2). 정해 둔 글을 조각마다 한 줄씩 돌려준다(글이 다 떨어지면 처음부터).
//! 늘 컴파일된다 — 시험과 개발 서버(E3의 녹음 화면)가 쓴다.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{model, Hear, Pass, Seg, Transcriber, TranscriberFactory};
use crate::protocol::ErrorCode;
use crate::rec::SAMPLE_RATE;

/// 전사 스레드가 부를 때 한 줄이 덮는 길이(ms).
const LINE_MS: u64 = 5_000;

/// 개발 서버가 쓸 만한 정해 둔 글.
pub const SAMPLE_LINES: &[&str] = &[
    "회의를 시작하겠습니다.",
    "지난주 진행 상황부터 보겠습니다.",
    "다음 주 금요일까지 초안을 정리하기로 했습니다.",
    "일정은 다시 확인해서 알려 드리겠습니다.",
];

/// [`Transcriber::transcribe`]는 조각마다 한 줄(줄의 시각은 조각 전체).
/// [`Transcriber::hear`]는 녹음 시각을 5초 칸으로 나눠, 조각 안에서 시작하는 칸마다 한 줄이다. 그래서 어떻게 끊어 듣든
/// (따라가며 듣든 멈춘 뒤 다시 듣든) 같은 녹음에서는 같은 글이 나온다. 다만 따라가며 들을 때 아직 다 차지 않은 마지막 칸은
/// 지난 시간만큼의 낱말만 말한다(말하는 동안 글이 자란다).
#[derive(Debug, Clone)]
pub struct FakeTranscriber {
    lines: Vec<String>,
    next: usize,
    refine_takes: Duration,
}

/// 가짜 전사기 공장의 손잡이(개발 서버). 기본값이면 늘 준비돼 있고 정밀 전사가 곧바로 끝난다.
#[derive(Debug, Clone, Default)]
pub struct FakeFactory {
    pub lines: Vec<String>,
    /// 있으면 이 이름의 음성 모델 파일이 놓일 때까지 준비되지 않은 것으로 본다(늦게 오는 모델).
    pub model_file: Option<&'static str>,
    /// 정밀 전사가 조각마다 걸리는 시간. 0이 아니면 실시간 글은 첫 낱말의 끝 글자가 빠진 거친 글이다(바뀌는 것이 보이게).
    pub refine_takes: Duration,
}

impl FakeTranscriber {
    pub fn new<S: Into<String>>(lines: impl IntoIterator<Item = S>) -> Self {
        FakeTranscriber { lines: lines.into_iter().map(Into::into).collect(), next: 0, refine_takes: Duration::ZERO }
    }

    /// [`SAMPLE_LINES`]를 쓰는 가짜.
    pub fn sample() -> Self {
        FakeTranscriber::new(SAMPLE_LINES.iter().copied())
    }

    /// 녹음마다 이 글로 새 가짜를 만드는 공장(`Stt::with_factory`에 넣는다). 늘 준비돼 있다(모델 파일을 보지 않는다).
    pub fn factory<S: Into<String>>(lines: impl IntoIterator<Item = S>) -> Arc<dyn TranscriberFactory> {
        Arc::new(FakeFactory { lines: lines.into_iter().map(Into::into).collect(), ..FakeFactory::default() })
    }
}

impl Transcriber for FakeTranscriber {
    fn transcribe(&mut self, pcm16k: &[f32]) -> Result<Vec<Seg>, ErrorCode> {
        if self.lines.is_empty() || pcm16k.is_empty() {
            return Ok(Vec::new());
        }
        let text = self.lines[self.next % self.lines.len()].clone();
        self.next += 1;
        let end_ms = pcm16k.len() as u64 * 1000 / SAMPLE_RATE as u64;
        Ok(vec![Seg { start_ms: 0, end_ms, text }])
    }

    fn hear(&mut self, pcm16k: &[f32], how: &Hear) -> Result<Vec<Seg>, ErrorCode> {
        let end = how.at_ms + pcm16k.len() as u64 * 1000 / SAMPLE_RATE as u64;
        if self.lines.is_empty() {
            return Ok(Vec::new());
        }
        if how.pass == Pass::Refine {
            let until = Instant::now() + self.refine_takes;
            while !how.quit.load(Ordering::Relaxed) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let live = how.pass == Pass::Live;
        let rough = live && !self.refine_takes.is_zero();
        Ok((how.at_ms.div_ceil(LINE_MS)..end.div_ceil(LINE_MS))
            .map(|n| {
                let (from, to) = (n * LINE_MS, ((n + 1) * LINE_MS).min(end));
                let mut words: Vec<&str> = self.lines[n as usize % self.lines.len()].split(' ').collect();
                if live {
                    words.truncate((words.len() as u64 * (to - from)).div_ceil(LINE_MS) as usize);
                }
                if rough && words[0].chars().count() > 1 {
                    words[0] = &words[0][..words[0].char_indices().next_back().map_or(0, |(i, _)| i)];
                }
                Seg { start_ms: from - how.at_ms, end_ms: to - how.at_ms, text: words.join(" ") }
            })
            .collect())
    }
}

impl TranscriberFactory for FakeFactory {
    fn ready(&self, data_dir: &Path) -> bool {
        self.model_file.is_none_or(|f| model::is_regular_file(&data_dir.join(model::DIR_NAME).join(f)))
    }
    fn open(&self, _: &Path) -> Result<Box<dyn Transcriber>, ErrorCode> {
        Ok(Box::new(FakeTranscriber { refine_takes: self.refine_takes, ..FakeTranscriber::new(self.lines.clone()) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_per_chunk_cycles() {
        let mut t = FakeTranscriber::new(["가", "나"]);
        let pcm = vec![0.0f32; 16_000];
        let a = t.transcribe(&pcm).unwrap();
        assert_eq!(a, vec![Seg { start_ms: 0, end_ms: 1000, text: "가".into() }]);
        assert_eq!(t.transcribe(&pcm).unwrap()[0].text, "나");
        assert_eq!(t.transcribe(&pcm).unwrap()[0].text, "가");
        assert!(t.transcribe(&[]).unwrap().is_empty());
    }

    #[test]
    fn hearing_gives_the_same_lines_however_it_is_cut() {
        let quit = std::sync::atomic::AtomicBool::new(false);
        let hear = |cuts: &[u64]| -> Vec<(u64, String)> {
            let mut t = FakeTranscriber::new(["가", "나", "다"]);
            cuts.windows(2)
                .flat_map(|w| {
                    let pcm = vec![0.0f32; (w[1] - w[0]) as usize * 16];
                    let how = Hear { at_ms: w[0], pass: crate::stt::Pass::Live, quit: &quit, words: &[] };
                    let segs = t.hear(&pcm, &how).unwrap();
                    segs.into_iter().map(|s| (w[0] + s.start_ms, s.text)).collect::<Vec<_>>()
                })
                .collect()
        };
        let want: Vec<(u64, String)> = [(0, "가"), (5_000, "나"), (10_000, "다"), (15_000, "가")].map(|(t, s)| (t, s.into())).into();
        assert_eq!(hear(&[0, 5_000, 10_000, 15_000, 17_300]), want);
        assert_eq!(hear(&[0, 9_800, 17_300]), want);
        assert_eq!(hear(&[0, 17_300]), want);
    }
}
