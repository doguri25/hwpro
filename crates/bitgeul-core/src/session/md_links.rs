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
use crate::markdown::map::BareHead;
use crate::markdown::{link_address, link_tail, Rich};
use crate::protocol::{CharProps, EditCmd, ErrorCode, TextPos};

use super::md_blocks::now;
use super::source::MdDoc;

fn bad(why: &str) -> EngineError {
    EngineError::new(ErrorCode::BadArgs, why)
}

/// 십진수 열 개가 시작하는 자리들(아스키 밖). 분수와 동그라미 숫자는 수이지만 십진수가 아니다.
#[rustfmt::skip]
const DIGITS: [u32; 67] = [
    0x660, 0x6F0, 0x7C0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66, 0xDE6, 0xE50, 0xED0, 0xF20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0,
    0x1A80, 0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0, 0xFF10, 0x104A0, 0x10D30, 0x11066, 0x110F0, 0x11136,
    0x111D0, 0x112F0, 0x11450, 0x114D0, 0x11650, 0x116C0, 0x11730, 0x118E0, 0x11950, 0x11C50, 0x11D50, 0x11DA0, 0x11F50, 0x16A60, 0x16AC0, 0x16B50, 0x1D7CE,
    0x1D7D8, 0x1D7E2, 0x1D7EC, 0x1D7F6, 0x1E140, 0x1E2F0, 0x1E4F0, 0x1E950, 0x1FBF0,
];

/// 앞 글자에 붙는 결합 부호인가(이모지 뒤의 U+FE0F도 든다). 글자를 모으는 규칙으로 가리고, 모으지 않는 부호 몇과 부호가 아닌데 모이는 것(폭 없는 이음,
/// 살빛, 꼬리표)을 따로 본다.
fn is_mark(c: char) -> bool {
    use unicode_segmentation::UnicodeSegmentation;
    match c {
        '\u{200C}' | '\u{200D}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}' => false,
        c => ["a", c.encode_utf8(&mut [0; 4])].concat().graphemes(true).count() == 1,
    }
}

/// 제목의 이름에 남는 글자인가: 글자, 결합 부호, 십진수, 연결 부호(`_`), `-`. 유니코드가 글자로 치는 로마 숫자(`Ⅰ`)와 `〇`, 동그라미나 네모 안의 로마자(`ⓐ`)도 남는다.
fn stays(c: char) -> bool {
    match c {
        '-' | '_' | '\u{203F}' | '\u{2040}' | '\u{2054}' | '\u{FE33}' | '\u{FE34}' | '\u{FE4D}'..='\u{FE4F}' | '\u{FF3F}' => true,
        c if c.is_ascii() => c.is_ascii_alphanumeric(),
        c if c.is_alphabetic() => true,
        c if c.is_numeric() => DIGITS.partition_point(|d| *d <= c as u32).checked_sub(1).is_some_and(|i| c as u32 - DIGITS[i] < 10),
        c => is_mark(c),
    }
}

/// 제목 글을 링크가 가리키는 이름으로: 소문자로 바꾸고 `stays`인 글자만 남기며 빈칸은 `-`로 적는다. GitHub의 규칙이다.
pub(super) fn slug(text: &str) -> String {
    text.to_lowercase().chars().filter_map(|c| if c == ' ' { Some('-') } else { Some(c).filter(|c| stays(*c)) }).collect()
}

/// 이 앱이 전에 적던 이름. 그렇게 적힌 링크도 찾는다.
fn old_slug(text: &str) -> String {
    let keep = |c: char| if c == ' ' { Some('-') } else { Some(c).filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_')) };
    text.to_lowercase().chars().filter_map(keep).collect()
}

/// 문서의 제목 하나.
pub(super) struct Heading {
    pub para: u32,
    pub level: u8,
    pub text: String,
    /// HTML 태그와 그림을 뺀 글. 그것뿐이면 비었다.
    pub label: String,
    /// 앞에 같은 이름이 있으면 빈 이름이 나올 때까지 `-1`, `-2`로 올린다. 기호뿐인 제목은 비었다.
    pub slug: String,
    /// 이 앱이 전에 적던 이름(`old_slug`).
    old: String,
    /// 제목에 든 `<a name="…">`의 이름들.
    anchors: Vec<String>,
}

/// 문서의 제목들을 차례로.
pub(super) fn headings(md: &MdDoc, engine: &DocEngine) -> Vec<Heading> {
    let paras = (0..engine.top_count() as u32).filter_map(|para| {
        let Some(ParaKind::Heading(level)) = engine.para_kind(para) else { return None };
        // 태그나 그림이 든 제목은 고칠 수 없으므로 연 그대로다.
        Some((para, level, engine.para_rich(para)?, md.bare_head(engine, para)))
    });
    named(paras)
}

/// 연 원문의 제목들. `para`는 블록의 번호다.
pub(super) fn first_headings(md: &MdDoc) -> Vec<Heading> {
    let blocks = md.map.block_list().iter().zip(&md.kinds).enumerate();
    named(blocks.filter_map(|(i, (b, kind))| {
        let ParaKind::Heading(level) = *kind else { return None };
        Some((i as u32, level, b.rich(), md.map.bare_head(i).filter(|_| md.locked[i])))
    }))
}

/// (문단, 수준, 글, 태그와 그림을 뺀 글)의 제목들에 이름을 단다.
fn named<'a>(heads: impl Iterator<Item = (u32, u8, Rich, Option<&'a BareHead>)>) -> Vec<Heading> {
    let mut seen: HashMap<String, u32> = HashMap::new();
    let mut olds: HashMap<String, u32> = HashMap::new();
    let one = |(para, level, rich, bare): (u32, u8, Rich, Option<&BareHead>)| {
        let text = rich.text.trim().replace('\n', " ");
        if text.is_empty() {
            return None;
        }
        let (bare, anchors) = match bare {
            Some(b) => (b.text.clone(), b.anchors.clone()),
            // 원문의 줄바꿈과 줄 나눔은 이름에 남지 않는다.
            None => (rich.chars().map(|(c, m)| if m.soft { '\n' } else { c }).collect::<String>().trim().to_owned(), Vec::new()),
        };
        let base = slug(&bare);
        let mut slug = base.clone();
        while seen.contains_key(&slug) {
            let n = seen.entry(base.clone()).and_modify(|n| *n += 1).or_insert(0);
            slug = format!("{base}-{n}");
        }
        seen.insert(slug.clone(), 0);
        let old = old_slug(&text);
        let n = olds.entry(old.clone()).and_modify(|n| *n += 1).or_insert(0);
        let old = if *n == 0 { old } else { format!("{old}-{n}") };
        Some(Heading { para, level, text, label: bare.replace('\n', " ").trim().to_owned(), slug, old, anchors })
    };
    heads.filter_map(one).collect()
}

