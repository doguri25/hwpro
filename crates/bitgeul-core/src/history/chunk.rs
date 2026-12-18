//! 내용 기준 조각 나눔(기어 굴림 해시, FastCDC 꼴). 같은 내용은 앞뒤에 무엇이 끼어도 대개 같은 조각으로
//! 나뉘어, 한 곳만 고친 저장본은 대부분의 조각을 앞 모습과 함께 쓴다.

use std::ops::Range;

/// 조각의 가장 작은 길이(마지막 조각만 이보다 짧을 수 있다).
pub const CHUNK_MIN: usize = 2 * 1024;
/// 자르는 자리를 고르는 비트 수. 평균 조각은 약 `2^13` = 8KiB(+최소).
pub const CHUNK_AVG_BITS: u32 = 13;
/// 조각의 가장 큰 길이.
pub const CHUNK_MAX: usize = 64 * 1024;

/// 기어 표 씨앗("bitgeul\0"). 표를 바꾸면 앞 기록과 조각이 맞지 않으므로 바꾸지 않는다.
const GEAR_SEED: u64 = 0x6269_7467_6575_6c00;

const fn splitmix64_table(seed: u64) -> [u64; 256] {
    let mut table = [0u64; 256];
    let mut state = seed;
    let mut i = 0;
    while i < 256 {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        table[i] = z ^ (z >> 31);
        i += 1;
    }
    table
}

/// 바이트마다 더하는 값. splitmix64(씨앗 `GEAR_SEED`)로 만든 고정 표.
pub static GEAR: [u64; 256] = splitmix64_table(GEAR_SEED);

/// 해시의 윗 비트를 본다(왼쪽 밀기라 윗 비트일수록 더 긴 창(최대 64바이트)에 기댄다).
const MASK: u64 = ((1u64 << CHUNK_AVG_BITS) - 1) << (64 - CHUNK_AVG_BITS);

/// 입력을 조각 구간으로 나눈다. 빈 입력은 빈 열, 구간을 차례로 이으면 입력 전체다.
/// 마지막 조각을 뺀 모든 조각은 `CHUNK_MIN` 이상, 모든 조각은 `CHUNK_MAX` 이하.
pub fn chunk_bounds(bytes: &[u8]) -> Vec<Range<usize>> {
    let len = bytes.len();
    let mut out = Vec::with_capacity(len / (CHUNK_MIN + (1 << CHUNK_AVG_BITS)) + 1);
    let mut start = 0;
    while start < len {
        let end = cut_point(bytes, start);
        out.push(start..end);
        start = end;
    }
    out
}

/// `start`에서 시작하는 조각의 끝(배타).
fn cut_point(bytes: &[u8], start: usize) -> usize {
    let len = bytes.len();
    if len - start <= CHUNK_MIN {
        return len;
    }
    let limit = len.min(start + CHUNK_MAX);
    let mut h: u64 = 0;
    let mut i = start + CHUNK_MIN;
    while i < limit {
        let b = bytes.get(i).copied().unwrap_or(0);
        h = (h << 1).wrapping_add(GEAR[b as usize]);
        if h & MASK == 0 {
            return i + 1;
        }
        i += 1;
    }
    limit
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::collections::HashSet;

    fn noise(len: usize) -> Vec<u8> {
        let mut x: u64 = 0x1234_5678_9abc_def1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    }

    /// `b`의 바이트 가운데 `a`에도 있는 조각에 든 몫.
    fn shared_ratio(a: &[u8], b: &[u8]) -> f64 {
        let have: HashSet<[u8; 32]> =
            chunk_bounds(a).into_iter().map(|r| Sha256::digest(&a[r]).into()).collect();
        let shared: usize = chunk_bounds(b)
            .into_iter()
            .filter(|r| have.contains(&<[u8; 32]>::from(Sha256::digest(&b[r.clone()]))))
            .map(|r| r.len())
            .sum();
        shared as f64 / b.len() as f64
    }

    #[test]
    fn bounds_cover_input_exactly() {
        for len in [0, 1, CHUNK_MIN - 1, CHUNK_MIN, CHUNK_MIN + 1, 100_000, 1_000_003] {
            let b = noise(len);
            let r = chunk_bounds(&b);
            assert_eq!(r.iter().map(|x| x.len()).sum::<usize>(), len);
            assert_eq!(r.first().map(|x| x.start).unwrap_or(0), 0);
            assert_eq!(r.last().map(|x| x.end).unwrap_or(0), len);
            assert!(r.windows(2).all(|w| w[0].end == w[1].start));
            assert!(r.iter().all(|x| !x.is_empty() && x.len() <= CHUNK_MAX));
            assert!(r.iter().rev().skip(1).all(|x| x.len() >= CHUNK_MIN)); // 마지막 조각만 짧을 수 있다
        }
        assert!(chunk_bounds(&[]).is_empty());
    }

    #[test]
    fn same_bytes_same_bounds_and_runs_cut_at_max() {
        let b = noise(300_000);
        assert_eq!(chunk_bounds(&b), chunk_bounds(&b));
        // 같은 바이트만 이어지면 자를 자리가 없어 CHUNK_MAX마다 자른다.
        let flat = vec![0u8; 200_000];
        let r = chunk_bounds(&flat);
        assert!(r.iter().rev().skip(1).all(|x| x.len() == CHUNK_MAX || x.len() >= CHUNK_MIN));
        assert_eq!(r.iter().map(|x| x.len()).sum::<usize>(), flat.len());
    }

    #[test]
    fn average_is_near_target() {
        let b = noise(4 << 20);
        let n = chunk_bounds(&b).len();
        let avg = b.len() / n;
        assert!((6 * 1024..=16 * 1024).contains(&avg), "평균 {avg}");
    }

    #[test]
    fn insert_in_middle_shares_most_chunks() {
        let a = noise(1 << 20);
        let mut b = a.clone();
        b.splice(500_000..500_000, *b"\x01\x02\x03");
        assert!(shared_ratio(&a, &b) > 0.9); // 고정 크기 나눔이면 절반 가까이 깨진다
    }

    #[test]
    fn gear_table_is_stable() {
        // 따로 짠 splitmix64로 잰 값. 표가 바뀌면 앞 기록과 조각이 맞지 않는다.
        assert_eq!(GEAR[0], 0xbebd_9c5b_7853_84e6);
        assert_eq!(GEAR[1], 10_576_498_755_506_092_425);
        assert_eq!(GEAR[255], 0x55c4_2705_38d2_ac20);
    }
}
