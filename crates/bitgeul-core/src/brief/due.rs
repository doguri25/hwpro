//! 규칙으로 찾는 기한. 틀린 기한을 보이지 않는 것이 많이 찾는 것보다 앞선다: 애매하면 살펴볼 날짜로 내린다. 연도를 채우지 않고 날짜를 셈하지 않는다.
//!
//! 기한으로 치는 것: ① 날짜(요일 괄호·시각이 뒤따라도 된다) 바로 뒤의 "까지"(기간의 끝은 아니다), ② "기한·마감·기일·제출일" 뒤의 날짜,
//! ③ 그 낱말이 든 이름표 칸의 오른쪽(없으면 아래) 칸의 첫 날짜, ④ "신청·접수·제출 기간"에 딸린 두 날짜(기간).
//! 치지 않는 것: 따옴표·낫표 안, 파일 이름 안, 해가 정해지지 않은 날("매년", "다음 해", "매월"), 윗줄에서 "부터"로 이어진 끝,
//! 유효·계약·근무 따위의 기간이 끝나는 날, "까지의", 적용·감면이 끝나는 날, "신고한 경우" 같은 조건, 지난 일을 적은 문장.
//!
//! 기한인지 정하는 일은 `judge.rs`, 막는 말과 이름표는 `words.rs`, 날짜를 읽는 일은 `date.rs`, 표의 칸은 `table.rs`에 있다.

use std::collections::HashSet;
use std::ops::Range;

use super::date::*;
use super::judge::{judge, judge_until, Verdict};
use super::table::{bare, boxes, by_table, label_cells, left_of, name_of, next_named, row_cells, short_name};
use super::words::*;
use crate::check::{date_boundary, scan};
use scan::{ends, in_file_name, number, quoted, skip_spaces, starts, starts_any};

/// 표 칸의 자리. `table`은 문서 안에서 표를 가르는 수.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub table: u32,
    pub row: u32,
    pub col: u32,
    pub rows: u32,
    pub cols: u32,
}

/// 문서 차례의 문단 하나.
#[derive(Debug, Clone, Copy)]
pub struct Para<'a> {
    pub text: &'a str,
    pub cell: Option<Cell>,
}

/// 찾은 기한 하나. `range`는 문단 `para`의 글자(스칼라) 자리.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub para: usize,
    pub range: Range<u32>,
    pub text: String,
    pub label: String,
    pub span: bool,
    /// 거짓이면 기한인지 살펴볼 날짜: 그 날짜에 붙은 근거가 없거나 멀다.
    pub sure: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Label {
    Due,
    Period,
}

/// 문장의 끝: 줄 나눔, ※, 빈칸이 따르는 온점(숫자 뒤의 온점은 아니다).
pub(super) fn sentence_end(line: &[char], k: usize) -> bool {
    match line[k] {
        '\n' | '※' => true,
        '.' => !(k > 0 && line[k - 1].is_ascii_digit()) && line.get(k + 1).copied().is_none_or(|c| gap(c) || c == '\n'),
        _ => false,
    }
}

/// `from`부터 그 문장의 끝 자리.
pub(super) fn sentence_stop(line: &[char], from: usize) -> usize {
    (from..line.len()).find(|&k| sentence_end(line, k)).unwrap_or(line.len())
}

/// `at`이 든 문장의 첫 자리.
pub(super) fn sentence_start(line: &[char], at: usize) -> usize {
    (0..at).rev().find(|&k| sentence_end(line, k)).map_or(0, |k| k + 1)
}

/// 날짜가 달마다 돌아오는가: "매월"이 바로 앞이거나, 같은 문장의 "매월"과 날짜 사이에 "다음 달" 따위가 있다.
fn monthly(line: &[char], start: usize) -> bool {
    if ends(line, back_gaps(line, start), "매월") {
        return true;
    }
    let from = sentence_start(line, start);
    let Some(each) = (from..start).find(|&k| starts(line, k, "매월")) else { return false };
    (each..start).any(|k| EACH_MONTH.iter().any(|w| starts(line, k, w)))
}

