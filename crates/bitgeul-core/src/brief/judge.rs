//! 날짜가 기한인지 정하는 한 곳. 답은 셋이다: 기한, 살펴볼 날짜, 아님.
//!
//! 분명한 기한은 그 날짜에 **붙은** 근거가 있을 때뿐이다. 근거는 가까운 것부터 본다: 앞의 이름("접수:", "휴관 기간:"),
//! "까지" 뒤의 첫 풀이말, 문장 앞의 내는 일. 근거가 멀거나 모르면 살펴볼 날짜다. 낱말을 늘리기 전에 "이 날짜에 붙은 말이 무엇인가"를 본다.

use super::date::*;
use super::due::*;
use super::words::*;
use crate::check::scan;
use scan::{ends, skip_spaces, starts, starts_any};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    /// 기한.
    Due,
    /// 살펴볼 날짜.
    Look,
    /// 아예 내지 않는다.
    No,
}

/// 날짜 앞의 이름이 말하는 것.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Name {
    /// 내는 일("원서 접수", "점검표 입력").
    Hand,
    /// 남의 신청·답을 받는 일("모집", "설문"). 그 기간의 끝이 곧 내는 날이다.
    Open,
    /// 뒤에서 내는 일을 말해야 내는 기간인 것("조사 기간", "열람 기간").
    Wait,
    /// 내는 일이 아닌 것("휴관", "○○ 기간", "집행 현황", "신청 자격").
    Idle,
    Unknown,
}

/// 날짜 뒤의 첫 풀이말이 말하는 것.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Said {
    /// 내는 일이거나 해 달라는 말.
    Asked,
    /// 내는 일이 막혔다("접수를 중단하오니", "신청할 수 없습니다").
    Blocked,
    /// 뒤의 이름씨를 꾸민다("졸업한 사람").
    Describes,
    /// 우리 쪽이 할 일이거나, 까닭을 말하고 끊긴 마디.
    Told,
    /// 풀이말이 없다. 참이면 "완료하고"처럼 뒤의 마디와 나란히 이어진 말로 끝난다.
    Nothing(bool),
}

/// `j`까지의 글이 무엇의 이름인가. 쌍점과 괄호 말은 `name_end`가 벗긴 뒤다.
fn name_kind(line: &[char], j: usize) -> Name {
    let bare = |mut j: usize| {
        for tail in NAME_TAILS {
            if ends(line, j, tail) {
                j = back_gaps(line, j - tail.chars().count());
            }
        }
        let period = PERIOD_TAILS.iter().find(|w| ends(line, j, w));
        let s = period.map_or(j, |w| back_gaps(line, j - w.chars().count()));
        let is = |words: &[&str]| words.iter().any(|w| ends(line, s, w));
        let idle = is(&NOT_HAND_INS) || is(&TERMS) || is(&IDLES);
        if is(&HAND_INS) || is(&DEED_WORDS) || is(&DEED_NAMES) || (period == Some(&"기한") && !idle && !is(&NOT_DUE)) {
            Name::Hand
        } else if is(&OPENS) {
            Name::Open
        } else if period.is_some() {
            if is(&WAITS) { Name::Wait } else { Name::Idle }
        } else if idle && !is(&TASKS) {
            Name::Idle
        } else {
            Name::Unknown
        }
    };
    match bare(j) {
        Name::Unknown if j > 1 && PARTICLES.contains(line[j - 1]) => bare(j - 1),
        name => name,
    }
}

/// 날짜 앞에서 읽은 이름과 그 자리.
struct Named {
    kind: Name,
    /// 날짜가 이름 뒤의 괄호 안에 있다("원서 접수(…)").
    inside: bool,
    /// 이름과 날짜 사이에 쌍점이 있다.
    colon: bool,
    /// 바로 앞이 아니라 "신청은 누리집에서 …"처럼 앞서 놓인 임자말이다.
    far: bool,
}

fn name_before(line: &[char], start: usize) -> Named {
    let mut j = name_end(line, lead_in(line, start).0);
    let inside = j > 0 && matches!(line[j - 1], '(' | '（');
    if inside {
        j = name_end(line, j - 1);
    }
    let colon = line[j..start].iter().any(|c| ":：".contains(*c));
    let near = Named { kind: name_kind(line, j), inside, colon, far: false };
    if near.kind != Name::Unknown || colon {
        return near;
    }
    let from = sentence_start(line, start);
    let mut end = j;
    while end > from {
        let a = (from..end).rev().find(|&k| gap(line[k])).map_or(from, |k| k + 1);
        // 앞마디("누리집에서 하며, …")는 넘지 않는다.
        if end < j && (line[end - 1] == ',' || clause_end(line, a, end)) {
            break;
        }
        if end - a > 1 && "은는:：".contains(line[end - 1]) {
            return Named { kind: name_kind(line, name_end(line, end)), far: true, ..near };
        }
        end = back_gaps(line, a);
    }
    near
}

