//! 한 줄에서 고친 낱말을 다른 줄에도 퍼뜨리는 규칙(R3b). 글만 보고 정하고, 파일·잠금은 모른다.
//!
//! **무엇을 고쳤나**([`find`]): 줄을 빈칸으로 나눠 앞뒤의 같은 낱말을 떼고 남은 가운데(앞뒤 모두 [`MAX_WORDS`]낱말까지)를 본다.
//! - 앞뒤 문장부호를 떼고, 양쪽에 똑같이 붙은(또는 받침만 다른 짝인) 조사를 뗀 것이 고친 낱말이다: "행전실에서" → "행정실에서"는
//!   "행전실" → "행정실".
//! - 은·는·이·가·을·를·의·도·나로 끝나는 이름은 조사와 헷갈린다. 떼지 않은 꼴에 조사가 또 붙은 곳("김영도가")이 녹음에
//!   있으면 이름의 끝으로 본다.
//! - 조사나 말끝만 고친 것("학교가" → "학교는", "진행한" → "진행할"), 넣거나 뺀 것, 문장부호만 고친 것은 그 줄만의 일이다.
//! - 한 글자 낱말, 숫자가 든 것, 요일, 서술어("있습니다"), 어디에나 나오는 말("그래서")도 퍼뜨리지 않는다. 다른 줄에서는
//!   맞게 받아 적은 것이기 쉽다.
//!
//! **어디를 바꾸나**([`swap`]): 낱말이 **앞에서부터** 맞고 뒤에 조사(님·씨·들 포함)만 이어진 곳. "이사"를 고쳐도 "이사장"은
//! 그대로다. 받침이 달라지면 조사도 맞춘다("북바이트를" → "북발틱을").

use std::ops::Range;

/// 한 번에 퍼뜨릴 수 있는 낱말 묶음의 크기.
const MAX_WORDS: usize = 3;
/// 이어 붙는 조사의 수("에서부터는").
const MAX_JOSA: usize = 3;

/// 고친 낱말 하나. 사람 이름일 수 있어 `Debug`를 두지 않는다.
#[derive(Clone, PartialEq, Eq)]
pub struct Pair {
    pub from: String,
    pub to: String,
}

/// 고친 낱말과, 새 줄에서 이미 고쳐진 자리(바이트).
pub struct Found {
    pub pair: Pair,
    pub done: Vec<Range<usize>>,
}

/// 받침이 있을 때 / 없을 때.
const PAIRS: [(&str, &str); 19] = [
    ("은", "는"),
    ("이", "가"),
    ("을", "를"),
    ("과", "와"),
    ("으로", "로"),
    ("으로서", "로서"),
    ("으로써", "로써"),
    ("이나", "나"),
    ("이랑", "랑"),
    ("이라고", "라고"),
    ("이라는", "라는"),
    ("이라도", "라도"),
    ("이라면", "라면"),
    ("이라며", "라며"),
    ("이라서", "라서"),
    ("이란", "란"),
    ("이든지", "든지"),
    ("이에요", "예요"),
    ("이었습니다", "였습니다"),
];

/// 받침을 가리지 않는 조사와, 이름씨 바로 뒤에 오는 "이다" 꼴.
const PLAIN: [&str; 42] = [
    "의", "도", "만", "에", "에서", "에게", "에게서", "께", "께서", "한테", "한테서", "하고", "부터", "까지", "마다", "조차", "마저",
    "밖에", "보다", "처럼", "같이", "만큼", "대로", "뿐", "요", "이요", "입니다", "입니까", "이고", "이며", "이지만", "인데", "인데요",
    "인가요", "인지", "이니까", "이죠", "이지요", "이자", "이다", "이신", "이십니다",
];

/// 뒤에 다른 조사가 오지 않는 것("요"만 온다).
const CLOSING: [&str; 27] = [
    "은", "는", "이", "가", "을", "를", "의", "도", "이나", "나", "입니다", "입니까", "이고", "이며", "이지만", "인데", "인가요", "인지",
    "이니까", "이죠", "이지요", "이다", "이에요", "예요", "이었습니다", "였습니다", "이십니다",
];

