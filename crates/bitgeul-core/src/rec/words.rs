//! 인식 결과를 낱말로 풀어 앞 결과와 견주고(어디까지 확정할까), 문장에 가까운 줄로 묶는다.
//!
//! whisper는 조각을 늘려 다시 들을 때마다 뒤쪽 글을 고쳐 쓴다. 그래서 연속한 두 결과가 똑같이 말한 앞부분만 믿는다. 이미
//! 확정한 글은 새 결과에서 글자로 맞춰 찾아 떼어 낸다(낱말 시각은 믿을 만하지 않다).

use super::RecLine;
use crate::stt::Seg;

/// 줄을 끊는 쉼(ms)과, 이보다 멀리 떨어진 낱말은 한 낱말짜리여도 한 줄로 묶지 않는 쉼.
const GAP_MS: u64 = 600;
const FAR_MS: u64 = 3_000;
/// 마침표 없이 길어진 줄(글자 수): 인식기가 숨을 끊은 곳에서 끊는 길이와, 어디서든 끊는 길이.
const LONG: usize = 50;
const LONGEST: usize = 120;
/// 되풀이로 보는 구절의 가장 긴 낱말 수와, 넘으면 맴도는 것으로 보는 횟수.
const PHRASE_MAX: usize = 8;
const REPEAT_MAX: usize = 3;

/// 낱말 하나. 시각은 녹음 처음부터(ms).
#[derive(Clone, PartialEq, Eq)]
pub struct Word {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    /// 인식기가 여기서 글 조각을 끊었다.
    breath: bool,
    /// 문장부호가 없어도 여기서 줄을 끊는다([`end_line`]).
    last: bool,
}

impl Word {
    /// 견줄 때 쓰는 글자(문장부호를 뺀다).
    fn key(&self) -> String {
        self.text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
    }

    /// 문장이 여기서 끝나는가. `1.` 같은 번호는 아니다.
    fn ends(&self) -> bool {
        if self.last {
            return true;
        }
        let t = self.text.trim_end_matches(['"', '\'', '”', '’', ')', '」', '』']);
        t.ends_with(['.', '?', '!', '…', '。']) && !t.trim_end_matches('.').chars().all(|c| c.is_ascii_digit())
    }
}

/// 조각(`from_ms`~`end_ms`)의 결과를 낱말로 푼다. 낱말의 시각은 글자 수로 나눈 어림이고 조각 밖으로 나가지 않는다.
/// 같은 구절이 세 번 넘게 이어지면(인식기가 제자리를 맴돈 것) 하나만 남기고, 결과가 온통 그것뿐이면 모두 버린다.
pub fn words(segs: &[Seg], from_ms: u64, end_ms: u64) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    for s in segs {
        let all: usize = s.text.split_whitespace().map(|w| w.chars().count()).sum();
        let at = |n: usize| (from_ms + s.start_ms + s.end_ms.saturating_sub(s.start_ms) * n as u64 / all.max(1) as u64).min(end_ms);
        let mut n = 0;
        for w in s.text.split_whitespace() {
            let start_ms = at(n);
            n += w.chars().count();
            out.push(Word { start_ms, end_ms: at(n), text: w.to_string(), breath: n == all, last: false });
        }
    }
    unloop(out)
}

fn unloop(words: Vec<Word>) -> Vec<Word> {
    let keys: Vec<String> = words.iter().map(Word::key).collect();
    let mut i = 0;
    while i < keys.len() {
        for len in 1..=PHRASE_MAX.min(keys.len() - i) {
            let phrase = &keys[i..i + len];
            let times = keys[i..].chunks_exact(len).take_while(|c| *c == phrase).count();
            if times > REPEAT_MAX {
                let rest = i + len * times;
                if i == 0 && keys.len() - rest < len {
                    return Vec::new();
                }
                let mut kept = words[..i + len].to_vec();
                kept.extend(unloop(words[rest..].to_vec()));
                return kept;
            }
        }
        i += 1;
    }
    words
}

