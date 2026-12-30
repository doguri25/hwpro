//! 마크다운 문서의 글자 표시(W3): 굵게·기울임·취소선·코드·링크를 화면 문서의 글자 모양에 적고 되읽는다.
//!
//! 표시를 따로 적어 두지 않고 글자 모양 자체를 원본으로 삼는다. 문단을 나누고 합치고 지우면 rhwp가 글자 모양 구간을 함께
//! 옮기고 되돌리기도 되살리므로, 링크 주소와 기호의 꼴(`**`·`__`)까지 늘 글자를 따라온다.
//!
//! 보이는 모양(굵게 등)만으로는 제목의 굵은 글과 `**`, 링크의 주소, 기호의 꼴을 알 수 없어 글자 모양마다 꼬리표를 단다.
//! 자리는 그림자다: 그림자가 없는 글자(`shadow_type` 0)의 그림자 색과 가로 거리는 그려지지 않고 rhwp의 구역 다시 짜기와
//! 지은 문서를 다시 여는 길(hwpx)에서 그대로 남는다. 가로 거리가 음수(-1..=-32)면 꼬리표다. 표시가 없는 글자는 지금까지의
//! 모양 그대로이고 꼬리표가 없으므로, 표시가 없는 마크다운 문서와 ODT 문서는 달라지는 것이 없다.
//!
//! 꼬리표 비트(낮은 쪽부터): 바탕 3(0 본문, 1~6 제목), 굵게 2, 기울임 2, 취소선 2, 백틱 수 3, 줄바꿈 1. 낮은 8비트는 그림자
//! 색의 아래 바이트, 나머지 5비트는 가로 거리, 링크 번호 16비트는 그림자 색의 위 두 바이트에 든다.

use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::model::style::{CharShape, UnderlineType};
use rhwp::DocumentCore;
use serde_json::json;

use super::build::{self, ParaKind};
use super::cell;
use super::error::EngineError;
use super::quick;
use super::DocEngine;
use crate::markdown::inline::typed_between;
use crate::markdown::{Mark, Rich};
use crate::protocol::{CharProps, TextPos};

/// 링크 글자 색(#0563c1, rhwp 색은 파랑이 위).
const LINK_COLOR: u32 = 0x00C1_6305;
/// 줄 안 코드의 바탕색(#eeeeee).
const CODE_SHADE: u32 = 0x00EE_EEEE;

fn tag_of(base: ParaKind, m: Mark) -> (u32, i8) {
    let base = if let ParaKind::Heading(n) = base { u32::from(n) } else { 0 };
    let bits = base
        | u32::from(m.bold) << 3
        | u32::from(m.italic) << 5
        | u32::from(m.strike) << 7
        | u32::from(m.code) << 9
        | u32::from(m.soft) << 12;
    (u32::from(m.link) << 8 | (bits & 0xFF), -1 - (bits >> 8) as i8)
}

/// 글자 모양의 꼬리표: 바탕(본문이나 제목)과 표시. 꼬리표가 없으면 None.
pub(super) fn read_tag(cs: &CharShape) -> Option<(ParaKind, Mark)> {
    if cs.shadow_type != 0 || !(-32..=-1).contains(&cs.shadow_offset_x) {
        return None;
    }
    let bits = (cs.shadow_color & 0xFF) | u32::from((-1 - cs.shadow_offset_x) as u8) << 8;
    let field = |at: u32, len: u32| (bits >> at & ((1 << len) - 1)) as u8;
    let base = match field(0, 3) {
        0 => ParaKind::Body,
        n => ParaKind::Heading(n),
    };
    let m = Mark {
        bold: field(3, 2),
        italic: field(5, 2),
        strike: field(7, 2),
        code: field(9, 3),
        soft: field(12, 1) > 0,
        link: (cs.shadow_color >> 8) as u16,
    };
    Some((base, m))
}

pub(super) fn mark_by_id(core: &DocumentCore, id: u32) -> Mark {
    core.document().doc_info.char_shapes.get(id as usize).and_then(read_tag).map_or_else(Mark::default, |t| t.1)
}

