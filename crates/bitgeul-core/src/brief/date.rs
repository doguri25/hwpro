//! 글에서 날짜를 읽는다(요일 괄호와 시각까지).

use crate::check::{date_boundary, full_date_end, scan};
use scan::{ends, number, skip_spaces, starts, starts_any};

/// 글에서 읽은 날짜 하나. `end`는 요일 괄호와 시각까지 넘은 자리.
#[derive(Debug, Clone, Copy)]
pub(super) struct Date {
    pub(super) start: usize,
    pub(super) end: usize,
    /// `월·일` 글자로 적었으면 (월, 일). 뒤의 `~5일`이 이어받는다.
    pub(super) worded: Option<(u32, u32)>,
}

pub(super) fn gap(c: char) -> bool {
    scan::is_space(c) || c == '\t'
}

pub(super) fn skip_gaps(line: &[char], mut i: usize) -> usize {
    while line.get(i).copied().is_some_and(gap) {
        i += 1;
    }
    i
}

pub(super) fn back_gaps(line: &[char], mut i: usize) -> usize {
    while i > 0 && gap(line[i - 1]) {
        i -= 1;
    }
    i
}

pub(super) fn apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’' | '‘' | 'ʼ' | '′')
}

pub(super) fn tilde(c: char) -> bool {
    matches!(c, '~' | '∼' | '～' | '〜' | '-' | '–' | '—')
}

pub(super) fn valid_md(m: u32, d: u32) -> bool {
    let max = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 29,
        _ => 0,
    };
    d >= 1 && d <= max
}

/// `i`의 `12. 5.`(끝 온점이 있어야 한다)나 `12월 5일`. (끝, 글자로 적었으면 (월, 일))
pub(super) fn month_day(line: &[char], i: usize) -> Option<(usize, Option<(u32, u32)>)> {
    let (m, e) = number(line, i, 2)?;
    let words = match line.get(e) {
        Some('.') => false,
        Some('월') => true,
        _ => return None,
    };
    let (d, e) = number(line, skip_spaces(line, e + 1), 2)?;
    if line.get(e) != Some(&if words { '일' } else { '.' }) || !valid_md(m, d) {
        return None;
    }
    let end = e + 1;
    if !words && line.get(end).is_some_and(char::is_ascii_alphanumeric) {
        return None;
    }
    Some((end, words.then_some((m, d))))
}

/// `i`에서 시작하는 날짜. 연도는 네 자리, `'26.`·`26년` 꼴이거나 없다.
pub(super) fn date_at(line: &[char], i: usize) -> Option<(usize, Option<(u32, u32)>)> {
    let quote = apostrophe(line[i]);
    let at = i + usize::from(quote);
    let (n, e) = number(line, at, 4)?;
    let digits = e - at;
    let short_year = digits == 2
        && match line.get(e) {
            Some('년') => true,
            Some('.') => quote || n >= 20,
            _ => false,
        };
    let found = if short_year {
        month_day(line, skip_spaces(line, e + 1))?
    } else if quote {
        return None;
    } else if digits == 4 {
        return full_date_end(line, at).map(|end| (end, None));
    } else {
        let found = month_day(line, at)?;
        // `1. 12. 5.`의 `1. 12.`는 항목 번호일 수 있다.
        let next = skip_spaces(line, found.0);
        if found.1.is_none() && number(line, next, 2).is_some_and(|(_, e)| line.get(e) == Some(&'.')) {
            return None;
        }
        found
    };
    date_boundary(line, found.0).then_some(found)
}

/// 날짜 앞에 올 수 있는 글인가. 문서 번호·버전·소수의 가운데면 아니다.
pub(super) fn head_ok(line: &[char], i: usize) -> bool {
    let Some(&c) = i.checked_sub(1).map(|k| &line[k]) else { return true };
    if c.is_ascii_alphanumeric() || apostrophe(c) || "_./\\#@=&+제".contains(c) {
        return false;
    }
    if c == ',' && i >= 2 && line[i - 2].is_ascii_digit() {
        return false;
    }
    if tilde(c) && i >= 2 && line[i - 2].is_alphabetic() && line[i - 2] != '일' {
        return false;
    }
    let j = back_gaps(line, i);
    // `2026. 13. 5.`처럼 읽지 못한 날짜의 뒤쪽.
    if j >= 5 && line[j - 1] == '.' && line[j - 5..j - 1].iter().all(char::is_ascii_digit) {
        return false;
    }
    !["버전", "판본", "version", "Version", "ver", "Ver"].iter().any(|w| ends(line, j, w))
}

/// `i`의 시각(`18:00`, `오후 6시`, `18시 30분`, `자정`). 끝을 준다.
pub(super) fn time_at(line: &[char], i: usize) -> Option<usize> {
    if starts_any(line, i, &["자정", "정오"]) {
        return Some(i + 2);
    }
    let mut i = i;
    for w in ["오전", "오후", "아침", "저녁", "낮", "밤"] {
        if starts(line, i, w) {
            i = skip_spaces(line, i + w.chars().count());
            break;
        }
    }
    let (h, e) = number(line, i, 2)?;
    if h > 24 {
        return None;
    }
    match line.get(e) {
        Some(':' | '：') => number(line, e + 1, 2).filter(|&(m, end)| m < 60 && end == e + 3).map(|x| x.1),
        Some('시') if !starts_any(line, e + 1, &["간", "경", "부"]) => {
            let at = skip_spaces(line, e + 1);
            match number(line, at, 2) {
                Some((m, k)) if m < 60 && line.get(k) == Some(&'분') => Some(k + 1),
                _ if line.get(at) == Some(&'반') => Some(at + 1),
                _ => Some(e + 1),
            }
        }
        _ => None,
    }
}

/// 날짜 뒤의 괄호(요일, 시각)와 시각까지 넘은 자리.
pub(super) fn extend(line: &[char], mut end: usize) -> usize {
    let open = skip_spaces(line, end);
    if matches!(line.get(open), Some('(' | '（')) {
        let close = (open + 1..line.len().min(open + 24)).find(|&k| matches!(line[k], ')' | '）'));
        if let Some(close) = close {
            let inner = &line[..close];
            let mut k = skip_spaces(inner, open + 1);
            if inner.get(k).is_some_and(|c| "월화수목금토일".contains(*c)) {
                k += 1;
                if starts(inner, k, "요일") {
                    k += 2;
                }
                k = skip_spaces(inner, k);
                if matches!(inner.get(k), Some(',' | '·' | 'ㆍ' | '/')) {
                    k = skip_spaces(inner, k + 1);
                }
            }
            let timed = time_at(inner, k).map_or(k, |t| skip_spaces(inner, t));
            if timed == close && close > open + 1 {
                end = close + 1;
            }
        }
    }
    let mut at = skip_spaces(line, end);
    if line.get(at) == Some(&',') {
        at = skip_spaces(line, at + 1);
    }
    time_at(line, at).unwrap_or(end)
}

/// 문단의 날짜를 차례로.
pub(super) fn dates(line: &[char]) -> Vec<Date> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < line.len() {
        let c = line[i];
        let begins = c.is_ascii_digit() || (apostrophe(c) && line.get(i + 1).is_some_and(char::is_ascii_digit));
        if !begins {
            i += 1;
            continue;
        }
        if let Some((end, worded)) = date_at(line, i).filter(|_| head_ok(line, i)) {
            let end = extend(line, end);
            out.push(Date { start: i, end, worded });
            i = end;
            continue;
        }
        // 숫자 가운데에서 다시 시작하지 않는다.
        i += 1;
        while line.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
    }
    out
}
