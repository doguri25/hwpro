//! 화면에 지금 보이는 모양(ODT). 저장본을 다시 읽어 푼 모양과 견주어, 화면과 말없이 다르게 저장되는 일을 막는 데 쓴다(`odt/seen.rs`).
//!
//! 저장은 글자의 꼬리표(`looks.rs`)와 스타일의 이름으로 고침을 적는다. 여기서는 그것들을 보지 않고 rhwp 모형의 값만 읽는다. 비교할 때 모르는
//! 값이 없게, 스타일이 말하지 않는 값에는 앱의 기본 모양(`Basics`)을 채운다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::{ColumnBreakType, NumberingMarker, Paragraph};
use rhwp::model::style::{Alignment, CharShape, LineSpacingType, UnderlineType};
use rhwp::model::table::VerticalAlign;
use rhwp::DocumentCore;

use super::build::{self, ParaKind};
use super::looks::{bgr, is_look, line_type, width_index, CharLook, Line, ParaLook, Seeds, Side, Skin, Stroke, Valign};
use super::{build_table, lists, marks, DocEngine};
use crate::protocol::TextPos;

/// 화면의 문단 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParaSeen {
    pub look: ParaLook,
    /// (글자 수, 모양). 글이 없으면 빈 줄의 모양 하나가 길이 0으로 든다.
    pub chars: Vec<(u32, CharLook)>,
}

/// 목록 문단의 머리.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadSeen {
    pub depth: u8,
    /// 화면에 그려진 기호나 번호. 이어지는 문단이면 `None`이다.
    pub mark: Option<String>,
    /// 기호(이어지는 문단이면 글)의 자리.
    pub left: i32,
}

/// 칸의 테두리와 바탕, 세로 자리.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinSeen {
    /// 0xRRGGBB.
    pub fill: Option<u32>,
    /// 왼쪽, 오른쪽, 위, 아래 선의 (종류, 굵기 단계, 색). 모르면 `None`.
    pub lines: Option<[(u8, u8, u32); 4]>,
    pub valign: u8,
}

/// 화면의 칸 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellSeen {
    pub width: u32,
    pub skin: SkinSeen,
    pub paras: Vec<ParaSeen>,
}

/// 스타일이 말하지 않는 값에 화면이 쓰는 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Basics {
    /// 본문, 제목 1~6의 (문단, 글자).
    kinds: Vec<(ParaLook, CharLook)>,
    /// 글 너비(HU).
    body: u32,
}

/// 칠해지는 음영인가(rhwp는 흰색과 검은색을 음영이 없는 것으로 본다).
fn shaded(rgb: u32) -> bool {
    rhwp::model::color::char_shade(bgr(rgb)).is_some()
}

fn char_now(core: &DocumentCore, cs: &CharShape) -> CharLook {
    let name = |lang: usize| core.document().doc_info.font_faces.get(lang)?.get(usize::from(cs.font_ids[lang])).map(|f| f.name.clone());
    CharLook {
        size: Some(cs.base_size),
        bold: Some(cs.bold),
        italic: Some(cs.italic),
        underline: cs.underline_type != UnderlineType::None,
        strike: cs.strikethrough,
        color: Some(bgr(cs.text_color)),
        shade: rhwp::model::color::char_shade(cs.shade_color).map(bgr),
        fonts: (name(0), name(1)),
        script: i8::from(cs.superscript) - i8::from(cs.subscript),
        ratio: Some(cs.ratios[0]),
        spacing: Some(cs.spacings[0]),
    }
}

/// 테두리·바탕 `id`의 바탕색.
fn fill_of(core: &DocumentCore, id: u16) -> Option<u32> {
    let fill = core.document().doc_info.border_fills.get(usize::from(id).checked_sub(1)?)?.fill.solid.as_ref()?.background_color;
    (fill >> 24 == 0).then(|| bgr(fill))
}

