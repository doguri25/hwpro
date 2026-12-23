//! API 키를 운영체제 보안 저장소에 두는 `SecretStore`(첫 바퀴 D1).
//!
//! - 맥: 키체인, 리눅스: Secret Service(GNOME 키링 등, `zbus`로 D-Bus에 붙는다 — 시스템 꾸러미 없음).
//!   어느 쪽인지는 `keyring` 크레이트(기능 `v1`)가 운영체제에 따라 고른다.
//! - 서비스 `kr.bitgeul.editor`, 계정은 `SecretKey::account()`(`anthropic`).
//! - 저장소에 닿지 못하면(리눅스에 Secret Service가 없음, 잠김 등) `KEY_STORE_UNAVAILABLE`. 패닉하지 않는다.
//! - 운영체제가 준 자세한 오류는 표준 오류에만 찍는다. 키가 들 수 있는 오류(`BadEncoding`·`BadDataFormat`)는
//!   갈래 이름만 찍는다. 화면으로는 오류 코드만 간다.
//! - 맥의 열쇠고리는 다른 판이 넣은 것을 읽을 때 로그인 암호를 묻는다. 업데이트 때 새 판에 키를 넘기는 동안에는 묻지 못하게 한다
//!   ([`SecretStore::quietly`], 까닭은 핵심부의 `update::handover`).
//! - 저장소 연결은 처음 쓸 때 한 번 한다(`keyring`의 `Entry::store_status`). 앱 시작을 늦추지 않는다.

use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::secret::{Secret, SecretKey, SecretStore};
use keyring::{Entry, Error};

/// 보안 저장소의 서비스 이름.
pub const SERVICE: &str = "kr.bitgeul.editor";

/// 운영체제 보안 저장소.
#[derive(Debug, Default)]
pub struct OsStore;

impl OsStore {
    pub fn new() -> Self {
        OsStore
    }

    fn entry(&self, k: SecretKey) -> Result<Entry, ErrorCode> {
        Entry::new(SERVICE, k.account()).map_err(|e| unavailable("열기", &e))
    }
}

/// 오류를 표준 오류에 (키 없이) 찍고 `KEY_STORE_UNAVAILABLE`을 준다.
fn unavailable(what: &str, e: &Error) -> ErrorCode {
    eprintln!("빛글: 보안 저장소 {what} 실패: {}", describe(e));
    ErrorCode::KeyStoreUnavailable
}

/// 키가 들 수 있는 갈래는 이름만, 나머지는 운영체제 글까지.
fn describe(e: &Error) -> String {
    match e {
        Error::BadEncoding(_) => "BadEncoding".to_string(),
        Error::BadDataFormat(..) => "BadDataFormat".to_string(),
        Error::PlatformFailure(p) => format!("PlatformFailure: {p}"),
        Error::NoStorageAccess(p) => format!("NoStorageAccess: {p}"),
        Error::NoDefaultStore => "NoDefaultStore".to_string(),
        Error::NoEntry => "NoEntry".to_string(),
        Error::TooLong(attr, n) => format!("TooLong({attr}, {n})"),
        Error::Invalid(attr, why) => format!("Invalid({attr}: {why})"),
        _ => "기타".to_string(),
    }
}

impl SecretStore for OsStore {
    fn get(&self, k: SecretKey) -> Result<Option<Secret>, ErrorCode> {
        match self.entry(k)?.get_password() {
            Ok(v) => Ok(Some(Secret::new(v))),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(unavailable("읽기", &e)),
        }
    }

    fn set(&self, k: SecretKey, v: &str) -> Result<(), ErrorCode> {
        self.entry(k)?.set_password(v).map_err(|e| unavailable("쓰기", &e))
    }

    fn delete(&self, k: SecretKey) -> Result<(), ErrorCode> {
        match self.entry(k)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(unavailable("지우기", &e)),
        }
    }

    fn available(&self) -> bool {
        match Entry::store_status() {
            Ok(()) => true,
            Err(e) => {
                // 처음 한 번 연결을 시도한 결과를 keyring이 들고 있다. 찍는 것은 매번이지만 화면이 상태를 물을 때뿐이다.
                eprintln!("빛글: 보안 저장소를 쓸 수 없음: {}", describe(e));
                false
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn quietly(&self, f: &mut dyn FnMut()) -> bool {
        /// 끝나거나 패닉해도 다시 물을 수 있게 되돌린다.
        struct AskAgain;
        impl Drop for AskAgain {
            fn drop(&mut self) {
                allow_prompts(true);
            }
        }
        if !allow_prompts(false) {
            return false;
        }
        let _again = AskAgain;
        f();
        true
    }
}

/// 열쇠고리가 이 프로세스에서 창을 띄워 물어도 되는가를 정한다(처음에는 된다). 정했으면 참.
#[cfg(target_os = "macos")]
fn allow_prompts(on: bool) -> bool {
    #[link(name = "Security", kind = "framework")]
    extern "C" {
        /// `OSStatus SecKeychainSetUserInteractionAllowed(Boolean state)`.
        fn SecKeychainSetUserInteractionAllowed(state: u8) -> i32;
    }
    // SAFETY: 값 하나만 넘기는 부름이다. 0이면 성공.
    unsafe { SecKeychainSetUserInteractionAllowed(u8::from(on)) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 실제 저장소는 건드리지 않는다. 가려야 할 갈래가 키를 내보내지 않는지만 본다.
    #[test]
    fn describe_hides_secret_bytes() {
        let fake = b"test-key-not-real".to_vec();
        assert_eq!(describe(&Error::BadEncoding(fake)), "BadEncoding");
        assert_eq!(describe(&Error::NoDefaultStore), "NoDefaultStore");
    }

    /// 세션 버스가 없으면(답하지 않아 버린 경우 포함) 키 저장·읽기는 멈추지 않고 오류로 답한다.
    /// 저장소 연결은 처음 한 번이라 이 시험만 `OsStore`를 쓴다. 실제 저장소에는 닿지 않는다.
    #[cfg(target_os = "linux")]
    #[test]
    fn no_session_bus_answers_with_error() {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "unix:path=/dev/null/bitgeul-no-bus");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let s = OsStore::new();
            let k = SecretKey::Anthropic;
            let got = s.get(k).map(|v| v.is_some());
            let _ = tx.send((s.available(), got, s.set(k, "test-key-not-real")));
        });
        let (available, got, set) = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("멈춤");
        assert!(!available);
        assert_eq!(got, Err(ErrorCode::KeyStoreUnavailable));
        assert_eq!(set, Err(ErrorCode::KeyStoreUnavailable));
    }
}
