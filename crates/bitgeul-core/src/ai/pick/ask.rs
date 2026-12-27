//! 요청 말 읽기: 어디를 고치라는 말인지. 문서는 보지 않는다.
//!
//! 형태소를 가르지 않고 어절의 끝만 본다. 조사는 앞 글자의 받침으로 가린다: `을·은·이·과`는 받침 뒤에, `를·는·가·와`는 받침 없는 글자
//! 뒤에 온다. 그래서 `마을`, `평가`, `국가`, `전문가`는 저절로 한 낱말로 남고, 가릴 수 없는 것(`휴가`, `회의`)은 앞이 한 글자뿐이면
//! 낱말로 본다. 앞이 두 글자 이상이면 조사를 뗀 말로 찾는다: 뗀 말이 든 곳은 떼지 않은 말이 든 곳을 늘 품는다.

use super::key;
use super::sort::{Moment, Sort};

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

#[derive(Clone)]
struct Tok {
    /// 앞뒤 문장 부호를 뗀 어절. 따옴표 어절이면 닫는 따옴표 뒤에 붙은 글.
    text: String,
    /// 적은 그대로의 어절. 날짜(`2026. 12. 15.(화)`)는 부호까지 맞아야 종이의 글과 같다.
    raw: String,
    quoted: Option<String>,
    /// 뒤에 쉼표가 붙었다.
    comma: bool,
    /// 요청에서 시작하는 글자의 차례.
    at: usize,
}

/// 찾을 말 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Phrase {
    /// 조사를 뗀 낱말들. 앞의 것부터 빼 가며 찾는다.
    pub words: Vec<String>,
    /// `words`와 짝인 적은 그대로의 글.
    pub raws: Vec<String>,
    /// 사람에게 말할 때는 `words[shown..]`.
    pub shown: usize,
    /// `…의`의 앞말. 이 말을 찾지 못하면 그것을 찾는다.
    pub owner: Option<String>,
    /// 끝말의 갈래와, 그것을 뗀 나머지(`회의 날짜` → `회의`).
    pub sort: Option<(Sort, Vec<String>)>,
    /// 글 자체를 가리키는 끝말까지 붙인 말(`회의 내용`). 이대로 문서에 있으면 이것을 찾는다.
    pub full: Option<Vec<String>>,
    /// 꾸미는 말뿐이다(`어색한 부분`). 찾지 못해도 없는 말이라고 하지 않는다.
    pub vague: bool,
    /// 따옴표로 적었다: 글자 그대로만 찾는다.
    pub quoted: bool,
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
        Phrase { raws: words.clone(), words, shown: 0, owner: None, sort: None, full: None, vague: false, quoted: false, link: Link::Main }
    }

    /// `담당자의 이름을`에서 `이름`이 없을 때 대신 찾을 `담당자`.
    pub fn owner_phrase(&self) -> Option<Phrase> {
        let word = self.owner.clone().filter(|w| !GENERIC.contains(&w.as_str()) && !STOP.contains(&w.as_str()))?;
        Some(Phrase::of(vec![word]))
    }

    /// `담당자 이름을`, `붙임 목록에`처럼 딸린 말로 끝나면 그것을 뗀 말.
    pub fn head_phrase(&self) -> Option<Phrase> {
        let (last, head) = self.words.split_last()?;
        let before = head.last()?;
        if !TAILS.contains(&last.as_str()) || STOP.contains(&before.as_str()) {
            return None;
        }
        let mut p = Phrase::of(head.to_vec());
        p.raws = self.raws[..head.len()].to_vec();
        if let Some(stem) = josa_of(before).map(str::to_owned) {
            *p.words.last_mut()? = stem.clone();
            *p.raws.last_mut()? = stem;
        }
        Some(p)
    }

    /// `회의 내용`처럼 끝말까지 붙인 말.
    pub fn full_phrase(&self) -> Option<Phrase> {
        self.full.clone().map(|words| Phrase { shown: self.shown, link: self.link, ..Phrase::of(words) })
    }

    /// 사람에게 보일 말.
    pub fn name(&self) -> String {
        self.shown_from(self.shown)
    }

    /// `from`번째 어절부터의 말. 숫자가 있으면 적은 그대로 보인다.
    pub fn shown_from(&self, from: usize) -> String {
        let digits = self.words[from..].iter().any(|w| has_digit(w));
        (if digits { &self.raws } else { &self.words })[from..].join(" ")
    }

    /// 찾을 말들. 앞 어절부터 빼 가므로 긴 것부터다. 숫자가 든 어절을 떼면 다른 것이 되므로(`12월 20일` → `20일`) 거기서 멈춘다.
    pub fn keys(&self) -> Vec<Key> {
        keys_of(&self.words, &self.raws)
    }

    /// 말이 날짜나 시각이면 그 값과 첫 어절. 앞에 다른 말이 있어도 된다(`제출 기한 12월 15일`).
    pub fn moment(&self) -> Option<(usize, Moment)> {
        (0..self.raws.len()).find_map(|from| Some((from, Moment::of(&self.raws[from..].join(" "))?)))
    }

    /// `from`번째 어절 앞의 말들과, 그 끝이 날짜나 시각이면 그 값(`6월 1일 장소`).
    pub fn lead(&self, from: usize) -> (Vec<String>, Option<Moment>) {
        let day = (0..from).find_map(|i| Some((i, Moment::of(&self.raws[i..from].join(" "))?)));
        (self.before(day.map_or(from, |d| d.0)), day.map(|d| d.1))
    }

    /// `from`번째 어절 앞의 말들을 표의 칸과 견줄 글로(`김하나의` → `김하나`).
    pub fn before(&self, from: usize) -> Vec<String> {
        let stem = |w: &String| key(josa_of(w).unwrap_or(w));
        self.words[..from].iter().filter(|w| !STOP.contains(&w.as_str())).map(stem).collect()
    }
}

/// 찾을 말 하나: 견줄 글과 첫 어절.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Key {
    pub from: usize,
    pub text: String,
}

pub(super) fn keys_of(words: &[String], raws: &[String]) -> Vec<Key> {
    let mut out: Vec<Key> = Vec::new();
    for from in 0..words.len() {
        for text in [key(&words[from..].concat()), key(&raws[from..].concat())] {
            if out.last().is_none_or(|k| k.text != text) {
                out.push(Key { from, text });
            }
        }
        if has_digit(&words[from]) {
            break;
        }
    }
    out
}

fn has_digit(word: &str) -> bool {
    word.chars().any(|c| c.is_ascii_digit())
}