/// 문단 모양 `id`. 쪽 나눔은 모양이 아니라 문단에 있다.
fn para_now(core: &DocumentCore, id: u16) -> Option<ParaLook> {
    let ps = core.document().doc_info.para_shapes.get(usize::from(id))?;
    // rhwp의 문단 여백과 간격은 HU의 두 배로 적는다.
    let half = |v: i32| v / 2;
    let line = match ps.line_spacing_type {
        LineSpacingType::Percent => Some(Line::Percent(ps.line_spacing)),
        LineSpacingType::Fixed => Some(Line::Fixed(half(ps.line_spacing))),
        LineSpacingType::Minimum => Some(Line::AtLeast(half(ps.line_spacing))),
        _ => None,
    };
    let side = match ps.alignment {
        Alignment::Left => Some(Side::Left),
        Alignment::Center => Some(Side::Center),
        Alignment::Right => Some(Side::Right),
        Alignment::Justify => Some(Side::Justify),
        _ => None,
    };
    Some(ParaLook {
        side,
        left: half(ps.margin_left),
        right: half(ps.margin_right),
        indent: half(ps.indent),
        above: Some(half(ps.spacing_before)),
        below: Some(half(ps.spacing_after)),
        line,
        shade: fill_of(core, ps.border_fill_id),
        // 모형에는 없다(`para_seen`이 채운다).
        edges: [None; 4],
        new_page: false,
        // 목록의 자리는 문단마다 따로 본다(`HeadSeen`).
        list: None,
    })
}

/// 화면이 그 문단에 그린 목록의 머리. 목록 밖이면 `None`.
fn head_seen(core: &DocumentCore, p: &Paragraph) -> Option<HeadSeen> {
    let info = &core.document().doc_info;
    let ps = info.para_shapes.get(usize::from(p.para_shape_id))?;
    let (depth, mark) = match (lists::tagged(ps)?, &p.numbering_marker) {
        (ParaKind::Follow { depth }, _) => (depth, None),
        (ParaKind::Item { depth, ordered: false }, _) => {
            let bullet = usize::from(ps.numbering_id).checked_sub(1).and_then(|i| info.bullets.get(i));
            (depth, Some(bullet.map_or_else(String::new, |b| b.bullet_char.to_string())))
        }
        (ParaKind::Item { depth, .. }, NumberingMarker::Text(t, _)) => (depth, Some(t.clone())),
        (ParaKind::Item { depth, .. }, _) => (depth, Some(String::new())),
        _ => return None,
    };
    Some(HeadSeen { depth, mark, left: ps.margin_left / 2 })
}

/// 화면에 그리지 않는 문단 테두리는 모형에 없으므로 받은 스타일의 것(`seeds`)을 채운다.
fn para_seen(core: &DocumentCore, seeds: &Seeds, p: &Paragraph) -> Option<ParaSeen> {
    let shapes = &core.document().doc_info.char_shapes;
    let now = |id: u32| shapes.get(id as usize).map(|cs| char_now(core, cs));
    let edges = seeds.edges(core.document().doc_info.para_shapes.get(usize::from(p.para_shape_id))?);
    let look = ParaLook { new_page: p.column_type == ColumnBreakType::Page, edges, ..para_now(core, p.para_shape_id)? };
    let mut chars: Vec<(u32, CharLook)> = Vec::new();
    let mut last = None;
    for id in marks::ids(p) {
        match chars.last_mut() {
            Some((n, _)) if last == Some(id) => *n += 1,
            _ => chars.push((1, now(id)?)),
        }
        last = Some(id);
    }
    if chars.is_empty() {
        chars.push((0, now(p.char_shapes.first()?.char_shape_id)?));
    }
    Some(ParaSeen { look, chars })
}

/// 스타일을 푼 모양 `l`이, 말하지 않은 값에 `base`를 쓰는 화면에 보이는 모양(`looks.rs`의 `char_shape`와 같다).
pub(crate) fn worn(l: &CharLook, base: &CharLook) -> CharLook {
    let (asian, latin) = &l.fonts;
    CharLook {
        size: l.size.map(|s| s.clamp(100, 40_960)).or(base.size),
        bold: l.bold.or(base.bold),
        italic: l.italic.or(base.italic),
        underline: l.underline || base.underline,
        strike: l.strike,
        color: l.color.or(base.color),
        shade: l.shade.or(base.shade).filter(|c| shaded(*c)),
        fonts: (asian.clone().or_else(|| latin.clone()).or_else(|| base.fonts.0.clone()), latin.clone().or_else(|| asian.clone()).or_else(|| base.fonts.1.clone())),
        script: l.script.signum(),
        ratio: l.ratio.map(|r| r.clamp(50, 200)).or(base.ratio),
        spacing: l.spacing.map(|s| s.clamp(-50, 50)).or(base.spacing),
    }
}

impl Basics {
    fn of(&self, kind: ParaKind) -> &(ParaLook, CharLook) {
        let n = if let ParaKind::Heading(n) = kind { usize::from(n) } else { 0 };
        &self.kinds[n.min(self.kinds.len() - 1)]
    }

