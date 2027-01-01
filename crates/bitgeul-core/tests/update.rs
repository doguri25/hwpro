//! U2: 자동 업데이트(`bitgeul_core::update`, `update_*`).
//! `cargo test -p bitgeul-core --all-features --test update`
//!
//! 바깥 네트워크·`pkexec`·`codesign`을 쓰지 않는다. 받기는 이 시험 안의 가짜 HTTP 서버(`127.0.0.1`)만 쓰고,
//! 서명은 고정 씨앗의 시험 열쇠로 한다. 맥 앱을 푸는 `tar`만 진짜다.
#![cfg(feature = "testkit")]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{DocStatus, EditCmd, ErrorCode, TextPos};
use bitgeul_core::rec::{Recorder, SineSource};
use bitgeul_core::runner::{CmdRunner, FakeRunner, RunOut, SystemRunner};
use bitgeul_core::secret::{MemoryStore, SecretKey, SecretStore};
use bitgeul_core::testkit::hwpx_fixture;
use bitgeul_core::update::install::Target;
use bitgeul_core::update::testsign::{latest_json, TestKey};
use bitgeul_core::update::{self, handover, reopen, settings, Source, UpdateConfig, UpdatePhase};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);
const DEB: Target = Target::Ubuntu2404Amd64;
const SEED: u8 = 1;

// ---- 가짜 서버 ----

#[derive(Clone)]
enum Reply {
    Body(Vec<u8>),
    Redirect(String),
    /// 조금씩 천천히 보낸다(받는 중 그만두기).
    Drip(usize),
}

/// 길마다 정해 둔 답을 준다. 없는 길은 404.
#[derive(Clone)]
struct Server {
    base: String,
    routes: Arc<Mutex<HashMap<String, Reply>>>,
    /// 부른 길(차례대로)과 요청 머리.
    hits: Arc<Mutex<Vec<(String, String)>>>,
}

