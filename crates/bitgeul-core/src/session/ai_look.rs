//! AI로 나갈 문단이 종이에서 사람 눈에 보이는가([`Look`]). 칠만 보고 Enter로 보내도 되는지를 화면이 이것으로 가린다: 흰 종이의 흰 글처럼 있는
//! 줄도 모르는 글이 칠 아래 섞여 나가지 않게 한다.
//!
//! - 글자마다 그 바로 뒤의 바탕을 견준다. 안쪽부터: 글자 음영 → 글자 배경 → 문단 배경 → 칸 → 표의 영역 → 표 → 바깥 문단 … → 쪽 배경(흰 종이).
//!   쪽을 그리는 차례와 같다. 그러데이션과 무늬는 그 색 모두와 견준다.
//! - 바탕이 그림이면 색을 모른다. 모르면 잘 보이지 않는 쪽으로 친다(카드로 한 번 더 보일 뿐이다).
//! - 빈칸은 보지 않는다. 자리를 채우는 흰 빈칸이나 아주 작은 빈 줄은 흔하고, 숨는 글이 없다.
//! - 글을 덮은 그림은 화면이 안다(`AiPaint`).

use rhwp::model::color::char_shade;
use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{CharShape, Fill, FillType};

use crate::ai::ParaRef;

/// 이보다 작은 글자(1/100pt)는 100%로 보아도 읽을 수 없다.
const SMALLEST: i32 = 400;
/// 글자와 바탕의 밝기 대비(WCAG)가 이보다 낮으면 있는지도 알기 어렵다. 읽는 글의 기준은 4.5다.
const DIMMEST: f64 = 1.6;
const WHITE: u32 = 0x00ff_ffff;

/// 문단이 종이에 어떻게 보이는가.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Look {
    /// 빈칸 아닌 글자가 든 줄의 수.
    pub lines: u32,
    /// 잘 보이지 않는 글자가 있다.
    pub faint: bool,
}

/// 글자 뒤의 바탕.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Back {
    /// 이 색들 가운데 하나.
    Colors(Vec<u32>),
    /// 그림 따위라 모른다.
    Unknown,
}

impl Look {
    /// 없는 자리면 모두 0(보낼 글도 없다).
    pub fn of(doc: &Document, at: &ParaRef) -> Look {
        let Some(section) = doc.sections.get(at.section as usize) else { return Look::default() };
        let mut back = Back::Colors(vec![WHITE]);
        let def = &section.section_def;
        if !def.hide_fill {
            back = filled(doc, def.page_border_fill.border_fill_id).unwrap_or(back);
        }
        let Some(mut p) = section.paragraphs.get(at.para as usize) else { return Look::default() };
        for step in &at.cell {
            back = behind_para(doc, p).unwrap_or(back);
            let Some(Control::Table(t)) = p.controls.get(step.control as usize) else { return Look::default() };
            let Some(cell) = t.cells.get(step.cell as usize) else { return Look::default() };
            // 겹친 영역은 나중 것이 위에 그려진다.
            let zone = t.zones.iter().rev().filter(|z| (z.start_row..=z.end_row).contains(&cell.row) && (z.start_col..=z.end_col).contains(&cell.col));
            let zone = zone.map(|z| z.border_fill_id).find_map(|id| filled(doc, id));
            back = filled(doc, cell.border_fill_id).or(zone).or_else(|| filled(doc, t.border_fill_id)).unwrap_or(back);
            let Some(inner) = cell.paragraphs.get(step.para as usize) else { return Look::default() };
            p = inner;
        }
        back = behind_para(doc, p).unwrap_or(back);
        Look { lines: lines(p), faint: faint(doc, p, &back) }
    }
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

/// 글자(빈칸 빼고)마다 글자 안 자리(UTF-16)를 준다.
fn glyphs(p: &Paragraph) -> impl Iterator<Item = u32> + '_ {
    p.text.chars().zip(&p.char_offsets).filter(|(c, _)| !c.is_whitespace() && !c.is_control()).map(|(_, at)| *at)
}

fn lines(p: &Paragraph) -> u32 {
    let starts: Vec<u32> = (0..p.line_segs.len()).map(|i| p.line_seg_text_start(i)).collect();
    let mut seen: Vec<usize> = glyphs(p).map(|at| starts.partition_point(|s| *s <= at)).collect();
    seen.dedup();
    seen.len() as u32
}

fn faint(doc: &Document, p: &Paragraph, back: &Back) -> bool {
    // 첫 구간 앞의 글자는 첫 구간의 모양이다(rhwp와 같다).
    let mut runs: Vec<usize> = glyphs(p).map(|at| p.char_shapes.partition_point(|r| r.start_pos <= at).saturating_sub(1)).collect();
    runs.dedup();
    runs.iter().any(|k| {
        let shape = p.char_shapes.get(*k).and_then(|r| doc.doc_info.char_shapes.get(r.char_shape_id as usize));
        shape.is_none_or(|cs| unreadable(doc, cs, back))
    })
}

fn unreadable(doc: &Document, cs: &CharShape, back: &Back) -> bool {
    let own = char_shade(cs.shade_color).map(|c| Back::Colors(vec![c])).or_else(|| filled(doc, cs.border_fill_id));
    cs.base_size < SMALLEST
        || cs.text_paint.is_some()
        || match own.as_ref().unwrap_or(back) {
            Back::Unknown => true,
            // 쪽에는 '색 없음'도 그 값의 아래 세 바이트로 그려진다.
            Back::Colors(list) => list.iter().any(|b| contrast(cs.text_color & WHITE, *b) < DIMMEST),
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
