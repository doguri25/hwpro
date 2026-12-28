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

/// 표의 이름표에만 덧붙는 꼬리(빈칸을 뺀 것).
const CELL_TAILS: [&str; 4] = ["및장소", "및신청방법", "및접수처", "및접수방법"];
/// 내는 일 이름이어도 그 기간은 쉬거나 빌리는 날이다("휴가 신청").
const LEAVES: [&str; 8] = ["휴가", "휴직", "연가", "병가", "출장", "외출", "대여", "대관"];
/// 지난 날 앞에 붙는 말.
const OLD_DAYS: [&str; 3] = ["당초", "기존", "종전"];
/// 지난 날 뒤에 오는 새 날의 이름.
const NEW_DAYS: [&str; 3] = ["변경", "연장", "수정"];
/// 지난 일의 열이 있는 머리. 그 표의 날짜는 살펴볼 날짜다.
const RECORDS: [&str; 5] = ["경과", "이력", "연혁", "조치", "실적"];
/// 날짜 먼저인 표에서 일의 이름이 든 열의 머리.
const WORK_HEADS: [&str; 4] = ["내용", "사항", "업무", "절차"];

/// 빈칸과 끝의 괄호 말을 뺀 글.
fn squeezed(text: &str) -> String {
    let mut s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if s.ends_with([')', '）']) {
        if let Some(i) = s.rfind(['(', '（']) {
            s.truncate(i);
        }
    }
    s
}

/// 이름표 칸의 글인가. 참이면 내는 일 이름뿐이라 오른쪽의 이은 두 날짜만 본다("입후보 등록").
fn heading(text: &str) -> Option<(Label, bool)> {
    let mut s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    loop {
        let before = s.len();
        s.truncate(s.trim_end_matches([':', '：']).len());
        s = squeezed(&s);
        for tail in LABEL_TAILS.iter().filter(|t| !t.contains(' ')).chain(&CELL_TAILS) {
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
        return Some((Label::Period, false));
    }
    if let Some((word, rest)) = DUE_WORDS.iter().find_map(|w| Some((*w, s.strip_suffix(w)?))) {
        let cut = word == "기일" && rest.chars().last().is_some_and(|c| NOT_GIIL.contains(c));
        return (!NOT_DUE.iter().any(|w| rest.ends_with(w)) && !cut).then_some((Label::Due, false));
    }
    // "납부기간", "접수일시": 내는 일의 기간이다.
    let handed = |s: &str| HAND_INS.iter().any(|w| s.ends_with(w)) && !LEAVES.iter().any(|w| s.contains(w));
    if ["기간", "일시"].iter().any(|t| s.strip_suffix(t).is_some_and(handed)) {
        return Some((Label::Period, false));
    }
    handed(&s).then_some((Label::Period, true))
}

/// 날짜 앞의 짧은 이름 하나("상반기", "온라인:", "(연장)").
pub(super) fn short_name(part: &[char]) -> Option<String> {
    let s = flat(part);
    let s = s.trim_start_matches(|c: char| "○●◯□■◦•·※▶▷*-".contains(c)).trim();
    let s = s.trim_end_matches([':', '：']).trim();
    let s = ['(', '['].iter().zip([')', ']']).find_map(|(&o, c)| s.strip_prefix(o)?.strip_suffix(c)).unwrap_or(s).trim();
    let tight = squeezed(s);
    let plain = s.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '·');
    let other = tight.contains("시작")
        || tight.ends_with('일')
        || tight.ends_with("기간")
        || tight.ends_with("설명회")
        || LATER_EVENTS.iter().any(|w| tight.contains(w))
        || NOT_HAND_INS.iter().any(|w| tight.ends_with(w))
        || OLD_DAYS.iter().any(|w| tight.contains(w));
    (plain && !other && tight.chars().count() <= 8 && tight.chars().any(char::is_alphabetic)).then(|| s.to_string())
}