/// 글머리 번호로 적은 자리(`3번`, `나항`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Number {
    /// 문단 처음에 적힌 번호(`3`, `나`).
    pub mark: String,
    /// 적은 말.
    pub word: String,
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
    /// 커서 자리가 아닌 곳(위 문단, 다음 줄, 두 번째 항목)
    pub elsewhere: bool,
    /// 문서의 끝이나 처음(`맨 끝에`)
    pub edge: bool,
    /// 표 안에서만 찾는다(`표의`, `표에서`).
    pub tables: bool,
    /// 글머리 번호로 적은 자리.
    pub numbers: Vec<Number>,
    /// 따옴표 안의 찾을 말.
    pub quoted: Vec<Phrase>,
    pub objects: Vec<Phrase>,
    pub topics: Vec<Phrase>,
    pub subjects: Vec<Phrase>,
    pub owners: Vec<Phrase>,
    pub places: Vec<Phrase>,
    /// 조사 없이 앞에 적은 말(`기한 12월 23일로`).
    pub bare: Vec<Phrase>,
    /// `bare`가 고칠 곳임이 분명하다: 지우라거나 다른 말로 바꾸라고 했다. 문서에 없으면 없다고 한다.
    pub bare_must: bool,
    /// 새 값의 갈래.
    pub wants: Vec<Sort>,
    /// 넣어 달라는 말인가.
    pub adds: bool,
    /// 넣을 글을 따옴표로 적었다(`준비물에 '돗자리'를 추가해 줘`).
    pub fresh: bool,
    /// 고칠 것이 문서일 수 있다(`안내문을 번역해 줘`). 그 말이 문서에 없으면 문서 전체다.
    pub paper: bool,
    /// 고치지 말라고 한 말(`제목 빼고`).
    pub except: Vec<Phrase>,
    pub deletes: bool,
    /// 무엇이라고 하지 않고 지우라고 했다(`모두 지워 줘`).
    pub wipes: bool,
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
const STOP: [&str; 27] = [
    "모두", "전부", "다", "모든", "전체", "일괄", "몽땅", "싹", "좀", "제발", "그냥", "이제", "더", "덜", "조금", "아주", "매우", "꼭", "빨리",
    "다시", "이", "그", "저", "각", "절대", "절대로", "너무",
];
const JOIN: [&str; 4] = ["및", "또는", "그리고", "하고"];
/// 글 자체를 가리키는 말. 문서에서 찾을 말이 아니다.
const GENERIC: [&str; 47] = [
    "문단", "문장", "글", "내용", "표현", "말투", "어투", "어조", "말", "단어", "낱말", "오타", "맞춤법", "띄어쓰기", "오류", "부분", "곳", "것",
    "이것", "그것", "이거", "여기", "높임말", "존댓말", "경어", "존칭", "예의", "글자", "줄", "칸", "톤", "문체", "문구", "비문", "실수", "값",
    "길이", "핵심", "뜻", "의미", "중복", "군더더기", "문서", "전체", "본문",
    "오탈자", "철자",
];
/// 커서가 있는 곳을 가리키는 말과 함께 쓰는 자리 말.
const PLACE: [&str; 8] = ["문단", "문장", "줄", "칸", "곳", "부분", "글", "자리"];
/// `이 항목`, `위 항목`, `두 번째 항목`의 자리 말. 글자가 더 붙으면 다른 낱말이다(`이 행사`).
const PART: [&str; 7] = ["항목", "조항", "안건", "단락", "행", "셀", "대목"];
/// `두 번째`와 함께 쓰는 자리 말.
const NTH_PLACE: [&str; 9] = ["항목", "항", "조항", "안건", "행", "열", "표", "쪽", "단락"];
const NTH: [&str; 10] = ["첫", "두", "세", "네", "다섯", "여섯", "일곱", "여덟", "아홉", "열"];
const ORDER: [&str; 6] = ["첫째", "둘째", "셋째", "넷째", "다섯째", "여섯째"];
/// 문서의 끝과 처음. 앞에 다른 말이 있으면 그 말의 끝이다(`준비물 끝에`).
const EDGE: [&str; 9] = ["끝", "맨끝", "마지막", "맨마지막", "처음", "맨처음", "첫머리", "맨앞", "맨뒤"];
/// 앞에 다른 말이 있어야 자리가 되는 말.
const BESIDE: [&str; 7] = ["뒤", "앞", "위", "아래", "밑", "옆", "다음"];
/// 문서를 통째로 이르는 말.
const PAPERS: [&str; 13] = [
    "문서", "공문", "보고서", "계획서", "안내문", "기안문", "안내장", "통신문", "가정통신문", "회의록", "원고", "본문", "글",
];
/// 다른 말에 딸려 무엇인지 알려 주는 말. 종이에는 적혀 있지 않을 때가 많다(`담당자: 김하나`의 이름).
const TAILS: [&str; 24] = [
    "이름", "성명", "연락처", "번호", "전화", "전화번호", "주소", "인원", "소속", "직위", "이메일", "메일", "목록", "항목", "칸", "난", "부분", "날짜",
    "일자", "금액", "시간", "내용", "앞자리", "뒷자리",
];
/// `…로` 앞의 말이 고칠 곳이 아니라 어떤 꼴인지 꾸미는 말(`공문 형식으로`, `명사형 종결로`).
const MANNER: [&str; 24] = [
    "형식", "양식", "표기", "표현", "종결", "문체", "말투", "어투", "말", "글", "문장", "투", "체", "톤", "어조", "형태", "방식", "수준", "느낌",
    "분위기", "순서", "단위", "이내", "정도",
];
/// `로`로 끝나지만 새 값이 아닌 말.
const NOT_VALUE: [&str; 14] = [
    "마지막으로", "추가로", "별도로", "새로", "따로", "바로", "그대로", "제대로", "서로", "주로", "실제로", "앞으로", "이대로", "스스로",
];
/// 앞말을 빼라는 말. `는`이 더 붙기도 한다. 새 값만 이어 적었으면(`도서관 말고 강당으로`) 앞말이 고칠 곳이다.
const LEAVE_OUT: [&str; 8] = ["빼고", "뺀", "제외", "제외하고", "제외한", "말고", "남기고", "대신"];
/// 앞말을 그대로 두라는 말의 앞쪽. [`LET`]은 [`AS_IS`]나 고칠 곳 바로 뒤에서만 그렇고(`제목은 둬`), 아니면 [`GIVE`]와 같다(`바꿔 둬`).
const KEEP: [&str; 7] = ["유지하", "유지해", "유지한", "놔두", "놔둬", "냅두", "냅둬"];
const LET: [&str; 6] = ["둬", "두고", "두세요", "두십시오", "두시고", "두되"];
const AS_IS: [&str; 4] = ["그대로", "그냥", "남겨", "내버려"];
/// 뒤에 `말고`가 오면 그대로 두라는 말인 동사. 다른 동사(`지우지 말고 줄여 줘`)의 앞말은 뒤 할 일의 고칠 곳일 수 있다.
const LEFT_AS_IS: [&str; 7] = ["바꾸지", "고치지", "건드리지", "손대지", "대지", "변경하지", "수정하지"];
/// 동사에 붙는 말(`바꿔 주고`).
const GIVE: [&str; 10] = ["줘", "줘요", "주세요", "주고", "주시고", "주시기", "주십시오", "줄래", "주라", "바랍니다"];
pub(super) const ATTACHED: &str = "붙임";
/// 옮기는 만큼(`일시 하루 미뤄 줘`). 숫자로 적은 것(`3일`)은 새 값처럼 읽는다.
const SPANS: [&str; 9] = ["하루", "이틀", "사흘", "나흘", "일주일", "한달", "한시간", "두시간", "반나절"];
/// 앞말을 잇는 말(`회비 관련 내용`, `주차에 관한 문장`). 찾을 말은 앞말이다.
const ABOUT: [&str; 4] = ["관련", "관련된", "관한", "대한"];
const DELETES: [&str; 5] = ["지워", "지우", "삭제", "없애", "빼"];
/// 이것만 지우라고 하면 가리킨 것이 없는 셈이다.
const ANYTHING: [&str; 10] = ["문서", "글", "문장", "문단", "내용", "전체", "본문", "줄", "것", "전부"];
const NEAR: [&str; 4] = ["이", "지금", "현재", "커서"];
const FAR: [&str; 12] = ["위", "아래", "앞", "뒤", "윗", "아랫", "다음", "이전", "첫", "첫째", "마지막", "그다음"];
const WHOLE: [&str; 12] = [
    "문서전체", "전체문서", "문서전부", "문서모두", "글전체", "전체글", "모든글", "모든문단", "전체문단", "문단전체", "본문전체", "전체본문",
];
const VERBS: [&str; 45] = [
    "바꿔", "바꾸", "바꿀", "바뀌", "고쳐", "고치", "고칠", "수정", "변경", "줄여", "줄이", "늘려", "늘리", "다듬", "써", "쓰", "적어", "적고", "해",
    "지워", "지우", "삭제", "빼", "넣어", "넣고", "추가", "덧붙", "붙여", "정리", "요약", "번역", "교정", "맞춰", "맞추", "미뤄", "당겨", "올려", "내려",
    "풀어", "비워", "채워", "없애", "찾아", "부탁", "바랍니다",
];
/// 이름씨로도 쓰는 동사. 뒤에 다른 이름씨가 이어지면 찾을 말의 앞쪽이다(`수정 사항`, `요약 부분`).
const NOUN_VERBS: [&str; 8] = ["수정", "변경", "삭제", "추가", "정리", "요약", "번역", "교정"];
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

