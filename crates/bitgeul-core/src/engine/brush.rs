//! 서식을 그대로 옮기기(`doc_copy_format`, `EditCmd::PasteFormat`).
//!
//! 값을 읽어 다시 보내는 길(`doc_format` → `FormatChars`·`FormatParas`)은 화면이 아는 값만 옮긴다: 한글 글꼴 이름 하나, 첫 언어의
//! 자간·장평, 글머리표가 있는지 없는지. 여기서는 한 자리의 글자 모양과 문단 모양을 통째로 기억했다가([`Brush`]) 범위에 입힌다. 일곱
//! 언어의 글꼴과 자간·장평, 글머리표·번호의 모양과 수준, 탭, 테두리까지 본보기와 같아진다.
//!
//! - **번호를 다시 찾는다.** 기억한 번호가 지금도 그 모양을 가리키면 그것을 쓴다(새 모양을 만들지 않는다). 표 명령의 되돌리기는
//!   모양 표를 옛 크기로 줄이므로 같은 번호가 나중에 다른 모양일 수 있다. 그래서 쓸 때마다 모양의 뜻(글꼴 이름, 테두리·탭·머리
//!   정의까지)을 견주고, 다르면 표에서 같은 모양을 찾는다. 다시 하기도 같은 길이다(기록은 번호가 아니라 [`Brush`]를 지닌다).
//! - **다른 문서**(또는 모양이 사라진 문서)에서는 값으로 짓는다. 글꼴은 언어마다 그 문서에 같은 이름이 있으면 맞추고, 글머리표·번호,
//!   탭, 테두리는 같은 정의가 있으면 가리킨다. 없는 것은 대상의 것을 그대로 두고 무엇을 뺐는지 알린다([`Brush::missing`]). 정의를
//!   새로 만들지 않는다: 저장이 문서 머리에 끼울 수 있는 것은 모양뿐이다. 개요 번호와 그림(글머리표, 배경)은 뜻이 문서마다 달라
//!   옮기지 않는다. 보이지 않는 값(꺼진 밑줄·취소선·그림자의 색과 자리)도 옮기지 않는다.
//! - **줄은 달라져야 할 때만 다시 잰다.** 받은 파일의 줄은 한컴이 잰 값이다. 글의 폭이나 높이를 바꾸지 않는 모양이면 번호만 바꾸고
//!   줄은 그대로 둔다. 판단은 rhwp와 같고(`char_shape_mods_affect_text_flow`, `cell_para_shape_affects_vpos`), rhwp가 줄을 잴 때 쓰는
//!   '한 줄로 입력', 공백 최소값, (탭이 든 글의) 탭 자리, 글꼴에 어울리는 빈칸을 더한다. 세로 정렬은 줄 나눔을 바꾸지 않으므로 줄마다의
//!   기준선만 고쳐 적는다.
//! - 글이 없는 문단에는 이어 칠 글의 모양(문단 끝 모양)을 입힌다.
//! - 스타일은 바꾸지 않는다: 스타일은 글의 구실(제목, 본문)이고 옮기려는 것은 보이는 모양이다.

use std::collections::HashMap;
use std::sync::Arc;

use rhwp::model::document::DocInfo;
use rhwp::model::paragraph::{CharShapeRef, LineSeg, Paragraph};
use rhwp::model::style::{
    Alignment, BorderFill, BorderLine, BorderLineType, Bullet, CenterLine, CharShape, CharShapeMods, DiagonalLine, Fill, FillType, HeadType, Numbering,
    ParaShape, ParaShapeMods, SolidFill, TabDef, UnderlineType, PARA_ATTR2_LINE_WRAP_MASK,
};
use rhwp::DocumentCore;

use super::caret::{cmp_pos, same_container};
use super::error::EngineError;
use super::format::{self, Job, Target};
use super::{deco, format_state, zone_edit, DocEngine};
use crate::protocol::{EditCmd, ErrorCode, LeftOut, TextPos};

/// 기억한 모양 하나. 화면에는 가지 않는다(`EditCmd::PasteFormat`의 숨은 값).
#[derive(Debug, Clone)]
pub struct Brush {
    look: Arc<Look>,
    /// 본보기를 뜬 그 문서에 입히는가.
    here: bool,
}

impl PartialEq for Brush {
    fn eq(&self, o: &Self) -> bool {
        self.here == o.here && Arc::ptr_eq(&self.look, &o.look)
    }
}

impl Eq for Brush {}

#[derive(Debug)]
struct Look {
    char_id: u32,
    para_id: u16,
    chars: CharShape,
    /// 언어마다의 글꼴 이름. 글꼴 표 밖을 가리키면 `None`.
    fonts: [Option<String>; 7],
    char_border: Option<BorderFill>,
    paras: ParaShape,
    para_border: Option<BorderFill>,
    tabs: Option<TabDef>,
    head: Head,
    /// 같은 탭 정의가 문서에 없으면 새로 덧붙이는가(차례만. 저장이 받는다: `preserve/hwpx_header.rs`).
    mint_tabs: bool,
}

