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
