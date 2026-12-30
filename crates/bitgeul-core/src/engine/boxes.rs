//! 글상자의 선과 배경(`SetBox`), 표 칸 안에 새 글상자 넣기.
//!
//! - 선의 종류 번호는 표의 테두리와 같다(`paint::style_code`). 굵기는 표의 테두리와 같은 열여섯 가지를 한글이 도형에 적는 값(HU, 0.12mm = 33)으로
//!   바꿔 적는다. 받은 글상자의 굵기는 가장 가까운 것으로 답하고, 바꾸라고 하지 않으면 그대로 둔다.
//! - 배경은 한 가지 색만 준다. 그러데이션이나 그림으로 칠한 것은 `fancy`로 답하고, 색을 고르면 그 색으로 덮인다.
//! - rhwp에는 표 칸에 도형을 만드는 함수가 없다. 빈 문서에 만든 것을 떼어, 번호와 모양을 이 문서의 것으로 바꿔 칸의 문단에 끼운다. 자리의 기준은 칸 안에
//!   넣는 그림과 같다(문단에서 세고, 칸 밖으로 나가지 않는다).

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::{HorzRelTo, ShapeObject, TextBox, VertRelTo};
use rhwp::model::style::FillType;
use rhwp::model::table::{Cell, Table};
use rhwp::model::Padding;
use rhwp::DocumentCore;
use serde_json::{json, Map, Value};

use super::error::EngineError;
use super::note_make::{self, host_mut};
use super::table::paint::{color_ref, css, style_code, style_of};
use super::{graft, place, zone, zone_make};
use crate::protocol::{BorderLine, BoxEdge, BoxFill, BoxLook, EditCmd, PicRef, TextPos, BORDER_WIDTHS, PICTURE_MIN_HU};

/// 테두리 굵기(1/100mm). `BORDER_WIDTHS`의 차례다.
const WIDTHS: [i32; BORDER_WIDTHS as usize] = [10, 12, 15, 20, 25, 30, 40, 50, 60, 70, 100, 150, 200, 300, 400, 500];
/// 선이 없던 글상자에 선을 줄 때의 굵기(0.12mm).
const THIN: u8 = 1;
/// 선 종류가 적힌 비트.
const KIND: u32 = 0x3f;
/// 그리기 개체가 있다는 문단의 표지.
const HAS_OBJECT: u32 = 1 << 0x0b;

/// 한글이 적는 도형 선 굵기(HU).
fn width_hu(index: u8) -> i32 {
    WIDTHS.get(usize::from(index)).map_or(33, |w| w * 283 / 100)
}

fn nearest_width(hu: i32) -> u8 {
    (0..BORDER_WIDTHS).min_by_key(|i| (width_hu(*i) - hu).abs()).unwrap_or(THIN)
}

/// 문서를 보지 않는 검사.
pub(super) fn precheck(edge: Option<&BoxEdge>, fill: Option<&BoxFill>) -> bool {
    let line = edge.and_then(|e| e.line.as_ref());
    let color = |c: Option<&String>| c.is_none_or(|c| super::format::color_ok(c));
    line.is_none_or(|l| l.width.is_none_or(|w| w < BORDER_WIDTHS) && color(l.color.as_ref())) && color(fill.and_then(|f| f.color.as_ref()))
}

/// 글상자의 지금 선과 배경.
pub(crate) fn look_of(shape: &ShapeObject) -> Option<BoxLook> {
    let d = shape.drawing()?;
    let kind = (d.border_line.attr & KIND) as u8;
    let line = (kind != 0).then(|| BorderLine {
        style: style_of(kind),
        width: Some(nearest_width(d.border_line.width)),
        color: Some(css(d.border_line.color)),
    });
    let (fill, fancy) = match (d.fill.fill_type, &d.fill.solid) {
        (FillType::None, _) | (FillType::Solid, None) => (None, false),
        (FillType::Solid, Some(s)) if (0..=5).contains(&s.pattern_type) => (None, true),
        // 위 바이트가 있는 색은 '색 없음'이다.
        (FillType::Solid, Some(s)) if s.background_color >> 24 != 0 => (None, false),
        (FillType::Solid, Some(s)) => (Some(css(s.background_color)), false),
        _ => (None, true),
    };
    Some(BoxLook { line, fill, fancy })
}

