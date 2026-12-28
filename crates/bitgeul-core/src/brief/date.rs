//! 글에서 날짜를 읽는다(요일 괄호와 시각까지).

use super::due::{name_end, range_end};
use super::words::{DAY_PARTS, DUE_WORDS, HAND_INS, NOTICE_DAYS, PERIOD_TAILS, PERIOD_WORDS, WEEK};
use crate::check::{date_boundary, full_date, scan};
use scan::{ends, number, skip_spaces, starts, starts_any};

/// 글에서 읽은 날짜 하나. `end`는 요일 괄호와 시각까지 넘은 자리.
#[derive(Debug, Clone, Copy)]
pub(super) struct Date {
    pub(super) start: usize,
    pub(super) end: usize,
    /// (월, 일). 뒤의 `~5일`이 달을 이어받는다.
    pub(super) md: (u32, u32),
    /// `월·일` 글자로 적었는가.
    pub(super) words: bool,
    /// 요일 없는 `12/5`와 `1.5일`: 분수·소수와 가를 수 없어 이름표가 있을 때만 날짜로 본다.
    pub(super) weak: bool,
    /// 연도를 적었는가.
    pub(super) year: bool,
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

/// 물결표. 줄표와 달리 줄머리에 와도 글머리표가 아니다.
pub(super) fn wave(c: char) -> bool {
    matches!(c, '~' | '∼' | '～' | '〜')
}

pub(super) fn tilde(c: char) -> bool {
    wave(c) || matches!(c, '-' | '–' | '—')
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

/// `i`의 `(토)`·`(토요일)`·`(토, …`. 이것이 붙은 `12.5`는 소수가 아니다.
pub(super) fn weekday_paren(line: &[char], i: usize) -> bool {
    if !matches!(line.get(i), Some('(' | '（')) || !line.get(i + 1).is_some_and(|c| WEEK.contains(*c)) {
        return false;
    }
    let mut k = i + 2;
    if starts(line, k, "요일") {
        k += 2;
    }
    matches!(line.get(k), Some(')' | '）' | ',' | '，'))
}

/// 줄의 첫머리(글머리표 뒤도)인가.
fn heads_line(line: &[char], i: usize) -> bool {
    let from = (0..i).rev().find(|&k| line[k] == '\n').map_or(0, |k| k + 1);
    line[from..i].iter().all(|&c| gap(c) || (!c.is_alphanumeric() && !")]）~∼～〜.,:".contains(c)))
}

/// 온점 월 뒤의 `5일`. 항목 번호("2. 10일까지")나 소수("3.5일")일 수 있어, 바로 뒤가 요일 괄호·"까지"·"부터"·물결표이거나
/// 물결표 뒤일 때만 날짜다. `e`는 '일'의 자리이고, (끝, 이름표가 있어야 하는가)를 준다.
fn day_word(line: &[char], i: usize, dot: usize, e: usize) -> Option<(usize, bool)> {
    let spaced = line.get(dot + 1).copied().is_some_and(gap);
    if spaced && heads_line(line, i) {
        return None;
    }
    let after = skip_spaces(line, e + 1);
    let weekday = weekday_paren(line, after);
    let before = back_gaps(line, i);
    let closes = before > 0 && wave(line[before - 1]) && date_boundary(line, e + 1);
    let stands = weekday || closes || starts_any(line, after, &["까지", "부터"]) || line.get(after).copied().is_some_and(wave);
    // "1.5일까지"는 소수와 가를 수 없다.
    stands.then_some((e + 1, !spaced && !weekday && e == dot + 2))
}

/// `i`의 `12. 5.`(끝 온점이나 바로 뒤의 요일 괄호가 있어야 한다)나 `12월 5일`, 온점과 글자를 섞은 `12. 5일`.
pub(super) fn month_day(line: &[char], i: usize) -> Option<Date> {
    let (m, dot) = number(line, i, 2)?;
    let words = match line.get(dot) {
        Some('.') => false,
        Some('월') => true,
        _ => return None,
    };
    let (d, e) = number(line, skip_spaces(line, dot + 1), 2)?;
    let (end, weak) = match line.get(e) {
        Some('일') if words => (e + 1, false),
        Some('.') if !words => (e + 1, false),
        Some('일') => day_word(line, i, dot, e)?,
        _ if !words && weekday_paren(line, e) => (e, false),
        // "12. 5 까지": 끝 온점이 없다. 붙여 쓴 `3.5`는 소수라 빈칸이 둘 다 있어야 한다.
        _ if !words && [dot + 1, e].iter().all(|&k| line.get(k).copied().is_some_and(gap)) && starts(line, skip_gaps(line, e), "까지") => {
            (e, false)
        }
        _ => return None,
    };
    // `12.5.18:00`의 시각은 붙어도 된다. 주소의 포트(`10.1.2:3456`)는 숫자가 이어진다.
    let timed = || time_at(line, end).is_some_and(|t| !line.get(t).is_some_and(|c| c.is_ascii_digit() || *c == ':'));
    let glued = !words && line.get(end).is_some_and(char::is_ascii_alphanumeric) && !timed();
    (valid_md(m, d) && !glued).then_some(Date { start: i, end, md: (m, d), words, weak, year: false })
}

/// `i`의 `12/5`.
fn slashed(line: &[char], i: usize) -> Option<Date> {
    let (m, e) = number(line, i, 2)?;
    if line.get(e) != Some(&'/') {
        return None;
    }
    let (d, end) = number(line, e + 1, 2)?;
    // `1/2/3`, `12/5.5`
    let more = match line.get(end) {
        Some('/') => true,
        Some('.') => line.get(end + 1).is_some_and(char::is_ascii_digit),
        c => c.is_some_and(char::is_ascii_alphanumeric),
    };
    (valid_md(m, d) && !more).then_some(Date { start: i, end, md: (m, d), words: false, weak: !weekday_paren(line, end), year: false })
}

/// `i`의 `2026-12-05`와 `2026/12/05`. 앞뒤가 숫자나 이음 글자면 문서 번호·전화·주소일 수 있다.
fn hyphened(line: &[char], i: usize) -> Option<Date> {
    if i > 0 && (line[i - 1] == '-' || line[i - 1].is_ascii_digit()) {
        return None;
    }
    let (y, e) = number(line, i, 4)?;
    let mark = *line.get(e)?;
    if e - i != 4 || !(1900..2100).contains(&y) || !matches!(mark, '-' | '/') {
        return None;
    }
    let (m, e) = number(line, e + 1, 2)?;
    if line.get(e) != Some(&mark) {
        return None;
    }
    let (d, end) = number(line, e + 1, 2)?;
    let more = line.get(end).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '/'));
    (valid_md(m, d) && !more).then_some(Date { start: i, end, md: (m, d), words: false, weak: false, year: true })
}

