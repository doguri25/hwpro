//! 가림: 보내기 전에 개인정보를 자리표로 바꾸고, 답을 받은 뒤 되돌린다(기술문서 "가림 규칙").
//!
//! | 대상 | 찾는 방법 | 자리표 |
//! |---|---|---|
//! | 주민등록번호 | `숫자6-숫자7`이고 검증 숫자가 맞는 것 | `〔주민1〕` |
//! | 전화번호 | 휴대전화(010 등)·지역 번호(02, 031…)·070·050x·대표 번호(15xx·16xx·18xx)를 `-` 또는 `.`로 이은 꼴, 붙여 쓴 휴대전화 10~11자리 | `〔전화1〕` |
//! | 계좌번호 | 붙임표로 이은 숫자 묶음(둘 이상), 숫자 합 10~14자리 | `〔계좌1〕` |
//! | 전자우편 | `이름@도메인.최상위` | `〔메일1〕` |
//!
//! - 같은 값은 같은 자리표로 바꾼다. 대응표([`Mapping`])는 메모리에만 두고 `Debug`에도 값을 보이지 않는다.
//! - 원문에 이미 자리표 꼴 글(`〔주민1〕` 따위)이 있으면 그 번호는 건너뛰고(겹치지 않게), 되돌릴 때도 그 글은 그대로 둔다.
//! - 답에 **보낸 적 없는 자리표**가 있으면 [`unmask`]가 `Err`를 준다 → 그 변경을 버린다(지어낸 값이 문서에 들어가지 않게).
//! - 숫자 앞뒤에 영문자·숫자가 붙어 있으면 다른 낱말의 일부로 보고 가리지 않는다.

/// 가린 값의 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Rrn,
    Phone,
    Account,
    Email,
}

impl Kind {
    fn tag(self) -> &'static str {
        match self {
            Kind::Rrn => "주민",
            Kind::Phone => "전화",
            Kind::Account => "계좌",
            Kind::Email => "메일",
        }
    }
}

const TAGS: [&str; 4] = ["주민", "전화", "계좌", "메일"];

/// 자리표 ↔ 원래 값. 값은 `Debug`에 나오지 않는다.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Mapping {
    pairs: Vec<(String, String)>,
    /// 원문에 글자 그대로 있던 자리표 꼴 글.
    reserved: Vec<String>,
}

impl std::fmt::Debug for Mapping {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mapping").field("masked", &self.pairs.len()).finish()
    }
}

impl Mapping {
    /// 가린 값의 수.
    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    fn get(&self, placeholder: &str) -> Option<&str> {
        self.pairs.iter().find(|(p, _)| p == placeholder).map(|(_, v)| v.as_str())
    }

    fn placeholder_for(&mut self, kind: Kind, value: &str, counters: &mut [u32; 4]) -> String {
        if let Some((p, _)) = self.pairs.iter().find(|(p, v)| v == value && p.contains(kind.tag())) {
            return p.clone();
        }
        let n = &mut counters[kind as usize];
        loop {
            *n += 1;
            let p = format!("〔{}{}〕", kind.tag(), n);
            if !self.reserved.contains(&p) {
                self.pairs.push((p.clone(), value.to_owned()));
                return p;
            }
        }
    }
}

/// 답에 보낸 적 없는 자리표가 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownPlaceholder;

/// 글 하나를 가린다.
pub fn apply(text: &str) -> (String, Mapping) {
    let (mut v, m) = apply_all(&[text]);
    (v.pop().unwrap_or_default(), m)
}

/// 여러 글을 한 대응표로 가린다(같은 값은 어느 글에 있어도 같은 자리표).
pub fn apply_all(texts: &[&str]) -> (Vec<String>, Mapping) {
    let mut m = Mapping::default();
    for t in texts {
        for tok in placeholder_tokens(t) {
            if !m.reserved.contains(&tok) {
                m.reserved.push(tok);
            }
        }
    }
    let mut counters = [0u32; 4];
    let out = texts
        .iter()
        .map(|t| {
            let chars: Vec<char> = t.chars().collect();
            let spans = find_spans(&chars);
            let mut s = String::with_capacity(t.len());
            let mut i = 0;
            for (a, b, kind) in spans {
                s.extend(&chars[i..a]);
                let value: String = chars[a..b].iter().collect();
                s.push_str(&m.placeholder_for(kind, &value, &mut counters));
                i = b;
            }
            s.extend(&chars[i..]);
            s
        })
        .collect();
    (out, m)
}

