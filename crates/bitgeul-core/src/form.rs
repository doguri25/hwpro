//! 양식 채우기(`/채우기`): 빈칸의 이름을 정하고, 붙여 넣은 자료에서 그 이름의 값을 찾는다. 통신도 문서도 모르는 순수 함수만 둔다.
//!
//! - 빈칸은 셋이다: 이름표가 있는 빈 칸, 빈 누름틀, "성명:"처럼 쌍점으로 끝난 글의 뒤.
//! - 규칙은 이름이 글자까지 맞을 때만 채운다(빈칸과 기호, 괄호 안 설명은 빼고 견준다. 흔히 섞어 쓰는 몇 가지 이름만 같은 말로 본다).
//!   같은 이름이 여러 곳인데 값이 하나면 어느 곳인지 모르므로 채우지 않는다. 짐작은 하지 않는다: 나머지는 사람이 시켰을 때 AI가 찾는다
//!   (`crate::ai::fill`).
//! - 자료의 꼴: `이름: 값`(한 줄에 쉼표로 여럿이어도 된다), `이름<탭>값`, 머리줄이 있는 표(표에서 복사한 것). `이름:`만 있는 줄은 그 아래의 글을
//!   값으로 본다.

use serde::{Deserialize, Serialize};

use crate::protocol::TextPos;

/// 한 문서에서 보는 빈칸의 수.
pub const MAX_BLANKS: usize = 300;
/// 자료 길이의 한도(글자 수).
pub const MAX_TEXT: usize = 20_000;
/// 값 하나의 길이 한도(글자 수). 넘으면 채우지 않는다.
pub const MAX_VALUE: usize = 2_000;
/// 이름표로 보는 글의 길이(글자 수). 이보다 길면 이름이 아니라 내용이다.
const MAX_NAME: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlankKind {
    /// 빈 표 칸.
    Cell,
    /// 빈 누름틀.
    Slot,
    /// 쌍점으로 끝난 글의 뒤.
    Tail,
}

/// 채울 곳 하나. 값은 `at`에 넣는다(`pad`면 앞에 빈칸 하나를 붙여).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormBlank {
    pub at: TextPos,
    pub kind: BlankKind,
    /// 이름표들. 앞의 것이 더 가깝다. 비지 않는다.
    pub names: Vec<String>,
    pub pad: bool,
}

/// 찾은 값 하나. `blank`는 [`FormSheet::blanks`]의 차례.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormFill {
    pub blank: u32,
    pub value: String,
    /// 자료에 적힌 그대로다. AI가 고쳐 적은 것은 거짓이고, 화면은 골라 두지 않는다.
    pub sure: bool,
}

/// `form_read`의 답.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormSheet {
    pub doc_id: String,
    pub revision: u64,
    /// 문서 차례.
    pub blanks: Vec<FormBlank>,
    /// 잠겨서 뺀 빈칸의 수.
    pub locked: u32,
    /// 규칙이 자료에서 찾은 값(빈칸 차례).
    pub fills: Vec<FormFill>,
    /// 이름은 맞지만 곳과 값의 수가 달라 고르지 못한 이름.
    pub unclear: Vec<String>,
    /// 자료에 있으나 문서에 그 이름의 빈칸이 없는 이름.
    pub spare: Vec<String>,
    /// 붙여 넣은 표의 값 가운데 목록의 줄이 모자라 넣지 못한 수.
    pub over: u32,
}

/// `ai_fill`의 답.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormFilled {
    pub doc_id: String,
    pub revision: u64,
    pub fills: Vec<FormFill>,
    /// 더 필요한 것(AI가 적은 말). 없으면 빈 글.
    pub note: String,
    /// 자료와 맞지 않아 버린 값의 수.
    pub dropped: u32,
}

impl std::fmt::Debug for FormFilled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormFilled").field("fills", &self.fills).field("dropped", &self.dropped).finish()
    }
}

/// 글 내용은 `Debug`에 싣지 않는다.
impl std::fmt::Debug for FormBlank {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormBlank").field("at", &self.at).field("kind", &self.kind).field("names", &self.names.len()).finish()
    }
}

