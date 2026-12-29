//! 지난 모습 미리 보기(M3g). 관리자마다 스레드 하나("history-preview")가 지난 모습 바이트를 읽기 전용
//! `DocEngine`으로 열어 쪽 SVG와 견주기의 문단 글(T6)을 낸다.
//!
//! - 문서 편집 세션과 따로다: 문서의 엔진·수정 번호·저장 상태·내보내기 일정을 건드리지 않는다.
//! - 캐시는 엔진 **하나**(마지막에 연 열쇠). 다른 열쇠가 오면 옛 엔진을 먼저 버리고 연다. 문단 글은 부른 쪽에
//!   마지막 열쇠 하나만 둔다(같은 모습을 다시 견주면 스레드에 묻지도, 바이트를 읽지도 않는다).
//! - 지난 모습 바이트는 디스크에서 읽은 믿지 않는 입력이다. 열기·그리기는 `catch_unwind`로 가두고, 패닉·열기
//!   실패는 그 열쇠를 "못 엶"으로 기억해 같은 것을 되풀이해 열지 않는다(`HISTORY_UNREADABLE`).
//! - 열기는 문서 열기와 같은 `OpenGate` 자리를 받아 한다. 부른 쪽은 `PREVIEW_WAIT`까지 기다리고 넘으면
//!   `NOT_READY`(스레드는 하던 열기를 끝내고 캐시에 둔다).
//! - 바이트 읽기는 부른 쪽 스레드에서 한다(닫힘 `bytes`, 부르는 쪽이 `history::doc_guard`를 쥔다). 캐시가 그 열쇠면
//!   읽지 않는다: 먼저 바이트 없이 묻고, 스레드가 "없음"이라 답할 때만 읽어 다시 보낸다.
//! - 스레드가 죽으면(보내기 실패) 다음 요청이 새로 띄운다. 보내는 쪽(`Preview`)을 버리면 스레드는 하던 일을 끝내고 끝난다.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::gate::OpenGate;
use super::source::OpenAs;
use super::worker::{OpenHook, WORKER_STACK_BYTES};
use crate::archive::ArchiveId;
use crate::engine::DocEngine;
use crate::protocol::{DocId, ErrorCode};

/// 부른 쪽이 미리 보기 답을 기다리는 한도. 넘으면 `NOT_READY`.
pub(crate) const PREVIEW_WAIT: Duration = Duration::from_secs(20);

/// 캐시 열쇠: 어느 문서(탭)의 어느 문서 번호의 몇 번 모습인가. 모습 바이트는 번호마다 바뀌지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreviewKey {
    pub doc_id: DocId,
    pub archive: ArchiveId,
    pub version: u32,
    /// 바이트를 여는 길(지난 모습은 문서와 형식이 같다).
    pub open_as: OpenAs,
    pub folder: Option<std::path::PathBuf>,
}

/// 스레드가 일에 건네는 엔진 상태.
pub(crate) enum Opened<'a> {
    /// 그 열쇠의 엔진.
    Engine(&'a mut DocEngine),
    /// 캐시에 그 열쇠가 없고 바이트도 오지 않았다(부른 쪽이 읽어 다시 보낸다).
    Miss,
    /// 열지 못했다(그 열쇠는 "못 엶"으로 기억).
    Failed(ErrorCode),
}

/// 엔진을 받아 답을 보내는 일. 답 보내기 길은 닫힘 안에 있다(패닉하면 길이 끊겨 부른 쪽이 안다).
/// 한 번 뽑아 두는 원본의 견주는 줄. 비어 있으면 아직 뽑는 중, `None`은 열 수 없었다.
#[derive(Default)]
pub(crate) struct Slot {
    rows: Mutex<Option<Option<Arc<Vec<String>>>>>,
    filled: Condvar,
}

pub(crate) type TextsSlot = Arc<Slot>;

impl Slot {
    fn lock(&self) -> MutexGuard<'_, Option<Option<Arc<Vec<String>>>>> {
        self.rows.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 처음 것만 남는다.
    pub fn set(&self, rows: Option<Arc<Vec<String>>>) {
        self.lock().get_or_insert(rows);
        self.filled.notify_all();
    }

