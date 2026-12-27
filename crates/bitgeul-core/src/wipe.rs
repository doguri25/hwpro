//! 빛글과 데이터 모두 제거(첫 바퀴 A3, `wipe_plan`·`wipe_run`).
//!
//! **이 앱이 만든 데이터만** 지운다. 사용자의 문서 파일은 건드리지 않고, 실행 파일도 지우지 않는다(화면이 운영체제 방식을 안내한다).
//!
//! 지키는 규칙(잘못 지우면 되돌릴 수 없으므로 겹겹이):
//! 1. **이름 허용 목록.** `data_dir`(·따로 둔 `cache_dir`) **바로 아래의, 아래 표에 있는 이름만** 지운다. 표에 없는 것은 보지도 않는다.
//! 2. **표식 파일.** 핵심부가 데이터 폴더를 새로 만들 때(없거나 비어 있을 때, 또는 앱이 `own_dir_name`을 넣었고 폴더 이름이 그와 같을 때) [`MARKER_NAME`]을 둔다(`ensure_marker`,
//!    `DocManager`를 만들 때 한 번). 표식이 없는 폴더에서는 아무것도 지우지 않고 `WIPE_BLOCKED` — 설정이 잘못돼
//!    `data_dir`가 홈 폴더 같은 곳을 가리켜도 지우지 않게. 그 밖에 이미 내용이 있는 폴더에는 표식을 새로 두지 않는다. 표식은 맨 마지막에 지운다.
//! 3. **안쪽 확인.** 지우기 전에 `canonicalize`한 경로가 `canonicalize`한 뿌리 안쪽인지 본다. 심볼릭 링크는 따라가지 않고
//!    링크 자체만 지운다(내려갈 때도 `symlink_metadata`). 다른 파일 시스템(마운트 지점)으로는 내려가지 않는다(유닉스: 장치 번호).
//! 4. **뿌리 모양.** 비었거나, 루트(`/`)거나, 홈 폴더 자체(또는 그 위)거나, 경로 마디가 둘 이하면 무조건 막는다.
//!
//! 차례(`run`): 막힘 확인(이름 없는 문서·녹음 중·뿌리) → 열린 문서 저장(`flush_all`, 저장 못 한 문서가 있으면 막음)
//! → 모든 세션 닫기 → 기본 앱 되돌리기(`crate::defaults`) → 보안 저장소의 키(닿지 못해도 멈추지 않고 `keysRemoved: false`) → 데이터 하위 항목 → 설정 → 표식.
//! 중간에 하나가 실패해도 나머지를 계속 지우고(`leftover`로 센다), 표식이 남아 있으니 다시 부르면 남은 것을 이어 지운다.
//!
//! 응답(`WipePlan`·`WipeDone`)에는 경로가 없다(종류·개수·바이트만).

use std::fs::{self, Metadata};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use crate::config::CoreConfig;
use crate::fsio;
use crate::protocol::ErrorCode;
use crate::secret::SecretKey;
use crate::session::DocManager;

/// 데이터 폴더 표식 파일 이름. 이 파일이 있는 폴더만 모두 제거가 손댄다.
pub const MARKER_NAME: &str = ".bitgeul-data";

/// 표식 파일 내용(고정 문구 한 줄).
const MARKER_TEXT: &[u8] = "빛글 앱 데이터 폴더 표식입니다. 빛글의 '모두 제거'는 이 파일이 있는 폴더의 정해진 항목만 지웁니다.\n".as_bytes();

/// 열린 문서 저장을 기다리는 한도.
const FLUSH_WAIT: Duration = Duration::from_secs(30);
/// 음성 모델 받기를 그만두게 하고 끝나기를 기다리는 한도(E2).
const MODEL_CANCEL_WAIT: Duration = Duration::from_secs(10);
/// 돌던 전사가 그만두기를 기다리는 한도(넘어도 지운다 — 더는 쓰지 못한다).
const TRANSCRIBE_CANCEL_WAIT: Duration = Duration::from_secs(5);
/// 새 버전 받기를 그만두게 하고 끝나기를 기다리는 한도(U2).
const UPDATE_CANCEL_WAIT: Duration = Duration::from_secs(10);
/// 세션을 닫고(마지막 저장) 작업 스레드가 끝나기를 기다리는 한도.
const CLOSE_WAIT: Duration = Duration::from_secs(30);

