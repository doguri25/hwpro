//! 첫 바퀴 A3: 빛글과 데이터 모두 제거(`wipe_plan`·`wipe_run`, `bitgeul_core::wipe`).
//! `cargo test -p bitgeul-core --all-features --test wipe`
//!
//! **시험은 임시 폴더만 쓴다.** 데이터 폴더는 `<임시>/app/data`(마디가 셋 이상이어야 지울 수 있다)이고, 실제 사용자 데이터 폴더나
//! 홈 폴더를 가리키는 설정으로 `wipe_run`을 부르지 않는다(뿌리 모양 검사는 `root_shape_unsafe`와 `wipe_plan`으로만 본다).
//! 비밀 값은 가짜 키 `test-key-not-real`만 쓴다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{DocStatus, EditCmd, ErrorCode, TextPos};
use bitgeul_core::secret::{MemoryStore, Secret, SecretKey, SecretStore};
use bitgeul_core::testkit::hwpx_fixture;
use bitgeul_core::wipe::{fail_remove_once_for_test, root_shape_unsafe, MARKER_NAME};
use serde_json::{json, Value};
use tempfile::TempDir;

const FAKE: &str = "test-key-not-real";
const LONG: Duration = Duration::from_secs(60);

struct Env {
    tmp: TempDir,
    data: PathBuf,
    store: Arc<MemoryStore>,
    core: Core,
}

/// 데이터 폴더가 아직 없는 자리에서 핵심부를 만든다 → 핵심부가 폴더와 표식을 만든다.
fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    env_at(tmp, data)
}

fn env_at(tmp: TempDir, data: PathBuf) -> Env {
    let store = Arc::new(MemoryStore::new());
    let mut cfg = CoreConfig::new(data.clone());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.temp_roots = Vec::new();
    cfg.secret = store.clone();
    Env { core: Core::with_config(cfg), tmp, data, store }
}

