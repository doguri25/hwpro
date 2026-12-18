//! 지난 모습 기록(M3g). 저장할 때마다 저장본을 내용 기준 조각으로 나눠(`chunk`) 앞 모습들에 없던
//! 조각만 묶음 파일에 쓰고 `versions.jsonl`에 한 줄을 덧붙인다(`store`).
//!
//! 잠금: 기록 폴더 하나를 읽고 쓰는 일은 `doc_guard(번호)` 아래에서 한다. 이것은 끝 잠금이다 —
//! 세션 잠금(1 `inner` → 2 `sched` → 3 `SaveDoc` → 4 phase)과 `ARCHIVE_LOCK`·`VERIFY_SLOT`을
//! 쥔 채 잡지 않고, 쥔 채 그것들을 잡지 않는다. 저장소 함수는 스스로 잠그지 않는다.

pub mod chunk;
pub mod diff;
pub mod prune;
pub mod store;

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

use crate::archive::ArchiveId;

/// 문서 번호 하나의 잠금. 쥐고 있으면 `true`.
#[derive(Default)]
struct Slot {
    held: Mutex<bool>,
    freed: Condvar,
}

fn table() -> MutexGuard<'static, HashMap<ArchiveId, Arc<Slot>>> {
    static GUARDS: OnceLock<Mutex<HashMap<ArchiveId, Arc<Slot>>>> = OnceLock::new();
    GUARDS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// 그 번호의 자리. 아무도 들고 있지 않은 다른 번호의 자리는 이참에 치운다(표가 끝없이 자라지 않게).
fn slot(id: &ArchiveId) -> Arc<Slot> {
    let mut t = table();
    t.retain(|k, v| k == id || Arc::strong_count(v) > 1);
    t.entry(id.clone()).or_default().clone()
}

/// 쥔 동안 같은 문서 번호의 기록 폴더를 다른 스레드가 만지지 못한다. 버리면 놓는다.
pub struct HistoryGuard {
    slot: Arc<Slot>,
}

impl Drop for HistoryGuard {
    fn drop(&mut self) {
        let mut held = self.slot.held.lock().unwrap_or_else(|e| e.into_inner());
        *held = false;
        drop(held);
        self.slot.freed.notify_one();
    }
}

/// 문서 번호마다 하나인 끝 잠금. 다른 번호끼리는 서로 막지 않는다.
pub fn doc_guard(id: &ArchiveId) -> HistoryGuard {
    let slot = slot(id);
    {
        let mut held = slot.held.lock().unwrap_or_else(|e| e.into_inner());
        while *held {
            held = slot.freed.wait(held).unwrap_or_else(|e| e.into_inner());
        }
        *held = true;
    }
    HistoryGuard { slot }
}

/// 기다리지 않고 잡아 본다. 누가 쥐고 있으면 `None`.
pub fn try_doc_guard(id: &ArchiveId) -> Option<HistoryGuard> {
    let slot = slot(id);
    {
        let mut held = slot.held.lock().unwrap_or_else(|e| e.into_inner());
        if *held {
            return None;
        }
        *held = true;
    }
    Some(HistoryGuard { slot })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 쥔 채 패닉한 스레드가 있어도 다음 잡기가 막히지 않는다(놓기는 풀리면서 하고, 안쪽 잠금의 독은 걷어 쓴다).
    #[test]
    fn panic_while_held_does_not_block_next() {
        let id: ArchiveId = "0123456789abcdef0123456789abcdef".to_string();
        let other = id.clone();
        let joined = std::thread::spawn(move || {
            let _g = doc_guard(&other);
            panic!("시험: 쥔 채 패닉");
        })
        .join();
        assert!(joined.is_err());
        drop(doc_guard(&id));
        assert!(try_doc_guard(&id).is_some());
    }
}
