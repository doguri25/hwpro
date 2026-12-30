//! ODT 문서의 글자·문단 모양을 화면 문서에 입힌다(보이기만 한다. 저장은 원문 바이트를 고쳐서 하므로 여기 것은 파일에 가지 않는다).
//!
//! 원문의 스타일을 푸는 일은 `odt/look.rs`가 하고, 여기서는 그 결과(`Looks`)를 rhwp의 글자 모양·문단 모양으로 옮긴다. 문단의 종류(본문·제목)는
//! 지금까지처럼 모양에서 되읽는데(`build::kind_of`), 받은 문서의 모양은 무엇이든 될 수 있어 크기나 굵기로는 알 수 없다. 그래서 문단
//! 모양에 꼬리표를 단다: 머리(번호·글머리표)가 없는 문단의 수준(`para_level`)은 그려지지 않고 hwpx로 내보냈다 다시 열어도 남는다.
//! 꼬리표는 `TAG + 0`(본문), `TAG + 1`~`TAG + 6`(제목)이다.

use std::collections::{BTreeMap, HashMap};

use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::model::style::{Alignment, BorderLine, BorderLineType, CharShape, Fill, FillType, Font, HeadType, LineSpacingType, ParaShape, SolidFill, UnderlineType};
use rhwp::model::table::{Cell, VerticalAlign};
use rhwp::DocumentCore;

use super::build::{self, ParaKind};
use super::{grid, DocEngine};
use crate::protocol::ErrorCode;

/// 문단 모양 꼬리표의 바탕. 개요·번호 수준(0~10)과 겹치지 않는다.
const TAG: u8 = 100;

/// 글자 모양 꼬리표: 그림자가 없는 글자의 그림자 가로 거리는 그려지지 않는다(마크다운의 표시도 같은 자리를 쓴다, `marks.rs`).
const CHAR_TAG: i8 = -100;

/// 받은 문서의 모양을 옮긴 글자 모양인가. 크기나 굵기가 우연히 앱의 기본 모양과 같아도 그것으로 보지 않는다.
pub(super) fn is_look(cs: &CharShape) -> bool {
    cs.shadow_type == 0 && cs.shadow_offset_x == CHAR_TAG
}

/// 글자 모양 하나. 없는 값은 앱의 기본 모양을 따른다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct CharLook {
    /// 1/100pt.
    pub size: Option<i32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: bool,
    pub strike: bool,
    /// 0xRRGGBB.
    pub color: Option<u32>,
    pub shade: Option<u32>,
    /// (한글 글꼴, 영문 글꼴).
    pub fonts: (Option<String>, Option<String>),
    /// 위(양수)·아래(음수) 첨자.
    pub script: i8,
    /// 장평(%).
    pub ratio: Option<u8>,
    /// 자간(글자 크기의 %).
    pub spacing: Option<i8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Line {
    /// 글자 크기의 %.
    Percent(i32),
    /// 줄 높이(HU).
    Fixed(i32),
    AtLeast(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Center,
    Right,
    Justify,
}

/// 문단 모양 하나. 길이는 HU다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct ParaLook {
    pub side: Option<Side>,
    pub left: i32,
    pub right: i32,
    pub indent: i32,
    pub above: Option<i32>,
    pub below: Option<i32>,
    pub line: Option<Line>,
    /// 문단 바탕(0xRRGGBB).
    pub shade: Option<u32>,
    /// 새 쪽에서 시작한다.
    pub new_page: bool,
}

/// 문단 하나에 입힐 모양: `Looks`의 표 안 번호들.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockLook {
    pub para: usize,
    /// (글자 수, 글자 모양). 비었으면 `rest`만 쓴다.
    pub runs: Vec<(u32, usize)>,
    /// 글이 없는 문단과 구간 뒤의 글자 모양.
    pub rest: usize,
}

/// 칸 하나에 입힐 모양.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CellLook {
    pub paras: Vec<BlockLook>,
    pub skin: Skin,
    pub valign: Option<Valign>,
}

/// 칸의 바탕과 테두리.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Skin {
    /// 0xRRGGBB.
    pub fill: Option<u32>,
    /// 왼쪽, 오른쪽, 위, 아래. 원문이 선을 말하지 않으면 새 표의 기본 선을 둔다.
    pub lines: Option<[Option<Stroke>; 4]>,
}