/// 따옴표·낫표 안인가. `’26.`·`‘26학년도`의 점은 연도 표시라 따옴표로 세지 않는다.
fn in_quotes(line: &[char], at: usize) -> bool {
    let year = |i: usize| {
        matches!(line[i], '‘' | '’')
            && number(line, i + 1, 2).is_some_and(|(_, e)| {
                e == i + 3
                    && (starts_any(line, e, &["년", "학년"])
                        || (line.get(e) == Some(&'.') && month_day(line, skip_spaces(line, e + 1)).is_some()))
            })
    };
    let bare: Vec<char> = (0..line.len()).map(|i| if year(i) { ' ' } else { line[i] }).collect();
    quoted(&bare, at)
}

/// 아예 보지 않을 날짜: 따옴표·낫표 안, 파일 이름 안, 해가 정해지지 않은 것("매년", "다음 해").
pub(super) fn unused(line: &[char], d: &Date) -> bool {
    let before = back_gaps(line, d.start);
    // "까지 " 뒤에 말이 이어지면 날짜는 파일 이름의 한 조각이 아니다.
    let apart = until_at(line, d.end).is_some_and(|i| line.get(i + 2).copied().is_none_or(|c| gap(c) || c == '\n'));
    (in_quotes(line, d.start) && !labelled_quote(line, d))
        || (!apart && in_file_name(line, d.end))
        || RELATIVE.iter().any(|w| ends(line, before, w))
        // "매 3년째의 12월 31일"
        || ends(line, before, "째의")
        // "지난 5. 14.까지 받은"
        || ends(line, before, "지난")
        || monthly(line, d.start)
}

/// "…한 경우"가 조건인가. "못한 경우"와 "제출한 경우에만"은 그 날까지 하라는 말이다.
fn conditional(line: &[char], from: usize) -> bool {
    (from..line.len().min(from + 12)).any(|k| {
        if !(starts(line, k, "한 경우") || starts(line, k, "된 경우")) {
            return false;
        }
        let missed = k > 0 && line[k - 1] == '못';
        let only = DEEDS.iter().any(|w| ends(line, k, w)) && starts_any(line, skip_spaces(line, k + 4), &["에만", "에 한"]);
        !missed && !only
    })
}

/// "까지" 뒤의 말이 끝나는 날·셈을 말하는가.
fn bounded(line: &[char], next: usize) -> bool {
    // "까지 총 8차례"
    if starts(line, next, "총 ") {
        return number(line, skip_spaces(line, next + 1), 4).is_some_and(|(_, e)| starts_any(line, skip_spaces(line, e), &TOTALS));
    }
    NOT_UNTIL.iter().any(|w| {
        if !starts(line, next, w) {
            return false;
        }
        let mut k = next + w.chars().count();
        if matches!(line.get(k), Some('한' | '된')) {
            k += 1;
        }
        !starts_any(line, skip_spaces(line, k), &ASKED_FOR)
    })
}

/// "까지 1주 48시간", "까지 1년간". "26년 사업계획서"·"2개월분"은 아니다.
fn lasting(line: &[char], next: usize) -> bool {
    let Some((_, e)) = number(line, next, 2) else { return false };
    let Some(unit) = ["주", "년", "개월"].into_iter().find(|w| starts(line, e, w)) else { return false };
    let after = skip_spaces(line, e + unit.chars().count());
    starts_any(line, after, &["간", "이상", "동안"]) || line.get(after).is_some_and(char::is_ascii_digit)
}

/// `from`부터 그 문장의 끝까지에 지난 일의 말끝("하였으나", "했다")이 있는가. "했으면"·"했던"은 아니다.
pub(super) fn narrated(line: &[char], from: usize) -> bool {
    // 받침이 ㅆ인 글자. "있"·"겠"은 지난 일이 아니다.
    let past = |c: char| ('가'..='힣').contains(&c) && (c as u32 - '가' as u32) % 28 == 20 && c != '있' && c != '겠';
    (from..sentence_stop(line, from)).any(|k| past(line[k]) && starts_any(line, k + 1, &PAST_TAILS))
}

/// 문장이 "면제한다"·"적용합니다"로 끝나는가.
fn ending(line: &[char], from: usize) -> bool {
    let mut stop = sentence_stop(line, from);
    while stop > from && (gap(line[stop - 1]) || line[stop - 1] == '.') {
        stop -= 1;
    }
    ENDING_VERBS.iter().any(|w| ends(line, stop, w))
}

