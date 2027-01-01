//! 자동 업데이트: 새 버전 목록 확인 → 받기 → 깔기(`update_status`·`update_check`·`update_auto`·`update_install`).
//!
//! - 열쇠·목록 꼴은 [`manifest`], 까는 일은 [`install`], 맥에서 새 판에 API 키 넘기기는 [`handover`], 켬·끔은 [`settings`], 다시 열
//!   문서는 [`reopen`].
//! - 새 판으로 처음 켜면 그 실행 동안 [`UpdateStatus::arrived`]에 바뀐 것을 담는다([`arrive`]).
//! - **무엇을 받을지는 서명이 맞은 목록만 정한다.** 목록의 버전이 지금보다 높고(semver) 이 판의 갈래가 있을 때만 그 파일을
//!   받고, 크기와 SHA-256이 목록과 같을 때만 [`UpdatePhase::Ready`]가 된다. 틀리면 받은 것을 지운다. 확인을 끄는 길은 없다.
//! - 나가는 길은 `net::get_to_file`뿐이고 허용 목록은 일마다 따로다([`Source`]). 주소만 부른다(버전·운영체제·식별 값 없음).
//! - 받는 곳: `<cache_dir>/updates/<이름>.<번호>.part`(0600) → 크기·SHA-256 확인 → `<cache_dir>/updates/<이름>`.
//!   그 이름의 파일이 이미 있으면 받지 않고 SHA만 본다(지난번에 받아 두고 끈 것). 옛 버전 파일은 지운다.
//! - 확인·받기는 스레드 하나가 뒤에서 하고, 상태는 [`Updater`]가 쥔다(설정을 복제해도 나눠 쓴다).
//! - 저절로 확인하는 때는 앱이 정한다([`auto_check`]를 앱만 부른다). 핵심부 스스로는 나가지 않는다.
//! - 답·오류·이벤트에 경로가 없다.

pub mod handover;
pub mod install;
pub mod manifest;
mod notes;
pub mod reopen;
pub mod settings;
#[cfg(any(test, feature = "testkit"))]
pub mod testsign;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use semver::Version;
use serde::Serialize;

use crate::config::CoreConfig;
use crate::fsio;
use crate::net::{self, FetchLimits, NetError, NetPolicy};
use crate::protocol::ErrorCode;
use crate::session::DocManager;
use crate::stt::model::create_stage;
use install::{matches_entry, Install, Target};
use manifest::{FileEntry, Manifest, PublicKey, MAX_LATEST_BYTES};

/// 캐시 폴더 아래 받은 설치 파일을 두는 폴더(모두 제거: `wipe::CACHE_ENTRIES`의 `updates`).
pub const DIR_NAME: &str = "updates";
/// 저절로 확인하는 간격.
pub const AUTO_EVERY: Duration = Duration::from_secs(3 * 60 * 60);

/// 맥의 응용 프로그램 폴더.
const APPLICATIONS: &str = "/Applications";
const LATEST_URL: &str = "https://raw.githubusercontent.com/doguri25/hwpro/updates/latest.json";
const DOWNLOAD_BASE: &str = "https://github.com/doguri25/hwpro/releases/download";
/// 목록을 읽을 때 나갈 수 있는 곳.
const LATEST_HOSTS: &[&str] = &["raw.githubusercontent.com"];
/// 파일을 받을 때 나갈 수 있는 곳(`github.com`이 뒤의 둘 가운데 하나로 넘겨 보낸다).
const FILE_HOSTS: &[&str] = &["github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com"];

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
/// 깔기 앞에 열린 문서의 저장을 기다리는 한도.
const FLUSH_WAIT: Duration = Duration::from_secs(60);
/// 받는 중 진행 알림의 간격.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// 어디서 받는가.
#[derive(Debug, Clone)]
pub struct Source {
    latest_url: String,
    download_base: String,
    latest_policy: NetPolicy,
    file_policy: NetPolicy,
}

impl Source {
    /// 저장소의 `updates` 가지(목록)와 Release(파일).
    pub fn github() -> Source {
        Source {
            latest_url: LATEST_URL.to_owned(),
            download_base: DOWNLOAD_BASE.to_owned(),
            latest_policy: NetPolicy::for_hosts(LATEST_HOSTS),
            file_policy: NetPolicy::for_hosts(FILE_HOSTS),
        }
    }

    /// 시험용 가짜 서버 `http://127.0.0.1:<포트>`: 목록은 `/latest.json`, 파일은 `/download/v<버전>/<이름>`.
    /// 허용 목록은 앱과 같고 그 서버만 더한다.
    #[cfg(feature = "testkit")]
    pub fn test_server(base: &str) -> Option<Source> {
        let s = Source::github();
        Some(Source {
            latest_url: format!("{base}/latest.json"),
            download_base: format!("{base}/download"),
            latest_policy: s.latest_policy.plus_test_base(base)?,
            file_policy: s.file_policy.plus_test_base(base)?,
        })
    }

    fn file_url(&self, version: &Version, name: &str) -> String {
        format!("{}/v{version}/{name}", self.download_base)
    }
}

/// 이 판이 업데이트를 받는 데 필요한 것. `CoreConfig::update`에 앱만 넣는다. 없으면 업데이트 기능이 꺼져 있다(`off`).
#[derive(Debug, Clone)]
pub struct UpdateConfig {
    target: Target,
    /// 지금 도는 실행 파일(맥에서 바꿀 앱 폴더를 찾는다).
    exe: PathBuf,
    current: Version,
    keys: Vec<PublicKey>,
    source: Source,
    /// 맥의 응용 프로그램 폴더([`relocate`]가 넣는 곳).
    apps: PathBuf,
    /// 화면 시험용(개발 서버의 `BITGEUL_UPDATE_FAKE=1`): 나가지도 깔지도 않고 단계만 흉내 낸다.
    #[cfg(any(test, feature = "testkit"))]
    fake: bool,
}

