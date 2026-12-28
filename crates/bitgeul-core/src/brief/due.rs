//! 규칙으로 찾는 기한. 틀린 기한을 보이지 않는 것이 많이 찾는 것보다 앞선다: 애매하면 뺀다. 연도를 채우지 않고 날짜를 셈하지 않는다.
//!
//! 기한으로 치는 것: ① 날짜(요일 괄호·시각이 뒤따라도 된다) 바로 뒤의 "까지"(기간의 끝은 아니다), ② "기한·마감·기일·제출일" 뒤의 날짜,
//! ③ 그 낱말이 든 이름표 칸의 오른쪽(없으면 아래) 칸의 첫 날짜, ④ "신청·접수·제출 기간"에 딸린 두 날짜(기간).
//! 치지 않는 것: 따옴표·낫표 안, 파일 이름 안, 해가 정해지지 않은 날("매년", "다음 해", "매월"로 시작한 문장), 윗줄에서 "부터"로 이어진 끝,
//! "까지의", 적용·감면 따위가 끝나는 날, "신고한 경우" 같은 조건, 지난 일을 적은 문장.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::check::{date_boundary, full_date_end, scan};
use scan::{ends, in_file_name, number, quoted, skip_spaces, starts, starts_any};

/// 둘째 줄의 글자 수 상한.
const LABEL_MAX: usize = 80;
/// 이름표 칸으로 치는 글(빈칸을 뺀 것)의 길이 상한.
const HEADING_MAX: usize = 16;
/// 이름표 칸의 값: 날짜 뒤에 이보다 긴 글이 이어지면 설명하는 글로 보고 뺀다.
const AFTER_VALUE_MAX: usize = 30;

/// 이름표의 낱말. 긴 것이 앞선다.
const DUE_WORDS: [&str; 9] = ["마감일시", "마감시한", "마감일", "제출일시", "제출일", "기한일", "기한", "마감", "기일"];
/// 날짜 앞에 있으면 해마다 돌아오거나 어느 해인지 글만으로 모르는 날이다.
const RELATIVE: [&str; 15] = [
    "매년", "해마다", "매 학년도", "매학년도", "당해 연도", "당해연도", "해당 연도", "해당연도", "다음 해", "다음해", "이듬해", "익년",
    "다음 연도", "발급 연도의", "발급연도의",
];
/// "까지" 뒤에 오면 기한이 아니라 끝나는 날(적용·감면 따위의 기간)이나 지난 일의 셈이다.
const NOT_UNTIL: [&str; 14] = ["누적", "누계", "발생", "유효", "효력", "적용", "실적", "면제", "경감", "감면", "수납", "한정", "총 ", "반년"];
/// 지난 일을 적은 문장의 말끝.
const PAST: &str = "였었았했됐졌왔";
/// 기한이 아니라 물건·계약의 끝나는 날.
const NOT_DUE: [&str; 7] = ["유효", "유통", "사용", "보존", "보증", "계약", "임기"];
const PERIOD_WORDS: [&str; 6] = ["신청 기간", "접수 기간", "제출 기간", "신청기간", "접수기간", "제출기간"];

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Label {
    Due,
    Period,
}

/// 글에서 읽은 날짜 하나. `end`는 요일 괄호와 시각까지 넘은 자리.
#[derive(Debug, Clone, Copy)]
struct Date {
    start: usize,
    end: usize,
    /// `월·일` 글자로 적었으면 (월, 일). 뒤의 `~5일`이 이어받는다.
    worded: Option<(u32, u32)>,
}

fn gap(c: char) -> bool {
    scan::is_space(c) || c == '\t'
}

fn skip_gaps(line: &[char], mut i: usize) -> usize {
    while line.get(i).copied().is_some_and(gap) {
        i += 1;
    }
    i
}

fn back_gaps(line: &[char], mut i: usize) -> usize {
    while i > 0 && gap(line[i - 1]) {
        i -= 1;
    }
    i
}

fn apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’' | '‘' | 'ʼ' | '′')
}

fn tilde(c: char) -> bool {
    matches!(c, '~' | '∼' | '～' | '〜' | '-' | '–' | '—')
}

fn valid_md(m: u32, d: u32) -> bool {
    let max = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 29,
        _ => 0,
    };
    d >= 1 && d <= max
}