/// 표시 `m`을 단 글자 모양의 id. 문서의 모양 표에 없으면 바탕 모양에서 만들어 넣는다. 지은 문서가 아니면 None.
pub(super) fn shape_id(core: &mut DocumentCore, base: ParaKind, m: Mark) -> Option<u32> {
    let base = if matches!(base, ParaKind::Heading(_)) { base } else { ParaKind::Body };
    let (_, plain) = build::ids_of(core, base)?;
    if m == Mark::default() {
        return Some(plain);
    }
    let tag = tag_of(base, m);
    let shapes = &core.document().doc_info.char_shapes;
    if let Some(i) = shapes.iter().position(|cs| read_tag(cs).is_some() && (cs.shadow_color, cs.shadow_offset_x) == tag) {
        return u32::try_from(i).ok();
    }
    let mut cs = shapes.get(plain as usize)?.clone();
    cs.raw_data = None;
    cs.bold |= m.bold > 0;
    cs.italic |= m.italic > 0;
    cs.strikethrough |= m.strike > 0;
    if m.code > 0 {
        let (_, code) = build::ids_of(core, ParaKind::Code)?;
        cs.font_ids = shapes.get(code as usize)?.font_ids;
        cs.shade_color = CODE_SHADE;
    }
    if m.link > 0 {
        cs.text_color = LINK_COLOR;
        cs.underline_type = UnderlineType::Bottom;
        cs.underline_color = LINK_COLOR;
    }
    (cs.shadow_color, cs.shadow_offset_x) = tag;
    let shapes = &mut core.document_mut().doc_info.char_shapes;
    shapes.push(cs);
    u32::try_from(shapes.len() - 1).ok()
}

/// 문단의 글자마다 글자 모양 id.
pub(super) fn ids(p: &Paragraph) -> impl Iterator<Item = u32> + '_ {
    let mut k = 0;
    p.char_offsets.iter().map(move |o| {
        while p.char_shapes.get(k + 1).is_some_and(|r| r.start_pos <= *o) {
            k += 1;
        }
        p.char_shapes.get(k).map_or(0, |r| r.char_shape_id)
    })
}

/// 문단의 글과 표시.
pub(super) fn rich_of(core: &DocumentCore, p: &Paragraph) -> Rich {
    let mut last = None;
    let marks = ids(p).map(|id| match last {
        Some((i, m)) if i == id => m,
        _ => {
            let m = mark_by_id(core, id);
            last = Some((id, m));
            m
        }
    });
    p.text.chars().zip(marks).collect()
}

/// 구역 0의 문단(최상위나 표 칸).
pub(super) fn para<'a>(core: &'a DocumentCore, at: &TextPos) -> Option<&'a Paragraph> {
    if at.cell.is_empty() {
        return core.document().sections.first()?.paragraphs.get(at.para as usize);
    }
    cell::cell_paragraph(core, at).ok()
}

/// 구역 0의 최상위 문단 자리.
fn top(at: usize) -> TextPos {
    TextPos { section: 0, para: at as u32, offset: 0, cell: Vec::new() }
}

/// 문단의 바탕 글자 모양(제목이거나 본문).
pub(super) fn base_of(core: &DocumentCore, p: &Paragraph) -> ParaKind {
    match build::kind_of(core, p) {
        Some(k @ ParaKind::Heading(_)) => k,
        _ => ParaKind::Body,
    }
}

pub(super) fn none() -> EngineError {
    EngineError::edit_failed("표시를 달 글자 모양이 없음")
}

/// 글자 `from`부터의 글에 표시 구간을 입힌다.
fn put_runs(core: &mut DocumentCore, at: &TextPos, from: u32, base: ParaKind, runs: &[(u32, Mark)]) -> Result<(), EngineError> {
    let mut json = Vec::with_capacity(runs.len());
    let mut end = from;
    for (n, m) in runs {
        let id = shape_id(core, base, *m).ok_or_else(none)?;
        json.push(json!({ "startOffset": end, "endOffset": end + n, "charShapeId": id }));
        end += n;
    }
    let json = serde_json::Value::Array(json).to_string();
    let (para, from, end) = (at.para as usize, from as usize, end as usize);
    let set = if at.cell.is_empty() {
        core.set_char_shape_runs_native(0, para, from, end, &json)
    } else {
        core.set_char_shape_runs_in_cell_by_path_native(0, para, &cell::path_of(at), from, end, &json)
    };
    set.map(drop).map_err(|e| EngineError::edit_failed(format!("표시 입히기: {e}")))
}