    pub fn get(&self) -> Option<Option<Arc<Vec<String>>>> {
        self.lock().clone()
    }

    /// 채워지기를 `limit`까지 기다린다.
    pub fn wait(&self, limit: Duration) -> Option<Option<Arc<Vec<String>>>> {
        let (got, _) = self.filled.wait_timeout_while(self.lock(), limit, |r| r.is_none()).unwrap_or_else(|e| e.into_inner());
        got.clone()
    }
}

type Work = Box<dyn for<'a> FnOnce(Opened<'a>) + Send>;

/// 부른 쪽의 일. 한 번만 쓰므로 두 번 묻는 동안 공용 칸에 둔다(첫 물음이 "없음"이면 둘째가 꺼낸다).
type Once<T> = Arc<Mutex<Option<Box<dyn FnOnce(&mut DocEngine) -> Result<T, ErrorCode> + Send>>>>;

enum Job {
    /// 열쇠의 엔진으로 일 하나. `bytes`가 있으면 캐시에 없을 때 그것으로 연다.
    Run { key: PreviewKey, bytes: Option<Vec<u8>>, work: Work },
    /// 글 줄만 뽑는다(저장 알약의 수). 캐시에 같은 열쇠의 엔진이 있으면 그것에서 뽑고, 아니면 열어 뽑고 버린다.
    Texts { key: PreviewKey, bytes: Vec<u8>, slot: TextsSlot },
    /// 그 문서 것이면 엔진을 내린다.
    DropDoc(DocId),
    /// 시험용: 지금 캐시의 문서.
    #[cfg(any(test, feature = "testkit"))]
    EngineDoc(std::sync::mpsc::SyncSender<Option<DocId>>),
}

/// 스레드와 부른 쪽이 같이 보는 것.
#[derive(Default)]
struct Shared {
    /// 실제로 연(열기를 시도한) 횟수.
    opens: AtomicU64,
    /// 시험용: 다음 열기에서 패닉.
    panic_next: AtomicBool,
    /// 기다리는 한도(ms). 0이면 `PREVIEW_WAIT`.
    wait_ms: AtomicU64,
}

/// 캐시: 마지막 열쇠 하나와 그 엔진(또는 못 엶).
enum Cache {
    Empty,
    Open(PreviewKey, Box<DocEngine>),
    Failed(PreviewKey, ErrorCode),
}

impl Cache {
    fn key(&self) -> Option<&PreviewKey> {
        match self {
            Cache::Empty => None,
            Cache::Open(k, _) | Cache::Failed(k, _) => Some(k),
        }
    }
}

pub(crate) struct Preview {
    gate: OpenGate,
    hook: Option<OpenHook>,
    shared: Arc<Shared>,
    /// 스레드로 가는 길. 처음 쓸 때·스레드가 죽었을 때 띄운다. 놓으면 스레드가 끝난다.
    jobs: Mutex<Option<Sender<Job>>>,
    /// 마지막 열쇠의 견주는 문단 글(`history::diff::past_rows`).
    texts: Mutex<Option<(PreviewKey, Arc<Vec<String>>)>>,
}

impl Preview {
    /// 미리 보기를 만든다. 스레드는 처음 요청 때 띄운다. 열기 고리(시험용)는 문서 열기와 같은 것을
    /// `history:v{n}` 이름으로 부른다.
    pub fn start(gate: OpenGate, hook: Option<OpenHook>) -> Preview {
        Preview { gate, hook, shared: Arc::new(Shared::default()), jobs: Mutex::new(None), texts: Mutex::new(None) }
    }

    fn lock_jobs(&self) -> MutexGuard<'_, Option<Sender<Job>>> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 일을 보낸다. 스레드가 없거나 죽었으면 새로 띄워 다시 보낸다.
    fn send(&self, job: Job) -> Result<(), ErrorCode> {
        let mut jobs = self.lock_jobs();
        let job = match jobs.as_ref() {
            Some(tx) => match tx.send(job) {
                Ok(()) => return Ok(()),
                Err(e) => e.0,
            },
            None => job,
        };
        let tx = self.spawn()?;
        let sent = tx.send(job).map_err(|_| ErrorCode::EngineGone);
        *jobs = Some(tx);
        sent
    }