/// `…의`의 앞말.
pub(super) fn josa_of(word: &str) -> Option<&str> {
    josa(word).filter(|j| j.1 == Josa::Of).map(|j| j.0)
}

fn starts(word: &str, list: &[&str]) -> bool {
    list.iter().any(|w| word.starts_with(w))
}

/// `i`가 앞말을 빼라는 말인가. `쓰지 말고`는 아니다.
fn leaves_out(toks: &[Tok], i: usize) -> bool {
    let word = toks[i].text.strip_suffix('는').unwrap_or(&toks[i].text);
    toks[i].quoted.is_none() && LEAVE_OUT.contains(&word) && !(word == "말고" && i > 0 && toks[i - 1].text.ends_with('지'))
}

/// `i`가 그대로 두라는 말의 끝이면(`그대로 둬`, `유지하고`, `바꾸지 마`) 그 말의 첫 어절.
fn keeps(toks: &[Tok], i: usize) -> Option<usize> {
    // `바꾸지`, `건드리지`. `표지`와 `활동지`는 이름씨다.
    let not = |w: &str| w.strip_suffix('지').is_some_and(|stem| is_verb(w) || stem.ends_with(['하', '리', '대', '지', '기', '치', '우']));
    let word = toks[i].text.as_str();
    // `쓰레기를 버리지 말라는 문장`, `버리지 마십시오를`: 문서에 적힌 줄을 이르는 말이다.
    if ["라는", "자는", "다는", "라고", "다고", "자고"].iter().any(|e| word.ends_with(e)) || (word.starts_with('마') && matches!(josa(word), Some((_, Josa::Obj)))) {
        return None;
    }
    let before = |ok: &dyn Fn(&Tok) -> bool| toks[..i].last().is_some_and(ok);
    let as_is = before(&|b| AS_IS.contains(&b.text.as_str()));
    // `제목은 둬`, `제목 두고`. `정해 둬`처럼 동사가 오는 자리에는 받침이 없다.
    let place = before(&|b| b.quoted.is_some() || is_place(b) || b.text.chars().last().and_then(batchim) == Some(true));
    // 띄어 쓰지 않은 `그대로둬`, `바꾸지마`.
    let glued = AS_IS.iter().filter_map(|a| word.strip_prefix(a)).any(|rest| starts(rest, &LET))
        || ["지마", "지말"].iter().filter_map(|e| word.find(e)).any(|k| not(&word[..k + '지'.len_utf8()]));
    let keeps = match word {
        "하고" | "둔" => as_is,
        "그대로" => place && (i + 1 == toks.len() || toks[i].raw.ends_with([',', '.', '!'])),
        _ => starts(word, &KEEP) || glued || (starts(word, &LET) && (as_is || place)),
    };
    if toks[i].quoted.is_some() {
        None
    } else if before(&|b| not(&b.text) && (word.starts_with(['마', '말']) || (word.starts_with('않') && is_verb(&b.text) && !is_modifier(word)))) {
        Some(i - 1)
    } else {
        keeps.then_some(i)
    }
}

/// 그대로 두라는 말은 고치는 법이고 AI가 부탁에서 그대로 읽는다. 앞말째 떼어 `kept`에 모으고, 나머지는 그 말이 없는 부탁으로 읽는다. 남은 부탁과, 뗀
/// 것이 있는지를 돌려준다. `회비를 지우지 말고 줄여 줘`의 회비는 `spare`에도 모은다([`read`]).
fn set_aside(request: &str, kept: &mut Vec<Phrase>, spare: &mut Vec<Ask>) -> (String, bool) {
    let mut all = tokens(request);
    join_attached(&mut all);
    let c: Vec<char> = request.chars().collect();
    let at = |i: usize| all.get(i).map_or(c.len(), |t| t.at);
    let stop = |t: &Tok| STOP.contains(&t.text.as_str()) || AS_IS.contains(&t.text.as_str());
    let (mut rest, mut done) = (String::new(), 0);
    for i in 0..all.len() {
        let toks = &all[done.min(i)..];
        let Some(verb) = keeps(toks, i.saturating_sub(done)).filter(|_| i >= done) else { continue };
        let back = |from: usize, ok: &dyn Fn(&Tok) -> bool| toks[..from].iter().rposition(|t| t.quoted.is_some() || !ok(t)).map_or(0, |k| k + 1);
        let from = back(verb, &stop);
        let how = back(from, &|t| stop(t) || is_style(&t.text) || matches!(josa(&t.text), Some((_, Josa::To))));
        let alone = how == 0 || is_verb(&toks[how - 1].text);
        if how < from && alone {
            continue;
        }
        let start = if alone { how } else { said_before(toks, how, kept) };
        // `이 문단을 지우지 말고`.
        let start = start - usize::from(start > 0 && NEAR.contains(&toks[start - 1].text.as_str()));
        let next = (i + 1..all.len()).find(|&k| !GIVE.contains(&all[k].text.as_str())).unwrap_or(all.len());
        // `지우지 말고`, `지우지 말아 주시고`. `바꾸지 말고`는 지키라는 말이지만 `영어로 바꾸지 말고`는 아니다.
        let not = (done + verb < i || all[i].text.contains("지말")) && all[next - 1].text.ends_with('고');
        let keep = || how == from && (starts(&toks[verb].text, &LEFT_AS_IS) || matches!(josa(&toks[how - 1].text), Some((_, Josa::Top))));
        // `제목을 번역하지 말고 본문만 번역해 줘`: 고칠 곳을 따로 적었다. `다른 말로`는 곳이 아니다.
        let body = &["본문", "내용"][..1 + usize::from(not)];
        let part = |k: usize| starts(&all[k].text, body) || (all[k].text == "다른" && !all.get(k + 1).is_some_and(|t| t.text.ends_with('로')));
        let open = !alone && !(next..all.len()).take_while(|&k| !is_verb(&all[k].text)).any(part);
        let goes_on = ["고", "면서", "되"].iter().any(|e| all[next - 1].text.ends_with(e)) || all.get(next).is_some_and(|t| t.text == "채");
        let said = |end: usize| c[at(done + start)..at(done + end)].iter().collect::<String>();
        if open && not && !keep() {
            spare.push(Ask::read(&format!("{} 고쳐 줘", said(from)), false));
        } else if open && goes_on && kept.last().is_some_and(keeps_a_side) {
            let of = toks[how - 2].text.as_str();
            spare.push(Ask::read(&format!("{}{} 고쳐 줘", said(how - 2), josa_of(of).unwrap_or(of)), false));
        }
        rest.extend(&c[at(done)..at(done + start)]);
        done = next;
    }
    rest.extend(&c[at(done)..]);
    (rest, done > 0)
}