/// 낱말 `a..b`가 까닭이나 이음으로 마디를 끊는가("-니", "-므로", "됨에 따라", "로 인하여", "관계로", "휴관하며").
fn clause_end(line: &[char], a: usize, b: usize) -> bool {
    if REASON_ENDS.iter().any(|w| ends(line, b, w)) {
        return true;
    }
    let before = back_gaps(line, a);
    let word = |w: &str| starts(line, a, w);
    if word("따라") || word("따른") {
        // "붙임 서식에 따라"는 까닭이 아니다.
        return ["함에", "됨에", "짐에", "임에", "음에"].iter().any(|w| ends(line, before, w))
            || (before > 0 && line[before - 1] == '에' && name_kind(line, before - 1) == Name::Idle);
    }
    if word("인하") || word("인해") || word("인한") {
        return ends(line, before, "로");
    }
    // "휴관하며", "계속되고": 내는 일이 아닌 말의 이음.
    let joined = ["하며", "하고", "되며", "되고"].iter().find(|w| ends(line, b, w));
    joined.is_some_and(|w| {
        // "현황을 점검하고 결과를 제출"의 점검은 받는 쪽이 할 일이다.
        let idle = NOT_HAND_INS.iter().chain(&TERMS).chain(&IDLES).chain(&GOING_ON).filter(|v| !TASKS.contains(v));
        w.starts_with('되') || idle.into_iter().any(|v| ends(line, b - 2, v))
    })
}

/// 낱말 하나를 읽은 답.
enum Word {
    Is(Said),
    /// "접수를": 풀이말이 뒤에 온다. 참이면 받는 쪽의 일(접수·모집)이라 "실시합니다"가 뒤따라도 내는 일이다.
    Pending(bool),
    Pass,
}

/// `from`부터 `stop`까지에서 첫 풀이말을 찾는다. 괄호 안의 말은 건너뛴다.
fn first_said(line: &[char], from: usize, stop: usize, ranged: bool) -> Said {
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut k = from;
    while k < stop {
        if matches!(line[k], '(' | '（') {
            let mut depth = 0;
            while k < stop {
                depth += i32::from(matches!(line[k], '(' | '（')) - i32::from(matches!(line[k], ')' | '）'));
                k += 1;
                if depth == 0 {
                    break;
                }
            }
            continue;
        }
        // "(… 12월 31일까지를 말한다)마다 받아야": 날짜가 든 괄호 밖의 말은 이 날짜의 것이 아니다.
        if matches!(line[k], ')' | '）') && !words.is_empty() {
            break;
        }
        if gap(line[k]) || line[k] == '\n' || BREAKS.contains(line[k]) {
            k += 1;
            continue;
        }
        let a = k;
        while k < stop && !gap(line[k]) && line[k] != '\n' && !BREAKS.contains(line[k]) && !matches!(line[k], '(' | '（') {
            k += 1;
        }
        words.push((a, k));
    }
    let mut pending: Option<bool> = None;
    // 이 낱말까지 "귀 기관에서", "2학기에"처럼 꾸미는 마디의 제 임자말·때가 있었는가.
    let mut own = false;
    let (mut soft, mut joined) = (false, false);
    for (n, &(a, b)) in words.iter().enumerate() {
        let at = At { line, words: &words, n, stop, ranged, own };
        if at.describes() {
            return Said::Describes;
        }
        let word = at.deed();
        // "신청하지 않습니다", "신청을 받지 않습니다". "제출하지 않으면"은 내라는 말이다.
        if at.ends(&["지"]) && at.next(&["않"]) && (pending.is_some() || !matches!(word, Word::Pass)) {
            return if at.next(&["않으면", "않을", "않은", "않아", "않도록"]) { Said::Asked } else { Said::Blocked };
        }
        match word {
            Word::Is(said) => return said,
            Word::Pending(receives) => pending = Some(receives || pending == Some(true)),
            Word::Pass => {}
        }
        // "이의신청을 할 수 있으며"
        if let (Some(receives), true) = (pending, at.ends(&["할", "하실"])) {
            if let Word::Is(said) = at.future(receives) {
                return said;
            }
        }
        if at.blocked() {
            return Said::Blocked;
        }
        if at.asks() {
            let empty = pending.is_none() && (soft || at.soft());
            return if empty { Said::Told } else { Said::Asked };
        }
        soft = at.soft();
        // "회신이 없으면", "제출이 없는 경우"
        if pending.is_some() && (at.ends(&["면"]) || at.starts(&["경우"])) {
            return Said::Asked;
        }
        if clause_end(line, a, b) {
            return if pending.is_some() { Said::Asked } else { Said::Told };
        }
        if at.told() {
            return if pending == Some(true) { Said::Asked } else { Said::Told };
        }
        own |= at.owns();
        joined |= at.ends(&["고", "며"]);
    }
    if pending.is_some() { Said::Asked } else { Said::Nothing(joined) }
}