fn write(p: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

/// 앱이 만드는 것 모두(이름 없는 문서는 빼고 — 그건 막힘 시험이 따로 본다).
fn fill_app_data(data: &Path) {
    write(&data.join("history/index.json"), b"{}");
    write(&data.join("history/abc/original"), &[1u8; 100]);
    write(&data.join("history/abc/packs/1.pack"), &[2u8; 50]);
    write(&data.join("recordings/r1/audio.wav"), &[3u8; 30]);
    write(&data.join("models/model.bin"), &[4u8; 20]);
    write(&data.join("cache/print/x.pdf"), &[5u8; 10]);
    write(&data.join("logs/today.log"), &[6u8; 5]);
    write(&data.join("settings.json"), b"{}");
}

fn plan(t: &Env) -> Value {
    dispatch(&t.core, "wipe_plan", json!({})).unwrap()
}

fn run(t: &Env) -> Result<Value, ErrorCode> {
    dispatch(&t.core, "wipe_run", json!({})).map_err(|e| e.code)
}

fn item(p: &Value, kind: &str) -> (u64, u64) {
    let it = p["items"].as_array().unwrap().iter().find(|i| i["kind"] == kind).unwrap();
    (it["count"].as_u64().unwrap(), it["bytes"].as_u64().unwrap())
}

fn secret_saved(store: &dyn SecretStore) -> bool {
    store.get(SecretKey::Anthropic).unwrap().is_some()
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

/// 문서 폴더에 hwpx를 쓰고 열어 준비될 때까지 기다린다.
fn open_doc(t: &Env) -> (String, PathBuf) {
    let path = t.tmp.path().join("docs").join("보고서.hwpx");
    write(&path, &hwpx_fixture(2));
    let id = t.core.docs.open_path(&path).doc_id;
    let s = t.core.docs.wait_settled(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
    (id, path)
}

#[test]
fn marker_is_placed_only_in_new_folder() {
    let t = env();
    assert!(t.data.join(MARKER_NAME).is_file(), "새로 만든 데이터 폴더에는 표식이 있다");
    // 이미 내용이 있는 폴더에는 두지 않는다.
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    write(&data.join("남의 파일.txt"), b"x");
    let u = env_at(tmp, data);
    assert!(!u.data.join(MARKER_NAME).exists());
}

#[test]
fn plan_counts_without_paths() {
    let t = env();
    fill_app_data(&t.data);
    t.store.set(SecretKey::Anthropic, FAKE).unwrap();
    let p = plan(&t);
    assert_eq!(p["blocked"], false);
    assert!(p["reason"].is_null());
    assert_eq!(p["untitledDocs"], 0);
    assert_eq!(item(&p, "history"), (3, 152));
    assert_eq!(item(&p, "recordings"), (1, 30));
    assert_eq!(item(&p, "models"), (1, 20));
    assert_eq!(item(&p, "cache"), (1, 10));
    assert_eq!(item(&p, "logs"), (1, 5));
    assert_eq!(item(&p, "settings"), (1, 2));
    assert_eq!(item(&p, "untitled"), (0, 0));
    assert_eq!(item(&p, "keys"), (1, 0));
    let text = serde_json::to_string(&p).unwrap();
    assert!(!text.contains('/') && !text.contains('\\'), "경로가 없어야 한다: {text}");
    assert!(!text.contains(FAKE));
    // 재기만 한다: 아무것도 지우지 않는다.
    assert!(t.data.join("history/abc/original").is_file());
    assert!(secret_saved(&*t.store));
}

#[test]
fn run_blocked_by_untitled() {
    let t = env();
    fill_app_data(&t.data);
    write(&t.data.join("untitled/1000-1.hwpx"), &hwpx_fixture(1));
    t.store.set(SecretKey::Anthropic, FAKE).unwrap();
    let p = plan(&t);
    assert_eq!(p["untitledDocs"], 1);
    assert_eq!(p["blocked"], true);
    assert_eq!(p["reason"], "untitled");
    assert_eq!(run(&t).unwrap_err(), ErrorCode::WipeBlocked);
    // 아무것도 바뀌지 않았다.
    assert!(t.data.join("untitled/1000-1.hwpx").is_file());
    assert!(t.data.join("history/abc/original").is_file());
    assert!(t.data.join("settings.json").is_file());
    assert!(t.data.join(MARKER_NAME).is_file());
    assert!(secret_saved(&*t.store));
}

#[cfg(unix)]
#[test]
fn run_removes_everything_under_data_dir_only() {
    use std::os::unix::fs::symlink;
    let t = env();
    fill_app_data(&t.data);
    // 바깥의 미끼들.
    let outside = t.tmp.path().join("outside");
    write(&outside.join("bait.txt"), b"bait");
    write(&outside.join("linked-dir/keep.txt"), b"keep");
    // 허용 이름 안에서 바깥을 가리키는 링크(파일·폴더): 링크만 지우고 대상은 남는다.
    symlink(outside.join("bait.txt"), t.data.join("history/link-to-bait")).unwrap();
    symlink(outside.join("linked-dir"), t.data.join("models/link-to-dir")).unwrap();
    // 허용 이름 자체가 바깥 폴더로 가는 링크.
    std::fs::remove_dir_all(t.data.join("logs")).unwrap();
    symlink(outside.join("linked-dir"), t.data.join("logs")).unwrap();
    // 목록에 없는 이름은 그대로.
    write(&t.data.join("notes.txt"), b"not ours");
    write(&t.data.join("webkit/storage.db"), b"not listed");

    let done = run(&t).unwrap();
    assert_eq!(done["leftover"], 0);
    assert_eq!(done["keysRemoved"], true);
    assert_eq!(done["removedBytes"], 100 + 50 + 30 + 20 + 10 + 2 + 2);
    for gone in ["history", "untitled", "recordings", "models", "cache", "logs", "settings.json", MARKER_NAME] {
        assert!(std::fs::symlink_metadata(t.data.join(gone)).is_err(), "{gone}가 남았다");
    }
    assert_eq!(std::fs::read(outside.join("bait.txt")).unwrap(), b"bait");
    assert_eq!(std::fs::read(outside.join("linked-dir/keep.txt")).unwrap(), b"keep");
    assert_eq!(std::fs::read(t.data.join("notes.txt")).unwrap(), b"not ours");
    assert_eq!(std::fs::read(t.data.join("webkit/storage.db")).unwrap(), b"not listed");
    // 목록 밖 것이 남아 있으니 폴더도 남는다. 다시 부르면 표식이 없어 막힌다.
    assert!(t.data.is_dir());
    assert_eq!(run(&t).unwrap_err(), ErrorCode::WipeBlocked);
}

#[test]
fn run_removes_empty_data_dir() {
    let t = env();
    fill_app_data(&t.data);
    let done = run(&t).unwrap();
    assert_eq!(done["leftover"], 0);
    assert!(!t.data.exists(), "앱 것만 있던 폴더는 폴더째 사라진다");
    assert!(t.tmp.path().join("app").is_dir(), "그 위 폴더는 그대로");
}

#[test]
fn run_is_resumable_after_partial_failure() {
    let t = env();
    fill_app_data(&t.data);
    fail_remove_once_for_test(&t.data.join("models"));
    let done = run(&t).unwrap();
    assert_eq!(done["leftover"], 1);
    assert!(t.data.join("models/model.bin").is_file(), "실패한 항목은 남는다");
    assert!(!t.data.join("history").exists(), "나머지는 계속 지웠다");
    assert!(!t.data.join("settings.json").exists());
    assert!(t.data.join(MARKER_NAME).is_file(), "남은 것이 있으면 표식을 두어 다시 부를 수 있다");
    let p = plan(&t);
    assert_eq!(p["blocked"], false);
    assert_eq!(item(&p, "models"), (1, 20));
    let again = run(&t).unwrap();
    assert_eq!(again["leftover"], 0);
    assert_eq!(again["removedBytes"], 20);
    assert!(!t.data.exists());
}

#[test]
fn run_deletes_secret() {
    let t = env();
    t.store.set(SecretKey::Anthropic, FAKE).unwrap();
    let done = run(&t).unwrap();
    assert_eq!(done["keysRemoved"], true);
    assert!(!secret_saved(&*t.store));
    assert!(!serde_json::to_string(&done).unwrap().contains(FAKE));
}

/// 지우기만 실패하는 저장소(보안 저장소에 닿지 못함).
struct Unreachable;
impl SecretStore for Unreachable {
    fn get(&self, _: SecretKey) -> Result<Option<Secret>, ErrorCode> {
        Err(ErrorCode::KeyStoreUnavailable)
    }
    fn set(&self, _: SecretKey, _: &str) -> Result<(), ErrorCode> {
        Err(ErrorCode::KeyStoreUnavailable)
    }
    fn delete(&self, _: SecretKey) -> Result<(), ErrorCode> {
        Err(ErrorCode::KeyStoreUnavailable)
    }
    fn available(&self) -> bool {
        false
    }
}

#[test]
fn unreachable_key_store_does_not_stop_wipe() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let mut cfg = CoreConfig::new(data.clone());
    cfg.secret = Arc::new(Unreachable);
    let core = Core::with_config(cfg);
    fill_app_data(&data);
    let done = dispatch(&core, "wipe_run", json!({})).unwrap();
    assert_eq!(done["keysRemoved"], false);
    assert_eq!(done["leftover"], 0);
    assert!(!data.exists());
}

#[test]
fn run_refuses_without_marker() {
    // 핵심부보다 먼저 내용이 있던 폴더(개발 중 만든 폴더 등): 표식을 두지 않고, 지우지도 않는다.
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    fill_app_data(&data);
    let t = env_at(tmp, data);
    t.store.set(SecretKey::Anthropic, FAKE).unwrap();
    assert!(!t.data.join(MARKER_NAME).exists());
    let p = plan(&t);
    assert_eq!(p["blocked"], true);
    assert_eq!(p["reason"], "folder");
    assert_eq!(item(&p, "history"), (0, 0), "알아볼 수 없는 폴더 안은 재지도 않는다");
    assert_eq!(run(&t).unwrap_err(), ErrorCode::WipeBlocked);
    assert_eq!(std::fs::read(t.data.join("history/abc/original")).unwrap(), vec![1u8; 100]);
    assert!(t.data.join("settings.json").is_file());
    assert!(secret_saved(&*t.store), "막히면 키도 그대로");
}

#[test]
fn run_refuses_root_like_dirs() {
    for p in ["", "/", "/tmp", "/home/someone", "data/a/b"] {
        assert!(root_shape_unsafe(Path::new(p)), "{p:?}는 막아야 한다");
    }
    if let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        let home = PathBuf::from(home);
        assert!(root_shape_unsafe(&home));
        assert!(root_shape_unsafe(&home.join("..")));
        // 홈 폴더를 데이터 폴더로 잡은 설정: 재기만 하고(막힘) `wipe_run`은 부르지 않는다.
        let mut cfg = CoreConfig::new(home.clone());
        cfg.cache_dir = home.join(".cache-bitgeul-test-never-created");
        let core = Core::with_config(cfg);
        let p = dispatch(&core, "wipe_plan", json!({})).unwrap();
        assert_eq!(p["blocked"], true);
        assert_eq!(p["reason"], "folder");
        assert!(!home.join(MARKER_NAME).exists(), "홈 폴더에는 표식을 두지 않는다");
    }
    // 표식이 있어도 마디가 둘 이하인 폴더(`/tmp/이름`)는 막는다.
    // `tempfile::tempdir()`은 쓰지 않는다: 맥의 임시 폴더(`/var/folders/…/T/…`)는 마디가 많아 이 판정에 걸리지 않는다.
    struct Shallow(PathBuf);
    impl Drop for Shallow {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let shallow = Shallow(Path::new("/tmp").join(format!("bitgeul-wipe-shape-{}", std::process::id())));
    let dir = shallow.0.as_path();
    assert!(root_shape_unsafe(dir));
    write(&dir.join(MARKER_NAME), b"x");
    write(&dir.join("history/a"), b"keep");
    let mut cfg = CoreConfig::new(dir.to_path_buf());
    cfg.cache_dir = dir.join("cache");
    let core = Core::with_config(cfg);
    assert_eq!(dispatch(&core, "wipe_run", json!({})).unwrap_err().code, ErrorCode::WipeBlocked);
    assert_eq!(std::fs::read(dir.join("history/a")).unwrap(), b"keep");
}

#[test]
fn separate_cache_dir_needs_its_own_marker() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let cache = tmp.path().join("app").join("cache-elsewhere");
    let mut cfg = CoreConfig::new(data.clone());
    cfg.cache_dir = cache.clone();
    let core = Core::with_config(cfg);
    assert!(cache.join(MARKER_NAME).is_file(), "따로 둔 캐시 폴더도 새로 만들면 표식");
    write(&cache.join("print/a.pdf"), &[0u8; 7]);
    write(&cache.join("다른 것.txt"), b"keep");
    let p = dispatch(&core, "wipe_plan", json!({})).unwrap();
    assert_eq!(item(&p, "cache"), (1, 7));
    let done = dispatch(&core, "wipe_run", json!({})).unwrap();
    assert_eq!(done["leftover"], 0);
    assert!(!cache.join("print").exists());
    assert_eq!(std::fs::read(cache.join("다른 것.txt")).unwrap(), b"keep");
}

#[test]
fn open_document_file_survives() {
    let t = env();
    fill_app_data(&t.data);
    let (id, path) = open_doc(&t);
    let before = std::fs::read(&path).unwrap();
    let done = run(&t).unwrap();
    assert_eq!(done["leftover"], 0);
    assert_eq!(std::fs::read(&path).unwrap(), before, "문서 파일은 바이트 그대로");
    assert!(!t.data.exists());
    // 세션은 닫혔다.
    assert!(t.core.docs.list().is_empty());
    assert_eq!(t.core.docs.status(&id).unwrap_err(), ErrorCode::UnknownDoc);
}

#[test]
fn edited_document_is_saved_before_wipe() {
    let t = env();
    let (id, path) = open_doc(&t);
    let before = std::fs::read(&path).unwrap();
    t.core.docs.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: "지우기 전 고침".into() }]).unwrap();
    run(&t).unwrap();
    let after = std::fs::read(&path).unwrap();
    assert_ne!(after, before, "고친 내용은 지우기 전에 문서에 저장됐다");
}

