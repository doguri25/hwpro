//! 첫 바퀴 D1: 키 보관 명령(`secret_status`·`secret_set`·`secret_delete`).
//! 키는 어떤 응답·오류·`Debug`에도 나가지 않는다. 가짜 키 `test-key-not-real`만 쓴다.
//! `cargo test -p bitgeul-core --all-features --test secret_cmds`

use std::sync::Arc;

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