impl Server {
    fn start() -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Server {
            base: format!("http://{}", l.local_addr().unwrap()),
            routes: Arc::default(),
            hits: Arc::default(),
        };
        let me = server.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                me.answer(s);
            }
        });
        server
    }

    fn answer(&self, mut s: std::net::TcpStream) {
        let mut r = BufReader::new(s.try_clone().unwrap());
        let (mut first, mut head) = (String::new(), String::new());
        let _ = r.read_line(&mut first);
        while r.read_line(&mut head).is_ok_and(|n| n > 2) {}
        let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
        self.hits.lock().unwrap().push((path.clone(), head));
        let reply = self.routes.lock().unwrap().get(&path).cloned();
        let ok = |n: usize| format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n");
        match reply {
            None => {
                let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
            Some(Reply::Body(b)) => {
                let _ = s.write_all(ok(b.len()).as_bytes()).and_then(|()| s.write_all(&b));
            }
            Some(Reply::Redirect(to)) => {
                let _ = write!(s, "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
            Some(Reply::Drip(total)) => {
                std::thread::spawn(move || {
                    let _ = s.write_all(ok(total).as_bytes());
                    for _ in 0..total / 500 {
                        if s.write_all(&[7u8; 500]).is_err() {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                });
            }
        }
    }

    fn set(&self, path: &str, reply: Reply) {
        self.routes.lock().unwrap().insert(path.to_owned(), reply);
    }

    fn paths(&self) -> Vec<String> {
        self.hits.lock().unwrap().iter().map(|(p, _)| p.clone()).collect()
    }

    /// 새 판을 올린다: 목록과 설치 파일. 파일은 GitHub처럼 한 번 넘겨 보낸다.
    fn publish(&self, version: &str, target: Target, body: &[u8]) {
        self.set("/latest.json", Reply::Body(latest_json(&TestKey::from_seed(SEED), &list(version, target, body)).into()));
        self.set(&file_path(version, target), Reply::Redirect(format!("/blob/{version}")));
        self.set(&format!("/blob/{version}"), Reply::Body(body.to_vec()));
    }
}

fn file_name(version: &str, target: Target) -> String {
    format!("bitgeul_{version}{}", target.suffix())
}

fn file_path(version: &str, target: Target) -> String {
    format!("/download/v{version}/{}", file_name(version, target))
}

fn entry(version: &str, target: Target, body: &[u8]) -> Value {
    let sha: String = Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect();
    json!({ "name": file_name(version, target), "bytes": body.len(), "sha256": sha })
}

/// 목록 글.
fn list(version: &str, target: Target, body: &[u8]) -> String {
    list_with(version, target, entry(version, target, body), "kr.bitgeul.editor")
}

fn list_with(version: &str, target: Target, file: Value, app: &str) -> String {
    json!({ "app": app, "version": version, "published": "2026-12-22", "notes": ["빨라졌습니다"],
            "files": { target.name(): file } })
    .to_string()
}

fn body() -> Vec<u8> {
    (0..100_000u32).map(|i| (i % 251) as u8).collect()
}

// ---- 환경 ----

struct Env {
    tmp: TempDir,
    data: PathBuf,
    core: Core,
}

fn config(server: &Server, target: Target, exe: PathBuf, current: &str) -> UpdateConfig {
    let keys = vec![TestKey::from_seed(SEED).public()];
    UpdateConfig::new(target, exe, current.parse().unwrap(), keys, Source::test_server(&server.base).unwrap()).unwrap()
}

fn env_with(tmp: TempDir, update: Option<UpdateConfig>, runner: Arc<dyn CmdRunner>) -> Env {
    env_with_keys(tmp, update, runner, Arc::new(MemoryStore::new()))
}

fn env_with_keys(tmp: TempDir, update: Option<UpdateConfig>, runner: Arc<dyn CmdRunner>, secret: Arc<MemoryStore>) -> Env {
    let data = tmp.path().join("app").join("data");
    let mut cfg = CoreConfig::new(data.clone());
    cfg.update = update;
    cfg.runner = runner;
    cfg.secret = secret;
    cfg.recorder = Arc::new(Recorder::new(SineSource::opener(48_000, 1)));
    Env { core: Core::with_config(cfg), tmp, data }
}

fn env(server: &Server, runner: Arc<dyn CmdRunner>) -> Env {
    env_with(tempfile::tempdir().unwrap(), Some(config(server, DEB, "/usr/bin/bitgeul".into(), "0.1.0")), runner)
}

fn no_runner() -> Arc<dyn CmdRunner> {
    Arc::new(FakeRunner::default())
}

fn pkexec(code: i32) -> Arc<FakeRunner> {
    Arc::new(FakeRunner::new(vec![("/usr/bin/pkexec", RunOut { code: Some(code), ..RunOut::default() })]))
}

impl Env {
    fn cmd(&self, name: &str, args: Value) -> Result<Value, ErrorCode> {
        dispatch(&self.core, name, args).map_err(|e| e.code)
    }

    fn status(&self) -> Value {
        self.cmd("update_status", json!({})).unwrap()
    }

    /// 확인을 누르고 끝날 때까지 기다린 상태.
    fn check(&self) -> Value {
        self.cmd("update_check", json!({})).unwrap();
        self.settled()
    }

    fn settled(&self) -> Value {
        wait_until("확인·받기 끝", || !matches!(self.status()["phase"].as_str().unwrap(), "checking" | "downloading"));
        self.status()
    }

    fn updates(&self) -> PathBuf {
        self.data.join("cache").join("updates")
    }

    fn files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.updates())
            .map(|rd| rd.map(|e| e.unwrap().file_name().into_string().unwrap()).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    fn open_doc(&self, name: &str) -> (String, PathBuf) {
        let path = self.tmp.path().join("docs").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, hwpx_fixture(1)).unwrap();
        let id = self.core.docs.open_path(&path).doc_id;
        let s = self.core.docs.wait_settled(&id, LONG).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
        (id, path)
    }
}

fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + LONG;
    while !f() {
        assert!(Instant::now() < end, "기다리다 끝남: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

// ---- 확인과 받기 ----

#[test]
fn check_downloads_and_becomes_ready() {
    let server = Server::start();
    server.publish("0.2.0", DEB, &body());
    let t = env(&server, no_runner());
    let before = t.status();
    assert_eq!(
        before,
        json!({ "phase": "idle", "current": "0.1.0", "latest": null, "notes": [], "received": 0, "bytes": 0,
                "auto": true, "checkedAt": null, "error": null, "arrived": null, "misplaced": false })
    );
    let st = t.check();
    assert_eq!(st["phase"], "ready", "{st}");
    assert_eq!(st["latest"], "0.2.0");
    assert_eq!(st["notes"], json!(["빨라졌습니다"]));
    assert_eq!((&st["received"], &st["bytes"]), (&json!(100_000), &json!(100_000)));
    assert!(st["checkedAt"].is_u64());
    assert_eq!(st["error"], Value::Null);
    let file = t.updates().join(file_name("0.2.0", DEB));
    assert_eq!(std::fs::read(&file).unwrap(), body());
    assert_eq!(t.files(), [file_name("0.2.0", DEB)], "단계 파일은 남지 않는다");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(server.paths(), ["/latest.json".to_owned(), file_path("0.2.0", DEB), "/blob/0.2.0".into()]);
    // 주소만 부른다: 버전·쿠키·출처를 싣지 않는다.
    for (_, head) in server.hits.lock().unwrap().iter() {
        let h = head.to_lowercase();
        assert!(!h.contains("0.1.0") && !h.contains("cookie") && !h.contains("referer") && !h.contains("bitgeul"), "{h}");
    }

    // 다음에 켰을 때: 목록만 읽고 파일은 다시 받지 않는다.
    drop(t.core);
    let again = env_with(t.tmp, Some(config(&server, DEB, "/usr/bin/bitgeul".into(), "0.1.0")), no_runner());
    assert_eq!(again.status()["phase"], "idle");
    assert_eq!(again.check()["phase"], "ready");
    assert_eq!(server.paths().len(), 4);
    // 받아 둔 파일이 바뀌었으면 다시 받는다.
    std::fs::write(again.updates().join(file_name("0.2.0", DEB)), b"changed").unwrap();
    assert_eq!(again.check()["phase"], "ready");
    assert_eq!(server.paths().len(), 7);
    assert_eq!(std::fs::read(again.updates().join(file_name("0.2.0", DEB))).unwrap(), body());
    // 새 판으로 켰을 때: 새것이 없으니 받아 둔 파일을 지운다.
    drop(again.core);
    let new = env_with(again.tmp, Some(config(&server, DEB, "/usr/bin/bitgeul".into(), "0.2.0")), no_runner());
    let st = new.check();
    assert_eq!((&st["phase"], &st["latest"], &st["error"]), (&json!("idle"), &Value::Null, &Value::Null));
    assert!(st["checkedAt"].is_u64());
    assert!(new.files().is_empty());
}

/// 게시한 릴리스를 앞의 판이 받아들이는가: 진짜 열쇠(`keys.txt`)로 진짜 목록과 파일을 받는다. 릴리스를 낸 뒤 손으로 돌린다.
/// `BITGEUL_RELEASE_DIR=<latest.json과 릴리스 파일을 받아 둔 폴더> BITGEUL_RELEASE_FROM=0.1.0-demo.3 cargo test … --test update published -- --ignored`
#[test]
#[ignore = "게시한 릴리스 파일이 있어야 한다"]
fn published_release_is_taken_by_the_version_before() {
    let dir = PathBuf::from(std::env::var("BITGEUL_RELEASE_DIR").unwrap());
    let from = std::env::var("BITGEUL_RELEASE_FROM").unwrap();
    let latest = std::fs::read(dir.join("latest.json")).unwrap();
    let list: Value = serde_json::from_slice(&latest).unwrap();
    let list: Value = serde_json::from_str(list["manifest"].as_str().unwrap()).unwrap();
    let version = list["version"].as_str().unwrap();
    for target in [Target::MacosArm64, Target::Ubuntu2204Amd64, DEB] {
        let server = Server::start();
        server.set("/latest.json", Reply::Body(latest.clone()));
        let name = list["files"][target.name()]["name"].as_str().unwrap();
        server.set(&format!("/download/v{version}/{name}"), Reply::Body(std::fs::read(dir.join(name)).unwrap()));
        let keys = update::manifest::parse_keys(include_str!("../src/update/keys.txt"));
        let source = Source::test_server(&server.base).unwrap();
        let cfg = UpdateConfig::new(target, "/usr/bin/bitgeul".into(), from.parse().unwrap(), keys, source);
        let t = env_with(tempfile::tempdir().unwrap(), Some(cfg.expect("열쇠가 없음")), no_runner());
        let st = t.check();
        assert_eq!((&st["phase"], &st["latest"]), (&json!("ready"), &json!(version)), "{target:?}: {st}");
        assert_eq!(t.files(), [name]);
    }
}

/// 받아들이지 않는 것들: 오류를 남기고, 받은 파일이 하나도 없고, 지금 판은 그대로다.
#[test]
fn bad_updates_are_refused_and_leave_no_file() {
    let v = "0.2.0";
    let b = body();
    let key = TestKey::from_seed(SEED);
    let signed = |text: &str| Reply::Body(latest_json(&key, text).into());
    let mut altered = entry(v, DEB, &b);
    altered["sha256"] = json!("ab".repeat(32));
    let sized = |n: usize| {
        let mut e = entry(v, DEB, &b);
        e["bytes"] = json!(n);
        signed(&list_with(v, DEB, e, "kr.bitgeul.editor"))
    };
    let mut forged: Value = serde_json::from_str(&latest_json(&key, &list(v, DEB, &b))).unwrap();
    forged["manifest"] = json!(list("0.3.0", DEB, &b));
    let mut path_name = entry(v, DEB, &b);
    path_name["name"] = json!("../bitgeul.deb");
    let file = file_path(v, DEB);
    use ErrorCode::*;
    let cases: Vec<(&str, &str, Option<Reply>, ErrorCode)> = vec![
        ("다른 열쇠", "/latest.json", Some(Reply::Body(latest_json(&TestKey::from_seed(9), &list(v, DEB, &b)).into())), UpdateRejected),
        ("서명 뒤에 글을 바꿈", "/latest.json", Some(Reply::Body(forged.to_string().into())), UpdateRejected),
        ("다른 앱", "/latest.json", Some(signed(&list_with(v, DEB, entry(v, DEB, &b), "kr.other.app"))), UpdateRejected),
        ("이름이 길", "/latest.json", Some(signed(&list_with(v, DEB, path_name, "kr.bitgeul.editor"))), UpdateRejected),
        ("목록이 너무 큼", "/latest.json", Some(Reply::Body(vec![b' '; 64 * 1024 + 1])), UpdateRejected),
        ("목록이 없음", "/latest.json", None, UpdateFailed),
        ("목록을 목록 밖으로 넘김", "/latest.json", Some(Reply::Redirect("https://example.com/latest.json".into())), UpdateRejected),
        ("SHA가 다름", "/latest.json", Some(signed(&list_with(v, DEB, altered, "kr.bitgeul.editor"))), UpdateRejected),
        ("적힌 것보다 큼", "/latest.json", Some(sized(b.len() - 1)), UpdateRejected),
        ("적힌 것보다 작음", "/latest.json", Some(sized(b.len() + 1)), UpdateRejected),
        ("파일을 목록 밖으로 넘김", &file, Some(Reply::Redirect("https://example.com/x.deb".into())), UpdateRejected),
        ("파일이 없음", &file, None, UpdateFailed),
    ];
    for (what, path, reply, want) in cases {
        let server = Server::start();
        server.publish(v, DEB, &b);
        match reply {
            Some(r) => server.set(path, r),
            None => drop(server.routes.lock().unwrap().remove(path)),
        }
        let t = env(&server, no_runner());
        let st = t.check();
        assert_eq!(st["phase"], "idle", "{what}: {st}");
        assert_eq!(st["error"], serde_json::to_value(want).unwrap(), "{what}");
        assert_eq!(st["latest"], Value::Null, "{what}");
        assert!(t.files().is_empty(), "{what}: {:?}", t.files());
        assert_eq!(t.cmd("update_install", json!({})), Err(UpdateFailed), "{what}: 깔 것이 없다");
    }
}

#[test]
fn lower_or_missing_versions_are_not_updates() {
    let server = Server::start();
    let t = env(&server, no_runner());
    for (version, target) in [("0.0.9", DEB), ("0.1.0", DEB), ("0.1.0-demo.9", DEB), ("0.2.0", Target::Ubuntu2204Amd64)] {
        server.publish(version, target, &body());
        let st = t.check();
        assert_eq!((&st["phase"], &st["latest"], &st["error"]), (&json!("idle"), &Value::Null, &Value::Null), "{version}");
        assert!(st["checkedAt"].is_u64());
    }
    assert!(server.paths().iter().all(|p| p == "/latest.json"), "파일은 받지 않는다");
    assert!(t.files().is_empty());
}

#[test]
fn unreachable_server_is_offline_and_next_check_clears_it() {
    let server = Server::start();
    server.publish("0.2.0", DEB, &body());
    // 닫힌 포트.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let dead = Server { base: format!("http://{closed}"), ..server.clone() };
    let t = env(&dead, no_runner());
    let st = t.check();
    assert_eq!((&st["phase"], &st["error"]), (&json!("idle"), &json!("UPDATE_OFFLINE")));
    assert_eq!(st["checkedAt"], Value::Null, "마치지 못한 확인은 적지 않는다");

    // 실패 뒤 다시 확인하면 오류가 지워진다.
    server.set("/latest.json", Reply::Body(b"x".to_vec()));
    let t = env(&server, no_runner());
    assert_eq!(t.check()["error"], "UPDATE_REJECTED");
    server.publish("0.2.0", DEB, &body());
    let st = t.check();
    assert_eq!((&st["phase"], &st["error"]), (&json!("ready"), &Value::Null));
}

/// 받는 중에 자동 업데이트를 끄면 그만두고 파일을 남기지 않는다. 고른 것은 남는다.
#[test]
fn turning_auto_off_stops_the_download() {
    let server = Server::start();
    server.publish("0.2.0", DEB, &body());
    server.set("/blob/0.2.0", Reply::Drip(body().len()));
    let t = env(&server, no_runner());
    t.cmd("update_check", json!({})).unwrap();
    wait_until("받기 시작", || t.status()["received"].as_u64().unwrap() > 0);
    let st = t.status();
    assert_eq!((&st["phase"], &st["latest"]), (&json!("downloading"), &json!("0.2.0")));
    assert_eq!(t.files().len(), 1, "단계 파일 하나: {:?}", t.files());
    let off = t.cmd("update_auto", json!({ "on": false })).unwrap();
    assert_eq!((&off["phase"], &off["auto"], &off["error"]), (&json!("idle"), &json!(false), &Value::Null));
    wait_until("단계 파일 지움", || t.files().is_empty());
    assert!(!settings::auto_update(&t.data));
    assert!(!update::auto_check(t.core.config()), "꺼 두면 저절로 확인하지 않는다");
    // 사람이 누른 확인은 된다.
    server.publish("0.2.0", DEB, &body());
    assert_eq!(t.check()["phase"], "ready");
    let on = t.cmd("update_auto", json!({ "on": true })).unwrap();
    assert_eq!((&on["phase"], &on["auto"]), (&json!("ready"), &json!(true)));
    for bad in [json!({}), json!({ "on": "네" }), Value::Null] {
        assert_eq!(t.cmd("update_auto", bad), Err(ErrorCode::BadArgs));
    }
}

/// 받아 둔 것이 있는 동안 저절로 한 확인은 `ready`를 깜박이게 하지 않고, 더 새것을 다 받으면 바꾼다. 옛 파일은 지운다.
#[test]
fn quiet_check_keeps_ready_until_the_newer_one_is_here() {
    let server = Server::start();
    server.publish("0.2.0", DEB, &body());
    let t = env(&server, no_runner());
    std::fs::create_dir_all(t.updates()).unwrap();
    for old in ["bitgeul_0.1.0.deb", "bitgeul_0.2.0.deb.7.part"] {
        std::fs::write(t.updates().join(old), b"old").unwrap();
    }
    type Seen = Vec<(UpdatePhase, Option<String>)>;
    let seen: Arc<Mutex<Seen>> = Arc::default();
    let s2 = seen.clone();
    t.core.config().updater.set_listener(move |s| s2.lock().unwrap().push((s.phase, s.latest.clone())));
    assert_eq!(t.check()["phase"], "ready");
    assert_eq!(t.files(), [file_name("0.2.0", DEB)]);
    let phases = |v: &Seen| {
        let mut p: Vec<UpdatePhase> = v.iter().map(|x| x.0).collect();
        p.dedup();
        p
    };
    wait_until("마지막 알림", || seen.lock().unwrap().last().is_some_and(|x| x.0 == UpdatePhase::Ready));
    use UpdatePhase::*;
    assert_eq!(phases(&seen.lock().unwrap()), [Checking, Downloading, Ready]);

    seen.lock().unwrap().clear();
    let newer: Vec<u8> = body().into_iter().rev().collect();
    server.publish("0.3.0", DEB, &newer);
    assert!(update::auto_check(t.core.config()));
    wait_until("새것으로 바뀜", || t.status()["latest"] == "0.3.0");
    wait_until("마지막 알림", || seen.lock().unwrap().last().is_some_and(|x| x.1.as_deref() == Some("0.3.0")));
    assert_eq!(phases(&seen.lock().unwrap()), [Ready], "알약이 깜박이지 않는다");
    assert_eq!(t.files(), [file_name("0.3.0", DEB)]);

    // 저절로 한 확인이 실패해도 받아 둔 것은 그대로다.
    server.set("/latest.json", Reply::Body(b"x".to_vec()));
    assert!(update::auto_check(t.core.config()));
    wait_until("실패", || t.status()["error"] == "UPDATE_REJECTED");
    assert_eq!(t.status()["phase"], "ready");
    assert_eq!(t.files(), [file_name("0.3.0", DEB)]);
}

// ---- 깔기 ----

/// 깔기 앞에 고친 문서를 저장하고, 끝나면 열린 문서 경로를 남긴다. 까는 동안 새 녹음은 막는다.
#[test]
fn install_saves_documents_then_runs_apt_and_remembers_them() {
    struct Watch {
        core: Arc<OnceLock<Core>>,
        doc: OnceLock<(String, PathBuf, Vec<u8>)>,
        calls: AtomicUsize,
        file: OnceLock<PathBuf>,
    }
    impl CmdRunner for Watch {
        fn run(&self, prog: &str, args: &[&str], _: &[&str]) -> Result<RunOut, ErrorCode> {
            assert_eq!((prog, args[0], args[5]), ("/usr/bin/pkexec", "/usr/bin/apt-get", "install"));
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.file.set(args[6].into()).unwrap();
            assert_eq!(std::fs::read(args[6]).unwrap(), body());
            let (id, path, original) = self.doc.get().unwrap();
            assert_ne!(&std::fs::read(path).unwrap(), original, "고친 것을 먼저 저장한다");
            let core = self.core.get().unwrap();
            let run = |name, args| dispatch(core, name, args);
            assert_eq!(run("rec_start", json!({ "docId": id })).unwrap_err().code, ErrorCode::RecBusy);
            assert_eq!(run("update_status", json!({})).unwrap()["phase"], "installing");
            // 까는 중에 또 누르거나 확인해도 겹쳐 돌지 않는다.
            assert_eq!(run("update_install", json!({})).unwrap()["phase"], "installing");
            assert_eq!(run("update_check", json!({})).unwrap()["phase"], "installing");
            Ok(RunOut { code: Some(0), ..RunOut::default() })
        }
    }
    let server = Server::start();
    server.publish("0.2.0", DEB, &body());
    let core: Arc<OnceLock<Core>> = Arc::default();
    let watch = Arc::new(Watch { core: core.clone(), doc: OnceLock::new(), calls: AtomicUsize::new(0), file: OnceLock::new() });
    let t = env(&server, watch.clone());
    assert_eq!(t.check()["phase"], "ready");
    let (id, path) = t.open_doc("보고서.hwpx");
    let (_, second) = t.open_doc("둘째.hwpx");
    let untitled = t.core.docs.new_doc(bitgeul_core::protocol::DocFormat::Hwpx).unwrap();
    t.core.docs.wait_settled(&untitled.doc_id, LONG).unwrap();
    let original = std::fs::read(&path).unwrap();
    let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
    t.core.docs.edit(&id, vec![EditCmd::InsertText { at, text: "고침 ".into() }]).unwrap();
    watch.doc.set((id, path.clone(), original)).unwrap();
    let Env { tmp, data, core: owned } = t;
    assert!(core.set(owned).is_ok());
    let core = core.get().unwrap();

    let st = dispatch(core, "update_install", json!({})).unwrap();
    assert_eq!((&st["phase"], &st["latest"], &st["error"]), (&json!("installed"), &json!("0.2.0"), &Value::Null));
    assert!(!st.to_string().contains(tmp.path().to_str().unwrap()), "경로를 보내지 않는다");
    assert_eq!(watch.calls.load(Ordering::SeqCst), 1);
    assert!(!watch.file.get().unwrap().exists(), "다 깐 파일은 지운다");
    // 다시 누르거나 확인해도 그대로다.
    assert_eq!(dispatch(core, "update_install", json!({})).unwrap()["phase"], "installed");
    assert_eq!(dispatch(core, "update_check", json!({})).unwrap()["phase"], "installed");
    assert_eq!(watch.calls.load(Ordering::SeqCst), 1);
    // 이름 없는 문서는 빼고 연 차례대로 남는다.
    let paths: Vec<PathBuf> = [path, second].iter().map(|p| std::fs::canonicalize(p).unwrap()).collect();
    let kept: Vec<PathBuf> = reopen::take(&data).tabs.into_iter().map(|t| t.0).collect();
    assert_eq!(kept, paths);
}

#[test]
fn install_refusals_keep_or_drop_the_file() {
    let server = Server::start();
    server.publish("0.2.0", DEB, &body());
    let runner = pkexec(126);
    let t = env(&server, runner.clone());
    assert_eq!(t.cmd("update_install", json!({})), Err(ErrorCode::UpdateFailed), "받아 둔 것이 없다");
    assert_eq!(t.check()["phase"], "ready");

    // 녹음 중.
    let (id, _) = t.open_doc("회의.hwpx");
    t.cmd("rec_start", json!({ "docId": id })).unwrap();
    assert_eq!(t.cmd("update_install", json!({})), Err(ErrorCode::UpdateBusy));
    assert_eq!(t.status()["phase"], "ready");
    t.cmd("rec_stop", json!({})).unwrap();
    assert!(runner.calls().is_empty());

    // 암호 창을 닫음: 다시 누를 수 있다.
    assert_eq!(t.cmd("update_install", json!({})), Err(ErrorCode::UpdateCancelled));
    let st = t.status();
    assert_eq!((&st["phase"], &st["error"]), (&json!("ready"), &json!("UPDATE_CANCELLED")));
    assert_eq!(t.files().len(), 1);
    assert!(!t.data.join(reopen::FILE_NAME).exists(), "깔지 못했으면 남기지 않는다");
    runner.push("/usr/bin/pkexec", Ok(RunOut { code: Some(100), ..RunOut::default() }));
    assert_eq!(t.cmd("update_install", json!({})), Err(ErrorCode::UpdateFailed));
    assert_eq!(t.status()["phase"], "ready");

    // 받은 뒤 파일이 바뀜: 부르지 않고 지운다.
    let calls = runner.calls().len();
    std::fs::write(t.updates().join(file_name("0.2.0", DEB)), vec![0u8; 100_000]).unwrap();
    assert_eq!(t.cmd("update_install", json!({})), Err(ErrorCode::UpdateRejected));
    let st = t.status();
    assert_eq!((&st["phase"], &st["error"]), (&json!("idle"), &json!("UPDATE_REJECTED")));
    assert!(t.files().is_empty());
    assert_eq!(runner.calls().len(), calls);
}

#[test]
fn builds_without_update_support_are_off() {
    let t = env_with(tempfile::tempdir().unwrap(), None, no_runner());
    let st = t.status();
    assert_eq!((&st["phase"], &st["latest"], &st["auto"]), (&json!("off"), &Value::Null, &json!(true)));
    assert_eq!(st["current"], bitgeul_core::app_info().version);
    assert_eq!(t.cmd("update_check", json!({})).unwrap(), st);
    assert!(!update::auto_check(t.core.config()));
    assert_eq!(t.cmd("update_install", json!({})), Err(ErrorCode::UpdateFailed));
    update::install_on_exit(t.core.config(), Duration::ZERO);
}

#[test]
fn dev_server_fake_walks_through_the_phases() {
    let t = env_with(tempfile::tempdir().unwrap(), Some(UpdateConfig::fake()), no_runner());
    assert_eq!(t.status()["phase"], "idle");
    let st = t.cmd("update_check", json!({})).unwrap();
    assert_eq!((&st["phase"], &st["latest"]), (&json!("ready"), &json!("9.9.9")));
    assert_eq!(t.cmd("update_install", json!({})).unwrap()["phase"], "installed");
    assert!(!t.updates().exists());
}

// ---- 맥: 끌 때 바꿔 넣기 ----

/// tar는 진짜로 돌리고 ditto는 여기서 베낀다. codesign은 늘 맞다고 한다.
struct MacRunner;

impl CmdRunner for MacRunner {
    fn run(&self, prog: &str, args: &[&str], keep: &[&str]) -> Result<RunOut, ErrorCode> {
        match prog {
            "/usr/bin/env" => SystemRunner.run(prog, args, keep),
            "/usr/bin/codesign" => Ok(RunOut { code: Some(0), ..RunOut::default() }),
            "/usr/bin/ditto" => {
                make_app(Path::new(args[1]), &std::fs::read_to_string(Path::new(args[0]).join("Contents/MacOS/bitgeul")).unwrap());
                Ok(RunOut { code: Some(0), ..RunOut::default() })
            }
            _ => Err(ErrorCode::NotFound),
        }
    }
}

fn make_app(app: &Path, text: &str) -> PathBuf {
    let exe = app.join("Contents/MacOS/bitgeul");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, text).unwrap();
    exe
}

const MAC: Target = Target::MacosArm64;

/// 맥의 새 판 0.2.0("새 판")을 올린 서버.
fn mac_server() -> Server {
    let src = tempfile::tempdir().unwrap();
    make_app(&src.path().join("빛글.app"), "새 판");
    let packed = src.path().join("x.tar.gz");
    let mut tar = std::process::Command::new("/usr/bin/tar");
    tar.arg("-czf").arg(&packed).arg("-C").arg(src.path()).arg("빛글.app");
    assert!(tar.status().unwrap().success());
    let server = Server::start();
    server.publish("0.2.0", MAC, &std::fs::read(&packed).unwrap());
    server
}

#[test]
fn mac_swaps_the_app_when_quitting_only_if_auto_is_on() {
    let server = mac_server();
    let tmp = tempfile::tempdir().unwrap();
    let exe = make_app(&tmp.path().join("Applications/빛글.app"), "옛 판");
    let t = env_with(tmp, Some(config(&server, MAC, exe.clone(), "0.1.0")), Arc::new(MacRunner));
    let installed = || std::fs::read_to_string(&exe).unwrap();
    let cfg = t.core.config();
    update::install_on_exit(cfg, Duration::ZERO);
    assert_eq!(installed(), "옛 판", "받아 둔 것이 없다");
    assert_eq!(t.check()["phase"], "ready");
    t.cmd("update_auto", json!({ "on": false })).unwrap();
    update::install_on_exit(cfg, Duration::ZERO);
    assert_eq!(installed(), "옛 판", "꺼 두었다");
    t.cmd("update_auto", json!({ "on": true })).unwrap();
    update::install_on_exit(cfg, Duration::ZERO);
    assert_eq!(installed(), "새 판");
    assert_eq!(t.status()["phase"], "installed");
    assert!(!t.data.join(reopen::FILE_NAME).exists(), "끌 때 바꾼 것은 문서를 다시 열지 않는다");
}

/// 새 판을 제자리에 넣은 바로 뒤, 알약으로 깔 때와 끌 때 모두 새 판이 키를 받아 제 이름으로 다시 넣는다. 넣지 못한 때는 하지 않는다.
#[test]
fn mac_hands_the_key_to_the_new_version_right_after_the_swap() {
    const FAKE: &str = "test-key-not-real";
    /// 새 판까지 흉내 낸다. 부른 때 그 자리에 있던 앱과, 새 판이 키를 넣었는지를 적는다.
    struct NewVersion(Arc<MemoryStore>, bool, Mutex<Vec<(String, bool)>>);
    impl CmdRunner for NewVersion {
        fn run(&self, prog: &str, args: &[&str], keep: &[&str]) -> Result<RunOut, ErrorCode> {
            match prog {
                "/usr/bin/codesign" if !self.1 => Ok(RunOut { code: Some(1), ..RunOut::default() }),
                _ => MacRunner.run(prog, args, keep),
            }
        }
        fn hand(
            &self,
            prog: &str,
            args: &[&str],
            _: &[&str],
            _: &str,
            _: Duration,
            give: &mut dyn FnMut(&mut dyn Write) -> std::io::Result<()>,
        ) -> Result<bool, ErrorCode> {
            assert_eq!(args, [handover::TAKE_ARG]);
            let mut pipe = Vec::new();
            give(&mut pipe).unwrap();
            assert!(self.0.get(SecretKey::Anthropic).unwrap().is_none(), "옛 판이 먼저 지운다");
            let done = handover::take(&*self.0, &pipe[..], std::io::sink());
            self.2.lock().unwrap().push((std::fs::read_to_string(prog).unwrap(), done));
            Ok(done)
        }
    }
    let server = mac_server();
    for (quitting, signed) in [(false, true), (true, true), (false, false), (true, false)] {
        let keys = Arc::new(MemoryStore::new());
        keys.set(SecretKey::Anthropic, FAKE).unwrap();
        let runner = Arc::new(NewVersion(keys.clone(), signed, Mutex::default()));
        let tmp = tempfile::tempdir().unwrap();
        let exe = make_app(&tmp.path().join("Applications/빛글.app"), "옛 판");
        let t = env_with_keys(tmp, Some(config(&server, MAC, exe, "0.1.0")), runner.clone(), keys.clone());
        assert_eq!(t.check()["phase"], "ready");
        if quitting {
            update::install_on_exit(t.core.config(), Duration::ZERO);
        } else {
            assert_eq!(t.cmd("update_install", json!({})).is_ok(), signed);
        }
        let want = if signed { vec![("새 판".to_owned(), true)] } else { vec![] };
        assert_eq!(*runner.2.lock().unwrap(), want, "끌 때 {quitting}, 서명 {signed}");
        assert_eq!(keys.get(SecretKey::Anthropic).unwrap().unwrap().expose(), FAKE);
        assert!(!t.status().to_string().contains(FAKE));
    }
}

/// 켜 둔 채 바꿀 때는 앱이 바꾸기 앞에 할 일을 한다(맥의 파일 창 일꾼을 깨운다). 그때 제자리에는 아직 옛 판이 있다.
/// 끌 때는 파일 창을 더 띄우지 않으므로 하지 않는다.
#[test]
fn mac_prepares_before_the_running_app_is_swapped() {
    let server = mac_server();
    for quitting in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let exe = make_app(&tmp.path().join("Applications/빛글.app"), "옛 판");
        let t = env_with(tmp, Some(config(&server, MAC, exe.clone(), "0.1.0")), Arc::new(MacRunner));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (log, at) = (seen.clone(), exe.clone());
        t.core.config().updater.set_before_swap(move || log.lock().unwrap().push(std::fs::read_to_string(&at).unwrap()));
        assert_eq!(t.check()["phase"], "ready");
        assert!(seen.lock().unwrap().is_empty(), "받기만 했다");
        if quitting {
            update::install_on_exit(t.core.config(), Duration::ZERO);
        } else {
            t.cmd("update_install", json!({})).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "새 판");
        assert_eq!(*seen.lock().unwrap(), if quitting { vec![] } else { vec!["옛 판".to_owned()] });
    }
}

/// 우분투는 암호가 필요하므로 끌 때 하지 않는다.
#[test]
fn ubuntu_never_installs_when_quitting() {
    let server = Server::start();
    server.publish("0.2.0", DEB, &body());
    let runner = pkexec(0);
    let t = env(&server, runner.clone());
    assert_eq!(t.check()["phase"], "ready");
    update::install_on_exit(t.core.config(), Duration::ZERO);
    assert!(runner.calls().is_empty());
    assert_eq!(t.status()["phase"], "ready");
}

// ---- 맥: 응용 프로그램 폴더로 옮기기(`misplaced`, `update_relocate`) ----

/// 내려받은 뒤 옮기지 않고 연 맥 앱. 응용 프로그램 폴더는 임시 폴더다. 새 판 0.2.0이 올라와 있다.
fn translocated(server: &Server, runner: Arc<dyn CmdRunner>) -> (Env, PathBuf) {
    server.publish("0.2.0", Target::MacosArm64, &body());
    let tmp = tempfile::tempdir().unwrap();
    let exe = make_app(&tmp.path().join("AppTranslocation/1-2/d/빛글.app"), "연 판");
    let apps = tmp.path().join("Applications");
    std::fs::create_dir(&apps).unwrap();
    let update = config(server, Target::MacosArm64, exe, "0.1.0").with_apps(apps.clone());
    (env_with(tmp, Some(update), runner), apps.join("빛글.app/Contents/MacOS/bitgeul"))
}

/// 깔 수 없는 자리에서는 저절로 확인하지도 받지도 않는다. 사람이 누른 확인은 된다. 끌 때 깔기도 하지 않는다.
#[test]
fn misplaced_app_checks_only_when_asked() {
    let server = Server::start();
    let (t, moved) = translocated(&server, Arc::new(MacRunner));
    assert_eq!(t.status()["misplaced"], true);
    assert!(!update::auto_check(t.core.config()));
    assert!(server.paths().is_empty());
    assert_eq!(t.check()["phase"], "ready");
    update::install_on_exit(t.core.config(), Duration::ZERO);
    let st = t.status();
    assert_eq!((&st["phase"], &st["error"]), (&json!("ready"), &Value::Null), "해 보지도 않는다");
    assert!(!moved.exists());
}

#[test]
fn relocate_moves_the_app_and_restarts_from_there() {
    let server = Server::start();
    let (t, moved) = translocated(&server, Arc::new(MacRunner));
    let from = update::restart_exe(t.core.config()).unwrap();
    // 녹음 중이면 새 버전 깔기와 같이 막는다.
    let (doc, _) = t.open_doc("a.hwpx");
    t.cmd("rec_start", json!({ "docId": doc })).unwrap();
    assert_eq!(t.cmd("update_relocate", json!({})), Err(ErrorCode::UpdateBusy));
    assert!(!moved.exists());
    t.cmd("rec_stop", json!({})).unwrap();

    let st = t.cmd("update_relocate", json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(&moved).unwrap(), "연 판");
    assert_eq!(std::fs::read_to_string(&from).unwrap(), "연 판", "원본은 그대로다");
    assert_eq!(update::restart_exe(t.core.config()), Some(moved.clone()));
    assert_eq!((&st["phase"], &st["misplaced"]), (&json!("idle"), &json!(true)), "이 실행은 아직 옛 자리에서 돈다");
    let text = st.to_string();
    assert!(!text.contains("Applications") && !text.contains("빛글.app"), "{text}");
    // 다시 켜기를 그만둔 뒤 또 누르면 다시 베끼지 않고 켤 자리만 그대로다.
    std::fs::write(&moved, "표시").unwrap();
    t.cmd("update_relocate", json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(&moved).unwrap(), "표시");
    // 새 녹음을 막던 것이 풀렸다.
    t.cmd("rec_start", json!({ "docId": doc })).unwrap();
    t.cmd("rec_stop", json!({})).unwrap();
}

/// 옮기지 못하면 지금 앱은 그대로 돌고, 다시 켜는 자리도 바뀌지 않으며, 다시 해 볼 수 있다.
#[test]
fn relocate_failure_changes_nothing() {
    let server = Server::start();
    let (t, moved) = translocated(&server, no_runner());
    let from = update::restart_exe(t.core.config());
    for _ in 0..2 {
        assert_eq!(t.cmd("update_relocate", json!({})), Err(ErrorCode::UpdateFailed));
        assert_eq!(update::restart_exe(t.core.config()), from);
        assert!(!moved.exists());
    }
    let st = t.status();
    assert_eq!((&st["phase"], &st["error"]), (&json!("idle"), &Value::Null), "업데이트의 오류가 아니다");
}

/// 제자리에 있는 앱, 우분투, 업데이트를 받지 않는 판은 옮길 것이 없다.
#[test]
fn relocate_is_only_for_a_misplaced_mac_app() {
    let server = Server::start();
    let tmp = tempfile::tempdir().unwrap();
    let exe = make_app(&tmp.path().join("Applications/빛글.app"), "제자리");
    let mac = config(&server, Target::MacosArm64, exe, "0.1.0").with_apps(tmp.path().join("Other"));
    for (tmp, update) in [
        (tmp, Some(mac)),
        (tempfile::tempdir().unwrap(), Some(config(&server, DEB, "/usr/bin/bitgeul".into(), "0.1.0"))),
        (tempfile::tempdir().unwrap(), None),
    ] {
        let runner = Arc::new(FakeRunner::default());
        let t = env_with(tmp, update, runner.clone());
        assert_eq!(t.status()["misplaced"], false);
        assert_eq!(t.cmd("update_relocate", json!({})), Err(ErrorCode::UpdateFailed));
        assert!(runner.calls().is_empty());
    }
}

/// 옮기는 가운데 끄거나 모두 제거를 하면: 끝나기를 기다리고, 지우기는 막는다.
#[test]
fn quitting_waits_for_a_move_in_progress() {
    struct Slow(Arc<OnceLock<(Core, String)>>);
    impl CmdRunner for Slow {
        fn run(&self, prog: &str, args: &[&str], keep: &[&str]) -> Result<RunOut, ErrorCode> {
            if prog == "/usr/bin/ditto" {
                let (core, doc) = self.0.get().unwrap();
                assert_eq!(dispatch(core, "wipe_run", json!({})).unwrap_err().code, ErrorCode::WipeBlocked);
                assert_eq!(dispatch(core, "rec_start", json!({ "docId": doc })).unwrap_err().code, ErrorCode::RecBusy);
                std::thread::sleep(Duration::from_millis(300));
            }
            MacRunner.run(prog, args, keep)
        }
    }
    let server = Server::start();
    let core: Arc<OnceLock<(Core, String)>> = Arc::default();
    let (t, moved) = translocated(&server, Arc::new(Slow(core.clone())));
    let (doc, _) = t.open_doc("a.hwpx");
    let Env { core: owned, tmp: _tmp, .. } = t;
    assert!(core.set((owned, doc)).is_ok());
    let (core, _) = core.get().unwrap();
    std::thread::scope(|s| {
        let job = s.spawn(|| dispatch(core, "update_relocate", json!({})));
        let apps = moved.ancestors().nth(4).unwrap();
        wait_until("옮기기 시작", || std::fs::read_dir(apps).unwrap().count() > 0);
        update::install_on_exit(core.config(), LONG);
        assert!(moved.exists(), "끝난 뒤에 돌아온다");
        assert!(job.join().unwrap().is_ok());
    });
}

#[test]
fn dev_server_fake_can_be_misplaced() {
    let t = env_with(tempfile::tempdir().unwrap(), Some(UpdateConfig::fake()), no_runner());
    assert_eq!(t.status()["misplaced"], false);
    assert_eq!(t.cmd("update_relocate", json!({})), Err(ErrorCode::UpdateFailed));
    update::fake_reset(t.core.config(), false, true);
    assert_eq!(t.status()["misplaced"], true);
    assert_eq!(t.cmd("update_relocate", json!({})).unwrap()["phase"], "idle");
    update::fake_reset(t.core.config(), false, false);
    assert_eq!(t.status()["misplaced"], false);
}

// ---- 모두 제거 ----

/// 받아 둔 것·받는 중인 것·설정·다시 열 목록을 모두 지우고, 이번 실행 동안 저절로 확인하지 않는다.
#[test]
fn wipe_removes_updates_and_pauses_auto_checks() {
    for downloading in [false, true] {
        let server = Server::start();
        server.publish("0.2.0", DEB, &body());
        if downloading {
            server.set("/blob/0.2.0", Reply::Drip(body().len()));
        }
        let t = env(&server, no_runner());
        t.cmd("update_auto", json!({ "on": false })).unwrap();
        t.cmd("update_auto", json!({ "on": true })).unwrap();
        reopen::save(&t.data, &[t.tmp.path().join("a.hwpx")]).unwrap();
        t.cmd("update_check", json!({})).unwrap();
        if downloading {
            wait_until("받기 시작", || t.status()["received"].as_u64().unwrap() > 0);
        } else {
            assert_eq!(t.settled()["phase"], "ready");
        }
        let done = t.cmd("wipe_run", json!({})).unwrap();
        assert_eq!(done["leftover"], 0, "{done}");
        let st = t.status();
        assert_eq!((&st["phase"], &st["error"]), (&json!("idle"), &Value::Null));
        assert!(!update::auto_check(t.core.config()));
        std::thread::sleep(Duration::from_millis(200));
        assert!(!t.data.exists(), "지운 폴더에 아무것도 다시 생기지 않는다(받는 중 {downloading})");
    }
}

/// 까는 중에는 받은 파일을 쓰고 있으므로 모두 제거를 막는다.
#[test]
fn wipe_is_blocked_while_installing() {
    struct Wiping(Arc<OnceLock<Core>>);
    impl CmdRunner for Wiping {
        fn run(&self, _: &str, args: &[&str], _: &[&str]) -> Result<RunOut, ErrorCode> {
            let e = dispatch(self.0.get().unwrap(), "wipe_run", json!({})).unwrap_err();
            assert_eq!(e.code, ErrorCode::WipeBlocked);
            assert!(Path::new(args[6]).exists());
            Ok(RunOut { code: Some(0), ..RunOut::default() })
        }
    }
    let server = Server::start();
    server.publish("0.2.0", DEB, &body());
    let core: Arc<OnceLock<Core>> = Arc::default();
    let t = env(&server, Arc::new(Wiping(core.clone())));
    assert_eq!(t.check()["phase"], "ready");
    let Env { core: owned, tmp: _tmp, .. } = t;
    assert!(core.set(owned).is_ok());
    let core = core.get().unwrap();
    assert_eq!(dispatch(core, "update_install", json!({})).unwrap()["phase"], "installed");
    assert_eq!(dispatch(core, "wipe_run", json!({})).unwrap()["leftover"], 0);
}

// ---- "새 버전으로 바뀌었습니다"(`arrived`, `settings.json`의 `lastVersion`) ----

/// 데이터 폴더를 `before`로 꾸며 놓고 `current` 판을 켠다. 켜기만 하므로 밖에 나가지 않는다.
fn start_with(current: &str, before: impl FnOnce(&Path)) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    before(&tmp.path().join("app").join("data"));
    let keys = vec![TestKey::from_seed(SEED).public()];
    let cfg = UpdateConfig::new(DEB, "/usr/bin/bitgeul".into(), current.parse().unwrap(), keys, Source::github());
    env_with(tmp, cfg, no_runner())
}

/// 전에 쓰던 데이터 폴더: 표식이 있고, `settings`가 있으면 그 글의 설정 파일도.
fn used(data: &Path, settings: Option<&str>) {
    std::fs::create_dir_all(data).unwrap();
    std::fs::write(data.join(bitgeul_core::wipe::MARKER_NAME), "x").unwrap();
    if let Some(text) = settings {
        std::fs::write(data.join(settings::FILE_NAME), text).unwrap();
    }
}

fn saved(t: &Env) -> Value {
    serde_json::from_slice(&std::fs::read(t.data.join(settings::FILE_NAME)).unwrap()).unwrap()
}

#[test]
fn first_install_is_not_told_but_the_version_is_kept() {
    let t = start_with("0.1.0-demo.5", |_| {});
    assert_eq!(t.status()["arrived"], Value::Null);
    assert_eq!(saved(&t), json!({ "lastVersion": "0.1.0-demo.5" }));
    // 표식 없이 다른 것만 있는 폴더(웹뷰가 먼저 쓴 첫 설치)도 알리지 않는다.
    let t = start_with("0.1.0-demo.5", |data| {
        std::fs::create_dir_all(data.join("webview")).unwrap();
    });
    assert_eq!(t.status()["arrived"], Value::Null);
}

#[test]
fn a_data_folder_from_an_older_demo_is_told_once() {
    let t = start_with("0.1.0-demo.5", |data| used(data, None));
    let notes = t.status()["arrived"]["notes"].as_array().unwrap().clone();
    assert!(!notes.is_empty() && notes.len() <= 5);
    assert_eq!(saved(&t)["lastVersion"], "0.1.0-demo.5");
    // 다음에 켜면 다시 알리지 않는다.
    let again = Env { core: Core::with_config({ let mut c = CoreConfig::new(t.data.clone()); c.update = t.core.config().update.clone(); c }), ..t };
    assert_eq!(again.status()["arrived"], Value::Null);
}

#[test]
fn only_a_lower_recorded_version_counts_as_changed() {
    for (last, arrived) in [
        ("0.1.0-demo.4", true),
        ("0.0.9", true),
        ("0.1.0-demo.9", false),
        ("0.1.0-demo.10", false),
        ("0.1.0", false),
        ("오늘", false),
    ] {
        let text = json!({ "autoUpdate": false, "lastVersion": last, "later": [1] }).to_string();
        let t = start_with("0.1.0-demo.9", |data| used(data, Some(&text)));
        assert_eq!(!t.status()["arrived"].is_null(), arrived, "{last}");
        assert_eq!(saved(&t), json!({ "autoUpdate": false, "lastVersion": "0.1.0-demo.9", "later": [1] }), "{last}");
    }
    // 번호는 글자가 아니라 수로 견준다.
    let t = start_with("0.1.0-demo.10", |data| used(data, Some(r#"{"lastVersion":"0.1.0-demo.9"}"#)));
    assert!(!t.status()["arrived"].is_null());
}

/// 가를 수 없으면 알리지 않는다. 적지 못해도 앱은 돈다.
#[test]
fn unsure_means_quiet() {
    for text in ["{\"lastVer", "[1]", r#"{"lastVersion":5}"#] {
        let t = start_with("0.2.0", |data| used(data, Some(text)));
        assert_eq!(t.status()["arrived"], Value::Null, "{text}");
        assert_eq!(saved(&t)["lastVersion"], "0.2.0", "{text}");
    }
    let t = start_with("0.2.0", |data| {
        used(data, None);
        std::fs::create_dir(data.join(settings::FILE_NAME)).unwrap();
    });
    assert_eq!(t.status()["arrived"], Value::Null);
    assert_eq!(t.status()["phase"], "idle");
    assert!(t.data.join(settings::FILE_NAME).is_dir());
}

#[test]
fn builds_without_update_support_record_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    used(&tmp.path().join("app").join("data"), None);
    let t = env_with(tmp, None, no_runner());
    assert_eq!(t.status()["arrived"], Value::Null);
    assert!(!t.data.join(settings::FILE_NAME).exists());
}

/// 개발 서버의 가짜는 저절로 알리지 않는다. 브라우저 시험이 따로 켜고 끈다.
#[test]
fn dev_server_fake_tells_only_when_asked() {
    let tmp = tempfile::tempdir().unwrap();
    used(&tmp.path().join("app").join("data"), None);
    let t = env_with(tmp, Some(UpdateConfig::fake()), no_runner());
    assert_eq!(t.status()["arrived"], Value::Null);
    t.cmd("update_check", json!({})).unwrap();
    t.cmd("update_install", json!({})).unwrap();
    update::fake_reset(t.core.config(), true, false);
    assert_eq!(t.status()["phase"], "idle", "깐 것도 되돌린다");
    assert!(!t.status()["arrived"]["notes"].as_array().unwrap().is_empty());
    update::fake_reset(t.core.config(), false, false);
    assert_eq!(t.status()["arrived"], Value::Null);
}