#[test]
fn flush_failure_blocks_wipe() {
    let t = env();
    fill_app_data(&t.data);
    t.store.set(SecretKey::Anthropic, FAKE).unwrap();
    let (id, path) = open_doc(&t);
    let before = std::fs::read(&path).unwrap();
    t.core.docs.force_verify_failure_for_test(&id).unwrap();
    t.core.docs.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: "저장 못 할 고침".into() }]).unwrap();
    assert_eq!(run(&t).unwrap_err(), ErrorCode::WipeBlocked);
    // 문서는 열린 채(고친 내용이 남아 있다), 데이터·키·표식은 그대로.
    assert!(t.core.docs.status(&id).is_ok());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(t.data.join("history/abc/original").is_file());
    assert!(t.data.join(MARKER_NAME).is_file());
    assert!(secret_saved(&*t.store));
}

/// 키를 지우는 순간(모두 제거가 한창 지우는 중)에 녹음을 시작해 보는 가짜 보안 저장소.
struct StartsRecording {
    recorder: Arc<bitgeul_core::rec::Recorder>,
    data: PathBuf,
    tried: std::sync::Mutex<Option<Result<String, ErrorCode>>>,
}

impl SecretStore for StartsRecording {
    fn get(&self, _: SecretKey) -> Result<Option<Secret>, ErrorCode> {
        Ok(None)
    }
    fn set(&self, _: SecretKey, _: &str) -> Result<(), ErrorCode> {
        Ok(())
    }
    fn delete(&self, _: SecretKey) -> Result<(), ErrorCode> {
        *self.tried.lock().unwrap() = Some(self.recorder.start(&self.data, "d1", None, 7, None));
        Ok(())
    }
    fn available(&self) -> bool {
        true
    }
}

