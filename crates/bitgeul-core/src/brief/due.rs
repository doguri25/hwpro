//! 규칙으로 찾는 기한. 틀린 기한을 보이지 않는 것이 많이 찾는 것보다 앞선다: 애매하면 뺀다. 연도를 채우지 않고 날짜를 셈하지 않는다.
//!
//! 기한으로 치는 것: ① 날짜(요일 괄호·시각이 뒤따라도 된다) 바로 뒤의 "까지"(기간의 끝은 아니다), ② "기한·마감·기일·제출일" 뒤의 날짜,
//! ③ 그 낱말이 든 이름표 칸의 오른쪽(없으면 아래) 칸의 첫 날짜, ④ "신청·접수·제출 기간"에 딸린 두 날짜(기간).
//! 치지 않는 것: 따옴표·낫표 안, 파일 이름 안, 해가 정해지지 않은 날("매년", "다음 해", "매월"), 윗줄에서 "부터"로 이어진 끝,
//! 유효·계약·근무 따위의 기간이 끝나는 날, "까지의", 적용·감면이 끝나는 날, "신고한 경우" 같은 조건, 지난 일을 적은 문장.
//!
//! 막는 말과 이름표는 `words.rs`, 날짜를 읽는 일은 `date.rs`, 표의 칸은 `table.rs`에 있다.

use std::collections::HashSet;
use std::ops::Range;

use super::date::*;
use super::table::{bare, boxes, by_table, label_cells, left_of, name_of, row_cells};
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
    /// 거짓이면 기한인지 살펴볼 날짜: 이름표 없이 "까지"뿐이고 해 달라는 말이 없다.
    pub sure: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Label {
    Due,
    Period,
}

/// 문장의 끝: 줄 나눔, ※, 빈칸이 따르는 온점(숫자 뒤의 온점은 아니다).
fn sentence_end(line: &[char], k: usize) -> bool {
    match line[k] {
        '\n' | '※' => true,
        '.' => !(k > 0 && line[k - 1].is_ascii_digit()) && line.get(k + 1).copied().is_none_or(|c| gap(c) || c == '\n'),
        _ => false,
    }
}

/// `from`부터 그 문장의 끝 자리.
fn sentence_stop(line: &[char], from: usize) -> usize {
    (from..line.len()).find(|&k| sentence_end(line, k)).unwrap_or(line.len())
}