impl UpdateConfig {
    /// 열쇠가 없으면 `None`(확인할 수 없는 업데이트는 받지 않는다).
    pub fn new(target: Target, exe: PathBuf, current: Version, keys: Vec<PublicKey>, source: Source) -> Option<Self> {
        (!keys.is_empty()).then(|| UpdateConfig {
            target,
            exe,
            current,
            keys,
            source,
            apps: APPLICATIONS.into(),
            #[cfg(any(test, feature = "testkit"))]
            fake: false,
        })
    }

    /// 묶을 때 넣은 갈래(`BITGEUL_UPDATE_TARGET`)와 `keys.txt`로 만든다. 갈래가 없거나(개발 빌드) 열쇠가 없으면 `None`.
    pub fn from_build(exe: PathBuf) -> Option<Self> {
        let target = Target::parse(option_env!("BITGEUL_UPDATE_TARGET")?)?;
        let current = Version::parse(&crate::app_info().version).ok()?;
        Self::new(target, exe, current, manifest::parse_keys(include_str!("keys.txt")), Source::github())
    }

    /// 개발 서버의 가짜: 확인하면 곧바로 `9.9.9`가 준비되고, 깔기는 늘 성공한다. 네트워크·바깥 프로그램을 쓰지 않는다.
    #[cfg(any(test, feature = "testkit"))]
    pub fn fake() -> Self {
        UpdateConfig {
            target: Target::Ubuntu2404Amd64,
            exe: PathBuf::new(),
            current: Version::parse(&crate::app_info().version).unwrap_or(Version::new(0, 1, 0)),
            keys: Vec::new(),
            source: Source::github(),
            apps: APPLICATIONS.into(),
            fake: true,
        }
    }

    /// 응용 프로그램 폴더를 바꾼다(시험은 진짜 폴더에 넣지 않는다).
    #[cfg(any(test, feature = "testkit"))]
    pub fn with_apps(self, apps: PathBuf) -> Self {
        UpdateConfig { apps, ..self }
    }

    #[cfg(any(test, feature = "testkit"))]
    fn is_fake(&self) -> bool {
        self.fake
    }

    #[cfg(not(any(test, feature = "testkit")))]
    fn is_fake(&self) -> bool {
        false
    }
}

/// 업데이트의 단계.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdatePhase {
    /// 이 판은 업데이트를 받지 못한다(개발 빌드, 공개 열쇠 없음).
    Off,
    Idle,
    Checking,
    Downloading,
    /// 받아서 확인까지 끝났다.
    Ready,
    Installing,
    /// 깔았다. 다시 켜면 새 버전이다.
    Installed,
}

/// `update_*` 명령의 답이자 `bitgeul://update`의 내용. 경로가 없다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub phase: UpdatePhase,
    pub current: String,
    /// 받는 중이거나 받아 둔 새 버전. 없으면 `null`.
    pub latest: Option<String>,
    pub notes: Vec<String>,
    pub received: u64,
    pub bytes: u64,
    /// 자동 업데이트를 켰는가(`settings.json`).
    pub auto: bool,
    /// 이번에 켠 뒤 마지막으로 확인을 마친 때(밀리초).
    pub checked_at: Option<u64>,
    /// 마지막 확인·받기·설치가 실패한 까닭. 새로 시작하면 지운다.
    pub error: Option<ErrorCode>,
    /// 이번에 켜면서 새 판으로 바뀌었으면 바뀐 것. 아니면 `null`.
    pub arrived: Option<Arrived>,
    /// 맥에서 새 버전을 깔 수 없는 자리의 앱이다(dmg 안, 내려받은 뒤 옮기지 않고 연 것). 이 실행이 끝날 때까지 바뀌지 않는다.
    pub misplaced: bool,
}

/// 새 판으로 바뀐 것을 알릴 때의 내용. 버전은 [`UpdateStatus::current`]다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Arrived {
    pub notes: Vec<String>,
}

/// 받을 것 하나(서명이 맞은 목록에서 이 판의 갈래만 뽑은 것).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Offer {
    version: Version,
    notes: Vec<String>,
    file: FileEntry,
}

/// 확인·받기 하나의 나눠 쓰는 상태.
#[derive(Debug, Default)]
struct Job {
    /// 단계 파일 이름을 가르는 번호(그만두게 한 받기가 아직 쓰는 중이어도 새 받기와 겹치지 않게).
    seq: u64,
    /// 저절로 하는 확인. 이미 받아 둔 것이 있으면 `ready`를 그대로 보인다(알약이 깜박이지 않게).
    quiet: AtomicBool,
    received: AtomicU64,
    cancel: AtomicBool,
    done: AtomicBool,
}

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
enum Installing {
    #[default]
    No,
    Now,
    Done,
}

