//! 소리를 어디서 끊을까: 낱말 가운데를 자르지 않게 조용한 곳을 찾는다. 새 의존 없이 소리 크기만 본다.

use super::SAMPLE_RATE;

/// 크기를 재는 한 칸(20ms)과, 끊을 자리로 보는 조용한 구간(칸 15개 = 0.3초). 끊을 자리를 거의 알 때는 짧게(칸 4개 = 80ms).
const FRAME: usize = SAMPLE_RATE as usize / 50;
const QUIET: usize = 15;
const DIP: usize = 4;

/// i번째 값 = 칸 i부터 `n`칸의 평균 세기.
fn powers(pcm: &[f32], n: usize) -> Vec<f32> {
    let power: Vec<f32> = pcm.as_chunks::<FRAME>().0.iter().map(|f| f.iter().map(|x| x * x).sum::<f32>() / FRAME as f32).collect();
    power.windows(n).map(|w| w.iter().sum::<f32>() / n as f32).collect()
}

/// `pcm`을 끊을 자리(표본 수). `min` 표본 뒤에서 가장 조용한 0.3초의 가운데이고, 비슷하게 조용한 곳이 여럿이면 뒤엣것이다.
/// `pcm`이 짧아 찾을 곳이 없으면 통째로(길이 그대로).
pub fn quiet_cut(pcm: &[f32], min: usize) -> usize {
    let quiet = powers(pcm, QUIET);
    let first = min.div_ceil(FRAME);
    let Some(low) = quiet.get(first..).and_then(|q| q.iter().copied().reduce(f32::min)) else { return pcm.len() };
    // 가장 조용한 곳의 두 배(3dB)까지는 같은 만큼 조용하다고 본다. 다만 쉬는 곳일 때만이다(평균보다 10dB 넘게 조용).
    // 아주 조용한 바닥(-70dB)은 가리지 않는다.
    let mean = quiet.iter().sum::<f32>() / quiet.len() as f32;
    let enough = (low * 2.0).min(mean * 0.1).max(low).max(1e-7);
    let at = quiet.iter().rposition(|p| *p <= enough).unwrap_or(first).max(first);
    (at + QUIET / 2) * FRAME
}

/// `mid`(표본) 가까이에서 끊을 자리: `pcm` 안에서 가장 조용한 80ms의 가운데. 비슷하면(3dB) `mid`에 가까운 것.
/// `pcm`이 짧아 찾을 곳이 없으면 `mid`.
pub fn quiet_near(pcm: &[f32], mid: usize) -> usize {
    let quiet = powers(pcm, DIP);
    let Some(low) = quiet.iter().copied().reduce(f32::min) else { return mid.min(pcm.len()) };
    let enough = (low * 2.0).max(1e-7);
    let at = |i: usize| (i + DIP / 2) * FRAME;
    (0..quiet.len()).filter(|&i| quiet[i] <= enough).map(at).min_by_key(|a| a.abs_diff(mid)).unwrap_or(mid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(secs: f32, amp: f32) -> Vec<f32> {
        (0..(SAMPLE_RATE as f32 * secs) as usize).map(|i| (i as f32 * 0.17).sin() * amp).collect()
    }

    /// (끊은 자리, 초).
    fn cut_secs(pcm: &[f32], min: f32) -> f32 {
        quiet_cut(pcm, (SAMPLE_RATE as f32 * min) as usize) as f32 / SAMPLE_RATE as f32
    }

    #[test]
    fn cuts_in_the_pause_not_in_the_word() {
        // 말 4초 · 쉼 0.5초 · 말 3초 · 쉼 0.4초 · 말 2.1초(바닥 소음은 늘 있다).
        let mut pcm: Vec<f32> = [(4.0, 0.2), (0.5, 0.002), (3.0, 0.2), (0.4, 0.002), (2.1, 0.2)]
            .into_iter()
            .flat_map(|(s, a)| tone(s, a))
            .collect();
        let at = cut_secs(&pcm, 2.0);
        assert!((7.5..7.9).contains(&at), "뒤쪽 쉼에서 끊는다: {at}");
        // `min` 앞의 쉼은 보지 않는다.
        assert!(cut_secs(&pcm, 8.0) >= 8.0);
        // 끝이 조용하면 끝 가까이에서.
        pcm.extend(tone(1.0, 0.0));
        assert!(cut_secs(&pcm, 2.0) > 10.5);
    }

    #[test]
    fn near_a_known_place_the_short_dip_wins() {
        // 말 0.5초 · 틈 0.1초 · 말 0.6초.
        let pcm: Vec<f32> = [(0.5, 0.2), (0.1, 0.001), (0.6, 0.2)].into_iter().flat_map(|(s, a)| tone(s, a)).collect();
        for mid in [6_000, 9_600, 12_000] {
            let at = quiet_near(&pcm, mid) as f32 / SAMPLE_RATE as f32;
            assert!((0.5..=0.6).contains(&at), "{at}");
        }
        assert_eq!(quiet_near(&[0.1; 100], 50), 50);
        // 고른 소리면 알던 자리 그대로에 가깝게.
        assert!(quiet_near(&tone(1.2, 0.2), 9_600).abs_diff(9_600) <= FRAME);
    }

    #[test]
    fn short_or_even_sound_still_gets_a_cut() {
        assert_eq!(quiet_cut(&tone(0.1, 0.2), 0), 1600, "0.3초도 안 되면 통째로");
        assert_eq!(quiet_cut(&[], 100), 0);
        let pcm = tone(30.0, 0.3);
        let at = quiet_cut(&pcm, PIECE);
        assert!((PIECE..=pcm.len()).contains(&at));
    }

    const PIECE: usize = SAMPLE_RATE as usize * 15;
}
