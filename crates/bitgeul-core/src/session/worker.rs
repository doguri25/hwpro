//! 문서 하나에 작업 스레드 하나. 스레드가 `DocEngine`을 혼자 가진다(rhwp `DocumentCore`는 Sync가 아니다).
//!
//! 흐름: 열기 자리 받기 → 읽기(`Reading`) → 조판(`Layout`, `DocEngine::open_owned`) → 자리 돌려주기 →
//! `Ready`로 바꾸고 `Job` 수신 고리. 열기와 작업 하나하나를 `catch_unwind`로 감싼다.
//! 문서를 바꾸는 작업(편집·되돌리기·조합)과 찾기(조합을 비우거나 보기만으로 바뀔 수 있다)가 끝나면 수정 번호가 바뀌었을 때 `Ready`(쪽 상자·수정 번호)를 새로 적는다.
//! 패닉하면 그 문서만 `Failed{EnginePanic}`이 되고 엔진을 버리고 스레드가 끝난다.
//! 스택 넘침은 `catch_unwind`로 못 잡으므로 스택을 크게 잡는다(`WORKER_STACK_BYTES`).
//!
//! 저장(T9): 문서를 바꾸는 작업 뒤에 `SaveDoc`에 수정 번호를 적고 일정 스레드를 깨운다. `ExportForSave`가 오면
//! 저장 자리를 판정하고 한 벌을 내보내 저장 스레드로 넘긴다(저장이 끝나기를 기다리지 않는다).
//! `Finish`(닫기)가 오면 조합 칸을 비우고 남은 저장을 넘긴 뒤 끝난다. 스레드가 끝나기 전에 넘긴 저장이 모두
//! 끝나기를 기다렸다가 `finished`를 적는다(같은 파일을 다시 여는 문서와 `join`이 이것을 기다린다).
//! 이름 없는 문서(M3f)에 지우기 표시가 있으면 `finished`를 적고 잠금을 놓은 뒤 그 파일을 지운다
//! (마지막 쓰기가 끝난 뒤라 늦은 자동 저장이 다시 만들지 않는다).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::ai::off::Side;
use crate::engine::{Brush, Cells, DocEngine, EngineError, Rich};
use crate::fsio;
use crate::history;
use crate::protocol::{
    Caret, CaretAt, CaretSpot, CheckResult, DocFormat, Dropped, EditCmd, EditResult, Editability, ErrorCode, FindOptions, FindRange, FindRects,
    DocBookmarks, DocCatalog, DocDues, DocMemos, DocSource, DocTables, LinkAt, FindResult, FormatState, HistoryDiff, HistorySource, MarginKind, Motion, Moved, NoEndnote, NoMemo, NoNote, OpenStage, PageBox, PageNumberState, PagePictures, PageSetup, PicInfo,
    Selection, SlotAt, TextPos, ZoneInfo, CellRange, TableRef,
};

use super::gate::OpenGate;
use super::source::{OpenAs, SourceKind};
use super::save::{export_job, Dest, SaveCtx, SaveDoc, SaveFail, SaveReply, SaveTicket, CLOSE_WAIT};

/// 작업 스레드 스택(64MiB). rhwp는 표 안 표 같은 깊은 구조를 재귀로 연다. 가상 주소만 잡고 실제로는 쓴 만큼만 든다.
pub const WORKER_STACK_BYTES: usize = 64 * 1024 * 1024;

/// 작업 하나의 답. 용량 1이라 작업 스레드가 답을 놓고 바로 다음 일로 간다.
pub(crate) type Reply<T> = SyncSender<Result<T, EngineError>>;

/// 열기 직전에 문서 이름으로 불리는 고리(시험용 지연·패닉). 배포 길에서는 늘 `None`이다.
pub type OpenHook = Arc<dyn Fn(&str) + Send + Sync>;

/// 앱에 실린 글꼴을 읽는 자리와, PDF를 만드는 동안 풀어 둘 캐시 폴더.
pub(super) type DocFontsAt = (Arc<dyn crate::docfonts::FontFiles>, PathBuf);

