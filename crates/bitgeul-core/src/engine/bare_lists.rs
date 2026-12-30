//! 화면 문서의 목록 번호를 여느 hwpx의 것으로(다른 형식으로 저장, `bare.rs`).
//!
//! 화면은 새로 세는 항목에 "새 번호로 시작"을 준다(`build.rs`와 `lists.rs`의 번호 다시 매기기). 문단의 그 값은 rhwp의 모형에만 있고 hwpx에는 적히지
//! 않는다. hwpx에서 번호는 번호 정의마다 따로 세고 정의에 수준마다의 첫 번호가 있으므로, 그대로 두면 번호가 달라지는 항목부터 첫 번호를 정한 새 정의를
//! 쓴다. 달라지지 않으면 앞 항목의 정의를 그대로 쓴다.

use std::collections::HashMap;

use rhwp::model::paragraph::{NumberingRestart, Paragraph};
use rhwp::model::style::{HeadType, Numbering, ParaShape, NUMBERING_LEVELS};
use rhwp::DocumentCore;

use super::lists::Theirs;

type Levels = [u32; NUMBERING_LEVELS];

/// 새 번호로 시작하는 문단들과 그 번호.
pub(crate) fn starts(core: &DocumentCore) -> Vec<(usize, u32)> {
    let paras = core.document().sections.first().map_or(&[][..], |s| &s.paragraphs);
    let start = |(i, p): (usize, &Paragraph)| match p.numbering_restart {
        Some(NumberingRestart::NewStart(n)) => Some((i, n)),
        _ => None,
    };
    paras.iter().enumerate().filter_map(start).collect()
}

/// 문단마다 화면에 보이는 목록의 머리: 깊이와 기호나 번호. 없으면 빈 글이다.
pub(crate) fn heads(core: &DocumentCore) -> Vec<String> {
    let info = &core.document().doc_info;
    let paras = core.document().sections.first().map_or(&[][..], |s| &s.paragraphs);
    let head = |p: &Paragraph| {
        let s = info.para_shapes.get(usize::from(p.para_shape_id))?;
        let mark = match s.head_type {
            HeadType::Bullet => info.bullets.get(usize::from(s.numbering_id).checked_sub(1)?)?.bullet_char.to_string(),
            HeadType::Number => p.numbering_marker.text().unwrap_or_default().to_owned(),
            _ => return None,
        };
        Some(format!("{} {mark}", s.para_level))
    };
    paras.iter().map(|p| head(p).unwrap_or_default()).collect()
}

/// 셈 `counts`일 때 정의 `n`의 수준 `level`에 보이는 번호들. 바깥 수준의 것을 함께 보이기도 한다.
fn shown(n: &Numbering, counts: &Levels, level: usize) -> Vec<u32> {
    let level_of = |part: &str| (part.chars().next()? as usize).checked_sub('1' as usize).filter(|k| *k < NUMBERING_LEVELS);
    n.level_formats[level].split('^').skip(1).filter_map(level_of).map(|k| number(n, counts, k)).collect()
}

/// 수준 `k`의 번호. 아직 세지 않은 수준은 첫 번호다.
fn number(n: &Numbering, counts: &Levels, k: usize) -> u32 {
    n.level_start_numbers[k].saturating_sub(u32::from(counts[k] > 0)).saturating_add(counts[k])
}

/// `starts`의 항목이 그 번호로 시작하도록 번호 정의를 나눈다. 정의나 문단 모양을 더 만들 수 없으면 그대로 둔다(보이는 번호를 견주어 알린다).
pub(super) fn own_numbers(core: &mut DocumentCore, starts: &[(usize, u32)]) {
    let starts: HashMap<usize, u32> = starts.iter().copied().collect();
    let doc = core.document_mut();
    let (info, Some(sec)) = (&mut doc.doc_info, doc.sections.first_mut()) else { return };
    let (mut want, mut got) = (Theirs::default(), Theirs::default());
    // 화면의 정의마다, 수준마다 마지막에 쓴 정의.
    let mut last: HashMap<u16, [Option<u16>; NUMBERING_LEVELS]> = HashMap::new();
    let mut made: HashMap<(u16, u16), u16> = HashMap::new();
    for (i, p) in sec.paragraphs.iter_mut().enumerate() {
        let Some(shape) = info.para_shapes.get(usize::from(p.para_shape_id)).filter(|s| s.head_type == HeadType::Number) else { continue };
        let (id, level) = (shape.numbering_id, usize::from(shape.para_level).min(NUMBERING_LEVELS - 1));
        let Some(of) = usize::from(id).checked_sub(1).and_then(|k| info.numberings.get(k)) else { continue };
        let mut counts = want.peek(id, level);
        if let Some(n) = starts.get(&i) {
            counts[level] = (*n).max(1);
        }
        want.count(id, counts);
        let goal = shown(of, &counts, level);
        let firsts: Vec<u32> = (0..=level).map(|k| number(of, &counts, k)).collect();
        // 같은 깊이의 앞 항목이 쓴 것을 먼저 보고, 다음은 그 바깥 항목들의 것이다.
        let last = last.entry(id).or_default();
        let fits = |d: &u16| info.numberings.get(usize::from(*d) - 1).is_some_and(|n| shown(n, &got.peek(*d, level), level) == goal);
        let known = last[..=level].iter().rev().flatten().copied().chain([id]).find(fits);
        let mine = known.or_else(|| {
            let new = u16::try_from(info.numberings.len() + 1).ok()?;
            let mut n = Numbering { raw_data: None, raw_para_heads: None, ..info.numberings[usize::from(id) - 1].clone() };
            // 새 정의는 바깥 수준의 셈을 물려받는다.
            let outer = got.outer(level);
            for (k, first) in firsts.iter().enumerate() {
                n.level_start_numbers[k] = first.saturating_add(u32::from(outer[k] > 0)).saturating_sub(outer[k]).max(1);
            }
            n.start_number = u16::try_from(n.level_start_numbers[0]).unwrap_or(u16::MAX);
            info.numberings.push(n);
            Some(new)
        });
        let Some(mine) = mine else { continue };
        let shape = if mine == id { Some(p.para_shape_id) } else { made.get(&(p.para_shape_id, mine)).copied() };
        let shape = shape.or_else(|| {
            let new = u16::try_from(info.para_shapes.len()).ok()?;
            info.para_shapes.push(ParaShape { raw_data: None, numbering_id: mine, ..info.para_shapes[usize::from(p.para_shape_id)].clone() });
            made.insert((p.para_shape_id, mine), new);
            Some(new)
        });
        let Some(shape) = shape else { continue };
        p.para_shape_id = shape;
        got.count(mine, got.peek(mine, level));
        last[level] = Some(mine);
    }
}