impl std::fmt::Debug for FormFill {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormFill").field("blank", &self.blank).field("chars", &self.value.chars().count()).field("sure", &self.sure).finish()
    }
}

impl std::fmt::Debug for FormSheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormSheet").field("revision", &self.revision).field("blanks", &self.blanks.len()).field("fills", &self.fills.len()).finish()
    }
}

// ---- 빈칸의 이름 ----

/// 표의 칸 하나. `text`는 문단들을 빈칸으로 이은 글이고, 비었으면 빈 글이다.
#[derive(Clone)]
pub struct GridCell {
    pub row: u32,
    pub col: u32,
    pub rows: u32,
    pub cols: u32,
    pub text: String,
    /// 바탕색을 견줄 수. 칠하지 않았으면 0.
    pub shade: u32,
}

impl GridCell {
    fn meets_row(&self, o: &GridCell) -> bool {
        self.row < o.row + o.rows && o.row < self.row + self.rows
    }
    fn covers_col(&self, o: &GridCell) -> bool {
        self.col <= o.col && o.col + o.cols <= self.col + self.cols
    }
    fn is_name(&self) -> bool {
        is_name(&self.text)
    }
    /// 이름표로 적을 글.
    pub fn name(&self) -> String {
        self.text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

fn is_name(text: &str) -> bool {
    text.chars().any(char::is_alphabetic) && text.chars().count() <= MAX_NAME
}

/// 뜻이 없는 머리글. 이름으로 쓰지 않는다.
const VAGUE: [&str; 12] = ["내용", "비고", "세부내용", "작성내용", "기재내용", "기재란", "작성란", "값", "답변", "입력", "기타", "구분"];

/// 빈 칸 `i`의 이름표인 칸들(`cells`의 차례). 알 수 없으면 빈 목록이고, 그런 칸은 채울 곳으로 치지 않는다(꾸밈 칸, 결재란의 도장 자리 따위도 이름이 있으면 든다).
///
/// - 바로 왼쪽 칸이 이름이면 그것이다(`성명 | 빈칸 | 연락처 | 빈칸`).
/// - 머리줄이 있는 표에서 줄이 비었으면 머리글과 줄의 이름을 함께 쓴다(`시간 | 월 | 화` 아래의 `1교시 | 빈칸 | 빈칸`).
/// - 둘 다 아니면 바로 위 칸이다(`신청 사유` 아래의 넓은 빈 칸).
pub fn names(cells: &[GridCell], i: usize) -> Vec<usize> {
    let me = &cells[i];
    let row: Vec<&GridCell> = cells.iter().filter(|c| c.meets_row(me)).collect();
    let left = row.iter().find(|c| c.col + c.cols == me.col && c.is_name()).copied();
    // 줄의 나머지가 비어 있어야 목록이나 격자의 줄이다.
    let open = row.iter().all(|c| c.col == 0 || c.text.is_empty());
    let head = if open { head_of(cells, me) } else { None };
    let mut out: Vec<&GridCell> = Vec::new();
    if let Some(head) = head {
        // 줄의 이름: 맨 앞 칸. 번호뿐이면 머리글 뒤에, 이름이면 앞에 둔다.
        let first = row.iter().find(|c| c.col == 0 && me.col > 0 && !c.text.is_empty()).copied();
        match first {
            Some(f) if f.is_name() => {
                out.push(f);
                if !VAGUE.contains(&key(&head.text).as_str()) {
                    out.push(head);
                }
            }
            Some(f) => out.extend([head, f]),
            None => out.push(head),
        }
    } else if let Some(left) = left {
        out.push(left);
    } else {
        let above = cells.iter().find(|c| c.row + c.rows == me.row && c.col == me.col && c.cols == me.cols && c.is_name());
        out.extend(above);
    }
    out.into_iter().filter_map(|c| cells.iter().position(|o| std::ptr::eq(o, c))).collect()
}

/// `me`가 든 열의 머리글. 머리줄은 칸이 셋 이상이거나 바탕이 칠해졌고, 모두 글이 있고, 바탕이 같은 맨 위 줄이다(머리줄이 두 줄이면 아래의 것).
fn head_of<'a>(cells: &'a [GridCell], me: &GridCell) -> Option<&'a GridCell> {
    let is_head = |r: u32| {
        let mut row = cells.iter().filter(|c| c.row <= r && r < c.row + c.rows).peekable();
        let shade = row.peek()?.shade;
        let (mut n, mut ok) = (0, true);
        for c in row {
            n += 1;
            ok &= c.is_name() && c.shade == shade;
        }
        Some(ok && n >= 2 && (n >= 3 || shade != 0))
    };
    // 표 위에 제목 줄(칸 하나)이 있을 수 있다.
    let top = (0..me.row).find(|&r| cells.iter().filter(|c| c.row <= r && r < c.row + c.rows).count() >= 2)?;
    let mut last = None;
    for r in top..me.row {
        if is_head(r) != Some(true) {
            break;
        }
        last = cells.iter().find(|c| c.row <= r && r < c.row + c.rows && c.covers_col(me)).or(last);
    }
    last
}

