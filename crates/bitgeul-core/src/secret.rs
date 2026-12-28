//! 비밀 값(API 키) 보관 자리. 첫 바퀴 P0이 틀만 판다.
//!
//! - 값은 운영체제 보안 저장소에만 둔다(앱: D1의 `OsStore`). 핵심부 기본과 시험·개발 서버는 `MemoryStore`.
//! - 값은 어떤 `Debug`·오류·로그·명령 응답에도 나가지 않는다. 값을 담는 `Secret`은 `Debug`에서 가리고,
//!   버릴 때 바이트를 0으로 덮는다(새 의존 없이 — `zeroize`를 쓰지 않는다).
//! - 오류는 `ErrorCode`뿐이다(저장소 원문 오류를 싣지 않는다).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::protocol::ErrorCode;

/// 어떤 비밀 값인가. 저장소 안 이름(계정)은 `account()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretKey {
    /// Claude API 키.
    Anthropic,
}

impl SecretKey {
    /// 저장소에 쓰는 계정 이름(D1: 서비스 `kr.bitgeul.editor`, 계정 `anthropic`).
    pub fn account(self) -> &'static str {
        match self {
            SecretKey::Anthropic => "anthropic",
        }
    }
}

/// 비밀 값 하나. 값은 `expose()`로만 읽고, `Debug`는 가린 점만 보이며, 버릴 때 덮어쓴다.
/// `Clone`을 주지 않는다(사본이 여기저기 남지 않게).
pub struct Secret(String);

impl Secret {
    pub fn new(value: String) -> Self {
        Secret(value)
    }

    /// 값을 빌려준다. 받은 쪽은 값을 로그·오류·응답에 넣지 않는다.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(••••••••)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// 문자열의 바이트를 0으로 덮고 비운다. `into_bytes`는 같은 할당을 그대로 넘기므로 원래 자리를 덮는다.
/// `black_box`로 "곧 버릴 값에 쓰기"를 컴파일러가 지우지 못하게 한다.
pub fn wipe(s: &mut String) {
    let mut bytes = std::mem::take(s).into_bytes();
    for b in bytes.iter_mut() {
        *b = 0;
    }
    std::hint::black_box(&mut bytes);
}

/// 비밀 값 저장소. 앱은 OS 보안 저장소(D1), 시험·개발 서버는 `MemoryStore`.
pub trait SecretStore: Send + Sync {
    /// 값이 없으면 `Ok(None)`. 저장소를 쓸 수 없으면 `KEY_STORE_UNAVAILABLE`.
    fn get(&self, k: SecretKey) -> Result<Option<Secret>, ErrorCode>;
    /// 있던 값은 바꾼다.
    fn set(&self, k: SecretKey, v: &str) -> Result<(), ErrorCode>;
    /// 없는 값을 지워도 `Ok`.
    fn delete(&self, k: SecretKey) -> Result<(), ErrorCode>;
    /// 저장소를 쓸 수 있는가(화면의 "저장할 수 없음" 표시용).
    fn available(&self) -> bool;
    /// 운영체제가 사람에게 묻지(암호 창을 띄우지) 못하게 해 두고 `f`를 부른다. 물어야 하는 일은 그동안 오류가 된다.
    /// 그렇게 할 수 없으면 `f`를 부르지 않고 거짓. 묻는 일이 없는 저장소는 그냥 부른다.
    fn quietly(&self, f: &mut dyn FnMut()) -> bool {
        f();
        true
    }
}

/// "키가 있는가"를 한 번 읽은 답(실패 포함). 읽을 때마다 운영체제가 암호를 물을 수 있어, 화면이 보이는 데에는 이 답을 쓴다.
/// 값은 담지 않는다. 키를 저장하거나 지운 쪽이 [`KeyPresence::forget`]을, 사람이 "다시 확인"을 누르면 [`KeyPresence::retry`]를,
/// 다른 일로 키를 읽은 쪽이 [`KeyPresence::learn`]을 부른다.
#[derive(Default)]
pub struct KeyPresence(Mutex<HashMap<SecretKey, Result<bool, ErrorCode>>>);

impl KeyPresence {
    /// 처음이면 저장소를 읽는다. 함께 온 물음은 앞의 읽기가 끝나기를 기다려 같은 답을 받는다.
    pub fn saved(&self, store: &dyn SecretStore, k: SecretKey) -> Result<bool, ErrorCode> {
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *seen.entry(k).or_insert_with(|| store.get(k).map(|v| v.is_some()))
    }

