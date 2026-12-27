//! 요청 말 읽기: 어디를 고치라는 말인지. 문서는 보지 않는다.
//!
//! 형태소를 가르지 않고 어절의 끝만 본다. 조사는 앞 글자의 받침으로 가린다: `을·은·이·과`는 받침 뒤에, `를·는·가·와`는 받침 없는 글자
//! 뒤에 온다. 그래서 `마을`, `평가`, `국가`, `전문가`는 저절로 한 낱말로 남고, 가릴 수 없는 것(`휴가`, `회의`)은 앞이 한 글자뿐이면
//! 낱말로 본다. 앞이 두 글자 이상이면 조사를 뗀 말로 찾는다: 뗀 말이 든 곳은 떼지 않은 말이 든 곳을 늘 품는다.

use super::sort::Sort;

/// 어절 끝의 조사.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Josa {
    /// 을·를
    Obj,
    /// 은·는·만·도
    Top,
    /// 이·가
    Sub,
    /// 의
    Of,
    /// 에·에서·에게
    At,
    /// 로·으로
    To,
    /// 와·과
    And,
}

struct Tok {
    /// 앞뒤 문장 부호를 뗀 어절. 따옴표 어절이면 닫는 따옴표 뒤에 붙은 글.
    text: String,
    quoted: Option<String>,
    /// 뒤에 쉼표가 붙었다.
    comma: bool,
}

/// 찾을 말 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Phrase {
    /// 조사를 뗀 낱말들. 앞의 것부터 빼 가며 찾는다.
    pub words: Vec<String>,
    /// 사람에게 말할 때는 `words[shown..]`.
    pub shown: usize,
    /// `…의`의 앞말. 이 말을 찾지 못하면 그것을 찾는다.
    pub owner: Option<String>,
    /// 끝말의 갈래와, 그것을 뗀 나머지(`회의 날짜` → `회의`).
    pub sort: Option<(Sort, Vec<String>)>,
    /// 꾸미는 말뿐이다(`어색한 부분`). 찾지 못해도 없는 말이라고 하지 않는다.
    pub vague: bool,
    pub link: Link,
}

/// 다른 말에 이어 적은 말인가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Link {
    Main,
    /// `장소와 담당자를`의 `장소`.
    Extra,
    /// `과`에서 가른 앞말. 한 낱말일 수도 있어(`교육과`) 너무 많으면 없던 것으로 한다.
    Maybe,
}

impl Phrase {
    fn of(words: Vec<String>) -> Phrase {
        Phrase { words, shown: 0, owner: None, sort: None, vague: false, link: Link::Main }
    }

    /// `담당자의 이름을`에서 `이름`이 없을 때 대신 찾을 `담당자`.
    pub fn owner_phrase(&self) -> Option<Phrase> {
        let word = self.owner.clone().filter(|w| !GENERIC.contains(&w.as_str()) && !STOP.contains(&w.as_str()))?;
        Some(Phrase::of(vec![word]))
    }

    /// 사람에게 보일 말.
    pub fn name(&self) -> String {
        self.words[self.shown..].join(" ")
    }
}

/// 읽은 요청.
#[derive(Debug, Default)]
pub(super) struct Ask {
    /// 모두·전부·다
    pub all: bool,
    /// 문서 전체
    pub whole: bool,
    /// 이 문단, 여기
    pub here: bool,
    /// 커서 자리가 아닌 곳(위 문단, 다음 줄)
    pub elsewhere: bool,
    /// 따옴표 안의 찾을 말.
    pub quoted: Vec<Phrase>,
    pub objects: Vec<Phrase>,
    pub topics: Vec<Phrase>,
    pub subjects: Vec<Phrase>,
    pub owners: Vec<Phrase>,
    pub places: Vec<Phrase>,
    /// 조사 없이 앞에 적은 말(`기한 12월 23일로`).
    pub bare: Option<Phrase>,
    /// 새 값의 갈래.
    pub wants: Vec<Sort>,
    /// 넣어 달라는 말인가.
    pub adds: bool,
    /// 어떻게 고칠지 적었다(`공손하게`).
    pub styled: bool,
    /// 무엇을 하라는지까지 적었다. 아니면 아직 적는 중일 수 있다.
    pub complete: bool,
}

const QUOTES: [(char, char); 9] =
    [('\'', '\''), ('"', '"'), ('‘', '’'), ('“', '”'), ('「', '」'), ('『', '』'), ('《', '》'), ('〈', '〉'), ('`', '`')];