    pub fn char(&self, kind: ParaKind, l: &CharLook) -> CharLook {
        worn(l, &self.of(kind).1)
    }

    /// 스타일을 푼 문단 모양 `l`이 화면에 보이는 모양(`looks.rs`의 `para_shape`와 같다).
    pub fn para(&self, kind: ParaKind, l: &ParaLook) -> ParaLook {
        let base = &self.of(kind).0;
        let near = |v: i32| v.clamp(-60_000, 60_000);
        let line = |x: Line| match x {
            Line::Percent(v) => Line::Percent(v.clamp(50, 500)),
            Line::Fixed(v) => Line::Fixed(near(v.max(100))),
            Line::AtLeast(v) => Line::AtLeast(near(v.max(100))),
        };
        // 기호나 번호가 있는 문단의 자리에는 꼬리표가 섞인다.
        let left = match l.list {
            Some(s) if !s.follow => lists::tag_margin(near(l.left) * 2) / 2,
            _ => near(l.left),
        };
        ParaLook {
            side: l.side.or(base.side),
            left,
            right: near(l.right),
            indent: near(l.indent),
            above: l.above.map(near).or(base.above),
            below: l.below.map(near).or(base.below),
            line: l.line.map(line).or(base.line),
            shade: l.shade.or(base.shade),
            edges: l.edges,
            new_page: l.new_page,
            list: None,
        }
    }

    /// 스타일을 푼 칸 모양이 화면에 보이는 모양. 원문이 선을 말하지 않으면 앱의 새 표의 선이라 모르는 것으로 둔다.
    pub fn skin((skin, valign): (Skin, Option<Valign>)) -> SkinSeen {
        let line = |s: Option<Stroke>| s.map_or((0, 0, 0), |s| (line_type(s.kind) as u8, width_index(s.width), s.color));
        let valign = match valign {
            None => VerticalAlign::Top,
            Some(Valign::Middle) => VerticalAlign::Center,
            Some(Valign::Bottom) => VerticalAlign::Bottom,
        };
        SkinSeen { fill: skin.fill, lines: skin.lines.map(|x| x.map(line)), valign: valign as u8 }
    }

    /// 열 정의가 `rule`인 표의 열 너비.
    pub fn columns(&self, rule: &super::Columns, cols: u16) -> Vec<u32> {
        build_table::laid(rule, cols, self.body)
    }
}

impl DocEngine {
    /// 스타일이 말하지 않는 값에 이 문서의 화면이 쓰는 것. 지은 문서가 아니면 `None`.
    pub(crate) fn basics(&self) -> Option<Basics> {
        let of = |kind| {
            let (pid, cid) = build::ids_of(&self.core, kind)?;
            Some((para_now(&self.core, pid)?, char_now(&self.core, self.core.document().doc_info.char_shapes.get(cid as usize)?)))
        };
        let kinds = [ParaKind::Body].into_iter().chain((1..=6).map(ParaKind::Heading)).map(of).collect::<Option<_>>()?;
        Some(Basics { kinds, body: build_table::body_width(&self.core) })
    }

    /// 줄기 `spot`(본문이나 표 칸)의 문단 `at`이 보이는 모양.
    pub(crate) fn para_seen(&self, spot: Option<(u32, u32, u32)>, at: usize) -> Option<ParaSeen> {
        para_seen(&self.core, &self.seeds, self.flow(spot)?.get(at)?)
    }

    /// 본문 문단마다 화면에 그려진 목록의 머리. 목록이 없는 문서면 모두 `None`이다.
    pub(crate) fn heads_seen(&self) -> Option<Vec<Option<HeadSeen>>> {
        Some(self.flow(None)?.iter().map(|p| head_seen(&self.core, p)).collect())
    }

    /// 최상위 문단 `para`의 표의 칸들이 보이는 모양과, 표가 새 쪽에서 시작하는지.
    pub(crate) fn table_seen(&self, para: u32) -> Option<(bool, Vec<CellSeen>)> {
        let p = self.flow(None)?.get(para as usize)?;
        let table = p.controls.iter().find_map(|c| if let Control::Table(t) = c { Some(t) } else { None })?;
        let one = |c: &rhwp::model::table::Cell| {
            let border = self.core.document().doc_info.border_fills.get(usize::from(c.border_fill_id).checked_sub(1)?)?;
            let none = rhwp::model::style::BorderLineType::None;
            let line = |b: &rhwp::model::style::BorderLine| if b.line_type == none { (0, 0, 0) } else { (b.line_type as u8, b.width, bgr(b.color)) };
            let skin = SkinSeen { fill: fill_of(&self.core, c.border_fill_id), lines: Some([0, 1, 2, 3].map(|i| line(&border.borders[i]))), valign: c.vertical_align as u8 };
            Some(CellSeen { width: c.width, skin, paras: c.paragraphs.iter().map(|p| para_seen(&self.core, &self.seeds, p)).collect::<Option<_>>()? })
        };
        Some((para > 0 && p.column_type == ColumnBreakType::Page, table.cells.iter().map(one).collect::<Option<_>>()?))
    }

