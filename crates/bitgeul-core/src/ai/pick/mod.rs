//! 추리기: 고르지 않고 적은 요청("제출 기한을 12월 23일로 바꿔 줘")이 가리키는 문단을 문서에서 찾는다. 통신도 문서 고치기도 없는 순수
//! 함수다. 여기서 나온 문단만 밖으로 나갈 수 있고, 나가기 전에 화면에 보인다(기술문서 "AI 계층").
//!
//! 할 일이 여럿이면(`일시를 …로 바꾸고 장소는 …`) 갈라서([`ask::read`]) 저마다 찾아 모은다. 하나라도 찾지 못하면 그 말을 알리고 아무것도
//! 고르지 않는다. `제목 빼고`의 제목은 찾아서 모두에서 뺀다. `서식은 그대로 둬`는 고치는 법이라 고르는 데 쓰지 않는다([`Picker::keep`]). 저마다
//! 차례로 보고 처음 맞는 것을 쓴다. 확신이 없으면 넓게 고르지 않고 묻는다.
//! 0. "이 문단", "여기": 커서가 있는 문단. "위 문단", "두 번째 항목", "맨 끝에"처럼 커서가 아닌 자리는 모른다고 한다. "3번 항목"은
//!    글머리 번호로, "붙임 2"는 붙임 줄부터 이어지는 번호로 찾는다.
//! 1. 따옴표 안의 말. 그 말이 없으면 없다고 하고 다른 말로 넘어가지 않는다. 새로 넣을 글("'돗자리'를 추가해")은 찾지 않는다.
//! 2. 을·를의 앞말([`ask`]), 없으면 은·는, 이·가, 의, 에의 앞말, 조사 없이 적은 말. 긴 말부터 찾는다. 갈래 낱말(날짜, 전화번호, 금액,
//!    시간)이면 이름표를 먼저 보고 그 꼴이 든 문단을 찾는다. 모두라고 했으면 이름표를 보지 않는다. 날짜와 시각은 값으로 견준다.
//! 3. 찾을 말이 없고 "문서 전체", "모두"라고 했으면 글이 있는 문단 전부(늘 보이고 보낸다). 지우라는 말이면 어디인지 묻는다.
//! 4. 그것도 없으면("더 공손하게 고쳐 줘") 커서가 있는 문단.
//!
//! 새 값이 날짜 같은 갈래면 그 꼴이 곁에 있는 곳만 쓴다: 같은 문단 → 표의 값 칸 → 바로 다음 문단. 표는 이름표가 윗줄에 있는지 왼쪽에
//! 있는지 가려 읽고([`map`]), 앞말이 있으면 줄과 열이 만나는 칸만 쓴다(`김하나 연락처`). 문서에 없는 호칭(`김하나 선생님`)은 떼고 본다. 앞말이
//! 문서에 없거나 값이 여러 줄에 있으면 누구의 것인지 묻는다. 표 칸이 고칠 곳이면 이름표 칸을 함께 보낸다(`label`). 앞뒤 문단은 딸려
//! 보내지 않는다.
//!
//! 양이 많으면 자르지 않는다: 한 낱말이 [`FEW_PARAS`]곳을 넘으면 묻고([`Miss::Many`]), 모두라고 했으면 [`MOST_PARAS`]문단까지 받되
//! 늘 보이고 보내게 한다(`confirm`). 그보다 많으면 보내지 않는다([`Miss::TooMany`]).

mod ask;
#[cfg(test)]
mod asks;
mod map;
mod sort;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use ask::{josa_of, Ask, Key, Link, Number, Phrase};
use map::{cols_meet, heads, is_label, rows_meet, Map, Read};
pub use sort::Sort;

/// 묻지 않고 보낼 수 있는 양.
pub const FEW_PARAS: usize = 12;
pub const FEW_CHARS: usize = 4_000;
/// 보이고 나서 보낼 수 있는 양.
pub const MOST_PARAS: usize = 60;
pub const MOST_CHARS: usize = 20_000;

/// 이름표 칸으로 보는 글자 수: 찾은 말에 이만큼까지 더 붙어 있어도 된다(`제출 기한(예정)`).
const LABEL_EXTRA: usize = 8;

/// 표 칸의 자리. `rows`·`cols`는 병합 수, `shade`는 바탕색(없으면 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellAt {
    pub table: u32,
    pub row: u32,
    pub col: u32,
    pub rows: u32,
    pub cols: u32,
    pub shade: u32,
}

/// 본문이나 표 칸의 문단 하나. 문서 차례로 준다.
pub struct Spot<'a> {
    pub text: &'a str,
    /// 같은 본문 구역이나 같은 칸의 문단끼리 같은 번호.
    pub list: u32,
    pub cell: Option<CellAt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Whole,
    Sort(Sort),
    Word,
    Caret,
}

/// 추린 곳(`spots`의 차례). `label`은 함께 보내는 이름표 칸의 문단으로 `target`과 겹치지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    pub target: Vec<usize>,
    pub label: Vec<usize>,
    /// 양이 많아 늘 내용을 보이고 보내야 한다.
    pub confirm: bool,
    /// 가리켰지만 잠겨서 뺀 문단의 수.
    pub locked: usize,
}

impl Found {
    /// 표의 값 `i`를 말해 주는 이름표들: 함께 보내는 이름표 가운데 같은 표에서 줄이 겹치는 것, 그다음 열이 겹치는 것.
    pub fn names(&self, spots: &[Spot], i: usize) -> Vec<usize> {
        let meet = |f: fn(&CellAt, &CellAt) -> bool, k: usize| match (spots[i].cell, spots[k].cell) {
            (Some(a), Some(b)) => a.table == b.table && f(&a, &b),
            _ => false,
        };
        let row = self.label.iter().copied().filter(|&k| meet(rows_meet, k));
        row.chain(self.label.iter().copied().filter(|&k| !meet(rows_meet, k) && meet(cols_meet, k))).collect()
    }
}

