//! 음성 모델 하나와 그 내려받기(첫 바퀴 E2, `model_status`·`model_download`·`model_cancel`·`model_delete`).
//!
//! - 모델은 [`MODEL`] 상수 하나로 정한다. G3: 주소·크기·SHA-256은 조율자가 직접 받아 `sha256sum`으로 확인한 값이다
//!   (커밋 고정 주소). `None`으로 두면 `model_download`는 `MODEL_UNAVAILABLE`, 화면은 "아직 준비 중".
//! - 받기는 `net::get_to_file`만 거친다. 처음 주소는 `ModelSpec.hosts`의 정확한 호스트만, 넘겨 보낸 주소(많아야 3번)는
//!   그에 더해 https이고 호스트가 `ModelSpec.redirect_suffixes`(`.hf.co`)로 끝날 때만 받는다(조율자 결정).
//!   내용의 온전함은 받은 뒤의 크기·SHA-256 맞춤이 지킨다.
//! - 받는 곳: `<cache_dir>/downloads/<file>.<번호>.part`(0600) → 처음부터 끝까지 다시 읽어 SHA-256 맞춤 → 맞으면
//!   `<data_dir>/models/<file>`로 바꿔 넣기(같은 파일 시스템이면 `rename` 한 번). 그래서 `models/`에는 해시가 맞은 파일만 놓인다.
//! - **이어 받기**: 단계 파일은 네트워크 실패·멈추기(`model_cancel`)·앱 꺼짐에서 남고, 다음 받기가 그 뒤부터 잇는다.
//!   지우는 때는 모델 지우기, 모두 제거, 해시가 틀림, 크기가 기대보다 큼, 옮겨 넣기를 마침, 다른 모델의 것.
//!   이어 받은 파일의 해시가 틀리면 처음부터 한 번만 다시 받고, 그것도 틀리면 `MODEL_HASH_MISMATCH`.
//!   서버가 이어 주지 않으면(200·416·다른 `Content-Range`) 처음부터 받되, 첫 조각이 올 때까지 받아 둔 것을 비우지 않는다.
//!   앞서 켠 앱이 남긴 것은 끝 [`TAIL_TRIM`]만큼 덜어 내고 잇는다(전원이 꺼지면 끝이 덜 써졌을 수 있고, 그대로 두면
//!   해시가 마지막에 잡아 550MB를 다시 받게 된다).
//! - **스스로 다시 잇기**: 끊김(`Offline`·`Timeout`·`Failed`)에만 [`RETRY_PAUSES`]만큼 쉬고 다시 건다. 그 사이 더 받았으면
//!   횟수를 다시 센다. 디스크에 쓰지 못하면 다시 걸지 않고 `WRITE_FAILED`.
//! - 받기는 스레드 하나가 뒤에서 한다(문서 작업을 막지 않는다). 진행률은 받은 바이트 수.
//! - 그만두기(`model_cancel`, `model_delete`, 모두 제거): 깃발을 세운다. 단계 파일 열기와 옮겨 넣기는 상태 잠금 안에서
//!   깃발을 본 뒤에만 하므로, 깃발을 세운 뒤에는 늦게 끝나도 새 파일이 생기거나 `models/`에 놓이지 않는다.
//!   새 받기는 앞 받기가 끝나기를 [`PREVIOUS_WAIT`]까지 기다리고, 안 끝나면 그 파일을 버리고 새 파일로 처음부터 받는다
//!   (두 스레드가 같은 파일에 쓰지 않는다).
//! - 답·오류에 경로가 없다. 경로·주소를 기록으로 남기지 않는다.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::fsio;
use crate::net::{self, FetchLimits, NetError, NetPolicy};
use crate::protocol::ErrorCode;

