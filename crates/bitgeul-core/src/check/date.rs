//! 날짜와 요일.
//!
//! 근거: 영 제7조 — "날짜의 표기는 숫자로 하되, 연·월·일의 글자는 생략하고 그 자리에 온점을 찍어 표시"한다.
//! 월·일 앞에 `0`을 쓰지 않는 것과 연·월·일 사이를 한 칸(1타)씩 띄우는 것은 행정업무운영 편람의 보기를 따른다
//! (예: `2026. 12. 1.`). 요일은 표기 규정이 아니라 달력과 견준 사실 확인이라 늘 `sure`를 끈다(날짜가 틀렸을 수도 있다).
//!
//! 보지 않는 것: 두 자리 연도(`'26. 12. 1.`), 연도 없는 날짜, `2026-12-01`, 연·월만 적은 것.
//! 근거를 찾지 못했거나 날짜라고 잘라 말할 수 없다.

use super::scan::{back_spaces, ends, in_file_name, number, quoted, range_mark, skip_spaces, starts, starts_any};
use super::{Finding, Rule};

const WEEK: [char; 7] = ['월', '화', '수', '목', '금', '토', '일'];

/// 날짜 바로 뒤에 붙어도 날짜로 보는 말. 여기 없는 한글이 붙으면(`1일간`, `1.호`) 날짜로 보지 않는다.
const AFTER: [&str; 33] = [
    "까지", "부터", "에", "자", "은", "는", "이", "을", "의", "로", "과", "와", "및", "현재", "기준", "시행", "개정", "제정",
    "공포", "발행", "작성", "예정", "완료", "접수", "신청", "개최", "실시", "부로", "일부", "전부", "경", "인", "임",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Day {
    y: u32,
    m: u32,
    d: u32,
}

/// 글에서 읽은 날짜 하나. `end`는 끝 온점(있으면)까지 넘은 자리.
struct Seen {
    day: Day,
    end: usize,
    /// `년·월·일` 글자로 적었는가.
    words: bool,
}

fn month_days(y: u32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400)) => 29,
        2 => 28,
        _ => 0,
    }
}

fn valid(y: u32, m: u32, d: u32) -> bool {
    d >= 1 && d <= month_days(y, m)
}

/// 0 = 월요일(사카모토의 요일 셈).
fn weekday(day: Day) -> usize {
    const T: [u32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if day.m < 3 { day.y - 1 } else { day.y };
    // 0 = 일요일.
    let w = (y + y / 4 - y / 100 + y / 400 + T[day.m as usize - 1] + day.d) % 7;
    (w as usize + 6) % 7
}

/// 날짜 뒤에 올 수 있는 글인가.
pub(crate) fn boundary(line: &[char], i: usize) -> bool {
    match line.get(i) {
        None => true,
        Some(c) if c.is_whitespace() => true,
        Some('-' | '–' | '—') => range_mark(line, i).is_some_and(|j| line.get(j).is_some_and(char::is_ascii_digit)),
        Some(c) if "()[]{}<>（）【】〔〕,~∼～〜:;·ㆍ/」』”’\"'…".contains(*c) => true,
        Some(_) => starts_any(line, i, &AFTER),
    }
}

/// 연도 앞에 올 수 있는 글인가. 버전·문서 번호·주소·소수의 가운데면 아니다.
fn head_ok(line: &[char], i: usize, prev_end: Option<usize>) -> bool {
    if i == 0 {
        return true;
    }
    let c = line[i - 1];
    if matches!(c, '-' | '–' | '—') {
        // `2026.12.1.-2026.12.5.`처럼 앞의 날짜를 잇는 붙임표만 받는다(문서 번호 `교육과-2026…`은 아니다).
        return prev_end.is_some_and(|e| skip_spaces(line, e) == i - 1);
    }
    if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '\\' | '#' | '제' | '@' | '=' | '&' | '+') {
        return false;
    }
    if c == ',' && i >= 2 && line[i - 2].is_ascii_digit() {
        return false;
    }
    let mut j = back_spaces(line, i);
    if j > 0 && matches!(line[j - 1], ':' | '：' | '.') {
        j = back_spaces(line, j - 1);
    }
    !["버전", "판본", "version", "Version", "ver", "Ver", "VER", "펌웨어", "빌드", " v", " V"]
        .iter()
        .any(|w| ends(line, j, w))
}