/// 읽고 있는 낱말과 그 둘레.
struct At<'a> {
    line: &'a [char],
    words: &'a [(usize, usize)],
    n: usize,
    stop: usize,
    ranged: bool,
    own: bool,
}

impl At<'_> {
    fn starts(&self, words: &[&str]) -> bool {
        starts_any(self.line, self.words[self.n].0, words)
    }

    fn ends(&self, words: &[&str]) -> bool {
        words.iter().any(|w| ends(self.line, self.words[self.n].1, w))
    }

    /// 다음 낱말이 이 가운데 하나로 시작하는가.
    fn next(&self, words: &[&str]) -> bool {
        self.words.get(self.n + 1).is_some_and(|w| starts_any(self.line, w.0, words))
    }

    /// 다음 낱말이 이 가운데 하나인가.
    fn next_is(&self, words: &[&str]) -> bool {
        self.words.get(self.n + 1).is_some_and(|&(a, b)| words.contains(&&*self.line[a..b].iter().collect::<String>()))
    }

    /// 다음 낱말의 첫 글자.
    fn after(&self) -> Option<usize> {
        self.words.get(self.n + 1).map(|w| w.0)
    }

    /// 뒤의 낱말과 쉼표·괄호로 나뉘었거나 글이 끝나는가.
    fn closed(&self) -> bool {
        let next = skip_spaces(self.line, self.words[self.n].1);
        next >= self.stop || !self.line[next].is_alphanumeric()
    }

    /// 뒤의 이름씨를 꾸미는 낱말인가("졸업한 사람", "집행한 내역"). 참이면 날짜는 그 이름씨의 자격이나 때다.
    fn describes(&self) -> bool {
        let Some(next) = self.after() else { return false };
        if self.ends(&["예정인", "중인"]) {
            return true;
        }
        let (line, (a, b)) = (self.line, self.words[self.n]);
        let word: String = line[a..b].iter().collect();
        // "3. 1. ~ 8. 31. 근무 상황을 정리하여": 조사 없이 바로 붙은 일은 그 기간에 있었던 일이다.
        // "1월 1일에서 31일 사이의 값"도 그 기간의 것을 말한다.
        if self.ranged && self.n == 0 && (word.ends_with('의') || EVENTS.iter().chain(&PAST_DEEDS).any(|w| word == *w)) {
            return true;
        }
        // "제출한 경우", "신청할 수"의 뒤는 꾸밈을 받는 이름씨가 아니다.
        if self.closed() || self.next_is(&NOT_THINGS) || self.next(&NOT_THING_STARTS) {
            return false;
        }
        let person = starts_any(line, next, &PEOPLE);
        let before = back_gaps(line, a);
        // "등록되어 있는 단체", "혼인신고를 한 부부"
        if (word == "있는" && ends(line, before, "되어")) || (word == "한" && ends(line, before, "를")) {
            return true;
        }
        let made = |tails: &[&str], deeds: &[&str]| {
            tails.iter().any(|t| ends(line, b, t) && deeds.iter().any(|w| ends(line, b - t.chars().count(), w)))
        };
        let state = self.ends(&STATES)
            || made(&["한", "된", "하신", "하는", "되는"], &EVENTS)
            || made(&["한", "된", "하신"], &PAST_DEEDS)
            || made(&["한", "된", "하신", "받은"], &HAND_INS);
        // "귀 기관에서 운영하는 누리집"의 운영은 이 날짜의 일이 아니다.
        if state && (person || !self.own) {
            return true;
        }
        if self.starts(&PLAIN_MODS) {
            return false;
        }
        // "과정을 마무리한 학생". 목적어가 없는 "성실한 학생"은 날짜와 상관없는 꾸밈이다.
        let object = before > 0 && "을를에".contains(line[before - 1]);
        // 이은 날짜 바로 뒤의 꾸미는 말("축제에 참가할 동아리")은 그 기간의 일을 말한다.
        let ranged = self.ranged && (self.ends(&["할", "될", "한", "된", "하는", "되는", "하실", "하신"]) || (person && object && modifier(line[b - 1])));
        // "근속 10년이 되는 직원"
        let turns = before > 0 && "이가".contains(line[before - 1]) && self.ends(&["된", "되는"]);
        ranged || (person && (turns || object && self.ends(&["한", "된"])))
    }

    /// 내는 일의 낱말.
    fn deed(&self) -> Word {
        let (line, (a, b)) = (self.line, self.words[self.n]);
        if self.ranged && RECORDS.iter().any(|w| ends(line, b, w) || PARTICLES.contains(line[b - 1]) && ends(line, b - 1, w)) {
            return Word::Is(Said::Describes);
        }
        // "신고·납부하여야"는 뒤의 것을 본다.
        let found = HAND_INS.iter().chain(&DEED_WORDS).chain(&OPENS).chain(&SURVEYS).filter_map(|w| {
            let len = w.chars().count();
            let k = (a..b).rev().find(|&k| starts(line, k, w) && k + len <= b)?;
            // "살펴보고"의 "보고"
            let part = *w == "보고" && k > a && !["결과", "실적", "현황", "사항", "·"].iter().any(|n| ends(line, k, n));
            (!part).then_some((k + len, *w))
        });
        let Some((rest, word)) = found.max_by_key(|x| x.0) else { return Word::Pass };
        let receives = RECEIVED.contains(&word);
        let tail = |words: &[&str]| starts_any(line, rest, words);
        if rest == b {
            // "신청 인원은"은 이름씨를 꾸민다. "제출 바랍니다", "미회신 시"는 풀이말이다.
            if self.closed() || self.next(&AFTER_DEED) || self.next_is(&["시", "시에", "시에는", "후", "후에", "뒤", "뒤에"]) {
                return if SURVEYS.contains(&word) { Word::Pass } else { Word::Is(Said::Asked) };
            }
            return if self.next(&["완료", "예정", "가능", "불가"]) { Word::Pending(receives) } else { Word::Pass };
        }
        if rest + 1 == b && (PARTICLES.contains(line[rest]) || "로만과와".contains(line[rest])) {
            return Word::Pending(receives);
        }
        if SURVEYS.contains(&word) {
            return if tail(&["하오니", "하니"]) { Word::Is(Said::Asked) } else { Word::Pass };
        }
        // "제출하여 드립니다", "회신해 드리겠습니다"
        if tail(&["하겠", "드리", "드립"]) || (tail(&["하여", "해"]) && self.next(&["드리", "드립", "드릴"])) {
            return Word::Is(Said::Told);
        }
        if tail(&["됩", "된다", "되며", "되고", "됨"]) {
            return if receives { Word::Pending(true) } else { Word::Is(Said::Told) };
        }
        if tail(&["할", "될", "하실"]) {
            return self.future(receives);
        }
        if tail(&["한", "하신", "된", "받은", "했던"]) && !tail(&["한다"]) {
            let when = self.next_is(&NOT_THINGS) || self.next(&NOT_THING_STARTS);
            return if when { Word::Is(Said::Asked) } else { Word::Pass };
        }
        // "체험학습을 신청합니다": 스스로 신청하는 글의 기간은 그 일의 기간이다.
        if self.ranged && word == "신청" && tail(&["합니다", "하오니", "하고자", "함"]) {
            return Word::Is(Said::Told);
        }
        if tail(&["하", "한다", "해", "함", "합", "받", "바랍", "바람", "토록", "되도록", "되어야", "되지", "요망"]) {
            return Word::Is(Said::Asked);
        }
        Word::Pass
    }

    /// "제출할 …", "접수될 …" 뒤의 말.
    fn future(&self, receives: bool) -> Word {
        let far = |words: &[&str]| self.words.get(self.n + 2).is_some_and(|w| starts_any(self.line, w.0, words));
        if self.next_is(&["수", "수도", "수는"]) {
            return Word::Is(if far(&["없"]) { Said::Blocked } else { Said::Asked });
        }
        if self.next(&["예정", "계획"]) {
            return Word::Is(if receives { Said::Asked } else { Said::Told });
        }
        if self.next(&["것으로"]) {
            return Word::Is(Said::Told);
        }
        if self.next(&["것", "때", "시"]) {
            return Word::Is(Said::Asked);
        }
        if self.ranged { Word::Is(Said::Describes) } else { Word::Pass }
    }

    /// 막혔다는 말("중단하오니", "제한되어", "할 수 없습니다").
    fn blocked(&self) -> bool {
        let (a, b) = self.words[self.n];
        let stem = BLOCKS.iter().any(|w| {
            let len = w.chars().count();
            (a..b).any(|k| starts(self.line, k, w) && (k + len == b && self.closed() || starts_any(self.line, k + len, &BLOCK_FORMS)))
        });
        // "참석할 수 없는 학생은 사유서를 …"의 "없는"은 꾸미는 말이다.
        let cannot = self.starts(&["없"]) && !self.starts(&["없는"]) && ends(self.line, back_gaps(self.line, a), "수");
        stem || cannot || self.starts(&["어렵", "어려우", "어려워"])
    }

    /// 해 달라는 꼴.
    fn asks(&self) -> bool {
        let (a, b) = self.words[self.n];
        // "선착순 마감합니다"
        let closing = self.starts(&["마감"]) && starts_any(self.line, a + 2, &CLOSING_FORMS);
        if closing || self.starts(&ASK_STARTS) || (a..b).any(|k| ASK_FORMS.iter().any(|w| starts(self.line, k, w))) {
            return true;
        }
        // "갚아야 합니다", "체결하여야 하며"
        if self.line[b - 1] == '야' && self.next(&["하", "함", "합", "한", "됩", "된"]) {
            return true;
        }
        // "철거할 것"
        if tail_sound(self.line[b - 1]) == Some(8) && self.next(&["것"]) && !self.next(&["것으로", "것이라", "것 같"]) {
            return true;
        }
        self.closed() && self.ends(&ASK_NOUNS)
    }

    /// 해 달라고 해도 낼 것은 아닌 말("양해", "이용", "참고").
    fn soft(&self) -> bool {
        self.starts(&SOFT)
    }

    /// 우리 쪽이 할 일의 꼴.
    fn told(&self) -> bool {
        let (a, b) = self.words[self.n];
        (a..b).any(|k| TOLD.iter().any(|w| starts(self.line, k, w)))
    }

    /// 꾸미는 마디의 제 임자말이나 때.
    fn owns(&self) -> bool {
        (self.ends(&["에서", "에서는", "이", "가", "학기", "학기에", "년도", "년도에"]) && !self.ends(&["없이", "많이"]))
            || self.starts(&["지난", "올해", "작년", "금년", "상반기", "하반기"])
    }
}