/// 이미 확정한 글(`said`, [`keys`]로 모은 글자)이 `words`의 앞 몇 낱말인가: 글자가 가장 비슷한 곳을 고른다. 절반 넘게 다르면
/// 거기에 없는 것이다.
pub fn said_count(said: &str, words: &[Word]) -> usize {
    let said: Vec<char> = said.chars().collect();
    // row[i] = (said의 앞 i글자)와 (지금까지 본 글)의 편집 거리.
    let mut row: Vec<usize> = (0..=said.len()).collect();
    let mut best = (said.len(), 0);
    for (k, w) in words.iter().enumerate() {
        for g in w.key().chars() {
            let mut corner = row[0];
            row[0] += 1;
            for (i, s) in said.iter().enumerate() {
                let next = (corner + usize::from(*s != g)).min(row[i] + 1).min(row[i + 1] + 1);
                corner = std::mem::replace(&mut row[i + 1], next);
            }
        }
        if row[said.len()] < best.0 {
            best = (row[said.len()], k + 1);
        }
    }
    if best.0 * 2 > said.len() { 0 } else { best.1 }
}

/// 여기까지를 한 줄로 끊는다.
pub fn end_line(words: &mut [Word]) {
    if let Some(w) = words.last_mut() {
        w.last = true;
    }
}

/// 견줄 글자만 이어 붙인 것.
pub fn keys(words: &[Word]) -> String {
    words.iter().map(Word::key).collect()
}

/// 지금 확정해도 되는 앞 낱말의 수: 앞 결과와 똑같이 말한 곳 안에서 마지막 문장 끝까지. 조각의 맨 끝에 붙은 마침표는
/// 인식기가 지어낸 것일 수 있으므로 뒤에 낱말이 더 있어야 하고, 한 낱말짜리 문장은 다음 문장을 기다린다.
pub fn settled(prev: &[Word], now: &[Word]) -> usize {
    (2..=agreed(prev, now)).rev().find(|n| now[n - 1].ends()).unwrap_or(0)
}

/// 두 결과가 똑같이 말한 앞 낱말의 수(마지막 낱말은 아직 말하는 중일 수 있어 뺀다).
pub fn agreed(prev: &[Word], now: &[Word]) -> usize {
    prev.iter().zip(now).take_while(|(a, b)| a.key() == b.key()).count().min(now.len().saturating_sub(1))
}

/// 낱말들을 줄로 묶는다: 문장 끝이나 0.6초 넘는 쉼에서 끊고, 마침표 없이 길어지면 인식기가 숨을 끊은 곳에서 끊는다.
/// 한 낱말짜리 줄은 가까이 있는 이웃 줄에 붙인다.
pub fn lines(words: &[Word]) -> Vec<RecLine> {
    let gap = |i: usize| words[i].start_ms.saturating_sub(words[i - 1].end_ms);
    let mut groups: Vec<std::ops::Range<usize>> = Vec::new();
    let (mut from, mut len) = (0, 0);
    for i in 1..=words.len() {
        let last = &words[i - 1];
        len += last.text.chars().count();
        let end = i == words.len();
        let far = end || gap(i) >= FAR_MS;
        let brk = far || last.ends() || gap(i) >= GAP_MS || len >= LONGEST || (last.breath && len >= LONG);
        if !brk || (i - from == 1 && !far) {
            continue;
        }
        match groups.last_mut() {
            Some(g) if i - from == 1 && gap(from) < FAR_MS => g.end = i,
            _ => groups.push(from..i),
        }
        (from, len) = (i, 0);
    }
    let line = |g: std::ops::Range<usize>| RecLine {
        start_ms: words[g.start].start_ms,
        end_ms: words[g.end - 1].end_ms,
        text: text(&words[g]),
    };
    groups.into_iter().map(line).collect()
}

