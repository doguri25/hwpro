//! `get_page_info_native`의 JSON에서 쪽 크기와 번호만 꺼낸다.

use serde::Deserialize;

use super::error::EngineError;
use crate::protocol::{BodyBox, ErrorCode, MarginKind, PageBox};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPageInfo {
    page_index: u32,
    page_number: u32,
    #[serde(default)]
    section_index: usize,
    width: f32,
    height: f32,
    header_area: Option<RawArea>,
    footer_area: Option<RawArea>,
}

#[derive(Deserialize)]
struct RawArea {
    y: f32,
    height: f32,
}

/// rhwp 쪽 정보 JSON(`pageIndex, pageNumber, width, height, …`) → `PageBox`.
/// 모양이 틀리거나 크기가 양수가 아니면 `Corrupt`(열기 중에 부르므로).
pub fn parse_page_info(json: &str) -> Result<PageBox, EngineError> {
    parse_page(json).map(|(page, _)| page)
}

/// `parse_page_info`와 그 쪽이 든 구역.
pub(super) fn parse_page(json: &str) -> Result<(PageBox, usize), EngineError> {
    let raw: RawPageInfo = serde_json::from_str(json)
        .map_err(|e| EngineError::new(ErrorCode::Corrupt, format!("쪽 정보 JSON: {e}")))?;
    if !(raw.width.is_finite() && raw.height.is_finite() && raw.width > 0.0 && raw.height > 0.0) {
        return Err(EngineError::new(
            ErrorCode::Corrupt,
            format!("쪽 크기가 이상함: {}×{}", raw.width, raw.height),
        ));
    }
    let page = PageBox {
        index: raw.page_index,
        width: raw.width,
        height: raw.height,
        page_number: raw.page_number,
        footer_top: raw.footer_area.map_or(raw.height, |a| a.y.clamp(0.0, raw.height)),
        header_bottom: raw.header_area.map_or(0.0, |a| (a.y + a.height).clamp(0.0, raw.height)),
    };
    Ok((page, raw.section_index))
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

/// 쪽 정보 JSON에서 본문이 놓인 자리와 좌우 여백이 뒤바뀌었는지(맞쪽 제본의 짝수 쪽). 값은 조판이 준 것 그대로다: 본문의
/// 위는 머리말 상자의 아래 끝, 본문의 아래는 꼬리말 상자의 위다(rhwp `PageAreas`).
pub(crate) fn body_of(json: &str) -> Result<(BodyBox, bool), EngineError> {
    #[derive(Deserialize)]
    struct Area {
        y: f32,
        height: f32,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw {
        body_left: f32,
        body_right: f32,
        header_area: Area,
        footer_area: RawArea,
        binding_mirrored: bool,
    }
    let r: Raw = serde_json::from_str(json)
        .map_err(|e| EngineError::new(ErrorCode::RenderFailed, format!("쪽 정보 JSON: {e}")))?;
    let y = r.header_area.y + r.header_area.height;
    let body = BodyBox { x: r.body_left, y, width: r.body_right - r.body_left, height: r.footer_area.y - y };
    Ok((body, r.binding_mirrored))
}

/// 쪽 정보 JSON에서 머리말(꼬리말) 상자. 꼬리말 상자는 본문 아래부터 아래 여백 끝까지다.
pub(crate) fn margin_of(json: &str, which: MarginKind) -> Result<BodyBox, EngineError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw {
        header_area: BodyBox,
        footer_area: BodyBox,
    }
    serde_json::from_str::<Raw>(json)
        .map(|r| match which {
            MarginKind::Header => r.header_area,
            MarginKind::Footer => r.footer_area,
        })
        .map_err(|e| EngineError::new(ErrorCode::RenderFailed, format!("쪽 정보 JSON: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rhwp_shape() {
        let json = r#"{"pageIndex":2,"pageNumber":3,"width":793.7,"height":1122.5,"sectionIndex":0,
            "printSize":{"width":794,"height":1123},"marginLeft":113.4,"headerArea":{"x":1.0,"y":56.7,"width":2.0,"height":56.7},"footerArea":{"x":1.0,"y":1009.1,"width":2.0,"height":56.7},"columns":[{"x":1.0,"width":2.0}]}"#;
        let b = parse_page_info(json).unwrap();
        assert_eq!(b, PageBox { index: 2, width: 793.7, height: 1122.5, page_number: 3, footer_top: 1009.1, header_bottom: 113.4 });
        assert_eq!(section_of(json).unwrap(), 0);
        // 꼬리말·머리말 상자를 모르면 그 여백이 없는 것으로 본다.
        let bare = r#"{"pageIndex":0,"pageNumber":1,"width":10.0,"height":20.0}"#;
        let b = parse_page_info(bare).unwrap();
        assert_eq!((b.header_bottom, b.footer_top), (0.0, 20.0));
    }

    #[test]
    fn reads_the_body_box() {
        let json = r#"{"headerArea":{"x":1.0,"y":75.5,"width":2.0,"height":56.5},"footerArea":{"x":1.0,"y":1009.0,"width":2.0,"height":56.7},
            "bodyLeft":113.5,"bodyRight":680.5,"bindingMirrored":true}"#;
        assert_eq!(body_of(json).unwrap(), (BodyBox { x: 113.5, y: 132.0, width: 567.0, height: 877.0 }, true));
        assert_eq!(body_of(r#"{"bodyLeft":1.0}"#).unwrap_err().code, ErrorCode::RenderFailed);
    }

    #[test]
    fn reads_the_margin_boxes() {
        let json = r#"{"headerArea":{"x":1.0,"y":75.5,"width":2.0,"height":56.5},"footerArea":{"x":1.5,"y":1009.0,"width":3.0,"height":56.7}}"#;
        let b = |x, y, width, height| BodyBox { x, y, width, height };
        assert_eq!(margin_of(json, MarginKind::Header).unwrap(), b(1.0, 75.5, 2.0, 56.5));
        assert_eq!(margin_of(json, MarginKind::Footer).unwrap(), b(1.5, 1009.0, 3.0, 56.7));
        assert_eq!(margin_of("{}", MarginKind::Footer).unwrap_err().code, ErrorCode::RenderFailed);
    }

    #[test]
    fn rejects_bad_json() {
        assert_eq!(parse_page_info("{").unwrap_err().code, ErrorCode::Corrupt);
        assert_eq!(parse_page_info(r#"{"pageIndex":0}"#).unwrap_err().code, ErrorCode::Corrupt);
        let zero = r#"{"pageIndex":0,"pageNumber":1,"width":0.0,"height":10.0}"#;
        assert_eq!(parse_page_info(zero).unwrap_err().code, ErrorCode::Corrupt);
    }
}