/// 이름 바로 뒤에 붙는 말.
const AFTER_NAME: [&str; 3] = ["님", "씨", "들"];

/// 하다·되다와 "적"이 바뀌는 꼴. 앞쪽 두 글자 이상이 같고 뒤가 양쪽 다 이 안(또는 조사·빈 것)이면 말끝만 고친 것이다.
const ENDINGS: [&str; 57] = [
    "한", "할", "함", "해", "하는", "하던", "하고", "하며", "하면", "하여", "해서", "해야", "해요", "하게", "하지", "하기", "했던", "했고",
    "했지만", "하지만", "하려고", "하려면", "하니", "하니까", "하도록", "하거나", "하는데", "했는데", "된", "될", "됨", "돼", "되는", "되던",
    "되고", "되며", "되면", "되어", "돼서", "되어서", "돼야", "되게", "되지", "되기", "됐던", "됐고", "됐지만", "되지만", "되도록", "되거나",
    "되는데", "됐는데", "적", "적인", "적으로", "적이고", "시킨",
];

/// 서술어로 보는 끝. "다"는 [`predicate`]가 따로 본다.
const PREDICATE: [&str; 46] = [
    "니까", "을까", "할까", "될까", "어요", "아요", "여요", "해요", "세요", "네요", "데요", "게요", "까요", "와요", "봐요", "돼요", "줘요",
    "져요", "려요", "래요", "대요", "예요", "죠", "지요", "하면", "되면", "으면", "해서", "아서", "어서", "여서", "와서", "가서", "돼서", "지만",
    "는데", "은데", "한데", "던데", "도록", "려고", "면서", "거나", "므로", "있고", "없고",
];

/// 어디에나 나오는 말. 한 곳에서 잘못 들었어도 다른 곳은 맞기 쉽다.
const COMMON: [&str; 62] = [
    "그래서", "그런데", "그리고", "하지만", "그러면", "그러니까", "그럼", "그냥", "그거", "이거", "저거", "그것", "이것", "저것", "여기", "거기",
    "저기", "우리", "저희", "제가", "내가", "네가", "이제", "지금", "오늘", "내일", "어제", "모레", "이번", "다음", "지난", "여러분", "무엇",
    "누가", "언제", "어디", "어떻게", "이렇게", "그렇게", "저렇게", "아주", "매우", "너무", "정말", "진짜", "조금", "많이", "다시", "먼저",
    "나중", "모두", "전부", "각각", "서로", "또한", "또는", "혹은", "오전", "오후", "아니", "이런", "그런",
];

/// 받침: 없음 0, ㄹ 8, 그 밖은 다른 값. 한글 낱자가 아니면 모른다(`None`).
fn batchim(c: char) -> Option<u32> {
    ('가'..='힣').contains(&c).then(|| (c as u32 - '가' as u32) % 28)
}

/// 이 글자 뒤에 이 조사가 올 수 있는가. 한글이 아니면 가리지 않는다.
fn agrees(josa: &str, before: char) -> bool {
    let Some(b) = batchim(before) else { return true };
    let closed = if josa.starts_with("으로") || josa.starts_with('로') { b != 0 && b != 8 } else { b != 0 };
    match PAIRS.iter().find(|(a, z)| *a == josa || *z == josa) {
        Some((a, _)) => closed == (*a == josa),
        None => true,
    }
}

