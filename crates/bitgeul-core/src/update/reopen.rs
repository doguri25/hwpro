//! 열어 둔 탭 목록(`<data_dir>/reopen.json`). 다음에 켤 때 탭과 보던 쪽이 돌아오게 한다.
//!
//! 화면이 탭이 바뀔 때마다 적는다([`save_tabs`]) — 끝내기 흐름에 기대지 않아 앱이 죽어도 남는다. 새 버전을 깔 때는
//! [`save`]가 적는다. 이름 없는 문서는 넣지 않는다(다음 시작이 `untitled/`에서 되살린다).
//! 시작할 때 [`take`]가 읽는다. 읽을 때마다 시도 횟수를 올리고, 탭이 모두 자리 잡았다고 적히거나 정상으로 끝나면
//! ([`rest`]) 0으로 돌린다. 그러지 못한 채 [`MAX_TRIES`]번 읽혔으면 버린다 — 여는 중 앱이 꺼지는 문서가 켤 때마다
//! 되풀이되지 않게. 지금 찾을 수 없는 파일(늦거나 빠진 드라이브)은 [`MAX_MISSES`]번까지 목록에 남겨 다음에 다시 해 본다. 경로가 들어 있으므로 화면으로 보내지 않는다.
//!
//! 모두 제거: `wipe::DATA_ENTRIES`의 `reopen.json`.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::fsio;
use crate::protocol::ErrorCode;

/// 파일 이름(데이터 폴더 바로 아래).
pub const FILE_NAME: &str = "reopen.json";
/// 읽는 크기 한도(이보다 크면 우리가 쓴 것이 아니다).
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// 다시 적히지 않은 목록을 여는 가장 많은 횟수.
pub const MAX_TRIES: u32 = 2;
/// 찾을 수 없는 파일을 목록에 남겨 두는 가장 많은 시작 횟수.
pub const MAX_MISSES: u32 = 5;
/// 파일이 있는지 확인하기를 기다리는 한도. 답이 없는 것(끊긴 네트워크 드라이브)은 이번에는 열지 않는다.
const CHECK_WAIT: Duration = Duration::from_secs(2);

#[derive(Serialize, Deserialize)]
struct Reopen {
    version: u32,
    paths: Vec<String>,
    /// `paths`와 같은 차례의 보던 쪽(0부터). 모자라면 0.
    #[serde(default)]
    pages: Vec<u32>,
    /// 보고 있던 탭(`paths`의 자리).
    #[serde(default)]
    active: Option<usize>,
    #[serde(default)]
    tries: u32,
    /// `paths`와 같은 차례의, 이어서 찾지 못한 시작 횟수. 모자라면 0.
    #[serde(default)]
    misses: Vec<u32>,
}

/// 지금 찾을 수 없어 다음에 다시 해 볼 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub path: PathBuf,
    pub page: u32,
    pub misses: u32,
}

/// 되살릴 것: (경로, 쪽)의 차례와 보고 있던 것의 자리.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    pub tabs: Vec<(PathBuf, u32)>,
    pub active: Option<usize>,
    pub held: Vec<Held>,
}

fn read(data_dir: &Path) -> Option<Reopen> {
    let file = data_dir.join(FILE_NAME);
    if !std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_file() && m.len() <= MAX_BYTES) {
        return None;
    }
    serde_json::from_slice::<Reopen>(&fsio::read_plain(&file).ok()?).ok().filter(|r| r.version == 1)
}

fn write(data_dir: &Path, r: &Reopen) -> Result<(), ErrorCode> {
    let bytes = serde_json::to_vec(r).map_err(|_| ErrorCode::WriteFailed)?;
    fsio::ensure_private_dir(data_dir)?;
    fsio::write_atomic(&data_dir.join(FILE_NAME), &bytes)
}

/// 적은 것을 `Reopen`에 더한다. UTF-8이 아닌 경로는 뺀다(JSON에 그대로 적을 수 없다).
fn push(r: &mut Reopen, path: &Path, page: u32, misses: u32) -> bool {
    let Some(path) = path.to_str() else { return false };
    r.paths.push(path.to_owned());
    r.pages.push(page);
    r.misses.push(misses);
    true
}