/// 받을 음성 모델 하나.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelSpec {
    /// `models/` 아래 파일 이름(글자·숫자·`.`·`-`·`_`만, `.`로 시작하지 않음).
    pub file: &'static str,
    /// 받는 주소(`https://`, 고정 판 — 움직이는 이름이 아니라 커밋을 가리키는 주소).
    pub url: &'static str,
    /// 정확한 크기(바이트). 이보다 크면 끊는다.
    pub bytes: u64,
    /// SHA-256(소문자 16진수 64자).
    pub sha256: &'static str,
    /// 허용 목록: `url`의 호스트(정확한 이름). 넘겨 보낸 주소도 이 이름이면 받는다.
    pub hosts: &'static [&'static str],
    /// 넘겨 보낸 주소에만 더 받는 호스트 끝(`.`으로 시작, 예: `.hf.co` — 지역마다 다른 `us.aws.cdn.hf.co` 따위).
    pub redirect_suffixes: &'static [&'static str],
}

impl ModelSpec {
    /// 이 모델을 받을 때의 허용 목록.
    pub fn policy(&self) -> NetPolicy {
        NetPolicy::for_hosts(self.hosts).with_redirect_suffixes(self.redirect_suffixes)
    }
}

/// 앱이 받는 음성 모델: whisper large-v3-turbo의 q5_0 양자화판(약 547MiB, 기술문서 "녹음·전사·요약").
/// 주소는 커밋 고정이고, `huggingface.co`가 한 번 `https://<지역>.cdn.hf.co/…?서명`으로 넘겨 보낸다.
/// 크기·SHA-256은 조율자가 받아 `sha256sum`으로 확인했다(서버의 `x-linked-etag`와도 같음).
pub const MODEL: Option<ModelSpec> = Some(ModelSpec {
    file: "ggml-large-v3-turbo-q5_0.bin",
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
    bytes: 574_041_195,
    sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    hosts: &["huggingface.co"],
    redirect_suffixes: &[".hf.co"],
});

/// 데이터 폴더 바로 아래 모델 폴더(모두 제거 `wipe::DATA_ENTRIES`의 `models`).
pub const DIR_NAME: &str = "models";
/// 캐시 폴더 아래 내려받는 중인 파일을 두는 폴더(모두 제거: 기본 자리면 `cache`, 따로 둔 캐시면 `CACHE_ENTRIES`의 `downloads`).
pub const DOWNLOADS_DIR: &str = "downloads";

/// 연결 한도.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// 멈춤 한도(이만큼 아무것도 오지 않으면 그만둔다).
pub const STALL_TIMEOUT: Duration = Duration::from_secs(60);
/// 끊긴 뒤 다시 잇기 전에 쉬는 시간(차례대로). 다 쓰고도 더 받지 못하면 실패로 알린다.
pub const RETRY_PAUSES: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(3), Duration::from_secs(10)];
/// 앞서 켠 앱이 남긴 단계 파일에서 덜어 내고 잇는 끝부분.
pub const TAIL_TRIM: u64 = 1 << 20;
/// 새 받기가 그만두게 한 앞 받기를 기다리는 한도.
pub const PREVIOUS_WAIT: Duration = Duration::from_secs(3);

/// 이어 받기의 손잡이(`Stt::with_resume`). 앱은 기본값이고 시험만 바꾼다.
#[derive(Debug, Clone, Copy)]
pub struct Resume {
    pub pauses: [Duration; 3],
    pub trim: u64,
    pub previous_wait: Duration,
    /// 시험: 단계 파일이 이 크기를 넘으려 하면 디스크가 가득 찬 것처럼 쓰기를 실패시킨다.
    #[cfg(feature = "testkit")]
    pub full_after: Option<u64>,
}

impl Default for Resume {
    fn default() -> Self {
        Resume {
            pauses: RETRY_PAUSES,
            trim: TAIL_TRIM,
            previous_wait: PREVIOUS_WAIT,
            #[cfg(feature = "testkit")]
            full_after: None,
        }
    }
}