/// `rest`가 조사로만 이어졌으면 그 첫 조사. `before`는 앞말의 끝 글자 후보(하나라도 맞으면 된다).
fn josa_run(rest: &str, before: &[char], left: usize) -> Option<&'static str> {
    let mut all: Vec<&'static str> = PAIRS.iter().flat_map(|(a, z)| [*a, *z]).chain(PLAIN).filter(|j| rest.starts_with(j)).collect();
    all.sort_by_key(|j| std::cmp::Reverse(j.len()));
    all.into_iter().find(|j| {
        let more = &rest[j.len()..];
        let fits = before.iter().any(|c| agrees(j, *c));
        let ends = more.is_empty() || (CLOSING.contains(j) && more == "요");
        fits && (ends || (left > 1 && !CLOSING.contains(j) && josa_run(more, &last(j), left - 1).is_some()))
    })
}

fn last(s: &str) -> Vec<char> {
    s.chars().last().into_iter().collect()
}

/// 낱말 뒤에 붙을 수 있는 말인가: `[님·씨·들] 조사…`(빈 글 포함).
fn follows(rest: &str, before: &[char]) -> bool {
    let alone = |rest: &str, before: &[char]| rest.is_empty() || josa_run(rest, before, MAX_JOSA).is_some();
    alone(rest, before) || AFTER_NAME.iter().any(|n| rest.strip_prefix(n).is_some_and(|r| alone(r, &last(n))))
}

/// 낱말이 바뀌어 받침이 달라졌으면 뒤따르는 조사도 맞춘다.
fn refit(rest: &str, from: &str, to: &str) -> String {
    let (Some(f), Some(t)) = (from.chars().last(), to.chars().last()) else { return rest.to_string() };
    if let Some(j) = josa_run(rest, &[f, t], MAX_JOSA).filter(|j| !agrees(j, t)) {
        if let Some((a, z)) = PAIRS.iter().find(|(a, z)| *a == j || *z == j) {
            return format!("{}{}", if *a == j { z } else { a }, &rest[j.len()..]);
        }
    }
    rest.to_string()
}

/// `word`가 낱말로 놓인 곳(앞이 낱말의 처음, 뒤는 조사뿐)과 그 뒤에 붙은 말. `to`는 조사가 맞는지 볼 때 함께 본다.
fn places<'t>(text: &'t str, word: &str, to: &str) -> Vec<(Range<usize>, &'t str)> {
    let before = [last(word), last(to)].concat();
    let mut out: Vec<(Range<usize>, &str)> = Vec::new();
    for (at, _) in text.match_indices(word) {
        let starts = !text[..at].chars().next_back().is_some_and(char::is_alphanumeric);
        let end = at + word.len();
        let rest = &text[end..];
        let rest = &rest[..rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len())];
        if starts && follows(rest, &before) {
            out.push((at..end, rest));
        }
    }
    out
}

/// 글에서 낱말을 바꾼다. 바뀐 글과 바꾼 곳의 수(없으면 `None`). `done`과 겹치는 곳과 이미 새 낱말인 곳은 건너뛴다.
pub fn swap(text: &str, pair: &Pair, done: &[Range<usize>]) -> Option<(String, usize)> {
    let over = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
    let already: Vec<Range<usize>> = text.match_indices(pair.to.as_str()).map(|(i, w)| i..i + w.len()).collect();
    let mut out = String::new();
    let (mut upto, mut count) = (0, 0);
    for (at, rest) in places(text, &pair.from, &pair.to) {
        if done.iter().chain(&already).any(|d| over(d, &at)) {
            continue;
        }
        out.push_str(&text[upto..at.start]);
        out.push_str(&pair.to);
        out.push_str(&refit(rest, &pair.from, &pair.to));
        upto = at.end + rest.len();
        count += 1;
    }
    out.push_str(&text[upto..]);
    (count > 0).then_some((out, count))
}

