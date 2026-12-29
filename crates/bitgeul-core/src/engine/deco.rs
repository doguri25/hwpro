//! 한글 문서의 글자 꾸밈: 취소선과 형광펜(`CharProps.strike`·`shade`).
//!
//! 형광펜은 글자 모양의 음영 색이다(형광펜 필드는 rhwp가 편집기 표시로만 그려 인쇄에서 빠지므로 보존만 한다). 둘 다 글의 폭이나
//! 높이를 바꾸지 않으므로 줄은 그대로 두고 글자 모양 번호만 바꾼다(`Stroke::Deco`). 글자가 아니라 모양 구간마다 바꾼다: 글 사이의
//! 각주 번호나 그림은 제 글자 모양을 지니며, 옆 글자의 번호로 덮으면 크기와 색을 잃는다. rhwp의 값 명령(JSON)을 쓰지 않는 까닭:
//! - 음영 '없음'(`0xFFFFFFFF`)은 그 명령으로 줄 수 없다. 흰색으로 대신하면 색 있는 칸에서 흰 띠가 드러난다.
//! - 이미 그은 취소선의 모양(두 줄 따위)을 지킨다. 범위에서 아직 긋지 않은 글만 바꾼다.
//! - 켰다 끄면 새 모양을 남기지 않고 본디 모양으로 돌아간다(`same_look`, `Seen`).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use rhwp::model::color;
use rhwp::model::document::DocInfo;
use rhwp::model::paragraph::{CharShapeRef, Paragraph};
use rhwp::model::style::{CharShape, CharShapeMods};
use rhwp::DocumentCore;

use super::brush::{self, Stroke};
use super::error::EngineError;
use super::format::{self, Job, Target};
use crate::protocol::{CharProps, EditCmd, TextPos, NO_SHADE};

/// 긋지 않은 글의 취소선 자리표. 한/글은 긋지 않은 글에도 취소선 비트를 켜고 모양에 이 값을 넣는다(그래서 켤 때 모양도 준다).
const SOLID: u8 = 0;

/// 글자 모양 속성에서 취소선이 차지하는 비트(18~20 여부, 26~29 모양). 참값은 `strikethrough`·`strike_shape`에 있다.
const STRIKE_BITS: u32 = 0b111 << 18 | 0b1111 << 26;

/// 받을 수 있는 형광펜 값인가: `none` 또는 `#rrggbb`. 검정과 흰색은 rhwp가 그리지 않아 켜도 보이지 않으므로 받지 않는다.
pub(super) fn shade_ok(s: &str) -> bool {
    s == NO_SHADE || (format::color_ok(s) && rgb(s).is_some_and(|c| color::char_shade(c).is_some()))
}

/// `#rrggbb` → HWP의 색(`0x00BBGGRR`). 그 꼴이 아니면(`none`) `None`.
fn rgb(s: &str) -> Option<u32> {
    let v = u32::from_str_radix(s.strip_prefix('#')?, 16).ok()?;
    Some((v & 0xFF) << 16 | (v & 0xFF00) | v >> 16)
}

/// 글자 모양의 음영 색을 화면의 말로(`none` 또는 `#rrggbb`). 쪽에 그려지지 않는 검정과 흰색도 '없음'이다.
pub(super) fn shade_of(cs: &CharShape) -> String {
    match color::char_shade(cs.shade_color) {
        Some(c) => format!("#{:02x}{:02x}{:02x}", c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF),
        None => NO_SHADE.to_string(),
    }
}

/// 꾸밈과 다른 글자 값이 섞인 명령이면 둘로 나눈 것(다른 값 먼저).
pub(super) fn split(cmd: &EditCmd) -> Option<[EditCmd; 2]> {
    let EditCmd::FormatChars { start, end, props } = cmd else { return None };
    let deco = CharProps { strike: props.strike, shade: props.shade.clone(), ..CharProps::default() };
    let rest = CharProps { strike: None, shade: None, ..props.clone() };
    let of = |props| EditCmd::FormatChars { start: start.clone(), end: end.clone(), props };
    (deco != CharProps::default() && rest != CharProps::default()).then(|| [of(rest), of(deco)])
}

/// 꾸밈만 주는 명령인가. 모형의 모양 번호만 바꾼다.
pub(super) fn only(cmd: &EditCmd) -> bool {
    matches!(cmd, EditCmd::FormatChars { props, .. } if (props.strike.is_some() || props.shade.is_some()) && split(cmd).is_none())
}

