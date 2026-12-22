//! 붙임 표시와 "끝." 표시.
//!
//! 근거:
//! - 붙임: 시행규칙 제2조제4항 — 첨부물이 있으면 본문이 끝난 줄 다음에 `붙임` 표시를 하고 첨부물의 이름과 수량을 쓰되,
//!   첨부물이 둘 이상이면 제1항에 따라 항목을 나눠 적는다. `붙임` 다음에 한 글자(2타)를 띄우고 쌍점을 찍지 않으며
//!   수량을 `1부.`로 적는 것은 행정업무운영 편람의 보기(`붙임  1. 계획서 1부.`)를 따른다.
//! - 끝: 시행규칙 제2조제5항 — 본문(붙임이 있으면 붙임)의 마지막 글자에서 한 글자(2타)를 띄우고 "끝"을 적는다.
//!   본문이 표로 끝나면 표 아래 왼쪽 한계선에서 한 글자를 띄우고 적는다. 표 아래에는 새 줄이 있어야 해서 알리기만 한다.
//!
//! 공문 틀을 갖춘 문서(`is_official`)에서만 본다. `첨부 파일을 참고하세요`처럼 문장 속의 말과, 붙임 자료의 머리글
//! (`붙임 1`, `붙임 1. 사업 개요`)은 붙임 표시가 아니다.

use super::items::has_mark;
use super::scan::{number, skip_spaces, starts};
use super::{Finding, Para, Rule};

fn skip_blank(line: &[char], mut i: usize) -> usize {
    while line.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    i
}

/// 뒤쪽 빈칸을 뺀 길이.
fn trimmed(line: &[char], mut end: usize) -> usize {
    while end > 0 && line[end - 1].is_whitespace() {
        end -= 1;
    }
    end
}

/// 문단 머리의 `붙임`(`붙 임`·`첨부`) 표시.
pub(super) struct Attach {
    /// `붙임`이 시작하는 자리.
    start: usize,
    /// 첨부물 이름이 시작하는 자리.
    pub(super) body: usize,
    colon: bool,
}

/// `i`에서 두 글자 말을 읽는다. 사이가 벌어진 것(`붙 임`)도 받는다. 말 뒤 자리.
fn word(line: &[char], i: usize, a: char, b: char) -> Option<usize> {
    if line.get(i) != Some(&a) {
        return None;
    }
    let j = skip_spaces(line, i + 1);
    (line.get(j) == Some(&b)).then_some(j + 1)
}

/// 본문 문단이 붙임 표시로 시작하는가. 쌍점이 있거나, `1.`이 이어지거나, `1부`로 끝날 때만 받는다.
pub(super) fn attach_at(p: &Para, line: &[char]) -> Option<Attach> {
    if p.place != 0 || p.auto {
        return None;
    }
    let start = skip_blank(line, 0);
    let end = word(line, start, '붙', '임').or_else(|| word(line, start, '첨', '부'))?;
    let mut body = skip_blank(line, end);
    let colon = matches!(line.get(body), Some(':' | '：'));
    if colon {
        body = skip_blank(line, body + 1);
    }
    line.get(body)?;
    let numbered = match number(line, body, 2) {
        // `붙임 3 : 심의 결과서 6부`는 몇 번째 붙임인지를 가리키는 말이다.
        Some((v, e)) if skip_spaces(line, e) > e || line.get(e) != Some(&'.') => {
            if v < 20 && !colon {
                return None;
            }
            false
        }
        Some((v, _)) => v == 1,
        None => false,
    };
    if body == end && !numbered {
        return None;
    }
    (colon || numbered || copies(line).is_some()).then_some(Attach { start, body, colon })
}

/// 줄 끝의 수량(`1부`).
struct Copies {
    /// `부`의 자리.
    at: usize,
    dot: bool,
}

impl Copies {
    /// 수량의 숫자가 시작하는 자리(`1부`를 통째로 보이려고).
    fn from(&self, line: &[char]) -> usize {
        let mut i = trimmed(line, self.at);
        while i > 0 && line[i - 1].is_ascii_digit() {
            i -= 1;
        }
        i
    }
}