/// 지울 것의 종류(화면이 이름·크기로 보인다).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WipeKind {
    Settings,
    History,
    Untitled,
    Recordings,
    Models,
    Cache,
    Logs,
    Keys,
}

/// 화면에 보이는 차례.
const KIND_ORDER: [WipeKind; 8] = [
    WipeKind::History,
    WipeKind::Untitled,
    WipeKind::Recordings,
    WipeKind::Models,
    WipeKind::Cache,
    WipeKind::Logs,
    WipeKind::Settings,
    WipeKind::Keys,
];

/// `data_dir` 바로 아래에서 지우는 이름(지우는 차례 그대로 — 설정이 마지막). 여기 없는 이름은 건드리지 않는다.
/// 새 기능이 데이터 폴더 바로 아래에 새 이름을 만들면 **여기에 한 줄 더해야** 모두 제거가 지운다.
///
/// | 이름 | 만드는 곳 |
/// |---|---|
/// | `history` | 받은 원본 보관 `archive.rs`(`history/index.json`, `history/<id>/original`, `before-revert-*`), 지난 모습 `history/store.rs`(`versions.jsonl`, `packs/`) |
/// | `untitled` | 이름 없는 새 문서 `session/untitled.rs` |
/// | `recordings` | 녹음 `rec/store.rs`(E1) `recordings/<recId>/{audio.wav, meta.json}`, 전사·요약(E2·E3)도 같은 폴더 |
/// | `models` | 음성 모델 `stt/model.rs`(E2) `models/<file>`(해시가 맞은 것만) |
/// | `cache` | `CoreConfig::cache_dir`의 기본 자리(`data_dir/cache`): (앞으로) 인쇄 임시 PDF B2 `cache/print/`, 모델 내려받기 단계 파일 E2 `cache/downloads/`, 받은 새 버전 U2 `cache/updates/` |
/// | `logs` | (앞으로) 오류 기록(기술문서 "앱 데이터가 놓이는 곳": 우분투는 데이터 폴더의 `logs`). 지금은 파일로 남기지 않는다 |
/// | `words.json` | 낱말 목록 `rec/vocab.rs`(R3b) |
/// | `reopen.json` | 새 버전으로 다시 켠 뒤 열 문서 경로 `update/reopen.rs`(U2). 시작할 때 한 번 읽고 지운다 |
/// | `recent.json` | 최근 문서 경로 `recent.rs` |
/// | `ai_off.bin` | AI를 끈 파일과 녹음의 번호 `ai/off.rs` |
/// | `settings.json` | 설정 파일 `update/settings.rs`(U2, 자동 업데이트 켬·끔) |
/// | `WebKitCache` … `hsts-storage.sqlite` | 우분투의 웹뷰(Tauri가 웹뷰의 데이터·캐시 자리를 앱 데이터 폴더로 준다: tauri `manager/webview.rs`, wry `webkitgtk/web_context.rs`) |
///
/// 이 밖에 이름 뒤의 [`interrupted_write`](`fsio`가 쓰다 끊긴 임시 파일)도 같은 종류로 지운다.
const DATA_ENTRIES: &[(&str, WipeKind)] = &[
    ("history", WipeKind::History),
    ("untitled", WipeKind::Untitled),
    ("recordings", WipeKind::Recordings),
    ("models", WipeKind::Models),
    ("cache", WipeKind::Cache),
    ("logs", WipeKind::Logs),
    // 아래는 우분투의 웹뷰(WebKitGTK)가 같은 폴더에 두는 것. 화면이 쓰는 `localStorage`는 설정, 나머지 임시 저장은 임시 파일로 센다.
    ("WebKitCache", WipeKind::Cache),
    ("CacheStorage", WipeKind::Cache),
    ("localstorage", WipeKind::Settings),
    ("databases", WipeKind::Settings),
    ("storage", WipeKind::Settings),
    ("cookies", WipeKind::Settings),
    ("mediakeys", WipeKind::Settings),
    ("serviceworkers", WipeKind::Settings),
    ("deviceidhashsalts", WipeKind::Settings),
    ("itp", WipeKind::Settings),
    ("hsts-storage.sqlite", WipeKind::Settings),
    ("words.json", WipeKind::Settings),
    ("reopen.json", WipeKind::Settings),
    ("recent.json", WipeKind::Settings),
    ("ai_off.bin", WipeKind::Settings),
    ("settings.json", WipeKind::Settings),
];