/// 링크의 `#` 뒤 이름으로 제목을 찾는 표. 같은 이름이면 파일에 적는 이름, 전에 적던 이름, 글, 제목에 단 이름의 차례로 앞선다.
pub(super) struct Names(HashMap<String, usize>);

impl Names {
    pub(super) fn new(heads: &[Heading]) -> Names {
        let mut all = HashMap::new();
        let mut add = |of: &dyn Fn(&Heading) -> Vec<String>| {
            for (i, name) in heads.iter().enumerate().flat_map(|(i, h)| of(h).into_iter().map(move |n| (i, n))).filter(|n| !n.1.is_empty()) {
                all.entry(name).or_insert(i);
            }
        };
        add(&|h| vec![h.slug.clone()]);
        add(&|h| vec![h.old.clone()]);
        add(&|h| vec![h.text.clone(), h.label.clone()]);
        add(&|h| h.anchors.clone());
        Names(all)
    }

    /// 제목의 차례. `name`은 `%XX`를 푼 것이다.
    pub(super) fn find(&self, name: &str) -> Option<usize> {
        self.0.get(name).or_else(|| self.0.get(name.trim())).copied()
    }
}

/// `#` 뒤의 이름이 가리키는 제목.
pub(super) fn heading_named(md: &MdDoc, engine: &DocEngine, name: &str) -> Option<Heading> {
    let mut all = headings(md, engine);
    let name = crate::link::unescaped(name).unwrap_or_else(|| name.to_owned());
    let at = Names::new(&all).find(&name)?;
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
        Some(name) => heading_named(md, engine, name).filter(|h| !h.slug.is_empty()).map(|h| format!("#{}", h.slug)).ok_or_else(|| bad("문서에 없는 제목"))?,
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
            assert_eq!(slug(text.trim()), want);
        }
        // 기호인 수는 빠지고, 십진수와 결합 부호와 연결 부호는 남는다.
        for (text, want) in [("① 가½²㈜", "-가"), ("⚙\u{fe0f} 설치", "\u{fe0f}-설치"), ("👩\u{200d}💻👍🏽 가", "-가"), ("२०, ١٢", "२०-١٢"), ("ที่ หนึ่ง", "ที่-หนึ่ง"), ("a‿b＿c", "a‿b＿c")] {
            assert_eq!(slug(text), want, "{text}");
        }
        // 글자인 수와 동그라미나 네모 안의 로마자는 남고, 큰 글자는 어느 글자든 작아진다. GitHub가 실제로 단 이름이다(github-slugger의 test/fixtures.json).
        for (text, want) in [
            ("ᛮ Ⅰ Ⅱ Ⅳ Ⅹ Ⅻ Ⅿ ⅰ ⅳ", "ᛮ-ⅰ-ⅱ-ⅳ-ⅹ-ⅻ-ⅿ-ⅰ-ⅳ"),
            ("⏳ ⓔ ⓣ ⓘ ⓨ", "-ⓔ-ⓣ-ⓘ-ⓨ"),
            ("Привет non-latin 你好", "привет-non-latin-你好"),
            ("A Å Ą Ğ İ Ƃ", "a-å-ą-ğ-i\u{307}-ƃ"),
            ("ǅ ᾈ ῼ Ψ Ằ", "ǆ-ᾀ-ῳ-ψ-ằ"),
        ] {
            assert_eq!(slug(text), want, "{text}");
        }
        for (text, want) in [("Ⅰ. 추진 배경", "ⅰ-추진-배경"), ("Ⓐ ⓑ 🄰", "ⓐ-ⓑ-🄰"), ("〇 〡〩", "〇-〡〩"), ("ＡＢＣ　안내 ２", "ａｂｃ안내-２"), ("ΑΒΓ ДЖ", "αβγ-дж")] {
            assert_eq!(slug(text), want, "{text}");
        }
        assert!(DIGITS.is_sorted());
    }
}
