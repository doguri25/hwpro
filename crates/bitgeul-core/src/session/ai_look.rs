//! AI로 나갈 문단에 종이에서 사람 눈에 잘 보이지 않는 글이 들었는가([`faint`]). 나갈 글은 화면이 글자 그대로 따로 보이므로(기술문서 "AI
//! 계층") 이것은 막는 데 쓰지 않는다. 흰 종이의 흰 글처럼 있는 줄도 몰랐을 글이 들었다고 알려 줄 뿐이다.
//!
//! - 글자마다 그 바로 뒤의 바탕을 견준다. 안쪽부터: 글자 음영 → 글자 배경 → 문단 배경 → 칸 → 표의 영역 → 표 → 바깥 문단 … → 쪽 배경(흰 종이).
//!   쪽을 그리는 차례와 같다. 그러데이션과 무늬는 그 색 모두와 견준다.
//! - 바탕이나 글자의 색을 모르면(그림 따위) 알리지 않는다.
//! - 빈칸은 보지 않는다. 자리를 채우는 흰 빈칸이나 아주 작은 빈 줄은 흔하고, 숨는 글이 없다.

use rhwp::model::color::char_shade;
use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{CharShape, Fill, FillType};

use crate::ai::ParaRef;

/// 이보다 작은 글자(1/100pt)는 100%로 보아도 읽을 수 없다.
const SMALLEST: i64 = 400;
/// 글자와 바탕의 밝기 대비(WCAG)가 이보다 낮으면 있는지도 알기 어렵다. 읽는 글의 기준은 4.5다.
const DIMMEST: f64 = 1.6;
const WHITE: u32 = 0x00ff_ffff;

/// 글자 뒤의 바탕.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Back {
    /// 이 색들 가운데 하나.
    Colors(Vec<u32>),
    /// 그림 따위라 모른다.
    Unknown,
}

/// 그 문단에 종이에서 잘 보이지 않는 글자가 있는가. 없는 자리면 거짓(보낼 글도 없다).
pub(crate) fn faint(doc: &Document, at: &ParaRef) -> bool {
    look(doc, at).unwrap_or(false)
}

fn look(doc: &Document, at: &ParaRef) -> Option<bool> {
    let section = doc.sections.get(at.section as usize)?;
    let mut back = Back::Colors(vec![WHITE]);
    let def = &section.section_def;
    if !def.hide_fill {
        back = filled(doc, def.page_border_fill.border_fill_id).unwrap_or(back);
    }
    let mut p = section.paragraphs.get(at.para as usize)?;
    for step in &at.cell {
        back = behind_para(doc, p).unwrap_or(back);
        let Some(Control::Table(t)) = p.controls.get(step.control as usize) else { return None };
        let cell = t.cells.get(step.cell as usize)?;
        // 겹친 영역은 나중 것이 위에 그려진다.
        let zone = t.zones.iter().rev().filter(|z| (z.start_row..=z.end_row).contains(&cell.row) && (z.start_col..=z.end_col).contains(&cell.col));
        let zone = zone.map(|z| z.border_fill_id).find_map(|id| filled(doc, id));
        back = filled(doc, cell.border_fill_id).or(zone).or_else(|| filled(doc, t.border_fill_id)).unwrap_or(back);
        p = cell.paragraphs.get(step.para as usize)?;
    }
    back = behind_para(doc, p).unwrap_or(back);
    // 첫 구간 앞의 글자는 첫 구간의 모양이다(rhwp와 같다).
    let glyphs = p.text.chars().zip(&p.char_offsets).filter(|(c, _)| !c.is_whitespace() && !c.is_control());
    let mut runs: Vec<usize> = glyphs.map(|(_, at)| p.char_shapes.partition_point(|r| r.start_pos <= *at).saturating_sub(1)).collect();
    runs.dedup();
    let shape = |k: usize| doc.doc_info.char_shapes.get(p.char_shapes.get(k)?.char_shape_id as usize);
    Some(runs.into_iter().filter_map(shape).any(|cs| unreadable(doc, cs, &back)))
}

fn behind_para(doc: &Document, p: &Paragraph) -> Option<Back> {
    filled(doc, doc.doc_info.para_shapes.get(usize::from(p.para_shape_id))?.border_fill_id)
}

/// 1부터 센 번호의 채우기. 칠하지 않으면 없다(바깥 바탕이 그대로 보인다).
fn filled(doc: &Document, id: u16) -> Option<Back> {
    let fill = &doc.doc_info.border_fills.get(usize::from(id).checked_sub(1)?)?.fill;
    colors(fill)
}

