//! PDF 내보내기 명령의 인자·응답(첫 바퀴 B1). 화면 쪽 짝은 `ui/src/lib/export/types.ts`(B4).

use serde::{Deserialize, Serialize};

use crate::engine::pdf::PdfWritten;
use crate::protocol::DocId;

/// `pdf_export`의 인자. `range`는 쪽 범위 글(`"1-3,5,8-"`, 1부터). 없거나 비면 모든 쪽.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfExportArgs {
    pub doc_id: DocId,
    #[serde(default)]
    pub range: Option<String>,
}

/// `pdf_export`의 응답. 경로는 넣지 않는다(이름만).
/// - 썼다: `{ "name": "보고서.pdf", "pages": 4, "textAsPaths": [], "needsPlace": false }`
/// - 둘 곳이 없다(이름 없는 새 문서 등, 파일을 만들지 않았다): `{ "name": null, "pages": 0, "textAsPaths": [], "needsPlace": true }`
///
/// `textAsPaths`는 글자가 윤곽선으로 들어가 선택·검색이 안 되는 쪽(1부터인 문서 쪽 번호).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfExported {
    pub name: Option<String>,
    pub pages: u32,
    pub text_as_paths: Vec<u32>,
    pub needs_place: bool,
}

impl PdfExported {
    /// 둘 곳이 없어 아무것도 쓰지 않았다.
    pub fn needs_place() -> Self {
        PdfExported { name: None, pages: 0, text_as_paths: Vec::new(), needs_place: true }
    }
}

impl From<PdfWritten> for PdfExported {
    fn from(w: PdfWritten) -> Self {
        PdfExported { name: Some(w.name), pages: w.pages, text_as_paths: w.text_as_paths, needs_place: false }
    }
}