pub fn text(words: &[Word]) -> String {
    words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1초부터 낱말마다 0.5초인 글.
    fn said(text: &str) -> Vec<Word> {
        let n = text.split_whitespace().count() as u64;
        let mut w = words(&[Seg { start_ms: 0, end_ms: n * 500, text: text.into() }], 1_000, 1_000 + n * 500);
        for (i, w) in w.iter_mut().enumerate() {
            (w.start_ms, w.end_ms) = (1_000 + i as u64 * 500, 1_500 + i as u64 * 500);
        }
        w
    }

    fn texts(l: &[RecLine]) -> Vec<&str> {
        l.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn word_times_follow_letters_and_stay_inside() {
        let w = words(&[Seg { start_ms: 0, end_ms: 3_000, text: " 가나 다라마바 ".into() }], 10_000, 12_000);
        let got: Vec<_> = w.iter().map(|w| (w.start_ms, w.end_ms, w.text.as_str())).collect();
        assert_eq!(got, [(10_000, 11_000, "가나"), (11_000, 12_000, "다라마바")]);
    }

    #[test]
    fn only_what_two_results_agree_on_is_settled() {
        let prev = said("회의를 시작하겠습니다. 지난주 진행 사항");
        let now = said("회의를 시작하겠습니다. 지난 주 진행 상황부터 보겠습니다.");
        assert_eq!(settled(&prev, &now), 2);
        assert_eq!(settled(&[], &now), 0, "처음 들은 것은 아직");
        assert_eq!(settled(&said("회의를 시작합니다. 지난주"), &now), 0, "앞부분이 다르다");
        assert_eq!(settled(&said("회의를 시작하겠습니다."), &said("회의를 시작하겠습니다.")), 0, "맨 끝의 마침표는 믿지 않는다");
        assert_eq!(settled(&said("네. 알겠습니다"), &said("네. 알겠습니다 그러면")), 0, "한 낱말짜리 줄을 만들지 않는다");
        assert_eq!(settled(&said("네. 알겠습니다. 그러면"), &said("네. 알겠습니다. 그러면 다음")), 2);
    }

    #[test]
    fn settled_text_is_found_again_in_a_changed_result() {
        let done = keys(&said("회의를 시작하겠습니다."));
        // 띄어쓰기·문장부호·글자 하나가 달라져도 찾는다.
        for (now, rest) in [
            ("회의를 시작하겠습니다. 지난주부터", "지난주부터"),
            ("회의를 시작 하겠습니다, 지난주부터", "지난주부터"),
            ("회의 시작하겠습니다 지난주부터 보죠", "지난주부터 보죠"),
            ("회의를 시작하겠습니다.", ""),
        ] {
            let now = said(now);
            assert_eq!(text(&now[said_count(&done, &now)..]), rest);
        }
        assert_eq!(said_count("", &said("지난주부터 보죠")), 0);
        assert_eq!(said_count(&done, &said("전혀 다른 말입니다")), 0);
    }

    #[test]
    fn lines_are_sentences_not_words() {
        let one = |t: &str| lines(&said(t)).into_iter().map(|l| l.text).collect::<Vec<_>>();
        assert_eq!(one("회의를 시작합니다. 네. 지난주에는 3.5명이 왔습니다. 좋아요."), ["회의를 시작합니다.", "네. 지난주에는 3.5명이 왔습니다. 좋아요."]);
        assert_eq!(one("1. 첫째 안건입니다. 다음"), ["1. 첫째 안건입니다. 다음"]);
        assert_eq!(one("네."), ["네."]);
        assert!(one("").is_empty());
        // 마침표가 없어도 길어지면 인식기가 끊은 곳에서 끊는다.
        let texts_of = ["가나다라 마바사아 자차카타 파하", "거너더러 머버서어 저처커터 퍼허", "고노도로 모보소오 조초코토 포호", "구누두루 무부수우 주추쿠투 푸후", "그느드르 므브스으 즈츠크트 프흐"];
        let part = |i: u64| Seg { start_ms: i * 4_000, end_ms: (i + 1) * 4_000, text: texts_of[i as usize].into() };
        let l = lines(&words(&[part(0), part(1), part(2), part(3), part(4)], 0, 20_000));
        assert_eq!(l.iter().map(|l| (l.start_ms, l.end_ms)).collect::<Vec<_>>(), [(0, 16_000), (16_000, 20_000)]);
        // 멀리 떨어진 한 낱말은 붙이지 않는다.
        let mut w = said("다 됐습니다. 네.");
        (w[2].start_ms, w[2].end_ms) = (9_000, 9_500);
        assert_eq!(texts(&lines(&w)), ["다 됐습니다.", "네."]);
        // 마침표가 없어도 쉬면 끊는다.
        let mut w = said("그건 그렇고 다음 안건은");
        w[2].start_ms = 3_000;
        w[3].start_ms = 3_500;
        let l = lines(&w);
        assert_eq!(texts(&l), ["그건 그렇고", "다음 안건은"]);
        assert_eq!((l[0].start_ms, l[0].end_ms, l[1].start_ms), (1_000, 2_000, 3_000));
    }

    #[test]
    fn a_phrase_said_over_and_over_is_dropped() {
        let left = |t: &str| text(&said(t));
        assert_eq!(left("감사합니다. 감사합니다. 감사합니다. 감사합니다."), "");
        assert_eq!(left("그렇게 하죠. 네 알겠습니다 네 알겠습니다 네 알겠습니다 네 알겠습니다 네 알겠습니다 끝"), "그렇게 하죠. 네 알겠습니다 끝");
        assert_eq!(left("네 네 네 좋습니다"), "네 네 네 좋습니다", "세 번까지는 말일 수 있다");
    }
}
