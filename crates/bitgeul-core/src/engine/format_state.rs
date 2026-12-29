//! 지금 모양 값 묻기: `doc_format`(범위의 값)과 `doc_catalog`(스타일·글꼴·쓰인 색·번호·글머리표 유무).
//!
//! - 글자 값은 문단의 글자 모양 구간(`char_shapes`)에서 모양 id 집합을 모으고, id마다 `CharShape`를 한 번만 풀어
//!   값으로 바꾼다. 글자마다 rhwp에 묻지 않는다(120쪽 전체 범위도 구간 수만큼만 든다).
//! - 값마다 모두 같으면 그 값, 다르면 None이다. `first`는 범위 첫 글자(첫 문단)의 온전한 값이다. 고칠 수 있는 문단이 하나라도 있으면
//!   잠긴 문단은 세지 않는다(명령이 건너뛰는 글이다).
//!   빈 범위(커서)는 커서 앞 글자(오프셋 0이면 첫 글자)의 모양이다.
//! - 읽는 값은 rhwp 모형 그대로다(`doc_info.char_shapes`·`para_shapes`). 쓰는 쪽(`format.rs`)이 raw 값을 그대로
//!   주므로 읽어도 같은 수가 나온다(여백·들여쓰기·문단 간격은 raw HWPUNIT).
//! - 자리는 본문·표 칸·머리말·꼬리말·각주다. 미주는 `BAD_POSITION`이다.
//! - 카탈로그는 수정 번호마다 한 번 계산해 엔진에 둔다(`CatalogCache`).

use std::collections::{HashMap, HashSet};

use rhwp::model::control::Control;
use rhwp::model::document::DocInfo;
use rhwp::model::paragraph::Paragraph;
use rhwp::renderer::style_resolver::{primary_font_name, resolve_styles};
use rhwp::model::style::{Alignment, CharShape, HeadType, LineSpacingType, ParaShape, UnderlineType};
use rhwp::DocumentCore;

use super::caret::{cmp_pos, same_container};
use super::error::EngineError;
use super::format::{self, paragraph};
use super::marks;
use super::page_break;
use super::style;
use super::{anchor, deco, zone, zone_edit};
use super::DocEngine;
use crate::markdown::Mark;
use crate::preserve::shape_use::shape_use;
use crate::preserve::Need;
use crate::protocol::{
    Align, CharMix, CharVals, DocCatalog, DocFont, FormatState, HeadKind, LineSpacingVal, ParaMix, ParaVals, TextPos,
    FIXED_FONTS, USED_COLORS_MAX,
};

/// 글자 모양의 언어 칸 수.
const LANGS: usize = 7;
/// 쪽 그림의 해상도(글꼴 이름에는 영향이 없다).
const SCREEN_DPI: f64 = 96.0;

/// 수정 번호마다 한 번 계산한 카탈로그와 계산한 횟수(시험에서 읽는다).
#[derive(Debug, Default)]
pub(crate) struct CatalogCache {
    cached: Option<(u64, DocCatalog)>,
    builds: u32,
}

impl CatalogCache {
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn builds(&self) -> u32 {
        self.builds
    }
}

fn css(color: u32) -> String {
    format!("#{:02x}{:02x}{:02x}", color & 0xFF, (color >> 8) & 0xFF, (color >> 16) & 0xFF)
}

fn char_vals(core: &DocumentCore, cs: &CharShape) -> CharVals {
    let doc_info = &core.document().doc_info;
    let font = doc_info
        .font_faces
        .first()
        .and_then(|l| l.get(usize::from(cs.font_ids[0])))
        .map(|f| f.name.clone())
        .unwrap_or_default();
    CharVals {
        font,
        size: u32::try_from(cs.base_size).unwrap_or(0),
        bold: cs.bold,
        italic: cs.italic,
        underline: !matches!(cs.underline_type, UnderlineType::None),
        color: css(cs.text_color),
        spacing: i32::from(cs.spacings[0]),
        ratio: u32::from(cs.ratios[0]),
        strike: cs.strikethrough,
        shade: deco::shade_of(cs),
    }
}