/// 문단의 모양 구간: (글 흐름의 처음 자리, 글자 모양 번호).
pub(crate) type Refs = Vec<(u32, u32)>;

/// 문단마다 꾸밈을 주기 전의 모양 구간. 켰다 끄면 받은 구간 그대로 돌아가게 한다: 문서에 똑같은 모양이 둘이거나 같은 번호로 나뉜 구간이
/// 있으면 모습만 보고는 어느 것이었는지 알 수 없다. 구간은 글의 자리이므로 그때의 글(`words`)과 함께 두고 글이 같을 때만 쓴다.
#[derive(Default)]
pub(crate) struct Seen(HashMap<TextPos, Vec<(u64, Refs)>>);

/// 문단 하나에 기억할 꼴의 수. 켜고 끄기를 되풀이하면 같은 꼴이 돌아온다.
const SEEN_MAX: usize = 8;

impl Seen {
    /// `new`와 모습이 같은 앞의 구간이 있으면 그것을 쓴다. 바꾸기 전의 `own`을 기억한다. 넘치면 다른 글의 것부터 버린다.
    fn swap(&mut self, info: &DocInfo, at: &TextPos, words: u64, own: Refs, new: Refs) -> Refs {
        let list = self.0.entry(TextPos { offset: 0, ..at.clone() }).or_default();
        let like = |refs: &Refs| list.iter().find(|(w, r)| *w == words && same_looks(info, r, refs)).map(|(_, r)| r.clone());
        let (was, known) = (like(&new), like(&own).is_some());
        if !known {
            if list.len() == SEEN_MAX {
                if let Some(i) = list.iter().position(|(w, _)| *w != words) {
                    list.remove(i);
                }
            }
            if list.len() < SEEN_MAX {
                list.push((words, own));
            }
        }
        was.unwrap_or(new)
    }
}

/// 문단의 글과 그 자리(글 사이의 컨트롤까지)를 가리키는 값.
fn words(p: &Paragraph) -> u64 {
    let mut h = DefaultHasher::new();
    (&p.text, &p.char_offsets, p.char_count).hash(&mut h);
    h.finish()
}

