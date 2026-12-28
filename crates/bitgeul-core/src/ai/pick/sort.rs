//! 갈래(날짜, 전화번호, 금액, 시각)의 꼴이 글에 있는지 본다. 표기 검사(`crate::check`)는 틀린 표기를 고치려고 엄하게 읽지만, 여기서는
//! 어느 문단인지만 알면 되므로 흔히 적는 꼴을 두루 받는다.

use crate::ai::mask;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Date,
    Phone,
    Money,
    Time,
}

const WEEK: &str = "월화수목금토일";

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Date, Sort::Phone, Sort::Money, Sort::Time];

    /// 요청에서 이 갈래를 가리키는 낱말.
    pub fn names(self) -> &'static [&'static str] {
        match self {
            Sort::Date => &["날짜", "일자"],
            Sort::Phone => &["전화번호"],
            Sort::Money => &["금액"],
            Sort::Time => &["시간", "시각"],
        }
    }

    /// 문서 글에 이 꼴이 있는가.
    pub fn has(self, text: &str) -> bool {
        if !text.bytes().any(|b| b.is_ascii_digit()) && !text.contains("일금") {
            return false;
        }
        if self == Sort::Phone {
            return mask::has_phone(text);
        }
        let c: Vec<char> = text.chars().collect();
        let starts = (0..c.len()).filter(|&i| c[i].is_ascii_digit() && (i == 0 || !c[i - 1].is_ascii_digit()));
        match self {
            Sort::Date => starts.into_iter().any(|i| date(&c, i)),
            Sort::Time => starts.into_iter().any(|i| time(&c, i)),
            Sort::Money => (text.contains("일금") && text.contains('원')) || starts.into_iter().any(|i| money(&c, i)),
            Sort::Phone => false,
        }
    }

    /// 요청이 이 갈래의 새 값을 적었는가. 문서에는 적지 않는 말(`다음 주`, `23일로`)도 받는다.
    pub fn asked(self, request: &str) -> bool {
        const SOON: [&str; 12] =
            ["요일", "다음 주", "다음주", "이번 주", "이번주", "다음 달", "다음달", "내일", "모레", "글피", "주말", "월말"];
        self.has(request)
            || (self == Sort::Date && (SOON.iter().any(|w| request.contains(w)) || digits_then(request, '일')))
    }
}

fn digits_then(text: &str, mark: char) -> bool {
    text.match_indices(mark).any(|(i, _)| text[..i].ends_with(|c: char| c.is_ascii_digit()))
}

fn skip(c: &[char], mut i: usize) -> usize {
    while c.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    i
}

/// `i`부터 이어진 숫자. (값, 자릿수, 그 뒤 자리)
fn number(c: &[char], i: usize) -> Option<(u32, usize, usize)> {
    let mut end = i;
    while c.get(end).is_some_and(|c| c.is_ascii_digit()) {
        end += 1;
    }
    let value: String = c.get(i..end)?.iter().collect();
    (1..=9).contains(&(end - i)).then(|| (value.parse().unwrap_or(0), end - i, end))
}

/// `(화)`·`(화요일)`로 이어지는가.
fn weekday(c: &[char], i: usize) -> bool {
    let i = skip(c, i);
    c.get(i) == Some(&'(') && c.get(skip(c, i + 1)).is_some_and(|d| WEEK.contains(*d))
}

/// `mark` 뒤의 월·일. 뒤에 점이나 숫자가 더 붙은 것(버전, 주소)은 아니다. (`일` 뒤 자리)
fn month_day(c: &[char], i: usize, mark: char) -> Option<usize> {
    let (m, _, i) = number(c, skip(c, i))?;
    let i = skip(c, i);
    if c.get(i) != Some(&mark) {
        return None;
    }
    let (d, _, end) = number(c, skip(c, i + 1))?;
    let more = c.get(end) == Some(&mark) && c.get(end + 1).is_some_and(|c| c.is_ascii_digit());
    ((1..=12).contains(&m) && (1..=31).contains(&d) && !more).then_some(end)
}