/// 추리지 못했다. 모두 보내지 않는다.
#[derive(Clone, PartialEq, Eq)]
pub enum Miss {
    /// 문서에 없는 말. `tried`: 그 말을 다 담은 찾아본 말들(머리말이나 각주에라도 있는지 묻는 데 쓴다).
    None { word: String, tried: Vec<String> },
    /// 여러 곳에 있거나, 표의 여러 줄에 있어 어느 것인지 모른다.
    Many { word: String, count: usize },
    /// 한 번에 보낼 수 있는 양을 넘는다.
    TooMany { count: usize },
    NoTarget,
    /// 값이 들 칸이 비었다. 빈 칸은 채울 수 없다.
    Blank { word: String },
    /// 가리킨 곳이 모두 잠겼다. `word`가 없으면 커서가 있는 문단이다.
    Locked { word: Option<String> },
}

/// 요청에서 온 말은 `Debug`에 싣지 않는다. 시험은 견주는 데 쓴다.
impl std::fmt::Debug for Miss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let chars = |s: &str| s.chars().count();
        match self {
            Miss::None { word, tried } => write!(f, "None({}자, {}번)", chars(word), tried.len()),
            Miss::Many { word, count } => write!(f, "Many({}자, {count})", chars(word)),
            Miss::TooMany { count } => write!(f, "TooMany({count})"),
            Miss::Blank { word } => write!(f, "Blank({}자)", chars(word)),
            Miss::NoTarget => f.write_str("NoTarget"),
            Miss::Locked { word } => write!(f, "Locked({:?})", word.as_deref().map(chars)),
        }
    }
}

/// 추린다. `caret`은 커서가 있는 문단, `locked`는 그 문단이 잠겼는지(고칠 곳으로 고른 것만 묻는다).
/// 고치는 법만 이어 적은 것(`… 줄이고 공손하게`)은 앞에서 찾은 곳의 일이다.
pub fn pick(request: &str, spots: &[Spot], caret: Option<usize>, locked: &mut dyn FnMut(usize) -> bool) -> Result<Found, Miss> {
    let (asks, kept, spare) = ask::read(request);
    let mut p = Picker {
        map: Map::new(spots),
        all: asks.iter().any(|a| a.all || a.whole),
        wants: &[],
        got: Vec::new(),
        kind: Kind::Word,
        out: BTreeSet::new(),
        kept: BTreeSet::new(),
    };
    p.keep(&kept);
    let tables = asks.iter().chain(&spare).any(|a| a.tables) && spots.iter().any(|s| s.cell.is_some());
    let (mut word, mut here, mut kinds) = (None, false, Vec::new());
    // 할 일마다 찾은 것의 끝과, 모두에서 빼라고 했는지.
    let mut ends: Vec<(usize, bool)> = Vec::new();
    for ask in &asks {
        p.wants = &ask.wants;
        p.kind = Kind::Word;
        // `표에서`라고 했으면 표 안에서 먼저 찾고, 거기 없으면 문서에서 찾는다.
        p.map.tables_only = tables;
        let mut found = p.places(ask);
        if tables && matches!(found, Err(Stop::Miss(Miss::None { .. }))) {
            p.map.tables_only = false;
            found = p.places(ask);
        }
        if matches!(found, Err(Stop::Caret)) && !ask.here {
            found = p.spared(&spare);
            here |= spare.iter().any(|a| a.here);
        }
        match found {
            Ok(w) => {
                word = word.or(w);
                kinds.push(p.kind);
            }
            Err(Stop::Caret) => here |= ask.here,
            // 뒷말은 아직 적는 중이다. 자리를 가리켰으면(`위 문단도`) 지나치지 않는다.
            Err(Stop::Miss(Miss::NoTarget)) if !(ask.complete || ask.elsewhere || ask.edge || ends.is_empty()) => {}
            Err(Stop::Miss(m)) => return Err(m),
        }
        ends.push((p.got.len(), !ask.except.is_empty() && (ask.all || ask.whole)));
    }
    p.leave(&ends)?;
    p.kind = match kinds.as_slice() {
        [] => Kind::Caret,
        [first, rest @ ..] if rest.iter().all(|k| k == first) => *first,
        _ if kinds.contains(&Kind::Whole) => Kind::Whole,
        _ => Kind::Word,
    };
    if here || p.kind == Kind::Caret {
        p.got.push(Place::one(caret.filter(|&i| spots.get(i).is_some_and(|s| !blank(s.text)) && !p.out.contains(&i)).ok_or(Miss::NoTarget)?));
    }
    p.finish(word, locked)
}

fn blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

/// 견줄 글: 빈칸을 빼고 소문자로.
fn key(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\u{200b}' | '\u{2060}' | '\u{feff}')).flat_map(char::to_lowercase).collect()
}

/// 찾은 곳 하나: 고칠 문단들과 이름표 문단들.
#[derive(Clone)]
struct Place {
    target: Vec<usize>,
    label: Vec<usize>,
    /// 표에서 값을 읽었으면 그 줄(표, 행). 같은 표의 여러 줄에서 나오면 어느 것인지 모른다.
    row: Option<(u32, u32)>,
}

impl Place {
    fn one(i: usize) -> Place {
        Place { target: vec![i], label: Vec::new(), row: None }
    }
}

