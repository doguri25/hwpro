//! 문서 관리자. 열린 문서 목록과 문서마다의 작업 스레드를 가진다.
//!
//! - 모든 메서드는 짧게 잠그고 바로 돌아온다. 오래 걸리는 일(읽기·조판·그리기·편집)은 작업 스레드가 한다.
//!   `render_svg`와 편집·질의 메서드(`edit`, `hit` 등)만 그 문서의 작업 스레드 답을 기다린다(잠금은 놓고 기다린다).
//! - 같은 문서에 몰린 요청은 보낸 순서대로 한다. 무엇을 먼저 그릴지(보이는 쪽 우선, 낡은 요청 버리기)는
//!   화면부 `renderQueue`(T9)가 정한다. 핵심부는 닫힌 문서에 남은 요청을 그리지 않고 `UnknownDoc`으로 답한다.
//! - 닫기는 기다리지 않는다. 여는 중이면 취소 표시만 하고(rhwp에 취소가 없다, 정할 것 C1) 목록에서 바로 뺀다.
//!   스레드 손잡이는 모아 두었다가 끝난 것부터 거둔다(join).

pub mod gate;
pub mod worker;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub use gate::{OpenGate, OpenPermit, OPEN_SLOTS};
pub use worker::{OpenHook, WORKER_STACK_BYTES};

use crate::fsio::{self, FileIdentity};
use crate::protocol::{
    Caret, CaretRect, CmdError, DocId, DocStatus, DocSummary, EditCmd, EditResult, ErrorCode,
    Motion, Moved, OpenStage, PageBox, SaveState, Selection, TextPos,
};
use worker::{AliveGuard, DocShared, Job, Phase, Reply, Source, WorkerSpec};

pub struct DocManager {
    inner: Mutex<Inner>,
    gate: OpenGate,
    hook: Option<OpenHook>,
    alive: Arc<AtomicUsize>,
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    /// 연 순서.
    docs: Vec<Entry>,
    /// 닫은 문서의 스레드. 끝난 것부터 거둔다.
    retired: Vec<JoinHandle<()>>,
}

struct Entry {
    id: DocId,
    name: String,
    identity: Option<FileIdentity>,
    /// 연 파일의 정규화 경로. 같은 파일 가리기에서 그 파일이 아직 그대로인지 다시 볼 때만 쓴다.
    /// 화면부로 보내는 값(`DocSummary` 등)에는 넣지 않는다.
    canonical: Option<PathBuf>,
    started: Instant,
    shared: Arc<DocShared>,
    /// 작업 스레드로 가는 길. 놓으면 스레드가 끝난다. 스레드가 없으면(열기 전 실패) `None`.
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Entry {
    fn summary(&self, existing: bool) -> DocSummary {
        let (format, status) = match self.shared.phase() {
            Phase::Opening(stage) => (
                None,
                DocStatus::Opening {
                    elapsed_ms: self.started.elapsed().as_millis().min(u64::MAX as u128) as u64,
                    stage,
                },
            ),
            Phase::Ready { format, pages, revision, editable } => (
                Some(format),
                DocStatus::Ready {
                    page_count: pages.len() as u32,
                    revision,
                    editable,
                    // 저장 상태·원본 보관은 T9가 채운다.
                    save: SaveState::Saved,
                    original_kept: false,
                },
            ),
            Phase::Failed(code) => (None, DocStatus::Failed { error: CmdError::new(code) }),
        };
        DocSummary { doc_id: self.id.clone(), name: self.name.clone(), format, status, existing }
    }
}

impl Default for DocManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DocManager {
    pub fn new() -> Self {
        Self::build(None)
    }

    /// 시험용: 열기 직전(읽기 뒤, rhwp 조판 앞)에 문서 이름으로 `hook`을 부른다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn with_open_hook(hook: OpenHook) -> Self {
        Self::build(Some(hook))
    }

