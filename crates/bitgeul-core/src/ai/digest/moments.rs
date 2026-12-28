//! 글에서 때를 가리키는 곳을 찾는다. AI가 적은 글(할 일, 요지)의 때가 문서에도 있는지, AI가 고른 기한이 정말 때를 말하는지 본다.
//!
//! - 숫자: 단위(`월`, `일`, `시` 따위)가 붙었거나 점, 빗금, 쌍점으로 이은 것. 단위까지 붙여 견준다: `30명분`의 30은 `30일 이내`를 받쳐 주지 않는다.
//! - 말: [`TIMES`]와 요일. 낱말의 처음에 온 것만 본다(`안내일정`은 `내일`이 아니다). 이름에도 흔한 말([`TERMS`])은 끝을 말하는 말이 이어질 때만
//!   때다(`하반기까지`. `하반기 소방 훈련`은 아니다).
//! - 우리말로 적은 수: `세 시까지`, `십이월 오일`, `두 주 안에`, `삼 개월`. 다른 뜻으로도 쓰는 것(`이월`, `오일 파스텔`, `두 시를 견주어`)은 뒤에
//!   오는 말까지 보고 고르며, 가를 수 없으면 보지 않는다.
//! - 이름에 든 때(`11월 도서관 운영 현황`): 공문은 일의 이름을 제목에만 적기도 한다. 바로 다음 낱말까지 문서에 그대로 있으면 이름으로 본다
//!   ([`Plain::named`]).

use std::ops::Range;

use super::Plain;

/// 때를 가리키는 말. 빈칸이 든 것은 붙여 써도 같은 말이다.
const TIMES: [&str; 42] = [
    "오늘", "내일", "모레", "당일", "금일", "명일", "익일", "즉시", "이번 주", "다음 주", "금주", "매주", "주말", "이번 달", "다음 달", "이달", "내달", "금월", "익월", "매월", "월말",
    "올해", "금년", "내년", "익년", "매년", "연내", "연말", "매일", "하루", "이틀", "사흘", "나흘", "닷새", "엿새", "여드레", "아흐레", "열흘", "보름", "일주일", "한 달",
    "두 달",
];
/// 이름에도 흔한 말. 끝을 말하는 말([`Plain::limit`])까지 붙여 견준다.
const TERMS: [&str; 22] = [
    "학기", "학년도", "분기", "상반기", "하반기", "방학", "여름방학", "겨울방학", "봄방학", "개학", "차주", "차월", "당월", "월초", "연초", "주초", "주중", "말일", "전날", "다음 날",
    "정오", "자정",
];
/// 다른 낱말 속에 흔히 묻히는 말(`안내일정`, `설명일시`, `입금일`, `수익일`). 문서에서도 낱말의 처음에 온 것만 친다. 나머지는 `행사당일`처럼
/// 붙어 있어도 그 말이다.
const BURIED: [&str; 4] = ["내일", "명일", "금일", "익일"];
const WEEK: &str = "월화수목금토일";
/// 앞의 것부터 본다(`4분기`는 `4분`이 아니다).
const UNITS: [&str; 9] = ["개월", "교시", "분기", "년", "월", "일", "시", "분", "주"];
/// 달, 분기, 해의 끝을 바꾸는 말. 단위에 이어 붙여 견준다: `12월 5일까지`에 `12월까지`나 `12월 말`은 없다.
const EDGES: [&str; 9] = ["까지", "안에", "말", "초까지", "초에", "초순", "상순", "중순", "하순"];
/// 언제까지인지를 말하는 말. 이 말이 든 글은 이름이 아니라 기한이다.
const LIMITS: [&str; 5] = ["까지", "안에", "이내", "내에", "내로"];
/// 시키는 말. `즉시 제출`이 다른 일에 적혀 있어도 이름이 아니다.
const ORDERS: [&str; 15] = ["제출", "회신", "신청", "보고", "접수", "납부", "참석", "등록", "이수", "완료", "송부", "통보", "보내", "알리", "내기"];
/// 동안을 말하는 말. `7일 이내`는 `7일까지`가 아니다.
const SPANS: [&str; 6] = ["이내", "안에", "내에", "내로", "동안", "간"];
const NATIVE: [&str; 12] = ["한", "두", "세", "네", "다섯", "여섯", "일곱", "여덟", "아홉", "열", "열한", "열두"];
const SINO: &str = "일이삼사오육칠팔구십";
/// `이월`(다음으로 넘김)과 `일월`은 뺀다.
const MONTHS: [&str; 10] = ["삼월", "사월", "오월", "유월", "칠월", "팔월", "구월", "시월", "십일월", "십이월"];