fn missing(p: &Phrase) -> Stop {
    let tried = p.keys().into_iter().filter(|k| k.from <= p.shown).map(|k| k.text).collect();
    Stop::Miss(Miss::None { word: p.name(), tried })
}

enum Stop {
    /// 가리키는 말이 없다: 커서가 있는 문단.
    Caret,
    Miss(Miss),
}

/// 말 하나를 찾은 답.
enum Answer {
    /// 갈래로 찾았으면 그 갈래도.
    Got(Option<Sort>, Vec<Place>),
    /// 어느 것인지 모른다. 말한 것과 곳의 수.
    Which(String, usize, Vec<Place>),
    Blank(String),
    Nothing,
}

struct Picker<'a> {
    map: Map<'a>,
    all: bool,
    wants: &'a [Sort],
    got: Vec<Place>,
    kind: Kind,
    /// 빼라고 한 문단(`제목 빼고`)과 그대로 두라고 한 문단(`제목은 그대로 둬`).
    out: BTreeSet<usize>,
    kept: BTreeSet<usize>,
}

const NOWHERE: Stop = Stop::Miss(Miss::NoTarget);

impl<'a> Picker<'a> {
    /// 요청이 가리키는 곳을 `got`에 모은다. 돌려주는 것은 사람에게 말할 때 쓸 말.
    fn places(&mut self, ask: &Ask) -> Result<Option<String>, Stop> {
        if ask.elsewhere || ask.edge {
            return Err(NOWHERE);
        }
        if ask.here {
            return Err(Stop::Caret);
        }
        if !ask.except.is_empty() {
            self.except(ask)?;
        }
        self.said(ask)
    }

    /// 빼라고 한 곳(`제목 빼고`)을 찾아 둔다. 모두에서 빼는 것이면 어디인지 꼭 알아야 하고, 나머지를 지우라는 말이면 어디까지인지 묻는다.
    fn except(&mut self, ask: &Ask) -> Result<(), Stop> {
        let all = ask.all || ask.whole;
        if all && ask.deletes {
            return Err(NOWHERE);
        }
        // 새 값의 갈래는 고칠 곳의 것이다(`장소 말고 일시를 4월 17일로`).
        let wants = std::mem::take(&mut self.wants);
        for p in &ask.except {
            let places = self.all_of(p);
            if places.is_empty() && all {
                return Err(missing(p));
            }
            self.out.extend(self.whole(&places));
        }
        self.wants = wants;
        Ok(())
    }

    /// 그대로 두라고 한 말은 고치는 법이라 AI가 읽고 지킨다. 줄을 통째로 이르는 이름과 번호, 표의 이름표와 줄 이름만 빼 두고, 문단 안의
    /// 값(`시간`)이나 문서에 없는 말(`서식`)은 못 들은 것으로 한다.
    fn keep(&mut self, said: &[Phrase]) {
        const LINES: [&str; 6] = ["제목", "수신", "경유", "관련", "붙임", "발신"];
        for p in said {
            let word = key(p.words.last().map_or("", String::as_str));
            let line = |i: &usize| LINES.iter().any(|n| word.starts_with(n)) && heads(&self.map.keys()[*i], &word).next().is_some();
            // `담당자 전화번호는 그대로`: 담당자 칸의 글 일부일 뿐이다.
            let named = |q: &Place| q.label.iter().any(|&i| self.map.keys()[i].contains(&word)) || q.target.iter().any(|&i| is_label(&self.map.keys()[i], &word));
            let cells = |q: &Place| named(q) && q.target.iter().all(|&i| self.map.spots[i].cell.is_some());
            let numbered = ask::number_mark(&p.words.concat()).is_some();
            let mut places: Vec<Place> = self.all_of(p).into_iter().filter(|q| numbered || cells(q)).collect();
            places.extend((0..self.map.spots.len()).filter(line).map(Place::one));
            self.kept.extend(self.whole(&places));
        }
    }

    /// 고칠 곳을 따로 적지 않은 할 일에, `회비를 지우지 말고`처럼 앞에 적은 말이 가리키는 곳을 준다. 문서에 없는 말(`한자어를 쓰지 말고`)은 고치는
    /// 법이라 못 들은 것으로 하되, 새 값까지 적었으면(`회비를 만 원으로 올리지 말고`) 없다고 한다.
    fn spared(&mut self, spare: &[Ask]) -> Result<Option<String>, Stop> {
        let (from, mut word) = (self.got.len(), Err(Stop::Caret));
        for ask in spare {
            match self.places(ask) {
                Err(Stop::Caret) => {}
                Err(Stop::Miss(Miss::None { .. })) if !ask.bare_must => {}
                Ok(w) => word = word.or(Ok(w)),
                miss => return miss,
            }
        }
        for i in self.got[from..].iter().flat_map(|p| &p.target) {
            self.kept.remove(i);
        }
        word
    }

    /// 말이 가리키는 곳 모두.
    fn all_of(&self, p: &Phrase) -> Vec<Place> {
        if let Some(mark) = ask::number_mark(&p.words.concat()) {
            return self.map.numbered(&mark).into_iter().map(Place::one).collect();
        }
        match self.phrase(p) {
            Answer::Got(_, places) | Answer::Which(_, _, places) => places,
            _ => Vec::new(),
        }
    }