/// `3번의 뜻`처럼 앞말의 뜻이나 꼴만 지키라는 말인가. 앞말은 고칠 곳일 수 있다.
fn keeps_a_side(p: &Phrase) -> bool {
    const SIDES: [&str; 9] = ["뜻", "의미", "내용", "길이", "번호", "금액", "서식", "형식", "양식"];
    let [.., of, side] = p.words.as_slice() else { return false };
    // `제목과 내용은`은 둘 다 지키라는 말이다. `교과의 내용`은 아니다.
    let and = of.ends_with('과');
    let of = josa_of(of).unwrap_or(of);
    let form = side.ends_with('식') && PAPERS.contains(&of);
    SIDES.contains(&side.as_str()) && !(and || form || is_modifier(of) || NEAR.contains(&of))
}

/// `end` 바로 앞의 말(`제목 빼고`, `제목은 그대로 둬`의 제목)을 `out`에 모으고, 그 첫 어절의 차례를 돌려준다.
fn said_before(toks: &[Tok], end: usize, out: &mut Vec<Phrase>) -> usize {
    let last = end - 1;
    if let Some(q) = &toks[last].quoted {
        out.push(Phrase { quoted: true, ..Phrase::of(vec![q.clone()]) });
        return last;
    }
    let word = toks[last].text.as_str();
    let stem = word.strip_suffix(['을', '를', '은', '는', '만', '도']).filter(|s| !s.is_empty()).unwrap_or(word);
    // `제목만은`.
    let stem = stem.strip_suffix('만').filter(|s| s.chars().count() > 1).unwrap_or(stem);
    phrase(toks, last, stem, Link::Main, out)
}

/// 고칠 곳을 적은 어절(`일시를`, `장소는`).
fn is_place(t: &Tok) -> bool {
    t.quoted.is_none() && matches!(josa(&t.text), Some((_, Josa::Obj | Josa::Top)))
}

fn is_verb(word: &str) -> bool {
    // `쓰레기`, `해설`은 동사가 아니다.
    let short = |rest: &str| rest.is_empty() || rest.starts_with(['줘', '주', '줄', '서', '라', '봐', '보', '도', '야', '요', '고', '는', '지', '면']);
    let is = |v: &&str| word.strip_prefix(*v).is_some_and(|rest| v.chars().count() > 1 || short(rest));
    VERBS.iter().any(is) || GIVE.contains(&word) || starts(word, &LET)
}

/// `공손하게`, `공문처럼`, `자세히`.
fn is_style(word: &str) -> bool {
    word.chars().count() > 1 && (word.ends_with(['게', '히']) || word.ends_with("처럼")) && !word.ends_with("에게")
}

/// 꾸미는 말의 끝(`어색한`, `틀린`, `있는`).
fn is_modifier(word: &str) -> bool {
    const NOUNS: [&str; 5] = ["기한", "제한", "권한", "시한", "직인"];
    word.ends_with(['한', '은', '는', '운', '된', '인', '던', '린', '른', '쁜', '난', '긴', '친', '할', '될', '빈']) && !NOUNS.iter().any(|n| word.ends_with(n))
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
        let at = i;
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
            out.push(Tok { text, raw, quoted, comma, at });
        } else if let Some(last) = out.last_mut() {
            last.comma |= comma;
        }
    }
    out
}

/// `표의`, `표 안에서`를 뺀다. 이 말들은 찾을 말이 아니라 표에서만 찾으라는 말이다.
fn drop_tables(toks: &mut Vec<Tok>) -> bool {
    const ONE: [&str; 11] = ["표의", "표에서", "표에", "표안의", "표안에서", "표속의", "표속에서", "표를", "표는", "표만", "표도"];
    const TWO: [&str; 8] = ["안의", "안에서", "속의", "속에서", "전체", "전부", "전체를", "모두"];
    const WHICH: [&str; 8] = ["이", "저", "그", "위", "아래", "윗", "아랫", "다음"];
    let mut found = false;
    let mut i = 0;
    while i < toks.len() {
        let next = toks.get(i + 1).map(|t| t.text.as_str());
        let two = toks[i].text == "표" && next.is_some_and(|n| TWO.contains(&n));
        if toks[i].quoted.is_some() || !(two || ONE.contains(&toks[i].text.as_str())) {
            i += 1;
            continue;
        }
        let end = i + if two && next.is_some_and(|n| n.starts_with(['안', '속'])) { 2 } else { 1 };
        let from = i - usize::from(i > 0 && toks[i - 1].quoted.is_none() && WHICH.contains(&toks[i - 1].text.as_str()));
        toks.drain(from..end);
        i = from;
        found = true;
    }
    found
}

/// `두 번째`, `3번째`, `둘째`. (어절 수, 뒤에 다른 말이 없어도 자리인가)
fn nth(toks: &[Tok], i: usize) -> Option<(usize, bool)> {
    let bare = |t: &Tok| t.quoted.is_none().then(|| josa(&t.text).map_or((t.text.clone(), false), |(s, _)| (s.to_owned(), true)));
    let count = |w: &str| NTH.contains(&w) || (!w.is_empty() && w.chars().all(|c| c.is_ascii_digit()));
    let (word, ends) = bare(&toks[i])?;
    if ORDER.contains(&word.as_str()) {
        return Some((1, false));
    }
    if word.strip_suffix("번째").is_some_and(count) {
        return Some((1, ends));
    }
    let (next, ends) = bare(toks.get(i + 1)?)?;
    (count(&toks[i].text) && next == "번째").then_some((2, ends))
}

/// `붙임 2`, `붙임2번`, `두 번째 붙임`, `2번 붙임`을 `붙임 2번` 한 어절로 모은다.
fn join_attached(toks: &mut Vec<Tok>) {
    // 숫자 뒤에 `번`과 조사만 올 수 있다(`2부`는 수량이다). (숫자, 조사)
    let number = |w: &str| {
        let (n, rest) = w.split_at(w.bytes().take_while(u8::is_ascii_digit).count());
        let rest = ["번째", "번", "호"].iter().find_map(|e| rest.strip_prefix(e)).unwrap_or(rest);
        let end = match rest {
            "를" => "을",
            "는" => "은",
            "와" => "과",
            "가" => "이",
            "" | "을" | "은" | "과" | "이" | "만" | "도" | "에" | "의" => rest,
            _ => return None,
        };
        (1..3).contains(&n.len()).then(|| (n.to_owned(), end.to_owned()))
    };
    let mut i = 0;
    while i < toks.len() {
        let next = toks.get(i + 1).filter(|n| n.quoted.is_none());
        let end = |t: &Tok| t.text.strip_prefix(ATTACHED).map(str::to_owned);
        let found = if toks[i].quoted.is_some() {
            None
        } else if toks[i].text == ATTACHED {
            next.and_then(|n| number(&n.text)).map(|(n, josa)| (n, josa, 2))
        } else if let Some(rest) = end(&toks[i]) {
            number(&rest).map(|(n, josa)| (n, josa, 1))
        } else if let Some((len, _)) = nth(toks, i) {
            let n = NTH.iter().zip(ORDER.iter().map(Some).chain([None; 4])).position(|(a, b)| *a == toks[i].text || b.is_some_and(|b| *b == toks[i].text));
            let n = n.map(|n| (n + 1).to_string()).or_else(|| number(&toks[i].text).map(|(n, _)| n));
            n.zip(toks.get(i + len).and_then(end)).map(|(n, josa)| (n, josa, len + 1))
        } else {
            number(&toks[i].text).filter(|(n, josa)| josa.is_empty() && *n != toks[i].text).zip(next.and_then(end)).map(|((n, _), josa)| (n, josa, 2))
        };
        if let Some((n, josa, len)) = found {
            let last = &toks[i + len - 1];
            let text = format!("{ATTACHED} {n}번{josa}");
            let one = Tok { raw: text.clone(), text, quoted: None, comma: last.comma, at: toks[i].at };
            toks.splice(i..i + len, [one]);
        }
        i += 1;
    }
}