#[derive(Debug, Default)]
struct State {
    job: Option<Arc<Job>>,
    /// 지금 받는 것(`job`이 목록을 읽고 난 뒤).
    downloading: Option<Offer>,
    /// 그만두게 했지만 아직 끝나지 않은 것(끝나기를 기다리는 데만 쓴다).
    stopping: Vec<Arc<Job>>,
    /// 받아서 확인까지 끝난 것.
    ready: Option<Offer>,
    installing: Installing,
    checked_at: Option<u64>,
    error: Option<ErrorCode>,
    next_seq: u64,
    /// 모두 제거를 한 뒤: 이번 실행 동안 저절로 확인하지 않는다.
    paused: bool,
    /// 켠 판을 견주었다(한 실행에 한 번).
    compared: bool,
    arrived: Option<Arrived>,
    /// 응용 프로그램 폴더로 옮기는 중.
    moving: bool,
    /// 옮겨 넣은 앱의 실행 파일. 다시 켤 때 이것을 연다.
    moved: Option<PathBuf>,
    #[cfg(any(test, feature = "testkit"))]
    fake_misplaced: bool,
}

impl State {
    /// 앱 폴더나 꾸러미를 바꾸는 중이라 끊으면 안 되는가.
    fn busy(&self) -> bool {
        self.installing == Installing::Now || self.moving
    }
}

type Listener = Box<dyn Fn(&UpdateStatus) + Send + Sync>;
type BeforeSwap = Box<dyn Fn() + Send + Sync>;

/// 업데이트 상태(`CoreConfig::updater`). 확인·받기는 한 번에 하나.
#[derive(Default)]
pub struct Updater {
    state: Mutex<State>,
    /// `installing`이나 `moving`이 바뀌면 깨운다.
    changed: Condvar,
    listener: Mutex<Option<Listener>>,
    before_swap: Mutex<Option<BeforeSwap>>,
}

impl std::fmt::Debug for Updater {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updater").field("state", &*self.lock()).finish_non_exhaustive()
    }
}

/// 확인·받기 한 번의 끝.
enum Outcome {
    /// 새것이 없다.
    UpToDate,
    Ready(Offer),
    Cancelled,
    Failed(ErrorCode),
}

