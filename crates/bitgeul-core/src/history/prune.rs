//! 솎아 내기 규칙: 지난 모습 기록이 끝없이 쌓이지 않게 남길 줄을 고른다.
//!
//! - 가장 최근 줄은 늘 남긴다(다음 번호가 파일의 가장 큰 `n` + 1이기 때문이기도 하다).
//! - 최근 `KEEP_MAX`개 안이고 `KEEP_DAYS`일 안인 줄은 모두 남긴다.
//! - 그 밖의 줄은 날(`atMs / DAY_MS`, UTC)마다 마지막 하나만 남긴다.
//! - 그래도 `KEEP_MAX`를 넘으면 가장 오래된 것부터 뺀다.
//!
//! 받은 원본(`n:0`)은 줄이 아니라 건드리지 않는다. 디스크를 만지는 일은 `HistoryStore::prune`이 한다.

use std::collections::{BTreeMap, BTreeSet};

use super::store::{LineKind, VersionLine};

/// 남기는 모습 줄의 가장 많은 수.
pub const KEEP_MAX: usize = 200;
/// 이 날수 안의 줄은 (최근 `KEEP_MAX`개 안이면) 모두 남긴다.
pub const KEEP_DAYS: u64 = 30;
/// 하루(밀리초). 날은 UTC 날짜다.
pub const DAY_MS: u64 = 86_400_000;

/// 솎아 내기 결과.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PruneReport {
    /// 목록에서 뺀 모습 줄 수(묶음만 줄로 줄여 남긴 것도 센다).
    pub removed_lines: u32,
    /// 지운 묶음 파일 수.
    pub removed_packs: u32,
}

fn at_ms(l: &VersionLine) -> u64 {
    match &l.kind {
        LineKind::Version { at_ms, .. } => *at_ms,
        _ => 0,
    }
}

/// 솎아 내기가 할 일이 있을 수 있는가: 모습 줄이 `KEEP_MAX`를 넘었거나 가장 오래된 줄이 `KEEP_DAYS`를 넘었다.
pub fn needs_prune(lines: &[VersionLine], now_ms: u64) -> bool {
    lines.len() > KEEP_MAX || lines.iter().any(|l| now_ms.saturating_sub(at_ms(l)) >= KEEP_DAYS * DAY_MS)
}