/// 날짜가 달마다 돌아오는가: "매월"이 바로 앞이거나, 같은 문장의 "매월"과 날짜 사이에 "다음 달" 따위가 있다.
fn monthly(line: &[char], start: usize) -> bool {
    if ends(line, back_gaps(line, start), "매월") {
        return true;
    }
    let from = (0..start).rev().find(|&k| sentence_end(line, k)).map_or(0, |k| k + 1);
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
    let after = skip_spaces(line, d.end);
    // "까지 " 뒤에 말이 이어지면 날짜는 파일 이름의 한 조각이 아니다.
    let apart = starts(line, after, "까지") && line.get(after + 2).copied().is_none_or(|c| gap(c) || c == '\n');
    in_quotes(line, d.start)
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
fn narrated(line: &[char], from: usize) -> bool {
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

/// 바로 뒤의 "까지"가 기한을 말하는가.
pub(super) fn until(line: &[char], end: usize) -> bool {
    let i = skip_spaces(line, end);
    // "까지의 실적"
    if !starts(line, i, "까지") || line.get(i + 2) == Some(&'의') {
        return false;
    }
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

/// "까지"(`until`이 참인 자리) 뒤에서 같은 문장 안에 해 달라는 말이 있거나 글이 거기서 끝나는가.
/// "까지입니다"는 문장 앞에서 낼 것·할 것을 말했을 때만이다.
pub(super) fn asked(line: &[char], start: usize, end: usize) -> bool {
    let after = skip_spaces(line, end) + 2;
    let mut next = skip_spaces(line, after);
    // "까지(필착)"
    while matches!(line.get(next), Some('(' | '（')) {
        let Some(close) = (next..line.len()).find(|&k| matches!(line[k], ')' | '）')) else { break };
        next = skip_spaces(line, close + 1);
    }
    if line.get(next).is_none_or(|c| matches!(c, '.' | ')' | '）' | '|' | '\n' | '※' | '」')) {
        return true;
    }
    let stop = sentence_stop(line, next);
    // "까지 공사하니 협조 바랍니다": 앞마디가 내는 일이 아니면 뒤의 해 달라는 말은 이 날짜의 것이 아니다.
    let cut = (next + 1..stop).find(|&k| (gap(line[k]) || line[k] == ',') && REASON_ENDS.iter().any(|w| ends(line, k, w)));
    let handed = |k: usize| HAND_INS.iter().chain(&REASON_DEEDS).any(|w| starts(line, k, w));
    if cut.is_some_and(|cut| !(next..cut).any(handed)) {
        return false;
    }
    // "1차는 …까지, 2차는 …까지"
    let listed = ends(line, back_gaps(line, stop), "까지");
    if listed || (next..stop).any(|k| ASK_WORDS.iter().any(|w| starts(line, k, w))) {
        return true;
    }
    let from = (0..start).rev().find(|&k| sentence_end(line, k)).map_or(0, |k| k + 1);
    starts_any(line, after, &COPULAS) && (from..start).any(|k| DEADLINE_DEEDS.iter().any(|w| starts(line, k, w)))
}

/// 이은 두 날짜(`start`~`end`)가 내는 일의 기간인가. 앞의 이름이 말하지 않으면 뒤에서 먼저 나오는 것을 따른다.
fn handed_in(line: &[char], start: usize, end: usize) -> bool {
    let not = |w: &&str| NOT_HAND_INS.contains(w) || TERMS.contains(w);
    let mut j = name_end(line, lead_in(line, start).0);
    // "안전점검(3. 9. ~ 3. 11.)을 마친 뒤 … 제출": 괄호 안의 기간은 괄호 앞의 이름만 본다.
    let inside = j > 0 && matches!(line[j - 1], '(' | '（');
    if inside {
        j = back_gaps(line, j - 1);
    }
    if j > 0 && matches!(line[j - 1], '은' | '는') {
        j -= 1;
    }
    if let Some(w) = ["기간", "기한", "일시"].iter().find(|w| ends(line, j, w)) {
        j = back_gaps(line, j - w.chars().count());
    }
    if HAND_INS.iter().any(|w| ends(line, j, w)) {
        return true;
    }
    if inside || NOT_HAND_INS.iter().chain(&TERMS).any(|w| ends(line, j, w)) {
        return false;
    }
    let stop = sentence_stop(line, end);
    for k in end..stop {
        if NOT_HAND_INS.iter().chain(&TERMS).any(|w| not(w) && starts(line, k, w)) {
            return false;
        }
        let Some(w) = HAND_INS.iter().find(|w| starts(line, k, w)) else { continue };
        let rest = k + w.chars().count();
        let last = skip_spaces(line, rest);
        // "신청받은 서류"는 이미 받은 것이다.
        let done = starts_any(line, last, &["받은", "받았"]);
        if last >= stop || line[last] == ')' || (!done && starts_any(line, rest, &HAND_IN_FORMS)) {
            return true;
        }
    }
    false
}

/// "상반기 7. 10., 하반기 12. 11.까지": `k`번 날짜와 끝의 "까지"를 함께 갖는 마지막 날짜의 차례.
fn shared(line: &[char], all: &[Date], k: usize) -> usize {
    let mut m = k;
    while let Some(next) = all.get(m + 1) {
        let between: String = line[all[m].end..next.start].iter().collect();
        let Some(name) = between.trim().strip_prefix(',').map(str::trim) else { break };
        let before = back_gaps(line, all[m].start);
        let alike = name.chars().last().is_some_and(|c| ROUND_ENDS.contains(c) && before > 0 && line[before - 1] == c);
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
fn skip_lines(line: &[char], mut i: usize) -> usize {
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
fn name_end(line: &[char], j: usize) -> usize {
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
fn term_end(line: &[char], start: usize) -> bool {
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

/// 날짜 바로 앞의 이름표("제출기한:", "접수 기간은 "). 참이면 사이에 "공고일 ~"·"1차"가 있다.
fn label_before(line: &[char], start: usize) -> Option<(Label, bool)> {
    let (at, led) = lead_in(line, start);
    let j = name_end(line, at);
    if j == start {
        return None;
    }
    let topic = if j > 0 && matches!(line[j - 1], '은' | '는') { j - 1 } else { j };
    if PERIOD_WORDS.iter().any(|w| ends(line, topic, w)) {
        return Some((Label::Period, led));
    }
    let word = DUE_WORDS.iter().find(|w| ends(line, topic, w))?;
    let s = topic - word.chars().count();
    let thing = NOT_DUE.iter().any(|w| ends(line, back_gaps(line, s), w));
    let cut = *word == "기일" && s > 0 && NOT_GIIL.contains(line[s - 1]);
    (!thing && !cut).then_some((Label::Due, led))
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
        let label = label_before(line, d.start).or_else(|| carried.filter(|c| c.0 == k).map(|c| c.1));
        if d.weak && label.is_none() {
            continue;
        }
        // 이름표가 없어도 내는 일의 기간이면 끝 날이 기한이다.
        let span = span_end(line, all, k).filter(|&e| {
            !dated_only(line, e) && (label.is_some() || (!former(line, e) && !narrated(line, e) && handed_in(line, d.start, e)))
        });
        if let Some(end) = span {
            out.push(due(para, line, d.start, end, excerpt(line, d.start), true));
            taken = end;
            continue;
        }
        // 화살표 앞의 날은 바뀌기 전의 날이다.
        if let Some(at) = arrow_after(line, d.end) {
            if all.get(k + 1).is_some_and(|n| n.start == at) {
                carried = label.map(|l| (k + 1, l));
                continue;
            }
        }
        let open = range_after(line, d.end).is_none() && !dated_only(line, d.end) && !former(line, d.end);
        let named = open && label.is_some_and(|(kind, led)| kind == Label::Due || led);
        let until_end = all[shared(line, all, k)].end;
        if named || (until(line, until_end) && !range_end(line, d.start, &all[..k]) && !term_end(line, d.start)) {
            let mut found = due(para, line, d.start, d.end, excerpt(line, d.start), false);
            found.sure = label.is_some() || asked(line, d.start, until_end);
            out.push(found);
        }
        if named && all.get(k + 1).is_some_and(|n| next_round(line, d, n)) {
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