impl Updater {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 상태가 바뀔 때마다(받는 중에는 [`PROGRESS_EVERY`]마다) 부를 것을 정한다. 부르는 스레드는 정해져 있지 않다.
    /// 안에서 이 모듈의 함수를 부르지 않는다(알림 차례를 지키려고 잠금을 쥔 채 부른다).
    pub fn set_listener(&self, f: impl Fn(&UpdateStatus) + Send + Sync + 'static) {
        *self.listener.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(f));
    }

    /// 켜 둔 앱을 새 판으로 바꾸기 바로 앞에 할 일을 정한다([`install`]이 부르고, 끌 때는 부르지 않는다).
    pub fn set_before_swap(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.before_swap.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(f));
    }

    fn before_swap(&self) {
        if let Some(f) = &*self.before_swap.lock().unwrap_or_else(|e| e.into_inner()) {
            f();
        }
    }

    /// 지금 상태를 알린다. 잠금 안에서 상태를 읽으므로 알림은 바뀐 차례대로 간다.
    fn notify(&self, cfg: &CoreConfig) {
        if let Some(f) = &*self.listener.lock().unwrap_or_else(|e| e.into_inner()) {
            f(&status(cfg));
        }
    }

    /// 확인·받기를 그만두게 한다(기다리지 않는다). 받던 단계 파일은 그 스레드가 지운다.
    fn cancel(st: &mut State) {
        st.downloading = None;
        if let Some(j) = st.job.take() {
            j.cancel.store(true, Ordering::SeqCst);
            st.stopping.push(j);
        }
    }

    /// 그만두게 한 것이 모두 끝나기를 `wait`까지 기다린다.
    fn wait_stopped(&self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        loop {
            {
                let mut st = self.lock();
                st.stopping.retain(|j| !j.done.load(Ordering::SeqCst));
                if st.stopping.is_empty() {
                    return true;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// 지금 상태.
pub fn status(cfg: &CoreConfig) -> UpdateStatus {
    let auto = settings::auto_update(&cfg.data_dir);
    let Some(u) = &cfg.update else {
        return UpdateStatus {
            phase: UpdatePhase::Off,
            current: crate::app_info().version,
            latest: None,
            notes: Vec::new(),
            received: 0,
            bytes: 0,
            auto,
            checked_at: None,
            error: None,
            arrived: None,
            misplaced: false,
        };
    };
    let st = cfg.updater.lock();
    let quiet = |j: &Job| j.quiet.load(Ordering::SeqCst) && st.ready.is_some();
    let (phase, offer) = match (&st.job, st.installing) {
        (_, Installing::Done) => (UpdatePhase::Installed, &st.ready),
        (_, Installing::Now) => (UpdatePhase::Installing, &st.ready),
        (Some(j), _) if !quiet(j) && st.downloading.is_some() => (UpdatePhase::Downloading, &st.downloading),
        (Some(j), _) if !quiet(j) => (UpdatePhase::Checking, &st.ready),
        _ if st.ready.is_some() => (UpdatePhase::Ready, &st.ready),
        _ => (UpdatePhase::Idle, &None),
    };
    let bytes = offer.as_ref().map_or(0, |o| o.file.bytes);
    UpdateStatus {
        phase,
        current: u.current.to_string(),
        latest: offer.as_ref().map(|o| o.version.to_string()),
        notes: offer.as_ref().map(|o| o.notes.clone()).unwrap_or_default(),
        received: match (&st.job, phase) {
            (Some(j), UpdatePhase::Downloading) => j.received.load(Ordering::Relaxed),
            _ => bytes,
        },
        bytes,
        auto,
        checked_at: st.checked_at,
        error: st.error,
        arrived: st.arrived.clone(),
        misplaced: misplaced(u, &st),
    }
}

/// 업데이트할 수 없는 자리의 맥 앱인가.
/// 업데이트할 수 없는 자리의 앱인가([`UpdateStatus::misplaced`]). 업데이트를 받지 않는 판은 거짓.
pub(crate) fn is_misplaced(cfg: &CoreConfig) -> bool {
    cfg.update.as_ref().is_some_and(|u| misplaced(u, &cfg.updater.lock()))
}

fn misplaced(u: &UpdateConfig, st: &State) -> bool {
    #[cfg(any(test, feature = "testkit"))]
    if u.is_fake() {
        return st.fake_misplaced;
    }
    let _ = st;
    install::misplaced(u.target, &u.exe)
}

/// 앱을 켤 때 한 번(`DocManager`를 만들 때): 지난번에 켠 판보다 높으면 "바뀌었다"고 담고, 지금 판을 적는다.
/// `used_before`는 이 데이터 폴더를 전에 쓴 적이 있는가(켜기 전에 표식이 있었는가)다. `lastVersion`이 없던
/// 데모 4까지와 처음 깐 것을 가른다. 업데이트를 받지 않는 판은 아무것도 하지 않고, 개발 서버의 가짜도 그렇다.
pub(crate) fn arrive(cfg: &CoreConfig, used_before: bool) {
    let Some(u) = cfg.update.as_ref().filter(|u| !u.is_fake()) else { return };
    let mut st = cfg.updater.lock();
    if std::mem::replace(&mut st.compared, true) {
        return;
    }
    if settings::record_version(&cfg.data_dir, &u.current, used_before) {
        st.arrived = Some(Arrived { notes: notes::current() });
    }
}

/// 화면 시험용(개발 서버의 가짜): 받거나 깐 것이 없는 처음 상태로 되돌리고(장면끼리 상태를 나눠 쓴다),
/// `arrived`면 "새 버전으로 바뀌었습니다"를, `misplaced`면 "응용 프로그램으로 옮기기"를 켠다.
#[cfg(any(test, feature = "testkit"))]
pub fn fake_reset(cfg: &CoreConfig, arrived: bool, misplaced: bool) {
    if !cfg.update.as_ref().is_some_and(UpdateConfig::is_fake) {
        return;
    }
    {
        let mut st = cfg.updater.lock();
        st.ready = None;
        st.installing = Installing::No;
        st.checked_at = None;
        st.error = None;
        st.arrived = arrived.then(|| Arrived { notes: notes::current() });
        st.fake_misplaced = misplaced;
        st.moved = None;
    }
    cfg.updater.notify(cfg);
}

/// 사람이 누른 확인(`update_check`). 뒤에서 돌고 곧바로 답한다. 새것이 있으면 받기까지 이어 간다.
/// 이미 확인·받기·깔기 중이거나 다 깔았으면 그대로 둔다.
pub fn check(cfg: &CoreConfig) -> UpdateStatus {
    start(cfg, false);
    status(cfg)
}

/// 저절로 하는 확인. 자동 업데이트를 껐거나 모두 제거를 한 뒤, 받아도 깔 수 없는 자리의 앱이면 하지 않는다. 시작했으면 참.
pub fn auto_check(cfg: &CoreConfig) -> bool {
    let here = |u| !misplaced(u, &cfg.updater.lock());
    cfg.update.as_ref().is_some_and(here) && settings::auto_update(&cfg.data_dir) && start(cfg, true)
}

/// 저절로 확인할 때가 됐는가. `last`는 지난번에 시작한 때, `now`와 함께 벽시계의 밀리초다
/// (잠자기 동안에도 흐르고, 시계를 뒤로 돌렸으면 다시 확인한다).
pub fn auto_due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|t| now < t || now - t >= AUTO_EVERY.as_millis() as u64)
}

/// 자동 업데이트를 켜거나 끈다(`update_auto`). 끄면 하던 확인·받기도 그만둔다. 이미 받아 둔 것은 그대로 둔다.
pub fn set_auto(cfg: &CoreConfig, on: bool) -> Result<UpdateStatus, ErrorCode> {
    settings::set_auto_update(&cfg.data_dir, on)?;
    if !on {
        Updater::cancel(&mut cfg.updater.lock());
    }
    cfg.updater.notify(cfg);
    Ok(status(cfg))
}

/// 하던 확인·받기를 그만두게 하고 끝나기를 `wait`까지 기다린다(앱을 끌 때).
pub fn stop(cfg: &CoreConfig, wait: Duration) {
    Updater::cancel(&mut cfg.updater.lock());
    cfg.updater.wait_stopped(wait);
}

/// 모두 제거 앞에: 하던 일을 그만두고 받아 둔 것을 잊는다. 이번 실행 동안 저절로 확인하지 않는다.
/// 까는 중이거나 옮기는 중이면 거짓(지우지 못한다).
pub(crate) fn stop_for_wipe(cfg: &CoreConfig, wait: Duration) -> bool {
    {
        let mut st = cfg.updater.lock();
        if st.busy() {
            return false;
        }
        Updater::cancel(&mut st);
        st.paused = true;
        st.error = None;
        if st.installing == Installing::No {
            st.ready = None;
        }
    }
    cfg.updater.wait_stopped(wait);
    cfg.updater.notify(cfg);
    true
}

/// 확인을 시작한다. 시작했으면(사람이 누른 확인이 저절로 하던 확인을 이어받은 것 포함) 참.
fn start(cfg: &CoreConfig, quiet: bool) -> bool {
    let Some(u) = &cfg.update else { return false };
    let job = {
        let mut st = cfg.updater.lock();
        if st.installing != Installing::No || (quiet && st.paused) {
            return false;
        }
        if let Some(j) = &st.job {
            // 저절로 확인하던 중에 사람이 눌렀으면 그 확인을 보이게 바꾼다.
            if !quiet {
                j.quiet.store(false, Ordering::SeqCst);
            }
            return !quiet;
        }
        st.next_seq += 1;
        let job = Arc::new(Job { seq: st.next_seq, quiet: AtomicBool::new(quiet), ..Job::default() });
        st.job = Some(job.clone());
        st.downloading = None;
        st.error = None;
        job
    };
    if u.is_fake() {
        let file = FileEntry { name: "fake.deb".into(), bytes: 1_000_000, sha256: String::new() };
        let notes = vec!["화면 시험용 가짜 업데이트입니다.".to_owned()];
        cfg.updater.lock().checked_at = Some(cfg.clock.now_ms());
        finish(cfg, &job, Outcome::Ready(Offer { version: Version::new(9, 9, 9), notes, file }));
        return true;
    }
    cfg.updater.notify(cfg);
    let (cfg2, u2, job2) = (cfg.clone(), u.clone(), job.clone());
    let spawned = std::thread::Builder::new().name("bitgeul-update".into()).spawn(move || {
        let out = run(&cfg2, &u2, &job2);
        finish(&cfg2, &job2, out);
    });
    if spawned.is_err() {
        finish(cfg, &job, Outcome::Failed(ErrorCode::UpdateFailed));
    }
    true
}

/// 확인·받기가 끝났다. 그만두게 한 것이면 상태를 바꾸지 않는다.
fn finish(cfg: &CoreConfig, job: &Arc<Job>, out: Outcome) {
    {
        let mut st = cfg.updater.lock();
        if st.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, job)) {
            st.job = None;
            st.downloading = None;
            match out {
                Outcome::Ready(offer) => st.ready = Some(offer),
                Outcome::UpToDate => st.ready = None,
                Outcome::Failed(code) => st.error = Some(code),
                Outcome::Cancelled => {}
            }
        }
        job.done.store(true, Ordering::SeqCst);
        st.stopping.retain(|j| !j.done.load(Ordering::SeqCst));
    }
    cfg.updater.notify(cfg);
}

