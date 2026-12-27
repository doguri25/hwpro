//! 추리기: 고르지 않고 적은 요청("제출 기한을 12월 23일로 바꿔 줘")이 가리키는 문단을 문서에서 찾는다. 통신도 문서 고치기도 없는 순수
//! 함수다. 여기서 나온 문단만 밖으로 나갈 수 있고, 나가기 전에 화면에 보인다(기술문서 "AI 계층").
//!
//! 차례로 보고 처음 맞는 것을 쓴다.
//! 0. "이 문단", "여기": 커서가 있는 문단. "위 문단"처럼 커서가 아닌 자리는 모른다고 한다.
//! 1. 따옴표 안의 말. 그 말이 없으면 없다고 하고 다른 말로 넘어가지 않는다.
//! 2. "문서 전체", "모든 문단": 글이 있는 문단 전부. 갈래 낱말이 함께 있으면 갈래로 간다(필요한 것만 보낸다).
//! 3. 을·를의 앞말([`ask`]), 없으면 은·는, 이·가, 의, 에의 앞말, 조사 없이 적은 말. 긴 말부터 찾는다. 갈래 낱말(날짜, 전화번호, 금액,
//!    시간)이면 이름표를 먼저 보고 그 꼴이 든 문단을 찾는다. 모두라고 했으면 이름표를 보지 않는다.
//! 4. 가리키는 말이 없으면("더 공손하게 고쳐 줘") 커서가 있는 문단.
//!
//! 새 값이 날짜 같은 갈래면 그 꼴이 곁에 있는 곳만 쓴다: 같은 문단 → 표의 오른쪽 칸과 아래 칸(둘 다면 둘 다) → 바로 다음 문단. 표 칸이
//! 고칠 곳이면 이름표 칸을 함께 보낸다(`label`). 앞뒤 문단은 딸려 보내지 않는다.
//!
//! 양이 많으면 자르지 않는다: 한 낱말이 [`FEW_PARAS`]곳을 넘으면 묻고([`Miss::Many`]), 모두라고 했으면 [`MOST_PARAS`]문단까지 받되
//! 늘 보이고 보내게 한다(`confirm`). 그보다 많으면 보내지 않는다([`Miss::TooMany`]).

mod ask;
mod sort;
#[cfg(test)]
mod tests;

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};

use ask::{Ask, Link, Phrase};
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
}

/// 추리지 못했다. 모두 보내지 않는다.
#[derive(Clone, PartialEq, Eq)]
pub enum Miss {
    /// 문서에 없는 말. `tried`: 그 말을 다 담은 찾아본 말들(머리말이나 각주에라도 있는지 묻는 데 쓴다).
    None { word: String, tried: Vec<String> },
    /// 여러 곳에 있다.
    Many { word: String, count: usize },
    /// 한 번에 보낼 수 있는 양을 넘는다.
    TooMany { count: usize },
    NoTarget,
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
            Miss::NoTarget => f.write_str("NoTarget"),
            Miss::Locked { word } => write!(f, "Locked({:?})", word.as_deref().map(chars)),
        }
    }
}

/// 추린다. `caret`은 커서가 있는 문단, `locked`는 그 문단이 잠겼는지(고칠 곳으로 고른 것만 묻는다).
pub fn pick(request: &str, spots: &[Spot], caret: Option<usize>, locked: &mut dyn FnMut(usize) -> bool) -> Result<Found, Miss> {
    let ask = Ask::read(request);
    let mut p = Picker { map: Map::new(spots), all: ask.all || ask.whole, wants: &ask.wants, got: Vec::new(), kind: Kind::Word };
    let word = match p.places(&ask) {
        Ok(word) => word,
        Err(Stop::Miss(m)) => return Err(m),
        Err(Stop::Caret) => {
            let at = caret.filter(|&i| spots.get(i).is_some_and(|s| !blank(s.text))).ok_or(Miss::NoTarget)?;
            p.kind = Kind::Caret;
            p.got = vec![Place::one(at)];
            None
        }
    };
    p.finish(word, locked)
}

fn blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

/// 견줄 글: 빈칸을 빼고 소문자로.
fn key(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\u{200b}' | '\u{2060}' | '\u{feff}')).flat_map(char::to_lowercase).collect()
}