/// `SetBox`로 바꿀 속성. 지금과 같은 것은 뺀다. 바꿀 것이 없으면 비어 있다.
pub(super) fn props(shape: &ShapeObject, edge: Option<&BoxEdge>, fill: Option<&BoxFill>) -> Map<String, Value> {
    let mut out = Map::new();
    let (Some(d), Some(now)) = (shape.drawing(), look_of(shape)) else { return out };
    let mut put = |key: &str, was: i64, to: i64| {
        if was != to {
            out.insert(key.to_owned(), json!(to));
        }
    };
    let kind = i64::from(d.border_line.attr & KIND);
    match edge.map(|e| e.line.as_ref()) {
        Some(None) => put("lineType", kind, 0),
        Some(Some(l)) => {
            let bare = kind == 0;
            put("lineType", kind, l.style.map_or(if bare { 1 } else { kind }, |s| i64::from(style_code(s))));
            let width = l.width.or(bare.then_some(THIN)).filter(|w| bare || *w != nearest_width(d.border_line.width));
            let color = l.color.as_deref().and_then(color_ref).or(bare.then_some(0));
            put("borderWidth", i64::from(d.border_line.width), width.map_or(i64::from(d.border_line.width), |w| i64::from(width_hu(w))));
            put("borderColor", i64::from(d.border_line.color), i64::from(color.unwrap_or(d.border_line.color)));
            // 다 비치는 선이면 골라도 보이지 않는다.
            put("lineAlpha", i64::from(d.border_line.alpha), if bare || d.border_line.alpha == u8::MAX { 0 } else { i64::from(d.border_line.alpha) });
        }
        None => {}
    }
    match fill.map(|f| f.color.as_deref().and_then(color_ref)) {
        Some(None) if now.fill.is_some() || now.fancy => {
            out.insert("fillType".into(), json!("none"));
        }
        Some(Some(c)) if now.fill != Some(css(c)) || d.fill.alpha == u8::MAX => {
            let alpha = if now.fill.is_some() && d.fill.alpha != u8::MAX { d.fill.alpha } else { 0 };
            out.extend([("fillType", json!("solid")), ("fillBgColor", json!(c)), ("fillPatType", json!(-1)), ("fillAlpha", json!(alpha))].map(|(k, v)| (k.to_owned(), v)));
        }
        _ => {}
    }
    out
}

/// 속성을 입힌 뒤 쓰지 않게 된 채우기를 지운다. rhwp는 종류만 바꾸고 옛 색이나 그러데이션을 남겨, 화면이 그것을 그대로 칠한다.
pub(super) fn settle(core: &mut DocumentCore, target: &PicRef) -> Result<(), EngineError> {
    let host = TextPos { section: target.section, para: target.para, offset: 0, cell: target.cell.clone() };
    let Some(Control::Shape(shape)) = host_mut(core, &host)?.controls.get_mut(target.control as usize) else { return Err(EngineError::bad_position()) };
    let fill = &mut shape.drawing_mut().ok_or_else(EngineError::bad_position)?.fill;
    if fill.fill_type == FillType::None {
        fill.solid = None;
    }
    if matches!(fill.fill_type, FillType::None | FillType::Solid) {
        (fill.gradient, fill.image) = (None, None);
    }
    Ok(())
}

/// 할 일이 있는 것만 남긴 `SetBox`.
pub(super) fn forward(target: &PicRef, edge: Option<&BoxEdge>, fill: Option<&BoxFill>) -> EditCmd {
    EditCmd::SetBox { target: target.clone(), edge: edge.cloned(), fill: fill.cloned() }
}

/// 새 글상자를 넣을 수 있는 자리인가: 본문이나 표 칸(머리말과 각주, 글상자 안은 아니다).
pub(super) fn takes(core: &DocumentCore, at: &TextPos) -> bool {
    matches!(zone::zone_of(core, at), Ok(zone::Zone::Body | zone::Zone::Cell))
}

/// 표 칸의 `at`에 빈 글상자를 글자처럼 넣는다. 칸보다 넓으면 칸의 글 너비로 줄인다.
pub(super) fn put_in_cell(core: &mut DocumentCore, at: &TextPos, width: u32, height: u32) -> Result<PicRef, EngineError> {
    let failed = |what: &'static str| move |e: rhwp::HwpError| EngineError::edit_failed(format!("{what}: {e}"));
    let room = place::place_width(core, at)?;
    let width = width.min(room.max(PICTURE_MIN_HU));
    let mut plain = DocumentCore::new_empty();
    plain.create_blank_document_native().map_err(failed("칸 글상자: 빈 문서"))?;
    plain
        .create_shape_control_native(0, 0, 0, width, height, 0, 0, true, "Square", "textbox", false, false, &[])
        .map_err(failed("칸 글상자: 만들기"))?;
    let made = plain.document_mut().sections[0].paragraphs[0].controls.iter_mut().rev().find(|c| matches!(c, Control::Shape(_)));
    let Some(Control::Shape(mut shape)) = made.map(|c| std::mem::replace(c, Control::Unknown(Default::default()))) else {
        return Err(EngineError::edit_failed("칸 글상자: 도형이 없음"));
    };
    let host = host_mut(core, at)?.clone();
    let (z, [id, inner]) = graft::next_object(core.document());
    let common = shape.common_mut();
    (common.z_order, common.instance_id) = (z, id);
    // 칸 안의 그림처럼 문단에서 센 자리에 두고, 칸 밖으로 나가지 않게 한다. 안 그러면 한글이 표를 품은 문단에서 자리를 센다.
    (common.vert_rel_to, common.horz_rel_to, common.flow_with_text) = (VertRelTo::Para, HorzRelTo::Column, true);
    common.attr |= 1 << 13;
    // rhwp가 준 것은 빈 문서에서의 차례와 크기로 지은 것이라, 같은 크기의 글상자끼리 겹친다.
    if let Some(d) = shape.drawing_mut() {
        d.inst_id = inner;
    }
    if let Some(first) = shape.drawing_mut().and_then(|d| d.text_box.as_mut()).and_then(|t| t.paragraphs.first_mut()) {
        first.para_shape_id = host.para_shape_id;
        let look = host.char_shape_id_at(at.offset as usize).unwrap_or(0);
        first.char_shapes.iter_mut().for_each(|r| r.char_shape_id = look);
    }
    let (i, raw) = note_make::slot_for(&host, at, None)?;
    let live = host_mut(core, at)?;
    zone_make::open_slot(live, i, raw, Control::Shape(shape));
    live.control_mask |= HAS_OBJECT;
    note_make::reflow(core, at)?;
    Ok(PicRef { section: at.section, para: at.para, cell: at.cell.clone(), control: i as u32 })
}