/// 문단 머리와 그 정의.
#[derive(Debug, Clone)]
enum Head {
    None,
    Outline,
    Bullet(Bullet),
    Number(Box<Numbering>),
    /// 정의가 없는 번호를 가리킨다.
    Lost(HeadType, u16),
}

fn font_names(info: &DocInfo, s: &CharShape) -> [Option<String>; 7] {
    std::array::from_fn(|l| info.font_faces.get(l)?.get(usize::from(s.font_ids[l])).map(|f| f.name.clone()))
}

/// 1부터 세는 번호가 가리키는 정의(0은 없음).
fn from_one<T>(list: &[T], id: u16) -> Option<&T> {
    list.get(usize::from(id).checked_sub(1)?)
}

fn head_of(info: &DocInfo, s: &ParaShape) -> Head {
    let id = s.numbering_id;
    match s.head_type {
        HeadType::None => Some(Head::None),
        HeadType::Outline => Some(Head::Outline),
        HeadType::Bullet => from_one(&info.bullets, id).cloned().map(Head::Bullet),
        HeadType::Number => from_one(&info.numberings, id).cloned().map(Box::new).map(Head::Number),
    }
    .unwrap_or(Head::Lost(s.head_type, id))
}

/// 공백 최소값과 편집 용지의 줄 격자 맞춤(문단 모양 속성의 9~15, 8). rhwp `ParaShapeMods`에는 자리가 없다.
const CONDENSE: u32 = 0x7f << 9;
const GRID: u32 = 1 << 8;

/// 대각선을 켜는 비트(HWP 테두리·배경 속성의 2~4, 5~7).
const DIAGONAL: u16 = 0b1111_1100;
/// 대각선의 꺾임과 방향(8~12). 대각선이 켜졌을 때만 뜻이 있다.
const BENT: u16 = 0x1f << 8;

/// 무늬를 그리는가.
fn patterned(s: &SolidFill) -> bool {
    (0..=5).contains(&s.pattern_type)
}

/// 아무것도 칠하지 않는 채우기인가. rhwp는 한 가지 배경 없음(면색 없음, 무늬 없음)을 hwp에서는 `Solid`로, hwpx에서는 `None`으로 읽는다.
fn unfilled(f: &Fill) -> bool {
    let hollow = |s: &SolidFill| s.background_color == u32::MAX && !patterned(s);
    f.fill_type == FillType::None || (f.fill_type == FillType::Solid && f.solid.as_ref().is_none_or(hollow))
}

/// 보이는 것만 남긴 정의: 긋지 않은 선(대각선도)의 굵기·색과 그리지 않는 무늬의 색은 파일마다 다르다.
fn seen(b: &BorderFill) -> BorderFill {
    let line = |l: BorderLine| if l.line_type == BorderLineType::None { BorderLine { line_type: l.line_type, ..BorderLine::default() } } else { l };
    let mut fill = if unfilled(&b.fill) { Fill::default() } else { b.fill.clone() };
    if let Some(s) = fill.solid.as_mut().filter(|s| !patterned(s)) {
        (s.pattern_type, s.pattern_color) = (-1, 0);
    }
    // 가운데 선과 칸을 나누는 선도 대각선의 굵기와 색으로 긋는다.
    let drawn = b.attr & DIAGONAL != 0 || b.center_line != CenterLine::None || b.break_cell_separate_line;
    let (attr, diagonal) = if drawn { (b.attr, b.diagonal) } else { (b.attr & !BENT, DiagonalLine::default()) };
    BorderFill { raw_data: None, borders: b.borders.map(line), fill, attr, diagonal, ..b.clone() }
}

/// 아무것도 그리지 않는 정의인가.
fn blank(b: Option<&BorderFill>) -> bool {
    b.is_none_or(|b| {
        b.borders.iter().all(|l| l.line_type == BorderLineType::None)
            && unfilled(&b.fill)
            && b.center_line == CenterLine::None
            && b.attr & DIAGONAL == 0
    })
}

fn same_border(a: Option<&BorderFill>, b: Option<&BorderFill>, here: bool) -> bool {
    if blank(a) && blank(b) {
        return true;
    }
    // 배경 그림은 문서 안의 그림 번호다.
    let ours = |b: &BorderFill| here || b.fill.image.is_none();
    matches!((a, b), (Some(a), Some(b)) if ours(a) && ours(b) && seen(a) == seen(b))
}

fn same_tabs(a: Option<&TabDef>, b: Option<&TabDef>) -> bool {
    let none = |t: Option<&TabDef>| t.is_none_or(|t| t.tabs.is_empty() && !t.auto_tab_left && !t.auto_tab_right);
    a == b || (none(a) && none(b))
}

