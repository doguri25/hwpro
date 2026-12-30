//! ODT 문서의 글자·문단 모양을 화면 문서에 입힌다(보이기만 한다. 저장은 원문 바이트를 고쳐서 하므로 여기 것은 파일에 가지 않는다).
//!
//! 원문의 스타일을 푸는 일은 `odt/look.rs`가 하고, 여기서는 그 결과(`Looks`)를 rhwp의 글자 모양·문단 모양으로 옮긴다. 문단의 종류(본문·제목)는
//! 지금까지처럼 모양에서 되읽는데(`build::kind_of`), 받은 문서의 모양은 무엇이든 될 수 있어 크기나 굵기로는 알 수 없다. 그래서 문단
//! 모양에 꼬리표를 단다: 머리(번호·글머리표)가 없는 문단의 수준(`para_level`)은 그려지지 않고 hwpx로 내보냈다 다시 열어도 남는다.
//! 꼬리표는 `TAG + 0`(본문), `TAG + 1`~`TAG + 6`(제목), 목록 항목에서 이어지는 문단은 `TAG + 10`부터다. 기호나 번호가 있는 항목은 `lists.rs`가 가린다.
//!
//! 문단 모양에는 번호도 단다(`attr3`의 윗비트. rhwp가 그리는 데 쓰지 않고 hwpx에 적지 않으므로 다 지은 뒤에 단다): 원문의 어느 문단 스타일인지다. 모습이 같은 스타일이라도
//! 다른 모양이어야 새 문단이 그 스타일로 저장되고(`odt/divide.rs`의 `models`), 화면에 그리지 않는 테두리를 저장할 때 견줄 수 있다(`seen.rs`).
//!
//! 글자 모양에도 꼬리표를 단다(그림자 자리). 가로 거리는 받은 모양이라는 표시이고, 색은 그 모양의 번호 자신(아래 16비트)과 그 문단의 바탕 모양의
//! 번호(위 16비트. 다 지은 뒤에 단다)다. 화면에서 굵게를 켜거나 크기를
//! 바꾸면 rhwp가 모양을 베껴 고치므로 꼬리표가 남고, 꼬리표가 가리키는 처음 모양과 견주면 원문의 어느 스타일에 무엇을 덧입혔는지 안다
//! (`Shade`). 문단을 나누고 합치고 되돌려도 글자를 따라온다.

use std::collections::{BTreeMap, HashMap};

use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::model::style::{Alignment, BorderLine, BorderLineType, CharShape, Fill, FillType, Font, HeadType, LineSpacingType, ParaShape, SolidFill, UnderlineType};
use rhwp::model::table::{Cell, VerticalAlign};
use rhwp::DocumentCore;

use super::build::{self, ParaKind};
use super::lists::{self, LevelLook, ListSpot};
use super::journal::EditJournal;
use super::{grid, DocEngine};
use crate::protocol::{ErrorCode, TextPos};

/// 문단 모양 꼬리표의 바탕. 개요·번호 수준(0~10)과 겹치지 않는다.
pub(super) const TAG: u8 = 100;

/// 글자 모양 꼬리표: 그림자가 없는 글자의 그림자 가로 거리는 그려지지 않는다(마크다운의 표시도 같은 자리를 쓴다, `marks.rs`).
const CHAR_TAG: i8 = -100;

/// 받은 문서의 모양을 옮긴 글자 모양인가. 크기나 굵기가 우연히 앱의 기본 모양과 같아도 그것으로 보지 않는다.
pub(super) fn is_look(cs: &CharShape) -> bool {
    cs.shadow_type == 0 && cs.shadow_offset_x == CHAR_TAG
}

/// 문단 모양이 화면에 그리지 않는 테두리를 두르는가.
const EDGED: u32 = 1 << 5;

/// 문단 모양의 표시: `Looks::paras`의 번호와 `EDGED`. 아래 다섯 비트는 줄 간격의 종류다.
fn mark_of(i: usize, l: &ParaLook) -> u32 {
    u32::try_from(i + 1).map_or(0, |n| n << 6) | if l.edges == [None; 4] { 0 } else { EDGED }
}

/// 글자 모양에 덧입힌 값들. 없는 값은 바탕을 따른다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tone {
    /// 1/100pt.
    pub size: Option<i32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    /// 0xRRGGBB. 안쪽이 `None`이면 저절로(기본 색)다.
    pub color: Option<Option<u32>>,
    /// 안쪽이 `None`이면 바탕색이 없다.
    pub shade: Option<Option<u32>>,
    /// (한글 글꼴, 영문 글꼴).
    pub fonts: (Option<String>, Option<String>),
    pub script: Option<i8>,
    /// 장평(%).
    pub ratio: Option<u8>,
    /// 자간(1/100pt).
    pub spacing: Option<i32>,
}

/// 화면 글자의 모양: 받은 모양(`Looks::chars`의 번호)과 그 위에 덧입힌 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shade {
    pub look: usize,
    pub tone: Tone,
}

/// 꼬리표가 가리키는 처음 모양.
fn tag_of(cs: &CharShape) -> Option<usize> {
    is_look(cs).then_some((cs.shadow_color & 0xFFFF) as usize)
}

/// 처음 모양이 있던 문단의 바탕 모양(글자를 감싼 스타일이 없을 때의 것).
fn rest_of(cs: &CharShape) -> Option<usize> {
    is_look(cs).then_some((cs.shadow_color >> 16) as usize)
}