/// 글머리 번호(`3번` → `3`, `나항` → `나`, `붙임 2번` → `붙임2`).
pub(super) fn number_mark(word: &str) -> Option<String> {
    if let Some(n) = word.strip_prefix(ATTACHED).and_then(|w| w.trim_start().strip_suffix('번')) {
        return Some(format!("{ATTACHED}{n}"));
    }
    let word = word.strip_suffix("항목").filter(|w| w.ends_with(['번', '호'])).unwrap_or(word);
    if let Some(n) = word.strip_suffix(['번', '호', '항']) {
        if (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()) {
            return Some(n.to_owned());
        }
    }
    let ga = word.strip_suffix("항목").or_else(|| word.strip_suffix('항'))?;
    (is_ga(ga) && word != "사항").then(|| ga.to_owned())
}

fn is_ga(word: &str) -> bool {
    let mut c = word.chars();
    matches!((c.next(), c.next()), (Some(c), None) if "가나다라마바사아자차카타파하".contains(c))
}

/// `공문의`, `보고서의`.
fn of_paper(t: &Tok) -> bool {
    t.quoted.is_none() && josa_of(&t.text).is_some_and(|stem| PAPERS.contains(&stem))
}

/// 넣거나 뺄 글이 아니라 새 값을 적은 `…로`.
fn value_to(t: &Tok) -> bool {
    t.quoted.is_none() && matches!(josa(&t.text), Some((_, Josa::To))) && !NOT_VALUE.contains(&t.text.as_str())
}

/// 할 일마다 가른 요청: `…고`나 `…면서`로 이은 동사 뒤, 마침표나 쉼표를 찍은 동사 뒤, 새 값 뒤에 다른 고칠 곳이 이어질 때. 새 값의 갈래나 지우라는
/// 말이 제 말에만 붙는다. 빼라고만 한 것(`… 바꿔 줘. 제목은 빼고`)은 할 일이 아니므로 앞의 것에 붙인다(맨 앞이면 뒤의 것에).
fn clauses(request: &str) -> Vec<String> {
    let toks = tokens(request);
    let c: Vec<char> = request.chars().collect();
    let leaves = |from: usize, to: usize| (from..to).next_back().is_some_and(|i| leaves_out(&toks, i));
    let (mut out, mut from, mut placed): (Vec<String>, usize, bool) = (Vec::new(), 0, false);
    let mut add = |from: usize, to: usize, last: bool| {
        let text: String = c[toks[from].at..toks.get(to).map_or(c.len(), |t| t.at)].iter().collect();
        match out.last_mut() {
            Some(before) if leaves(from, to) => before.push_str(&text),
            None if leaves(from, to) && !last => return false,
            _ => out.push(text),
        }
        true
    };
    for (i, pair) in toks.windows(2).enumerate() {
        let (t, next) = (&pair[0], &pair[1]);
        placed |= is_place(t);
        let verb = t.quoted.is_none() && !LEAVE_OUT.contains(&t.text.as_str()) && is_verb(&t.text);
        // `강당으로 하고`, `짧게 하고`.
        let does = t.text == "하고" && i > 0 && (value_to(&toks[i - 1]) || is_style(&toks[i - 1].text));
        let and = (does || (verb && ["고", "며", "면서"].iter().any(|e| t.text.ends_with(e)))) && !next.text.starts_with(['싶', '있']);
        let ends = verb && t.raw.ends_with(['.', ',', '!', ';']);
        if (and || ends || (placed && value_to(t) && (t.comma || is_place(next)))) && add(from, i + 1, false) {
            (from, placed) = (i + 1, false);
        }
    }
    if toks.is_empty() {
        return vec![request.to_owned()];
    }
    add(from, toks.len(), true);
    out
}

/// 부탁을 읽는다: 할 일마다 하나씩, 그대로 두라고 한 말들(`제목은 그대로 둬`), 할 일에 고칠 곳을 따로 적지 않았을 때의 고칠 곳들(`회비를 지우지 말고
/// 줄여 줘`의 회비).
pub(super) fn read(request: &str) -> (Vec<Ask>, Vec<Phrase>, Vec<Ask>) {
    let (mut kept, mut spare) = (Vec::new(), Vec::new());
    let (rest, cut) = set_aside(request, &mut kept, &mut spare);
    settle(&mut kept);
    // `어려운 말을 쓰지 말고`: 꾸미는 말은 문서에서 찾을 말이 아니다.
    spare.retain(|a| !a.objects.iter().chain(&a.topics).chain(&a.bare).any(|p| p.vague));
    kept.retain(|p| p.quoted || !p.words.iter().any(|w| starts(w, &["나머지", "다른"])));
    // 그대로 두라고만 했으면 무엇을 고칠지 모른다.
    if cut && tokens(&rest).iter().all(|t| t.quoted.is_none() && (STOP.contains(&t.text.as_str()) || GIVE.contains(&t.text.as_str()))) {
        return (vec![Ask { elsewhere: true, ..Ask::default() }], kept, spare);
    }
    (clauses(&rest).iter().map(|c| Ask::read(c, cut)).collect(), kept, spare)
}