/// 테두리 선 하나.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Stroke {
    /// 굵기(HU).
    pub width: u32,
    /// 0xRRGGBB.
    pub color: u32,
    pub kind: StrokeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StrokeKind {
    Solid,
    Dash,
    Dot,
    Double,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Valign {
    Middle,
    Bottom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowLook {
    /// 잠긴 덩어리처럼 원문의 모양을 옮기지 않는 문단.
    Plain,
    Para(BlockLook),
    Table(Vec<CellLook>),
}

/// 쪽(HU): 너비, 높이, 왼쪽·오른쪽·위·아래 여백.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageLook {
    pub width: u32,
    pub height: u32,
    pub margins: [u32; 4],
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Looks {
    pub chars: Vec<CharLook>,
    pub paras: Vec<ParaLook>,
    /// 블록마다.
    pub blocks: Vec<FlowLook>,
    /// 본문이 아닌 블록마다, 그 뒤에 새 문단을 두면 저장이 스타일을 잇는 본문 블록(`odt/blocks.rs`의 `nearest_body`).
    pub beside: Vec<Option<usize>>,
    pub page: Option<PageLook>,
}

/// 문단 모양의 꼬리표가 말하는 종류. 꼬리표가 없으면 None.
pub(super) fn tagged(ps: &ParaShape) -> Option<ParaKind> {
    if ps.head_type != HeadType::None {
        return None;
    }
    match ps.para_level.checked_sub(TAG)? {
        0 => Some(ParaKind::Body),
        n @ 1..=6 => Some(ParaKind::Heading(n)),
        _ => None,
    }
}

/// 새 `kind` 문단이 따를 모양: 앞에서, 없으면 뒤에서 가장 가까운 그 종류의 문단의 (문단 모양, 글자 모양). 받은 모양을 입힌 문서가 아니거나 그런
/// 문단이 없으면 None.
pub(super) fn nearest(core: &DocumentCore, section: usize, para: usize, kind: ParaKind) -> Option<(u16, u32)> {
    let paras = &core.document().sections.get(section)?.paragraphs;
    let shapes = &core.document().doc_info.para_shapes;
    let is = |p: &&Paragraph| {
        shapes.get(usize::from(p.para_shape_id)).and_then(tagged) == Some(kind) && !p.controls.iter().any(|c| matches!(c, Control::Table(_)))
    };
    let p = paras.get(..para)?.iter().rev().find(is).or_else(|| paras.get(para + 1..)?.iter().find(is))?;
    Some((p.para_shape_id, p.char_shapes.last()?.char_shape_id))
}

/// 만든 모양들의 id: (종류마다의 바탕, `Looks`의 번호) → 문서의 모양 번호.
pub(super) struct Dress<'a> {
    looks: &'a Looks,
    chars: HashMap<(ParaKind, usize), u32>,
    paras: HashMap<(ParaKind, usize), u16>,
    skins: HashMap<(u16, Skin), u16>,
    seeds: &'a mut Seeds,
}

/// 새 칸과 새 문단이 닮을 모양.
#[derive(Debug, Clone, Default)]
pub(super) struct Seeds {
    /// 표(최상위 문단의 원본 번호)마다 원본 칸들의 모양.
    cells: BTreeMap<u32, Vec<Seed>>,
    /// 본문이 아닌 원본 문단마다, 그 뒤의 새 본문 문단의 (문단 모양, 글자 모양).
    beside: BTreeMap<u32, (u16, u32)>,
}

/// 새 칸이 닮을 원본 칸 하나.
#[derive(Debug, Clone, Copy)]
pub(super) struct Seed {
    row: u16,
    /// 첫 문단의 문단 모양과, 그 문단 스타일의 글자 모양(글을 감싼 모양은 잇지 않는다. 저장본의 새 칸도 그렇다).
    para: u16,
    char: u32,
    fill: u16,
    valign: VerticalAlign,
}

fn bgr(rgb: u32) -> u32 {
    (rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16 & 0xFF
}

/// 글꼴 `name`의 번호. 없으면 글꼴 표에 더한다.
fn face(core: &mut DocumentCore, lang: usize, name: &str) -> Option<u16> {
    let faces = core.document_mut().doc_info.font_faces.get_mut(lang)?;
    if let Some(i) = faces.iter().position(|f| f.name == name) {
        return u16::try_from(i).ok();
    }
    faces.push(Font { name: name.to_owned(), alt_type: 1, ..Font::default() });
    u16::try_from(faces.len() - 1).ok()
}

/// `kind`의 기본 글자 모양 `base`에 `l`을 입힌 것.
fn char_shape(core: &mut DocumentCore, base: &CharShape, l: &CharLook) -> CharShape {
    let mut cs = CharShape { raw_data: None, shadow_type: 0, shadow_offset_x: CHAR_TAG, ..base.clone() };
    if let Some(s) = l.size {
        cs.base_size = s.clamp(100, 40_960);
    }
    cs.bold = l.bold.unwrap_or(cs.bold);
    cs.italic = l.italic.unwrap_or(cs.italic);
    cs.strikethrough = l.strike;
    let color = l.color.map_or(cs.text_color, bgr);
    cs.text_color = color;
    if l.underline {
        cs.underline_type = UnderlineType::Bottom;
        cs.underline_color = color;
    }
    if l.strike {
        cs.strike_color = color;
    }
    if let Some(c) = l.shade {
        cs.shade_color = bgr(c);
    }
    cs.superscript = l.script > 0;
    cs.subscript = l.script < 0;
    if let Some(r) = l.ratio {
        cs.ratios = [r.clamp(50, 200); 7];
    }
    if let Some(s) = l.spacing {
        cs.spacings = [s.clamp(-50, 50); 7];
    }
    // 언어 1은 영문이고 나머지는 한글 글꼴을 따른다.
    let (asian, latin) = &l.fonts;
    for (lang, slot) in cs.font_ids.iter_mut().enumerate() {
        let name = if lang == 1 { latin.as_ref().or(asian.as_ref()) } else { asian.as_ref().or(latin.as_ref()) };
        if let Some(id) = name.and_then(|n| face(core, lang, n)) {
            *slot = id;
        }
    }
    cs
}

fn para_shape(base: &ParaShape, l: &ParaLook, kind: ParaKind) -> ParaShape {
    // rhwp의 문단 여백과 간격은 HU의 두 배로 적는다.
    let twice = |v: i32| v.clamp(-60_000, 60_000) * 2;
    let mut ps = ParaShape { raw_data: None, ..base.clone() };
    (ps.margin_left, ps.margin_right, ps.indent) = (twice(l.left), twice(l.right), twice(l.indent));
    ps.spacing_before = l.above.map_or(ps.spacing_before, twice);
    ps.spacing_after = l.below.map_or(ps.spacing_after, twice);
    if let Some(s) = l.side {
        ps.alignment = match s {
            Side::Left => Alignment::Left,
            Side::Center => Alignment::Center,
            Side::Right => Alignment::Right,
            Side::Justify => Alignment::Justify,
        };
    }
    if let Some(line) = l.line {
        let (t, v) = match line {
            Line::Percent(v) => (LineSpacingType::Percent, v.clamp(50, 500)),
            Line::Fixed(v) => (LineSpacingType::Fixed, twice(v.max(100))),
            Line::AtLeast(v) => (LineSpacingType::Minimum, twice(v.max(100))),
        };
        ps.line_spacing_type = t;
        ps.line_spacing = v;
        ps.line_spacing_v2 = v as u32;
    }
    ps.para_level = TAG + if let ParaKind::Heading(n) = kind { n } else { 0 };
    ps
}

impl<'a> Dress<'a> {
    pub fn new(looks: &'a Looks, seeds: &'a mut Seeds) -> Dress<'a> {
        Dress { looks, chars: HashMap::new(), paras: HashMap::new(), skins: HashMap::new(), seeds }
    }

    /// 블록 `i`의 모양.
    pub fn block(&self, i: usize) -> Option<&'a FlowLook> {
        self.looks.blocks.get(i)
    }

    /// 쪽 크기와 여백. 짓기 전에 부른다.
    pub fn page(&self, core: &mut DocumentCore) -> Result<(), ErrorCode> {
        let Some(p) = self.looks.page else { return Ok(()) };
        let [left, right, top, bottom] = p.margins;
        let json = serde_json::json!({
            "width": p.width, "height": p.height, "landscape": false,
            "marginLeft": left, "marginRight": right, "marginTop": top, "marginBottom": bottom, "marginHeader": 0, "marginFooter": 0,
        });
        core.set_page_def_native(0, &json.to_string()).map(drop).map_err(build::fail)
    }

    fn char_id(&mut self, core: &mut DocumentCore, kind: ParaKind, i: usize) -> Result<u32, ErrorCode> {
        if let Some(id) = self.chars.get(&(kind, i)) {
            return Ok(*id);
        }
        let look = self.looks.chars.get(i).ok_or(ErrorCode::EditFailed)?;
        let (_, base) = build::ids_of(core, kind).ok_or(ErrorCode::EditFailed)?;
        let base = core.document().doc_info.char_shapes[base as usize].clone();
        let cs = char_shape(core, &base, look);
        let shapes = &mut core.document_mut().doc_info.char_shapes;
        shapes.push(cs);
        let id = u32::try_from(shapes.len() - 1).map_err(|_| ErrorCode::TooLarge)?;
        self.chars.insert((kind, i), id);
        Ok(id)
    }

    fn para_id(&mut self, core: &mut DocumentCore, kind: ParaKind, i: usize) -> Result<u16, ErrorCode> {
        if let Some(id) = self.paras.get(&(kind, i)) {
            return Ok(*id);
        }
        let look = self.looks.paras.get(i).ok_or(ErrorCode::EditFailed)?;
        let (base, _) = build::ids_of(core, kind).ok_or(ErrorCode::EditFailed)?;
        let mut ps = para_shape(&core.document().doc_info.para_shapes[usize::from(base)], look, kind);
        if look.shade.is_some() {
            // 바탕만 칠하고 선은 긋지 않는다.
            let skin = Skin { fill: look.shade, lines: Some([None; 4]) };
            ps.border_fill_id = self.skin(core, ps.border_fill_id.max(1), &skin).ok_or(ErrorCode::EditFailed)?;
        }
        let shapes = &mut core.document_mut().doc_info.para_shapes;
        shapes.push(ps);
        let id = u16::try_from(shapes.len() - 1).map_err(|_| ErrorCode::TooLarge)?;
        self.paras.insert((kind, i), id);
        Ok(id)
    }

    /// 글을 넣은 문단 하나의 모양(모형만. 줄을 다시 재는 것은 부르는 쪽). `kind`는 문단의 종류다.
    fn shapes(&mut self, core: &mut DocumentCore, kind: ParaKind, l: &BlockLook, offsets: &[u32]) -> Result<(u16, Vec<CharShapeRef>), ErrorCode> {
        let rest = self.char_id(core, kind, l.rest)?;
        let mut refs: Vec<CharShapeRef> = Vec::new();
        let mut at = 0usize;
        for (n, look) in &l.runs {
            let Some(start) = offsets.get(at) else { break };
            let id = self.char_id(core, kind, *look)?;
            if refs.last().is_none_or(|r| r.char_shape_id != id) {
                refs.push(CharShapeRef { start_pos: if at == 0 { 0 } else { *start }, char_shape_id: id });
            }
            at += *n as usize;
        }
        if refs.is_empty() {
            refs.push(CharShapeRef { start_pos: 0, char_shape_id: rest });
        }
        Ok((self.para_id(core, kind, l.para)?, refs))
    }

    /// 최상위 문단 `para`에 입힌다.
    pub fn body(&mut self, core: &mut DocumentCore, para: usize, kind: ParaKind, l: &BlockLook) -> Result<(), ErrorCode> {
        let offsets = core.document().sections[0].paragraphs[para].char_offsets.clone();
        let (pid, refs) = self.shapes(core, kind, l, &offsets)?;
        let new_page = self.looks.paras[l.para].new_page && para > 0;
        let p = &mut core.document_mut().sections[0].paragraphs[para];
        (p.para_shape_id, p.char_shapes) = (pid, refs);
        if new_page {
            p.column_type = rhwp::model::paragraph::ColumnBreakType::Page;
        }
        Ok(())
    }

    /// 테두리·배경 `was`를 `s`로 바꾼 것의 id(번호는 1부터다).
    fn skin(&mut self, core: &mut DocumentCore, was: u16, s: &Skin) -> Option<u16> {
        if let Some(id) = self.skins.get(&(was, s.clone())) {
            return Some(*id);
        }
        let fills = &mut core.document_mut().doc_info.border_fills;
        let mut new = fills.get(usize::from(was).checked_sub(1)?)?.clone();
        new.raw_data = None;
        if let Some(c) = s.fill {
            new.fill = Fill { fill_type: FillType::Solid, solid: Some(SolidFill { background_color: bgr(c), pattern_type: -1, ..SolidFill::default() }), ..Fill::default() };
        }
        if let Some(lines) = s.lines {
            new.borders = lines.map(|l| match l {
                None => BorderLine { line_type: BorderLineType::None, width: 0, color: 0 },
                Some(l) => BorderLine { line_type: line_type(l.kind), width: width_index(l.width), color: bgr(l.color) },
            });
        }
        fills.push(new);
        let id = u16::try_from(fills.len()).ok()?;
        self.skins.insert((was, s.clone()), id);
        Some(id)
    }

    /// 지은 표(문단 `para`의 컨트롤 `control`)의 칸들에 입힌다. 칸 안에서는 종류가 늘 본문이다.
    pub fn table(&mut self, core: &mut DocumentCore, para: usize, control: usize, cells: &[CellLook]) -> Result<(), ErrorCode> {
        let mut seeds = Vec::with_capacity(cells.len());
        for (i, l) in cells.iter().enumerate() {
            for (k, look) in l.paras.iter().enumerate() {
                let Some(offsets) = cell_para(core, para, control, i, k).map(|p| p.char_offsets.clone()) else { break };
                let (pid, refs) = self.shapes(core, ParaKind::Body, look, &offsets)?;
                if let Some(p) = cell_para(core, para, control, i, k) {
                    (p.para_shape_id, p.char_shapes) = (pid, refs);
                }
            }
            if l.skin != Skin::default() {
                let Some(was) = cell(core, para, control, i).map(|c| c.border_fill_id) else { break };
                let id = self.skin(core, was, &l.skin).ok_or(ErrorCode::EditFailed)?;
                if let Some(c) = cell(core, para, control, i) {
                    c.border_fill_id = id;
                }
            }
            if let (Some(v), Some(c)) = (l.valign, cell(core, para, control, i)) {
                c.vertical_align = if v == Valign::Middle { VerticalAlign::Center } else { VerticalAlign::Bottom };
            }
            let rest = l.paras.first().map(|p| self.char_id(core, ParaKind::Body, p.rest)).transpose()?;
            if let Some(c) = cell(core, para, control, i) {
                let (pid, cid) = c.paragraphs.first().map_or((0, 0), |p| (p.para_shape_id, p.char_shapes.first().map_or(0, |r| r.char_shape_id)));
                seeds.push(Seed { row: c.row, para: pid, char: rest.unwrap_or(cid), fill: c.border_fill_id, valign: c.vertical_align });
            }
        }
        self.seeds.cells.insert(para as u32, seeds);
        Ok(())
    }

    /// 본문이 아닌 문단 뒤에 올 새 문단의 모양을 적어 둔다.
    pub fn beside(&mut self, core: &mut DocumentCore) -> Result<(), ErrorCode> {
        for (block, near) in self.looks.beside.iter().enumerate() {
            let Some(FlowLook::Para(l)) = near.and_then(|n| self.looks.blocks.get(n)) else { continue };
            let ids = (self.para_id(core, ParaKind::Body, l.para)?, self.char_id(core, ParaKind::Body, l.rest)?);
            self.seeds.beside.insert(block as u32, ids);
        }
        Ok(())
    }
}