/// 쌍점으로 끝난 글이면 그 이름과, 값을 넣을 자리(글자 순번), 쌍점 뒤에 빈칸이 이미 있는가. 문장("다음과 같이 안내합니다:")은 이름이 아니다.
pub fn tail(text: &str) -> Option<(String, u32, bool)> {
    let body = text.trim_end();
    let name = body.strip_suffix([':', '：'])?;
    // 한 줄에 둘을 적은 것("학년:   반:")은 어느 것의 뒤인지 하나로 정할 수 없다.
    if name.contains([':', '：']) {
        return None;
    }
    let name = strip_mark(name).trim();
    let short = is_name(name) && name.chars().count() <= 20 && !name.ends_with(['다', '요', '오']);
    // 쌍점 뒤에 빈칸이 이미 있으면 하나를 남기고 그 뒤에 넣는다.
    let spaced = text.len() > body.len();
    short.then(|| (name.split_whitespace().collect::<Vec<_>>().join(" "), body.chars().count() as u32 + u32::from(spaced), spaced))
}

// ---- 자료 읽기 ----

/// 견줄 이름: 빈칸과 기호를 빼고 소문자로. 섞어 쓰는 이름은 하나로.
pub fn key(name: &str) -> String {
    let k: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    const SAME: [&[&str]; 9] = [
        &["성명", "이름", "성함"],
        &["연락처", "전화번호", "전화", "휴대전화", "휴대폰", "휴대전화번호", "휴대폰번호", "핸드폰", "핸드폰번호"],
        &["전자우편", "이메일", "메일", "이메일주소", "메일주소", "전자우편주소", "email"],
        &["학교명", "학교", "소속학교", "소속학교명"],
        &["기관명", "기관", "소속기관", "소속기관명"],
        &["생년월일", "생일"],
        &["직위", "직급"],
        &["장소", "곳"],
        &["신청일", "신청일자", "신청날짜"],
    ];
    SAME.iter().find(|g| g.contains(&k.as_str())).map_or(k, |g| g[0].to_owned())
}