/// 자간(1/100pt). rhwp는 글자 크기의 %로 적는다.
fn letter_gap(cs: &CharShape) -> i32 {
    (i32::from(cs.spacings[0]) * cs.base_size + 50).div_euclid(100)
}

/// 글자 모양 `cs`가 꼬리표의 처음 모양에 덧입힌 것. 꼬리표가 없으면 None.
fn tone_of(core: &DocumentCore, cs: &CharShape) -> Option<Tone> {
    core.document().doc_info.char_shapes.get(tag_of(cs)?).map(|base| difference(core, cs, base))
}

/// `base`를 `cs`로 만들려면 덧입힐 것.
fn difference(core: &DocumentCore, cs: &CharShape, base: &CharShape) -> Tone {
    let info = &core.document().doc_info;
    fn set<T: PartialEq>(now: T, was: T) -> Option<T> {
        (now != was).then_some(now)
    }
    let shade = |cs: &CharShape| rhwp::model::color::char_shade(cs.shade_color).map(bgr);
    let name = |lang: usize, cs: &CharShape| info.font_faces.get(lang).and_then(|l| l.get(usize::from(cs.font_ids[lang]))).map(|f| f.name.clone());
    let lined = |cs: &CharShape| cs.underline_type != UnderlineType::None;
    let mut fonts = (name(0, cs), name(1, cs));
    if fonts == (name(0, base), name(1, base)) {
        fonts = (None, None);
    }
    let script = |cs: &CharShape| i8::from(cs.superscript) - i8::from(cs.subscript);
    Tone {
        size: set(cs.base_size, base.base_size),
        bold: set(cs.bold, base.bold),
        italic: set(cs.italic, base.italic),
        underline: set(lined(cs), lined(base)),
        strike: set(cs.strikethrough, base.strikethrough),
        color: set(cs.text_color, base.text_color).map(|c| Some(bgr(c))),
        shade: set(shade(cs), shade(base)),
        fonts,
        script: set(script(cs), script(base)),
        ratio: set(cs.ratios[0], base.ratios[0]),
        spacing: set(letter_gap(cs), letter_gap(base)),
    }
}

/// `a`를 `b`로 덮어쓴 것.
fn over(a: Tone, b: Tone) -> Tone {
    Tone {
        size: b.size.or(a.size),
        bold: b.bold.or(a.bold),
        italic: b.italic.or(a.italic),
        underline: b.underline.or(a.underline),
        strike: b.strike.or(a.strike),
        color: b.color.or(a.color),
        shade: b.shade.or(a.shade),
        fonts: (b.fonts.0.or(a.fonts.0), b.fonts.1.or(a.fonts.1)),
        script: b.script.or(a.script),
        ratio: b.ratio.or(a.ratio),
        spacing: b.spacing.or(a.spacing),
    }
}

/// 받은 모양을 입힌 문서에서 문단의 종류를 바꿀 때: 글자는 새 문단의 바탕 모양 `id`가 되고, 옛 문단의 바탕과 다르던 것(감싼 스타일과 사용자가 덧입힌
/// 것)은 남는다(모형만).
pub(super) fn rebase(core: &mut DocumentCore, section: usize, para: usize, id: u32) {
    let refs = rebased(core, &core.document().sections[section].paragraphs[para].clone(), id);
    core.document_mut().sections[section].paragraphs[para].char_shapes = refs;
}

/// 문단 `p`의 바탕 모양이 `id`가 되면 글자마다의 모양.
fn rebased(core: &mut DocumentCore, p: &Paragraph, id: u32) -> Vec<CharShapeRef> {
    let shapes = &core.document().doc_info.char_shapes;
    let own = |r: &CharShapeRef| -> Option<Tone> {
        let cs = shapes.get(r.char_shape_id as usize)?;
        let rest = shapes.get(rest_of(cs)?)?;
        Some(over(difference(core, shapes.get(tag_of(cs)?)?, rest), tone_of(core, cs)?))
    };
    // 빈 문단은 새로 시작한다.
    let tones: Vec<(u32, Tone)> = match p.text.is_empty() {
        true => vec![(0, Tone::default())],
        false => p.char_shapes.iter().map(|r| (r.start_pos, own(r).unwrap_or_default())).collect(),
    };
    let mut refs: Vec<CharShapeRef> = Vec::with_capacity(tones.len());
    for (start_pos, t) in tones {
        let char_shape_id = toned(core, id, &t);
        if refs.last().is_none_or(|r| r.char_shape_id != char_shape_id) {
            refs.push(CharShapeRef { start_pos, char_shape_id });
        }
    }
    refs
}

