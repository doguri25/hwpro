//! 자동 저장(T9): 문서마다의 저장 상태(`SaveDoc`), 저장 일정 스레드(`SaveScheduler`), 저장 스레드(`SaveWorker`).
//!
//! 흐름: 편집이 끝나면 작업 스레드가 `SaveDoc`에 수정 번호·시각을 적고(`Pending`) 일정 스레드를 깨운다.
//! 일정 스레드는 때가 된 문서(조용한 시간 또는 최대 간격, 조합 중 아님)의 작업 스레드에 `Job::ExportForSave`를 보낸다.
//! 작업 스레드는 저장 자리를 판정하고(`check_place`, 안 되면 `NeedsLocation`) `export_for_save`로 한 벌을 떠서
//! 저장 스레드로 넘긴다(`Saving`). 저장 스레드는 병합 → 임시 파일 → 다시 읽어 바이트 비교 → 검증 → 디스크 지문 확인 →
//! (처음이면) 원본 보관 → 바꿔 넣기 → 색인 순서로 하고 결과를 `SaveDoc`에 적는다.
//! 저장 스레드는 문서 작업 스레드를 기다리지 않는다(작업 스레드는 내보내기만 한다).
//!
//! ## 잠금 순서 (이 크레이트의 세션 쪽 잠금 전부)
//!
//! `DocManager.inner`(1, 문서 목록) → `SaveCtx.sched`(2, 일정 스레드의 문서 명부) →
//! `SaveDoc.inner`(3, 문서 하나의 저장 상태) → `DocShared.phase`(4, 문서 하나의 열기 상태).
//!
//! - 앞 번호 잠금을 쥔 채 뒤 번호 잠금을 잡을 수는 있어도, 뒤 번호를 쥔 채 앞 번호를 잡지 않는다.
//!   실제로 겹쳐 잡는 곳은 1→2(명부 넣고 빼기), 1→3(요약·같은 파일 가리기), 1→4(요약)뿐이다.
//! - 1~4를 쥔 채 채널 답을 기다리거나 파일을 읽고 쓰지 않는다. 조건 변수 기다림은 그 잠금 하나만 쥔다.
//! - `ARCHIVE_LOCK`(보관함 색인 읽고-고쳐-쓰기)과 `preserve::VERIFY_SLOT`은 1~4 어느 것도 쥐지 않은 채로만 잡는 끝 잠금이다.
//! - `history::doc_guard`(문서 번호마다의 기록 폴더 잠금, M3g)도 끝 잠금이다. 저장 스레드는 `ARCHIVE_LOCK`을 놓은 뒤
//!   (`note_saved` 다음) 잡아 그 안에서 덧붙이기·솎아 내기·기록 수 읽기를 하고, 작업 스레드는 열 때 기록 수를 읽으려고 1~4 밖에서 잡는다.

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, SyncSender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::ai::off::{AiOff, Side};
use crate::archive::{archive_id, Archive, ArchiveId};
use crate::config::CoreConfig;
use crate::engine::{DocEngine, SaveSnapshot};
use crate::fsio::{self, CommitError, DiskStamp, FileIdentity, StageError, WritePlace};
use crate::history::{self, store::Appended, store::HistoryStore};
use crate::protocol::{ErrorCode, HistorySource, NewDocInfo, SaveReason, SaveState};

use super::source::{SaveBody, SourceKind};
use super::untitled::{self, Removal, UntitledSlot};
use super::worker::{DocShared, Job};

/// 보관함 쓰기(색인 읽고-고쳐-쓰기 포함)는 프로세스 안에서 한 번에 하나(같은 데이터 폴더를 쓰는 관리자가 여럿이어도).
static ARCHIVE_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn archive_guard() -> MutexGuard<'static, ()> {
    ARCHIVE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// 고친 문서가 있는 동안 일정 스레드가 시계를 다시 보는 간격(실제 시간).
const TICK: Duration = Duration::from_millis(100);
/// 닫는 중인 같은 파일의 저장을 기다리는 한도. 넘으면 그냥 읽는다(첫 저장에서 '바깥에서 바뀜'이 될 수 있다 — 안전한 쪽).
pub(crate) const CLOSE_WAIT: Duration = Duration::from_secs(120);

/// 저장 자리: 여는 순간 정규화한 실제 경로와 같은 파일 가리기용 식별자.
#[derive(Debug, Clone)]
pub(crate) struct Location {
    pub canonical: PathBuf,
    pub identity: FileIdentity,
}

/// 보관함에서 이 문서의 번호와 받은 원본의 해시.
#[derive(Debug, Clone)]
pub(crate) struct ArchiveInfo {
    pub id: ArchiveId,
    pub orig_sha: [u8; 32],
}

/// 문서 하나의 저장 상태. 작업 스레드·일정 스레드·저장 스레드·관리자가 함께 본다.
pub(crate) struct SaveDoc {
    inner: Mutex<SaveInner>,
    changed: Condvar,
}