/// 괄호 안 설명을 뺀 이름("연락처(휴대폰)" → "연락처").
fn bare(name: &str) -> String {
    let (mut out, mut depth) = (String::new(), 0u32);
    for c in name.chars() {
        match c {
            '(' | '（' | '[' => depth += 1,
            ')' | '）' | ']' => depth = depth.saturating_sub(1),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// 자료에서 읽은 것.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Material {
    /// 이름과 값.
    pub pairs: Vec<(String, String)>,
    /// 표에서 복사한 것.
    pub tables: Vec<Pasted>,
}

/// 붙여 넣은 표. 두 가지로 읽어 두고, 문서의 빈칸을 보고 고른다([`fill`]).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pasted {
    /// 이름과 값이 번갈아 놓인 표로 읽은 것("성명 | 홍길동 | 연락처 | 010…").
    pub pairs: Vec<(String, String)>,
    /// 머리줄이 있는 표로 읽은 열: 이름과 줄마다의 값(빈 값도 자리를 지킨다).
    pub columns: Vec<(String, Vec<String>)>,
}

/// 줄 앞의 글머리표와 번호를 뗀다.
fn strip_mark(line: &str) -> &str {
    let t = line.trim_start_matches(|c: char| c.is_whitespace() || "-·•ㆍ*○●□■▶▷◦※".contains(c));
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    match t[digits..].chars().next() {
        Some('.' | ')') if (1..=2).contains(&digits) => t[digits + 1..].trim_start(),
        _ => t,
    }
}

/// `이름: 값` 하나. 시각("10:30")과 주소("https:")는 아니다.
fn pair(s: &str) -> Option<(&str, &str)> {
    let s = strip_mark(s);
    let at = s.find([':', '：', '='])?;
    let sign = s[at..].chars().next()?.len_utf8();
    if s[..at].ends_with(|c: char| c.is_ascii_digit()) && s[at + sign..].starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let (name, value) = (s[..at].trim(), s[at + sign..].trim());
    (is_name(name) && !value.starts_with("//")).then_some((name, value))
}

pub fn read(text: &str) -> Material {
    // 워드의 줄 바꿈(U+000B) 같은 것은 문서에 넣을 수 없다. 넣을 값에 하나라도 남으면 모두 거절된다.
    let text: String = text.chars().map(|c| if (c.is_control() && !matches!(c, '\n' | '\r' | '\t')) || c == '\u{FFFC}' { ' ' } else { c }).collect();
    let mut m = Material::default();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        if line.contains('\t') {
            // 표에서 복사한 줄이 이어진 것.
            let mut rows = vec![line.split('\t').map(str::trim).collect::<Vec<_>>()];
            while i < lines.len() && lines[i].contains('\t') {
                rows.push(lines[i].split('\t').map(str::trim).collect());
                i += 1;
            }
            m.tables.push(table(&rows));
            continue;
        }
        let parts: Vec<&str> = line.split([',', ';', '，']).collect();
        let many: Vec<_> = parts.iter().filter_map(|p| pair(p)).filter(|(_, v)| !v.is_empty()).collect();
        if parts.len() > 1 && many.len() == parts.len() {
            m.pairs.extend(many.into_iter().map(|(n, v)| (n.to_owned(), v.to_owned())));
            continue;
        }
        let Some((name, value)) = pair(line) else { continue };
        let mut value = value.to_owned();
        if value.is_empty() {
            // `이름:`만 있는 줄: 빈 줄이나 다음 이름까지가 값이다.
            while i < lines.len() && !lines[i].trim().is_empty() && !lines[i].contains('\t') && pair(lines[i]).is_none() {
                value.push_str(if value.is_empty() { "" } else { " " });
                value.push_str(lines[i].trim());
                i += 1;
            }
        }
        if !value.is_empty() {
            m.pairs.push((name.to_owned(), value));
        }
    }
    m
}

fn table(rows: &[Vec<&str>]) -> Pasted {
    let mut t = Pasted::default();
    for r in rows.iter().filter(|r| r.len() % 2 == 0) {
        for p in r.chunks(2).filter(|p| is_name(p[0]) && !p[1].is_empty()) {
            t.pairs.push((p[0].trim_end_matches([':', '：']).trim().to_owned(), p[1].to_owned()));
        }
    }
    if rows.len() >= 2 && rows[0].iter().all(|c| is_name(c)) {
        for (c, name) in rows[0].iter().enumerate() {
            t.columns.push(((*name).to_owned(), rows[1..].iter().map(|r| r.get(c).copied().unwrap_or("").to_owned()).collect()));
        }
    }
    t
}

/// 규칙이 찾은 것.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Matched {
    pub fills: Vec<FormFill>,
    pub unclear: Vec<String>,
    pub spare: Vec<String>,
    pub over: u32,
}

/// 두 칸이 한 표에 있다.
fn same_table(a: &TextPos, b: &TextPos) -> bool {
    let table = |p: &TextPos| {
        let mut p = p.clone();
        let last = p.cell.pop().map(|s| s.control);
        (p.section, p.para, p.cell, last)
    };
    table(a) == table(b)
}