/// 글자 모양 `id`에 `t`를 덧입힌 모양의 번호.
fn toned(core: &mut DocumentCore, id: u32, t: &Tone) -> u32 {
    if *t == Tone::default() {
        return id;
    }
    let Some(mut cs) = core.document().doc_info.char_shapes.get(id as usize).cloned() else { return id };
    cs.raw_data = None;
    cs.base_size = t.size.unwrap_or(cs.base_size);
    cs.bold = t.bold.unwrap_or(cs.bold);
    cs.italic = t.italic.unwrap_or(cs.italic);
    if let Some(Some(c)) = t.color {
        cs.text_color = bgr(c);
    }
    if let Some(u) = t.underline {
        cs.underline_type = if u { UnderlineType::Bottom } else { UnderlineType::None };
        cs.underline_color = cs.text_color;
    }
    if let Some(on) = t.strike {
        cs.strikethrough = on;
        cs.strike_color = cs.text_color;
    }
    if let Some(s) = t.shade {
        cs.shade_color = s.map_or(rhwp::model::color::NONE, bgr);
    }
    if let Some(n) = t.script {
        (cs.superscript, cs.subscript) = (n > 0, n < 0);
    }
    if let Some(r) = t.ratio {
        cs.ratios = [r; 7];
    }
    if let Some(s) = t.spacing {
        cs.spacings = [(s * 100 / cs.base_size.max(1)).clamp(-50, 50) as i8; 7];
    }
    for (lang, slot) in cs.font_ids.iter_mut().enumerate() {
        let name = if lang == 1 { &t.fonts.1 } else { &t.fonts.0 };
        if let Some(id) = name.as_ref().and_then(|n| face(core, lang, n)) {
            *slot = id;
        }
    }
    let shapes = &mut core.document_mut().doc_info.char_shapes;
    if let Some(i) = shapes.iter().position(|x| *x == cs) {
        return i as u32;
    }
    shapes.push(cs);
    (shapes.len() - 1) as u32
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
    /// 왼쪽, 오른쪽, 위, 아래 테두리. 화면에는 그리지 않는다: 저장본이 말없이 두르지 않는지 볼 때만 쓴다.
    pub edges: [Option<Stroke>; 4],
    /// 새 쪽에서 시작한다.
    pub new_page: bool,
    /// 목록 안의 문단이면 그 자리. `left`는 기호가 놓일 자리다.
    pub list: Option<ListSpot>,
}

/// 문단 하나에 입힐 모양: `Looks`의 표 안 번호들.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockLook {
    pub para: usize,
    /// (글자 수, 글자 모양). 비었으면 `rest`만 쓴다. 글이 없는 문단의 빈 줄이 `rest`와 다르면 길이 0인 구간 하나다.
    pub runs: Vec<(u32, usize)>,
    /// 글이 없는 문단과 구간 뒤의 글자 모양.
    pub rest: usize,
    /// 영문 쪽으로 본 `rest`.
    pub rest_latin: usize,
}

/// 칸 하나에 입힐 모양.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CellLook {
    pub paras: Vec<BlockLook>,
    pub skin: Skin,
    pub valign: Option<Valign>,
    /// 이 칸을 닮은 새 칸의 문단. 원문에 없는 칸이면 없다: 새 칸이 닮지 않는다.
    pub heir: Option<BlockLook>,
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
    /// 글자 모양마다 영문 쪽으로 본 것인가.
    pub latin: Vec<bool>,
    pub paras: Vec<ParaLook>,
    /// 블록마다.
    pub blocks: Vec<FlowLook>,
    /// 본문이 아닌 블록마다, 그 뒤에 새 문단을 두면 저장이 스타일을 잇는 본문 블록(`odt/blocks.rs`의 `nearest_body`).
    pub beside: Vec<Option<usize>>,
    /// 닮을 본문이 남지 않았을 때 새 본문의 (문단 모양, 글자 모양): 첫 본문의 것이고, 본문이 없는 문서면 저장이 쓰는 기본 스타일의 것이다.
    pub spare: Option<(usize, usize)>,
    pub page: Option<PageLook>,
    /// 목록 스타일마다 수준(0부터)마다의 생김새.
    pub lists: Vec<Vec<LevelLook>>,
    /// 번호를 스스로 정한 항목(블록 → 자리와 번호).
    pub starts: BTreeMap<u32, (ListSpot, u32)>,
}

/// 문단 모양의 꼬리표가 말하는 종류. 꼬리표가 없으면 None.
pub(super) fn tagged(ps: &ParaShape) -> Option<ParaKind> {
    match ps.para_level.checked_sub(TAG) {
        Some(0) if ps.head_type == HeadType::None => Some(ParaKind::Body),
        Some(n @ 1..=6) if ps.head_type == HeadType::None => Some(ParaKind::Heading(n)),
        _ => lists::tagged(ps),
    }
}

/// 새 `kind` 문단이 따를 모양: 앞에서, 없으면 뒤에서 가장 가까운 그 종류의 문단의 (문단 모양, 글자 모양). 화면에 보이지 않는 테두리를 두른 것은 다른 것이 없을 때만이다. 받은 모양을 입힌 문서가 아니거나 그런
/// 문단이 없으면 None.
pub(super) fn nearest(core: &DocumentCore, section: usize, para: usize, kind: ParaKind) -> Option<(u16, u32)> {
    nearest_at(core, section, para, kind).map(|n| n.1)
}

/// `nearest`와 그 문단의 번호.
fn nearest_at(core: &DocumentCore, section: usize, para: usize, kind: ParaKind) -> Option<(usize, (u16, u32))> {
    let paras = &core.document().sections.get(section)?.paragraphs;
    let shapes = &core.document().doc_info.para_shapes;
    let is = |i: usize, any: bool| {
        let p = &paras[i];
        shapes.get(usize::from(p.para_shape_id)).is_some_and(|s| tagged(s) == Some(kind)) && (any || !edged(core, p.para_shape_id)) && !p.controls.iter().any(|c| matches!(c, Control::Table(_)))
    };
    let find = |any: bool| (0..para.min(paras.len())).rev().find(|i| is(*i, any)).or_else(|| (para + 1..paras.len()).find(|i| is(*i, any)));
    let at = find(false).or_else(|| find(true))?;
    Some((at, (paras[at].para_shape_id, paras[at].char_shapes.last()?.char_shape_id)))
}

/// 문단 모양이 화면에 보이지 않는 테두리를 둘렀는가.
fn edged(core: &DocumentCore, shape: u16) -> bool {
    core.document().doc_info.para_shapes.get(usize::from(shape)).is_some_and(|s| tagged(s).is_some() && s.attr3 & EDGED != 0)
}