pub(crate) enum Job {
    /// 쪽 SVG와 그릴 때의 수정 번호.
    Svg(u32, Reply<(Arc<str>, u64)>),
    Edit { cmds: Vec<EditCmd>, caret: Option<CaretSpot>, reply: Reply<EditResult> },
    Undo { caret: Option<CaretSpot>, reply: Reply<Option<EditResult>> },
    Redo { caret: Option<CaretSpot>, reply: Reply<Option<EditResult>> },
    Compose { at: TextPos, after: Option<u32>, text: String, reply: Reply<EditResult> },
    Hit { page: u32, x: f32, y: f32, reply: Reply<Option<Caret>> },
    Caret { pos: TextPos, after: Option<u32>, reply: Reply<Option<CaretAt>> },
    Select { anchor: TextPos, focus: TextPos, reply: Reply<Selection> },
    Move { pos: TextPos, after: Option<u32>, motion: Motion, preferred_x: Option<f32>, extend: bool, reply: Reply<Moved> },
    Text { from: TextPos, to: TextPos, reply: Reply<String> },
    /// 찾기(M3b). 조합 칸을 비우거나 기준을 만들다 보기만으로 바뀔 수 있어 편집처럼 상태를 새로 적는다.
    Find { query: String, options: FindOptions, skip: u32, reply: Reply<FindResult> },
    /// 그림 올리기(M3c). 그림 표에만 담고 문서는 바꾸지 않는다.
    PutPicture { bytes: Vec<u8>, reply: Reply<PicInfo> },
    /// 쪽 그림 목록(M3c). 병합 기준을 먼저 만들 수 있어(못 만들면 보기만으로 바뀐다) 상태를 새로 적는다.
    Pictures { pages: Vec<u32>, reply: Reply<PagePictures> },
    Tables { pages: Vec<u32>, reply: Reply<DocTables> },
    /// 지금 모양 값(M3d). 병합 기준을 먼저 만들 수 있어(못 만들면 보기만으로 바뀐다) 상태를 새로 적는다.
    FormatState { start: TextPos, end: TextPos, reply: Reply<FormatState> },
    /// 서식 뜨기. 문서를 바꾸지 않는다.
    CopyFormat { start: TextPos, end: TextPos, reply: Reply<Brush> },
    /// 고른 글을 모양까지 뜨기. 수정 번호가 `revision`이 아니면 뜨지 않는다. 문서를 바꾸지 않는다.
    CopyRich { revision: u64, from: TextPos, to: TextPos, reply: Reply<Option<(Rich, String, Dropped)>> },
    CopyCells { revision: u64, table: TableRef, range: CellRange, reply: Reply<Option<(Cells, Dropped)>> },
    PageNumber { page: u32, reply: Reply<PageNumberState> },
    Zone { page: u32, which: MarginKind, at: Option<(f32, f32)>, reply: Reply<ZoneInfo> },
    PageSetup { page: u32, reply: Reply<PageSetup> },
    /// 문서 카탈로그(M3d). hwpx는 병합 기준을 먼저 만들 수 있어 상태를 새로 적는다.
    Catalog(Reply<DocCatalog>),
    /// 공문 표기 검사(K1). 찾기와 같은 까닭으로 상태를 새로 적는다.
    Check(Reply<CheckResult>),
    Memos(Reply<DocMemos>),
    Bookmarks(Reply<DocBookmarks>),
    Dues(Reply<DocDues>),
    /// 마크다운 원문 보기.
    Source(Reply<DocSource>),
    Slot { from: Option<TextPos>, start: Option<TextPos>, back: bool, empty: bool, enter: bool, reply: Reply<Option<SlotAt>> },
    LinkAt { page: u32, x: f32, y: f32, reply: Reply<Option<LinkAt>> },
    /// 찾은 곳 네모(M3b). 문서를 바꾸지 않는다.
    FindRects { ranges: Vec<FindRange>, pages: Option<(u32, u32)>, reply: Reply<FindRects> },
    /// 지난 모습의 견주는 줄과 지금 문서를 견준다(M3g). 문서를 바꾸지 않는다. 답의 `version`은 부른 쪽이 채운다.
    HistoryDiff { past: Arc<Vec<String>>, reply: Reply<HistoryDiff> },
    /// 받은 원본의 줄과 지금 글의 다른 문단 수(저장 알약). 답은 (수정 번호, 수). 문서를 바꾸지 않는다.
    HistoryCount { past: Arc<Vec<String>>, reply: Reply<(u64, Option<u32>)> },
    /// 저장할 한 벌을 내보내 저장 스레드로 넘긴다. `force`면 조합 칸을 먼저 비운다(닫기·종료·되돌리기·다른 곳에 저장).
    ExportForSave { ticket: SaveTicket, dest: Dest, force: bool, reply: Option<SaveReply> },
    /// 마지막 작업. `save`면 조합 칸을 비우고 남은 저장을 넘긴 뒤 끝난다.
    Finish { save: bool },
    /// 돌아가기·되돌리기(M3g)가 옛 스레드를 물리기 전에 보낸다. 지금 수정 번호가 `saved`(저장한 것)이고 조합 중이
    /// 아니면 봉하고 `true`: 그 뒤 이 스레드는 `Finish` 말고 모든 일(편집 포함)을 `NotReady`로 거절한다.
    /// 그 사이 편집이 있었으면 봉하지 않고 `false`(문서는 그대로 쓴다).
    Seal { saved: u64, reply: SyncSender<bool> },
    /// 불러오기가 새 파일을 확인하는 동안의 잠깐 멈춤. 지금 수정 번호가 `saved`이고 조합 중이 아니면 `true`: 그때부터
    /// `Resume`까지 편집·조합·되돌리기만 `NotReady`로 거절한다(그리기와 읽기는 그대로). 아니면 `false`(멈추지 않는다).
    Pause { saved: u64, reply: SyncSender<bool> },
    /// `Pause`가 `true`를 낸(또는 낼) 것 하나를 푼다.
    Resume,
    #[cfg(any(test, feature = "testkit"))]
    PanicForTest(Reply<()>),
    /// 시험용: 쪽 캐시 상태를 읽는다.
    #[cfg(any(test, feature = "testkit"))]
    CacheStatsForTest(Reply<crate::engine::CacheStats>),
    /// 시험용 걸쇠: 들어왔다고 알리고 풀어 줄 때까지(또는 걸쇠가 버려질 때까지) 작업 스레드를 붙잡는다.
    #[cfg(any(test, feature = "testkit"))]
    BlockForTest { entered: SyncSender<()>, release: Receiver<()> },
    /// 시험용: 작업 스레드 안에서 엔진을 직접 만진다(기준 바꿔 넣기 등).
    #[cfg(any(test, feature = "testkit"))]
    EngineForTest(Box<dyn FnOnce(&mut DocEngine) + Send>, Reply<()>),
    /// PDF 만들기(첫 바퀴 B1). `fonts`는 앱에 실린 글꼴을 읽는 자리와 그것을 풀어 둘 캐시 폴더. `range`는 쪽 범위 글(`None`·빈 글이면 모든 쪽, `pages_range::parse`).
    /// 지금 엔진의 문서(저장하지 않은 고침 포함)를 그린다. 문서·수정 번호·저장 상태를 바꾸지 않는다.
    ExportPdf { range: Option<String>, fonts: Option<DocFontsAt>, reply: Reply<crate::engine::pdf::PdfOut> },
    /// 사본 저장: 지금 문서의 저장 한 벌만 뜬다. 저장 상태·저장 자리·보관은 건드리지 않는다.
    ExportCopy(Reply<super::source::SaveBody>),
    /// 다른 형식으로 저장: 바꿀 것 한 벌과 수정 번호. 고칠 수 없는 문서는 옛 형식만 된다.
    ExportConvert(Reply<(u64, super::convert::Body)>),
    /// AI에 보낼 것을 짠다(`ai_prep::prepare`). 통신은 없다.
    AiPrepare { ask: super::AiAsk, reply: Reply<super::ai_prep::Prepared> },
    /// 받은 공문 정리에 보낼 문서 글을 짠다(`ai_prep::letter`). 통신은 없고 문서를 바꾸지 않는다.
    /// 양식의 빈칸과, 붙여 넣은 자료에서 규칙이 찾은 값(`ai_prep::sheet`).
    FormSheet { text: String, reply: Reply<(crate::form::FormSheet, Vec<bool>)> },
    AiLetter(Reply<(u64, Result<super::ai_prep::Letter, super::ai_prep::NotFound>)>),
    /// 글을 읽은 뒤(`revision`) 문서가 그대로인가. 바뀌었거나 조합하는 중이면 `AI_STALE`. 문서를 바꾸지 않는다.
    AiFresh { revision: u64, reply: Reply<()> },
    /// AI 제안 가운데 문서가 받을 수 있는 것과 뺀 수(`ai_fit::fit`). `revision`은 글을 읽을 때의 수정 번호다. 문서를 바꾸지 않는다.
    AiFit { changes: Vec<crate::ai::SuggestChange>, revision: u64, reply: Reply<(Vec<crate::ai::SuggestChange>, u32)> },
}

