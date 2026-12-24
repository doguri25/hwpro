//! 각주와 머리말·꼬리말에 그려진 링크. rhwp의 링크 자리(`pdf_links_in_layer_tree`)는 본문·칸·글상자만 본다: 이 자리들의 문단 번호가 본문과
//! 다른 좌표계라 통째로 건너뛴다. 여기서는 그 쪽에 그려진 각주와 머리말의 문단을 찾아(`note.rs`, `zone.rs`) 링크가 걸린 글자의 네모를
//! 잰다. 미주와 바탕쪽의 링크, 각주 안 표의 링크는 찾지 않는다.

use rhwp::model::control::{Control, FieldType};
use rhwp::model::hyperlink::{command_bookmark, command_uri};
use rhwp::model::paragraph::Paragraph;

use super::glyphs::ParaGlyphs;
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
    let address = command_bookmark(&field.command).map_or_else(|| command_uri(&field.command), |name| format!("#{name}"));
    Some(address).filter(|a| !a.is_empty())
}

impl DocEngine {
    /// 쪽의 그 점에 그려진 각주나 머리말·꼬리말 글자의 링크 주소. 들어온 쪽(`zone_page`)은 건드리지 않는다.
    pub(in crate::engine) fn margin_or_note_link(&self, page: u32, x: f64, y: f64) -> Option<String> {
        let tree = self.core.build_page_render_tree(page).ok()?;
        self.note_link(&tree, page, x, y).or_else(|| self.margin_link(&tree, page, x, y))
    }
}