/// 글이 `end`에서 끝나는 줄의 마지막 낱말(수량이면 `1부`)이 시작하는 자리. 고칠 곳이 무엇인지 알아보게 함께 보인다.
fn last_word(line: &[char], end: usize) -> usize {
    match copies(line) {
        Some(c) => c.from(line),
        None => line[..end].iter().rposition(|c| c.is_whitespace()).map_or(0, |k| k + 1),
    }
}

/// 줄 끝의 끝 표시.
struct EndMark {
    /// `끝` 앞 글의 끝(그 사이가 빈칸이다). 0이면 `끝.`뿐인 문단.
    from: usize,
    /// `끝`의 자리.
    at: usize,
    dot: bool,
}

fn copies(line: &[char]) -> Option<Copies> {
    let mut end = trimmed(line, line.len());
    if let Some(m) = end_mark(line) {
        end = m.from;
    }
    let dot = end > 0 && line[end - 1] == '.';
    let at = trimmed(line, end - usize::from(dot)).checked_sub(1)?;
    let before = trimmed(line, at);
    (line[at] == '부' && before > 0 && line[before - 1].is_ascii_digit()).then_some(Copies { at, dot })
}

fn end_mark(line: &[char]) -> Option<EndMark> {
    let end = trimmed(line, line.len());
    let dot = end > 0 && line[end - 1] == '.';
    let at = trimmed(line, end - usize::from(dot)).checked_sub(1)?;
    if line[at] != '끝' {
        return None;
    }
    let from = trimmed(line, at);
    let Some(prev) = from.checked_sub(1).map(|k| line[k]) else { return Some(EndMark { from, at, dot }) };
    let closed = matches!(prev, '.' | ')' | '」' | '』');
    let copy = prev == '부' && from >= 2 && line[from - 2].is_ascii_digit();
    let ok = if from == at { closed && dot } else { dot || closed || copy };
    ok.then_some(EndMark { from, at, dot })
}

/// 붙임 표시와 그 아래로 이어지는 첨부물 줄들(문단 순번, 첫 줄 포함).
struct Block {
    head: Attach,
    rows: Vec<usize>,
}

/// 붙임 자료의 머리글을 빼고, 첨부물을 적은 붙임만 모은다.
fn blocks(paras: &[Para], lines: &[Vec<char>]) -> Vec<Block> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < paras.len() {
        let Some(head) = attach_at(&paras[i], &lines[i]) else {
            i += 1;
            continue;
        };
        let mut rows = vec![i];
        let mut listed = copies(&lines[i]).is_some();
        let mut value = 1;
        while let Some(k) = Some(rows[rows.len() - 1] + 1).filter(|k| *k < paras.len() && paras[*k].place == 0) {
            let line = &lines[k];
            let next = number(line, skip_blank(line, 0), 2)
                .is_some_and(|(v, e)| v == value + 1 && line.get(e) == Some(&'.'));
            let copy = copies(line).is_some();
            // 수량을 적은 줄이 이미 있으면 번호만 이어지는 줄은 첨부물이 아니라 다음 글이다.
            if attach_at(&paras[k], line).is_some() || !(copy || next && !listed) {
                break;
            }
            value += 1;
            listed |= copy;
            rows.push(k);
        }
        i = rows[rows.len() - 1] + 1;
        if head.colon || listed {
            out.push(Block { head, rows });
        }
    }
    out
}

/// `수신`·`제목` 줄을 찾는 앞쪽 문단 수(글이 있는 본문 문단). 두문은 문서 머리에 있다.
const HEAD_PARAS: usize = 30;