fn mix_of(vals: &[&CharVals]) -> CharMix {
    let Some(first) = vals.first() else {
        return CharMix::default();
    };
    // 값마다 모두 같을 때만 그 값.
    fn same<T: PartialEq + Clone>(vals: &[&CharVals], get: impl Fn(&CharVals) -> T) -> Option<T> {
        let v = get(vals[0]);
        vals.iter().all(|c| get(c) == v).then_some(v)
    }
    let _ = first;
    CharMix {
        font: same(vals, |c| c.font.clone()),
        size: same(vals, |c| c.size),
        bold: same(vals, |c| c.bold),
        italic: same(vals, |c| c.italic),
        underline: same(vals, |c| c.underline),
        color: same(vals, |c| c.color.clone()),
        spacing: same(vals, |c| c.spacing),
        ratio: same(vals, |c| c.ratio),
        strike: same(vals, |c| c.strike),
        shade: same(vals, |c| c.shade.clone()),
    }
}

/// 문단 `p`의 글자 `[s, e)`가 쓰는 모양 id(문서 차례, 겹침 없음). 글자가 없는 문단·빈 구간은 빈 열.
fn shape_ids(p: &Paragraph, s: usize, e: usize) -> Vec<u32> {
    let e = e.min(p.char_offsets.len());
    if s >= e {
        return Vec::new();
    }
    if p.char_shapes.is_empty() {
        return vec![0];
    }
    let mut out: Vec<u32> = Vec::new();
    for (i, r) in p.char_shapes.iter().enumerate() {
        // 첫 구간 앞의 글자는 첫 구간의 모양이다(rhwp `char_shape_runs`와 같다).
        let lo = if i == 0 { 0 } else { p.char_offsets.partition_point(|&o| o < r.start_pos) };
        let hi = p.char_shapes.get(i + 1).map_or(p.char_offsets.len(), |n| p.char_offsets.partition_point(|&o| o < n.start_pos));
        if lo < e && hi > s && lo < hi && !out.contains(&r.char_shape_id) {
            out.push(r.char_shape_id);
        }
    }
    out
}

/// 커서 자리(글자 `offset` 앞)의 모양 id: 앞 글자, 맨 앞이면 첫 글자. 글자가 없는 문단은 첫 구간의 모양.
fn caret_shape_id(p: &Paragraph, offset: usize) -> u32 {
    let len = p.char_offsets.len();
    if len == 0 {
        return p.char_shapes.first().map_or(0, |r| r.char_shape_id);
    }
    let at = offset.saturating_sub(1).min(len - 1);
    shape_ids(p, at, at + 1).first().copied().unwrap_or(0)
}

/// 범위의 첫 글자의 모양 번호. 커서거나 범위에 글자가 없으면 `start` 앞 글자의 것(`FormatState.chars_first`와 같은 자리).
pub(super) fn first_shape_id(core: &DocumentCore, start: &TextPos, end: &TextPos) -> Result<u32, EngineError> {
    for p in [start, end] {
        if p.offset > format::para_len(core, p)? {
            return Err(EngineError::bad_position());
        }
    }
    let (first, last) = (leaf_of(start), leaf_of(end));
    for leaf in first..=last {
        let p = paragraph(core, &at_para(start, leaf))?;
        let s = if leaf == first { start.offset as usize } else { 0 };
        let e = if leaf == last { end.offset as usize } else { p.char_offsets.len() };
        if let Some(&id) = shape_ids(p, s, e).first() {
            return Ok(id);
        }
    }
    let at = if first == last { start.offset as usize } else { 0 };
    Ok(caret_shape_id(paragraph(core, start)?, at))
}

fn align_of(a: Alignment) -> Align {
    match a {
        Alignment::Left => Align::Left,
        Alignment::Center => Align::Center,
        Alignment::Right => Align::Right,
        Alignment::Justify => Align::Justify,
        Alignment::Distribute => Align::Distribute,
        Alignment::Split => Align::Split,
    }
}