    /// 뺄 곳의 문단들. 표에서 이름표가 아닌 칸을 말했으면 그 줄이다(`김하나 빼고 연락처를 모두`).
    fn whole(&self, places: &[Place]) -> Vec<usize> {
        let rows: Vec<CellAt> = places.iter().filter(|p| p.label.is_empty()).flat_map(|p| &p.target).filter_map(|&i| self.map.spots[i].cell).collect();
        let row = |i: &usize| self.map.spots[*i].cell.is_some_and(|a| rows.iter().any(|b| a.table == b.table && rows_meet(&a, b)));
        places.iter().flat_map(|p| p.target.iter().chain(&p.label)).copied().chain((0..self.map.spots.len()).filter(row)).collect()
    }

    /// 찾은 곳 모두에서 뺀 곳을 뺀다. 할 일 하나라도 남는 곳이 없거나, 모두에서 빼라고 했는데 빠진 것이 없으면 어디인지 모른다. 그대로 두라고 한
    /// 곳은 그 할 일에 남는 곳이 있을 때만 뺀다.
    fn leave(&mut self, ends: &[(usize, bool)]) -> Result<(), Miss> {
        let without = |got: &[Place], out: &BTreeSet<usize>| -> Vec<Place> {
            let open = |p: &Place| p.target.iter().copied().filter(|i| !out.contains(i)).collect();
            got.iter().map(|p| Place { target: open(p), ..p.clone() }).filter(|p| !p.target.is_empty()).collect()
        };
        let count = |got: &[Place]| got.iter().map(|p| p.target.len()).sum::<usize>();
        let (mut from, mut left) = (0, Vec::new());
        for &(to, all) in ends {
            let got = &self.got[from..to];
            let open = without(got, &self.out);
            if (!got.is_empty() && open.is_empty()) || (all && count(&open) == count(got)) {
                return Err(Miss::NoTarget);
            }
            let kept = without(&open, &self.kept);
            left.extend(if kept.is_empty() { open } else { kept });
            from = to;
        }
        self.got = left;
        Ok(())
    }

    fn said(&mut self, ask: &Ask) -> Result<Option<String>, Stop> {
        if !ask.quoted.is_empty() {
            return self.named(&ask.quoted, true);
        }
        if !ask.numbers.is_empty() {
            // `2번 장소를`: 순번이 있는 표의 줄일 수 있다.
            let said = if ask.objects.is_empty() { &ask.bare } else { &ask.objects };
            for p in said.iter().filter(|p| p.link == Link::Main) {
                match (1..p.words.len()).find_map(|from| self.cross(p, from)) {
                    Some(Answer::Which(word, count, places)) if !self.all => return Err(self.which(word, count, &places)),
                    Some(Answer::Got(_, places) | Answer::Which(_, _, places)) => {
                        self.got.extend(places);
                        return Ok(Some(p.name()));
                    }
                    Some(Answer::Blank(word)) => return Err(Stop::Miss(Miss::Blank { word })),
                    _ => {}
                }
            }
            let word = self.numbered(&ask.numbers)?;
            // `3번과 장소를`: 번호가 아닌 말도 찾는다.
            let other: Vec<Phrase> = said.iter().filter(|p| !ask.numbers.iter().any(|n| p.words.join(" ").contains(&n.word))).cloned().collect();
            let joined = said.iter().any(|p| p.link != Link::Main);
            return match self.named(&other, joined) {
                Err(Stop::Caret) => Ok(word),
                done => done,
            };
        }
        if ask.adds && !ask.places.is_empty() {
            // 넣을 글을 따옴표로 적었으면 자리 말은 틀림없이 자리다.
            match self.named(&ask.places, ask.fresh) {
                Err(Stop::Caret) => {}
                done => return done,
            }
        }
        if ask.fresh {
            return Err(Stop::Caret);
        }
        // 넣을 글은 문서에 없는 것이 마땅하고, 문서 전체라고 했으면 문서에 없는 말(`외래어를`)도 볼 곳은 안다.
        if !ask.objects.is_empty() {
            match self.named(&ask.objects, !(ask.adds || ask.whole || ask.paper)) {
                Err(Stop::Caret) => return self.rest(ask),
                done => return done,
            }
        }
        if !ask.topics.is_empty() {
            match self.named(&ask.topics, ask.bare_must || !ask.wants.is_empty()) {
                Err(Stop::Caret) => {}
                done => return done,
            }
        }
        if !ask.styled {
            if !ask.subjects.is_empty() {
                match self.named(&ask.subjects, !ask.wants.is_empty()) {
                    Err(Stop::Caret) => {}
                    done => return done,
                }
            }
            for list in [&ask.owners, &ask.places] {
                if let Some(word) = self.try_named(list, false)? {
                    return Ok(Some(word));
                }
            }
        }
        if ask.complete && !ask.bare.is_empty() {
            let must = ask.bare_must || !ask.wants.is_empty() || (ask.all && !ask.whole) || ask.bare.len() > 1;
            match self.named(&ask.bare, must && !ask.adds) {
                Err(Stop::Caret) => {}
                done => return done,
            }
        }
        self.rest(ask)
    }

    /// 찾을 말이 없다: 문서 전체이거나 커서가 있는 문단.
    fn rest(&mut self, ask: &Ask) -> Result<Option<String>, Stop> {
        let all = ask.all || ask.whole || ask.paper;
        // 표라고만 하면 어느 표의 무엇인지 모르고, 모두 지우라고만 하면 무엇을 지울지 모른다.
        if (!ask.complete && !ask.whole) || ask.tables || (ask.wipes && all) {
            return Err(NOWHERE);
        }
        if !all {
            return Err(Stop::Caret);
        }
        self.kind = Kind::Whole;
        self.got.extend((0..self.map.spots.len()).filter(|&i| !blank(self.map.spots[i].text)).map(Place::one));
        if self.got.is_empty() { Err(NOWHERE) } else { Ok(None) }
    }