    /// 자리 `at`의 문단에서 받은 모양이 아닌(꼬리표가 없는) 글자 `n`번째의 모양과, 그 문단에서 스타일이 말하지 않는 값에 화면이 쓰는 것. 꼬리표가
    /// 있으면 `None`.
    pub(crate) fn bare_look(&self, at: &TextPos, n: usize) -> Option<(CharLook, CharLook)> {
        let p = marks::para(&self.core, at)?;
        let id = marks::ids(p).nth(n).or_else(|| p.char_shapes.first().filter(|_| p.text.is_empty()).map(|r| r.char_shape_id))?;
        let cs = self.core.document().doc_info.char_shapes.get(id as usize)?;
        let kind = at.cell.is_empty().then_some(at.para).and_then(|p| self.para_kind(p)).unwrap_or(ParaKind::Body);
        let base = (!is_look(cs)).then(|| build::ids_of(&self.core, kind)).flatten()?.1;
        Some((char_now(&self.core, cs), char_now(&self.core, self.core.document().doc_info.char_shapes.get(base as usize)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::build::{BuildBlock, Extras};
    use super::super::looks::{char_shape, para_shape, Looks};
    use super::*;

    /// `Basics`가 채운 모양은 화면에 입힌 모양을 되읽은 것과 같다: 스타일이 말하는 값과 말하지 않는 값, 지나치게 큰 값까지.
    #[test]
    fn filled_looks_are_what_the_page_wears() {
        let blocks = [BuildBlock::Para { text: "글".into() }];
        let (mut engine, _) = DocEngine::from_looked_blocks(&blocks, &Looks::default(), &Extras::default()).unwrap();
        let basics = engine.basics().unwrap();
        let name = |s: &str| Some(s.to_owned());
        let chars = [
            CharLook::default(),
            CharLook { size: Some(1050), bold: Some(true), underline: true, fonts: (name("한글체"), None), ..CharLook::default() },
            CharLook { size: Some(90_000), italic: Some(true), strike: true, color: Some(0x12_34_56), shade: Some(0xFF_F2_A8), fonts: (None, name("Latin")), ..CharLook::default() },
            CharLook { bold: Some(false), color: Some(0), shade: Some(0xFF_FF_FF), fonts: (name("가"), name("A")), script: -1, ratio: Some(20), spacing: Some(-7), ..CharLook::default() },
            CharLook { size: Some(1), script: 1, ratio: Some(250), spacing: Some(100), ..CharLook::default() },
        ];
        let paras = [
            ParaLook::default(),
            ParaLook { side: Some(Side::Center), left: 700, right: 1_001, indent: -300, above: Some(850), below: Some(1), line: Some(Line::Percent(900)), ..ParaLook::default() },
            ParaLook { side: Some(Side::Right), left: 90_000, line: Some(Line::Fixed(50)), ..ParaLook::default() },
            ParaLook { side: Some(Side::Left), line: Some(Line::AtLeast(1_401)), ..ParaLook::default() },
        ];
        for kind in [ParaKind::Body, ParaKind::Heading(1), ParaKind::Heading(6)] {
            let (pid, cid) = build::ids_of(&engine.core, kind).unwrap();
            for l in &chars {
                let base = engine.core.document().doc_info.char_shapes[cid as usize].clone();
                let worn = char_shape(&mut engine.core, &base, l);
                assert_eq!(char_now(&engine.core, &worn), basics.char(kind, l), "{kind:?} {l:?}");
            }
            for l in &paras {
                let worn = para_shape(&engine.core.document().doc_info.para_shapes[usize::from(pid)].clone(), l, kind);
                engine.core.document_mut().doc_info.para_shapes.push(worn);
                let id = engine.core.document().doc_info.para_shapes.len() as u16 - 1;
                assert_eq!(para_now(&engine.core, id).unwrap(), basics.para(kind, l), "{kind:?} {l:?}");
            }
        }
    }
}