fn para_vals(ps: &ParaShape) -> ParaVals {
    let line_spacing = match ps.line_spacing_type {
        LineSpacingType::Percent => LineSpacingVal::Percent(u32::try_from(ps.line_spacing).unwrap_or(0)),
        LineSpacingType::Fixed => LineSpacingVal::Fixed(u32::try_from(ps.line_spacing).unwrap_or(0)),
        LineSpacingType::SpaceOnly | LineSpacingType::Minimum => LineSpacingVal::Other,
    };
    ParaVals {
        align: align_of(ps.alignment),
        line_spacing,
        indent: ps.indent,
        margin_left: ps.margin_left,
        margin_right: ps.margin_right,
        space_before: ps.spacing_before,
        space_after: ps.spacing_after,
        head: match ps.head_type {
            HeadType::None => HeadKind::None,
            HeadType::Bullet => HeadKind::Bullet,
            HeadType::Number => HeadKind::Number,
            HeadType::Outline => HeadKind::Outline,
        },
        level: ps.para_level,
    }
}

fn para_mix(vals: &[&ParaVals]) -> ParaMix {
    fn same<T: PartialEq + Clone>(vals: &[&ParaVals], get: impl Fn(&ParaVals) -> T) -> Option<T> {
        let v = get(vals[0]);
        vals.iter().all(|c| get(c) == v).then_some(v)
    }
    if vals.is_empty() {
        return ParaMix {
            align: None,
            line_spacing: None,
            indent: None,
            margin_left: None,
            margin_right: None,
            space_before: None,
            space_after: None,
            head: None,
            level: None,
        };
    }
    ParaMix {
        align: same(vals, |c| c.align),
        line_spacing: same(vals, |c| c.line_spacing),
        indent: same(vals, |c| c.indent),
        margin_left: same(vals, |c| c.margin_left),
        margin_right: same(vals, |c| c.margin_right),
        space_before: same(vals, |c| c.space_before),
        space_after: same(vals, |c| c.space_after),
        head: same(vals, |c| c.head),
        level: same(vals, |c| c.level),
    }
}

/// 문단 `leaf`번(같은 그릇)의 자리, 글자 0.
fn at_para(start: &TextPos, leaf: u32) -> TextPos {
    let mut q = TextPos { offset: 0, ..start.clone() };
    match q.cell.last_mut() {
        Some(s) => s.para = leaf,
        None => q.para = leaf,
    }
    q
}

fn leaf_of(p: &TextPos) -> u32 {
    p.cell.last().map_or(p.para, |s| s.para)
}

/// 범위에 든 문단 하나: 고른 글자의 모양 번호들, 문단 모양과 스타일 번호.
struct InPara {
    pos: TextPos,
    ids: Vec<u32>,
    shape: u16,
    style: u8,
}

/// 문단 값의 첫 글자 값과 다른 구간(`[s,e)`)이 쓰는 글자 모양 값 계산에 쓰는 표(id → 값).
struct CharTable<'a> {
    core: &'a DocumentCore,
    memo: HashMap<u32, CharVals>,
}

impl<'a> CharTable<'a> {
    fn get(&mut self, id: u32) -> CharVals {
        if let Some(v) = self.memo.get(&id) {
            return v.clone();
        }
        let cs = self.core.document().doc_info.char_shapes.get(id as usize);
        let v = match cs {
            Some(cs) => char_vals(self.core, cs),
            None => char_vals(self.core, &CharShape::default()),
        };
        self.memo.insert(id, v.clone());
        v
    }
}

/// 글자에 입힌 모양이 가리키는 한글 글꼴의 이름(본문, 칸, 머리말, 각주, 글상자 모두).
fn used_fonts(core: &DocumentCore) -> HashSet<&str> {
    let info = &core.document().doc_info;
    let faces = info.font_faces.first().map_or(&[][..], Vec::as_slice);
    let lettered = shape_use(core.document()).lettered;
    let shapes = info.char_shapes.iter().zip(lettered).filter(|(_, on)| *on);
    shapes.filter_map(|(s, _)| faces.get(usize::from(s.font_ids[0]))).map(|f| f.name.as_str()).collect()
}