/// 날짜 뒤의 "까지" 자리. "퇴근 전까지"의 "퇴근 전"은 넘는다.
pub(super) fn until_at(line: &[char], end: usize) -> Option<usize> {
    let i = skip_spaces(line, end);
    let past = BEFORE_TAILS.iter().find(|w| starts(line, i, w)).map(|w| skip_spaces(line, i + w.chars().count()));
    [Some(i), past].into_iter().flatten().find(|&k| starts(line, k, "까지"))
}

/// 바로 뒤의 "까지"가 끝나는 날을 말하는가. 거짓이면 아예 내지 않는다.
pub(super) fn until(line: &[char], end: usize) -> bool {
    // "까지의 실적"
    let Some(i) = until_at(line, end).filter(|i| line.get(i + 2) != Some(&'의')) else { return false };
    let mut next = skip_spaces(line, i + 2);
    // "까지를 말한다"
    if starts_any(line, next, &["를 말한다", "를 말함"]) {
        return false;
    }
    // "까지로 한정한다"
    if line.get(next) == Some(&'로') {
        next = skip_spaces(line, next + 1);
    }
    !starts_any(line, next, &QUALIFIES)
        && !bounded(line, next)
        && !lasting(line, next)
        && !conditional(line, next)
        && !narrated(line, i + 2)
        && !ending(line, i + 2)
}

/// "까지"(`until`이 참인 자리)가 분명한 기한인가.
pub(super) fn asked(line: &[char], start: usize, end: usize) -> bool {
    judge_until(line, &dates(line), start, end) == Verdict::Due
}

/// "상반기 7. 10., 하반기 12. 11.까지", "1차분을 …, 2차분을 …까지": `k`번 날짜와 끝의 "까지"를 함께 갖는 마지막 날짜의 차례.
pub(super) fn shared(line: &[char], all: &[Date], k: usize) -> usize {
    let mut m = k;
    while let Some(next) = all.get(m + 1) {
        let between: String = line[all[m].end..next.start].iter().collect();
        let Some(name) = between.trim().strip_prefix(',').map(str::trim) else { break };
        let before: String = line[..back_gaps(line, all[m].start)].iter().rev().take(2).collect();
        // 조사는 두 이름에 같이 붙어 있을 때만 뗀다.
        let last = |s: &mut dyn Iterator<Item = char>| {
            let c = s.next()?;
            if "을를은는".contains(c) { s.next().map(|n| (n, true)) } else { Some((c, false)) }
        };
        let alike = last(&mut name.chars().rev()).is_some_and(|n| ROUND_ENDS.contains(n.0) && last(&mut before.chars()) == Some(n));
        if !(name.is_empty() || (alike && name.chars().count() <= 8 && !name.contains(' '))) {
            break;
        }
        m += 1;
    }
    m
}

/// 날짜 뒤가 고친 날·시행한 날을 말한다.
pub(super) fn dated_only(line: &[char], end: usize) -> bool {
    starts_any(line, skip_spaces(line, end), &["개정", "시행", "제정", "공포", "발행", "작성", "현재"])
}

/// "11. 5.이었으나": 바뀌기 전의 날이다.
pub(super) fn former(line: &[char], end: usize) -> bool {
    starts_any(line, skip_spaces(line, end), &["이었", "였"])
}

/// 날짜 뒤의 화살표(`→`, `->`)를 넘은 자리. 바뀐 날이 뒤에 온다.
pub(super) fn arrow_after(line: &[char], end: usize) -> Option<usize> {
    let i = skip_gaps(line, end);
    let after = if matches!(line.get(i), Some('→' | '⇒' | '➔' | '➜')) {
        i + 1
    } else if starts_any(line, i, &["->", "=>"]) {
        i + 2
    } else {
        return None;
    };
    Some(skip_gaps(line, after))
}

/// 빈칸과 줄 나눔을 넘은 자리.
pub(super) fn skip_lines(line: &[char], mut i: usize) -> usize {
    while line.get(i).is_some_and(|&c| gap(c) || c == '\n') {
        i += 1;
    }
    i
}

