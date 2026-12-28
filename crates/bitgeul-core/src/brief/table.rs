//! 표: 이름표 칸의 값 칸을 읽는다(규칙 ③).

use std::collections::HashMap;

use super::date::*;
use super::due::*;
use super::words::*;

/// 표의 칸 하나: 그 문단들(문서 차례).
pub(super) struct Slot {
    at: Cell,
    paras: Vec<usize>,
}

impl Slot {
    fn text(&self, lines: &[Vec<char>]) -> String {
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

/// 칸 `c`의 오른쪽(`right`) 또는 아래에 닿은 칸.
pub(super) fn beside<'b>(all: &'b HashMap<u32, Vec<&'b Slot>>, c: Cell, right: bool) -> Option<&'b Slot> {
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
pub(super) fn name_of(all: &HashMap<u32, Vec<&Slot>>, c: Cell, lines: &[Vec<char>]) -> Option<String> {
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
pub(super) fn value(b: &Slot, kind: Label, name: &str, lines: &[Vec<char>]) -> Option<Option<Due>> {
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

/// 이름표 칸의 글인가.
pub(super) fn heading(text: &str) -> Option<Label> {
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

pub(super) fn by_table(boxes: &[Slot]) -> HashMap<u32, Vec<&Slot>> {
    let mut tables: HashMap<u32, Vec<&Slot>> = HashMap::new();
    for b in boxes {
        tables.entry(b.at.table).or_default().push(b);
    }
    tables
}

/// 이름표 칸마다 값 칸을 읽어 찾은 기한.
pub(super) fn label_cells(boxes: &[Slot], tables: &HashMap<u32, Vec<&Slot>>, lines: &[Vec<char>]) -> Vec<Due> {
    let mut out = Vec::new();
    for b in boxes {
        let name = b.text(lines);
        let Some(kind) = heading(&name) else { continue };
        let name = excerpt(&name.chars().collect::<Vec<_>>(), 0);
        let found = [true, false]
            .into_iter()
            .filter_map(|right| beside(tables, b.at, right))
            .find_map(|v| value(v, kind, &name, lines));
        out.extend(found.flatten());
    }
    out
}
