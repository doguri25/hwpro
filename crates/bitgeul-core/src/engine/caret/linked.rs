//! rhwp의 링크 자리(`pdf_links_in_layer_tree`)가 빠뜨리는 링크. 그 함수는 각주와 머리말·꼬리말을 통째로 건너뛰고(문단 번호가 본문과 다른
//! 좌표계다), 본문과 칸에서는 웹 주소의 꼴이 아닌 것(빈칸, `@` 앞머리, 역빗금)을 뺀다. 여기서는 누른 점의 문단을 찾아 링크가 걸린
//! 글자의 네모를 잰다. 미주와 바탕쪽의 링크, 각주 안 표의 링크, 글상자에 있는 꼴이 다른 주소는 찾지 않는다.

use rhwp::model::control::{Control, Field, FieldType};
use rhwp::model::hyperlink::{command_bookmark, command_uri};
use rhwp::model::paragraph::Paragraph;

use super::glyphs::{para_at, ParaGlyphs};
use super::{container, leaf};
use crate::engine::DocEngine;

/// `p`에 걸린 링크 가운데 `(x, y)`에 그려진 것의 주소(책갈피면 `#이름`, 본문 링크와 같다). `read`는 링크가 있을 때만 부른다.
pub(super) fn link_on(p: &Paragraph, (x, y): (f64, f64), read: impl FnOnce() -> Option<ParaGlyphs>) -> Option<String> {
    let mut links = p
        .field_ranges
        .iter()
        .filter_map(|r| match p.controls.get(r.control_idx)? {
            Control::Field(f) if f.field_type == FieldType::Hyperlink => Some((r.start_char_idx as u32, r.end_char_idx as u32, f)),
            _ => None,
        })
        .peekable();
    links.peek()?;
    let drawn = read()?;
    let on = |from: u32, to: u32| {
        let inside = |v: f64, a: f32, len: f32| (f64::from(a)..=f64::from(a + len)).contains(&v);
        drawn.boxes(from, to).iter().any(|r| inside(x, r.x, r.width) && inside(y, r.y, r.height))
    };
    let (_, _, field) = links.find(|(from, to, _)| on(*from, *to))?;
    Some(address(field)).filter(|a| !a.is_empty())
}

/// 링크 필드에 적힌 주소. 책갈피면 `#이름`이다.
pub(in crate::engine) fn address(field: &Field) -> String {
    command_bookmark(&field.command).map_or_else(|| command_uri(&field.command), |name| format!("#{name}"))
}

impl DocEngine {
    /// 쪽의 그 점에 그려진 글자의 링크 주소(각주, 머리말·꼬리말, 본문과 칸의 차례). 들어온 쪽(`zone_page`)은 건드리지 않는다.
    pub(in crate::engine) fn drawn_link(&self, page: u32, x: f64, y: f64) -> Option<String> {
        let tree = self.core.build_page_render_tree(page).ok()?;
        self.note_link(&tree, page, x, y).or_else(|| self.margin_link(&tree, page, x, y)).or_else(|| {
            let at = para_at(&tree, x, y).0?;
            let p = container(&self.core, &at).ok()?.get(leaf(&at) as usize)?;
            link_on(p, (x, y), || ParaGlyphs::read(&tree, page, &at, p))
        })
    }
}