/// 지을 때: 글을 넣은 문단에 표시 구간을 입힌다. 모형만 고치므로 다 지은 뒤 구역을 다시 조판해야 한다(`build::fill`).
pub(super) fn build_runs(core: &mut DocumentCore, at: usize, kind: ParaKind, runs: &[(u32, Mark)]) -> Result<(), EngineError> {
    quick::put_runs(core, &top(at), 0, kind, runs)
}

/// 이 자리에 칠 글의 표시(`Rich::typed_mark`와 같은 규칙). 빈 문단은 그 문단의 모양을 잇는다(코드와 링크는 빼고).
pub(super) fn typed_at(core: &DocumentCore, pos: &TextPos) -> Mark {
    let Some(p) = para(core, pos) else { return Mark::default() };
    if p.char_offsets.is_empty() {
        return empty_mark(core, p);
    }
    let near = |i: Option<u32>| i.and_then(|i| ids(p).nth(i as usize)).map(|id| mark_by_id(core, id));
    typed_between(near(pos.offset.checked_sub(1)), near(Some(pos.offset)))
}

fn empty_mark(core: &DocumentCore, p: &Paragraph) -> Mark {
    let m = p.char_shapes.last().map_or_else(Mark::default, |r| mark_by_id(core, r.char_shape_id));
    Mark { code: 0, link: 0, soft: false, ..m }
}

/// 방금 넣은 글 `n`글자의 표시를 `m`으로 맞춘다. rhwp는 늘 앞 글자의 모양을 잇는다.
pub(super) fn settle(core: &mut DocumentCore, pos: &TextPos, n: u32, m: Mark) -> Result<(), EngineError> {
    let Some(p) = para(core, pos) else { return Ok(()) };
    if ids(p).skip(pos.offset as usize).take(n as usize).all(|id| mark_by_id(core, id) == m) {
        return Ok(());
    }
    let base = base_of(core, p);
    put_runs(core, pos, pos.offset, base, &[(n, m)])
}

/// 마크다운이 받는 글자 값(굵게·기울임·취소선·코드·링크)만 있는가.
pub(crate) fn only_marks(p: &CharProps) -> bool {
    CharProps { bold: None, italic: None, strike: None, code: None, link: None, ..p.clone() } == CharProps::default()
}

/// 글자 값을 표시로 옮긴다. 이미 켜져 있던 기호의 꼴은 지킨다. 제목 글은 늘 굵으므로 켜도 달라지지 않고, 끄면 안의 `**`만 걷는다.
pub(crate) fn apply_props(m: Mark, p: &CharProps, heading: bool) -> Mark {
    let set = |now: u8, want: Option<bool>| match want {
        Some(true) => now.max(1),
        Some(false) => 0,
        None => now,
    };
    let bold = if heading && p.bold == Some(true) { m.bold } else { set(m.bold, p.bold) };
    Mark { bold, italic: set(m.italic, p.italic), strike: set(m.strike, p.strike), code: set(m.code, p.code), link: p.link.unwrap_or(m.link), ..m }
}

/// `FormatChars` 하나가 문단 하나에 할 일. 달라지는 것이 없으면 None.
pub(super) fn plan(core: &DocumentCore, pos: &TextPos, span: (u32, u32), props: &CharProps) -> Option<Rich> {
    let p = para(core, pos)?;
    let heading = matches!(base_of(core, p), ParaKind::Heading(_));
    let old = rich_of(core, p);
    let mut new = old.clone();
    new.update(span.0, span.1, |m| apply_props(m, props, heading));
    (new != old).then_some(new)
}

/// `plan`이 정한 표시를 문단 전체에 입힌다.
pub(super) fn put(core: &mut DocumentCore, pos: &TextPos, new: &Rich) -> Result<(), EngineError> {
    let base = para(core, pos).map(|p| base_of(core, p)).ok_or_else(EngineError::bad_position)?;
    put_runs(core, pos, 0, base, new.runs())
}

