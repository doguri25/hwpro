//! 마크다운의 링크: 새로 걸기, 주소 바꾸기, 떼기(`EditCmd::SetLink`)와 제목으로 가는 링크(`#제목`).
//!
//! - 링크는 글자의 표시 가운데 하나다(`markdown::Mark::link`). 그래서 `SetLink`를 문서 링크 표의 번호를 입히는 글자 표시 명령으로 풀고, 나머지(적을 수 있는지 미리
//!   보기, 되돌리기, 저장)는 굵게 따위와 같은 길을 쓴다. 표(`MdDoc::links`)는 뒤에 더하기만 하므로 되돌려도 번호가 맞는다.
//! - 고른 글과 있던 링크가 만나는 법은 한글 문서와 같다(`engine/anchor.rs`의 `task`): 링크 하나의 안이면 그 링크의 주소를 바꾸고(제목은 지킨다), 통째로 품으면 새
//!   링크로 바꾸고, 반만 걸치면 받지 않는다.
//! - `#이름`은 문서의 제목이다. 이름은 제목의 글이나, 파일에 적히는 꼴(`slug`)이다. 파일에는 늘 그 꼴로 적는다. 있는 책갈피의 목록 자리에도 제목들을 준다.

use std::collections::HashMap;

use crate::engine::{DocEngine, EngineError, ParaKind};
use crate::link::openable;
use crate::markdown::{link_address, link_tail, Rich};
use crate::protocol::{CharProps, EditCmd, ErrorCode, TextPos};

use super::md_blocks::now;
use super::source::MdDoc;

fn bad(why: &str) -> EngineError {
    EngineError::new(ErrorCode::BadArgs, why)
}

/// 제목 글을 링크가 가리키는 이름으로: 소문자, 빈칸은 `-`, 글자와 숫자와 `-`·`_`만. 깃허브와 여러 편집기가 쓰는 규칙이다.
pub(super) fn slug(text: &str) -> String {
    let keep = |c: char| match c {
        ' ' | '\n' => Some('-'),
        c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
        _ => None,
    };
    text.trim().to_lowercase().chars().filter_map(keep).collect()
}

/// 문서의 제목 하나.
pub(super) struct Heading {
    pub para: u32,
    #[allow(dead_code)]
    pub level: u8,
    pub text: String,
    /// 같은 이름이 앞에 있으면 `-1`, `-2`가 붙는다.
    pub slug: String,
}

/// 문서의 제목들을 차례로.
pub(super) fn headings(engine: &DocEngine) -> Vec<Heading> {
    let mut seen: HashMap<String, u32> = HashMap::new();
    let one = |para: u32| {
        let Some(ParaKind::Heading(level)) = engine.para_kind(para) else { return None };
        let text = engine.para_rich(para)?.text.trim().replace('\n', " ");
        if text.is_empty() {
            return None;
        }
        let base = slug(&text);
        let n = seen.entry(base.clone()).and_modify(|n| *n += 1).or_insert(0);
        let slug = if *n == 0 { base } else { format!("{base}-{n}") };
        Some(Heading { para, level, text, slug })
    };
    (0..engine.top_count() as u32).filter_map(one).collect()
}

/// `#` 뒤의 이름이 가리키는 제목.
pub(super) fn heading_named(engine: &DocEngine, name: &str) -> Option<Heading> {
    let mut all = headings(engine);
    let name = crate::link::unescaped(name).unwrap_or_else(|| name.to_owned());
    let at = all.iter().position(|h| h.slug == name).or_else(|| all.iter().position(|h| h.text == name.trim()))?;
    Some(all.swap_remove(at))
}

/// 글자 `[a, b)`에 닿은 링크마다 (처음, 끝, 번호). 커서면 그 자리의 하나이고 두 링크 사이면 뒤의 것이다.
fn touched(text: &Rich, a: u32, b: u32) -> Vec<(u32, u32, u16)> {
    let mut all: Vec<(u32, u32, u16)> = Vec::new();
    for (i, m) in text.marks().enumerate().map(|(i, m)| (i as u32, m.link)) {
        match all.last_mut() {
            Some(l) if l.1 == i && l.2 == m => l.1 += 1,
            _ => all.push((i, i + 1, m)),
        }
    }
    all.retain(|l| l.2 > 0);
    if a < b {
        all.retain(|l| l.0 < b && a < l.1);
        return all;
    }
    all.retain(|l| l.0 <= a && a <= l.1);
    let at = all.iter().position(|l| a < l.1).unwrap_or(0);
    all.drain(..).skip(at).take(1).collect()
}

