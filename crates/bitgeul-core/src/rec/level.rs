//! 목소리 크기(두 번째 바퀴 V1): 화면이 녹음 중에 빛을 일렁이게 하는 데만 쓴다.
//!
//! 소리 콜백이 [`Meter`]로 최근 100ms의 세기를 셈해 원자 값([`Level`])에 적고, `rec_level`은 읽기만 한다.
//! 어느 쪽도 잠금을 기다리지 않는다. 소리 자체는 남기지 않는다.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use super::SAMPLE_RATE;

/// 10ms 토막 열 개를 돌려 쓴다(100ms).
const BLOCK: usize = SAMPLE_RATE as usize / 100;
const BLOCKS: usize = 10;
/// 이보다 작으면 0(조용한 방의 바닥 소리), 이보다 크면 1(dB, 가장 큰 소리가 0).
const FLOOR_DB: f32 = -55.0;
const CEIL_DB: f32 = -10.0;
/// 이만큼 새 값이 없으면 0으로 본다(장치가 말없이 멈춘 때에도 빛이 굳지 않게).
const STALE_MS: u32 = 300;

/// 지금 크기 하나. 위 32비트는 적은 때(ms), 아래 32비트는 값(f32)이라 둘이 어긋나지 않는다.
pub struct Level {
    begin: Instant,
    cell: AtomicU64,
}

impl Default for Level {
    fn default() -> Self {
        Level { begin: Instant::now(), cell: AtomicU64::new(0) }
    }
}

impl Level {
    fn now(&self) -> u32 {
        self.begin.elapsed().as_millis() as u32
    }

    fn set(&self, v: f32) {
        self.cell.store((self.now() as u64) << 32 | v.to_bits() as u64, Ordering::Relaxed);
    }

    pub fn clear(&self) {
        self.cell.store(0, Ordering::Relaxed);
    }

    pub fn get(&self) -> f32 {
        let c = self.cell.load(Ordering::Relaxed);
        if self.now().wrapping_sub((c >> 32) as u32) > STALE_MS {
            return 0.0;
        }
        f32::from_bits(c as u32)
    }
}

/// 소리 콜백이 쥐는 셈기(16kHz 한 채널 표본을 받는다).
pub struct Meter {
    out: Arc<Level>,
    /// 토막마다의 제곱 합.
    sums: [f32; BLOCKS],
    at: usize,
    sum: f32,
    n: usize,
}

impl Meter {
    pub fn new(out: Arc<Level>) -> Self {
        Meter { out, sums: [0.0; BLOCKS], at: 0, sum: 0.0, n: 0 }
    }

    pub fn push(&mut self, pcm: &[f32]) {
        for x in pcm {
            self.sum += x * x;
            self.n += 1;
            if self.n == BLOCK {
                self.sums[self.at] = self.sum;
                self.at = (self.at + 1) % BLOCKS;
                self.sum = 0.0;
                self.n = 0;
            }
        }
        let rms = (self.sums.iter().sum::<f32>() / (BLOCK * BLOCKS) as f32).sqrt();
        self.out.set(to_level(rms));
    }
}

/// 세기(RMS 0..1)를 귀에 들리는 크기에 가깝게 로그로 펴 0..1로.
pub fn to_level(rms: f32) -> f32 {
    // 0과 NaN은 여기서 거른다.
    if rms > 0.0 {
        ((20.0 * rms.log10() - FLOOR_DB) / (CEIL_DB - FLOOR_DB)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(amp: f32, ms: usize) -> Vec<f32> {
        (0..SAMPLE_RATE as usize * ms / 1000)
            .map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 440.0 / SAMPLE_RATE as f32).sin() * amp)
            .collect()
    }

    #[test]
    fn sine_amplitude_becomes_log_level() {
        for (amp, want) in [(0.3f32, 0.923f32), (0.03, 0.479), (0.003, 0.034), (0.0, 0.0), (1.0, 1.0)] {
            let level = Arc::new(Level::default());
            // 콜백 토막 크기가 10ms와 맞지 않아도 같다.
            let mut m = Meter::new(level.clone());
            for part in sine(amp, 200).chunks(333) {
                m.push(part);
            }
            assert!((level.get() - want).abs() < 0.01, "크기 {amp}: {} (바란 값 {want})", level.get());
        }
    }

    #[test]
    fn only_the_last_100ms_count() {
        let level = Arc::new(Level::default());
        let mut m = Meter::new(level.clone());
        m.push(&sine(0.5, 300));
        assert!(level.get() > 0.9);
        m.push(&vec![0.0; SAMPLE_RATE as usize / 10]);
        assert_eq!(level.get(), 0.0);
    }

    #[test]
    fn broken_samples_and_stale_values_read_zero() {
        let level = Arc::new(Level::default());
        Meter::new(level.clone()).push(&vec![f32::NAN; BLOCK * 2]);
        assert_eq!(level.get(), 0.0);
        level.set(0.7);
        assert_eq!(level.get(), 0.7);
        std::thread::sleep(std::time::Duration::from_millis(STALE_MS as u64 + 50));
        assert_eq!(level.get(), 0.0, "새 값이 끊기면 0");
    }
}
