//! 저장본이 화면에 보이던 모양과 같게 보이는가.
//!
//! `verify`의 다른 검사는 세운 고침대로 바이트와 스타일의 이름이 놓였는지를 본다. 고침을 세울 때 화면의 모양을 잘못 알았으면(꼬리표가 없는
//! 글자, 새 표로 바꿔 적은 표, 문단의 쪽 나눔) 그 검사들은 "같다"고 한다. 여기서는 고침을 믿지 않는다: 달라진 문단과 표마다 화면에서 떠 둔 값과,
//! 저장본의 스타일을 처음부터 다시 푼 값을 견준다. 바뀌지 않은 문단은 받은 바이트 그대로이므로 보지 않는다.
//!
//! 문단은 정렬, 여백, 들여쓰기, 간격, 줄 간격, 바탕, 쪽 나눔과 테두리를 본다. 테두리는 화면에 그리지 않으므로 화면의 문단이 어느 스타일에서 왔는지로 안다.
//! 풀지 않는 것은 보지 못한다: 문단 테두리와 글 사이의 거리, 그림자, 탭, 다음 문단과 붙이기, 바탕 그림.

use std::collections::HashMap;

use super::look::{sides, Chain, Styles, ASIAN};
use super::read::{Frag, FragKind, OdtMap};
use super::table::OdtTable;
use crate::engine::lists::label;
use crate::engine::looks::{CharLook, ParaLook};
use crate::engine::seen::{Basics, CellSeen, HeadSeen, ParaSeen, SkinSeen};
use crate::engine::ParaKind;

/// 화면에서 떠 둔 것. 문단과 표는 저장본의 몇 번째 블록이어야 하는지로 가리킨다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub(crate) basics: Basics,
    /// (블록, 표면 그 칸, 문단, 모양). 본문이면 문단은 0이다.
    pub(crate) paras: Vec<(usize, Option<usize>, usize, ParaSeen)>,
    /// (블록, (새 쪽에서 시작하는가, 칸들)).
    pub(crate) tables: Vec<(usize, (bool, Vec<CellSeen>))>,
    /// 본문 문단마다 화면에 그려진 목록의 머리. 한 항목을 고치면 고치지 않은 뒤 항목의 번호도 달라지므로 모두 본다.
    pub(crate) heads: Vec<Option<HeadSeen>>,
}

fn shown(map: &OdtMap) -> Vec<(usize, &Frag)> {
    let frags = (0..map.spans.len()).filter_map(|i| Some((i, map.frag(i)?)));
    frags.filter(|(_, f)| f.shown).collect()
}

/// 저장본 `map`이 `seen`대로 보이는가. 다르면 다른 곳의 짧은 이름.
pub(super) fn check(map: &OdtMap, seen: &Seen) -> Result<(), &'static str> {
    let blocks = shown(map);
    // 보일 것이 없는 문서는 빈 문단 하나로 보인다.
    if blocks.is_empty() {
        return Ok(());
    }
    heads(map, &blocks, seen)?;
    let at = |b: usize| blocks.get(b).copied().ok_or("화면의 문단이 없음");
    for (b, cell, p, want) in &seen.paras {
        let (i, f) = at(*b)?;
        let Some(cell) = cell else {
            para(map.styles(), &seen.basics, f, Some(*b), want)?;
            continue;
        };
        let t = map.table(i).ok_or("화면의 표가 없음")?;
        let Some(c) = t.grid.get(*cell).ok_or("화면의 칸이 없음")?.cell.map(|c| &t.cells[c]) else { continue };
        match shown(&c.map).get(*p) {
            Some((_, f)) => para(map.styles(), &seen.basics, f, None, want)?,
            None if *p == 0 => {}
            None => return Err("화면의 칸 문단이 없음"),
        }
    }
    seen.tables.iter().try_for_each(|(b, want)| table(map.styles(), &seen.basics, map.table(at(*b)?.0).ok_or("화면의 표가 없음")?, want))
}

/// 저장본의 문단 모양. 목록 안이면 그 자리까지 정한다.
fn look_of(styles: &Styles, f: &Frag) -> ParaLook {
    f.list.as_ref().map_or_else(|| styles.para_look(f.style.as_deref()), |at| styles.item_look(f.style.as_deref(), at))
}

/// 저장본의 문단마다의 기호와 번호가 화면에 그려진 글자 그대로인가. 번호는 저장본의 스타일에 적힌 꼴로 새로 적는다.
fn heads(map: &OdtMap, blocks: &[(usize, &Frag)], seen: &Seen) -> Result<(), &'static str> {
    if blocks.len() != seen.heads.len() {
        return Err("화면의 문단 수");
    }
    // 목록마다 깊이마다의 지금 번호.
    let mut now: HashMap<u32, Vec<u32>> = HashMap::new();
    for ((_, f), want) in blocks.iter().zip(&seen.heads) {
        let Some(at) = &f.list else {
            if want.is_some() {
                return Err("화면의 목록");
            }
            continue;
        };
        let depth = usize::from(at.spot.depth);
        let style = map.styles().lists.get(&at.style).ok_or("저장본의 목록 스타일")?;
        let level = style.level(depth).ok_or("저장본의 목록 스타일")?;
        let mark = (!at.spot.follow).then(|| {
            let counts = now.entry(at.spot.list).or_default();
            counts.resize(depth, 0);
            counts.push(at.number.unwrap_or(0));
            level.look.bullet.map_or_else(|| label(&level.look.format, counts, |k| style.level(k).map_or(0, |l| l.look.digits)), String::from)
        });
        let left = seen.basics.para(ParaKind::Body, &look_of(map.styles(), f)).left;
        if want.as_ref() != Some(&HeadSeen { depth: at.spot.depth, mark, left }) {
            return Err("화면의 기호와 번호");
        }
    }
    Ok(())
}