/// 모습이 같은 구간 목록인가. 이어진 같은 모습은 하나로 보고, 보이지 않는 음영은 '없음'으로 본다.
fn same_looks(info: &DocInfo, a: &[(u32, u32)], b: &[(u32, u32)]) -> bool {
    let shape = |id: u32| info.char_shapes.get(id as usize);
    let same = |a: u32, b: u32| {
        let seen = |s: &CharShape| CharShape { shade_color: color::char_shade(s.shade_color).unwrap_or(color::NONE), ..s.clone() };
        a == b || shape(a).zip(shape(b)).is_some_and(|(a, b)| same_look(&seen(a), &seen(b)))
    };
    let merged = |refs: &[(u32, u32)]| {
        let mut out: Refs = Vec::new();
        for (at, id, _) in segments(refs) {
            if out.last().is_none_or(|l| !same(l.1, id)) {
                out.push((at, id));
            }
        }
        out
    };
    let (a, b) = (merged(a), merged(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a.0 == b.0 && same(a.1, b.1))
}

/// 꾸밈 명령이면 문단마다 할 일(이미 그 값이면 `None`). 다른 명령이면 `None`. 모양 표에 새 모양을 덧붙일 수 있다.
pub(super) fn plan(core: &mut DocumentCore, cmd: &EditCmd, targets: &[Target], seen: &mut Seen) -> Result<Option<Vec<Option<Job>>>, EngineError> {
    let EditCmd::FormatChars { props, .. } = cmd else { return Ok(None) };
    if props.strike.is_none() && props.shade.is_none() {
        return Ok(None);
    }
    if split(cmd).is_some() {
        return Err(EngineError::edit_failed("글자 꾸밈: 다른 값과 섞인 명령"));
    }
    let mut made: HashMap<u32, u32> = HashMap::new();
    let mut jobs = Vec::with_capacity(targets.len());
    for t in targets {
        // 할 일이 있는지는 글자로 정한다. 글자가 모두 그 값이면 사이의 컨트롤만 다르더라도 그대로 둔다.
        let mut changed = false;
        for (_, _, id) in brush::runs(format::paragraph(core, &t.pos)?, t.span.0, t.span.1) {
            changed |= dressed(core, &mut made, id, props)? != id;
        }
        if !changed {
            jobs.push(None);
            continue;
        }
        let p = brush::para_mut(core, &t.pos)?;
        let own: Refs = p.char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect();
        let span = reach(p, t.span);
        let new = mapped(&own, span, |id| dressed(core, &mut made, id, props))?;
        let words = words(format::paragraph(core, &t.pos)?);
        let new = seen.swap(&core.document().doc_info, &t.pos, words, own, new);
        jobs.push(Some(Job::Look(Stroke::Deco(new))));
    }
    Ok(Some(jobs))
}

/// 구간 `own`에서 글 흐름의 `[from, to)`에 든 모양을 `map`이 준 번호로 바꾼 구간들.
fn mapped(own: &Refs, (from, to): (u32, u32), mut map: impl FnMut(u32) -> Result<u32, EngineError>) -> Result<Refs, EngineError> {
    let mut new: Refs = Vec::new();
    for (start, id, end) in segments(own) {
        let a = from.clamp(start, end);
        let b = to.clamp(a, end);
        let mid = if a < b { map(id)? } else { id };
        for (at, until, id) in [(start, a, id), (a, b, mid), (b, end, id)] {
            if at < until && new.last().is_none_or(|l| l.1 != id) {
                new.push((at, id));
            }
        }
    }
    Ok(new)
}

/// 글자 `[s, e)`의 모양마다 `mods`가 준 값으로 바꾼다(`None`이면 그대로). 글의 너비와 높이를 바꾸지 않는 값에만 쓴다: 줄은 그대로 둔다.
pub(super) fn restyle(core: &mut DocumentCore, at: &TextPos, span: (u32, u32), mods: impl Fn(&CharShape) -> Option<CharShapeMods>) -> Result<(), EngineError> {
    let p = brush::para_mut(core, at)?;
    let own: Refs = p.char_shapes.iter().map(|r| (r.start_pos, r.char_shape_id)).collect();
    let span = reach(p, span);
    let new = mapped(&own, span, |id| {
        let base = core.document().doc_info.char_shapes.get(id as usize).ok_or_else(|| EngineError::edit_failed("글자 꾸밈: 없는 글자 모양"))?;
        let new = mods(base).map(|m| m.apply_to(base)).filter(|new| !same_look(new, base));
        Ok(new.map_or(id, |new| known(core, new)))
    })?;
    Stroke::Deco(new).put(brush::para_mut(core, at)?);
    Ok(())
}

/// `dress`를 모양마다 한 번만.
fn dressed(core: &mut DocumentCore, made: &mut HashMap<u32, u32>, old: u32, props: &CharProps) -> Result<u32, EngineError> {
    if let Some(&new) = made.get(&old) {
        return Ok(new);
    }
    let new = dress(core, old, props)?;
    made.insert(old, new);
    Ok(new)
}

/// 모양 구간 `(처음, 번호, 끝)`. 첫 구간은 제 처음 앞의 글자에도 쓰이고, 구간이 없는 문단의 글은 0번 모양이다(rhwp와 같다).
fn segments(refs: &[(u32, u32)]) -> impl Iterator<Item = (u32, u32, u32)> + '_ {
    let end = |i: usize| refs.get(i + 1).map_or(u32::MAX, |n| n.0);
    (0..refs.len().max(1)).map(move |i| match refs.get(i) {
        Some(&(at, id)) => (if i == 0 { 0 } else { at }, id, end(i)),
        None => (0, 0, u32::MAX),
    })
}

/// 글자 `[s, e)`(글이 없는 문단은 `(0, 0)`)에 모양을 줄 때 바뀌는 자리(글 흐름의 UTF-16 `[처음, 끝)`). 링크의 끝과 문단 끝의 규칙을
/// 베끼지 않고 rhwp에 맡긴다: 온 문단을 한 모양으로 두고 다른 번호를 입혀 어디가 바뀌는지 본다.
fn reach(p: &mut Paragraph, (s, e): (u32, u32)) -> (u32, u32) {
    if p.char_offsets.is_empty() {
        return (0, u32::MAX);
    }
    let own = std::mem::replace(&mut p.char_shapes, vec![CharShapeRef { start_pos: 0, char_shape_id: 0 }]);
    p.apply_char_shape_range(s as usize, e as usize, 1);
    let cut = std::mem::replace(&mut p.char_shapes, own);
    let at = cut.iter().position(|r| r.char_shape_id == 1);
    at.map_or((0, 0), |i| (cut[i].start_pos, cut.get(i + 1).map_or(u32::MAX, |n| n.start_pos)))
}