/// 찾을 말의 어절 수 한도.
const WORDS_MAX: usize = 4;
/// 찾을 말이 되지 않는 어절.
const STOP: [&str; 24] = [
    "모두", "전부", "다", "모든", "전체", "일괄", "몽땅", "싹", "좀", "제발", "그냥", "이제", "더", "덜", "조금", "아주", "매우", "꼭", "빨리",
    "다시", "이", "그", "저", "각",
];
const JOIN: [&str; 4] = ["및", "또는", "그리고", "하고"];
/// 글 자체를 가리키는 말. 문서에서 찾을 말이 아니다.
const GENERIC: [&str; 45] = [
    "문단", "문장", "글", "내용", "표현", "말투", "어투", "어조", "말", "단어", "낱말", "오타", "맞춤법", "띄어쓰기", "오류", "부분", "곳", "것",
    "이것", "그것", "이거", "여기", "높임말", "존댓말", "경어", "존칭", "예의", "글자", "줄", "칸", "톤", "문체", "문구", "비문", "실수", "값",
    "길이", "핵심", "뜻", "의미", "중복", "군더더기", "문서", "전체", "본문",
];
/// 커서가 있는 곳을 가리키는 말과 함께 쓰는 자리 말.
const PLACE: [&str; 8] = ["문단", "문장", "줄", "칸", "곳", "부분", "글", "자리"];
const NEAR: [&str; 4] = ["이", "지금", "현재", "커서"];
const FAR: [&str; 12] = ["위", "아래", "앞", "뒤", "윗", "아랫", "다음", "이전", "첫", "첫째", "마지막", "그다음"];
const WHOLE: [&str; 12] = [
    "문서전체", "전체문서", "문서전부", "문서모두", "글전체", "전체글", "모든글", "모든문단", "전체문단", "문단전체", "본문전체", "전체본문",
];
const VERBS: [&str; 41] = [
    "바꿔", "바꾸", "바꿀", "바뀌", "고쳐", "고치", "고칠", "수정", "변경", "줄여", "줄이", "늘려", "늘리", "다듬", "써", "쓰", "적어", "적고", "해",
    "지워", "지우", "삭제", "빼", "넣어", "넣고", "추가", "덧붙", "붙여", "정리", "요약", "번역", "교정", "맞춰", "맞추", "미뤄", "당겨", "올려", "내려",
    "풀어", "비워", "채워",
];
const ADDS: [&str; 6] = ["추가", "넣어", "넣고", "덧붙", "붙여", "적어"];

/// 한글 글자에 받침이 있는가. 한글이 아니면 모른다.
fn batchim(c: char) -> Option<bool> {
    ('가'..='힣').contains(&c).then(|| !(c as u32 - 0xac00).is_multiple_of(28))
}

/// 어절 끝의 조사를 떼 본다. (앞말, 조사)
fn josa(word: &str) -> Option<(&str, Josa)> {
    const ENDS: [(&str, Josa, Option<bool>); 19] = [
        ("으로", Josa::To, Some(true)),
        ("에서", Josa::At, None),
        ("에게", Josa::At, None),
        ("로", Josa::To, None),
        ("을", Josa::Obj, Some(true)),
        ("를", Josa::Obj, Some(false)),
        ("은", Josa::Top, Some(true)),
        ("는", Josa::Top, Some(false)),
        ("만", Josa::Top, None),
        ("도", Josa::Top, None),
        ("이", Josa::Sub, Some(true)),
        ("가", Josa::Sub, Some(false)),
        ("의", Josa::Of, None),
        ("에", Josa::At, None),
        ("과", Josa::And, Some(true)),
        ("와", Josa::And, Some(false)),
        ("이랑", Josa::And, Some(true)),
        ("랑", Josa::And, Some(false)),
        ("하고", Josa::And, None),
    ];
    for (end, kind, needs) in ENDS {
        let Some(stem) = word.strip_suffix(end) else { continue };
        let last = stem.chars().last()?;
        if needs.is_some() && batchim(last).is_some_and(|b| Some(b) != needs) {
            continue;
        }
        let number = last.is_ascii_digit();
        // `5만`은 수이고, 앞이 한 글자뿐이면 한 낱말이다(`휴가`, `회의`, `도로`).
        let short = stem.chars().count() < 2 && !(kind == Josa::Obj || (kind == Josa::To && number));
        if short || (end == "만" && number) {
            continue;
        }
        return Some((stem, kind));
    }
    None
}

fn is_verb(word: &str) -> bool {
    VERBS.iter().any(|v| word.starts_with(v)) || matches!(word, "줘" | "주세요" | "줄래" | "주라")
}

/// `공손하게`, `공문처럼`.
fn is_style(word: &str) -> bool {
    word.chars().count() > 1 && (word.ends_with('게') || word.ends_with("처럼") || word.ends_with("답게")) && !word.ends_with("에게")
}

/// 꾸미는 말의 끝(`어색한`, `틀린`, `있는`).
fn is_modifier(word: &str) -> bool {
    const NOUNS: [&str; 5] = ["기한", "제한", "권한", "시한", "직인"];
    word.ends_with(['한', '은', '는', '운', '된', '인', '던', '린', '른', '쁜', '난', '긴', '친', '할', '될']) && !NOUNS.iter().any(|n| word.ends_with(n))
}

