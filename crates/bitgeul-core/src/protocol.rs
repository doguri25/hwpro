//! 화면부와 주고받는 규약 타입. 계획서 "명령 규약" 절의 Rust 타입을 그대로 옮긴다.
//! T1이 엔진 타입을, T5가 문서 관리자가 쓰는 타입(`DocSummary`, `DocStatus`, `CmdError::new`)을 넣었다.
//! T8이 명령 인자 타입(`DocArgs`, `PageArgs`, `OpenPathArgs`)과 결과 타입(`PagesInfo`, `PageSvg`)을 더했다.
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

impl ErrorCode {
    /// 모든 오류 코드, 선언 순서. 계약 파일(`tests/contract/error_codes.json`)이 이 순서를 쓴다.
    pub const ALL: [ErrorCode; 18] = [
        ErrorCode::NotFound,
        ErrorCode::ReadFailed,
        ErrorCode::TooLarge,
        ErrorCode::EmptyFile,
        ErrorCode::UnsupportedFormat,
        ErrorCode::Encrypted,
        ErrorCode::DrmProtected,
        ErrorCode::Distribution,
        ErrorCode::Corrupt,
        ErrorCode::EnginePanic,
        ErrorCode::RenderFailed,
        ErrorCode::PageOutOfRange,
        ErrorCode::UnknownDoc,
        ErrorCode::NotReady,
        ErrorCode::EngineGone,
        ErrorCode::BadArgs,
        ErrorCode::UnknownCommand,
        ErrorCode::Forbidden,
    ];

    /// 선언 순번. 코드를 더하면 이 `match`가 컴파일되지 않아 `ALL`을 함께 고치게 된다.
    const fn ordinal(self) -> usize {
        match self {
            ErrorCode::NotFound => 0,
            ErrorCode::ReadFailed => 1,
            ErrorCode::TooLarge => 2,
            ErrorCode::EmptyFile => 3,
            ErrorCode::UnsupportedFormat => 4,
            ErrorCode::Encrypted => 5,
            ErrorCode::DrmProtected => 6,
            ErrorCode::Distribution => 7,
            ErrorCode::Corrupt => 8,
            ErrorCode::EnginePanic => 9,
            ErrorCode::RenderFailed => 10,
            ErrorCode::PageOutOfRange => 11,
            ErrorCode::UnknownDoc => 12,
            ErrorCode::NotReady => 13,
            ErrorCode::EngineGone => 14,
            ErrorCode::BadArgs => 15,
            ErrorCode::UnknownCommand => 16,
            ErrorCode::Forbidden => 17,
        }
    }
}

// `ALL`이 선언 순서 그대로이고 빠짐·겹침이 없는지 컴파일 때 본다.
const _: () = {
    let mut i = 0;
    while i < ErrorCode::ALL.len() {
        assert!(ErrorCode::ALL[i].ordinal() == i);
        i += 1;
    }
};

/// 문서 번호. "d1", "d2", … 실행마다 1부터, 닫은 번호는 다시 쓰지 않는다.
pub type DocId = String;

/// 문서 하나의 요약. 경로는 담지 않는다(화면부로 보내지 않는다).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocSummary {
    pub doc_id: DocId,
    /// 파일 이름만.
    pub name: String,
    /// 열기 전·실패 시 `None`.
    pub format: Option<DocFormat>,
    pub status: DocStatus,
    /// 이미 열린 같은 파일이라 새로 만들지 않았으면 true.
    pub existing: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum DocStatus {
    #[serde(rename_all = "camelCase")]
    Opening { elapsed_ms: u64, stage: OpenStage },
    #[serde(rename_all = "camelCase")]
    Ready { page_count: u32 },
    Failed { error: CmdError },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpenStage {
    /// 열기 자리(동시 열기 제한)를 기다린다.
    Queued,
    /// 파일을 읽는다.
    Reading,
    /// rhwp가 읽고 조판한다(취소 수단이 없다).
    Layout,
}

/// 화면부로 가는 오류. `message`는 아래 표의 사용자 문구뿐이다(rhwp 원문은 넣지 않는다).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CmdError {
    pub code: ErrorCode,
    pub message: String,
}

