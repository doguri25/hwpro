//! 항목 번호의 차례와 이어짐.
//!
//! 근거: 시행규칙 제2조제1항 — 문서의 내용을 둘 이상의 항목으로 나눌 때 첫째 항목은 `1., 2., 3., …`, 둘째는
//! `가., 나., 다., …`, 셋째는 `1), 2), 3), …`, 넷째는 `가), 나), 다), …`, 다섯째는 `(1), (2), (3), …`, 여섯째는
//! `(가), (나), (다), …`, 일곱째는 `①, ②, ③, …`, 여덟째는 `㉮, ㉯, ㉰, …`로 적는다. `□, ○, -, ·` 같은 특수 기호로
//! 적어도 되므로 기호로 시작하는 문단은 보지 않는다.
//!
//! - 자동 번호 문단은 번호가 글에 없다. 건드리지 않고, 만나면 잇던 것을 모두 잊는다.
//! - `1`로 다시 시작하면 새 목록으로 본다. 앞뒤가 함께 확인해 줄 때만(`1, 2, 2, 4` → `3`) `sure`를 켠다.
//! - 빠진 번호(`1, 2, 4`)는 항목을 지운 것인지 번호를 잘못 적은 것인지 알 수 없어 알리기만 한다.
//! - 단계 차례(`1.` 바로 아래 `1)`)는 공문 틀을 갖춘 문서의 본문에서만, 짝마다 한 번 알린다.

use super::closing::attach_at;
use super::scan::{number, skip_spaces, starts, starts_any};
use super::{Finding, Para, Rule};

const HANGUL: [char; 14] = ['가', '나', '다', '라', '마', '바', '사', '아', '자', '차', '카', '타', '파', '하'];
const KINDS: usize = 8;

/// 문단 머리의 항목 표지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark {
    /// 0 = `1.` … 7 = `㉮`.
    kind: usize,
    /// 1부터.
    value: u32,
    /// 번호 글자의 [시작, 끝)(온점·괄호는 빼고).
    start: usize,
    end: usize,
    /// 같은 줄에 이어서 나온 마지막 번호(`① 하나  ② 둘`이면 2). 없으면 `value`.
    last: u32,
    /// 뒤가 날짜나 소수처럼 보여 항목이 아닐 수도 있다(`12. 1.(화)`, `1. 5.18 …`).
    doubt: bool,
}

/// 번호 글자(온점·괄호 없이).
fn glyph(kind: usize, value: u32) -> Option<String> {
    let k = value.checked_sub(1)?;
    match kind {
        0 | 2 | 4 => Some(value.to_string()),
        1 | 3 | 5 => HANGUL.get(k as usize).map(char::to_string),
        6 => (k < 20).then(|| char::from_u32('①' as u32 + k)).flatten().map(String::from),
        _ => (k < 14).then(|| char::from_u32('㉮' as u32 + k)).flatten().map(String::from),
    }
}

/// 보이는 꼴(온점·괄호까지).
fn shown(kind: usize, value: u32) -> Option<String> {
    let g = glyph(kind, value)?;
    Some(match kind {
        0 | 1 => format!("{g}."),
        2 | 3 => format!("{g})"),
        4 | 5 => format!("({g})"),
        _ => g,
    })
}

/// 표지에 바로 붙으면 항목이 아니라 항목을 가리키는 말(`①은 …`, `(2)의 …`)이다.
const JOSA: [&str; 9] = ["의 ", "와 ", "과 ", "은 ", "는 ", "을 ", "를 ", "에 ", "에서 "];

/// 문단 머리의 항목 표지를 읽는다. `from`은 살필 자리(`붙임` 뒤처럼 머리가 아닐 수도 있다).
fn mark_at(line: &[char], from: usize) -> Option<Mark> {
    let mut i = from;
    while line.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    let c = *line.get(i)?;
    for (kind, first, n) in [(6, '①', 20), (7, '㉮', 14)] {
        if let Some(k) = (c as u32).checked_sub(first as u32).filter(|k| *k < n) {
            if starts_any(line, i + 1, &JOSA) {
                return None;
            }
            return Some(Mark { kind, value: k + 1, start: i, end: i + 1, last: last_in(line, i + 1, kind, k + 1), doubt: false });
        }
    }
    let paren = c == '(';
    let start = if paren { i + 1 } else { i };
    let (value, end, hangul) = match number(line, start, 2) {
        Some((v, e)) if v > 0 && line[start] != '0' => (v, e, false),
        Some(_) => return None,
        None => {
            let k = HANGUL.iter().position(|h| line.get(start) == Some(h))?;
            (k as u32 + 1, start + 1, true)
        }
    };
    let kind = match (paren, line.get(end)?) {
        (true, ')') => 4,
        (false, '.') => 0,
        (false, ')') => 2,
        _ => return None,
    } + usize::from(hangul);
    // `(2)의 방법은`: 앞의 항목을 가리키는 말이다.
    if kind >= 2 && starts_any(line, end + 1, &JOSA) {
        return None;
    }
    let text = skip_spaces(line, end + 1);
    let next = line.get(text).copied().unwrap_or(' ');
    // 표지만 있고 글이 없거나, 바로 붙은 글이 숫자·로마자거나(`5.18`), 온점 표지 뒤가 `1.(화)`·`5.18`이면
    // 항목이 아닐 수 있다. 차례가 맞을 때만 잇고 틀렸다고 하지 않는다.
    let doubt = text >= line.len()
        || text == end + 1 && (next.is_ascii_alphanumeric() || matches!(next, '.' | ')' | ','))
        || kind == 0 && number(line, text, 2).is_some_and(|(_, e)| line.get(e) == Some(&'.'));
    Some(Mark { kind, value, start, end, last: last_in(line, end + 1, kind, value), doubt })
}

