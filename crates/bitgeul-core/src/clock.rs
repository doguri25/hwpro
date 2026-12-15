//! 시계. 저장 일정(T9)이 쓰는 "지금"을 바꿔 끼울 수 있게 한다. 시험은 `ManualClock`으로 시간을 돌린다.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// 밀리초 단위 지금 시각.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

/// 실제 시계. UNIX 기준 ms.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis().min(u64::MAX as u128) as u64)
            .unwrap_or(0)
    }
}

/// 손으로 돌리는 시계(시험용).
#[derive(Debug, Default)]
pub struct ManualClock(AtomicU64);

impl ManualClock {
    pub fn new(start: u64) -> Self {
        ManualClock(AtomicU64::new(start))
    }

    /// `ms`만큼 앞으로 돌린다.
    pub fn advance(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }

    /// 시각을 `ms`로 맞춘다.
    pub fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_clock_advances() {
        let c = ManualClock::new(1000);
        assert_eq!(c.now_ms(), 1000);
        c.advance(250);
        assert_eq!(c.now_ms(), 1250);
        c.advance(0);
        assert_eq!(c.now_ms(), 1250);
        c.set(5);
        assert_eq!(c.now_ms(), 5);
        // 트레이트 객체로도 같다.
        let d: &dyn Clock = &c;
        assert_eq!(d.now_ms(), 5);
    }

    #[test]
    fn system_clock_is_unix_ms() {
        let now = SystemClock.now_ms();
        // 2020-01-01 뒤, 2200년 앞.
        assert!(now > 1_577_836_800_000 && now < 7_258_118_400_000, "{now}");
    }
}