/// 고치기 앞뒤의 줄에서 퍼뜨릴 낱말을 찾는다. `all`은 고치기 앞의 모든 줄(이름의 끝인지 조사인지 볼 때 쓴다).
pub fn find(before: &str, after: &str, all: &[&str]) -> Option<Found> {
    let (a, b) = (words(before), words(after));
    let same = |x: &Range<usize>, y: &Range<usize>| before[x.clone()] == after[y.clone()];
    let head = a.iter().zip(&b).take_while(|(x, y)| same(x, y)).count();
    let (a, b) = (&a[head..], &b[head..]);
    let foot = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| same(x, y)).count();
    let (a, b) = (&a[..a.len() - foot], &b[..b.len() - foot]);
    // 같은 낱말을 한 줄에서 여러 번 고쳤다.
    if a.len() == b.len() && a.len() > 1 {
        let changed: Vec<_> = a.iter().zip(b).filter(|(x, y)| !same(x, y)).collect();
        let pairs: Option<Vec<Pair>> = changed.iter().map(|(x, y)| pair(&before[(*x).clone()], &after[(*y).clone()], all)).collect();
        if let Some(pair) = pairs.filter(|p| p.windows(2).all(|w| w[0] == w[1])).and_then(|mut p| p.pop()) {
            return Some(Found { pair, done: changed.into_iter().map(|(_, y)| y.clone()).collect() });
        }
    }
    if a.is_empty() || b.is_empty() || a.len() > MAX_WORDS || b.len() > MAX_WORDS {
        return None;
    }
    let span = |r: &[Range<usize>]| r[0].start..r[r.len() - 1].end;
    let pair = pair(&before[span(a)], &after[span(b)], all)?;
    Some(Found { pair, done: vec![span(b)] })
}

/// 빈칸으로 나눈 낱말들의 자리.
fn words(s: &str) -> Vec<Range<usize>> {
    s.split_whitespace().map(|w| w.as_ptr() as usize - s.as_ptr() as usize).zip(s.split_whitespace()).map(|(i, w)| i..i + w.len()).collect()
}

/// 바뀐 글 한 쌍에서 낱말을 고른다. 퍼뜨릴 만하지 않으면 `None`.
fn pair(a: &str, b: &str, all: &[&str]) -> Option<Pair> {
    let bare = |s: &'_ str| s.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let (a, b) = (bare(a), bare(b));
    if a == b || a.is_empty() || b.is_empty() || ending_only(&a, &b) {
        return None;
    }
    let (from, to) = stems(&a, &b, all)?;
    let long = from.chars().filter(|c| c.is_alphanumeric()).count() >= 2;
    let end = from.split_whitespace().next_back().unwrap_or_default();
    let whole = a.split_whitespace().next_back().unwrap_or_default();
    let ours = long
        && !from.chars().any(char::is_numeric)
        && !end.ends_with("요일")
        && !predicate(end)
        && !predicate(whole)
        && !(COMMON.contains(&from.as_str()) || COMMON.contains(&a.as_str()));
    ours.then_some(Pair { from, to })
}

/// 하다·되다의 꼴이나 조사만 바뀌었는가.
fn ending_only(a: &str, b: &str) -> bool {
    let shared = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let cut = |s: &str, n: usize| s.chars().skip(n).collect::<String>();
    (2..=shared).any(|n| {
        let before: Vec<char> = a.chars().nth(n - 1).into_iter().collect();
        let (x, y) = (cut(a, n), cut(b, n));
        let form = |s: &str| ENDINGS.contains(&s);
        (form(&x) && (form(&y) || follows(&y, &before))) || (form(&y) && follows(&x, &before))
    })
}

/// 조사를 뗀 앞말의 길이(바이트)들. 긴 조사를 뗀 것부터. 앞말은 두 글자 이상.
fn cuts(s: &str) -> Vec<usize> {
    let word = s.rfind(char::is_whitespace).map_or(0, |i| i + 1);
    s.char_indices()
        .skip(2)
        .map(|(i, _)| i)
        .filter(|&i| i > word && s[..i].chars().last().is_some_and(|c| follows(&s[i..], &[c])))
        .collect()
}