pub(crate) struct SaveInner {
    pub location: Option<Location>,
    /// 마지막으로 읽거나 쓴 디스크 지문. 바꿔 넣기 직전 디스크가 이것과 같아야 한다.
    pub expect: Option<DiskStamp>,
    pub archive: Option<ArchiveInfo>,
    pub original_kept: bool,
    /// 받은 원본의 견주는 글 줄(저장 알약의 "글 바뀐 곳" 수). 0번 모습은 바뀌지 않아 한 번만 뽑는다.
    /// 열쇠는 문서 번호.
    pub original_rows: Option<(crate::archive::ArchiveId, super::preview::TextsSlot)>,
    /// 이번에 연 뒤로 저장이 끝난 적이 있다(없으면 수를 세려고 원본을 다시 열지 않는다).
    pub saved_since_open: bool,
    /// 연 바이트가 받은 원본과 같다: 첫 화면 뒤 고치기 전의 엔진에서 원본의 글 줄을 뽑는다(작업 스레드가 가져간다).
    pub rows_from_engine: Option<crate::archive::ArchiveId>,
    pub state: SaveState,
    pub editable: bool,
    /// 엔진의 지금 수정 번호(작업 스레드가 적는다).
    pub revision: u64,
    /// 디스크 파일이 담고 있는 수정 번호.
    pub saved_revision: u64,
    /// 저장되지 않은 첫 편집 시각(`max_interval_ms` 기준). 내보낼 때 비운다.
    pub dirty_since: Option<u64>,
    pub last_edit: u64,
    pub composing: bool,
    /// 보냈지만 끝나지 않은 저장 요청 수(작업 스레드 줄 + 저장 스레드 줄). 표(`SaveTicket`)가 센다.
    pub in_flight: u32,
    /// 이 수정 번호에서 저장이 실패했다(`NeedsLocation`·`Problem`). 다음 편집 전에는 다시 해 보지 않는다.
    pub blocked_at: Option<u64>,
    /// 닫는 중(일정 스레드가 건드리지 않는다).
    pub closing: bool,
    /// 작업 스레드가 끝났고 남은 저장도 없다.
    pub finished: bool,
    /// 이 앱에서 만든 새 문서(M3f): 받은 원본이 없다. 보관(`history/`)·`keep_original`·`note_saved`를 건너뛰고
    /// `original_kept`는 늘 false다.
    pub new_doc: bool,
    /// 이름을 정하지 않은 새 문서의 자리. `Some`이면 저장 자리 판정(`check_place`)을 건너뛰고, 아직 `location`이
    /// 없으면(처음 저장 전) 이 경로에 새 파일로 쓴다(그 자리에 무엇이 있으면 덮어쓰지 않는다).
    pub untitled: Option<UntitledSlot>,
    /// `doc_new`로 만들었다(되살린 문서는 false).
    pub born_blank: bool,
    /// 일지에 손댄 곳이 있다(작업 스레드가 편집 뒤 `journal.is_touched()`로 적는다). 새 문서만 적는다.
    pub touched: bool,
    /// 지우기 표시(M3f): 작업 스레드가 끝나면(`finished`) 이름 없는 파일을 지운다(`take_marked_removal`).
    /// 버리기(관리자)와 손대지 않은 문서의 닫기(작업 스레드)가 단다.
    pub remove_untitled: bool,
    /// AI를 껐는가(`ai::off`). 파일을 읽을 때 한 번 가리고, 그 뒤로는 `/ai 끄기`와 켜기만 바꾼다. 아직 여는 중이면 `None`.
    pub ai_off: Option<bool>,
    /// 껐다고 적지 못한 것이 있다: 앱을 다시 켜면 풀릴 수 있다([`SaveCtx::follow`]). 다음에 다 적으면 false.
    pub ai_off_lost: bool,
    /// 이 문서의 녹음이 적어 둔 문서 번호(새 문서만). 저장할 때마다 새 파일의 번호로 옮겨 적는다(`rec::store::relink`).
    pub rec_key: Option<ArchiveId>,
    /// 아직 지난 모습에 적지 않은 편집의 출처(M3g). 작업 스레드가 편집 뒤에 더하고, 내보낼 때 `SaveTask`로 옮기고,
    /// 저장이 실패하면 되돌려 합친다.
    pub sources: BTreeSet<HistorySource>,
    /// 마지막 저장에서 새 폴더에 함께 두지 못한 그림의 수(마크다운).
    pub pictures_left: u32,
    /// 기록 부채에 놓일 모습 수(받은 원본 포함)의 사본. 열 때 작업 스레드가 읽고, 저장마다 `apply_outcome`이 고친다.
    pub history_count: u32,
    /// 마지막 저장에서 지난 모습을 남기지 못했다(다음 성공에 false).
    pub history_failed: bool,
    #[cfg(any(test, feature = "testkit"))]
    pub force_verify_failure: bool,
}

impl SaveInner {
    pub(crate) fn dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// 요약에 보일 새 문서 표시. 받은 문서는 `None`.
    pub(crate) fn new_doc_info(&self) -> Option<NewDocInfo> {
        self.new_doc.then(|| NewDocInfo { untitled: self.untitled.is_some(), blank: self.born_blank && !self.touched })
    }

    /// 손대지 않은 이름 없는 새 문서(`doc_new`로 만든 뒤 손댄 곳이 없다 — 고쳤다가 모두 되돌린 것 포함).
    /// 닫거나 끝낼 때 저장하지 않고 이름 없는 파일을 지운다.
    pub(crate) fn pristine_untitled(&self) -> bool {
        self.new_doc && self.born_blank && !self.touched && self.untitled.is_some()
    }

    /// 이름 없는 파일을 지울 계획(파일은 보지 않는다). 이름 없는 문서가 아니면 `None`.
    pub(crate) fn removal(&self) -> Option<Removal> {
        let slot = self.untitled.as_ref()?;
        Some(Removal {
            path: slot.path.clone(),
            known: self.location.as_ref().map(|loc| loc.identity),
            restored: !self.born_blank,
        })
    }

    /// 진행 중인 저장이 없을 때의 정직한 상태.
    fn settle(&mut self) {
        if self.in_flight > 0 {
            return;
        }
        if matches!(self.state, SaveState::NeedsLocation { .. } | SaveState::Problem { .. })
            && self.blocked_at.is_some()
        {
            return;
        }
        self.state = if self.dirty() { SaveState::Pending } else { SaveState::Saved };
    }
}