#[test]
fn rec_start_refused_while_wiping() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let recorder = Arc::new(bitgeul_core::rec::Recorder::new(bitgeul_core::rec::SineSource::opener(16_000, 1)));
    let store =
        Arc::new(StartsRecording { recorder: recorder.clone(), data: data.clone(), tried: std::sync::Mutex::new(None) });
    let mut cfg = CoreConfig::new(data.clone());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.recorder = recorder.clone();
    cfg.secret = store.clone();
    let core = Core::with_config(cfg);
    // 앞서 한 녹음이 하나 있다.
    let rec_id = recorder.start(&data, "d1", None, 5, None).unwrap();
    recorder.stop(&data).unwrap();
    let done = dispatch(&core, "wipe_run", json!({})).map_err(|e| e.code).unwrap();
    assert_eq!(*store.tried.lock().unwrap(), Some(Err(ErrorCode::RecBusy)), "지우는 동안에는 녹음을 시작하지 못한다");
    assert_eq!(done["leftover"], 0);
    assert!(!data.exists(), "지운 폴더에 녹음이 새로 생기지 않는다");
    // 지운 녹음은 상태에도 남지 않는다.
    assert_ne!(recorder.status(0).rec_id, Some(rec_id));
    // 다 지우면 다시 시작할 수 있다.
    let elsewhere = tmp.path().join("other");
    recorder.start(&elsewhere, "d1", None, 9, None).unwrap();
    recorder.stop(&elsewhere).unwrap();
}