/// 날짜 뒤에 붙인 짧은 이름("초등", "결과 발표").
fn tail_name(part: &[char]) -> Option<String> {
    let s = flat(part);
    let s = s.trim_start_matches(['.', ')', '）', ' ']).trim_end_matches(['.', ' ']);
    let said = ["까지", "필착", "마감", "도착", "제출", "바람", "엄수", "부터"];
    let plain = s.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '·');
    let count = s.chars().filter(|c| !c.is_whitespace()).count();
    (plain && count <= 8 && s.chars().any(char::is_alphabetic) && !said.iter().any(|w| s.contains(w))).then(|| s.to_string())
}

/// 둘째 줄: "점검표 · 제출기한".
fn joined(a: &str, b: &str) -> String {
    let both: Vec<char> = format!("{a} · {b}").chars().collect();
    excerpt(&both, 0)
}

/// "1차", "2차:"만 적힌 머리 칸.
fn round(b: &Slot, lines: &[Vec<char>]) -> bool {
    let text = b.text(lines);
    let number = text.trim_end_matches([':', '：']).trim().strip_suffix('차');
    number.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// `end` 뒤의 다음 날짜도 같은 이름표의 것인가: 사이가 ", 짧은 이름"이나 줄 나눔일 때다. 그 차례와 이름.
pub(super) fn next_named(line: &[char], all: &[Date], end: usize) -> Option<(usize, Option<String>)> {
    let m = all.iter().position(|d| d.start >= end)?;
    let between: String = line[end..all[m].start].iter().collect();
    let mut rest = between.trim_start_matches([' ', '\t', '.', ')', '）']);
    rest = rest.strip_prefix("까지").unwrap_or(rest).trim_start_matches([' ', '\t']);
    let rest = rest.strip_prefix([',', '\n'])?.trim();
    let who = if rest.is_empty() { None } else { Some(short_name(&rest.chars().collect::<Vec<_>>())?) };
    // "12. 5.(금), 12. 9. 발표"
    let tail: String = line[all[m].end..].iter().take_while(|&&c| c != ',' && c != '\n').collect();
    let other = LATER_EVENTS.iter().chain(&NOT_HAND_INS).any(|w| tail.contains(w));
    (!other).then_some((m, who))
}

/// 값 칸을 읽는다. 날짜가 없으면 `None`, 있으면 조건을 지난 것들. `labelled`는 이름표 칸의 값이라는 뜻이다:
/// 날짜 앞의 짧은 이름을 벗기고, 늘어놓은 다음 날짜도 읽는다.
fn value(b: &Slot, kind: Label, name: &str, labelled: bool, lines: &[Vec<char>]) -> Option<Vec<Due>> {
    let filled: Vec<usize> = b.paras.iter().copied().filter(|&p| !flat(&lines[p]).is_empty()).collect();
    let mut out = Vec::new();
    let mut found = false;
    // 첫 줄이 날짜 뒤에 짧은 이름을 붙인 꼴인가("12. 5.(금) 초등").
    let mut named_first = false;
    // 첫 줄이 날짜 앞에 짧은 이름을 붙인 꼴인가("초등 12. 5.").
    let mut listed = false;
    // 윗줄에서 이어진 범위의 끝: "까지"가 없어도 기한이다.
    let mut closing = false;
    for (n, &para) in filled.iter().enumerate() {
        let line = &lines[para];
        let all = dates(line);
        let closes = std::mem::take(&mut closing);
        let Some(&first) = all.first() else { continue };
        found = true;
        // 값은 날짜로 시작한다(글머리표, "공고일 ~", "1차:"는 된다).
        let (at, mut led) = lead_in(line, first.start);
        let mut who = None;
        let mut old = false;
        if !bare(line, at) {
            if !labelled {
                continue;
            }
            old = OLD_DAYS.iter().any(|w| flat(&line[..at]).starts_with(w));
            who = short_name(&line[..at]);
            let fits = |w: &String| n == 0 || listed || NEW_DAYS.contains(&w.as_str());
            if !old && !who.as_ref().is_some_and(fits) {
                continue;
            }
            listed |= n == 0 && who.is_some();
            // "(연장) 3. 13.": 앞의 날은 바뀌기 전의 것이다.
            if who.as_ref().is_some_and(|w| NEW_DAYS.contains(&w.as_str())) {
                out.iter_mut().for_each(|d: &mut Due| d.sure = false);
            }
        }
        let mut next = Some(0);
        while let Some(i) = next.take() {
            let d = all[i];
            if old {
                // "당초 3. 6., 변경 3. 13.": 지난 날은 넘고 새 날을 본다.
                old = false;
                if let Some((m, w)) = next_named(line, &all, d.end) {
                    if w.as_ref().is_some_and(|w| NEW_DAYS.contains(&w.as_str())) {
                        (next, who) = (Some(m), w);
                    }
                }
                continue;
            }
            if unused(line, &d) {
                break;
            }
            // 화살표면 바뀐 날을 본다.
            let k = i + usize::from(arrow_after(line, d.end).is_some_and(|at| all.get(i + 1).is_some_and(|d| d.start == at)));
            let d = all[k];
            let span = span_end(line, &all, k);
            let end = span.unwrap_or(d.end);
            let last = line.iter().rposition(|c| !c.is_whitespace()).map_or(0, |i| i + 1);
            let opens = last > 0 && (wave(line[last - 1]) || scan::ends(line, last, "부터"));
            let next_waved = filled.get(n + 1).is_some_and(|&p| flat(&lines[p]).starts_with(['~', '∼', '～', '〜']));
            if span.is_none() && (opens || next_waved) {
                closing = true;
                break;
            }
            let following = labelled.then(|| next_named(line, &all, end)).flatten();
            let single = closes
                || match kind {
                    Label::Due => range_after(line, d.end).is_none(),
                    Label::Period => {
                        (led && range_after(line, d.end).is_none()) || (until(line, d.end) && !range_end(line, d.start, &all[..k]))
                    }
                };
            let short = until(line, end)
                || following.is_some()
                || line[end..].iter().filter(|c| !c.is_whitespace()).count() <= AFTER_VALUE_MAX;
            if (span.is_some() || single) && short && !dated_only(line, end) && !former(line, end) {
                // 둘째 줄: 누구의, 무엇의 날인가.
                let rest = if following.is_some() || !labelled || until(line, end) { None } else { tail_name(&line[end..]) };
                // 첫 줄처럼 날짜 앞에 이름을 붙여 늘어놓은 줄.
                let in_list = listed && who.is_some();
                let round = |w: &String| w.strip_suffix('차').is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
                let label = match who.take().filter(|w| !round(w)).or(rest) {
                    Some(w) => joined(name, &w),
                    None => name.to_string(),
                };
                let mut got = due(para, line, d.start, end, label, span.is_some());
                // 둘째 문단부터는 "12. 12. 결과 발표"처럼 다른 일정일 수 있다.
                let tail = flat(&line[end..]);
                let name = tail.trim_start_matches(['.', ')', '）', ' ']);
                let short = !name.is_empty()
                    && name.chars().count() <= 8
                    && !name.starts_with("까지")
                    && !LATER_EVENTS.iter().any(|w| name.contains(w));
                named_first |= n == 0 && short;
                got.sure = n == 0
                    || in_list
                    || (named_first && short)
                    || closes
                    || tail.trim_start_matches(['.', ')', '）', ' ']).is_empty()
                    || tail.starts_with("마감")
                    || (until(line, end) && asked(line, d.start, end));
                out.push(got);
            }
            if let Some((m, w)) = following {
                (next, who, led) = (Some(m), w, lead_in(line, all[m].start).1);
            }
        }
    }
    found.then_some(out)
}

/// 이름표와 값 사이의 갈래 칸("1차", 합친 이름표 곁의 "상반기"). 둘째 줄에 붙일 이름은 "N차"면 없다.
fn group(b: &Slot, merged: bool, lines: &[Vec<char>]) -> Option<Option<String>> {
    if round(b, lines) {
        return Some(None);
    }
    let text: Vec<char> = b.text(lines).chars().collect();
    let plain = merged && dates(&text).is_empty();
    plain.then(|| short_name(&text)).flatten().map(Some)
}

/// 오른쪽: 날짜로 시작하는 칸이 끊기지 않고 이어지는 데까지. 첫 칸에 날짜가 없으면 `None`.
fn rightward(all: &Tables<'_>, label: Cell, row: u32, kind: Label, name: &str, lines: &[Vec<char>]) -> Option<Vec<Due>> {
    let mut at = covering(all, label.table, row, label.col + label.cols)?;
    let mut name = name.to_string();
    if let Some(who) = group(at, label.rows > 1 || label.cols > 1, lines) {
        at = covering(all, label.table, row, at.at.col + at.at.cols)?;
        if let Some(who) = who {
            name = joined(&name, &who);
        }
    }
    let mut out = value(at, kind, &name, true, lines)?;
    while !out.is_empty() {
        let Some(next) = covering(all, label.table, row, at.at.col + at.at.cols) else { break };
        let more = value(next, kind, &name, true, lines).unwrap_or_default();
        if more.is_empty() {
            break;
        }
        out.extend(more);
        at = next;
    }
    Some(out)
}

fn has_date(b: &Slot, lines: &[Vec<char>]) -> bool {
    b.paras.iter().any(|&p| !dates(&lines[p]).is_empty())
}

/// 줄의 이름이 될 수 있는 칸: 글자가 있고 날짜나 차수가 아니다.
fn named<'b>(all: &Tables<'b>, table: u32, row: u32, col: u32, lines: &[Vec<char>]) -> Option<&'b Slot> {
    let x = covering(all, table, row, col)?;
    (!round(x, lines) && !dated(Some(x), lines) && x.text(lines).chars().any(char::is_alphabetic)).then_some(x)
}