    fn spawn(&self) -> Result<Sender<Job>, ErrorCode> {
        let (tx, rx) = channel();
        let ctx = Thread { gate: self.gate.clone(), hook: self.hook.clone(), shared: self.shared.clone() };
        std::thread::Builder::new()
            .name("history-preview".into())
            .stack_size(WORKER_STACK_BYTES)
            .spawn(move || ctx.serve(rx))
            .map_err(|e| {
                eprintln!("빛글: 미리 보기 스레드를 만들지 못함: {e}");
                ErrorCode::EngineGone
            })?;
        Ok(tx)
    }

    pub fn wait(&self) -> Duration {
        match self.shared.wait_ms.load(Ordering::SeqCst) {
            0 => PREVIEW_WAIT,
            ms => Duration::from_millis(ms),
        }
    }

    /// 열쇠의 엔진으로 `f`를 돌린다. 캐시에 없을 때만 `bytes`를 불러 읽는다(부른 쪽 스레드에서).
    /// 열지 못했으면 `HISTORY_UNREADABLE`(또는 읽기의 오류), 기다림이 한도를 넘으면 `NOT_READY`.
    pub fn run<T: Send + 'static>(
        &self,
        key: PreviewKey,
        bytes: impl FnOnce() -> Result<Vec<u8>, ErrorCode>,
        f: impl FnOnce(&mut DocEngine) -> Result<T, ErrorCode> + Send + 'static,
    ) -> Result<T, ErrorCode> {
        let deadline = Instant::now() + self.wait();
        // 먼저 바이트 없이 묻는다.
        let f: Once<T> = Arc::new(Mutex::new(Some(Box::new(f))));
        match self.ask(key.clone(), None, f.clone(), deadline)? {
            Answer::Done(r) => r,
            Answer::Miss => {
                let bytes = bytes()?;
                match self.ask(key, Some(bytes), f, deadline)? {
                    Answer::Done(r) => r,
                    // 바이트를 보냈으니 없을 수 없다. 혹시 그래도 다시 묻지 않는다.
                    Answer::Miss => Err(ErrorCode::HistoryUnreadable),
                }
            }
        }
    }

    fn ask<T: Send + 'static>(
        &self,
        key: PreviewKey,
        bytes: Option<Vec<u8>>,
        f: Once<T>,
        deadline: Instant,
    ) -> Result<Answer<T>, ErrorCode> {
        let (tx, rx) = sync_channel(1);
        let work: Work = Box::new(move |opened: Opened<'_>| {
            let answer = match opened {
                Opened::Miss => Answer::Miss,
                Opened::Failed(code) => Answer::Done(Err(code)),
                Opened::Engine(engine) => {
                    let f = f.lock().unwrap_or_else(|e| e.into_inner()).take();
                    match f {
                        Some(f) => Answer::Done(f(engine)),
                        None => Answer::Done(Err(ErrorCode::HistoryUnreadable)),
                    }
                }
            };
            let _ = tx.send(answer);
        });
        self.send(Job::Run { key, bytes, work })?;
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(answer) => Ok(answer),
            Err(RecvTimeoutError::Timeout) => Err(ErrorCode::NotReady),
            // 일이 패닉했다(스레드가 그 열쇠를 못 엶으로 기억했다).
            Err(RecvTimeoutError::Disconnected) => Err(ErrorCode::HistoryUnreadable),
        }
    }

    /// 그 모습의 `page`쪽 SVG와 그 모습의 쪽 수. 쪽 그림은 문서 쪽 그림과 같은 길(`render_svg`)이다.
    pub fn page_svg(
        &self,
        key: PreviewKey,
        bytes: impl FnOnce() -> Result<Vec<u8>, ErrorCode>,
        page: u32,
    ) -> Result<(String, u32), ErrorCode> {
        self.run(key, bytes, move |e| {
            let count = e.page_count();
            let svg = e.render_svg(page).map_err(|err| err.code)?;
            Ok((svg.to_string(), count))
        })
    }

    /// 그 바이트의 견주는 줄(`history::diff::past_rows`)을 뽑아 `slot`에 넣는다. 한도까지 기다리고, 넘어도 스레드는 하던
    /// 일을 끝내 `slot`을 채운다(부른 쪽은 같은 원본을 다시 줄 세우지 않는다). 오류는 보내지 못했을 때만.
    pub fn texts_into(&self, key: PreviewKey, bytes: Vec<u8>, slot: TextsSlot) -> Result<(), ErrorCode> {
        self.send(Job::Texts { key, bytes, slot: slot.clone() })?;
        let _ = slot.wait(self.wait());
        Ok(())
    }

    /// 그 모습의 견주는 줄(구역 경계 줄 포함, `history::diff::past_rows`). 마지막 열쇠 하나는 부른 쪽에 둔다.
    pub fn para_texts(
        &self,
        key: PreviewKey,
        bytes: impl FnOnce() -> Result<Vec<u8>, ErrorCode>,
    ) -> Result<Arc<Vec<String>>, ErrorCode> {
        if let Some((k, texts)) = self.lock_texts().as_ref() {
            if *k == key {
                return Ok(texts.clone());
            }
        }
        let texts = self.run(key.clone(), bytes, |e| Ok(Arc::new(crate::history::diff::past_rows(e))))?;
        *self.lock_texts() = Some((key, texts.clone()));
        Ok(texts)
    }

    fn lock_texts(&self) -> MutexGuard<'_, Option<(PreviewKey, Arc<Vec<String>>)>> {
        self.texts.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 그 문서 것이면 엔진과 문단 글을 내린다(탭 닫기·`history_close`·되돌리기).
    pub fn drop_doc(&self, doc_id: &str) {
        {
            let mut texts = self.lock_texts();
            if texts.as_ref().is_some_and(|(k, _)| k.doc_id == doc_id) {
                *texts = None;
            }
        }
        let jobs = self.lock_jobs();
        if let Some(tx) = jobs.as_ref() {
            let _ = tx.send(Job::DropDoc(doc_id.to_string()));
        }
    }

    /// 스레드를 멈추게 한다(관리자 `Drop`). 기다리지 않는다: 하던 열기를 끝내고 엔진을 버린 뒤 끝난다.
    pub fn stop(&self) {
        self.lock_texts().take();
        self.lock_jobs().take();
    }

    #[cfg(any(test, feature = "testkit"))]
    pub fn opens_for_test(&self) -> u64 {
        self.shared.opens.load(Ordering::SeqCst)
    }

    #[cfg(any(test, feature = "testkit"))]
    pub fn panic_next_for_test(&self) {
        self.shared.panic_next.store(true, Ordering::SeqCst);
    }

    #[cfg(any(test, feature = "testkit"))]
    pub fn set_wait_for_test(&self, wait: Duration) {
        self.shared.wait_ms.store((wait.as_millis() as u64).max(1), Ordering::SeqCst);
    }

    /// 시험용: 지금 엔진을 든 문서(못 엶·빈 캐시는 `None`). 앞서 보낸 일이 끝난 뒤의 값이다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn engine_doc_for_test(&self) -> Option<DocId> {
        let (tx, rx) = sync_channel(1);
        if self.lock_jobs().as_ref().is_none_or(|j| j.send(Job::EngineDoc(tx)).is_err()) {
            return None;
        }
        rx.recv_timeout(PREVIEW_WAIT).ok().flatten()
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop();
    }
}