/// `text`(견줄 글)가 `word`의 이름표인가: 그 말뿐이거나(`3. 날짜`), 그 말 뒤에 쌍점이 온다(`날짜: …`).
fn is_label(text: &str, word: &str) -> bool {
    let body = text.trim_start_matches(|c: char| !c.is_alphanumeric());
    let numbered = body.find(['.', ')']).filter(|&i| body[..i].chars().count() <= 2).map_or("", |i| &body[i + 1..]);
    [body, numbered].iter().any(|b| {
        let b = b.trim_start_matches(|c: char| !c.is_alphanumeric());
        b.strip_prefix(word).is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '：']))
    })
}

/// 찾은 곳 하나: 고칠 문단들과 이름표 문단.
#[derive(Clone)]
struct Place {
    target: Vec<usize>,
    label: Option<usize>,
}

impl Place {
    fn one(i: usize) -> Place {
        Place { target: vec![i], label: None }
    }
}

enum Stop {
    /// 가리키는 말이 없다: 커서가 있는 문단.
    Caret,
    Miss(Miss),
}

/// 문서의 글과 표.
struct Map<'a> {
    spots: &'a [Spot<'a>],
    keys: OnceCell<Vec<String>>,
    tables: OnceCell<HashMap<u32, Vec<usize>>>,
}

impl<'a> Map<'a> {
    fn new(spots: &'a [Spot<'a>]) -> Self {
        Map { spots, keys: OnceCell::new(), tables: OnceCell::new() }
    }

    fn keys(&self) -> &[String] {
        self.keys.get_or_init(|| self.spots.iter().map(|s| key(s.text)).collect())
    }

    /// `word`가 든 문단. 한 글자는 다른 낱말에 섞여 있기 쉬워 이름표일 때만.
    fn hits(&self, word: &str) -> Vec<usize> {
        let short = word.chars().count() < 2;
        let ok = |k: &String| if short { is_label(k, word) } else { k.contains(word) };
        self.keys().iter().enumerate().filter(|(_, k)| !word.is_empty() && ok(k)).map(|(i, _)| i).collect()
    }

    fn has(&self, i: usize, sorts: &[Sort]) -> bool {
        sorts.iter().any(|s| s.has(self.spots[i].text))
    }

    /// 칸의 문단들 가운데 `at`에 맞는 칸의 것.
    fn cells(&self, table: u32, at: impl Fn(&CellAt) -> bool) -> Vec<usize> {
        let tables = self.tables.get_or_init(|| {
            let mut m: HashMap<u32, Vec<usize>> = HashMap::new();
            for (i, s) in self.spots.iter().enumerate() {
                if let Some(c) = s.cell {
                    m.entry(c.table).or_default().push(i);
                }
            }
            m
        });
        let all = tables.get(&table).map_or(&[][..], Vec::as_slice);
        all.iter().copied().filter(|&i| self.spots[i].cell.is_some_and(|c| at(&c))).collect()
    }

    /// 바로 오른쪽 칸들의 문단.
    fn right(&self, c: &CellAt) -> Vec<usize> {
        self.cells(c.table, |o| o.col == c.col + c.cols && o.row < c.row + c.rows && c.row < o.row + o.rows)
    }

    /// 바로 아래 칸들의 문단.
    fn below(&self, c: &CellAt) -> Vec<usize> {
        self.cells(c.table, |o| o.row == c.row + c.rows && o.col < c.col + c.cols && c.col < o.col + o.cols)
    }

    /// `i`가 이름표 칸이면 그 칸.
    fn label_cell(&self, i: usize, word: &str) -> Option<&CellAt> {
        let short = self.keys()[i].chars().count() <= word.chars().count() + LABEL_EXTRA;
        self.spots[i].cell.as_ref().filter(|_| short)
    }

    /// `i` 곁에서 갈래의 꼴이 든 곳.
    fn near(&self, i: usize, word: &str, sorts: &[Sort]) -> Option<Place> {
        if self.has(i, sorts) {
            return Some(Place::one(i));
        }
        if let Some(c) = self.label_cell(i, word) {
            let mut target = self.right(c);
            target.extend(self.below(c));
            target.retain(|&k| self.has(k, sorts));
            if !target.is_empty() {
                return Some(Place { target, label: Some(i) });
            }
        }
        // 제목 줄 바로 다음 문단. 그 문단에도 같은 말이 있으면 그것은 제 몫으로 찾는다.
        let short = self.keys()[i].chars().count() <= word.chars().count() + LABEL_EXTRA;
        let next = (i + 1..self.spots.len()).find(|&k| self.spots[k].list == self.spots[i].list).filter(|_| short)?;
        (self.has(next, sorts) && !self.keys()[next].contains(word)).then(|| Place { target: vec![i, next], label: None })
    }

    /// 새 값의 갈래를 모를 때: 이름표 칸이면 값이 든 칸, 아니면 그 문단.
    fn value(&self, i: usize, word: &str) -> Place {
        let Some(c) = self.label_cell(i, word) else { return Place::one(i) };
        let (right, below) = (self.right(c), self.below(c));
        let full = |v: &[usize]| v.iter().copied().filter(|&k| !blank(self.spots[k].text)).collect::<Vec<_>>();
        // 이름표와 바탕색이 같으면 그것도 이름표다.
        let same = |v: &[usize]| c.shade != 0 && v.iter().any(|&k| self.spots[k].cell.is_some_and(|o| o.shade == c.shade));
        let (r, b) = (full(&right), full(&below));
        let target = if r.is_empty() {
            // 옆 칸이 비었으면 아래 칸은 다음 이름표다.
            if right.is_empty() && !same(&below) { b } else { Vec::new() }
        } else if b.is_empty() || (same(&below) && !same(&right)) {
            r
        } else if same(&right) && !same(&below) {
            b
        } else if c.row == 0 {
            // 첫 줄의 이름표는 옆이 값인지 아래가 값인지 알 수 없다.
            [r, b].concat()
        } else {
            r
        };
        if target.is_empty() {
            return Place::one(i);
        }
        Place { target, label: Some(i) }
    }
}