#[test]
fn wipe_blocked_while_recording() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let mut cfg = CoreConfig::new(data.clone());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.recorder = Arc::new(bitgeul_core::rec::Recorder::new(bitgeul_core::rec::SineSource::opener(16_000, 1)));
    let t = Env { core: Core::with_config(cfg), tmp, data, store: Arc::new(MemoryStore::new()) };
    let (id, _path) = open_doc(&t);
    dispatch(&t.core, "rec_start", json!({ "docId": id })).unwrap();
    let p = plan(&t);
    assert_eq!(p["blocked"], true);
    assert_eq!(p["reason"], "recording");
    assert_eq!(run(&t).unwrap_err(), ErrorCode::WipeBlocked);
    assert!(t.data.join("recordings").is_dir(), "녹음 중인 폴더는 그대로");
    // 멈추면 막힘이 풀린다.
    dispatch(&t.core, "rec_stop", json!({})).unwrap();
    assert_eq!(plan(&t)["blocked"], false);
}

// ---- 앱 식별자 이름으로 데이터 폴더 알아보기(A4) ----

/// 앱처럼 `own_dir_name`을 넣고 핵심부를 만든다.
fn core_with_own_name(data: &Path, own: &str) -> Core {
    let mut cfg = CoreConfig::new(data.to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.temp_roots = Vec::new();
    cfg.own_dir_name = Some(own.to_string());
    Core::with_config(cfg)
}

#[test]
fn marker_placed_in_nonempty_dir_named_by_identifier() {
    // 임시 폴더 깊이에 기대지 않게 충분히 깊게 둔다.
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("a").join("kr.bitgeul.editor");
    write(&data.join("웹뷰가 먼저 만든 파일"), b"keep");
    let _core = core_with_own_name(&data, "kr.bitgeul.editor");
    assert!(data.join(MARKER_NAME).is_file(), "이름이 같으면 비어 있지 않아도 표식이 생긴다");
    assert_eq!(std::fs::read(data.join("웹뷰가 먼저 만든 파일")).unwrap(), b"keep", "남의 파일은 그대로");
}

#[test]
fn marker_not_placed_when_name_differs() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("a").join("other-name");
    write(&data.join("남의 파일.txt"), b"x");
    let _core = core_with_own_name(&data, "kr.bitgeul.editor");
    assert!(!data.join(MARKER_NAME).exists(), "이름이 다르면 지금 규칙 그대로(비어 있지 않으면 표식 없음)");
    // 이름이 달라도 비어 있으면 지금 규칙대로 표식이 생긴다.
    let empty = tmp.path().join("a").join("empty-other");
    std::fs::create_dir_all(&empty).unwrap();
    let _core = core_with_own_name(&empty, "kr.bitgeul.editor");
    assert!(empty.join(MARKER_NAME).is_file());
}