/// 문단 하나. `block`은 본문에서의 차례이고 칸 안이면 없다(칸에서는 제목도 본문으로 보이고 쪽을 나누지 않는다).
fn para(styles: &Styles, basics: &Basics, f: &Frag, block: Option<usize>, want: &ParaSeen) -> Result<(), &'static str> {
    let kind = match f.kind {
        FragKind::P => ParaKind::Body,
        FragKind::H { level } if block.is_some() => ParaKind::Heading(level.clamp(1, 6)),
        FragKind::H { .. } => ParaKind::Body,
        // 통째로 잠긴 것은 바이트로 본다.
        _ => return Ok(()),
    };
    let mut got = basics.para(kind, &look_of(styles, f));
    // 문서의 첫 문단은 쪽을 가르지 않는다.
    got.new_page &= block.is_some_and(|b| b > 0);
    let new_page = want.look.new_page && block.is_some_and(|b| b > 0);
    if got.new_page != new_page {
        return Err("화면의 쪽 나눔");
    }
    if got != (ParaLook { new_page, ..want.look.clone() }) {
        return Err("화면의 문단 모양");
    }
    if chars(styles, basics, f, kind, &want.chars) { Ok(()) } else { Err("화면의 글자 모양") }
}

fn alike(a: &CharLook, b: &CharLook) -> bool {
    // 자간은 길이와 %를 오가며 1만큼 어긋날 수 있다.
    let gap = |l: &CharLook| i32::from(l.spacing.unwrap_or(0));
    (gap(a) - gap(b)).abs() <= 1 && *a == CharLook { spacing: a.spacing, ..b.clone() }
}

fn chars(styles: &Styles, basics: &Basics, f: &Frag, kind: ParaKind, want: &[(u32, CharLook)]) -> bool {
    let look = |chain: &Chain, side: usize| basics.char(kind, &styles.char_look(f.style.as_deref(), chain, side));
    if let [(0, want)] = want {
        let bare = Chain::default();
        let chain = f.runs.first().filter(|r| r.0 == 0).map_or(&bare, |r| &r.1);
        return f.plain_text.is_empty() && alike(want, &look(chain, ASIAN));
    }
    let sides = sides(&f.plain_text);
    let mut now = want.iter().flat_map(|(n, l)| std::iter::repeat_n(l, *n as usize));
    let chains = f.runs.iter().flat_map(|(n, c)| std::iter::repeat_n(c, *n as usize));
    // 이어진 같은 것은 한 번만 푼다.
    let mut last: Option<(&CharLook, &Chain, usize)> = None;
    let same = chains.zip(&sides).all(|(c, side)| {
        let Some(l) = now.next() else { return false };
        if last.is_some_and(|(a, b, s)| std::ptr::eq(a, l) && std::sync::Arc::ptr_eq(b, c) && s == *side) {
            return true;
        }
        last = Some((l, c, *side));
        alike(l, &look(c, *side))
    });
    same && now.next().is_none()
}

fn table(styles: &Styles, basics: &Basics, t: &OdtTable, (new_page, want): &(bool, Vec<CellSeen>)) -> Result<(), &'static str> {
    // 표의 쪽 나눔은 읽지도 적지도 않는다.
    if *new_page {
        return Err("화면의 표 쪽 나눔");
    }
    if t.grid.len() != want.len() {
        return Err("화면의 표 짜임");
    }
    let widths = basics.columns(&t.columns(), t.cols);
    for (g, w) in t.grid.iter().zip(want) {
        let columns = widths.get(usize::from(g.col)..usize::from(g.col + g.col_span)).ok_or("화면의 표 짜임")?;
        if columns.iter().sum::<u32>().abs_diff(w.width) > u32::from(g.col_span) {
            return Err("화면의 열 너비");
        }
        // 모자란 자리를 채운 빈 칸은 원문에 없다.
        let Some(c) = g.cell.map(|c| &t.cells[c]) else { continue };
        let got = Basics::skin(styles.cell_look(c.style.as_deref()));
        let lines = got.lines.or(w.skin.lines);
        if (SkinSeen { lines, ..got }) != w.skin {
            return Err("화면의 칸 모양");
        }
        let paras = shown(&c.map);
        if c.locked || paras.is_empty() {
            continue;
        }
        if paras.len() != w.paras.len() {
            return Err("화면의 칸 문단 수");
        }
        for ((_, f), w) in paras.iter().zip(&w.paras) {
            para(styles, basics, f, None, w)?;
        }
    }
    Ok(())
}
