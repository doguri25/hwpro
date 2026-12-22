//! 다시 켠 뒤 열 문서 목록(`<data_dir>/reopen.json`).
//!
//! 새 버전을 깔고 다시 켤 때만 쓴다. 이름 없는 문서는 넣지 않는다(다음 시작이 `untitled/`에서 되살린다).
//! 시작할 때 [`take`]가 읽고 **먼저 지운다** — 그 문서들을 여는 중 앱이 꺼져도 다음 시작에 되풀이되지 않는다.
//! 경로가 들어 있으므로 화면으로 보내지 않는다.
//!
//! 모두 제거: `wipe::DATA_ENTRIES`의 `reopen.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fsio;
use crate::protocol::ErrorCode;

/// 파일 이름(데이터 폴더 바로 아래).
pub const FILE_NAME: &str = "reopen.json";
/// 읽는 크기 한도(이보다 크면 우리가 쓴 것이 아니다).
const MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Reopen {
    version: u32,
    paths: Vec<String>,
}

/// 문서 경로들을 적는다. 하나도 없으면 있던 파일을 지운다. UTF-8이 아닌 경로는 뺀다(JSON에 그대로 적을 수 없다).
pub fn save(data_dir: &Path, paths: &[PathBuf]) -> Result<(), ErrorCode> {
    let paths: Vec<String> = paths.iter().filter_map(|p| p.to_str().map(str::to_owned)).collect();
    if paths.is_empty() {
        forget(data_dir);
        return Ok(());
    }
    let bytes = serde_json::to_vec(&Reopen { version: 1, paths }).map_err(|_| ErrorCode::WriteFailed)?;
    fsio::ensure_private_dir(data_dir)?;
    fsio::write_atomic(&data_dir.join(FILE_NAME), &bytes)
}

/// 있던 목록을 지운다(없으면 그대로).
pub fn forget(data_dir: &Path) {
    let _ = std::fs::remove_file(data_dir.join(FILE_NAME));
}

/// 목록을 읽고 지운다. 지금 있는 보통 파일만 차례대로 준다. 없거나 깨졌으면 빈 목록이고, 지우지 못하면 열지 않는다
/// (켤 때마다 되풀이되지 않게).
pub fn take(data_dir: &Path) -> Vec<PathBuf> {
    let file = data_dir.join(FILE_NAME);
    let small = std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_file() && m.len() <= MAX_BYTES);
    let bytes = if small { fsio::read_plain(&file).unwrap_or_default() } else { Vec::new() };
    if std::fs::remove_file(&file).is_err() {
        return Vec::new();
    }
    match serde_json::from_slice::<Reopen>(&bytes) {
        Ok(r) if r.version == 1 => {
            r.paths.into_iter().map(PathBuf::from).filter(|p| p.is_absolute() && fsio::is_plain_file(p)).collect()
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taken_once_in_order_without_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let (a, b, gone) = (dir.path().join("가.hwpx"), dir.path().join("b.hwp"), dir.path().join("없음.hwpx"));
        std::fs::write(&a, b"1").unwrap();
        std::fs::write(&b, b"2").unwrap();
        save(&data, &[b.clone(), gone, a.clone(), dir.path().to_path_buf()]).unwrap();
        assert_eq!(take(&data), [b, a]);
        assert!(!data.join(FILE_NAME).exists());
        assert!(take(&data).is_empty(), "한 번만");
    }

    #[test]
    fn empty_list_and_broken_file_leave_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);
        std::fs::write(&file, b"old").unwrap();
        save(dir.path(), &[]).unwrap();
        assert!(!file.exists());
        for broken in ["{", "{\"version\":2,\"paths\":[\"/etc/hostname\"]}", "{\"version\":1,\"paths\":[\"a.hwp\"]}"] {
            std::fs::write(&file, broken).unwrap();
            assert!(take(dir.path()).is_empty(), "{broken}");
            assert!(!file.exists());
        }
    }
}