/// 때를 가리키는 곳 하나.
pub(super) struct Moment {
    pub at: Range<usize>,
    kind: Kind,
}

enum Kind {
    /// `whole`: 날이나 분만 적었다. 문서에서도 달이나 시에 이어지지 않은 곳만 친다(`12월 5일`에 `5일 안에`는 없다).
    /// `span`: 동안을 말하는가. 가릴 것이 없는 꼴이면 없다.
    Number { whole: bool, span: Option<bool> },
    Word(&'static str),
    Spelled,
    /// 요일. 괄호 안의 한 자(`(토)`)도 같은 것으로 친다.
    Day(char),
}

impl Plain {
    /// `k`가 낱말의 처음인가. 숫자 뒤도 처음이다(`1학기말`).
    fn opens(&self, k: usize) -> bool {
        k == 0 || self.spaced[k] || !self.chars[k - 1].is_alphabetic()
    }

    /// `k`부터 `word`가 적혀 있으면 그 끝. `word`의 빈칸은 있어도 없어도 되고, 그 밖의 곳에서는 띄어 쓰지 않아야 한다(`내 일정`은 `내일`이
    /// 아니다). `k` 앞의 빈칸은 보지 않는다.
    fn reads(&self, k: usize, word: &str) -> Option<usize> {
        let (mut end, mut gap) = (k, true);
        for c in word.chars() {
            if c == ' ' {
                gap = true;
                continue;
            }
            if self.chars.get(end) != Some(&c) || (self.spaced[end] && !gap) {
                return None;
            }
            (end, gap) = (end + 1, false);
        }
        Some(end)
    }

    fn reads_any(&self, k: usize, words: &[&str]) -> Option<usize> {
        words.iter().find_map(|w| self.reads(k, w))
    }

    /// 바로 이어진 글자. 띄어 썼으면 없다.
    fn next(&self, k: usize) -> Option<char> {
        self.chars.get(k).copied().filter(|_| !self.spaced[k])
    }

    /// 숫자에 붙은 단위와 그 끝. 띄어 쓴 단위는 때를 말하는 것이 분명할 때만 받는다(`3 일 안에`는 되고 `3 일정`은 아니다).
    pub(super) fn unit(&self, k: usize) -> Option<(&'static str, usize)> {
        let (unit, end) = UNITS.into_iter().find_map(|u| Some((u, self.reads(k, u)?)))?;
        let other = matches!((unit, self.next(end)), ("주", Some('제')) | ("분", Some('과' | '임' | '단')));
        let clear = !self.spaced[k] || self.reads(end, "까지").is_some() || self.spans(end);
        (clear && !other).then_some((unit, end))
    }

    /// `k`부터 동안을 말하는가.
    fn spans(&self, k: usize) -> bool {
        match self.reads_any(k, &SPANS) {
            // `3시 간담회`는 동안이 아니다.
            Some(_) if self.chars[k] == '간' => !self.spaced[k],
            Some(_) => true,
            // `7일 내 회신`. `5일 내기`는 아니다.
            None => self.chars.get(k) == Some(&'내') && self.next(k + 1).is_none(),
        }
    }

    /// `k`에서 낱말이 끝났는가. 조사 `에`와 `으로`는 이어져도 된다.
    fn closed(&self, k: usize) -> bool {
        self.next(k).is_none_or(|c| !c.is_alphabetic()) || self.reads_any(k, &["에", "으로"]).is_some()
    }

    /// `k`부터 끝을 말하는 말(`까지`, `안에`, `전까지`, `중`)이 오면 그 끝. 짧은 말은 거기서 낱말이 끝나야 한다: `2학기 중간고사`의 `중`은 아니다.
    /// `전 교직원`의 `전`은 `모든`이다.
    fn limit(&self, k: usize) -> Option<usize> {
        let whole = ["전 교직원", "전 직원", "전 교원", "전 학년", "전 학급", "전 기관", "전 부서"];
        if self.reads_any(k, &whole).is_some() {
            return None;
        }
        self.reads_any(k, &LIMITS).or_else(|| {
            let end = self.reads_any(k, &["시작 전", "종료 전", "이전", "전", "중", "초", "말", "내"])?;
            self.reads(end, "까지").or_else(|| self.closed(end).then_some(end))
        })
    }