impl CmdError {
    /// 계획서 "오류 문구" 표에서 문구를 고른다.
    pub fn new(code: ErrorCode) -> Self {
        let message = match code {
            ErrorCode::NotFound => "파일을 찾을 수 없습니다. 옮겨졌거나 지워졌을 수 있습니다.",
            ErrorCode::ReadFailed => "파일을 읽을 수 없습니다. 읽기 권한을 확인해 주세요.",
            ErrorCode::TooLarge => "파일이 너무 커서 열 수 없습니다(256MB 초과).",
            ErrorCode::EmptyFile => "빈 파일입니다. 내용이 없어 열 수 없습니다.",
            ErrorCode::UnsupportedFormat => {
                "빛글이 아직 열 수 없는 형식입니다. 지금은 hwp와 hwpx 문서를 엽니다."
            }
            ErrorCode::Encrypted => {
                "암호가 걸린 문서입니다. 암호를 넣어 여는 기능은 다음 판에 들어갑니다."
            }
            ErrorCode::DrmProtected => {
                "보안 프로그램(DRM)으로 잠긴 문서라 열 수 없습니다. 보낸 곳에 잠금을 푼 파일을 부탁해 주세요."
            }
            ErrorCode::Distribution => {
                "배포용으로 저장된 문서라 열 수 없습니다. 보낸 곳에 일반 문서로 다시 부탁해 주세요."
            }
            ErrorCode::Corrupt => "문서가 손상되어 열 수 없습니다.",
            ErrorCode::EnginePanic => {
                "이 문서를 처리하다 문제가 생겼습니다. 다른 문서는 영향이 없습니다."
            }
            ErrorCode::RenderFailed => "이 쪽을 그리지 못했습니다.",
            ErrorCode::PageOutOfRange => "없는 쪽입니다.",
            ErrorCode::UnknownDoc => "이미 닫힌 문서입니다.",
            ErrorCode::NotReady => "문서를 아직 여는 중입니다.",
            ErrorCode::EngineGone => {
                "문서 처리기가 멈췄습니다. 문서를 닫았다가 다시 열어 주세요."
            }
            ErrorCode::BadArgs | ErrorCode::UnknownCommand | ErrorCode::Forbidden => {
                let name = serde_json::to_value(code)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default();
                return CmdError { code, message: format!("내부 오류입니다(코드: {name}).") };
            }
        };
        CmdError { code, message: message.to_string() }
    }
}

/// `doc_pages`의 결과. 쪽 상자는 문서를 연 뒤 한 번 받아 두는 사본이다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagesInfo {
    pub doc_id: DocId,
    pub page_count: u32,
    pub pages: Vec<PageBox>,
}

/// `page_svg`의 결과. `rev`는 문서가 바뀔 때마다 오르는 값이다(M1은 편집이 없어 늘 0).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSvg {
    pub doc_id: DocId,
    pub page: u32,
    pub rev: u64,
    pub svg: String,
}

/// `doc_status`·`doc_pages`·`doc_close`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocArgs {
    pub doc_id: DocId,
}

/// `page_svg`의 인자. `page`는 0부터.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageArgs {
    pub doc_id: DocId,
    pub page: u32,
}

/// `doc_open_path`의 인자. 개발 서버의 `BITGEUL_FIXTURE_DIR` 기준 상대 경로.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPathArgs {
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_summary_shape() {
        let s = DocSummary {
            doc_id: "d1".into(),
            name: "가.hwpx".into(),
            format: None,
            status: DocStatus::Opening { elapsed_ms: 12, stage: OpenStage::Layout },
            existing: false,
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["docId"], "d1");
        assert_eq!(v["format"], serde_json::Value::Null);
        assert_eq!(v["status"]["state"], "opening");
        assert_eq!(v["status"]["elapsedMs"], 12);
        assert_eq!(v["status"]["stage"], "layout");
        let r = serde_json::to_value(DocStatus::Ready { page_count: 4 }).unwrap();
        assert_eq!(r, serde_json::json!({"state": "ready", "pageCount": 4}));
        let f = serde_json::to_value(DocStatus::Failed { error: CmdError::new(ErrorCode::Encrypted) })
            .unwrap();
        assert_eq!(f["state"], "failed");
        assert_eq!(f["error"]["code"], "ENCRYPTED");
        let back: DocSummary = serde_json::from_value(v).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn cmd_error_messages() {
        assert_eq!(CmdError::new(ErrorCode::Corrupt).message, "문서가 손상되어 열 수 없습니다.");
        assert_eq!(CmdError::new(ErrorCode::BadArgs).message, "내부 오류입니다(코드: BAD_ARGS).");
        assert_eq!(
            CmdError::new(ErrorCode::UnknownCommand).message,
            "내부 오류입니다(코드: UNKNOWN_COMMAND)."
        );
    }

    #[test]
    fn args_shapes() {
        let a: DocArgs = serde_json::from_str(r#"{"docId":"d3"}"#).unwrap();
        assert_eq!(a.doc_id, "d3");
        let p: PageArgs = serde_json::from_str(r#"{"docId":"d3","page":2}"#).unwrap();
        assert_eq!((p.doc_id.as_str(), p.page), ("d3", 2));
        assert!(serde_json::from_str::<PageArgs>(r#"{"docId":"d3","page":-1}"#).is_err());
        assert!(serde_json::from_str::<DocArgs>(r#"{"doc_id":"d3"}"#).is_err());
        let o: OpenPathArgs = serde_json::from_str(r#"{"path":"a/b.hwp"}"#).unwrap();
        assert_eq!(o.path, "a/b.hwp");
    }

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
