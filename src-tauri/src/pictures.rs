//! 그림이 들어오는 Tauri 쪽 길: 끌어 놓기 가르기와 그림 고르기 창.
//! 화면부는 경로를 다루지 않는다. 받은 경로는 `PickStore`에만 두고 화면에는 묶음 번호와 파일의 이름·크기만 준다. 화면은 넣을 차례가
//! 된 것의 바이트를 하나씩 받아(`picture_read`) 필요하면 PNG·JPEG로 바꾸고, 붙여 넣은 그림과 같은 길(`pic_put`)로 올린다.
//! 여기서 미리 올리지 않는 까닭: 핵심부의 그림 표는 아직 넣지 않은 그림을 몇 개만 남긴다(`PICTURE_STORE_SPARE`).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bitgeul_core::commands::Core;
use bitgeul_core::fsio::read_picture;
use bitgeul_core::protocol::{CmdError, ErrorCode, PickedFile, PickedPictures};
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;

use crate::open::filtered;

/// 그림이 놓였을 때 화면에 알리는 이벤트(페이로드: `{ dropId, x, y, count }`, 좌표는 창 논리 px).
pub const PICTURES_DROPPED: &str = "bitgeul://pictures-dropped";

/// 놓은 묶음을 화면이 꺼내기를 기다리는 시간.
pub const DROP_TTL: Duration = Duration::from_secs(60);
/// 기다리는 묶음 수의 상한. 넘으면 가장 오래된 것부터 버린다.
pub const DROP_CAP: usize = 8;
/// 꺼낸 묶음을 마지막으로 읽은 때부터 들고 있는 시간. 화면은 다 쓰면 스스로 놓는다(`pictures_done`).
pub const READ_TTL: Duration = Duration::from_secs(600);

/// 고르기 창에 보이는 확장자. 형식은 화면과 핵심부가 내용으로 다시 본다.
const PICKABLE: [&str; 12] = ["png", "jpg", "jpeg", "jfif", "gif", "bmp", "webp", "heic", "heif", "avif", "tif", "tiff"];

/// 그림으로 볼 파일인가(대소문자 무시). SVG는 넣을 수 없지만 문서로 열지 않고, 화면이 까닭을 알린다.
pub fn is_picture_path(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PICKABLE.iter().chain(&["svg"]).any(|x| x.eq_ignore_ascii_case(e)))
}

/// 놓은 경로를 (그림, 문서)로 가른다. 차례는 그대로다.
pub fn split_dropped(paths: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    paths.into_iter().partition(|p| is_picture_path(p))
}

struct Batch {
    id: u64,
    /// 받은 때, 꺼낸 뒤에는 마지막으로 읽은 때.
    at: Instant,
    taken: bool,
    paths: Vec<PathBuf>,
}

impl Batch {
    fn alive(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.at) <= if self.taken { READ_TTL } else { DROP_TTL }
    }
}

#[derive(Default)]
struct Store {
    next: u64,
    batches: VecDeque<Batch>,
}

/// 받은 그림 경로의 묶음 보관소. 묶음마다 번호(1부터)를 준다.
#[derive(Default)]
pub struct PickStore {
    inner: Mutex<Store>,
}

impl PickStore {
    fn lock(&self) -> std::sync::MutexGuard<'_, Store> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 묶음을 맡긴다. 화면이 `take`로 꺼내기 전까지는 읽지 못한다.
    pub fn put(&self, paths: Vec<PathBuf>, now: Instant) -> u64 {
        let mut s = self.lock();
        s.next += 1;
        let id = s.next;
        s.batches.retain(|b| b.alive(now));
        s.batches.push_back(Batch { id, at: now, taken: false, paths });
        if s.batches.iter().filter(|b| !b.taken).count() > DROP_CAP {
            if let Some(oldest) = s.batches.iter().position(|b| !b.taken) {
                s.batches.remove(oldest);
            }
        }
        id
    }

    /// 묶음을 꺼낸다(한 번만). 그 뒤로 `path`로 읽을 수 있다. 없거나 지났으면 빈 묶음.
    pub fn take(&self, id: u64, now: Instant) -> PickedPictures {
        let mut s = self.lock();
        s.batches.retain(|b| b.alive(now));
        let Some(b) = s.batches.iter_mut().find(|b| b.id == id && !b.taken) else {
            return PickedPictures::default();
        };
        (b.taken, b.at) = (true, now);
        PickedPictures { pick: id, files: b.paths.iter().map(|p| described(p)).collect() }
    }