/// 아래로 읽은 칸의 값. 둘째 줄 앞에 그 줄의 이름(맨 왼쪽의 글 칸)을 붙인다.
fn below_value(all: &Tables<'_>, b: &Slot, kind: Label, name: &str, lines: &[Vec<char>]) -> Vec<Due> {
    let mut out = value(b, kind, name, true, lines).unwrap_or_default();
    let row = (0..b.at.col).find_map(|col| named(all, b.at.table, b.at.row, col, lines));
    if let Some(row) = row {
        for d in &mut out {
            d.label = joined(&row.text(lines), &d.label);
        }
    }
    out
}

/// 날짜를 아래로 읽다가 만나면 다른 표가 시작되는 칸.
fn another_head(text: &str) -> bool {
    let s = squeezed(text);
    heading(text).is_some()
        || ["일", "일시", "일자", "기간", "일정"].iter().any(|w| s.ends_with(w))
        || LATER_EVENTS.iter().any(|w| s.contains(w))
}

/// 칸 `col`의 `row` 윗줄에 날짜가 있는가.
fn dated_over(all: &Tables<'_>, table: u32, row: u32, col: u32, lines: &[Vec<char>]) -> bool {
    all[&table].iter().any(|x| x.at.row < row && x.at.col <= col && col < x.at.col + x.at.cols && has_date(x, lines))
}