/// 받침의 차례(ㄴ은 4, ㄹ은 8). 받침이 없으면 0.
fn tail_sound(c: char) -> Option<u32> {
    ('가'..='힣').contains(&c).then(|| (c as u32 - '가' as u32) % 28)
}

/// 뒤의 이름씨를 꾸미는 꼴의 끝 글자인가("들을", "듣는", "들은").
fn modifier(c: char) -> bool {
    matches!(tail_sound(c), Some(4 | 8))
}

/// `at`의 줄 나눔 뒤에서 글이 이어지면 그 자리. 글머리표나 번호("가.")로 시작하는 줄은 다른 글이다.
fn runs_on(line: &[char], at: usize) -> Option<usize> {
    if line.get(at) != Some(&'\n') {
        return None;
    }
    let below = skip_lines(line, at);
    let runs = line.get(below).is_some_and(|c| ('가'..='힣').contains(c)) && line.get(below + 1) != Some(&'.');
    runs.then_some(below)
}

/// "까지" 뒤에서 괄호 말("(필착)")을 넘은 자리.
fn skip_notes(line: &[char], mut next: usize) -> usize {
    while matches!(line.get(next), Some('(' | '（')) {
        let Some(close) = (next..line.len()).find(|&k| matches!(line[k], ')' | '）')) else { break };
        next = skip_spaces(line, close + 1);
    }
    next
}

