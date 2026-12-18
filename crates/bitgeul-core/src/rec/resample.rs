//! 받은 소리를 16kHz 한 채널로 바꾼다(첫 바퀴 E1).
//!
//! 마이크는 보통 48kHz·44.1kHz에 한두 채널로 온다. 채널은 평균으로 합치고, 빠르기는
//! - 줄일 때(들어온 것이 16kHz보다 빠름): 한 칸(들어온 표본 `in/out`개)의 평균 — 거친 저역 거르개를 겸한다.
//! - 늘릴 때(8kHz 따위): 앞뒤 표본 사이 직선 보간.
//!
//! 소리 콜백 안에서 부르므로 내부 상태만 고치고 돌려줄 표본은 부르는 쪽 버퍼(`out`)에 덧붙인다(그 버퍼를 다시 쓰면 할당이 없다).
//! 깔끔한 거르개(다상 FIR 등)는 두 번째 바퀴 — 첫 바퀴는 말소리를 받아 적기에 충분한 만큼만.

/// 표본을 이어서 받아 목표 빠르기 한 채널로 바꾸는 상태.
#[derive(Debug, Clone)]
pub struct Resampler {
    out_rate: u32,
    in_rate: u32,
    channels: u16,
    /// 줄일 때: 지금 칸에 들어온 표본 합과 수, 칸 안에서 지난 거리.
    acc: f32,
    n: u32,
    pos: f64,
    /// 늘릴 때: 바로 앞 표본과 그 뒤로 지난 거리(0..1).
    prev: f32,
    t: f64,
}

impl Resampler {
    pub fn new(out_rate: u32) -> Self {
        Resampler { out_rate, in_rate: 0, channels: 0, acc: 0.0, n: 0, pos: 0.0, prev: 0.0, t: 0.0 }
    }

    /// 사이사이 섞인(interleaved) `input`(빠르기 `in_rate`, 채널 `channels`)을 바꿔 `out` 끝에 덧붙인다.
    /// 빠르기·채널이 앞과 다르면(장치가 바뀜) 상태를 처음부터 다시 잡는다. 0채널·0Hz는 버린다.
    pub fn push(&mut self, input: &[f32], in_rate: u32, channels: u16, out: &mut Vec<f32>) {
        if in_rate == 0 || channels == 0 || self.out_rate == 0 {
            return;
        }
        if in_rate != self.in_rate || channels != self.channels {
            *self = Resampler { in_rate, channels, ..Resampler::new(self.out_rate) };
        }
        let ch = channels as usize;
        let mono = input.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32);
        if in_rate == self.out_rate {
            out.extend(mono);
        } else if in_rate > self.out_rate {
            let step = in_rate as f64 / self.out_rate as f64;
            for x in mono {
                self.acc += x;
                self.n += 1;
                self.pos += 1.0;
                if self.pos >= step {
                    out.push(self.acc / self.n as f32);
                    self.acc = 0.0;
                    self.n = 0;
                    self.pos -= step;
                }
            }
        } else {
            let step = in_rate as f64 / self.out_rate as f64;
            for x in mono {
                while self.t < 1.0 {
                    out.push(self.prev + (x - self.prev) * self.t as f32);
                    self.t += step;
                }
                self.t -= 1.0;
                self.prev = x;
            }
        }
    }
}

/// -1..1 실수 표본을 16비트 정수로(넘치면 자른다).
pub fn to_i16(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rate: u32, ch: u16, secs: f32, block: usize) -> Vec<f32> {
        let frames = (rate as f32 * secs) as usize;
        let input: Vec<f32> = (0..frames * ch as usize).map(|i| ((i / ch as usize) as f32 * 0.01).sin() * 0.5).collect();
        let mut r = Resampler::new(16_000);
        let mut out = Vec::new();
        // 콜백처럼 잘게 나눠 넣어도 길이가 같아야 한다.
        for part in input.chunks(block * ch as usize) {
            r.push(part, rate, ch, &mut out);
        }
        out
    }

    #[test]
    fn downmix_48k_stereo_keeps_level() {
        let out = run(48_000, 2, 1.0, 480);
        assert!((out.len() as i64 - 16_000).abs() <= 1, "{}", out.len());
        // 크기가 그대로(평균이라 0.5를 넘지 않는다).
        assert!(out.iter().all(|x| x.abs() <= 0.5 + 1e-4));
    }

    #[test]
    fn odd_rates_keep_length() {
        let out = run(44_100, 1, 2.0, 441);
        assert!((out.len() as i64 - 32_000).abs() <= 1, "{}", out.len());
        let out = run(8_000, 1, 1.0, 100);
        assert!((out.len() as i64 - 16_000).abs() <= 2, "{}", out.len());
        let out = run(16_000, 3, 1.0, 160);
        assert_eq!(out.len(), 16_000);
    }

    #[test]
    fn to_i16_clamps() {
        assert_eq!(to_i16(2.0), i16::MAX);
        assert_eq!(to_i16(-2.0), -i16::MAX);
        assert_eq!(to_i16(0.0), 0);
    }
}