/// 아래: 바로 아래 칸. 이름표가 첫 줄이거나 그 열의 윗줄에 날짜가 없으면, 같은 열·너비의 칸을 더 읽는다.
/// 첫 줄은 다음 머리 앞까지, 그 아래 줄은 날짜가 이어지는 데까지다(빈칸은 넘는다).
fn downward(all: &Tables<'_>, c: Cell, kind: Label, name: &str, lines: &[Vec<char>]) -> Vec<Due> {
    let below = c.row + c.rows;
    // 두 칸짜리 머리 아래의 "1차 | 2차", "초등 | 중등".
    let groups: Vec<(&Slot, Option<String>)> = (c.col..c.col + c.cols)
        .filter_map(|col| covering(all, c.table, below, col))
        .filter_map(|b| Some((b, group(b, c.cols > 1, lines)?)))
        .collect();
    if !groups.is_empty() {
        let under = groups.into_iter().filter_map(|(b, who)| {
            let v = covering(all, c.table, below + b.at.rows, b.at.col)?;
            let name = who.map_or_else(|| name.to_string(), |w| joined(name, &w));
            value(v, kind, &name, true, lines)
        });
        return under.flatten().collect();
    }
    let dated_above = dated_over(all, c.table, c.row, c.col, lines);
    let next = covering(all, c.table, below, c.col);
    if c.row > 0 && dated_above {
        return next.map(|b| below_value(all, b, kind, name, lines)).unwrap_or_default();
    }
    let mut column: Vec<&Slot> = all.get(&c.table).into_iter().flatten().copied().collect();
    column.retain(|b| b.at.col == c.col && b.at.cols == c.cols && b.at.row > below);
    column.sort_by_key(|b| b.at.row);
    let mut out = Vec::new();
    for b in next.into_iter().chain(column) {
        let text = b.text(lines);
        if has_date(b, lines) {
            out.extend(below_value(all, b, kind, name, lines));
        } else if !text.is_empty() && (c.row > 0 || another_head(&text)) {
            break;
        }
    }
    out
}

