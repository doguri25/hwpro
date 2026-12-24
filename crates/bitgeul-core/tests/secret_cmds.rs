//! 첫 바퀴 D1: 키 보관 명령(`secret_status`·`secret_set`·`secret_delete`).
//! 키는 어떤 응답·오류·`Debug`에도 나가지 않는다. 가짜 키 `test-key-not-real`만 쓴다.
//! `cargo test -p bitgeul-core --all-features --test secret_cmds`

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::ai::{AiProvider, ClaudeProvider, KeyCheck, SuggestReq, SuggestResp, SummaryReq, SummaryResp};
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{CmdError, ErrorCode};
use bitgeul_core::secret::{MemoryStore, Secret, SecretKey, SecretStore};
use serde_json::{json, Value};

const FAKE: &str = "test-key-not-real";

struct Env {
    _tmp: tempfile::TempDir,
    core: Core,
    store: Arc<MemoryStore>,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(MemoryStore::new());
    let mut cfg = CoreConfig::new(tmp.path().to_path_buf());
    cfg.secret = store.clone();
    Env { core: Core::with_config(cfg), _tmp: tmp, store }
}

fn core_with(store: Arc<dyn SecretStore>) -> (tempfile::TempDir, Core) {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = CoreConfig::new(tmp.path().to_path_buf());
    cfg.secret = store;
    (tmp, Core::with_config(cfg))
}

fn status(core: &Core) -> Value {
    dispatch(core, "secret_status", json!({ "provider": "anthropic" })).unwrap()
}

/// 결과든 오류든, JSON과 `Debug` 어디에도 `needle`이 없어야 한다.
fn assert_hidden(r: &Result<Value, CmdError>, needle: &str) {
    let shown = match r {
        Ok(v) => format!("{v} {v:?}"),
        Err(e) => format!("{} {e:?}", serde_json::to_string(e).unwrap()),
    };
    assert!(!shown.contains(needle), "키가 새었다: {shown}");
}

#[test]
fn secret_set_never_echoes_key() {
    let e = env();
    let r = dispatch(&e.core, "secret_set", json!({ "provider": "anthropic", "key": format!("  {FAKE}\n") }));
    assert_hidden(&r, FAKE);
    assert_eq!(r.unwrap(), json!({ "saved": true }));
    // 앞뒤 공백을 지우고 넣었다.
    assert_eq!(e.store.get(SecretKey::Anthropic).unwrap().unwrap().expose(), FAKE);

    let st = status(&e.core);
    assert_hidden(&Ok(st.clone()), FAKE);
    assert_eq!(st, json!({ "saved": true, "available": true }));

    // 잘못된 키: 너무 김, 줄바꿈이 가운데 듦, 빈 글, 공백뿐 — 모두 BAD_ARGS이고 글을 되비추지 않는다.
    let long = FAKE.repeat(40); // 680자
    let bad = [long.clone(), format!("{FAKE}\n{FAKE}"), String::new(), "   ".to_string()];
    for k in &bad {
        let r = dispatch(&e.core, "secret_set", json!({ "provider": "anthropic", "key": k }));
        assert_hidden(&r, FAKE);
        assert_eq!(r.unwrap_err().code, ErrorCode::BadArgs, "{}", k.len());
    }
    // 키 칸의 모양이 틀린 인자(숫자)와 provider가 빠진 인자도 되비추지 않는다.
    let r = dispatch(&e.core, "secret_set", json!({ "key": FAKE }));
    assert_hidden(&r, FAKE);
    assert_eq!(r.unwrap_err().code, ErrorCode::BadArgs);
    let r = dispatch(&e.core, "secret_set", json!({ "provider": FAKE, "key": FAKE }));
    assert_hidden(&r, FAKE);
    assert_eq!(r.unwrap_err().code, ErrorCode::BadArgs);
    // 거절된 키는 저장소를 바꾸지 않았다.
    assert_eq!(e.store.get(SecretKey::Anthropic).unwrap().unwrap().expose(), FAKE);
    // 저장소·설정의 Debug에도 없다.
    let shown = format!("{:?} {:?}", e.store, e.core.config());
    assert!(!shown.contains(FAKE), "{shown}");
}

#[test]
fn status_reports_saved_only() {
    let e = env();
    assert_eq!(status(&e.core), json!({ "saved": false, "available": true }));
    dispatch(&e.core, "secret_set", json!({ "provider": "anthropic", "key": FAKE })).unwrap();
    let st = status(&e.core);
    // 두 칸뿐이다(값·길이·끝 글자 없음).
    assert_eq!(st.as_object().unwrap().len(), 2);
    assert_eq!(st, json!({ "saved": true, "available": true }));
}