impl SaveDoc {
    pub(crate) fn new(location: Option<Location>) -> Arc<SaveDoc> {
        Arc::new(SaveDoc {
            inner: Mutex::new(SaveInner {
                location,
                expect: None,
                archive: None,
                original_kept: false,
                original_rows: None,
                saved_since_open: false,
                rows_from_engine: None,
                state: SaveState::Saved,
                editable: false,
                revision: 0,
                saved_revision: 0,
                dirty_since: None,
                last_edit: 0,
                composing: false,
                in_flight: 0,
                blocked_at: None,
                closing: false,
                finished: false,
                new_doc: false,
                untitled: None,
                born_blank: false,
                touched: false,
                remove_untitled: false,
                ai_off: None,
                ai_off_lost: false,
                rec_key: None,
                sources: BTreeSet::new(),
                pictures_left: 0,
                history_count: 0,
                history_failed: false,
                #[cfg(any(test, feature = "testkit"))]
                force_verify_failure: false,
            }),
            changed: Condvar::new(),
        })
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, SaveInner> {
        // 잠금 안에서는 패닉할 일을 하지 않는다. 값은 늘 온전하다.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 상태를 바꾼 뒤 기다리는 쪽을 깨운다.
    pub(crate) fn update<R>(&self, f: impl FnOnce(&mut SaveInner) -> R) -> R {
        let r = f(&mut self.lock());
        self.changed.notify_all();
        r
    }

    pub(crate) fn state(&self) -> (SaveState, bool) {
        let g = self.lock();
        (g.state, g.original_kept)
    }

    /// 요약에 보일 기록 칸: (기록 수, 남기지 못함).
    pub(crate) fn history_state(&self) -> (u32, bool) {
        let g = self.lock();
        (g.history_count, g.history_failed)
    }

    /// 요약에 보일 칸: AI를 껐다고 적지 못했다.
    pub(crate) fn ai_off_lost(&self) -> bool {
        self.lock().ai_off_lost
    }

    /// 작업 스레드: 편집 하나가 문서를 바꿨으면 그 출처를 더한다(메모리만).
    pub(crate) fn add_source(&self, source: HistorySource) {
        self.lock().sources.insert(source);
    }

    pub(crate) fn location(&self) -> Option<Location> {
        self.lock().location.clone()
    }

    /// 문서가 지금 있는 폴더(이름 없는 문서는 이름 없는 폴더).
    pub(crate) fn folder(&self) -> Option<PathBuf> {
        let g = self.lock();
        let path = g.location.as_ref().map(|l| &l.canonical).or(g.untitled.as_ref().map(|u| &u.path));
        path.and_then(|p| p.parent()).map(Path::to_path_buf)
    }

    /// 지우기 표시가 있고 작업 스레드가 끝났으면(남은 저장 없음) 표시를 떼고 지울 계획을 준다(한 번만).
    /// 부른 쪽이 잠금 밖에서 `untitled::remove_ours`로 지운다. 작업 스레드와 관리자가 둘 다 불러도 하나만 받는다.
    pub(crate) fn take_marked_removal(&self) -> Option<Removal> {
        let mut g = self.lock();
        if !(g.remove_untitled && g.finished) {
            return None;
        }
        g.remove_untitled = false;
        if g.in_flight > 0 {
            // 기다림 한도가 지나 끝났다: 아직 쓰는 중일 수 있으니 지우지 않는다(다음 시작에 되살아난다).
            eprintln!("빛글: 저장이 끝나지 않아 이름 없는 파일을 지우지 않습니다");
            return None;
        }
        g.removal()
    }

    /// `take_marked_removal` 뒤 지운다(잠금 밖).
    pub(crate) fn remove_if_marked(&self) {
        if let Some(r) = self.take_marked_removal() {
            untitled::remove_ours(&r);
        }
    }

    /// `done`이 참이 될 때까지(또는 시간이 다 될 때까지) 기다린다. 참이 되었으면 true.
    pub(crate) fn wait_until(&self, timeout: Duration, mut done: impl FnMut(&SaveInner) -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        let mut g = self.lock();
        while !done(&g) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            g = self.changed.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        true
    }

    /// 저장 요청 하나를 연다. 표가 버려지면(작업을 안 했거나 채널에서 사라져도) 센 것을 돌려놓는다.
    pub(crate) fn ticket(self: &Arc<Self>) -> SaveTicket {
        self.update(|g| g.in_flight += 1);
        SaveTicket { doc: Some(self.clone()) }
    }

    /// 작업 스레드가 편집 뒤에 부른다. 저장할 것이 생겼으면 true(일정 스레드를 깨울 것).
    pub(crate) fn note_change(&self, revision: u64, composing: bool, editable: bool, now: u64) -> bool {
        self.update(|g| {
            g.composing = composing;
            g.editable = editable;
            if revision == g.revision {
                return false;
            }
            g.revision = revision;
            if !g.dirty() {
                return false;
            }
            g.last_edit = now;
            g.dirty_since.get_or_insert(now);
            // 실패한 뒤 새로 고쳤으면 다시 해 본다.
            g.blocked_at = None;
            if g.in_flight == 0 {
                g.state = SaveState::Pending;
            }
            true
        })
    }

    /// 일정 스레드: 때가 되었으면 표를 열어 돌려준다.
    fn due(self: &Arc<Self>, now: u64, quiet: u64, max: u64) -> Due {
        let mut g = self.lock();
        if g.closing || g.finished || !g.editable || !g.dirty() || g.in_flight > 0 || g.composing {
            return Due::Idle;
        }
        if g.blocked_at.is_some() {
            return Due::Idle;
        }
        let quiet_done = now.saturating_sub(g.last_edit) >= quiet;
        let max_done = g.dirty_since.is_some_and(|t| now.saturating_sub(t) >= max);
        if quiet_done || max_done {
            g.in_flight += 1;
            drop(g);
            self.changed.notify_all();
            Due::Now(SaveTicket { doc: Some(self.clone()) })
        } else {
            Due::Later
        }
    }
}

enum Due {
    Idle,
    Later,
    Now(SaveTicket),
}

/// 저장 요청 하나의 표. 저장이 끝나거나 하지 않기로 하면(버려지면) `in_flight`를 하나 줄인다.
pub(crate) struct SaveTicket {
    doc: Option<Arc<SaveDoc>>,
}

impl SaveTicket {
    pub(crate) fn doc(&self) -> &Arc<SaveDoc> {
        self.doc.as_ref().expect("표")
    }

    /// 저장 결과를 적고 표를 닫는다.
    fn finish(mut self, f: impl FnOnce(&mut SaveInner)) {
        if let Some(doc) = self.doc.take() {
            doc.update(|g| {
                g.in_flight = g.in_flight.saturating_sub(1);
                f(g);
                g.settle();
            });
        }
    }
}

impl Drop for SaveTicket {
    fn drop(&mut self) {
        if let Some(doc) = self.doc.take() {
            doc.update(|g| {
                g.in_flight = g.in_flight.saturating_sub(1);
                g.settle();
            });
        }
    }
}

/// 어디에 저장하나.
#[derive(Debug, Clone)]
pub(crate) enum Dest {
    /// 문서의 저장 자리.
    InPlace,
    /// 다른 곳에 저장. `expect`는 대상이 이미 있으면 그 지문(대화 상자가 덮어쓰기를 물었다), 없으면 `None`.
    SaveAs { target: PathBuf, expect: Option<DiskStamp> },
}

/// 저장 요청의 결과(기다리는 쪽에 보낸다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaveFail {
    /// 저장하지 못한 이유.
    Reason(SaveReason),
    /// 고칠 수 없는 문서.
    NotEditable,
    /// 문서가 닫혔다.
    Gone,
}

pub(crate) type SaveReply = SyncSender<Result<(), SaveFail>>;

/// 저장 스레드로 가는 일.
pub(crate) struct SaveTask {
    pub ticket: SaveTicket,
    /// 한컴 문서는 `SaveSnapshot`, 마크다운은 문단 글 한 벌(`session::source`).
    pub snap: SaveBody,
    pub dest: Dest,
    /// 내보내기 직전의 상태(다른 곳에 저장이 실패하면 되돌린다).
    pub prev_state: SaveState,
    pub reply: Option<SaveReply>,
    /// 이 저장에 담긴 편집의 출처(`SaveInner.sources`에서 옮겼다). 실패하면 되돌려 합친다.
    pub sources: BTreeSet<HistorySource>,
}

/// 지난 모습을 남긴 결과(저장 스레드가 `doc_guard` 안에서 덧붙이고 솎아 낸 뒤 만든다).
#[derive(Debug)]
pub(crate) struct HistoryKept {
    /// 덧붙이기 결과.
    pub appended: Result<Appended, ErrorCode>,
    /// 덧붙이고 솎아 낸 뒤 줄을 다시 읽은 기록 수(받은 원본 포함). 덧붙이기가 실패했으면 읽지 않아 `None`.
    pub count: Option<u32>,
}

/// 저장 한 번의 결과.
#[derive(Debug)]
pub(crate) enum SaveOutcome {
    /// `history`: 지난 모습을 남긴 결과. 새 문서는 남기지 않아 `None`.
    Saved { stamp: DiskStamp, revision: u64, history: Option<HistoryKept> },
    NeedsLocation(SaveReason),
    Problem(SaveReason),
}

impl SaveOutcome {
    fn reason(&self) -> Option<SaveReason> {
        match self {
            SaveOutcome::Saved { .. } => None,
            SaveOutcome::NeedsLocation(r) | SaveOutcome::Problem(r) => Some(*r),
        }
    }