/// `model_status`의 답. 경로가 없다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    /// 해시가 맞은 모델 파일이 `models/`에 있다.
    pub present: bool,
    /// 있으면 그 파일 크기, 없으면 받을 크기(모델이 정해지지 않았으면 0).
    pub bytes: u64,
    /// 받는 중이면 지금까지 받은 바이트(아니면 0).
    pub received: u64,
    /// 받는 중이 아닐 때, 받아 두어 다음에 이어 받을 바이트(없으면 0).
    pub kept: u64,
    pub downloading: bool,
    /// 모델이 정해져 있다(`MODEL`이 `Some`). 거짓이면 화면은 "아직 준비 중".
    pub available: bool,
    /// 마지막 받기가 실패한 까닭(`MODEL_DOWNLOAD_FAILED`·`MODEL_HASH_MISMATCH`·`FORBIDDEN`·`WRITE_FAILED`). 새로 받기 시작하면 지운다.
    pub error: Option<ErrorCode>,
}

/// 모델 파일의 자리. 파일 이름이 안전하지 않으면 `None`.
pub fn model_path(data_dir: &Path, spec: &ModelSpec) -> Option<PathBuf> {
    safe_file_name(spec.file).then(|| data_dir.join(DIR_NAME).join(spec.file))
}

/// 링크가 아닌 보통 파일인가.
pub fn is_regular_file(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_file())
}

fn safe_file_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.starts_with('.')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn valid_spec(spec: &ModelSpec) -> bool {
    safe_file_name(spec.file)
        && spec.bytes > 0
        && spec.sha256.len() == 64
        && spec.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 받아 둔 모델 파일을 지운다(링크면 링크만). 없으면 그대로 성공.
pub fn remove_model(data_dir: &Path, spec: &ModelSpec) -> Result<(), ErrorCode> {
    let Some(p) = model_path(data_dir, spec) else { return Ok(()) };
    match std::fs::remove_file(&p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ErrorCode::WriteFailed),
    }
}

/// 받기 하나의 나눠 쓰는 상태.
#[derive(Debug, Default)]
struct Job {
    /// 단계 파일 이름을 가르는 번호(그만두게 한 받기가 아직 끝나지 않았어도 새 받기와 파일이 겹치지 않게).
    seq: u64,
    received: AtomicU64,
    cancel: AtomicBool,
    done: AtomicBool,
}

#[derive(Debug, Default)]
struct DlState {
    /// 지금 받는 것.
    job: Option<Arc<Job>>,
    /// 그만두게 했지만 아직 끝나지 않은 것(끝나기를 기다리는 데만 쓴다).
    stopping: Vec<Arc<Job>>,
    last_error: Option<ErrorCode>,
    next_seq: u64,
    /// 남아 있는 단계 파일을 이번에 켠 앱이 썼다(끝을 덜어 내지 않는다).
    wrote: bool,
}

/// 내려받기 상태(`Stt`가 쥔다). 한 번에 하나.
#[derive(Debug, Default)]
pub struct Downloads {
    state: Mutex<DlState>,
}

/// 받기 한 번의 끝.
enum Outcome {
    Done,
    Cancelled,
    Failed(ErrorCode),
}

