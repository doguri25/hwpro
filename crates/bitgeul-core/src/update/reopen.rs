//! 열어 둔 탭 목록(`<data_dir>/reopen.json`). 다음에 켤 때 탭과 보던 쪽이 돌아오게 한다.
//!
//! 화면이 탭이 바뀔 때마다 적는다([`save_tabs`]) — 끝내기 흐름에 기대지 않아 앱이 죽어도 남는다. 새 버전을 깔 때는
//! [`save`]가 적는다. 이름 없는 문서는 넣지 않는다(다음 시작이 `untitled/`에서 되살린다).
//! 시작할 때 [`take`]가 읽는다. 읽을 때마다 시도 횟수를 올리고, 다시 적히지 않은 채 [`MAX_TRIES`]번 읽혔으면 버린다 —
//! 여는 중 앱이 꺼지는 문서가 켤 때마다 되풀이되지 않게. 경로가 들어 있으므로 화면으로 보내지 않는다.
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
/// 파일이 있는지 확인하기를 기다리는 한도. 답이 없는 것(끊긴 네트워크 드라이브)은 열지 않는다.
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
}

/// 되살릴 것: (경로, 쪽)의 차례와 보고 있던 것의 자리.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    pub tabs: Vec<(PathBuf, u32)>,
    pub active: Option<usize>,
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

/// 탭 목록을 적는다. 하나도 없으면 있던 파일을 지운다. UTF-8이 아닌 경로는 뺀다(JSON에 그대로 적을 수 없다).
pub fn save_tabs(data_dir: &Path, tabs: &[(PathBuf, u32)], active: Option<usize>) -> Result<(), ErrorCode> {
    let mut r = Reopen { version: 1, paths: Vec::new(), pages: Vec::new(), active: None, tries: 0 };
    for (i, (path, page)) in tabs.iter().enumerate() {
        let Some(path) = path.to_str() else { continue };
        if active == Some(i) {
            r.active = Some(r.paths.len());
        }
        r.paths.push(path.to_owned());
        r.pages.push(*page);
    }
    if r.paths.is_empty() {
        forget(data_dir);
        return Ok(());
    }
    write(data_dir, &r)
}

/// 경로들만 적는다(새 버전을 깔 때). 화면이 적어 둔 쪽과 보던 탭은 같은 경로면 지킨다.
pub fn save(data_dir: &Path, paths: &[PathBuf]) -> Result<(), ErrorCode> {
    let old = read(data_dir);
    let page_of = |p: &Path| {
        let old = old.as_ref()?;
        let at = old.paths.iter().position(|o| Path::new(o) == p)?;
        Some((old.pages.get(at).copied().unwrap_or(0), old.active == Some(at)))
    };
    let tabs: Vec<(PathBuf, u32)> = paths.iter().map(|p| (p.clone(), page_of(p).map_or(0, |x| x.0))).collect();
    let active = paths.iter().position(|p| page_of(p).is_some_and(|x| x.1));
    save_tabs(data_dir, &tabs, active)
}

/// 있던 목록을 지운다(없으면 그대로).
pub fn forget(data_dir: &Path) {
    let _ = std::fs::remove_file(data_dir.join(FILE_NAME));
}

/// 목록을 읽고 시도 횟수를 올린다. 지금 있는 보통 파일만 차례대로 준다. 없거나 깨졌거나 너무 여러 번 읽혔으면 지우고 빈
/// 목록. 횟수를 적지 못하면 열지 않는다.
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
    let there = present(&paths);
    let mut out = Taken::default();
    for (i, (path, there)) in paths.into_iter().zip(there).enumerate() {
        if !there {
            continue;
        }
        if r.active == Some(i) {
            out.active = Some(out.tabs.len());
        }
        out.tabs.push((path, r.pages.get(i).copied().unwrap_or(0)));
    }
    out
}

/// 경로마다 다른 스레드에서 보통 파일이 있는지 본다. [`CHECK_WAIT`] 안에 답이 없으면 없는 것으로 친다.
fn present(paths: &[PathBuf]) -> Vec<bool> {
    let (tx, rx) = mpsc::channel();
    let mut waiting = 0;
    for (i, path) in paths.iter().enumerate() {
        let (tx, path) = (tx.clone(), path.clone());
        let started = std::thread::Builder::new()
            .name("reopen-check".into())
            .spawn(move || tx.send((i, path.is_absolute() && fsio::is_plain_file(&path))));
        waiting += usize::from(started.is_ok());
    }
    let mut out = vec![false; paths.len()];
    let until = Instant::now() + CHECK_WAIT;
    while waiting > 0 {
        let Ok((i, there)) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) else { break };
        out[i] = there;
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
        save_tabs(&data, &tabs, Some(2)).unwrap();
        let t = take(&data);
        assert_eq!(t, Taken { tabs: vec![(b.clone(), 3), (a.clone(), 7)], active: Some(1) });
        // 깔 때 경로만 다시 적어도 쪽과 보던 탭이 남는다.
        save(&data, &[a.clone(), b.clone()]).unwrap();
        assert_eq!(take(&data), Taken { tabs: vec![(a, 7), (b, 3)], active: Some(0) });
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
}