/// 조사 짝을 하나로: 받침이 있을 때의 꼴로 적는다.
fn canon(tail: &str) -> String {
    let mut pairs: Vec<_> = PAIRS.iter().collect();
    pairs.sort_by_key(|(_, z)| std::cmp::Reverse(z.len()));
    match pairs.into_iter().find(|(a, z)| !tail.starts_with(a) && tail.starts_with(z)) {
        Some((a, z)) => format!("{a}{}", &tail[z.len()..]),
        None => tail.to_string(),
    }
}

/// 양쪽에서 조사를 뗀 낱말. 조사만 고쳤거나 어느 쪽인지 알 수 없으면 `None`.
fn stems(a: &str, b: &str, all: &[&str]) -> Option<(String, String)> {
    let whole = Some((a.to_string(), b.to_string()));
    if is_name_end(a, all) || is_name_end(b, all) {
        return whole;
    }
    let (ca, cb) = (cuts(a), cuts(b));
    for &i in &ca {
        if let Some(&j) = cb.iter().find(|&&j| canon(&a[i..]) == canon(&b[j..])) {
            return (a[..i] != b[..j]).then(|| (a[..i].to_string(), b[..j].to_string()));
        }
    }
    let same_len = |x: &str, y: &str| x.chars().count() == y.chars().count();
    match (ca.first(), cb.first()) {
        (None, None) => whole,
        // 낱말과 조사를 함께 고쳤다.
        (Some(&i), Some(&j)) => (a[..i] != b[..j]).then(|| (a[..i].to_string(), b[..j].to_string())),
        // 한쪽만 조사로 끝난다: 길이가 맞으면 조사를 빼거나 붙인 것이고, 끝 글자가 바뀐 것이면 새 낱말의 끝이다.
        (Some(&i), None) => (!b.starts_with(&a[..i]) && same_len(&a[..i], b)).then(|| (a[..i].to_string(), b.to_string())),
        (None, Some(&j)) if a.starts_with(&b[..j]) && a.len() > j => whole,
        (None, Some(&j)) => (!a.starts_with(&b[..j]) && same_len(a, &b[..j])).then(|| (a.to_string(), b[..j].to_string())),
    }
}

/// 조사처럼 보이는 끝 글자가 낱말의 일부인가: 그 꼴 그대로에 조사가 또 붙은 곳이 있다("김영도가").
fn is_name_end(word: &str, all: &[&str]) -> bool {
    let Some((at, end)) = word.char_indices().next_back() else { return false };
    let tail = end.to_string();
    if !CLOSING.contains(&tail.as_str()) {
        return false;
    }
    let before = last(&word[..at]);
    all.iter().flat_map(|t| places(t, word, word)).any(|(_, rest)| {
        !rest.is_empty() && rest != "요" && josa_run(&format!("{tail}{rest}"), &before, MAX_JOSA + 1).is_none()
    })
}