/// 머리 글자의 글자 모양은 같은 문서일 때만 견준다(번호의 뜻이 문서마다 다르다. 다른 문서의 글머리표는 그 문서가 꾸민 대로 둔다).
fn same_head(a: &Head, b: &Head, here: bool) -> bool {
    match (a, b) {
        (Head::None, Head::None) => true,
        // 개요 번호의 꼴은 구역이 정한다.
        (Head::Outline, Head::Outline) => here,
        (Head::Bullet(a), Head::Bullet(b)) => {
            let picture = a.image_bullet != 0 || b.image_bullet != 0;
            (a.bullet_char, a.check_bullet_char, a.attr, a.width_adjust, a.text_distance)
                == (b.bullet_char, b.check_bullet_char, b.attr, b.width_adjust, b.text_distance)
                && (!picture || (here && (a.image_bullet, a.image_data) == (b.image_bullet, b.image_data)))
                && (!here || a.char_shape_id == b.char_shape_id)
        }
        (Head::Number(a), Head::Number(b)) => {
            (a.start_number, &a.level_start_numbers, &a.level_formats) == (b.start_number, &b.level_start_numbers, &b.level_formats)
                && a.heads.iter().zip(&b.heads).all(|(a, b)| {
                    (a.attr, a.width_adjust, a.text_distance, a.number_format) == (b.attr, b.width_adjust, b.text_distance, b.number_format)
                        && (!here || a.char_shape_id == b.char_shape_id)
                })
        }
        (Head::Lost(a, i), Head::Lost(b, j)) => here && (a, i) == (b, j),
        _ => false,
    }
}

/// `own`이 맞으면 그것을, 아니면 `ids`에서 처음 맞는 것.
fn pick<T: Copy>(own: T, ids: impl Iterator<Item = T>, same: impl Fn(T) -> bool) -> Option<T> {
    std::iter::once(own).chain(ids).find(|&i| same(i))
}

/// `list`에서 `new`와 같은 것의 번호. 없으면 끝에 덧붙이고 표가 바뀌었다고 적는다(rhwp `find_or_create_char_shape`와 같다).
fn place<T: PartialEq>(list: &mut Vec<T>, dirty: &mut bool, new: T) -> usize {
    list.iter().position(|x| *x == new).unwrap_or_else(|| {
        *dirty = true;
        list.push(new);
        list.len() - 1
    })
}

/// 문단 하나에 입힐 것. `flow`면 줄을 다시 잰다.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Stroke {
    /// 글자 `[s, e)`마다의 글자 모양 번호(비지 않음, 앞에서부터). 글이 없는 문단은 `(0, 0)` 하나다.
    Chars { pieces: Vec<(u32, u32, u32)>, flow: bool },
    /// 문단의 모양 구간 전부(`deco.rs`). 줄은 그대로다.
    Deco(deco::Refs),
    /// `wrap`: 줄을 나누는 방식만 달라 줄을 다시 잰다(rhwp가 겹친 표의 칸에서는 재지 않는다). `indent`: 들여쓰기가 바뀌면 새 값.
    /// `marker`: 문단 머리가 바뀐다. `point`: 세로 정렬이 바뀌면 새 값.
    Para { id: u16, flow: bool, wrap: bool, indent: Option<i32>, marker: bool, point: Option<u32> },
}

impl Stroke {
    pub(super) fn flows(&self) -> bool {
        match self {
            Stroke::Chars { flow, .. } | Stroke::Para { flow, .. } => *flow,
            Stroke::Deco(_) => false,
        }
    }

    /// 모형의 번호만 바꾼다. 줄은 부르는 쪽이 잰다(rhwp `set_para_shape_id_native`가 줄을 재기 전에 하는 일과 같다).
    pub(super) fn put(&self, p: &mut Paragraph) {
        match self {
            Stroke::Chars { pieces, .. } => {
                for &(s, e, id) in pieces {
                    p.apply_char_shape_range(s as usize, e as usize, id);
                }
            }
            Stroke::Deco(refs) => p.char_shapes = refs.iter().map(|&(start_pos, char_shape_id)| CharShapeRef { start_pos, char_shape_id }).collect(),
            Stroke::Para { id, indent, marker, point, .. } => {
                p.para_shape_id = *id;
                if let Some(indent) = indent {
                    for (i, l) in p.line_segs.iter_mut().enumerate() {
                        let on = if i == 0 { *indent > 0 } else { *indent < 0 };
                        l.tag = if on { l.tag | LineSeg::TAG_INDENTATION } else { l.tag & !LineSeg::TAG_INDENTATION };
                    }
                }
                if let Some(point) = point {
                    for l in &mut p.line_segs {
                        l.baseline_distance = baseline(*point, l);
                    }
                }
                if *marker {
                    p.invalidate_layout_inputs();
                }
            }
        }
    }
}

/// 글자 모양을 바꾸면 줄이 달라지는가(rhwp `char_shape_mods_affect_text_flow`와 같은 값들에, 빈칸의 너비를 바꾸는 '글꼴에 어울리는
/// 빈칸'을 더한 것).
fn char_flows(a: &CharShape, b: &CharShape) -> bool {
    (a.base_size, a.font_ids, a.ratios, a.spacings) != (b.base_size, b.font_ids, b.ratios, b.spacings)
        || (a.relative_sizes, a.char_offsets) != (b.relative_sizes, b.char_offsets)
        || a.use_font_space != b.use_font_space
}

fn marker_changed(a: &ParaShape, b: &ParaShape) -> bool {
    (a.head_type, a.numbering_id, a.para_level) != (b.head_type, b.numbering_id, b.para_level)
}