/// `from` 뒤로 다음 번호가 차례로 이어지는 데까지. 보기를 한 줄에 여럿 적은 목록을 읽는다.
fn last_in(line: &[char], mut from: usize, kind: usize, value: u32) -> u32 {
    // `1.ㆍ2. (생략)`, `가.~다. (앞과 같다)`: 여러 항목을 한 줄로 줄인 것.
    let i = skip_spaces(line, from);
    if matches!(line.get(i), Some('~' | '∼' | '～' | '〜' | '-' | '–' | 'ㆍ' | '·' | '․' | '‧' | ',')) {
        let i = skip_spaces(line, i + 1);
        let end = (value + 1..value + 40).find(|v| shown(kind, *v).is_some_and(|w| starts(line, i, &w)));
        if let Some(v) = end {
            return v;
        }
    }
    let mut last = value;
    while let Some(word) = shown(kind, last + 1) {
        let next = (from..line.len())
            .find(|k| starts(line, *k, &word) && (kind >= 6 || line[k - 1].is_whitespace()));
        let Some(k) = next else { break };
        from = k + word.chars().count();
        last += 1;
    }
    last
}

/// 장·절·조의 머리글(`제3장`, `Ⅱ. 방침`)인가. 그 아래의 목록은 새로 시작한다.
fn is_heading(line: &[char]) -> bool {
    let i = line.iter().position(|c| !c.is_whitespace() && !matches!(c, '[' | '<' | '【')).unwrap_or(line.len());
    if line.get(i).is_some_and(|c| ('Ⅰ'..='Ⅻ').contains(c)) {
        return true;
    }
    line.get(i) == Some(&'제')
        && number(line, skip_spaces(line, i + 1), 4)
            .is_some_and(|(_, e)| starts_any(line, skip_spaces(line, e), &["장", "절", "조", "편", "관", "부"]))
}

/// 잇고 있는 항목 하나.
#[derive(Clone, Copy)]
struct Open {
    kind: usize,
    value: u32,
    /// 같은 줄에서 이어진 데까지 치면 이 번호까지 왔다. `1.` 꼴은 날짜(`3. 2.`)와 헷갈려 `value`는 그대로 둔다.
    reach: u32,
    shape: u32,
}

/// 한 곳(본문이나 칸 하나) 안의 항목 표지를 차례로 훑는다.
struct Track<'o> {
    open: Vec<Open>,
    levels: bool,
    /// 이미 알린 단계 짝(위, 아래).
    told: [[bool; KINDS]; KINDS],
    out: &'o mut Vec<Finding>,
}

impl Open {
    fn new(mark: Mark, shape: u32) -> Self {
        let value = if mark.kind == 0 { mark.value } else { mark.last };
        Self { kind: mark.kind, value, reach: mark.last, shape }
    }
}

