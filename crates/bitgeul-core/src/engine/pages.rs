//! `get_page_info_native`의 JSON에서 쪽 크기와 번호만 꺼낸다.

use serde::Deserialize;

use super::error::EngineError;
use crate::protocol::{ErrorCode, PageBox};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPageInfo {
    page_index: u32,
    page_number: u32,
    width: f32,
    height: f32,
    footer_area: Option<RawArea>,
}

#[derive(Deserialize)]
struct RawArea {
    y: f32,
}

/// rhwp 쪽 정보 JSON(`pageIndex, pageNumber, width, height, …`) → `PageBox`.
/// 모양이 틀리거나 크기가 양수가 아니면 `Corrupt`(열기 중에 부르므로).
pub fn parse_page_info(json: &str) -> Result<PageBox, EngineError> {
    let raw: RawPageInfo = serde_json::from_str(json)
        .map_err(|e| EngineError::new(ErrorCode::Corrupt, format!("쪽 정보 JSON: {e}")))?;
    if !(raw.width.is_finite() && raw.height.is_finite() && raw.width > 0.0 && raw.height > 0.0) {
        return Err(EngineError::new(
            ErrorCode::Corrupt,
            format!("쪽 크기가 이상함: {}×{}", raw.width, raw.height),
        ));
    }
    Ok(PageBox {
        index: raw.page_index,
        width: raw.width,
        height: raw.height,
        page_number: raw.page_number,
        footer_top: raw.footer_area.map_or(raw.height, |a| a.y.clamp(0.0, raw.height)),
    })
}

/// 쪽 정보 JSON에서 그 쪽이 든 구역.
pub(crate) fn section_of(json: &str) -> Result<u32, EngineError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw {
        section_index: u32,
    }
    serde_json::from_str::<Raw>(json)
        .map(|r| r.section_index)
        .map_err(|e| EngineError::new(ErrorCode::RenderFailed, format!("쪽 정보 JSON: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rhwp_shape() {
        let json = r#"{"pageIndex":2,"pageNumber":3,"width":793.7,"height":1122.5,"sectionIndex":0,
            "printSize":{"width":794,"height":1123},"marginLeft":113.4,"footerArea":{"x":1.0,"y":1009.1,"width":2.0,"height":56.7},"columns":[{"x":1.0,"width":2.0}]}"#;
        let b = parse_page_info(json).unwrap();
        assert_eq!(b, PageBox { index: 2, width: 793.7, height: 1122.5, page_number: 3, footer_top: 1009.1 });
        assert_eq!(section_of(json).unwrap(), 0);
        // 꼬리말 상자를 모르면 아래 여백이 없는 것으로 본다.
        let bare = r#"{"pageIndex":0,"pageNumber":1,"width":10.0,"height":20.0}"#;
        assert_eq!(parse_page_info(bare).unwrap().footer_top, 20.0);
    }

    #[test]
    fn rejects_bad_json() {
        assert_eq!(parse_page_info("{").unwrap_err().code, ErrorCode::Corrupt);
        assert_eq!(parse_page_info(r#"{"pageIndex":0}"#).unwrap_err().code, ErrorCode::Corrupt);
        let zero = r#"{"pageIndex":0,"pageNumber":1,"width":0.0,"height":10.0}"#;
        assert_eq!(parse_page_info(zero).unwrap_err().code, ErrorCode::Corrupt);
    }
}