/// 공문 틀을 갖춘 문서인가: `수신` 줄, 쌍점 없는 `제목` 줄, 첨부물을 적은 `붙임` 가운데 하나라도 있는가.
/// `제목: 여름 방학 이야기`처럼 쌍점을 찍은 제목은 공문이 아닌 글에도 흔해 혼자서는 세지 않는다.
pub(super) fn is_official(paras: &[Para], lines: &[Vec<char>]) -> bool {
    let label = |line: &[char], a, b, colon_ok: bool| {
        let i = skip_blank(line, 0);
        let Some(mut e) = word(line, i, a, b) else { return false };
        if a == '수' && matches!(line.get(e), Some('자' | '처')) {
            e += 1;
        }
        let next = line.get(e);
        next.is_some_and(|c| c.is_whitespace() || colon_ok && matches!(c, ':' | '：'))
            && line.get(skip_blank(line, e)).is_some_and(|c| colon_ok || !matches!(c, ':' | '：'))
    };
    paras
        .iter()
        .zip(lines)
        .filter(|(p, line)| p.place == 0 && skip_blank(line, 0) < line.len())
        .take(HEAD_PARAS)
        .any(|(_, line)| label(line, '수', '신', true) || label(line, '제', '목', false))
        || !blocks(paras, lines).is_empty()
}

pub(super) fn check(paras: &[Para], lines: &[Vec<char>], official: bool, out: &mut Vec<Finding>) {
    if !official {
        return;
    }
    let blocks = blocks(paras, lines);
    // 끝 표시를 새로 적을 문단. 그 줄의 `부` 온점은 끝 표시와 한 번에 고친다.
    let target = end(paras, lines, blocks.last(), out);
    for b in &blocks {
        attach(paras, lines, b, target, out);
    }
}

fn attach(paras: &[Para], lines: &[Vec<char>], b: &Block, target: Option<usize>, out: &mut Vec<Finding>) {
    let first = b.rows[0];
    let line = &lines[first];
    let Attach { start, body, colon } = b.head;
    let listed = b.rows.iter().any(|k| copies(&lines[*k]).is_some());
    let old: String = line[start..body].iter().collect();
    // 여러 줄인데 번호가 없는 줄이 있으면 차례대로 번호를 넣는다. 번호가 있는 줄은 제 차례의 번호여야 한다(어긋난 번호는
    // 항목 규칙이 본다).
    let from = |k: usize| if k == first { body } else { skip_blank(&lines[k], 0) };
    let bare = |k: usize| !has_mark(&lines[k], from(k));
    let listing = b.rows.len() > 1
        && b.rows.iter().enumerate().all(|(n, k)| {
            let value = number(&lines[*k], from(*k), 2).map(|(v, _)| v as usize);
            !paras[*k].auto && copies(&lines[*k]).is_some() && (bare(*k) || value == Some(n + 1))
        });
    const MANY: &str = "첨부물이 둘 이상이면 항목 번호를 붙입니다.";
    if listing {
        for (n, k) in b.rows.iter().enumerate().skip(1).filter(|(_, k)| bare(**k)) {
            // 넣을 자리의 첫 낱말을 함께 보인다. 줄 끝의 수량은 따로 고칠 수 있어 넣지 않는다.
            let line = &lines[*k];
            let at = from(*k);
            let stop = copies(line).map_or(line.len(), |c| c.from(line));
            let len = line[at..stop].iter().take_while(|c| !c.is_whitespace()).count();
            if len > 0 {
                let name: String = line[at..at + len].iter().collect();
                out.push(Finding::new(Rule::Attach, *k, at..at + len, MANY, Some(format!("{}. {name}", n + 1)), false));
            }
        }
    }
    if listing && bare(first) {
        out.push(Finding::new(Rule::Attach, first, start..body, MANY, Some("붙임  1. ".into()), false));
    } else if old != "붙임  " && !(starts(line, start, "붙임") && !colon && old.contains('\t')) {
        let message = if !line[start..body].contains(&'붙') {
            "첨부물은 ‘붙임’으로 표시합니다."
        } else if colon {
            "‘붙임’ 뒤에는 쌍점을 찍지 않고 두 칸을 띄웁니다."
        } else {
            "‘붙임’으로 붙여 쓰고 뒤에 두 칸을 띄웁니다."
        };
        out.push(Finding::new(Rule::Attach, first, start..body, message, Some("붙임  ".into()), listed));
    }
    for k in &b.rows {
        if let Some(c) = copies(&lines[*k]).filter(|c| !c.dot && target != Some(*k)) {
            let message = "첨부물 수량 뒤에는 온점을 찍습니다.";
            let from = c.from(&lines[*k]);
            let fix: String = lines[*k][from..=c.at].iter().chain(&['.']).collect();
            out.push(Finding::new(Rule::Attach, *k, from..c.at + 1, message, Some(fix), true));
        }
    }
}