impl Ask {
    /// 할 일 하나를 읽는다. `cut`이면 부탁에서 그대로 두라는 말을 떼어 냈다.
    fn read(request: &str, cut: bool) -> Ask {
        let mut toks = tokens(request);
        let mut ask = Ask::default();
        join_attached(&mut toks);
        let plain: String = toks.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
        let joined: String = plain.chars().filter(|c| !c.is_whitespace()).collect();
        let word = |w: &str| toks.iter().any(|t| t.quoted.is_none() && t.text == w);
        ask.all = ["모두", "전부", "모든", "전체", "일괄"].iter().any(|w| plain.contains(w)) || word("다") || word("싹") || word("몽땅");
        let whole = |w: &str| joined.match_indices(w).any(|(i, _)| !joined[i + w.len()..].starts_with('자'));
        ask.whole = WHOLE.iter().any(|w| whole(w)) || PAPERS.iter().any(|p| ["전체", "전부", "모두"].iter().any(|all| whole(&format!("{p}{all}"))));
        ask.leave_out(&mut toks, cut);
        let deletes = toks.iter().any(|t| DELETES.iter().any(|w| t.text.starts_with(w)));
        ask.deletes = deletes;
        ask.adds = !deletes && toks.iter().any(|t| ADDS.iter().any(|w| t.text.starts_with(w)));
        ask.point(&toks);
        ask.tables = drop_tables(&mut toks);
        ask.quotes(&toks);
        ask.numbered(&toks);
        for i in 0..toks.len() {
            ask.token(&toks, i);
        }
        let named = !ask.objects.is_empty();
        let (mut bare, moved) = bare(&toks, deletes);
        // `문서를 …`, `문서 맞춤법 …`, `이 공문을 …`: 고칠 것이 문서다.
        let generic = |p: &Phrase| {
            p.words.iter().all(|w| GENERIC.contains(&w.as_str())) && p.words.iter().any(|w| ["문서", "본문"].contains(&w.as_str()))
        };
        ask.whole |= ask.objects.iter().chain(&bare).any(generic);
        let paper = |t: &Tok| t.quoted.is_none() && !of_paper(t) && PAPERS.contains(&josa(&t.text).map_or(t.text.as_str(), |(stem, _)| stem));
        ask.whole |= toks.windows(2).any(|w| w[0].quoted.is_none() && ["이", "본"].contains(&w[0].text.as_str()) && paper(&w[1]));
        ask.wipes = deletes && ask.objects.iter().all(|p| p.words.last().is_some_and(|w| ANYTHING.contains(&w.as_str())));
        ask.paper = !deletes && !ask.adds && matches!(ask.objects.as_slice(), [p] if matches!(p.words.as_slice(), [w] if PAPERS.contains(&w.as_str())));
        if ask.whole {
            let paper = |p: &Phrase| p.words.iter().all(|w| PAPERS.contains(&w.as_str()) || GENERIC.contains(&w.as_str()));
            ask.objects.retain(|p| !paper(p));
            bare.retain(|p| !paper(p));
        }
        for list in [&mut ask.objects, &mut ask.topics, &mut ask.subjects, &mut ask.owners, &mut ask.places, &mut bare, &mut ask.except] {
            settle(list);
        }
        // `도서관 말고 강당으로`, `모자 빼고 돗자리를 넣어`: 고칠 곳을 따로 적지 않았으면 뺀 말이 고칠 곳이다.
        let lists: &[&Vec<Phrase>] = if ask.adds { &[&ask.places] } else { &[&ask.objects, &ask.topics, &ask.subjects, &ask.owners, &ask.places, &bare] };
        let value = toks.iter().any(value_to);
        if !ask.except.is_empty() && !ask.all && !ask.whole && ask.numbers.is_empty() && lists.iter().all(|l| l.is_empty()) {
            ask.elsewhere |= !(ask.adds || value);
            ask.adds = false;
            ask.objects = std::mem::take(&mut ask.except);
        }
        // `이 문서의 맞춤법을`: 문서에서 찾을 말이 없으면 문서 전체다.
        ask.whole |= ask.objects.is_empty() && ask.topics.is_empty() && toks.iter().any(of_paper);
        ask.complete |= named || ask.styled;
        ask.bare = bare;
        // 새 값의 갈래는 찾을 말을 뺀 나머지에서 본다(`6월 1일 장소를 체육관으로`의 새 값은 날짜가 아니다).
        let mut rest = request.split_whitespace().collect::<Vec<_>>().join(" ");
        for p in ask.quoted.iter().chain(&ask.objects).chain(&ask.topics).chain(&ask.except).chain(ask.bare.iter().filter(|_| !named)) {
            rest = rest.replacen(&p.raws.join(" "), "", 1);
        }
        ask.wants = Sort::ALL.into_iter().filter(|s| s.asked(&rest)).collect();
        if let Some(p) = ask.bare.last_mut() {
            // `쉬운 말로`: 꾸미는 말만 남았다. `신청인`과 `비고난`은 이름씨다.
            let last = p.words.last().map_or("", String::as_str);
            p.vague |= is_modifier(last) && (last.ends_with("적인") || !last.ends_with(['인', '난']));
        }
        ask.bare_must = deletes || value || moved;
        ask
    }

    /// `제목 빼고`의 앞말을 `except`로 떼어 낸다. 빼거나 그대로 두라고 한 것이 있으면(`cut`) `나머지`는 모두라는 말이다.
    fn leave_out(&mut self, toks: &mut Vec<Tok>, mut cut: bool) {
        let others = |t: &Tok| t.quoted.is_none() && t.text.starts_with("나머지");
        let every = self.all || toks.iter().any(others);
        let mut i = 1;
        while i < toks.len() {
            let mut said = Vec::new();
            let mut from = if leaves_out(toks, i) { said_before(toks, i, &mut said) } else { toks.len() };
            // `제목에서 안내를 빼고`: 안내를 지우라는 말이다.
            if from > i || (!every && from > 0 && toks[from - 1].text.ends_with("에서")) {
                i += 1;
                continue;
            }
            // `이 문단 빼고`: 자리로만 말하면 무엇을 빼야 하는지 모른다.
            from -= usize::from(from > 0 && [&NEAR[..], &FAR].concat().contains(&toks[from - 1].text.as_str()));
            let mut left = Ask::default();
            left.point(&toks[from..i]);
            let table = said.last().is_some_and(|p| p.words.last().is_some_and(|w| w == "표"));
            self.elsewhere |= left.here || left.elsewhere || left.edge || table;
            self.except.extend(said);
            toks.drain(from..=i);
            (i, cut) = (from.max(1), true);
        }
        if let Some(k) = toks.iter().position(others).filter(|_| cut) {
            let part = |n: &Tok| match josa(&n.text) {
                Some((_, Josa::To)) => false,
                j => [&PART[..], &GENERIC].concat().contains(&j.map_or(n.text.as_str(), |j| j.0)),
            };
            let part = toks.get(k + 1).is_some_and(part);
            toks.drain(k..=k + usize::from(part));
            self.all = true;
        }
    }

    /// 글머리 번호로 적은 자리. `회의를 3번 해`처럼 다른 말 뒤에 온 것은 세는 말이다.
    fn numbered(&mut self, toks: &[Tok]) {
        const TIMES: [&str; 8] = ["반복", "되풀이", "더", "이상", "씩", "정도", "말", "연속"];
        let mut lead = true;
        for (i, t) in toks.iter().enumerate() {
            let next = toks.get(i + 1).filter(|n| n.quoted.is_none()).map_or("", |n| n.text.as_str());
            let (stem, kind) = josa(&t.text).map_or((t.text.as_str(), None), |(s, k)| (s, Some(k)));
            let joined = is_ga(&t.text) && (next.starts_with("항목") || josa(next).is_some_and(|(s, _)| s == "항"));
            let mark = if joined { Some(t.text.clone()) } else { number_mark(stem) };
            let counts = kind.is_none() && TIMES.iter().any(|w| next.starts_with(w));
            if let Some(mark) = mark.filter(|_| lead && t.quoted.is_none() && kind != Some(Josa::To) && !counts) {
                let word = if joined { format!("{mark} 항목") } else { stem.to_owned() };
                self.numbers.push(Number { mark, word });
                continue;
            }
            // `3, 4번`의 3, `1, 2번 붙임`의 1.
            let digits = |t: &Tok| t.quoted.is_none() && t.comma && (1..=3).contains(&t.text.len()) && t.text.bytes().all(|b| b.is_ascii_digit());
            let then = toks[i..].iter().find(|t| !digits(t)).filter(|t| t.quoted.is_none());
            if let Some(then) = then.and_then(|t| number_mark(josa(&t.text).map_or(&t.text, |j| j.0))).filter(|_| lead && digits(t)) {
                let (head, gap) = if then.starts_with(ATTACHED) { (ATTACHED, " ") } else { ("", "") };
                self.numbers.push(Number { mark: format!("{head}{}", t.text), word: format!("{head}{gap}{}번", t.text) });
                continue;
            }
            let word = t.text.as_str();
            lead = t.quoted.is_none() && (kind.is_some() || t.comma || STOP.contains(&word) || JOIN.contains(&word) || PAPERS.contains(&word));
        }
    }