/// `i`에서 `월. 일.`을 읽는다. (월, 일, 끝 온점까지 넘은 자리)
fn dotted_md(line: &[char], i: usize) -> Option<(u32, u32, usize)> {
    let (m, e) = number(line, i, 2)?;
    if line.get(e) != Some(&'.') {
        return None;
    }
    let (d, e) = number(line, skip_spaces(line, e + 1), 2)?;
    if line.get(e) != Some(&'.') {
        // `2026. 12. 1일부터`처럼 끝만 글자로 적은 것은 그 글자까지 날짜다(`일부 개정`의 `일`은 아니다).
        let day = line.get(e) == Some(&'일') && !starts_any(line, e, &["일부개정", "일부 개정"]);
        return Some((m, d, e + usize::from(day)));
    }
    // `2026.12.1.3`(버전·주소), `2026.12.1.hwp`(파일 이름)
    let next = line.get(e + 1);
    (!next.is_some_and(char::is_ascii_alphanumeric)).then_some((m, d, e + 1))
}

/// `i`에서 `월 일`을 글자로 읽는다. (월, 일, `일` 뒤 자리)
fn worded_md(line: &[char], i: usize) -> Option<(u32, u32, usize)> {
    let (m, e) = number(line, i, 2)?;
    if line.get(e) != Some(&'월') {
        return None;
    }
    let (d, e) = number(line, skip_spaces(line, e + 1), 2)?;
    (line.get(e) == Some(&'일')).then_some((m, d, e + 1))
}

/// `i`에서 연도부터 다 적은 날짜를 읽는다.
fn full(line: &[char], i: usize) -> Option<Seen> {
    let (y, e) = number(line, i, 4)?;
    if e - i != 4 || !(1900..2100).contains(&y) {
        return None;
    }
    let words = match line.get(e) {
        Some('.') => false,
        Some('년') => true,
        _ => return None,
    };
    let at = skip_spaces(line, e + 1);
    let (m, d, end) = if words { worded_md(line, at)? } else { dotted_md(line, at)? };
    (valid(y, m, d) && boundary(line, end)).then_some(Seen { day: Day { y, m, d }, end, words })
}

/// `i`에서 연도부터 다 적은 날짜의 (끝, 월, 일, 글자로 적었는가). 기한 찾기(`brief`)가 함께 쓴다.
pub(crate) fn full_date(line: &[char], i: usize) -> Option<(usize, u32, u32, bool)> {
    full(line, i).map(|s| (s.end, s.day.m, s.day.d, s.words))
}

/// 날짜 뒤에 이어지는 범위의 끝(`~ 12. 5.`, `~ 12월 5일`, `~ 5일`). 연도(와 월)는 앞 날짜에서 물려받는다.
struct Tail {
    start: usize,
    seen: Seen,
}

fn tail(line: &[char], head: &Seen, after: usize) -> Option<Tail> {
    let from = skip_spaces(line, after);
    let (start, spoken) = match range_mark(line, after) {
        Some(j) => (j, false),
        None if starts_any(line, from, &["부터", "에서"]) => (skip_spaces(line, from + 2), true),
        None => return None,
    };
    let make = |m: u32, d: u32, end: usize, words: bool| {
        // 달이 앞서면 해를 넘긴 것으로 본다(12월 ~ 1월).
        let y = if m < head.day.m { head.day.y + 1 } else { head.day.y };
        (valid(y, m, d) && boundary(line, end)).then_some(Tail { start, seen: Seen { day: Day { y, m, d }, end, words } })
    };
    if let Some((m, d, end)) = worded_md(line, start) {
        return make(m, d, end, true);
    }
    if let Some((m, d, end)) = dotted_md(line, start) {
        return make(m, d, end, false);
    }
    // `~ 5일`: 달까지 물려받는다. `부터 5일 이내`·`~ 5일간`처럼 길이를 말하는 것은 아니다.
    let (d, e) = number(line, start, 2)?;
    if spoken || !head.words || line.get(e) != Some(&'일') || d <= head.day.d {
        return None;
    }
    let next = skip_spaces(line, e + 1);
    if starts_any(line, next, &["이내", "동안", "간", "이상", "이하", "정도", "전", "후", "째"]) {
        return None;
    }
    make(head.day.m, d, e + 1, true)
}