/// `i`의 연도(`2026년`, `2026.`, `'26.`, `26년`)와 그 뒤의 자리.
fn year_at(line: &[char], i: usize) -> Option<(u32, usize)> {
    let quote = apostrophe(line[i]);
    let at = i + usize::from(quote);
    let (n, e) = number(line, at, 4)?;
    let year = match (e - at, line.get(e)) {
        (4, Some('년' | '.')) if !quote => n,
        (2, Some('년')) => 2000 + n,
        (2, Some('.')) if quote || n >= 20 => 2000 + n,
        _ => return None,
    };
    // "2026년도 12월 5일"
    let e = e + usize::from(starts(line, e, "년도"));
    Some((year, skip_spaces(line, e + 1)))
}

/// `i`가 윤년이 아닌 해의 2월 29일이면 그 뒤의 자리. 연도를 떼고 "2월 29일"만 읽지 않게 통째로 건너뛴다.
fn no_such_day(line: &[char], i: usize) -> Option<usize> {
    let (y, at) = year_at(line, i)?;
    let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    month_day(line, at).filter(|d| d.md == (2, 29) && !leap).map(|d| d.end)
}

/// `i`에서 시작하는 날짜(요일·시각 앞까지). 연도는 네 자리, `'26.`·`26년` 꼴이거나 없다.
fn date_at(line: &[char], i: usize) -> Option<Date> {
    if let Some((end, m, d, words)) = full_date(line, i) {
        return Some(Date { start: i, end, md: (m, d), words, weak: false, year: true });
    }
    let found = if let Some((_, at)) = year_at(line, i) {
        Date { year: true, ..month_day(line, at)? }
    } else if apostrophe(line[i]) {
        return None;
    } else if let Some(found) = hyphened(line, i).or_else(|| slashed(line, i)) {
        found
    } else {
        let found = month_day(line, i)?;
        // `1. 12. 5.`의 `1. 12.`는 항목 번호일 수 있다.
        let next = skip_spaces(line, found.end);
        if !found.words && number(line, next, 2).is_some_and(|(_, e)| line.get(e) == Some(&'.')) {
            return None;
        }
        found
    };
    // "12월 5일입니다", "12.5.18:00", "12월 5일※", "12. 3.→12. 5."
    let marked = line.get(found.end).is_some_and(|c| "※*＊|｜→⇒➔➜".contains(*c)) || starts_any(line, found.end, &["->", "=>"]);
    let ends = marked || date_boundary(line, found.end) || starts(line, found.end, "입니") || time_at(line, found.end).is_some();
    ends.then_some(Date { start: i, ..found })
}