/// 날짜 뒤에서 범위를 잇는 말(`~`, "부터")을 넘은 자리. 줄을 넘는 것은 잇는 말 뒤와, 줄머리의 물결표뿐이다
/// (줄머리의 `-`는 글머리표다).
pub(super) fn range_after(line: &[char], end: usize) -> Option<usize> {
    let mut i = skip_gaps(line, end);
    if line.get(i) == Some(&'\n') {
        i = skip_lines(line, i);
        if !line.get(i).copied().is_some_and(wave) {
            return None;
        }
    }
    let after = if line.get(i).copied().is_some_and(tilde) {
        i + 1
    } else if starts_any(line, i, &["부터", "에서"]) {
        i + 2
    } else {
        return None;
    };
    let mut j = skip_lines(line, after);
    if line.get(j) == Some(&',') {
        j = skip_lines(line, j + 1);
    }
    Some(j)
}

/// 앞의 날짜(읽지 못한 것도)에서 이어지는 범위의 끝인가. `before`는 앞서 읽은 날짜들이다.
pub(super) fn range_end(line: &[char], start: usize, before: &[Date]) -> bool {
    let strip = |mut i: usize, lines: bool| {
        while i > 0 && (gap(line[i - 1]) || line[i - 1] == ',' || (lines && line[i - 1] == '\n')) {
            i -= 1;
        }
        i
    };
    let j = strip(start, true);
    let (mark, waved) = if j > 0 && tilde(line[j - 1]) {
        (j - 1, wave(line[j - 1]))
    } else if ends(line, j, "부터") || ends(line, j, "에서") {
        (j - 2, false)
    } else {
        return false;
    };
    let p = strip(mark, waved);
    // "12. 1. 오전부터"
    if before.iter().any(|d| d.end == p) {
        return true;
    }
    let Some(&c) = p.checked_sub(1).map(|k| &line[k]) else { return false };
    let numbered = p >= 2 && (line[p - 2].is_ascii_digit() || line[p - 2] == ')');
    c.is_ascii_digit() || c == ')' || (".년일월시분".contains(c) && numbered)
}

/// 날짜 `k`에서 시작하는 범위의 끝 자리.
pub(super) fn span_end(line: &[char], all: &[Date], k: usize) -> Option<usize> {
    let d = all[k];
    let at = range_after(line, d.end)?;
    if let Some(next) = all.get(k + 1).filter(|n| n.start == at) {
        return (!unused(line, next)).then_some(next.end);
    }
    let (m, first) = d.md;
    let (n, e) = number(line, at, 2)?;
    // `2026-11-01~11-05`
    if d.year && line[d.start..d.end].contains(&'-') && e == at + 2 && line.get(e) == Some(&'-') {
        let (day, end) = number(line, e + 1, 2)?;
        let whole = end == e + 3 && line.get(end) != Some(&'-') && date_boundary(line, end);
        return (valid_md(n, day) && whole).then(|| extend(line, end));
    }
    if line.get(e) == Some(&'.') {
        // `2026.12.1~12.9`: 끝 온점 없는 월.일.
        if let Some((day, end)) = number(line, skip_spaces(line, e + 1), 2) {
            let glued = line.get(end).is_some_and(|c| *c == '.' || c.is_ascii_alphanumeric());
            return (valid_md(n, day) && !glued && date_boundary(line, end)).then(|| extend(line, end));
        }
        // `~ 5.(금)`, `~8.`: 달을 이어받는다.
        let day = !d.words && n > first && valid_md(m, n) && (weekday_paren(line, e + 1) || date_boundary(line, e + 1));
        return day.then(|| extend(line, e + 1));
    }
    // `12월 1일~5일`, `5. 4.(월) ~ 8일(금)`: 달을 이어받는다. `5일 이내`는 길이다.
    let next = skip_spaces(line, e + 1);
    let day = line.get(e) == Some(&'일') && n > first && valid_md(m, n) && date_boundary(line, e + 1);
    (day && !starts_any(line, next, &LENGTH_TAILS)).then(|| extend(line, e + 1))
}

/// `j` 앞의 빈칸, 쌍점(마크다운 표의 `|`), 괄호 말, 이름표 꼬리를 벗긴 자리.
pub(super) fn name_end(line: &[char], j: usize) -> usize {
    let mut j = back_gaps(line, j);
    // "추가 신청 기한 - 10. 8."
    let dashed = j > 1 && matches!(line[j - 1], '-' | '–' | '—' | '－') && gap(line[j - 2]);
    if j > 0 && (dashed || matches!(line[j - 1], ':' | '：' | '|')) {
        j = back_gaps(line, j - 1);
    }
    if j > 0 && matches!(line[j - 1], ')' | '）') {
        if let Some(open) = (j.saturating_sub(12)..j - 1).rev().find(|&k| matches!(line[k], '(' | '（')) {
            j = back_gaps(line, open);
        }
    }
    if let Some(tail) = LABEL_TAILS.iter().find(|w| ends(line, j, w)) {
        j = back_gaps(line, j - tail.chars().count());
    }
    j
}