#[test]
fn delete_then_status_false() {
    let e = env();
    dispatch(&e.core, "secret_set", json!({ "provider": "anthropic", "key": FAKE })).unwrap();
    assert_eq!(
        dispatch(&e.core, "secret_delete", json!({ "provider": "anthropic" })).unwrap(),
        json!({ "saved": false })
    );
    assert_eq!(status(&e.core), json!({ "saved": false, "available": true }));
    assert!(e.store.get(SecretKey::Anthropic).unwrap().is_none());
    // 없는 키를 지워도 괜찮다.
    dispatch(&e.core, "secret_delete", json!({ "provider": "anthropic" })).unwrap();
}

#[test]
fn unknown_provider_rejected() {
    let e = env();
    for name in ["secret_status", "secret_delete"] {
        assert_eq!(dispatch(&e.core, name, json!({ "provider": "openai" })).unwrap_err().code, ErrorCode::BadArgs);
        assert_eq!(dispatch(&e.core, name, Value::Null).unwrap_err().code, ErrorCode::BadArgs);
    }
    let r = dispatch(&e.core, "secret_set", json!({ "provider": "openai", "key": FAKE }));
    assert_hidden(&r, FAKE);
    assert_eq!(r.unwrap_err().code, ErrorCode::BadArgs);
    assert!(e.store.get(SecretKey::Anthropic).unwrap().is_none());
    // 이 모듈이 모르는 secret_ 이름은 모르는 명령이다.
    assert_eq!(dispatch(&e.core, "secret_get", json!({ "provider": "anthropic" })).unwrap_err().code, ErrorCode::UnknownCommand);
}

/// 늘 실패하는 저장소(보안 저장소가 없는 우분투 흉내).
struct BrokenStore;

impl SecretStore for BrokenStore {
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

/// `available`은 참이라고 하지만 실제로는 실패하는 저장소(잠김 등).
struct FlakyStore;

impl SecretStore for FlakyStore {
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
        true
    }
}

#[test]
fn store_unavailable_reports_code() {
    let stores: [Arc<dyn SecretStore>; 2] = [Arc::new(BrokenStore), Arc::new(FlakyStore)];
    for store in stores {
        let (_tmp, core) = core_with(store);
        assert_eq!(status(&core), json!({ "saved": false, "available": false }));
        let r = dispatch(&core, "secret_set", json!({ "provider": "anthropic", "key": FAKE }));
        assert_hidden(&r, FAKE);
        assert_eq!(r.unwrap_err().code, ErrorCode::KeyStoreUnavailable);
        assert_eq!(
            dispatch(&core, "secret_delete", json!({ "provider": "anthropic" })).unwrap_err().code,
            ErrorCode::KeyStoreUnavailable
        );
    }
}

// ---- 키 시험(`secret_test`): 시험 안의 가짜 서버로만 보낸다 ----

/// 연결마다 요청 머리(소문자)를 넘기고 `status`로 답한다. 몸은 일부러 모델 정보가 아니다.
fn serve(status: u16) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for s in listener.incoming() {
            let Ok(mut s) = s else { continue };
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            let (mut buf, mut chunk) = (Vec::new(), [0u8; 4096]);
            while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                match s.read(&mut chunk) {
                    Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
                    _ => break,
                }
            }
            let _ = tx.send(String::from_utf8_lossy(&buf).to_lowercase());
            let _ = write!(s, "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}");
        }
    });
    (base, rx)
}

fn claude(store: &Arc<MemoryStore>, base: &str) -> Arc<dyn AiProvider> {
    Arc::new(ClaudeProvider::new(store.clone()).with_test_server(base).unwrap().with_timeout(Duration::from_secs(10)))
}

fn env_with(ai: impl FnOnce(&Arc<MemoryStore>) -> Arc<dyn AiProvider>) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(MemoryStore::new());
    let mut cfg = CoreConfig::new(tmp.path().to_path_buf());
    cfg.secret = store.clone();
    cfg.ai = Some(ai(&store));
    Env { core: Core::with_config(cfg), _tmp: tmp, store }
}

fn test_key(core: &Core) -> Result<Value, CmdError> {
    dispatch(core, "secret_test", json!({ "provider": "anthropic" }))
}