/// 글 자리 `at`이 글상자 안이면, 그 글상자를 칸 하나짜리 표로 바꿔 놓고 `f`를 부른 뒤 돌려놓는다. rhwp는 글상자를 지나는 길에 표를 만들지
/// 않고, 칸에 놓인 글상자의 표는 고치지도 않는다. 칸의 너비와 여백은 글상자의 것이라 줄은 같게 잰다. 묶음의 몇째 글상자면 칸도 그만큼 두어
/// 길은 그대로다. 글상자 밖이면 그대로 부른다.
pub(super) fn as_cell<T>(
    core: &mut DocumentCore,
    at: &TextPos,
    f: impl FnOnce(&mut DocumentCore) -> Result<T, EngineError>,
) -> Result<T, EngineError> {
    let bad = EngineError::bad_position;
    let Some(depth) = zone::box_steps(core, at) else { return f(core) };
    let step = at.cell[depth - 1];
    let host = TextPos { cell: at.cell[..depth - 1].to_vec(), ..at.clone() };
    let live = host_mut(core, &host)?.controls.get_mut(step.control as usize).ok_or_else(bad)?;
    let Control::Shape(shape) = &mut *live else { return Err(bad()) };
    let (text, inner) = place::box_frame(shape, step.cell).ok_or_else(EngineError::zone_unsupported)?;
    let pad = Padding { left: text.margin_left, right: text.margin_right, top: text.margin_top, bottom: text.margin_bottom };
    let grouped = matches!(**shape, ShapeObject::Group(_));
    let sides = u32::from(pad.left.max(0) as u16) + u32::from(pad.right.max(0) as u16);
    let (width, height) = (if grouped { inner + sides } else { shape.common().width }, shape.common().height);
    let mut paragraphs = std::mem::take(&mut box_mut(shape, step.cell).ok_or_else(bad)?.paragraphs);
    let blank = Cell { row_span: 1, col_span: 1, width, height, padding: pad, apply_inner_margin: true, paragraphs: vec![Paragraph::default()], ..Cell::default() };
    let cells = (0..=step.cell).map(|i| {
        let paragraphs = if i == step.cell { std::mem::take(&mut paragraphs) } else { blank.paragraphs.clone() };
        Cell { col: i as u16, paragraphs, ..blank.clone() }
    });
    let mut table = Table { row_count: 1, col_count: step.cell as u16 + 1, padding: pad, cells: cells.collect(), ..Table::default() };
    (table.common.width, table.common.height) = (width, height);
    let own = std::mem::replace(live, Control::Table(Box::new(table)));

    let done = f(core);

    let live = host_mut(core, &host)?.controls.get_mut(step.control as usize).ok_or_else(bad)?;
    let Control::Table(mut lent) = std::mem::replace(live, own) else { return Err(bad()) };
    let Control::Shape(shape) = live else { return Err(bad()) };
    if let Some((t, cell)) = box_mut(shape, step.cell).zip(lent.cells.get_mut(step.cell as usize)) {
        t.paragraphs = std::mem::take(&mut cell.paragraphs);
    }
    core.refresh_section_native(at.section as usize).map_err(|e| EngineError::edit_failed(format!("글상자: 다시 맞추기: {e}")))?;
    done
}

fn box_mut(shape: &mut ShapeObject, index: u32) -> Option<&mut TextBox> {
    shape.textbox_shape_at_mut(index as usize)?.drawing_mut()?.text_box.as_mut()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_are_the_ones_hangul_writes() {
        assert_eq!([0, 1, 6, 10].map(width_hu), [28, 33, 113, 283]);
        assert!((0..BORDER_WIDTHS).all(|i| nearest_width(width_hu(i)) == i));
        assert_eq!((nearest_width(0), nearest_width(35), nearest_width(9_000)), (0, 1, 15));
    }
}