/// 문서 한글 글꼴 표의 이름(`names`, 겹침 없음)마다 쪽 그림에 적히는 첫 이름. 바꿔 적는 규칙은 rhwp의 것을 그대로 부른다: 글꼴마다
/// 글자 모양 하나뿐인 모양 표를 만들어 풀게 한다.
pub(super) fn drawn_fonts(info: &DocInfo, names: &[String]) -> Vec<DocFont> {
    let faces = info.font_faces.first().map_or(&[][..], Vec::as_slice);
    let at = |name: &String| faces.iter().position(|f| f.name == *name).unwrap_or(0) as u16;
    let probe = DocInfo {
        font_faces: info.font_faces.clone(),
        char_shapes: names.iter().map(|n| CharShape { font_ids: [at(n); LANGS], ..CharShape::default() }).collect(),
        ..DocInfo::default()
    };
    let drawn = resolve_styles(&probe, SCREEN_DPI).char_styles;
    let first = |i: usize| drawn.get(i).map(|s| primary_font_name(s.font_family_for_lang(0)).to_string());
    names.iter().enumerate().map(|(i, n)| DocFont { name: n.clone(), drawn: first(i).filter(|d| !d.is_empty()).unwrap_or_else(|| n.clone()) }).collect()
}

impl DocEngine {
    /// 범위 `start..end`의 글자·문단 값. 그릇이 다르거나 `start > end`이거나 자리가 문서 밖이면 `BAD_POSITION`.
    /// 보기 전용 문서도 답한다(`locked`가 참). 고칠 수 있는 문서는 병합 기준을 먼저 만들어 잠금을 묻는다
    /// (못 만들면 보기 전용으로 바뀌고 `locked`는 참). 결과의 `doc_id`는 비워 둔다.
    pub fn format_state(&mut self, start: &TextPos, end: &TextPos) -> Result<FormatState, EngineError> {
        if !same_container(start, end) || cmp_pos(start, end).is_gt() {
            return Err(EngineError::bad_position());
        }
        for p in [start, end] {
            if p.offset > format::para_len(&self.core, p)? {
                return Err(EngineError::bad_position());
            }
        }
        let (first, last) = (leaf_of(start), leaf_of(end));
        let mut within: Vec<InPara> = Vec::new();
        let mut pen_mark = false;
        for leaf in first..=last {
            let pos = at_para(start, leaf);
            let p = paragraph(&self.core, &pos)?;
            let len = p.char_offsets.len() as u32;
            let s = if leaf == first { start.offset } else { 0 };
            let e = if leaf == last { end.offset } else { len };
            // 커서는 앞뒤 글자를 본다.
            pen_mark |= if start == end { deco::pen_marked(p, s.saturating_sub(1), len.min(e + 1)) } else { deco::pen_marked(p, s, e) };
            within.push(InPara { ids: shape_ids(p, s as usize, e as usize), shape: p.para_shape_id, style: p.style_id, pos });
        }
        // 명령은 잠긴 문단을 건너뛴다. 고칠 문단이 있으면 그 값만 센다: 잠긴 글의 값이 섞이면 켠 것을 다시 끌 수 없다.
        let open = self.open_paras(&within);
        let counted = if open.is_empty() { within.iter().collect() } else { open.clone() };
        let mut table = CharTable { core: &self.core, memo: HashMap::new() };
        let mut ids: Vec<u32> = Vec::new();
        let written = if counted.iter().all(|p| p.ids.is_empty()) { within.iter().collect() } else { counted.clone() };
        for id in written.iter().flat_map(|p| &p.ids) {
            if !ids.contains(id) {
                ids.push(*id);
            }
        }
        if ids.is_empty() {
            // 커서(빈 범위)는 앞 글자의 모양, 글자가 하나도 없는 여러 문단은 첫 문단 처음의 모양.
            let at = if first == last { start.offset as usize } else { 0 };
            ids.push(caret_shape_id(paragraph(table.core, start)?, at));
        }
        let mut para_ids: Vec<u16> = Vec::new();
        for p in &counted {
            if !para_ids.contains(&p.shape) {
                para_ids.push(p.shape);
            }
        }
        let mut vals: Vec<CharVals> = ids.iter().map(|&id| table.get(id)).collect();
        // 서식까지 붙인 바로 뒤에 칠 글은 붙인 글이 아니라 그 자리의 모양이다(`rich::NextLook`).
        if let Some(next) = self.history.next_look(start).filter(|_| start == end) {
            vals = vec![char_vals(table.core, next.brush.chars())];
        }
        let refs: Vec<&CharVals> = vals.iter().collect();
        let chars = mix_of(&refs);
        let chars_first = vals[0].clone();
        let default_ps = ParaShape::default();
        let pvals: Vec<ParaVals> = para_ids
            .iter()
            .map(|&id| para_vals(self.core.document().doc_info.para_shapes.get(usize::from(id)).unwrap_or(&default_ps)))
            .collect();
        let prefs: Vec<&ParaVals> = pvals.iter().collect();
        let paras = para_mix(&prefs);
        let paras_first = pvals[0].clone();
        let style = counted.iter().all(|p| p.style == counted[0].style).then(|| u32::from(counted[0].style));
        // 같은 종류의 뒤엣것과 개체를 품은 각주 문단은 고칠 수 없다(`zone::check`).
        let shut = zone_edit::is_margin(&self.core, start) && !zone_edit::is_first(&self.core, start)
            || within.iter().any(|p| zone::is_shut_note(&self.core, &p.pos));
        let locked = shut || open.is_empty();
        let shade_run = if start == end && !self.has_blocks() {
            deco::painted_run(&self.core.document().doc_info, paragraph(&self.core, start)?, start.offset)
        } else {
            None
        };
        let marked = |on: fn(&Mark) -> bool| self.has_blocks().then(|| ids.iter().all(|id| on(&marks::mark_by_id(&self.core, *id))));
        let (strike, code) = (marked(|m| m.strike > 0), marked(|m| m.code > 0));
        let page_break = start.cell.is_empty() && page_break::starts_page(paragraph(&self.core, start)?);
        let base = if self.editability.editable { self.ensure_base().ok() } else { None };
        let no_note = self.no_note(base.as_deref(), start);
        let no_endnote = self.no_endnote(base.as_deref(), start);
        let no_memo = self.no_memo(base.as_deref(), start, end);
        let link = if start.para == end.para && first == last { anchor::link_here(paragraph(&self.core, start)?, start.offset, end.offset) } else { None };
        let no_style = match &base {
            Some(b) => zone::caret_zone(&self.core, start).is_some() || within.iter().all(|p| self.style_locked(b, &p.pos)),
            None => true,
        };
        Ok(FormatState {
            doc_id: String::new(),
            revision: self.revision,
            chars,
            chars_first,
            paras,
            paras_first,
            style,
            locked,
            page_break,
            block: None,
            strike,
            code,
            no_note,
            no_endnote,
            no_memo,
            shade_run,
            pen_mark,
            no_style,
            link,
        })
    }