impl Track<'_> {
    /// `later`는 같은 곳의 뒤 표지들(번호가 앞뒤로 맞는지 볼 때 쓴다).
    fn step(&mut self, para: usize, shape: u32, mark: Mark, later: &[(usize, Mark)]) {
        let Mark { kind, value, start, end, doubt, .. } = mark;
        let Some(p) = self.open.iter().rposition(|o| o.kind == kind) else {
            if !doubt && value == 1 {
                self.level(para, mark);
                self.open.push(Open::new(mark, shape));
            } else if !doubt && kind % 2 == 0 && kind != 6 && self.open.is_empty() {
                // 앞 문서에서 이어지는 번호일 수 있다. 여기서부터 잇는다.
                self.open.push(Open::new(mark, shape));
            }
            return;
        };
        let last = self.open[p];
        let want = last.value + 1;
        if doubt {
            if value == want || value == last.reach + 1 {
                self.open[p].reach = value;
            }
            return;
        }
        self.open.truncate(p + 1);
        let mut now = Open::new(mark, shape);
        let same = last.shape == shape;
        // 겹침(`2, 2`)과 두 칸까지의 건너뜀(`2, 4`)만 본다. 그 밖에는 다른 목록이 끼어든 것으로 본다.
        if same && value != last.reach + 1 && (value == last.value && value > 1 || value > want && value <= want + 2) {
            // 같은 단계의 다음 표지. 위 단계 표지가 먼저 나오면 이 목록은 끝난 것이다.
            let next = later
                .iter()
                .map(|(_, m)| m)
                .find(|m| m.kind == kind || self.open[..p].iter().any(|o| o.kind == m.kind))
                .filter(|m| m.kind == kind && !m.doubt)
                .map(|m| m.value);
            let sure = next == Some(want + 1);
            let (Some(w), Some(v), Some(l)) = (shown(kind, want), shown(kind, value), shown(kind, last.value)) else {
                return;
            };
            if value == last.value {
                let message = format!("‘{v}’ 항목이 두 번 나옵니다. ‘{w}’ 차례입니다.");
                self.out.push(Finding::new(Rule::Item, para, start..end, message, glyph(kind, want), sure));
            } else if sure {
                let message = format!("‘{l}’ 다음은 ‘{w}’ 차례입니다.");
                self.out.push(Finding::new(Rule::Item, para, start..end, message, glyph(kind, want), true));
            } else {
                let message = format!("‘{l}’ 다음에 ‘{v}’ 항목이 나옵니다. ‘{w}’ 항목이 빠졌는지 살펴보세요.");
                self.out.push(Finding::new(Rule::Item, para, start..end, message, None, false));
            }
            if sure {
                now = Open { value: want, reach: want, ..now };
            }
        }
        self.open[p] = now;
    }

    /// 새 단계가 시작할 때 바로 위 단계의 다음 차례인지 본다.
    fn level(&mut self, para: usize, mark: Mark) {
        let Some(up) = self.open.last().map(|o| o.kind) else { return };
        if !self.levels || mark.kind == up + 1 || self.told[up][mark.kind] {
            return;
        }
        self.told[up][mark.kind] = true;
        let (Some(u), Some(v)) = (shown(up, 1), shown(mark.kind, 1)) else { return };
        let message = match shown(up + 1, 1).filter(|_| up + 1 < KINDS) {
            Some(w) => format!("‘{u}’ 항목의 아래 단계는 ‘{w}’ 차례입니다. 지금은 ‘{v}’입니다."),
            None => return,
        };
        self.out.push(Finding::new(Rule::Item, para, mark.start..mark.end, message, None, false));
    }
}

/// `from`에서 항목 표지가 시작하는가.
pub(super) fn has_mark(line: &[char], from: usize) -> bool {
    mark_at(line, from).is_some()
}

/// 한 곳(본문 또는 표 칸)의 (문단 순번, 표지) 줄. 표지가 `None`이면 거기서 끊는다(자동 번호 문단·머리글·붙임 표시).
type Marks = Vec<(usize, Option<Mark>)>;

/// `official`이면(공문 틀) 본문의 단계 차례까지 본다.
pub(super) fn check(paras: &[Para], lines: &[Vec<char>], official: bool, out: &mut Vec<Finding>) {
    let mut places: Vec<(u32, Marks)> = Vec::new();
    let mut slot = std::collections::HashMap::new();
    for (i, (p, line)) in paras.iter().zip(lines).enumerate() {
        let at = *slot.entry(p.place).or_insert_with(|| {
            places.push((p.place, Vec::new()));
            places.len() - 1
        });
        let marks = &mut places[at].1;
        if p.auto || is_heading(line) {
            marks.push((i, None));
            continue;
        }
        if let Some(a) = attach_at(p, line) {
            marks.push((i, None));
            if let Some(m) = mark_at(line, a.body) {
                marks.push((i, Some(m)));
            }
            continue;
        }
        if let Some(m) = mark_at(line, 0) {
            marks.push((i, Some(m)));
        }
    }
    for (place, marks) in &places {
        let mut t =
            Track { open: Vec::new(), levels: official && *place == 0, told: [[false; KINDS]; KINDS], out: &mut *out };
        for run in marks.split(|(_, m)| m.is_none()) {
            let run: Vec<(usize, Mark)> = run.iter().filter_map(|(i, m)| m.map(|m| (*i, m))).collect();
            t.open.clear();
            for (k, (i, m)) in run.iter().enumerate() {
                t.step(*i, paras[*i].shape, *m, &run[k + 1..]);
            }
        }
    }
}