/// `j`까지의 글이 끝나는 날을 가진 것의 이름("유효기간", "임기")인가.
pub(super) fn term_name(line: &[char], j: usize) -> bool {
    let mut j = name_end(line, j);
    if j > 0 && matches!(line[j - 1], '은' | '는') {
        j -= 1;
    }
    let period = ["기간", "기한"].iter().any(|w| ends(line, j, w) && TERMS.iter().any(|t| ends(line, back_gaps(line, j - 2), t)));
    period || ends(line, j, "임기")
}

/// 날짜가 유효·계약·근무 따위의 기간이 끝나는 날인가.
pub(super) fn term_end(line: &[char], start: usize) -> bool {
    let mut j = back_gaps(line, start);
    let ranged = if j > 0 && tilde(line[j - 1]) {
        j -= 1;
        true
    } else if ends(line, j, "부터") {
        j -= 2;
        j -= usize::from(j > 0 && line[j - 1] == '로');
        true
    } else {
        false
    };
    j = back_gaps(line, j);
    (ranged && TERM_STARTS.iter().any(|w| ends(line, j, w))) || term_name(line, j)
}

/// 날짜 앞의 "공고일 ~"·"1차:" 따위를 벗긴 자리. 벗긴 것이 있으면 참.
pub(super) fn lead_in(line: &[char], start: usize) -> (usize, bool) {
    let mut j = back_gaps(line, start);
    let mut led = false;
    let notice = |k: usize| NOTICE_DAYS.iter().find(|w| ends(line, k, w)).map(|w| k - w.chars().count());
    loop {
        let colon = usize::from(j > 0 && matches!(line[j - 1], ':' | '：'));
        let round = back_gaps(line, j - colon);
        let next = if j > 0 && wave(line[j - 1]) {
            let k = back_gaps(line, j - 1);
            Some(notice(k).unwrap_or(k))
        } else if ends(line, j, "부터") {
            let mut k = j - 2;
            k -= usize::from(k > 0 && line[k - 1] == '로');
            notice(back_gaps(line, k))
        } else if ends(line, round, "차") && round >= 2 && line[round - 2].is_ascii_digit() {
            let mut k = round - 1;
            while k > 0 && line[k - 1].is_ascii_digit() {
                k -= 1;
            }
            Some(k)
        } else {
            None
        };
        let Some(next) = next else { return (j, led) };
        j = back_gaps(line, next);
        led = true;
    }
}

/// `j`까지의 글이 이름표로 끝나는가.
fn label_at(line: &[char], j: usize) -> Option<Label> {
    let topic = if j > 0 && matches!(line[j - 1], '은' | '는') { j - 1 } else { j };
    if PERIOD_WORDS.iter().any(|w| ends(line, topic, w)) {
        return Some(Label::Period);
    }
    let word = DUE_WORDS.iter().find(|w| ends(line, topic, w))?;
    let s = topic - word.chars().count();
    let thing = NOT_DUE.iter().any(|w| ends(line, back_gaps(line, s), w));
    let cut = *word == "기일" && s > 0 && NOT_GIIL.contains(line[s - 1]);
    (!thing && !cut).then_some(Label::Due)
}

/// 날짜(`at`~`end`)를 감싼 여는 괄호·따옴표의 자리. 날짜("까지") 바로 뒤에서 닫혀야 한다.
fn wrapped(line: &[char], at: usize, end: usize) -> Option<(usize, bool)> {
    let open = back_gaps(line, at).checked_sub(1)?;
    let quote = QUOTES.iter().find(|q| q.0 == line[open]).map(|q| q.1);
    if quote.is_none() && !matches!(line[open], '(' | '（') {
        return None;
    }
    let mut after = skip_spaces(line, end);
    if starts(line, after, "까지") {
        after = skip_spaces(line, after + 2);
    }
    let closed = line.get(after).is_some_and(|&c| quote.map_or(matches!(c, ')' | '）'), |q| c == q));
    closed.then_some((open, quote.is_some()))
}