/// 줄나눔 단위(영어 0~2, 한글 0~1). hwpx는 영어 단위를 원문 글로 지닌다.
fn break_units(s: &ParaShape) -> (u8, u8) {
    let latin = match s.break_latin_word.as_deref() {
        Some("HYPHENATION") => 1,
        Some("BREAK_WORD") => 2,
        Some(_) => 0,
        None => ((s.attr1 >> 5) & 3) as u8,
    };
    (latin, ((s.attr1 >> 7) & 1) as u8)
}

/// 문단 `p`의 줄을 나누는 방식(한 줄로 입력, 공백 최소값, 글에 탭이 있으면 탭 자리)이 달라지는가. 줄의 기준선을 되찾을 길이 다시 재는
/// 것뿐일 때도 그렇다: 세로 정렬이 글꼴 기준으로 돌아가고 줄에 개체가 있을 수 있는 문단.
fn wraps(info: &DocInfo, p: &Paragraph, a: &ParaShape, b: &ParaShape) -> bool {
    let single = |s: &ParaShape| s.attr2 & PARA_ATTR2_LINE_WRAP_MASK == 1;
    let tabs = |s: &ParaShape| info.tab_defs.get(usize::from(s.tab_def_id));
    single(a) != single(b)
        || (a.attr1 ^ b.attr1) & CONDENSE != 0
        || (p.text.contains('\t') && !same_tabs(tabs(a), tabs(b)))
        || (point_of(a) != 0 && point_of(b) == 0 && !p.controls.is_empty())
}

/// 세로 정렬(0 글꼴 기준, 1 위, 2 가운데, 3 아래).
fn point_of(s: &ParaShape) -> u32 {
    (s.attr1 >> 20) & 3
}

/// 세로 정렬이 `point`인 줄의 기준선 자리. rhwp가 줄을 잰 뒤 적는 값과 같다(`baseline_distance_hwp`,
/// `publish_vertical_alignment_baselines`).
fn baseline(point: u32, l: &LineSeg) -> i32 {
    match point {
        0 => (f64::from(l.line_height) * 0.85).round() as i32,
        1 => 0,
        2 => l.text_height / 2,
        _ => l.text_height,
    }
}

/// 문단 모양을 바꾸면 줄이나 그 자리가 달라지는가(rhwp `cell_para_shape_affects_vpos`와 같은 값들).
fn para_flows(a: &ParaShape, b: &ParaShape) -> bool {
    marker_changed(a, b)
        || (a.line_spacing, a.line_spacing_type) != (b.line_spacing, b.line_spacing_type)
        || (a.margin_left, a.margin_right, a.indent) != (b.margin_left, b.margin_right, b.indent)
        || (a.spacing_before, a.spacing_after) != (b.spacing_before, b.spacing_after)
        || break_units(a) != break_units(b)
}

/// 글자 `[s, e)`의 모양 구간 `(처음, 끝, 번호)`. 글이 없는 문단이면 문단 끝 모양 하나.
pub(super) fn runs(p: &Paragraph, s: u32, e: u32) -> Vec<(u32, u32, u32)> {
    if p.char_offsets.is_empty() {
        return vec![(0, 0, p.char_shapes.first().map_or(0, |r| r.char_shape_id))];
    }
    let mut out: Vec<(u32, u32, u32)> = Vec::new();
    let mut k = 0;
    for i in s..e.min(p.char_offsets.len() as u32) {
        let pos = p.char_offsets[i as usize];
        // 첫 구간 앞의 글자는 첫 구간의 모양이다(rhwp와 같다).
        while p.char_shapes.get(k + 1).is_some_and(|r| r.start_pos <= pos) {
            k += 1;
        }
        let id = p.char_shapes.get(k).map_or(0, |r| r.char_shape_id);
        match out.last_mut() {
            Some(r) if r.2 == id => r.1 = i + 1,
            _ => out.push((i, i + 1, id)),
        }
    }
    out
}

impl Brush {
    /// 다른 문서에 입힐 것.
    pub fn away(&self) -> Brush {
        Brush { here: false, ..self.clone() }
    }

    /// 기억한 글자 모양. 번호들은 본보기를 뜬 문서의 것이다.
    pub(super) fn chars(&self) -> &CharShape {
        &self.look.chars
    }

    fn same_chars(&self, info: &DocInfo, id: u32) -> bool {
        let look = &*self.look;
        let Some(s) = info.char_shapes.get(id as usize) else { return false };
        // 비싼 견주기 앞에 싼 것부터.
        if (s.base_size, s.text_color, s.bold) != (look.chars.base_size, look.chars.text_color, look.chars.bold) {
            return false;
        }
        let as_ours = CharShape { font_ids: look.chars.font_ids, border_fill_id: look.chars.border_fill_id, ..s.clone() };
        as_ours == look.chars
            && font_names(info, s) == look.fonts
            && same_border(from_one(&info.border_fills, s.border_fill_id), look.char_border.as_ref(), self.here)
    }