    /// 범위의 문단에서 고칠 수 있는 것만(보기 전용이면 없다).
    fn open_paras<'p>(&mut self, within: &'p [InPara]) -> Vec<&'p InPara> {
        let base = if self.editability.editable { self.ensure_base().ok() } else { None };
        let Some(base) = base else { return Vec::new() };
        #[cfg(feature = "testkit")]
        if self.skip_locks {
            return within.iter().collect();
        }
        within.iter().filter(|p| !self.pos_locked(&base, &p.pos, Need::Text)).collect()
    }

    /// 문서의 스타일·글꼴 후보·쓰인 색·번호·글머리표 유무. 수정 번호마다 한 번 계산한다. `doc_id`는 비워 둔다.
    pub fn catalog(&mut self) -> Result<DocCatalog, EngineError> {
        if let Some((rev, c)) = &self.catalog.cached {
            if *rev == self.revision {
                return Ok(c.clone());
            }
        }
        let font_addable = self.catalog_font_addable();
        let core = &self.core;
        let mut fonts: Vec<String> = Vec::new();
        if let Some(l) = core.document().doc_info.font_faces.first() {
            for f in l {
                if !fonts.contains(&f.name) {
                    fonts.push(f.name.clone());
                }
            }
        }
        let used = used_fonts(core);
        let named: Vec<String> = fonts.iter().filter(|n| used.contains(n.as_str())).cloned().collect();
        let doc_fonts = drawn_fonts(&core.document().doc_info, &named);
        for f in FIXED_FONTS {
            if !fonts.iter().any(|n| n == f) {
                fonts.push(f.to_string());
            }
        }
        let cat = DocCatalog {
            doc_id: String::new(),
            revision: self.revision,
            styles: style::para_styles(core),
            fonts,
            doc_fonts,
            colors: used_colors(core),
            bullet: style::first_bullet(core),
            numbering: style::first_numbering(core),
            font_addable,
        };
        self.catalog.builds += 1;
        self.catalog.cached = Some((self.revision, cat.clone()));
        Ok(cat)
    }

    /// 이 문서가 글꼴을 바꿀 수 있는가: 그 문서의 `PreserveBase.font_addable`. hwp는 기준이 없어도 참이고,
    /// 고칠 수 없는 문서는 값을 볼 뿐이라 참이다. hwpx는 기준을 먼저 만든다(못 만들면 참).
    fn catalog_font_addable(&mut self) -> bool {
        let v = if let Some(b) = self.save_slot.base() {
            b.font_addable
        } else if self.editability.editable && self.format == crate::protocol::DocFormat::Hwpx {
            self.ensure_base().map_or(true, |b| b.font_addable)
        } else {
            true
        };
        format::base_font_addable(v)
    }

    /// 시험용: 카탈로그를 계산한 횟수.
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn catalog_builds_for_test(&self) -> u32 {
        self.catalog.builds()
    }
}