fn tokens(request: &str) -> Vec<Tok> {
    let c: Vec<char> = request.chars().collect();
    let mut out: Vec<Tok> = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_whitespace() {
            i += 1;
            continue;
        }
        let close = QUOTES.iter().find(|q| q.0 == c[i]).and_then(|q| (i + 2..c.len()).find(|&k| c[k] == q.1));
        let quoted = close.map(|k| c[i + 1..k].iter().collect::<String>().trim().to_owned()).filter(|q| !q.is_empty());
        if let (Some(_), Some(k)) = (&quoted, close) {
            i = k + 1;
        }
        let from = i;
        while i < c.len() && !c[i].is_whitespace() && !(i > from && QUOTES.iter().any(|q| q.0 == c[i] && c[i + 1..].contains(&q.1))) {
            i += 1;
        }
        let raw: String = c[from..i].iter().collect();
        let mark = |c: char| ".,!?…:;·~()[]{}'\"‘’“”、".contains(c);
        let text = raw.trim_matches(mark).to_owned();
        let comma = raw.ends_with([',', '、', '·']);
        if quoted.is_some() || !text.is_empty() {
            out.push(Tok { text, quoted, comma });
        } else if let Some(last) = out.last_mut() {
            last.comma |= comma;
        }
    }
    out
}

impl Ask {
    pub fn read(request: &str) -> Ask {
        let toks = tokens(request);
        let mut ask = Ask { wants: Sort::ALL.into_iter().filter(|s| s.asked(request)).collect(), ..Ask::default() };
        let plain: String = toks.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
        let joined: String = plain.chars().filter(|c| !c.is_whitespace()).collect();
        let word = |w: &str| toks.iter().any(|t| t.quoted.is_none() && t.text == w);
        ask.all = ["모두", "전부", "모든", "전체", "일괄"].iter().any(|w| plain.contains(w)) || word("다") || word("싹") || word("몽땅");
        ask.whole = WHOLE.iter().any(|w| joined.match_indices(w).any(|(i, _)| !joined[i + w.len()..].starts_with('자')));
        ask.point(&toks);
        ask.quotes(&toks);
        for i in 0..toks.len() {
            ask.token(&toks, i);
        }
        // `이 문서를 …`: 고칠 것이 문서다.
        ask.whole |= ask.objects.iter().any(|p| p.words == ["문서"]);
        ask.adds = toks.iter().any(|t| ADDS.iter().any(|w| t.text.starts_with(w)));
        let named = !ask.objects.is_empty();
        for list in [&mut ask.objects, &mut ask.topics, &mut ask.subjects, &mut ask.owners, &mut ask.places] {
            settle(list);
        }
        ask.complete |= named || ask.styled;
        ask.bare = bare(&toks).map(|p| vec![p]).and_then(|mut p| {
            settle(&mut p);
            p.pop()
        });
        ask
    }

    /// 자리를 가리키는 말: 이 문단, 여기, 위 문단.
    fn point(&mut self, toks: &[Tok]) {
        let place = |t: &Tok| t.quoted.is_none() && PLACE.iter().any(|p| t.text.starts_with(p));
        for (i, t) in toks.iter().enumerate().filter(|(_, t)| t.quoted.is_none()) {
            let next = toks.get(i + 1).is_some_and(place);
            let glued = |lead: &[&str]| lead.iter().any(|l| t.text.strip_prefix(l).is_some_and(|rest| PLACE.iter().any(|p| rest.starts_with(p))));
            self.here |= t.text.starts_with("여기") || (NEAR.contains(&t.text.as_str()) && next) || glued(&NEAR);
            self.elsewhere |= (FAR.contains(&t.text.as_str()) && next) || glued(&FAR);
        }
    }

    /// 따옴표 안 글 가운데 새 값(`"봄"으로`, `→ "봄"`)이 아닌 것.
    fn quotes(&mut self, toks: &[Tok]) {
        for (i, t) in toks.iter().enumerate() {
            let Some(q) = &t.quoted else { continue };
            let after = if t.text.is_empty() && !t.comma { toks.get(i + 1).filter(|n| n.quoted.is_none()).map_or("", |n| &n.text) } else { &t.text };
            let value = ["로", "으로", "라고", "이라고"].contains(&after);
            let arrow = i > 0 && ["→", "->", "=>", "➡"].contains(&toks[i - 1].text.as_str());
            self.complete |= value || arrow;
            if !value && !arrow {
                self.quoted.push(Phrase::of(vec![q.clone()]));
            }
        }
    }