/// 날짜 앞에 올 수 있는 글인가. 문서 번호·버전·소수의 가운데면 아니다. `prev`는 앞 날짜의 끝이다.
fn head_ok(line: &[char], i: usize, prev: Option<usize>) -> bool {
    let Some(&c) = i.checked_sub(1).map(|k| &line[k]) else { return true };
    if c.is_ascii_alphanumeric() || apostrophe(c) || "_./\\#@=&+제".contains(c) {
        return false;
    }
    if c == ',' && i >= 2 && line[i - 2].is_ascii_digit() {
        return false;
    }
    // "9시~12. 4.": 앞 날짜의 시각에 바로 붙은 물결표는 두 날짜를 잇는다.
    let joined = prev == Some(i - 1);
    let called = wave(c) && named_wave(line, i - 1);
    if tilde(c) && !joined && !called && i >= 2 && line[i - 2].is_alphabetic() && line[i - 2] != '일' {
        return false;
    }
    let j = back_gaps(line, i);
    // `2026. 13. 5.`처럼 읽지 못한 날짜의 뒤쪽.
    if j >= 5 && line[j - 1] == '.' && line[j - 5..j - 1].iter().all(char::is_ascii_digit) {
        return false;
    }
    !["버전", "판본", "version", "Version", "ver", "Ver"].iter().any(|w| ends(line, j, w))
}

/// `k`의 물결표 앞에 붙은 말이 날짜를 부르는가("공고 시~", "접수~"). "개막~"은 아니다.
fn named_wave(line: &[char], k: usize) -> bool {
    NOTICE_DAYS.iter().chain(&HAND_INS).chain(&DUE_WORDS).chain(&PERIOD_TAILS).any(|w| ends(line, k, w))
}

/// `i` 앞이 앞 날짜 없는 물결표인가("(~10/18)", "신청 기간: ~12. 18."). "3~4", "9시~"는 아니다.
pub(super) fn lone_wave(line: &[char], i: usize, before: &[Date]) -> bool {
    let j = back_gaps(line, i);
    if j == 0 || !wave(line[j - 1]) {
        return false;
    }
    let p = back_gaps(line, j - 1);
    // "제출(필수) ~ 3/24": 낱말이 든 괄호는 날짜의 끝이 아니다.
    if p > 0 && matches!(line[p - 1], ')' | '）') {
        let open = (0..p - 1).rev().find(|&k| matches!(line[k], '(' | '（'));
        return open.is_some_and(|o| p - o > 3 && line[o + 1..p - 1].iter().all(|c| c.is_alphabetic()));
    }
    !range_end(line, i, before)
}