/// `i`의 `12. 5.`(끝 온점이 있어야 한다)나 `12월 5일`. (끝, 글자로 적었으면 (월, 일))
fn month_day(line: &[char], i: usize) -> Option<(usize, Option<(u32, u32)>)> {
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
fn date_at(line: &[char], i: usize) -> Option<(usize, Option<(u32, u32)>)> {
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
fn head_ok(line: &[char], i: usize) -> bool {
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
fn time_at(line: &[char], i: usize) -> Option<usize> {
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
fn extend(line: &[char], mut end: usize) -> usize {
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
fn dates(line: &[char]) -> Vec<Date> {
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

/// 아예 보지 않을 날짜: 따옴표·낫표 안, 파일 이름 안, 해가 정해지지 않은 것("매년", "다음 해").
fn unused(line: &[char], d: &Date) -> bool {
    let before = back_gaps(line, d.start);
    quoted(line, d.start)
        || in_file_name(line, d.end)
        || RELATIVE.iter().any(|w| ends(line, before, w))
        // 달마다 하는 일을 적은 문장의 날짜.
        || (0..d.start).any(|k| starts(line, k, "매월"))
}

/// 바로 뒤의 "까지"가 기한을 말하는가("까지의 실적", "까지 면제한다", 지난 일을 적은 문장은 아니다).
fn until(line: &[char], end: usize) -> bool {
    let i = skip_spaces(line, end);
    if !starts(line, i, "까지") || line.get(i + 2) == Some(&'의') {
        return false;
    }
    let mut next = skip_spaces(line, i + 2);
    // "까지로 한정한다"
    if line.get(next) == Some(&'로') {
        next = skip_spaces(line, next + 1);
    }
    // "까지 1주 48시간", "까지 1년간"
    let length = number(line, next, 2).is_some_and(|(_, e)| starts_any(line, e, &["주", "년", "개월"]));
    // "까지 신고한 경우"는 조건을 말한다.
    let case = (next..line.len().min(next + 12)).any(|k| starts(line, k, "한 경우") || starts(line, k, "된 경우"));
    !starts_any(line, next, &NOT_UNTIL) && !length && !case && !narrated(line, i + 2)
}

/// `from`부터 그 문장의 끝까지에 지난 일의 말끝이 있는가. 숫자 뒤의 온점은 문장 끝이 아니다.
fn narrated(line: &[char], from: usize) -> bool {
    let stop = (from..line.len())
        .find(|&k| line[k] == '.' && !(k > 0 && line[k - 1].is_ascii_digit()) && line.get(k + 1).copied().is_none_or(gap))
        .unwrap_or(line.len());
    line[from..stop].iter().any(|&c| PAST.contains(c))
}

/// 날짜 뒤가 고친 날·시행한 날을 말한다.
fn dated_only(line: &[char], end: usize) -> bool {
    starts_any(line, skip_spaces(line, end), &["개정", "시행", "제정", "공포", "발행", "작성", "현재"])
}

/// 날짜 뒤에서 범위를 잇는 말(`~`, "부터")을 넘은 자리.
fn range_after(line: &[char], end: usize) -> Option<usize> {
    let i = skip_gaps(line, end);
    let after = if line.get(i).copied().is_some_and(tilde) {
        i + 1
    } else if starts_any(line, i, &["부터", "에서"]) {
        i + 2
    } else {
        return None;
    };
    let mut j = skip_gaps(line, after);
    if line.get(j) == Some(&',') {
        j = skip_gaps(line, j + 1);
    }
    Some(j)
}

/// 앞의 날짜(읽지 못한 것도)에서 이어지는 범위의 끝인가.
fn range_end(line: &[char], start: usize) -> bool {
    let strip = |mut i: usize| {
        while i > 0 && (gap(line[i - 1]) || line[i - 1] == ',') {
            i -= 1;
        }
        i
    };
    let j = strip(start);
    let mark = if j > 0 && tilde(line[j - 1]) {
        j - 1
    } else if ends(line, j, "부터") || ends(line, j, "에서") {
        j - 2
    } else {
        return false;
    };
    let p = strip(mark);
    let Some(&c) = p.checked_sub(1).map(|k| &line[k]) else { return false };
    let numbered = p >= 2 && (line[p - 2].is_ascii_digit() || line[p - 2] == ')');
    c.is_ascii_digit() || c == ')' || (".년일월시분".contains(c) && numbered)
}

/// 날짜 `k`에서 시작하는 범위의 끝 자리.
fn span_end(line: &[char], all: &[Date], k: usize) -> Option<usize> {
    let d = all[k];
    let at = range_after(line, d.end)?;
    if let Some(next) = all.get(k + 1).filter(|n| n.start == at) {
        return (!unused(line, next)).then_some(next.end);
    }
    // `12월 1일~5일`: 달을 이어받는다.
    let (m, first) = d.worded?;
    let (last, e) = number(line, at, 2)?;
    let day = line.get(e) == Some(&'일') && last > first && valid_md(m, last) && date_boundary(line, e + 1);
    day.then(|| extend(line, e + 1))
}

/// 날짜 바로 앞의 이름표("제출기한:", "접수 기간은 ").
fn label_before(line: &[char], start: usize) -> Option<Label> {
    let mut j = back_gaps(line, start);
    let mut apart = j < start;
    if j > 0 && matches!(line[j - 1], ':' | '：') {
        j = back_gaps(line, j - 1);
        apart = true;
    }
    if j > 0 && matches!(line[j - 1], ')' | '）') {
        if let Some(open) = (j.saturating_sub(12)..j - 1).rev().find(|&k| matches!(line[k], '(' | '（')) {
            j = back_gaps(line, open);
        }
    }
    if !apart {
        return None;
    }
    let topic = if j > 0 && matches!(line[j - 1], '은' | '는') { j - 1 } else { j };
    if PERIOD_WORDS.iter().any(|w| ends(line, topic, w)) {
        return Some(Label::Period);
    }
    let word = DUE_WORDS.iter().find(|w| ends(line, j, w))?;
    let s = j - word.chars().count();
    let thing = NOT_DUE.iter().any(|w| ends(line, back_gaps(line, s), w));
    // `조기일`, `분기일`
    let cut = *word == "기일" && s > 0 && "학조분주장단초말".contains(line[s - 1]);
    (!thing && !cut).then_some(Label::Due)
}

/// 이름표 칸의 글인가.
fn heading(text: &str) -> Option<Label> {
    let mut s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    loop {
        let before = s.len();
        s.truncate(s.trim_end_matches([':', '：']).len());
        if s.ends_with([')', '）']) {
            if let Some(i) = s.rfind(['(', '（']) {
                s.truncate(i);
            }
        }
        if s.len() == before {
            break;
        }
    }
    if s.chars().count() > HEADING_MAX {
        return None;
    }
    if PERIOD_WORDS.iter().any(|w| !w.contains(' ') && s.ends_with(w)) {
        return Some(Label::Period);
    }
    let rest = DUE_WORDS.iter().find_map(|w| s.strip_suffix(w))?;
    (!NOT_DUE.iter().any(|w| rest.ends_with(w))).then_some(Label::Due)
}

/// 한 줄로: 탭·줄바꿈 따위는 빈칸으로.
fn flat(chars: &[char]) -> String {
    chars.iter().map(|&c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
}

/// 날짜(`a`부터) 둘레를 잘라 낸 글.
fn excerpt(line: &[char], a: usize) -> String {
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

fn due(para: usize, line: &[char], start: usize, end: usize, label: String, span: bool) -> Due {
    let range = u32::try_from(start).unwrap_or(u32::MAX)..u32::try_from(end).unwrap_or(u32::MAX);
    Due { para, range, text: flat(&line[start..end]), label, span }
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
    for (k, d) in all.iter().enumerate() {
        if d.start < taken || unused(line, d) || (opened && k == 0) {
            continue;
        }
        let label = label_before(line, d.start);
        let span = label.and_then(|_| span_end(line, all, k)).filter(|&e| !dated_only(line, e));
        if let Some(end) = span {
            out.push(due(para, line, d.start, end, excerpt(line, d.start), true));
            taken = end;
            continue;
        }
        let named = label == Some(Label::Due) && range_after(line, d.end).is_none() && !dated_only(line, d.end);
        if named || (until(line, d.end) && !range_end(line, d.start)) {
            out.push(due(para, line, d.start, d.end, excerpt(line, d.start), false));
        }
    }
}

/// 표의 칸 하나: 그 문단들(문서 차례).
struct Slot {
    at: Cell,
    paras: Vec<usize>,
}

impl Slot {
    fn text(&self, lines: &[Vec<char>]) -> String {
        let joined: Vec<String> = self.paras.iter().map(|&p| flat(&lines[p])).filter(|t| !t.is_empty()).collect();
        joined.join(" ")
    }
}

fn boxes(paras: &[Para<'_>]) -> Vec<Slot> {
    let mut out: Vec<Slot> = Vec::new();
    let mut seen = HashMap::new();
    for (i, p) in paras.iter().enumerate() {
        let Some(at) = p.cell else { continue };
        let k = *seen.entry((at.table, at.row, at.col)).or_insert_with(|| {
            out.push(Slot { at, paras: Vec::new() });
            out.len() - 1
        });
        out[k].paras.push(i);
    }
    out
}

/// 칸 `c`의 오른쪽(`right`) 또는 아래에 닿은 칸.
fn beside<'b>(all: &'b HashMap<u32, Vec<&'b Slot>>, c: Cell, right: bool) -> Option<&'b Slot> {
    all.get(&c.table)?.iter().copied().find(|b| {
        let o = b.at;
        if right {
            o.col == c.col + c.cols && o.row <= c.row && c.row < o.row + o.rows
        } else {
            o.row == c.row + c.rows && o.col <= c.col && c.col < o.col + o.cols
        }
    })
}

/// 칸 `c`의 왼쪽(없으면 위)에 닿은 칸의 글.
fn name_of(all: &HashMap<u32, Vec<&Slot>>, c: Cell, lines: &[Vec<char>]) -> Option<String> {
    let touching = |left: bool| {
        all.get(&c.table)?.iter().find(|b| {
            let o = b.at;
            if left {
                o.col + o.cols == c.col && o.row <= c.row && c.row < o.row + o.rows
            } else {
                o.row + o.rows == c.row && o.col <= c.col && c.col < o.col + o.cols
            }
        })
    };
    let text = [true, false].into_iter().filter_map(touching).map(|b| b.text(lines)).find(|t| !t.is_empty())?;
    Some(excerpt(&text.chars().collect::<Vec<_>>(), 0))
}

/// 이름표 칸의 값 칸에서 읽는다(규칙 ③). 날짜가 없으면 `None`, 있으면 그 첫 날짜를 본 결과.
fn value(b: &Slot, kind: Label, name: &str, lines: &[Vec<char>]) -> Option<Option<Due>> {
    let (para, all) = b.paras.iter().map(|&p| (p, dates(&lines[p]))).find(|(_, all)| !all.is_empty())?;
    let (line, d) = (&lines[para], all[0]);
    // 값은 날짜로 시작한다(글머리표는 된다).
    if !line[..d.start].iter().all(|&c| gap(c) || tilde(c) || "○●◯□■◦•·※▶▷*".contains(c)) || unused(line, &d) {
        return Some(None);
    }
    let span = span_end(line, &all, 0);
    let end = span.unwrap_or(d.end);
    let single = match kind {
        Label::Due => range_after(line, d.end).is_none(),
        Label::Period => until(line, d.end) && !range_end(line, d.start),
    };
    let short = until(line, end) || line[end..].iter().filter(|c| !c.is_whitespace()).count() <= AFTER_VALUE_MAX;
    let ok = (span.is_some() || single) && short && !dated_only(line, end);
    Some(ok.then(|| due(para, line, d.start, end, name.to_string(), span.is_some())))
}

/// 문서 차례의 문단들에서 기한을 찾는다. 결과도 문서 차례다.
pub fn find(paras: &[Para<'_>]) -> Vec<Due> {
    let lines: Vec<Vec<char>> = paras.iter().map(|p| p.text.chars().collect()).collect();
    let boxes = boxes(paras);
    let mut tables: HashMap<u32, Vec<&Slot>> = HashMap::new();
    for b in &boxes {
        tables.entry(b.at.table).or_default().push(b);
    }

    let mut out = Vec::new();
    for b in &boxes {
        let name = b.text(&lines);
        let Some(kind) = heading(&name) else { continue };
        let name = excerpt(&name.chars().collect::<Vec<_>>(), 0);
        let found = [true, false]
            .into_iter()
            .filter_map(|right| beside(&tables, b.at, right))
            .find_map(|v| value(v, kind, &name, &lines));
        out.extend(found.flatten());
    }
    let taken: HashSet<(usize, u32)> = out.iter().map(|d| (d.para, d.range.start)).collect();

    let mut own = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        in_paragraph(i, line, &dates(line), opened(paras, i), &mut own);
    }
    own.retain(|d| !taken.contains(&(d.para, d.range.start)));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Vec<(String, bool)> {
        find(&[Para { text, cell: None }]).into_iter().map(|d| (d.text, d.span)).collect()
    }

    #[test]
    fn deadlines_are_found_as_written() {
        let cases: &[(&str, &str)] = &[
            ("2026. 12. 5.(토) 18:00까지 제출해 주시기 바랍니다.", "2026. 12. 5.(토) 18:00"),
            ("12월 5일(토)까지 보내 주세요.", "12월 5일(토)"),
            ("'26. 12. 5.까지 회신", "'26. 12. 5."),
            ("’26. 12. 5.(금)까지 회신", "’26. 12. 5.(금)"),
            ("제출기한: 2026. 12. 5.", "2026. 12. 5."),
            ("  - 2026.12.5.까지 입력", "2026.12.5."),
            ("2026년 12월 5일까지 신청", "2026년 12월 5일"),
            ("12. 5.(금) 오후 6시까지", "12. 5.(금) 오후 6시"),
            ("12. 5.(금), 18시 30분 까지", "12. 5.(금), 18시 30분"),
            ("12. 5.(금, 18:00)까지", "12. 5.(금, 18:00)"),
            ("1. 12. 5.까지 명단을 냅니다.", "12. 5."),
            ("공고일부터 12. 5.까지 접수합니다.", "12. 5."),
            ("~ 12. 5.까지", "12. 5."),
            ("각 학교는 12. 5.한 것이 아니라 12. 9.까지 냅니다.", "12. 9."),
            ("마감일 2026. 12. 5.(토)", "2026. 12. 5.(토)"),
            ("접수 마감 : 12. 5. 17:00", "12. 5. 17:00"),
            ("납부기일: 2026. 12. 5.", "2026. 12. 5."),
            ("제출일 12월 5일", "12월 5일"),
            ("기한(필수): 12. 5.", "12. 5."),
            ("26년 12월 5일까지", "26년 12월 5일"),
            ("(2026. 12. 5.까지)", "2026. 12. 5."),
        ];
        for (line, want) in cases {
            assert_eq!(run(line), [(want.to_string(), false)], "{line}");
        }
    }

    #[test]
    fn periods_with_their_label_show_both_ends() {
        let cases: &[(&str, &str)] = &[
            ("신청 기간: 2026. 12. 1.(화) ~ 12. 5.(토) 18:00", "2026. 12. 1.(화) ~ 12. 5.(토) 18:00"),
            ("접수기간은 12. 1.부터 12. 5.까지입니다.", "12. 1.부터 12. 5."),
            ("나. 제출 기간 12월 1일~5일", "12월 1일~5일"),
            ("신청·접수 기간(1차): '26. 12. 1. ~ '26. 12. 5.", "'26. 12. 1. ~ '26. 12. 5."),
            ("제출기한: 12. 1. ~ 12. 5.", "12. 1. ~ 12. 5."),
        ];
        for (line, want) in cases {
            assert_eq!(run(line), [(want.to_string(), true)], "{line}");
        }
    }

    #[test]
    fn what_is_not_a_deadline_is_left_alone() {
        let cases = [
            "접수일로부터 30일 이내에 제출",
            "12. 5.부터 30일 이내",
            "제출기한: 12. 5.부터",
            "근무 기간: 2026. 3. 1.부터 2027. 2. 28.까지",
            "2026. 3. 1. ~ 2027. 2. 28.까지",
            "3월부터 12. 5.까지 운영",
            "12월 1일부터 5일까지 휴업",
            "12. 1. 09:00부터 12. 5.(금) 18:00까지",
            "12. 1.(월)~12. 5.(금)까지",
            "「2026. 12. 5.까지 내기」 안내 책자",
            "‘12. 5.까지’라는 말",
            "\"12. 5.까지\"라는 말",
            "계획(12. 5.까지).hwp",
            "교육부 고시(2026. 12. 5. 시행)",
            "관련: 초등교육과-1234(2026. 12. 5.)",
            "시행일: 2026. 12. 5.",
            "2026. 12. 5.",
            "2025. 12. 31.까지의 실적을 적습니다.",
            "2026. 12. 31.까지 유효합니다.",
            "2026. 12. 31.까지 효력을 가진다.",
            "유효기한: 2027. 12. 5.",
            "사용 기한 2027. 12. 5.",
            "매년 3월 31일까지 보고한다.",
            "제출일로부터 12. 5.",
            "12. 5.일간 쉽니다.",
            "버전 12. 5.까지",
            "13. 5.까지",
            "2. 30.까지",
            "12.5까지",
            "3.1까지 올림",
            "마감 후 12. 5. 발표",
            "제출기한: 2026. 12. 5. 개정",
        ];
        for line in cases {
            assert_eq!(run(line), [], "{line}");
        }
    }

    /// 표본에서 틀리게 나온 꼴(지어낸 글로 옮긴 것).
    #[test]
    fn period_ends_rules_and_history_are_not_deadlines() {
        let cases = [
            "1908년부터 2005년 12월 31일까지 위원회를 두었다.",
            "9월 1일부터 다음 해 1월 31일까지는 쉰다.",
            "당해 연도 12월 31일까지로 한다.",
            "발급 연도의 12월 20일까지 씁니다.",
            "다음해 6월 30일까지 냅니다.",
            "2027년 12월 31일까지 면제한다.",
            "2027년 12월 31일까지 경감한다.",
            "2027년 12월 31일까지 감면한다.",
            "12월 25일까지 수납분",
            "2월 15일까지로 한정한다",
            "1999. 8. 31.까지 네모꼴로 하였으나 바꾸었다.",
            "2005년 5월 31일까지 총 8차례 고쳤다.",
            "2월 23일까지 절반이 학교에 있었고 나머지는 흩어졌다.",
            "’95년 7월 31일까지 1주 48시간",
            "- 2007. 12. 31 까지 신고한 경우 : 등본 1부",
            "1995년 8월 20일까지 반년 이상 대피소가 이어짐",
            "매월 거둔 것은 다음 달 10일까지(12월분은 12월 26일까지) 냅니다.",
        ];
        for line in cases {
            assert_eq!(run(line), [], "{line}");
        }
        // 다음 문장의 지난 일은 상관없다.
        assert_eq!(run("12. 5.까지 냅니다. 지난해에는 늦었습니다.").len(), 1);
    }

    #[test]
    fn a_range_begun_in_the_line_above_is_not_a_deadline() {
        let run = |lines: &[&str]| {
            let paras: Vec<_> = lines.iter().map(|&text| Para { text, cell: None }).collect();
            find(&paras).len()
        };
        assert_eq!(run(&["4월 1일부터", "6월 30일까지"]), 0);
        assert_eq!(run(&["접수 12. 1.(월) ~ ", "", "12. 5.(금)까지"]), 0);
        assert_eq!(run(&["아래와 같이 냅니다.", "6월 30일까지"]), 1);
        // 다른 칸의 "부터"는 잇지 않는다.
        let at = |col| Some(Cell { table: 1, row: 0, col, rows: 1, cols: 1 });
        let paras = [Para { text: "4월 1일부터", cell: at(0) }, Para { text: "6월 30일까지", cell: at(1) }];
        assert_eq!(find(&paras).len(), 1);
    }

    #[test]
    fn offsets_and_second_line() {
        let text = "가. 결과 보고서는 12. 5.(금)까지\t보내 주세요.";
        let got = find(&[Para { text, cell: None }]);
        assert_eq!(got[0].range, 11..20);
        assert_eq!(got[0].label, "가. 결과 보고서는 12. 5.(금)까지 보내 주세요.");
        let long = format!("{}12. 5.까지 {}", "가".repeat(200), "나".repeat(200));
        let got = find(&[Para { text: &long, cell: None }]);
        let n = got[0].label.chars().count();
        assert!((60..=80).contains(&n) && got[0].label.contains("12. 5.까지"), "{n}");
        assert!(got[0].label.starts_with('…') && got[0].label.ends_with('…'));
    }

    #[test]
    fn several_in_one_paragraph_come_in_order() {
        assert_eq!(run("1차는 12. 5.까지, 2차는 12. 9.까지"), [("12. 5.".to_string(), false), ("12. 9.".to_string(), false)]);
    }

    /// (행, 열, 행 수, 열 수, 글)
    fn table(cells: &[(u32, u32, u32, u32, &str)]) -> Vec<(String, String, bool)> {
        let paras: Vec<_> = cells
            .iter()
            .map(|&(row, col, rows, cols, text)| Para { text, cell: Some(Cell { table: 1, row, col, rows, cols }) })
            .collect();
        find(&paras).into_iter().map(|d| (d.text, d.label, d.span)).collect()
    }

    fn one(text: &str, label: &str) -> Vec<(String, String, bool)> {
        vec![(text.to_string(), label.to_string(), false)]
    }

    #[test]
    fn a_label_cell_points_right_then_below() {
        assert_eq!(table(&[(0, 0, 1, 1, "제출 기한"), (0, 1, 1, 1, "2026. 12. 5.(토)")]), one("2026. 12. 5.(토)", "제출 기한"));
        assert_eq!(table(&[(0, 0, 1, 1, "구분"), (0, 1, 1, 1, "마감일"), (1, 0, 1, 1, "1차"), (1, 1, 1, 1, "12. 5.")]), one("12. 5.", "마감일"));
        // 오른쪽에 날짜가 없으면 아래 칸.
        assert_eq!(table(&[(0, 0, 1, 1, "제출기한"), (0, 1, 1, 1, "담당자"), (1, 0, 1, 1, "12월 5일"), (1, 1, 1, 1, "홍길동")]), one("12월 5일", "제출기한"));
        // 합친 칸: 두 줄짜리 이름표의 오른쪽, 두 칸짜리 값의 아래.
        assert_eq!(table(&[(0, 0, 2, 2, "접수 마감"), (0, 2, 1, 1, "○ 12. 5. 18:00")]), one("12. 5. 18:00", "접수 마감"));
        assert_eq!(table(&[(0, 1, 1, 1, "제출일"), (1, 0, 1, 3, "'26. 12. 5.")]), one("'26. 12. 5.", "제출일"));
        assert_eq!(table(&[(0, 0, 1, 1, "신청 기간"), (0, 1, 1, 1, "12. 1. ~ 12. 5.")]), [("12. 1. ~ 12. 5.".to_string(), "신청 기간".to_string(), true)]);
    }

    #[test]
    fn a_label_cell_without_a_date_gives_nothing() {
        assert_eq!(table(&[(0, 0, 1, 1, "제출 기한"), (0, 1, 1, 1, "추후 안내")]), []);
        assert_eq!(table(&[(0, 0, 1, 1, "제출 기한"), (0, 1, 1, 1, ""), (1, 0, 1, 1, "행사일"), (1, 1, 1, 1, "12. 5.")]), []);
        assert_eq!(table(&[(0, 0, 1, 1, "유효 기한"), (0, 1, 1, 1, "2027. 12. 5.")]), []);
        assert_eq!(table(&[(0, 0, 1, 1, "기한을 지키지 않으면 지원 대상에서 빠지는 학교"), (0, 1, 1, 1, "2027. 12. 5.")]), []);
        assert_eq!(table(&[(0, 0, 1, 1, "제출 기한"), (0, 1, 1, 1, "지난 2026. 3. 5. 회의에서 정함")]), []);
        assert_eq!(table(&[(0, 0, 1, 1, "신청 기간"), (0, 1, 1, 1, "12. 1.부터")]), []);
    }

    #[test]
    fn a_date_alone_in_a_cell_takes_the_neighbour_as_its_second_line() {
        assert_eq!(table(&[(0, 0, 1, 1, "보고서 내는 날"), (0, 1, 1, 1, "12. 5.까지")]), one("12. 5.", "보고서 내는 날"));
    }
}