/// 모양 `old`에 꾸밈을 준 모양의 번호. 이미 그 값이면 `old`.
fn dress(core: &mut DocumentCore, old: u32, props: &CharProps) -> Result<u32, EngineError> {
    let info = &core.document().doc_info;
    let base = info.char_shapes.get(old as usize).ok_or_else(|| EngineError::edit_failed("글자 꾸밈: 없는 글자 모양"))?;
    let strike = props.strike.filter(|on| *on != base.strikethrough);
    let shade = props.shade.as_ref().filter(|s| **s != shade_of(base));
    if strike.is_none() && shade.is_none() {
        return Ok(old);
    }
    let new = CharShapeMods {
        strikethrough: strike,
        strike_shape: strike.filter(|on| *on).map(|_| SOLID),
        shade_color: shade.map(|s| rgb(s).unwrap_or(color::NONE)),
        ..CharShapeMods::default()
    }
    .apply_to(base);
    Ok(known(core, new))
}

/// `new`와 뜻이 같은 글자 모양의 번호. 없으면 문서의 표에 덧붙인다.
fn known(core: &mut DocumentCore, new: CharShape) -> u32 {
    if let Some(at) = core.document().doc_info.char_shapes.iter().position(|s| same_look(s, &new)) {
        return at as u32;
    }
    let info = &mut core.document_mut().doc_info;
    info.char_shapes.push(new);
    info.raw_stream_dirty = true;
    info.char_shapes.len() as u32 - 1
}

/// 뜻이 같은 글자 모양인가. 취소선의 속성 비트와 꺼진 취소선의 모양, '없음'의 여러 꼴은 견주지 않는다.
fn same_look(a: &CharShape, b: &CharShape) -> bool {
    let plain = |s: &CharShape| CharShape {
        raw_data: None,
        attr: s.attr & !STRIKE_BITS,
        strike_shape: if s.strikethrough { s.strike_shape } else { SOLID },
        shade_color: color::opaque_rgb(s.shade_color).unwrap_or(color::NONE),
        ..s.clone()
    };
    // 값싼 견주기로 거의 다 거른다.
    (a.base_size, a.strikethrough, a.text_color) == (b.base_size, b.strikethrough, b.text_color) && plain(a) == plain(b)
}

/// 글자 `at` 앞의 커서가 든 칠: 같은 음영으로 이어진 글자 `[처음, 끝)`. 칠의 가장자리는 안이 아니다(칠한 글을 막 쳤거나 이어 칠 자리다).
pub(super) fn painted_run(info: &DocInfo, p: &Paragraph, at: u32) -> Option<(u32, u32)> {
    let mut run: Option<(u32, u32, String)> = None;
    for (s, e, id) in brush::runs(p, 0, p.char_offsets.len() as u32) {
        let shade = info.char_shapes.get(id as usize).map_or(NO_SHADE.into(), shade_of);
        run = match run {
            Some(r) if r.1 == s && r.2 == shade => Some((r.0, e, shade)),
            Some(r) if at < r.1 => Some(r),
            _ => Some((s, e, shade)),
        };
    }
    run.filter(|(s, e, shade)| *s < at && at < *e && shade != NO_SHADE).map(|(s, e, _)| (s, e))
}

/// 글자 `[s, e)`에 한컴에서 칠한 형광펜이 걸치는가. hwp는 범위 표지(종류 2), hwpx는 여는 표지와 닫는 표지다.
pub(super) fn pen_marked(p: &Paragraph, s: u32, e: u32) -> bool {
    let pos = |i: usize| p.char_offsets.get(i).copied().unwrap_or(u32::MAX);
    let (Some(from), Some(to)) = (p.char_offsets.get(s as usize), (e as usize).checked_sub(1).and_then(|l| p.char_offsets.get(l))) else {
        return false;
    };
    let over = |a: u32, b: u32| a <= *to && b > *from;
    let mut open = None;
    p.range_tags.iter().any(|t| t.tag >> 24 == 2 && t.start < t.end && over(t.start, t.end))
        || p.markpen_marks.iter().any(|m| {
            let at = m.utf16_pos.unwrap_or_else(|| pos(m.char_idx));
            let was = if m.color.is_some() { open.replace(at) } else { open.take() };
            was.is_some_and(|a| a < at && over(a, at))
        })
        || open.is_some_and(|a| over(a, u32::MAX))
}