    fn token(&mut self, toks: &[Tok], i: usize) {
        let t = &toks[i];
        if t.quoted.is_some() {
            return;
        }
        self.styled |= is_style(&t.text);
        self.complete |= is_verb(&t.text);
        let Some((stem, kind)) = josa(&t.text) else { return };
        self.complete |= kind == Josa::To;
        let list = match kind {
            Josa::Obj => &mut self.objects,
            Josa::Top => &mut self.topics,
            Josa::Sub => &mut self.subjects,
            Josa::Of => &mut self.owners,
            Josa::At => &mut self.places,
            Josa::To | Josa::And => return,
        };
        phrase(toks, i, stem, Link::Main, list);
    }
}

/// `i`에서 끝나는 찾을 말과, 쉼표·`와`·`및`으로 이어진 앞의 것들.
fn phrase(toks: &[Tok], i: usize, stem: &str, link: Link, out: &mut Vec<Phrase>) {
    if STOP.contains(&stem) {
        return;
    }
    let mut words = vec![stem.to_owned()];
    // `…의`의 앞말과, 그 뒤의 어절 수.
    let mut owner: Option<(String, usize)> = None;
    // 이어진 앞말: (끝 어절, 조사를 뗀 말, 갈래)
    let mut linked: Option<(usize, String, Link)> = None;
    for k in (0..i).rev() {
        let t = &toks[k];
        if words.len() == WORDS_MAX || t.quoted.is_some() || STOP.contains(&t.text.as_str()) || is_verb(&t.text) || is_style(&t.text) {
            break;
        }
        if JOIN.contains(&t.text.as_str()) {
            linked = k.checked_sub(1).map(|j| (j, toks[j].text.clone(), Link::Extra));
            break;
        }
        match josa(&t.text) {
            Some((_, Josa::Obj | Josa::At | Josa::To)) => break,
            Some((_, Josa::Top)) if t.text.ends_with(['은', '는']) => break,
            Some((before, Josa::And)) => {
                linked = Some((k, before.to_owned(), if t.text.ends_with('과') { Link::Maybe } else { Link::Extra }));
                break;
            }
            _ if t.comma => {
                linked = Some((k, t.text.clone(), Link::Extra));
                break;
            }
            Some((before, Josa::Of)) if owner.is_none() => owner = Some((before.to_owned(), words.len())),
            _ => {}
        }
        words.insert(0, t.text.clone());
    }
    let shown = owner.as_ref().map_or(words.len(), |o| o.1);
    if let Some((j, before, kind)) = linked {
        // `과`가 낱말의 끝일 수도 있으면 붙인 채로도 찾는다.
        if kind == Link::Maybe {
            words.insert(0, toks[j].text.clone());
        }
        let noun = toks[j].quoted.is_none() && !is_verb(&before) && !before.chars().any(|c| c.is_ascii_digit());
        if noun && !matches!(josa(&before), Some((_, Josa::Obj | Josa::To | Josa::At))) {
            phrase(toks, j, &before, kind, out);
        }
    }
    let mut p = Phrase::of(words);
    p.shown = p.words.len() - shown;
    p.owner = owner.map(|o| o.0);
    p.link = link;
    out.push(p);
}

/// 조사 없이 앞에 적은 말: 새 값이나 하라는 말의 앞까지.
fn bare(toks: &[Tok]) -> Option<Phrase> {
    let end = toks
        .iter()
        .position(|t| {
            t.quoted.is_some() || t.text.chars().any(|c| c.is_ascii_digit()) || is_verb(&t.text) || is_style(&t.text) || josa(&t.text).is_some()
        })
        .unwrap_or(toks.len());
    let words: Vec<String> = toks[..end].iter().map(|t| t.text.clone()).filter(|w| !STOP.contains(&w.as_str())).collect();
    let from = words.len().saturating_sub(WORDS_MAX);
    (words.iter().map(|w| w.chars().count()).sum::<usize>() > 1).then(|| Phrase::of(words[from..].to_vec()))
}

/// 글 자체를 가리키는 끝말을 떼고 갈래를 붙인다. 남는 말이 없으면 뺀다.
fn settle(list: &mut Vec<Phrase>) {
    list.retain_mut(|p| {
        let len = p.words.len();
        while p.words.last().is_some_and(|w| GENERIC.contains(&w.as_str())) {
            p.words.pop();
        }
        let Some(last) = p.words.last() else { return false };
        p.vague = p.words.len() < len && is_modifier(last);
        p.shown = p.shown.min(p.words.len() - 1);
        for sort in Sort::ALL {
            if let Some(rest) = sort.names().iter().find_map(|n| last.strip_suffix(n)) {
                let mut head = p.words[..p.words.len() - 1].to_vec();
                if !rest.is_empty() {
                    head.push(rest.to_owned());
                }
                p.sort = Some((sort, head));
            }
        }
        true
    });
}