    fn same_paras(&self, info: &DocInfo, id: u16) -> bool {
        let look = &*self.look;
        let Some(s) = info.para_shapes.get(usize::from(id)) else { return false };
        let ours = &look.paras;
        if (s.line_spacing, s.indent, s.margin_left) != (ours.line_spacing, ours.indent, ours.margin_left) {
            return false;
        }
        let as_ours = ParaShape {
            tab_def_id: ours.tab_def_id,
            numbering_id: ours.numbering_id,
            border_fill_id: ours.border_fill_id,
            ..s.clone()
        };
        as_ours == *ours
            && same_head(&head_of(info, s), &look.head, self.here)
            && same_tabs(info.tab_defs.get(usize::from(s.tab_def_id)), look.tabs.as_ref())
            && same_border(from_one(&info.border_fills, s.border_fill_id), look.para_border.as_ref(), self.here)
    }

    /// 이 모양의 번호. 문서에 없으면 `None`.
    pub(super) fn char_id(&self, info: &DocInfo) -> Option<u32> {
        pick(self.look.char_id, 0..info.char_shapes.len() as u32, |i| self.same_chars(info, i))
    }

    fn para_id(&self, info: &DocInfo) -> Option<u16> {
        pick(self.look.para_id, 0..info.para_shapes.len() as u16, |i| self.same_paras(info, i))
    }

    fn border_id(&self, info: &DocInfo, want: Option<&BorderFill>, own: u16) -> Option<u16> {
        let same = |i| from_one(&info.border_fills, i).is_some_and(|b| same_border(Some(b), want, self.here));
        pick(own, 1..=info.border_fills.len() as u16, same)
    }

    fn char_border_id(&self, info: &DocInfo) -> Option<u16> {
        self.border_id(info, self.look.char_border.as_ref(), self.look.chars.border_fill_id)
    }

    fn para_border_id(&self, info: &DocInfo) -> Option<u16> {
        self.border_id(info, self.look.para_border.as_ref(), self.look.paras.border_fill_id)
    }

    fn tab_id(&self, info: &DocInfo) -> Option<u16> {
        let same = |i: u16| info.tab_defs.get(usize::from(i)).is_some_and(|t| same_tabs(Some(t), self.look.tabs.as_ref()));
        pick(self.look.paras.tab_def_id, 0..info.tab_defs.len() as u16, same)
    }

    /// 이 문서에서 같은 머리를 가리키는 (종류, 정의 번호). 머리가 없는 모양이면 번호는 `None`(대상의 것을 둔다).
    fn head_id(&self, info: &DocInfo) -> Option<(HeadType, Option<u16>)> {
        let look = &*self.look;
        let own = look.paras.numbering_id;
        let same = |h: Option<Head>| h.is_some_and(|h| same_head(&h, &look.head, self.here));
        let id = match &look.head {
            Head::None => return Some((HeadType::None, None)),
            Head::Outline | Head::Lost(..) => self.here.then_some(own),
            Head::Bullet(_) => {
                pick(own, 1..=info.bullets.len() as u16, |i| same(from_one(&info.bullets, i).cloned().map(Head::Bullet)))
            }
            Head::Number(_) => {
                pick(own, 1..=info.numberings.len() as u16, |i| same(from_one(&info.numberings, i).cloned().map(Box::new).map(Head::Number)))
            }
        };
        id.map(|id| (look.paras.head_type, Some(id)))
    }

    /// 언어 `l`의 글꼴 번호. 이 문서에 그 이름이 없으면 `None`.
    fn font_id(&self, info: &DocInfo, l: usize) -> Option<u16> {
        let name = self.look.fonts[l].as_ref()?;
        let at = info.font_faces.get(l)?.iter().position(|f| f.name == *name)?;
        u16::try_from(at).ok()
    }

    /// 같은 모양이 없는 문서에서 `base`(대상의 지금 모양) 위에 값을 얹은 글자 모양의 번호.
    fn build_chars(&self, core: &mut DocumentCore, base: u32) -> u32 {
        let c = &self.look.chars;
        let info = &core.document().doc_info;
        let base = info.char_shapes.get(base as usize).cloned().unwrap_or_default();
        // 꺼진 것의 색·모양·자리는 대상의 것을 둔다. 받은 hwpx에 그 요소가 없으면 뜻 없는 요소가 생긴다.
        let (line, strike, shadow) = (c.underline_type != UnderlineType::None, c.strikethrough, c.shadow_type != 0);
        let mods = CharShapeMods {
            bold: Some(c.bold),
            italic: Some(c.italic),
            strikethrough: Some(c.strikethrough),
            base_size: Some(c.base_size),
            text_color: Some(c.text_color),
            shade_color: Some(c.shade_color),
            underline_type: Some(c.underline_type),
            underline_color: line.then_some(c.underline_color),
            outline_type: Some(c.outline_type),
            shadow_type: Some(c.shadow_type),
            shadow_color: shadow.then_some(c.shadow_color),
            shadow_offset_x: shadow.then_some(c.shadow_offset_x),
            shadow_offset_y: shadow.then_some(c.shadow_offset_y),
            strike_color: strike.then_some(c.strike_color),
            subscript: Some(c.subscript),
            superscript: Some(c.superscript),
            ratios: Some(c.ratios),
            spacings: Some(c.spacings),
            relative_sizes: Some(c.relative_sizes),
            char_offsets: Some(c.char_offsets),
            emboss: Some(c.emboss),
            engrave: Some(c.engrave),
            font_ids: Some(std::array::from_fn(|l| self.font_id(info, l).unwrap_or(base.font_ids[l]))),
            border_fill_id: self.char_border_id(info),
            emphasis_dot: Some(c.emphasis_dot),
            underline_shape: line.then_some(c.underline_shape),
            strike_shape: strike.then_some(c.strike_shape),
            kerning: Some(c.kerning),
            ..CharShapeMods::default()
        };
        let new = CharShape { use_font_space: c.use_font_space, ..mods.apply_to(&base) };
        let info = &mut core.document_mut().doc_info;
        place(&mut info.char_shapes, &mut info.raw_stream_dirty, new) as u32
    }