impl DocEngine {
    pub(super) fn set_seeds(&mut self, seeds: Seeds) {
        self.seeds = seeds;
        self.looked = true;
    }

    /// 줄과 칸을 넣은 ODT 표의 새 칸을 이웃 칸처럼 보이게 한다. 배치가 끝나기 전에 부른다. rhwp는 다른 칸을 본뜨므로 저장본과 어긋날 수 있다.
    fn dress_new_cells(&mut self) -> bool {
        let mut changed = false;
        if self.seeds.cells.is_empty() || !self.journal.any_regridded() {
            return changed;
        }
        let n = self.core.document().sections.first().map_or(0, |s| s.paragraphs.len() as u32);
        for p in 0..n {
            let Ok(Some(block)) = self.orig_para(0, p) else { continue };
            let Some(seeds) = self.seeds.cells.get(&block) else { continue };
            let Some((control, rows, _, spots)) = self.grid_now(p, block) else { continue };
            if !self.journal.regridded(0, block, control) {
                continue;
            }
            let from = |c: &super::build_table::GridSpot| c.1.map(|i| i as usize).filter(|i| *i < seeds.len());
            let lines = grid::lineage(rows.into(), spots.iter().filter_map(|c| Some((c.0[0].into(), seeds[from(c)?].row.into()))));
            let old = || spots.iter().filter_map(|c| Some(((c.0[0], c.0[1]), from(c)?)));
            let new = spots.iter().enumerate().filter(|(_, c)| c.1.is_none());
            let want: Vec<(usize, Seed)> = new
                .filter_map(|(i, c)| Some((i, seeds[grid::model(lines[usize::from(c.0[0])].is_none(), (c.0[0], c.0[1]), old())?])))
                .collect();
            for (i, s) in want {
                let Some(c) = cell(&mut self.core, p as usize, control as usize, i) else { continue };
                let refs = vec![CharShapeRef { start_pos: 0, char_shape_id: s.char }];
                let same = c.border_fill_id == s.fill && c.vertical_align == s.valign;
                if same && c.paragraphs.iter().all(|p| p.para_shape_id == s.para && matches!(p.char_shapes.as_slice(), [r] if r.char_shape_id == s.char)) {
                    continue;
                }
                (c.border_fill_id, c.vertical_align) = (s.fill, s.valign);
                for p in &mut c.paragraphs {
                    (p.para_shape_id, p.char_shapes) = (s.para, refs.clone());
                }
                changed = true;
            }
        }
        changed
    }

