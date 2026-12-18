//! 가짜 전사기(첫 바퀴 E2). 정해 둔 글을 조각마다 한 줄씩 돌려준다(글이 다 떨어지면 처음부터).
//! 늘 컴파일된다 — 시험과 개발 서버(E3의 녹음 화면)가 쓴다.

use std::path::Path;
use std::sync::Arc;

use super::{Seg, Transcriber, TranscriberFactory};
use crate::protocol::ErrorCode;

/// 개발 서버가 쓸 만한 정해 둔 글.
pub const SAMPLE_LINES: &[&str] = &[
    "회의를 시작하겠습니다.",
    "지난주 진행 상황부터 보겠습니다.",
    "다음 주 금요일까지 초안을 정리하기로 했습니다.",
    "일정은 다시 확인해서 알려 드리겠습니다.",
];

/// 조각마다 한 줄. 줄의 시각은 조각 전체(0 ~ 조각 길이).
#[derive(Debug, Clone)]
pub struct FakeTranscriber {
    lines: Vec<String>,
    next: usize,
}

impl FakeTranscriber {
    pub fn new<S: Into<String>>(lines: impl IntoIterator<Item = S>) -> Self {
        FakeTranscriber { lines: lines.into_iter().map(Into::into).collect(), next: 0 }
    }

    /// [`SAMPLE_LINES`]를 쓰는 가짜.
    pub fn sample() -> Self {
        FakeTranscriber::new(SAMPLE_LINES.iter().copied())
    }

    /// 녹음마다 이 글로 새 가짜를 만드는 공장(`Stt::with_factory`에 넣는다). 늘 준비돼 있다(모델 파일을 보지 않는다).
    pub fn factory<S: Into<String>>(lines: impl IntoIterator<Item = S>) -> Arc<dyn TranscriberFactory> {
        Arc::new(FakeFactory { lines: lines.into_iter().map(Into::into).collect() })
    }
}

impl Transcriber for FakeTranscriber {
    fn transcribe(&mut self, pcm16k: &[f32]) -> Result<Vec<Seg>, ErrorCode> {
        if self.lines.is_empty() || pcm16k.is_empty() {
            return Ok(Vec::new());
        }
        let text = self.lines[self.next % self.lines.len()].clone();
        self.next += 1;
        let end_ms = pcm16k.len() as u64 * 1000 / crate::rec::SAMPLE_RATE as u64;
        Ok(vec![Seg { start_ms: 0, end_ms, text }])
    }
}

struct FakeFactory {
    lines: Vec<String>,
}

impl TranscriberFactory for FakeFactory {
    fn ready(&self, _: &Path) -> bool {
        true
    }
    fn open(&self, _: &Path) -> Result<Box<dyn Transcriber>, ErrorCode> {
        Ok(Box::new(FakeTranscriber::new(self.lines.clone())))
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
}
