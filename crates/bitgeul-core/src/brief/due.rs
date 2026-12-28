//! 규칙으로 찾는 기한. 틀린 기한을 보이지 않는 것이 많이 찾는 것보다 앞선다: 애매하면 뺀다. 연도를 채우지 않고 날짜를 셈하지 않는다.
//!
//! 기한으로 치는 것: ① 날짜(요일 괄호·시각이 뒤따라도 된다) 바로 뒤의 "까지"(기간의 끝은 아니다), ② "기한·마감·기일·제출일" 뒤의 날짜,
//! ③ 그 낱말이 든 이름표 칸의 오른쪽(없으면 아래) 칸의 첫 날짜, ④ "신청·접수·제출 기간"에 딸린 두 날짜(기간).
//! 치지 않는 것: 따옴표·낫표 안, 파일 이름 안, 해가 정해지지 않은 날("매년", "다음 해", "매월"로 시작한 문장), 윗줄에서 "부터"로 이어진 끝,
//! "까지의", 적용·감면 따위가 끝나는 날, "신고한 경우" 같은 조건, 지난 일을 적은 문장.

use std::collections::HashSet;
use std::ops::Range;

use super::date::*;
use super::table::{boxes, by_table, label_cells, name_of};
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Label {
    Due,
    Period,
}

/// 아예 보지 않을 날짜: 따옴표·낫표 안, 파일 이름 안, 해가 정해지지 않은 것("매년", "다음 해").
pub(super) fn unused(line: &[char], d: &Date) -> bool {
    let before = back_gaps(line, d.start);
    quoted(line, d.start)
        || in_file_name(line, d.end)
        || RELATIVE.iter().any(|w| ends(line, before, w))
        // 달마다 하는 일을 적은 문장의 날짜.
        || (0..d.start).any(|k| starts(line, k, "매월"))
}

/// 바로 뒤의 "까지"가 기한을 말하는가("까지의 실적", "까지 면제한다", 지난 일을 적은 문장은 아니다).
pub(super) fn until(line: &[char], end: usize) -> bool {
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
pub(super) fn dated_only(line: &[char], end: usize) -> bool {
    starts_any(line, skip_spaces(line, end), &["개정", "시행", "제정", "공포", "발행", "작성", "현재"])
}

/// 날짜 뒤에서 범위를 잇는 말(`~`, "부터")을 넘은 자리.
pub(super) fn range_after(line: &[char], end: usize) -> Option<usize> {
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
pub(super) fn range_end(line: &[char], start: usize) -> bool {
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
pub(super) fn span_end(line: &[char], all: &[Date], k: usize) -> Option<usize> {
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
pub(super) fn label_before(line: &[char], start: usize) -> Option<Label> {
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

/// 문서 차례의 문단들에서 기한을 찾는다. 결과도 문서 차례다.
pub fn find(paras: &[Para<'_>]) -> Vec<Due> {
    let lines: Vec<Vec<char>> = paras.iter().map(|p| p.text.chars().collect()).collect();
    let boxes = boxes(paras);
    let tables = by_table(&boxes);
    let mut out = label_cells(&boxes, &tables, &lines);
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