/// 뒤의 날짜가 "까지"를 가져 제 풀이말을 갖는 데까지. "초안은 …까지, 최종본은 …까지 제출"은 풀이말을 함께 갖는다.
fn own_stop(line: &[char], all: &[Date], after: usize, stop: usize) -> usize {
    let mut from = after;
    for d in all.iter().filter(|d| d.start >= after) {
        if d.start >= stop {
            break;
        }
        if !until(line, d.end) {
            continue;
        }
        let comma = skip_spaces(line, from);
        let listed = line[comma] == ',' && matches!(first_said(line, comma, d.start, false), Said::Nothing(false));
        if !listed {
            return d.start;
        }
        from = until_at(line, d.end).map_or(d.end, |i| i + 2);
    }
    stop
}

/// 이름표 없는 "까지"(`until`이 참인 자리)가 기한인가. `start`는 날짜의 처음, `end`는 "까지" 앞 날짜의 끝이다.
pub(super) fn judge_until(line: &[char], all: &[Date], start: usize, end: usize) -> Verdict {
    let Some(at) = until_at(line, end) else { return Verdict::No };
    let after = at + 2;
    let mut next = skip_notes(line, skip_spaces(line, after));
    let name = name_before(line, start);
    let by_name = |unknown: Verdict| match name.kind {
        Name::Hand | Name::Open => Verdict::Due,
        Name::Wait | Name::Idle => Verdict::Look,
        Name::Unknown => unknown,
    };
    // "까지\n제출하여": 줄만 바뀐 글은 이어 읽는다. 글머리표나 번호로 시작하는 줄은 다른 글이다.
    if line.get(next) == Some(&'\n') {
        let Some(below) = runs_on(line, next) else { return by_name(Verdict::Due) };
        next = below;
    }
    if line.get(next).is_none_or(|c| ".)）|※」".contains(*c)) {
        return by_name(Verdict::Due);
    }
    if starts_any(line, after, &COPULAS) || starts(line, next, "연장") {
        let deeds = (sentence_start(line, start)..start).any(|k| starts_any(line, k, &DEADLINE_DEEDS));
        return by_name(if deeds { Verdict::Due } else { Verdict::Look });
    }
    let stop = own_stop(line, all, after, sentence_stop(line, next));
    if line[next] == ',' {
        // "1차는 …까지, 2차는 …까지"
        if ends(line, back_gaps(line, stop), "까지") {
            return by_name(Verdict::Due);
        }
        if name.kind == Name::Idle {
            return Verdict::Look;
        }
    }
    let mut said = first_said(line, next, stop, false);
    // "…까지 집행을 완료하고, 잔액은 …까지 반납하여 주시기 바랍니다": 나란히 이은 말은 뒤의 해 달라는 말을 함께 갖는다.
    if said == Said::Nothing(true) {
        // "심사를 끝내고 …까지 신청을 받습니다"는 우리 쪽이 이어 하는 일이라, 뒤가 해 달라는 꼴일 때만이다.
        if let Some(d) = all.iter().find(|d| d.start == stop) {
            let (from, to) = (until_at(line, d.end).map_or(d.end, |i| i + 2), sentence_stop(line, d.end));
            if (from..to).any(|k| starts_any(line, k, &ASK_FORMS)) {
                said = first_said(line, from, to, false);
            }
        }
    }
    match name.kind {
        // "응시 자격: …까지 졸업한 사람"
        Name::Idle | Name::Wait if name.colon && !name.far => Verdict::Look,
        _ if said == Said::Asked => Verdict::Due,
        Name::Hand | Name::Open if said != Said::Blocked => Verdict::Due,
        Name::Unknown if said == Said::Told && surveys(line, start) && hands_in_later(line, after) => Verdict::Due,
        _ => Verdict::Look,
    }
}