impl Downloads {
    fn lock(&self) -> MutexGuard<'_, DlState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_running(&self) -> bool {
        self.lock().job.is_some()
    }

    pub fn status(&self, spec: Option<&ModelSpec>, data_dir: &Path, cache_dir: &Path, resume: Resume) -> ModelStatus {
        let st = self.lock();
        let file = spec.and_then(|s| model_path(data_dir, s)).and_then(|p| {
            std::fs::symlink_metadata(&p).ok().filter(|m| m.file_type().is_file()).map(|m| m.len())
        });
        let kept = match spec {
            Some(s) if file.is_none() && st.job.is_none() => st.kept(s, cache_dir, resume),
            _ => 0,
        };
        ModelStatus {
            present: file.is_some(),
            bytes: file.or(spec.map(|s| s.bytes)).unwrap_or(0),
            received: st.job.as_ref().map_or(0, |j| j.received.load(Ordering::Relaxed)),
            kept,
            downloading: st.job.is_some(),
            available: spec.is_some(),
            error: st.last_error,
        }
    }

    /// 뒤에서 받기를 시작한다(받아 둔 것이 있으면 그 뒤부터). 이미 받는 중이거나 모델이 이미 있으면 아무것도 하지 않는다.
    pub fn start(
        this: &Arc<Downloads>,
        spec: ModelSpec,
        policy: NetPolicy,
        data_dir: &Path,
        cache_dir: &Path,
        resume: Resume,
    ) -> Result<(), ErrorCode> {
        if !valid_spec(&spec) {
            return Err(ErrorCode::ModelUnavailable);
        }
        let mut st = this.lock();
        if st.job.is_some() {
            return Ok(());
        }
        if model_path(data_dir, &spec).is_some_and(|p| is_regular_file(&p)) {
            return Ok(());
        }
        st.next_seq += 1;
        let job = Arc::new(Job { seq: st.next_seq, ..Job::default() });
        // 진행 막대가 0에서 다시 시작하지 않게, 받아 둔 만큼을 처음부터 보인다.
        job.received.store(st.kept(&spec, cache_dir, resume), Ordering::Relaxed);
        st.job = Some(job.clone());
        st.last_error = None;
        drop(st);
        let me = this.clone();
        let (data_dir, cache_dir) = (data_dir.to_path_buf(), cache_dir.to_path_buf());
        let thread_job = job.clone();
        let spawned = std::thread::Builder::new().name("bitgeul-model-download".into()).spawn(move || {
            let out = fetch(&spec, &policy, &data_dir, &cache_dir, &thread_job, &me, resume);
            let mut st = me.lock();
            if st.job.as_ref().is_some_and(|j| Arc::ptr_eq(j, &thread_job)) {
                st.job = None;
                if let Outcome::Failed(code) = out {
                    st.last_error = Some(code);
                }
            }
            thread_job.done.store(true, Ordering::SeqCst);
            st.stopping.retain(|j| !j.done.load(Ordering::SeqCst));
        });
        if spawned.is_err() {
            let mut st = this.lock();
            st.job = None;
            st.last_error = Some(ErrorCode::ModelDownloadFailed);
            return Err(ErrorCode::ModelDownloadFailed);
        }
        Ok(())
    }

    /// 받아 둔 단계 파일을 모두 지운다(모델 지우기). 먼저 [`Downloads::cancel`]을 부른다.
    pub fn discard(&self, cache_dir: &Path) -> Result<(), ErrorCode> {
        let mut st = self.lock();
        st.wrote = false;
        let mut ok = true;
        for (p, _) in parts(&cache_dir.join(DOWNLOADS_DIR)) {
            ok &= std::fs::remove_file(p).is_ok();
        }
        ok.then_some(()).ok_or(ErrorCode::WriteFailed)
    }

    /// 새 받기 `me`가 그만두게 한 앞 받기들이 끝나기를 기다린다. 다 끝났으면 true.
    fn wait_previous(&self, me: &Job, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        loop {
            {
                let st = self.lock();
                if st.stopping.iter().all(|j| j.seq == me.seq || j.done.load(Ordering::SeqCst)) {
                    return true;
                }
            }
            if me.cancel.load(Ordering::SeqCst) || Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// 받는 중이면 그만두게 한다(기다리지 않는다). 받기 스레드는 다음 읽기에서 멈추고, 받은 만큼은 남는다.
    /// 상태는 곧바로 "받는 중 아님"이 된다.
    pub fn cancel(&self) {
        let mut st = self.lock();
        if let Some(j) = st.job.take() {
            j.cancel.store(true, Ordering::SeqCst);
            if !j.done.load(Ordering::SeqCst) {
                st.stopping.push(j);
            }
        }
    }

    /// 그만두게 한 받기가 모두 끝나기를 `wait`까지 기다린다. 받는 중인 것(그만두게 하지 않은 것)은 보지 않는다.
    pub fn wait_idle(&self, wait: Duration) -> bool {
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

impl DlState {
    /// 다음 받기가 이어 받을 바이트.
    fn kept(&self, spec: &ModelSpec, cache_dir: &Path, resume: Resume) -> u64 {
        let trim = if self.wrote { 0 } else { resume.trim };
        best_part(&cache_dir.join(DOWNLOADS_DIR), spec).map_or(0, |(_, len)| len.saturating_sub(trim))
    }
}

/// 받기 한 번: 단계 파일에 (이어) 받고, 끊기면 다시 잇고, 해시를 맞추고, 잠금 안에서 그만두기 깃발을 본 뒤 모델 폴더로 옮긴다.
fn fetch(
    spec: &ModelSpec,
    policy: &NetPolicy,
    data_dir: &Path,
    cache_dir: &Path,
    job: &Job,
    dl: &Downloads,
    resume: Resume,
) -> Outcome {
    let Some(dst) = model_path(data_dir, spec) else { return Outcome::Failed(ErrorCode::ModelUnavailable) };
    let idle = dl.wait_previous(job, resume.previous_wait);
    let (stage, file, have) = match open_stage(spec, cache_dir, job, dl, idle, resume) {
        Ok(Some(x)) => x,
        Ok(None) => return Outcome::Cancelled,
        Err(c) => return Outcome::Failed(c),
    };
    job.received.store(have, Ordering::Relaxed);
    let out = receive(spec, policy, &stage, &file, have, job, resume).and_then(|()| {
        // 옮겨 넣기는 상태 잠금 안에서: 그만두기(모두 제거·지우기)가 깃발을 세운 뒤에는 옮기지 않는다.
        let _st = dl.lock();
        if job.cancel.load(Ordering::SeqCst) {
            return Err(Outcome::Cancelled);
        }
        place(&stage, &dst).map_err(Outcome::Failed)
    });
    match out {
        Ok(()) => Outcome::Done,
        Err(out) => {
            // 빈 파일은 남길 것이 없다.
            if file.metadata().is_ok_and(|m| m.len() == 0) {
                let _ = std::fs::remove_file(&stage);
            }
            out
        }
    }
}

/// 이번 받기의 단계 파일을 연다: 받아 둔 것이 있으면 이번 번호의 이름으로 바꿔 잇고, 나머지 단계 파일은 지운다.
/// 앞 받기가 아직 끝나지 않았으면(`idle` 거짓) 아무것도 잇지 않는다. 그만두게 했으면 `None`.
fn open_stage(
    spec: &ModelSpec,
    cache_dir: &Path,
    job: &Job,
    dl: &Downloads,
    idle: bool,
    resume: Resume,
) -> Result<Option<(PathBuf, File, u64)>, ErrorCode> {
    let mut st = dl.lock();
    if job.cancel.load(Ordering::SeqCst) {
        return Ok(None);
    }
    let dir = cache_dir.join(DOWNLOADS_DIR);
    fsio::ensure_private_dir(&dir).map_err(|_| ErrorCode::WriteFailed)?;
    let stage = dir.join(format!("{}.{}.part", spec.file, job.seq));
    let old = best_part(&dir, spec).filter(|_| idle);
    let keep = match &old {
        Some((p, len)) => {
            let trim = if st.wrote { 0 } else { resume.trim };
            std::fs::rename(p, &stage).map_err(|_| ErrorCode::WriteFailed)?;
            len.saturating_sub(trim)
        }
        None => 0,
    };
    // 남은 것(작은 것, 크기가 틀린 것, 링크, 다른 모델의 것, 아직 쓰는 중인 것)은 이름을 지운다.
    for (p, _) in parts(&dir) {
        if old.is_none() || p != stage {
            let _ = std::fs::remove_file(p);
        }
    }
    let file = open_part(&stage).map_err(|_| ErrorCode::WriteFailed)?;
    file.set_len(keep).map_err(|_| ErrorCode::WriteFailed)?;
    st.wrote = true;
    Ok(Some((stage, file, keep)))
}

/// `have`부터 받아 해시가 맞는 파일을 만든다.
fn receive(
    spec: &ModelSpec,
    policy: &NetPolicy,
    stage: &Path,
    file: &File,
    mut have: u64,
    job: &Job,
    resume: Resume,
) -> Result<(), Outcome> {
    let cancelled = || job.cancel.load(Ordering::SeqCst);
    let failed = |c| Err(Outcome::Failed(c));
    // 틀린 것은 남기지 않는다(비운 파일은 `fetch`가 지운다).
    let discard = |c| {
        let _ = file.set_len(0);
        Err(Outcome::Failed(c))
    };
    let limits = FetchLimits { max_bytes: spec.bytes, connect_timeout: CONNECT_TIMEOUT, stall_timeout: STALL_TIMEOUT };
    let (mut high, mut tries, mut again) = (have, 0, false);
    loop {
        if cancelled() {
            return Err(Outcome::Cancelled);
        }
        if have < spec.bytes {
            let mut out = StageWriter {
                file,
                at: have,
                started: false,
                #[cfg(feature = "testkit")]
                full_after: resume.full_after,
            };
            let got = net::get_to_file(policy, spec.url, &mut out, have, limits, &mut |n| {
                job.received.store(n, Ordering::Relaxed);
                !cancelled()
            });
            if cancelled() {
                return Err(Outcome::Cancelled);
            }
            match got {
                Ok(n) if n == spec.bytes => {}
                // 서버가 이어 주지 않는다: 처음부터(받아 둔 것은 첫 조각이 올 때 비운다).
                Err(NetError::NoResume) => {
                    have = 0;
                    continue;
                }
                // 끊김(덜 받고 끝난 것도 같다).
                Ok(_) | Err(NetError::Offline | NetError::Timeout | NetError::Failed) => {
                    have = file.metadata().map_or(0, |m| m.len());
                    if have > high {
                        (high, tries) = (have, 0);
                    }
                    let Some(&rest) = resume.pauses.get(tries) else { return failed(ErrorCode::ModelDownloadFailed) };
                    tries += 1;
                    let until = Instant::now() + rest;
                    while !cancelled() && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(20).min(rest));
                    }
                    continue;
                }
                Err(NetError::Forbidden) => return failed(ErrorCode::Forbidden),
                Err(NetError::Sink) => return failed(ErrorCode::WriteFailed),
                Err(NetError::TooLarge) => return discard(ErrorCode::ModelDownloadFailed),
                Err(NetError::Redirects) => return failed(ErrorCode::ModelDownloadFailed),
            }
        }
        if file.sync_all().is_err() {
            return failed(ErrorCode::WriteFailed);
        }
        // 디스크에 놓인 것을 처음부터 다시 읽어 맞춘다.
        match hash_file(stage, &cancelled) {
            Some((len, hex)) if len == spec.bytes && hex == spec.sha256 => return Ok(()),
            // 이어 붙인 것이 틀렸다: 처음부터 한 번만 다시.
            Some(_) if have > 0 && !again => {
                again = true;
                (have, high, tries) = (0, 0, 0);
                if file.set_len(0).is_err() {
                    return failed(ErrorCode::WriteFailed);
                }
                job.received.store(0, Ordering::Relaxed);
            }
            Some(_) => return discard(ErrorCode::ModelHashMismatch),
            None if cancelled() => return Err(Outcome::Cancelled),
            None => return failed(ErrorCode::ModelDownloadFailed),
        }
    }
}

/// 단계 파일에 `at`부터 쓴다. 첫 조각이 올 때에야 그 뒤를 잘라 낸다(그 전에 끊기면 받아 둔 것이 남는다).
struct StageWriter<'a> {
    file: &'a File,
    at: u64,
    started: bool,
    #[cfg(feature = "testkit")]
    full_after: Option<u64>,
}