/// 본문(표 칸 안 포함) 글에 쓰인 색을 많이 쓴 차례로 최대 `USED_COLORS_MAX`개. 검정은 뺀다.
fn used_colors(core: &DocumentCore) -> Vec<String> {
    let mut by_shape: HashMap<u32, usize> = HashMap::new();
    let mut order: Vec<u32> = Vec::new();
    let mut count = |p: &Paragraph| {
        for id in shape_ids(p, 0, p.char_offsets.len()) {
            // 문단 안 모양별 글자 수를 센다.
            let n = chars_of(p, id);
            if by_shape.insert(id, by_shape.get(&id).copied().unwrap_or(0) + n).is_none() {
                order.push(id);
            }
        }
    };
    for sec in &core.document().sections {
        for p in &sec.paragraphs {
            walk(p, &mut count);
        }
    }
    let mut by_color: Vec<(String, usize)> = Vec::new();
    for id in order {
        let Some(cs) = core.document().doc_info.char_shapes.get(id as usize) else { continue };
        let c = css(cs.text_color);
        let n = by_shape.get(&id).copied().unwrap_or(0);
        match by_color.iter_mut().find(|(k, _)| *k == c) {
            Some((_, m)) => *m += n,
            None => by_color.push((c, n)),
        }
    }
    by_color.retain(|(c, _)| c != "#000000");
    // 많이 쓴 차례(같으면 먼저 나온 것).
    by_color.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    by_color.into_iter().take(USED_COLORS_MAX).map(|(c, _)| c).collect()
}

/// 문단 `p`에서 모양 `id`를 쓰는 글자 수.
fn chars_of(p: &Paragraph, id: u32) -> usize {
    let len = p.char_offsets.len();
    if p.char_shapes.is_empty() {
        return if id == 0 { len } else { 0 };
    }
    let mut n = 0;
    for (i, r) in p.char_shapes.iter().enumerate() {
        if r.char_shape_id != id {
            continue;
        }
        let lo = if i == 0 { 0 } else { p.char_offsets.partition_point(|&o| o < r.start_pos) };
        let hi = p.char_shapes.get(i + 1).map_or(len, |nx| p.char_offsets.partition_point(|&o| o < nx.start_pos));
        n += hi.saturating_sub(lo);
    }
    n
}

/// 문단과 그 안 표 칸의 문단을 문서 차례로 돌린다.
fn walk(p: &Paragraph, f: &mut impl FnMut(&Paragraph)) {
    f(p);
    for c in &p.controls {
        if let Control::Table(t) = c {
            for cell in &t.cells {
                for q in &cell.paragraphs {
                    walk(q, f);
                }
            }
        }
    }
}