    fn build(hook: Option<OpenHook>) -> Self {
        DocManager {
            inner: Mutex::new(Inner::default()),
            gate: OpenGate::new(OPEN_SLOTS),
            hook,
            alive: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // 잠금 안에서는 패닉할 일을 하지 않는다. 혹시 독이 들어도 목록은 쓸 수 있다.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 파일을 연다. 바로 돌아온다: 여는 중(`Opening`), 이미 열린 같은 파일(`existing: true`),
    /// 또는 경로가 틀렸으면 `Failed`. 실패한 문서도 화면이 닫을 때까지 목록에 남는다.
    pub fn open_path(&self, path: &Path) -> DocSummary {
        let (canonical, identity, name) = match fsio::identify(path) {
            Ok(found) => found,
            Err(code) => return self.add_failed(fsio::display_name(path, path), code),
        };
        let mut inner = self.lock();
        inner.reap();
        // 같은 파일은 식별자((장치, inode), 크기, 수정 시각)로 가린다. 실패한 문서는 다시 열 수 있게
        // 가리지 않는다. 식별자가 같아도 그 문서가 기억하는 경로를 다시 stat해 식별자가 여전히
        // 같을 때만 기존 문서로 본다: 지워진 파일의 inode를 다시 받은 다른 파일이거나 내용이
        // 바뀐 파일이면 새로 연다.
        if let Some(e) = inner.docs.iter().find(|e| {
            e.identity == Some(identity)
                && !matches!(e.shared.phase(), Phase::Failed(_))
                && e.canonical.as_deref().and_then(fsio::current_identity) == Some(identity)
        }) {
            return e.summary(true);
        }
        self.start(&mut inner, name, Some((identity, canonical.clone())), Source::Path(canonical))
    }

    /// 바이트로 연다(시험·개발용). 같은 파일 가리기를 하지 않는다.
    pub fn open_bytes(&self, name: &str, bytes: Vec<u8>) -> DocSummary {
        let mut inner = self.lock();
        inner.reap();
        self.start(&mut inner, name.to_string(), None, Source::Bytes(bytes))
    }

    /// 연 순서대로.
    pub fn list(&self) -> Vec<DocSummary> {
        self.lock().docs.iter().map(|e| e.summary(false)).collect()
    }

    pub fn status(&self, id: &str) -> Result<DocSummary, ErrorCode> {
        Ok(self.lock().find(id)?.summary(false))
    }

    /// 쪽 상자들. 작업 스레드를 기다리지 않는다(준비될 때와 문서가 바뀔 때마다 작업 스레드가 적어 둔 사본).
    /// 여는 중이면 `NotReady`, 실패한 문서면 그 실패 code.
    pub fn pages(&self, id: &str) -> Result<Vec<PageBox>, ErrorCode> {
        match self.lock().find(id)?.shared.phase() {
            Phase::Ready { pages, .. } => Ok(pages),
            Phase::Opening(_) => Err(ErrorCode::NotReady),
            Phase::Failed(code) => Err(code),
        }
    }

    /// 쪽 SVG. 그 문서의 작업 스레드에 보내고 답을 기다린다(다른 문서·다른 명령은 막지 않는다).
    pub fn render_svg(&self, id: &str, page: u32) -> Result<Arc<str>, ErrorCode> {
        self.render_svg_rev(id, page).map(|(svg, _)| svg)
    }

    /// 쪽 SVG와 그 쪽을 그릴 때의 수정 번호(`page_svg`의 `rev`).
    pub fn render_svg_rev(&self, id: &str, page: u32) -> Result<(Arc<str>, u64), ErrorCode> {
        self.call(id, Some(page), |reply| Job::Svg(page, reply))
    }

    // ---- M2 편집·질의. 모두 그 문서의 작업 스레드에서 차례로 한다. ----

    /// 편집 요청 하나(배치 하나). 고칠 수 없는 문서면 `NotEditable`.
    pub fn edit(&self, id: &str, cmds: Vec<EditCmd>) -> Result<EditResult, ErrorCode> {
        self.call(id, None, |reply| Job::Edit { cmds, reply })
    }

    /// 되돌리기. 할 것이 없으면 `None`.
    pub fn undo(&self, id: &str) -> Result<Option<EditResult>, ErrorCode> {
        self.call(id, None, Job::Undo)
    }

    /// 다시 하기. 할 것이 없으면 `None`.
    pub fn redo(&self, id: &str) -> Result<Option<EditResult>, ErrorCode> {
        self.call(id, None, Job::Redo)
    }

    /// 조합 중 글을 문서에 임시로 넣는다(`""`이면 취소).
    pub fn compose(&self, id: &str, at: TextPos, text: String) -> Result<EditResult, ErrorCode> {
        self.call(id, None, |reply| Job::Compose { at, text, reply })
    }

    /// 쪽 좌표를 글 위치로. 없는 쪽이면 `PageOutOfRange`.
    pub fn hit(&self, id: &str, page: u32, x: f32, y: f32) -> Result<Option<Caret>, ErrorCode> {
        self.call(id, Some(page), |reply| Job::Hit { page, x, y, reply })
    }

    pub fn caret(&self, id: &str, pos: TextPos) -> Result<Option<CaretRect>, ErrorCode> {
        self.call(id, None, |reply| Job::Caret { pos, reply })
    }

    pub fn select(&self, id: &str, anchor: TextPos, focus: TextPos) -> Result<Selection, ErrorCode> {
        self.call(id, None, |reply| Job::Select { anchor, focus, reply })
    }

    pub fn move_caret(
        &self,
        id: &str,
        pos: TextPos,
        motion: Motion,
        preferred_x: Option<f32>,
    ) -> Result<Moved, ErrorCode> {
        self.call(id, None, |reply| Job::Move { pos, motion, preferred_x, reply })
    }

    pub fn text(&self, id: &str, from: TextPos, to: TextPos) -> Result<String, ErrorCode> {
        self.call(id, None, |reply| Job::Text { from, to, reply })
    }

    /// 닫는다. 기다리지 않는다. 여는 중이면 결과를 버리게 하고, 준비된 문서면 스레드를 끝낸다.
    /// 줄에 남은 그리기 요청은 그리지 않고 `UnknownDoc`으로 답한다.
    pub fn close(&self, id: &str) -> Result<(), ErrorCode> {
        let mut inner = self.lock();
        let pos = inner.docs.iter().position(|e| e.id == id).ok_or(ErrorCode::UnknownDoc)?;
        let entry = inner.docs.remove(pos);
        entry.shared.close();
        drop(entry.jobs);
        if let Some(handle) = entry.thread {
            inner.retired.push(handle);
        }
        inner.reap();
        Ok(())
    }

    /// 열기가 끝나거나(준비·실패) `timeout`이 지날 때까지 기다리고 그때의 요약을 준다.
    /// 기다리는 동안 닫히면 `UnknownDoc`. 시간이 다 되면 여는 중 요약을 그대로 준다.
    pub fn wait_settled(&self, id: &str, timeout: Duration) -> Result<DocSummary, ErrorCode> {
        let shared = self.lock().find(id)?.shared.clone();
        shared.wait_settled(timeout);
        if shared.is_closed() {
            return Err(ErrorCode::UnknownDoc);
        }
        self.status(id)
    }

    /// 살아 있는 작업 스레드 수(닫혔지만 rhwp 조판이 끝나지 않은 스레드 포함).
    pub fn worker_count(&self) -> usize {
        self.alive.load(Ordering::SeqCst)
    }

    /// 시험용: 작업 스레드 안에서 패닉을 일으킨다. 그 문서는 `Failed{EnginePanic}`이 된다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn panic_for_test(&self, id: &str) -> Result<(), ErrorCode> {
        self.call(id, None, Job::PanicForTest)
    }

    /// 시험용: 그 문서 엔진의 쪽 캐시 상태(다듬은 횟수, 캐시에 남은 양).
    #[cfg(any(test, feature = "testkit"))]
    #[doc(hidden)]
    pub fn cache_stats_for_test(&self, id: &str) -> Result<crate::engine::CacheStats, ErrorCode> {
        self.call(id, None, Job::CacheStatsForTest)
    }

    /// 시험용: 그 문서의 작업 스레드를 붙잡는다. 돌아왔을 때 작업 스레드는 걸쇠 안에 있다.
    /// `WorkerLatch::release`나 걸쇠를 버리면 풀린다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn block_worker_for_test(&self, id: &str) -> Result<WorkerLatch, ErrorCode> {
        let (sender, shared) = self.ready_sender(id, None)?;
        let (entered_tx, entered_rx) = sync_channel(1);
        let (release_tx, release_rx) = channel();
        shared.queued.fetch_add(1, Ordering::SeqCst);
        if sender.send(Job::BlockForTest { entered: entered_tx, release: release_rx }).is_err() {
            shared.queued.fetch_sub(1, Ordering::SeqCst);
            return Err(gone_code(&shared));
        }
        entered_rx.recv().map_err(|_| gone_code(&shared))?;
        Ok(WorkerLatch { release: release_tx })
    }

