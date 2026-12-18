//! 원본 보관함: 처음 받은 원본과 색인. `<데이터 폴더>/history/<번호>/original`,
//! 색인 `<데이터 폴더>/history/index.json`. 파일 쓰기는 모두 `fsio`의 원자적 쓰기를 거친다.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::fsio;
use crate::protocol::ErrorCode;

/// 문서 번호: 받은 원본 SHA-256의 앞 32자(소문자 16진).
pub type ArchiveId = String;

pub fn archive_id(orig_sha256: &[u8; 32]) -> ArchiveId {
    hex(&orig_sha256[..16])
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// 번호가 경로 조각으로 안전한지(32자 16진). 아니면 보관함 밖으로 나갈 수 있다.
pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Serialize, Deserialize)]
struct Index {
    version: u32,
    docs: BTreeMap<String, Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    original: String,
    latest: String,
    #[serde(rename = "savedAtMs")]
    saved_at_ms: u64,
}

impl Index {
    fn empty() -> Index {
        Index { version: 1, docs: BTreeMap::new() }
    }
}

pub struct Archive {
    data_dir: PathBuf,
}

impl Archive {
    pub fn new(data_dir: PathBuf) -> Archive {
        Archive { data_dir }
    }

    fn history_dir(&self) -> PathBuf {
        self.data_dir.join("history")
    }

    fn index_path(&self) -> PathBuf {
        self.history_dir().join("index.json")
    }

    fn doc_dir(&self, id: &str) -> Result<PathBuf, ErrorCode> {
        if valid_id(id) {
            Ok(self.history_dir().join(id))
        } else {
            Err(ErrorCode::BadArgs)
        }
    }

    /// 색인을 읽는다. 없으면 빈 색인. 깨져 있으면 `index.json.broken-<ms>`로 옮기고 빈 색인.
    fn load_index(&self) -> Index {
        let path = self.index_path();
        let Ok(bytes) = fsio::read_plain(&path) else {
            return Index::empty();
        };
        match serde_json::from_slice::<Index>(&bytes) {
            Ok(idx) if idx.version == 1 => idx,
            _ => {
                let ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                let aside = self.history_dir().join(format!("index.json.broken-{ms}"));
                let _ = fsio::move_aside(&path, &aside);
                Index::empty()
            }
        }
    }

    /// 파일 해시가 어떤 번호의 original이나 latest와 같으면 그 번호.
    pub fn lookup(&self, file_sha256: &[u8; 32]) -> Option<ArchiveId> {
        let want = hex(file_sha256);
        self.load_index()
            .docs
            .into_iter()
            .find(|(_, e)| e.original == want || e.latest == want)
            .map(|(id, _)| id)
    }

    pub fn has_original(&self, id: &ArchiveId) -> bool {
        self.doc_dir(id).map(|d| fsio::is_plain_file(&d.join("original"))).unwrap_or(false)
    }

    /// 받은 원본을 보관한다. 이미 있으면 건드리지 않는다.
    pub fn keep_original(&self, id: &ArchiveId, orig: &[u8]) -> Result<(), ErrorCode> {
        let dir = self.doc_dir(id)?;
        let path = dir.join("original");
        if fsio::is_plain_file(&path) {
            return Ok(());
        }
        fsio::ensure_private_dir(&dir)?;
        fsio::write_atomic(&path, orig)
    }

    /// 저장했음을 색인에 적는다(`latest`는 방금 쓴 파일의 해시).
    pub fn note_saved(
        &self,
        id: &ArchiveId,
        orig_sha: &[u8; 32],
        latest_sha: &[u8; 32],
        now_ms: u64,
    ) -> Result<(), ErrorCode> {
        self.doc_dir(id)?;
        fsio::ensure_private_dir(&self.history_dir())?;
        let mut idx = self.load_index();
        idx.docs.insert(
            id.clone(),
            Entry { original: hex(orig_sha), latest: hex(latest_sha), saved_at_ms: now_ms },
        );
        let bytes = serde_json::to_vec_pretty(&idx).map_err(|_| ErrorCode::WriteFailed)?;
        fsio::write_atomic(&self.index_path(), &bytes)
    }

    pub fn read_original(&self, id: &ArchiveId) -> Result<Vec<u8>, ErrorCode> {
        let path = self.doc_dir(id)?.join("original");
        fsio::read_plain(&path).map_err(|c| if c == ErrorCode::NotFound { ErrorCode::NoOriginal } else { c })
    }

    /// 원본으로 되돌리기 전에 지금 파일을 `before-revert-<ms>`로 보관한다.
    pub fn keep_before_revert(&self, id: &ArchiveId, current: &[u8], now_ms: u64) -> Result<(), ErrorCode> {
        let dir = self.doc_dir(id)?;
        fsio::ensure_private_dir(&dir)?;
        fsio::write_atomic(&dir.join(format!("before-revert-{now_ms}")), current)
    }
}