fn empty(tries: u32) -> Reopen {
    Reopen { version: 1, paths: Vec::new(), pages: Vec::new(), active: None, tries, misses: Vec::new() }
}

fn put(data_dir: &Path, r: &Reopen) -> Result<(), ErrorCode> {
    if r.paths.is_empty() {
        forget(data_dir);
        return Ok(());
    }
    write(data_dir, r)
}

/// 탭 목록을 적는다. `held`(지금 찾을 수 없는 것)는 뒤에 붙인다. `settled`가 아니면(여는 중인 탭이 있음) 시도 횟수를
/// 지킨다. 하나도 없으면 있던 파일을 지운다.
pub fn save_tabs(
    data_dir: &Path,
    tabs: &[(PathBuf, u32)],
    active: Option<usize>,
    held: &[Held],
    settled: bool,
) -> Result<(), ErrorCode> {
    let tries = if settled { 0 } else { read(data_dir).map_or(0, |r| r.tries) };
    let mut r = empty(tries);
    for (i, (path, page)) in tabs.iter().enumerate() {
        let at = r.paths.len();
        if push(&mut r, path, *page, 0) && active == Some(i) {
            r.active = Some(at);
        }
    }
    for h in held {
        if !tabs.iter().any(|t| t.0 == h.path) {
            push(&mut r, &h.path, h.page, h.misses);
        }
    }
    put(data_dir, &r)
}

/// 경로들만 적는다(새 버전을 깔 때). 화면이 적어 둔 쪽과 보던 탭은 같은 경로면 지키고, 찾을 수 없던 것도 남긴다.
pub fn save(data_dir: &Path, paths: &[PathBuf]) -> Result<(), ErrorCode> {
    let old = read(data_dir).unwrap_or_else(|| empty(0));
    let at = |p: &Path| old.paths.iter().position(|o| Path::new(o) == p);
    let tabs: Vec<(PathBuf, u32)> =
        paths.iter().map(|p| (p.clone(), at(p).and_then(|i| old.pages.get(i).copied()).unwrap_or(0))).collect();
    let active = paths.iter().position(|p| at(p).is_some_and(|i| old.active == Some(i)));
    let held: Vec<Held> = old
        .paths
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let misses = old.misses.get(i).copied().filter(|m| *m > 0)?;
            Some(Held { path: PathBuf::from(p), page: old.pages.get(i).copied().unwrap_or(0), misses })
        })
        .collect();
    save_tabs(data_dir, &tabs, active, &held, true)
}

/// 정상으로 끝난다: 시도 횟수를 0으로 돌린다(여는 중 앱이 죽으면 이 길을 지나지 않는다).
pub fn rest(data_dir: &Path) {
    if let Some(mut r) = read(data_dir).filter(|r| r.tries > 0) {
        r.tries = 0;
        let _ = write(data_dir, &r);
    }
}

/// 있던 목록을 지운다(없으면 그대로).
pub fn forget(data_dir: &Path) {
    let _ = std::fs::remove_file(data_dir.join(FILE_NAME));
}