fn same_para(a: &TextPos, b: &TextPos) -> bool {
    (a.section, a.para, &a.cell) == (b.section, b.para, &b.cell)
}

/// `SetLink`를 글자 표시 명령으로 푼다. 자리가 고칠 수 있는 글인지는 뒤에서 여느 글자 표시와 같이 본다.
pub(super) fn spell(md: &MdDoc, engine: &DocEngine, cmds: Vec<EditCmd>) -> Result<Vec<EditCmd>, EngineError> {
    let [EditCmd::SetLink { start, end, address }] = &cmds[..] else {
        return if cmds.iter().any(|c| matches!(c, EditCmd::SetLink { .. })) { Err(bad("링크 명령은 혼자 온다")) } else { Ok(cmds) };
    };
    if !same_para(start, end) || start.offset > end.offset || start.section != 0 {
        return Err(bad("링크는 한 문단 안의 글에 건다"));
    }
    let (text, _) = now(engine, start);
    let (a, b) = (start.offset, end.offset);
    if b > text.len() {
        return Err(EngineError::bad_position());
    }
    let found = touched(&text, a, b);
    let mark = |a: u32, b: u32, link: u16| EditCmd::FormatChars {
        start: TextPos { offset: a, ..start.clone() },
        end: TextPos { offset: b, ..start.clone() },
        props: CharProps { link: Some(link), ..CharProps::default() },
    };
    let Some(address) = address else {
        // 뗄 것이 없으면 아무것도 하지 않는 명령이 된다.
        let (from, to) = (found.first().map_or(a, |l| l.0), found.last().map_or(b, |l| l.1));
        return Ok(vec![mark(from, to, 0)]);
    };
    let to = match address.strip_prefix('#') {
        Some(name) => heading_named(engine, name).filter(|h| !h.slug.is_empty()).map(|h| format!("#{}", h.slug)).ok_or_else(|| bad("문서에 없는 제목"))?,
        None => openable(address).map(|_| address.trim().to_owned()).ok_or_else(|| bad("걸 수 없는 주소"))?,
    };
    let links = md.links();
    let tail_of = |n: u16| links.get(usize::from(n) - 1).map_or("", String::as_str);
    let number = |was: &str| link_tail(&to, was).ok_or_else(|| bad("걸 수 없는 주소")).and_then(|t| md.link_number(t).ok_or_else(super::source::unsupported));
    match found[..] {
        [(from, end, n)] if from <= a && b <= end => return Ok(vec![mark(from, end, number(tail_of(n))?)]),
        _ if a == b => return Err(bad("링크를 걸 글이 없음")),
        _ => {}
    }
    if found.iter().any(|l| l.0 < a || b < l.1) {
        return Err(EngineError::not_editable());
    }
    Ok(vec![mark(a, b, number("")?)])
}

/// 범위(커서면 그 자리)에 닿은 링크가 하나뿐이면 그 주소(`FormatState.link`).
pub(super) fn state(md: &MdDoc, engine: &DocEngine, start: &TextPos, end: &TextPos) -> Option<String> {
    if !same_para(start, end) || start.section != 0 {
        return None;
    }
    let text = engine.rich_at(start)?;
    let [(.., n)] = touched(&text, start.offset.min(end.offset), start.offset.max(end.offset))[..] else { return None };
    md.links().get(usize::from(n) - 1).and_then(|t| link_address(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_follow_the_common_rule() {
        for (text, want) in [("추진 배경", "추진-배경"), ("1. 개요 (안)", "1-개요-안"), ("  A & B_c  ", "a--b_c"), ("가나!", "가나"), ("「2027」 계획", "2027-계획")] {
            assert_eq!(slug(text), want);
        }
    }
}
