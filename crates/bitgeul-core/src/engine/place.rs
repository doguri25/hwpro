//! 놓일 자리 너비(M3e T5, M3c 그림 넣기에서 옮김): 글 자리에 무언가(그림·표)를 놓을 때 쓸 수 있는 가로 너비(HU).
//!
//! - 본문: 그 최상위 문단이 놓인 (첫) 쪽의 단 너비 가운데 가장 좁은 것(쪽 정보 px × `HU_PER_PX`).
//! - 칸 안: 칸 길 끝 칸의 너비 − 왼쪽·오른쪽 안 여백(칸이 제 여백을 쓰면 칸 것, 아니면 표 것).
//!
//! 그림 기본 크기(`picture::default_size`), 칸 넣기 뒤 너비 맞추기(`table::width::fit_to_place`), 쪽 위 표 질의의
//! `place_w`(`table_query`)가 쓴다.

use rhwp::model::control::Control;
use rhwp::model::shape::{ShapeObject, TextBox};
use rhwp::DocumentCore;
use serde_json::Value;

use super::error::EngineError;
use super::zone_edit;
use crate::protocol::{TextPos, HU_PER_PX};

/// 글 자리 `at`에 놓을 것이 쓸 수 있는 너비(HU). 쪽 정보나 칸을 못 읽으면 `EDIT_FAILED`.
pub(crate) fn place_width(core: &DocumentCore, at: &TextPos) -> Result<u32, EngineError> {
    let w = if at.cell.is_empty() {
        let (first, _) = page_range(core, at.section, at.para);
        column_width_hu(core, first)
    } else {
        cell_width_hu(core, at)
    };
    w.ok_or_else(|| EngineError::edit_failed("놓일 자리 너비를 읽지 못함"))
}

/// 쪽 `page`의 첫 문단 (구역, 문단).
pub(super) fn page_start(core: &DocumentCore, page: u32) -> Option<(u32, u32)> {
    let v: Value = serde_json::from_str(&core.get_position_of_page_native(page as usize).ok()?).ok()?;
    Some((u32::try_from(v.get("sec")?.as_u64()?).ok()?, u32::try_from(v.get("para")?.as_u64()?).ok()?))
}

/// 최상위 문단 `(section, para)`가 쪽 `page`에 놓일 만한가(쪽마다의 첫 문단만 본다). 다음 쪽이 그 문단으로 시작하면 이 쪽에서 이어진 것일 수
/// 있어 그렇다고 답한다.
pub(crate) fn may_be_on(core: &DocumentCore, page: u32, section: u32, para: u32) -> bool {
    let key = (section, para);
    page_start(core, page).is_some_and(|s| s <= key)
        && (page + 1 >= core.page_count() || page_start(core, page + 1).is_some_and(|next| key <= next))
}

/// 최상위 문단 `key`(구역, 문단. 미주는 그린 번호)가 시작하는 쪽.
pub(crate) fn first_page(core: &DocumentCore, (section, para): (u32, u32)) -> Option<u32> {
    let v: Value = serde_json::from_str(&core.get_page_of_position_native(section as usize, para as usize).ok()?).ok()?;
    u32::try_from(v.get("page")?.as_u64()?).ok()
}

/// 최상위 문단 `(section, para)`가 놓인 쪽의 길잡이(첫 쪽 후보, 끝 쪽 후보). 쪽마다 첫 문단(`get_position_of_page_native`)을
/// 이분 탐색한다. 못 읽으면 (0, 0).
pub(crate) fn page_range(core: &DocumentCore, section: u32, para: u32) -> (u32, u32) {
    let count = core.page_count();
    let start = |i: u32| page_start(core, i);
    let key = (section, para);
    // 첫 문단이 `key` 이하인 쪽 수(쪽 차례로 늘어난다).
    let (mut lo, mut hi) = (0u32, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match start(mid) {
            Some(s) if s <= key => lo = mid + 1,
            Some(_) => hi = mid,
            None => return (0, 0),
        }
    }
    let last = lo.saturating_sub(1);
    // 그 쪽이 이 문단으로 시작하면 문단이 앞 쪽에서 이어졌을 수 있다.
    let first = if last > 0 && start(last) == Some(key) { last - 1 } else { last };
    (first, last)
}

/// 쪽 `page` 정보의 단 너비 가운데 가장 좁은 것(HU). 못 읽으면 None.
pub(crate) fn column_width_hu(core: &DocumentCore, page: u32) -> Option<u32> {
    let v: Value = serde_json::from_str(&core.get_page_info_native(page).ok()?).ok()?;
    let min = v
        .get("columns")?
        .as_array()?
        .iter()
        .filter_map(|c| c.get("width")?.as_f64())
        .filter(|w| w.is_finite() && *w > 0.0)
        .fold(f64::INFINITY, f64::min);
    min.is_finite().then(|| (min * f64::from(HU_PER_PX)).round() as u32)
}

/// 도형 안 `index`번째 글상자와 그 글 너비(도형의 너비 − 왼쪽·오른쪽 안 여백, HU). 묶음 안의 글상자는 묶음과 함께
/// 늘고 줄어 제 너비로는 모르므로, 그 글의 줄에 적힌 너비를 쓴다. 줄이 없으면 모른다.
pub(super) fn box_frame(shape: &ShapeObject, index: u32) -> Option<(&TextBox, u32)> {
    let text = shape.textbox_shape_at(index as usize)?.drawing()?.text_box.as_ref()?;
    if matches!(shape, ShapeObject::Group(_)) {
        let wide = text.paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| l.column_start.saturating_add(l.segment_width)).max()?;
        return Some((text, u32::try_from(wide).ok().filter(|w| *w > 0)?));
    }
    let inner = i64::from(shape.common().width) - i64::from(text.margin_left) - i64::from(text.margin_right);
    Some((text, inner.clamp(0, i64::from(u32::MAX)) as u32))
}

/// 칸 길 끝 칸이나 글상자의 글 너비(칸 너비 − 왼쪽·오른쪽 안 여백, HU). 못 찾으면 None.
fn cell_width_hu(core: &DocumentCore, at: &TextPos) -> Option<u32> {
    let mut p = core.document().sections.get(at.section as usize)?.paragraphs.get(at.para as usize)?;
    let mut width = None;
    for s in &at.cell {
        let t = match p.controls.get(s.control as usize)? {
            Control::Table(t) => t,
            Control::Shape(shape) => {
                let (_, w) = box_frame(shape, s.cell)?;
                width = Some(w);
                p = zone_edit::step_in(&p.controls[s.control as usize], s.cell)?.get(s.para as usize)?;
                continue;
            }
            _ => return None,
        };
        let cell = t.cells.get(s.cell as usize)?;
        let pad = if cell.apply_inner_margin { &cell.padding } else { &t.padding };
        let inner = i64::from(cell.width) - i64::from(pad.left) - i64::from(pad.right);
        width = Some(inner.clamp(0, i64::from(u32::MAX)) as u32);
        p = cell.paragraphs.get(s.para as usize)?;
    }
    width
}