/// 목록을 읽고 시도 횟수를 올린다. 지금 있는 보통 파일을 차례대로 주고, 찾을 수 없는 것은 `held`로 남긴다. 분명히
/// 없는 것과 너무 여러 번 찾지 못한 것은 뺀다. 없거나 깨졌거나 너무 여러 번 읽혔으면 지우고 빈 목록. 횟수를 적지
/// 못하면 열지 않는다.
pub fn take(data_dir: &Path) -> Taken {
    let Some(mut r) = read(data_dir).filter(|r| r.tries < MAX_TRIES) else {
        forget(data_dir);
        return Taken::default();
    };
    r.tries += 1;
    if write(data_dir, &r).is_err() {
        return Taken::default();
    }
    let paths: Vec<PathBuf> = r.paths.iter().map(PathBuf::from).collect();
    let found = present(&paths);
    let mut out = Taken::default();
    let mut kept = empty(r.tries);
    for (i, (path, found)) in paths.into_iter().zip(found).enumerate() {
        let page = r.pages.get(i).copied().unwrap_or(0);
        let misses = match found {
            Found::There => 0,
            Found::Gone => continue,
            Found::Unknown => r.misses.get(i).copied().unwrap_or(0) + 1,
        };
        if misses >= MAX_MISSES {
            continue;
        }
        let at = kept.paths.len();
        push(&mut kept, &path, page, misses);
        if r.active == Some(i) {
            kept.active = Some(at);
        }
        if misses == 0 {
            if r.active == Some(i) {
                out.active = Some(out.tabs.len());
            }
            out.tabs.push((path, page));
        } else {
            out.held.push(Held { path, page, misses });
        }
    }
    // 열 것이 없으면 여는 중에 죽을 일도 없다.
    if out.tabs.is_empty() {
        kept.tries = 0;
    }
    let _ = put(data_dir, &kept);
    out
}

#[derive(Clone, Copy)]
enum Found {
    There,
    /// 다른 것이 든 그 폴더에 파일이 없거나, 있어도 보통 파일이 아니다.
    Gone,
    /// 답이 없거나 폴더째 보이지 않거나 폴더가 비었다(늦거나 빠진 드라이브, 붙지 않은 마운트 지점).
    Unknown,
}

fn look(path: &Path) -> Found {
    if !path.is_absolute() {
        return Found::Gone;
    }
    if fsio::is_plain_file(path) {
        return Found::There;
    }
    match std::fs::metadata(path) {
        Ok(_) => Found::Gone,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && path.parent().is_some_and(has_entries) => Found::Gone,
        Err(_) => Found::Unknown,
    }
}

/// 무엇이든 든 폴더인가. 빈 폴더는 아직 붙지 않은 마운트 지점일 수 있어 그 안의 파일을 지운 것으로 치지 않는다.
fn has_entries(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_some())
}

