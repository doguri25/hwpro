//! 가림: 보내기 전에 개인정보를 자리표로 바꾸고, 답을 받은 뒤 되돌린다(기술문서 "가림 규칙").
//!
//! | 대상 | 찾는 방법 | 자리표 |
//! |---|---|---|
//! | 주민등록번호 | `숫자6-숫자7`이고 검증 숫자가 맞는 것. 붙임표 앞뒤에 빈칸이 있거나 긴 붙임표면 앞이 생년월일 꼴인 것도. 붙여 쓴 13자리는 생년월일 꼴이고 검증 숫자도 맞는 것, 검증 숫자가 맞지 않으면 곁에 이름(주민등록번호, 생년월일)이 있는 것 | `〔주민1〕` |
//! | 전화번호 | 휴대전화(010 등)·지역 번호(02, 031…)·070·050x·대표 번호(15xx·16xx·18xx)를 `-` 또는 `.`로 이은 꼴, 앞자리를 괄호로 적은 꼴(`(02) 2100-1234`, `031)123-4567`), 붙여 쓴 휴대전화 10~11자리, `+82`로 시작하는 것. 붙여 쓴 지역 번호 전화는 곁에 이름(전화, 연락처)이 있는 것. 지역 번호 없는 것(`2100-1234`)은 이름이 바로 앞에 있거나, 이름이 있는 줄이나 표의 칸에 홀로 있는 것 | `〔전화1〕` |
//! | 계좌번호 | 붙임표로 이은 숫자 묶음(둘 이상), 숫자 합 10~14자리 | `〔계좌1〕` |
//! | 전자우편 | `이름@도메인.최상위` | `〔메일1〕` |
//!
//! - 같은 값은 같은 자리표로 바꾼다. 대응표([`Mapping`])는 메모리에만 두고 `Debug`에도 값을 보이지 않는다.
//! - 원문에 이미 자리표 꼴 글(`〔주민1〕` 따위)이 있으면 그 번호는 건너뛰고(겹치지 않게), 되돌릴 때도 그 글은 그대로 둔다.
//! - 답에 **보낸 적 없는 자리표**가 있으면 [`unmask`]가 `Err`를 준다 → 그 변경을 버린다(지어낸 값이 문서에 들어가지 않게).
//! - 숫자 앞뒤에 영문자·숫자가 붙어 있으면 다른 낱말의 일부로 보고 가리지 않는다. 전화의 이름인 로마자(`TEL02-…`, `HP010-…`) 뒤의 전화번호는 가린다.
//!   번호 뒤에 다음 번호의 이름이 붙은 것(`02-2100-1234FAX02-…`)도 거기서 끝난 번호로 본다.
//! - 온점은 번호의 이음표일 수도 있고 글의 마침표일 수도 있다. 이은 숫자 전체가 번호가 아니면 온점 앞까지를 보고(`010-1234-5678.2월`), 목록 번호나 날짜가
//!   앞에 붙었으면(`1.010-…`, `1-1.010-…`, `2026.3.2.010-…`) 그 뒤를 본다.
//! - 붙임표는 긴 것(`–`, `—`, `‑` 따위)과 앞뒤에 빈칸이 있는 것도 받는다. 그렇게 적은 계좌번호는 묶음이 셋 이상일 때만 본다: 날짜와 금액의
//!   범위(`100000 – 200000`)와 같은 꼴이기 때문이다.
//! - "곁"은 같은 줄, 바로 위에 이름만 적은 줄, 탭으로 나눈 표의 같은 칸 위쪽, 문서의 같은 표다([`Named`]).
//! - 전각 숫자, 두 칸에 나눠 적은 번호, 빈칸만으로 띄운 번호(`010 1234 5678`), 붙여 쓴 계좌번호, 곁에 이름이 없는 붙여 쓴 지역 번호 전화와 지역 번호 없는 전화,
//!   검증 숫자가 맞지 않는 붙여 쓴 주민등록번호(2020년 10월 뒤에 받은 것), 한글이 든 전자우편 주소는 찾지 못한다.
//!
//! 받아 적은 글(녹음 요약, [`apply_all_spoken`])에만 더하는 규칙. 문서 고치기는 위 표 그대로다.
//! - 전화번호(대표 번호 빼고)와 주민등록번호는 붙임표 자리에 빈칸 하나나 점도 받는다(`010 1234 5678`). 주민등록번호는
//!   `숫자6 숫자7` 꼴이면 검증 숫자를 보지 않고, 붙여 쓴 13자리는 검증 숫자가 맞을 때만.
//! - 말로 읽은 숫자(`공·영·일·이·삼·사·오·육·륙·칠·팔·구`, 숫자 글자가 섞여도 된다)가 빈칸·붙임표만 사이에 두고 이어져
//!   전화번호 꼴(앞자리 + 7~8자리)이나 주민등록번호 꼴(13자리)이면 가린다. 그보다 짧으면 보통 낱말로 본다.
//! - 줄이 갈리거나 사이에 다른 말이 끼면 찾지 못한다(화면이 "놓치는 것이 있을 수 있습니다."로 알린다).

use std::collections::{BTreeMap, BTreeSet};

use super::context::ParaRef;

/// 가린 값의 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Rrn,
    Phone,
    Account,
    Email,
}

impl Kind {
    fn tag(self) -> &'static str {
        match self {
            Kind::Rrn => "주민",
            Kind::Phone => "전화",
            Kind::Account => "계좌",
            Kind::Email => "메일",
        }
    }
}

const TAGS: [&str; 4] = ["주민", "전화", "계좌", "메일"];

/// 자리표 ↔ 원래 값. 값은 `Debug`에 나오지 않는다.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Mapping {
    pairs: Vec<(String, String)>,
    /// 원문에 글자 그대로 있던 자리표 꼴 글.
    reserved: Vec<String>,
    /// 원문에 자리표와 비슷하게 적힌 글(`[전화1]`, `전화1`)의 자리표. 그 번호를 쓰지 않아야 답의 비슷한 글이 어느 쪽인지 갈린다.
    alike: BTreeSet<String>,
    /// 원문에서 자리표를 바로 묶고 있던 괄호의 종류([`bracket`]). 자리표의 괄호가 아니라 글의 것이다.
    boxed: BTreeSet<(String, usize)>,
}

impl std::fmt::Debug for Mapping {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mapping").field("masked", &self.pairs.len()).finish()
    }
}

impl Mapping {
    /// 가린 값의 수.
    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// 가린 글 `s`에 든, 우리가 넣은 자리표의 수.
    pub fn count_in(&self, s: &str) -> usize {
        placeholder_tokens(s).iter().filter(|t| self.get(t).is_some()).count()
    }

    fn get(&self, placeholder: &str) -> Option<&str> {
        self.pairs.iter().find(|(p, _)| p == placeholder).map(|(_, v)| v.as_str())
    }

    fn placeholder_for(&mut self, kind: Kind, value: &str, counters: &mut [u32; 4]) -> String {
        if let Some((p, _)) = self.pairs.iter().find(|(p, v)| v == value && p.contains(kind.tag())) {
            return p.clone();
        }
        let n = &mut counters[kind as usize];
        loop {
            *n += 1;
            let p = format!("〔{}{}〕", kind.tag(), n);
            if !self.reserved.contains(&p) && !self.alike.contains(&p) {
                self.pairs.push((p.clone(), value.to_owned()));
                return p;
            }
        }
    }
}

/// 답에 보낸 적 없는 자리표가 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownPlaceholder;

/// 글 하나를 가린다.
pub fn apply(text: &str) -> (String, Mapping) {
    let (mut v, m) = apply_all(&[text]);
    (v.pop().unwrap_or_default(), m)
}

/// 여러 글을 한 대응표로 가린다(같은 값은 어느 글에 있어도 같은 자리표).
pub fn apply_all(texts: &[&str]) -> (Vec<String>, Mapping) {
    let (covered, m) = cover_all(texts, |_, c| find_spans(c, Named::default()));
    (covered.iter().map(Covered::whole).collect(), m)
}

/// [`apply_all`]과 같되 가린 자리를 함께 준다. 글의 일부([`Covered::cut`])도 같은 자리표로 가려진다. `at`은 앞에서부터 글마다의 자리다: 같은
/// 표의 다른 칸에 적힌 이름도 본다.
pub(super) fn cover(texts: &[&str], at: &[&ParaRef]) -> (Vec<Covered>, Mapping) {
    let table = |i: usize| {
        let r = at.get(i)?;
        let (last, outer) = r.cell.split_last()?;
        Some((r.section, r.para, outer.iter().map(|s| (s.control, s.cell, s.para)).collect::<Vec<_>>(), last.control))
    };
    let mut named = BTreeMap::new();
    for (i, t) in texts.iter().enumerate() {
        if let Some(key) = table(i) {
            let n: &mut Named = named.entry(key).or_default();
            *n = n.or(Named::of(t.chars()));
        }
    }
    cover_all(texts, |i, c| find_spans(c, table(i).and_then(|key| named.get(&key).copied()).unwrap_or_default()))
}

/// 가린 자리를 아는 글. 원래 글은 `Debug`에 보이지 않는다.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Covered {
    chars: Vec<char>,
    /// 가린 구간 `[시작, 끝)`(글자 순번)과 자리표. 겹치지 않고 차례대로.
    spots: Vec<(usize, usize, String)>,
}

impl std::fmt::Debug for Covered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Covered").field("chars", &self.chars.len()).field("spots", &self.spots.len()).finish()
    }
}

impl Covered {
    /// 가린 글 모두.
    pub fn whole(&self) -> String {
        self.cut(0, self.chars.len())
    }

    /// `[from, to)`의 가린 글. 끝이 가린 구간 안에 걸리면 그 자리표를 통째로 싣는다: 가린 값의 일부가 드러나지 않는다.
    pub fn cut(&self, from: usize, to: usize) -> String {
        let mut out = String::new();
        let mut i = from;
        for (a, b, token) in self.spots.iter().filter(|(a, b, _)| *a < to && from < *b) {
            out.extend(self.chars.get(i..(*a).max(i)).unwrap_or_default());
            out.push_str(token);
            i = *b;
        }
        out.extend(self.chars.get(i..to).unwrap_or_default());
        out
    }