    /// 글머리 번호로 적은 자리. 여러 곳이면 어느 것인지 묻는다.
    fn numbered(&mut self, list: &[Number]) -> Result<Option<String>, Stop> {
        for n in list {
            let word = key(&n.word);
            let at: BTreeSet<usize> = self.map.numbered(&n.mark).into_iter().chain(self.map.hits(&word)).collect();
            let places = at.into_iter().map(Place::one).collect::<Vec<_>>();
            match places.len() {
                0 => return Err(Stop::Miss(Miss::None { word: n.word.clone(), tried: vec![word] })),
                1 => self.got.extend(places),
                _ if self.all => self.got.extend(places),
                count => return Err(self.which(n.word.clone(), count, &places)),
            }
        }
        Ok(list.first().map(|n| n.word.clone()))
    }

    /// 여러 곳이라 묻는다. 모두라고 해도 보낼 수 없는 양이면 그렇게 말한다.
    fn which(&self, word: String, count: usize, places: &[Place]) -> Stop {
        let paras: BTreeSet<usize> = places.iter().flat_map(|p| p.target.iter().chain(&p.label)).copied().collect();
        Stop::Miss(if self.fits(paras.iter()) { Miss::Many { word, count } } else { Miss::TooMany { count: paras.len() } })
    }