/// 자리표를 원래 값으로 되돌린다. 보낸 적 없는 자리표(원문에 글자로 있던 것은 빼고)가 있으면 `Err`.
pub fn unmask(m: &Mapping, s: &str) -> Result<String, UnknownPlaceholder> {
    let (out, all_known) = unmask_known(m, s);
    if all_known {
        Ok(out)
    } else {
        Err(UnknownPlaceholder)
    }
}

/// 아는 자리표만 원래 값으로 되돌리고 모르는 자리표는 글자 그대로 둔다(녹음 요약: 항목을 버리지 않고 "근거 없음"으로 둔다).
/// 둘째 값은 모두 아는 자리표였는가.
pub fn unmask_known(m: &Mapping, s: &str) -> (String, bool) {
    let mut all_known = true;
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(k) = rest.find('〔') {
        out.push_str(&rest[..k]);
        let tail = &rest[k..];
        match tail.find('〕') {
            Some(e) => {
                let tok = &tail[..e + '〕'.len_utf8()];
                if let Some(v) = m.get(tok) {
                    out.push_str(v);
                } else {
                    all_known &= !is_placeholder(tok) || m.reserved.iter().any(|r| r == tok);
                    out.push_str(tok);
                }
                rest = &tail[tok.len()..];
            }
            None => {
                out.push_str(tail);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    (out, all_known)
}

/// `〔<종류><숫자>〕` 꼴인가.
fn is_placeholder(tok: &str) -> bool {
    let Some(inner) = tok.strip_prefix('〔').and_then(|t| t.strip_suffix('〕')) else {
        return false;
    };
    TAGS.iter().any(|tag| {
        inner
            .strip_prefix(tag)
            .is_some_and(|n| !n.is_empty() && n.len() <= 9 && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// 글에 글자 그대로 든 자리표 꼴 글들.
fn placeholder_tokens(t: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut rest = t;
    while let Some(k) = rest.find('〔') {
        let tail = &rest[k..];
        match tail.find('〕') {
            Some(e) => {
                let tok = &tail[..e + '〕'.len_utf8()];
                if is_placeholder(tok) {
                    v.push(tok.to_owned());
                }
                rest = &tail['〔'.len_utf8()..];
            }
            None => break,
        }
    }
    v
}

/// 가릴 구간들 `(시작, 끝, 종류)`(글자 순번, 겹치지 않고 차례대로).
fn find_spans(c: &[char]) -> Vec<(usize, usize, Kind)> {
    let mut spans = email_spans(c);
    let mut i = 0;
    while i < c.len() {
        if !c[i].is_ascii_digit() || (i > 0 && c[i - 1].is_ascii_alphanumeric()) {
            i += 1;
            continue;
        }
        // 숫자 묶음을 `-`·`.` 하나씩으로 이은 가장 긴 토막.
        let start = i;
        let mut j = i;
        let end = loop {
            while j < c.len() && c[j].is_ascii_digit() {
                j += 1;
            }
            if j + 1 < c.len() && (c[j] == '-' || c[j] == '.') && c[j + 1].is_ascii_digit() {
                j += 1;
            } else {
                break j;
            }
        };
        let next_ok = end >= c.len() || !c[end].is_ascii_alphanumeric();
        let inside_email = spans.iter().any(|&(a, b, _)| start < b && a < end);
        if next_ok && !inside_email {
            let tok: String = c[start..end].iter().collect();
            if let Some(kind) = classify(&tok) {
                spans.push((start, end, kind));
            }
        }
        i = end.max(start + 1);
    }
    spans.sort_by_key(|s| s.0);
    spans
}

fn classify(tok: &str) -> Option<Kind> {
    let groups: Vec<&str> = tok.split(['-', '.']).collect();
    let seps: Vec<char> = tok.chars().filter(|ch| *ch == '-' || *ch == '.').collect();
    let all = |s: char| seps.iter().all(|x| *x == s);
    let lens: Vec<usize> = groups.iter().map(|g| g.len()).collect();
    if all('-') && lens == [6, 7] && rrn_ok(&format!("{}{}", groups[0], groups[1])) {
        return Some(Kind::Rrn);
    }
    if (all('-') || all('.')) && is_phone(&groups) {
        return Some(Kind::Phone);
    }
    let digits: usize = lens.iter().sum();
    if all('-') && groups.len() >= 2 && (10..=14).contains(&digits) {
        return Some(Kind::Account);
    }
    None
}

/// 주민등록번호 검증 숫자: 앞 12자리에 2,3,4,5,6,7,8,9,2,3,4,5를 곱해 더하고 (11 - 합 % 11) % 10.
fn rrn_ok(d: &str) -> bool {
    let v: Vec<u32> = d.bytes().map(|b| u32::from(b - b'0')).collect();
    if v.len() != 13 {
        return false;
    }
    const W: [u32; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
    let sum: u32 = v.iter().zip(W).map(|(a, w)| a * w).sum();
    (11 - sum % 11) % 10 == v[12]
}

fn is_phone(g: &[&str]) -> bool {
    let mobile = ["010", "011", "016", "017", "018", "019", "070"];
    let mid = |s: &str| s.len() == 3 || s.len() == 4;
    match g {
        [one] => (one.len() == 10 || one.len() == 11) && one.starts_with("01"),
        [a, b] => a.len() == 4 && b.len() == 4 && (a.starts_with("15") || a.starts_with("16") || a.starts_with("18")),
        [a, b, c] => {
            let first_ok = (a.len() == 3 && mobile.contains(a))
                || *a == "02"
                || (a.len() == 3 && is_area(a))
                || (a.len() == 4 && a.starts_with("050"));
            first_ok && mid(b) && c.len() == 4
        }
        _ => false,
    }
}

/// 지역 번호 031~064 꼴(0 + 3~6 + 1~5).
fn is_area(a: &str) -> bool {
    let b = a.as_bytes();
    b[0] == b'0' && (b'3'..=b'6').contains(&b[1]) && (b'1'..=b'5').contains(&b[2])
}

fn email_spans(c: &[char]) -> Vec<(usize, usize, Kind)> {
    let local_ok = |ch: char| ch.is_ascii_alphanumeric() || "._%+-".contains(ch);
    let domain_ok = |ch: char| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-';
    let mut v = Vec::new();
    for (k, ch) in c.iter().enumerate() {
        if *ch != '@' || v.iter().any(|&(a, b, _)| a <= k && k < b) {
            continue;
        }
        let mut a = k;
        while a > 0 && local_ok(c[a - 1]) {
            a -= 1;
        }
        while a < k && c[a] == '.' {
            a += 1;
        }
        let mut b = k + 1;
        while b < c.len() && domain_ok(c[b]) {
            b += 1;
        }
        while b > k + 1 && (c[b - 1] == '.' || c[b - 1] == '-') {
            b -= 1;
        }
        if a == k || b <= k + 1 {
            continue;
        }
        let domain: String = c[k + 1..b].iter().collect();
        let labels: Vec<&str> = domain.split('.').collect();
        let tld = labels.last().copied().unwrap_or("");
        if labels.len() >= 2
            && labels.iter().all(|l| !l.is_empty())
            && tld.len() >= 2
            && tld.chars().all(|ch| ch.is_ascii_alphabetic())
        {
            v.push((a, b, Kind::Email));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rrn_needs_valid_check_digit() {
        // 900101-1234568: 합 = 2*9+3*0+4*0+5*1+6*0+7*1+8*1+9*2+2*3+3*4+4*5+5*6 = 124, (11-124%11)%10 = 8.
        assert_eq!(apply("번호 900101-1234568 끝").0, "번호 〔주민1〕 끝");
        // 검증 숫자가 틀리면 주민으로 보지 않는다(숫자 13자리라 계좌 꼴로는 가린다).
        assert_eq!(apply("번호 900101-1234567 끝").0, "번호 〔계좌1〕 끝");
    }

    #[test]
    fn dates_and_plain_numbers_stay() {
        for t in ["2026. 12. 18.(금)", "2026-12-18", "제3조 1항", "12,345원", "v1.2.3"] {
            assert_eq!(apply(t).0, t);
        }
    }

    #[test]
    fn same_value_same_placeholder_and_reserved_skipped() {
        let (v, m) = apply_all(&["010-1234-5678 〔전화1〕", "다시 010-1234-5678"]);
        assert_eq!(v, vec!["〔전화2〕 〔전화1〕", "다시 〔전화2〕"]);
        assert_eq!(m.len(), 1);
        assert_eq!(unmask(&m, "〔전화2〕와 〔전화1〕").unwrap(), "010-1234-5678와 〔전화1〕");
        assert_eq!(unmask(&m, "〔전화3〕"), Err(UnknownPlaceholder));
        assert_eq!(unmask_known(&m, "〔전화3〕, 〔전화2〕"), ("〔전화3〕, 010-1234-5678".to_owned(), false));
        assert!(!format!("{m:?}").contains("5678"));
    }

    #[test]
    fn email_digits_are_not_phone() {
        let (s, _) = apply("문의 kim.010-1234-5678@example.co.kr 로");
        assert_eq!(s, "문의 〔메일1〕 로");
    }
}