/// 서술어로 끝나는가.
fn predicate(word: &str) -> bool {
    if let Some(stem) = word.strip_suffix('다') {
        // "캐나다"·"바다"는 남긴다.
        return stem.chars().last().is_some_and(|c| batchim(c).is_some_and(|b| b != 0) || "니하되이오가보크주르시지기리두추".contains(c));
    }
    PREDICATE.iter().any(|p| word.ends_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 고친 낱말("앞>뒤"). 퍼뜨리지 않으면 빈 글.
    fn word(before: &str, after: &str, all: &[&str]) -> String {
        find(before, after, all).map_or_else(String::new, |f| format!("{}>{}", f.pair.from, f.pair.to))
    }

    fn put(text: &str, from: &str, to: &str) -> String {
        swap(text, &Pair { from: from.into(), to: to.into() }, &[]).map_or_else(|| text.to_string(), |(t, _)| t)
    }

    #[test]
    fn fixed_word_is_found_without_its_josa_and_punctuation() {
        for (a, b, want) in [
            ("어제 행전실에서 받았습니다.", "어제 행정실에서 받았습니다.", "행전실>행정실"),
            ("행전실", "행정실", "행전실>행정실"),
            ("그건 행전실.", "그건 '행정실'.", "행전실>행정실"),
            ("북바이트를 봅니다", "북발틱을 봅니다", "북바이트>북발틱"),
            ("김민수님이 옵니다", "김민서님이 옵니다", "김민수>김민서"),
            ("행전실은 멉니다", "행정실이 멉니다", "행전실>행정실"),
            ("행전실은 멉니다", "행정실 멉니다", "행전실>행정실"),
            ("행정 실에서 합니다", "행정실에서 합니다", "행정 실>행정실"),
            ("서울 행전실에서 합니다", "서울시 행정실에서 합니다", "서울 행전실>서울시 행정실"),
            ("지피티로 씁니다", "GPT로 씁니다", "지피티>GPT"),
            ("북바이트해는 넓습니다", "북발트해는 넓습니다", "북바이트해>북발트해"),
            ("신청서를 냅니다", "신정서를 냅니다", "신청서>신정서"),
            ("회의에서 정했습니다", "회이에서 정했습니다", "회의>회이"),
        ] {
            assert_eq!(word(a, b, &[a]), want, "{a} → {b}");
        }
    }

    #[test]
    fn name_that_ends_like_a_josa_is_kept_whole() {
        // 받침과 맞지 않는 조사는 조사가 아니다.
        assert_eq!(word("박지은 선생님", "박지원 선생님", &["박지은 선생님"]), "박지은>박지원");
        assert_eq!(word("김민수 선생님", "김민도 선생님", &["김민수 선생님"]), "김민수>김민도");
        // 다른 곳에 조사가 또 붙어 있으면 이름의 끝이다.
        let seen = ["김영도 선생님", "김영도가 말했습니다"];
        assert_eq!(word(seen[0], "김용도 선생님", &seen), "김영도>김용도");
        assert_eq!(word(seen[0], "김영은 선생님", &seen), "김영도>김영은");
        // 알 수 없으면 퍼뜨리지 않는다.
        assert_eq!(word("김영도 선생님", "김영은 선생님", &["김영도 선생님", "김영도 씨"]), "");
        // "한국이라고"는 "한국이" 뒤에 조사가 붙은 것이 아니다.
        let seen = ["한국이 이겼습니다", "한국이라고 했습니다"];
        assert_eq!(word(seen[0], "중국이 이겼습니다", &seen), "한국>중국");
    }

    #[test]
    fn grammar_only_changes_stay_in_that_line() {
        for (a, b) in [
            ("학교가 멉니다", "학교는 멉니다"),
            ("학교가 멉니다", "학교 멉니다"),
            ("학교 멉니다", "학교도 멉니다"),
            ("진행한 일", "진행할 일"),
            ("진행하는 일", "진행하던 일"),
            ("진행 일", "진행한 일"),
            ("효과적인 방법", "효과적으로 방법"),
            ("자료가 있습니다.", "자료가 없습니다."),
            ("자료가 있다", "자료가 없다"),
            ("그러면 하면 좋겠어요", "그러면 해도 좋겠어요"),
            ("그래서 갑니다", "그러나 갑니다"),
            ("오늘 합니다", "내일 합니다"),
            ("금요일까지 냅니다", "목요일까지 냅니다"),
            ("3층에서 봅니다", "4층에서 봅니다"),
            ("그 사람", "이 사람"),
            ("행정실", "행정실."),
            ("자료를 냅니다", "자료를 빨리 냅니다"),
            ("자료를 빨리 냅니다", "자료를 냅니다"),
            ("하나 둘 셋 넷 다섯", "여섯 일곱 여덟 아홉 열"),
            ("같은 줄", "같은 줄"),
            ("지운 줄", ""),
            ("", "넣은 줄"),
        ] {
            assert_eq!(word(a, b, &[a]), "", "{a} → {b}");
        }
    }

    #[test]
    fn other_places_change_with_their_josa() {
        for (text, want) in [
            ("행전실에서부터는 행전실, 행전실", "행정실에서부터는 행정실, 행정실"),
            ("행전실입니다. '행전실'도요", "행정실입니다. '행정실'도요"),
            ("교무실/행전실(본관)", "교무실/행정실(본관)"),
            ("행전실만이 행전실하고", "행정실만이 행정실하고"),
        ] {
            assert_eq!(put(text, "행전실", "행정실"), want);
        }
        assert_eq!(put("김민수님은 김민수씨가 김민수의", "김민수", "김민서"), "김민서님은 김민서씨가 김민서의");
        assert_eq!(put("행정 실로 행정 실장", "행정 실", "행정실"), "행정실로 행정 실장");
    }

    #[test]
    fn josa_follows_the_new_final_consonant() {
        let list = "바이트는 바이트가 바이트를 바이트와 바이트로 바이트나 바이트라고 바이트예요 바이트에";
        assert_eq!(put(list, "바이트", "발틱"), "발틱은 발틱이 발틱을 발틱과 발틱으로 발틱이나 발틱이라고 발틱이에요 발틱에");
        assert_eq!(put("발틱은 발틱으로 발틱과", "발틱", "바이트"), "바이트는 바이트로 바이트와");
        // ㄹ 받침 뒤는 "로".
        assert_eq!(put("서웅으로 서웅을", "서웅", "서울"), "서울로 서울을");
        // 한글이 아니면 그대로 둔다.
        assert_eq!(put("지피티를 지피티로", "지피티", "GPT"), "GPT를 GPT로");
        // 잘못 들은 낱말에 조사는 제대로 붙은 경우.
        assert_eq!(put("김민수이 말했습니다", "김민수", "김민숙"), "김민숙이 말했습니다");
    }

    #[test]
    fn part_of_a_longer_word_is_left_alone() {
        for (text, from, to) in [
            ("이사장이 이사회에서 대이사를 이사장님", "이사", "감사"),
            ("총무과 총무부장", "총무", "총부"),
            ("소설가 세종로", "소설", "소실"),
            ("세종로 세종대왕", "세종", "세정"),
            ("행전실장 구행전실", "행전실", "행정실"),
        ] {
            assert_eq!(put(text, from, to), text, "{from}");
        }
        assert_eq!(put("이사님과 이사장", "이사", "감사"), "감사님과 이사장");
    }

    #[test]
    fn already_right_places_are_not_changed_twice() {
        assert_eq!(put("행정 업무는 행정에", "행정", "행정 업무"), "행정 업무는 행정 업무에");
        // 고친 자리는 다시 보지 않는다.
        let (a, b) = ("행정은 행정이 행정을 압니다", "행정 업무는 행정이 행정을 압니다");
        let f = find(a, b, &[a]);
        assert!(f.is_none_or(|f| swap(b, &f.pair, &f.done).is_none_or(|(t, _)| !t.contains("업무 업무"))));
    }

    #[test]
    fn same_word_twice_in_the_edited_line() {
        let a = "행전실은 먼저, 행전실에서 나중에 행전실로";
        // 한 곳만 고쳤으면 나머지가 바뀐다.
        let b = "행정실은 먼저, 행전실에서 나중에 행전실로";
        let f = find(a, b, &[a]).unwrap_or_else(|| panic!("찾는다"));
        let (text, n) = swap(b, &f.pair, &f.done).unwrap();
        assert_eq!((text.as_str(), n, f.done.len()), ("행정실은 먼저, 행정실에서 나중에 행정실로", 2, 1));
        // 여러 곳을 똑같이 고쳤으면 그 낱말이다.
        let c = "행정실은 먼저, 행정실에서 나중에 행정실로";
        let f = find(a, c, &[a]).unwrap_or_else(|| panic!("찾는다"));
        assert!(f.pair.from == "행전실" && f.pair.to == "행정실");
        assert_eq!(f.done.len(), 3);
        assert!(swap(c, &f.pair, &f.done).is_none());
    }
}
