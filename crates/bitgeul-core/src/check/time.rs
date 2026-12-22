//! 시각.
//!
//! 근거: 영 제7조 — "시·분은 24시각제에 따라 숫자로 표기하되, 시·분의 글자는 생략하고 그 사이에 쌍점을 찍어 구분"한다.
//! 시·분이 한 자리면 앞에 `0`을 붙이는 것(`오전 7시 9분` → `07:09`)은 행정업무운영 편람의 보기를 따른다.
//!
//! `오전`·`오후`가 붙은 것만 본다. `15시 20분`처럼 이미 24시각제인 것은 손대지 않는다(계획에 없다).
//! 보지 않는 것: `오전 12시`(0시인지 12시인지 알 수 없다), `9시 반`, `오후 3시, 5시`처럼 뒤의 시각이 오전·오후를
//! 물려받는데 어느 쪽인지 분명하지 않은 것.

use super::scan::{back_spaces, ends, in_file_name, number, quoted, range_mark, skip_spaces, starts_any};
use super::{Finding, Rule};

/// 시각 바로 뒤에 붙어도 시각으로 보는 말. 여기 없는 한글이 붙으면(`3시간`) 시각으로 보지 않는다.
const AFTER: [&str; 21] = [
    "까지", "부터", "에", "경", "쯤", "이", "은", "는", "의", "로", "와", "과", "및", "정각", "현재", "기준", "시작", "종료",
    "출발", "도착", "예정",
];

/// 글자로 적은 시각 하나(`3시`, `3시 20분`, `3:20`). `end`는 그 뒤 자리.
struct Clock {
    h: u32,
    m: u32,
    end: usize,
}

fn boundary(line: &[char], i: usize) -> bool {
    // `3시 20분 15초`는 초까지 적은 것이다.
    if number(line, skip_spaces(line, i), 2).is_some_and(|(_, e)| line.get(skip_spaces(line, e)) == Some(&'초')) {
        return false;
    }
    match line.get(i) {
        None => true,
        Some(c) if c.is_whitespace() => true,
        Some(c) if "()[]{}<>（）【】〔〕.,~∼～〜-–—;·ㆍ/」』”’\"'…".contains(*c) => true,
        Some(_) => starts_any(line, i, &AFTER),
    }
}

/// `i`에서 시각을 읽는다. `3시`, `3시 20분`, `3:20`.
fn clock(line: &[char], i: usize) -> Option<Clock> {
    let (h, e) = number(line, i, 2)?;
    if line.get(e) == Some(&':') {
        let (m, end) = number(line, e + 1, 2)?;
        // `3:20:15`는 초까지 적은 것이라 시·분으로 바꾸면 초를 잃는다.
        return (end - e == 3 && m < 60 && boundary(line, end)).then_some(Clock { h, m, end });
    }
    let e = skip_spaces(line, e);
    if line.get(e) != Some(&'시') {
        return None;
    }
    let after = e + 1;
    let next = skip_spaces(line, after);
    if let Some((m, k)) = number(line, next, 2) {
        let k = skip_spaces(line, k);
        if line.get(k) == Some(&'분') {
            return (m < 60 && boundary(line, k + 1)).then_some(Clock { h, m, end: k + 1 });
        }
    }
    // `9시 반`은 읽지 않는다.
    if line.get(next) == Some(&'반') {
        return None;
    }
    boundary(line, after).then_some(Clock { h, m: 0, end: after })
}

/// 오전·오후가 붙은 시각을 24시각제의 시로.
fn hour24(pm: bool, h: u32) -> Option<u32> {
    match (pm, h) {
        (false, 0..=11) => Some(h),
        (true, 12) => Some(12),
        (true, 1..=11) => Some(h + 12),
        (true, 13..=23) => Some(h),
        _ => None,
    }
}

pub(super) fn check(para: usize, line: &[char], out: &mut Vec<Finding>) {
    let mut i = 0;
    while i + 1 < line.len() {
        if line[i] != '오' || !matches!(line[i + 1], '전' | '후') {
            i += 1;
            continue;
        }
        let start = i;
        let pm = line[i + 1] == '후';
        i += 2;
        let Some(c) = clock(line, skip_spaces(line, i)) else { continue };
        i = c.end;
        let Some(h) = hour24(pm, c.h) else { continue };
        if shares_noon(line, start) || quoted(line, start) || in_file_name(line, c.end) {
            continue;
        }
        const MESSAGE: &str = "시각은 24시각제로 쓰고 시와 분 사이에 쌍점을 찍습니다.";
        let head = format!("{h:02}:{:02}", c.m);
        let Some(at) = bare_next(line, c.end) else {
            // `오후 12시`를 자정으로 쓰는 사람도 있어 하나씩 보고 고치게 한다.
            out.push(Finding::new(Rule::Time, para, start..c.end, MESSAGE, Some(head), !(pm && c.h == 12)));
            continue;
        };
        // `오후 3시~5시`: 뒤의 시각이 오전·오후를 물려받는다. 앞만 고치면 뜻이 달라지므로 함께 고친다.
        let Some(t) = clock(line, at.start) else { continue };
        let th = match (pm, t.h) {
            (false, 12) => Some(12),
            (_, th) if th < 12 => hour24(pm, th),
            _ => None,
        };
        // 뒤가 앞보다 이르면(`오전 10시~2시`) 어느 쪽인지 알 수 없다.
        let Some(th) = th.filter(|th| at.range && (*th, t.m) > (h, c.m)) else {
            i = t.end;
            continue;
        };
        let middle: String = line[c.end..at.start].iter().collect();
        let fix = format!("{head}{middle}{th:02}:{:02}", t.m);
        out.push(Finding::new(Rule::Time, para, start..t.end, MESSAGE, Some(fix), false));
        i = t.end;
    }
}

/// `오전·오후 3시`처럼 두 때가 시각 하나를 나눠 쓰는가.
fn shares_noon(line: &[char], start: usize) -> bool {
    let mut j = back_spaces(line, start);
    if j > 0 && matches!(line[j - 1], '·' | 'ㆍ' | '/' | ',' | '와' | '과' | '및') {
        j = back_spaces(line, j - 1);
    }
    ends(line, j, "오전") || ends(line, j, "오후")
}

/// 바로 뒤에 이어지는, 오전·오후 없는 시각의 자리.
struct Next {
    start: usize,
    /// 범위(`~`·`부터`·`에서`)로 이어지는가. 아니면 나란히 적은 것(`, 5시`)이다.
    range: bool,
}

fn bare_next(line: &[char], end: usize) -> Option<Next> {
    let from = skip_spaces(line, end);
    let (start, range) = if let Some(j) = range_mark(line, end) {
        (j, true)
    } else if starts_any(line, from, &["부터", "에서"]) {
        (skip_spaces(line, from + 2), true)
    } else if matches!(line.get(from), Some(',' | '·' | 'ㆍ' | '/' | '와' | '과' | '및')) {
        (skip_spaces(line, from + 1), false)
    } else {
        return None;
    };
    clock(line, start).map(|_| Next { start, range })
}