    fn state(&self) -> SaveState {
        match self {
            SaveOutcome::Saved { .. } => SaveState::Saved,
            SaveOutcome::NeedsLocation(reason) => SaveState::NeedsLocation { reason: *reason },
            SaveOutcome::Problem(reason) => SaveState::Problem { reason: *reason },
        }
    }
}

/// 일정 스레드가 내보내기를 청할 문서 하나.
#[derive(Clone)]
pub(crate) struct Registered {
    pub id: String,
    pub doc: Arc<SaveDoc>,
    pub shared: Arc<DocShared>,
    pub jobs: Sender<Job>,
}

#[derive(Default)]
struct Sched {
    docs: Vec<Registered>,
    kicked: bool,
    stop: bool,
    /// 일정 스레드가 기한 없이 잠들어 있다.
    idle: bool,
}

/// 관리자·작업 스레드·일정 스레드·저장 스레드가 함께 쓰는 저장 문맥.
pub(crate) struct SaveCtx {
    pub cfg: Arc<CoreConfig>,
    pub archive: Archive,
    /// 지난 모습 저장소(상태 없음). 부르는 쪽이 `history::doc_guard`를 쥔다.
    pub history: HistoryStore,
    /// AI를 끈 기록.
    pub ai_off: AiOff,
    sched: Mutex<Sched>,
    wake: Condvar,
    save_tx: Mutex<Option<Sender<SaveTask>>>,
    exports: AtomicU64,
    wakeups: AtomicU64,
    /// 시험용: 다음 지난 모습 남기기에서 패닉한다(`keep_locked`가 잡는다).
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) panic_next_history: std::sync::atomic::AtomicBool,
}

impl SaveCtx {
    /// 문맥을 만들고 일정 스레드와 저장 스레드를 띄운다.
    pub(crate) fn start(cfg: Arc<CoreConfig>) -> Arc<SaveCtx> {
        let (tx, rx) = channel();
        let ctx = Arc::new(SaveCtx {
            archive: Archive::new(cfg.data_dir.clone()),
            history: HistoryStore::new(&cfg.data_dir),
            ai_off: AiOff::new(cfg.data_dir.clone()),
            cfg,
            sched: Mutex::new(Sched::default()),
            wake: Condvar::new(),
            save_tx: Mutex::new(Some(tx)),
            exports: AtomicU64::new(0),
            wakeups: AtomicU64::new(0),
            #[cfg(any(test, feature = "testkit"))]
            panic_next_history: std::sync::atomic::AtomicBool::new(false),
        });
        let c = ctx.clone();
        if let Err(e) = std::thread::Builder::new().name("save-scheduler".into()).spawn(move || c.schedule_loop()) {
            eprintln!("빛글: 저장 일정 스레드를 만들지 못함: {e}");
        }
        let c = ctx.clone();
        if let Err(e) = std::thread::Builder::new().name("save-writer".into()).spawn(move || save_loop(&c, rx)) {
            eprintln!("빛글: 저장 스레드를 만들지 못함: {e}");
        }
        ctx
    }

    pub(crate) fn now(&self) -> u64 {
        self.cfg.clock.now_ms()
    }

    fn sched(&self) -> MutexGuard<'_, Sched> {
        self.sched.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn register(&self, r: Registered) {
        self.sched().docs.push(r);
    }

    pub(crate) fn unregister(&self, id: &str) {
        self.sched().docs.retain(|r| r.id != id);
    }

    /// 일정 스레드를 깨워 곧바로 한 바퀴 돌게 한다.
    pub(crate) fn kick(&self) {
        self.sched().kicked = true;
        self.wake.notify_all();
    }