/// 앞 날짜 없는 물결표 뒤의 `4. 9`: 끝 온점이 없다. 붙여 쓴 `1.5`는 소수라 빈칸이 있어야 한다.
fn dotless(line: &[char], i: usize) -> Option<Date> {
    let (m, dot) = number(line, i, 2)?;
    if line.get(dot) != Some(&'.') || !line.get(dot + 1).copied().is_some_and(gap) {
        return None;
    }
    let (d, end) = number(line, skip_gaps(line, dot + 1), 2)?;
    let more = line.get(end) == Some(&'.') || line.get(end).is_some_and(char::is_ascii_alphanumeric);
    (valid_md(m, d) && !more && date_boundary(line, end)).then_some(Date { start: i, end, md: (m, d), words: false, weak: false, year: false })
}

/// 날짜를 부르는 말(이름표, 기간, 내는 일) 바로 뒤인가.
fn after_call(line: &[char], i: usize) -> bool {
    let mut j = name_end(line, i);
    if j > 0 && matches!(line[j - 1], '(' | '（') {
        j = name_end(line, j - 1);
    }
    j -= usize::from(j > 0 && matches!(line[j - 1], '은' | '는'));
    DUE_WORDS.iter().chain(&PERIOD_WORDS).chain(&HAND_INS).chain(&["기간"]).any(|w| ends(line, j, w))
}

/// 요일도 끝 온점도 없는 이은 두 날짜(`11.1~11.5`, `11-01 ~ 11-05`, `3/2~3/6`). 날짜를 부르는 말 뒤에서만 읽는다.
fn bare_pair(line: &[char], i: usize) -> Option<(Date, Date)> {
    let (_, e) = number(line, i, 2)?;
    let mark = *line.get(e).filter(|c| matches!(c, '.' | '-' | '/'))?;
    let one = |at: usize| {
        let (m, e) = number(line, at, 2)?;
        let (d, end) = number(line, e + 1, 2)?;
        // `01-05` 꼴만. `3-5`는 번호일 수 있다.
        let short = mark == '-' && (e - at != 2 || end - e != 3);
        let fits = line.get(e) == Some(&mark) && !short && valid_md(m, d);
        fits.then_some(Date { start: at, end, md: (m, d), words: false, weak: false, year: false })
    };
    let a = one(i)?;
    let w = skip_gaps(line, a.end);
    if !line.get(w).copied().is_some_and(wave) {
        return None;
    }
    let b = one(skip_gaps(line, w + 1))?;
    // `1.5~2.5배`, `3.5~4.5%`는 소수다. 끝 온점 뒤에 숫자가 이어지면 번호다.
    let stands = match line.get(b.end) {
        Some('.') => !line.get(b.end + 1).is_some_and(char::is_ascii_digit),
        _ => date_boundary(line, b.end),
    };
    (stands && after_call(line, i) && head_ok(line, i, None)).then_some((a, b))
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
        Some(':' | '：') => {
            let pair = |at: usize| number(line, at, 2).filter(|&(m, end)| m < 60 && end == at + 2).map(|x| x.1);
            let mut end = pair(e + 1)?;
            if matches!(line.get(end), Some(':' | '：')) {
                end = pair(end + 1).unwrap_or(end);
            }
            // "18:00시까지", "17:30분까지"
            let unit = matches!(line.get(end), Some('시' | '분'))
                && (!line.get(end + 1).is_some_and(|c| ('가'..='힣').contains(c)) || starts_any(line, end + 1, &["까지", "부터"]));
            Some(end + usize::from(unit))
        }
        // "10시간", "10시부"(시행). "10시부터"는 시각이다.
        Some('시') if !starts_any(line, e + 1, &["간", "경"]) && (!starts(line, e + 1, "부") || starts(line, e + 1, "부터")) => {
            let at = skip_spaces(line, e + 1);
            match number(line, at, 2) {
                Some((m, k)) if m < 60 && line.get(k) == Some(&'분') => {
                    let seconds = number(line, skip_spaces(line, k + 1), 2).filter(|&(s, x)| s < 60 && line.get(x) == Some(&'초'));
                    Some(seconds.map_or(k + 1, |x| x.1 + 1))
                }
                _ if line.get(at) == Some(&'반') => Some(at + 1),
                _ => Some(e + 1),
            }
        }
        _ => None,
    }
}