/// `cache_dir`를 데이터 폴더 밖에 따로 둔 때 그 바로 아래에서 지우는 이름. 기본(`data_dir/cache`)이면 위 `cache` 한 줄이 맡는다.
/// `print`: 인쇄 임시 PDF(B2), `downloads`: 내려받는 중인 파일(E2가 이 이름을 쓰거나 여기 한 줄 더한다), `updates`: 받은 새 버전(U2).
const CACHE_ENTRIES: &[(&str, WipeKind)] =
    &[("print", WipeKind::Cache), ("downloads", WipeKind::Cache), ("updates", WipeKind::Cache)];

/// 지울 것 한 종류.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WipeItem {
    pub kind: WipeKind,
    /// 파일 수(키는 저장된 항목 수).
    pub count: u64,
    pub bytes: u64,
}

/// 지금은 지울 수 없는 까닭(화면 안내용).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockReason {
    /// 이름을 정하지 않은 문서가 남아 있다.
    Untitled,
    /// 녹음 중이다.
    Recording,
    /// 데이터 폴더를 빛글 것으로 알아볼 수 없다(표식 없음, 뿌리 모양이 위험함).
    Folder,
}

/// `wipe_plan`의 답. 경로가 없다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WipePlan {
    /// 늘 같은 차례의 여덟 종류(없으면 0).
    pub items: Vec<WipeItem>,
    /// 이름을 정하지 않은 문서 수(열린 것 + 보관함에만 있는 것).
    pub untitled_docs: u32,
    pub blocked: bool,
    /// 막힌 까닭(막히지 않았으면 `null`). 여럿이면 앞의 것: 이름 없는 문서 → 녹음 → 폴더.
    pub reason: Option<BlockReason>,
}

/// `wipe_run`의 답.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WipeDone {
    pub removed_bytes: u64,
    /// 보안 저장소의 키를 지웠다(없던 것도 지운 것으로 본다). 저장소에 닿지 못하면 false.
    pub keys_removed: bool,
    /// 지우지 못한 항목 수(허용 목록의 이름 + 표식). 0이 아니면 다시 부르면 이어 지운다.
    pub leftover: u32,
}

/// 녹음 중인가(E1: 설정이 쥔 녹음기). 녹음 중에는 `recordings/`의 소리 파일을 쓰고 있으므로 막는다. 멈춘 뒤의 전사는 막지
/// 않는다 — 지우기 앞서 그만두게 한다.
fn recording_active(docs: &DocManager) -> bool {
    docs.config().recorder.is_listening()
}

// ---- 표식 ----

/// 핵심부가 데이터 폴더를 새로 만들 때 표식을 둔다(`DocManager`를 만들 때 한 번 부른다).
/// 폴더가 없으면 만들고(유닉스 0700) 표식을 쓴다. 있는데 비어 있으면 표식만 쓴다. 이미 내용이 있으면(표식 포함) 아무것도 하지 않는다.
/// 예외 하나: `cfg.own_dir_name`이 있고 데이터 폴더의 마지막 마디가 그 이름과 정확히 같으면, 비어 있지 않아도 표식을 둔다
/// (우분투에서는 웹뷰가 창을 만들면서 같은 폴더에 먼저 파일을 쓴다). 이 길도 아래의 안전 확인을 모두 거친다.
/// `cache_dir`가 기본 자리(`data_dir/cache`)가 아니면 그 폴더에도 같은 규칙(이름 예외는 없다). 실패해도 시작을 막지 않는다(그러면 모두 제거가 막힌다).
pub fn ensure_marker(cfg: &CoreConfig) -> bool {
    // 두기 전에 본다: 이미 있었으면 전에 쓴 적이 있는 데이터 폴더다("새 버전으로 바뀌었습니다"가 본다).
    let had = fs::symlink_metadata(cfg.data_dir.join(MARKER_NAME)).is_ok_and(|m| m.file_type().is_file());
    place_marker(&cfg.data_dir, cfg.own_dir_name.as_deref());
    if cfg.cache_dir != cfg.data_dir.join("cache") && !cfg.cache_dir.starts_with(&cfg.data_dir) {
        place_marker(&cfg.cache_dir, None);
    }
    had
}

/// 경로의 마지막 마디가 `name`과 정확히 같은가(대소문자 구분).
fn last_component_is(p: &Path, name: &str) -> bool {
    p.file_name().is_some_and(|n| n == std::ffi::OsStr::new(name))
}