    /// `[from, to)`에서 빈칸을 뺀 글이 모두 가린 구간의 일부인가(어느 구간도 통째로 들지 않는다).
    pub fn only_part(&self, from: usize, to: usize) -> bool {
        let mut cut = false;
        for i in (from..to).filter(|i| self.chars.get(*i).is_some_and(|c| !c.is_whitespace())) {
            match self.spots.iter().find(|(a, b, _)| (*a..*b).contains(&i)) {
                Some((a, b, _)) if from <= *a && *b <= to => return false,
                Some(_) => cut = true,
                None => return false,
            }
        }
        cut
    }
}

/// 받아 적은 글(녹음 요약)을 가린다: [`apply_all`]의 규칙에 "받아 적은 글" 규칙을 더한다(모듈 머리).
pub fn apply_all_spoken(texts: &[&str]) -> (Vec<String>, Mapping) {
    let (covered, m) = cover_all(texts, |_, c| spoken_spans(c));
    (covered.iter().map(Covered::whole).collect(), m)
}

fn cover_all(texts: &[&str], find: impl Fn(usize, &[char]) -> Vec<Span>) -> (Vec<Covered>, Mapping) {
    let mut m = Mapping::default();
    for t in texts {
        for tok in placeholder_tokens(t) {
            if !m.reserved.contains(&tok) {
                m.reserved.push(tok);
            }
        }
        m.alike.extend(alike_tokens(t));
    }
    let mut counters = [0u32; 4];
    let out = texts
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let chars: Vec<char> = t.chars().collect();
            let spots = find(i, &chars)
                .into_iter()
                .map(|(a, b, kind)| {
                    let value: String = chars[a..b].iter().collect();
                    let token = m.placeholder_for(kind, &value, &mut counters);
                    let around = [a.checked_sub(1).and_then(|k| bracket(OPEN, chars[k])), chars.get(b).and_then(|ch| bracket(CLOSE, *ch))];
                    m.boxed.extend(around.into_iter().flatten().filter(|kind| *kind != OWN).map(|kind| (token.clone(), kind)));
                    (a, b, token)
                })
                .collect();
            Covered { chars, spots }
        })
        .collect();
    (out, m)
}

/// 자리표를 원래 값으로 되돌린다. 보낸 적 없는 자리표(원문에 글자로 있던 것은 빼고)가 있으면 `Err`.
pub fn unmask(m: &Mapping, s: &str) -> Result<String, UnknownPlaceholder> {
    let (out, all_known) = unmask_known(m, s);
    if all_known {
        Ok(out)
    } else {
        Err(UnknownPlaceholder)
    }
}

/// 문서에서 찾을 글을 되돌린다. 원문에서 소괄호로 묶지 않은 번호면 소괄호는 자리표의 괄호를 달리 적은 것이다.
pub(super) fn unmask_find(m: &Mapping, find: &str) -> Result<String, UnknownPlaceholder> {
    unmask(m, &tidied(m, find, false))
}

/// 글 `find`를 바꿀 글 `replace`를 되돌린다. `find`에 있던 자리표가 사라지고 괄호만 뗀 글(`전화1`)이 남았으면 그것이 자리표다. 알아볼 수 없게
/// 적었으면(`〔전화번호1〕`) `Err`: 번호가 그 글자로 바뀌지 않게 한다.
pub(super) fn unmask_change(m: &Mapping, find: &str, replace: &str) -> Result<String, UnknownPlaceholder> {
    // 찾을 글에 자리표의 괄호를 소괄호로 적었으면 바꿀 글의 소괄호도 그렇다.
    let round = tidied(m, find, false) == tidied(m, find, true);
    let (find, mut replace) = (tidied(m, find, round), tidied(m, replace, round));
    let mut lost = false;
    for token in placeholder_tokens(&find).iter().filter(|t| m.get(t).is_some()) {
        if replace.contains(token.as_str()) {
            continue;
        }
        lost = true;
        let bare = token.trim_matches(['〔', '〕']);
        let ends = |k: &usize| !replace[k + bare.len()..].starts_with(|c: char| c.is_ascii_digit());
        let at = replace.match_indices(bare).map(|(k, _)| k).find(ends);
        if let Some(k) = at {
            // 괄호를 하나만 적었으면 그것도 자리표의 것이다.
            let from = replace[..k].strip_suffix('〔').map_or(k, str::len);
            let end = k + bare.len();
            let to = replace[end..].strip_prefix('〕').map_or(end, |rest| replace.len() - rest.len());
            replace.replace_range(from..to, token);
        }
    }
    // 자리표로 시작했으나 자리표가 아닌 글의 수.
    let odd = |s: &str| TAGS.iter().map(|t| s.matches(&format!("〔{t}")).count()).sum::<usize>() - placeholder_tokens(s).len();
    if lost && odd(&replace) > odd(&find) {
        return Err(UnknownPlaceholder);
    }
    unmask(m, &replace)
}

/// 자리표를 묶는 괄호로 볼 것들. 짝이 맞지 않아도 된다. `[`, `(`, `{`와 그 전각은 종류가 같다([`bracket`]).
const OPEN: &str = "〔[({<【〈《「『［（｛〖";
const CLOSE: &str = "〕])}>】〉》」』］）｝〗";
/// 괄호의 종류: 자리표의 것과 소괄호.
const OWN: usize = 0;
const ROUND: usize = 2;

/// `set`에 든 괄호 `ch`의 종류.
fn bracket(set: &str, ch: char) -> Option<usize> {
    let i = set.chars().position(|c| c == ch)?;
    Some(if (10..=12).contains(&i) { i - 9 } else { i })
}

/// 자리표와 비슷한 글(`〔전화 1〕`, `[전화1]`, `〔전화１〕`).
struct Alike {
    token: String,
    /// 길이(바이트).
    len: usize,
    open: char,
    close: char,
}

/// `s` 맨 앞의, 자리표와 비슷한 글.
fn alike(s: &str) -> Option<Alike> {
    let blank = |c: char| c.is_whitespace() && c != '\n';
    let open = s.chars().next().filter(|c| OPEN.contains(*c))?;
    let inner = s[open.len_utf8()..].trim_start_matches(blank);
    let tag = TAGS.iter().find(|t| inner.starts_with(**t))?;
    let rest = inner[tag.len()..].trim_start_matches(blank);
    let digit = |c: char| c.to_digit(10).or_else(|| u32::from(c).checked_sub(0xFF10).filter(|d| *d < 10));
    let number: String = rest.chars().map_while(digit).map(|d| d.to_string()).collect();
    let rest = rest.trim_start_matches(|c| digit(c).is_some()).trim_start_matches(blank);
    let close = rest.chars().next().filter(|c| CLOSE.contains(*c))?;
    (1..=9).contains(&number.len()).then(|| Alike { token: format!("〔{tag}{number}〕"), len: s.len() - rest.len() + close.len_utf8(), open, close })
}

/// 글에 든, 자리표와 비슷하지만 자리표는 아닌 글의 자리표들. 괄호 없이 적은 것(`전화1`)도 센다.
fn alike_tokens(t: &str) -> Vec<String> {
    let mut v = Vec::new();
    for (k, _) in t.char_indices().filter(|(_, c)| OPEN.contains(*c)) {
        v.extend(alike(&t[k..]).filter(|a| t[k..k + a.len] != a.token).map(|a| a.token));
    }
    for tag in TAGS {
        for (k, _) in t.match_indices(tag).filter(|(k, _)| !t[..*k].ends_with('〔')) {
            let number: String = t[k + tag.len()..].chars().take_while(char::is_ascii_digit).take(5).collect();
            v.extend((1..=4).contains(&number.len()).then(|| format!("〔{tag}{number}〕")));
        }
    }
    v
}

/// AI가 조금 다르게 적은 자리표를 제 꼴로 고친 글. 보낸 적 없는 번호면 `〔…〕`로 적은 것만 고친다(되돌릴 때 모르는 자리표로 걸린다): 다른 괄호의 것은
/// 보통 글일 수 있다. 원문에서 그 번호를 묶었던 괄호는 글의 것이라 남기고, 한쪽만 적었으면 짝을 맞춘다. `round`면 소괄호도 늘 글의 것이다.
fn tidied(m: &Mapping, s: &str, round: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let Some(a) = alike(rest).filter(|a| m.get(&a.token).is_some() || (c == '〔' && !m.alike.contains(&a.token))) else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        rest = &rest[a.len..];
        let texts = |kind: &usize| (round && *kind == ROUND) || m.boxed.contains(&(a.token.clone(), *kind));
        let (open, close) = (bracket(OPEN, a.open).filter(texts), bracket(CLOSE, a.close).filter(texts));
        let mate = |from: &str, to: &str, c: char| from.chars().position(|x| x == c).and_then(|i| to.chars().nth(i));
        let (before, after) = match (open, close) {
            // `((전화1))`: 글의 괄호는 바깥에 이미 있다.
            (Some(o), Some(_)) if out.chars().last().and_then(|c| bracket(OPEN, c)) == Some(o) && rest.chars().next().and_then(|c| bracket(CLOSE, c)) == Some(o) => (None, None),
            (Some(_), Some(_)) => (Some(a.open), Some(a.close)),
            (Some(o), None) => (Some(a.open), mate(OPEN, CLOSE, a.open).filter(|_| !lone(rest.chars().take_while(|c| *c != '\n'), OPEN, CLOSE, o))),
            (None, Some(k)) => (mate(CLOSE, OPEN, a.close).filter(|_| !lone(out.chars().rev().take_while(|c| *c != '\n'), CLOSE, OPEN, k)), Some(a.close)),
            (None, None) => (None, None),
        };
        out.extend(before);
        out.push_str(&a.token);
        out.extend(after);
    }
    out
}

/// 글에 종류 `kind`의, 짝이 없는 끝 괄호(`to`)가 있는가. 거꾸로 읽는 글이면 `from`과 `to`를 바꾸어 준다.
fn lone(text: impl Iterator<Item = char>, from: &str, to: &str, kind: usize) -> bool {
    let mut depth = 0;
    for c in text {
        if bracket(from, c) == Some(kind) {
            depth += 1;
        } else if bracket(to, c) == Some(kind) {
            if depth == 0 {
                return true;
            }
            depth -= 1;
        }
    }
    false
}