fn date(c: &[char], i: usize) -> bool {
    // `1.2.3`의 가운데부터 읽지 않는다.
    if i > 1 && matches!(c[i - 1], '.' | '-' | '/') && c[i - 2].is_ascii_digit() {
        return false;
    }
    let Some((n, len, e)) = number(c, i) else { return false };
    let at = skip(c, e);
    let Some(&mark) = c.get(at) else { return false };
    let year = len == 4 && (1900..2100).contains(&n);
    let month = (1..=12).contains(&n);
    match mark {
        '년' if year => number(c, skip(c, at + 1)).is_some_and(|(m, _, e)| (1..=12).contains(&m) && c.get(skip(c, e)) == Some(&'월')),
        '월' if month => number(c, skip(c, at + 1)).is_some_and(|(d, _, e)| (1..=31).contains(&d) && c.get(skip(c, e)) == Some(&'일')),
        '.' | '-' | '/' if year => month_day(c, at + 1, mark).is_some(),
        '.' if len == 2 && month_day(c, at + 1, '.').is_some_and(|e| c.get(e) == Some(&'.')) => true,
        // 해를 적지 않은 `12. 5.(토)`, `12/5(토)`. 요일이 없으면 항목 번호와 가를 수 없다.
        '.' if month => number(c, skip(c, at + 1)).is_some_and(|(d, _, e)| d <= 31 && c.get(e) == Some(&'.') && weekday(c, e + 1)),
        '/' if month => number(c, at + 1).is_some_and(|(d, _, e)| d <= 31 && weekday(c, e)),
        _ => false,
    }
}

fn time(c: &[char], i: usize) -> bool {
    let Some((h, _, e)) = number(c, i) else { return false };
    if h > 24 {
        return false;
    }
    if c.get(e) == Some(&':') {
        return number(c, e + 1).is_some_and(|(m, len, _)| len == 2 && m < 60);
    }
    let at = skip(c, e);
    // `3시간`, `12시도`는 시각이 아니다.
    const AFTER: [&str; 13] = ["까지", "부터", "에", "경", "쯤", "이", "은", "는", "로", "반", "와", "과", "정각"];
    c.get(at) == Some(&'시')
        && match c.get(at + 1) {
            None => true,
            Some(n) if !n.is_alphanumeric() => true,
            Some(_) => AFTER.iter().any(|w| w.chars().eq(c[at + 1..].iter().take(w.chars().count()).copied())),
        }
}

fn money(c: &[char], i: usize) -> bool {
    if i > 0 && matches!(c[i - 1], '₩' | '￦') {
        return true;
    }
    if i > 0 && c[i - 1] == ',' {
        return false;
    }
    // 세 자리마다 쉼표를 찍은 수.
    let (mut e, mut groups) = (i, 0);
    while let Some((_, len, end)) = number(c, e) {
        if groups > 0 && len != 3 {
            return false;
        }
        e = end;
        if c.get(e) != Some(&',') || !c.get(e + 1).is_some_and(|c| c.is_ascii_digit()) {
            break;
        }
        groups += 1;
        e += 1;
    }
    let mut at = skip(c, e);
    while c.get(at).is_some_and(|c| "십백천만억조".contains(*c)) {
        at = skip(c, at + 1);
    }
    match c.get(at) {
        Some('원') => !c.get(at + 1).is_some_and(|c| "칙본고장화소형래인부격".contains(*c)),
        // 표의 금액 칸은 `원`을 적지 않는다.
        Some(n) => groups > 0 && !n.is_alphanumeric(),
        None => groups > 0,
    }
}

/// 값으로 견줄 날짜나 시각. 사람은 `12월 15일`이라 적고 공문에는 `2026. 12. 15.(화)`라고 적혀 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// 해는 적었을 때만.
    Day(Option<u32>, u32, u32),
    /// 24시로 센 시와 분. 거짓이면 오전인지 오후인지 적지 않았다.
    Clock(u32, u32, bool),
}

impl Moment {
    /// 글이 통째로 날짜나 시각 하나인가.
    pub fn of(text: &str) -> Option<Moment> {
        let c: Vec<char> = text.trim().chars().collect();
        let i = c.iter().position(char::is_ascii_digit)?;
        let head: String = c[..i].iter().collect();
        if head.trim().is_empty() {
            if let Some((day, end)) = day(&c, i, true) {
                let end = skip(&c, end);
                return (c[end..].iter().all(|c| matches!(c, '.' | ' ')) || weekday_only(&c[end..])).then_some(day);
            }
        } else if half(&head).is_none_or(|(_, whole)| !whole) {
            return None;
        }
        let (clock, end) = clock(&c, i)?;
        c[end..].iter().all(|c| c.is_whitespace()).then_some(clock)
    }

    /// 문서 글에 같은 날짜나 시각이 있는가.
    pub fn is_in(self, text: &str) -> bool {
        let c: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < c.len() {
            if !c[i].is_ascii_digit() {
                i += 1;
                continue;
            }
            if let Some((found, end)) = day(&c, i, false) {
                if self.same(found) {
                    return true;
                }
                i = end;
                continue;
            }
            if clock(&c, i).is_some_and(|(found, _)| self.same(found)) {
                return true;
            }
            while c.get(i).is_some_and(char::is_ascii_digit) {
                i += 1;
            }
        }
        false
    }