fn place_marker(dir: &Path, own_name: Option<&str>) {
    if root_shape_unsafe(dir) {
        return;
    }
    // 이름으로 알아보는 길: 비어 있지 않아도 되지만 마지막 마디가 앱 식별자와 같아야 한다.
    let by_name = own_name.is_some_and(|n| !n.is_empty() && last_component_is(dir, n));
    let fresh = match fs::read_dir(dir) {
        Ok(mut rd) => rd.next().is_none(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if fsio::ensure_private_dir(dir).is_err() {
                return;
            }
            true
        }
        Err(_) => false,
    };
    if !fresh && !by_name {
        return;
    }
    // 만든 뒤 다시 정규화한 모양도 본다(링크를 따라가니 위험한 자리일 수 있다).
    match fs::canonicalize(dir) {
        Ok(c) if !root_shape_unsafe(&c) => {
            if by_name && !fresh {
                // 링크가 다른 자리를 가리키면 거기에 표식을 두지 않는다: 가리키는 곳의 이름도 같아야 하고, 폴더여야 한다.
                if !own_name.is_some_and(|n| last_component_is(&c, n)) || !c.is_dir() {
                    return;
                }
            }
        }
        _ => return,
    }
    // 이미 표식이 있으면(내용이 있는 폴더) 다시 쓰지 않는다.
    if !fresh && fs::symlink_metadata(dir.join(MARKER_NAME)).is_ok() {
        return;
    }
    if fsio::write_atomic(&dir.join(MARKER_NAME), MARKER_TEXT).is_err() {
        eprintln!("빛글: 데이터 폴더 표식을 두지 못함");
    }
}

// ---- 뿌리 ----

/// 경로 모양만으로 위험한 뿌리인가: 비었거나, 루트거나, 이름 마디가 둘 이하거나, 홈 폴더 자체(또는 그 위)다.
/// 상대 경로·`..`가 든 경로도 위험으로 본다(정규화한 경로를 넣는다).
pub fn root_shape_unsafe(p: &Path) -> bool {
    if p.as_os_str().is_empty() || !p.is_absolute() {
        return true;
    }
    let mut normal = 0usize;
    for c in p.components() {
        match c {
            Component::Normal(_) => normal += 1,
            Component::RootDir | Component::Prefix(_) => {}
            Component::CurDir | Component::ParentDir => return true,
        }
    }
    if normal <= 2 {
        return true;
    }
    if let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        let home = PathBuf::from(home);
        let home = fs::canonicalize(&home).unwrap_or(home);
        if home.starts_with(p) {
            return true;
        }
    }
    false
}

/// 지울 뿌리 하나: 정규화한 경로, 그 아래 허용 이름, 장치 번호.
struct Root {
    canon: PathBuf,
    entries: &'static [(&'static str, WipeKind)],
    dev: Option<u64>,
}

/// 뿌리를 본다. 없으면 `Ok(None)`(지울 것이 없다). 위험하거나 표식이 없으면 `Err`.
fn check_root(dir: &Path, entries: &'static [(&'static str, WipeKind)]) -> Result<Option<Root>, ()> {
    if root_shape_unsafe(dir) {
        return Err(());
    }
    match fs::symlink_metadata(dir) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
    }
    let canon = fs::canonicalize(dir).map_err(|_| ())?;
    if root_shape_unsafe(&canon) {
        return Err(());
    }
    let meta = fs::metadata(&canon).map_err(|_| ())?;
    if !meta.is_dir() {
        return Err(());
    }
    // 표식은 보통 파일이어야 한다(링크 표식은 받지 않는다).
    if !fs::symlink_metadata(canon.join(MARKER_NAME)).is_ok_and(|m| m.file_type().is_file()) {
        return Err(());
    }
    Ok(Some(Root { dev: dev_of(&meta), canon, entries }))
}

/// 지울 뿌리들(따로 둔 캐시 폴더 먼저, 데이터 폴더 나중). 하나라도 위험하거나 표식이 없으면 `Err`.
fn roots(cfg: &CoreConfig) -> Result<Vec<Root>, ()> {
    let data = check_root(&cfg.data_dir, DATA_ENTRIES)?;
    let mut out = Vec::new();
    if !cache_inside_data(cfg, data.as_ref()) {
        if let Some(cache) = check_root(&cfg.cache_dir, CACHE_ENTRIES)? {
            out.push(cache);
        }
    }
    out.extend(data);
    Ok(out)
}