fn colors(fill: &Fill) -> Option<Back> {
    // 색의 맨 위 바이트가 0이 아니면 '색 없음'이다.
    let solid = |c: u32| (c >> 24 == 0).then_some(c & WHITE);
    match fill.fill_type {
        FillType::None => None,
        FillType::Image => Some(Back::Unknown),
        FillType::Gradient => {
            let list: Vec<u32> = fill.gradient.iter().flat_map(|g| &g.colors).map(|c| c & WHITE).collect();
            Some(if list.is_empty() { Back::Unknown } else { Back::Colors(list) })
        }
        FillType::Solid => {
            let s = fill.solid.as_ref()?;
            match (solid(s.background_color), s.hatch()) {
                (None, None) => None,
                (Some(c), None) => Some(Back::Colors(vec![c])),
                (Some(c), Some(_)) => Some(Back::Colors(vec![c, s.pattern_color & WHITE])),
                (None, Some(_)) => Some(Back::Unknown),
            }
        }
    }
}

fn unreadable(doc: &Document, cs: &CharShape, back: &Back) -> bool {
    // 그리는 크기는 기준 크기에 언어마다의 상대 크기를 곱한 것이다. 0은 적지 않은 것이다.
    let scale = cs.relative_sizes.iter().map(|r| if *r == 0 { 100 } else { i64::from(*r) }).min().unwrap_or(100);
    if i64::from(cs.base_size) * scale / 100 < SMALLEST {
        return true;
    }
    let own = char_shade(cs.shade_color).map(|c| Back::Colors(vec![c])).or_else(|| filled(doc, cs.border_fill_id));
    match own.as_ref().unwrap_or(back) {
        // 쪽에는 '색 없음'도 그 값의 아래 세 바이트로 그려진다.
        Back::Colors(list) if cs.text_paint.is_none() => list.iter().any(|b| contrast(cs.text_color & WHITE, *b) < DIMMEST),
        _ => false,
    }
}

/// 두 색(`0x00BBGGRR`)의 대비. 1(같은 색)~21.
fn contrast(a: u32, b: u32) -> f64 {
    let light = |c: u32| {
        let part = |shift: u32| {
            let v = f64::from((c >> shift) & 0xff) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(0) + 0.7152 * part(8) + 0.0722 * part(16)
    };
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rhwp::model::style::{GradientFill, SolidFill};

    #[test]
    fn contrast_follows_the_known_values() {
        assert!((contrast(0, WHITE) - 21.0).abs() < 1e-9);
        assert!((contrast(0x0012_3456, 0x0012_3456) - 1.0).abs() < 1e-9);
        // #767676은 흰 바탕에서 4.54다.
        assert!((contrast(0x0076_7676, WHITE) - 4.54).abs() < 0.01);
        assert!(contrast(0x0000_ffff, WHITE) < DIMMEST, "흰 종이의 노란 글");
        assert!(contrast(0x00c0_c0c0, WHITE) > DIMMEST, "옅은 회색 안내 글은 보인다");
    }

    /// 그리는 크기로 보고, 바탕을 모르면 알리지 않는다.
    #[test]
    fn size_counts_as_drawn_and_unknown_backs_stay_quiet() {
        let doc = Document::default();
        let white = Back::Colors(vec![WHITE]);
        let of = |base_size, relative_sizes| CharShape { base_size, relative_sizes, shade_color: u32::MAX, ..CharShape::default() };
        assert!(!unreadable(&doc, &of(1000, [0; 7]), &white), "적지 않은 상대 크기");
        assert!(!unreadable(&doc, &of(1000, [80; 7]), &white));
        assert!(unreadable(&doc, &of(1000, [100, 100, 100, 100, 100, 100, 39]), &white));
        let pale = CharShape { text_color: WHITE, ..of(1000, [100; 7]) };
        assert_eq!((unreadable(&doc, &pale, &white), unreadable(&doc, &pale, &Back::Unknown)), (true, false));
    }

    /// 여러 색이 섞인 바탕은 모두 견주고, 그림이면 모른다고 한다.
    #[test]
    fn fills_give_every_color_behind_the_text() {
        let solid = |background_color, pattern_type| Fill {
            fill_type: FillType::Solid,
            solid: Some(SolidFill { background_color, pattern_color: 0x0011_2233, pattern_type }),
            ..Fill::default()
        };
        assert_eq!(colors(&Fill::default()), None);
        assert_eq!(colors(&solid(0x0000_00ff, -1)), Some(Back::Colors(vec![0x0000_00ff])));
        assert_eq!(colors(&solid(0xffff_ffff, -1)), None);
        assert_eq!(colors(&solid(0x0000_00ff, 1)), Some(Back::Colors(vec![0x0000_00ff, 0x0011_2233])));
        assert_eq!(colors(&solid(0xffff_ffff, 1)), Some(Back::Unknown));
        let gradient = |list: &[u32]| Fill {
            fill_type: FillType::Gradient,
            gradient: Some(GradientFill { colors: list.to_vec(), ..GradientFill::default() }),
            ..Fill::default()
        };
        assert_eq!(colors(&gradient(&[1, 2])), Some(Back::Colors(vec![1, 2])));
        assert_eq!(colors(&gradient(&[])), Some(Back::Unknown));
        assert_eq!(colors(&Fill { fill_type: FillType::Image, ..Fill::default() }), Some(Back::Unknown));
    }
}