#[test]
fn marker_by_name_still_refuses_root_like_dirs() {
    // 마디가 둘 이하(`/tmp/<이름>`)인 자리는 이름이 같아도 막는다. 임시 폴더 깊이에 기대지 않는 고정된 얕은 경로.
    struct Shallow(PathBuf);
    impl Drop for Shallow {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let name = format!("bitgeul-wipe-name-{}", std::process::id());
    let shallow = Shallow(Path::new("/tmp").join(&name));
    let dir = shallow.0.as_path();
    assert!(root_shape_unsafe(dir));
    write(&dir.join("남의 파일.txt"), b"keep");
    let _core = core_with_own_name(dir, &name);
    assert!(!dir.join(MARKER_NAME).exists(), "뿌리 모양이 위험하면 이름이 같아도 표식을 두지 않는다");
    assert_eq!(std::fs::read(dir.join("남의 파일.txt")).unwrap(), b"keep");
}

#[cfg(unix)]
#[test]
fn marker_by_name_not_placed_through_symlink_to_other_name() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("a").join("elsewhere");
    write(&target.join("남의 파일.txt"), b"keep");
    let link = tmp.path().join("a").join("kr.bitgeul.editor");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let _core = core_with_own_name(&link, "kr.bitgeul.editor");
    assert!(!target.join(MARKER_NAME).exists(), "링크가 가리키는 다른 이름의 폴더에는 표식을 두지 않는다");
}

/// 낱말 목록에는 사람 이름이 들 수 있다: 모두 제거가 지운다.
#[test]
fn word_list_is_removed() {
    let t = env();
    dispatch(&t.core, "rec_words_set", json!({ "words": ["김민수"] })).unwrap();
    let bytes = std::fs::metadata(t.data.join("words.json")).unwrap().len();
    assert_eq!(item(&plan(&t), "settings"), (1, bytes));
    assert_eq!(run(&t).unwrap()["leftover"], 0);
    assert!(!t.data.join("words.json").exists());
}

