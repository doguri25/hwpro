//! 표: 이름표 칸의 값 칸을 읽는다(규칙 ③).

use std::collections::HashMap;

use super::date::*;
use super::due::*;
use super::words::*;
use crate::check::scan;

/// 표의 칸 하나: 그 문단들(문서 차례).
pub(super) struct Slot {
    at: Cell,
    paras: Vec<usize>,
}

impl Slot {
    pub(super) fn text(&self, lines: &[Vec<char>]) -> String {
        let joined: Vec<String> = self.paras.iter().map(|&p| flat(&lines[p])).filter(|t| !t.is_empty()).collect();
        joined.join(" ")
    }
}

pub(super) fn boxes(paras: &[Para<'_>]) -> Vec<Slot> {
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

type Tables<'b> = HashMap<u32, Vec<&'b Slot>>;

pub(super) fn by_table(boxes: &[Slot]) -> Tables<'_> {
    let mut tables: Tables<'_> = HashMap::new();
    for b in boxes {
        tables.entry(b.at.table).or_default().push(b);
    }
    tables
}

/// (`row`, `col`)을 덮는 칸.
fn covering<'b>(all: &Tables<'b>, table: u32, row: u32, col: u32) -> Option<&'b Slot> {
    all.get(&table)?.iter().copied().find(|b| {
        let o = b.at;
        o.row <= row && row < o.row + o.rows && o.col <= col && col < o.col + o.cols
    })
}

/// 칸 `c`의 왼쪽에 닿은 칸.
pub(super) fn left_of<'b>(all: &Tables<'b>, c: Cell) -> Option<&'b Slot> {
    covering(all, c.table, c.row, c.col.checked_sub(1)?)
}

/// 칸 `c`의 왼쪽(없으면 위)에 닿은 칸의 글.
pub(super) fn name_of(all: &Tables<'_>, c: Cell, lines: &[Vec<char>]) -> Option<String> {
    let above = c.row.checked_sub(1).and_then(|row| covering(all, c.table, row, c.col));
    let text = [left_of(all, c), above].into_iter().flatten().map(|b| b.text(lines)).find(|t| !t.is_empty())?;
    Some(excerpt(&text.chars().collect::<Vec<_>>(), 0))
}

/// `i` 앞이 빈칸과 글머리표뿐인가.
pub(super) fn bare(line: &[char], i: usize) -> bool {
    line[..i].iter().all(|&c| gap(c) || tilde(c) || "○●◯□■◦•·※▶▷*".contains(c))
}

/// 칸의 글이 날짜로 시작하는가(일정표의 날짜 칸).
fn dated(b: Option<&Slot>, lines: &[Vec<char>]) -> bool {
    let Some(b) = b else { return false };
    let Some(line) = b.paras.iter().map(|&p| &lines[p]).find(|l| !flat(l).is_empty()) else { return false };
    dates(line).first().is_some_and(|d| bare(line, lead_in(line, d.start).0))
}