/// "만족도 조사를 …까지 실시하오니 응답하여": 날짜 바로 앞이 답을 받는 일인가.
fn surveys(line: &[char], start: usize) -> bool {
    let j = name_end(line, lead_in(line, start).0);
    j > 1 && "을를은는".contains(line[j - 1]) && SURVEYS.iter().chain(&WAITS).any(|w| ends(line, j - 1, w))
}

/// 이은 두 날짜 뒤에서 내는 일을 말하는가. 내는 일이 아닌 말이 먼저 나오면 그 기간은 그 일의 것이다.
fn hands_in_later(line: &[char], end: usize) -> bool {
    let stop = sentence_stop(line, end);
    for k in end..stop {
        if NOT_HAND_INS.iter().chain(&TERMS).any(|w| starts(line, k, w)) {
            return false;
        }
        let Some(w) = HAND_INS.iter().chain(&["응답"]).find(|w| starts(line, k, w)) else { continue };
        let rest = k + w.chars().count();
        let last = skip_spaces(line, rest);
        // "신청받은 서류"는 이미 받은 것이다.
        let done = starts_any(line, last, &["받은", "받았"]);
        if last >= stop || line[last] == ')' || (!done && starts_any(line, rest, &HAND_IN_FORMS)) {
            return true;
        }
    }
    false
}

