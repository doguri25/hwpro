//! 말하는 구간 찾기: 소리 크기만 보고(새 의존 없음) 말이 시작된 곳과 쉰 곳을 가린다.
//!
//! 바닥 소음은 자리마다 다르므로 문턱을 정해 두지 않고 따라간다: 최근 10초에서 가장 조용한 100ms를 바닥으로 보고 그 세 배
//! (약 10dB)를 넘으면 말로 본다. 바닥은 위아래를 막아 둔다 — 숨소리까지 말로 보지 않고, 쉬지 않고 이어지는 큰 소리를 바닥으로
//! 여기지도 않는다.

use std::collections::VecDeque;
use std::ops::Range;

use super::SAMPLE_RATE;

/// 크기를 재는 한 칸(20ms).
const FRAME: usize = SAMPLE_RATE as usize / 50;
/// 크기를 고르는 창(칸 5개 = 100ms).
const SMOOTH: usize = 5;
/// 바닥을 찾는 토막(칸 25개 = 0.5초)과 그 수(10초).
const BLOCK: usize = 25;
const BLOCKS: usize = 20;
/// 바닥으로 보는 크기의 아래위 끝(제곱평균제곱근)과, 말로 보는 배수.
const FLOOR: (f32, f32) = (0.0003, 0.01);
const OVER: f32 = 3.0;
/// 이만큼 쉬면 구간을 닫는다(0.6초).
const PAUSE: u64 = SAMPLE_RATE as u64 * 6 / 10;
/// 구간의 앞뒤로 더 듣는 길이(0.3초). 여린 첫소리와 끝소리가 잘리지 않게.
const PAD: u64 = SAMPLE_RATE as u64 * 3 / 10;
/// 말소리가 이보다 짧은 구간은 버린다(자판·기침 소리, 0.2초).
const SHORTEST: u64 = SAMPLE_RATE as u64 / 5;
/// 말소리 한 마디로 보는 끊기지 않은 길이(칸 8개 = 0.16초).
const VOICE: usize = 8;

/// 말하는 구간 하나. 자리는 모두 녹음 처음부터의 표본 수.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Talk {
    pub start: u64,
    /// 마지막 말소리의 끝.
    voice_end: u64,
    /// 말소리였던 길이.
    voiced: u64,
}

pub struct Ear {
    /// 여기까지 살폈다(칸 단위).
    at: u64,
    /// 다음 구간이 이보다 앞에서 시작하지 않는다.
    after: u64,
    recent: VecDeque<f32>,
    lows: VecDeque<f32>,
    low: f32,
    in_block: usize,
    open: Option<Talk>,
}

impl Ear {
    pub fn new(at: u64) -> Self {
        Ear { at, after: at, recent: VecDeque::new(), lows: VecDeque::new(), low: f32::MAX, in_block: 0, open: None }
    }

    pub fn at(&self) -> u64 {
        self.at
    }

    /// 지금 이어지는 구간.
    pub fn open(&self) -> Option<Talk> {
        self.open
    }

    /// `at`부터 새로 살핀다(그 앞은 이미 글로 바꿨다). 바닥 소음은 기억한다.
    pub fn jump(&mut self, at: u64) {
        (self.at, self.after, self.open) = (at, at, None);
    }

    /// 이어진 소리를 살핀다. 구간이 닫히면 거기서 멈춘다. (살핀 표본 수, 닫힌 구간의 처음과 끝)을 준다.
    /// 한 칸(20ms)이 안 되는 끝은 남긴다.
    pub fn push(&mut self, pcm: &[f32]) -> (usize, Option<(u64, u64)>) {
        let mut used = 0;
        for frame in pcm.as_chunks::<FRAME>().0 {
            used += FRAME;
            let voiced = self.hear(frame);
            let start = self.at;
            self.at += FRAME as u64;
            match &mut self.open {
                Some(t) if voiced => {
                    t.voice_end = self.at;
                    t.voiced += FRAME as u64;
                }
                Some(t) if self.at - t.voice_end >= PAUSE => {
                    let (from, to, voiced) = (t.start, t.voice_end + PAD, t.voiced);
                    self.open = None;
                    self.after = to;
                    if voiced >= SHORTEST {
                        return (used, Some((from, to)));
                    }
                }
                None if voiced => {
                    let from = start.saturating_sub(PAD).max(self.after);
                    self.open = Some(Talk { start: from, voice_end: self.at, voiced: FRAME as u64 });
                }
                _ => {}
            }
        }
        (used, None)
    }