fn updates_dir(cfg: &CoreConfig) -> PathBuf {
    cfg.cache_dir.join(DIR_NAME)
}

/// `updates/` 바로 아래에서 `keep`에 없는 파일을 지운다(옛 버전, 꺼졌을 때 남은 단계 파일). 폴더는 건드리지 않는다.
fn remove_others(dir: &Path, keep: &[&str]) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let kept = e.file_name().to_str().is_some_and(|n| keep.contains(&n));
        if !kept && e.file_type().is_ok_and(|t| !t.is_dir()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// 네트워크 실패를 화면의 코드로. 목록 밖으로 넘겨 보내거나 한도보다 큰 것은 우리가 올린 것이 아니다.
fn net_code(e: NetError) -> ErrorCode {
    match e {
        NetError::Offline | NetError::Timeout => ErrorCode::UpdateOffline,
        NetError::Forbidden | NetError::TooLarge => ErrorCode::UpdateRejected,
        NetError::Failed | NetError::NoResume | NetError::Sink | NetError::Redirects => ErrorCode::UpdateFailed,
    }
}

fn limits(max_bytes: u64) -> FetchLimits {
    FetchLimits { max_bytes, connect_timeout: CONNECT_TIMEOUT, stall_timeout: STALL_TIMEOUT }
}

/// 목록에서 이 판이 받을 것. 버전이 높지 않거나 이 갈래의 파일이 없으면 `Ok(None)`.
fn pick(u: &UpdateConfig, m: Manifest) -> Result<Option<Offer>, ErrorCode> {
    if m.version.cmp_precedence(&u.current).is_le() {
        return Ok(None);
    }
    let Manifest { version, notes, mut files, .. } = m;
    let Some(file) = files.remove(u.target.name()) else { return Ok(None) };
    if !file.name.ends_with(u.target.suffix()) {
        return Err(ErrorCode::UpdateRejected);
    }
    Ok(Some(Offer { version, notes, file }))
}

/// 확인·받기 한 번(뒤 스레드).
fn run(cfg: &CoreConfig, u: &UpdateConfig, job: &Arc<Job>) -> Outcome {
    let cancelled = || job.cancel.load(Ordering::SeqCst);
    let mut latest = Vec::new();
    let got = net::get_to_file(&u.source.latest_policy, &u.source.latest_url, &mut latest, 0, limits(MAX_LATEST_BYTES), &mut |_| {
        !cancelled()
    });
    if cancelled() {
        return Outcome::Cancelled;
    }
    if let Err(e) = got {
        return Outcome::Failed(net_code(e));
    }
    let offer = match manifest::parse_latest(&latest, &u.keys) {
        Ok(m) => pick(u, m),
        Err(why) => {
            eprintln!("빛글: 업데이트 목록을 받아들이지 않음: {}", why.0);
            Err(ErrorCode::UpdateRejected)
        }
    };
    let offer = match offer {
        Ok(o) => o,
        Err(code) => return Outcome::Failed(code),
    };
    let dir = updates_dir(cfg);
    // 이미 받아 둔 파일이면 SHA만 본다(잠금 밖에서 읽는다).
    let have = offer.as_ref().is_some_and(|o| matches_entry(&dir.join(&o.file.name), &o.file, &cancelled));
    {
        // 상태와 파일을 잠금 안에서 함께 바꾼다(그만두게 한 뒤에는 아무것도 바꾸지 않는다).
        let mut st = cfg.updater.lock();
        if cancelled() {
            return Outcome::Cancelled;
        }
        st.checked_at = Some(cfg.clock.now_ms());
        let Some(offer) = &offer else {
            st.ready = None;
            remove_others(&dir, &[]);
            return Outcome::UpToDate;
        };
        if have {
            remove_others(&dir, &[&offer.file.name]);
            st.ready = Some(offer.clone());
            return Outcome::Ready(offer.clone());
        }
        // 앞서 받아 둔 것은 새것을 다 받을 때까지 남긴다.
        let keep: Vec<&str> = st.ready.iter().map(|r| r.file.name.as_str()).collect();
        remove_others(&dir, &keep);
        st.downloading = Some(offer.clone());
    }
    let Some(offer) = offer else { return Outcome::UpToDate };
    cfg.updater.notify(cfg);
    match fetch(cfg, u, job, &dir, &offer) {
        Ok(()) => Outcome::Ready(offer),
        Err(None) => Outcome::Cancelled,
        Err(Some(code)) => Outcome::Failed(code),
    }
}

/// 설치 파일 하나를 받아 확인하고 제자리에 둔다. 그만두게 했으면 `Err(None)`. 실패하면 단계 파일을 지운다.
fn fetch(cfg: &CoreConfig, u: &UpdateConfig, job: &Job, dir: &Path, offer: &Offer) -> Result<(), Option<ErrorCode>> {
    let cancelled = || job.cancel.load(Ordering::SeqCst);
    fsio::ensure_private_dir(dir).map_err(|_| Some(ErrorCode::UpdateFailed))?;
    let stage = dir.join(format!("{}.{}.part", offer.file.name, job.seq));
    let done = (|| {
        let mut out = create_stage(&stage).map_err(|_| ErrorCode::UpdateFailed)?;
        let mut told = Instant::now();
        let url = u.source.file_url(&offer.version, &offer.file.name);
        net::get_to_file(&u.source.file_policy, &url, &mut out, 0, limits(offer.file.bytes), &mut |n| {
            job.received.store(n, Ordering::Relaxed);
            if told.elapsed() >= PROGRESS_EVERY {
                told = Instant::now();
                cfg.updater.notify(cfg);
            }
            !cancelled()
        })
        .map_err(net_code)?;
        out.flush().and_then(|()| out.sync_all()).map_err(|_| ErrorCode::UpdateFailed)?;
        drop(out);
        // 디스크에 놓인 것을 다시 읽어 맞춘다.
        if !matches_entry(&stage, &offer.file, &cancelled) {
            return Err(ErrorCode::UpdateRejected);
        }
        // 옮겨 넣기는 상태 잠금 안에서: 그만두게 한 뒤에는 제자리에 아무것도 놓지 않고, 놓은 파일과 `ready`가 어긋나지 않는다.
        let mut st = cfg.updater.lock();
        if cancelled() {
            return Err(ErrorCode::UpdateCancelled);
        }
        std::fs::rename(&stage, dir.join(&offer.file.name)).map_err(|_| ErrorCode::UpdateFailed)?;
        remove_others(dir, &[&offer.file.name]);
        st.ready = Some(offer.clone());
        Ok(())
    })();
    done.map_err(|code| {
        let _ = std::fs::remove_file(&stage);
        (!cancelled()).then_some(code)
    })
}

/// 받아 둔 것을 깐다(`update_install`). 끝날 때까지 돌아오지 않는다(우분투는 암호 창을 기다린다).
///
/// 녹음 중이면 `UPDATE_BUSY`(까는 동안에는 새 녹음도 막는다). 열린 문서를 모두 저장한 뒤 깔고, 성공하면 열린 문서의 경로를
/// `reopen.json`에 남긴다. 실패하면 오류로 답하고 상태의 `error`에도 남긴다 — 받은 파일이 틀렸으면 지우고 `idle`, 아니면
/// `ready`로 돌아간다. 이미 깔았거나 까는 중이면 지금 상태만 준다.
pub fn install(cfg: &CoreConfig, docs: &DocManager) -> Result<UpdateStatus, ErrorCode> {
    let Some(u) = &cfg.update else { return Err(ErrorCode::UpdateFailed) };
    // `_hold`가 떨어질 때까지 새 녹음을 막는다.
    let (offer, _hold) = {
        let mut st = cfg.updater.lock();
        if st.installing != Installing::No {
            drop(st);
            return Ok(status(cfg));
        }
        let hold = cfg.recorder.hold_start().ok_or(ErrorCode::UpdateBusy)?;
        let Some(offer) = st.ready.clone() else { return Err(ErrorCode::UpdateFailed) };
        Updater::cancel(&mut st);
        st.installing = Installing::Now;
        st.error = None;
        (offer, hold)
    };
    cfg.updater.notify(cfg);
    let res = if docs.flush_all(FLUSH_WAIT) {
        cfg.updater.before_swap();
        place(cfg, u, &offer)
    } else {
        Err(ErrorCode::UpdateFailed)
    };
    if res.is_ok() && remember_open_docs(cfg, docs).is_err() {
        eprintln!("빛글: 다시 켠 뒤 열 문서 목록을 남기지 못함");
    }
    settle(cfg, &offer, res);
    res.map(|()| status(cfg))
}

fn place(cfg: &CoreConfig, u: &UpdateConfig, offer: &Offer) -> Result<(), ErrorCode> {
    if u.is_fake() {
        return Ok(());
    }
    let file = std::path::absolute(updates_dir(cfg).join(&offer.file.name)).map_err(|_| ErrorCode::UpdateFailed)?;
    install::install(&Install { target: u.target, exe: &u.exe, file: &file, entry: &offer.file, runner: &*cfg.runner })?;
    // 맥은 새 판이 옛 판의 키를 읽으려 하면 암호를 묻는다. 옛 판이 아직 도는 지금 넘긴다(handover.rs).
    if let Some(exe) = u.exe.to_str().filter(|_| u.target.is_macos()) {
        handover::hand_over(&*cfg.secret, &*cfg.runner, exe);
    }
    Ok(())
}

/// 깔기가 끝났다: 상태를 바꾸고, 더 쓰지 않을 파일(다 깔았거나 틀린 것)을 지운다.
fn settle(cfg: &CoreConfig, offer: &Offer, res: Result<(), ErrorCode>) {
    {
        let mut st = cfg.updater.lock();
        st.installing = if res.is_ok() { Installing::Done } else { Installing::No };
        st.error = res.err();
        if res.err() == Some(ErrorCode::UpdateRejected) {
            st.ready = None;
        }
        if matches!(res, Ok(()) | Err(ErrorCode::UpdateRejected)) {
            let _ = std::fs::remove_file(updates_dir(cfg).join(&offer.file.name));
        }
    }
    cfg.updater.changed.notify_all();
    cfg.updater.notify(cfg);
}

/// 앱을 끌 때. **문서 저장이 끝난 뒤** 부른다. 실패해도 끝내기를 막지 않는다.
///
/// - 까는 중이거나 옮기는 중이면 끝나기를 `wait`까지 기다린다(앱 폴더를 바꾸거나 꾸러미를 까는 가운데 끊지 않게).
/// - 맥: 받아 둔 새 버전이 있고 자동 업데이트를 켰으면 바꿔 넣는다(깔 수 없는 자리의 앱이면 하지 않는다). 우분투는 암호가
///   필요하므로 하지 않는다.
pub fn install_on_exit(cfg: &CoreConfig, wait: Duration) {
    let Some(u) = &cfg.update else { return };
    let offer = {
        let st = cfg.updater.lock();
        let (mut st, _) = cfg.updater.changed.wait_timeout_while(st, wait, |s| s.busy()).unwrap_or_else(|e| e.into_inner());
        let can = u.target.is_macos() && !misplaced(u, &st) && st.installing == Installing::No;
        if !can || !settings::auto_update(&cfg.data_dir) || cfg.recorder.is_listening() {
            return;
        }
        let Some(offer) = st.ready.clone() else { return };
        Updater::cancel(&mut st);
        st.installing = Installing::Now;
        offer
    };
    let res = place(cfg, u, &offer);
    if let Err(code) = res {
        eprintln!("빛글: 끌 때 새 버전으로 바꾸지 못함: {code:?}");
    }
    settle(cfg, &offer, res);
}

/// 업데이트할 수 없는 자리의 맥 앱을 응용 프로그램 폴더로 옮긴다(`update_relocate`). 끝날 때까지 돌아오지 않는다.
///
/// 성공하면 [`restart_exe`]가 옮긴 자리를 준다. 지금 실행은 옛 자리에서 그대로 돌고, 다시 켜기는 앱이 문지기를 거쳐 한다
/// (그때 문서를 저장하고 묻는다). 이미 옮겼거나 옮기는 중이면 지금 상태만 준다. 실패하면 아무것도 바뀌지 않고, 상태의
/// `error`에도 남기지 않는다(업데이트의 오류가 아니다). 녹음 중이면 `UPDATE_BUSY`(옮기는 동안에는 새 녹음도 막는다).
pub fn relocate(cfg: &CoreConfig) -> Result<UpdateStatus, ErrorCode> {
    let Some(u) = &cfg.update else { return Err(ErrorCode::UpdateFailed) };
    let _hold = {
        let mut st = cfg.updater.lock();
        if !misplaced(u, &st) {
            return Err(ErrorCode::UpdateFailed);
        }
        let hold = cfg.recorder.hold_start().ok_or(ErrorCode::UpdateBusy)?;
        if st.moving || st.moved.is_some() {
            drop(st);
            return Ok(status(cfg));
        }
        st.moving = true;
        hold
    };
    let res = if u.is_fake() { Ok(u.exe.clone()) } else { install::relocate(&u.exe, &u.apps, &*cfg.runner) };
    let res = {
        let mut st = cfg.updater.lock();
        st.moving = false;
        res.map(|exe| st.moved = Some(exe))
    };
    cfg.updater.changed.notify_all();
    res.map(|()| status(cfg))
}

/// 맥에서 끝낸 뒤 다시 켤 실행 파일(앱 묶음 안의 것). 응용 프로그램 폴더로 옮겼으면 옮긴 자리의 것이다. 우분투이거나 업데이트를 받지 않는 판, 묶지 않은 판이면 `None`
/// (그때는 앱이 지금 실행 파일을 그대로 다시 연다).
pub fn restart_exe(cfg: &CoreConfig) -> Option<PathBuf> {
    let u = cfg.update.as_ref().filter(|u| u.target.is_macos())?;
    let exe = cfg.updater.lock().moved.clone().unwrap_or_else(|| u.exe.clone());
    install::bundle_of(&exe).is_some().then_some(exe)
}

/// 지금 열린 문서의 경로를 `reopen.json`에 남긴다(이름 없는 문서는 빼고). 다시 켜기 바로 앞에도 부른다.
pub fn remember_open_docs(cfg: &CoreConfig, docs: &DocManager) -> Result<(), ErrorCode> {
    if docs.forgets_tabs() {
        return Ok(());
    }
    reopen::save(&cfg.data_dir, &docs.open_files())
}

#[cfg(test)]
mod tests {
    use super::*;
    use testsign::TestKey;

    const DEB: Target = Target::Ubuntu2404Amd64;

    fn cfg_at(dir: &Path, current: &str, target: Target) -> UpdateConfig {
        let keys = vec![TestKey::from_seed(1).public()];
        UpdateConfig::new(target, dir.join("bitgeul"), Version::parse(current).unwrap(), keys, Source::github()).unwrap()
    }

    fn manifest(version: &str, target: &str, name: &str) -> Manifest {
        let file = FileEntry { name: name.into(), bytes: 1, sha256: "0".repeat(64) };
        Manifest {
            version: Version::parse(version).unwrap(),
            published: "2026-12-22".into(),
            notes: vec![],
            files: [(target.to_owned(), file)].into(),
        }
    }

    #[test]
    fn urls_stay_inside_their_own_hosts() {
        let s = Source::github();
        let file = s.file_url(&Version::parse("0.1.0-demo.4").unwrap(), "bitgeul_0.1.0-demo.4_ubuntu24.04_amd64.deb");
        assert_eq!(
            file,
            "https://github.com/doguri25/hwpro/releases/download/v0.1.0-demo.4/bitgeul_0.1.0-demo.4_ubuntu24.04_amd64.deb"
        );
        assert_eq!(s.latest_policy.check(&s.latest_url), Ok(()));
        assert_eq!(s.latest_policy.check(&file), Err(NetError::Forbidden), "목록용 문으로는 파일을 받지 못한다");
        assert_eq!(s.file_policy.check(&file), Ok(()));
        assert_eq!(s.file_policy.check(&s.latest_url), Err(NetError::Forbidden));
        for ok in ["release-assets.githubusercontent.com", "objects.githubusercontent.com"] {
            assert_eq!(s.file_policy.check(&format!("https://{ok}/x?sig=1")), Ok(()));
        }
        for no in ["api.github.com", "x.githubusercontent.com", "github.com.evil.test", "api.anthropic.com"] {
            assert_eq!(s.file_policy.check(&format!("https://{no}/x")), Err(NetError::Forbidden), "{no}");
        }
    }

    #[test]
    fn only_higher_versions_for_this_target_are_picked() {
        let dir = Path::new("/x");
        let deb = Target::Ubuntu2404Amd64;
        let pick_v = |current: &str, listed: &str| {
            pick(&cfg_at(dir, current, deb), manifest(listed, deb.name(), "a.deb")).unwrap().map(|o| o.version.to_string())
        };
        assert_eq!(pick_v("0.1.0-demo.3", "0.1.0-demo.4").as_deref(), Some("0.1.0-demo.4"));
        assert_eq!(pick_v("0.1.0-demo.9", "0.1.0-demo.10").as_deref(), Some("0.1.0-demo.10"), "숫자로 견준다");
        assert_eq!(pick_v("0.1.0-demo.9", "0.1.0").as_deref(), Some("0.1.0"));
        for (current, listed) in [("0.1.0-demo.4", "0.1.0-demo.4"), ("0.1.0-demo.4", "0.1.0-demo.3"), ("0.1.0", "0.1.0-demo.9")] {
            assert_eq!(pick_v(current, listed), None, "{current} → {listed}");
        }
        // 이 갈래의 파일이 없으면 새것이 없는 것과 같고, 깔 수 없는 꼴이면 거절한다.
        let u = cfg_at(dir, "0.1.0", deb);
        assert_eq!(pick(&u, manifest("0.2.0", "ubuntu22.04-amd64", "a.deb")), Ok(None));
        assert_eq!(pick(&u, manifest("0.2.0", deb.name(), "a.app.tar.gz")), Err(ErrorCode::UpdateRejected));
        let mac = cfg_at(dir, "0.1.0", Target::MacosArm64);
        assert_eq!(pick(&mac, manifest("0.2.0", "macos-arm64", "a.deb")), Err(ErrorCode::UpdateRejected));
    }

    #[test]
    fn no_keys_means_off() {
        let new = |keys| UpdateConfig::new(Target::MacosArm64, "/x".into(), Version::new(0, 1, 0), keys, Source::github());
        assert!(new(Vec::new()).is_none());
        assert!(new(vec![TestKey::from_seed(1).public()]).is_some());
        // 시험 빌드에는 갈래를 넣지 않는다.
        if option_env!("BITGEUL_UPDATE_TARGET").is_none() {
            assert!(UpdateConfig::from_build("/x".into()).is_none());
        }
    }

    #[test]
    fn only_a_mac_bundle_is_reopened_by_us() {
        let exe = |target, exe: &str| {
            let mut cfg = CoreConfig::new("/data".into());
            cfg.update = Some(UpdateConfig { exe: exe.into(), ..cfg_at(Path::new("/x"), "0.1.0", target) });
            restart_exe(&cfg)
        };
        let app = "/Applications/빛글.app/Contents/MacOS/bitgeul";
        assert_eq!(exe(Target::MacosArm64, app), Some(app.into()));
        assert_eq!(exe(Target::MacosArm64, "/usr/local/bin/bitgeul"), None);
        assert_eq!(exe(DEB, "/usr/bin/bitgeul"), None);
        assert_eq!(restart_exe(&CoreConfig::new("/data".into())), None);
    }

    #[test]
    fn auto_check_is_due_every_three_hours() {
        assert_eq!(AUTO_EVERY, Duration::from_secs(3 * 60 * 60));
        let every = AUTO_EVERY.as_millis() as u64;
        assert!(auto_due(None, 5));
        assert!(!auto_due(Some(100), 100 + every - 1));
        assert!(auto_due(Some(100), 100 + every));
        assert!(auto_due(Some(100), 99), "시계를 뒤로 돌림");
    }
}