    /// 꺼낸 묶음의 `index`번째 파일의 경로.
    pub fn path(&self, pick: u64, index: usize, now: Instant) -> Option<PathBuf> {
        let mut s = self.lock();
        s.batches.retain(|b| b.alive(now));
        let b = s.batches.iter_mut().find(|b| b.id == pick && b.taken)?;
        b.at = now;
        b.paths.get(index).cloned()
    }

    pub fn done(&self, pick: u64) {
        self.lock().batches.retain(|b| b.id != pick);
    }
}

/// 화면에 주는 것: 파일 이름과 크기뿐이다. 크기를 모르면 0(읽을 때 까닭이 나온다).
fn described(p: &Path) -> PickedFile {
    PickedFile {
        name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        bytes: std::fs::metadata(p).map_or(0, |m| m.len()),
    }
}

/// 끌어 놓기에서 그림을 갈라 보관하고 화면에 알린다. 그림이 없으면 아무것도 하지 않는다.
pub fn announce_pictures(app: &AppHandle, store: &PickStore, pictures: Vec<PathBuf>, docs: usize, x: f64, y: f64) {
    if pictures.is_empty() {
        return;
    }
    let count = pictures.len();
    let drop_id = store.put(pictures, Instant::now());
    // 페이로드: { dropId, x, y, count, docs }. docs는 함께 놓은 문서 수. 경로는 싣지 않는다.
    let _ = app.emit(PICTURES_DROPPED, serde_json::json!({ "dropId": drop_id, "x": x, "y": y, "count": count, "docs": docs }));
}

/// 그림 고르기 창(`picture_dialog { docId }`). 취소하면 빈 묶음. 고른 경로는 웹에 넘기지 않는다.
#[tauri::command]
pub async fn picture_dialog(
    app: AppHandle,
    core: State<'_, Arc<Core>>,
    store: State<'_, Arc<PickStore>>,
    doc_id: String,
) -> Result<PickedPictures, CmdError> {
    let (core, store) = (core.inner().clone(), store.inner().clone());
    tauri::async_runtime::spawn_blocking(move || {
        // 닫힌 문서에서 창을 띄우지 않는다.
        core.docs.status(&doc_id).map_err(CmdError::new)?;
        let picked = filtered(app.dialog().file(), "그림", &PICKABLE).blocking_pick_files();
        let paths: Vec<PathBuf> =
            picked.unwrap_or_default().into_iter().filter_map(|f| f.into_path().ok()).collect();
        if paths.is_empty() {
            return Ok(PickedPictures::default());
        }
        let now = Instant::now();
        Ok(store.take(store.put(paths, now), now))
    })
    .await
    .unwrap_or_else(|_| Err(CmdError::new(ErrorCode::EngineGone)))
}

/// 놓은 묶음을 꺼낸다(`pictures_from_drop { dropId }`). 없는·지난 묶음이면 빈 묶음.
#[tauri::command]
pub async fn pictures_from_drop(store: State<'_, Arc<PickStore>>, drop_id: u64) -> Result<PickedPictures, CmdError> {
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || store.take(drop_id, Instant::now()))
        .await
        .map_err(|_| CmdError::new(ErrorCode::EngineGone))
}

fn read(store: &PickStore, pick: u64, index: usize, head: Option<u64>) -> Result<Vec<u8>, ErrorCode> {
    let path = store.path(pick, index, Instant::now()).ok_or(ErrorCode::NotFound)?;
    read_picture(&path, head)
}

/// 꺼낸 묶음의 파일 하나의 바이트(`picture_read { pick, index, head }`). `head`가 있으면 앞의 그만큼만. 답은 날바이트다.
#[tauri::command]
pub async fn picture_read(
    store: State<'_, Arc<PickStore>>,
    pick: u64,
    index: usize,
    head: Option<u64>,
) -> Result<Response, CmdError> {
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || read(&store, pick, index, head))
        .await
        .unwrap_or(Err(ErrorCode::EngineGone))
        .map(Response::new)
        .map_err(CmdError::new)
}