/// 날짜 뒤의 괄호(요일, 시각)와 괄호 없는 요일·시각·때까지 넘은 자리.
pub(super) fn extend(line: &[char], mut end: usize) -> usize {
    let open = skip_spaces(line, end);
    if matches!(line.get(open), Some('(' | '（')) {
        let close = (open + 1..line.len().min(open + 24)).find(|&k| matches!(line[k], ')' | '）'));
        if let Some(close) = close {
            let inner = &line[..close];
            let mut k = skip_spaces(inner, open + 1);
            let mut noted = false;
            if inner.get(k).is_some_and(|c| WEEK.contains(*c)) {
                k += 1;
                if starts(inner, k, "요일") {
                    k += 2;
                }
                k = skip_spaces(inner, k);
                if matches!(inner.get(k), Some(',' | '·' | 'ㆍ' | '/')) {
                    // `(금, 기한 엄수)`: 요일 뒤의 말. 수가 있으면 다른 날짜일 수 있다.
                    noted = inner[k..].iter().all(|c| !c.is_ascii_digit());
                    k = skip_spaces(inner, k + 1);
                }
            }
            let timed = time_at(inner, k).map_or(k, |t| skip_spaces(inner, t));
            if (timed == close || noted) && close > open + 1 {
                end = close + 1;
            }
        }
    }
    // 때를 적는 말은 뒤에 다른 낱말이 붙지 않을 때만 넘는다(`오전회의`는 아니다).
    let stands = |at: usize| !line.get(at).is_some_and(|c| ('가'..='힣').contains(c)) || starts_any(line, at, &["까지", "부터"]);
    let mut at = skip_spaces(line, end);
    if line.get(at).is_some_and(|c| WEEK.contains(*c)) && starts(line, at + 1, "요일") && stands(at + 3) {
        end = at + 3;
        at = skip_spaces(line, end);
    }
    if line.get(at) == Some(&',') {
        at = skip_spaces(line, at + 1);
    }
    if let Some(timed) = time_at(line, at) {
        return timed;
    }
    let part = DAY_PARTS.iter().find(|w| starts(line, at, w) && stands(at + w.chars().count()));
    part.map_or(end, |w| at + w.chars().count())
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
        if let Some(end) = no_such_day(line, i) {
            i = end;
            continue;
        }
        if let Some((a, b)) = bare_pair(line, i) {
            out.push(Date { end: extend(line, a.end), ..a });
            i = extend(line, b.end);
            out.push(Date { end: i, ..b });
            continue;
        }
        let prev = out.last().map(|d: &Date| d.end);
        // 앞 날짜 없는 물결표 뒤에서는 `10/18`과 `4. 9`도 날짜다.
        let lone = lone_wave(line, i, &out);
        let read = date_at(line, i).map(|d| Date { weak: d.weak && !lone, ..d }).or_else(|| dotless(line, i).filter(|_| lone));
        if let Some(found) = read.filter(|_| head_ok(line, i, prev)) {
            let end = extend(line, found.end);
            out.push(Date { end, ..found });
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