/// 이은 두 날짜(`start`~`end`)가 내는 일의 기간인가. 뒤에서도 내는 일을 말하지 않으면 그냥 행사의 기간이라 내지 않는다.
fn judge_range(line: &[char], all: &[Date], start: usize, end: usize) -> Verdict {
    let name = name_before(line, start);
    let mut after = until_at(line, end).map_or(end, |i| i + 2);
    if name.inside && matches!(line.get(after), Some(')' | '）')) {
        after += 1;
    }
    // "…까지\n중단합니다"
    if until_at(line, end).is_some() {
        after = runs_on(line, skip_spaces(line, after)).unwrap_or(after);
    }
    let said = first_said(line, after, own_stop(line, all, after, sentence_stop(line, after)), true);
    let later = if hands_in_later(line, end) { Verdict::Look } else { Verdict::No };
    match name.kind {
        // "신청 기간(…)에 접수된 신청서"
        Name::Hand if said == Said::Blocked || (name.inside && said == Said::Describes) => Verdict::Look,
        Name::Hand => Verdict::Due,
        // "실태 조사(3. 9. ~ 3. 11.)를 마친 뒤 … 제출"
        _ if name.inside => Verdict::No,
        Name::Open => if said == Said::Blocked { Verdict::Look } else { Verdict::Due },
        _ if later == Verdict::Look && surveys(line, start) => Verdict::Due,
        Name::Wait => if later == Verdict::Look { Verdict::Due } else { Verdict::No },
        Name::Idle if !name.far => if old_idle(line, start) { Verdict::No } else { later },
        // "체험 교실: 3. 9. ~ 3. 11., 신청은 전화로": 쉼표로 나뉜 말은 이 기간의 것인지 모른다.
        _ if said == Said::Asked && !(name.colon && line.get(skip_spaces(line, after)).is_some_and(|c| ",/(（※".contains(*c))) => Verdict::Due,
        _ => later,
    }
}

/// 날짜 앞의 이름이 "휴관 기간"·"교육 일시"처럼 `NOT_HAND_INS`나 `TERMS`의 기간인가.
fn old_idle(line: &[char], start: usize) -> bool {
    let mut j = name_end(line, lead_in(line, start).0);
    j -= usize::from(j > 0 && "은는".contains(line[j - 1]));
    if let Some(w) = PERIOD_TAILS.iter().find(|w| ends(line, j, w)) {
        j = back_gaps(line, j - w.chars().count());
    }
    NOT_HAND_INS.iter().chain(&TERMS).any(|w| ends(line, j, w))
}

/// 앞 날짜 없이 `~`만 앞에 있는 날(`(~10/18)`)은 기간의 끝 날처럼 앞의 이름으로 정한다.
fn judge_lone(line: &[char], start: usize) -> Verdict {
    match name_before(line, start).kind {
        Name::Hand | Name::Open => Verdict::Due,
        Name::Idle => Verdict::No,
        _ if old_idle(line, start) => Verdict::No,
        _ => Verdict::Look,
    }
}

/// 같은 줄의 날짜 앞에 글자가 있는가. 줄머리의 물결표는 윗줄이나 옆 칸에서 시작한 기간의 끝이다.
fn named_on_line(line: &[char], start: usize) -> bool {
    line[..start].iter().rev().take_while(|&&c| c != '\n').any(|c| c.is_alphabetic())
}

/// "재지정 기한(…)이 도래함에 따라": 괄호 속 날 뒤에서 끝나 간다고만 말한다.
fn lapsing(line: &[char], end: usize) -> bool {
    let at = skip_spaces(line, end);
    if !matches!(line.get(at), Some(')' | '）')) {
        return false;
    }
    let mut at = skip_spaces(line, at + 1);
    at = skip_spaces(line, at + usize::from(line.get(at).is_some_and(|c| "이가의".contains(*c))));
    starts_any(line, at, &LAPSING)
}