// ---- 자동 업데이트(U2)가 만드는 것 ----

#[test]
fn update_files_are_in_the_lists() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let cache = tmp.path().join("app").join("cache-elsewhere");
    let mut cfg = CoreConfig::new(data.clone());
    cfg.cache_dir = cache.clone();
    let core = Core::with_config(cfg);
    write(&cache.join("updates/bitgeul_0.2.0.deb"), &[0u8; 9]);
    write(&data.join("settings.json"), b"{}");
    write(&data.join("reopen.json"), b"{\"a\"}");
    let p = dispatch(&core, "wipe_plan", json!({})).unwrap();
    assert_eq!(item(&p, "cache"), (1, 9));
    assert_eq!(item(&p, "settings"), (2, 7));
    assert_eq!(dispatch(&core, "wipe_run", json!({})).unwrap()["leftover"], 0);
    assert!(!cache.exists() && !data.exists());
}

/// 찾을 수 없어 남겨 둔 문서가 있어도, 모두 제거 뒤에는 화면이 탭을 다시 적어 경로가 든 파일이 생기지 않는다.
#[test]
fn nothing_with_a_path_is_written_after_wipe() {
    let t = env();
    let (id, _) = open_doc(&t);
    let far = t.tmp.path().join("빠진 드라이브").join("먼.hwpx");
    let list = json!({ "version": 1, "paths": [far.to_str().unwrap()] });
    write(&t.data.join("reopen.json"), &serde_json::to_vec(&list).unwrap());
    assert_eq!(t.core.docs.restore_tabs().2, 1, "남겨 둔 것이 있다");
    assert_eq!(run(&t).unwrap()["leftover"], 0);
    t.core.docs.remember_tabs(&[(id, 0)], None, true).unwrap();
    t.core.docs.session_clean_exit();
    bitgeul_core::update::remember_open_docs(t.core.docs.config(), &t.core.docs).unwrap();
    assert!(!t.data.exists(), "데이터 폴더가 다시 생기지 않는다");

    // 이어서 문서를 새로 열면 다시 적는다.
    let (id, path) = open_doc(&t);
    t.core.docs.remember_tabs(&[(id, 0)], None, true).unwrap();
    let written = std::fs::read_to_string(t.data.join("reopen.json")).unwrap();
    assert!(written.contains(path.file_name().unwrap().to_str().unwrap()));
    assert!(!written.contains("먼.hwpx"));
}

/// 읽은 횟수를 세는 저장소.
#[derive(Default)]
struct Counting {
    inner: MemoryStore,
    reads: std::sync::atomic::AtomicU32,
    /// 다음 읽기 한 번은 실패한다(암호 창을 취소한 것처럼).
    refuse_once: std::sync::atomic::AtomicBool,
}

impl SecretStore for Counting {
    fn get(&self, k: SecretKey) -> Result<Option<Secret>, ErrorCode> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.refuse_once.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return Err(ErrorCode::KeyStoreUnavailable);
        }
        self.inner.get(k)
    }
    fn set(&self, k: SecretKey, v: &str) -> Result<(), ErrorCode> {
        self.inner.set(k, v)
    }
    fn delete(&self, k: SecretKey) -> Result<(), ErrorCode> {
        self.inner.delete(k)
    }
    fn available(&self) -> bool {
        true
    }
}