/// 일정표: 이름표로 보이는 칸의 날짜가 왼쪽(또는 위)에 있고, 그 줄(열)의 머리도 날짜다.
fn scheduled(all: &Tables<'_>, c: Cell, lines: &[Vec<char>]) -> bool {
    let row = dated(left_of(all, c), lines) && dated(covering(all, c.table, c.row, 0), lines);
    let above = c.row.checked_sub(1).and_then(|r| covering(all, c.table, r, c.col));
    row || (dated(above, lines) && dated(covering(all, c.table, 0, c.col), lines))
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
        for tail in LABEL_TAILS.iter().filter(|t| !t.contains(' ')) {
            if let Some(rest) = s.strip_suffix(tail) {
                s.truncate(rest.len());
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
    let (word, rest) = DUE_WORDS.iter().find_map(|w| Some((*w, s.strip_suffix(w)?)))?;
    let cut = word == "기일" && rest.chars().last().is_some_and(|c| NOT_GIIL.contains(c));
    (!NOT_DUE.iter().any(|w| rest.ends_with(w)) && !cut).then_some(Label::Due)
}

/// "1차", "2차:"만 적힌 머리 칸.
fn round(b: &Slot, lines: &[Vec<char>]) -> bool {
    let text = b.text(lines);
    let number = text.trim_end_matches([':', '：']).trim().strip_suffix('차');
    number.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// 값 칸을 읽는다. 날짜가 없으면 `None`, 있으면 조건을 지난 것들(문단마다 첫 날짜).
fn value(b: &Slot, kind: Label, name: &str, lines: &[Vec<char>]) -> Option<Vec<Due>> {
    let filled: Vec<usize> = b.paras.iter().copied().filter(|&p| !flat(&lines[p]).is_empty()).collect();
    let mut out = Vec::new();
    let mut found = false;
    // 첫 줄이 날짜 뒤에 짧은 이름을 붙인 꼴인가("12. 5.(금) 초등").
    let mut named_first = false;
    // 윗줄에서 이어진 범위의 끝: "까지"가 없어도 기한이다.
    let mut closing = false;
    for (n, &para) in filled.iter().enumerate() {
        let line = &lines[para];
        let all = dates(line);
        let closes = std::mem::take(&mut closing);
        let Some(&first) = all.first() else { continue };
        found = true;
        // 값은 날짜로 시작한다(글머리표, "공고일 ~", "1차:"는 된다).
        let (at, led) = lead_in(line, first.start);
        if !bare(line, at) || unused(line, &first) {
            continue;
        }
        // 화살표면 바뀐 날을 본다.
        let k = usize::from(arrow_after(line, first.end).is_some_and(|at| all.get(1).is_some_and(|d| d.start == at)));
        let d = all[k];
        let span = span_end(line, &all, k);
        let end = span.unwrap_or(d.end);
        let last = line.iter().rposition(|c| !c.is_whitespace()).map_or(0, |i| i + 1);
        let opens = last > 0 && (wave(line[last - 1]) || scan::ends(line, last, "부터"));
        let next_waved = filled.get(n + 1).is_some_and(|&p| flat(&lines[p]).starts_with(['~', '∼', '～', '〜']));
        if span.is_none() && (opens || next_waved) {
            closing = true;
            continue;
        }
        let single = closes
            || match kind {
                Label::Due => range_after(line, d.end).is_none(),
                Label::Period => {
                    (led && range_after(line, d.end).is_none()) || (until(line, d.end) && !range_end(line, d.start, &all[..k]))
                }
            };
        let short = until(line, end) || line[end..].iter().filter(|c| !c.is_whitespace()).count() <= AFTER_VALUE_MAX;
        if (span.is_some() || single) && short && !dated_only(line, end) && !former(line, end) {
            let mut got = due(para, line, d.start, end, name.to_string(), span.is_some());
            // 둘째 문단부터는 "12. 12. 결과 발표"처럼 다른 일정일 수 있다.
            let tail = flat(&line[end..]);
            let name = tail.trim_start_matches(['.', ')', '）', ' ']);
            let short = !name.is_empty()
                && name.chars().count() <= 8
                && !name.starts_with("까지")
                && !LATER_EVENTS.iter().any(|w| name.contains(w));
            named_first |= n == 0 && short;
            got.sure = n == 0
                || (named_first && short)
                || closes
                || tail.trim_start_matches(['.', ')', '）', ' ']).is_empty()
                || tail.starts_with("마감")
                || (until(line, end) && asked(line, d.start, end));
            out.push(got);
        }
    }
    found.then_some(out)
}

/// 오른쪽: 날짜로 시작하는 칸이 끊기지 않고 이어지는 데까지. 첫 칸에 날짜가 없으면 `None`.
fn rightward(all: &Tables<'_>, label: Cell, row: u32, kind: Label, name: &str, lines: &[Vec<char>]) -> Option<Vec<Due>> {
    let mut at = covering(all, label.table, row, label.col + label.cols)?;
    if round(at, lines) {
        at = covering(all, label.table, row, at.at.col + at.at.cols)?;
    }
    let mut out = value(at, kind, name, lines)?;
    while !out.is_empty() {
        let Some(next) = covering(all, label.table, row, at.at.col + at.at.cols) else { break };
        let more = value(next, kind, name, lines).unwrap_or_default();
        if more.is_empty() {
            break;
        }
        out.extend(more);
        at = next;
    }
    Some(out)
}

/// 아래: 바로 아래 칸. 이름표가 첫 줄이면 같은 열·너비의 칸을 끝까지(날짜 없는 칸은 건너뛴다).
fn downward(all: &Tables<'_>, c: Cell, kind: Label, name: &str, lines: &[Vec<char>]) -> Vec<Due> {
    let below = c.row + c.rows;
    // 두 칸짜리 머리 아래의 "1차 | 2차".
    let rounds: Vec<&Slot> =
        (c.col..c.col + c.cols).filter_map(|col| covering(all, c.table, below, col)).filter(|b| round(b, lines)).collect();
    if !rounds.is_empty() {
        let under = rounds.iter().filter_map(|b| covering(all, c.table, below + b.at.rows, b.at.col));
        return under.filter_map(|b| value(b, kind, name, lines)).flatten().collect();
    }
    let next = covering(all, c.table, below, c.col);
    let mut out = next.and_then(|b| value(b, kind, name, lines)).unwrap_or_default();
    if c.row == 0 {
        let column = all.get(&c.table).into_iter().flatten();
        let column = column.filter(|b| b.at.col == c.col && b.at.cols == c.cols && b.at.row > below);
        out.extend(column.filter_map(|b| value(b, kind, name, lines)).flatten());
    }
    out
}

/// 이름표 칸마다 값 칸을 읽어 찾은 기한.
pub(super) fn label_cells(boxes: &[Slot], tables: &Tables<'_>, lines: &[Vec<char>]) -> Vec<Due> {
    let mut out = Vec::new();
    for b in boxes {
        let name = b.text(lines);
        let Some(kind) = heading(&name) else { continue };
        if scheduled(tables, b.at, lines) {
            continue;
        }
        let name = excerpt(&name.chars().collect::<Vec<_>>(), 0);
        // 두 줄짜리 이름표는 줄마다 오른쪽을 본다.
        let right: Vec<Vec<Due>> =
            (b.at.row..b.at.row + b.at.rows).filter_map(|row| rightward(tables, b.at, row, kind, &name, lines)).collect();
        if right.is_empty() {
            out.extend(downward(tables, b.at, kind, &name, lines));
        } else {
            out.extend(right.into_iter().flatten());
        }
    }
    out
}

/// 일정표에서 줄의 일(맨 왼쪽의 글 칸)이 내는 일인가.
fn hands_in(name: &str) -> bool {
    let mut s: String = name.chars().filter(|c| !c.is_whitespace()).collect();
    if s.ends_with([')', '）']) {
        if let Some(i) = s.rfind(['(', '（']) {
            s.truncate(i);
        }
    }
    for tail in ["마감", "일시", "기간", "기한", "일"] {
        if let Some(rest) = s.strip_suffix(tail) {
            s.truncate(rest.len());
        }
    }
    HAND_INS.iter().any(|w| s.ends_with(w))
}

fn is_date_head(text: &str) -> bool {
    let head: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    DATE_HEADS.iter().any(|w| head.ends_with(w))
}

/// "일정" 따위의 머리 아래 날짜 가운데, 그 줄의 일이 내는 일인 것.
pub(super) fn row_cells(boxes: &[Slot], tables: &Tables<'_>, lines: &[Vec<char>]) -> Vec<Due> {
    let mut out = Vec::new();
    for b in boxes {
        let Some(head) = covering(tables, b.at.table, 0, b.at.col) else { continue };
        if b.at.row < head.at.row + head.at.rows || !dated(Some(b), lines) {
            continue;
        }
        if !is_date_head(&head.text(lines)) {
            continue;
        }
        // 첫 열이 날짜 열이면 일의 이름은 오른쪽에, 아니면 왼쪽(없으면 오른쪽)에 있다. 순번·차수 칸은 이름이 아니다.
        let named = |col: u32| {
            let x = covering(tables, b.at.table, b.at.row, col)?;
            (!round(x, lines) && !dated(Some(x), lines) && x.text(lines).chars().any(char::is_alphabetic)).then_some(x)
        };
        let date_first = covering(tables, b.at.table, 0, 0).is_some_and(|h| is_date_head(&h.text(lines)));
        let cols = tables[&b.at.table].iter().map(|x| x.at.col + x.at.cols).max().unwrap_or(0);
        let left = (0..b.at.col).filter(|_| !date_first).find_map(named);
        let name = left.or_else(|| (b.at.col + b.at.cols..cols).find_map(named));
        let Some(name) = name.map(|x| x.text(lines)).filter(|t| hands_in(t)) else { continue };
        let name = excerpt(&name.chars().collect::<Vec<_>>(), 0);
        out.extend(value(b, Label::Due, &name, lines).unwrap_or_default());
    }
    out
}
