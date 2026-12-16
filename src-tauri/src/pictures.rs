//! 그림이 들어오는 Tauri 쪽 길: 끌어 놓기 가르기와 그림 고르기 창.
//! 화면부는 경로를 다루지 않는다. 놓은 경로는 `DropStore`에만 두고 화면에는 묶음 번호(`dropId`)만 보내며,
//! 그림 고르기 창이 돌려준 경로도 Rust 안에서 바로 핵심부로 간다. 결과의 `failed.name`은 파일 이름뿐이다.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bitgeul_core::commands::Core;
use bitgeul_core::protocol::{CmdError, ErrorCode, PicPutFailure, PicPutResult};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;

/// 그림이 놓였을 때 화면에 알리는 이벤트(페이로드: `{ dropId, x, y, count }`, 좌표는 창 논리 px).
pub const PICTURES_DROPPED: &str = "bitgeul://pictures-dropped";

/// 놓은 묶음을 들고 있는 시간.
pub const DROP_TTL: Duration = Duration::from_secs(60);
/// 들고 있는 묶음 수의 상한. 넘으면 가장 오래된 것부터 버린다.
pub const DROP_CAP: usize = 8;

/// 그림으로 보는 확장자(대소문자 무시). 형식 판단은 핵심부가 내용으로 다시 한다.
const PICTURE_EXTS: [&str; 12] =
    ["png", "jpg", "jpeg", "gif", "bmp", "webp", "heic", "heif", "avif", "svg", "tif", "tiff"];

pub fn is_picture_path(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PICTURE_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// 놓은 경로를 (그림, 문서)로 가른다. 차례는 그대로다.
pub fn split_dropped(paths: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    paths.into_iter().partition(|p| is_picture_path(p))
}

struct Entry {
    id: u64,
    at: Instant,
    paths: Vec<PathBuf>,
}

#[derive(Default)]
struct Store {
    next: u64,
    entries: VecDeque<Entry>,
}

/// 놓은 그림 경로 묶음 보관소. 묶음마다 번호를 주고, 60초·8묶음까지만 들고 있다. `take`는 한 번만 준다.
#[derive(Default)]
pub struct DropStore {
    inner: Mutex<Store>,
}

impl DropStore {
    fn lock(&self) -> std::sync::MutexGuard<'_, Store> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn put(&self, paths: Vec<PathBuf>) -> u64 {
        self.put_at(paths, Instant::now())
    }

    pub fn take(&self, id: u64) -> Option<Vec<PathBuf>> {
        self.take_at(id, Instant::now())
    }

    pub fn put_at(&self, paths: Vec<PathBuf>, now: Instant) -> u64 {
        let mut s = self.lock();
        s.next += 1;
        let id = s.next;
        s.entries.push_back(Entry { id, at: now, paths });
        while s.entries.len() > DROP_CAP {
            s.entries.pop_front();
        }
        id
    }

    pub fn take_at(&self, id: u64, now: Instant) -> Option<Vec<PathBuf>> {
        let mut s = self.lock();
        s.entries.retain(|e| now.saturating_duration_since(e.at) <= DROP_TTL);
        let i = s.entries.iter().position(|e| e.id == id)?;
        s.entries.remove(i).map(|e| e.paths)
    }
}

/// 끌어 놓기에서 그림을 갈라 보관하고 화면에 알린다. 그림이 없으면 아무것도 하지 않는다.
pub fn announce_pictures(app: &AppHandle, store: &DropStore, pictures: Vec<PathBuf>, x: f64, y: f64) {
    if pictures.is_empty() {
        return;
    }
    let count = pictures.len();
    let drop_id = store.put(pictures);
    // 페이로드: { dropId, x, y, count }. 경로는 싣지 않는다.
    let _ = app.emit(PICTURES_DROPPED, serde_json::json!({ "dropId": drop_id, "x": x, "y": y, "count": count }));
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// 경로들을 차례로 문서의 그림 표에 올린다. 문서가 없거나 고칠 수 없거나 아직 여는 중이면 통째로 오류,
/// 그 밖의 파일별 실패는 `failed`에 파일 이름과 함께 담는다(경로는 내보내지 않는다).
pub fn put_paths(core: &Core, doc_id: &str, paths: &[PathBuf]) -> Result<PicPutResult, CmdError> {
    let mut out = PicPutResult { put: Vec::new(), failed: Vec::new() };
    for p in paths {
        match core.docs.put_picture_path(doc_id, p) {
            Ok(info) => out.put.push(info),
            Err(code @ (ErrorCode::UnknownDoc | ErrorCode::NotEditable | ErrorCode::NotReady)) => {
                return Err(CmdError::new(code))
            }
            Err(code) => out.failed.push(PicPutFailure { name: file_name(p), code }),
        }
    }
    Ok(out)
}

/// 그림 고르기 창(`picture_dialog { docId }`). 취소하면 빈 결과. 고른 경로는 웹에 넘기지 않는다.
#[tauri::command]
pub async fn picture_dialog(
    app: AppHandle,
    core: State<'_, Arc<Core>>,
    doc_id: String,
) -> Result<PicPutResult, CmdError> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        // 고르기 전에 문서를 확인한다(고칠 수 없는 문서에서 창을 띄우지 않는다).
        core.docs.status(&doc_id).map_err(CmdError::new)?;
        let picked = app
            .dialog()
            .file()
            .add_filter("그림", &["png", "jpg", "jpeg", "gif", "bmp"])
            .blocking_pick_files();
        let paths: Vec<PathBuf> =
            picked.unwrap_or_default().into_iter().filter_map(|f| f.into_path().ok()).collect();
        put_paths(&core, &doc_id, &paths)
    })
    .await
    .unwrap_or_else(|_| Err(CmdError::new(ErrorCode::EngineGone)))
}