impl Write for StageWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        #[cfg(feature = "testkit")]
        if self.full_after.is_some_and(|max| self.at + buf.len() as u64 > max) {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        let mut f = self.file;
        if !self.started {
            f.set_len(self.at)?;
            f.seek(SeekFrom::Start(self.at))?;
            self.started = true;
        }
        let n = f.write(buf)?;
        self.at += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `<이름>.<번호>.part` 꼴의 단계 파일들(경로, 이름에서 번호와 `.part`를 뗀 것).
fn parts(dir: &Path) -> Vec<(PathBuf, String)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| {
            let name = e.file_name();
            let (file, n) = name.to_str()?.strip_suffix(".part")?.rsplit_once('.')?;
            (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then(|| (e.path(), file.to_string()))
        })
        .collect()
}

/// 이 모델의 이을 만한 단계 파일 가운데 가장 큰 것(링크가 아니고, 비지 않고, 기대보다 크지 않은 것).
fn best_part(dir: &Path, spec: &ModelSpec) -> Option<(PathBuf, u64)> {
    parts(dir)
        .into_iter()
        .filter(|(_, file)| file == spec.file)
        .filter_map(|(p, _)| {
            let m = std::fs::symlink_metadata(&p).ok()?;
            (m.file_type().is_file() && m.len() > 0 && m.len() <= spec.bytes).then_some((p, m.len()))
        })
        .max_by_key(|(_, len)| *len)
}