    /// 같은 모양이 없는 문서에서 `base` 위에 값을 얹은 문단 모양의 번호.
    fn build_paras(&self, core: &mut DocumentCore, base: u16) -> u16 {
        let p = &self.look.paras;
        let info = &core.document().doc_info;
        let bit = |v: u32, n: u32| Some((v >> n) & 1 == 1);
        let (latin, korean) = break_units(p);
        let head = self.head_id(info);
        let tab = self.tab_id(info);
        let mods = ParaShapeMods {
            alignment: Some(p.alignment),
            line_spacing: Some(p.line_spacing),
            line_spacing_type: Some(p.line_spacing_type),
            indent: Some(p.indent),
            margin_left: Some(p.margin_left),
            margin_right: Some(p.margin_right),
            spacing_before: Some(p.spacing_before),
            spacing_after: Some(p.spacing_after),
            head_type: head.map(|h| h.0),
            para_level: head.map(|_| p.para_level),
            widow_orphan: bit(p.attr1, 16),
            keep_with_next: bit(p.attr1, 17),
            keep_lines: bit(p.attr1, 18),
            page_break_before: bit(p.attr1, 19),
            font_line_height: bit(p.attr1, 22),
            single_line: Some(p.attr2 & 3 == 1),
            auto_space_kr_en: bit(p.attr2, 4),
            auto_space_kr_num: bit(p.attr2, 5),
            vertical_align: Some(((p.attr1 >> 20) & 3) as u8),
            english_break_unit: Some(latin),
            korean_break_unit: Some(korean),
            tab_def_id: tab,
            numbering_id: head.and_then(|h| h.1),
            border_fill_id: self.para_border_id(info),
            border_spacing: Some(p.border_spacing),
            border_connect: bit(p.attr1, 28),
            border_ignore_margin: bit(p.attr1, 29),
        };
        let mut new = mods.apply_to(&info.para_shapes.get(usize::from(base)).cloned().unwrap_or_default());
        new.attr1 = (new.attr1 & !(CONDENSE | GRID)) | (p.attr1 & (CONDENSE | GRID));
        let info = &mut core.document_mut().doc_info;
        if let (None, true, Some(t)) = (tab, self.look.mint_tabs, &self.look.tabs) {
            new.tab_def_id = place(&mut info.tab_defs, &mut info.raw_stream_dirty, t.clone()) as u16;
        }
        place(&mut info.para_shapes, &mut info.raw_stream_dirty, new) as u16
    }

    /// 이 문서에서 쓸 글자 모양의 번호. 같은 모양이 없으면 `base` 위에 지어 덧붙인다.
    pub(super) fn chars_in(&self, core: &mut DocumentCore, base: u32) -> u32 {
        self.char_id(&core.document().doc_info).unwrap_or_else(|| self.build_chars(core, base))
    }

    /// 이 문서에서 쓸 문단 모양의 번호. 같은 모양이 없으면 `base` 위에 지어 덧붙인다.
    pub(super) fn paras_in(&self, core: &mut DocumentCore, base: u16) -> u16 {
        self.para_id(&core.document().doc_info).unwrap_or_else(|| self.build_paras(core, base))
    }

    /// 글자 모양(`chars`)과 문단 모양(`paras`)을 입힐 때 이 문서에 없어 옮기지 못하는 것들(글꼴, 머리, 탭, 테두리 차례).
    pub(super) fn missing(&self, core: &DocumentCore, chars: bool, paras: bool) -> Vec<LeftOut> {
        let info = &core.document().doc_info;
        let mut out = Vec::new();
        let mut border = false;
        if chars && self.char_id(info).is_none() {
            for (l, name) in self.look.fonts.iter().enumerate() {
                let Some(name) = name else { continue };
                let left = LeftOut::Font(name.clone());
                if self.font_id(info, l).is_none() && !out.contains(&left) {
                    out.push(left);
                }
            }
            border |= self.char_border_id(info).is_none();
        }
        if paras && self.para_id(info).is_none() {
            if self.head_id(info).is_none() {
                out.push(LeftOut::Head);
            }
            if self.tab_id(info).is_none() {
                out.push(LeftOut::Tabs);
            }
            border |= self.para_border_id(info).is_none();
        }
        if border {
            out.push(LeftOut::Border);
        }
        out
    }
}