/// 놓은 묶음의 그림을 올린다(`pictures_from_drop { docId, dropId }`). 없는·지난 묶음이면 빈 결과.
#[tauri::command]
pub async fn pictures_from_drop(
    core: State<'_, Arc<Core>>,
    store: State<'_, Arc<DropStore>>,
    doc_id: String,
    drop_id: u64,
) -> Result<PicPutResult, CmdError> {
    let core = core.inner().clone();
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(paths) = store.take(drop_id) else {
            return Ok(PicPutResult { put: Vec::new(), failed: Vec::new() });
        };
        put_paths(&core, &doc_id, &paths)
    })
    .await
    .unwrap_or_else(|_| Err(CmdError::new(ErrorCode::EngineGone)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bitgeul_core::testkit::{hwpx_fixture, png_bytes, webp_header_bytes};

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn splits_pictures_from_documents() {
        let (pics, docs) = split_dropped(vec![p("/x/a.hwp"), p("/x/b.PNG"), p("/x/c.webp"), p("/x/d.txt")]);
        assert_eq!(pics, vec![p("/x/b.PNG"), p("/x/c.webp")]);
        assert_eq!(docs, vec![p("/x/a.hwp"), p("/x/d.txt")]);
        assert!(!is_picture_path(Path::new("/x/noext")));
    }

    #[test]
    fn drop_store_expires_and_caps() {
        let s = DropStore::default();
        let t0 = Instant::now();
        let first = s.put_at(vec![p("/a.png")], t0);
        let mut last = first;
        for _ in 0..DROP_CAP {
            last = s.put_at(vec![p("/b.png")], t0);
        }
        // 9번째 put: 가장 오래된 첫 묶음이 빠진다.
        assert!(s.take_at(first, t0).is_none());
        // take는 한 번만 준다.
        assert!(s.take_at(last, t0).is_some());
        assert!(s.take_at(last, t0).is_none());
        // 60초를 넘기면 없다.
        let id = s.put_at(vec![p("/c.png")], t0);
        assert!(s.take_at(id, t0 + DROP_TTL + Duration::from_secs(1)).is_none());
        let id = s.put_at(vec![p("/c.png")], t0);
        assert!(s.take_at(id, t0 + DROP_TTL).is_some());
    }

    #[test]
    fn pictures_from_drop_reads_through_core() {
        let dir = std::env::temp_dir().join(format!("bitgeul-pic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.png"), png_bytes(8, 6)).unwrap();
        std::fs::write(dir.join("c.webp"), webp_header_bytes()).unwrap();
        let core = Core::new();
        let doc = core.docs.open_bytes("t.hwpx", hwpx_fixture(1));
        core.docs.wait_settled(&doc.doc_id, Duration::from_secs(30)).unwrap();

        let store = DropStore::default();
        let id = store.put(vec![dir.join("a.png"), dir.join("c.webp")]);
        let r = put_paths(&core, &doc.doc_id, &store.take(id).unwrap()).unwrap();
        assert_eq!(r.put.len(), 1);
        assert_eq!((r.put[0].width_px, r.put[0].height_px), (8, 6));
        assert_eq!(r.failed, vec![PicPutFailure { name: "c.webp".into(), code: ErrorCode::PictureFormat }]);

        // 없는 문서는 통째로 오류.
        assert_eq!(put_paths(&core, "nope", &[dir.join("a.png")]).unwrap_err().code, ErrorCode::UnknownDoc);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