enum Answer<T> {
    Done(Result<T, ErrorCode>),
    Miss,
}

/// 스레드 쪽.
struct Thread {
    gate: OpenGate,
    hook: Option<OpenHook>,
    shared: Arc<Shared>,
}

impl Thread {
    fn serve(self, jobs: Receiver<Job>) {
        let mut cache = Cache::Empty;
        for job in jobs.iter() {
            match job {
                Job::Run { key, bytes, work } => self.run(&mut cache, key, bytes, work),
                Job::Texts { key, bytes, slot } => {
                    let rows = |engine: &DocEngine| {
                        catch_unwind(AssertUnwindSafe(|| crate::history::diff::past_rows(engine)))
                            .map_err(|_| ErrorCode::HistoryUnreadable)
                    };
                    let texts = match &cache {
                        Cache::Open(k, engine) if *k == key => rows(engine),
                        _ => {
                            // 엔진은 한 번에 하나: 캐시를 먼저 비운다(지난 모습을 보던 중이면 다음에 다시 연다).
                            release(&mut cache);
                            // 버리는 것까지 잡는 안에서 한다: 거기서 죽으면 이 스레드가 끝나고 빈 자리가 남는다.
                            self.open(&key, bytes).and_then(|engine| {
                                catch_unwind(AssertUnwindSafe(move || crate::history::diff::past_rows(&engine)))
                                    .map_err(|_| ErrorCode::HistoryUnreadable)
                            })
                        }
                    };
                    slot.set(texts.ok().map(Arc::new));
                }
                Job::DropDoc(doc_id) => {
                    if cache.key().is_some_and(|k| k.doc_id == doc_id) {
                        release(&mut cache);
                    }
                }
                #[cfg(any(test, feature = "testkit"))]
                Job::EngineDoc(reply) => {
                    let doc = match &cache {
                        Cache::Open(k, _) => Some(k.doc_id.clone()),
                        _ => None,
                    };
                    let _ = reply.send(doc);
                }
            }
        }
        release(&mut cache);
    }