/// 본문 문단들(`at`, 앞에서부터)을 `kind`로 바꿀 때 문단마다의 모양: 새 목록의 항목이거나(`new_item`) 가까운 같은 종류의 문단을 따른다(저장본도 그렇다). 앞에서
/// 바꾼 문단도 그 종류로 본다. 본래 본문이던 문단이 본문으로 돌아오면 제 모양이고, 본문이 하나도 없으면 `spare`다. 받은 모양을 입힌 문서가 아니거나 따를 문단이 없으면 비었다.
pub(super) fn frames_for<'p>(core: &mut DocumentCore, at: impl Iterator<Item = &'p TextPos>, kind: ParaKind, journal: &EditJournal) -> Vec<(u16, u32)> {
    let spare = journal.spare;
    let own = |section: usize, para: usize| {
        let block = if section == 0 { journal.section(0).map_or(Some(para as u32), |m| m.get(para).copied().flatten()) } else { None };
        block.and_then(|b| journal.bodies.get(b as usize).copied().flatten()).filter(|_| kind == ParaKind::Body)
    };
    let mut out: Vec<(u16, u32)> = Vec::new();
    let mut last = None;
    for pos in at {
        let (section, para) = (pos.section as usize, pos.para as usize);
        let frame = new_item(core, section, para, kind, spare).or_else(|| own(section, para)).or_else(|| match (last, nearest_at(core, section, para, kind)) {
            (Some(p), Some((n, f))) if p < n && n < para => Some(f),
            (Some(_), _) => out.last().copied(),
            (None, n) => n.map(|n| n.1).or(spare.filter(|_| kind == ParaKind::Body)),
        });
        let Some(frame) = frame else { return Vec::new() };
        last = Some(para);
        out.push(frame);
    }
    out
}

/// 받은 모양을 입힌 문서의 본문 문단 `para`의 (문단 모양, 바탕 글자 모양).
pub(super) fn frame_of(core: &DocumentCore, para: usize) -> Option<(u16, u32)> {
    let doc = core.document();
    let p = doc.sections.first()?.paragraphs.get(para)?;
    let cs = doc.doc_info.char_shapes.get(p.char_shapes.last()?.char_shape_id as usize)?;
    Some((p.para_shape_id, rest_of(cs)? as u32))
}

/// 본문 문단이 새 목록의 항목이 될 때의 모양. 제목이면 가까운 본문의 모양에서 만든다. 받은 모양을 입힌 문서가 아니거나 항목으로 바꾸는 것이 아니면 None.
fn new_item(core: &mut DocumentCore, section: usize, para: usize, kind: ParaKind, spare: Option<(u16, u32)>) -> Option<(u16, u32)> {
    let ParaKind::Item { depth: 0, ordered } = kind else { return None };
    let doc = core.document();
    let shape = doc.sections.get(section)?.paragraphs.get(para)?.para_shape_id;
    let body = tagged(doc.doc_info.para_shapes.get(usize::from(shape))?)? == ParaKind::Body;
    let (pid, cid) = if body { frame_of(core, para)? } else { nearest(core, section, para, ParaKind::Body).or(spare)? };
    Some((lists::head_of(core, pid, ordered)?, cid))
}

/// 만든 모양들의 id: (종류마다의 바탕, `Looks`의 번호) → 문서의 모양 번호.
pub(super) struct Dress<'a> {
    looks: &'a Looks,
    chars: HashMap<(ParaKind, usize), u32>,
    paras: HashMap<(ParaKind, usize), u16>,
    skins: HashMap<(u16, Skin), u16>,
    /// 목록 스타일(바깥 번호를 함께 보이면 목록까지)마다의 번호 정의와, 글머리표마다의 정의.
    numbers: HashMap<(u16, Option<u32>), u16>,
    bullets: HashMap<char, u16>,
    seeds: &'a mut Seeds,
}

/// 새 칸과 새 문단이 닮을 모양.
#[derive(Debug, Clone, Default)]
pub(super) struct Seeds {
    /// 표(최상위 문단의 원본 번호)마다 원본 칸들의 모양.
    cells: BTreeMap<u32, Vec<Seed>>,
    /// 본문이 아닌 원본 문단마다, 그 뒤의 새 본문 문단의 (문단 모양, 글자 모양).
    beside: BTreeMap<u32, (u16, u32)>,
    /// `Looks::spare`.
    spare: Option<(u16, u32)>,
    /// 만든 문단 모양마다의 표시(`mark_of`).
    marks: BTreeMap<u16, u32>,
    /// `Looks::paras`마다의 테두리.
    edges: Vec<[Option<Stroke>; 4]>,
    /// 표를 품은 문단의 (문단 모양, 글자 모양). 원문에서 표는 문단이 아니라 모양이 없다.
    host: Option<(u16, u32)>,
    /// 원본 문단마다 받은 (문단 모양, 빈 줄의 글자 모양). 빈 문단에 새 표를 놓았다 지우면 이 모양으로 돌아온다.
    own: BTreeMap<u32, (u16, u32)>,
    /// 받은 모양을 옮긴 글자 모양마다 `Looks::chars`의 번호.
    chars: HashMap<usize, usize>,
    /// 그 글자 모양마다 문단의 바탕 모양.
    rests: HashMap<usize, usize>,
    /// 목록 문단의 문단 모양마다 그 자리.
    pub(super) lists: HashMap<u16, ListSpot>,
    /// 목록 스타일마다 깊이마다의 첫 번호.
    pub(super) firsts: Vec<Vec<u32>>,
    /// `Looks::starts`.
    pub(super) starts: BTreeMap<u32, (ListSpot, u32)>,
    /// (문단 모양, 영문의 바탕 모양)마다 한글의 바탕 모양. 글이 없는 문단은 한글의 것을 쓴다.
    hangul: HashMap<(u16, u32), u32>,
}

