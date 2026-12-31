//! 문서 관리자. 열린 문서 목록과 문서마다의 작업 스레드를 가진다.
//!
//! - 모든 메서드는 짧게 잠그고 바로 돌아온다. 오래 걸리는 일(읽기·조판·그리기·편집)은 작업 스레드가 한다.
//!   `render_svg`와 편집·질의 메서드(`edit`, `hit` 등)만 그 문서의 작업 스레드 답을 기다린다(잠금은 놓고 기다린다).
//! - 같은 문서에 몰린 요청은 보낸 순서대로 한다. 무엇을 먼저 그릴지(보이는 쪽 우선, 낡은 요청 버리기)는
//!   화면부 `renderQueue`(T9)가 정한다. 핵심부는 닫힌 문서에 남은 요청을 그리지 않고 `UnknownDoc`으로 답한다.
//! - 닫기는 기다리지 않는다. 여는 중이면 취소 표시만 하고(rhwp에 취소가 없다, 정할 것 C1) 목록에서 바로 뺀다.
//!   스레드 손잡이는 모아 두었다가 끝난 것부터 거둔다(join).
//! - 저장(T9)은 `save` 모듈: 문서마다 `SaveDoc`(저장 상태), 관리자마다 일정 스레드 하나와 저장 스레드 하나.
//!   닫기는 탭을 바로 지우고 작업 스레드에 `Finish`를 보낸다(조합 칸 비우기 → 남은 저장 → 끝).
//!   잠금 순서는 `save` 모듈 머리글에 적었다.

mod ai_fit;
mod ai_look;
mod ai_prep;
mod convert;
pub mod gate;
mod md_blocks;
mod md_cells;
mod md_links;
mod md_pics;
mod md_toc;
mod odt_blocks;
pub(crate) mod preview;
pub(crate) mod save;
pub(crate) mod source;
pub(crate) mod untitled;
pub mod worker;

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub use ai_prep::AiAsk;
pub(crate) use convert::heading_slugs;
pub use gate::{OpenGate, OpenPermit, OPEN_SLOTS};
pub use worker::{OpenHook, WORKER_STACK_BYTES};

use crate::ai::lane::Lane;
use crate::ai::off::Side;
use crate::ai::ready::{AiPrepared, AskKind};
use crate::config::CoreConfig;
use crate::engine::{Brush, Cells, Rich};
use crate::fsio;
use crate::protocol::{
    Caret, CaretAt, CaretSpot, CheckResult, CmdError, DocFormat, DocId, DocStatus, DocSummary, EditCmd, EditResult,
    DocBookmarks, DocCatalog, DocDues, DocMemos, DocSource, DocTables, LinkAt, ErrorCode, FindOptions, FindRange, FindRects, FindResult, FormatState, HistoryCount, HistoryDiff, HistoryEntry, HistoryList,
    HistoryRestored, HistorySource, HistorySvg, MarginKind, Motion, Moved, OpenStage, PageBox, PageNumberState, PagePictures, PageSetup, PicInfo, RichCopy, SaveReason, SaveState, OutsideReport, SavedAs, SavedCopy, Selection, SlotAt, TextPos, ZoneInfo, CellRange, CellsCopy, TableRef,
};
use preview::{Preview, PreviewKey, TextsSlot};
use save::{ArchiveInfo, Dest, Location, Registered, SaveCtx, SaveDoc, SaveFail, CLOSE_WAIT};
use worker::{AliveGuard, DocShared, Job, Phase, Reply, Source, WorkerSpec};

/// 바이트의 SHA-256.
fn sha256(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}

/// 다른 곳에 쓸 대상: 형식에 맞춘 경로, 이미 있으면 그 지문, 고른 이름에 확장자가 이미 있었는지.
struct NewFile {
    target: PathBuf,
    expect: Option<fsio::DiskStamp>,
    asked: bool,
}

/// 고른 경로를 [`NewFile`]로. 붙인 확장자의 이름이 이미 있으면 `NameTaken`.
fn new_file(format: DocFormat, path: &Path) -> Result<NewFile, ErrorCode> {
    let ext = match format {
        DocFormat::Hwp => "hwp",
        DocFormat::Hwpx => "hwpx",
        // 마크다운 확장자는 둘이다: 고른 이름이 `.markdown`이면 그대로 둔다.
        DocFormat::Markdown if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("markdown")) => "markdown",
        DocFormat::Markdown => "md",
        DocFormat::Odt => "odt",
        DocFormat::Hwp3 | DocFormat::Hml => return Err(ErrorCode::NotEditable),
    };
    let target = save::save_as_target(path, ext).ok_or(ErrorCode::WriteFailed)?;
    // 붙인 이름은 물은 적이 없는 이름이다. 비어 있을 때만 새 파일로 쓴다(그사이 생긴 파일도 덮지 않게 `None`).
    let asked = save::has_ext(path, ext);
    if !asked && std::fs::symlink_metadata(&target).is_ok() {
        return Err(ErrorCode::NameTaken);
    }
    let expect = match std::fs::metadata(&target) {
        _ if !asked => None,
        Ok(m) if m.is_file() => Some(fsio::stamp(&target).map_err(|_| ErrorCode::WriteFailed)?),
        Ok(_) => return Err(ErrorCode::WriteFailed),
        Err(_) => None,
    };
    Ok(NewFile { target, expect, asked })
}

/// 사본에 담을 바이트를 만들지 못한 까닭을 화면의 말로.
fn copy_refused(r: SaveReason) -> ErrorCode {
    match r {
        SaveReason::WriteFailed => ErrorCode::WriteFailed,
        _ => ErrorCode::SaveRefused,
    }
}

pub struct DocManager {
    inner: Mutex<Inner>,
    gate: OpenGate,
    hook: Option<OpenHook>,
    alive: Arc<AtomicUsize>,
    ctx: Arc<SaveCtx>,
    /// 지난 모습 미리 보기(M3g). 관리자마다 스레드 하나, 엔진 하나.
    preview: Preview,
    /// AI 요청 스레드(첫 바퀴 D3). 처음 쓸 때 띄운다.
    ai: AiLane,
    /// 마지막으로 뜬 서식과 뜬 문서(`doc_copy_format`). 그 문서를 닫아도 다른 문서에 입힐 수 있다.
    brush: Mutex<Option<(String, Brush)>>,
    /// 마지막으로 서식까지 복사한 글(`doc_copy_rich`)과 그 번호를 센 것. 하나만 든다.
    rich: Mutex<KeptRich>,
    /// 마지막으로 모양째 복사한 칸들(`doc_copy_cells`)과 그 번호를 센 것. 하나만 든다.
    cells: Mutex<KeptCells>,
    /// 이번 실행에서 만든 사본의 경로(번호 = 자리 + 1). 화면에는 번호만 간다.
    copies: Mutex<Vec<PathBuf>>,
    /// 다른 형식으로 바꿔 두고 저장을 기다리는 것 하나.
    converted: Mutex<convert::Slot>,
    /// 이번 실행에서 열어 둔 탭을 이미 되살렸는가(화면이 다시 읽혀도 닫은 탭을 다시 열지 않는다).
    restored: std::sync::atomic::AtomicBool,
    /// 지난 탭 가운데 지금 찾을 수 없어 목록에 남겨 둘 것.
    held: Mutex<Vec<crate::update::reopen::Held>>,
    /// 모두 제거 뒤에는 탭 목록을 적지 않는다(`held` 잠금 아래에서 본다). 문서를 새로 열면 내린다.
    forgotten: std::sync::atomic::AtomicBool,
    /// 녹음 요약이 도는 자리(첫 바퀴 E3). 고치기와 스레드·취소가 따로다. 쓰는 곳은 `commands::ai`.
    pub(crate) summary: Lane<crate::ai::SummaryResp>,
    /// 받은 공문 정리가 도는 자리. 고치기, 녹음 요약과 따로다.
    pub(crate) brief: Lane<crate::ai::Digested>,
    /// 양식 채우기.
    pub(crate) fill: Lane<crate::ai::Filled>,
    /// 시험용: 다음 돌아가기 쓰기를 실패시킨다.
    #[cfg(any(test, feature = "testkit"))]
    fail_next_write: std::sync::atomic::AtomicBool,
    /// 시험용: 다음 돌아가기·되돌리기의 "저장 뒤·옛 스레드 물리기 전" 자리에서 한 번 불린다.
    #[cfg(any(test, feature = "testkit"))]
    restore_gap_hook: Mutex<Option<RestoreGapHook>>,
    /// 시험용: 다음 불러오기의 "새 파일 확인 뒤·바꿔 끼우기 전" 자리에서 한 번 불린다.
    #[cfg(any(test, feature = "testkit"))]
    reload_gap_hook: Mutex<Option<RestoreGapHook>>,
    /// 시험용: 다음 불러오기의 새 파일 확인을 이만큼 늦춘다.
    #[cfg(any(test, feature = "testkit"))]
    reload_delay: Mutex<Option<Duration>>,
    /// 파일 확인(불러오기·바깥 변경)을 기다리는 한도(`RELOAD_WAIT`, 시험은 줄인다).
    reload_wait: Mutex<Duration>,
    /// 도는 바깥 변경 읽기: 경로와 시작한 때. 스레드가 끝나면 사라진다.
    outside_reads: Mutex<Vec<Weak<(PathBuf, Instant)>>>,
}

/// 시험용 돌아가기 틈 고리.
#[cfg(any(test, feature = "testkit"))]
type RestoreGapHook = Box<dyn FnOnce(&DocManager) + Send>;

#[derive(Default)]
struct KeptRich {
    /// 지금까지 센 번호(`RichCopy.clip`).
    last: u32,
    /// 복사한 문서와 글. `last`번이 기억한 것이다.
    kept: Option<(String, Rich)>,
}

#[derive(Default)]
struct KeptCells {
    /// 지금까지 센 번호(`CellsCopy.clip`).
    last: u32,
    /// 복사한 문서와 칸들. `last`번이 기억한 것이다.
    kept: Option<(String, Cells)>,
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    /// 연 순서.
    docs: Vec<Entry>,
    /// 닫은 문서의 스레드. 끝난 것부터 거둔다.
    retired: Vec<JoinHandle<()>>,
    /// 닫는 중(마지막 저장을 하는 중)인 문서. 같은 파일을 다시 열면 그 저장이 끝난 뒤에 읽는다.
    closing: Vec<Arc<SaveDoc>>,
}

struct Entry {
    id: DocId,
    name: String,
    started: Instant,
    shared: Arc<DocShared>,
    /// 저장 상태. 저장 자리(정규화 경로)와 같은 파일 가리기용 식별자도 여기 있다(저장할 때마다 바뀐다).
    /// 경로는 화면부로 보내는 값(`DocSummary` 등)에 넣지 않는다.
    save: Arc<SaveDoc>,
    /// 작업 스레드로 가는 길. 놓으면 스레드가 끝난다. 스레드가 없으면(열기 전 실패) `None`.
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

/// 기록을 볼 문서의 값(세션 잠금 아래에서 복사한 것).
struct HistoryTarget {
    /// 문서 번호와 받은 원본 해시. 없으면 기록이 없다(새 문서).
    info: Option<ArchiveInfo>,
    /// 받은 원본이 보관돼 있다.
    kept: bool,
    /// 지금 파일 지문의 해시(마지막에 읽거나 쓴 것).
    now_sha: Option<[u8; 32]>,
    /// 지난 모습을 여는 길.
    open_as: source::OpenAs,
    /// 문서가 있는 폴더(마크다운의 그림을 찾는다).
    folder: Option<PathBuf>,
}

/// 준비된 문서 하나에 일을 보낼 손잡이.
struct Handle {
    jobs: Sender<Job>,
    shared: Arc<DocShared>,
    save: Arc<SaveDoc>,
    format: DocFormat,
}

impl Handle {
    /// 작업을 보낸다(잠금 밖에서). 작업 스레드가 없으면 그 문서 상태의 code.
    fn send(&self, job: Job) -> Result<(), ErrorCode> {
        self.shared.queued.fetch_add(1, Ordering::SeqCst);
        if self.jobs.send(job).is_err() {
            self.shared.queued.fetch_sub(1, Ordering::SeqCst);
            return Err(gone_code(&self.shared));
        }
        Ok(())
    }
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
            Phase::Ready { format, pages, revision, editable } => {
                let (save, original_kept) = self.save.state();
                let (history_count, history_failed) = self.save.history_state();
                let ai_off_lost = self.save.ai_off_lost();
                (
                    Some(format),
                    DocStatus::Ready {
                        page_count: pages.len() as u32,
                        revision,
                        editable,
                        save,
                        original_kept,
                        history_count,
                        history_failed,
                        ai_off_lost,
                    },
                )
            }
            Phase::Failed(code) => (None, DocStatus::Failed { error: CmdError::new(code) }),
        };
        let new_doc = self.save.lock().new_doc_info();
        DocSummary { doc_id: self.id.clone(), name: self.name.clone(), format, status, existing, new_doc }
    }
}

impl Default for DocManager {
    fn default() -> Self {
        Self::new()
    }
}

/// 설정 없이 만든 관리자의 설정: 데이터 폴더는 `<임시 폴더>/bitgeul-core-<pid>`, 임시 폴더 규칙은 기본값
/// (그래서 임시 폴더 안 파일은 그 자리에 저장하지 않는다), 시계는 실제 시계.
pub fn default_config() -> CoreConfig {
    let mut cfg =
        CoreConfig::new(std::env::temp_dir().join(format!("bitgeul-core-{}", std::process::id())));
    cfg.temp_roots = fsio::default_temp_roots();
    cfg
}

impl DocManager {
    pub fn new() -> Self {
        Self::with_config(Arc::new(default_config()))
    }

    /// 설정(데이터 폴더·임시 폴더 규칙·시계·저장 시간)으로 만든다. 저장 일정 스레드와 저장 스레드를 띄운다.
    pub fn with_config(cfg: Arc<CoreConfig>) -> Self {
        Self::build(cfg, None)
    }