/// 이름표 바로 뒤에서 따옴표로 감싼 날짜인가("제출기한 “12월 5일(토)”").
fn labelled_quote(line: &[char], d: &Date) -> bool {
    let at = lead_in(line, d.start).0;
    wrapped(line, at, d.end).is_some_and(|(open, quote)| quote && label_at(line, name_end(line, open)).is_some())
}

/// 날짜 앞의 짧은 이름 하나("상반기", "온라인:", "오는")를 넘은 자리. 벗기지 않는 이름은 표와 같다.
fn before_short(line: &[char], at: usize) -> Option<usize> {
    let j = back_gaps(line, at);
    if let Some(w) = COMING.iter().find(|w| ends(line, j, w)) {
        return Some(name_end(line, j - w.chars().count()));
    }
    let colon = (j.saturating_sub(16)..j).rev().find(|&k| matches!(line[k], ':' | '：'))?;
    short_name(&line[colon + 1..j]).map(|_| name_end(line, colon + 1))
}

/// 날짜 바로 앞의 이름표. 첫 참은 사이에 "공고일 ~"·"1차"가 있는 것, 둘째 참은 짧은 이름을 넘은 것이다.
fn label_before(line: &[char], d: &Date) -> Option<((Label, bool), bool)> {
    let (at, led) = lead_in(line, d.start);
    let at = wrapped(line, at, d.end).map_or(at, |w| w.0);
    let j = name_end(line, at);
    if j == d.start {
        return None;
    }
    if let Some(label) = label_at(line, j) {
        return Some(((label, led), false));
    }
    let label = label_at(line, before_short(line, at)?)?;
    Some(((label, led), true))
}

/// 분수·소수일 수 있는 날짜가 이름표에 쌍점으로 이어졌거나 뒤가 "까지"·글의 끝인가. "제출기한 1/2 경과"는 분수다.
fn weak_stands(line: &[char], d: &Date) -> bool {
    let (before, after) = (back_gaps(line, d.start), skip_gaps(line, d.end));
    let joined = before > 0 && !line[before - 1].is_alphanumeric() || ends(line, before, "은") || ends(line, before, "는");
    joined || until_at(line, d.end).is_some() || line.get(after).is_none_or(|c| ".)）\n".contains(*c))
}