    /// 한 칸을 듣고 말소리인지 본다.
    fn hear(&mut self, frame: &[f32]) -> bool {
        if self.recent.len() == SMOOTH {
            self.recent.pop_front();
        }
        self.recent.push_back(frame.iter().map(|x| x * x).sum::<f32>() / FRAME as f32);
        let level = (self.recent.iter().sum::<f32>() / self.recent.len() as f32).sqrt();
        self.low = self.low.min(level);
        let floor = self.lows.iter().copied().fold(self.low, f32::min).clamp(FLOOR.0, FLOOR.1);
        self.in_block += 1;
        if self.in_block == BLOCK {
            if self.lows.len() == BLOCKS {
                self.lows.pop_front();
            }
            self.lows.push_back(self.low);
            (self.low, self.in_block) = (f32::MAX, 0);
        }
        level > floor * OVER
    }
}

/// 이 소리(통째로 있는 조각)에 말소리가 있는가([`span`]).
pub fn any(pcm: &[f32]) -> bool {
    span(pcm).is_some()
}

/// 이 소리(통째로 있는 조각)에서 말이 든 데: 첫 말소리 0.3초 앞부터 마지막 말소리 0.3초 뒤까지. 말이 없으면 `None`.
/// 조각에서 가장 조용한 100ms를 바닥으로 보고, 바닥을 넘는 소리가 끊기지 않고 0.16초 이어지는 곳이 있어야 말이다: 작은
/// 목소리도 말이고, 한결같은 소음은 커도 말이 아니며, 자판 소리는 잦아도 짧게 끊긴다.
pub fn span(pcm: &[f32]) -> Option<Range<usize>> {
    let power: Vec<f32> = pcm.as_chunks::<FRAME>().0.iter().map(|f| f.iter().map(|x| x * x).sum::<f32>() / FRAME as f32).collect();
    let calm = power.windows(SMOOTH).map(|w| w.iter().sum::<f32>() / SMOOTH as f32).fold(f32::MAX, f32::min);
    let over = (calm.sqrt().clamp(FLOOR.0, FLOOR.1) * OVER).powi(2);
    let mut voice: Option<Range<usize>> = None;
    let mut at = 0;
    for run in power.chunk_by(|a, b| (*a > over) == (*b > over)) {
        if run[0] > over && run.len() >= VOICE {
            voice = Some(voice.map_or(at, |v| v.start)..at + run.len());
        }
        at += run.len();
    }
    voice.map(|v| (v.start * FRAME).saturating_sub(PAD as usize)..(v.end * FRAME + PAD as usize).min(pcm.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (길이 초, 크기) 소리를 이어 붙인다. 바닥 소음 `noise`는 어디에나 깔린다.
    fn sound(parts: &[(f32, f32)], noise: f32) -> Vec<f32> {
        let mut n = 0u32;
        let mut seed = 1u32;
        parts
            .iter()
            .flat_map(|&(secs, amp)| (0..(secs * SAMPLE_RATE as f32) as usize).map(move |_| amp))
            .map(|amp| {
                n += 1;
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (n as f32 * 0.17).sin() * amp + (seed as f32 / u32::MAX as f32 - 0.5) * 2.0 * noise
            })
            .collect()
    }

    /// 닫힌 구간들(초)과 끝까지 이어진 구간.
    fn talks(pcm: &[f32]) -> (Vec<(f32, f32)>, Option<Talk>) {
        let secs = |n: u64| n as f32 / SAMPLE_RATE as f32;
        let mut ear = Ear::new(0);
        let mut out = Vec::new();
        // 쓰기 스레드가 주는 것처럼 조금씩.
        let mut at = 0;
        while at + FRAME <= pcm.len() {
            let (used, closed) = ear.push(&pcm[at..(at + 4000).min(pcm.len())]);
            at += used;
            assert_eq!(ear.at(), at as u64);
            out.extend(closed.map(|(a, b)| (secs(a), secs(b))));
        }
        (out, ear.open())
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.15
    }

    #[test]
    fn pauses_close_and_breaths_do_not() {
        for noise in [0.0002, 0.004] {
            let pcm = sound(&[(1.0, 0.0), (2.0, 0.1), (0.3, 0.0), (1.0, 0.1), (0.9, 0.0), (1.5, 0.1), (1.0, 0.0)], noise);
            let (closed, open) = talks(&pcm);
            assert_eq!((closed.len(), open), (2, None), "{noise}: {closed:?}");
            assert!(near(closed[0].0, 0.7) && near(closed[0].1, 4.6), "0.3초 쉼은 넘어간다: {closed:?}");
            assert!(near(closed[1].0, 4.9) && near(closed[1].1, 7.0), "{closed:?}");
            assert!(closed[1].0 >= closed[0].1, "겹치지 않는다");
        }
    }

    #[test]
    fn span_leaves_out_the_silence_around_talk() {
        let r = span(&sound(&[(3.0, 0.0), (1.0, 0.1), (2.0, 0.0), (0.5, 0.1), (4.0, 0.0)], 0.0005)).unwrap();
        let secs = |n: usize| n as f32 / SAMPLE_RATE as f32;
        assert!(near(secs(r.start), 2.7) && near(secs(r.end), 6.8), "{r:?}");
        assert_eq!(span(&sound(&[(1.0, 0.1)], 0.0)), Some(0..16_000));
    }

    #[test]
    fn quiet_voice_is_talk_but_steady_noise_is_not() {
        // 멀리서 작게 한 말(약 -57dBFS)이 긴 쉼에 묻혀 있어도 말이다.
        assert!(any(&sound(&[(12.0, 0.0), (1.5, 0.002), (0.2, 0.0), (1.0, 0.002), (12.0, 0.0)], 0.0002)));
        assert!(any(&sound(&[(20.0, 0.3)], 0.0)), "쉬지 않는 큰 소리");
        for noise in [0.0, 0.0002, 0.003, 0.02] {
            assert!(!any(&sound(&[(20.0, 0.0)], noise)), "한결같은 소음 {noise}");
        }
        assert!(!any(&sound(&[(5.0, 0.0), (0.02, 0.5), (5.0, 0.0)], 0.0005)), "딱 소리");
        // 자판 소리: 50ms짜리가 1초에 여섯 번.
        let typing: Vec<(f32, f32)> = (0..30).flat_map(|_| [(0.05, 0.05), (0.12, 0.0)]).collect();
        assert!(!any(&sound(&typing, 0.0005)));
        assert!(!any(&[]) && !any(&[0.1; 100]));
    }

    #[test]
    fn clicks_are_dropped_and_noise_is_learned() {
        let (closed, open) = talks(&sound(&[(1.0, 0.0), (0.03, 0.5), (2.0, 0.0)], 0.0005));
        assert_eq!((closed.len(), open), (0, None), "딱 소리");
        // 조용하다가 환풍기가 돌기 시작하면 처음에는 말로 보지만 10초 안에 바닥으로 배운다.
        let (_, open) = talks(&sound(&[(3.0, 0.0002), (15.0, 0.008)], 0.0));
        assert_eq!(open, None);
        // 쉬지 않는 큰 소리는 바닥이 되지 않는다.
        let (closed, open) = talks(&sound(&[(20.0, 0.3)], 0.0));
        assert!(closed.is_empty() && open.is_some_and(|t| t.start == 0 && t.voice_end > 19 * 16_000));
    }
}