    /// 자리를 가리키는 말: 이 문단, 여기, 위 문단.
    fn point(&mut self, toks: &[Tok]) {
        let place = |t: &Tok| t.quoted.is_none() && PLACE.iter().any(|p| t.text.starts_with(p));
        for (i, t) in toks.iter().enumerate().filter(|(_, t)| t.quoted.is_none()) {
            let part = |n: &Tok| n.quoted.is_none() && PART.contains(&josa(&n.text).map_or(n.text.as_str(), |(s, _)| s));
            let next = toks.get(i + 1).is_some_and(|n| place(n) || part(n));
            let glued = |lead: &[&str]| lead.iter().any(|l| t.text.strip_prefix(l).is_some_and(|rest| PLACE.iter().any(|p| rest.starts_with(p))));
            self.here |= t.text.starts_with("여기") || (NEAR.contains(&t.text.as_str()) && next) || glued(&NEAR);
            self.elsewhere |= (FAR.contains(&t.text.as_str()) && next) || glued(&FAR);
            if let Some((len, alone)) = nth(toks, i) {
                let after = toks.get(i + len).filter(|n| n.quoted.is_none());
                self.elsewhere |= alone || after.is_some_and(|n| place(n) || NTH_PLACE.iter().any(|p| n.text.starts_with(p)));
            }
            self.edge |= beside(toks, i, &EDGE).is_some_and(|b| b.is_none()) || (self.adds && beside(toks, i, &BESIDE).is_some_and(|b| b.is_none()));
        }
    }

    /// 따옴표 안 글 가운데 새 값(`"봄"으로`, `→ "봄"`)과 새로 넣을 글(`'돗자리'를 추가해`)이 아닌 것.
    fn quotes(&mut self, toks: &[Tok]) {
        let mut found: Vec<(&str, &str)> = Vec::new();
        let (mut value, mut object) = (false, false);
        for (i, t) in toks.iter().enumerate() {
            let Some(q) = &t.quoted else {
                object |= matches!(josa(&t.text), Some((_, Josa::Obj)));
                continue;
            };
            let after = if t.text.is_empty() && !t.comma { toks.get(i + 1).filter(|n| n.quoted.is_none()).map_or("", |n| &n.text) } else { &t.text };
            let arrow = i > 0 && ["→", "->", "=>", "➡"].contains(&toks[i - 1].text.as_str());
            // `학년부장을 '홍길동' 선생님으로`: 앞에 고칠 것을 따로 적었다.
            let late = object && matches!(josa(after), Some((_, Josa::To)));
            if arrow || late || ["로", "으로", "라고", "이라고"].contains(&after) {
                value = true;
            } else {
                found.push((q, after));
            }
            object |= ["을", "를"].contains(&t.text.as_str());
        }
        self.complete |= value;
        if self.adds && !value && !toks.iter().any(value_to) {
            let all = found.len();
            found.retain(|(_, after)| !(["을", "를"].contains(after) || after.starts_with("라는") || after.starts_with("이라는")));
            self.fresh = found.len() < all;
        }
        let trim = |q: &str| Some(q.trim_matches(['~', '-', '…'])).filter(|t| !t.is_empty()).unwrap_or(q).to_owned();
        self.quoted = found.into_iter().map(|(q, _)| Phrase { quoted: true, ..Phrase::of(vec![trim(q)]) }).collect();
    }