/// 두 번째 검토 7번: 있고 없음은 한 번만 읽는다(읽을 때마다 운영체제가 암호를 물을 수 있다). 저장·지우기 뒤에만 다시 읽는다.
#[test]
fn the_secure_store_is_read_once_until_the_key_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(Counting::default());
    let mut cfg = CoreConfig::new(tmp.path().join("app").join("data"));
    cfg.temp_roots = Vec::new();
    cfg.secret = store.clone();
    let core = Core::with_config(cfg);
    let call = |name: &str, args: Value| dispatch(&core, name, args).unwrap();
    let provider = json!({ "provider": "anthropic" });
    let reads = || store.reads.load(std::sync::atomic::Ordering::SeqCst);
    let look = || {
        let saved = call("secret_status", provider.clone())["saved"].as_bool().unwrap();
        let count = item(&call("wipe_plan", json!({})), "keys").0;
        call("wipe_plan", json!({}));
        assert_eq!(saved, count == 1);
        saved
    };
    assert!(!look());
    assert_eq!(reads(), 1);
    call("secret_set", json!({ "provider": "anthropic", "key": FAKE }));
    assert!(look());
    assert_eq!(reads(), 2);
    call("secret_delete", provider.clone());
    assert!(!look());
    assert_eq!(reads(), 3);
    call("secret_set", json!({ "provider": "anthropic", "key": FAKE }));
    assert!(look());
    call("wipe_run", json!({}));
    assert!(!look());
    assert_eq!(reads(), 5);
}

fn refusing_core(tmp: &TempDir) -> (Arc<Counting>, Core) {
    let store = Arc::new(Counting::default());
    store.refuse_once.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut cfg = CoreConfig::new(tmp.path().join("app").join("data"));
    cfg.temp_roots = Vec::new();
    cfg.secret = store.clone();
    (store, Core::with_config(cfg))
}

/// 마지막 검토 1번: 취소한 것은 저절로 다시 묻지 않고, "다시 확인"(`retry`)만 다시 읽는다.
#[test]
fn a_refused_read_is_tried_again_only_when_asked() {
    let tmp = tempfile::tempdir().unwrap();
    let (store, core) = refusing_core(&tmp);
    store.inner.set(SecretKey::Anthropic, FAKE).unwrap();
    let reads = || store.reads.load(std::sync::atomic::Ordering::SeqCst);
    let status = |retry: bool| dispatch(&core, "secret_status", json!({ "provider": "anthropic", "retry": retry })).unwrap();
    let keys = || item(&dispatch(&core, "wipe_plan", json!({})).unwrap(), "keys").0;

    assert_eq!(status(false), json!({ "saved": false, "available": false }));
    assert_eq!(keys(), 0);
    assert_eq!(status(false), json!({ "saved": false, "available": false }));
    assert_eq!(reads(), 1);
    assert_eq!(status(true), json!({ "saved": true, "available": true }));
    assert_eq!(keys(), 1);
    assert_eq!(status(true), json!({ "saved": true, "available": true }));
    assert_eq!(reads(), 2, "읽은 답은 다시 확인해도 그대로 쓴다");
}

/// AI 요청이 키를 읽었으면 그 답으로 기억을 고친다.
#[test]
fn an_ai_request_that_reads_the_key_corrects_the_memory() {
    let tmp = tempfile::tempdir().unwrap();
    let (store, core) = refusing_core(&tmp);
    let status = || dispatch(&core, "secret_status", json!({ "provider": "anthropic" })).unwrap();
    assert_eq!(status()["available"], false);
    let path = tmp.path().join("docs").join("a.hwpx");
    write(&path, &hwpx_fixture(2));
    let id = core.docs.open_path(&path).doc_id;
    core.docs.wait_settled(&id, LONG).unwrap();
    let mut args = json!({ "docId": id, "from": pos(0, 0), "to": pos(0, 1), "prompt": "고쳐", "typing": true });
    // 치는 동안에는 저장소를 다시 읽지 않는다. 사람이 시킨 것이면 짜 두고 보낼 때 읽는다.
    assert_eq!(dispatch(&core, "ai_prepare", args.clone()).unwrap_err().code, ErrorCode::AiNoKey);
    assert_eq!(store.reads.load(std::sync::atomic::Ordering::SeqCst), 1);
    args["typing"] = false.into();
    let prep = dispatch(&core, "ai_prepare", args).unwrap();
    let asked = dispatch(&core, "ai_suggest", json!({ "docId": id, "prepId": prep["prepId"] }));
    assert_eq!(asked.map_err(|e| e.code), Err(ErrorCode::AiNoKey));
    assert_eq!(status(), json!({ "saved": false, "available": true }));
    assert_eq!(store.reads.load(std::sync::atomic::Ordering::SeqCst), 2);
}
