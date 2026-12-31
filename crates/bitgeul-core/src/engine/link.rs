//! 누른 자리의 링크(읽기만). 한글 문서는 쪽을 그릴 때의 글자 자리에서, 마크다운은 글자 모양의 꼬리표(`marks`)에서 찾는다.

use rhwp::paint::RenderProfile;

use super::edit::rhwp_err;
use super::{DocEngine, EngineError};
use crate::protocol::{ErrorCode, FindRange, TextPos};

impl DocEngine {
    /// 쪽 `page`(0부터)의 그 점에 그려진 링크의 주소(문서에 적힌 그대로). 없으면 None. 표시 자리를 잴 수 없는
    /// 링크(세로쓰기, 미주, 바탕쪽)는 없는 것과 같다.
    pub fn link_at(&mut self, page: u32, x: f32, y: f32) -> Result<Option<String>, EngineError> {
        if page >= self.page_count() {
            return Err(EngineError::new(ErrorCode::PageOutOfRange, format!("{page}쪽 요청, 전체 {}쪽", self.page_count())));
        }
        let fail = rhwp_err("링크 자리");
        self.settle();
        let tree = self.core.build_page_layer_tree_shared_with_profile(page, RenderProfile::Screen).map_err(&fail)?;
        let (x, y) = (f64::from(x), f64::from(y));
        let links = self.core.pdf_links_in_layer_tree(&tree).map_err(&fail)?;
        let hit = links.into_iter().find(|l| {
            let r = &l.rect;
            (r.x..=r.x + r.width).contains(&x) && (r.y..=r.y + r.height).contains(&y)
        });
        if hit.is_some() {
            return Ok(hit.map(|l| l.uri));
        }
        self.settle();
        Ok(self.drawn_link(page, x, y))
    }

    /// 마크다운에서 그 점에 그려진 글자의 링크 번호(1부터).
    pub(crate) fn link_mark_at(&mut self, page: u32, x: f32, y: f32) -> Result<Option<u16>, EngineError> {
        // 마우스가 지나간 것이다. 커서가 선 줄은 그대로 둔다.
        let seat = self.seat.take();
        let hit = self.hit(page, x, y);
        self.seat = seat;
        let Some(at) = hit?.map(|c| c.pos) else { return Ok(None) };
        for from in [at.offset.checked_sub(1), Some(at.offset)].into_iter().flatten() {
            let one = FindRange { start: TextPos { offset: from, ..at.clone() }, end: TextPos { offset: from + 1, ..at.clone() } };
            let Some(link) = self.mark_of_char(&one.start).map(|m| m.link).filter(|l| *l > 0) else { continue };
            let on = |r: &crate::protocol::SelRect| {
                r.page == page && (r.x..=r.x + r.width).contains(&x) && (r.y..=r.y + r.height).contains(&y)
            };
            if self.find_rects(&[one])?.rects.iter().flatten().any(on) {
                return Ok(Some(link));
            }
        }
        Ok(None)
    }
}