/// 경로마다 다른 스레드에서 본다. [`CHECK_WAIT`] 안에 답이 없으면 모르는 것으로 친다.
fn present(paths: &[PathBuf]) -> Vec<Found> {
    let (tx, rx) = mpsc::channel();
    let mut waiting = 0;
    for (i, path) in paths.iter().enumerate() {
        let (tx, path) = (tx.clone(), path.clone());
        let started = std::thread::Builder::new().name("reopen-check".into()).spawn(move || tx.send((i, look(&path))));
        waiting += usize::from(started.is_ok());
    }
    let mut out = vec![Found::Unknown; paths.len()];
    let until = Instant::now() + CHECK_WAIT;
    while waiting > 0 {
        let Ok((i, found)) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) else { break };
        out[i] = found;
        waiting -= 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(t: Taken) -> Vec<PathBuf> {
        t.tabs.into_iter().map(|x| x.0).collect()
    }

    #[test]
    fn keeps_order_page_and_active_without_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let (a, b, gone) = (dir.path().join("가.hwpx"), dir.path().join("b.hwp"), dir.path().join("없음.hwpx"));
        std::fs::write(&a, b"1").unwrap();
        std::fs::write(&b, b"2").unwrap();
        let tabs = [(b.clone(), 3), (gone, 1), (a.clone(), 7), (dir.path().to_path_buf(), 0)];
        save_tabs(&data, &tabs, Some(2), &[], true).unwrap();
        let t = take(&data);
        assert_eq!(t, Taken { tabs: vec![(b.clone(), 3), (a.clone(), 7)], active: Some(1), held: vec![] });
        // 깔 때 경로만 다시 적어도 쪽과 보던 탭이 남는다.
        save(&data, &[a.clone(), b.clone()]).unwrap();
        assert_eq!(take(&data), Taken { tabs: vec![(a, 7), (b, 3)], active: Some(0), held: vec![] });
    }

    #[test]
    fn a_list_that_is_never_written_again_is_given_up() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let a = dir.path().join("가.hwpx");
        std::fs::write(&a, b"1").unwrap();
        save(&data, std::slice::from_ref(&a)).unwrap();
        for _ in 0..MAX_TRIES {
            assert_eq!(paths(take(&data)), std::slice::from_ref(&a));
        }
        assert!(take(&data).tabs.is_empty());
        assert!(!data.join(FILE_NAME).exists());
    }

    #[test]
    fn empty_list_and_broken_file_leave_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);
        std::fs::write(&file, b"old").unwrap();
        save(dir.path(), &[]).unwrap();
        assert!(!file.exists());
        for broken in ["{", "{\"version\":2,\"paths\":[\"/etc/hostname\"]}"] {
            std::fs::write(&file, broken).unwrap();
            assert!(take(dir.path()).tabs.is_empty(), "{broken}");
            assert!(!file.exists());
        }
        std::fs::write(&file, "{\"version\":1,\"paths\":[\"a.hwp\"]}").unwrap();
        assert!(take(dir.path()).tabs.is_empty(), "상대 경로는 열지 않는다");
    }

    #[test]
    fn a_file_in_a_missing_folder_is_kept_for_next_time_but_not_forever() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let drive = dir.path().join("드라이브");
        let (a, far) = (dir.path().join("가.hwpx"), drive.join("나.hwp"));
        std::fs::write(&a, b"1").unwrap();
        save_tabs(&data, &[(a.clone(), 0), (far.clone(), 4)], Some(1), &[], true).unwrap();
        let t = take(&data);
        assert_eq!(paths(Taken { tabs: t.tabs, ..Taken::default() }), std::slice::from_ref(&a));
        assert_eq!(t.held, [Held { path: far.clone(), page: 4, misses: 1 }]);
        // 화면이 돌아온 것만으로 다시 적어도 남는다.
        save_tabs(&data, &[(a.clone(), 0)], Some(0), &t.held, true).unwrap();
        std::fs::create_dir(&drive).unwrap();
        std::fs::write(&far, b"2").unwrap();
        assert_eq!(take(&data).tabs, [(a.clone(), 0), (far.clone(), 4)]);
        std::fs::remove_dir_all(&drive).unwrap();
        for n in 1..MAX_MISSES {
            assert_eq!(take(&data).held.len(), 1, "{n}");
            rest(&data);
        }
        assert!(take(&data).held.is_empty());
    }

    #[test]
    fn a_normal_exit_or_a_settled_list_starts_the_count_again() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let a = dir.path().join("가.hwpx");
        std::fs::write(&a, b"1").unwrap();
        save(&data, std::slice::from_ref(&a)).unwrap();
        for _ in 0..4 {
            assert_eq!(take(&data).tabs.len(), 1);
            // 여는 중에 적은 것은 횟수를 지키고, 정상으로 끝나면 0이 된다.
            save_tabs(&data, &[(a.clone(), 0)], None, &[], false).unwrap();
            rest(&data);
        }
        for _ in 0..MAX_TRIES {
            assert_eq!(take(&data).tabs.len(), 1);
            save_tabs(&data, &[(a.clone(), 0)], None, &[], false).unwrap();
        }
        assert!(take(&data).tabs.is_empty(), "적지 못한 채 두 번 죽으면 버린다");
    }

    #[test]
    fn a_file_missing_from_an_empty_folder_is_not_yet_known_to_be_gone() {
        // 붙지 않은 마운트 지점은 빈 폴더로 남는다.
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let mount = dir.path().join("자료");
        std::fs::create_dir(&mount).unwrap();
        let far = mount.join("맨 위.hwpx");
        save_tabs(&data, &[(far.clone(), 2)], Some(0), &[], true).unwrap();
        assert_eq!(take(&data).held, [Held { path: far.clone(), page: 2, misses: 1 }]);
        std::fs::write(&far, b"1").unwrap();
        assert_eq!(take(&data).tabs, [(far, 2)]);
    }
}