/// "18:00에 마감됩니다": "까지"가 없어도 마감이 풀이말이면 그 날이 기한이다.
fn closes(line: &[char], end: usize) -> bool {
    let at = skip_spaces(line, end);
    let word = skip_spaces(line, at + 1);
    starts_any(line, at, &["에 ", "로 "]) && starts(line, word, "마감") && starts_any(line, word + 2, &CLOSING_FORMS) && !narrated(line, word)
}

/// 해마다 돌아오는 날인가: 같은 문장의 앞에 "매년"이 있고, 연도도 요일도 없고, 이번에 해 달라는 말도 없다.
fn yearly(line: &[char], all: &[Date], k: usize, end: usize) -> bool {
    let d = &all[k];
    // "매년 1월 31일, 3월 31일까지"
    let listed = k.checked_sub(1).map(|p| &all[p]).is_some_and(|p| {
        let between: String = line[p.end..d.start].iter().filter(|c| !c.is_whitespace()).collect();
        ["", ",", "과", "와", "·", "및"].contains(&between.as_str()) && EACH_YEAR.iter().any(|w| ends(line, back_gaps(line, p.start), w))
    });
    let from = sentence_start(line, d.start);
    let every = (from..d.start).any(|k| starts_any(line, k, &EACH_YEAR));
    let weekday = (d.start..end).any(|k| weekday_paren(line, k) || starts(line, k, "요일"));
    let now = (from..sentence_stop(line, end)).any(|k| starts_any(line, k, &["바랍", "주시", "주십", "주세요"]));
    listed || (every && !d.year && !weekday && !now)
}

/// "별지 서식 1. 2. 3.까지", "문항 1.1.~1.5.": 번호를 세는 이름 뒤의 작은 수는 날짜가 아닐 수 있다.
fn numbered(line: &[char], d: &Date) -> bool {
    let small = !d.year && !d.words && d.md.0 < 10 && d.md.1 < 10 && !(d.start..d.end).any(|k| weekday_paren(line, k));
    let mut j = back_gaps(line, d.start);
    while j > 1 && line[j - 1] == '.' && line[j - 2].is_ascii_digit() {
        j = back_gaps(line, j - 2);
    }
    small && NUMBERED.iter().any(|w| ends(line, j, w))
}

/// 판단의 답. `end`는 낼 글의 끝, `span`은 이은 두 날짜인가.
pub(super) struct Judged {
    pub(super) verdict: Verdict,
    pub(super) end: usize,
    pub(super) span: bool,
}

/// 날짜 `k`(이은 날짜면 그 기간)가 기한인가. `label`은 바로 앞의 이름표다("제출기한:"). 모든 길이 여기서 만난다.
pub(super) fn judge(line: &[char], all: &[Date], k: usize, label: Option<(Label, bool)>) -> Judged {
    let d = &all[k];
    let told = |verdict: Verdict, end: usize, span: bool| {
        let unsure = verdict == Verdict::Due && (yearly(line, all, k, end) || numbered(line, d));
        let verdict = if unsure { Verdict::Look } else { verdict };
        Judged { verdict, end, span }
    };
    if let Some(end) = span_end(line, all, k).filter(|&e| !dated_only(line, e)) {
        let verdict = if label.is_some() {
            Verdict::Due
        } else if former(line, end) || narrated(line, end) {
            Verdict::No
        } else {
            judge_range(line, all, d.start, end)
        };
        if verdict != Verdict::No {
            return told(verdict, end, true);
        }
    }
    let open = range_after(line, d.end).is_none() && !dated_only(line, d.end) && !former(line, d.end);
    if open && (closes(line, d.end) || label.is_some_and(|(kind, led)| kind == Label::Due || led)) {
        return told(if lapsing(line, d.end) { Verdict::Look } else { Verdict::Due }, d.end, false);
    }
    if open && until_at(line, d.end).is_none() && lone_wave(line, d.start, &all[..k]) && named_on_line(line, d.start) {
        let verdict = if term_end(line, d.start) || narrated(line, d.end) { Verdict::No } else { judge_lone(line, d.start) };
        return told(verdict, d.end, false);
    }
    let end = all[shared(line, all, k)].end;
    let verdict = if !until(line, end) || range_end(line, d.start, &all[..k]) || term_end(line, d.start) {
        Verdict::No
    } else if label.is_some() {
        Verdict::Due
    } else {
        judge_until(line, all, d.start, end)
    };
    told(verdict, d.end, false)
}
