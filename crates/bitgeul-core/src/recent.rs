//! 최근 문서 목록(`<data_dir>/recent.json`). 첫 화면과 `/최근`이 보인다.
//!
//! 경로는 여기와 핵심부 안에만 있다. 화면에는 이름·번호·연 시각만 간다.
//! 끄면 목록을 비우고 더 적지 않는다. 모두 제거: `wipe::DATA_ENTRIES`의 `recent.json`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::fsio;
use crate::protocol::{ErrorCode, RecentDoc, RecentList};

/// 파일 이름(데이터 폴더 바로 아래).
pub const FILE_NAME: &str = "recent.json";
/// 목록에 두는 가장 많은 수.
pub const MAX: usize = 20;
/// 읽는 크기 한도(이보다 크면 우리가 쓴 것이 아니다).
const MAX_BYTES: u64 = 256 * 1024;
/// 파일이 있는지 확인하기를 기다리는 한도. 넘으면 그 줄은 그대로 둔다(끊긴 네트워크 드라이브).
pub const CHECK_WAIT: Duration = Duration::from_secs(2);

#[derive(Serialize, Deserialize, Default)]
struct Stored {
    version: u32,
    #[serde(default)]
    off: bool,
    /// 마지막으로 준 번호. 번호는 다시 쓰지 않는다(화면의 낡은 줄이 다른 문서를 열지 않게).
    #[serde(default)]
    last: u32,
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Serialize, Deserialize)]
struct Item {
    id: u32,
    path: PathBuf,
    opened: u64,
}

/// 읽고 고쳐 쓰기를 한 줄로 세운다.
fn guard() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
struct Seen {
    /// 지난 확인에서 없던 파일. 목록에서 감춘다.
    missing: HashSet<PathBuf>,
    /// 아직 답이 없는 확인. 같은 경로를 또 묻지 않는다(멈춘 드라이브에 스레드가 쌓이지 않게).
    asking: HashSet<PathBuf>,
}

fn seen() -> MutexGuard<'static, Seen> {
    static SEEN: std::sync::OnceLock<Mutex<Seen>> = std::sync::OnceLock::new();
    SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// 분명히 없는 것만 `true`(그 자리에 없거나 보통 파일이 아니다). 다른 오류(연결 끊김 등)는 모르는 것이라 둔다.
fn gone(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(m) => !m.file_type().is_file(),
        Err(e) => matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory),
    }
}

/// 없거나 깨졌으면 빈 목록.
fn load(data_dir: &Path) -> Stored {
    let file = data_dir.join(FILE_NAME);
    let small = std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_file() && m.len() <= MAX_BYTES);
    let bytes = if small { fsio::read_plain(&file).unwrap_or_default() } else { Vec::new() };
    serde_json::from_slice::<Stored>(&bytes).ok().filter(|s| s.version == 1).unwrap_or_default()
}

fn store(data_dir: &Path, mut s: Stored) -> Result<(), ErrorCode> {
    s.version = 1;
    let bytes = serde_json::to_vec(&s).map_err(|_| ErrorCode::WriteFailed)?;
    fsio::ensure_private_dir(data_dir)?;
    fsio::write_atomic(&data_dir.join(FILE_NAME), &bytes)
}

/// 문서를 열었다(또는 다른 곳에 저장해 그 파일을 고치게 되었다). 같은 경로는 번호를 지키고 맨 앞으로 옮긴다.
/// 데이터 폴더 안의 파일(이름 없는 문서)과 UTF-8이 아닌 경로는 적지 않는다. 적지 못해도 여는 일은 그대로다.
pub fn note(data_dir: &Path, path: &Path, now_ms: u64) {
    let inside = std::fs::canonicalize(data_dir).is_ok_and(|d| path.starts_with(d)) || path.starts_with(data_dir);
    if inside || path.to_str().is_none() {
        return;
    }
    seen().missing.remove(path);
    let _g = guard();
    let mut s = load(data_dir);
    if s.off {
        return;
    }
    let id = match s.items.iter().position(|i| i.path == path) {
        Some(at) => s.items.remove(at).id,
        None => {
            s.last = s.last.saturating_add(1);
            s.last
        }
    };
    s.items.insert(0, Item { id, path: path.to_path_buf(), opened: now_ms });
    s.items.truncate(MAX);
    if let Err(code) = store(data_dir, s) {
        eprintln!("빛글: 최근 문서를 적지 못함: {code:?}");
    }
}

/// 화면에 보일 목록(새 것 먼저). 문서 파일은 만지지 않으므로 늘 바로 돌아온다. 지난 [`check`]에서 없던 것만 뺀다.
pub fn list(data_dir: &Path) -> RecentList {
    let s = load(data_dir);
    let seen = seen();
    let items: Vec<RecentDoc> = s
        .items
        .iter()
        .filter(|i| !seen.missing.contains(&i.path))
        .map(|i| RecentDoc { id: i.id, name: fsio::display_name(&i.path, &i.path), opened_at: i.opened })
        .collect();
    let hidden = (s.items.len() - items.len()) as u32;
    RecentList { enabled: !s.off, items, hidden }
}

/// 파일이 있는지 다른 스레드에서 확인하고(다시 생긴 것은 다시 보인다) 목록을 준다. [`CHECK_WAIT`] 안에 답이 없는 것은
/// 그대로 둔다. 늦게 온 답은 다음 목록에 반영된다.
pub fn check(data_dir: &Path) -> RecentList {
    check_with(data_dir, CHECK_WAIT, gone)
}