impl Job {
    /// 일을 하지 않고 오류로 답한다(닫힌 문서에 남은 낡은 요청).
    fn refuse(self, code: ErrorCode) {
        let err = || EngineError::new(code, "닫힌 문서의 요청");
        match self {
            Job::Svg(_, reply) => {
                let _ = reply.send(Err(err()));
            }
            Job::Edit { reply, .. } | Job::Compose { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Undo { reply, .. } | Job::Redo { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Hit { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Caret { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Select { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Move { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Text { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Find { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Check(reply) => {
                let _ = reply.send(Err(err()));
            }
            Job::Bookmarks(reply) => {
                let _ = reply.send(Err(err()));
            }
            Job::Memos(reply) => {
                let _ = reply.send(Err(err()));
            }
            Job::Dues(reply) => {
                let _ = reply.send(Err(err()));
            }
            Job::Source(reply) => {
                let _ = reply.send(Err(err()));
            }
            Job::Slot { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::LinkAt { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::FindRects { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::HistoryDiff { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::HistoryCount { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::FormatState { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::CopyFormat { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::CopyRich { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::CopyCells { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::PageNumber { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Zone { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::PageSetup { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Catalog(reply) => {
                let _ = reply.send(Err(err()));
            }
            Job::PutPicture { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Pictures { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::Tables { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::ExportForSave { ticket, reply, .. } => {
                drop(ticket);
                if let Some(reply) = reply {
                    let _ = reply.send(Err(SaveFail::Gone));
                }
            }
            Job::Finish { .. } => {}
            Job::Seal { reply, .. } | Job::Pause { reply, .. } => {
                let _ = reply.send(false);
            }
            Job::Resume => {}
            #[cfg(any(test, feature = "testkit"))]
            Job::PanicForTest(reply) => {
                let _ = reply.send(Err(err()));
            }
            #[cfg(any(test, feature = "testkit"))]
            Job::CacheStatsForTest(reply) => {
                let _ = reply.send(Err(err()));
            }
            #[cfg(any(test, feature = "testkit"))]
            Job::BlockForTest { .. } => {}
            #[cfg(any(test, feature = "testkit"))]
            Job::EngineForTest(_, reply) => {
                let _ = reply.send(Err(err()));
            }
            Job::AiPrepare { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::AiFit { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::FormSheet { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::AiLetter(reply) => {
                let _ = reply.send(Err(err()));
            }
            Job::AiFresh { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::ExportPdf { reply, .. } => {
                let _ = reply.send(Err(err()));
            }
            Job::ExportCopy(reply) => {
                let _ = reply.send(Err(err()));
            }
            Job::ExportConvert(reply) => {
                let _ = reply.send(Err(err()));
            }
        }
    }
}

/// 문서 상태. 작업 스레드가 바꾸고 관리자가 읽는다.
#[derive(Debug, Clone)]
pub(crate) enum Phase {
    Opening(OpenStage),
    /// 쪽 상자·수정 번호는 엔진 값의 사본이다. 문서가 바뀌면 작업 스레드가 새로 적는다.
    Ready { format: DocFormat, pages: Vec<PageBox>, revision: u64, editable: Editability },
    Failed(ErrorCode),
}

impl Phase {
    fn ready(engine: &DocEngine, side: &SaveSide) -> Phase {
        Phase::Ready {
            // 마크다운 문서의 엔진은 지은 hwpx다. 화면에는 원문 형식을 보인다(`session::source`).
            format: side.kind().format().unwrap_or_else(|| engine.format()),
            pages: engine.pages().to_vec(),
            revision: engine.revision(),
            editable: engine.editability(),
        }
    }
}

/// 관리자와 작업 스레드가 함께 보는 것.
pub(crate) struct DocShared {
    phase: Mutex<Phase>,
    changed: Condvar,
    closed: AtomicBool,
    /// 보냈지만 작업 스레드가 아직 꺼내지 않은 작업 수.
    pub(crate) queued: AtomicUsize,
}

impl DocShared {
    pub(crate) fn new(phase: Phase) -> Self {
        DocShared {
            phase: Mutex::new(phase),
            changed: Condvar::new(),
            closed: AtomicBool::new(false),
            queued: AtomicUsize::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Phase> {
        // 작업 스레드는 잠금을 쥔 채 패닉하지 않지만, 혹시 독이 들어도 값은 늘 온전하다(통째로 바꾼다).
        self.phase.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn phase(&self) -> Phase {
        self.lock().clone()
    }

    pub(crate) fn set(&self, phase: Phase) {
        *self.lock() = phase;
        self.changed.notify_all();
    }

    /// `Ready`에 적힌 고칠 수 있음이 엔진 값과 다른가(첫 고침에서 보기만으로 바뀐 경우).
    fn editability_stale(&self, engine: &DocEngine) -> bool {
        matches!(&*self.lock(), Phase::Ready { editable, .. } if *editable != engine.editability())
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// 닫혔다고 표시한다. 작업 스레드는 남은 작업을 하지 않고, 열기 결과는 버린다.
    pub(crate) fn close(&self) {
        let _guard = self.lock();
        self.closed.store(true, Ordering::SeqCst);
        self.changed.notify_all();
    }

    /// 열기가 끝나거나(준비·실패) 닫히거나 시간이 다 될 때까지 기다린다.
    pub(crate) fn wait_settled(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut phase = self.lock();
        while matches!(*phase, Phase::Opening(_)) && !self.is_closed() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            phase = self.changed.wait_timeout(phase, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

pub(crate) enum Source {
    Path(PathBuf),
    /// 이미 읽어 열리는 것을 확인한 파일(다시 불러오기).
    Read(fsio::FileRead),
    Bytes(Vec<u8>),
    /// 새 문서(M3f): rhwp 빈 문서를 이 형식으로 내보낸 바이트를 `Bytes`와 같은 길로 연다.
    Blank(DocFormat),
}

/// 살아 있는 작업 스레드 수를 센다. 스레드가 끝나며(패닉 포함) 줄인다.
pub(crate) struct AliveGuard(Arc<AtomicUsize>);

impl AliveGuard {
    pub(crate) fn new(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        AliveGuard(count.clone())
    }
}

impl Drop for AliveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) struct WorkerSpec {
    pub id: String,
    pub name: String,
    pub source: Source,
    pub shared: Arc<DocShared>,
    pub gate: OpenGate,
    pub hook: Option<OpenHook>,
    pub jobs: Receiver<Job>,
    pub alive: AliveGuard,
    pub save: Arc<SaveDoc>,
    pub ctx: Arc<SaveCtx>,
    /// 같은 파일을 닫는 중인 문서. 그 저장이 끝난 뒤에 읽는다.
    pub wait_for: Option<Arc<SaveDoc>>,
}

/// 작업 스레드가 저장에 쓰는 것.
struct SaveSide<'a> {
    doc: &'a Arc<SaveDoc>,
    ctx: &'a SaveCtx,
    /// 열린 문서의 원문 형식(열 때 한 번 적는다).
    src: std::cell::OnceCell<SourceKind>,
}

impl SaveSide<'_> {
    fn kind(&self) -> &SourceKind {
        self.src.get().unwrap_or(&super::source::HANCOM)
    }
}

pub(crate) fn spawn(spec: WorkerSpec) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(format!("doc-{}", spec.id))
        .stack_size(WORKER_STACK_BYTES)
        .spawn(move || run(spec))
}

fn run(spec: WorkerSpec) {
    let WorkerSpec { id, name, source, shared, gate, hook, jobs, alive, save, ctx, wait_for } = spec;
    let _alive = alive;
    if let Some(prev) = wait_for {
        // 닫는 중인 같은 파일의 저장이 끝난 뒤에 읽는다(안 그러면 옛 내용을 읽고 첫 저장에서 '바깥에서 바뀜'이 된다).
        if !prev.wait_until(CLOSE_WAIT, |g| g.finished) {
            eprintln!("빛글: 문서 {id}: 닫는 중인 같은 파일의 저장을 기다리다 시간이 다 됨");
        }
    }
    let side = SaveSide { doc: &save, ctx: &ctx, src: SourceKind::cell() };
    if let Some(engine) = open(&id, &name, source, &shared, &gate, hook.as_ref(), &side) {
        serve(&id, engine, &jobs, &shared, &side);
    }
    // 줄에 남은 저장 요청(표)은 채널과 함께 버려지며 센 것을 돌려놓는다. 넘긴 저장이 끝나기를 기다린다.
    drop(jobs);
    if !save.wait_until(CLOSE_WAIT, |g| g.in_flight == 0) {
        eprintln!("빛글: 문서 {id}: 남은 저장을 기다리다 시간이 다 됨");
    }
    save.update(|g| g.finished = true);
    // 버리기·손대지 않은 이름 없는 문서의 닫기(M3f). 표시가 없으면 아무것도 하지 않는다. 잠금 밖에서 지운다.
    save.remove_if_marked();
}

enum OpenFail {
    Error(EngineError),
    Cancelled,
}

/// 읽은 파일의 자리와 지문을 적고 바이트와 해시를 준다.
fn take_read(read: fsio::FileRead, side: &SaveSide) -> (Vec<u8>, [u8; 32]) {
    // 읽은 바이트의 지문(바꿔 넣기 직전 디스크의 내용이 이것과 같아야 한다).
    let stamp = fsio::stamp_bytes(&read.canonical, &read.bytes).ok();
    let sha = match &stamp {
        Some(s) => s.sha256,
        None => Sha256::digest(&read.bytes).into(),
    };
    let (canonical, identity) = (read.canonical, read.identity);
    side.doc.update(|g| {
        g.location = Some(super::save::Location { canonical, identity });
        g.expect = stamp;
    });
    (read.bytes, sha)
}

/// 문서를 바꿔 끼우기 전에 새 바이트가 열리는지 본다(연 것은 버린다). 열기와 같은 크기의 스택에서 차례를 받아 연다.
pub(crate) fn try_open(gate: &OpenGate, path: &std::path::Path, bytes: &[u8]) -> Result<(), ErrorCode> {
    if bytes.is_empty() {
        return Err(ErrorCode::Corrupt);
    }
    let open_as = super::source::open_as(path.as_os_str());
    let permit = gate.acquire();
    let copy = bytes.to_vec();
    let tried = std::thread::Builder::new()
        .name("reload-check".into())
        .stack_size(WORKER_STACK_BYTES)
        .spawn(move || match catch_unwind(AssertUnwindSafe(|| super::source::open(open_as, copy, None))) {
            Ok(Ok((engine, _))) => {
                drop_quietly(engine);
                Ok(())
            }
            Ok(Err(e)) => Err(e.code),
            Err(_) => Err(ErrorCode::EnginePanic),
        })
        .map_err(|_| ErrorCode::EngineGone)?
        .join()
        .unwrap_or(Err(ErrorCode::EnginePanic));
    drop(permit);
    tried
}

/// 마크다운의 새 그림은 문서 옆에 둔다. 이름을 정하지 않은 문서에는 옆이 없다.
fn need_place(side: &SaveSide, cmds: &[EditCmd]) -> Result<(), EngineError> {
    let puts = cmds.iter().any(|c| matches!(c, EditCmd::InsertPicture { .. }));
    if puts && matches!(side.kind(), super::source::SourceKind::Markdown(_)) && side.doc.location().is_none() {
        return Err(EngineError::new(ErrorCode::MdPictureUnsaved, "그림을 둘 자리가 없음"));
    }
    Ok(())
}

fn open(
    id: &str,
    name: &str,
    source: Source,
    shared: &DocShared,
    gate: &OpenGate,
    hook: Option<&OpenHook>,
    side: &SaveSide,
) -> Option<DocEngine> {
    if shared.is_closed() {
        return None;
    }
    let permit = gate.acquire();
    if shared.is_closed() {
        return None;
    }
    shared.set(Phase::Opening(OpenStage::Reading));
    // 형식 갈래는 rhwp의 형식 판별보다 앞에서 이름(확장자)으로 고른다.
    let open_as = match &source {
        Source::Path(path) => super::source::open_as(path.as_os_str()),
        Source::Read(read) => super::source::open_as(read.canonical.as_os_str()),
        Source::Bytes(_) => super::source::open_as(std::ffi::OsStr::new(name)),
        Source::Blank(DocFormat::Markdown) => OpenAs::Markdown,
        Source::Blank(DocFormat::Odt) => OpenAs::Odt,
        Source::Blank(_) => OpenAs::Hancom,
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        let blank = matches!(source, Source::Blank(_));
        let (bytes, sha) = match source {
            Source::Path(path) => {
                let read = fsio::read_document(&path)
                    .map_err(|code| OpenFail::Error(EngineError::new(code, "파일 읽기")))?;
                take_read(read, side)
            }
            Source::Read(read) => take_read(read, side),
            Source::Bytes(bytes) => {
                let sha: [u8; 32] = Sha256::digest(&bytes).into();
                (bytes, sha)
            }
            Source::Blank(format) => {
                // 빈 마크다운 문서는 빈 바이트다. 한컴 문서와 ODT는 빈 문서를 만든다.
                let bytes = match format {
                    DocFormat::Markdown => Vec::new(),
                    DocFormat::Odt => {
                        crate::odt::new_doc().map_err(|code| OpenFail::Error(EngineError::new(code, "빈 문서 만들기")))?
                    }
                    _ => crate::blank::blank_bytes(format)
                        .map_err(|e| OpenFail::Error(EngineError::new(e.code, "빈 문서 만들기")))?,
                };
                let sha: [u8; 32] = Sha256::digest(&bytes).into();
                (bytes, sha)
            }
        };
        // AI를 끈 파일인가. 다시 여는 문서(다시 불러오기, 지난 모습으로 돌아가기)는 하던 대로이고, 새로 읽은 파일도 그 문서의 것이 된다. 처음
        // 여는 문서는 방금 그 번호로 가렸으니 적을 것이 없다. 새 문서는 모두 막은 때만 막는다.
        let file = if blank { "0".into() } else { crate::archive::archive_id(&sha) };
        let stopped = side.ctx.ai_off.stop(Side::File, Some(&file)).is_some();
        let again = side.doc.lock().ai_off.is_some();
        side.doc.update(|g| g.ai_off = g.ai_off.or(Some(stopped)));
        if !blank && again {
            side.ctx.follow_file(side.doc, || sha, || {});
        }
        shared.set(Phase::Opening(OpenStage::Layout));
        if let Some(hook) = hook {
            hook(name);
        }
        // rhwp에는 열기 중 취소가 없다. 시작 전에 닫혔으면 시작하지 않는다.
        if shared.is_closed() {
            return Err(OpenFail::Cancelled);
        }
        // 원본 바이트는 엔진(한컴)이나 원문 지도(마크다운·ODT)가 들고 있는다. 읽은 Vec은 여기서 놓는다.
        let folder = side.doc.location().and_then(|l| l.canonical.parent().map(std::path::Path::to_path_buf));
        super::source::open(open_as, bytes, folder.as_deref()).map(|(e, kind)| (e, kind, sha)).map_err(OpenFail::Error)
    }));
    // 조판이 끝났으니 다음 문서가 열기를 시작해도 된다.
    drop(permit);

    match result {
        Ok(Ok((engine, _, _))) if shared.is_closed() => {
            // 여는 중에 닫혔다: 결과를 버린다(정할 것 C1).
            drop_quietly(engine);
            None
        }
        Ok(Ok((engine, kind, sha))) => {
            let _ = side.src.set(kind);
            // 최근 문서: 파일에서 읽어 연 것만(새 문서·바이트로 연 것은 아니다). 첫 `Ready` 요약 앞에 적는다.
            let from_file = side.doc.location().filter(|_| !side.doc.lock().new_doc);
            if let Some(loc) = from_file {
                crate::recent::note(&side.ctx.cfg.data_dir, &loc.canonical, side.ctx.now());
            }
            // 보관함에 이 문서의 받은 원본이 있는지. 첫 `Ready` 요약에 바로 보이게 먼저 적는다.
            // 새 문서(M3f)는 받은 원본이 없다: 보관함을 보지 않는다.
            let new_doc = side.doc.lock().new_doc;
            let archived = (!new_doc).then(|| side.ctx.archive_info(sha));
            // 기록 부채에 놓일 모습 수(M3g). 세션 잠금 밖에서 문서 번호 잠금 아래 읽는다. 새 문서는 0.
            let history_count = archived.as_ref().map_or(0, |(info, kept)| {
                let _g = history::doc_guard(&info.id);
                side.ctx.history.count(&info.id, *kept)
            });
            let (editable, revision) = (engine.editability().editable, engine.revision());
            let rows_from_engine = archived
                .as_ref()
                .filter(|(info, _)| info.orig_sha == sha)
                .map(|(info, _)| info.id.clone());
            side.doc.update(|g| {
                let (info, kept) = match archived {
                    Some((info, kept)) => (Some(info), kept),
                    None => (None, false),
                };
                g.archive = info;
                g.original_kept = kept;
                g.history_count = history_count;
                // `history_failed`는 새 `SaveDoc`의 값(false) 그대로 둔다. 돌아가기가 줄을 못 남겼으면
                // 다시 열기 전에 true로 적어 둔다(T7).
                g.editable = editable;
                g.revision = revision;
                g.saved_revision = revision;
                g.rows_from_engine = rows_from_engine;
            });
            shared.set(Phase::ready(&engine, side));
            Some(engine)
        }
        Ok(Err(OpenFail::Cancelled)) => None,
        Ok(Err(OpenFail::Error(e))) => {
            log_error(id, &e);
            shared.set(Phase::Failed(e.code));
            None
        }
        Err(_) => {
            eprintln!("빛글: 문서 {id}를 여는 중 패닉");
            shared.set(Phase::Failed(ErrorCode::EnginePanic));
            None
        }
    }
}

/// 첫 쪽 뒤 이만큼 일이 없으면 원본의 글 줄을 뽑는다.
const ROWS_IDLE: Duration = Duration::from_millis(200);

/// 연 뒤로 고치지 않은 엔진(`revision`이 그대로)의 글 줄을 원본(0번)의 것으로 둔다. 고쳤으면 두지 않는다.
fn keep_original_rows(engine: &DocEngine, revision: u64, aid: crate::archive::ArchiveId, side: &SaveSide) {
    if engine.revision() != revision || engine.is_composing() {
        return;
    }
    let Ok(rows) = catch_unwind(AssertUnwindSafe(|| crate::history::diff::past_rows(engine))) else { return };
    let mut g = side.doc.lock();
    g.original_rows.get_or_insert_with(|| {
        let slot = super::preview::TextsSlot::default();
        slot.set(Some(Arc::new(rows)));
        (aid, slot)
    });
}

/// 수신 고리. `Finish`가 오거나 보내는 쪽이 모두 사라지면 끝난다.
fn serve(id: &str, mut engine: DocEngine, jobs: &Receiver<Job>, shared: &DocShared, side: &SaveSide) {
    // 돌아가기·되돌리기가 봉했다(`Job::Seal`): 물리는 `Finish`만 기다린다.
    let mut sealed = false;
    // 걸려 있는 잠깐 멈춤(`Job::Pause`)의 수.
    let mut paused = 0u32;
    // 연 바이트가 받은 원본이면, 첫 쪽을 그려 준 뒤 일이 없을 때 고치기 전의 엔진에서 원본의 글 줄을 뽑는다.
    let mut rows_from = side.doc.lock().rows_from_engine.take().map(|aid| (aid, engine.revision()));
    let mut drawn = false;
    loop {
        let job = if rows_from.is_some() && drawn {
            match jobs.recv_timeout(ROWS_IDLE) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => {
                    if let Some((aid, revision)) = rows_from.take() {
                        keep_original_rows(&engine, revision, aid, side);
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match jobs.recv() {
                Ok(job) => job,
                Err(_) => break,
            }
        };
        drawn |= matches!(job, Job::Svg(..));
        shared.queued.fetch_sub(1, Ordering::SeqCst);
        let job = match job {
            Job::Finish { save } => {
                if save {
                    finish_save(id, &mut engine, shared, side);
                }
                break;
            }
            // 봉한 뒤의 일은 편집도 하지 않는다(곧 다시 열 문서라 하면 말없이 사라진다). 거절은 부른 쪽이 안다.
            job if sealed => {
                job.refuse(ErrorCode::NotReady);
                continue;
            }
            job @ (Job::Edit { .. } | Job::Compose { .. } | Job::Undo { .. } | Job::Redo { .. }) if paused > 0 => {
                job.refuse(ErrorCode::NotReady);
                continue;
            }
            // 닫은 뒤에도 닫기 전에 보낸 편집은 한다(마지막 글자를 잃지 않게). 닫기의 저장이 그 뒤에 온다.
            job @ (Job::Edit { .. } | Job::Undo { .. } | Job::Redo { .. }) => job,
            job if shared.is_closed() => {
                job.refuse(ErrorCode::UnknownDoc);
                continue;
            }
            job => job,
        };
        // 편집 명령의 "지금"(되돌리기 묶기·저장 일정). 설정의 시계를 쓴다(시험은 ManualClock).
        let now = || side.ctx.now();
        let revision = engine.revision();
        let panicked = match job {
            Job::Svg(page, reply) => {
                run_job(id, &mut engine, shared, reply, |e| Ok((e.render_svg(page)?, e.revision())))
            }
            Job::Edit { cmds, caret, reply } => run_job(id, &mut engine, shared, reply, |e| {
                // 찾아 바꾸기만 `ReplaceRange`를 보낸다. 그 밖의 편집은 직접 고침.
                let source = if cmds.iter().any(|c| matches!(c, EditCmd::ReplaceRange { .. })) {
                    HistorySource::Replace
                } else {
                    HistorySource::Typed
                };
                // 원문 형식이 받지 못하는 고침은 엔진을 바꾸기 전에 거절한다(`session::source`).
                let skipped = super::source::skipped(side.kind(), e, &cmds);
                let toc = matches!(cmds[..], [EditCmd::MakeToc { .. }]);
                let r = need_place(side, &cmds)
                    .and_then(|()| super::source::check_edit(side.kind(), e, cmds))
                    .and_then(|cmds| {
                        let judge = super::source::judge(side.kind(), &cmds, toc);
                        e.apply_judged(&cmds, caret.as_ref(), now(), judge.as_deref())
                    })
                    .map(|r| EditResult { skipped: r.skipped + skipped, ..r })
                    .map(|r| with_id(r, id));
                note_source(e, revision, side, source);
                publish(shared, e, revision, side);
                r
            }),
            Job::Undo { caret, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = e.undo_held(caret.as_ref(), now()).map(|r| r.map(|r| with_id(r, id)));
                note_source(e, revision, side, HistorySource::Typed);
                publish(shared, e, revision, side);
                r
            }),
            Job::Redo { caret, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = e.redo_held(caret.as_ref(), now()).map(|r| r.map(|r| with_id(r, id)));
                note_source(e, revision, side, HistorySource::Typed);
                publish(shared, e, revision, side);
                r
            }),
            Job::Compose { at, after, text, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = super::source::check_compose(side.kind(), e, &at, &text)
                    .and_then(|()| e.compose_at(&at, after, &text))
                    .map(|r| with_id(r, id));
                note_source(e, revision, side, HistorySource::Typed);
                publish(shared, e, revision, side);
                r
            }),
            Job::Hit { page, x, y, reply } => {
                run_job(id, &mut engine, shared, reply, |e| e.hit(page, x, y))
            }
            Job::Caret { pos, after, reply } => run_job(id, &mut engine, shared, reply, |e| e.caret_at(&pos, after)),
            Job::Select { anchor, focus, reply } => {
                run_job(id, &mut engine, shared, reply, |e| e.select(&anchor, &focus))
            }
            Job::Move { pos, after, motion, preferred_x, extend, reply } => run_job(id, &mut engine, shared, reply, |e| {
                if extend { e.extend_from(&pos, after, motion, preferred_x) } else { e.move_from(&pos, after, motion, preferred_x) }
            }),
            Job::Text { from, to, reply } => run_job(id, &mut engine, shared, reply, |e| e.text(&from, &to)),
            Job::Find { query, options, skip, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = e.find_with(&query, &options, skip).map(|mut r| {
                    r.doc_id = id.to_string();
                    super::source::lock_found(side.kind(), e, &mut r.matches);
                    r
                });
                publish(shared, e, revision, side);
                r
            }),
            Job::Check(reply) => run_job(id, &mut engine, shared, reply, |e| {
                let r = e.check().map(|mut r| {
                    r.doc_id = id.to_string();
                    r
                });
                publish(shared, e, revision, side);
                r
            }),
            Job::Source(reply) => run_job(id, &mut engine, shared, reply, |e| {
                super::source::source_text(side.kind(), e, side.doc.location().map(|l| l.canonical).as_deref()).map(|mut r| {
                    r.doc_id = id.to_string();
                    r
                })
            }),
            Job::Dues(reply) => run_job(id, &mut engine, shared, reply, |e| {
                e.dues().map(|mut r| {
                    r.doc_id = id.to_string();
                    r.outside = r.outside.saturating_add(side.kind().unseen());
                    r
                })
            }),
            Job::Bookmarks(reply) => run_job(id, &mut engine, shared, reply, |e| {
                let r = super::source::bookmarks(side.kind(), e).map(|mut r| {
                    r.doc_id = id.to_string();
                    r
                });
                publish(shared, e, revision, side);
                r
            }),
            Job::Memos(reply) => run_job(id, &mut engine, shared, reply, |e| {
                e.memos().map(|mut r| {
                    r.doc_id = id.to_string();
                    r
                })
            }),
            Job::Slot { from, start, back, empty, enter, reply } => run_job(id, &mut engine, shared, reply, |e| match enter {
                true => e.slot_to(from.as_ref(), start.as_ref(), back, empty),
                false => e.slot_from(from.as_ref(), start.as_ref(), back, empty),
            }),
            Job::LinkAt { page, x, y, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let address = super::source::link_at(side.kind(), e, page, x, y)?;
                // 책갈피나 제목으로 가는 링크면 그 자리도 준다.
                let to = address.as_deref().and_then(|a| a.strip_prefix('#')).and_then(|name| super::source::link_target(side.kind(), e, name));
                Ok(address.map(|a| LinkAt { to, ..crate::link::describe(a) }))
            }),
            Job::FindRects { ranges, pages, reply } => run_job(id, &mut engine, shared, reply, |e| {
                e.find_rects_on(&ranges, pages).map(|mut r| {
                    r.doc_id = id.to_string();
                    r
                })
            }),
            Job::HistoryDiff { past, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let mut d = crate::history::diff::diff_engine(e, &past);
                d.doc_id = id.to_string();
                Ok(d)
            }),
            Job::HistoryCount { past, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let budget = Duration::from_millis(crate::history::diff::COUNT_TIME_MS);
                Ok((e.revision(), crate::history::diff::count_engine(e, &past, budget)))
            }),
            Job::Pictures { pages, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = e.pictures(&pages).map(|mut r| {
                    super::source::lock_pictures(side.kind(), e, &mut r);
                    r.doc_id = id.to_string();
                    r
                });
                publish(shared, e, revision, side);
                r
            }),
            Job::Tables { pages, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = e.tables(&pages).map(|mut r| {
                    r.doc_id = id.to_string();
                    r
                });
                publish(shared, e, revision, side);
                r
            }),
            Job::FormatState { start, end, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = e.format_state(&start, &end).map(|mut r| {
                    r.doc_id = id.to_string();
                    r.block = super::source::block_state(side.kind(), e, &start, &end);
                    r.locked |= super::source::looks_shut(side.kind(), e, &start, &end);
                    r.link = r.link.or_else(|| super::source::link_state(side.kind(), e, &start, &end));
                    // 마크다운·odt는 원문에 각주와 미주, 메모를 적지 않는다.
                    if side.kind().format().is_some() {
                        r.no_note = Some(NoNote::Place);
                        r.no_endnote = Some(NoEndnote::Place);
                        r.no_memo = Some(NoMemo::Format);
                    }
                    r
                });
                publish(shared, e, revision, side);
                r
            }),
            Job::CopyFormat { start, end, reply } => run_job(id, &mut engine, shared, reply, |e| e.copy_format(&start, &end)),
            Job::CopyRich { revision: seen, from, to, reply } => run_job(id, &mut engine, shared, reply, |e| {
                if e.revision() == seen { e.copy_rich(&from, &to) } else { Ok(None) }
            }),
            Job::CopyCells { revision: seen, table, range, reply } => run_job(id, &mut engine, shared, reply, |e| {
                if e.revision() == seen { e.copy_cells(&table, &range) } else { Ok(None) }
            }),
            Job::PageNumber { page, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = e.page_number_state(page).map(|mut r| {
                    r.doc_id = id.to_string();
                    r
                });
                publish(shared, e, revision, side);
                r
            }),
            Job::Zone { page, which, at, reply } => run_job(id, &mut engine, shared, reply, |e| {
                // 마크다운·odt는 원문에 머리말·꼬리말을 적을 수 없다(`source::check_edit`가 명령을 거절한다).
                let hancom = side.kind().format().is_none();
                let r = e.zone_info(page, which, at).map(|mut r| {
                    r.doc_id = id.to_string();
                    r.can_make &= hancom;
                    r.can_arrange &= hancom;
                    r
                });
                publish(shared, e, revision, side);
                r
            }),
            Job::PageSetup { page, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = e.page_setup(page).map(|mut r| {
                    r.doc_id = id.to_string();
                    r
                });
                publish(shared, e, revision, side);
                r
            }),
            Job::Catalog(reply) => run_job(id, &mut engine, shared, reply, |e| {
                let r = e.catalog().map(|mut r| {
                    r.doc_id = id.to_string();
                    r
                });
                publish(shared, e, revision, side);
                r
            }),
            Job::PutPicture { bytes, reply } => {
                run_job(id, &mut engine, shared, reply, |e| e.put_picture(bytes))
            }
            Job::ExportForSave { ticket, dest, force, reply } => {
                if force && !clear_composition(id, &mut engine, shared, side) {
                    drop(ticket);
                    if let Some(reply) = reply {
                        let _ = reply.send(Err(SaveFail::Gone));
                    }
                    true
                } else {
                    export_job(side.ctx, side.kind(), &mut engine, ticket, dest, reply);
                    false
                }
            }
            Job::ExportCopy(reply) => {
                if !clear_composition(id, &mut engine, shared, side) {
                    true
                } else {
                    run_job(id, &mut engine, shared, reply, |e| {
                        if !e.editability().editable {
                            return Err(EngineError::new(ErrorCode::NotEditable, "사본: 고칠 수 없는 문서"));
                        }
                        super::source::export(side.kind(), e)
                    })
                }
            }
            Job::ExportConvert(reply) => {
                if !clear_composition(id, &mut engine, shared, side) {
                    true
                } else {
                    run_job(id, &mut engine, shared, reply, |e| Ok((e.revision(), super::convert::body(side.kind(), e)?)))
                }
            }
            Job::Finish { .. } => unreachable!("위에서 처리"),
            Job::Seal { saved, reply } => {
                sealed = engine.revision() == saved && !engine.is_composing();
                let _ = reply.send(sealed);
                false
            }
            Job::Pause { saved, reply } => {
                let still = engine.revision() == saved && !engine.is_composing();
                paused += u32::from(still);
                let _ = reply.send(still);
                false
            }
            // 거절된 `Pause`의 짝은 오지 않는다(보낸 쪽은 `true`를 받았을 때만 푼다).
            Job::Resume => {
                paused = paused.saturating_sub(1);
                false
            }
            #[cfg(any(test, feature = "testkit"))]
            Job::PanicForTest(reply) => {
                run_job(id, &mut engine, shared, reply, |_| -> Result<(), EngineError> {
                    panic!("시험용 작업 패닉")
                })
            }
            #[cfg(any(test, feature = "testkit"))]
            Job::CacheStatsForTest(reply) => {
                run_job(id, &mut engine, shared, reply, |e| Ok(e.cache_stats()))
            }
            #[cfg(any(test, feature = "testkit"))]
            Job::EngineForTest(f, reply) => run_job(id, &mut engine, shared, reply, |e| {
                f(e);
                Ok(())
            }),
            #[cfg(any(test, feature = "testkit"))]
            Job::BlockForTest { entered, release } => {
                let _ = entered.send(());
                let _ = release.recv();
                false
            }
            Job::ExportPdf { range, fonts, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let pages = crate::pages_range::parse(range.as_deref().unwrap_or(""), e.page_count())
                    .map_err(|code| EngineError::new(code, "쪽 범위가 맞지 않음"))?;
                // 화면과 같은 글꼴로 나오게 앱에 실린 글꼴을 이 일이 끝날 때까지만 풀어 둔다.
                let unpacked = fonts.and_then(|(files, cache)| {
                    let names = e.font_names();
                    crate::docfonts::unpack(&*files, &names.iter().map(String::as_str).collect::<Vec<_>>(), &cache)
                });
                e.export_pdf_with(&pages, unpacked.as_ref().map(|u| u.path())).map_err(|code| EngineError::new(code, "PDF 만들기"))
            }),
            Job::AiPrepare { ask, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = super::ai_prep::prepare(side.kind(), e, &ask);
                publish(shared, e, revision, side);
                r
            }),
            Job::FormSheet { text, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = super::ai_prep::sheet(side.kind(), e, &text);
                publish(shared, e, revision, side);
                r
            }),
            Job::AiLetter(reply) => run_job(id, &mut engine, shared, reply, |e| super::ai_prep::letter(side.kind(), e)),
            Job::AiFresh { revision: read, reply } => run_job(id, &mut engine, shared, reply, |e| super::ai_fit::fresh(e, read)),
            Job::AiFit { changes, revision: read, reply } => run_job(id, &mut engine, shared, reply, |e| {
                let r = super::ai_fit::fit(side.kind(), e, read, changes);
                publish(shared, e, revision, side);
                r
            }),
        };
        if panicked {
            // 엔진 안 상태를 믿을 수 없다. 버리고 끝낸다. 줄에 남은 요청은 답 채널이 끊겨
            // 관리자가 문서 상태(EnginePanic)로 답한다.
            drop_quietly(engine);
            return;
        }
    }
    drop_quietly(engine);
}

/// 조합 칸을 비운다(임시 글은 저장하지 않는다). 패닉했으면 문서를 실패로 두고 false.
fn clear_composition(id: &str, engine: &mut DocEngine, shared: &DocShared, side: &SaveSide) -> bool {
    if !engine.is_composing() {
        return true;
    }
    let revision = engine.revision();
    match catch_unwind(AssertUnwindSafe(|| engine.clear_composition())) {
        Ok(r) => {
            if let Err(e) = r {
                log_error(id, &e);
            }
            publish(shared, engine, revision, side);
            true
        }
        Err(_) => {
            eprintln!("빛글: 문서 {id}의 조합 칸을 비우다 패닉. 이 문서만 멈춘다");
            shared.set(Phase::Failed(ErrorCode::EnginePanic));
            false
        }
    }
}

/// 닫기: 조합 칸을 비우고, 고친 것이 남았으면 그 자리에 저장하도록 넘긴다(자리 판정·실패는 같은 길).
fn finish_save(id: &str, engine: &mut DocEngine, shared: &DocShared, side: &SaveSide) {
    if !clear_composition(id, engine, shared, side) {
        return;
    }
    // 손대지 않은 이름 없는 새 문서(M3f): 저장하지 않고, 스레드가 끝나면 파일을 지우게 표시한다
    // (닫기 전에 보낸 편집을 모두 한 뒤에 본다). 받은 문서는 이 갈래를 타지 않는다.
    let pristine = side.doc.update(|g| {
        let p = g.pristine_untitled();
        if p {
            g.remove_untitled = true;
        }
        p
    });
    if pristine {
        return;
    }
    let dirty = side.doc.lock().dirty();
    if dirty && engine.editability().editable {
        export_job(side.ctx, side.kind(), engine, side.doc.ticket(), Dest::InPlace, None);
    }
}

/// 문서가 바뀌었으면(수정 번호가 `before`와 다르면) 또는 고칠 수 있음이 바뀌었으면(첫 고침에서 보기만으로)
/// 관리자가 보는 `Ready`(쪽 상자·수정 번호·고칠 수 있음)를 새로 적고,
/// 저장 상태(`Pending`)를 적은 뒤 저장 일정 스레드를 깨운다.
/// 답을 보내기 **전에** 부른다: 답을 받은 쪽이 곧바로 `doc_status`·`doc_pages`를 물어도 새 값이 보인다.
fn publish(shared: &DocShared, engine: &DocEngine, before: u64, side: &SaveSide) {
    if (engine.revision() != before || shared.editability_stale(engine)) && !shared.is_closed() {
        shared.set(Phase::ready(engine, side));
    }
    let editable = engine.editability().editable;
    if side.doc.note_change(engine.revision(), engine.is_composing(), editable, side.ctx.now()) {
        side.ctx.kick();
    }
    // 새 문서(M3f): 손댄 곳이 남았는가(고쳤다가 모두 되돌리면 다시 false). 파일 IO 없음.
    let mut g = side.doc.lock();
    if g.new_doc {
        g.touched = engine.journal().is_touched();
    }
}

/// 편집 작업이 문서를 바꿨으면(수정 번호가 `before`와 다르면) 지난 모습의 출처를 더한다(`publish` 전에, 메모리만).
fn note_source(engine: &DocEngine, before: u64, side: &SaveSide, source: HistorySource) {
    if engine.revision() != before {
        side.doc.add_source(source);
    }
}

/// 엔진 결과에 문서 번호를 채운다(엔진은 자기 번호를 모른다).
fn with_id(mut r: EditResult, id: &str) -> EditResult {
    r.doc_id = id.to_string();
    r
}

/// 작업 하나를 패닉에서 격리해 돌리고 답한다. 패닉했으면 true.
fn run_job<T>(
    id: &str,
    engine: &mut DocEngine,
    shared: &DocShared,
    reply: Reply<T>,
    f: impl FnOnce(&mut DocEngine) -> Result<T, EngineError>,
) -> bool {
    match catch_unwind(AssertUnwindSafe(|| f(engine))) {
        Ok(result) => {
            if let Err(e) = &result {
                log_error(id, e);
            }
            let _ = reply.send(result);
            false
        }
        Err(_) => {
            eprintln!("빛글: 문서 {id}의 작업 중 패닉. 이 문서만 멈춘다");
            // 상태를 먼저 바꾸고 답한다. 답을 받은 쪽이 다음에 물으면 이미 EnginePanic이다.
            shared.set(Phase::Failed(ErrorCode::EnginePanic));
            let _ = reply.send(Err(EngineError::new(ErrorCode::EnginePanic, "작업 중 패닉")));
            true
        }
    }
}

/// 엔진을 버린다. 망가진 엔진의 drop이 다시 패닉해도 스레드 밖으로 내보내지 않는다.
fn drop_quietly(engine: DocEngine) {
    let _ = catch_unwind(AssertUnwindSafe(move || drop(engine)));
}

/// rhwp 원문(`detail`)은 여기, 표준 오류에만 남긴다. 화면부로는 code만 간다.
fn log_error(id: &str, e: &EngineError) {
    eprintln!("빛글: 문서 {id}: {:?} ({})", e.code, e.detail);
}