/// 본보기를 입히는 명령이면 문단마다 할 일(이미 그 모양이면 `None`). 다른 명령이면 `None`. 모양 표에 새 모양을 덧붙일 수 있다.
pub(super) fn plan(core: &mut DocumentCore, cmd: &EditCmd, targets: &[Target]) -> Result<Option<Vec<Option<Job>>>, EngineError> {
    match cmd {
        EditCmd::FormatChars { props, .. } => {
            let Some(b) = &props.brush else { return Ok(None) };
            let found = b.char_id(&core.document().doc_info);
            let mut built: HashMap<u32, u32> = HashMap::new();
            let mut jobs = Vec::with_capacity(targets.len());
            for t in targets {
                let mut pieces = runs(format::paragraph(core, &t.pos)?, t.span.0, t.span.1);
                let (mut changed, mut flow) = (false, false);
                for (_, _, id) in &mut pieces {
                    let old = *id;
                    *id = match found {
                        Some(new) => new,
                        None => *built.entry(old).or_insert_with(|| b.build_chars(core, old)),
                    };
                    if *id != old {
                        changed = true;
                        let shapes = &core.document().doc_info.char_shapes;
                        flow |= shapes.get(old as usize).zip(shapes.get(*id as usize)).is_none_or(|(a, b)| char_flows(a, b));
                    }
                }
                pieces.dedup_by(|b, a| {
                    let joined = a.2 == b.2;
                    if joined {
                        a.1 = b.1;
                    }
                    joined
                });
                jobs.push(changed.then_some(Job::Look(Stroke::Chars { pieces, flow })));
            }
            Ok(Some(jobs))
        }
        EditCmd::FormatParas { props, .. } => {
            let Some(b) = &props.brush else { return Ok(None) };
            let found = b.para_id(&core.document().doc_info);
            let mut built: HashMap<u16, u16> = HashMap::new();
            let mut jobs = Vec::with_capacity(targets.len());
            for t in targets {
                let old = format::paragraph(core, &t.pos)?.para_shape_id;
                let id = match found {
                    Some(new) => new,
                    None => *built.entry(old).or_insert_with(|| b.build_paras(core, old)),
                };
                let (info, p) = (&core.document().doc_info, format::paragraph(core, &t.pos)?);
                let pair = info.para_shapes.get(usize::from(old)).zip(info.para_shapes.get(usize::from(id)));
                jobs.push((id != old).then(|| {
                    let (flow, wrap) = pair.map_or((true, false), |(a, b)| (para_flows(a, b), wraps(info, p, a, b)));
                    Job::Look(Stroke::Para {
                        id,
                        flow: flow || wrap,
                        wrap: wrap && !flow,
                        indent: pair.filter(|(a, b)| a.indent != b.indent).map(|(_, b)| b.indent),
                        marker: pair.is_none_or(|(a, b)| marker_changed(a, b)),
                        point: pair.map(|(a, b)| (point_of(a), point_of(b))).filter(|(a, b)| a != b).map(|(_, b)| b),
                    })
                }));
            }
            Ok(Some(jobs))
        }
        _ => Ok(None),
    }
}

/// 본문, 표 칸, 글상자의 문단 하나에 입힌다. 줄을 다시 재지 않은 것은 부르는 쪽이 끝에 구역을 한 번 다시 맞춘다
/// (`refresh_section_native`).
pub(super) fn apply(core: &mut DocumentCore, t: &Target, stroke: &Stroke) -> Result<(), EngineError> {
    let (s, para) = (t.pos.section as usize, t.pos.para as usize);
    if !stroke.flows() {
        stroke.put(para_mut(core, &t.pos)?);
        core.document_mut().sections[s].raw_stream = None;
        return Ok(());
    }
    let path = zone_edit::path_of(&t.pos);
    match stroke {
        Stroke::Chars { pieces, .. } => {
            let (&(a, b, id), rest) = pieces.split_last().ok_or_else(EngineError::bad_position)?;
            if !rest.is_empty() {
                // 줄은 문단을 통째로 재므로 마지막 조각에서 한 번만 잰다.
                let p = para_mut(core, &t.pos)?;
                for &(a, b, id) in rest {
                    p.apply_char_shape_range(a as usize, b as usize, id);
                }
            }
            if path.is_empty() {
                core.set_char_shape_id_native(s, para, a as usize, b as usize, id)
            } else {
                core.set_char_shape_id_in_cell_by_path(s, para, &path, a as usize, b as usize, id)
            }
        }
        // 줄이 달라지지 않는 획은 위에서 끝났다.
        Stroke::Deco(_) => return Ok(()),
        Stroke::Para { id, .. } if path.is_empty() => core.set_para_shape_id_native(s, para, *id),
        Stroke::Para { id, wrap, .. } => {
            let done = core.set_cell_para_shape_id_by_path(s, para, &path, *id);
            // 줄 나누는 방식만 달라지면 겹친 표의 칸은 줄을 재지 않고, 1단계 칸은 줄은 재지만 뒤 문단의 자리를 맞추라는 표시
            // (`cell_format_vpos_dirty`)를 켜지 않는다. 빈 범위에 글자 모양을 주면 모양은 그대로 두고 줄을 재며 표시도 켠다.
            let shape = if *wrap {
                let own = format::paragraph(core, &t.pos)?;
                own.char_shapes.first().filter(|_| !own.text.is_empty()).map(|r| r.char_shape_id)
            } else {
                None
            };
            match shape {
                Some(shape) => done.and_then(|_| core.set_char_shape_id_in_cell_by_path(s, para, &path, 0, 0, shape)),
                None => done,
            }
        }
    }
    .map(drop)
    .map_err(|e| EngineError::edit_failed(format!("서식 옮기기: {e}")))
}