/// 끝 표시를 본다. 새로 적어야 하면 그 문단 순번을 준다.
fn end(paras: &[Para], lines: &[Vec<char>], last: Option<&Block>, out: &mut Vec<Finding>) -> Option<usize> {
    let mut found = false;
    for (i, line) in lines.iter().enumerate() {
        if starts(line, skip_blank(line, 0), "이하 빈칸") || starts(line, skip_blank(line, 0), "이하빈칸") {
            found = true;
        }
        // 끝 표시 뒤에 같은 문단으로 다른 글이 이어지기도 한다.
        found |= (1..line.len()).any(|k| {
            line[k - 1].is_whitespace() && starts(line, k, "끝.") && line.get(k + 2).is_none_or(|c| c.is_whitespace())
        });
        let Some(m) = end_mark(line) else { continue };
        found = true;
        let gap = &line[m.from..m.at];
        // `끝.`뿐인 문단은 앞 줄이 오른쪽 한계선에서 끝났을 때의 꼴이라 간격을 보지 않는다.
        let spaced = m.from == 0 || gap.contains(&'\t') || gap.len() == 2;
        if spaced && m.dot {
            continue;
        }
        let (from, fix) = if m.from == 0 {
            (m.at, "끝.".to_string())
        } else if copies(line).is_some_and(|c| !c.dot) {
            // 수량 뒤 온점은 붙임 규칙이 따로 고친다.
            (m.from, "  끝.".to_string())
        } else {
            let at = last_word(line, m.from);
            (at, line[at..m.from].iter().collect::<String>() + "  끝.")
        };
        let message = if spaced { "끝 표시는 ‘끝.’으로 적습니다." } else { "마지막 글 뒤에 두 칸을 띄우고 ‘끝.’을 적습니다." };
        let to = trimmed(line, line.len());
        out.push(Finding::new(Rule::End, i, from..to, message, Some(fix), true));
    }
    if found {
        return None;
    }

    // 본문 문단 가운데 글이 있는 것, 뒤에서부터.
    let mut texts = (0..paras.len()).rev().filter(|i| paras[*i].place == 0 && trimmed(&lines[*i], lines[*i].len()) > 0);
    let tail = texts.next()?;
    let push = |i: usize, message: &str, fix: Option<&str>, sure: bool, out: &mut Vec<Finding>| {
        let line = &lines[i];
        let last = trimmed(line, line.len());
        let at = last_word(line, last);
        let word: String = line[at..last].iter().collect();
        out.push(Finding::new(Rule::End, i, at..line.len(), message, fix.map(|f| format!("{word}{f}")), sure));
    };
    const MISSING: &str = "본문이 끝나면 마지막 글 뒤에 두 칸을 띄우고 ‘끝.’을 적습니다.";
    if let Some(b) = last {
        let row = b.rows[b.rows.len() - 1];
        let copy = copies(&lines[row]);
        let dot = copy.as_ref().is_some_and(|c| !c.dot);
        // 붙임 뒤에 글이 더 있으면(발신 명의, 붙임 자료) 하나씩 보고 고치게 한다.
        push(row, MISSING, Some(if dot { ".  끝." } else { "  끝." }), copy.is_some() && tail == row, out);
        return Some(row);
    }
    if paras[tail].table || paras[tail + 1..].iter().any(|p| p.place == 0 && p.table) {
        push(tail, "본문이 표로 끝나면 표 아래 줄에 두 칸을 띄우고 ‘끝.’을 적습니다.", None, false, out);
        return None;
    }
    // 뒤쪽의 발신 명의·기안 줄을 건너뛰고 문장이나 항목으로 끝나는 본문 줄을 찾는다.
    let sentence = |i: usize| {
        let line = &lines[i];
        super::scan::ends(line, trimmed(line, line.len()), "다.")
    };
    let row = std::iter::once(tail).chain(texts.take(5)).find(|i| sentence(*i) || has_mark(&lines[*i], 0))?;
    push(row, MISSING, Some("  끝."), row == tail && sentence(row), out);
    Some(row)
}