    fn chars<'i>(&self, paras: impl Iterator<Item = &'i usize>) -> usize {
        paras.map(|&i| self.map.spots[i].text.chars().count()).sum()
    }

    fn fits<'i>(&self, paras: impl ExactSizeIterator<Item = &'i usize>) -> bool {
        paras.len() <= MOST_PARAS && self.chars(paras) <= MOST_CHARS
    }

    /// 말들이 가리키는 곳을 모은다. 하나도 없으면 `must`일 때 없는 말이라고 하고, 아니면 커서 문단으로 돌린다.
    fn named(&mut self, list: &[Phrase], must: bool) -> Result<Option<String>, Stop> {
        if let Some(word) = self.try_named(list, must)? {
            return Ok(Some(word));
        }
        match list.iter().find(|p| p.link == Link::Main) {
            Some(p) if must && !p.vague => Err(missing(p)),
            _ => Err(Stop::Caret),
        }
    }

    /// 말들이 가리키는 곳을 모은다. 찾은 첫 말을 돌려준다. 빈 칸뿐이면 그렇게 말한다. 이어 적은 말(`일시와 장소를`) 가운데 하나만 없으면
    /// `must`일 때 그 말이 없다고 한다.
    fn try_named(&mut self, list: &[Phrase], must: bool) -> Result<Option<String>, Stop> {
        let (mut first, mut empty, mut sorts) = (None, None, Vec::new());
        // 이어 적은 말마다: 찾은 것이 있는가, 찾지 못한 말.
        let (mut some, mut lost) = (false, None);
        for (i, said) in list.iter().enumerate() {
            let p = &self.called(said);
            // `이은주와 김하나 연락처를`: 이은주의 것도 연락처다.
            let main = (i + 1..list.len()).find(|&k| list[k].link == Link::Main).filter(|_| p.link != Link::Main);
            let answer = main.and_then(|k| self.shared(p, &self.called(&list[k]), list[k - 1].link == Link::Maybe)).unwrap_or_else(|| self.phrase(p));
            let answer = match (answer, p.owner_phrase()) {
                (Answer::Nothing, Some(owner)) => self.phrase(&owner),
                (a, _) => a,
            };
            match answer {
                // `교육과`는 한 낱말일 수도 있다.
                Answer::Nothing if !p.vague && !(p.link == Link::Maybe && !self.map.hits(&format!("{}과", key(&said.name()))).is_empty()) => {
                    lost = lost.or(Some(said));
                }
                Answer::Nothing | Answer::Blank(_) => {}
                _ => some = true,
            }
            if p.link == Link::Main {
                if let (true, true, Some(p)) = (must, some, lost.take()) {
                    return Err(missing(p));
                }
                some = false;
            }
            let (sort, places) = match answer {
                Answer::Got(sort, places) => (sort, places),
                Answer::Which(_, _, places) if self.all => (None, places),
                Answer::Which(word, count, places) => return Err(self.which(word, count, &places)),
                Answer::Blank(word) => {
                    empty.get_or_insert(word);
                    continue;
                }
                Answer::Nothing => continue,
            };
            if places.len() > FEW_PARAS && !self.all {
                if p.link == Link::Maybe {
                    continue;
                }
                return Err(self.which(p.name(), places.len(), &places));
            }
            first.get_or_insert_with(|| p.name());
            sorts.push(sort);
            self.got.extend(places);
        }
        if let [Some(s), rest @ ..] = sorts.as_slice() {
            if rest.iter().all(|r| *r == Some(*s)) {
                self.kind = Kind::Sort(*s);
            }
        }
        match (first, empty) {
            (None, Some(word)) => Err(Stop::Miss(Miss::Blank { word })),
            (first, _) => Ok(first),
        }
    }

    /// 말 하나가 가리키는 곳. 온 말 → 표에서 앞말과 이름표가 만나는 칸 → 딸린 끝말을 뗀 말 → 짧은 말.
    fn phrase(&self, p: &Phrase) -> Answer {
        if p.quoted {
            return self.quoted(p);
        }
        if let Some((from, moment)) = p.moment() {
            let literal = p.keys().into_iter().find(|k| k.from <= from).map(|k| self.map.hits(&k.text)).unwrap_or_default();
            let mut at: Vec<usize> = self.map.same(moment).into_iter().chain(literal).collect::<BTreeSet<_>>().into_iter().collect();
            // `제출 기한 12월 15일`: 앞말이 함께 있는 곳이 있으면 그곳만.
            let before = p.before(from);
            let with = |i: &usize| before.iter().any(|w| self.map.keys()[*i].contains(w.as_str()));
            if at.iter().any(with) {
                at.retain(with);
            }
            return if at.is_empty() { Answer::Nothing } else { Answer::Got(None, at.into_iter().map(Place::one).collect()) };
        }
        if let Some(full) = p.full_phrase().filter(|f| !self.map.hits(&key(&f.words.concat())).is_empty()) {
            return self.phrase(&full);
        }
        let sorts = p.sort.as_ref().map_or(self.wants, |(s, _)| std::slice::from_ref(s));
        let (long, short): (Vec<_>, Vec<_>) = p.keys().into_iter().partition(|k| k.from == 0);
        let (long, short) = (self.found(p, long), self.found(p, short));
        // 갈래 낱말만 적고 모두라고 했으면 이름표를 보지 않는다. 표에서라고 했으면 이름표의 열이 먼저다.
        let named = p.sort.is_none() || !self.all || p.words.len() > 1 || self.map.tables_only;
        if named {
            if let Some(a) = self.near(p, &long, sorts) {
                return a;
            }
            // 새 값의 갈래를 모르면 온 말이 있는 곳이 답이다.
            if let Some((k, at)) = long.iter().find(|(_, at)| sorts.is_empty() && !at.is_empty()) {
                return self.settle(p, k, at.iter().map(|&i| (i, self.map.read(i, &k.text, &[]))));
            }
            if let Some(a) = (1..p.words.len()).find_map(|from| self.cross(p, from)) {
                return a;
            }
        }
        let whole = p.head_phrase().unwrap_or_else(|| p.clone());
        let head = if whole.words.len() < p.words.len() { self.found(&whole, whole.keys()) } else { Vec::new() };
        if named {
            // 앞말의 줄에 빈 칸이 있다는 것은 앞말이 통째로 이름표일 때만 뜻이 있다(`제출 방법`의 빈 칸은 `제출 날짜`의 것이 아니다).
            match self.near(&whole, &head, sorts) {
                Some(Answer::Blank(_)) if head.iter().any(|(k, at)| at.iter().any(|&i| self.map.keys()[i] == k.text)) => {
                    return Answer::Blank(p.shown_from(0));
                }
                Some(Answer::Blank(_)) => {}
                Some(a) => return a,
                None => {}
            }
            if let Some(a) = self.near(p, &short, sorts) {
                return a;
            }
        }
        let Some((sort, rest)) = &p.sort else {
            // 떼어 낸 앞말이 문서에 있으면 그 말과 함께 있는 곳만이다(`주차 안내`는 제목의 `안내`가 아니다).
            let short: Vec<(Key, Vec<usize>)> = short.into_iter().map(|(k, at)| (k.clone(), self.beside(p, &k, at))).collect();
            let lists = [(p, &long), (&whole, &head), (p, &short)];
            let first = lists.into_iter().flat_map(|(p, l)| l.iter().map(move |(k, at)| (p, k, at))).find(|(_, _, at)| !at.is_empty());
            return first.map_or(Answer::Nothing, |(p, k, at)| self.settle(p, k, at.iter().map(|&i| (i, self.map.read(i, &k.text, &[])))));
        };
        // `회의 날짜는 추후 알림`: 날짜는 아직 없지만 그 말이 있는 곳.
        if let Some((_, at)) = long.iter().chain(&short).find(|(k, at)| !sort.names().contains(&k.text.as_str()) && !at.is_empty()) {
            return Answer::Got(None, at.iter().copied().map(Place::one).collect());
        }
        // `3학년 금액`: 3학년이 없으면 다른 학년의 금액으로 넘어가지 않는다.
        if rest.iter().any(|w| w.chars().any(|c| c.is_ascii_digit())) {
            return Answer::Nothing;
        }
        let row = |i: usize| self.map.spots[i].cell.map(|c| (c.table, c.row));
        let every: Vec<Place> = self.map.open().filter(|&i| self.map.has(i, sorts)).map(|i| Place { row: row(i), ..Place::one(i) }).collect();
        let word = p.shown_from(p.words.len() - 1);
        // 앞말(`최나리 전화번호`)이 어디에도 없었다. 여럿이면 누구의 것인지 모른다.
        if every.len() > 1 && !rest.is_empty() && !self.all {
            return Answer::Which(word, every.len(), every);
        }
        self.judge(Some(*sort), word, None, every)
    }

    /// 앞말을 떼고 찾은 곳 `at` 가운데, 문서에 있는 앞말과 같은 문단이나 같은 표에 있는 것. 그 줄의 이름표면(`행사 장소`와 `장소: 도서관`) 앞말이
    /// 딴 데 적혀 있어도 된다.
    fn beside(&self, p: &Phrase, k: &Key, at: Vec<usize>) -> Vec<usize> {
        let before: Vec<Vec<usize>> = p.before(k.from).iter().map(|w| self.map.hits(w)).filter(|at| !at.is_empty()).collect();
        let table = |i: usize| self.map.spots[i].cell.map(|c| c.table);
        let with = |i: usize| before.iter().all(|at| at.iter().any(|&b| b == i || (table(b).is_some() && table(b) == table(i))));
        at.into_iter().filter(|&i| is_label(&self.map.keys()[i], &k.text) || with(i)).collect()
    }

    /// 문서에 없는 호칭을 뗀다(`이은주 선생님 전화번호` → `이은주 전화번호`). 호칭만으로 찾으면 다른 사람의 것이 된다.
    fn plain(&self, p: &Phrase) -> Phrase {
        const TITLES: [&str; 14] =
            ["선생님", "선생", "씨", "님", "교사", "교수", "교감", "교장", "과장", "부장", "실장", "팀장", "차장", "주무관"];
        let mut p = p.clone();
        let absent = |w: &str| self.map.hits(&key(w)).is_empty();
        for i in (0..p.words.len()).rev().filter(|_| !p.quoted) {
            let w = josa_of(&p.words[i]).unwrap_or(&p.words[i]).to_owned();
            let stem = ["선생님", "님", "씨"].iter().find_map(|t| w.strip_suffix(t)).filter(|s| s.chars().count() > 1);
            let title = TITLES.contains(&w.as_str()) || w.strip_suffix('님').is_some_and(|w| TITLES.contains(&w));
            if i > 0 && title && absent(&format!("{}{w}", p.words[i - 1])) {
                p.words.remove(i);
                p.raws.remove(i);
                p.owner = p.owner.map(|o| if o == w { p.words[i - 1].clone() } else { o });
                p.shown = p.shown.min(p.words.len() - 1);
            } else if let Some(stem) = stem.filter(|_| absent(&w)) {
                p.words[i] = stem.to_owned();
                p.raws[i] = stem.to_owned();
            }
        }
        p
    }

    /// 호칭을 뗀 말([`Picker::plain`]). 그 말이 표의 이름표이면(`부장` 열이 있는 표의 `연구부 부장`) 적은 그대로다.
    fn called(&self, said: &Phrase) -> Phrase {
        let plain = self.plain(said);
        if plain.words == said.words {
            return plain;
        }
        let mut p = said.clone();
        let named = (1..p.words.len()).any(|i| {
            let word = josa_of(&p.words[i]).unwrap_or(&p.words[i]).to_owned();
            let title = key(word.strip_suffix('님').unwrap_or(&word));
            p.words[i] = title.clone();
            let places = match self.cross(&p, i) {
                Some(Answer::Got(_, places) | Answer::Which(_, _, places)) => places,
                _ => return false,
            };
            // 줄의 이름이 아니라 만난 이름표에 그 말이 있어야 한다: `이은주 교사`의 교사는 직위 칸의 값이다.
            places.iter().flat_map(|p| &p.label).any(|&i| self.map.keys()[i].contains(&title))
        });
        if named { p } else { plain }
    }

    /// `이은주와 김하나 연락처`의 `이은주`를 뒷말의 이름표와 함께 읽는다. 뒷말에 제 앞말이 있을 때만이다: `성명과 소속`은 저마다
    /// 이름표다. `glued`면 `main`의 첫 어절은 `p`를 다시 적은 것이다(`교육과`일 수도 있어 붙여 둔다).
    fn shared(&self, p: &Phrase, main: &Phrase, glued: bool) -> Option<Answer> {
        let own = 1 + usize::from(glued);
        for from in own..main.words.len() {
            let mut both = p.clone();
            both.words.extend_from_slice(&main.words[from..]);
            both.raws.extend_from_slice(&main.raws[from..]);
            if let Some(a) = self.cross(&both, p.words.len()) {
                return Some(a);
            }
        }
        let (sort, _) = main.sort.as_ref().filter(|_| main.words.len() > own)?;
        self.near(p, &self.found(p, p.keys()), &[*sort])
    }

    /// 찾을 말마다 그 말이 든 문단. 갈래 낱말만 적었으면 이름표인 것만 본다: 날짜라는 말이 든 줄글은 날짜가 있는 곳이 아니다.
    fn found(&self, p: &Phrase, keys: Vec<Key>) -> Vec<(Key, Vec<usize>)> {
        let bare = |k: &str| p.sort.as_ref().is_some_and(|(s, _)| s.names().contains(&k));
        let hits = |k: &str| self.map.hits(k).into_iter().filter(|&i| !bare(k) || is_label(&self.map.keys()[i], k)).collect();
        keys.into_iter()
            .map(|k| {
                let at = hits(&k.text);
                (k, at)
            })
            .collect()
    }

    /// 갈래의 꼴이 곁에 있는 곳. 긴 말부터 보고 처음 나온 답을 쓴다.
    fn near(&self, p: &Phrase, keys: &[(Key, Vec<usize>)], sorts: &[Sort]) -> Option<Answer> {
        if sorts.is_empty() {
            return None;
        }
        let answers = keys.iter().map(|(k, at)| {
            let (mut places, mut count, mut empty) = (Vec::new(), 0, false);
            for r in at.iter().map(|&i| self.map.near(i, &k.text, sorts)) {
                match r {
                    Read::Here(place) if k.from > 0 && self.map.one_of_many(&place) => {}
                    Read::Here(place) => places.push(place),
                    Read::Several { count: n, place } => {
                        count += n;
                        places.push(place);
                    }
                    Read::Blank => empty = true,
                    Read::Nothing => {}
                }
            }
            match (places.is_empty(), count) {
                (true, _) if empty => Answer::Blank(p.shown_from(0)),
                (true, _) => Answer::Nothing,
                (_, 0) => self.judge(None, p.shown_from(k.from.max(p.shown)), Some(k), places),
                _ => Answer::Which(p.shown_from(k.from.max(p.shown)), count + places.iter().filter(|q| q.row.is_none()).count(), places),
            }
        });
        let mut empty = None;
        for a in answers {
            match a {
                Answer::Nothing => {}
                Answer::Blank(_) => {
                    empty.get_or_insert(a);
                }
                a => return Some(a),
            }
        }
        empty
    }

    /// `from`번째 어절부터를 이름표로, 그 앞의 말들을 줄(또는 열)로 읽는다.
    fn cross(&self, p: &Phrase, from: usize) -> Option<Answer> {
        let (before, day) = p.lead(from);
        match self.map.cross(&key(&p.words[from..].concat()), (&before, day))? {
            Read::Here(mut place) => {
                // `6월 1일 행사를 6월 8일로`: 행사 칸에는 날짜가 없고 앞말의 칸에 있다.
                let fits = |i: &usize| self.map.has(*i, self.wants);
                if p.sort.is_none() && !place.target.iter().any(fits) && place.label.iter().any(fits) {
                    let (target, mut label): (Vec<_>, Vec<_>) = place.label.iter().copied().partition(fits);
                    label.append(&mut place.target);
                    place = Place { target, label, row: place.row };
                }
                Some(Answer::Got(None, vec![place]))
            }
            Read::Several { count, place } => Some(Answer::Which(p.shown_from(from), count, vec![place])),
            Read::Blank => Some(Answer::Blank(p.shown_from(0))),
            Read::Nothing => None,
        }
    }

    /// 새 값의 갈래를 모를 때: 이름표 칸이면 값이 든 칸, 아니면 그 문단.
    fn settle(&self, p: &Phrase, k: &Key, reads: impl Iterator<Item = (usize, Read)>) -> Answer {
        let (mut places, mut count) = (Vec::new(), 0);
        for (i, r) in reads {
            match r {
                Read::Here(place) if k.from > 0 && self.map.one_of_many(&place) => {}
                Read::Here(place) => places.push(place),
                Read::Several { count: n, place } => {
                    count += n;
                    places.push(place);
                }
                Read::Blank | Read::Nothing => places.push(Place::one(i)),
            }
        }
        let word = p.shown_from(k.from.max(p.shown));
        if count > 0 { Answer::Which(word, count, places) } else { self.judge(None, word, Some(k), places) }
    }

    /// 표의 여러 줄에서 값이 나왔으면 어느 줄인지 모른다. 표가 다르면 값이 서로 같을 때만 함께 고른다. 이름표가 적은 말과 똑같은 것이
    /// 하나면 그것이다(`보호자 성명`과 `성명`).
    fn judge(&self, sort: Option<Sort>, word: String, k: Option<&Key>, mut places: Vec<Place>) -> Answer {
        let split = |places: &[Place]| {
            let mut rows: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
            let mut values: BTreeSet<Vec<&str>> = BTreeSet::new();
            for (p, (table, row)) in places.iter().filter_map(|p| Some((p, p.row?))) {
                rows.entry(table).or_default().insert(row);
                values.insert(p.target.iter().map(|&i| self.map.keys()[i].as_str()).collect());
            }
            rows.values().any(|r| r.len() > 1) || (rows.len() > 1 && values.len() > 1)
        };
        if places.is_empty() {
            return Answer::Nothing;
        }
        if split(&places) && !self.all {
            let same = |p: &Place| p.row.is_none() || k.is_some_and(|k| p.label.iter().any(|&i| self.map.keys()[i] == k.text));
            let exact: Vec<Place> = places.iter().filter(|p| same(p)).cloned().collect();
            if exact.iter().all(|p| p.row.is_none()) || split(&exact) {
                return Answer::Which(word, places.len(), places);
            }
            places = exact;
        }
        Answer::Got(sort, places)
    }

    /// 따옴표로 적은 말: 그 글자 그대로만 찾는다. 이름표를 바꾸라는 말일 수도 있어 이름표 칸도 고칠 곳에 넣는다.
    fn quoted(&self, p: &Phrase) -> Answer {
        let found = self.found(p, p.keys());
        match self.near(p, &found, self.wants) {
            None | Some(Answer::Blank(_)) => {}
            Some(a) => return a,
        }
        let Some((k, at)) = found.first().filter(|(_, at)| !at.is_empty()) else { return Answer::Nothing };
        let place = |i: usize| match self.map.read(i, &k.text, &[]) {
            Read::Here(p) => Place { target: [p.label, p.target].concat(), ..Place::one(i) },
            _ => Place::one(i),
        };
        Answer::Got(None, at.iter().map(|&i| place(i)).collect())
    }

    /// 잠긴 곳을 빼고 양을 본다.
    fn finish(self, word: Option<String>, locked: &mut dyn FnMut(usize) -> bool) -> Result<Found, Miss> {
        let count = self.got.iter().flat_map(|p| &p.target).collect::<BTreeSet<_>>().len();
        let (mut target, mut label, mut shut) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for p in &self.got {
            let (open, gone): (Vec<usize>, Vec<usize>) = p.target.iter().partition(|&i| target.contains(i) || !locked(*i));
            shut.extend(gone);
            if open.is_empty() {
                continue;
            }
            target.extend(open);
            label.extend(&p.label);
            if target.len() > MOST_PARAS {
                return Err(Miss::TooMany { count });
            }
        }
        if target.is_empty() {
            return Err(Miss::Locked { word });
        }
        let label: Vec<usize> = label.difference(&target).copied().collect();
        let target: Vec<usize> = target.into_iter().collect();
        let paras = target.len() + label.len();
        let chars = self.chars(target.iter().chain(&label));
        if paras > MOST_PARAS || chars > MOST_CHARS {
            return Err(Miss::TooMany { count: paras });
        }
        Ok(Found { confirm: self.kind == Kind::Whole || paras > FEW_PARAS || chars > FEW_CHARS, kind: self.kind, target, label, locked: shut.len() })
    }
}
