//! 화면이 부르는 명령의 단일 정의. Tauri 앱과 개발 서버가 둘 다 `dispatch`를 쓴다.
//! 새 명령은 `dispatch`의 match에만 추가하면 두 곳에 함께 생긴다.

use serde_json::Value;

/// 이름과 JSON 인자로 명령을 실행하고 JSON 결과를 돌려준다.
pub fn dispatch(name: &str, _args: Value) -> Result<Value, String> {
    match name {
        "app_info" => to_json(crate::app_info()),
        other => Err(format!("알 수 없는 명령: {other}")),
    }
}

fn to_json<T: serde::Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_app_info() {
        let v = dispatch("app_info", Value::Null).unwrap();
        assert_eq!(v["name"], "빛글");
    }

    #[test]
    fn dispatch_unknown() {
        assert!(dispatch("nope", Value::Null).is_err());
    }
}