    fn same(self, other: Moment) -> bool {
        match (self, other) {
            (Moment::Day(y, m, d), Moment::Day(y2, m2, d2)) => (m, d) == (m2, d2) && (y.is_none() || y2.is_none() || y == y2),
            (Moment::Clock(h, m, sure), Moment::Clock(h2, m2, sure2)) => m == m2 && (h == h2 || (!(sure && sure2) && h % 12 == h2 % 12)),
            _ => false,
        }
    }
}

fn weekday_only(c: &[char]) -> bool {
    weekday(c, 0) && c.last() == Some(&')')
}

/// `i`에서 시작하는 날짜와 그 뒤 자리. `loose`면 해도 요일도 없는 `12. 15.`를 받는다(문서에서는 항목 번호와 가를 수 없다).
fn day(c: &[char], i: usize, loose: bool) -> Option<(Moment, usize)> {
    let (n, len, e) = number(c, i)?;
    let at = skip(c, e);
    let mark = *c.get(at)?;
    let year = (len == 4 && (1900..2100).contains(&n)).then_some(n);
    // `월`·`일`이나 같은 부호로 이어지는 수.
    let then = |i: usize, end: char| number(c, skip(c, i)).map(|(n, _, e)| (n, skip(c, e))).filter(|(_, e)| c.get(*e) == Some(&end)).map(|(n, e)| (n, e + 1));
    let made = |y, m, d, e| ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some((Moment::Day(y, m, d), e));
    match mark {
        '년' if year.is_some() => {
            let (m, e) = then(at + 1, '월')?;
            let (d, e) = then(e, '일')?;
            made(year, m, d, e)
        }
        '월' => {
            let (d, e) = then(at + 1, '일')?;
            made(None, n, d, e)
        }
        '.' | '-' | '/' if year.is_some() => {
            let (m, e) = then(at + 1, mark)?;
            let (d, _, e) = number(c, skip(c, e))?;
            made(year, m, d, if c.get(e) == Some(&'.') { e + 1 } else { e })
        }
        '.' if len == 2 && month_day(c, at + 1, '.').is_some_and(|e| c.get(e) == Some(&'.')) => {
            let (m, e) = then(at + 1, '.')?;
            let (d, e) = then(e, '.')?;
            made(Some(2000 + n), m, d, e)
        }
        '.' => {
            let (d, e) = then(at + 1, '.')?;
            (loose || weekday(c, e)).then(|| made(None, n, d, e)).flatten()
        }
        '/' => {
            let (d, _, e) = number(c, at + 1)?;
            (loose || weekday(c, e)).then(|| made(None, n, d, e)).flatten()
        }
        _ => None,
    }
}

/// 앞에 적은 오전·오후. (오후인가, 그 말뿐인가)
fn half(before: &str) -> Option<(bool, bool)> {
    const MARKS: [(&str, bool); 7] = [("오전", false), ("오후", true), ("새벽", false), ("아침", false), ("낮", true), ("저녁", true), ("밤", true)];
    let before = before.trim_end();
    MARKS.iter().find(|(w, _)| before.ends_with(w)).map(|(w, late)| (*late, before.len() == w.len()))
}

/// `i`에서 시작하는 시각과 그 뒤 자리.
fn clock(c: &[char], i: usize) -> Option<(Moment, usize)> {
    if !time(c, i) {
        return None;
    }
    let (h, len, e) = number(c, i)?;
    let from = i.saturating_sub(4);
    let late = half(&c[from..i].iter().collect::<String>()).map(|(late, _)| late);
    let colon = c.get(e) == Some(&':');
    let (m, end) = if colon {
        let (m, _, e) = number(c, e + 1)?;
        (m, e)
    } else {
        let after = skip(c, e) + 1;
        match number(c, skip(c, after)) {
            Some((m, _, e)) if m < 60 && c.get(skip(c, e)) == Some(&'분') => (m, skip(c, e) + 1),
            _ if c.get(skip(c, after)) == Some(&'반') => (30, skip(c, after) + 1),
            _ => (0, after),
        }
    };
    let hour = match late {
        Some(true) if h < 12 => h + 12,
        Some(false) if h == 12 => 0,
        _ => h,
    };
    Some((Moment::Clock(hour, m, late.is_some() || h > 12 || h == 0 || (colon && len == 2)), end))
}

/// 문단이 날짜로 시작하는가(`3. 5.(토) 행사`의 `3.`은 글머리 번호가 아니다).
pub fn starts_with_day(text: &str) -> bool {
    let c: Vec<char> = text.trim_start().chars().collect();
    c.first().is_some_and(char::is_ascii_digit) && day(&c, 0, false).is_some()
}