/// 이어 받을 단계 파일을 0600으로 연다(비우지 않는다, 링크는 따라가지 않는다).
fn open_part(path: &Path) -> std::io::Result<File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let f = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(f)
}

/// 단계 파일을 0600으로 새로 연다(있으면 비운다, 링크는 따라가지 않는다).
pub(crate) fn create_stage(path: &Path) -> Result<File, ErrorCode> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let f = opts.open(path).map_err(|_| ErrorCode::WriteFailed)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600)).map_err(|_| ErrorCode::WriteFailed)?;
    }
    Ok(f)
}

/// (크기, 소문자 16진 SHA-256). 읽지 못하거나 그만두면 `None`.
pub(crate) fn hash_file(path: &Path, cancelled: &dyn Fn() -> bool) -> Option<(u64, String)> {
    let mut f = File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut len = 0u64;
    loop {
        if cancelled() {
            return None;
        }
        let n = match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        h.update(&buf[..n]);
        len += n as u64;
    }
    let digest = h.finalize();
    let hex = digest.iter().map(|b| format!("{b:02x}")).collect::<String>();
    Some((len, hex))
}

/// 해시가 맞은 단계 파일을 모델 자리로 옮긴다. 같은 파일 시스템이면 `rename` 한 번, 아니면 모델 폴더 안 임시 파일로
/// 베끼고 내려쓴 뒤 `rename`(어느 쪽이든 모델 자리에는 다 쓴 파일만 보인다).
fn place(stage: &Path, dst: &Path) -> Result<(), ErrorCode> {
    let dir = dst.parent().ok_or(ErrorCode::WriteFailed)?;
    fsio::ensure_private_dir(dir)?;
    if std::fs::rename(stage, dst).is_err() {
        let tmp = dir.join(format!(".{}.part", dst.file_name().and_then(|n| n.to_str()).unwrap_or("model")));
        let copied = (|| -> std::io::Result<()> {
            let mut from = File::open(stage)?;
            let mut to = create_stage(&tmp).map_err(|_| std::io::Error::other("stage"))?;
            std::io::copy(&mut from, &mut to)?;
            to.sync_all()?;
            std::fs::rename(&tmp, dst)
        })();
        if copied.is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(ErrorCode::WriteFailed);
        }
        let _ = std::fs::remove_file(stage);
    }
    // 폴더 항목도 내린다(유닉스, 실패는 무시).
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_spec_is_well_formed() {
        let m = MODEL.expect("조율자가 확인한 모델");
        assert!(valid_spec(&m));
        assert!(m.url.starts_with("https://huggingface.co/") && m.url.ends_with(m.file));
        let p = m.policy();
        assert_eq!(p.check(m.url), Ok(()));
        assert_eq!(p.hosts(), &["huggingface.co"]);
    }

    #[test]
    fn file_names_are_plain() {
        for ok in ["ggml-model.bin", "a_b-1.bin"] {
            assert!(safe_file_name(ok), "{ok}");
        }
        for bad in ["", ".hidden", "../x", "a/b", "a\\b", "모델.bin", "a b"] {
            assert!(!safe_file_name(bad), "{bad}");
        }
    }
}