/// 이름이 맞는 값을 찾는다.
pub fn fill(blanks: &[FormBlank], m: &Material) -> Matched {
    let mut out = Matched::default();
    let mut value: Vec<Option<String>> = vec![None; blanks.len()];
    let numbered = |b: &FormBlank| b.names.len() == 2 && !is_name(&b.names[1]);
    // 이름 하나로 가리킬 수 있는 빈칸의 이름들. 줄 이름과 머리글이 함께 있어야 뜻이 정해지는 칸은 둘을 이은 이름만 받는다.
    let keys: Vec<Vec<String>> = blanks
        .iter()
        .map(|b| match b.names.as_slice() {
            [one] => vec![key(one), key(&bare(one))],
            [head, _] if numbered(b) => vec![key(head), key(&bare(head))],
            [a, b, ..] => vec![key(&format!("{a}{b}")), key(&format!("{b}{a}"))],
            [] => Vec::new(),
        })
        .collect();
    let at = |k: &str| (0..blanks.len()).filter(|&i| keys[i].iter().any(|x| x == k && !x.is_empty())).collect::<Vec<_>>();
    // 머리글의 절반이 넘게 문서의 빈칸 이름이면 목록이고, 아니면 이름과 값이 번갈아 놓인 표다.
    let is_list = |t: &Pasted| t.columns.iter().filter(|(n, _)| !at(&key(&bare(n))).is_empty()).count() * 2 > t.columns.len();
    let (lists, others): (Vec<&Pasted>, Vec<&Pasted>) = m.tables.iter().partition(|t| is_list(t));
    let pairs: Vec<&(String, String)> = m.pairs.iter().chain(others.iter().flat_map(|t| &t.pairs)).collect();
    // 머리줄이 있는 표: 한 표에서 같은 머리글 아래의 빈칸을 위에서부터. 여러 줄이면 목록(그 머리글의 빈칸이 둘 이상인 표)에만 넣는다.
    for (name, column) in lists.iter().flat_map(|t| &t.columns) {
        let k = key(&bare(name));
        let mut lists: Vec<Vec<usize>> = Vec::new();
        for i in at(&k).into_iter().filter(|&i| blanks[i].kind == BlankKind::Cell) {
            match lists.iter_mut().find(|l| same_table(&blanks[l[0]].at, &blanks[i].at)) {
                Some(l) => l.push(i),
                None => lists.push(vec![i]),
            }
        }
        if column.len() > 1 {
            lists.retain(|l| l.len() > 1);
        }
        let [list] = lists.as_slice() else { continue };
        for (i, v) in list.iter().zip(column).filter(|(_, v)| !v.is_empty()) {
            value[*i].get_or_insert_with(|| v.clone());
        }
        out.over += column.iter().skip(list.len()).filter(|v| !v.is_empty()).count() as u32;
    }
    let mut seen: Vec<String> = Vec::new();
    for (name, _) in &pairs {
        let k = { let k = key(name); if at(&k).is_empty() { key(&bare(name)) } else { k } };
        if k.is_empty() || seen.contains(&k) {
            continue;
        }
        seen.push(k.clone());
        let mut values: Vec<&String> = pairs.iter().filter(|(n, _)| key(n) == k || key(&bare(n)) == k).map(|(_, v)| v).collect();
        // `이름: 값`은 칸 하나의 값이다: 목록의 줄보다 홀로 있는 칸이 먼저다.
        let mut places = at(&k);
        if places.iter().any(|&i| !numbered(&blanks[i])) {
            places.retain(|&i| !numbered(&blanks[i]));
        }
        if places.len() == 1 {
            values.dedup();
        }
        if places.is_empty() {
            out.spare.push(name.clone());
        } else if places.len() == values.len() {
            for (i, v) in places.into_iter().zip(values) {
                value[i].get_or_insert_with(|| v.clone());
            }
        } else {
            out.unclear.push(name.clone());
        }
    }
    let kept = value.into_iter().zip(0u32..).filter_map(|(v, blank)| v.map(|value| FormFill { blank, value, sure: true }));
    out.fills = kept.filter(|f| f.value.chars().count() <= MAX_VALUE).collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `성명|_|연락처|_` 꼴의 줄들로 표를 짠다. `_`는 빈 칸, `#`로 시작하면 바탕을 칠한 칸.
    fn grid(rows: &[&str]) -> Vec<GridCell> {
        let mut out = Vec::new();
        for (row, line) in (0u32..).zip(rows) {
            for (col, t) in (0u32..).zip(line.split('|')) {
                let (shade, t) = t.strip_prefix('#').map_or((0, t), |t| (7, t));
                out.push(GridCell { row, col, rows: 1, cols: 1, text: if t == "_" { String::new() } else { t.into() }, shade });
            }
        }
        out
    }

    fn blanks_of(rows: &[&str]) -> Vec<Vec<String>> {
        let g = grid(rows);
        (0..g.len()).filter(|&i| g[i].text.is_empty()).map(|i| names(&g, i).into_iter().map(|k| g[k].name()).collect()).collect()
    }

    fn cell(names: &[&str]) -> FormBlank {
        let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
        FormBlank { at, kind: BlankKind::Cell, names: names.iter().map(|s| (*s).to_owned()).collect(), pad: false }
    }

    fn got(blanks: &[FormBlank], text: &str) -> (Vec<(u32, String)>, Vec<String>, Vec<String>) {
        let m = fill(blanks, &read(text));
        (m.fills.into_iter().map(|f| (f.blank, f.value)).collect(), m.unclear, m.spare)
    }

    #[test]
    fn a_blank_is_named_by_the_cell_on_its_left() {
        assert_eq!(blanks_of(&["성명|_|연락처|_", "소속|_|직위|_"]), [["성명"], ["연락처"], ["소속"], ["직위"]]);
        // 위 줄이 이미 찼어도 머리줄로 보지 않는다.
        assert_eq!(blanks_of(&["과정명|인공지능 연수|기간|사흘", "성명|_|연락처|_"]), [["성명"], ["연락처"]]);
        assert_eq!(blanks_of(&["#주제|지구", "#까닭|_"]), [["까닭"]]);
    }

    #[test]
    fn a_grid_uses_the_row_and_the_head() {
        assert_eq!(blanks_of(&["시간|월|화", "1교시|_|_"]), [["1교시", "월"], ["1교시", "화"]]);
        assert_eq!(blanks_of(&["연번|성명|연락처", "1|_|_", "2|_|_"]), [["성명", "1"], ["연락처", "1"], ["성명", "2"], ["연락처", "2"]]);
        assert_eq!(blanks_of(&["성명|학년|반", "_|_|_"]), [["성명"], ["학년"], ["반"]]);
        // 뜻이 없는 머리글은 이름에 넣지 않는다.
        assert_eq!(blanks_of(&["#구분|#내용", "사업 목적|_"]), [["사업 목적"]]);
    }

    #[test]
    fn a_wide_blank_is_named_by_the_cell_above() {
        assert_eq!(blanks_of(&["신청 사유", "_"]), [["신청 사유"]]);
        assert_eq!(blanks_of(&["_|_"]), [Vec::<String>::new(), Vec::new()], "이름을 모르는 칸은 채울 곳이 아니다");
    }

    #[test]
    fn text_that_ends_with_a_colon_is_a_blank() {
        assert_eq!(tail("성명:"), Some(("성명".into(), 3, false)));
        assert_eq!(tail(" 1. 신 청 일 :  "), Some(("신 청 일".into(), 12, true)));
        for no in ["다음과 같이 안내합니다:", "학년:   반:", "성명: 홍길동", ":", "2026:"] {
            assert_eq!(tail(no), None, "{no}");
        }
    }

    #[test]
    fn material_is_read_as_pairs_and_tables() {
        let m = read("- 성명: 홍길동\n2) 연락처 : 010-1234-5678\n시작 10:30\nhttps://a.kr\n학년: 3, 반: 2\n장소: 강당, 2층\n목적:\n  친구를 이해하고\n서로 돕는다.\n\n끝");
        let pairs: Vec<_> = m.pairs.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
        let want = [("성명", "홍길동"), ("연락처", "010-1234-5678"), ("학년", "3"), ("반", "2"), ("장소", "강당, 2층"), ("목적", "친구를 이해하고 서로 돕는다.")];
        assert_eq!(pairs, want);
        let m = read("성명\t학년\n가온\t3\n나린\t\n");
        assert_eq!(m.tables[0].columns, [("성명".into(), vec!["가온".into(), "나린".into()]), ("학년".into(), vec!["3".into(), String::new()])]);
    }

    #[test]
    fn only_exact_names_are_filled() {
        let b = [cell(&["성 명"]), cell(&["연락처(휴대폰)"]), cell(&["학교명"]), cell(&["신청 사유"])];
        let (fills, unclear, spare) = got(&b, "이름: 홍길동\n전화번호: 010-1234-5678\n학교: 푸른초\n학년: 3\n사유: 배우고 싶어서");
        assert_eq!(fills, [(0, "홍길동".into()), (1, "010-1234-5678".into()), (2, "푸른초".into())]);
        assert_eq!((unclear, spare), (vec![], vec!["학년".to_owned(), "사유".to_owned()]), "'사유'를 '신청 사유'라고 짐작하지 않는다");
    }

    #[test]
    fn the_same_name_twice_needs_as_many_values() {
        let b = [cell(&["성명"]), cell(&["관계"]), cell(&["성명"])];
        assert_eq!(got(&b, "성명: 가온\n관계: 보호자"), (vec![(1, "보호자".into())], vec!["성명".into()], vec![]));
        assert_eq!(got(&b, "성명: 가온\n이름: 나린").0, [(0, "가온".into()), (2, "나린".into())]);
        assert_eq!(got(&b[..1], "성명: 가온\n성명: 나린"), (vec![], vec!["성명".into()], vec![]));
    }

    #[test]
    fn a_pasted_table_fills_the_list_from_the_top() {
        let b: Vec<_> = ["1", "2", "3"].iter().flat_map(|n| [cell(&["성명", n]), cell(&["학년", n])]).collect();
        let (fills, unclear, spare) = got(&b, "이름\t학년\t반\n가온\t3\t1\n나린\t\t2");
        assert_eq!(fills, [(0, "가온".into()), (1, "3".into()), (2, "나린".into())]);
        assert_eq!((unclear.len(), spare.len()), (0, 0));
        // 목록 밖에 홀로 있는 같은 이름의 칸에는 넣지 않고, `이름: 값`은 거기에만 넣는다.
        let mut alone = vec![cell(&["성명"])];
        alone[0].at.para = 9;
        alone.extend(b);
        let (fills, unclear, _) = got(&alone, "성명: 다솜\n\n이름\t학년\n가온\t3\n나린\t4\n라온\t5\n마루\t6");
        let want = [(0, "다솜"), (1, "가온"), (2, "3"), (3, "나린"), (4, "4"), (5, "라온"), (6, "5")];
        assert_eq!((fills, unclear.len()), (want.map(|(i, v)| (i, v.to_owned())).to_vec(), 0));
        assert_eq!(fill(&alone, &read("이름\t학년\n가온\t3\n나린\t4\n라온\t5\n마루\t6")).over, 2, "넷째 줄의 두 값은 들어갈 곳이 없다");
        // 이름과 값이 번갈아 놓인 표.
        let two = [cell(&["성명"]), cell(&["소속"])];
        assert_eq!(got(&two, "성명\t홍길동\n소속\t새봄초"), (vec![(0, "홍길동".into()), (1, "새봄초".into())], vec![], vec![]));
        // 격자의 칸은 줄 이름과 머리글을 함께 적어야 채운다.
        let g = [cell(&["1교시", "월"]), cell(&["1교시", "화"])];
        assert_eq!(got(&g, "월: 국어\n1교시 화: 수학").0, [(1, "수학".into())]);
    }
}
