//! 설정 파일(`<data_dir>/settings.json`). 칸은 `autoUpdate`(처음 값 켬), `lastVersion`(마지막으로 켠 판), 그리고
//! `crate::defaults`의 `defaultAsked`·`defaultBefore`다.
//!
//! - 모르는 칸은 읽을 때 무시하고 쓸 때 그대로 남긴다(뒤에 다른 설정이 같은 파일을 나눠 쓴다).
//! - 없거나 깨졌으면 기본값. 깨진 파일은 다음에 쓸 때 새 파일로 바뀐다. 읽을 수 없는 파일(권한 따위)은 덮어쓰지 않는다.
//! - 쓰기는 `fsio::write_atomic`(다 쓴 뒤 바꿔 넣기).
//!
//! 모두 제거: `wipe::DATA_ENTRIES`의 `settings.json`.

use std::path::Path;
use std::sync::Mutex;

use semver::Version;
use serde_json::{Map, Value};

use crate::fsio;
use crate::protocol::ErrorCode;

/// 설정 파일 이름(데이터 폴더 바로 아래).
pub const FILE_NAME: &str = "settings.json";
const AUTO_UPDATE: &str = "autoUpdate";
const LAST_VERSION: &str = "lastVersion";

/// 읽고 고쳐 쓰는 동안 겹치지 않게(한 프로세스 안).
static WRITE: Mutex<()> = Mutex::new(());

/// 파일의 칸들. 없거나 깨졌으면 빈 것, 읽지 못하면 오류.
fn load(data_dir: &Path) -> Result<Map<String, Value>, ErrorCode> {
    match fsio::read_plain(&data_dir.join(FILE_NAME)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
        Err(ErrorCode::NotFound) => Ok(Map::new()),
        Err(code) => Err(code),
    }
}

/// 자동 업데이트를 켰는가(처음 값 켬).
pub fn auto_update(data_dir: &Path) -> bool {
    load(data_dir).ok().and_then(|m| m.get(AUTO_UPDATE).and_then(Value::as_bool)).unwrap_or(true)
}

/// 자동 업데이트를 켜거나 끈다. 다른 칸은 그대로 둔다. 쓰지 못하면 `WRITE_FAILED`.
pub fn set_auto_update(data_dir: &Path, on: bool) -> Result<(), ErrorCode> {
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = load(data_dir).map_err(|_| ErrorCode::WriteFailed)?;
    if map.get(AUTO_UPDATE).and_then(Value::as_bool) == Some(on) {
        return Ok(());
    }
    map.insert(AUTO_UPDATE.to_owned(), Value::Bool(on));
    save(data_dir, &map)
}

/// 다른 기능의 칸 하나(`defaults`). 없거나 읽지 못하면 `None`.
pub(crate) fn field(data_dir: &Path, key: &str) -> Option<Value> {
    load(data_dir).ok().and_then(|mut m| m.remove(key))
}

/// 칸 하나를 적거나(`Some`) 지운다. 다른 칸은 그대로 둔다. 쓰지 못하면 `WRITE_FAILED`.
pub(crate) fn set_field(data_dir: &Path, key: &str, value: Option<Value>) -> Result<(), ErrorCode> {
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = load(data_dir).map_err(|_| ErrorCode::WriteFailed)?;
    if map.get(key) == value.as_ref() {
        return Ok(());
    }
    match value {
        Some(v) => map.insert(key.to_owned(), v),
        None => map.remove(key),
    };
    save(data_dir, &map)
}

/// 지금 켠 판을 적고, 지난번보다 높은 판인지 답한다. 다른 칸은 그대로 둔다. 적지 못해도 오류가 아니다.
/// 적힌 판이 없으면 `used_before`(전에 쓴 데이터 폴더인가)를 따른다. 파일이 깨졌거나 읽지 못하거나 적힌 값이
/// 버전이 아니면 가를 수 없으므로 거짓이다.
pub(super) fn record_version(data_dir: &Path, current: &Version, used_before: bool) -> bool {
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let (mut map, broken) = match fsio::read_plain(&data_dir.join(FILE_NAME)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_or_else(|_| (Map::new(), true), |m| (m, false)),
        Err(ErrorCode::NotFound) => (Map::new(), false),
        Err(_) => return false,
    };
    let higher = match map.get(LAST_VERSION) {
        None => !broken && used_before,
        Some(v) => v.as_str().and_then(|s| Version::parse(s).ok()).is_some_and(|last| last < *current),
    };
    let now = Value::String(current.to_string());
    if map.get(LAST_VERSION) != Some(&now) {
        map.insert(LAST_VERSION.to_owned(), now);
        if save(data_dir, &map).is_err() {
            eprintln!("빛글: 켠 버전을 적지 못함");
        }
    }
    higher
}

fn save(data_dir: &Path, map: &Map<String, Value>) -> Result<(), ErrorCode> {
    let mut text = serde_json::to_vec_pretty(map).map_err(|_| ErrorCode::WriteFailed)?;
    text.push(b'\n');
    fsio::ensure_private_dir(data_dir)?;
    fsio::write_atomic(&data_dir.join(FILE_NAME), &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_on_and_choice_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        assert!(auto_update(&data), "파일이 없으면 켬");
        set_auto_update(&data, false).unwrap();
        assert!(!auto_update(&data));
        assert_eq!(std::fs::read_to_string(data.join(FILE_NAME)).unwrap(), "{\n  \"autoUpdate\": false\n}\n");
        set_auto_update(&data, true).unwrap();
        assert!(auto_update(&data));
    }

    #[test]
    fn unknown_fields_survive() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);
        std::fs::write(&file, r#"{"theme":"aurora","autoUpdate":true,"later":{"a":[1,2]}}"#).unwrap();
        set_auto_update(dir.path(), false).unwrap();
        let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(v, serde_json::json!({ "theme": "aurora", "autoUpdate": false, "later": { "a": [1, 2] } }));
    }

    #[test]
    fn broken_file_means_default_and_is_replaced_on_write() {
        for broken in ["", "{\"autoUpdate\":fal", "[1]", "{\"autoUpdate\":\"아니오\"}"] {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join(FILE_NAME);
            std::fs::write(&file, broken).unwrap();
            assert!(auto_update(dir.path()), "{broken}");
            set_auto_update(dir.path(), false).unwrap();
            assert!(!auto_update(dir.path()), "{broken}");
        }
    }

    /// 읽을 수 없는 것(여기서는 같은 이름의 폴더)은 덮어쓰지 않는다.
    #[test]
    fn unreadable_file_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(FILE_NAME)).unwrap();
        assert!(auto_update(dir.path()));
        assert_eq!(set_auto_update(dir.path(), false), Err(ErrorCode::WriteFailed));
        assert!(dir.path().join(FILE_NAME).is_dir());
    }
}