/// `a`와 `b` 날짜 사이가 ", 2차"뿐인가: 앞의 이름표를 물려받는다.
fn next_round(line: &[char], a: &Date, b: &Date) -> bool {
    let between: String = line[a.end..b.start].iter().filter(|c| !c.is_whitespace()).collect();
    let round = between.strip_prefix(',').map(|r| r.strip_suffix([':', '：']).unwrap_or(r));
    round.and_then(|r| r.strip_suffix('차')).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// 한 줄로: 탭·줄바꿈 따위는 빈칸으로.
pub(super) fn flat(chars: &[char]) -> String {
    chars.iter().map(|&c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
}

/// 날짜(`a`부터) 둘레를 잘라 낸 글.
pub(super) fn excerpt(line: &[char], a: usize) -> String {
    if line.len() <= LABEL_MAX {
        return flat(line);
    }
    let room = LABEL_MAX - 2;
    let from = a.saturating_sub(30).min(line.len() - room);
    let to = from + room;
    let head = if from > 0 { "…" } else { "" };
    let tail = if to < line.len() { "…" } else { "" };
    format!("{head}{}{tail}", flat(&line[from..to]))
}

pub(super) fn due(para: usize, line: &[char], start: usize, end: usize, label: String, span: bool) -> Due {
    let range = u32::try_from(start).unwrap_or(u32::MAX)..u32::try_from(end).unwrap_or(u32::MAX);
    Due { para, range, text: flat(&line[start..end]), label, span, sure: true }
}

/// 윗줄이 "부터"나 `~`로 끝나 범위가 이어지는가. 빈 줄은 건너뛰고, 다른 칸의 글은 잇지 않는다.
fn opened(paras: &[Para<'_>], i: usize) -> bool {
    let above = paras[..i].iter().rev().take_while(|p| p.cell == paras[i].cell).map(|p| p.text.trim_end());
    above
        .into_iter()
        .find(|t| !t.is_empty())
        .is_some_and(|t| t.ends_with("부터") || t.ends_with(['~', '∼', '～', '〜']))
}

/// 문단 안의 글만으로 찾는 것(규칙 ①②④). `opened`면 첫 날짜는 윗줄에서 이어진 범위의 끝이다.
fn in_paragraph(para: usize, line: &[char], all: &[Date], opened: bool, out: &mut Vec<Due>) {
    let mut taken = 0;
    // 앞 날짜에서 물려받는 이름표: (날짜의 차례, 이름표).
    let mut carried: Option<(usize, (Label, bool))> = None;
    for (k, d) in all.iter().enumerate() {
        if d.start < taken || unused(line, d) || (opened && k == 0) {
            continue;
        }
        let own = label_before(line, d);
        let short = own.is_some_and(|o| o.1);
        let label = own.map(|o| o.0).or_else(|| carried.filter(|c| c.0 == k).map(|c| c.1));
        if d.weak && !(label.is_some() && weak_stands(line, d)) {
            continue;
        }
        // 화살표 앞의 날은 바뀌기 전의 날이다.
        if let Some(at) = arrow_after(line, d.end) {
            if all.get(k + 1).is_some_and(|n| n.start == at) {
                carried = label.map(|l| (k + 1, l));
                continue;
            }
        }
        let judged = judge(line, all, k, label);
        if judged.verdict != Verdict::No {
            let mut found = due(para, line, d.start, judged.end, excerpt(line, d.start), judged.span);
            found.sure = judged.verdict == Verdict::Due;
            out.push(found);
        }
        if judged.span {
            taken = judged.end;
            continue;
        }
        let named = label.is_some_and(|(kind, led)| kind == Label::Due || led);
        // "상반기 …, 하반기 …": 이름을 붙여 늘어놓으면 다음 날짜도 같은 이름표의 것이다.
        let listed = short && next_named(line, all, d.end).is_some_and(|(m, who)| m == k + 1 && who.is_some());
        if named && (listed || all.get(k + 1).is_some_and(|n| next_round(line, d, n))) {
            carried = label.map(|l| (k + 1, (l.0, true)));
        }
    }
}

/// 문서 차례의 문단들에서 기한을 찾는다. 결과도 문서 차례다.
pub fn find(paras: &[Para<'_>]) -> Vec<Due> {
    let lines: Vec<Vec<char>> = paras.iter().map(|p| p.text.chars().collect()).collect();
    let boxes = boxes(paras);
    let tables = by_table(&boxes);
    let mut out = label_cells(&boxes, &tables, &lines);
    out.extend(row_cells(&boxes, &tables, &lines));
    let taken: HashSet<(usize, u32)> = out.iter().map(|d| (d.para, d.range.start)).collect();

    let mut own = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        in_paragraph(i, line, &dates(line), opened(paras, i), &mut own);
    }
    own.retain(|d| !taken.contains(&(d.para, d.range.start)));
    // 날짜로 시작하는 칸은 왼쪽 칸이 "유효기간"·"임기"면 그 기간의 끝이다.
    own.retain(|d| {
        let Some(c) = paras[d.para].cell else { return true };
        let line = &lines[d.para];
        !(bare(line, lead_in(line, d.range.start as usize).0)
            && left_of(&tables, c).is_some_and(|b| {
                let name: Vec<char> = b.text(&lines).chars().collect();
                term_name(&name, name.len())
            }))
    });
    // 칸에 날짜만 적혔으면 둘째 줄은 이웃 칸의 글이다.
    for d in &mut own {
        let (Some(c), line) = (paras[d.para].cell, &lines[d.para]) else { continue };
        let (a, b) = (d.range.start as usize, d.range.end as usize);
        let rest: String = line[..a].iter().chain(&line[b..]).collect();
        if rest.replace("까지", "").chars().filter(|c| c.is_alphabetic()).count() < 4 {
            if let Some(name) = name_of(&tables, c, &lines) {
                d.label = name;
            }
        }
    }
    out.append(&mut own);
    out.sort_by_key(|d| (d.para, d.range.start));
    // 두 이름표 칸이 같은 값을 가리킬 수 있다.
    out.dedup_by_key(|d| (d.para, d.range.start));
    out
}