    /// 운영체제가 사람에게 묻지 않고 알 수 있는 만큼만 답한다. 모르면 `None`이고, 그 답은 적지 않는다(사람이 시킨 일이 다시 읽게).
    /// 글을 치는 동안 저절로 하는 일이 암호 창을 띄우지 않게 한다.
    pub fn peek(&self, store: &dyn SecretStore, k: SecretKey) -> Option<bool> {
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = seen.get(&k) {
            return known.ok();
        }
        let mut read = None;
        store.quietly(&mut || read = store.get(k).ok().map(|v| v.is_some()));
        if let Some(saved) = read {
            seen.insert(k, Ok(saved));
        }
        read
    }

    /// 읽지 못한 답만 버린다(읽은 답은 그대로라 암호를 다시 묻지 않는다).
    pub fn retry(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, seen| seen.is_ok());
    }

    /// 방금 읽어 안 것.
    pub fn learn(&self, k: SecretKey, saved: bool) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(k, Ok(saved));
    }

    /// 다음 물음에서 다시 읽는다.
    pub fn forget(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// 메모리에만 두는 저장소(앱을 끄면 사라진다). 핵심부 기본값, 시험, 개발 서버.
#[derive(Default)]
pub struct MemoryStore {
    map: Mutex<HashMap<SecretKey, Secret>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<SecretKey, Secret>> {
        // 독이 든 잠금이어도 지도 자체는 멀쩡하다(값을 넣고 빼는 동안 패닉할 일이 없다).
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// 값은 가리고 어떤 키가 있는지만 보인다.
impl std::fmt::Debug for MemoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut keys: Vec<&'static str> = self.map().keys().map(|k| k.account()).collect();
        keys.sort_unstable();
        f.debug_struct("MemoryStore").field("saved", &keys).finish()
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, k: SecretKey) -> Result<Option<Secret>, ErrorCode> {
        Ok(self.map().get(&k).map(|s| Secret::new(s.expose().to_owned())))
    }

    fn set(&self, k: SecretKey, v: &str) -> Result<(), ErrorCode> {
        // 바뀌어 나가는 옛 값은 `Secret`의 `Drop`이 덮는다.
        self.map().insert(k, Secret::new(v.to_owned()));
        Ok(())
    }

    fn delete(&self, k: SecretKey) -> Result<(), ErrorCode> {
        self.map().remove(&k);
        Ok(())
    }

    fn available(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE: &str = "test-key-not-real";

    #[test]
    fn memory_store_roundtrip_and_delete() {
        let s = MemoryStore::new();
        assert!(s.available());
        assert!(s.get(SecretKey::Anthropic).unwrap().is_none());
        s.set(SecretKey::Anthropic, FAKE).unwrap();
        assert_eq!(s.get(SecretKey::Anthropic).unwrap().unwrap().expose(), FAKE);
        s.set(SecretKey::Anthropic, "test-key-not-real-2").unwrap();
        assert_eq!(s.get(SecretKey::Anthropic).unwrap().unwrap().expose(), "test-key-not-real-2");
        s.delete(SecretKey::Anthropic).unwrap();
        assert!(s.get(SecretKey::Anthropic).unwrap().is_none());
        // 없는 값을 지워도 괜찮다.
        s.delete(SecretKey::Anthropic).unwrap();
    }

    #[test]
    fn memory_store_debug_hides_value() {
        let s = MemoryStore::new();
        s.set(SecretKey::Anthropic, FAKE).unwrap();
        let shown = format!("{s:?} {s:#?}");
        assert!(!shown.contains(FAKE), "{shown}");
        assert!(shown.contains("anthropic"), "어떤 키가 있는지는 보인다: {shown}");
        let got = s.get(SecretKey::Anthropic).unwrap();
        let shown = format!("{got:?} {:?}", got.as_ref().unwrap());
        assert!(!shown.contains(FAKE), "{shown}");
        // 저장소를 품은 설정의 Debug에도 나가지 않는다.
        let mut cfg = crate::config::CoreConfig::new(std::path::PathBuf::from("/data"));
        cfg.secret = std::sync::Arc::new(s);
        let shown = format!("{cfg:?}");
        assert!(!shown.contains(FAKE), "{shown}");
    }

    #[test]
    fn wipe_zeroes_and_empties() {
        let mut v = String::from(FAKE);
        wipe(&mut v);
        assert!(v.is_empty());
    }
}