    /// 표 아래에서 시작한 새 문단은 표를 품은 문단의 모양(앱의 기본 모양)을 이어받는다. 저장본은 가까운 본문의 스타일이므로 화면도 그렇게 둔다.
    /// 제목 뒤의 빈 본문도 그렇다.
    fn dress_new_paras(&mut self) -> bool {
        if !self.looked {
            return false;
        }
        let n = self.core.document().sections.first().map_or(0, |s| s.paragraphs.len());
        let mut changed = false;
        let mut above = None;
        for p in 0..n {
            if let Ok(Some(block)) = self.orig_para(0, p as u32) {
                above = self.seeds.beside.get(&block).copied();
                continue;
            }
            let doc = self.core.document();
            let para = &doc.sections[0].paragraphs[p];
            let kind = doc.doc_info.para_shapes.get(usize::from(para.para_shape_id)).map(tagged);
            let plain = kind == Some(None) || (kind == Some(Some(ParaKind::Body)) && para.text.is_empty() && above.is_some());
            let table = para.controls.iter().any(|c| matches!(c, Control::Table(_)));
            let Some((pid, cid)) = (plain && !table).then(|| above.or_else(|| nearest(&self.core, 0, p, ParaKind::Body))).flatten() else { continue };
            if para.para_shape_id == pid && matches!(para.char_shapes.as_slice(), [r] if r.char_shape_id == cid) {
                continue;
            }
            let para = &mut self.core.document_mut().sections[0].paragraphs[p];
            (para.para_shape_id, para.char_shapes) = (pid, vec![CharShapeRef { start_pos: 0, char_shape_id: cid }]);
            changed = true;
        }
        changed
    }