/// 날짜 뒤 괄호 속 요일 `(화)`·`(화요일)`. (요일, 요일 글자의 자리, 닫는 괄호 뒤 자리)
fn paren_weekday(line: &[char], end: usize) -> Option<(usize, usize, usize)> {
    let i = skip_spaces(line, end);
    if line.get(i) != Some(&'(') {
        return None;
    }
    let at = skip_spaces(line, i + 1);
    let w = WEEK.iter().position(|c| line.get(at) == Some(c))?;
    let mut e = at + 1;
    if starts(line, e, "요일") {
        e += 2;
    }
    let e = skip_spaces(line, e);
    (line.get(e) == Some(&')')).then_some((w, at, e + 1))
}

fn date_message(old: &str, words: bool) -> &'static str {
    if words {
        "날짜는 연·월·일 글자를 빼고 그 자리에 온점을 찍습니다."
    } else if old.split('.').any(|p| p.trim().starts_with('0')) {
        "월과 일 앞에는 0을 붙이지 않습니다."
    } else if old.ends_with('일') {
        "날짜는 일 글자를 빼고 온점을 찍습니다."
    } else if !old.ends_with('.') {
        "날짜는 일 뒤에도 온점을 찍습니다."
    } else {
        "날짜는 연·월·일 사이를 한 칸씩 띄웁니다."
    }
}

fn push_date(para: usize, line: &[char], start: usize, seen: &Seen, fix: String, sure: bool, out: &mut Vec<Finding>) {
    let old: String = line[start..seen.end].iter().collect();
    if old != fix {
        out.push(Finding::new(Rule::Date, para, start..seen.end, date_message(&old, seen.words), Some(fix), sure));
    }
}

/// 날짜 뒤의 요일을 달력과 견준다. 요일(있으면)까지 넘은 자리를 준다.
fn check_weekday(para: usize, line: &[char], seen: &Seen, out: &mut Vec<Finding>) -> usize {
    let Some((w, at, after)) = paren_weekday(line, seen.end) else { return seen.end };
    let real = weekday(seen.day);
    if real != w {
        let Day { y, m, d } = seen.day;
        let message = format!("달력에서 {y}. {m}. {d}.의 요일은 {}요일입니다.", WEEK[real]);
        out.push(Finding::new(Rule::Weekday, para, at..at + 1, message, Some(WEEK[real].to_string()), false));
    }
    after
}

pub(super) fn check(para: usize, line: &[char], out: &mut Vec<Finding>) {
    let mut prev_end = None;
    let mut i = 0;
    while i < line.len() {
        if !line[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let head = full(line, i)
            .filter(|s| head_ok(line, i, prev_end) && !quoted(line, i) && !in_file_name(line, s.end));
        let Some(head) = head else {
            // 숫자 가운데에서 다시 시작하지 않는다.
            while line.get(i).is_some_and(char::is_ascii_digit) {
                i += 1;
            }
            continue;
        };
        let mark = out.len();
        let after = check_weekday(para, line, &head, out);
        let tail = tail(line, &head, after);
        if head.words && tail.is_none() && more_days(line, after) {
            // `2026년 12월 1일, 3일`처럼 날이 더 이어진다. 앞만 고치면 뜻이 흐려진다.
            out.truncate(mark);
            i = head.end;
            continue;
        }
        let Day { y, m, d } = head.day;
        // `2026.12.1~5`는 뒤의 `5`가 날인지 잘라 말할 수 없다.
        let loose = tail.is_none() && range_mark(line, after).is_some_and(|j| number(line, j, 2).is_some());
        push_date(para, line, i, &head, format!("{y}. {m}. {d}."), !loose, out);
        i = head.end;
        if let Some(t) = tail {
            let Day { y: ty, m, d } = t.seen.day;
            push_date(para, line, t.start, &t.seen, format!("{m}. {d}."), ty == y, out);
            check_weekday(para, line, &t.seen, out);
            i = t.seen.end;
        }
        prev_end = Some(i);
    }
}

/// 날짜 뒤에 `, 3일`·`과 5일`·`~ 3일간`·`부터 27년 1월`처럼 날이나 달, 두 자리 연도가 더 이어지는가.
fn more_days(line: &[char], after: usize) -> bool {
    let i = skip_spaces(line, after);
    if starts_any(line, i, &["부터", "에서"]) {
        return number(line, skip_spaces(line, i + 2), 2).is_some_and(|(_, e)| line.get(e) == Some(&'년'));
    }
    if !matches!(line.get(i), Some(',' | '·' | 'ㆍ' | '/' | '~' | '∼' | '～' | '〜' | '-' | '–' | '와' | '과' | '및')) {
        return false;
    }
    number(line, skip_spaces(line, i + 1), 2).is_some_and(|(_, e)| matches!(line.get(e), Some('일' | '월' | '년')))
}