    fn run(&self, cache: &mut Cache, key: PreviewKey, bytes: Option<Vec<u8>>, work: Work) {
        if cache.key() != Some(&key) {
            let Some(bytes) = bytes else {
                work(Opened::Miss);
                return;
            };
            // 엔진은 한 번에 하나: 옛것을 먼저 버리고 연다.
            release(cache);
            *cache = match self.open(&key, bytes) {
                Ok(engine) => Cache::Open(key, Box::new(engine)),
                Err(code) => Cache::Failed(key, code),
            };
        }
        match cache {
            Cache::Failed(_, code) => work(Opened::Failed(*code)),
            Cache::Open(_, engine) => {
                let engine: &mut DocEngine = engine;
                if catch_unwind(AssertUnwindSafe(|| work(Opened::Engine(engine)))).is_err() {
                    // 그리다 패닉: 엔진을 버리고 그 열쇠를 못 엶으로. 답 길은 닫힘과 함께 끊겼다.
                    eprintln!("빛글: 지난 모습을 그리는 중 패닉");
                    if let Cache::Open(k, _) = cache {
                        let k = k.clone();
                        release(cache);
                        *cache = Cache::Failed(k, ErrorCode::HistoryUnreadable);
                    }
                }
            }
            Cache::Empty => work(Opened::Failed(ErrorCode::HistoryUnreadable)),
        }
    }

    /// 믿지 않는 바이트를 연다. 실패·패닉은 `HISTORY_UNREADABLE`.
    fn open(&self, key: &PreviewKey, bytes: Vec<u8>) -> Result<DocEngine, ErrorCode> {
        self.shared.opens.fetch_add(1, Ordering::SeqCst);
        let permit = self.gate.acquire();
        let result = catch_unwind(AssertUnwindSafe(|| {
            if let Some(hook) = &self.hook {
                hook(&format!("history:v{}", key.version));
            }
            if self.shared.panic_next.swap(false, Ordering::SeqCst) {
                panic!("시험: 미리 보기 열기 패닉");
            }
            super::source::open(key.open_as, bytes, key.folder.as_deref()).map(|(e, _)| e)
        }));
        drop(permit);
        match result {
            Ok(Ok(engine)) => Ok(engine),
            Ok(Err(e)) => {
                eprintln!("빛글: 지난 모습 {}을 열지 못함: {:?} ({})", key.version, e.code, e.detail);
                Err(ErrorCode::HistoryUnreadable)
            }
            Err(_) => {
                eprintln!("빛글: 지난 모습 {}을 여는 중 패닉", key.version);
                Err(ErrorCode::HistoryUnreadable)
            }
        }
    }
}

/// 캐시를 비운다. 망가진 엔진의 drop이 다시 패닉해도 스레드 밖으로 내보내지 않는다.
fn release(cache: &mut Cache) {
    let old = std::mem::replace(cache, Cache::Empty);
    let _ = catch_unwind(AssertUnwindSafe(move || drop(old)));
}