    fn token(&mut self, toks: &[Tok], i: usize) {
        let t = &toks[i];
        if t.quoted.is_some() {
            return;
        }
        self.styled |= is_style(&t.text);
        self.complete |= is_verb(&t.text);
        // `준비물 끝에`, `제출 기한 앞에`: 앞말이 자리다.
        if let Some(Some(k)) = beside(toks, i, &EDGE).or_else(|| beside(toks, i, &BESIDE)) {
            if toks[k].quoted.is_none() {
                let stem = josa_of(&toks[k].text).unwrap_or(&toks[k].text);
                phrase(toks, k, stem, Link::Main, &mut self.places);
            }
            return;
        }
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

/// `끝에`, `뒤에`인가. 그 앞에 자리를 말하는 어절이 있으면 그 차례를, 없으면(`맨 끝에`, `문서 끝에`) 안쪽이 `None`이다.
fn beside(toks: &[Tok], i: usize, ends: &[&str]) -> Option<Option<usize>> {
    const MOST: [&str; 4] = ["맨", "제일", "가장", "그"];
    let stem = ["에다가", "에다", "에"].iter().find_map(|e| toks[i].text.strip_suffix(e)).filter(|_| toks[i].quoted.is_none())?;
    if !ends.contains(&stem) {
        return None;
    }
    let mut k = i;
    while k > 0 && toks[k - 1].quoted.is_none() && MOST.contains(&toks[k - 1].text.as_str()) {
        k -= 1;
    }
    let before = k.checked_sub(1).filter(|&k| !toks[k].comma);
    Some(before.filter(|&k| {
        let t = &toks[k];
        let word = josa_of(&t.text).unwrap_or(&t.text);
        let other = matches!(josa(&t.text), Some((_, kind)) if kind != Josa::Of);
        t.quoted.is_some() || !(other || PAPERS.contains(&word) || STOP.contains(&word) || is_verb(word))
    }))
}

/// `i`에서 끝나는 찾을 말과, 쉼표·`와`·`및`으로 이어진 앞의 것들. 첫 어절의 차례를 돌려준다.
fn phrase(toks: &[Tok], i: usize, stem: &str, link: Link, out: &mut Vec<Phrase>) -> usize {
    if STOP.contains(&stem) {
        return i;
    }
    let mut words = vec![stem.to_owned()];
    let mut raws = vec![raw_stem(&toks[i], stem)];
    // `…의`의 앞말과, 그 뒤의 어절 수.
    let mut owner: Option<(String, usize)> = None;
    // 이어진 앞말: (끝 어절, 조사를 뗀 말, 갈래)
    let mut linked: Option<(usize, String, Link)> = None;
    for k in (0..i).rev() {
        let t = &toks[k];
        if words.len() == WORDS_MAX || t.quoted.is_some() || STOP.contains(&t.text.as_str()) || (is_verb(&t.text) && !NOUN_VERBS.contains(&t.text.as_str())) || is_style(&t.text) {
            break;
        }
        if t.raw.ends_with(['.', '!', '?', ';']) && !has_digit(&t.text) {
            break;
        }
        // `이 문서의 제출 기한을`: 문서는 찾을 말이 아니다.
        if of_paper(t) && (["문서", "공문", "본문", "글"].iter().any(|w| t.text.starts_with(w)) || toks[..k].last().is_some_and(|b| b.text == "이" || b.text == "본")) {
            break;
        }
        // `공손하게 하고`는 할 일의 끝이다.
        if t.text == "하고" && k > 0 && is_style(&toks[k - 1].text) {
            break;
        }
        if JOIN.contains(&t.text.as_str()) {
            linked = k.checked_sub(1).map(|j| (j, toks[j].text.clone(), Link::Extra));
            break;
        }
        match josa(&t.text) {
            // `주차에 관한 문장을`.
            Some((before, Josa::At)) if t.text.ends_with('에') && ["관한", "대한"].contains(&words[0].as_str()) => {
                words.insert(0, before.to_owned());
                raws.insert(0, raw_stem(t, before));
                continue;
            }
            Some((_, Josa::Obj | Josa::At | Josa::To)) => break,
            Some((_, Josa::Top)) if t.text.ends_with(['은', '는']) => break,
            Some((before, Josa::And)) => {
                linked = Some((k, before.to_owned(), if t.text.ends_with('과') && !has_digit(before) && number_mark(before).is_none() { Link::Maybe } else { Link::Extra }));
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
        raws.insert(0, t.raw.clone());
    }
    let shown = owner.as_ref().map_or(words.len(), |o| o.1);
    let mut first = i + 1 - words.len();
    if let Some((j, before, kind)) = linked {
        // `과`가 낱말의 끝일 수도 있으면 붙인 채로도 찾는다.
        if kind == Link::Maybe {
            words.insert(0, toks[j].text.clone());
            raws.insert(0, toks[j].raw.clone());
        }
        // 고칠 곳 뒤의 숫자는 새 값일 수 있다(`일시를 5월 3일, 장소를 …로`). 앞에 고칠 곳이 없으면 곳을 가리키는 말이다(`1반과 2반 학생 수를 …로`).
        let value = has_digit(&before) && toks.iter().any(value_to) && toks[..j].iter().any(is_place);
        let noun = toks[j].quoted.is_none() && !is_verb(&before) && !value;
        if noun && !matches!(josa(&before), Some((_, Josa::Obj | Josa::To | Josa::At))) {
            first = phrase(toks, j, &before, kind, out);
        }
    }
    let mut p = Phrase::of(words);
    p.raws = raws;
    p.shown = p.words.len() - shown;
    p.owner = owner.map(|o| o.0);
    p.link = link;
    out.push(p);
    first
}

/// `stem`까지만 남긴 적은 그대로의 어절.
fn raw_stem(t: &Tok, stem: &str) -> String {
    let josa = t.text.strip_prefix(stem).unwrap_or("");
    t.raw.rfind(josa).filter(|_| !josa.is_empty()).map_or_else(|| stem.to_owned(), |i| t.raw[..i].to_owned())
}

/// 조사 없이 앞에 적은 말들: 새 값이나 하라는 말의 앞까지. 꾸미는 말이면(`공문 형식으로`) 없는 셈이다. 옮기는 만큼(`하루`)을 적었는지도.
fn bare(toks: &[Tok], deletes: bool) -> (Vec<Phrase>, bool) {
    const COUNTS: [&str; 5] = ["하나", "한개", "둘", "셋", "여러"];
    // 때를 적은 새 값(`기한 다음 주 금요일로`).
    const SOON: [&str; 11] = ["다음", "다음주", "다음달", "이번", "이번주", "내일", "모레", "글피", "주말", "오전", "오후"];
    let plain = |t: &Tok| t.quoted.is_some() || is_verb(&t.text) || is_style(&t.text) || josa(&t.text).is_some_and(|j| j.1 != Josa::And);
    let hard = |i: usize| {
        let noun = NOUN_VERBS.contains(&toks[i].text.as_str()) && toks.get(i + 1).is_some_and(|n| !plain(n) && !STOP.contains(&n.text.as_str()));
        plain(&toks[i]) && !(noun && toks[i].quoted.is_none())
    };
    // 숫자는 새 값일 때가 많지만, 맨 앞이고 뒤에 이름씨가 이어지거나(`2학년 금액 500,000으로`) 지우라는 말이면 찾을 말이다.
    let mut lead = true;
    let deletes = deletes && !toks.iter().any(value_to);
    let stops = |(i, t): (usize, &Tok)| {
        lead &= has_digit(&t.text);
        let noun = toks.get(i + 1).is_some_and(|n| !plain(n) && !SOON.contains(&n.text.as_str()));
        hard(i) || (has_digit(&t.text) && !deletes && !(lead && noun)) || (i > 0 && (SOON.contains(&t.text.as_str()) || t.text.ends_with("요일")))
    };
    let end = toks.iter().enumerate().position(stops).unwrap_or(toks.len());
    if let Some((stem, Josa::To)) = toks.get(end).and_then(|t| josa(&t.text)) {
        let sorts = Sort::ALL.iter().flat_map(|s| s.names());
        if sorts.chain(&MANNER).chain(&PAPERS).any(|m| stem == *m || (m.chars().count() > 1 && stem.ends_with(m))) {
            return (Vec::new(), false);
        }
    }
    let mut kept: Vec<Tok> = toks[..end].iter().filter(|t| !STOP.contains(&t.text.as_str())).cloned().collect();
    let all = kept.len();
    while let Some(n) = (1..=2).find(|&n| kept.len() >= n && SPANS.contains(&kept[kept.len() - n..].iter().map(|t| t.text.as_str()).collect::<String>().trim_end_matches('씩'))) {
        kept.truncate(kept.len() - n);
    }
    let moved = kept.len() < all;
    while kept.len() > 1 && kept.last().is_some_and(|t| COUNTS.contains(&t.text.as_str())) {
        kept.pop();
    }
    let mut out = Vec::new();
    if let Some(last) = kept.last().filter(|_| kept.iter().map(|t| t.text.chars().count()).sum::<usize>() > 1) {
        phrase(&kept, kept.len() - 1, &last.text, Link::Main, &mut out);
    }
    (out, moved)
}

/// 글 자체를 가리키는 끝말과 `관련`처럼 앞말을 잇는 말을 떼고 갈래를 붙인다. 남는 말이 없으면 뺀다. `결론의 맞춤법과 띄어쓰기를`처럼 끝의 것이
/// 통째로 빠지면 이어 적은 앞의 것이 고칠 곳이다.
fn settle(list: &mut Vec<Phrase>) {
    let mut linked = false;
    for mut p in std::mem::take(list) {
        let main = p.link == Link::Main;
        if trim(&mut p) {
            linked = !main;
            list.push(p);
        } else if main && std::mem::take(&mut linked) {
            if let Some(last) = list.last_mut() {
                last.link = Link::Main;
            }
        }
    }
}

fn trim(p: &mut Phrase) -> bool {
    let full = p.words.clone();
    // `맞춤법과 띄어쓰기를`의 `맞춤법과`도 글 자체를 가리킨다.
    let generic = |w: &str| GENERIC.contains(&w) || w.strip_suffix('과').is_some_and(|w| GENERIC.contains(&w));
    while p.words.last().is_some_and(|w| generic(w) || (p.words.len() > 1 && ABOUT.contains(&w.as_str()))) {
        p.words.pop();
        p.raws.pop();
    }
    let cut = p.words.len() < full.len();
    // `결론의 맞춤법을`: 찾을 말은 `결론`이다.
    if let (true, Some(owner), Some(last), Some(raw)) = (cut, &p.owner, p.words.last_mut(), p.raws.last_mut()) {
        if josa_of(last) == Some(owner) {
            *last = owner.clone();
            *raw = owner.clone();
        }
    }
    let Some(last) = p.words.last() else { return false };
    p.vague = cut && is_modifier(last);
    p.full = cut.then_some(full);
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
}