/// 남길 모습 줄의 `n`(오름차순). `lines`는 모습 줄만, `n` 오름차순이다.
pub fn plan_keep(lines: &[VersionLine], now_ms: u64) -> Vec<u32> {
    let total = lines.len();
    let mut keep: BTreeSet<u32> = BTreeSet::new();
    // 최근 KEEP_MAX개 안이고 KEEP_DAYS일 안인 줄.
    for l in lines.iter().skip(total.saturating_sub(KEEP_MAX)) {
        if now_ms.saturating_sub(at_ms(l)) < KEEP_DAYS * DAY_MS {
            keep.insert(l.n);
        }
    }
    // 날마다 마지막 하나(가장 큰 n).
    let mut last_of_day: BTreeMap<u64, u32> = BTreeMap::new();
    for l in lines {
        last_of_day.insert(at_ms(l) / DAY_MS, l.n);
    }
    keep.extend(last_of_day.values().copied());
    // 가장 최근 줄은 늘 남긴다.
    let latest = lines.last().map(|l| l.n);
    keep.extend(latest);
    // KEEP_MAX를 넘으면 가장 오래된 것부터 뺀다(가장 최근 줄은 남는다).
    while keep.len() > KEEP_MAX {
        match keep.pop_first() {
            Some(n) if Some(n) == latest => {
                keep.insert(n);
                break;
            }
            Some(_) => {}
            None => break,
        }
    }
    keep.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000; // 임의의 "지금"

    fn line(n: u32, at: u64) -> VersionLine {
        VersionLine {
            n,
            sha256: [n as u8; 32],
            size: 0,
            new: vec![],
            kind: LineKind::Version { at_ms: at, sources: vec![], segs: vec![] },
        }
    }

    #[test]
    fn keeps_all_under_limits() {
        let l: Vec<_> = (1..=50).map(|n| line(n, NOW - (51 - n as u64) * 60_000)).collect();
        assert_eq!(plan_keep(&l, NOW).len(), 50);
        assert!(!needs_prune(&l, NOW));
    }

    #[test]
    fn old_lines_thin_to_last_of_each_day() {
        // 40일 전 하루에 5줄(n 1..=5), 오늘 3줄(n 6..=8).
        let old_day = (NOW / DAY_MS - 40) * DAY_MS;
        let mut l: Vec<_> = (1..=5).map(|n| line(n, old_day + n as u64 * 1000)).collect();
        l.extend((6..=8).map(|n| line(n, NOW - (9 - n as u64) * 1000)));
        assert!(needs_prune(&l, NOW));
        assert_eq!(plan_keep(&l, NOW), vec![5, 6, 7, 8]);
    }

    #[test]
    fn over_200_recent_thins_beyond_200() {
        // 오늘 250줄: 최근 200개는 모두, 나머지 50줄은 하루 하나인데 그날 마지막이 이미 최근 200 안이라 추가 없음.
        let day = (NOW / DAY_MS) * DAY_MS;
        let l: Vec<_> = (1..=250).map(|n| line(n, day + n as u64)).collect();
        assert!(needs_prune(&l, day + 1000));
        let keep = plan_keep(&l, day + 1000);
        assert_eq!(keep.len(), 200);
        assert_eq!(keep.first(), Some(&51));
        assert_eq!(keep.last(), Some(&250));
    }

    #[test]
    fn latest_is_always_kept() {
        let l = vec![line(7, NOW - 60 * DAY_MS)];
        assert_eq!(plan_keep(&l, NOW), vec![7]);
        // 시계가 거꾸로 가서 줄이 미래여도 남는다.
        let l = vec![line(1, NOW + 5 * DAY_MS)];
        assert_eq!(plan_keep(&l, NOW), vec![1]);
    }

    #[test]
    fn still_over_200_drops_oldest_days() {
        // 400일 각 1줄: 최근 30일 안 줄 + 날마다 하나 = 400 → 가장 오래된 200개를 뺀다.
        let l: Vec<_> = (1..=400).map(|n| line(n, NOW - (400 - n as u64) * DAY_MS)).collect();
        let keep = plan_keep(&l, NOW);
        assert_eq!(keep.len(), 200);
        assert_eq!(keep.first(), Some(&201));
        assert_eq!(keep.last(), Some(&400));
    }

    #[test]
    fn day_is_utc() {
        // 40일 전 날의 23:59:59.999Z와 그다음 날 00:00Z는 다른 날이라 둘 다 남는다.
        let d = (NOW / DAY_MS - 40) * DAY_MS;
        let l = vec![line(1, d + DAY_MS - 1), line(2, d + DAY_MS), line(3, NOW)];
        assert_eq!(plan_keep(&l, NOW), vec![1, 2, 3]);
        // 같은 날 안이면 마지막 하나.
        let l = vec![line(1, d), line(2, d + DAY_MS - 1), line(3, NOW)];
        assert_eq!(plan_keep(&l, NOW), vec![2, 3]);
    }

    #[test]
    fn exactly_thirty_days_is_old() {
        // 30일째 되는 줄부터 하루 하나로 줄인다(`now - at < 30일`만 모두 남긴다).
        let l = vec![line(1, NOW - KEEP_DAYS * DAY_MS), line(2, NOW - KEEP_DAYS * DAY_MS + 1), line(3, NOW)];
        // 1과 2가 같은 날이면 2만 남는다.
        let same_day = (NOW - KEEP_DAYS * DAY_MS) / DAY_MS == (NOW - KEEP_DAYS * DAY_MS + 1) / DAY_MS;
        let keep = plan_keep(&l, NOW);
        if same_day {
            assert_eq!(keep, vec![2, 3]);
        } else {
            assert_eq!(keep, vec![1, 2, 3]);
        }
    }
}