/// 다 쓴 묶음을 놓는다(`pictures_done { pick }`).
#[tauri::command]
pub fn pictures_done(store: State<'_, Arc<PickStore>>, pick: u64) {
    store.done(pick);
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
        let (pics, docs) = split_dropped(vec![p("/x/a.hwp"), p("/x/b.PNG"), p("/x/c.webp"), p("/x/d.txt"), p("/x/e.Heic")]);
        assert_eq!(pics, vec![p("/x/b.PNG"), p("/x/c.webp"), p("/x/e.Heic")]);
        assert_eq!(docs, vec![p("/x/a.hwp"), p("/x/d.txt")]);
        assert!(!is_picture_path(Path::new("/x/noext")));
        assert!(is_picture_path(Path::new("/x/a.svg")) && is_picture_path(Path::new("/x/a.jfif")));
    }

    #[test]
    fn batches_expire_and_are_taken_once() {
        let s = PickStore::default();
        let t0 = Instant::now();
        let secs = Duration::from_secs;
        let first = s.put(vec![p("/a.png")], t0);
        // 꺼내기 전에는 읽지 못한다.
        assert_eq!(s.path(first, 0, t0), None);
        assert_eq!(s.take(first, t0 + DROP_TTL).pick, first);
        assert_eq!(s.take(first, t0 + DROP_TTL), PickedPictures::default(), "한 번만");
        // 기다리는 묶음이 넘쳐도 꺼낸 묶음은 밀려나지 않는다.
        let waiting: Vec<u64> = (0..=DROP_CAP).map(|_| s.put(vec![p("/b.png")], t0 + DROP_TTL)).collect();
        assert_eq!(s.path(first, 0, t0 + DROP_TTL), Some(p("/a.png")));
        assert_eq!(s.take(waiting[0], t0 + DROP_TTL).pick, 0, "가장 오래된 것");
        assert_eq!(s.take(waiting[1], t0 + DROP_TTL).pick, waiting[1]);
        assert_eq!(s.take(waiting[2], t0 + DROP_TTL * 2 + secs(1)).pick, 0, "60초가 지났다");
        // 읽을 때마다 시간이 다시 간다.
        let (t1, t2) = (t0 + READ_TTL, t0 + READ_TTL * 2);
        assert_eq!(s.path(first, 0, t1), Some(p("/a.png")));
        assert_eq!(s.path(first, 0, t2), Some(p("/a.png")));
        assert_eq!(s.path(first, 1, t2), None, "없는 순번");
        s.done(first);
        assert_eq!(s.path(first, 0, t2), None);
        let id = s.put(vec![p("/a.png")], t0);
        s.take(id, t0);
        assert_eq!(s.path(id, 0, t0 + READ_TTL + secs(1)), None);
    }

    /// 30장이라도 하나씩 읽어 바로 올리면 모두 넣을 수 있다. 화면에는 이름과 크기만 간다.
    #[test]
    fn a_batch_is_read_one_by_one_and_never_names_a_path() {
        let dir = std::env::temp_dir().join(format!("bitgeul-pick-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut paths: Vec<PathBuf> = (0..30).map(|i| dir.join(format!("{i}.png"))).collect();
        for (i, path) in paths.iter().enumerate() {
            std::fs::write(path, png_bytes(8 + i as u32, 6)).unwrap();
        }
        paths.push(dir.join("그림.webp"));
        std::fs::write(&paths[30], webp_header_bytes()).unwrap();
        paths.push(dir.join("none.png"));

        let store = PickStore::default();
        let now = Instant::now();
        let got = store.take(store.put(paths, now), now);
        assert_eq!((got.files.len(), got.files[30].name.as_str(), got.files[31].bytes), (32, "그림.webp", 0));
        assert_eq!(got.files[30].bytes, webp_header_bytes().len() as u64);
        let text = serde_json::to_string(&got).unwrap();
        assert!(!text.contains(&*dir.to_string_lossy()) && !text.contains("bitgeul-pick"), "{text}");

        let core = Core::new();
        let doc = core.docs.open_bytes("t.hwpx", hwpx_fixture(1));
        core.docs.wait_settled(&doc.doc_id, Duration::from_secs(30)).unwrap();
        for i in 0..30 {
            assert_eq!(read(&store, got.pick, i, Some(8)).unwrap(), png_bytes(8, 6)[..8]);
            let info = core.docs.put_picture_bytes(&doc.doc_id, read(&store, got.pick, i, None).unwrap()).unwrap();
            assert_eq!(info.width_px, 8 + i as u32);
        }
        assert_eq!(read(&store, got.pick, 30, None).unwrap(), webp_header_bytes());
        assert_eq!(read(&store, got.pick, 31, None).unwrap_err(), ErrorCode::NotFound);
        assert_eq!(read(&store, got.pick, 32, None).unwrap_err(), ErrorCode::NotFound);
        store.done(got.pick);
        assert_eq!(read(&store, got.pick, 0, None).unwrap_err(), ErrorCode::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