fn check_with(data_dir: &Path, wait: Duration, gone: fn(&Path) -> bool) -> RecentList {
    let (tx, rx) = mpsc::channel::<()>();
    let paths: Vec<PathBuf> = load(data_dir).items.into_iter().map(|i| i.path).collect();
    let mut waiting = 0;
    for path in paths {
        if !seen().asking.insert(path.clone()) {
            continue;
        }
        let (tx, asked) = (tx.clone(), path.clone());
        let started = std::thread::Builder::new().name("recent-check".into()).spawn(move || {
            let missing = gone(&asked);
            let mut s = seen();
            s.asking.remove(&asked);
            if missing {
                s.missing.insert(asked);
            } else {
                s.missing.remove(&asked);
            }
            drop(s);
            let _ = tx.send(());
        });
        match started {
            Ok(_) => waiting += 1,
            Err(_) => {
                seen().asking.remove(&path);
            }
        }
    }
    let until = Instant::now() + wait;
    while waiting > 0 && rx.recv_timeout(until.saturating_duration_since(Instant::now())).is_ok() {
        waiting -= 1;
    }
    list(data_dir)
}

/// 번호의 경로. 목록에 없거나 지금 파일이 없으면 `None`. 사용자가 고른 것 하나라 여기서 바로 확인한다.
pub fn path_of(data_dir: &Path, id: u32) -> Option<PathBuf> {
    load(data_dir).items.into_iter().find(|i| i.id == id).map(|i| i.path).filter(|p| fsio::is_plain_file(p))
}

/// 하나를 뺀다. 문서 파일은 건드리지 않는다.
pub fn remove(data_dir: &Path, id: u32) -> Result<(), ErrorCode> {
    let _g = guard();
    let mut s = load(data_dir);
    s.items.retain(|i| i.id != id);
    store(data_dir, s)
}

/// 모두 비운다.
pub fn clear(data_dir: &Path) -> Result<(), ErrorCode> {
    let _g = guard();
    let mut s = load(data_dir);
    s.items.clear();
    store(data_dir, s)
}

/// 켜고 끈다. 끄면 적어 둔 것도 지운다.
pub fn set_enabled(data_dir: &Path, on: bool) -> Result<(), ErrorCode> {
    let _g = guard();
    let mut s = load(data_dir);
    s.off = !on;
    if !on {
        s.items.clear();
    }
    store(data_dir, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, b"1").unwrap();
        p
    }

    fn names(data: &Path) -> Vec<String> {
        list(data).items.into_iter().map(|i| i.name).collect()
    }

    #[test]
    fn newest_first_same_number_and_at_most_twenty() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let (a, b) = (file(dir.path(), "가.hwpx"), file(dir.path(), "나.hwp"));
        note(&data, &a, 1);
        note(&data, &b, 2);
        let first = list(&data).items[1].id;
        note(&data, &a, 3);
        assert_eq!(names(&data), ["가.hwpx", "나.hwp"]);
        assert_eq!((list(&data).items[0].id, list(&data).items[0].opened_at), (first, 3));
        for i in 0..MAX + 3 {
            note(&data, &file(dir.path(), &format!("{i}.hwpx")), 10 + i as u64);
        }
        assert_eq!(list(&data).items.len(), MAX);
        assert_eq!(path_of(&data, first), None, "밀려난 것");
    }

    #[test]
    fn missing_files_are_hidden_and_private_folder_is_not_listed() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let a = file(dir.path(), "가.hwpx");
        note(&data, &a, 1);
        note(&data, &data.join("untitled").join("x.hwpx"), 2);
        let id = list(&data).items[0].id;
        std::fs::remove_file(&a).unwrap();
        assert_eq!(names(&data), ["가.hwpx"], "목록은 파일을 보지 않고 바로 준다");
        assert!(check(&data).items.is_empty());
        assert!(list(&data).items.is_empty(), "확인한 결과가 남는다");
        assert_eq!(list(&data).hidden, 1, "적혀 있는 것은 센다");
        assert_eq!(path_of(&data, id), None);
        std::fs::write(&a, b"2").unwrap();
        assert_eq!(check(&data).items.len(), 1);
        assert_eq!(names(&data), ["가.hwpx"]);
    }

    #[test]
    fn a_stuck_check_keeps_the_line_and_is_not_asked_twice() {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        fn stuck(_: &Path) -> bool {
            CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            std::thread::sleep(Duration::from_secs(5));
            true
        }
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let a = file(dir.path(), "가.hwpx");
        note(&data, &a, 1);
        let start = Instant::now();
        for _ in 0..2 {
            assert_eq!(check_with(&data, Duration::from_millis(50), stuck).items.len(), 1);
        }
        assert!(start.elapsed() < Duration::from_secs(4));
        assert_eq!(CALLS.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn remove_clear_off_and_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let (a, b) = (file(dir.path(), "가.hwpx"), file(dir.path(), "나.hwp"));
        note(&data, &a, 1);
        note(&data, &b, 2);
        let id = list(&data).items[0].id;
        remove(&data, id).unwrap();
        assert_eq!(names(&data), ["가.hwpx"]);
        assert!(b.exists(), "문서는 그대로");
        set_enabled(&data, false).unwrap();
        note(&data, &b, 3);
        assert_eq!(list(&data), RecentList { enabled: false, items: vec![], hidden: 0 });
        assert!(!std::fs::read_to_string(data.join(FILE_NAME)).unwrap().contains("hwp"), "경로가 남지 않는다");
        set_enabled(&data, true).unwrap();
        note(&data, &b, 4);
        assert_eq!(names(&data), ["나.hwp"]);
        clear(&data).unwrap();
        assert!(list(&data).items.is_empty());
        std::fs::write(data.join(FILE_NAME), b"{").unwrap();
        assert!(list(&data).items.is_empty());
        note(&data, &a, 5);
        assert_eq!(names(&data), ["가.hwpx"]);
    }
}