    /// `r` 안에서 때를 가리키는 곳들. 낱말의 처음인지는 `r` 밖의 앞글자까지 본다.
    pub(super) fn moments(&self, r: &Range<usize>) -> Vec<Moment> {
        let numbers = self.clusters.iter().filter_map(|c| self.numbered(c.start.max(r.start)..c.end.min(r.end), r.end));
        let words = r.clone().flat_map(|k| [self.day(k), self.word(k)]).flatten();
        numbers.chain(words).filter(|m| m.at.end <= r.end).collect()
    }

    /// 숫자 묶음 `c`가 때를 가리키면 단위까지. `last` 뒤는 보지 않는다.
    fn numbered(&self, c: Range<usize>, last: usize) -> Option<Moment> {
        let digits = |k: &usize| self.digit(*k);
        let c = c.clone().find(digits)?..c.clone().rfind(digits)? + 1;
        let joints: Vec<char> = self.chars[c.clone()].iter().copied().filter(|j| !j.is_ascii_digit()).collect();
        let Some((unit, mut end)) = self.unit(c.end).filter(|(_, end)| *end <= last) else {
            // 붙임표는 `2026-12-05` 꼴만 날짜다. 전화번호와 문서 번호, `3-2반`에도 쓴다.
            let parts: Vec<usize> = self.chars[c.clone()].split(|j| *j == '-').map(<[char]>::len).collect();
            let dated = joints.iter().any(|j| !matches!(j, ',' | '-')) || matches!(parts[..], [4, 1..=2, 1..=2]);
            return dated.then_some(Moment { at: c, kind: Kind::Number { whole: false, span: None } });
        };
        let alone = joints.is_empty();
        let span = (alone && matches!(unit, "일" | "시" | "분" | "주" | "개월")).then(|| self.spans(end));
        if matches!(unit, "년" | "월" | "분기") {
            // `12월 말하기 대회`의 `말`은 아니다.
            let edge = EDGES.iter().find_map(|w| self.reads(end, w).filter(|e| *e <= last && (*w != "말" || self.next(*e) != Some('하'))));
            end = edge.unwrap_or(end);
        }
        Some(Moment { at: c.start..end, kind: Kind::Number { whole: alone && matches!(unit, "일" | "분"), span } })
    }

    fn day(&self, k: usize) -> Option<Moment> {
        let (d, end) = match *self.chars.get(k)? {
            '(' => (*self.chars.get(k + 1)?, self.reads(k + 2, ")")?),
            d => (d, self.reads(k + 1, "요일")?),
        };
        WEEK.contains(d).then_some(Moment { at: k..end, kind: Kind::Day(d) })
    }

    fn word(&self, k: usize) -> Option<Moment> {
        if !self.opens(k) {
            return None;
        }
        let word = |w: &'static str| {
            let end = self.reads(k, w)?;
            // `연말정산`은 때가 아니다.
            self.reads(k, "연말정산").is_none().then_some(Moment { at: k..end, kind: Kind::Word(w) })
        };
        let term = || {
            let end = TERMS.iter().find_map(|w| self.limit(self.reads(k, w)?))?;
            // 앞의 숫자까지다: `2학기 전까지`는 `1학기 전까지`가 아니다.
            let start = (0..k).rev().take_while(|j| self.digit(*j) && (j + 1 == k || !self.spaced[j + 1])).last().unwrap_or(k);
            Some(Moment { at: start..end, kind: Kind::Spelled })
        };
        let spelled = || Some(Moment { at: k..self.spelled(k)?, kind: Kind::Spelled });
        TIMES.into_iter().find_map(word).or_else(term).or_else(spelled)
    }

    /// 우리말로 적은 수와 단위의 끝.
    fn spelled(&self, k: usize) -> Option<usize> {
        let count = |unit: &str, after: &[&str]| {
            let native = NATIVE.iter().filter_map(|n| self.reads(k, n));
            let sino = (unit != "시" && self.chars.get(k).is_some_and(|c| SINO.contains(*c))).then_some(k + 1);
            let ends = native.chain(sino).filter_map(|e| self.reads(e, unit));
            ends.into_iter().find(|e| after.is_empty() || self.reads_any(*e, after).is_some())
        };
        if let Some(end) = self.reads_any(k, &MONTHS) {
            // `오월드`, `구월초등학교`는 달이 아니다.
            let free = self.next(end).is_none_or(|c| !c.is_alphabetic()) || self.reads_any(end, &["까지", "에", "말", "부터"]).is_some();
            return self.dates(end).last().or(free.then_some(end));
        }
        // 날은 뒤에 오는 말이 때라고 말해 줄 때만 본다(`오일 파스텔`).
        let date = self.dates(k).find(|e| self.reads_any(*e, &["까지", "이내", "안에", "동안"]).is_some());
        // `시`는 글(詩)이기도 하다: `두 시를 견주어`.
        date.or_else(|| count("시", &["까지", "부터", "이전", "전까지", "반까지", "정각"]))
            .or_else(|| count("주", &["까지", "이내", "안에", "동안", "간"]))
            .or_else(|| count("개월", &[]))
            .or_else(|| count("시간", &LIMITS))
            .or_else(|| self.reads(k, "며칠").filter(|e| self.limit(*e).is_some()))
    }