    /// 시험용: 열기 직전(읽기 뒤, rhwp 조판 앞)에 문서 이름으로 `hook`을 부른다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn with_open_hook(hook: OpenHook) -> Self {
        Self::build(Arc::new(default_config()), Some(hook))
    }

    /// 시험·개발 서버용: 설정과 열기 고리를 함께.
    #[cfg(any(test, feature = "testkit"))]
    pub fn with_config_and_hook(cfg: Arc<CoreConfig>, hook: OpenHook) -> Self {
        Self::build(cfg, Some(hook))
    }

    fn build(cfg: Arc<CoreConfig>, hook: Option<OpenHook>) -> Self {
        // 데이터 폴더를 새로 만들 때(없거나 비어 있을 때)만 표식을 둔다 — 모두 제거(A3)는 표식이 있는 폴더만 지운다.
        let used_before = crate::wipe::ensure_marker(&cfg);
        // 새 판으로 처음 켰는지 본다("새 버전으로 바뀌었습니다"). 표식을 보아야 하므로 여기서 한다.
        crate::update::arrive(&cfg, used_before);
        let gate = OpenGate::new(OPEN_SLOTS);
        DocManager {
            inner: Mutex::new(Inner::default()),
            preview: Preview::start(gate.clone(), hook.clone()),
            gate,
            hook,
            alive: Arc::new(AtomicUsize::new(0)),
            ctx: SaveCtx::start(cfg),
            ai: AiLane::default(),
            brush: Mutex::new(None),
            rich: Mutex::default(),
            cells: Mutex::default(),
            copies: Mutex::new(Vec::new()),
            converted: Default::default(),
            restored: Default::default(),
            held: Default::default(),
            forgotten: Default::default(),
            summary: Lane::default(),
            brief: Lane::default(),
            fill: Lane::default(),
            #[cfg(any(test, feature = "testkit"))]
            fail_next_write: std::sync::atomic::AtomicBool::new(false),
            #[cfg(any(test, feature = "testkit"))]
            restore_gap_hook: Mutex::new(None),
            #[cfg(any(test, feature = "testkit"))]
            reload_gap_hook: Mutex::new(None),
            #[cfg(any(test, feature = "testkit"))]
            reload_delay: Mutex::new(None),
            reload_wait: Mutex::new(RELOAD_WAIT),
            outside_reads: Default::default(),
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
        // 바뀐 파일이면 새로 연다. 식별자는 저장(바꿔 넣기)할 때마다 새 파일 것으로 바뀐다.
        if let Some(e) = inner.docs.iter().find(|e| {
            !matches!(e.shared.phase(), Phase::Failed(_))
                && e.save.location().is_some_and(|loc| {
                    loc.identity == identity && fsio::current_identity(&loc.canonical) == Some(identity)
                })
        }) {
            let summary = e.summary(true);
            drop(inner);
            crate::recent::note(&self.ctx.cfg.data_dir, &canonical, self.ctx.now());
            return summary;
        }
        let location = Location { canonical: canonical.clone(), identity };
        self.start(&mut inner, name, Some(location), Source::Path(canonical))
    }

    /// 바이트로 연다(시험·개발용). 같은 파일 가리기를 하지 않는다.
    pub fn open_bytes(&self, name: &str, bytes: Vec<u8>) -> DocSummary {
        let mut inner = self.lock();
        inner.reap();
        self.start(&mut inner, name.to_string(), None, Source::Bytes(bytes))
    }

    /// 새 문서를 만든다(M3f). 바로 돌아온다: 여는 중 요약(`새 문서 N`, `newDoc.untitled`·`blank`).
    /// 빈 문서 바이트는 작업 스레드가 만들어 받은 원본처럼 연다(마크다운은 빈 바이트 0, ODT는 `odt::new_doc`). 이름 없는 파일은 처음 자동 저장할 때 생긴다.
    /// hwp·hwpx·md·odt 밖 형식은 `BAD_ARGS`, 이름 없는 폴더를 못 만들면 `WRITE_FAILED`.
    pub fn new_doc(&self, format: DocFormat) -> Result<DocSummary, CmdError> {
        if !matches!(format, DocFormat::Hwp | DocFormat::Hwpx | DocFormat::Markdown | DocFormat::Odt) {
            return Err(CmdError::new(ErrorCode::BadArgs));
        }
        // 폴더 만들기·목록 읽기는 잠금 밖에서. 경로는 정규화해 둔다(저장 자리·같은 파일 가리기가 정규화 경로를 쓴다).
        let dir = untitled::ensure_dir(&self.ctx.cfg)?;
        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
        let on_disk: Vec<u32> = untitled::list(&self.ctx.cfg).into_iter().map(|(_, _, n, _)| n).collect();
        let created_ms = self.ctx.now();

        let mut inner = self.lock();
        inner.reap();
        inner.closing.retain(|d| !d.lock().finished);
        // 열린 이름 없는 문서의 번호, 그리고 닫는 중이지만 아직 이름 없는 파일에 쓸 것이 남은 문서의 번호.
        let open: Vec<u32> = inner
            .docs
            .iter()
            .map(|e| &e.save)
            .chain(inner.closing.iter())
            .filter_map(|d| {
                let g = d.lock();
                let busy = !g.closing || g.dirty() || g.in_flight > 0;
                g.untitled.as_ref().filter(|_| busy).map(|u| u.number)
            })
            .collect();
        // 알려진 한계: 목록을 읽은 뒤·이 잠금 전에 닫는 중 문서가 첫 파일을 쓰고 끝나면 그 번호를 다시 줄 수 있다(파일은 덮어쓰지 않는다).
        let number = untitled::next_number(&open, &on_disk);
        let slot = untitled::UntitledSlot {
            path: dir.join(untitled::file_name(created_ms, number, format)),
            number,
            created_ms,
        };
        let save = SaveDoc::new(None);
        save.update(|g| {
            g.new_doc = true;
            g.untitled = Some(slot);
            g.born_blank = true;
            g.touched = false;
        });
        // 같은 잠금 안에서 등록한다(이 등록이 번호를 잡는다).
        Ok(self.start_with(&mut inner, untitled::display_name(number), save, Source::Blank(format)))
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
        self.edit_held(id, cmds, None)
    }

    /// `edit`과 같다. `caret`이 있으면 커서를 지키는 묶음이다(`EditArgs.caret`).
    pub fn edit_held(&self, id: &str, mut cmds: Vec<EditCmd>, caret: Option<CaretSpot>) -> Result<EditResult, ErrorCode> {
        for cmd in &mut cmds {
            match cmd {
                EditCmd::PasteFormat { brush, .. } => *brush = self.brush_for(id),
                EditCmd::PasteRich { clip, rich, .. } => *rich = self.rich_for(id, *clip),
                EditCmd::TablePaste { clip, cells, .. } | EditCmd::TablePasteNew { clip, cells, .. } => *cells = self.cells_for(id, *clip),
                _ => {}
            }
        }
        self.call(id, None, |reply| Job::Edit { cmds, caret, reply })
    }

    /// 뜬 서식을 문서 `id`에 입힐 꼴로. 뜬 적이 없으면 `None`.
    fn brush_for(&self, id: &str) -> Option<Brush> {
        let kept = self.brush.lock().unwrap_or_else(|e| e.into_inner());
        let (from, brush) = kept.as_ref()?;
        Some(if from == id { brush.clone() } else { brush.away() })
    }

    /// `start`(범위면 첫 글자, 커서면 앞 글자)의 글자 모양과 문단 모양을 떠 둔다(`doc_copy_format`). `EditCmd::PasteFormat`이 어느
    /// 문서에나 입힌다. 뜰 수 없으면 앞에 뜬 것이 그대로 남는다.
    pub fn copy_format(&self, id: &str, start: TextPos, end: TextPos) -> Result<(), ErrorCode> {
        let brush = self.call(id, None, |reply| Job::CopyFormat { start, end, reply })?;
        *self.brush.lock().unwrap_or_else(|e| e.into_inner()) = Some((id.to_string(), brush));
        Ok(())
    }

    /// 기억한 글 `clip`번을 문서 `id`에 붙일 꼴로. 그 뒤에 다른 글을 복사했으면 `None`.
    fn rich_for(&self, id: &str, clip: u32) -> Option<Rich> {
        let r = self.rich.lock().unwrap_or_else(|e| e.into_inner());
        let (from, rich) = r.kept.as_ref().filter(|_| r.last == clip)?;
        Some(if from == id { rich.clone() } else { rich.away() })
    }

    /// 수정 번호 `revision`의 문서에서 고른 글을 모양까지 기억한다(`doc_copy_rich`). 앞에 기억한 것은 버린다. 그 뒤 문서가 바뀌었거나
    /// 기억할 수 없는 글이면 `None`.
    pub fn copy_rich(&self, id: &str, revision: u64, from: TextPos, to: TextPos) -> Result<Option<RichCopy>, ErrorCode> {
        let kept = || self.rich.lock().unwrap_or_else(|e| e.into_inner());
        let clip = {
            let mut r = kept();
            r.last = r.last.wrapping_add(1);
            r.kept = None;
            r.last
        };
        let Some((rich, text, dropped)) = self.call(id, None, |reply| Job::CopyRich { revision, from, to, reply })? else {
            return Ok(None);
        };
        let mut r = kept();
        if r.last != clip {
            return Ok(None);
        }
        r.kept = Some((id.to_string(), rich));
        Ok(Some(RichCopy { clip, text, dropped }))
    }

    /// 기억한 칸들 `clip`번을 문서 `id`에 붙일 꼴로. 그 뒤에 다른 칸을 복사했으면 `None`.
    fn cells_for(&self, id: &str, clip: u32) -> Option<Cells> {
        let c = self.cells.lock().unwrap_or_else(|e| e.into_inner());
        let (from, cells) = c.kept.as_ref().filter(|_| c.last == clip)?;
        Some(if from == id { cells.clone() } else { cells.away() })
    }

    /// 수정 번호 `revision`의 문서에서 고른 칸들을 모양째 기억한다(`doc_copy_cells`). 앞에 기억한 것은 버린다. 그 뒤 문서가 바뀌었거나
    /// 기억할 수 없는 문서면 `None`.
    pub fn copy_cells(&self, id: &str, revision: u64, table: TableRef, range: CellRange) -> Result<Option<CellsCopy>, ErrorCode> {
        let kept = || self.cells.lock().unwrap_or_else(|e| e.into_inner());
        let clip = {
            let mut c = kept();
            c.last = c.last.wrapping_add(1);
            c.kept = None;
            c.last
        };
        let Some((cells, dropped)) = self.call(id, None, |reply| Job::CopyCells { revision, table, range, reply })? else {
            return Ok(None);
        };
        let mut c = kept();
        if c.last != clip {
            return Ok(None);
        }
        let ((rows, cols), objects) = (cells.size(), cells.objects());
        c.kept = Some((id.to_string(), cells));
        Ok(Some(CellsCopy { clip, rows, cols, objects, dropped }))
    }

    /// 되돌리기. 할 것이 없으면 `None`.
    pub fn undo(&self, id: &str) -> Result<Option<EditResult>, ErrorCode> {
        self.undo_held(id, None)
    }

    /// `undo`와 같다. `caret`은 지금 커서다(`UndoArgs.caret`).
    pub fn undo_held(&self, id: &str, caret: Option<CaretSpot>) -> Result<Option<EditResult>, ErrorCode> {
        self.call(id, None, |reply| Job::Undo { caret, reply })
    }

    /// 다시 하기. 할 것이 없으면 `None`.
    pub fn redo(&self, id: &str) -> Result<Option<EditResult>, ErrorCode> {
        self.redo_held(id, None)
    }

    /// `redo`와 같다. `caret`은 지금 커서다(`UndoArgs.caret`).
    pub fn redo_held(&self, id: &str, caret: Option<CaretSpot>) -> Result<Option<EditResult>, ErrorCode> {
        self.call(id, None, |reply| Job::Redo { caret, reply })
    }

    /// 조합 중 글을 문서에 임시로 넣는다(`""`이면 취소).
    pub fn compose(&self, id: &str, at: TextPos, text: String) -> Result<EditResult, ErrorCode> {
        self.compose_at(id, at, None, text)
    }

    /// `compose`와 같다. `after`는 `Caret.after`다.
    pub fn compose_at(&self, id: &str, at: TextPos, after: Option<u32>, text: String) -> Result<EditResult, ErrorCode> {
        self.call(id, None, |reply| Job::Compose { at, after, text, reply })
    }

    /// 쪽 좌표를 글 위치로. 없는 쪽이면 `PageOutOfRange`.
    pub fn hit(&self, id: &str, page: u32, x: f32, y: f32) -> Result<Option<Caret>, ErrorCode> {
        self.call(id, Some(page), |reply| Job::Hit { page, x, y, reply })
    }

    pub fn caret(&self, id: &str, pos: TextPos) -> Result<Option<CaretAt>, ErrorCode> {
        self.caret_beside(id, pos, None)
    }

    /// `caret`과 같다. `after`는 `Caret.after`다.
    pub fn caret_beside(&self, id: &str, pos: TextPos, after: Option<u32>) -> Result<Option<CaretAt>, ErrorCode> {
        self.call(id, None, |reply| Job::Caret { pos, after, reply })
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
        self.move_from(id, pos, None, motion, preferred_x)
    }

    /// `move_caret`과 같다. `after`는 지금 커서의 `Caret.after`다.
    pub fn move_from(
        &self,
        id: &str,
        pos: TextPos,
        after: Option<u32>,
        motion: Motion,
        preferred_x: Option<f32>,
    ) -> Result<Moved, ErrorCode> {
        self.call(id, None, |reply| Job::Move { pos, after, motion, preferred_x, extend: false, reply })
    }

    /// 선택을 넓히는 `move_from`(`DocEngine::extend_from`).
    pub fn extend_from(
        &self,
        id: &str,
        pos: TextPos,
        after: Option<u32>,
        motion: Motion,
        preferred_x: Option<f32>,
    ) -> Result<Moved, ErrorCode> {
        self.call(id, None, |reply| Job::Move { pos, after, motion, preferred_x, extend: true, reply })
    }

    /// 다음(`back`이면 앞) 채울 곳. `enter`면 `DocEngine::slot_to`, 아니면 `DocEngine::slot_from`과 같다.
    pub fn slot(&self, id: &str, from: Option<TextPos>, start: Option<TextPos>, back: bool, empty: bool, enter: bool) -> Result<Option<SlotAt>, ErrorCode> {
        self.call(id, None, |reply| Job::Slot { from, start, back, empty, enter, reply })
    }

    pub fn text(&self, id: &str, from: TextPos, to: TextPos) -> Result<String, ErrorCode> {
        self.call(id, None, |reply| Job::Text { from, to, reply })
    }

    // ---- M3b 찾기 ----

    /// 찾기. 조합 칸을 비우고, 고칠 수 있는 문서면 병합 기준을 먼저 만든다(못 만들면 보기만으로 바뀐다).
    pub fn find(&self, id: &str, query: String) -> Result<FindResult, ErrorCode> {
        self.find_with(id, query, FindOptions::default(), 0)
    }

    /// 찾는 법을 준 찾기. 앞의 `skip`곳은 세기만 하고 그 뒤의 것을 준다.
    pub fn find_with(&self, id: &str, query: String, options: FindOptions, skip: u32) -> Result<FindResult, ErrorCode> {
        self.call(id, None, |reply| Job::Find { query, options, skip, reply })
    }

    /// 공문 표기 검사(K1). 찾기처럼 조합 칸을 비우고 병합 기준을 먼저 만든다.
    pub fn check(&self, id: &str) -> Result<CheckResult, ErrorCode> {
        self.call(id, None, Job::Check)
    }

    /// 받은 문서의 기한(`/공문`, 읽기만).
    pub fn dues(&self, id: &str) -> Result<DocDues, ErrorCode> {
        self.call(id, None, Job::Dues)
    }

    /// 마크다운 원문 보기(`/원문`): 지금 저장하면 적힐 글. 마크다운이 아니면 `BadArgs`.
    pub fn source(&self, id: &str) -> Result<DocSource, ErrorCode> {
        self.call(id, None, Job::Source)
    }

    /// 받은 문서의 메모(읽기만).
    pub fn memos(&self, id: &str) -> Result<DocMemos, ErrorCode> {
        self.call(id, None, Job::Memos)
    }

    /// 문서의 책갈피(읽기만). 지울 수 있는지 보느라 병합 기준을 먼저 만든다.
    pub fn bookmarks(&self, id: &str) -> Result<DocBookmarks, ErrorCode> {
        self.call(id, None, Job::Bookmarks)
    }

    /// 쪽 `page`의 그 점에 그려진 링크. 없으면 None. 여는 일은 하지 않는다.
    pub fn link_at(&self, id: &str, page: u32, x: f32, y: f32) -> Result<Option<LinkAt>, ErrorCode> {
        self.call(id, None, |reply| Job::LinkAt { page, x, y, reply })
    }

    /// 찾은 곳 네모. 맞지 않는 범위는 빈 열.
    pub fn find_rects(&self, id: &str, ranges: Vec<FindRange>) -> Result<FindRects, ErrorCode> {
        self.find_rects_on(id, ranges, None)
    }

    /// `find_rects`와 같다. `pages`는 보고 있는 쪽이다(`FindRectsArgs.pages`).
    pub fn find_rects_on(&self, id: &str, ranges: Vec<FindRange>, pages: Option<(u32, u32)>) -> Result<FindRects, ErrorCode> {
        self.call(id, None, |reply| Job::FindRects { ranges, pages, reply })
    }

    // ---- M3d 지금 값 ----

    /// 범위 `start..end`의 글자·문단 값(`doc_format`). 보기 전용 문서도 답한다(`locked`가 참).
    pub fn format_state(&self, id: &str, start: TextPos, end: TextPos) -> Result<FormatState, ErrorCode> {
        self.call(id, None, |reply| Job::FormatState { start, end, reply })
    }

    /// `page`쪽이 든 구역의 쪽 번호(`doc_page_number`). 보기 전용 문서도 답한다(`locked`가 참).
    pub fn page_number(&self, id: &str, page: u32) -> Result<PageNumberState, ErrorCode> {
        self.call(id, None, |reply| Job::PageNumber { page, reply })
    }

    /// `page`쪽의 머리말·꼬리말과 들어갈 자리(`doc_zone`). 보기 전용 문서도 답한다(`locked`가 참). 없는 쪽이면 `PageOutOfRange`.
    pub fn zone_info(&self, id: &str, page: u32, which: MarginKind, at: Option<(f32, f32)>) -> Result<ZoneInfo, ErrorCode> {
        self.call(id, None, |reply| Job::Zone { page, which, at, reply })
    }

    /// `page`쪽이 든 구역의 지금 용지와 여백(`doc_page_setup`). 보기 전용 문서도 답한다(`locked`가 참).
    pub fn page_setup(&self, id: &str, page: u32) -> Result<PageSetup, ErrorCode> {
        self.call(id, None, |reply| Job::PageSetup { page, reply })
    }

    /// 문서의 스타일·글꼴 후보·쓰인 색·번호·글머리표 유무(`doc_catalog`).
    pub fn catalog(&self, id: &str) -> Result<DocCatalog, ErrorCode> {
        self.call(id, None, Job::Catalog)
    }

    // ---- M3c 그림 ----

    /// 그림 바이트를 그 문서의 그림 표에 올린다. 보기 전용이면 `NotEditable`, 형식·크기가 맞지 않으면
    /// `PictureFormat`·`PictureTooLarge`. 문서는 바뀌지 않는다.
    pub fn put_picture_bytes(&self, id: &str, bytes: Vec<u8>) -> Result<PicInfo, ErrorCode> {
        self.call(id, None, |reply| Job::PutPicture { bytes, reply })
    }

    /// 쪽 그림 목록. 고칠 수 있는 문서면 병합 기준을 먼저 만든다(못 만들면 보기만으로 바뀌고 모두 잠김).
    pub fn pictures(&self, id: &str, pages: Vec<u32>) -> Result<PagePictures, ErrorCode> {
        self.call(id, None, |reply| Job::Pictures { pages, reply })
    }

    /// 쪽 표 목록(M3e). 그림 목록과 같은 꼴이다.
    pub fn tables(&self, id: &str, pages: Vec<u32>) -> Result<DocTables, ErrorCode> {
        self.call(id, None, |reply| Job::Tables { pages, reply })
    }

    // ---- M2 저장(T9) ----

    /// 대기분을 지금 저장하고(조합 칸은 비운다) 끝날 때까지 기다린다. 저장할 곳이 맞지 않거나 실패했으면
    /// 그 상태(`NeedsLocation`·`Problem`)를 돌려준다. 고친 것이 없으면 할 일 없이 `Saved`.
    pub fn save_now(&self, id: &str) -> Result<SaveState, ErrorCode> {
        let h = self.handle(id, None)?;
        h.save.wait_until(CLOSE_WAIT, |g| g.in_flight == 0);
        let (tx, rx) = sync_channel(1);
        let ticket = h.save.ticket();
        h.send(Job::ExportForSave { ticket, dest: Dest::InPlace, force: true, reply: Some(tx) })?;
        if let Ok(Err(SaveFail::Gone)) | Err(_) = rx.recv() {
            return Err(gone_code(&h.shared));
        }
        h.save.wait_until(CLOSE_WAIT, |g| g.in_flight == 0);
        Ok(h.save.state().0)
    }

    /// 지금 저장(`doc_flush`, Ctrl+S·탭 닫기 전). 저장 안 된 고침이 있으면 조용한 시간을 기다리지 않고 바로 저장하게 하고,
    /// 저장 상태가 `Saved`·`NeedsLocation`·`Problem`으로 가라앉거나 `timeout`이 지날 때까지 기다린 뒤 요약을 준다.
    /// - 고친 것이 없거나 이미 `NeedsLocation`·`Problem`이면(다음 편집 전에는 다시 해 보지 않는다) 바로 답한다.
    /// - 여는 중·열지 못한·보기 전용 문서는 지금 요약을 바로 준다. 없는 문서는 `UnknownDoc`.
    /// - 조합 중(임시 글이 문서 안에 있음)이면 저장하지 못하므로 기다리지 않고 지금 상태(`Pending`)를 준다.
    ///   조합 칸은 비우지 않는다(화면이 조합을 먼저 확정하고 부른다).
    ///
    /// 문서 관리 잠금은 요약을 만들 때만 짧게 쥔다(기다리는 동안에는 저장 상태 잠금의 조건 변수만 쓴다).
    pub fn flush(&self, id: &str, timeout: Duration) -> Result<DocSummary, ErrorCode> {
        let deadline = Instant::now() + timeout;
        let h = match self.handle(id, None) {
            Ok(h) => h,
            Err(ErrorCode::UnknownDoc) => return Err(ErrorCode::UnknownDoc),
            // 여는 중·실패·스레드 없음: 할 일이 없다.
            Err(_) => return self.status(id),
        };
        let left = || deadline.saturating_duration_since(Instant::now());
        // 한 바퀴에 저장 하나. 저장이 끝난 사이 더 고친 것이 있으면 한 번 더 한다(한도 안에서).
        loop {
            let (state, in_flight, composing, need, revision) = {
                let g = h.save.lock();
                (g.state, g.in_flight, g.composing, g.editable && g.dirty() && g.blocked_at.is_none(), g.revision)
            };
            let settled = !matches!(state, SaveState::Pending | SaveState::Saving);
            if (settled && in_flight == 0) || left().is_zero() {
                break;
            }
            if in_flight > 0 {
                // 진행 중인 저장(일정 스레드가 청했거나 앞서 보낸 것)이 끝나기를 기다린다.
                if !h.save.wait_until(left(), |g| g.in_flight == 0) {
                    break;
                }
                continue;
            }
            if composing || !need {
                // 조합 중이거나(저장할 수 없다) 보기 전용·이미 막힘: 지금 상태 그대로.
                break;
            }
            let (tx, rx) = sync_channel(1);
            let ticket = h.save.ticket();
            h.send(Job::ExportForSave { ticket, dest: Dest::InPlace, force: false, reply: Some(tx) })?;
            match rx.recv_timeout(left()) {
                Ok(Err(SaveFail::Gone)) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return match gone_code(&h.shared) {
                        ErrorCode::UnknownDoc => Err(ErrorCode::UnknownDoc),
                        _ => self.status(id),
                    };
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                Ok(_) => {}
            }
            let still_pending = {
                let g = h.save.lock();
                g.in_flight == 0 && g.state == SaveState::Pending && g.revision == revision
            };
            if still_pending {
                // 작업 스레드가 내보내지 않고 답했다(그사이 조합이 시작됨 등). 같은 일을 되풀이하지 않는다.
                break;
            }
        }
        self.status(id)
    }

    /// 앱을 끝내기 전 확인용: 준비된 문서 가운데 저장 상태가 `NeedsLocation`·`Problem`인 것(연 순서).
    /// 고치는 중·저장 중인 문서는 넣지 않는다(끝내기가 먼저 `flush_all`로 저장한다).
    pub fn at_risk(&self) -> Vec<DocSummary> {
        self.lock()
            .docs
            .iter()
            .map(|e| e.summary(false))
            .filter(|s| {
                matches!(
                    s.status,
                    DocStatus::Ready {
                        save: SaveState::NeedsLocation { .. } | SaveState::Problem { .. },
                        ..
                    }
                )
            })
            .collect()
    }

    /// 저장 상태가 `Pending`·`Saving`이 아니게 될 때까지(또는 `timeout`까지) 기다리고 그때의 상태를 준다.
    /// 부르면 저장 일정 스레드를 한 번 깨운다(시험이 시계를 돌린 뒤 바로 보게).
    pub fn wait_saved(&self, id: &str, timeout: Duration) -> Result<SaveState, ErrorCode> {
        let h = self.handle(id, None)?;
        self.ctx.kick();
        h.save.wait_until(timeout, |g| !matches!(g.state, SaveState::Pending | SaveState::Saving));
        Ok(h.save.state().0)
    }

    /// 다른 곳에 저장. 같은 저장 길(병합·검증·지문·보관)로 `path`에 쓰고, 성공하면 문서의 저장 자리·이름이
    /// 그곳으로 바뀐다. 확장자가 형식과 다르면 붙인다. `path`가 이미 있으면(대화 상자가 덮어쓰기를 물었다)
    /// 지금 그 파일의 지문을 기대값으로 삼는다. 확장자를 붙인 이름은 대화 상자가 묻지 않은 이름이므로, 그 자리에
    /// 무엇이든 있으면(이 문서 자신의 파일이어도) 쓰지 않고 `NameTaken`. 실패하면 문서의 자리·상태는 그대로고
    /// `WriteFailed`(고칠 수 없는 문서는 `NotEditable`).
    pub fn save_as(&self, id: &str, path: &Path) -> Result<DocSummary, ErrorCode> {
        self.save_as_told(id, path).map(|s| s.summary)
    }

    /// [`Self::save_as`]와 같고, 새 폴더에 함께 두지 못한 그림의 수도 준다.
    pub fn save_as_told(&self, id: &str, path: &Path) -> Result<SavedAs, ErrorCode> {
        let h = self.handle(id, None)?;
        let NewFile { target, expect, asked } = new_file(h.format, path)?;
        h.save.wait_until(CLOSE_WAIT, |g| g.in_flight == 0);
        let (tx, rx) = sync_channel(1);
        let ticket = h.save.ticket();
        let dest = Dest::SaveAs { target: target.clone(), expect };
        h.send(Job::ExportForSave { ticket, dest, force: true, reply: Some(tx) })?;
        match rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(SaveFail::NotEditable)) => return Err(ErrorCode::NotEditable),
            // 붙인 이름이 확인한 뒤에 생겼다: 처음부터 있었을 때와 같은 답.
            Ok(Err(SaveFail::Reason(crate::protocol::SaveReason::ChangedOnDisk))) if !asked => return Err(ErrorCode::NameTaken),
            Ok(Err(SaveFail::Reason(r))) => {
                eprintln!("빛글: 문서 {id}: 다른 곳에 저장 실패: {r:?}");
                return Err(ErrorCode::WriteFailed);
            }
            Ok(Err(SaveFail::Gone)) | Err(_) => return Err(gone_code(&h.shared)),
        }
        let name = target.file_name().map(|n| n.to_string_lossy().into_owned());
        let pictures_left = h.save.lock().pictures_left;
        // 이제 고치는 것은 새 파일이다.
        crate::recent::note(&self.ctx.cfg.data_dir, &target, self.ctx.now());
        let mut inner = self.lock();
        let entry = inner.docs.iter_mut().find(|e| e.id == id).ok_or(ErrorCode::UnknownDoc)?;
        if let Some(name) = name {
            if Arc::ptr_eq(&entry.save, &h.save) {
                entry.name = name;
            }
        }
        Ok(SavedAs { summary: entry.summary(false), pictures_left })
    }

    /// 사본 저장: 지금 문서(저장하지 않은 고침 포함)를 저장 길과 같은 병합·검증으로 `path`에 쓴다. 문서의 저장
    /// 자리·이름·저장 상태·받은 원본 보관은 그대로다. 확장자·`NameTaken` 규칙은 [`Self::save_as`]와 같고, 이 문서나
    /// 열어 둔 다른 문서의 파일로는 쓰지 않는다(`NameTaken`). 사본의 경로는 안에 두고 번호(`open_copy`)를 준다.
    pub fn save_copy(&self, id: &str, path: &Path) -> Result<SavedCopy, ErrorCode> {
        let h = self.handle(id, None)?;
        let NewFile { target, expect, .. } = self.copy_place(h.format, path)?;
        let body = self.call(id, None, Job::ExportCopy)?;
        // 병합·검증의 거절은 쓰기 실패가 아니다(디스크·권한 탓으로 말하지 않는다).
        let (bytes, beside) = body.bytes(&target, h.save.folder()).map_err(|r| {
            eprintln!("빛글: 문서 {id}: 사본 만들기 실패: {r:?}");
            copy_refused(r)
        })?;
        #[cfg(any(test, feature = "testkit"))]
        if h.save.lock().force_verify_failure {
            return Err(ErrorCode::SaveRefused);
        }
        self.write_copy(&h.save, target, expect.as_ref(), &bytes, beside)
    }

    /// 사본을 쓸 자리. 열어 둔 문서의 파일이면 `NameTaken`.
    fn copy_place(&self, format: DocFormat, path: &Path) -> Result<NewFile, ErrorCode> {
        let place = new_file(format, path)?;
        let target = &place.target;
        let identity = fsio::current_identity(target);
        let in_use = |d: &Arc<SaveDoc>| {
            let g = d.lock();
            g.untitled.as_ref().is_some_and(|u| u.path == *target)
                || g.location.as_ref().is_some_and(|l| l.canonical == *target || Some(l.identity) == identity)
        };
        let inner = self.lock();
        if inner.docs.iter().map(|e| &e.save).chain(inner.closing.iter()).any(in_use) {
            return Err(ErrorCode::NameTaken);
        }
        drop(inner);
        Ok(place)
    }

    /// 문서 `doc`의 글을 담은 `bytes`를 새 파일로 쓰고 번호를 준다. 쓰지 못하면 그 옆에 둔 그림(`beside`)을 거둔다.
    fn write_copy(&self, doc: &SaveDoc, target: PathBuf, expect: Option<&fsio::DiskStamp>, bytes: &[u8], beside: md_pics::Beside) -> Result<SavedCopy, ErrorCode> {
        self.ctx.follow_file(doc, || sha256(bytes), || {});
        if let Err(e) = save::write_copy(&target, expect, bytes) {
            beside.failed(&target, bytes);
            return Err(e);
        }
        let pictures_left = beside.keep();
        let name = fsio::display_name(&target, &target);
        let mut copies = self.copies.lock().unwrap_or_else(|e| e.into_inner());
        copies.push(target);
        Ok(SavedCopy { copy: copies.len() as u32, name, pictures_left })
    }

    /// 방금 만든 사본을 연다. 모르는 번호이거나 파일이 없어졌으면 `NotFound`.
    pub fn open_copy(&self, copy: u32) -> Result<DocSummary, ErrorCode> {
        let path = {
            let copies = self.copies.lock().unwrap_or_else(|e| e.into_inner());
            (copy as usize).checked_sub(1).and_then(|i| copies.get(i).cloned())
        };
        let path = path.filter(|p| fsio::is_plain_file(p)).ok_or(ErrorCode::NotFound)?;
        Ok(self.open_path(&path))
    }

    /// Tauri의 "다른 곳에 저장" 대화 상자에 줄 것: 지금 이름과(임시 폴더가 아니면) 지금 폴더.
    pub fn save_as_hint(&self, id: &str) -> Result<(String, Option<PathBuf>), ErrorCode> {
        let (name, save) = {
            let inner = self.lock();
            let e = inner.find(id)?;
            (e.name.clone(), e.save.clone())
        };
        // 이름 없는 문서(M3f): 대화 상자가 이름 없는 폴더를 가리키지 않게 폴더를 주지 않고, 이름은 `새 문서 N.{확장자}`.
        let slot_ext = save.lock().untitled.as_ref().map(|u| {
            u.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "hwpx".to_string())
        });
        if let Some(ext) = slot_ext {
            return Ok((format!("{name}.{ext}"), None));
        }
        let dir = save.location().and_then(|loc| {
            match fsio::check_place(&loc.canonical, &self.ctx.cfg.temp_roots) {
                fsio::WritePlace::TempFolder | fsio::WritePlace::Missing => None,
                _ => loc.canonical.parent().map(Path::to_path_buf),
            }
        });
        Ok((name, dir))
    }

    /// 다른 프로그램이 이 문서의 파일 내용을 바꿨는가. 우리가 저장한 것은 지문을 갱신하므로 걸리지 않는다. 시각만 바뀐 것은
    /// `Same`이다. 저장이 돌아 견줄 수 없으면 `Busy`, 파일을 읽지 못했으면 `Unread`다(보지 못한 것을 같다고 하지 않는다).
    /// 여는 중이면 `NotReady`.
    pub fn outside_change(&self, id: &str) -> Result<OutsideReport, ErrorCode> {
        let h = self.handle(id, None)?;
        let (location, expect) = {
            let g = h.save.lock();
            if g.untitled.is_some() {
                return Ok(OutsideReport::Same);
            }
            if g.in_flight > 0 {
                return Ok(OutsideReport::Busy);
            }
            (g.location.clone(), g.expect.clone())
        };
        let Some(location) = location else { return Ok(OutsideReport::Same) };
        // 파일은 잠금 밖에서 읽는다. 읽는 사이 우리가 저장했으면 견줄 지문이 달라져 본 것이 아니다.
        let now = self.stamp_outside(&location.canonical);
        let g = h.save.lock();
        if g.in_flight > 0 || g.expect != expect {
            return Ok(OutsideReport::Busy);
        }
        let now = match now {
            Ok(now) => now,
            Err(code) => return Ok(OutsideReport::Unread { error: CmdError::new(code) }),
        };
        // 지문이 없으면(여는 순간 파일이 사라졌다) 지금 있는 것은 우리가 읽은 파일이 아니다.
        if expect.is_some_and(|e| e.sha256 == now.sha256) {
            return Ok(OutsideReport::Same);
        }
        let mark = u32::from_le_bytes([now.sha256[0], now.sha256[1], now.sha256[2], now.sha256[3]]);
        Ok(if g.dirty() || g.composing { OutsideReport::Edited { mark } } else { OutsideReport::Changed { mark } })
    }

    /// 파일의 지문을 다른 스레드에서 읽고 한도(`reload_wait`)만큼만 기다린다. 넘으면 `ReadFailed`다. 한도를 넘긴 읽기가 아직
    /// 붙들려 있으면(답이 없는 드라이브) 스레드를 더 띄우지 않고 곧바로 그렇게 답한다.
    fn stamp_outside(&self, path: &Path) -> Result<fsio::DiskStamp, ErrorCode> {
        let wait = *self.reload_wait.lock().unwrap_or_else(|e| e.into_inner());
        let reading = {
            let mut all = self.outside_reads.lock().unwrap_or_else(|e| e.into_inner());
            all.retain(|r| r.strong_count() > 0);
            if all.iter().filter_map(Weak::upgrade).any(|r| r.0 == path && r.1.elapsed() >= wait) {
                return Err(ErrorCode::ReadFailed);
            }
            let reading = Arc::new((path.to_path_buf(), Instant::now()));
            all.push(Arc::downgrade(&reading));
            reading
        };
        let (tx, rx) = sync_channel(1);
        #[cfg(any(test, feature = "testkit"))]
        let delay = self.reload_delay.lock().unwrap_or_else(|e| e.into_inner()).take();
        std::thread::Builder::new()
            .name("outside-read".into())
            .spawn(move || {
                #[cfg(any(test, feature = "testkit"))]
                if let Some(delay) = delay {
                    std::thread::sleep(delay);
                }
                let _ = tx.send(fsio::stamp(&reading.0));
            })
            .map_err(|_| ErrorCode::ReadFailed)?;
        rx.recv_timeout(wait).unwrap_or(Err(ErrorCode::ReadFailed))
    }

    /// 바깥에서 바뀐 파일을 다시 읽어 같은 `docId`로 연다(돌려주는 요약은 보통 여는 중). 파일은 쓰지 않는다. 저장하지
    /// 않은 고침이 있으면 `RestoreBlocked`(아무것도 바꾸지 않는다), 파일이 없어졌으면 그 열기 오류. 새 파일을 확인하는
    /// 동안 이 문서의 편집·되돌리기는 `NotReady`다(그리기는 된다). 확인이 [`RELOAD_WAIT`] 안에 끝나지 않으면
    /// `ReadFailed`. 어느 길로 돌아가든 멈춤은 풀린다.
    pub fn reload(&self, id: &str) -> Result<DocSummary, ErrorCode> {
        let h = self.handle(id, None)?;
        if !matches!(h.shared.phase(), Phase::Ready { .. }) {
            return Err(ErrorCode::NotReady);
        }
        let (location, untitled, dirty, saved) = {
            let g = h.save.lock();
            (g.location.clone(), g.untitled.is_some(), g.dirty() || g.composing, g.saved_revision)
        };
        let Some(location) = location.filter(|_| !untitled) else { return Err(ErrorCode::BadArgs) };
        if dirty {
            return Err(ErrorCode::RestoreBlocked);
        }
        // 견줌과 멈춤은 작업 스레드의 한 일이다: 그 사이 편집이 끼지 않고, 확인하는 동안 수정 번호가 오를 수 없다.
        let paused = Paused::begin(&h, saved)?;
        // 새 파일이 열리는지 먼저 본다. 열리지 않으면 지금 문서를 그대로 두고 그 까닭을 돌려준다.
        // 확인한 바이트를 그대로 연다(다시 읽으면 그 틈에 또 바뀔 수 있다).
        let read = self.check_new_file(&location.canonical)?;
        let (was, now) = (self.ctx.rec_key(id, &h.save), self.ctx.archive_info(sha256(&read.bytes)).0.id);
        #[cfg(any(test, feature = "testkit"))]
        if let Some(hook) = self.reload_gap_hook.lock().unwrap_or_else(|e| e.into_inner()).take() {
            hook(self);
        }
        let (old, new_shared, new_save) = self.swap_for_reopen(id, &h.save, &Location {
            canonical: read.canonical.clone(),
            identity: read.identity,
        })?;
        drop(paused);
        old.wait_until(CLOSE_WAIT, |g| g.finished);
        let summary = self.start_reopened(id, &new_shared, &new_save, Source::Read(read))?;
        self.preview.drop_doc(id);
        // 같은 문서를 이어서 보는 것이니 녹음도 따라온다. 번호를 함께 쓰는 다른 문서(같은 파일을 베낀 것)가 열려 있으면 누구의 녹음인지
        // 모르므로 옮기지 않는다.
        if let Some(was) = was.filter(|was| *was != now) {
            let docs: Vec<_> = self.lock().docs.iter().map(|e| (e.id.clone(), e.save.clone())).collect();
            let shared = docs.iter().any(|(other, save)| other != id && self.ctx.rec_key(other, save).as_ref() == Some(&was));
            self.ctx.follow(&new_save, || vec![(Side::Rec, now.clone())], || {
                if !shared {
                    crate::rec::store::relink(&self.ctx.cfg.data_dir, &was, &now);
                }
            });
        }
        Ok(summary)
    }

    /// 새 파일을 읽고 열어 본다. 다른 스레드에서 하고 한도만큼만 기다린다(답이 없는 드라이브가 문서를 붙들지 않게).
    fn check_new_file(&self, path: &Path) -> Result<fsio::FileRead, ErrorCode> {
        let (tx, rx) = sync_channel(1);
        let (gate, path) = (self.gate.clone(), path.to_path_buf());
        #[cfg(any(test, feature = "testkit"))]
        let delay = self.reload_delay.lock().unwrap_or_else(|e| e.into_inner()).take();
        std::thread::Builder::new()
            .name("reload-read".into())
            .spawn(move || {
                #[cfg(any(test, feature = "testkit"))]
                if let Some(delay) = delay {
                    std::thread::sleep(delay);
                }
                let read = fsio::read_document(&path)
                    .and_then(|read| worker::try_open(&gate, &read.canonical, &read.bytes).map(|()| read));
                let _ = tx.send(read);
            })
            .map_err(|_| ErrorCode::EngineGone)?;
        let wait = *self.reload_wait.lock().unwrap_or_else(|e| e.into_inner());
        rx.recv_timeout(wait).map_err(|e| match e {
            RecvTimeoutError::Timeout => ErrorCode::ReadFailed,
            RecvTimeoutError::Disconnected => ErrorCode::EnginePanic,
        })?
    }

    /// 시험용: 다음 불러오기(나 바깥 변경 확인)의 파일 읽기를 `delay`만큼 늦추고 기다리는 한도를 `wait`로 바꾼다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn slow_reload_for_test(&self, delay: Duration, wait: Duration) {
        *self.reload_delay.lock().unwrap_or_else(|e| e.into_inner()) = Some(delay);
        *self.reload_wait.lock().unwrap_or_else(|e| e.into_inner()) = wait;
    }

    /// 옛 작업 스레드를 저장 없이 끝내고, 같은 번호의 자리를 여는 중으로 둔다(그동안 명령은 NotReady).
    /// 옛 저장 상태(끝나기를 기다릴 것)와 새 자리를 준다.
    #[allow(clippy::type_complexity)]
    fn swap_for_reopen(
        &self,
        id: &str,
        was: &Arc<SaveDoc>,
        location: &Location,
    ) -> Result<(Arc<SaveDoc>, Arc<DocShared>, Arc<SaveDoc>), ErrorCode> {
        let mut inner = self.lock();
        let pos = inner.docs.iter().position(|e| e.id == id).ok_or(ErrorCode::UnknownDoc)?;
        if !Arc::ptr_eq(&inner.docs[pos].save, was) {
            return Err(ErrorCode::NotReady);
        }
        let new_shared = Arc::new(DocShared::new(Phase::Opening(OpenStage::Queued)));
        let new_save = SaveDoc::new(Some(location.clone()));
        let ai_off = was.lock().ai_off;
        new_save.update(|g| g.ai_off = ai_off);
        let entry = &mut inner.docs[pos];
        let old = Entry {
            id: entry.id.clone(),
            name: entry.name.clone(),
            started: entry.started,
            shared: std::mem::replace(&mut entry.shared, new_shared.clone()),
            save: std::mem::replace(&mut entry.save, new_save.clone()),
            jobs: entry.jobs.take(),
            thread: entry.thread.take(),
        };
        entry.started = Instant::now();
        let old_save = old.save.clone();
        self.retire(&mut inner, old, false);
        Ok((old_save, new_shared, new_save))
    }

    /// `swap_for_reopen`으로 비운 자리에 파일을 읽는 새 작업 스레드를 띄운다. 그사이 닫혔으면 `UnknownDoc`.
    fn start_reopened(
        &self,
        id: &str,
        new_shared: &Arc<DocShared>,
        new_save: &Arc<SaveDoc>,
        source: Source,
    ) -> Result<DocSummary, ErrorCode> {
        let mut inner = self.lock();
        let Some(pos) = inner.docs.iter().position(|e| Arc::ptr_eq(&e.save, new_save)) else {
            return Err(ErrorCode::UnknownDoc);
        };
        let name = inner.docs[pos].name.clone();
        let (jobs, thread) = self.spawn_worker(&mut inner, id, &name, new_shared, new_save, source);
        let entry = &mut inner.docs[pos];
        entry.jobs = jobs;
        entry.thread = thread;
        Ok(entry.summary(false))
    }

    /// 받은 원본으로 되돌린다: 지난 모습 0번으로 돌아가기(`history_restore`)와 같은 길이고, 지금 파일을
    /// 보관함에 `before-revert-<ms>`로도 남기며 기록 줄의 출처는 `Revert`다. 돌려주는 요약은 보통 여는 중.
    /// 새 문서이거나 원본이 보관돼 있지 않으면 `NoOriginal`(아무것도 바꾸지 않는다). 그 밖의 거절(`NotEditable`·
    /// `RestoreBlocked`)과 쓰기 실패(`WriteFailed`, 지금 파일을 다시 연다)는 돌아가기와 같다.
    pub fn revert_original(&self, id: &str) -> Result<DocSummary, ErrorCode> {
        self.restore_inner(id, 0, HistorySource::Revert).map(|r| r.summary)
    }

    /// 지난 모습 `version`으로 돌아간다(M3g): 대기분을 먼저 저장하고, 지금 파일이 기록 맨 위와 다르면 먼저
    /// 남긴 뒤(`before`), 옛 작업 스레드를 저장 없이 끝내고 그 모습 바이트를 원자적으로 쓰고(바이트 그대로),
    /// 기록에 출처 `Restore` 줄을 하나 더하고 같은 `docId`로 다시 연다(돌려주는 요약은 보통 여는 중).
    ///
    /// 거절(아무것도 바꾸지 않는다): 새 문서·없는 모습 `BadArgs`, 보기 전용 `NotEditable`, 저장 상태가 자리 필요·문제이거나
    /// 저장하지 못한 고침이 남았거나 파일이 바깥에서 바뀌었거나 없거나 읽기 전용 `RestoreBlocked`, 모습을 읽을 수 없음
    /// `HistoryUnreadable`. 쓰기에 실패하면 파일은 그대로이고 지금 파일로 다시 열고 `WriteFailed`.
    /// 파일 쓰기가 성공했으면 기록 줄을 못 남겨도 성공이다(`history_failed`만 선다).
    pub fn history_restore(&self, id: &str, version: u32) -> Result<HistoryRestored, ErrorCode> {
        self.restore_inner(id, version, HistorySource::Restore)
    }

    /// 돌아가기·되돌리기의 몸통. `source`가 `Revert`면 받은 원본 되돌리기(`version`은 0).
    ///
    /// 잠금 차례: 세션 잠금(1~4)은 값을 복사하거나 항목을 바꿔 끼울 때만 짧게 쥔다. 기록 폴더(`doc_guard`)는
    /// 읽기·덧붙이기 동안만 쥐고 놓는다 — 옛 작업 스레드가 끝나기(`finished`, 그 스레드의 남은 저장과
    /// `keep_version` 포함)를 기다리는 동안에는 아무 잠금도 쥐지 않는다. 파일은 잠금 밖에서 다룬다.
    ///
    /// 저장 뒤 틈: 옛 스레드를 물리기 전에 `Job::Seal`을 보낸다. 작업 스레드는 일을 하나씩 차례로 하므로 봉함보다
    /// 먼저 온 편집은 견주기 전에 이미 했고(수정 번호가 저장한 것과 달라 `RestoreBlocked`), 뒤에 온 편집은 봉한
    /// 스레드가 `NotReady`로 거절한다. 견줌과 봉함이 한 일이라 그 사이 틈이 없고, 말없이 버려지는 편집이 없다.
    fn restore_inner(&self, id: &str, version: u32, source: HistorySource) -> Result<HistoryRestored, ErrorCode> {
        let revert = source == HistorySource::Revert;
        let h = self.handle(id, None)?;
        // 새 문서(M3f)는 받은 원본도 기록도 없다.
        if h.save.lock().new_doc {
            return Err(if revert { ErrorCode::NoOriginal } else { ErrorCode::BadArgs });
        }
        if !matches!(h.shared.phase(), Phase::Ready { editable, .. } if editable.editable) {
            return Err(ErrorCode::NotEditable);
        }
        // 대기분을 먼저 저장한다(진행 중인 자동 저장도 끝나기를 기다린다). 그 고침은 기록 줄이 되어 `before`가 된다.
        let state = self.save_now(id)?;
        let (kept, info, location, expect, dirty, saved) = {
            let g = h.save.lock();
            (g.original_kept, g.archive.clone(), g.location.clone(), g.expect.clone(), g.dirty(), g.saved_revision)
        };
        if revert && !(kept && info.is_some() && location.is_some()) {
            return Err(ErrorCode::NoOriginal);
        }
        if matches!(state, SaveState::NeedsLocation { .. } | SaveState::Problem { .. }) || dirty {
            return Err(ErrorCode::RestoreBlocked);
        }
        let Some(info) = info else { return Err(ErrorCode::BadArgs) };
        if version == 0 && !kept {
            return Err(ErrorCode::BadArgs);
        }
        let (Some(location), Some(expect)) = (location, expect) else {
            return Err(ErrorCode::RestoreBlocked);
        };

        // 그 모습의 바이트(해시를 확인한 것). 잠금 1~4 밖, 문서 번호 잠금 아래.
        let (bytes, line_at) = {
            let _g = crate::history::doc_guard(&info.id);
            let bytes = self.ctx.history.read(&info.id, version);
            let at = match (&bytes, version) {
                (Ok(_), 1..) => self.ctx.history.versions(&info.id).iter().find(|l| l.n == version).and_then(|l| {
                    match &l.kind {
                        crate::history::store::LineKind::Version { at_ms, .. } => Some(*at_ms),
                        _ => None,
                    }
                }),
                _ => None,
            };
            (bytes, at)
        };
        let bytes = match bytes {
            // 받은 원본(0번)은 줄이 아니라 보관 파일이다: 열 때 잰 원본 해시와 같아야 쓴다.
            Ok(b) if version == 0 && sha256(&b) != info.orig_sha => Err(ErrorCode::HistoryUnreadable),
            other => other,
        };
        let bytes = match bytes {
            Ok(b) => b,
            Err(_) if revert => return Err(ErrorCode::NoOriginal),
            Err(code) => return Err(code),
        };
        let target_at_ms = match version {
            0 => self.original_meta(&info.id).map_or(0, |(at, _)| at),
            _ => line_at.unwrap_or(0),
        };

        // 지금 파일: 자리(없음·읽기 전용이면 거절)와 지문(마지막에 읽거나 쓴 것과 같아야 한다).
        let target = location.canonical.clone();
        // 임시 폴더 자리는 막지 않는다: 그런 문서는 고치면 저장 상태가 이미 자리 필요(위에서 거절)이고,
        // 고치지 않은 채 거기서 저장한 것(다른 곳에 저장)은 그 자리에 쓸 수 있다.
        if matches!(
            fsio::check_place(&target, &self.ctx.cfg.temp_roots),
            fsio::WritePlace::ReadOnly | fsio::WritePlace::Missing
        ) {
            return Err(ErrorCode::RestoreBlocked);
        }
        let current = fsio::read_plain(&target).map_err(|_| ErrorCode::RestoreBlocked)?;
        let stamp = fsio::stamp_bytes(&target, &current).map_err(|_| ErrorCode::RestoreBlocked)?;
        if !stamp.same_content(&expect) {
            return Err(ErrorCode::RestoreBlocked);
        }

        // 돌아가기 직전 모습. 기록 맨 위가 지금 파일이 아니면(남기기 실패했던 것) 먼저 남긴다. 못 남기면 지금 파일이
        // 어디에도 없게 되므로 돌아가지 않는다.
        let before = self.note_before(&info, kept, &current, &stamp.sha256)?;
        if revert {
            let _g = save::archive_guard();
            self.ctx
                .archive
                .keep_before_revert(&info.id, &current, self.ctx.now())
                .map_err(|_| ErrorCode::WriteFailed)?;
        }
        drop(current);

        #[cfg(any(test, feature = "testkit"))]
        if let Some(hook) = self.restore_gap_hook.lock().unwrap_or_else(|e| e.into_inner()).take() {
            hook(self);
        }

        // 저장 뒤에 편집이 들어왔으면 돌아가지 않는다(그 편집을 잃지 않게). 견줌과 봉함은 작업 스레드의 한 일이다.
        let (tx, rx) = sync_channel(1);
        h.send(Job::Seal { saved, reply: tx })?;
        match rx.recv() {
            Ok(true) => {}
            Ok(false) => return Err(ErrorCode::RestoreBlocked),
            Err(_) => return Err(gone_code(&h.shared)),
        }

        let (old, new_shared, new_save) = self.swap_for_reopen(id, &h.save, &location)?;
        // 잠금 없이 기다린다: 옛 스레드의 남은 저장(저장 스레드의 `keep_version`이 `doc_guard`를 잡는다)이 끝나야 한다.
        old.wait_until(CLOSE_WAIT, |g| g.finished);
        self.ctx.follow_file(&new_save, || sha256(&bytes), || {});
        let written = self.write_version(&target, &bytes, &expect);
        if let Ok(stamp) = &written {
            {
                let _g = save::archive_guard();
                if let Err(code) = self.ctx.archive.note_saved(&info.id, &info.orig_sha, &stamp.sha256, self.ctx.now())
                {
                    eprintln!("빛글: 보관함 색인 적기 실패: {code:?}");
                }
            }
            let kept = save::keep_version(&self.ctx, &info.id, &bytes, &stamp.sha256, &BTreeSet::from([source]));
            if kept.appended.is_err() {
                // 다시 연 문서가 처음부터 표시를 보이게 작업 스레드를 띄우기 전에 적는다.
                new_save.update(|g| g.history_failed = true);
            }
        }

        let summary = self.start_reopened(id, &new_shared, &new_save, Source::Path(location.canonical.clone()))?;
        self.preview.drop_doc(id);
        written?;
        Ok(HistoryRestored { summary, before, target_at_ms })
    }

    /// 돌아가기 직전 모습의 번호. 기록 맨 위 줄(없으면 받은 원본)이 지금 파일과 같으면 그 번호, 아니면 지금 파일을
    /// 출처 `Typed`로 남기고 그 번호(덧붙이기·솎아 내기·수 다시 읽기는 저장과 같은 길). 못 남기면 `WriteFailed`.
    fn note_before(
        &self,
        info: &ArchiveInfo,
        kept: bool,
        current: &[u8],
        sha: &[u8; 32],
    ) -> Result<u32, ErrorCode> {
        use crate::history::store::{Appended, LineKind};
        let _g = crate::history::doc_guard(&info.id);
        let top = |store: &crate::history::store::HistoryStore| {
            store
                .versions(&info.id)
                .iter()
                .rev()
                .find(|l| matches!(l.kind, LineKind::Version { .. }))
                .map(|l| (l.n, l.sha256))
        };
        match top(&self.ctx.history) {
            Some((n, s)) if &s == sha => return Ok(n),
            None if kept && &info.orig_sha == sha => return Ok(0),
            _ => {}
        }
        let kept_line = save::keep_locked(&self.ctx, &info.id, current, sha, &BTreeSet::from([HistorySource::Typed]));
        match kept_line.appended {
            Ok(Appended::Added { n }) => Ok(n),
            // 맨 위와 같았다(그사이 같은 번호를 쓰는 다른 문서가 같은 바이트를 남겼다).
            Ok(Appended::Same) => Ok(top(&self.ctx.history).map_or(0, |(n, _)| n)),
            Err(code) => {
                eprintln!("빛글: 돌아가기 전 지금 모습을 남기지 못함: {code:?}");
                Err(ErrorCode::WriteFailed)
            }
        }
    }

    /// 돌아가기의 파일 쓰기: 단계 쓰기 → 다시 읽어 같은지 → 바꿔 넣기(`expect` 지문 확인). 어디서 멈춰도 대상 파일은
    /// 그대로이고 임시 파일은 지워진다.
    fn write_version(&self, target: &Path, bytes: &[u8], expect: &fsio::DiskStamp) -> Result<fsio::DiskStamp, ErrorCode> {
        let staged = fsio::stage(target, bytes).map_err(|_| ErrorCode::WriteFailed)?;
        #[cfg(any(test, feature = "testkit"))]
        if self.fail_next_write.swap(false, Ordering::SeqCst) {
            drop(staged);
            return Err(ErrorCode::WriteFailed);
        }
        let back = staged.read_back().map_err(|_| ErrorCode::WriteFailed)?;
        if back != bytes {
            eprintln!("빛글: 돌아가기 단계 파일을 다시 읽은 바이트가 다름");
            return Err(ErrorCode::WriteFailed);
        }
        drop(back);
        staged.commit(Some(expect)).map_err(|_| ErrorCode::WriteFailed)
    }

    /// 시험용: 다음 돌아가기의 파일 쓰기(단계 파일을 만든 뒤, 바꿔 넣기 전)를 실패시킨다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn fail_next_version_write_for_test(&self) {
        self.fail_next_write.store(true, Ordering::SeqCst);
    }

    /// 시험용: 다음 불러오기에서 새 파일을 확인한 뒤 바꿔 끼우기 전에 `hook`을 한 번 부른다(잠금 없이).
    #[cfg(any(test, feature = "testkit"))]
    pub fn on_reload_gap_for_test(&self, hook: impl FnOnce(&DocManager) + Send + 'static) {
        *self.reload_gap_hook.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(hook));
    }

    /// 시험용: 다음 돌아가기·되돌리기에서 저장이 끝나고 옛 작업 스레드를 물리기 전에 `hook`을 한 번 부른다
    /// (잠금 없이, 그 틈에 편집을 넣어 보려고).
    #[cfg(any(test, feature = "testkit"))]
    pub fn on_restore_gap_for_test(&self, hook: impl FnOnce(&DocManager) + Send + 'static) {
        *self.restore_gap_hook.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(hook));
    }

    /// 시험용: 다음 지난 모습 남기기(저장 뒤·돌아가기 뒤)에서 패닉한다(잡혀서 남기기 실패가 된다).
    #[cfg(any(test, feature = "testkit"))]
    pub fn panic_next_history_for_test(&self) {
        self.ctx.panic_next_history.store(true, Ordering::SeqCst);
    }

    // ---- M3g 지난 모습 ----

    /// 기록을 볼 문서의 것. 세션 잠금은 값을 복사할 때만 쥔다(파일은 잠금 밖에서).
    fn history_target(&self, id: &str) -> Result<HistoryTarget, ErrorCode> {
        let h = self.handle(id, None)?;
        let g = h.save.lock();
        let open_as = source::open_as_format(h.format);
        let folder = g.location.as_ref().and_then(|l| l.canonical.parent().map(Path::to_path_buf));
        // 새 문서는 기록이 없다.
        if g.new_doc {
            return Ok(HistoryTarget { info: None, kept: false, now_sha: None, open_as, folder });
        }
        Ok(HistoryTarget {
            info: g.archive.clone(),
            kept: g.original_kept,
            now_sha: g.expect.as_ref().map(|s| s.sha256),
            open_as,
            folder,
        })
    }

    /// 문서 번호(받은 원본의 보관함 번호). 새 문서·아직 모르면 `None`. 녹음(E1)이 메타에 적는다.
    pub fn archive_id(&self, id: &str) -> Result<Option<crate::archive::ArchiveId>, ErrorCode> {
        Ok(self.history_target(id)?.info.map(|i| i.id))
    }

    /// 이 문서의 녹음을 잇는 번호. 받은 문서는 문서 번호, 새 문서는 마지막으로 저장한 파일의 번호이고 한 번도 저장하지 않았으면
    /// 임시 번호다(저장 스레드가 저장할 때마다 새 번호로 옮겨 적는다). 아직 여는 중이라 모르면 `None`.
    pub fn rec_key(&self, id: &str) -> Result<Option<crate::archive::ArchiveId>, ErrorCode> {
        let h = self.handle(id, None)?;
        Ok(self.ctx.rec_key(id, &h.save))
    }

    /// 이 문서의 글을 AI로 보내지 못하면 그 까닭(`ai_doc`).
    pub fn ai_stop(&self, id: &str) -> Result<Option<ErrorCode>, ErrorCode> {
        let h = self.handle(id, None)?;
        Ok(self.ctx.ai_stop(&h.save))
    }

    /// 이 번호의 문서에서 한 녹음을 AI로 보내지 못하면 그 까닭.
    pub(crate) fn ai_stop_rec(&self, key: Option<&str>) -> Option<ErrorCode> {
        self.ctx.ai_off.stop(Side::Rec, key)
    }

    /// 이 문서의 AI를 끄거나 켠다: 지금 파일의 글과, 이 문서의 녹음 번호. 문서는 바뀌지 않는다. 아직 여는 중이면 `NotReady`, 적지 못하면
    /// `WriteFailed`.
    pub fn set_ai_off(&self, id: &str, off: bool) -> Result<(), ErrorCode> {
        let doc = std::cell::RefCell::new(self.handle(id, None)?.save);
        let ids = || {
            let save = self.handle(id, None)?.save;
            let rec = self.ctx.rec_key(id, &save).ok_or(ErrorCode::NotReady)?;
            let file = save.lock().expect.as_ref().map(|e| (Side::File, crate::archive::archive_id(&e.sha256)));
            *doc.borrow_mut() = save;
            Ok(file.into_iter().chain([(Side::Rec, rec)]).collect())
        };
        // 그사이 다른 것으로 바꿔 끼웠으면(다시 불러오기) 새것으로 다시 한다.
        let done = || {
            let inner = self.lock();
            let doc = doc.borrow();
            let same = inner.docs.iter().find(|e| e.id == id).is_none_or(|e| Arc::ptr_eq(&e.save, &doc));
            if same {
                doc.update(|g| (g.ai_off, g.ai_off_lost) = (Some(off), false));
            }
            same
        };
        self.ctx.ai_off.set(off, ids, done)
    }

    /// 끈 기록을 비운다: 끈 문서도 모두 켜진다. 적지 못하면 `WriteFailed`.
    pub fn clear_ai_off(&self) -> Result<(), ErrorCode> {
        self.ctx.ai_off.clear(|| {
            let inner = self.lock();
            inner.docs.iter().map(|e| &e.save).chain(inner.closing.iter()).for_each(|d| d.update(|g| (g.ai_off, g.ai_off_lost) = (Some(false), false)));
        })
    }

    /// 이 문서로 녹음을 시작한다: 꺼진 문서면 그 녹음의 번호도 끈다(베껴 둔 끈 파일은 열 때 새 번호를 받는다).
    pub(crate) fn rec_key_to_record(&self, id: &str) -> Result<Option<crate::archive::ArchiveId>, ErrorCode> {
        let h = self.handle(id, None)?;
        let key = self.ctx.rec_key(id, &h.save);
        let ids = || key.iter().map(|k| (Side::Rec, k.clone())).collect();
        self.ctx.follow(&h.save, ids, || {});
        Ok(key)
    }

    /// 받은 원본 파일의 수정 시각(ms)과 크기. 없으면 `None`.
    fn original_meta(&self, aid: &crate::archive::ArchiveId) -> Option<(u64, u64)> {
        if !crate::archive::valid_id(aid) {
            return None;
        }
        let path = self.ctx.cfg.data_dir.join("history").join(aid).join("original");
        let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
        let at_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis().min(u64::MAX as u128) as u64);
        Some((at_ms, meta.len()))
    }

    /// 기록 부채의 목록: 새것부터, 맨 끝이 받은 원본(0번). 기록이 없으면(새 문서·처음 저장 전) 빈 목록.
    /// `current`는 지금 파일 지문과 해시가 같은 가장 새 모습 하나(받은 원본 포함). `readable`은 묶음이 모두
    /// 있고 길이가 닿는가(해시 확인은 읽을 때). 없는 문서 `UNKNOWN_DOC`, 여는 중 `NOT_READY`.
    pub fn history_list(&self, id: &str) -> Result<HistoryList, ErrorCode> {
        let HistoryTarget { info, kept, now_sha, .. } = self.history_target(id)?;
        let mut entries = Vec::new();
        if let Some(info) = info {
            let original = if kept { self.original_meta(&info.id) } else { None };
            let _g = crate::history::doc_guard(&info.id);
            let lines = self.ctx.history.versions(&info.id);
            for line in lines.iter().rev() {
                let crate::history::store::LineKind::Version { at_ms, sources, .. } = &line.kind else {
                    continue;
                };
                entries.push((
                    line.sha256,
                    HistoryEntry {
                        version: line.n,
                        at_ms: *at_ms,
                        size: line.size,
                        sources: sources.clone(),
                        original: false,
                        readable: self.ctx.history.packs_present(&info.id, line),
                        current: false,
                    },
                ));
            }
            drop(_g);
            if let Some((at_ms, size)) = original {
                entries.push((
                    info.orig_sha,
                    HistoryEntry {
                        version: 0,
                        at_ms,
                        size,
                        sources: Vec::new(),
                        original: true,
                        readable: true,
                        current: false,
                    },
                ));
            }
            // 줄은 파일 차례(번호 오름차순)다. 혹시 어긋나도 새것부터 놓는다(0번은 맨 끝).
            entries.sort_by_key(|e| std::cmp::Reverse(e.1.version));
            if let Some(sha) = now_sha {
                if let Some(e) = entries.iter_mut().find(|(s, _)| *s == sha) {
                    e.1.current = true;
                }
            }
        }
        Ok(HistoryList { doc_id: id.to_string(), entries: entries.into_iter().map(|(_, e)| e).collect() })
    }

    /// 지난 모습 `version`의 `page`쪽 SVG(미리 보기 스레드가 읽기 전용 엔진으로 그린다). 문서 세션은 건드리지 않는다.
    /// 없는 모습 `BAD_ARGS`, 읽거나 열 수 없음 `HISTORY_UNREADABLE`, 쪽이 넘침 `PAGE_OUT_OF_RANGE`,
    /// 기다림이 `PREVIEW_WAIT`를 넘음 `NOT_READY`.
    pub fn history_page_svg(&self, id: &str, version: u32, page: u32) -> Result<HistorySvg, ErrorCode> {
        let HistoryTarget { info, kept, open_as, folder, .. } = self.history_target(id)?;
        let Some(info) = info else { return Err(ErrorCode::BadArgs) };
        if version == 0 && !kept {
            return Err(ErrorCode::BadArgs);
        }
        let key = PreviewKey { doc_id: id.to_string(), archive: info.id.clone(), version, open_as, folder };
        let aid = info.id;
        let store = &self.ctx.history;
        let bytes = move || {
            let _g = crate::history::doc_guard(&aid);
            store.read(&aid, version)
        };
        let (svg, page_count) = self.preview.page_svg(key, bytes, page)?;
        Ok(HistorySvg { doc_id: id.to_string(), version, page, page_count, svg })
    }

    /// 지난 모습 `version`과 지금 문서를 문단 글로 견준다. 지난 모습의 글은 미리 보기 스레드가, 지금 글과 자리는
    /// 문서 작업 스레드가 낸다. 문서의 수정 번호·저장 상태·되돌리기 기록은 그대로다. 한도(`DIFF_TIME_MS`·
    /// `DIFF_MAX_D`)를 넘으면 `too_many`(수 0, 빈 `marks`). 오류는 `history_page_svg`와 같다(쪽 넘침만 없다).
    pub fn history_diff(&self, id: &str, version: u32) -> Result<HistoryDiff, ErrorCode> {
        let HistoryTarget { info, kept, open_as, folder, .. } = self.history_target(id)?;
        let Some(info) = info else { return Err(ErrorCode::BadArgs) };
        if version == 0 && !kept {
            return Err(ErrorCode::BadArgs);
        }
        let key = PreviewKey { doc_id: id.to_string(), archive: info.id.clone(), version, open_as, folder };
        let aid = info.id;
        let store = &self.ctx.history;
        let bytes = move || {
            let _g = crate::history::doc_guard(&aid);
            store.read(&aid, version)
        };
        // 원본(0번)의 글 줄은 저장 알약의 수와 나눠 쓴다. 뽑는 중이면 기다리고 다시 열지 않는다.
        let save = self.handle(id, None)?.save;
        let kept_rows = (version == 0)
            .then(|| save.lock().original_rows.as_ref().filter(|(a, _)| *a == key.archive).map(|(_, s)| s.clone()))
            .flatten();
        let past = match kept_rows.map(|slot| slot.wait(self.preview.wait()).ok_or(ErrorCode::NotReady)).transpose()? {
            Some(Some(rows)) => rows,
            // 없거나 뽑지 못했다: 직접 연다(오류도 여기서 난다).
            _ => {
                let archive = key.archive.clone();
                let rows = self.preview.para_texts(key, bytes)?;
                if version == 0 {
                    let slot = TextsSlot::default();
                    slot.set(Some(rows.clone()));
                    let mut g = save.lock();
                    if g.original_rows.as_ref().is_none_or(|(a, s)| *a != archive || s.get() == Some(None)) {
                        g.original_rows = Some((archive, slot));
                    }
                }
                rows
            }
        };
        let mut diff = self.call(id, None, |reply| Job::HistoryDiff { past, reply })?;
        diff.version = version;
        Ok(diff)
    }

    /// 저장 알약의 수: 파일이 받은 원본과 바이트까지 같은가(`same`)와, `/바뀐 곳`(0번 모습과 견줌)의 수의 합.
    /// 자리는 재지 않는다. 받은 원본 보관이 없거나(새 문서·처음 저장 전) 열 수 없거나 한도를 넘으면
    /// `count`는 `None`. 문서를 바꾸지 않고 저장 길에도 끼지 않는다.
    pub fn history_count(&self, id: &str) -> Result<HistoryCount, ErrorCode> {
        let revision = match self.status(id)?.status {
            DocStatus::Ready { revision, .. } => revision,
            _ => return Err(ErrorCode::NotReady),
        };
        let mut out = HistoryCount { doc_id: id.to_string(), revision, same: false, count: None };
        let HistoryTarget { info, kept, now_sha, open_as, folder } = self.history_target(id)?;
        let Some(info) = info.filter(|_| kept) else { return Ok(out) };
        out.same = now_sha == Some(info.orig_sha);
        let save = self.handle(id, None)?.save;
        {
            let g = save.lock();
            // 저장까지 끝났고 파일이 원본 그대로면 원본을 열 것도 없다.
            if out.same && g.state == SaveState::Saved {
                out.count = Some(0);
                return Ok(out);
            }
        }
        // 원본의 글 줄은 한 번만 뽑는다. 자리를 먼저 잡아, 여는 중에 또 물어도 다시 열지 않는다.
        let (slot, fresh) = {
            let mut g = save.lock();
            match &g.original_rows {
                Some((aid, slot)) if *aid == info.id => (slot.clone(), false),
                // 이번에 연 뒤 저장한 적이 없으면 보기만 하는 중이다: 원본을 다시 열지 않는다.
                _ if !g.saved_since_open => return Ok(out),
                _ => {
                    let slot = TextsSlot::default();
                    g.original_rows = Some((info.id.clone(), slot.clone()));
                    (slot, true)
                }
            }
        };
        if fresh {
            let bytes = {
                let _g = crate::history::doc_guard(&info.id);
                self.ctx.history.read(&info.id, 0)
            };
            match bytes {
                Ok(bytes) => {
                    let key = PreviewKey { doc_id: id.to_string(), archive: info.id.clone(), version: 0, open_as, folder: folder.clone() };
                    if self.preview.texts_into(key, bytes, slot.clone()).is_err() {
                        save.lock().original_rows = None;
                    }
                }
                Err(_) => {
                    slot.set(None);
                }
            }
        }
        if let Some(Some(past)) = slot.get() {
            (out.revision, out.count) = self.call(id, None, |reply| Job::HistoryCount { past, reply })?;
            // 원본을 여는 사이에 저장·돌아가기가 지나갔을 수 있다: 답을 낼 때의 파일로 다시 정한다.
            // (돌아가기는 문서를 다시 열어 핸들이 바뀐다.)
            let save = self.handle(id, None)?.save;
            let g = save.lock();
            out.same = g.state == SaveState::Saved
                && g.saved_revision == out.revision
                && g.expect.as_ref().is_some_and(|e| e.sha256 == info.orig_sha);
        }
        Ok(out)
    }

    /// 부채를 접었다: 그 문서의 미리 보기 엔진을 내린다. 없는 문서도 할 일이 없을 뿐이다.
    pub fn history_close(&self, id: &str) {
        self.preview.drop_doc(id);
    }

    /// 시험용: 뽑아 둔 원본의 글 줄 (줄 수, 차지하는 바이트). 아직이면 `None`.
    #[cfg(any(test, feature = "testkit"))]
    pub fn original_rows_size_for_test(&self, id: &str) -> Option<(usize, usize)> {
        let save = self.handle(id, None).ok()?.save;
        let slot = save.lock().original_rows.as_ref()?.1.clone();
        let rows = slot.get()??;
        let bytes = rows.iter().map(|r| r.capacity()).sum::<usize>() + rows.capacity() * std::mem::size_of::<String>();
        Some((rows.len(), bytes))
    }

    /// 시험용: 미리 보기가 지난 모습을 연(열기를 시도한) 횟수.
    #[cfg(any(test, feature = "testkit"))]
    pub fn preview_opens_for_test(&self) -> u64 {
        self.preview.opens_for_test()
    }

    /// 시험용: 미리 보기 엔진을 든 문서(앞서 보낸 미리 보기 일이 끝난 뒤의 값).
    #[cfg(any(test, feature = "testkit"))]
    pub fn preview_engine_doc_for_test(&self) -> Option<DocId> {
        self.preview.engine_doc_for_test()
    }

    /// 시험용: 미리 보기의 다음 열기에서 패닉한다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn preview_panic_next_for_test(&self) {
        self.preview.panic_next_for_test()
    }

    /// 시험용: 미리 보기 답을 기다리는 한도(`PREVIEW_WAIT`)를 바꾼다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn set_preview_wait_for_test(&self, wait: Duration) {
        self.preview.set_wait_for_test(wait)
    }

    /// 앱 종료용: 모든 문서의 조합 칸을 비우고 대기분을 저장하게 한 뒤, 진행 중인 저장과 닫는 중인 문서의
    /// 저장이 모두 끝나기를 기다린다. `timeout` 안에 모두 끝났으면 true(저장에 실패한 문서가 있어도 끝난 것이다).
    pub fn flush_all(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let (open, closing): (Vec<Handle>, Vec<Arc<SaveDoc>>) = {
            let inner = self.lock();
            let open = inner
                .docs
                .iter()
                .filter_map(|e| {
                    let format = match e.shared.phase() {
                        Phase::Ready { format, .. } => format,
                        _ => return None,
                    };
                    Some(Handle {
                        jobs: e.jobs.clone()?,
                        shared: e.shared.clone(),
                        save: e.save.clone(),
                        format,
                    })
                })
                .collect();
            (open, inner.closing.clone())
        };
        for h in &open {
            let need = {
                let g = h.save.lock();
                // 손대지 않은 이름 없는 새 문서(M3f)는 저장하지 않는다(아래에서 파일을 지운다).
                g.editable && (g.dirty() || g.composing) && !g.pristine_untitled()
            };
            if need {
                let ticket = h.save.ticket();
                // 보내지 못하면 표가 일과 함께 버려진다.
                let _ = h.send(Job::ExportForSave { ticket, dest: Dest::InPlace, force: true, reply: None });
            }
        }
        let left = || deadline.saturating_duration_since(Instant::now());
        let mut all = true;
        for h in &open {
            all &= h.save.wait_until(left(), |g| g.in_flight == 0);
        }
        for d in &closing {
            all &= d.wait_until(left(), |g| g.finished);
        }
        // 손대지 않은 이름 없는 새 문서(M3f): 저장할 것이 없다고 적고, 남은 이름 없는 파일(고쳤다가 모두
        // 되돌린 것)을 잠금 밖에서 지운다(우리 파일일 때만). 끝내기가 취소되어 다시 고치면 그 자리에 새로 쓴다.
        for h in &open {
            let plan = h.save.update(|g| {
                if g.in_flight > 0 || !g.pristine_untitled() {
                    return None;
                }
                g.saved_revision = g.revision;
                g.dirty_since = None;
                g.blocked_at = None;
                g.state = SaveState::Saved;
                g.removal()
            });
            let Some(plan) = plan else { continue };
            if untitled::remove_ours(&plan) {
                h.save.update(|g| {
                    if plan.known.is_some() && g.location.as_ref().map(|loc| loc.identity) == plan.known {
                        g.location = None;
                        g.expect = None;
                    }
                });
            }
        }
        all
    }

    /// 버리기(M3f, `doc_discard`): 이름 없는 문서를 저장하지 않고 닫고, 작업 스레드가 끝나면(마지막 쓰기 뒤)
    /// 그 이름 없는 파일을 지운다(우리 파일일 때만). 되살리다 열지 못한(Failed) 이름 없는 문서도 받는다.
    /// 없는 문서는 `UNKNOWN_DOC`, 이름 없는 문서가 아니면(받은 문서·이름 정한 새 문서) `BAD_ARGS`(문서는 그대로).
    pub fn discard(&self, id: &DocId) -> Result<(), CmdError> {
        let save = {
            let mut inner = self.lock();
            let pos = inner.docs.iter().position(|e| &e.id == id).ok_or_else(|| CmdError::new(ErrorCode::UnknownDoc))?;
            let untitled = inner.docs.get(pos).is_some_and(|e| e.save.lock().untitled.is_some());
            if !untitled {
                return Err(CmdError::new(ErrorCode::BadArgs));
            }
            let entry = inner.docs.remove(pos);
            let save = entry.save.clone();
            // 끝내러 보내기 전에 단다: 스레드가 먼저 끝나도 표시를 본다.
            save.update(|g| g.remove_untitled = true);
            self.retire(&mut inner, entry, false);
            inner.reap();
            save
        };
        // 작업 스레드가 이미 끝났으면(열지 못한 문서 등) 여기서 지운다. 아직이면 스레드가 끝나며 지운다(한 번만).
        save.remove_if_marked();
        Ok(())
    }

    /// 앱을 시작할 때(M3f): 이름 없는 폴더의 파일을 만든 시각 차례로 연다. 이름은 파일 번호의 `새 문서 N`,
    /// `newDoc {untitled: true, blank: false}`. 이미 열린 이름 없는 파일(파일 이름으로 견준다)은 건너뛰므로
    /// 두 번 불러도 한 번만 연다. 깨진 파일은 열기 실패(Failed) 탭이 되고 파일은 그대로다. 연 차례대로 요약을 준다.
    pub fn restore_untitled(&self) -> Vec<DocSummary> {
        // 목록 읽기(남은 임시 파일 지우기 포함)·정규화는 잠금 밖에서.
        let listed = untitled::list(&self.ctx.cfg);
        if listed.is_empty() {
            return Vec::new();
        }
        let dir = untitled::dir(&self.ctx.cfg);
        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);

        let mut inner = self.lock();
        inner.reap();
        let open: Vec<std::ffi::OsString> = inner
            .docs
            .iter()
            .filter_map(|e| e.save.lock().untitled.as_ref().and_then(|u| u.path.file_name().map(|n| n.to_os_string())))
            .collect();
        let mut out = Vec::new();
        for (path, created_ms, number, _) in listed {
            let Some(file) = path.file_name() else { continue };
            if open.iter().any(|n| n == file) {
                continue;
            }
            // 목록이 준 파일 이름을 그대로 쓴다(이름을 다시 지어내지 않는다).
            let slot = untitled::UntitledSlot { path: dir.join(file), number, created_ms };
            let source = Source::Path(slot.path.clone());
            let save = SaveDoc::new(None);
            save.update(|g| {
                g.new_doc = true;
                g.untitled = Some(slot);
                g.born_blank = false;
                g.touched = false;
            });
            // 자리(`location`)와 지문은 작업 스레드가 열 때 읽은 파일로 채운다(그 뒤 저장은 받은 문서와 같은 길).
            out.push(self.start_with(&mut inner, untitled::display_name(number), save, source));
        }
        out
    }

    /// 시험용: 다음 저장의 검증을 실패로 바꿔치기한다(엔진·검증 코드는 그대로).
    #[cfg(any(test, feature = "testkit"))]
    pub fn force_verify_failure_for_test(&self, id: &str) -> Result<(), ErrorCode> {
        self.handle(id, None)?.save.update(|g| g.force_verify_failure = true);
        Ok(())
    }

    /// 시험용: `force_verify_failure_for_test`를 거둔다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn clear_verify_failure_for_test(&self, id: &str) -> Result<(), ErrorCode> {
        self.handle(id, None)?.save.update(|g| g.force_verify_failure = false);
        Ok(())
    }

    /// 시험용: 저장 일정 한 바퀴를 부른 스레드에서 돌린다(때가 된 문서에 내보내기를 청한다). 청한 수.
    #[cfg(any(test, feature = "testkit"))]
    pub fn save_tick_for_test(&self) -> usize {
        self.ctx.tick_for_test()
    }

    /// 시험용: 그 문서의 진행 중인 저장(청한 것 포함)이 모두 끝날 때까지 기다리고 상태를 준다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn wait_idle_for_test(&self, id: &str, timeout: Duration) -> Result<SaveState, ErrorCode> {
        let h = self.handle(id, None)?;
        h.save.wait_until(timeout, |g| g.in_flight == 0);
        Ok(h.save.state().0)
    }

    /// 시험용: 저장 일정이 작업 스레드에 내보내기를 청한 횟수(이 관리자에서).
    #[cfg(any(test, feature = "testkit"))]
    pub fn exports_requested_for_test(&self) -> u64 {
        self.ctx.exports_for_test()
    }

    /// 시험용: 저장 일정 스레드가 깨어 한 바퀴 돈 횟수.
    #[cfg(any(test, feature = "testkit"))]
    pub fn scheduler_wakeups_for_test(&self) -> u64 {
        self.ctx.wakeups_for_test()
    }

    /// 시험용: 저장 일정 스레드가 기한 없이 잠들 때까지 기다린다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn wait_scheduler_idle_for_test(&self, timeout: Duration) -> bool {
        self.ctx.wait_idle_for_test(timeout)
    }

    /// 닫는다. 기다리지 않는다. 탭은 바로 목록에서 빠진다. 여는 중이면 결과를 버리게 하고, 준비된 문서면
    /// 작업 스레드가 조합 칸을 비우고 남은 저장을 넘긴 뒤 끝난다(`Finish`). 줄에 남은 그리기·질의 요청은
    /// `UnknownDoc`으로 답한다(닫기 전에 보낸 편집은 한다).
    pub fn close(&self, id: &str) -> Result<(), ErrorCode> {
        let mut inner = self.lock();
        let pos = inner.docs.iter().position(|e| e.id == id).ok_or(ErrorCode::UnknownDoc)?;
        let entry = inner.docs.remove(pos);
        self.retire(&mut inner, entry, true);
        inner.reap();
        drop(inner);
        self.preview.drop_doc(id);
        self.drop_converted(id);
        Ok(())
    }

    /// 문서 하나의 작업 스레드를 끝내러 보낸다(`save`면 남은 저장을 하고). 목록에서는 이미 뺐다.
    fn retire(&self, inner: &mut Inner, entry: Entry, save: bool) {
        entry.shared.close();
        self.ai.drop_doc(&entry.id);
        self.ctx.unregister(&entry.id);
        entry.save.update(|g| g.closing = true);
        match entry.jobs {
            Some(jobs) => {
                entry.shared.queued.fetch_add(1, Ordering::SeqCst);
                if jobs.send(Job::Finish { save }).is_err() {
                    // 스레드가 이미 끝났다(패닉 등). 끝날 때 `finished`를 적었다.
                    entry.shared.queued.fetch_sub(1, Ordering::SeqCst);
                }
            }
            None => entry.save.update(|g| g.finished = true),
        }
        if let Some(handle) = entry.thread {
            inner.retired.push(handle);
        }
        inner.closing.retain(|d| !d.lock().finished);
        inner.closing.push(entry.save);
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

    /// 시험용: 그 문서의 작업 스레드 안에서 엔진을 직접 만진다(기준을 바꿔 넣는 등). 돌아왔을 때 `f`는 끝나 있다.
    #[cfg(any(test, feature = "testkit"))]
    #[doc(hidden)]
    pub fn engine_for_test(
        &self,
        id: &str,
        f: impl FnOnce(&mut crate::engine::DocEngine) + Send + 'static,
    ) -> Result<(), ErrorCode> {
        self.call(id, None, |reply| Job::EngineForTest(Box::new(f), reply))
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

    /// 이 관리자의 설정. 기능 명령이 비밀 값 저장소·실행기·캐시 폴더를 읽는다(`Core::config`).
    pub fn config(&self) -> &CoreConfig {
        &self.ctx.cfg
    }

    /// 개발 명령(`dev_*`)용: 이 관리자의 설정(이름 없는 폴더 위치를 `untitled::dir`로 얻는다).
    #[cfg(feature = "testkit")]
    pub(crate) fn config_for_dev(&self) -> &CoreConfig {
        &self.ctx.cfg
    }

    /// 개발 명령용: 그 문서 기록 폴더의 수만 센다(경로·번호는 내보내지 않는다). 기록이 없으면(새 문서 등) 모두 0.
    /// 폴더는 `doc_guard` 아래에서만 읽고, 세션 잠금은 `history_target`이 값을 복사할 때만 쥐었다 놓는다.
    #[cfg(feature = "testkit")]
    pub(crate) fn history_files_for_dev(&self, id: &str) -> Result<crate::protocol::HistoryFilesReport, ErrorCode> {
        let HistoryTarget { info, .. } = self.history_target(id)?;
        let mut r = crate::protocol::HistoryFilesReport { lines: 0, packs: 0, pack_bytes: 0, has_original: false };
        let Some(info) = info else { return Ok(r) };
        if !crate::archive::valid_id(&info.id) {
            return Ok(r);
        }
        let dir = self.ctx.cfg.data_dir.join("history").join(&info.id);
        let _g = crate::history::doc_guard(&info.id);
        r.lines = u32::try_from(self.ctx.history.versions(&info.id).len()).unwrap_or(u32::MAX);
        r.has_original = std::fs::metadata(dir.join("original")).is_ok_and(|m| m.is_file());
        if let Ok(rd) = std::fs::read_dir(dir.join("packs")) {
            for ent in rd.flatten() {
                let Ok(meta) = ent.metadata() else { continue };
                if meta.is_file() && ent.file_name().to_str().is_some_and(|n| n.ends_with(".pack")) {
                    r.packs = r.packs.saturating_add(1);
                    r.pack_bytes = r.pack_bytes.saturating_add(meta.len());
                }
            }
        }
        Ok(r)
    }

    /// 개발 명령용: 그 문서의 모든 모습 줄 시각을 `ms`만큼 앞당기고(0 밑으로는 내려가지 않는다) 곧바로 솎아 낸 뒤,
    /// 기록 수를 `keep_version`과 같은 규칙으로 다시 읽어 적는다. 그 문서의 미리 보기 엔진도 내린다(솎아 낸 모습이
    /// 캐시에 남지 않게). 줄을 읽을 수 없거나 비었으면 아무것도 고치지 않는다.
    #[cfg(feature = "testkit")]
    pub(crate) fn history_shift_for_dev(&self, id: &str, ms: u64) -> Result<(), ErrorCode> {
        use crate::history::store::LineKind;
        let h = self.handle(id, None)?;
        let HistoryTarget { info, kept, .. } = self.history_target(id)?;
        let Some(info) = info else { return Ok(()) };
        let count = {
            let _g = crate::history::doc_guard(&info.id);
            let mut lines = self.ctx.history.lines(&info.id);
            if lines.is_empty() {
                return Ok(());
            }
            for l in &mut lines {
                if let LineKind::Version { at_ms, .. } = &mut l.kind {
                    *at_ms = at_ms.saturating_sub(ms);
                }
            }
            self.ctx.history.rewrite(&info.id, &lines)?;
            self.ctx.history.prune(&info.id, self.ctx.now())?;
            self.ctx.history.count(&info.id, kept)
        };
        // 세션 잠금은 기록 폴더 작업이 끝난 뒤 값 하나를 적을 때만.
        h.save.lock().history_count = count;
        self.preview.drop_doc(id);
        Ok(())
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
        location: Option<Location>,
        source: Source,
    ) -> DocSummary {
        self.start_with(inner, name, SaveDoc::new(location), source)
    }

    /// `start`와 같고 저장 상태를 미리 만들어 받는다(새 문서 표시를 단 것).
    fn start_with(&self, inner: &mut Inner, name: String, save: Arc<SaveDoc>, source: Source) -> DocSummary {
        self.forgotten.store(false, Ordering::SeqCst);
        inner.next_id += 1;
        let id = format!("d{}", inner.next_id);
        let shared = Arc::new(DocShared::new(Phase::Opening(OpenStage::Queued)));
        let (jobs, thread) = self.spawn_worker(inner, &id, &name, &shared, &save, source);
        let entry = Entry { id, name, started: Instant::now(), shared, save, jobs, thread };
        let summary = entry.summary(false);
        inner.docs.push(entry);
        summary
    }

    /// 작업 스레드를 띄우고 저장 일정 명부에 넣는다. 같은 파일을 닫는 중인 문서가 있으면 그 저장을 기다리게 한다.
    fn spawn_worker(
        &self,
        inner: &mut Inner,
        id: &str,
        name: &str,
        shared: &Arc<DocShared>,
        save: &Arc<SaveDoc>,
        source: Source,
    ) -> (Option<Sender<Job>>, Option<JoinHandle<()>>) {
        inner.closing.retain(|d| !d.lock().finished);
        let wait_for = match &source {
            Source::Path(canonical) | Source::Read(fsio::FileRead { canonical, .. }) => inner
                .closing
                .iter()
                .find(|d| d.location().is_some_and(|loc| &loc.canonical == canonical))
                .cloned(),
            Source::Bytes(_) | Source::Blank(_) => None,
        };
        let (tx, rx) = channel();
        let spec = WorkerSpec {
            id: id.to_string(),
            name: name.to_string(),
            source,
            shared: shared.clone(),
            gate: self.gate.clone(),
            hook: self.hook.clone(),
            jobs: rx,
            alive: AliveGuard::new(&self.alive),
            save: save.clone(),
            ctx: self.ctx.clone(),
            wait_for,
        };
        match worker::spawn(spec) {
            Ok(handle) => {
                self.ctx.register(Registered {
                    id: id.to_string(),
                    doc: save.clone(),
                    shared: shared.clone(),
                    jobs: tx.clone(),
                });
                (Some(tx), Some(handle))
            }
            Err(e) => {
                eprintln!("빛글: 문서 {id}의 작업 스레드를 만들지 못함: {e}");
                shared.set(Phase::Failed(ErrorCode::EngineGone));
                save.update(|g| g.finished = true);
                (None, None)
            }
        }
    }

    fn add_failed(&self, name: String, code: ErrorCode) -> DocSummary {
        let mut inner = self.lock();
        inner.reap();
        inner.next_id += 1;
        let save = SaveDoc::new(None);
        save.update(|g| g.finished = true);
        let entry = Entry {
            id: format!("d{}", inner.next_id),
            name,
            started: Instant::now(),
            shared: Arc::new(DocShared::new(Phase::Failed(code))),
            save,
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
        let h = self.handle(id, page)?;
        Ok((h.jobs, h.shared))
    }

    fn handle(&self, id: &str, page: Option<u32>) -> Result<Handle, ErrorCode> {
        let inner = self.lock();
        let entry = inner.find(id)?;
        let format = match entry.shared.phase() {
            Phase::Ready { pages, format, .. } => {
                if page.is_some_and(|p| p as usize >= pages.len()) {
                    return Err(ErrorCode::PageOutOfRange);
                }
                format
            }
            Phase::Opening(_) => return Err(ErrorCode::NotReady),
            Phase::Failed(code) => return Err(code),
        };
        let jobs = entry.jobs.clone().ok_or(ErrorCode::EngineGone)?;
        Ok(Handle { jobs, shared: entry.shared.clone(), save: entry.save.clone(), format })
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

/// 불러오기의 새 파일 확인(읽기·조판)과 바깥 변경 읽기를 기다리는 한도. 넘으면 그만두고 지금 문서를 그대로 둔다.
const RELOAD_WAIT: Duration = Duration::from_secs(60);

/// 걸린 잠깐 멈춤(`Job::Pause`). 버려지면 푼다: 확인 실패·시간 초과·패닉을 비롯한 모든 길에서.
struct Paused<'a>(&'a Handle);

impl<'a> Paused<'a> {
    fn begin(h: &'a Handle, saved: u64) -> Result<Self, ErrorCode> {
        let (tx, rx) = sync_channel(1);
        h.send(Job::Pause { saved, reply: tx })?;
        match rx.recv() {
            Ok(true) => Ok(Paused(h)),
            Ok(false) if h.shared.is_closed() => Err(ErrorCode::UnknownDoc),
            Ok(false) => Err(ErrorCode::RestoreBlocked),
            Err(_) => Err(gone_code(&h.shared)),
        }
    }
}

impl Drop for Paused<'_> {
    fn drop(&mut self) {
        // 물러난 작업 스레드면 보낼 곳이 없다.
        let _ = self.0.send(Job::Resume);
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
    /// 저장하지 않는다(앱 종료는 먼저 `flush_all`을 부른다). 저장 일정 스레드는 멈추고 저장 스레드는 남은 일을 끝내고 끝난다.
    fn drop(&mut self) {
        for e in &self.lock().docs {
            e.shared.close();
            self.preview.drop_doc(&e.id);
        }
        self.preview.stop();
        self.ctx.shutdown();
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

// ---- 첫 바퀴 B1: PDF 내보내기 ----

impl DocManager {
    /// 지금 화면의 문서(저장하지 않은 고침 포함)를 문서 파일 **옆**에 `<이름>.pdf`로 쓴다(`pdf_export`).
    /// 같은 이름이 있으면 덮지 않고 `<이름> (2).pdf`, `(3)`…. 쓰기는 같은 폴더 임시 파일 → 다시 읽어 확인 → 이름 바꾸기.
    /// `range`는 쪽 범위 글(`pages_range::parse`, `None`·빈 글이면 모든 쪽).
    ///
    /// 둘 곳이 없으면(이름 없는 새 문서, 바이트로 연 문서, 임시 폴더의 문서, 폴더가 없거나 쓸 수 없음) 파일을 만들지 않고
    /// `Ok(None)` — 화면이 "다른 곳에…"(`export_pdf_to`)로 보낸다. 쪽 범위가 맞지 않으면 `PageRange`,
    /// PDF가 망가졌거나 쪽을 빠뜨렸으면 `PdfFailed`(파일 없음). 문서 파일·수정 번호·저장 상태·되돌리기·지난 모습은 그대로다.
    pub fn export_pdf(&self, id: &str, range: Option<&str>) -> Result<Option<crate::engine::pdf::PdfWritten>, ErrorCode> {
        let h = self.handle(id, None)?;
        let Some((dir, stem)) = self.pdf_beside(&h.save) else {
            return Ok(None);
        };
        let out = self.render_pdf(id, range)?;
        crate::engine::pdf::write_beside(&dir, &stem, &out)
    }

    /// 정해 준 경로에 PDF를 쓴다(Rust 안에서만 부른다 — 앱의 PDF 저장 대화 상자가 고른 자리, B4 `pdf_save_dialog`).
    /// 확장자가 `.pdf`면 그 경로에 쓴다(있으면 덮는다 — 대화 상자가 이미 물었다). 아니면 `.pdf`를 붙이고 겹치면 `(2)`….
    /// 폴더가 없거나 쓸 수 없으면 `WriteFailed`, 문서 파일 자신을 가리키면 `WriteFailed`. 그 밖의 오류는 `export_pdf`와 같다.
    pub fn export_pdf_to(&self, id: &str, target: &Path, range: Option<&str>) -> Result<crate::engine::pdf::PdfWritten, ErrorCode> {
        let h = self.handle(id, None)?;
        let own = h.save.location().map(|l| l.canonical);
        let out = self.render_pdf(id, range)?;
        crate::engine::pdf::write_to(target, own.as_deref(), &out)
    }

    /// 작업 스레드에서 PDF 바이트를 만든다(문서를 바꾸지 않는다).
    fn render_pdf(&self, id: &str, range: Option<&str>) -> Result<crate::engine::pdf::PdfOut, ErrorCode> {
        let range = range.map(str::to_string);
        let fonts = self.ctx.cfg.doc_fonts.clone().map(|f| (f, self.ctx.cfg.cache_dir.clone()));
        self.call(id, None, |reply| Job::ExportPdf { range, fonts, reply })
    }

    /// 문서 옆 자리: (폴더, 확장자 뺀 이름). 이름 없는 문서·자리 없는 문서·임시 폴더의 문서는 `None`.
    fn pdf_beside(&self, save: &SaveDoc) -> Option<(PathBuf, String)> {
        if save.lock().untitled.is_some() {
            return None;
        }
        let loc = save.location()?;
        if fsio::check_place(&loc.canonical, &self.ctx.cfg.temp_roots) == fsio::WritePlace::TempFolder {
            return None;
        }
        let dir = loc.canonical.parent()?;
        if !dir.is_dir() {
            return None;
        }
        let stem = loc.canonical.file_stem()?.to_string_lossy().into_owned();
        (!stem.is_empty()).then(|| (dir.to_path_buf(), stem))
    }

    /// 첫 바퀴 B2(인쇄): 지금 화면의 문서(저장하지 않은 고침 포함)를 `target`(인쇄 임시 PDF, `.pdf`로 끝나고
    /// 부르는 쪽이 0600으로 자리를 잡아 둔 파일)에 덮어 쓰고 쪽 수를 돌려준다. 쓰기는 B1과 같은 단계 쓰기
    /// (임시 파일 → 다시 읽어 확인 → 바꿔 넣기, 권한은 `target`을 따른다). 이름 없는 문서도 된다.
    /// 문서 파일·수정 번호·저장 상태는 그대로다. 오류는 `export_pdf_to`와 같다.
    pub(crate) fn export_pdf_for_print(&self, id: &str, range: Option<&str>, target: &Path) -> Result<u32, ErrorCode> {
        self.export_pdf_to(id, target, range).map(|w| w.pages)
    }

    // ---- 첫 바퀴 A3: 모두 제거 ----

    /// 이름을 정하지 않은 문서 수: 열린 이름 없는 문서 가운데 손댄 것(되살린 것 포함) + 이름 없는 폴더에만 있는 파일.
    /// 손대지 않은 빈 새 문서는 세지 않는다(닫거나 끝낼 때 저장하지 않고 지운다).
    pub fn untitled_unsaved_count(&self) -> u32 {
        let on_disk = untitled::list(&self.ctx.cfg);
        let inner = self.lock();
        let mut open_files: Vec<std::ffi::OsString> = Vec::new();
        let mut count = 0u32;
        for e in &inner.docs {
            let g = e.save.lock();
            if let Some(u) = g.untitled.as_ref() {
                if let Some(n) = u.path.file_name() {
                    open_files.push(n.to_os_string());
                }
                if !g.pristine_untitled() {
                    count += 1;
                }
            }
        }
        let only_on_disk = on_disk.iter().filter(|(p, ..)| p.file_name().is_none_or(|n| !open_files.iter().any(|o| o == n))).count();
        count.saturating_add(only_on_disk as u32)
    }

    /// 모든 문서를 닫고(남은 저장을 하고) 닫는 문서의 작업 스레드가 모두 끝나기를 `timeout`까지 기다린다. 다 끝났으면 true.
    pub fn close_all(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let ids: Vec<DocId> = self.lock().docs.iter().map(|e| e.id.clone()).collect();
        for id in &ids {
            let _ = self.close(id);
        }
        let closing = self.lock().closing.clone();
        let mut all = true;
        for d in &closing {
            all &= d.wait_until(deadline.saturating_duration_since(Instant::now()), |g| g.finished);
        }
        all
    }
}

// ---- 첫 바퀴 D3: AI에 보낼 것과 AI 스레드 ----

type AiJob = Box<dyn FnOnce() + Send>;

/// 한꺼번에 도는 AI 스레드의 수. 그만둔 요청은 연결을 끊지 못해 답이 올 때까지 스레드가 남는다.
const AI_THREADS_MAX: usize = 4;

/// 관리자의 AI 스레드. 요청은 들어온 차례로 하나씩 한다. 문서 작업 스레드와 따로라 AI가 답을 기다리는 동안에도
/// 문서 고치기·그리기는 막히지 않는다. 그만두면 다음 요청은 새 스레드가 맡는다(그만둔 요청을 기다리지 않게).
/// 새 스레드를 띄우거나 관리자가 버려지면 보내는 길이 끊겨 옛 스레드도 (하던 요청을 마치고) 끝난다.
#[derive(Default)]
struct AiLane {
    tx: Mutex<Option<Sender<AiJob>>>,
    /// 아직 끝나지 않은 스레드의 수.
    running: Arc<AtomicUsize>,
    /// 맡은 요청 번호(1부터 늘어난다).
    issued: AtomicU64,
    /// 이 번호까지의 요청은 그만뒀다(아직 시작하지 않았으면 보내지 않고, 답이 와도 버린다).
    cancelled: Arc<AtomicU64>,
    /// 짜 두고 아직 보내지 않은 것(차례대로 [`AI_PREPS_MAX`]개까지)과 지금까지 짠 수.
    preps: Mutex<(u64, VecDeque<KeptPrep>)>,
}

/// 들고 있는 짜 둔 것의 수. 글을 치는 동안 자꾸 새로 짜므로 마지막 몇 개면 된다.
const AI_PREPS_MAX: usize = 4;

/// 짜 두고 아직 보내지 않은 것. 메모리에만 있고, 보내거나 문서를 닫으면 버린다.
struct KeptPrep {
    id: String,
    doc: DocId,
    /// 글을 읽을 때의 수정 번호. 그 뒤 문서가 바뀌었으면 보내지 않는다(`AI_STALE`).
    revision: u64,
    ready: Kept,
}

/// 짠 까닭마다 보내는 명령이 다르다. 다른 명령으로는 꺼내지지 않는다.
enum Kept {
    /// 고치기(`ai_suggest`).
    Edit(crate::ai::Ready),
    /// 받은 공문 정리(`ai_brief`)와 살피지 않은 글의 문단 수.
    Brief(crate::ai::Digest, u32),
    /// 양식 채우기(`ai_fill`).
    Fill(crate::ai::Filling),
}

/// 어느 명령이 꺼내는가.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    Edit,
    Brief,
    Fill,
}

impl Kept {
    fn of(&self) -> Use {
        match self {
            Kept::Edit(_) => Use::Edit,
            Kept::Brief(..) => Use::Brief,
            Kept::Fill(_) => Use::Fill,
        }
    }
}

impl AiLane {
    fn preps(&self) -> MutexGuard<'_, (u64, VecDeque<KeptPrep>)> {
        self.preps.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn keep(&self, doc: &str, revision: u64, ready: Kept) -> String {
        let mut g = self.preps();
        g.0 += 1;
        let id = format!("prep-{}", g.0);
        g.1.push_back(KeptPrep { id: id.clone(), doc: doc.to_owned(), revision, ready });
        while g.1.len() > AI_PREPS_MAX {
            g.1.pop_front();
        }
        id
    }

    /// 꺼낸다. 한 번 보낸 것은 다시 보낼 수 없다.
    fn take(&self, doc: &str, id: &str, by: Use) -> Option<KeptPrep> {
        let mut g = self.preps();
        let at = g.1.iter().position(|p| p.id == id && p.doc == doc && p.ready.of() == by)?;
        g.1.remove(at)
    }

    fn drop_doc(&self, doc: &str) {
        self.preps().1.retain(|p| p.doc != doc);
    }

    fn submit(&self, job: AiJob) -> Result<(), ErrorCode> {
        let mut g = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none() {
            let (tx, rx) = channel::<AiJob>();
            let running = self.running.clone();
            std::thread::Builder::new()
                .name("bitgeul-ai".into())
                .spawn(move || {
                    for job in rx {
                        job();
                    }
                    running.fetch_sub(1, Ordering::SeqCst);
                })
                .map_err(|_| ErrorCode::EngineGone)?;
            self.running.fetch_add(1, Ordering::SeqCst);
            *g = Some(tx);
        }
        g.as_ref().ok_or(ErrorCode::EngineGone)?.send(job).map_err(|_| ErrorCode::EngineGone)
    }

    /// 지금까지의 요청을 그만둔다. 스레드가 이미 많으면 새로 띄우지 않고 지금 스레드의 줄에 이어 세운다.
    fn cancel(&self) {
        let mut g = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        self.cancelled.fetch_max(self.issued.load(Ordering::SeqCst), Ordering::SeqCst);
        if self.running.load(Ordering::SeqCst) < AI_THREADS_MAX {
            *g = None;
        }
    }
}

impl DocManager {
    /// 보낼 것을 짠다(`ai_prepare`). 통신은 없다. 그 문서의 작업 스레드에서 고른 글(또는 요청이 가리키는 문단)을 읽어 가리고, 지시문까지
    /// 짠 것을 들고 있는다. 돌려주는 글이 곧 보낼 글이다. 문서의 글은 바꾸지 않지만 찾기처럼 원본을 지킬 기준을 만든다.
    /// 고칠 수 없는 문서면 `NotEditable`, 고른 글이 모두 잠겼으면 `PartLocked`, 한 번에 보낼 양을 넘으면 `AiTooLong`, 없는 자리나
    /// 보내지 않는 자리(머리말, 각주)를 골랐으면 `BadPosition`. 치는 동안(`typing`) 문서에서 한글을 조합하고 있으면 `AiStale`.
    pub fn ai_prepare(&self, id: &str, ask: AiAsk) -> Result<AiPrepared, ErrorCode> {
        let (revision, made) = self.call(id, None, |reply| Job::AiPrepare { ask, reply })?;
        Ok(match made {
            Err(ai_prep::NotFound { why, word, count }) => AiPrepared::Miss { why, word, count },
            Ok(ai_prep::Prep { ready, kind, confirm, locked, parts, rest }) => AiPrepared::Ready {
                rest,
                locked,
                revision,
                kind,
                chars: parts.iter().map(|p| p.text.chars().count() as u32).sum(),
                parts,
                selection: ready.selection().to_owned(),
                request: ready.request().to_owned(),
                masked: ready.masked() as u32,
                confirm,
                outside: 0,
                prep_id: self.ai.keep(id, revision, Kept::Edit(ready)),
            },
        })
    }

    /// 짜 둔 것을 그대로 보내고 제안을 받는다(`ai_suggest`). AI 스레드에 요청을 넘기고 답을 기다린다. 기다리는 동안 다른 명령
    /// (`doc_edit` 따위)은 막히지 않는다. 짠 뒤 문서가 바뀌었거나, 이미 보냈거나, 오래되어 버린 것이면 아무것도 보내지 않고 `AiStale`.
    /// 그만뒀으면(`ai_cancel`) 답을 버리고 `AiCancelled`, 기다리는 동안 문서가 바뀌었으면 버리고 `AiStale`.
    /// 이 문서의 AI를 껐거나 모두 막았으면 그 까닭(줄을 서 있는 동안 꺼도 보내지 않는다).
    /// 문서가 받지 못할 제안은 여기서 빼고 `dropped`에 센다(`ai_fit`). 남은 것이 없으면 `AiNotFound`.
    pub fn ai_send(
        &self,
        id: &str,
        prep: &str,
        provider: Arc<dyn crate::ai::AiProvider>,
    ) -> Result<crate::ai::SuggestResp, ErrorCode> {
        let h = self.handle(id, None)?;
        let stop = {
            let (ctx, save) = (self.ctx.clone(), h.save.clone());
            move || ctx.ai_stop(&save)
        };
        if let Some(code) = stop() {
            return Err(code);
        }
        // 번호표는 문서에 묻기 **앞에서** 뗀다: 큰 문서의 작업 줄을 기다리는 동안 그만둬도 보내지 않는다.
        let ticket = self.ai.issued.fetch_add(1, Ordering::SeqCst) + 1;
        let cancelled = self.ai.cancelled.clone();
        let Some(KeptPrep { revision, ready: Kept::Edit(ready), .. }) = self.ai.take(id, prep, Use::Edit) else {
            return Err(ErrorCode::AiStale);
        };
        let fresh = self.call(id, None, |reply| Job::AiFit { changes: Vec::new(), revision, reply });
        if cancelled.load(Ordering::SeqCst) >= ticket {
            return Err(ErrorCode::AiCancelled);
        }
        fresh?;
        let (reply, answer) = sync_channel(1);
        self.ai.submit(Box::new(move || {
            let r = if cancelled.load(Ordering::SeqCst) >= ticket {
                Err(ErrorCode::AiCancelled)
            } else if let Some(code) = stop() {
                // 줄을 서 있는 동안 껐다.
                Err(code)
            } else {
                // 제공자의 패닉은 이 요청만 실패로 둔다(스레드는 다음 요청을 받는다).
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| provider.send(&ready)))
                    .unwrap_or(Err(ErrorCode::AiRefused))
            };
            let _ = reply.send(r);
        }))?;
        let r = answer.recv().unwrap_or(Err(ErrorCode::EngineGone));
        if self.ai.cancelled.load(Ordering::SeqCst) >= ticket {
            return Err(ErrorCode::AiCancelled);
        }
        let mut resp = r?;
        let changes = std::mem::take(&mut resp.changes);
        // 처음부터 비었으면 AI가 고칠 것이 없다고 답한 것이다(`note`에 까닭).
        let nothing = changes.is_empty();
        let fit = self.call(id, None, |reply| Job::AiFit { changes, revision, reply });
        if self.ai.cancelled.load(Ordering::SeqCst) >= ticket {
            return Err(ErrorCode::AiCancelled);
        }
        let (kept, left_out) = fit?;
        if kept.is_empty() && !nothing {
            return Err(ErrorCode::AiNotFound);
        }
        resp.changes = kept;
        resp.dropped += left_out;
        Ok(resp)
    }

    /// 받은 공문 정리에 보낼 문서 글 전체를 짠다(`ai_prepare`의 `brief`). 통신은 없고 문서를 바꾸지 않으며 보기만 되는 문서에서도 된다. 돌려주는
    /// 글이 곧 보낼 글이다. 글이 없는 문서면 `Blank`, 한 번에 보낼 양을 넘으면 `AiTooLong`, 문서에서 한글을 조합하고 있으면 `AiStale`.
    pub fn ai_letter(&self, id: &str) -> Result<AiPrepared, ErrorCode> {
        let (revision, made) = self.call(id, None, Job::AiLetter)?;
        Ok(match made {
            Err(ai_prep::NotFound { why, word, count }) => AiPrepared::Miss { why, word, count },
            Ok(ai_prep::Letter { digest, parts, outside }) => AiPrepared::Ready {
                revision,
                kind: AskKind::Brief,
                chars: parts.iter().map(|p| p.text.chars().count() as u32).sum(),
                parts,
                selection: String::new(),
                request: crate::ai::digest::REQUEST.to_owned(),
                masked: digest.masked() as u32,
                locked: 0,
                confirm: true,
                rest: None,
                outside,
                prep_id: self.ai.keep(id, revision, Kept::Brief(digest, outside)),
            },
        })
    }

    /// 양식의 빈칸과, 붙여 넣은 자료(`text`, 비어도 된다)에서 규칙이 찾은 값(`form_read`). 통신은 없고 문서의 글을 바꾸지 않는다. 고칠 수 없는
    /// 문서면 `NotEditable`. 자료는 들고 있지 않는다.
    pub fn form_read(&self, id: &str, text: &str) -> Result<crate::form::FormSheet, ErrorCode> {
        Ok(self.form_sheet(id, text)?.0)
    }

    /// 둘째는 빈칸마다 그 이름이 종이에서 잘 보이지 않는 글인가다.
    fn form_sheet(&self, id: &str, text: &str) -> Result<(crate::form::FormSheet, Vec<bool>), ErrorCode> {
        let text = text.to_owned();
        let (sheet, faint) = self.call(id, None, |reply| Job::FormSheet { text, reply })?;
        Ok((crate::form::FormSheet { doc_id: id.to_owned(), ..sheet }, faint))
    }

    /// 규칙이 채우지 못한 빈칸의 이름과 자료를 짠다(`ai_prepare`의 `fill`). 통신은 없다. 남은 빈칸이 없으면 `Blank`.
    pub fn ai_prepare_fill(&self, id: &str, text: &str) -> Result<AiPrepared, ErrorCode> {
        let (sheet, faint) = self.form_sheet(id, text)?;
        let open: Vec<_> = (0u32..).zip(&sheet.blanks).filter(|(k, _)| sheet.fills.iter().all(|f| f.blank != *k)).collect();
        let filling = match crate::ai::Filling::new(&open, text) {
            Err(ErrorCode::AiNotFound) => return Ok(AiPrepared::Miss { why: crate::ai::ready::MissWhy::Blank, word: None, count: None }),
            filling => filling?,
        };
        let faint = |k: u32| faint.get(k as usize).copied().unwrap_or(false);
        let parts: Vec<_> = filling.parts().into_iter().zip(&open).map(|(p, (k, _))| crate::ai::AiPart { faint: faint(*k), ..p }).collect();
        Ok(AiPrepared::Ready {
            revision: sheet.revision,
            kind: AskKind::Fill,
            chars: parts.iter().map(|p| p.text.chars().count()).chain([filling.material().chars().count()]).sum::<usize>() as u32,
            parts,
            selection: String::new(),
            request: filling.material().to_owned(),
            masked: filling.masked() as u32,
            locked: 0,
            confirm: true,
            rest: None,
            outside: 0,
            prep_id: self.ai.keep(id, sheet.revision, Kept::Fill(filling)),
        })
    }

    /// 짜 둔 것을 그대로 보내고 빈칸의 값을 받는다(`ai_fill`). 빈칸의 번호는 짤 때(`revision`)의 `form_read`와 같다. 짠 뒤에 문서가 바뀌었거나,
    /// 이미 보냈거나, 버린 것이면 `AiStale`, 그만뒀으면(`ai_cancel`) `AiCancelled`. 이 문서의 AI를 껐으면 그 까닭. 기다리는 동안 문서를 고쳐도 된다.
    pub fn ai_fill(&self, id: &str, prep: &str, provider: Arc<dyn crate::ai::AiProvider>) -> Result<(u64, crate::ai::Filled), ErrorCode> {
        let (revision, (), filled) = self.send_kept(id, prep, Use::Fill, &self.fill, |kept| match kept {
            Kept::Fill(f) => Some(((), move || provider.fill(&f))),
            _ => None,
        })?;
        Ok((revision, filled))
    }

    /// 짜 둔 한 벌을 제 차선으로 그대로 보낸다. `run`은 꺼낸 것에서 곁들일 것과 보내는 일을 짓는다. 답을 받은 뒤 문서가 바뀌었는지는 보지 않는다.
    fn send_kept<A, T: Send + 'static, F: FnOnce() -> Result<T, ErrorCode> + Send + 'static>(
        &self,
        id: &str,
        prep: &str,
        by: Use,
        lane: &Lane<T>,
        run: impl FnOnce(Kept) -> Option<(A, F)>,
    ) -> Result<(u64, A, T), ErrorCode> {
        let h = self.handle(id, None)?;
        let stop = {
            let (ctx, save) = (self.ctx.clone(), h.save.clone());
            move || ctx.ai_stop(&save)
        };
        if let Some(code) = stop() {
            return Err(code);
        }
        // 번호표는 문서에 묻기 앞에서 뗀다: 큰 문서의 작업 줄을 기다리는 동안 그만둬도 보내지 않는다.
        let ticket = lane.ticket();
        // 자리를 먼저 잡는다. 도는 것이 있어 보내지 못한 것을 보낸 것으로 치지 않는다.
        let busy = lane.claim()?;
        let kept = self.ai.take(id, prep, by).ok_or(ErrorCode::AiStale)?;
        let revision = kept.revision;
        let (aside, ask) = run(kept.ready).ok_or(ErrorCode::AiStale)?;
        self.call(id, None, |reply| Job::AiFresh { revision, reply })?;
        let got = lane.run_in(busy, ticket, move || match stop() {
            // 문서에 묻는 동안 껐다.
            Some(code) => Err(code),
            None => ask(),
        })?;
        Ok((revision, aside, got))
    }

    /// 짜 둔 공문 한 벌을 그대로 보내고 할 일과 근거를 받는다(`ai_brief`). 기다리는 동안 문서를 고쳐도 되고, 답의 자리는 읽은 때(`revision`)의
    /// 것이다. 짠 뒤 문서가 바뀌었거나, 이미 보냈거나, 버린 것이면 아무것도 보내지 않고 `AiStale`. 이 문서의 AI를 껐으면 그 까닭, 앞서 보낸
    /// 것이 아직 돌고 있으면 `AiBusy`(짜 둔 것은 그대로 남아 다시 보낼 수 있다), 그만뒀으면 `AiCancelled`.
    pub fn ai_brief(&self, id: &str, prep: &str, provider: Arc<dyn crate::ai::AiProvider>) -> Result<crate::ai::DocBrief, ErrorCode> {
        let (revision, outside, found) = self.send_kept(id, prep, Use::Brief, &self.brief, |kept| match kept {
            Kept::Brief(digest, outside) => Some((outside, move || provider.digest(&digest))),
            _ => None,
        })?;
        Ok(crate::ai::DocBrief { doc_id: id.to_owned(), revision, found, outside })
    }

    /// 진행 중이거나 줄에 선 고치기 요청을 모두 그만둔다(`ai_cancel`). 연결은 끊지 못해도 답은 버린다. 녹음 요약은 그대로 둔다.
    pub fn ai_cancel(&self) {
        self.ai.cancel();
    }
}

// ---- U2: 새 버전으로 다시 켠 뒤 열 문서 ----

impl DocManager {
    /// 화면의 탭 차례대로 (문서, 보던 쪽)을 받아 `reopen.json`에 적는다. 이름 없는 문서·열지 못한 문서·모르는 번호는 뺀다.
    pub fn remember_tabs(&self, tabs: &[(String, u32)], active: Option<&str>, settled: bool) -> Result<(), ErrorCode> {
        let mut list = Vec::new();
        let mut at = None;
        {
            let inner = self.lock();
            for (id, page) in tabs {
                let Some(e) = inner.docs.iter().find(|e| e.id == *id) else { continue };
                if matches!(e.shared.phase(), Phase::Failed(_)) {
                    continue;
                }
                let g = e.save.lock();
                let Some(loc) = g.location.as_ref().filter(|_| g.untitled.is_none()) else { continue };
                if active == Some(id.as_str()) {
                    at = Some(list.len());
                }
                list.push((loc.canonical.clone(), *page));
            }
        }
        // 적는 동안 잠금을 쥔다: 모두 제거가 그 사이에 지우지 않게.
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if self.forgets_tabs() {
            return Ok(());
        }
        // 이번에 열린 것은 더 남겨 둘 것이 아니다(닫으면 목록에서 빠진다).
        held.retain(|h| !list.iter().any(|t| t.0 == h.path));
        crate::update::reopen::save_tabs(&self.ctx.cfg.data_dir, &list, at, &held, settled)
    }

    /// 모두 제거: 남겨 둔 것을 잊고, 문서를 새로 열 때까지 탭 목록을 적지 않는다.
    pub(crate) fn forget_tabs(&self) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.clear();
        self.forgotten.store(true, Ordering::SeqCst);
    }

    /// 모두 제거: 끈 기록의 파일을 지운 뒤에 부른다. 지우기 전에 알던 것을 이어 쓰면, 새로 끈 문서까지 다음에 읽지 못한다.
    pub(crate) fn forget_ai_off(&self) {
        self.ctx.ai_off.forget();
    }

    pub(crate) fn forgets_tabs(&self) -> bool {
        self.forgotten.load(Ordering::SeqCst)
    }

    /// 지난번에 열어 둔 문서를 연다(실행마다 한 번). 옮겨지거나 지워진 파일은 빠지고, 하나를 열지 못해도 나머지는 연다.
    /// 돌려주는 것은 (요약, 보던 쪽)의 차례와 보고 있던 문서.
    pub fn restore_tabs(&self) -> (Vec<(DocSummary, u32)>, Option<String>, u32) {
        if self.restored.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return (Vec::new(), None, 0);
        }
        let taken = crate::update::reopen::take(&self.ctx.cfg.data_dir);
        let docs: Vec<(DocSummary, u32)> = taken.tabs.iter().map(|(p, page)| (self.open_path(p), *page)).collect();
        let active = taken.active.and_then(|i| docs.get(i)).map(|d| d.0.doc_id.clone());
        let waiting = taken.held.len() as u32;
        *self.held.lock().unwrap_or_else(|e| e.into_inner()) = taken.held;
        (docs, active, waiting)
    }

    /// 정상으로 끝난다(`reopen::rest`).
    pub fn session_clean_exit(&self) {
        if self.forgets_tabs() {
            return;
        }
        crate::update::reopen::rest(&self.ctx.cfg.data_dir);
    }

    /// 개발 서버의 다시 켜기 흉내: 다음 `restore_tabs`가 다시 되살린다.
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn forget_restored_for_test(&self) {
        self.restored.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// 열린 문서의 파일 자리(연 차례). 이름 없는 문서(다음 시작이 되살린다), 열지 못한 문서, 자리가 없는 문서는 뺀다.
    pub(crate) fn open_files(&self) -> Vec<PathBuf> {
        let inner = self.lock();
        let open = inner.docs.iter().filter(|e| !matches!(e.shared.phase(), Phase::Failed(_)));
        open.filter_map(|e| {
            let g = e.save.lock();
            if g.untitled.is_some() {
                return None;
            }
            g.location.as_ref().map(|l| l.canonical.clone())
        })
        .collect()
    }
}