/// 이름표 칸마다 값 칸을 읽어 찾은 기한.
pub(super) fn label_cells(boxes: &[Slot], tables: &Tables<'_>, lines: &[Vec<char>]) -> Vec<Due> {
    let mut out = Vec::new();
    for b in boxes {
        let name = b.text(lines);
        let Some((kind, bare_hand_in)) = heading(&name).or_else(|| period_beside(tables, b, lines)) else { continue };
        if scheduled(tables, b.at, lines) {
            continue;
        }
        // "등록기간 | …"은 효력 기간을 적은 대장의 머리이기도 하다.
        let right_only = bare_hand_in || squeezed(&name).ends_with("등록기간");
        let name = excerpt(&name.chars().collect::<Vec<_>>(), 0);
        // 두 줄짜리 이름표는 줄마다 오른쪽을 본다.
        let right: Vec<Vec<Due>> =
            (b.at.row..b.at.row + b.at.rows).filter_map(|row| rightward(tables, b.at, row, kind, &name, lines)).collect();
        let mut got = if !right.is_empty() {
            right.into_iter().flatten().collect()
        } else if right_only {
            Vec::new()
        } else {
            downward(tables, b.at, kind, &name, lines)
        };
        // "과정명 | 교육기간"의 "부가가치세 신고"는 내는 일이 아니다.
        if bare_hand_in && other_dates(tables, b.at, lines) {
            got.clear();
        }
        got.retain(|d| d.span || !bare_hand_in);
        out.extend(got);
    }
    out
}

/// 칸 `c` 오른쪽 열의 머리가 내는 일과 상관없는 날짜 머리("교육기간")인가.
fn other_dates(all: &Tables<'_>, c: Cell, lines: &[Vec<char>]) -> bool {
    let Some(head) = covering(all, c.table, 0, c.col + c.cols).filter(|h| c.row >= h.at.row + h.at.rows) else { return false };
    let text = head.text(lines);
    DATE_HEADS.iter().any(|w| squeezed(&text).ends_with(w)) && !is_date_head(&text)
}

/// "기간"·"일시"라고만 적힌 칸은 왼쪽이나 위의 합친 칸이 내는 일일 때 기간 이름표다.
fn period_beside(all: &Tables<'_>, b: &Slot, lines: &[Vec<char>]) -> Option<(Label, bool)> {
    let own = squeezed(&b.text(lines));
    if own != "기간" && own != "일시" {
        return None;
    }
    let c = b.at;
    let above = c.row.checked_sub(1).and_then(|row| covering(all, c.table, row, c.col));
    let left = left_of(all, c).filter(|x| x.at.rows > 1);
    let above = above.filter(|x| x.at.cols > 1);
    [left, above].into_iter().flatten().any(|x| hands_in(&x.text(lines))).then_some((Label::Period, false))
}

