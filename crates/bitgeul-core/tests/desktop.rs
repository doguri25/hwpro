//! 앱이 쓰는 폴더 보기(`data_open`)와 모두 제거가 웹뷰의 파일까지 치우는지. `cargo test -p bitgeul-core --all-features --test desktop`
//!
//! **시험은 임시 폴더와 가짜 실행기만 쓴다.** 이 기계의 프로그램을 부르거나 설정을 바꾸지 않는다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::runner::{FakeRunner, RunOut};
use serde_json::{json, Value};
use tempfile::TempDir;

struct Env {
    tmp: TempDir,
    data: PathBuf,
    runner: Arc<FakeRunner>,
    core: Core,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("app").join("data");
    let runner = Arc::new(FakeRunner::default());
    let mut cfg = CoreConfig::new(data.clone());
    cfg.runner = runner.clone();
    cfg.temp_roots = Vec::new();
    Env { core: Core::with_config(cfg), tmp, data, runner }
}

fn call(t: &Env, name: &str) -> Result<Value, ErrorCode> {
    dispatch(&t.core, name, json!({})).map_err(|e| e.code)
}

fn out(code: i32) -> RunOut {
    RunOut { code: Some(code), ..RunOut::default() }
}

/// 이 기계가 맥이면 `/usr/bin/open`, 아니면 `/usr/bin/xdg-open`.
const OPENER: &str = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "/usr/bin/xdg-open" };

#[test]
fn data_open_opens_only_the_data_folder_and_tells_no_path() {
    let t = env();
    t.runner.push(OPENER, Ok(out(0)));
    // 화면이 보낸 것은 보지 않는다.
    let got = dispatch(&t.core, "data_open", json!({ "path": "/etc" })).unwrap();
    assert_eq!(got, json!({ "opened": true }));
    let calls = t.runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].args, [t.data.to_str().unwrap()]);
    for name in ["HOME", "LANG"] {
        assert!(calls[0].env_keep.iter().any(|k| k == name), "{name}");
    }
    // 새로 뜨는 파일 관리자에서 한글이 쳐지려면 입력기 변수가 넘어가야 한다.
    for name in ["GTK_IM_MODULE", "QT_IM_MODULE", "XMODIFIERS", "SSH_AUTH_SOCK", "KDE_FULL_SESSION"] {
        assert!(calls[0].env_keep.iter().any(|k| k == name), "{name}");
    }
    assert!(calls[0].env_keep.iter().all(|k| !k.starts_with("LD_")), "웹킷·번들의 LD 변수는 넘기지 않는다");
}

#[test]
fn data_open_does_not_make_a_missing_folder() {
    let t = env();
    std::fs::remove_dir_all(&t.data).unwrap();
    assert_eq!(call(&t, "data_open").unwrap(), json!({ "opened": false }));
    assert!(!t.data.exists());
    assert!(t.runner.calls().is_empty());
}

#[test]
fn data_open_failure_is_an_error() {
    let t = env();
    t.runner.push(OPENER, Ok(out(3)));
    assert_eq!(call(&t, "data_open"), Err(ErrorCode::ReadFailed));
    // 여는 프로그램이 없다.
    assert_eq!(call(&t, "data_open"), Err(ErrorCode::ReadFailed));
}

fn write(p: &Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"x").unwrap();
}

/// 우분투의 웹뷰(WebKitGTK)는 데이터 폴더에 제 파일을 둔다. 아래 이름은 이 기계의 WebKitGTK 2.52에서 실제로 생긴 것과
/// 그 실행 파일에 든 이름이다. 쓰다 끊긴 임시 파일도 함께. 모두 제거 뒤에는 폴더째 없어야 한다.
#[test]
fn wipe_leaves_nothing_the_webview_or_an_interrupted_write_made() {
    let t = env();
    for p in [
        "hsts-storage.sqlite", "cookies", "WebKitCache/Version 17/salt", "CacheStorage/salt", "mediakeys/v1/salt", "storage/salt",
        "localstorage/tauri_localhost_0.localstorage", "databases/indexeddb/v1/a", "serviceworkers/a", "deviceidhashsalts/1/a", "itp/a",
        ".settings.json.bitgeul-12-0.tmp", ".recent.json.bitgeul-12-1.tmp", ".words.json.bitgeul-9-3.tmp", ".reopen.json.bitgeul-9-4.tmp",
    ] {
        write(&t.data.join(p));
    }
    let plan = call(&t, "wipe_plan").unwrap();
    let count: u64 = plan["items"].as_array().unwrap().iter().filter(|i| i["kind"] != "keys").map(|i| i["count"].as_u64().unwrap()).sum();
    assert_eq!(count, 15, "보여 주는 것과 지우는 것이 같다: {plan}");
    assert_eq!(call(&t, "wipe_run").unwrap()["leftover"], 0);
    assert!(!t.data.exists(), "{:?}", std::fs::read_dir(&t.data).map(|d| d.flatten().map(|e| e.file_name()).collect::<Vec<_>>()));
    let _ = &t.tmp;
}

/// 비슷해 보여도 우리 것이 아닌 이름은 그대로 둔다.
#[test]
fn wipe_keeps_names_that_only_look_like_ours() {
    let t = env();
    let keep = [".other.json.bitgeul-1-0.tmp", ".settings.json.bitgeul-x-0.tmp", ".settings.json.tmp", "settings.json.bak", "Storage2/a"];
    for p in keep {
        write(&t.data.join(p));
    }
    call(&t, "wipe_run").unwrap();
    for p in keep {
        assert!(t.data.join(p).exists(), "{p}");
    }
}