/// 조합 중인 임시 글에 글자 모양을 입힌다(기록과 편집 지도에는 남기지 않는다). 넣느라 줄을 다시 잰 문단이라 늘 줄을 재는 길로 한다:
/// 구역을 통째로 다시 맞추지 않아도 화면에 보인다.
pub(super) fn dress(core: &mut DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    let targets = format::targets(core, cmd)?;
    let jobs = plan(core, cmd, &targets)?.unwrap_or_default();
    for (t, job) in targets.iter().zip(jobs) {
        let Some(Job::Look(Stroke::Chars { pieces, .. })) = job else { continue };
        let stroke = Stroke::Chars { pieces, flow: true };
        if zone_edit::is_in(core, &t.pos) {
            zone_edit::format_one(core, cmd, t, &Job::Look(stroke))?;
        } else {
            apply(core, t, &stroke)?;
        }
    }
    Ok(())
}

/// 본문이나 칸 길 끝의 문단.
pub(super) fn para_mut<'a>(core: &'a mut DocumentCore, pos: &TextPos) -> Result<&'a mut Paragraph, EngineError> {
    let bad = EngineError::bad_position;
    let paras = &mut core.document_mut().sections.get_mut(pos.section as usize).ok_or_else(bad)?.paragraphs;
    let (list, at) = zone_edit::walk_mut(paras, pos.para, &pos.cell).ok_or_else(bad)?;
    list.get_mut(at as usize).ok_or_else(bad)
}

impl DocEngine {
    /// `start`의 글자 모양과 문단 모양을 뜬다(`doc_copy_format`). 범위면 첫 글자, 커서면 앞 글자의 모양이다(`FormatState.chars_first`와
    /// 같다). 보기 전용 문서에서도 뜬다. 마크다운·odt는 문서의 모양을 우리가 정하므로 `BAD_ARGS`.
    pub fn copy_format(&self, start: &TextPos, end: &TextPos) -> Result<Brush, EngineError> {
        if !same_container(start, end) || cmp_pos(start, end).is_gt() {
            return Err(EngineError::bad_position());
        }
        if self.has_blocks() {
            return Err(EngineError::new(ErrorCode::BadArgs, "서식을 뜰 수 없는 형식"));
        }
        let char_id = format_state::first_shape_id(&self.core, start, end)?;
        self.brush_of(char_id, format::paragraph(&self.core, start)?.para_shape_id)
    }

    /// 글자 모양 `char_id`와 문단 모양 `para_id`의 본보기.
    pub(super) fn brush_of(&self, char_id: u32, para_id: u16) -> Result<Brush, EngineError> {
        of(&self.core.document().doc_info, char_id, para_id).ok_or_else(|| EngineError::edit_failed("없는 모양을 가리키는 문단"))
    }
}

/// 차례의 줄: 문단 모양 `para_id`에서 왼쪽을 `inset`만큼 더 들이고 머리와 쪽 나눔을 떼고 탭을 `tabs`로 바꾼 본보기. 문서에 그런 탭이
/// 없으면 입힐 때 새로 만든다.
pub(super) fn toc_line(info: &DocInfo, char_id: u32, para_id: u16, inset: i32, tabs: TabDef) -> Option<Brush> {
    let mut look = Arc::into_inner(of(info, char_id, para_id)?.look)?;
    let mods = ParaShapeMods {
        alignment: Some(Alignment::Left),
        margin_left: Some(look.paras.margin_left + inset),
        head_type: Some(HeadType::None),
        para_level: Some(0),
        keep_with_next: Some(false),
        page_break_before: Some(false),
        ..ParaShapeMods::default()
    };
    look.paras = mods.apply_to(&look.paras);
    (look.head, look.tabs, look.mint_tabs) = (Head::None, Some(tabs), true);
    Some(Brush { look: Arc::new(look), here: true })
}

/// 모양 표 `info`에서 글자 모양 `char_id`와 문단 모양 `para_id`의 본보기.
pub(super) fn of(info: &DocInfo, char_id: u32, para_id: u16) -> Option<Brush> {
    let chars = info.char_shapes.get(char_id as usize)?.clone();
    let paras = info.para_shapes.get(usize::from(para_id))?.clone();
    let look = Look {
        char_id,
        para_id,
        fonts: font_names(info, &chars),
        char_border: from_one(&info.border_fills, chars.border_fill_id).cloned(),
        para_border: from_one(&info.border_fills, paras.border_fill_id).cloned(),
        tabs: info.tab_defs.get(usize::from(paras.tab_def_id)).cloned(),
        head: head_of(info, &paras),
        mint_tabs: false,
        chars,
        paras,
    };
    Some(Brush { look: Arc::new(look), here: true })
}