/// 캐시 폴더가 데이터 폴더 안이면(기본 `data_dir/cache` 포함) 따로 다루지 않는다 — 안에 든 `cache`는 데이터 쪽 허용 목록이 맡고,
/// 다른 이름이면 목록 밖이라 건드리지 않는다.
fn cache_inside_data(cfg: &CoreConfig, data: Option<&Root>) -> bool {
    if cfg.cache_dir.starts_with(&cfg.data_dir) {
        return true;
    }
    match (data, fs::canonicalize(&cfg.cache_dir)) {
        (Some(d), Ok(c)) => c.starts_with(&d.canon),
        _ => false,
    }
}

#[cfg(unix)]
fn dev_of(m: &Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(m.dev())
}

#[cfg(not(unix))]
fn dev_of(_: &Metadata) -> Option<u64> {
    None
}

/// 이 자리의 파일 시스템([`remove_tree`]의 `dev`).
pub(crate) fn dev_at(path: &Path) -> Option<u64> {
    dev_of(&fs::symlink_metadata(path).ok()?)
}

/// `name`이 `entry`를 쓰다 끊긴 임시 파일(`.<이름>.bitgeul-<pid>-<순번>.tmp`, `fsio`)인가.
fn interrupted_write(name: &str, entry: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    name.strip_prefix('.')
        .and_then(|n| n.strip_prefix(entry))
        .and_then(|n| n.strip_prefix(".bitgeul-"))
        .and_then(|n| n.strip_suffix(".tmp"))
        .and_then(|n| n.split_once('-'))
        .is_some_and(|(pid, seq)| digits(pid) && digits(seq))
}

/// 이 뿌리에서 지울 이름들: 쓰다 끊긴 임시 파일 먼저, 그다음 허용 목록(차례 그대로).
fn names(root: &Root) -> Vec<(String, WipeKind)> {
    let mut out: Vec<(String, WipeKind)> = fs::read_dir(&root.canon)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let kind = root.entries.iter().find(|(entry, _)| interrupted_write(&name, entry))?.1;
            Some((name, kind))
        })
        .collect();
    out.extend(root.entries.iter().map(|&(n, k)| (n.to_owned(), k)));
    out
}

/// 뿌리 바로 아래 허용 이름 하나의 자리. 링크가 아니면 정규화해서 뿌리 바로 아래인지 본다. 아니면 `None`(건드리지 않는다).
fn entry_path(root: &Root, name: &str) -> Option<PathBuf> {
    let p = root.canon.join(name);
    let meta = fs::symlink_metadata(&p).ok()?;
    if meta.file_type().is_symlink() {
        // 링크 자체만 다룬다(대상은 보지 않는다).
        return Some(p);
    }
    let c = fs::canonicalize(&p).ok()?;
    (c.parent() == Some(root.canon.as_path()) && c.starts_with(&root.canon)).then_some(p)
}

// ---- 재기와 지우기 ----

/// (파일 수, 바이트). 링크는 따라가지 않고 하나로 센다(바이트 0). 다른 파일 시스템으로 내려가지 않는다.
fn measure(path: &Path, dev: Option<u64>) -> (u64, u64) {
    let Ok(m) = fs::symlink_metadata(path) else { return (0, 0) };
    let ft = m.file_type();
    if ft.is_symlink() {
        return (1, 0);
    }
    if !ft.is_dir() {
        return (1, m.len());
    }
    if dev.is_some() && dev_of(&m) != dev {
        return (0, 0);
    }
    let Ok(rd) = fs::read_dir(path) else { return (0, 0) };
    rd.flatten().map(|e| measure(&e.path(), dev)).fold((0, 0), |(c, b), (c2, b2)| (c + c2, b + b2))
}

