//! 화면부와 주고받는 규약 타입. 계획서 "명령 규약" 절의 Rust 타입을 그대로 옮긴다.
//! 지금은 엔진이 쓰는 타입만 있다(T1). 나머지(`DocSummary`, `CmdError::new` 등)는 T8이 더한다.
//! 이름이나 직렬화 모양을 바꾸려면 계획서와 `ui/src/lib/protocol.ts`를 함께 바꾼다.

use serde::{Deserialize, Serialize};

/// 문서 형식. 열기 전이나 실패했을 때는 화면부에 `null`로 간다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocFormat {
    Hwp,
    Hwpx,
    Hwp3,
    Hml,
}

/// 쪽 하나의 크기와 번호. 크기는 px@96dpi.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageBox {
    /// 문서 처음부터 센 쪽 순번(0부터).
    pub index: u32,
    pub width: f32,
    pub height: f32,
    /// 문서가 매기는 쪽 번호("새 번호로 시작"을 반영). 순번+1과 다를 수 있다.
    pub page_number: u32,
}

/// 오류 종류. 화면부에는 `"NOT_FOUND"`처럼 간다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    // 열기
    NotFound,
    ReadFailed,
    TooLarge,
    EmptyFile,
    UnsupportedFormat,
    Encrypted,
    DrmProtected,
    Distribution,
    Corrupt,
    // 실행 중
    EnginePanic,
    RenderFailed,
    PageOutOfRange,
    UnknownDoc,
    NotReady,
    EngineGone,
    // 규약
    BadArgs,
    UnknownCommand,
    Forbidden,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_shapes() {
        assert_eq!(serde_json::to_value(DocFormat::Hwpx).unwrap(), "hwpx");
        assert_eq!(serde_json::to_value(DocFormat::Hwp3).unwrap(), "hwp3");
        assert_eq!(serde_json::to_value(ErrorCode::NotFound).unwrap(), "NOT_FOUND");
        assert_eq!(serde_json::to_value(ErrorCode::DrmProtected).unwrap(), "DRM_PROTECTED");
        assert_eq!(serde_json::to_value(ErrorCode::PageOutOfRange).unwrap(), "PAGE_OUT_OF_RANGE");
        let b = PageBox { index: 2, width: 793.7, height: 1122.5, page_number: 3 };
        let v = serde_json::to_value(b).unwrap();
        assert_eq!(v["index"], 2);
        assert_eq!(v["pageNumber"], 3);
        assert!(v.get("page_number").is_none());
    }
}