/// 문단의 종류를 바꿀 때: 글자마다 표시는 두고 바탕만 바꾼다(모형만. 줄을 다시 재는 것은 부르는 쪽). 빈 문단에는 표시를
/// 남기지 않는다.
pub(super) fn rebase(core: &mut DocumentCore, section: usize, at: usize, kind: ParaKind) -> Result<(), EngineError> {
    let p = core.document().sections.get(section).and_then(|s| s.paragraphs.get(at)).ok_or_else(EngineError::bad_position)?;
    let mut refs: Vec<(u32, Mark)> = vec![(0, Mark::default())];
    if !p.char_offsets.is_empty() {
        refs = p.char_shapes.iter().map(|r| (r.start_pos, mark_by_id(core, r.char_shape_id))).collect();
        // 첫 문단 앞머리(구역·단 정의)의 구간은 글이 아니므로 첫 글자의 모양에 붙인다.
        let first = p.char_offsets[0];
        let lead = refs.iter().take_while(|r| r.0 <= first).count();
        refs.drain(..lead.saturating_sub(1));
        if let Some(r) = refs.first_mut() {
            r.0 = 0;
        }
    }
    let mut out: Vec<CharShapeRef> = Vec::with_capacity(refs.len());
    for (start_pos, m) in refs {
        let char_shape_id = shape_id(core, kind, m).ok_or_else(none)?;
        if out.last().is_none_or(|r| r.char_shape_id != char_shape_id) {
            out.push(CharShapeRef { start_pos, char_shape_id });
        }
    }
    core.document_mut().sections[section].paragraphs[at].char_shapes = out;
    Ok(())
}

impl DocEngine {
    /// 본문이나 표 칸의 글자 하나의 표시. 그 자리에 글자가 없으면 None.
    pub(crate) fn mark_of_char(&self, at: &TextPos) -> Option<Mark> {
        let p = para(&self.core, at).filter(|_| at.section == 0 && at.cell.len() < 2)?;
        ids(p).nth(at.offset as usize).map(|id| mark_by_id(&self.core, id))
    }

    /// 구역 0의 최상위 문단 하나의 글과 표시. 조합 중인 임시 글도 든다.
    pub fn para_rich(&self, at: u32) -> Option<Rich> {
        self.rich_at(&top(at as usize))
    }

    /// 구역 0의 문단 하나(최상위나 표 칸)의 글과 표시.
    pub(crate) fn rich_at(&self, at: &TextPos) -> Option<Rich> {
        para(&self.core, at).map(|p| rich_of(&self.core, p))
    }

    /// 구역 0의 최상위 문단마다 글과 표시.
    pub(crate) fn para_riches(&self) -> Vec<Rich> {
        let paras = self.core.document().sections.first().map_or(&[][..], |s| &s.paragraphs);
        paras.iter().map(|p| rich_of(&self.core, p)).collect()
    }

    /// 빈 문단에 칠 글의 표시.
    pub(crate) fn empty_mark(&self, at: &TextPos) -> Mark {
        para(&self.core, at).filter(|p| p.char_offsets.is_empty()).map_or_else(Mark::default, |p| empty_mark(&self.core, p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_read_back() {
        let marks = [
            Mark { soft: true, ..Mark::default() },
            Mark { bold: 2, italic: 1, strike: 2, code: 7, link: u16::MAX, soft: true },
            Mark { bold: 1, link: 1, ..Mark::default() },
        ];
        for m in marks {
            for base in [ParaKind::Body, ParaKind::Heading(1), ParaKind::Heading(6)] {
                let (shadow_color, shadow_offset_x) = tag_of(base, m);
                assert!(shadow_color <= 0x00FF_FFFF);
                let cs = CharShape { shadow_type: 0, shadow_color, shadow_offset_x, ..CharShape::default() };
                assert_eq!(read_tag(&cs), Some((base, m)));
            }
        }
        assert_eq!(read_tag(&CharShape::default()), None);
    }
}