    /// 한자말 수로 적은 날(`오일`, `이십오일`)이 끝날 수 있는 곳들.
    fn dates(&self, k: usize) -> impl Iterator<Item = usize> + '_ {
        let sino = move |e: &usize| self.chars.get(*e).is_some_and(|c| SINO.contains(*c)) && (*e == k || !self.spaced[*e]);
        (k..).take_while(sino).filter(move |e| *e > k && self.chars[*e] == '일').map(|e| e + 1)
    }

    /// 이 글(문서의 한 문단)에 `text`의 때 `m`이 적혀 있는가.
    pub(super) fn says(&self, text: &Plain, m: &Moment) -> bool {
        let mut places = self.places(&text.chars[m.at.clone()]).into_iter();
        match m.kind {
            Kind::Spelled => places.next().is_some(),
            Kind::Word(w) => places.any(|r| !BURIED.contains(&w) || self.opens(r.start)),
            Kind::Day(d) => (0..self.chars.len()).any(|k| self.day(k).is_some_and(|m| matches!(m.kind, Kind::Day(x) if x == d))),
            Kind::Number { whole, span } => places.any(|r| {
                let inside = self.clusters.iter().any(|c| c.start < r.start && r.start < c.end);
                !(whole && inside) && span.is_none_or(|s| s == self.spans(r.end))
            }),
        }
    }

    /// 때 `m`이 이름의 일부일 수 있으면 바로 다음 낱말까지 이은 글(`11월도서관`). 문서에 그대로 있으면 이름이다. 끝을 말하는 말이나 시키는 말이
    /// 이어지면 없다: `11월까지`, `즉시 제출`.
    pub(super) fn named(&self, m: &Moment) -> Option<&[char]> {
        let from = (m.at.end..self.chars.len()).find(|k| !matches!(self.chars[*k], '.' | ')'))?;
        // `보고서`, `신청서`, `참석자`는 시키는 말이 아니다.
        let order = self.reads_any(from, &ORDERS).is_some_and(|e| !self.next(e).is_some_and(|c| "서자증금회처물".contains(c)));
        if order || self.next(from) == Some('에') || self.limit(from).is_some() || self.reads_any(from, &["동안", "부터"]).is_some() {
            return None;
        }
        // 낱말이 끝나고 글자가 둘은 되는 곳까지(`올해의 책`, `30주년 기념`).
        let letters = |e: usize| self.chars[from..e].iter().filter(|c| c.is_alphabetic()).count();
        let end = (from + 1..=self.chars.len()).find(|e| self.next(*e).is_none() && letters(*e) > 1)?;
        // 조사는 문서와 다를 수 있다(`12월 급식비를`).
        let end = if letters(end) > 2 && "을를은는과와의".contains(self.chars[end - 1]) { end - 1 } else { end };
        let name = &self.chars[m.at.start..end];
        // `12월 4일 금요일까지 자료`처럼 다음 낱말의 끝에 오기도 한다.
        let text: String = name.iter().collect();
        let told = ["까지", "안에", "이내"].iter().any(|w| text.contains(w));
        (!told).then_some(name)
    }

    /// `r`이 때를 말하는가. 요일만 든 괄호(`(토)`)로는 모자라다. 여기의 글은 문서에서 온 것이라 `채용 시까지`, `졸업식 전까지`처럼 일로 말한 때도
    /// 받는다. `까지`만으로는 모자라다(`30명까지`).
    pub(super) fn tells_time(&self, r: &Range<usize>) -> bool {
        let text = &self.chars[r.clone()];
        ['전', '시'].iter().any(|c| text.ends_with(&[*c, '까', '지'])) || self.moments(r).iter().any(|m| self.chars[m.at.start] != '(')
    }
}