/// 지운다. 모두 지웠으면(처음부터 없었으면) true. 링크는 링크만, 다른 파일 시스템은 내려가지 않고 남긴다.
pub(crate) fn remove_tree(path: &Path, dev: Option<u64>, removed: &mut u64) -> bool {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
    };
    let ft = m.file_type();
    if ft.is_symlink() || !ft.is_dir() {
        return match fs::remove_file(path) {
            Ok(()) => {
                if ft.is_file() {
                    *removed += m.len();
                }
                true
            }
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
    }
    if dev.is_some() && dev_of(&m) != dev {
        return false;
    }
    let Ok(rd) = fs::read_dir(path) else { return false };
    let mut all = true;
    for ent in rd {
        match ent {
            Ok(ent) => all &= remove_tree(&ent.path(), dev, removed),
            Err(_) => all = false,
        }
    }
    all && match fs::remove_dir(path) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// 시험용: 이 자리(정규화 경로)를 다음 한 번 지우지 못한 것으로 친다(파일은 그대로).
#[cfg(any(test, feature = "testkit"))]
static FAIL_ONCE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

#[cfg(any(test, feature = "testkit"))]
pub fn fail_remove_once_for_test(path: &Path) {
    let p = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    FAIL_ONCE.lock().unwrap_or_else(|e| e.into_inner()).push(p);
}

#[cfg(any(test, feature = "testkit"))]
fn forced_failure(path: &Path) -> bool {
    let mut v = FAIL_ONCE.lock().unwrap_or_else(|e| e.into_inner());
    match v.iter().position(|p| p == path) {
        Some(i) => {
            v.remove(i);
            true
        }
        None => false,
    }
}

#[cfg(not(any(test, feature = "testkit")))]
fn forced_failure(_: &Path) -> bool {
    false
}

// ---- 명령 ----

/// 키가 저장돼 있으면 1(있고 없음만 본다 — 읽어 둔 답을 다시 쓴다). 저장소에 닿지 못하면 0.
fn key_count(cfg: &CoreConfig) -> u64 {
    match cfg.key_presence.saved(cfg.secret.as_ref(), SecretKey::Anthropic) {
        Ok(true) => 1,
        _ => 0,
    }
}

/// 막힌 까닭(지우기 전 확인). 이름 없는 문서 → 녹음 → 폴더 차례.
fn block_reason(docs: &DocManager, untitled: u32, roots_ok: bool) -> Option<BlockReason> {
    if untitled > 0 {
        Some(BlockReason::Untitled)
    } else if recording_active(docs) {
        Some(BlockReason::Recording)
    } else if !roots_ok {
        Some(BlockReason::Folder)
    } else {
        None
    }
}

/// `wipe_plan`: 종류별 개수·바이트. 아무것도 바꾸지 않는다. 뿌리를 알아볼 수 없으면 폴더 안은 재지 않는다(0).
pub fn plan(docs: &DocManager) -> WipePlan {
    let cfg = docs.config();
    let untitled = docs.untitled_unsaved_count();
    let roots = roots(cfg);
    let reason = block_reason(docs, untitled, roots.is_ok());
    let mut items: Vec<WipeItem> = KIND_ORDER.iter().map(|&kind| WipeItem { kind, count: 0, bytes: 0 }).collect();
    for root in roots.iter().flatten() {
        for (name, kind) in names(root) {
            let Some(p) = entry_path(root, &name) else { continue };
            let (c, b) = measure(&p, root.dev);
            if let Some(it) = items.iter_mut().find(|it| it.kind == kind) {
                it.count += c;
                it.bytes += b;
            }
        }
    }
    if let Some(it) = items.iter_mut().find(|it| it.kind == WipeKind::Keys) {
        it.count = key_count(cfg);
    }
    WipePlan { items, untitled_docs: untitled, blocked: reason.is_some(), reason }
}

/// `wipe_run`: 위 차례로 지운다. 지우기 전에 막히면 `WipeBlocked`(아무것도 바꾸지 않은 채). 저장하지 못한 문서가 있어도
/// `WipeBlocked`(문서는 열린 채로 둔다 — 고친 내용을 잃지 않게).
pub fn run(docs: &DocManager) -> Result<WipeDone, ErrorCode> {
    let cfg = docs.config();
    let roots = roots(cfg);
    if block_reason(docs, docs.untitled_unsaved_count(), roots.is_ok()).is_some() {
        return Err(ErrorCode::WipeBlocked);
    }
    let roots = roots.map_err(|_| ErrorCode::WipeBlocked)?;
    // 다 지울 때까지 새 녹음을 막는다(위에서 본 뒤 지우는 폴더에 녹음이 생기지 않게). 그 사이 시작됐으면 멈춘다.
    let Some(hold) = cfg.recorder.hold_start() else { return Err(ErrorCode::WipeBlocked) };

    // 열린 문서를 저장한다. 다 끝내지 못했거나 저장할 곳이 필요하거나 문제가 난 문서가 있으면 멈춘다.
    if !docs.flush_all(FLUSH_WAIT) || !docs.at_risk().is_empty() || docs.untitled_unsaved_count() > 0 {
        return Err(ErrorCode::WipeBlocked);
    }
    // 새 버전을 받는 중이면 그만두게 하고 받아 둔 것을 잊는다(U2). 까는 중이면 받은 파일을 쓰고 있으므로 멈춘다.
    if !crate::update::stop_for_wipe(cfg, UPDATE_CANCEL_WAIT) {
        return Err(ErrorCode::WipeBlocked);
    }
    // 모든 세션을 닫는다(마지막 저장까지 기다린다). 그 뒤에는 데이터 폴더에 쓰는 이가 없다.
    if !docs.close_all(CLOSE_WAIT) {
        return Err(ErrorCode::WipeBlocked);
    }
    // 화면에 남은 탭이 다시 적혀 경로가 든 `reopen.json`이 생기지 않게, 지우기 앞에 잊는다.
    docs.forget_tabs();

    // 음성 모델을 받는 중이면 그만두게 한다(E2). 그만두게 한 뒤에는 늦게 끝나도 `models/`에 옮기지 않으므로
    // 끝나기를 잠깐만 기다리고 지우기를 이어 간다(남은 단계 파일은 받기 스레드가 지운다).
    cfg.stt.cancel_download(MODEL_CANCEL_WAIT);
    // 멈춘 녹음을 다시 듣고 있으면 그만두게 한다. 늦게 끝나도 받아 적은 글을 쓰지 못한다.
    hold.stop_transcribing(TRANSCRIBE_CANCEL_WAIT);

    // 보안 저장소의 키. 닿지 못해도 멈추지 않는다.
    let keys_removed = cfg.secret.delete(SecretKey::Anthropic).is_ok();
    cfg.key_presence.forget();

    // 기본 앱을 우리가 바꿨으면 되돌리고 연결 목록에서 우리를 뺀다(설정 파일을 지우기 전에). 못 했으면 적어 둔 것이 든
    // 설정 파일을 남겨 다시 부를 때 이어 한다.
    let unhooked = crate::defaults::wipe(cfg);

    let mut removed = 0u64;
    let mut leftover = 0u32;
    for root in &roots {
        let mut left_here = 0u32;
        for (name, _) in names(root) {
            let raw = root.canon.join(&name);
            if fs::symlink_metadata(&raw).is_err() {
                continue; // 없다.
            }
            if !unhooked && name == crate::update::settings::FILE_NAME {
                left_here += 1;
                continue;
            }
            let ok = match entry_path(root, &name) {
                Some(p) if !forced_failure(&p) => remove_tree(&p, root.dev, &mut removed),
                _ => false,
            };
            if !ok {
                left_here += 1;
            }
        }
        // 표식은 맨 마지막, 이 뿌리의 허용 항목을 모두 지웠을 때만(남았으면 다시 불러 이어 지운다).
        if left_here == 0 {
            let marker = root.canon.join(MARKER_NAME);
            match fs::remove_file(&marker) {
                Ok(()) => {
                    // 빈 폴더면 폴더도 지운다(목록 밖 것이 남아 있으면 그대로 둔다).
                    let _ = fs::remove_dir(&root.canon);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => left_here += 1,
            }
        }
        leftover += left_here;
    }
    hold.forget_last();
    docs.forget_ai_off();
    Ok(WipeDone { removed_bytes: removed, keys_removed, leftover })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_shapes() {
        assert!(root_shape_unsafe(Path::new("")));
        assert!(root_shape_unsafe(Path::new("/")));
        assert!(root_shape_unsafe(Path::new("/home")));
        assert!(root_shape_unsafe(Path::new("/home/someone")));
        assert!(root_shape_unsafe(Path::new("relative/a/b/c")));
        assert!(root_shape_unsafe(Path::new("/a/b/../c/d")));
        assert!(!root_shape_unsafe(Path::new("/a/b/c")));
    }

    #[test]
    fn plan_json_has_kinds_in_order() {
        let v = serde_json::to_value(WipePlan {
            items: KIND_ORDER.iter().map(|&kind| WipeItem { kind, count: 0, bytes: 0 }).collect(),
            untitled_docs: 0,
            blocked: false,
            reason: None,
        })
        .unwrap();
        let kinds: Vec<&str> = v["items"].as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["history", "untitled", "recordings", "models", "cache", "logs", "settings", "keys"]);
        assert_eq!(v["untitledDocs"], 0);
        assert!(v["reason"].is_null());
    }
}