/// 일정표에서 줄의 일이 내는 일인가.
fn hands_in(name: &str) -> bool {
    let mut s = squeezed(name);
    for tail in ["변경", "마감", "일시", "기간", "기한", "일"] {
        if let Some(rest) = s.strip_suffix(tail) {
            s.truncate(rest.len());
        }
    }
    HAND_INS.iter().any(|w| s.ends_with(w)) && !LEAVES.iter().any(|w| s.contains(w))
}

/// 날짜가 놓인 열의 머리인가. "일정"은 교육·계약 따위의 일정이 아닐 때, 나머지 끝말은 앞말이 일정을 말할 때만이다.
fn is_date_head(text: &str) -> bool {
    let head = squeezed(text);
    let Some((word, before)) = DATE_HEADS.iter().find_map(|w| Some((*w, head.strip_suffix(w)?))) else { return false };
    if word == "일정" {
        return !NOT_HAND_INS.iter().chain(&TERMS).any(|w| before.ends_with(w));
    }
    ["", "추진", "진행", "세부", "종료", "종료일"].contains(&before)
}

/// 날짜 칸 `b`의 일 이름. 왼쪽으로 가까운 칸부터 내는 일을 찾되 발표·심사 따위를 만나면 멈춘다.
/// 없으면 오른쪽의 "내용" 열(왼쪽에 글 칸이 하나도 없으면 첫 글 칸)을 본다.
fn work_of<'b>(all: &Tables<'b>, b: &Slot, lines: &[Vec<char>]) -> Option<&'b Slot> {
    let c = b.at;
    // 날짜가 첫 열에 있는 표(접힌 표의 둘째 날짜 열도)는 이름이 오른쪽에 있다.
    let date_first = c.col == 0 || dated(covering(all, c.table, c.row, 0), lines);
    let mut any = false;
    if !date_first {
        for x in (0..c.col).rev().filter_map(|col| named(all, c.table, c.row, col, lines)) {
            any = true;
            let text = x.text(lines);
            if hands_in(&text) {
                return Some(x);
            }
            if LATER_EVENTS.iter().chain(&NOT_HAND_INS).any(|w| squeezed(&text).ends_with(w)) {
                return None;
            }
        }
    }
    let cols = all[&c.table].iter().map(|x| x.at.col + x.at.cols).max().unwrap_or(0);
    let right = || (c.col + c.cols..cols).filter_map(|col| named(all, c.table, c.row, col, lines));
    let work = right().find(|x| {
        covering(all, c.table, 0, x.at.col).is_some_and(|h| WORK_HEADS.iter().any(|w| squeezed(&h.text(lines)).ends_with(w)))
    });
    let first = || (!any).then(|| right().next()).flatten();
    work.or_else(first).filter(|x| hands_in(&x.text(lines)))
}