struct Picker<'a> {
    map: Map<'a>,
    all: bool,
    wants: &'a [Sort],
    got: Vec<Place>,
    kind: Kind,
}

impl Picker<'_> {
    /// 요청이 가리키는 곳을 `got`에 모은다. 돌려주는 것은 사람에게 말할 때 쓸 말.
    fn places(&mut self, ask: &Ask) -> Result<Option<String>, Stop> {
        if ask.here {
            return Err(Stop::Caret);
        }
        if ask.elsewhere {
            return Err(Stop::Miss(Miss::NoTarget));
        }
        if !ask.quoted.is_empty() {
            return self.named(&ask.quoted, true);
        }
        let sorted = |p: &Phrase| p.sort.is_some();
        if ask.whole && !ask.objects.iter().chain(&ask.topics).any(sorted) {
            self.kind = Kind::Whole;
            self.got = (0..self.map.spots.len()).filter(|&i| !blank(self.map.spots[i].text)).map(Place::one).collect();
            return if self.got.is_empty() { Err(Stop::Miss(Miss::NoTarget)) } else { Ok(None) };
        }
        if ask.adds && self.try_named(&ask.places)?.is_some() {
            return Ok(ask.places.first().map(Phrase::name));
        }
        if !ask.objects.is_empty() {
            return self.named(&ask.objects, true);
        }
        if !ask.topics.is_empty() {
            match self.named(&ask.topics, !ask.wants.is_empty()) {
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
                if let Some(word) = self.try_named(list)? {
                    return Ok(Some(word));
                }
            }
        }
        if let Some(p) = ask.bare.as_ref().filter(|_| ask.complete) {
            match self.named(std::slice::from_ref(p), !ask.wants.is_empty()) {
                Err(Stop::Caret) => {}
                done => return done,
            }
        }
        Err(if ask.complete { Stop::Caret } else { Stop::Miss(Miss::NoTarget) })
    }

    /// 말들이 가리키는 곳을 모은다. 하나도 없으면 `must`일 때 없는 말이라고 하고, 아니면 커서 문단으로 돌린다.
    fn named(&mut self, list: &[Phrase], must: bool) -> Result<Option<String>, Stop> {
        if let Some(word) = self.try_named(list)? {
            return Ok(Some(word));
        }
        let owners: Vec<Phrase> = list.iter().filter_map(|p| p.owner_phrase()).collect();
        if let Some(word) = self.try_named(&owners)? {
            return Ok(Some(word));
        }
        match list.iter().find(|p| p.link == Link::Main) {
            Some(p) if must && !p.vague => {
                Err(Stop::Miss(Miss::None { word: p.name(), tried: p.keys().into_iter().take(p.shown + 1).map(|(_, k)| k).collect() }))
            }
            _ => Err(Stop::Caret),
        }
    }

    /// 말들이 가리키는 곳을 모은다. 찾은 첫 말을 돌려준다.
    fn try_named(&mut self, list: &[Phrase]) -> Result<Option<String>, Stop> {
        let mut first = None;
        let mut sorts = Vec::new();
        for p in list {
            let (sort, places) = self.phrase(p);
            if places.is_empty() {
                continue;
            }
            if places.len() > FEW_PARAS && !self.all {
                if p.link == Link::Maybe {
                    continue;
                }
                return Err(Stop::Miss(Miss::Many { word: p.name(), count: places.len() }));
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
        Ok(first)
    }

    /// 말 하나가 가리키는 곳. 갈래로 찾았으면 그 갈래도.
    fn phrase(&self, p: &Phrase) -> (Option<Sort>, Vec<Place>) {
        let keys = p.keys();
        let Some((sort, head)) = &p.sort else {
            return (None, self.word(&keys, self.wants));
        };
        let wants = [*sort];
        // 갈래 낱말만 적었으면 이름표인 것만 본다: 날짜라는 말이 든 줄글은 날짜가 있는 곳이 아니다.
        if !(self.all && head.is_empty()) {
            let near = |(words, k): &(usize, String)| {
                let hits = self.map.hits(k);
                let bare = *words == 1 && sort.names().contains(&k.as_str());
                let hits = hits.into_iter().filter(|&i| !bare || is_label(&self.map.keys()[i], k));
                hits.filter_map(|i| self.map.near(i, k, &wants)).collect::<Vec<_>>()
            };
            let heads = Phrase::suffixes(head);
            if let Some(found) = keys.iter().chain(&heads).map(near).find(|v| !v.is_empty()) {
                return (None, found);
            }
            // `회의 날짜는 추후 알림`: 날짜는 아직 없지만 그 말이 있는 곳.
            let named = keys.iter().filter(|(words, k)| *words > 1 || !sort.names().contains(&k.as_str()));
            if let Some(hits) = named.map(|(_, k)| self.map.hits(k)).find(|h| !h.is_empty()) {
                return (None, hits.into_iter().map(Place::one).collect());
            }
        }
        let every = (0..self.map.spots.len()).filter(|&i| self.map.has(i, &wants));
        (Some(*sort), every.map(Place::one).collect())
    }

    /// 긴 말부터: 갈래의 꼴이 곁에 있는 곳이 있으면 그곳만, 없으면 그 말이 있는 곳.
    fn word(&self, keys: &[(usize, String)], wants: &[Sort]) -> Vec<Place> {
        let hits: Vec<Vec<usize>> = keys.iter().map(|(_, k)| self.map.hits(k)).collect();
        if !wants.is_empty() {
            let near = |(h, (_, k)): (&Vec<usize>, &(usize, String))| h.iter().filter_map(|&i| self.map.near(i, k, wants)).collect::<Vec<_>>();
            if let Some(found) = hits.iter().zip(keys).map(near).find(|v| !v.is_empty()) {
                return found;
            }
        }
        let Some((h, (_, k))) = hits.iter().zip(keys).find(|(h, _)| !h.is_empty()) else { return Vec::new() };
        h.iter().map(|&i| self.map.value(i, k)).collect()
    }

    /// 잠긴 곳을 빼고 양을 본다.
    fn finish(self, word: Option<String>, locked: &mut dyn FnMut(usize) -> bool) -> Result<Found, Miss> {
        let count = self.got.iter().flat_map(|p| &p.target).collect::<BTreeSet<_>>().len();
        let (mut target, mut label) = (BTreeSet::new(), BTreeSet::new());
        for p in &self.got {
            let open: Vec<usize> = p.target.iter().copied().filter(|&i| target.contains(&i) || !locked(i)).collect();
            if open.is_empty() {
                continue;
            }
            target.extend(open);
            label.extend(p.label);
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
        let chars: usize = target.iter().chain(&label).map(|&i| self.map.spots[i].text.chars().count()).sum();
        if paras > MOST_PARAS || chars > MOST_CHARS {
            return Err(Miss::TooMany { count: paras });
        }
        Ok(Found { kind: self.kind, target, label, confirm: paras > FEW_PARAS || chars > FEW_CHARS })
    }
}

impl Phrase {
    /// 찾을 말들(어절 수, 견줄 글). 긴 것부터.
    fn keys(&self) -> Vec<(usize, String)> {
        Phrase::suffixes(&self.words)
    }

    /// 앞 어절부터 빼 가며. 숫자가 든 어절을 떼면 다른 것이 되므로(`12월 20일` → `20일`) 거기서 멈춘다.
    fn suffixes(words: &[String]) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        for i in 0..words.len() {
            out.push((words.len() - i, key(&words[i..].concat())));
            if words[i].chars().any(|c| c.is_ascii_digit()) {
                break;
            }
        }
        out
    }
}