    /// 새 칸과 새 문단을 저장본이 보일 모양으로 둔다. 배치가 끝나기 전에 부른다.
    pub(super) fn dress_new(&mut self) {
        let cells = self.dress_new_cells();
        if self.dress_new_paras() || cells {
            if let Err(e) = self.core.refresh_section_native(0) {
                eprintln!("빛글: 새 칸 모양 맞추기 실패: {e}");
            }
        }
    }
}

fn line_type(k: StrokeKind) -> BorderLineType {
    match k {
        StrokeKind::Solid => BorderLineType::Solid,
        StrokeKind::Dash => BorderLineType::Dash,
        StrokeKind::Dot => BorderLineType::Dot,
        StrokeKind::Double => BorderLineType::Double,
    }
}

/// 굵기에 가장 가까운 한글의 선 굵기 번호(0.1mm부터 5mm까지).
fn width_index(hu: u32) -> u8 {
    const MM100: [i64; 16] = [10, 12, 15, 20, 25, 30, 40, 50, 60, 70, 100, 150, 200, 300, 400, 500];
    let want = i64::from(hu) * 2540 / 7200;
    (0u8..).zip(MM100).min_by_key(|(_, w)| (w - want).abs()).map_or(0, |(i, _)| i)
}

fn cell(core: &mut DocumentCore, para: usize, control: usize, at: usize) -> Option<&mut Cell> {
    match core.document_mut().sections[0].paragraphs[para].controls.get_mut(control)? {
        Control::Table(t) => t.cells.get_mut(at),
        _ => None,
    }
}

fn cell_para(core: &mut DocumentCore, para: usize, control: usize, i: usize, at: usize) -> Option<&mut Paragraph> {
    cell(core, para, control, i)?.paragraphs.get_mut(at)
}