/// 일이 위, 날짜가 아래인 가로 일정표에서 `b`의 일 이름. 위 칸(날짜 없는 줄을 하나 넘어도 된다)이 내는 일일 때다.
fn work_above<'b>(all: &Tables<'b>, b: &Slot, lines: &[Vec<char>]) -> Option<&'b Slot> {
    let c = b.at;
    let span = b.paras.iter().any(|&p| {
        let found = dates(&lines[p]);
        (0..found.len()).any(|k| span_end(&lines[p], &found, k).is_some())
    });
    let up = |row: u32| covering(all, c.table, row.checked_sub(1)?, c.col);
    let mut one = up(c.row)?;
    // 과정마다 한 줄씩인 접수 기간은 윗줄의 날짜를 넘는다.
    while span && has_date(one, lines) {
        one = up(one.at.row)?;
    }
    let head = if has_date(one, lines) || hands_in(&one.text(lines)) { one } else { up(one.at.row)? };
    if has_date(head, lines) {
        return None;
    }
    let name = squeezed(&head.text(lines));
    // "접수일"은 대장의 머리다. 이름 위에도 날짜가 있으면 날짜·일·날짜로 접은 표다.
    let ledger = ["일", "일자", "일시"].iter().any(|w| name.ends_with(w));
    let folded = dated_over(all, c.table, head.at.row, c.col, lines);
    if !hands_in(&name) || ledger || folded {
        return None;
    }
    let mine: Vec<&Slot> = all[&c.table].iter().copied().filter(|x| x.at.col == c.col && x.at.row > head.at.row).collect();
    let alone = all[&c.table].iter().all(|x| x.at.col == c.col);
    // 날짜가 여러 줄에 있으면 대장이다. 이은 두 날짜면 과정마다의 접수 기간이다.
    if (alone || mine.iter().filter(|x| has_date(x, lines)).count() > 1) && !span {
        return None;
    }
    if alone {
        return Some(head);
    }
    let later = all[&c.table].iter().any(|x| {
        let t = squeezed(&x.text(lines));
        x.at.row == head.at.row && x.at.col != head.at.col && LATER_EVENTS.iter().chain(&["시험"]).any(|w| t.contains(w))
    });
    let scheduled = covering(all, c.table, c.row, 0).is_some_and(|x| is_date_head(&x.text(lines)));
    (later || scheduled).then_some(head)
}

/// "일정" 따위의 머리 아래(또는 일 이름 아래) 날짜 가운데, 그 줄의 일이 내는 일인 것.
pub(super) fn row_cells(boxes: &[Slot], tables: &Tables<'_>, lines: &[Vec<char>]) -> Vec<Due> {
    let mut out = Vec::new();
    for b in boxes {
        if b.at.row == 0 || !dated(Some(b), lines) {
            continue;
        }
        let head = covering(tables, b.at.table, 0, b.at.col);
        let head = head.filter(|h| b.at.row >= h.at.row + h.at.rows && is_date_head(&h.text(lines)));
        let name = match head {
            Some(head) => {
                // 합친 "일정" 머리 아래 "시작 | 종료"는 뒤 칸만 본다.
                let after = covering(tables, b.at.table, b.at.row, b.at.col + b.at.cols);
                if after.is_some_and(|x| x.at.col < head.at.col + head.at.cols && dated(Some(x), lines)) {
                    continue;
                }
                work_of(tables, b, lines)
            }
            None => work_above(tables, b, lines),
        };
        let Some(x) = name else { continue };
        let records = covering(tables, b.at.table, 0, x.at.col)
            .is_some_and(|h| RECORDS.iter().any(|w| h.text(lines).contains(w)));
        let name = excerpt(&x.text(lines).chars().collect::<Vec<_>>(), 0);
        let mut got = value(b, Label::Due, &name, false, lines).unwrap_or_default();
        for d in &mut got {
            d.sure &= !records;
        }
        out.extend(got);
    }
    out
}

/// "유효기간"·"계약기간" 열의 "…까지"는 그 기간의 끝이다. 왼쪽 칸이 내는 일이면 남긴다.
pub(super) fn prune(paras: &[Para<'_>], out: &mut Vec<Due>) {
    let lines: Vec<Vec<char>> = paras.iter().map(|p| p.text.chars().collect()).collect();
    let boxes = boxes(paras);
    let tables = by_table(&boxes);
    out.retain(|d| {
        let Some(c) = paras[d.para].cell else { return true };
        let line = &lines[d.para];
        let Some(head) = covering(&tables, c.table, 0, c.col).filter(|h| c.row >= h.at.row + h.at.rows) else {
            return true;
        };
        let head: Vec<char> = head.text(&lines).chars().collect();
        !(bare(line, lead_in(line, d.range.start as usize).0)
            && term_name(&head, head.len())
            && !left_of(&tables, c).is_some_and(|x| hands_in(&x.text(&lines))))
    });
}