/// 아는 자리표만 원래 값으로 되돌리고 모르는 자리표는 글자 그대로 둔다(녹음 요약: 항목을 버리지 않고 "근거 없음"으로 둔다).
/// 둘째 값은 모두 아는 자리표였는가.
pub fn unmask_known(m: &Mapping, s: &str) -> (String, bool) {
    let mut all_known = true;
    let s = tidied(m, s, true);
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(k) = rest.find('〔') {
        out.push_str(&rest[..k]);
        let tail = &rest[k..];
        match tail.find('〕') {
            Some(e) => {
                let tok = &tail[..e + '〕'.len_utf8()];
                let done = if let Some(v) = m.get(tok) {
                    out.push_str(v);
                    tok.len()
                } else if is_placeholder(tok) {
                    all_known &= m.reserved.iter().any(|r| r == tok);
                    out.push_str(tok);
                    tok.len()
                } else {
                    // 자리표가 아닌 괄호 안에 자리표가 들어 있을 수 있다(`〔문의 〔전화1〕〕`).
                    out.push('〔');
                    '〔'.len_utf8()
                };
                rest = &tail[done..];
            }
            None => {
                out.push_str(tail);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    (out, all_known)
}

/// `〔<종류><숫자>〕` 꼴인가.
fn is_placeholder(tok: &str) -> bool {
    let Some(inner) = tok.strip_prefix('〔').and_then(|t| t.strip_suffix('〕')) else {
        return false;
    };
    TAGS.iter().any(|tag| {
        inner
            .strip_prefix(tag)
            .is_some_and(|n| !n.is_empty() && n.len() <= 9 && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// 글에 글자 그대로 든 자리표 꼴 글들.
fn placeholder_tokens(t: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut rest = t;
    while let Some(k) = rest.find('〔') {
        let tail = &rest[k..];
        match tail.find('〕') {
            Some(e) => {
                let tok = &tail[..e + '〕'.len_utf8()];
                if is_placeholder(tok) {
                    v.push(tok.to_owned());
                }
                rest = &tail['〔'.len_utf8()..];
            }
            None => break,
        }
    }
    v
}

/// 가릴 구간 `(시작, 끝, 종류)`(글자 순번).
type Span = (usize, usize, Kind);

/// 전화번호가 있는가(보통 글의 규칙).
pub(super) fn has_phone(text: &str) -> bool {
    let c: Vec<char> = text.chars().collect();
    find_spans(&c, Named::default()).iter().any(|s| s.2 == Kind::Phone)
}

/// 번호 곁에 적힌 이름. 숫자만 보고는 상품 번호나 문서 번호와 가릴 수 없는 꼴에 쓴다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Named {
    rrn: bool,
    phone: bool,
}

impl Named {
    /// 글에 든 이름. 양식은 이름의 글자 사이를 띄우기도 한다(`주 민 등 록 번 호`).
    fn of(text: impl Iterator<Item = char>) -> Named {
        let s: String = text.filter(|ch| !ch.is_whitespace()).flat_map(char::to_lowercase).collect();
        // `주민센터`, `주민 의견`은 번호의 이름이 아니다.
        let own = |rest: &str| ["등록", "번호"].iter().any(|w| rest.starts_with(w)) || !rest.starts_with(|ch: char| ('가'..='힣').contains(&ch));
        // `hotel`의 `tel`은 아니다.
        let word = |w: &str| s.match_indices(w).any(|(k, _)| !s[..k].ends_with(|ch: char| ch.is_ascii_alphabetic()));
        Named {
            rrn: s.contains("생년월일") || s.contains("외국인등록") || s.match_indices("주민").any(|(k, w)| own(&s[k + w.len()..])),
            phone: ["전화", "연락처", "휴대폰", "핸드폰", "팩스", "☎", "℡"].iter().any(|w| s.contains(w)) || word("tel") || word("fax"),
        }
    }

    fn or(self, other: Named) -> Named {
        Named { rrn: self.rrn || other.rrn, phone: self.phone || other.phone }
    }

    /// 글자 `at` 곁의 이름: 같은 줄, 탭으로 나눈 표면 같은 칸의 위쪽 줄들, 아니면 바로 위에 이름만 적은 줄.
    fn near(c: &[char], at: usize) -> Named {
        let lines: Vec<&[char]> = c[..at].split(|ch| *ch == '\n').collect();
        let (own, above) = lines.split_last().map_or((&[][..], &[][..]), |(own, above)| (*own, above));
        let end = c[at..].iter().position(|ch| *ch == '\n').map_or(c.len(), |n| at + n);
        let line = &c[at - own.len()..end];
        let mut found = Named::of(line.iter().copied());
        if line.contains(&'\t') {
            let column = own.iter().filter(|ch| **ch == '\t').count();
            for up in above.iter().rev().take_while(|l| l.contains(&'\t')) {
                found = found.or(Named::of(up.split(|ch| *ch == '\t').nth(column).unwrap_or_default().iter().copied()));
            }
        } else if let Some(up) = above.iter().rev().find(|l| l.iter().any(|ch| !ch.is_whitespace())) {
            if up.len() <= 20 && !up.iter().any(char::is_ascii_digit) {
                found = found.or(Named::of(up.iter().copied()));
            }
        }
        found
    }
}

/// 전화의 이름으로 적는 로마자. 한 글자짜리(`M010-…`)는 지역 번호나 앞자리까지 적은 번호에 바로 붙었을 때만 본다(규격 번호 `KS M 5000-2011`).
const PHONE_WORDS: [&str; 6] = ["tel", "hp", "fax", "phone", "mobile", "cell"];
const PHONE_LETTERS: [&str; 5] = ["t", "h", "m", "f", "p"];

/// `at` 바로 앞이 `names`에 든 로마자인가. `hotel` 같은 낱말의 끝은 아니다.
fn called(c: &[char], at: usize, names: &[&str]) -> bool {
    let word: String = c[..at].iter().rev().take_while(|ch| ch.is_ascii_alphabetic()).collect();
    names.iter().any(|w| w.chars().rev().eq(word.chars().map(|ch| ch.to_ascii_lowercase())))
}

/// `at` 바로 뒤에 다른 글자가 붙지 않았는가. 빈칸 없이 이어 적은 다음 번호의 이름(`02-2100-1234FAX02-…`)은 번호의 글자가 아니다.
fn closed(c: &[char], at: usize) -> bool {
    if !c.get(at).is_some_and(char::is_ascii_alphanumeric) {
        return true;
    }
    let next: String = c[at..].iter().take(6).map(char::to_ascii_lowercase).collect();
    PHONE_WORDS.iter().chain(&["email", "e-mail", "mail"]).any(|w| next.starts_with(w)) || PHONE_LETTERS.iter().any(|w| next.strip_prefix(w).is_some_and(|rest| rest.starts_with(['0', '('])))
}

/// `at` 앞에(빈칸과 쌍점 따위를 건너) 전화의 이름이 바로 있는가.
fn after_phone_name(c: &[char], at: usize) -> bool {
    let skip = |ch: &char| matches!(ch, ':' | '：' | '.' | '(') || (ch.is_whitespace() && *ch != '\n');
    let to = at - c[..at].iter().rev().take_while(|ch| skip(ch)).count();
    let line = c[..to].rsplit(|ch| *ch == '\n').next().unwrap_or_default();
    let name: String = line.iter().filter(|ch| !ch.is_whitespace()).collect();
    called(c, to, &PHONE_WORDS) || ["전화", "연락처", "휴대폰", "핸드폰", "팩스", "문의", "문의처", "직통", "☎", "℡"].iter().any(|w| name.trim_end_matches("번호").ends_with(w))
}

/// 지역 번호 없이 적은 전화번호(`2100-1234`)인가. 기간이나 문서 번호와 꼴이 같아, 이름이 바로 앞에 있거나 이름이 있는 줄이나 표의 칸에 홀로 적힌 것만 본다.
fn is_local(c: &[char], start: usize, end: usize, named: impl FnOnce() -> Named) -> bool {
    let tok: String = c[start..end].iter().collect();
    let Some((a, b)) = tok.split_once('-').filter(|(a, b)| matches!(a.len(), 3 | 4) && b.len() == 4 && b.bytes().all(|x| x.is_ascii_digit())) else { return false };
    let year = |x: &str| x.len() == 4 && (x.starts_with("19") || x.starts_with("20"));
    if a.starts_with(['0', '1']) || (year(a) && year(b)) || c.get(end).is_some_and(|ch| "명건원호개회".contains(*ch)) {
        return false;
    }
    let cut = |ch: &&char| !matches!(ch, '\n' | '\t');
    let blank = |ch: &char| ch.is_whitespace();
    let alone = || c[..start].iter().rev().take_while(cut).all(blank) && c[end..].iter().take_while(cut).all(blank);
    after_phone_name(c, start) || (alone() && named().phone)
}

/// 숫자 묶음을 `-`와 `.`으로 이은 토막 `[start, end)`의 앞에서 찾은 번호의 끝과 종류. 온점은 번호의 이음표일 수도 있고 글의 마침표일 수도 있다
/// (`010-1234-5678.2월까지`): 토막 전체가 번호가 아니면 온점 앞까지를 본다. `whole`: 토막 뒤에 다른 글자가 붙지 않았다.
fn token(c: &[char], start: usize, end: usize, whole: bool, named: impl Fn() -> Named) -> Option<(usize, Kind)> {
    let kind = |to: usize| {
        let tok: String = c[start..to].iter().collect();
        // 붙여 쓴 큰 금액이 생년월일 꼴일 수 있다.
        let run = || if c.get(to) == Some(&'원') { None } else { run_on(&tok, &named) };
        classify(&tok).or_else(run).or_else(|| is_local(c, start, to, &named).then_some(Kind::Phone))
    };
    if let Some(k) = kind(end).filter(|_| whole) {
        return Some((end, k));
    }
    let dots: Vec<usize> = (start..end).filter(|i| c[*i] == '.').collect();
    let first = *dots.first()?;
    // 온점으로 이은 전화번호는 세 묶음이다.
    let third = dots.get(2).copied().filter(|to| !c[start..*to].contains(&'-'));
    kind(first).map(|k| (first, k)).or_else(|| third.and_then(|to| kind(to).map(|k| (to, k))))
}

/// `[start, end)`가 목록 번호나 날짜와 온점으로 시작하면(`1.010-…`, `1-1.010-…`, `2026.3.2.010-…`) 그 온점 뒤의 자리. 다른 숫자 뒤면(`101-1201.010-…`)
/// 꼴이 뚜렷한 주민등록번호와 전화번호 앞의 온점만 본다.
fn past_number(c: &[char], start: usize, end: usize) -> Option<usize> {
    let mut at = start;
    loop {
        let (to, head) = digits(c, at);
        let year = at == start && head.len() == 4 && (head.starts_with("19") || head.starts_with("20"));
        if to >= end || !(head.len() <= 2 || year) || head.bytes().all(|b| b == b'0') {
            break;
        }
        if c[to] == '.' {
            return Some(to + 1);
        }
        at = to + 1;
    }
    let plain = |at: &usize| {
        let tok: String = c[*at..end].iter().take_while(|ch| **ch != '.').collect();
        match classify(&tok) {
            Some(Kind::Rrn) => true,
            Some(Kind::Phone) => tok.matches('-').count() == 2,
            _ => false,
        }
    };
    (start..end).filter(|i| c[*i] == '.').map(|i| i + 1).find(plain)
}

/// 가릴 구간들(겹치지 않고 차례대로). `table`은 이 글이 든 표에 적힌 이름이다.
fn find_spans(c: &[char], table: Named) -> Vec<Span> {
    let mut spans = email_spans(c);
    let mut i = 0;
    // 목록 번호를 떼고 보는 자리.
    let mut listed = None;
    while i < c.len() {
        let stuck = i > 0 && c[i - 1].is_ascii_alphanumeric();
        if !c[i].is_ascii_digit() || (stuck && !called(c, i, &PHONE_WORDS) && !called(c, i, &PHONE_LETTERS)) {
            i += 1;
            continue;
        }
        let fits = |s: &Span| (!stuck || s.2 == Kind::Phone) && !spans.iter().any(|&(a, b, _)| s.0 < b && a < s.1);
        if let Some(s) = abroad(c, i).or_else(|| printed(c, i)).filter(fits) {
            i = s.1;
            spans.push(s);
            continue;
        }
        // 숫자 묶음을 `-`·`.` 하나씩으로 이은 가장 긴 토막.
        let start = i;
        let mut j = i;
        let end = loop {
            while j < c.len() && c[j].is_ascii_digit() {
                j += 1;
            }
            if j + 1 < c.len() && (c[j] == '-' || c[j] == '.') && c[j + 1].is_ascii_digit() {
                j += 1;
            } else {
                break j;
            }
        };
        let found = token(c, start, end, closed(c, end), || table.or(Named::near(c, start))).map(|(to, kind)| (start, to, kind));
        // 판 번호의 뒤(`1.2.3-20260315-1234`)는 계좌번호가 아니다.
        let version = |s: &Span| s.2 == Kind::Account && listed == Some(start) && digits(c, start).1.len() < 3;
        if let Some(s) = found.filter(|s| fits(s) && !version(s)) {
            i = s.1;
            spans.push(s);
        } else if stuck {
            i += 1;
        } else if let Some(next) = past_number(c, start, end) {
            (i, listed) = (next, Some(next));
        } else {
            i = end;
        }
    }
    spans.sort_by_key(|s| s.0);
    spans
}

/// `at`부터의 숫자들과 그 끝.
fn digits(c: &[char], at: usize) -> (usize, String) {
    let d: String = c.get(at..).unwrap_or_default().iter().take_while(|ch| ch.is_ascii_digit()).collect();
    (at + d.len(), d)
}

/// `at`부터의 빈칸을 지난 자리.
fn past_blanks(c: &[char], at: usize) -> usize {
    at + c.get(at..).unwrap_or_default().iter().take_while(|ch| matches!(ch, ' ' | '\u{a0}' | '\u{3000}')).count()
}

/// 번호의 묶음을 잇는 글자. 붙임표 말고도 줄표, 빼기표, 전각 붙임표, 그리고 붙임표 대신 치는 한글 `ㅡ`.
fn is_dash(ch: char) -> bool {
    matches!(ch, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '－' | 'ㅡ')
}

/// `at`에서 붙임표 하나로 이어진 다음 숫자의 자리와, 앞뒤에 빈칸이 없는 여느 붙임표(`-`)인가.
fn dashed(c: &[char], at: usize) -> Option<(usize, char, bool)> {
    let k = past_blanks(c, at);
    let ch = *c.get(k).filter(|ch| is_dash(**ch))?;
    let from = past_blanks(c, k + 1);
    c.get(from).filter(|ch| ch.is_ascii_digit())?;
    Some((from, ch, from > at + 1))
}

/// 번호가 `at`에서 끝나는가: 다른 글자나 숫자 묶음이 바로 붙지 않았다.
fn ends(c: &[char], at: usize) -> bool {
    closed(c, at) && !(c.get(at).is_some_and(|ch| is_dash(*ch)) && c.get(at + 1).is_some_and(char::is_ascii_digit))
}

/// 숫자 `i`에서 시작하는 `+82` 전화번호(`+82 10-1234-5678`, `(+82)10 1234 5678`, `+82-(0)2-123-4567`). 나라 번호가 있어 붙여 쓰거나 빈칸으로
/// 띄운 것도 전화번호다.
fn abroad(c: &[char], i: usize) -> Option<Span> {
    let (head_end, head) = digits(c, i);
    if i == 0 || c[i - 1] != '+' || !head.starts_with("82") {
        return None;
    }
    let boxed = i > 1 && c[i - 2] == '(' && c.get(i + 2) == Some(&')');
    let mut at = i + 2;
    if head_end == at {
        at = past_blanks(c, at + usize::from(boxed));
        if c.get(at).is_some_and(|ch| is_dash(*ch) || *ch == '.') {
            at = past_blanks(c, at + 1);
        }
        if c.get(at..at + 3) == Some(&['(', '0', ')'][..]) {
            at = past_blanks(c, at + 3);
        }
    }
    let mut all = String::new();
    let mut found = None;
    for _ in 0..3 {
        let (end, d) = digits(c, at);
        if d.is_empty() {
            break;
        }
        all.push_str(&d);
        let whole = if all.starts_with('0') { all.clone() } else { format!("0{all}") };
        if is_phone_run(&whole) && ends(c, end) {
            found = Some((i - 1 - usize::from(boxed), end, Kind::Phone));
        }
        let plain = c.get(end).is_some_and(|ch| matches!(ch, '.' | ' ')).then_some(end + 1);
        at = match dashed(c, end).map(|d| d.0).or(plain) {
            Some(next) => next,
            None => break,
        };
    }
    found
}

/// 숫자 `i`에서 시작하는, 인쇄된 양식의 꼴: 붙임표 앞뒤에 빈칸이 있거나 긴 붙임표를 쓴 번호(`900101 - 1234568`, `010–1234–5678`)와 지역 번호를
/// 괄호로 적은 전화번호(`(02) 2100-1234`, `031)123-4567`).
fn printed(c: &[char], i: usize) -> Option<Span> {
    let (head_end, head) = digits(c, i);
    if c.get(head_end) == Some(&')') {
        let from = head_end + 1 + usize::from(c.get(head_end + 1) == Some(&' '));
        let (mid_end, mid) = digits(c, from);
        let dot = c.get(mid_end).is_some_and(|ch| *ch == '.').then_some(mid_end + 1);
        let (end, last) = digits(c, dashed(c, mid_end).map(|d| d.0).or(dot)?);
        let start = if i > 0 && c[i - 1] == '(' { i - 1 } else { i };
        return (is_phone(&[&head, &mid, &last]) && closed(c, end)).then_some((start, end, Kind::Phone));
    }
    // 묶음마다 (끝, 숫자)와, 묶음 사이마다 (붙임표, 여느 것이 아닌가).
    let mut groups = vec![(head_end, head)];
    let mut dashes: Vec<(char, bool)> = Vec::new();
    while let Some((from, ch, odd)) = dashed(c, groups[groups.len() - 1].0) {
        groups.push(digits(c, from));
        dashes.push((ch, odd || ch != '-'));
    }
    let g: Vec<&str> = groups.iter().map(|g| g.1.as_str()).collect();
    // 앞 `n`묶음만의 번호. 모두 여느 붙임표로 이은 것은 `classify`가 본다.
    let odd = |n: usize| groups.len() >= n && dashes[..n - 1].iter().any(|d| d.1) && ends(c, groups[n - 1].0);
    if odd(2) && g[0].len() == 6 && g[1].len() == 7 {
        let all = g[..2].concat();
        return (rrn_ok(&all) || birth_first(&all)).then_some((i, groups[1].0, Kind::Rrn));
    }
    let n = groups.len();
    if odd(n) && dashes.iter().all(|d| *d == dashes[0]) && is_loose_account(&g) {
        return Some((i, groups[n - 1].0, Kind::Account));
    }
    (odd(3) && is_phone(&g[..3])).then(|| (i, groups[2].0, Kind::Phone))
}

/// 긴 붙임표나 빈칸을 둔 붙임표로 이은 묶음들이 계좌번호 꼴인가. 날짜와 금액의 범위, 점수의 나열은 아니다. 전화번호 꼴은 전화번호로 본다.
fn is_loose_account(g: &[&str]) -> bool {
    let sum: usize = g.iter().map(|x| x.len()).sum();
    let year = g[0].len() == 4 && (g[0].starts_with("19") || g[0].starts_with("20"));
    g.len() >= 3
        && (10..=14).contains(&sum)
        && g[0].len() >= 3
        && g.iter().any(|x| x.len() >= 4 && x.len() != g[0].len())
        && !(year && g[1].len() <= 2)
        && !g.iter().all(|x| x.ends_with('0'))
        && !(g.len() == 3 && is_phone(g))
}

/// 붙여 쓴 숫자 `tok`이 번호인가. `named`는 곁에 적힌 이름이고 숫자의 꼴이 맞을 때만 묻는다.
fn run_on(tok: &str, named: impl FnOnce() -> Named) -> Option<Kind> {
    if !tok.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if tok.len() == RRN_LEN && birth_first(tok) {
        return (rrn_ok(tok) || named().rrn).then_some(Kind::Rrn);
    }
    (is_phone_run(tok) && named().phone).then_some(Kind::Phone)
}

/// 붙여 쓴 숫자가 앞자리, 가운데, 끝 네 자리로 나뉘는 전화번호 꼴인가.
fn is_phone_run(d: &str) -> bool {
    [(3, 4), (3, 3), (2, 4), (2, 3), (4, 4), (4, 3)].iter().any(|&(a, b)| d.len() == a + b + 4 && is_phone(&[&d[..a], &d[a..a + b], &d[a + b..]]))
}

/// 받아 적은 글에서 가릴 구간들(겹치지 않고 차례대로).
fn spoken_spans(c: &[char]) -> Vec<Span> {
    let mut found = find_spans(c, Named::default());
    found.extend(loose_spans(c));
    // 겹치면 긴 것을, 길이가 같으면 문서 규칙이 찾은 것을 남긴다(차례를 지키는 정렬).
    found.sort_by_key(|s| std::cmp::Reverse(s.1 - s.0));
    let mut spans: Vec<Span> = Vec::new();
    for s in found {
        if !spans.iter().any(|&(a, b, _)| s.0 < b && a < s.1) {
            spans.push(s);
        }
    }
    let read = read_aloud_spans(c, &spans);
    spans.extend(read);
    spans.sort_by_key(|s| s.0);
    spans
}

/// 숫자 묶음 사이에 빈칸 하나도 받아 찾은 전화번호·주민등록번호 꼴.
fn loose_spans(c: &[char]) -> Vec<Span> {
    let mut groups: Vec<(usize, usize, String)> = Vec::new();
    for (i, ch) in c.iter().enumerate().filter(|(_, ch)| ch.is_ascii_digit()) {
        match groups.last_mut() {
            Some((_, end, digits)) if *end == i => {
                *end += 1;
                digits.push(*ch);
            }
            _ => groups.push((i, i + 1, ch.to_string())),
        }
    }
    let word = |i: Option<usize>| i.and_then(|i| c.get(i)).is_some_and(|ch| ch.is_ascii_alphanumeric());
    let mut v = Vec::new();
    let mut k = 0;
    while k < groups.len() {
        // `k`부터 `-`·`.`·빈칸 하나씩으로 이어진 묶음(셋까지).
        let joined = |a: usize| {
            groups.get(a + 1).is_some_and(|g| g.0 == groups[a].1 + 1 && matches!(c[groups[a].1], '-' | '.' | ' '))
        };
        let n = 1 + (k..k + 2).take_while(|&a| joined(a)).count();
        let g: Vec<&str> = groups[k..k + n].iter().map(|g| g.2.as_str()).collect();
        let hit = if n == 3 && is_phone(&g) {
            Some((3, Kind::Phone))
        } else if n >= 2 && g[0].len() == 6 && g[1].len() == 7 {
            Some((2, Kind::Rrn))
        } else if rrn_ok(g[0]) {
            Some((1, Kind::Rrn))
        } else {
            None
        };
        let span = hit.map(|(n, kind)| (n, (groups[k].0, groups[k + n - 1].1, kind)));
        match span {
            Some((n, s)) if !word(s.0.checked_sub(1)) && !word(Some(s.1)) => {
                v.push(s);
                k += n;
            }
            _ => k += 1,
        }
    }
    v
}

/// 말로 읽은 숫자 하나(숫자 글자도 받는다).
fn read_digit(ch: char) -> Option<char> {
    Some(match ch {
        '공' | '영' => '0',
        '일' => '1',
        '이' => '2',
        '삼' => '3',
        '사' => '4',
        '오' => '5',
        '육' | '륙' => '6',
        '칠' => '7',
        '팔' => '8',
        '구' => '9',
        _ => return ch.is_ascii_digit().then_some(ch),
    })
}

/// 말로 읽은 번호들. `taken`(이미 가린 구간)은 건너뛴다.
fn read_aloud_spans(c: &[char], taken: &[Span]) -> Vec<Span> {
    let mut v = Vec::new();
    // 빈칸·붙임표만 사이에 두고 이어진 숫자들의 자리.
    let mut run: Vec<usize> = Vec::new();
    for i in 0..=c.len() {
        let ch = c.get(i).copied().filter(|_| !taken.iter().any(|&(a, b, _)| a <= i && i < b));
        match ch {
            Some(ch) if read_digit(ch).is_some() => run.push(i),
            Some(' ' | '-') => {}
            _ => {
                numbers_in_run(c, &run, &mut v);
                run.clear();
            }
        }
    }
    v
}

/// 이어진 숫자들 안에서 번호를 찾는다. 앞뒤에 조사("…팔이에요")나 다른 낱말 끝("내일 공일공…")이 붙어 있을 수 있어
/// 어느 자리에서나 시작을 본다.
fn numbers_in_run(c: &[char], run: &[usize], out: &mut Vec<Span>) {
    let d: String = run.iter().filter_map(|&i| read_digit(c[i])).collect();
    // `a..b`번째 숫자들 안에서 띄어 읽은 자리(`a`부터 센 것).
    let gaps = |a: usize, b: usize| -> Vec<usize> {
        (a + 1..b).filter(|&k| run[k] > run[k - 1] + 1).map(|k| k - a).collect()
    };
    // `i`에서 시작하는 전화번호의 길이. `grouped`면 앞자리·가운데·끝 네 자리로 띄어 읽은 것만.
    let phone = |i: usize, grouped: bool| -> Option<usize> {
        [(3, 4), (2, 4), (4, 4), (3, 3), (2, 3), (4, 3)].into_iter().find_map(|(head, mid)| {
            let n = head + mid + 4;
            let t = d.get(i..i + n)?;
            if !is_phone(&[&t[..head], &t[head..head + mid], &t[head + mid..]]) {
                return None;
            }
            let g = gaps(i, i + n);
            let ok = if grouped {
                g == [head, head + mid]
            } else {
                // 지역 번호 꼴이 낱말로 갈라져 있으면("공사 일이 …") 보통 글이다. 한 자씩 띄어 읽은 것은 번호다.
                t.starts_with("01") || g.iter().all(|&k| k >= head) || g.len() == n - 1
            };
            ok.then_some(n)
        })
    };
    let birth = |i: usize| d.get(i..i + RRN_LEN).is_some_and(birth_first);
    let mut i = 0;
    while i < run.len() {
        let hit = if let Some(n) = phone(i, true) {
            Some((n, Kind::Phone))
        } else if birth(i) && matches!(gaps(i, i + RRN_LEN), g if g.is_empty() || g.contains(&6)) {
            Some((RRN_LEN, Kind::Rrn))
        } else if let Some(n) = phone(i, false) {
            Some((n, Kind::Phone))
        } else if (birth(i) || (i == 0 && d.len() == RRN_LEN))
            && !gaps(i, i + 7).into_iter().any(|k| phone(i + k, false).is_some())
        {
            Some((RRN_LEN, Kind::Rrn))
        } else {
            None
        };
        match hit {
            // 숫자 글자로만 된 것은 앞의 규칙들이 본다.
            Some((n, kind)) if run[i..i + n].iter().any(|&p| !c[p].is_ascii_digit()) => {
                out.push((run[i], run[i + n - 1] + 1, kind));
                i += n;
            }
            _ => i += 1,
        }
    }
}

/// 주민등록번호의 숫자 수.
const RRN_LEN: usize = 13;

fn classify(tok: &str) -> Option<Kind> {
    let groups: Vec<&str> = tok.split(['-', '.']).collect();
    let seps: Vec<char> = tok.chars().filter(|ch| *ch == '-' || *ch == '.').collect();
    let all = |s: char| seps.iter().all(|x| *x == s);
    let lens: Vec<usize> = groups.iter().map(|g| g.len()).collect();
    if all('-') && lens == [6, 7] && rrn_ok(&format!("{}{}", groups[0], groups[1])) {
        return Some(Kind::Rrn);
    }
    if (all('-') || all('.')) && is_phone(&groups) {
        return Some(Kind::Phone);
    }
    let digits: usize = lens.iter().sum();
    if all('-') && groups.len() >= 2 && (10..=14).contains(&digits) {
        return Some(Kind::Account);
    }
    None
}

/// 주민등록번호 검증 숫자: 앞 12자리에 2,3,4,5,6,7,8,9,2,3,4,5를 곱해 더하고 (11 - 합 % 11) % 10.
fn rrn_ok(d: &str) -> bool {
    let v: Vec<u32> = d.bytes().map(|b| u32::from(b - b'0')).collect();
    if v.len() != RRN_LEN {
        return false;
    }
    const W: [u32; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
    let sum: u32 = v.iter().zip(W).map(|(a, w)| a * w).sum();
    (11 - sum % 11) % 10 == v[12]
}

/// 숫자 13자리의 앞 여섯 자리가 생년월일이고 일곱째가 1~8인가.
fn birth_first(t: &str) -> bool {
    let two = |a: usize| t[a..a + 2].parse::<u32>().unwrap_or(0);
    (1..=12).contains(&two(2)) && (1..=31).contains(&two(4)) && (b'1'..=b'8').contains(&t.as_bytes()[6])
}

fn is_phone(g: &[&str]) -> bool {
    let mobile = ["010", "011", "016", "017", "018", "019", "070"];
    let mid = |s: &str| s.len() == 3 || s.len() == 4;
    match g {
        [one] => (one.len() == 10 || one.len() == 11) && one.starts_with("01"),
        [a, b] => a.len() == 4 && b.len() == 4 && (a.starts_with("15") || a.starts_with("16") || a.starts_with("18")),
        [a, b, c] => {
            let first_ok = (a.len() == 3 && mobile.contains(a))
                || *a == "02"
                || (a.len() == 3 && is_area(a))
                || (a.len() == 4 && a.starts_with("050"));
            first_ok && mid(b) && c.len() == 4
        }
        _ => false,
    }
}

/// 지역 번호 031~064 꼴(0 + 3~6 + 1~5).
fn is_area(a: &str) -> bool {
    let b = a.as_bytes();
    b[0] == b'0' && (b'3'..=b'6').contains(&b[1]) && (b'1'..=b'5').contains(&b[2])
}

fn email_spans(c: &[char]) -> Vec<Span> {
    let local_ok = |ch: char| ch.is_ascii_alphanumeric() || "._%+-".contains(ch);
    let domain_ok = |ch: char| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-';
    let mut v = Vec::new();
    for (k, ch) in c.iter().enumerate() {
        if *ch != '@' || v.iter().any(|&(a, b, _)| a <= k && k < b) {
            continue;
        }
        let mut a = k;
        while a > 0 && local_ok(c[a - 1]) {
            a -= 1;
        }
        while a < k && c[a] == '.' {
            a += 1;
        }
        let mut b = k + 1;
        while b < c.len() && domain_ok(c[b]) {
            b += 1;
        }
        while b > k + 1 && (c[b - 1] == '.' || c[b - 1] == '-') {
            b -= 1;
        }
        if a == k || b <= k + 1 {
            continue;
        }
        let domain: String = c[k + 1..b].iter().collect();
        let labels: Vec<&str> = domain.split('.').collect();
        let tld = labels.last().copied().unwrap_or("");
        if labels.len() >= 2
            && labels.iter().all(|l| !l.is_empty())
            && tld.len() >= 2
            && tld.chars().all(|ch| ch.is_ascii_alphabetic())
        {
            v.push((a, b, Kind::Email));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rrn_needs_valid_check_digit() {
        // 900101-1234568: 합 = 2*9+3*0+4*0+5*1+6*0+7*1+8*1+9*2+2*3+3*4+4*5+5*6 = 124, (11-124%11)%10 = 8.
        assert_eq!(apply("번호 900101-1234568 끝").0, "번호 〔주민1〕 끝");
        // 검증 숫자가 틀리면 주민으로 보지 않는다(숫자 13자리라 계좌 꼴로는 가린다).
        assert_eq!(apply("번호 900101-1234567 끝").0, "번호 〔계좌1〕 끝");
    }

    #[test]
    fn dates_and_plain_numbers_stay() {
        for t in ["2026. 12. 18.(금)", "2026-12-18", "제3조 1항", "12,345원", "v1.2.3"] {
            assert_eq!(apply(t).0, t);
        }
    }

    #[test]
    fn same_value_same_placeholder_and_reserved_skipped() {
        let (v, m) = apply_all(&["010-1234-5678 〔전화1〕", "다시 010-1234-5678"]);
        assert_eq!(v, vec!["〔전화2〕 〔전화1〕", "다시 〔전화2〕"]);
        assert_eq!(m.len(), 1);
        assert_eq!(unmask(&m, "〔전화2〕와 〔전화1〕").unwrap(), "010-1234-5678와 〔전화1〕");
        assert_eq!(unmask(&m, "〔전화3〕"), Err(UnknownPlaceholder));
        assert_eq!(unmask_known(&m, "〔전화3〕, 〔전화2〕"), ("〔전화3〕, 010-1234-5678".to_owned(), false));
        assert!(!format!("{m:?}").contains("5678"));
    }

    /// 같은 괄호를 쓴 글 안의 자리표도 되돌리고, 그 안에서도 지어낸 자리표를 거른다.
    #[test]
    fn a_placeholder_inside_the_same_brackets_comes_back() {
        for t in ["〔문의 010-1234-5678〕", "〔문의 010-1234-5678", "〔〔010-1234-5678〕〕 a@b.kr〕", "〔주〕 010-1234-5678 〔끝"] {
            let (s, m) = apply(t);
            assert!(!s.contains("1234"), "{s}");
            assert_eq!(unmask(&m, &s).as_deref(), Ok(t));
        }
        let (_, m) = apply("〔문의 010-1234-5678〕");
        assert_eq!(unmask(&m, "〔문의 〔전화9〕〕"), Err(UnknownPlaceholder));
        assert_eq!(unmask_known(&m, "〔〔전화9〕 〔전화1〕〕"), ("〔〔전화9〕 010-1234-5678〕".to_owned(), false));
    }

    /// AI가 조금 다르게 적은 자리표도 되돌린다. 문서에 글자로 있던 비슷한 글은 그대로 둔다.
    #[test]
    fn placeholders_written_a_little_differently_come_back() {
        let (_, m) = apply("문의 010-1234-5678, a@b.kr");
        for t in ["〔전화 1〕", "[전화1]", "〔전화１〕", "〔 전화1 〕", "【전화1】", "［전화 １］", "〔전화1]", "<전화1>"] {
            assert_eq!(unmask(&m, &format!("〔{t}〕 [메일1]로")).as_deref(), Ok("〔010-1234-5678〕 a@b.kr로"), "{t}");
        }
        assert_eq!(unmask(&m, "〔전화 2〕"), Err(UnknownPlaceholder));
        for t in ["[전화2]", "(전화)", "(전화 1통)", "[전화1, 메일1]", "전화1", "(전화12345678901)", "〔주〕", "(1)"] {
            assert_eq!(unmask(&m, t).as_deref(), Ok(t));
        }
        // 원문에 있던 글이 자리표로 읽히지 않게 그 번호는 쓰지 않는다.
        let (s, m) = apply("[전화1] 010-1234-5678 (전화 2) 010-2222-3333 전화3 010-3333-4444");
        assert_eq!(s, "[전화1] 〔전화4〕 (전화 2) 〔전화5〕 전화3 〔전화6〕");
        assert_eq!(unmask(&m, "(전화1) [전화 4] 전화3 (전화 2)").as_deref(), Ok("(전화1) 010-1234-5678 전화3 (전화 2)"));
        assert_eq!(unmask(&m, "〔전화1〕"), Err(UnknownPlaceholder));
    }

    /// 소괄호와, 원문에서 번호를 묶었던 괄호는 글의 것이다: 자리표의 괄호를 빼고 답해도 남고 짝도 맞는다.
    #[test]
    fn brackets_of_the_text_stay_around_a_placeholder() {
        let n = "010-1234-5678";
        let (_, m) = apply("비상 연락망 (010-1234-5678)");
        for (t, want) in [
            ("비상연락망(전화1)", "비상연락망(N)"),
            ("홍길동 선생님(전화1)께", "홍길동 선생님(N)께"),
            ("(전화 1), （전화１）", "(N), （N）"),
            ("연락망(〔전화1)께", "연락망(N)께"),
            ("연락망(전화1〕)께", "연락망(N)께"),
            ("연락망(전화1〕께", "연락망(N)께"),
            ("연락망〔전화1)께", "연락망(N)께"),
            ("(문의 〔전화1)", "(문의 N)"),
            ("(전화1〕 또는 가온)", "(N 또는 가온)"),
            ("((전화1))", "(N)"),
            ("(〔전화1〕)", "(N)"),
            ("연락망[전화1]", "연락망N"),
        ] {
            assert_eq!(unmask(&m, t), Ok(want.replace('N', n)), "{t}");
            assert_eq!(unmask_change(&m, "비상 연락망 (〔전화1〕)", t), Ok(want.replace('N', n)), "{t}");
        }
        assert_eq!(unmask_find(&m, "연락망 (전화1)"), Ok(format!("연락망 ({n})")));
        // 원문의 괄호가 소괄호가 아닐 때.
        let (_, m) = apply("가온 [010-1234-5678] <a@b.kr>");
        assert_eq!(unmask(&m, "가온 선생님 [전화1], <메일1〕").as_deref(), Ok("가온 선생님 [010-1234-5678], <a@b.kr>"));
        // 원문에 괄호가 없던 번호. 찾을 글에도 소괄호로 적었으면 소괄호가 자리표의 괄호다.
        let (_, m) = apply("홍길동 010-1234-5678");
        assert_eq!(unmask_change(&m, "홍길동 〔전화1〕", "홍길동(전화1)").as_deref(), Ok("홍길동(010-1234-5678)"));
        assert_eq!(unmask_find(&m, "홍길동 (전화1)").as_deref(), Ok("홍길동 010-1234-5678"));
        assert_eq!(unmask_change(&m, "홍길동 (전화1)", "홍길동 선생님 (전화1)").as_deref(), Ok("홍길동 선생님 010-1234-5678"));
    }

    /// 고친 글에서 자리표가 사라지고 괄호만 뗀 글이 남았으면 그것이 자리표다. 알아볼 수 없게 적었으면 받지 않는다.
    #[test]
    fn a_change_does_not_lose_a_placeholder_to_its_name() {
        let (_, m) = apply("문의 010-1234-5678");
        let both = |a: &str, b: &str| unmask_change(&m, a, b);
        assert_eq!(both("문의 〔전화1〕", "문의: 전화1로").as_deref(), Ok("문의: 010-1234-5678로"));
        assert_eq!(both("문의 〔전화1〕", "문의: 〔전화 1〕로").as_deref(), Ok("문의: 010-1234-5678로"));
        assert_eq!(both("문의 〔전화1〕", "전화 10통, 전화12").as_deref(), Ok("전화 10통, 전화12"));
        assert_eq!(both("문의 〔전화1〕", "전화1: 〔전화1〕").as_deref(), Ok("전화1: 010-1234-5678"));
        assert_eq!(both("문의 〔전화1〕", "문의").as_deref(), Ok("문의"));
        assert_eq!(both("문의", "전화1").as_deref(), Ok("전화1"));
        for t in ["〔전화1 끝", "전화1〕 끝"] {
            assert_eq!(both("문의 〔전화1〕", t).as_deref(), Ok("010-1234-5678 끝"), "{t}");
        }
        for t in ["〔전화번호1〕", "〔전화 일〕"] {
            assert_eq!(both("문의 〔전화1〕", t), Err(UnknownPlaceholder), "{t}");
        }
    }

    #[test]
    fn email_digits_are_not_phone() {
        let (s, _) = apply("문의 kim.010-1234-5678@example.co.kr 로");
        assert_eq!(s, "문의 〔메일1〕 로");
    }

    /// 받아 적은 글 하나를 가린다. 풀면 늘 원래 글이다.
    fn spoken(t: &str) -> String {
        let (v, m) = apply_all_spoken(&[t]);
        assert_eq!(unmask(&m, &v[0]).unwrap(), t, "풀면 원래 글");
        v.into_iter().next().unwrap()
    }

    #[test]
    fn spoken_takes_blank_or_dot_between_groups() {
        for (t, want) in [
            ("제 번호는 010 1234 5678이고요", "제 번호는 〔전화1〕이고요"),
            ("010 123 4567 아니면 011.234.5678", "〔전화1〕 아니면 〔전화2〕"),
            ("010-1234 5678, 010 1234-5678", "〔전화1〕, 〔전화2〕"),
            // 뒤 두 묶음이 대표 번호 꼴이어도 앞자리까지 함께 가린다.
            ("010 1588-1234로", "〔전화1〕로"),
            ("사무실 02 123 4567, 지부 031 1234 5678", "사무실 〔전화1〕, 지부 〔전화2〕"),
            ("주민번호 900101 1234568 입니다", "주민번호 〔주민1〕 입니다"),
            ("900101.1234568", "〔주민1〕"),
            // 검증 숫자가 맞지 않는 번호(2020년 10월 뒤에 받은 것 등)도 꼴로 가린다.
            ("900101 1234567", "〔주민1〕"),
            ("9001011234568번", "〔주민1〕번"),
            ("2026.12.18 010 1234 5678 3번", "2026.12.18 〔전화1〕 3번"),
            ("010 1234 5678 010 9876 5432", "〔전화1〕 〔전화2〕"),
            // 문서 규칙으로 가리던 것은 그대로.
            ("계좌는 110-123-456789, 123-010-1234-5678", "계좌는 〔계좌1〕, 〔계좌2〕"),
            ("kim.010-1234-5678@example.co.kr", "〔메일1〕"),
        ] {
            assert_eq!(spoken(t), want, "{t}");
        }
        for t in [
            "2026 12 18", "2026. 12. 18.(금)", "10 20 30", "제3조 1항", "12 345 6789", "1588 1234", "예산 1600 2000",
            "010  1234  5678", "010\n1234\n5678", "010 1234 567", "010 1234 56789", "a010 1234 5678", "010 1234 5678b",
            // 붙여 쓴 13자리는 검증 숫자가 맞을 때만 주민등록번호다.
            "1234567890124",
        ] {
            assert_eq!(spoken(t), t, "가리지 않는다");
        }
    }

    #[test]
    fn spoken_masks_numbers_read_aloud() {
        for (t, want) in [
            ("공일공 일이삼사 오육칠팔", "〔전화1〕"),
            ("제 번호는 공일공일이삼사오육칠팔입니다", "제 번호는 〔전화1〕입니다"),
            ("영일영-구팔칠륙-오사삼이로 주세요", "〔전화1〕로 주세요"),
            ("공 일 공 일 이 삼 사 오 육 칠 팔 맞죠", "〔전화1〕 맞죠"),
            ("공일공 - 일이삼사 - 오육칠팔", "〔전화1〕"),
            // 뒤에 붙은 조사 "이"와 앞 낱말 끝의 "일"은 번호가 아니다.
            ("내일 공일공 일이삼사 오육칠팔이에요", "내일 〔전화1〕이에요"),
            ("공이 일이삼 사오육칠 이번 주", "〔전화1〕 이번 주"),
            ("공이 일이삼사 오육칠팔", "〔전화1〕"),
            ("공삼일 이이이 삼삼삼삼으로", "〔전화1〕으로"),
            ("공칠공 일이삼사 오육칠팔", "〔전화1〕"),
            ("공일일 일이삼 사오육칠 공일공 구팔칠육 오사삼이", "〔전화1〕 〔전화2〕"),
            ("공일공 1234 오육칠팔", "〔전화1〕"),
            ("구공공일공일 일이삼사오육팔", "〔주민1〕"),
            ("주민번호 구공공일공일 다시 말하면 구공공일공일-일이삼사오육팔이고", "주민번호 구공공일공일 다시 말하면 〔주민1〕이고"),
            // 앞자리가 010인 생년월일.
            ("공일공이공삼 삼일이삼사오육", "〔주민1〕"),
        ] {
            assert_eq!(spoken(t), want, "{t}");
        }
    }

    #[test]
    fn spoken_leaves_ordinary_words() {
        for t in [
            "이사", "오일", "일이 삼사일", "이사회는 이십일에 엽니다", "일이 많아서 이삼일 걸립니다", "오일 뒤 이사합니다",
            "구이 이인분", "공이 굴러갑니다", "공이 이쪽 일이", "공사 일이 이삼일 사오일 걸립니다", "공사 이일차",
            "일 이 삼 사 오 육 칠 팔 구", "일이삼사 오육칠팔 이이삼사 오육칠팔", "공일공", "공일공 일이삼사", "이공이육년 십이월",
            "삼일절 오일장 육이오 사일구 팔일오", "이 일 저 일", "일일이 이야기", "칠팔 명이 이삼 일", "영일만 영이 구구단",
            "천구백구십 구 년 일 월 일 일", "일요일 오 일 이사",
        ] {
            assert_eq!(spoken(t), t, "보통 글");
        }
    }

    /// 넓힌 규칙은 받아 적은 글에만 쓴다: 문서 고치기는 그대로다.
    #[test]
    fn document_rule_stays_narrow() {
        for t in ["010 1234 5678", "900101 1234568", "공일공 일이삼사 오육칠팔", "９００１０１-１２３４５６８"] {
            assert_eq!(apply(t).0, t);
        }
    }

    /// 가리고, 풀면 글자까지 원래 글인지 본다.
    fn covered(t: &str) -> String {
        let (v, m) = apply(t);
        assert_eq!(unmask(&m, &v).as_deref(), Ok(t), "풀면 원래 글");
        v
    }

    /// 붙여 쓴 13자리. 검증 숫자가 맞지 않는 번호(2020년 10월 뒤에 받은 것)는 곁에 이름이 있을 때만 가린다.
    #[test]
    fn a_run_on_resident_number_is_masked() {
        for (t, want) in [
            ("9001011234568", "〔주민1〕"),
            ("가온\t9001011234568\t110123456789", "가온\t〔주민1〕\t110123456789"),
            ("(9001011234568)", "(〔주민1〕)"),
            ("주민등록번호 9001011234567", "주민등록번호 〔주민1〕"),
            ("주 민 등 록 번 호 : 2103053234567", "주 민 등 록 번 호 : 〔주민1〕"),
            ("주민번호:9001011234567", "주민번호:〔주민1〕"),
            ("주민\t9001011234567", "주민\t〔주민1〕"),
            ("외국인등록번호 9001015234567", "외국인등록번호 〔주민1〕"),
            ("생년월일(주민번호 뒷자리까지)\n9001011234567", "생년월일(주민번호 뒷자리까지)\n〔주민1〕"),
            // 탭으로 나눈 표: 머리글의 같은 칸.
            ("이름\t주민등록번호\t비고\n가온\t9001011234567\t8801028123458\n나래\t9502022234567\t", "이름\t주민등록번호\t비고\n가온\t〔주민1〕\t8801028123458\n나래\t〔주민2〕\t"),
        ] {
            assert_eq!(covered(t), want, "{t}");
        }
        for t in [
            // 곁에 이름이 없는 상품 번호와 문서 번호. `880…`은 생년월일 꼴일 수 있다.
            "8801028123458", "바코드 8801028123458", "상품번호\t8801123456789", "제 9001011234567 호", "주민센터 비품 8801028123458", "주민 의견 8801028123458",
            // 이름이 있어도 생년월일 꼴이 아니거나 자릿수가 다르다.
            "주민등록번호 9013011234567", "주민등록번호 9001019234567", "주민등록번호 90010112345678", "주민등록번호 A9001011234567",
            // 이름은 다른 칸의 것이다.
            "주민등록번호\t상품번호\n\t8801028123458",
            // 멀리 있는 이름.
            "주민등록번호는 적지 않습니다.\n상품 안내\n8801028123458",
        ] {
            assert_eq!(covered(t), t, "가리지 않는다");
        }
    }

    /// 문서의 표에서는 다른 칸에 적힌 이름도 본다.
    #[test]
    fn a_name_in_the_same_table_counts() {
        let at = |para: u32, cell: u32| ParaRef { section: 0, para, cell: vec![crate::protocol::CellStep { control: 0, cell, para: 0 }] };
        let body = ParaRef { section: 0, para: 9, cell: Vec::new() };
        let texts = ["주민등록번호", "연락처", "9001011234567", "0212345678", "8801028123458", "0212345678", "9001011234567"];
        let places = [at(1, 0), at(1, 1), at(1, 2), at(1, 3), at(2, 0), at(2, 1), body];
        let (v, _) = cover(&texts, &places.iter().collect::<Vec<_>>());
        let v: Vec<String> = v.iter().map(Covered::whole).collect();
        assert_eq!(v, ["주민등록번호", "연락처", "〔주민1〕", "〔전화1〕", "8801028123458", "0212345678", "9001011234567"]);
    }

    #[test]
    fn country_codes_and_run_on_area_codes() {
        for (t, want) in [
            ("+821012345678", "〔전화1〕"),
            ("+82 10-1234-5678", "〔전화1〕"),
            ("+82-10-1234-5678로", "〔전화1〕로"),
            ("+82 10 1234 5678", "〔전화1〕"),
            ("+82.10.1234.5678", "〔전화1〕"),
            ("(+82)10-1234-5678", "〔전화1〕"),
            ("+82 (0)10-1234-5678", "〔전화1〕"),
            ("+82 010-1234-5678", "〔전화1〕"),
            ("+82 2-123-4567, +82212345678", "〔전화1〕, 〔전화2〕"),
            ("+82 – 10 – 1234 – 5678", "〔전화1〕"),
            ("전화 0212345678", "전화 〔전화1〕"),
            ("연락처\t0311234567", "연락처\t〔전화1〕"),
            ("연 락 처: 03112345678", "연 락 처: 〔전화1〕"),
            ("Tel.0212345678 / FAX 021234567", "Tel.〔전화1〕 / FAX 〔전화2〕"),
            ("이름\t전화번호\n가온\t07012345678", "이름\t전화번호\n가온\t〔전화1〕"),
        ] {
            assert_eq!(covered(t), want, "{t}");
        }
        for t in [
            "0212345678", "문서 번호 0212345678", "hotel 0212345678", "전화 0212345", "전화 021234567890", "전화 0012345678", "+82", "+82 5", "+82 1234",
            "기온 +82도, 10-20도", "전화 문의 건수 1234567890",
        ] {
            assert_eq!(covered(t), t, "가리지 않는다");
        }
    }

    #[test]
    fn long_or_spaced_hyphens() {
        for (t, want) in [
            ("010–1234–5678, 010—1234—5679, 010‑1234‑5670", "〔전화1〕, 〔전화2〕, 〔전화3〕"),
            ("010 - 1234 - 5678", "〔전화1〕"),
            ("010-1234 - 5678", "〔전화1〕"),
            ("010ㅡ1234ㅡ5678", "〔전화1〕"),
            ("(02) 2100 - 1234, 031)123–4567", "〔전화1〕, 〔전화2〕"),
            ("02 – 123 – 4567 – 010 – 1234 – 5678", "〔전화1〕 – 〔전화2〕"),
            ("900101—1234568 / 900101‑1234567", "〔주민1〕 / 〔주민2〕"),
            ("농협 302–1234–5678–91", "농협 〔계좌1〕"),
            ("110 - 123 - 456789 (가온)", "〔계좌1〕 (가온)"),
            ("3333 – 01 – 1234567", "〔계좌1〕"),
            ("010-1234-5678 - 010-2222-3333", "〔전화1〕 - 〔전화2〕"),
        ] {
            assert_eq!(covered(t), want, "{t}");
        }
        for t in [
            "2026 – 03 – 02", "2026-03-02 – 2026-03-05", "2026-03-02 - 03-05", "2026.3.2. – 3.5.", "2026 – 12 – 345678", "20260302 – 20260305",
            "100000 – 200000원", "10000 - 20000", "1,000,000 – 2,000,000", "1000 - 2000 - 3000", "500 – 1000 – 2000", "100 - 95 - 98 - 90",
            "1500 – 1600명", "교육과 – 12345", "제2026–123호", "3 – 5학년", "1 - 2 - 3", "09:00 – 10:30",
            "010 –\n1234 – 5678", "a010–1234–5678", "010–1234–5678b",
        ] {
            assert_eq!(covered(t), t, "가리지 않는다");
        }
    }

    /// 금액, 문서 번호, 날짜, 상품 번호는 그대로 나간다.
    #[test]
    fn ordinary_numbers_stay() {
        for t in [
            "금 1,234,560원(금일백이십삼만사천오백육십원)", "총 1234567890123원", "9001012345670원", "교육지원과-12345(2026. 3. 2.)", "제2026-0012호", "2026-03-02",
            "2026. 3. 2. 14:00~16:00", "ISBN 9788936434267", "학번 20260315", "예산 과목 210-01", "1-2-3", "버전 1.2.3.4",
        ] {
            assert_eq!(covered(t), t, "가리지 않는다");
        }
    }

    /// 목록 번호나 날짜, 전화의 이름에 바로 붙은 번호와, 번호 뒤 온점에 바로 붙은 숫자.
    #[test]
    fn numbers_stuck_to_a_list_number_or_a_name() {
        for (t, want) in [
            ("1.010-1111-2222 2.010-3333-4444", "1.〔전화1〕 2.〔전화2〕"),
            ("1.900101-1234568 가온", "1.〔주민1〕 가온"),
            ("12.900101 - 1234567 가온", "12.〔주민1〕 가온"),
            ("1.9001011234568", "1.〔주민1〕"),
            ("3.110-123-456789", "3.〔계좌1〕"),
            ("4.02.123.4567, 5.01012345678", "4.〔전화1〕, 5.〔전화2〕"),
            ("1.031)123-4567", "1.〔전화1〕"),
            ("2026.3.2.010-1234-5678", "2026.3.2.〔전화1〕"),
            ("1.2.010-1234-5678", "1.2.〔전화1〕"),
            ("연락처는 010-1234-5678.2월까지 받습니다", "연락처는 〔전화1〕.2월까지 받습니다"),
            ("1.010-1234-5678.2.010.2222.3333.3.900101-1234568", "1.〔전화1〕.2.〔전화2〕.3.〔주민1〕"),
            ("농협 110-123-456789.2월", "농협 〔계좌1〕.2월"),
            ("TEL02-2100-1234 FAX02-2100-1235", "TEL〔전화1〕 FAX〔전화2〕"),
            ("HP010-1234-5678, hp01012345678, M010.1234.5678", "HP〔전화1〕, hp〔전화2〕, M〔전화3〕"),
            ("Tel0212345678", "Tel〔전화1〕"),
            ("TEL031)123-4567, T010 - 1234 - 5678", "TEL〔전화1〕, T〔전화2〕"),
            // 붙임표로 이은 목록 번호.
            ("1-1.900101-1234568 가온", "1-1.〔주민1〕 가온"),
            ("1-1.010-1234-5678 가온", "1-1.〔전화1〕 가온"),
            ("2-3.02-2100-1234, 1-2-3.010.1234.5678", "2-3.〔전화1〕, 1-2-3.〔전화2〕"),
            ("1-1.900101 - 1234568, 1-2.031)123-4567", "1-1.〔주민1〕, 1-2.〔전화1〕"),
            ("1-1.110-123-456789", "1-1.〔계좌1〕"),
            ("2026-3-2.010-1234-5678.2월", "2026-3-2.〔전화1〕.2월"),
            ("101-1201.010-1234-5678, 123.900101-1234568", "101-1201.〔전화1〕, 123.〔주민1〕"),
            // 빈칸 없이 이어 적은 전화의 이름.
            ("TEL02-2100-1234FAX02-2100-1235", "TEL〔전화1〕FAX〔전화2〕"),
            ("02-2100-1234fax:02-2100-1235", "〔전화1〕fax:〔전화2〕"),
            ("T02-2100-1234F02-2100-1235M010.1234.5678", "T〔전화1〕F〔전화2〕M〔전화3〕"),
            ("TEL(02)2100-1234FAX(02)2100-1235", "TEL〔전화1〕FAX〔전화2〕"),
            ("TEL0221001234FAX0221001235", "TEL〔전화1〕FAX〔전화2〕"),
            ("02-2100-1234Fax 없음, 010-1234-5678E-mail", "〔전화1〕Fax 없음, 〔전화2〕E-mail"),
            ("TEL2100-1234FAX2100-1235", "TEL〔전화1〕FAX〔전화2〕"),
        ] {
            assert_eq!(covered(t), want, "{t}");
        }
        for t in [
            // 날짜, 금액, 문서 번호, 판 번호, 점수와 비율.
            "2026.3.2.-2026.3.5.", "2026.03.02-03.05", "26.12.18-20", "26.3.2-26.12.31", "2026.3.2.14:00", "1.2026-0012호", "제1.2026-12호", "1.교육지원과-12345",
            "1.5배, 3.141592", "1.1234567890원", "0.0101234567", "0.01012345678", "1.000.000-2.000.000", "1,234.567-8", "1.2.3-20260315-1234", "v1.2.3-20260315", "4.5-5.0",
            "1.210-01 예산", "10.20-30", "192.168.0.1", "3.100-200-300",
            "3-2.제1항", "3-2.15-1234", "1-1.2026-0012호", "교육과-12.2026-0012호", "3-2.2026-03-02", "1-1.2026.3.2.-2026.3.5.", "1-1.2100-1234", "2026-1.1,234,560원", "1-1.2.3-20260315-1234",
            "3-2.1,234,567원", "10-1.5배", "0-1.01012345678", "123.110-123-456789", "1234.01012345678",
            // 전화의 이름이 아닌 로마자.
            "a010-1234-5678", "KS010-1234-5678", "hotel010-1234-5678", "HP900101-1234568", "TEL110-123-456789", "TEL2026-03-02", "HP1010-1234-5678",
            "010-1234-5678b", "02-2100-1234m2", "KS02-2100-1234A", "M010-1234-5678A", "2100-1234F2100-1235",
        ] {
            assert_eq!(covered(t), t, "가리지 않는다");
        }
    }

    /// 지역 번호 없이 적은 전화번호는 바로 앞에 전화의 이름이 있거나, 이름이 있는 표의 칸이나 줄에 홀로 있을 때만.
    #[test]
    fn local_numbers_next_to_a_phone_name() {
        for (t, want) in [
            ("☎ 2100-1234", "☎ 〔전화1〕"),
            ("☎2100-1234(교무실)", "☎〔전화1〕(교무실)"),
            ("전화: 223-4567", "전화: 〔전화1〕"),
            ("전 화 번 호 : 2100-1234", "전 화 번 호 : 〔전화1〕"),
            ("(문의: 2100-1234, 팩스 2100-1235)", "(문의: 〔전화1〕, 팩스 〔전화2〕)"),
            ("문의처 2100-1234", "문의처 〔전화1〕"),
            ("TEL2100-1234, Tel. 2100-1235", "TEL〔전화1〕, Tel. 〔전화2〕"),
            ("연락처\t2100-1234", "연락처\t〔전화1〕"),
            ("이름\t전화번호\n가온\t2100-1234", "이름\t전화번호\n가온\t〔전화1〕"),
            ("전화번호\n2100-1234", "전화번호\n〔전화1〕"),
        ] {
            assert_eq!(covered(t), want, "{t}");
        }
        for t in [
            "2100-1234", "교육과 2100-1234", "예산 과목 210-0112", "전화 접수 기간 2026-2027", "전화 2026-2027", "문의 1000-2000명", "전화 상담 300-4000건", "전화 2026-03-02",
            "KS M 5000-2011", "M5000-2011", "전화 2100-12345", "전화 21-1234", "hotel 2100-1234", "전화 2100-1234호", "전화번호\t방\n\t2100-1234", "전화번호 목록\n2100-1234와 2100-1235",
        ] {
            assert_eq!(covered(t), t, "가리지 않는다");
        }
        let at = |cell: u32| ParaRef { section: 0, para: 1, cell: vec![crate::protocol::CellStep { control: 0, cell, para: 0 }] };
        let places = [at(0), at(1), at(2), at(3)];
        let (v, _) = cover(&["전화번호", "2100-1234", "2026-2027", "제출 300-1234 참고"], &places.iter().collect::<Vec<_>>());
        assert_eq!(v.iter().map(Covered::whole).collect::<Vec<_>>(), ["전화번호", "〔전화1〕", "2026-2027", "제출 300-1234 참고"]);
    }

    /// 신청서에 미리 찍힌 붙임표(앞뒤에 빈칸이 있다)와 괄호로 적은 지역 번호. 풀면 원래 글이다.
    #[test]
    fn blanks_around_a_printed_hyphen_and_bracketed_area_codes() {
        for (t, want) in [
            ("주민등록번호: 900101 - 1234568", "주민등록번호: 〔주민1〕"),
            ("900101 -1234568, 900101-  1234568", "〔주민1〕, 〔주민2〕"),
            // 검증 숫자가 맞지 않아도 앞 여섯 자리가 날짜이고 일곱째가 1~8이면 가린다.
            ("900101 – 1234567(본인)", "〔주민1〕(본인)"),
            ("900101–1234568와 900101－1234568", "〔주민1〕와 〔주민2〕"),
            ("연락처: (02) 2100-1234", "연락처: 〔전화1〕"),
            ("02)2100-1234, 031)123-4567", "〔전화1〕, 〔전화2〕"),
            ("전화(031)123.4567로", "전화〔전화1〕로"),
            ("(010) 1234-5678 / (070)1234-5678", "〔전화1〕 / 〔전화2〕"),
            ("a@b.kr (02) 2100-1234", "〔메일1〕 〔전화1〕"),
            // 붙여 쓴 꼴은 전과 같다.
            ("900101-1234567", "〔계좌1〕"),
        ] {
            let (v, m) = apply(t);
            assert_eq!(v, want, "{t}");
            assert_eq!(unmask(&m, &v).as_deref(), Ok(t));
        }
        for t in [
            "901301 - 1234567", "900101 - 9234567", "900101 - 12345678", "1900101 - 1234568", "900101 - 1234568a",
            "900101 -\n1234568", "900101\n- 1234568", "2026. 3. 2. - 1234567",
            "(3) 123-4567", "3) 2100-1234", "(100) 2100-1234", "(02)  2100-1234", "(02) 2100-12345", "(02) 21-1234", "표 (02) 참고",
        ] {
            assert_eq!(apply(t).0, t, "가리지 않는다");
        }
        assert!(has_phone("문의 (02) 2100-1234") && !has_phone("(3) 123-4567"));
    }
}