    /// 시험용: 보냈지만 작업 스레드가 아직 꺼내지 않은 작업 수. 없는 문서는 0.
    #[cfg(any(test, feature = "testkit"))]
    pub fn queued_jobs_for_test(&self, id: &str) -> usize {
        self.lock().find(id).map(|e| e.shared.queued.load(Ordering::SeqCst)).unwrap_or(0)
    }

    /// 시험용: 닫은 문서의 스레드가 모두 끝날 때까지 기다린다(join).
    /// 여는 중에 닫은 문서는 rhwp가 돌아와야 끝나므로 시험이 고리를 먼저 풀어야 한다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn join_closed_for_test(&self) {
        let handles = std::mem::take(&mut self.lock().retired);
        for h in handles {
            let _ = h.join();
        }
    }

    fn start(
        &self,
        inner: &mut Inner,
        name: String,
        identity: Option<(FileIdentity, PathBuf)>,
        source: Source,
    ) -> DocSummary {
        inner.next_id += 1;
        let id = format!("d{}", inner.next_id);
        let shared = Arc::new(DocShared::new(Phase::Opening(OpenStage::Queued)));
        let (tx, rx) = channel();
        let spec = WorkerSpec {
            id: id.clone(),
            name: name.clone(),
            source,
            shared: shared.clone(),
            gate: self.gate.clone(),
            hook: self.hook.clone(),
            jobs: rx,
            alive: AliveGuard::new(&self.alive),
        };
        let (jobs, thread) = match worker::spawn(spec) {
            Ok(handle) => (Some(tx), Some(handle)),
            Err(e) => {
                eprintln!("빛글: 문서 {id}의 작업 스레드를 만들지 못함: {e}");
                shared.set(Phase::Failed(ErrorCode::EngineGone));
                (None, None)
            }
        };
        let (identity, canonical) = match identity {
            Some((identity, canonical)) => (Some(identity), Some(canonical)),
            None => (None, None),
        };
        let entry =
            Entry { id, name, identity, canonical, started: Instant::now(), shared, jobs, thread };
        let summary = entry.summary(false);
        inner.docs.push(entry);
        summary
    }

    fn add_failed(&self, name: String, code: ErrorCode) -> DocSummary {
        let mut inner = self.lock();
        inner.reap();
        inner.next_id += 1;
        let entry = Entry {
            id: format!("d{}", inner.next_id),
            name,
            identity: None,
            canonical: None,
            started: Instant::now(),
            shared: Arc::new(DocShared::new(Phase::Failed(code))),
            jobs: None,
            thread: None,
        };
        let summary = entry.summary(false);
        inner.docs.push(entry);
        summary
    }

    /// 준비된 문서의 작업 스레드로 가는 길. `page`가 있으면 범위도 본다.
    fn ready_sender(
        &self,
        id: &str,
        page: Option<u32>,
    ) -> Result<(Sender<Job>, Arc<DocShared>), ErrorCode> {
        let inner = self.lock();
        let entry = inner.find(id)?;
        match entry.shared.phase() {
            Phase::Ready { pages, .. } => {
                if page.is_some_and(|p| p as usize >= pages.len()) {
                    return Err(ErrorCode::PageOutOfRange);
                }
            }
            Phase::Opening(_) => return Err(ErrorCode::NotReady),
            Phase::Failed(code) => return Err(code),
        }
        let sender = entry.jobs.clone().ok_or(ErrorCode::EngineGone)?;
        Ok((sender, entry.shared.clone()))
    }

    /// 작업 하나를 보내고 답을 기다린다. 잠금은 보내기 전에 놓는다.
    fn call<T>(
        &self,
        id: &str,
        page: Option<u32>,
        make: impl FnOnce(Reply<T>) -> Job,
    ) -> Result<T, ErrorCode> {
        let (sender, shared) = self.ready_sender(id, page)?;
        let (reply, answer) = sync_channel(1);
        shared.queued.fetch_add(1, Ordering::SeqCst);
        if sender.send(make(reply)).is_err() {
            shared.queued.fetch_sub(1, Ordering::SeqCst);
            return Err(gone_code(&shared));
        }
        drop(sender);
        match answer.recv() {
            Ok(result) => result.map_err(|e| e.code),
            Err(_) => Err(gone_code(&shared)),
        }
    }
}

