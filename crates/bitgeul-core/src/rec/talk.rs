//! 말소리 찾기: 소리 크기만 보고(새 의존 없음) 조각에 말이 있는지 가린다.
//!
//! 바닥 소음은 자리마다 다르므로 문턱을 정해 두지 않는다: 가장 조용한 100ms를 바닥으로 보고 그 세 배(약 10dB)를 넘으면 말로
//! 본다. 바닥은 위아래를 막아 둔다 — 숨소리까지 말로 보지 않고, 쉬지 않고 이어지는 큰 소리를 바닥으로 여기지도 않는다.

use super::SAMPLE_RATE;

/// 크기를 재는 한 칸(20ms).
const FRAME: usize = SAMPLE_RATE as usize / 50;
/// 크기를 고르는 창(칸 5개 = 100ms).
const SMOOTH: usize = 5;
/// 바닥으로 보는 크기의 아래위 끝(제곱평균제곱근)과, 말로 보는 배수.
const FLOOR: (f32, f32) = (0.0003, 0.01);
const OVER: f32 = 3.0;
/// 말소리 한 마디로 보는 끊기지 않은 길이(칸 8개 = 0.16초).
const VOICE: usize = 8;

/// 이 소리(통째로 있는 조각)에 말소리가 있는가. 조각에서 가장 조용한 100ms를 바닥으로 보고, 바닥을 넘는 소리가 끊기지 않고
/// 0.16초 이어지는 곳이 있어야 말이다: 작은 목소리도 말이고, 한결같은 소음은 커도 말이 아니며, 자판 소리는 잦아도 짧게 끊긴다.
pub fn any(pcm: &[f32]) -> bool {
    let power: Vec<f32> = pcm.as_chunks::<FRAME>().0.iter().map(|f| f.iter().map(|x| x * x).sum::<f32>() / FRAME as f32).collect();
    let calm = power.windows(SMOOTH).map(|w| w.iter().sum::<f32>() / SMOOTH as f32).fold(f32::MAX, f32::min);
    let over = (calm.sqrt().clamp(FLOOR.0, FLOOR.1) * OVER).powi(2);
    power.split(|p| *p <= over).any(|run| run.len() >= VOICE)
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
}