#[test]
fn secret_test_tells_by_status_and_sends_no_text() {
    for (status, state) in [
        (200, "valid"),
        (401, "invalid"),
        (400, "unusable"),
        (403, "unusable"),
        (404, "unusable"),
        (429, "unknown"),
        (529, "unknown"),
    ] {
        let (base, rx) = serve(status);
        let e = env_with(|s| claude(s, &base));
        e.store.set(SecretKey::Anthropic, FAKE).unwrap();
        let r = test_key(&e.core);
        assert_hidden(&r, FAKE);
        assert_eq!(r.unwrap(), json!({ "state": state }), "{status}");
        let sent = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // 모델 정보를 묻는 GET 하나뿐이다: 글도 몸도 없고 토큰을 쓰지 않는다.
        assert!(sent.starts_with("get /v1/models/claude-opus-5-5 http/1.1\r\n"), "{sent}");
        assert!(sent.ends_with("\r\n\r\n"), "{sent}");
        assert!(sent.contains(&format!("authorization: bearer {FAKE}")), "{sent}");
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err(), "{status}: 다시 보내지 않는다");
        // 틀린 키여도 지우지 않는다.
        assert_eq!(status_saved(&e.core), json!(true));
    }
}

fn status_saved(core: &Core) -> Value {
    status(core)["saved"].clone()
}

#[test]
fn secret_test_without_connection_or_key() {
    // 닿지 못하면 확인하지 못한 것이다(키가 틀렸다고 하지 않는다).
    let closed = format!("http://{}", TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap());
    let e = env_with(|s| claude(s, &closed));
    e.store.set(SecretKey::Anthropic, FAKE).unwrap();
    assert_eq!(test_key(&e.core).unwrap(), json!({ "state": "unknown" }));
    // 키가 없으면 소켓을 만들기 전에 멈춘다.
    let (base, rx) = serve(200);
    let e = env_with(|s| claude(s, &base));
    assert_eq!(test_key(&e.core).unwrap_err().code, ErrorCode::AiNoKey);
    // 머리말에 실을 수 없는 글자가 든 키는 보내지 않아도 틀린 키다.
    e.store.set(SecretKey::Anthropic, "가짜 키").unwrap();
    assert_eq!(test_key(&e.core).unwrap(), json!({ "state": "invalid" }));
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    assert_eq!(dispatch(&e.core, "secret_test", json!({ "provider": "openai" })).unwrap_err().code, ErrorCode::BadArgs);
    // 보안 저장소를 쓸 수 없으면 그렇다고 한다.
    for store in [Arc::new(BrokenStore) as Arc<dyn SecretStore>, Arc::new(FlakyStore)] {
        let (_tmp, core) = core_with(store);
        assert_eq!(test_key(&core).unwrap_err().code, ErrorCode::KeyStoreUnavailable);
    }
}

/// 요약을 붙잡아 두는 제공자.
struct Busy {
    entered: Mutex<Sender<()>>,
    release: Mutex<Receiver<()>>,
}

impl AiProvider for Busy {
    fn suggest(&self, _: &SuggestReq) -> Result<SuggestResp, ErrorCode> {
        Err(ErrorCode::AiRefused)
    }
    fn summarize(&self, _: &SummaryReq) -> Result<SummaryResp, ErrorCode> {
        let _ = self.entered.lock().unwrap().send(());
        let _ = self.release.lock().unwrap().recv_timeout(Duration::from_secs(60));
        Err(ErrorCode::AiRefused)
    }
    fn check_key(&self) -> Result<KeyCheck, ErrorCode> {
        Ok(KeyCheck::Valid)
    }
}

/// 녹음 요약은 몇 분이 걸릴 수 있다. 키 확인은 그 뒤에 줄 서지 않는다.
#[test]
fn secret_test_answers_while_a_summary_runs() {
    let (entered_tx, entered) = channel();
    let (release, release_rx) = channel();
    let e = env_with(|_| Arc::new(Busy { entered: Mutex::new(entered_tx), release: Mutex::new(release_rx) }));
    let dir = e.core.config().data_dir.join("recordings").join("1-1");
    std::fs::create_dir_all(&dir).unwrap();
    let transcript = json!({ "version": 1, "lines": [{ "startMs": 0, "endMs": 5000, "text": "가짜 글" }] });
    std::fs::write(dir.join("transcript.json"), transcript.to_string()).unwrap();
    std::thread::scope(|s| {
        let job = s.spawn(|| dispatch(&e.core, "ai_summarize", json!({ "recId": "1-1" })).unwrap_err().code);
        entered.recv_timeout(Duration::from_secs(20)).expect("요약이 돌고 있다");
        assert_eq!(test_key(&e.core).unwrap(), json!({ "state": "valid" }));
        release.send(()).unwrap();
        assert_eq!(job.join().unwrap(), ErrorCode::AiRefused);
    });
}
