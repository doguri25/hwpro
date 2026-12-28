//! 오래 걸리는 요청이 도는 자리(녹음 요약, 받은 공문 정리). 고치기(`AiLane`)와 따로라 긴 요청이 고치기를 막지 않고, 취소도 서로 건드리지
//! 않는다. 쓰임새마다 하나씩 둔다.
//!
//! - 동시에 하나: 앞 요청의 스레드가 끝나기 전이면 `AI_BUSY`. 그만둔 요청도 연결은 끊지 못하므로, 답이 오거나
//!   시간 제한에 걸려 스레드가 끝날 때까지는 새 요청을 받지 않는다.
//! - 그만두면([`Lane::cancel`]) 기다리던 쪽은 곧바로 `AI_CANCELLED`를 받는다. 답이 와도 버린다.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::protocol::ErrorCode;

type Answer<T> = SyncSender<Result<T, ErrorCode>>;

pub struct Lane<T> {
    busy: Arc<AtomicBool>,
    /// 맡은 요청 번호(1부터 늘어난다).
    issued: AtomicU64,
    /// 이 번호까지의 요청은 그만뒀다.
    cancelled: AtomicU64,
    /// 답을 기다리는 요청(번호, 답 길). 그만둘 때 바로 깨운다.
    waiting: Mutex<Option<(u64, Answer<T>)>>,
}

impl<T> Default for Lane<T> {
    fn default() -> Self {
        Lane { busy: Arc::default(), issued: AtomicU64::new(0), cancelled: AtomicU64::new(0), waiting: Mutex::new(None) }
    }
}

/// 요청 번호표. 요청을 받자마자 떼어 그 뒤의 모든 단계(녹음이나 문서 읽기 포함)를 그만둘 수 있게 한다.
#[derive(Debug, Clone, Copy)]
pub struct Ticket(u64);

/// 도는 중 표식([`Lane::claim`]). 버릴 때(스레드를 띄우지 못했을 때도) 푼다.
pub struct Busy(Arc<AtomicBool>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl<T: Send + 'static> Lane<T> {
    pub fn ticket(&self) -> Ticket {
        Ticket(self.issued.fetch_add(1, Ordering::SeqCst) + 1)
    }

    /// 지금까지 받은 요청을 모두 그만둔다.
    pub fn cancel(&self) {
        self.cancelled.fetch_max(self.issued.load(Ordering::SeqCst), Ordering::SeqCst);
        if let Some((_, tx)) = self.waiting().take() {
            let _ = tx.try_send(Err(ErrorCode::AiCancelled));
        }
    }

    pub fn is_cancelled(&self, t: Ticket) -> bool {
        self.cancelled.load(Ordering::SeqCst) >= t.0
    }

    fn waiting(&self) -> MutexGuard<'_, Option<(u64, Answer<T>)>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 자리를 잡는다. 앞 요청의 스레드가 아직 돌면 `AI_BUSY`. 한 번만 쓰는 것을 꺼내기 앞에서 잡아 두면, 보내지 못할 때 그것을 버리지 않는다.
    pub fn claim(&self) -> Result<Busy, ErrorCode> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(ErrorCode::AiBusy);
        }
        Ok(Busy(self.busy.clone()))
    }

    /// 요청(`work`)을 자기 스레드에서 돌리고 답을 기다린다. 패닉은 이 요청만 `AI_REFUSED`로 끝낸다.
    pub fn run(&self, t: Ticket, work: impl FnOnce() -> Result<T, ErrorCode> + Send + 'static) -> Result<T, ErrorCode> {
        if self.is_cancelled(t) {
            return Err(ErrorCode::AiCancelled);
        }
        self.run_in(self.claim()?, t, work)
    }

    /// [`Lane::run`]과 같되 먼저 잡아 둔 자리에서 돌린다.
    pub fn run_in(&self, busy: Busy, t: Ticket, work: impl FnOnce() -> Result<T, ErrorCode> + Send + 'static) -> Result<T, ErrorCode> {
        // 답 하나와 취소 하나가 겹쳐도 막히지 않게 두 자리.
        let (tx, rx) = sync_channel(2);
        {
            let mut w = self.waiting();
            // 자물쇠 안에서 다시 본다: `cancel`은 번호를 먼저 올리고 이 자물쇠를 잡으므로 놓치지 않는다.
            if self.is_cancelled(t) {
                return Err(ErrorCode::AiCancelled);
            }
            *w = Some((t.0, tx.clone()));
        }
        let spawned = std::thread::Builder::new().name("bitgeul-ai-long".into()).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(Err(ErrorCode::AiRefused));
            // 표식을 먼저 푼다: 답을 받은 쪽이 곧바로 다시 부탁해도 "도는 중"이 아니다.
            drop(busy);
            let _ = tx.try_send(r);
        });
        let r = match spawned {
            Ok(_) => rx.recv().unwrap_or(Err(ErrorCode::EngineGone)),
            Err(_) => Err(ErrorCode::EngineGone),
        };
        {
            let mut w = self.waiting();
            if w.as_ref().is_some_and(|(n, _)| *n == t.0) {
                *w = None;
            }
        }
        if self.is_cancelled(t) {
            return Err(ErrorCode::AiCancelled);
        }
        r
    }
}