impl Inner {
    fn find(&self, id: &str) -> Result<&Entry, ErrorCode> {
        self.docs.iter().find(|e| e.id == id).ok_or(ErrorCode::UnknownDoc)
    }

    /// 끝난 스레드를 거둔다. 끝난 스레드의 join은 기다리지 않는다.
    fn reap(&mut self) {
        let mut i = 0;
        while i < self.retired.len() {
            if self.retired[i].is_finished() {
                let _ = self.retired.swap_remove(i).join();
            } else {
                i += 1;
            }
        }
    }
}

/// 작업 스레드가 답 없이 사라졌을 때 무엇이라 답할지. 닫혔으면 `UnknownDoc`,
/// 패닉 등으로 실패했으면 그 code, 그 밖은 `EngineGone`.
fn gone_code(shared: &DocShared) -> ErrorCode {
    if shared.is_closed() {
        return ErrorCode::UnknownDoc;
    }
    match shared.phase() {
        Phase::Failed(code) => code,
        _ => ErrorCode::EngineGone,
    }
}

impl Drop for DocManager {
    /// 남은 문서의 작업을 멈추게 한다. 스레드는 기다리지 않는다(느린 열기가 앱 종료를 막지 않게).
    fn drop(&mut self) {
        for e in &self.lock().docs {
            e.shared.close();
        }
    }
}

/// 시험용 걸쇠. 놓거나 버리면 작업 스레드가 풀린다.
#[cfg(any(test, feature = "testkit"))]
pub struct WorkerLatch {
    release: Sender<()>,
}

#[cfg(any(test, feature = "testkit"))]
impl WorkerLatch {
    pub fn release(self) {
        let _ = self.release.send(());
    }
}