    /// 관리자가 사라질 때: 일정 스레드를 멈추고 명부(작업 스레드로 가는 길)를 비우고 저장 스레드 길을 닫는다.
    pub(crate) fn shutdown(&self) {
        {
            let mut s = self.sched();
            s.stop = true;
            s.docs.clear();
        }
        self.wake.notify_all();
        *self.save_tx.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// 저장 스레드로 보낸다. 길이 닫혔으면 일을 돌려준다.
    pub(crate) fn send_task(&self, task: SaveTask) -> Result<(), Box<SaveTask>> {
        let tx = self.save_tx.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match tx {
            Some(tx) => tx.send(task).map_err(|e| Box::new(e.0)),
            None => Err(Box::new(task)),
        }
    }

    /// 일정 스레드 한 바퀴: 때가 된 문서에 내보내기를 청한다. (청한 수, 아직 때가 아닌 문서가 있는가)
    fn pass(&self) -> (usize, bool) {
        let docs = self.sched().docs.clone();
        let now = self.now();
        let (quiet, max) = (self.cfg.save.quiet_ms, self.cfg.save.max_interval_ms);
        let mut sent = 0;
        let mut later = false;
        for r in docs {
            match r.doc.due(now, quiet, max) {
                Due::Idle => {}
                Due::Later => later = true,
                Due::Now(ticket) => {
                    self.exports.fetch_add(1, Ordering::SeqCst);
                    sent += 1;
                    r.shared.queued.fetch_add(1, Ordering::SeqCst);
                    let job = Job::ExportForSave { ticket, dest: Dest::InPlace, force: false, reply: None };
                    if r.jobs.send(job).is_err() {
                        // 작업 스레드가 없다. 표는 일과 함께 버려지며 센 것을 돌려놓는다.
                        r.shared.queued.fetch_sub(1, Ordering::SeqCst);
                    }
                }
            }
        }
        (sent, later)
    }

    fn schedule_loop(&self) {
        loop {
            {
                let mut s = self.sched();
                if s.stop {
                    return;
                }
                s.kicked = false;
            }
            self.wakeups.fetch_add(1, Ordering::SeqCst);
            let (_, later) = self.pass();
            let mut s = self.sched();
            if s.stop {
                return;
            }
            if s.kicked {
                continue;
            }
            if later {
                // 고친 문서가 있다: 시계를 다시 보러 짧게 잔다.
                drop(self.wake.wait_timeout(s, TICK).unwrap_or_else(|e| e.into_inner()));
            } else {
                // 고친 문서가 없다: 누가 깨울 때까지 잔다.
                s.idle = true;
                self.wake.notify_all();
                while !s.kicked && !s.stop {
                    s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
                }
                s.idle = false;
            }
        }
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn tick_for_test(&self) -> usize {
        self.pass().0
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn exports_for_test(&self) -> u64 {
        self.exports.load(Ordering::SeqCst)
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn wakeups_for_test(&self) -> u64 {
        self.wakeups.load(Ordering::SeqCst)
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn wait_idle_for_test(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut s = self.sched();
        while !s.idle {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            s = self.wake.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        true
    }

    /// 녹음이 이 문서를 가리키는 번호([`super::DocManager::rec_key`]).
    pub(crate) fn rec_key(&self, id: &str, doc: &SaveDoc) -> Option<ArchiveId> {
        let mut g = doc.lock();
        if !g.new_doc {
            return g.archive.as_ref().map(|i| i.id.clone());
        }
        if g.rec_key.is_none() {
            let sha = match &g.expect {
                Some(e) => e.sha256,
                None => Sha256::digest(format!("빛글 새 문서 {id} {}", self.now())).into(),
            };
            g.rec_key = Some(archive_id(&sha));
        }
        g.rec_key.clone()
    }

    /// 이 문서의 글을 AI로 보내지 못하면 그 까닭. 모두 막은 때는 따로 끈 문서와 까닭이 다르다.
    pub(crate) fn ai_stop(&self, doc: &SaveDoc) -> Option<ErrorCode> {
        let (off, file, rec) = {
            let g = doc.lock();
            (g.ai_off, g.expect.as_ref().map(|e| archive_id(&e.sha256)), g.rec_key.clone())
        };
        match (off, file) {
            (Some(false), _) => None,
            // 한 번도 저장하지 않은 새 문서는 녹음의 번호만 적혀 있다.
            (Some(true), None) => self.ai_off.stop(Side::Rec, Some(rec.as_deref().unwrap_or("0"))).or(Some(ErrorCode::AiOff)),
            (Some(true), file) => self.ai_off.stop(Side::File, file.as_deref()).or(Some(ErrorCode::AiOff)),
            (None, file) => self.ai_off.stop(Side::File, file.as_deref()),
        }
    }

    /// 이 문서의 글이 `bytes`로도 놓인다. 끈 문서면 그 파일도 끈다([`AiOff::follow`]).
    pub(crate) fn follow_file<T>(&self, doc: &SaveDoc, sha: impl FnOnce() -> [u8; 32], then: impl FnOnce() -> T) -> T {
        self.follow(doc, || vec![(Side::File, archive_id(&sha()))], then)
    }

    /// 이 문서의 글이나 녹음이 다른 번호로도 놓인다([`AiOff::follow`]). 적지 못했으면 문서에 남겨 화면이 알리게 한다.
    pub(crate) fn follow<T>(&self, doc: &SaveDoc, ids: impl FnOnce() -> Vec<(Side, ArchiveId)>, then: impl FnOnce() -> T) -> T {
        self.ai_off.follow(|| doc.lock().ai_off == Some(true), ids, |lost| {
            doc.update(|g| g.ai_off_lost = lost);
            then()
        })
    }

    /// 열 때(작업 스레드): 이 바이트의 보관함 번호와 받은 원본이 보관돼 있는지.
    pub(crate) fn archive_info(&self, sha: [u8; 32]) -> (ArchiveInfo, bool) {
        if let Some(id) = self.archive.lookup(&sha) {
            if self.archive.has_original(&id) {
                if archive_id(&sha) == id {
                    return (ArchiveInfo { id, orig_sha: sha }, true);
                }
                // 예전에 저장한 파일(latest)이다. 받은 원본의 해시는 보관본에서 다시 잰다.
                if let Ok(orig) = self.archive.read_original(&id) {
                    return (ArchiveInfo { id, orig_sha: Sha256::digest(&orig).into() }, true);
                }
            }
        }
        let id = archive_id(&sha);
        let kept = self.archive.has_original(&id);
        (ArchiveInfo { id, orig_sha: sha }, kept)
    }
}

// ───────────────────────── 작업 스레드 쪽 ─────────────────────────

/// 작업 스레드에서: 저장 요청 하나를 처리한다(조합 비우기는 부른 쪽이 먼저 한다).
/// 저장할 것이 있고 자리가 맞으면 내보내 저장 스레드로 넘긴다. 아니면 표를 닫고 답한다.
pub(crate) fn export_job(
    ctx: &SaveCtx,
    kind: &SourceKind,
    engine: &mut DocEngine,
    ticket: SaveTicket,
    dest: Dest,
    reply: Option<SaveReply>,
) {
    let answer = |reply: &Option<SaveReply>, r: Result<(), SaveFail>| {
        if let Some(tx) = reply {
            let _ = tx.send(r);
        }
    };
    let doc = ticket.doc().clone();
    if engine.is_composing() {
        // 조합 중에는 저장하지 않는다(일정 스레드는 조합 중인 문서를 고르지 않으니 엇갈린 경우만).
        drop(ticket);
        answer(&reply, Ok(()));
        return;
    }
    if !engine.editability().editable {
        drop(ticket);
        answer(&reply, Err(SaveFail::NotEditable));
        return;
    }
    let (dirty, location, untitled) = {
        let g = doc.lock();
        (g.dirty(), g.location.clone(), g.untitled.is_some())
    };
    if let Dest::InPlace = dest {
        if !dirty {
            drop(ticket);
            answer(&reply, Ok(()));
            return;
        }
        let place = match &location {
            // 이름 없는 자리(M3f)는 앱 자료 폴더 안이다. 임시 폴더 규칙에 걸리지 않게 판정을 건너뛴다
            // (자리가 맞는지는 `save_one`의 지문 확인이 그대로 본다).
            _ if untitled => None,
            None => Some(SaveReason::NoLocation),
            Some(loc) => match fsio::check_place(&loc.canonical, &ctx.cfg.temp_roots) {
                WritePlace::Ok => None,
                WritePlace::ReadOnly => Some(SaveReason::ReadOnly),
                WritePlace::TempFolder => Some(SaveReason::TempFolder),
                WritePlace::Missing => Some(SaveReason::Missing),
            },
        };
        if let Some(reason) = place {
            ticket.finish(|g| {
                g.state = SaveState::NeedsLocation { reason };
                g.blocked_at = Some(g.revision);
            });
            answer(&reply, Err(SaveFail::Reason(reason)));
            return;
        }
    }
    let snap = match catch_unwind(AssertUnwindSafe(|| super::source::export(kind, engine))) {
        Ok(Ok(snap)) => snap,
        Ok(Err(e)) => {
            eprintln!("빛글: 저장 내보내기 실패: {:?} ({})", e.code, e.detail);
            fail_export(ticket, &dest, &reply);
            return;
        }
        Err(_) => {
            eprintln!("빛글: 저장 내보내기 중 패닉");
            fail_export(ticket, &dest, &reply);
            return;
        }
    };
    let (prev_state, sources) = doc.update(|g| {
        let prev = g.state;
        g.state = SaveState::Saving;
        g.dirty_since = None;
        // 이 한 벌에 담긴 편집의 출처. 이 뒤의 편집은 새 집합에 쌓인다.
        (prev, std::mem::take(&mut g.sources))
    });
    let task = SaveTask { ticket, snap, dest, prev_state, reply, sources };
    if let Err(task) = ctx.send_task(task) {
        // 저장 스레드가 없다(관리자가 사라지는 중).
        let SaveTask { ticket, reply, prev_state, sources, .. } = *task;
        ticket.finish(|g| {
            g.state = prev_state;
            g.sources.extend(sources);
        });
        answer(&reply, Err(SaveFail::Gone));
    }
}

fn fail_export(ticket: SaveTicket, dest: &Dest, reply: &Option<SaveReply>) {
    let reason = SaveReason::MergeFailed;
    if let Dest::InPlace = dest {
        ticket.finish(|g| {
            g.state = SaveState::Problem { reason };
            g.blocked_at = Some(g.revision);
        });
    } else {
        drop(ticket);
    }
    if let Some(tx) = reply {
        let _ = tx.send(Err(SaveFail::Reason(reason)));
    }
}

// ───────────────────────── 저장 스레드 ─────────────────────────

fn save_loop(ctx: &SaveCtx, rx: Receiver<SaveTask>) {
    for task in rx.iter() {
        // 병합·검증은 안에서 패닉을 잡는다. 그 밖의 패닉도 이 스레드를 죽이지 않게 한 번 더 감싼다.
        let SaveTask { ticket, snap, dest, prev_state, reply, sources } = task;
        let doc = ticket.doc().clone();
        let outcome = catch_unwind(AssertUnwindSafe(|| match &snap {
            SaveBody::Hancom(snap) => save_one(ctx, &doc, snap, &dest, &sources),
            SaveBody::Markdown(snap) => super::source::save_markdown(ctx, &doc, snap, &dest, &sources),
            SaveBody::Odt(snap) => super::source::save_odt(ctx, &doc, snap, &dest, &sources),
        }))
            .unwrap_or_else(|_| {
                eprintln!("빛글: 저장 중 패닉");
                SaveOutcome::Problem(SaveReason::WriteFailed)
            });
        let result = match outcome.reason() {
            None => Ok(()),
            Some(r) => Err(SaveFail::Reason(r)),
        };
        apply_outcome(ctx, ticket, &dest, outcome, prev_state, sources);
        if let Some(tx) = reply {
            let _ = tx.send(result);
        }
    }
}

/// 결과를 문서 상태에 적는다. 더 고친 것이 남았으면 일정 스레드를 깨운다.
fn apply_outcome(
    ctx: &SaveCtx,
    ticket: SaveTicket,
    dest: &Dest,
    outcome: SaveOutcome,
    prev_state: SaveState,
    sources: BTreeSet<HistorySource>,
) {
    let doc = ticket.doc().clone();
    // 바꿔 넣은 뒤의 식별자(같은 파일 가리기용). 파일을 보므로 잠금 밖에서 잰다.
    let new_location = match (&outcome, dest) {
        (SaveOutcome::Saved { .. }, Dest::SaveAs { target, .. }) => {
            fsio::current_identity(target).map(|identity| Location { canonical: target.clone(), identity })
        }
        (SaveOutcome::Saved { .. }, Dest::InPlace) => {
            // 이름 없는 문서의 첫 저장이면 아직 자리가 없다: 막 만든 이름 없는 파일이 자리가 된다.
            let canonical = {
                let g = doc.lock();
                g.location.as_ref().map(|loc| loc.canonical.clone()).or_else(|| g.untitled.as_ref().map(|u| u.path.clone()))
            };
            canonical.and_then(|canonical| {
                fsio::current_identity(&canonical).map(|identity| Location { canonical, identity })
            })
        }
        _ => None,
    };
    let state = outcome.state();
    // AI를 끈 문서면 방금 쓴 파일도 끈다. 쓰기 앞에 한 번 적었지만, 그사이 껐을 수 있다. 지문(`expect`)을 적는 일과 한 잠금 안이라 빠지는
    // 파일이 없다.
    let written = match &outcome {
        SaveOutcome::Saved { stamp, .. } => Some(stamp.sha256),
        _ => None,
    };
    // 이름 정하기(이름 없는 문서의 다른 곳에 저장)가 성공했을 때 지울 옛 이름 없는 파일.
    let mut left_untitled: Option<Removal> = None;
    let finish = || ticket.finish(|g| match outcome {
        SaveOutcome::Saved { stamp, revision, history } => {
            g.expect = Some(stamp);
            // 덧붙이기가 성공했으면 기록 수는 저장 스레드가 잠금 안에서 줄을 다시 읽은 값이다(같은 번호를 두 탭이
            // 쓰거나 솎아 내도 맞는다). 아니면(덧붙이기 실패) 더하기로 어림한다.
            let reread = match &history {
                Some(HistoryKept { appended: Ok(_), count: Some(c) }) => Some(*c),
                _ => None,
            };
            // 새 문서는 받은 원본이 없다(보관하지 않았다).
            if !g.new_doc {
                // 지난 모습을 남기지 않는 형식(마크다운, `history: None`)은 0번 모습도 세지 않는다.
                if !g.original_kept && reread.is_none() && history.is_some() {
                    // 이번에 받은 원본을 처음 보관했다: 0번 모습이 생겼다.
                    g.history_count = g.history_count.saturating_add(1);
                }
                g.original_kept = true;
            }
            match history {
                Some(HistoryKept { appended: Ok(appended), .. }) => {
                    match (reread, appended) {
                        (Some(c), _) => g.history_count = c,
                        (None, Appended::Added { .. }) => g.history_count = g.history_count.saturating_add(1),
                        (None, Appended::Same) => {}
                    }
                    g.history_failed = false;
                }
                Some(HistoryKept { appended: Err(_), .. }) => g.history_failed = true,
                None => {}
            }
            g.saved_revision = g.saved_revision.max(revision);
            g.saved_since_open = true;
            g.blocked_at = None;
            if let (Dest::SaveAs { .. }, true) = (dest, g.untitled.is_some()) {
                // 이름 없는 자리를 떠난다(성공이 확정된 여기서만). 지울 계획은 옛 자리의 지문으로 만들고
                // `untitled`를 비운다. 새 자리의 식별자를 못 읽었으면 자리를 비운다(옛 이름 없는 파일로 돌아가지 않게).
                // 지문을 모르면(한 번도 쓰지 않음) 지울 것이 없다.
                left_untitled = g.removal().map(|r| Removal { restored: false, ..r });
                g.untitled = None;
                g.location = None;
            }
            if let Some(loc) = new_location {
                g.location = Some(loc);
            }
            g.state = if g.in_flight > 0 { SaveState::Saving } else { SaveState::Saved };
        }
        _ => {
            // 저장하지 못한 편집의 출처는 다음 저장으로 넘긴다.
            g.sources.extend(sources);
            match dest {
                Dest::InPlace => {
                    g.state = state;
                    g.blocked_at = Some(g.revision);
                }
                // 다른 곳에 저장이 실패해도 문서의 자리·상태는 그대로다(실패는 부른 쪽이 받는다).
                Dest::SaveAs { .. } => g.state = prev_state,
            }
        }
    });
    match written {
        Some(sha) => ctx.follow_file(&doc, || sha, finish),
        None => finish(),
    }
    // 잠금 밖에서, 우리 파일일 때만 지운다(누가 바꿔 놓았으면 남긴다). 저장 스레드는 하나라 앞선 저장은 모두 끝났다.
    if let Some(r) = left_untitled {
        untitled::remove_ours(&r);
    }
    // `settle`이 Saved/Pending을 정한 뒤: 더 고친 것이 남았으면 다음 저장 때를 잡도록 깨운다.
    let pending = doc.lock().state == SaveState::Pending;
    if pending {
        ctx.kick();
    }
}

/// 저장 한 번: 병합 → 임시 파일 → 다시 읽기 → 검증 → 지문 확인 → (처음이면) 원본 보관 → 바꿔 넣기 → 색인 →
/// 지난 모습 남기기. 어느 단계에서 멈춰도 대상 파일은 그대로이고 임시 파일은 `Staged`가 버려지며 지워진다.
/// 지난 모습 남기기는 바꿔 넣기가 성공한 뒤에만 하고, 실패해도 저장은 성공이다(`history_failed`만 남는다).
fn save_one(
    ctx: &SaveCtx,
    doc: &SaveDoc,
    snap: &SaveSnapshot,
    dest: &Dest,
    sources: &BTreeSet<HistorySource>,
) -> SaveOutcome {
    use SaveOutcome::{NeedsLocation, Problem};
    let (location, expect, archive, kept, new_doc, untitled) = {
        let g = doc.lock();
        (
            g.location.clone(),
            g.expect.clone(),
            g.archive.clone(),
            g.original_kept,
            g.new_doc,
            g.untitled.as_ref().map(|u| u.path.clone()),
        )
    };
    #[cfg(any(test, feature = "testkit"))]
    let force_fail = doc.lock().force_verify_failure;
    #[cfg(not(any(test, feature = "testkit")))]
    let force_fail = false;
    let (target, expect): (PathBuf, Option<DiskStamp>) = match dest {
        Dest::InPlace => match location {
            Some(loc) => match expect {
                Some(e) => (loc.canonical, Some(e)),
                // 연 파일의 지문이 없다(읽은 뒤 바로 사라짐 등): 덮어쓰지 않는다.
                None => return NeedsLocation(SaveReason::ChangedOnDisk),
            },
            // 이름 없는 문서의 첫 저장: 이름 없는 파일을 새로 만든다. 지문이 없으니 아래에서 그 자리에
            // 무엇이 있으면 덮어쓰지 않는다(ChangedOnDisk).
            None => match untitled {
                Some(path) => (path, expect),
                None => return NeedsLocation(SaveReason::NoLocation),
            },
        },
        Dest::SaveAs { target, expect } => (target.clone(), expect.clone()),
    };

    // 그 사이 더 고쳤으면 곧 다시 저장한다. 첫 쪽의 그림은 그때 그린다.
    let more = doc.lock().revision > snap.revision;
    let bytes = match if more { snap.merged() } else { snap.merged_and_drawn() } {
        Ok(bytes) => bytes,
        Err(e) => {
            eprintln!("빛글: {e}");
            return Problem(e.reason());
        }
    };
    let staged = match fsio::stage(&target, &bytes) {
        Ok(s) => s,
        Err(StageError::ReadOnly) => return NeedsLocation(SaveReason::ReadOnly),
        Err(StageError::Write(_)) => return Problem(SaveReason::WriteFailed),
    };
    let back = match staged.read_back() {
        Ok(b) => b,
        Err(_) => return Problem(SaveReason::WriteFailed),
    };
    if back != bytes {
        eprintln!("빛글: 저장본을 다시 읽은 바이트가 쓴 것과 다름");
        return Problem(SaveReason::VerifyFailed);
    }
    drop(bytes);
    if let Err(e) = snap.check(&back) {
        eprintln!("빛글: {e}");
        return Problem(e.reason());
    }
    // `back`(검증한 바이트 = 쓴 바이트)은 바꿔 넣은 뒤 지난 모습으로 남기려고 들고 있는다.
    if force_fail {
        return Problem(SaveReason::VerifyFailed);
    }
    // 바꿔 넣기 직전 디스크가 마지막으로 읽거나 쓴 것과 같은지(보관하기 전에 본다. commit이 한 번 더 본다).
    match &expect {
        Some(e) => match fsio::stamp(&target) {
            Ok(now) if now.same_content(e) => {}
            Ok(_) => return NeedsLocation(SaveReason::ChangedOnDisk),
            Err(ErrorCode::NotFound) => return NeedsLocation(SaveReason::Missing),
            Err(_) => return Problem(SaveReason::WriteFailed),
        },
        // 새 파일로 저장하는데 그 사이 누가 만들었다: 덮어쓰지 않는다.
        None if std::fs::symlink_metadata(&target).is_ok() => {
            return NeedsLocation(SaveReason::ChangedOnDisk);
        }
        None => {}
    }
    // 새 문서(M3f)는 받은 원본이 없다: 보관·색인을 하지 않는다.
    let info = (!new_doc).then(|| {
        archive.unwrap_or_else(|| ArchiveInfo {
            id: archive_id(&snap.base.orig_sha256),
            orig_sha: snap.base.orig_sha256,
        })
    });
    if let (Some(info), false) = (&info, kept) {
        let _g = archive_guard();
        if let Err(code) = ctx.archive.keep_original(&info.id, &snap.base.orig) {
            eprintln!("빛글: 받은 원본 보관 실패: {code:?}");
            return Problem(SaveReason::ArchiveFailed);
        }
    }
    // AI를 끈 문서면 쓸 파일의 번호부터 적는다: 쓴 바로 뒤에 꺼져도 그 파일은 꺼진 채다.
    ctx.follow_file(doc, || Sha256::digest(&back).into(), || {});
    // 기대 지문이 없으면 비어 있어야 하는 이름이다.
    let committed = match &expect {
        Some(e) => staged.commit(Some(e)),
        None => staged.commit_new(),
    };
    let stamp = match committed {
        Ok(s) => s,
        Err(CommitError::ChangedOnDisk) => return NeedsLocation(SaveReason::ChangedOnDisk),
        Err(CommitError::Missing) => return NeedsLocation(SaveReason::Missing),
        Err(CommitError::Io(_)) => return Problem(SaveReason::WriteFailed),
    };
    let mut history = None;
    if let Some(info) = info {
        {
            let _g = archive_guard();
            // 색인을 못 적어도 파일은 이미 바르게 바뀌었다. 다음에 열 때 원본을 못 찾을 수 있을 뿐이다.
            if let Err(code) = ctx.archive.note_saved(&info.id, &info.orig_sha, &stamp.sha256, ctx.now()) {
                eprintln!("빛글: 보관함 색인 적기 실패: {code:?}");
            }
        }
        // 지난 모습 남기기: `ARCHIVE_LOCK`을 놓은 뒤, 세션 잠금 밖에서 문서 번호 잠금 아래. 안에서 난 패닉은
        // `keep_locked`가 잡는다(파일은 이미 바뀌었다: 저장은 `Saved`, `history_failed`만 선다).
        history = Some(keep_version(ctx, &info.id, &back, &stamp.sha256, sources));
        doc.update(|g| g.archive = Some(info));
    } else {
        relink_new_doc(ctx, doc, &stamp);
    }
    SaveOutcome::Saved { stamp, revision: snap.revision, history }
}

/// 새 문서를 저장했다: 녹음과 AI 끔을 방금 쓴 파일의 번호로 옮겨 적는다. 이 파일을 나중에 열면 그 번호다.
/// 결과를 `SaveDoc`에 적기 전에(`expect`가 앞선 파일의 지문일 때) 부른다.
pub(crate) fn relink_new_doc(ctx: &SaveCtx, doc: &SaveDoc, stamp: &DiskStamp) {
    let now = archive_id(&stamp.sha256);
    let old = {
        let g = doc.lock();
        g.rec_key.clone().or_else(|| g.expect.as_ref().map(|e| archive_id(&e.sha256)))
    };
    let Some(old) = old.filter(|old| *old != now) else {
        return doc.update(|g| g.rec_key = Some(now));
    };
    let dir = &ctx.cfg.data_dir;
    // 끈 문서면 녹음의 새 번호도 끈다. 옮기는 동안에는 둘 다 적혀 있어 빈틈이 없다.
    ctx.follow(doc, || vec![(Side::Rec, now.clone())], || {
        crate::rec::store::relink(dir, &old, &now);
        doc.update(|g| g.rec_key = Some(now.clone()));
    });
}

/// 저장본 하나를 지난 모습으로 남기고(출처가 비었으면 직접 고침) 쌓인 것을 솎아 낸다. 같은 `doc_guard` 안에서
/// 덧붙이기 → 솎아 내기 → 기록 수 다시 읽기를 차례로 한다(끼어드는 덧붙이기가 없다). 실패는 로그 한 줄만 —
/// 파일 쓰기는 이미 성공했다(솎아 내기가 실패해도 덧붙인 모습은 그대로다). 저장 스레드와 돌아가기(관리자)가 부른다.
/// 세션 잠금 1~4와 `ARCHIVE_LOCK`을 쥐지 않은 채 부른다.
pub(crate) fn keep_version(
    ctx: &SaveCtx,
    id: &ArchiveId,
    bytes: &[u8],
    sha: &[u8; 32],
    sources: &BTreeSet<HistorySource>,
) -> HistoryKept {
    let _g = history::doc_guard(id);
    keep_locked(ctx, id, bytes, sha, sources)
}

/// `keep_version`의 몸통. 부르는 쪽이 `doc_guard(id)`를 쥐고 있다. 안에서 난 패닉은 여기서 잡아 남기기 실패로
/// 돌려준다(로그 한 줄). 잠금은 부른 쪽이 그대로 쥐고 있다가 보통 길로 놓는다.
pub(crate) fn keep_locked(
    ctx: &SaveCtx,
    id: &ArchiveId,
    bytes: &[u8],
    sha: &[u8; 32],
    sources: &BTreeSet<HistorySource>,
) -> HistoryKept {
    catch_unwind(AssertUnwindSafe(|| keep_unguarded(ctx, id, bytes, sha, sources))).unwrap_or_else(|_| {
        eprintln!("빛글: 지난 모습 남기기 중 패닉");
        HistoryKept { appended: Err(ErrorCode::WriteFailed), count: None }
    })
}

/// 덧붙이기 → 솎아 내기 → 수 다시 읽기(잠금은 부른 쪽이 쥐고, 패닉은 `keep_locked`가 잡는다).
fn keep_unguarded(
    ctx: &SaveCtx,
    id: &ArchiveId,
    bytes: &[u8],
    sha: &[u8; 32],
    sources: &BTreeSet<HistorySource>,
) -> HistoryKept {
    #[cfg(any(test, feature = "testkit"))]
    if ctx.panic_next_history.swap(false, Ordering::SeqCst) {
        panic!("시험: 지난 모습 남기기 중 패닉");
    }
    let sources: Vec<HistorySource> =
        if sources.is_empty() { vec![HistorySource::Typed] } else { sources.iter().copied().collect() };
    let now = ctx.now();
    let appended = ctx.history.append(id, bytes, sha, now, &sources);
    match &appended {
        Err(code) => eprintln!("빛글: 지난 모습 남기기 실패: {code:?}"),
        Ok(_) => {
            if let Err(code) = ctx.history.prune(id, now) {
                eprintln!("빛글: 지난 모습 솎아 내기 실패: {code:?}");
            }
        }
    }
    // 받은 원본을 보관한 문서만 여기에 온다(`info`가 있을 때): 0번 모습이 있다.
    let count = appended.is_ok().then(|| ctx.history.count(id, true));
    HistoryKept { appended, count }
}

/// 검증한 바이트를 새 파일(또는 대화 상자가 덮어쓰기를 물은 파일)에 원자적으로 쓴다. 문서 상태·보관함은 모른다.
pub(crate) fn write_copy(target: &Path, expect: Option<&DiskStamp>, bytes: &[u8]) -> Result<(), ErrorCode> {
    let staged = fsio::stage(target, bytes).map_err(|_| ErrorCode::WriteFailed)?;
    if staged.read_back().map_err(|_| ErrorCode::WriteFailed)? != bytes {
        return Err(ErrorCode::WriteFailed);
    }
    let done = match expect {
        Some(e) => staged.commit(Some(e)),
        None => staged.commit_new(),
    };
    done.map(drop).map_err(|_| ErrorCode::WriteFailed)
}

/// 고른 이름에 형식의 확장자가 이미 있는가. 없으면 [`save_as_target`]이 붙인다.
pub(crate) fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(ext))
}

/// 다른 곳에 저장할 대상 경로: 형식의 확장자를 붙이고, 있는 파일이면 링크를 따라간 실제 경로,
/// 없으면 정규화한 폴더 + 이름. 폴더가 없으면 `None`.
pub(crate) fn save_as_target(path: &Path, ext: &str) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let name = if has_ext(path, ext) { name } else { format!("{name}.{ext}") };
    let path = path.with_file_name(name);
    if let Ok(real) = std::fs::canonicalize(&path) {
        return Some(real);
    }
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let parent = std::fs::canonicalize(parent).ok()?;
    let name = path.file_name()?;
    parent.is_dir().then(|| parent.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_as_target_adds_extension() {
        let dir = std::env::temp_dir().join(format!("bitgeul-saveas-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let real = std::fs::canonicalize(&dir).unwrap();
        assert_eq!(save_as_target(&dir.join("a"), "hwp"), Some(real.join("a.hwp")));
        assert_eq!(save_as_target(&dir.join("a.HWP"), "hwp"), Some(real.join("a.HWP")));
        assert_eq!(save_as_target(&dir.join("a.hwpx"), "hwp"), Some(real.join("a.hwpx.hwp")));
        assert_eq!(save_as_target(&dir.join("없음").join("a.hwp"), "hwp"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settle_is_honest() {
        let d = SaveDoc::new(None);
        d.update(|g| {
            g.revision = 3;
            g.saved_revision = 2;
            g.settle();
        });
        assert_eq!(d.state().0, SaveState::Pending);
        let t = d.ticket();
        assert_eq!(d.lock().in_flight, 1);
        t.finish(|g| g.saved_revision = 3);
        assert_eq!(d.lock().in_flight, 0);
        assert_eq!(d.state().0, SaveState::Saved);
        // 버려진 표도 센 것을 돌려놓는다.
        drop(d.ticket());
        assert_eq!(d.lock().in_flight, 0);
    }
}
