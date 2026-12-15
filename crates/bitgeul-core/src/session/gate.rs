//! 동시에 여는 문서 수를 제한하는 세마포어(정할 것 C4: 2).
//! 큰 문서 여러 개를 한꺼번에 열 때 메모리가 치솟지 않게 하고,
//! 느린 문서 하나가 줄 전체를 막지 않게 자리를 둘 둔다.

use std::sync::{Arc, Condvar, Mutex};

/// 동시에 여는(읽기+조판) 문서 수.
pub const OPEN_SLOTS: usize = 2;

#[derive(Clone)]
pub struct OpenGate {
    inner: Arc<GateInner>,
}

struct GateInner {
    free: Mutex<usize>,
    freed: Condvar,
}

/// 자리 하나. 놓으면(`Drop`) 돌려준다. 패닉으로 풀릴 때도 돌려준다.
pub struct OpenPermit {
    inner: Arc<GateInner>,
}

impl OpenGate {
    pub fn new(slots: usize) -> Self {
        OpenGate {
            inner: Arc::new(GateInner { free: Mutex::new(slots.max(1)), freed: Condvar::new() }),
        }
    }

    /// 자리가 날 때까지 기다린다.
    pub fn acquire(&self) -> OpenPermit {
        let mut free = self.inner.free.lock().unwrap_or_else(|e| e.into_inner());
        while *free == 0 {
            free = self.inner.freed.wait(free).unwrap_or_else(|e| e.into_inner());
        }
        *free -= 1;
        OpenPermit { inner: self.inner.clone() }
    }

    /// 지금 비어 있는 자리 수.
    pub fn available(&self) -> usize {
        *self.inner.free.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for OpenPermit {
    fn drop(&mut self) {
        let mut free = self.inner.free.lock().unwrap_or_else(|e| e.into_inner());
        *free += 1;
        self.inner.freed.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::thread;

    #[test]
    fn permits_are_counted_and_returned() {
        let g = OpenGate::new(2);
        let a = g.acquire();
        let b = g.acquire();
        assert_eq!(g.available(), 0);
        drop(a);
        assert_eq!(g.available(), 1);
        drop(b);
        assert_eq!(g.available(), 2);
    }

    #[test]
    fn third_waits_until_one_is_returned() {
        let g = OpenGate::new(2);
        let a = g.acquire();
        let _b = g.acquire();
        let (tx, rx) = channel();
        let g2 = g.clone();
        let t = thread::spawn(move || {
            let _p = g2.acquire();
            tx.send(()).unwrap();
        });
        // 빈자리가 없으니 아직 받을 수 없다. 하나를 돌려주면 받는다.
        assert!(rx.try_recv().is_err());
        drop(a);
        rx.recv().unwrap();
        t.join().unwrap();
        assert_eq!(g.available(), 1);
    }

    #[test]
    fn permit_returned_on_panic() {
        let g = OpenGate::new(1);
        let g2 = g.clone();
        let r = thread::spawn(move || {
            let _p = g2.acquire();
            panic!("시험용");
        })
        .join();
        assert!(r.is_err());
        assert_eq!(g.available(), 1);
    }

    #[test]
    fn zero_slots_means_one() {
        let g = OpenGate::new(0);
        assert_eq!(g.available(), 1);
    }
}
