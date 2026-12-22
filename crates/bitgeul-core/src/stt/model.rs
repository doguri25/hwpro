//! 음성 모델 하나와 그 내려받기(첫 바퀴 E2, `model_status`·`model_download`·`model_delete`).
//!
//! - 모델은 [`MODEL`] 상수 하나로 정한다. G3: 주소·크기·SHA-256은 조율자가 직접 받아 `sha256sum`으로 확인한 값이다
//!   (커밋 고정 주소). `None`으로 두면 `model_download`는 `MODEL_UNAVAILABLE`, 화면은 "아직 준비 중".
//! - 받기는 `net::get_to_file`만 거친다. 처음 주소는 `ModelSpec.hosts`의 정확한 호스트만, 넘겨 보낸 주소(많아야 3번)는
//!   그에 더해 https이고 호스트가 `ModelSpec.redirect_suffixes`(`.hf.co`)로 끝날 때만 받는다(조율자 결정).
//!   내용의 온전함은 받은 뒤의 크기·SHA-256 맞춤이 지킨다.
//! - 받는 곳: `<cache_dir>/downloads/<file>.part`(0600) → 다시 읽어 SHA-256 맞춤 → 맞으면 `<data_dir>/models/<file>`로
//!   바꿔 넣기(같은 파일 시스템이면 `rename` 한 번). 틀리면 단계 파일을 지우고 `MODEL_HASH_MISMATCH`.
//!   그래서 `models/`에는 해시가 맞은 파일만 놓인다. 이어 받기는 하지 않는다(두 번째 바퀴).
//! - 받기는 스레드 하나가 뒤에서 한다(문서 작업을 막지 않는다). 진행률은 받은 바이트 수.
//! - 그만두기(`model_delete`, 모두 제거): 깃발을 세운다. 옮겨 넣기는 상태 잠금 안에서 깃발을 본 뒤에만 하므로,
//!   깃발을 세운 뒤에는 늦게 끝나도 `models/`에 아무것도 놓이지 않는다.
//! - 답·오류에 경로가 없다. 경로·주소를 기록으로 남기지 않는다.

use std::fs::File;
use std::io::{Read, Write};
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

    pub fn status(&self, spec: Option<&ModelSpec>, data_dir: &Path) -> ModelStatus {
        let st = self.lock();
        let file = spec.and_then(|s| model_path(data_dir, s)).and_then(|p| {
            std::fs::symlink_metadata(&p).ok().filter(|m| m.file_type().is_file()).map(|m| m.len())
        });
        ModelStatus {
            present: file.is_some(),
            bytes: file.or(spec.map(|s| s.bytes)).unwrap_or(0),
            received: st.job.as_ref().map_or(0, |j| j.received.load(Ordering::Relaxed)),
            downloading: st.job.is_some(),
            available: spec.is_some(),
            error: st.last_error,
        }
    }

    /// 뒤에서 받기를 시작한다. 이미 받는 중이거나 모델이 이미 있으면 아무것도 하지 않는다.
    pub fn start(
        this: &Arc<Downloads>,
        spec: ModelSpec,
        policy: NetPolicy,
        data_dir: &Path,
        cache_dir: &Path,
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
        st.job = Some(job.clone());
        st.last_error = None;
        drop(st);
        let me = this.clone();
        let (data_dir, cache_dir) = (data_dir.to_path_buf(), cache_dir.to_path_buf());
        let thread_job = job.clone();
        let spawned = std::thread::Builder::new().name("bitgeul-model-download".into()).spawn(move || {
            let out = fetch(&spec, &policy, &data_dir, &cache_dir, &thread_job, &me);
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

    /// 받는 중이면 그만두게 한다(기다리지 않는다). 받기 스레드는 다음 읽기에서 멈추고 단계 파일을 지운다.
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

/// 받기 한 번: 단계 파일에 받고, 해시를 맞추고, 잠금 안에서 그만두기 깃발을 본 뒤 모델 폴더로 옮긴다.
fn fetch(spec: &ModelSpec, policy: &NetPolicy, data_dir: &Path, cache_dir: &Path, job: &Job, dl: &Downloads) -> Outcome {
    let Some(dst) = model_path(data_dir, spec) else { return Outcome::Failed(ErrorCode::ModelUnavailable) };
    let dl_dir = cache_dir.join(DOWNLOADS_DIR);
    if fsio::ensure_private_dir(&dl_dir).is_err() {
        return Outcome::Failed(ErrorCode::WriteFailed);
    }
    // 같은 모델의 지난 단계 파일(꺼졌을 때 남은 것)은 지운다. 그만두게 한 받기가 아직 쓰는 중이어도 해가 없다
    // (열린 파일은 이름만 사라지고, 그 받기는 옮겨 넣지 않는다).
    remove_stale_parts(&dl_dir, spec.file);
    let stage = dl_dir.join(format!("{}.{}.part", spec.file, job.seq));
    let mut file = match create_stage(&stage) {
        Ok(f) => f,
        Err(c) => return Outcome::Failed(c),
    };
    let cancelled = || job.cancel.load(Ordering::SeqCst);
    let limits = FetchLimits { max_bytes: spec.bytes, connect_timeout: CONNECT_TIMEOUT, stall_timeout: STALL_TIMEOUT };
    let got = net::get_to_file(policy, spec.url, &mut file, limits, &mut |n| {
        job.received.store(n, Ordering::Relaxed);
        !cancelled()
    });
    let synced = file.flush().is_ok() && file.sync_all().is_ok();
    drop(file);
    let fail = |out: Outcome| {
        let _ = std::fs::remove_file(&stage);
        out
    };
    if cancelled() {
        return fail(Outcome::Cancelled);
    }
    match got {
        Ok(_) if synced => {}
        Ok(_) => return fail(Outcome::Failed(ErrorCode::WriteFailed)),
        Err(NetError::Forbidden) => return fail(Outcome::Failed(ErrorCode::Forbidden)),
        Err(_) => return fail(Outcome::Failed(ErrorCode::ModelDownloadFailed)),
    }
    // 디스크에 놓인 것을 다시 읽어 맞춘다.
    match hash_file(&stage, &cancelled) {
        Some((len, hex)) if len == spec.bytes && hex == spec.sha256 => {}
        Some(_) => return fail(Outcome::Failed(ErrorCode::ModelHashMismatch)),
        None if cancelled() => return fail(Outcome::Cancelled),
        None => return fail(Outcome::Failed(ErrorCode::ModelDownloadFailed)),
    }
    // 옮겨 넣기는 상태 잠금 안에서: 그만두기(모두 제거·지우기)가 깃발을 세운 뒤에는 옮기지 않는다.
    let st = dl.lock();
    if cancelled() {
        drop(st);
        return fail(Outcome::Cancelled);
    }
    let placed = place(&stage, &dst);
    drop(st);
    match placed {
        Ok(()) => Outcome::Done,
        Err(c) => fail(Outcome::Failed(c)),
    }
}

/// `<file>.<번호>.part` 꼴의 지난 단계 파일을 지운다.
fn remove_stale_parts(dir: &Path, file: &str) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(mid) = name.strip_prefix(file).and_then(|r| r.strip_prefix('.')).and_then(|r| r.strip_suffix(".part"))
        else {
            continue;
        };
        if !mid.is_empty() && mid.bytes().all(|b| b.is_ascii_digit()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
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