/// 새 칸이 닮을 원본 칸 하나.
#[derive(Debug, Clone, Copy)]
pub(super) struct Seed {
    row: u16,
    /// 새 칸이 이 칸을 닮는가(`CellLook::heir`).
    like: bool,
    /// 새 칸의 문단 모양과, 그 문단 스타일의 글자 모양(글을 감싼 모양은 잇지 않는다. 저장본의 새 칸도 그렇다).
    para: u16,
    char: u32,
    fill: u16,
    valign: VerticalAlign,
}

pub(super) fn bgr(rgb: u32) -> u32 {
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
pub(super) fn char_shape(core: &mut DocumentCore, base: &CharShape, l: &CharLook) -> CharShape {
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

pub(super) fn para_shape(base: &ParaShape, l: &ParaLook, kind: ParaKind) -> ParaShape {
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
        seeds.starts.clone_from(&looks.starts);
        seeds.edges = looks.paras.iter().map(|l| l.edges).collect();
        seeds.firsts = looks.lists.iter().map(|s| s.iter().map(|l| l.first).collect()).collect();
        Dress { looks, chars: HashMap::new(), paras: HashMap::new(), skins: HashMap::new(), numbers: HashMap::new(), bullets: HashMap::new(), seeds }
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
        let mut cs = char_shape(core, &base, look);
        let shapes = &mut core.document_mut().doc_info.char_shapes;
        let id = u32::try_from(shapes.len()).map_err(|_| ErrorCode::TooLarge)?;
        // 번호가 꼬리표에 들지 않으면 달지 않는다: 그 글자의 모양은 바꿔도 저장하지 못하고 거절한다.
        if id <= 0xFFFF {
            cs.shadow_color = id;
            self.seeds.chars.insert(id as usize, i);
        }
        shapes.push(cs);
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
        look.list.map(|l| self.head(core, &mut ps, l)).transpose()?;
        let shapes = &mut core.document_mut().doc_info.para_shapes;
        shapes.push(ps);
        let id = u16::try_from(shapes.len() - 1).map_err(|_| ErrorCode::TooLarge)?;
        self.paras.insert((kind, i), id);
        self.seeds.marks.insert(id, mark_of(i, look));
        if let Some(l) = look.list {
            self.seeds.lists.insert(id, l);
        }
        Ok(id)
    }

    /// 목록 문단의 머리(기호나 번호)를 단다.
    fn head(&mut self, core: &mut DocumentCore, ps: &mut ParaShape, l: ListSpot) -> Result<(), ErrorCode> {
        let levels = self.looks.lists.get(usize::from(l.style)).ok_or(ErrorCode::EditFailed)?;
        let level = levels.get(usize::from(l.depth)).ok_or(ErrorCode::EditFailed)?;
        if l.follow {
            ps.para_level = TAG + 10 + l.depth;
            return Ok(());
        }
        // rhwp는 정의마다 이어 센다. 바깥 번호를 함께 보이는 스타일은 목록마다 정의를 따로 두어야 그 번호가 제 목록의 것이다.
        let shows_outer = levels.iter().any(|l| l.format.matches('^').count() > 1);
        let key = (l.style, shows_outer.then_some(l.list));
        let known = match level.bullet {
            Some(c) => self.bullets.get(&c),
            None => self.numbers.get(&key),
        };
        ps.numbering_id = match (known, level.bullet) {
            (Some(id), _) => *id,
            (None, Some(c)) => {
                let id = core.create_bullet_native(&serde_json::json!({ "char": c }).to_string(), None).map_err(build::fail)?;
                self.bullets.insert(c, id);
                id
            }
            (None, None) => {
                // 첫 번호는 항목마다 정하므로(`renumber_lists`) 정의는 늘 1부터다.
                let each = (0..rhwp::model::style::NUMBERING_LEVELS).map(|i| {
                    let l = levels.get(i).filter(|l| l.bullet.is_none());
                    let (format, digits) = l.map_or(("", 0), |l| (l.format.as_str(), l.digits));
                    serde_json::json!({ "format": format, "numberFormat": digits, "start": 1, "align": 0, "useInstWidth": true, "autoIndent": true, "widthAdjust": 0, "textOffset": 50 })
                });
                let json = serde_json::json!({ "levels": each.collect::<Vec<_>>() });
                let id = core.set_numbering_native(0, &json.to_string()).map_err(build::fail)?;
                self.numbers.insert(key, id);
                id
            }
        };
        ps.head_type = if level.bullet.is_some() { HeadType::Bullet } else { HeadType::Number };
        ps.para_level = l.depth;
        (ps.margin_left, ps.indent) = (lists::tag_margin(ps.margin_left), 0);
        Ok(())
    }

    /// 글을 넣은 문단 하나의 모양(모형만. 줄을 다시 재는 것은 부르는 쪽). `kind`는 문단의 종류다.
    fn shapes(&mut self, core: &mut DocumentCore, kind: ParaKind, l: &BlockLook, offsets: &[u32]) -> Result<(u16, Vec<CharShapeRef>), ErrorCode> {
        let rest = self.char_id(core, kind, l.rest)?;
        let rest_latin = self.char_id(core, kind, l.rest_latin)?;
        let mut refs: Vec<CharShapeRef> = Vec::new();
        let mut at = 0usize;
        for (n, look) in &l.runs {
            let Some(start) = offsets.get(at).or((*n == 0).then_some(&0)) else { break };
            let id = self.char_id(core, kind, *look)?;
            self.seeds.rests.insert(id as usize, if self.looks.latin[*look] { rest_latin } else { rest } as usize);
            if refs.last().is_none_or(|r| r.char_shape_id != id) {
                refs.push(CharShapeRef { start_pos: if at == 0 { 0 } else { *start }, char_shape_id: id });
            }
            at += *n as usize;
        }
        if refs.is_empty() {
            refs.push(CharShapeRef { start_pos: 0, char_shape_id: rest });
        }
        let pid = self.para_id(core, kind, l.para)?;
        self.seeds.hangul.insert((pid, rest_latin), rest);
        Ok((pid, refs))
    }

    /// 최상위 문단 `para`에 입힌다.
    pub fn body(&mut self, core: &mut DocumentCore, para: usize, kind: ParaKind, l: &BlockLook) -> Result<(), ErrorCode> {
        let offsets = core.document().sections[0].paragraphs[para].char_offsets.clone();
        let (pid, refs) = self.shapes(core, kind, l, &offsets)?;
        let new_page = self.looks.paras[l.para].new_page && para > 0;
        self.seeds.own.insert(para as u32, (pid, refs[0].char_shape_id));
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
            let heir = l.heir.as_ref().map(|h| self.shapes(core, ParaKind::Body, h, &[])).transpose()?;
            if let Some(c) = cell(core, para, control, i) {
                let (para, char) = heir.as_ref().map_or((0, 0), |(pid, refs)| (*pid, refs[0].char_shape_id));
                seeds.push(Seed { row: c.row, like: heir.is_some(), para, char, fill: c.border_fill_id, valign: c.vertical_align });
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
        self.seeds.host = build::ids_of(core, ParaKind::Body);
        if let Some((para, rest)) = self.looks.spare {
            self.seeds.spare = Some((self.para_id(core, ParaKind::Body, para)?, self.char_id(core, ParaKind::Body, rest)?));
        }
        Ok(())
    }
}

impl Seeds {
    /// 받은 스타일의 문단 모양 `ps`가 두르는, 화면에 그리지 않는 테두리.
    pub(super) fn edges(&self, ps: &ParaShape) -> [Option<Stroke>; 4] {
        (ps.attr3 as usize >> 6).checked_sub(1).and_then(|i| self.edges.get(i)).copied().unwrap_or_default()
    }
}

impl DocEngine {
    /// 본문이나 표 칸의 문단 하나의 글자마다 모양(이어진 같은 모양끼리 묶은 것). 받은 모양이 아닌 글자는 `None`이다. 글이 없는 문단은 빈
    /// 줄의 모양 하나를 길이 0으로 준다.
    pub(crate) fn shades(&self, at: &TextPos) -> Vec<(u32, Option<Shade>)> {
        let Some(p) = super::marks::para(&self.core, at) else { return Vec::new() };
        let shapes = &self.core.document().doc_info.char_shapes;
        let of = |id: u32| {
            let cs = shapes.get(id as usize)?;
            let look = *self.seeds.chars.get(&tag_of(cs)?)?;
            Some(Shade { look, tone: tone_of(&self.core, cs)? })
        };
        let mut out: Vec<(u32, Option<Shade>)> = Vec::new();
        let mut last = None;
        for id in super::marks::ids(p) {
            match out.last_mut() {
                Some((n, _)) if last == Some(id) => *n += 1,
                _ => out.push((1, of(id))),
            }
            last = Some(id);
        }
        if let (true, Some(r)) = (out.is_empty(), p.char_shapes.first()) {
            out.push((0, of(r.char_shape_id)));
        }
        out
    }

    /// 닮을 본문이 없을 때 새 본문이 입는 문단 모양.
    pub(crate) fn spare_shape(&self) -> Option<u16> {
        self.journal.spare.map(|s| s.0)
    }

    pub(super) fn looked(&self) -> bool {
        self.looked
    }

    pub(super) fn set_seeds(&mut self, seeds: Seeds) {
        let shapes = &mut self.core.document_mut().doc_info.char_shapes;
        for id in seeds.chars.keys() {
            let rest = seeds.rests.get(id).copied().filter(|r| *r <= 0xFFFF).unwrap_or(*id);
            if let Some(cs) = shapes.get_mut(*id) {
                cs.shadow_color = (rest << 16 | *id) as u32;
            }
        }
        let shapes = &mut self.core.document_mut().doc_info.para_shapes;
        for (id, mark) in &seeds.marks {
            if let Some(ps) = shapes.get_mut(usize::from(*id)) {
                ps.attr3 = ps.attr3 & (EDGED - 1) | mark;
            }
        }
        self.journal.spare = seeds.spare;
        let n = self.core.document().sections.first().map_or(0, |s| s.paragraphs.len());
        let body = |p: &usize| self.core.document().doc_info.para_shapes.get(usize::from(self.core.document().sections[0].paragraphs[*p].para_shape_id)).and_then(tagged) == Some(ParaKind::Body);
        self.journal.bodies = (0..n).map(|p| Some(p).filter(body).and_then(|p| frame_of(&self.core, p))).collect();
        self.seeds = seeds;
        self.looked = true;
    }

    /// 받은 모양을 입힌 문서의 문단 모양이 화면에 보이지 않는 테두리를 둘렀는가.
    pub(crate) fn edged(&self, shape: u16) -> bool {
        self.looked && edged(&self.core, shape)
    }

    /// 본문의 문단 `para`에 놓을 새 문단이 닮을, 테두리를 두르지 않은 본문의 번호: 제 것, 앞, 뒤 차례로 가장 가까운 것. 없으면 None.
    pub(crate) fn plain_body(&self, para: usize) -> Option<usize> {
        let doc = self.core.document();
        let (paras, shapes) = (&doc.sections.first().filter(|_| self.looked)?.paragraphs, &doc.doc_info.para_shapes);
        let body = |shape: u16| shapes.get(usize::from(shape)).and_then(tagged) == Some(ParaKind::Body);
        let plain = |i: &usize| frame_of(&self.core, *i).is_some_and(|f| body(f.0) && !edged(&self.core, f.0));
        (0..=para.min(paras.len().saturating_sub(1))).rev().find(plain).or_else(|| (para + 1..paras.len()).find(plain))
    }

    /// 줄과 칸을 넣은 ODT 표의 새 칸을 이웃 칸처럼 보이게 한다. 배치가 끝나기 전에 부른다. rhwp는 다른 칸을 본뜨므로 저장본과 어긋날 수 있다.
    fn dress_new_cells(&mut self) -> bool {
        let mut changed = self.dress_new_tables();
        if self.seeds.cells.is_empty() {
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
            let old = || spots.iter().filter_map(|c| Some(((c.0[0], c.0[1]), from(c).filter(|i| seeds[*i].like)?)));
            let new = spots.iter().enumerate().filter(|(_, c)| c.1.is_none());
            let want: Vec<(usize, Seed)> = new
                .filter_map(|(i, c)| Some((i, seeds[grid::model(lines[usize::from(c.0[0])].is_none(), (c.0[0], c.0[1]), old())?])))
                .collect();
            for (i, s) in want {
                let Some(c) = cell(&mut self.core, p as usize, control as usize, i) else { continue };
                changed |= (c.border_fill_id, c.vertical_align) != (s.fill, s.valign);
                (c.border_fill_id, c.vertical_align) = (s.fill, s.valign);
                // 앞서 생긴 칸은 그 뒤에 사용자가 모양을 바꿨을 수 있다: 덧입힌 것은 남긴다.
                for k in 0..c.paragraphs.len() {
                    let Some(old) = cell_para(&mut self.core, p as usize, control as usize, i, k).cloned() else { break };
                    let refs = rebased(&mut self.core, &old, s.char);
                    let same = old.char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).eq(refs.iter().map(|r| (r.start_pos, r.char_shape_id)));
                    if old.para_shape_id == s.para && same {
                        continue;
                    }
                    if let Some(p) = cell_para(&mut self.core, p as usize, control as usize, i, k) {
                        (p.para_shape_id, p.char_shapes) = (s.para, refs);
                    }
                    changed = true;
                }
            }
        }
        changed
    }

    /// 새 표의 칸 문단은 rhwp의 기본 모양으로 생긴다. 표 가까이의 본문처럼 보이게 한다. 한 번 맞춘 문단은 사용자의 것이라 다시 건드리지 않는다. 표를
    /// 품은 문단은 받은 표의 것과 같게 한다: 저장본에는 표만 있고 문단이 없다.
    fn dress_new_tables(&mut self) -> bool {
        let n = if self.looked { self.core.document().sections.first().map_or(0, |s| s.paragraphs.len()) } else { 0 };
        let mut changed = false;
        for p in 0..n {
            let Some(control) = self.table_control(p as u32).map(|c| c as usize) else { continue };
            if matches!(self.orig_para(0, p as u32), Ok(Some(block)) if self.keeps_table(p as u32, block)) {
                continue;
            }
            if let Some((pid, cid)) = self.seeds.host {
                let host = &mut self.core.document_mut().sections[0].paragraphs[p];
                if host.para_shape_id != pid && host.text.is_empty() {
                    (host.para_shape_id, host.char_shapes) = (pid, vec![CharShapeRef { start_pos: 0, char_shape_id: cid }]);
                    host.line_segs.clear();
                    changed = true;
                }
            }
            let doc = self.core.document();
            let shapes = &doc.doc_info.char_shapes;
            let plain = |p: &Paragraph| p.char_shapes.iter().any(|r| shapes.get(r.char_shape_id as usize).is_none_or(|c| tag_of(c).is_none()));
            let Some(Control::Table(t)) = doc.sections[0].paragraphs[p].controls.get(control) else { continue };
            let each = t.cells.iter().enumerate().flat_map(|(i, c)| (0..).zip(&c.paragraphs).map(move |(k, p)| (i, k, p)));
            let want: Vec<(usize, usize)> = each.filter(|x| plain(x.2)).map(|x| (x.0, x.1)).collect();
            let Some((pid, cid)) = (!want.is_empty()).then(|| nearest(&self.core, 0, p, ParaKind::Body)).flatten() else { continue };
            let cid = self.core.document().doc_info.char_shapes.get(cid as usize).and_then(rest_of).map_or(cid, |r| r as u32);
            for (i, k) in want {
                if let Some(p) = cell_para(&mut self.core, p, control, i, k) {
                    (p.para_shape_id, p.char_shapes) = (pid, vec![CharShapeRef { start_pos: 0, char_shape_id: cid }]);
                    changed = true;
                }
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
            let mut own = None;
            if let Ok(Some(block)) = self.orig_para(0, p as u32) {
                above = self.seeds.beside.get(&block).copied();
                // 표를 지운 자리의 빈 문단은 새 문단이다. 받은 빈 문단에 놓았던 새 표를 지웠으면 받은 문단이다.
                own = self.seeds.own.get(&block).copied();
                let gone = (own.is_some() || self.seeds.cells.contains_key(&block)) && !self.has_table(p as u32);
                if !gone || !self.core.document().sections[0].paragraphs[p].text.is_empty() {
                    continue;
                }
            }
            let doc = self.core.document();
            let para = &doc.sections[0].paragraphs[p];
            let kind = doc.doc_info.para_shapes.get(usize::from(para.para_shape_id)).map(tagged);
            let plain = kind == Some(None) || (kind == Some(Some(ParaKind::Body)) && para.text.is_empty() && above.is_some());
            let table = para.controls.iter().any(|c| matches!(c, Control::Table(_)));
            if own.is_some() && kind != Some(None) {
                continue;
            }
            let Some((pid, cid)) = (plain && !table).then(|| own.or(above).or_else(|| nearest(&self.core, 0, p, ParaKind::Body)).or(self.journal.spare)).flatten() else { continue };
            if para.para_shape_id == pid && matches!(para.char_shapes.as_slice(), [r] if r.char_shape_id == cid) {
                continue;
            }
            let para = &mut self.core.document_mut().sections[0].paragraphs[p];
            (para.para_shape_id, para.char_shapes) = (pid, vec![CharShapeRef { start_pos: 0, char_shape_id: cid }]);
            // 옛 모양으로 잰 줄은 남기지 않는다. 다시 짤 때 새로 잰다.
            para.line_segs.clear();
            changed = true;
        }
        changed
    }

    /// 글 끝을 지운 문단에는 지운 글자의 모양이 글 뒤에 남아 줄 높이를 키운다. 원문에는 글 뒤의 모양이 없으므로 뗀다. 빈 문단에는 하나만 둔다.
    fn trim_tails(&mut self) -> bool {
        if !self.looked {
            return false;
        }
        fn trim(p: &mut Paragraph) -> bool {
            let holds = p.text.is_empty() && p.controls.iter().any(|c| matches!(c, Control::Table(_) | Control::Picture(_)));
            let keep = p.char_offsets.last().map_or(1, |end| p.char_shapes.iter().take_while(|r| r.start_pos <= *end).count().max(1));
            if holds || p.char_shapes.len() <= keep {
                return false;
            }
            p.char_shapes.truncate(keep);
            true
        }
        let mut changed = false;
        for p in self.core.document_mut().sections.iter_mut().take(1).flat_map(|s| &mut s.paragraphs) {
            if trim(p) {
                p.line_segs.clear();
                changed = true;
            }
            for c in &mut p.controls {
                let Control::Table(t) = c else { continue };
                for p in t.cells.iter_mut().flat_map(|c| &mut c.paragraphs) {
                    changed |= trim(p);
                }
            }
        }
        changed
    }

    /// 그림만 든 문단에는 저장본에 글자 모양을 적을 데가 없다. 글 가운데에서 갈라져 나온 문단이면 앞 글자의 모양 대신 문단의 바탕 모양을 둔다.
    fn dress_picture_paras(&mut self) -> bool {
        if !self.looked {
            return false;
        }
        let doc = self.core.document_mut();
        let shapes = &doc.doc_info.char_shapes;
        let mut changed = false;
        for p in doc.sections.iter_mut().take(1).flat_map(|s| &mut s.paragraphs) {
            if !p.text.is_empty() || !p.controls.iter().any(|c| matches!(c, Control::Picture(_))) {
                continue;
            }
            let Some(cs) = p.char_shapes.first().and_then(|r| shapes.get(r.char_shape_id as usize)) else { continue };
            if tag_of(cs).is_none() {
                continue;
            }
            let rest = cs.shadow_color >> 16;
            // 제목 앞에 놓은 그림처럼 문단의 모양까지 바뀌었으면 바뀐 모양의 바탕이다.
            let hangul = &self.seeds.hangul;
            let rest = hangul.get(&(p.para_shape_id, rest)).copied().or_else(|| hangul.iter().filter(|(k, _)| k.0 == p.para_shape_id).min().map(|(_, v)| *v)).unwrap_or(rest);
            if !matches!(p.char_shapes.as_slice(), [r] if r.char_shape_id == rest) {
                p.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id: rest }];
                p.line_segs.clear();
                changed = true;
            }
        }
        changed
    }

    /// 새 칸과 새 문단을 저장본이 보일 모양으로 둔다. 배치가 끝나기 전에 부른다.
    pub(super) fn dress_new(&mut self) {
        let changed = self.dress_new_cells() | self.trim_tails();
        let changed = self.dress_new_paras() | changed;
        if self.dress_picture_paras() | changed {
            if let Err(e) = self.core.refresh_section_native(0) {
                eprintln!("빛글: 새 칸 모양 맞추기 실패: {e}");
            }
        }
    }
}

pub(super) fn line_type(k: StrokeKind) -> BorderLineType {
    match k {
        StrokeKind::Solid => BorderLineType::Solid,
        StrokeKind::Dash => BorderLineType::Dash,
        StrokeKind::Dot => BorderLineType::Dot,
        StrokeKind::Double => BorderLineType::Double,
    }
}

/// 굵기에 가장 가까운 한글의 선 굵기 번호(0.1mm부터 5mm까지).
pub(super) fn width_index(hu: u32) -> u8 {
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
