//! ODT의 목록 읽기. 본문 바로 아래의 `text:list`를 항목의 문단마다 조각 하나로 푼다. 목록과 항목의 태그는 조각 사이의 빈틈에 남고, 어느 태그가
//! 어느 문단을 감싸는지는 `Wrap`과 `ListAt::path`가 적는다. 저장할 때 그 태그들을 다시 엮는 일은 `weave.rs`가 한다.
//!
//! 풀 수 있는 목록(`simple`)만 푼다: 항목 안에 문단과 안쪽 목록만 있고, 깊이마다의 스타일을 알며, 안쪽 목록이 다른 목록을 이어 세지 않는다. 그
//! 밖의 목록(제목이나 그림이 든 것 따위)은 지금까지처럼 잠긴 조각 하나로 보인다.
//!
//! 번호는 LibreOffice처럼 센다: 맨 위 목록마다 새로 세고, `text:continue-list`나 `text:continue-numbering`이 있으면 앞 목록을 잇는다(`Idents`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use super::look::{length, Attrs};
use super::scan::{Ev, EvKind};
use crate::engine::lists::{Counts, LevelLook, ListSpot};

/// 이보다 깊은 목록은 풀지 않는다(0부터).
const MAX_DEPTH: usize = crate::engine::build::MAX_LIST_DEPTH as usize;

/// 목록 스타일의 수준 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Level {
    pub look: LevelLook,
    /// 기호가 놓일 자리와 글의 자리(HU).
    pub head: i32,
    pub text: i32,
    /// 자리를 새 방식(`label-alignment`)으로 적었는가.
    pub aligned: bool,
    /// 번호와 함께 보일 바깥 깊이들.
    pub outer: Vec<usize>,
}

/// 목록 스타일 하나: 수준(0부터)마다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ListStyle {
    pub levels: Vec<Option<Level>>,
    /// 번호 수준마다의 꼴.
    parts: Vec<Option<Parts>>,
}

/// 번호 수준의 꼴을 이루는 것.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Parts {
    before: String,
    /// 숫자가 있는가.
    own: bool,
    after: String,
    /// 함께 보일 수준 수(저까지).
    shown: usize,
    /// LibreOffice가 적은 꼴(`%1%.%2%.`). 있으면 앞의 것들보다 먼저다.
    full: Option<String>,
}

fn get<'a>(attrs: &'a Attrs, name: &str) -> Option<&'a str> {
    attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
}

/// 숫자 꼴 → rhwp의 번호 모양. 안쪽 `None`은 숫자가 없는 것, 바깥 `None`은 모르는 것이다.
fn digits(v: &str) -> Option<Option<u8>> {
    Some(Some(match v {
        "" => return Some(None),
        "1" => 0,
        "I" => 2,
        "i" => 3,
        "A" => 4,
        "a" => 5,
        _ => match v.chars().next()? {
            '①' => 1,
            '가' => 8,
            '㉮' => 9,
            'ㄱ' => 10,
            '㉠' => 11,
            '일' => 12,
            '一' => 13,
            '甲' => 16,
            _ => return None,
        },
    }))
}

/// 기호 글꼴의 자리로 적힌 글머리표를 보통 글자로.
fn bullet(v: &str) -> Option<char> {
    let c = v.chars().next()?;
    Some(match c as u32 {
        0xF0A7 | 0xF06E => '▪',
        0xF0A8 | 0xF071 => '□',
        0xF0D8 => '➢',
        0xF0E0 | 0xF0E8 => '→',
        0xF0FC => '✓',
        0xF076 => '❖',
        0xE000..=0xF8FF => '•',
        0..=0x1F | 0xFFFE.. => return None,
        // 제어 문자는 그릴 수 없다.
        0x7F..=0x9F => return None,
        _ => c,
    })
}

#[derive(PartialEq, Eq)]
enum Show {
    Number,
    /// 글머리표인 수준의 자리는 비어 있다.
    Nothing,
    /// 번호 스타일이면서 숫자가 없는 수준.
    Skip,
}

impl ListStyle {
    fn slot(attrs: &Attrs) -> Option<usize> {
        get(attrs, "text:level")?.trim().parse::<usize>().ok()?.checked_sub(1).filter(|d| *d <= MAX_DEPTH)
    }

    /// 수준 하나의 여는 태그. 고칠 수준을 준다. 모르는 수준이면 `None`이다.
    pub fn open(&mut self, name: &str, attrs: &Attrs) -> Option<usize> {
        let d = ListStyle::slot(attrs)?;
        if self.levels.len() <= d {
            self.levels.resize(d + 1, None);
            self.parts.resize(d + 1, None);
        }
        let clean = |v: Option<&str>| v.unwrap_or_default().chars().filter(|c| !c.is_control()).collect::<String>();
        let look = match name {
            "text:list-level-style-bullet" => {
                self.parts[d] = None;
                LevelLook { bullet: Some(bullet(get(attrs, "text:bullet-char")?)?), format: String::new(), digits: 0, first: 1 }
            }
            "text:list-level-style-number" => {
                let kind = digits(get(attrs, "style:num-format").unwrap_or_default())?;
                let first = get(attrs, "text:start-value").map_or(Some(1), |v| v.trim().parse().ok()).filter(|n| (1..=60_000).contains(n))?;
                let shown = get(attrs, "text:display-levels").and_then(|v| v.trim().parse().ok()).unwrap_or(1);
                self.parts[d] = Some(Parts {
                    before: clean(get(attrs, "style:num-prefix")),
                    own: kind.is_some(),
                    after: clean(get(attrs, "style:num-suffix")),
                    shown,
                    full: get(attrs, "loext:num-list-format").map(|v| clean(Some(v))),
                });
                LevelLook { bullet: None, format: String::new(), digits: kind.unwrap_or(0), first }
            }
            _ => return None,
        };
        self.levels[d] = Some(Level { look, head: 0, text: 0, aligned: false, outer: Vec::new() });
        Some(d)
    }

    /// 수준의 자리: `style:list-level-properties`나 그 안의 `style:list-level-label-alignment`.
    pub fn place(&mut self, d: usize, name: &str, attrs: &Attrs) {
        let Some(l) = self.levels.get_mut(d).and_then(Option::as_mut) else { return };
        let hu = |n: &str| get(attrs, n).and_then(length).unwrap_or(0);
        if name == "style:list-level-label-alignment" {
            l.text = hu("fo:margin-left");
            l.head = l.text + hu("fo:text-indent");
            l.aligned = true;
        } else {
            l.head = hu("text:space-before");
            l.text = l.head + hu("text:min-label-width");
        }
    }

    /// 번호의 꼴을 LibreOffice가 보이는 대로 정한다. 다 읽은 뒤 한 번 부른다. 꼴을 알 수 없는 수준은 모르는 수준이 된다.
    pub fn settle(&mut self) {
        for d in 0..self.levels.len() {
            let Some(p) = self.parts[d].clone() else { continue };
            let full = p.full.unwrap_or_else(|| {
                // 숫자가 없는 수준은 바깥 번호도 보이지 않는다.
                let from = if p.own { (d + 1).saturating_sub(p.shown.max(1)) } else { d + 1 };
                let shown: Vec<String> = (from..=d).filter(|i| self.show(*i) != Show::Skip).map(|i| format!("%{}%", i + 1)).collect();
                format!("{}{}{}", p.before, shown.join("."), p.after)
            });
            let made = self.format(&full, d);
            let level = &mut self.levels[d];
            match (made, level.as_mut()) {
                (Some((format, outer)), Some(l)) => (l.look.format, l.outer) = (format, outer),
                _ => *level = None,
            }
        }
    }

    /// 번호의 꼴 안에서 그 수준의 자리에 보일 것.
    fn show(&self, depth: usize) -> Show {
        match (&self.parts[depth], &self.levels[depth]) {
            (Some(p), _) if p.own => Show::Number,
            (Some(_), _) => Show::Skip,
            (None, Some(_)) => Show::Nothing,
            (None, None) => Show::Number,
        }
    }

    /// `%1%.%2%.`을 rhwp의 꼴로. 숫자를 보일 바깥 깊이들도 준다. `depth`보다 깊은 수준이 나오면 `None`이다.
    fn format(&self, full: &str, depth: usize) -> Option<(String, Vec<usize>)> {
        // `^`는 rhwp의 꼴에서 숫자의 자리다.
        if full.contains('^') {
            return None;
        }
        let (before, mut rest) = full.split_once('%').map_or((full, None), |(b, r)| (b, Some(r)));
        let (mut out, mut outer) = (before.to_owned(), Vec::new());
        while let Some(r) = rest {
            let (n, r) = r.split_once('%')?;
            let k = n.parse::<usize>().ok()?.checked_sub(1).filter(|k| *k <= depth)?;
            let (text, next) = r.split_once('%').map_or((r, None), |(t, r)| (t, Some(r)));
            match self.show(k) {
                Show::Number => out.push_str(&format!("^{}", k + 1)),
                // 숫자가 없는 수준은 다음 수준까지의 글도 보이지 않는다.
                Show::Skip if next.is_some() => {
                    rest = next;
                    continue;
                }
                Show::Skip | Show::Nothing => {}
            }
            if k < depth && self.show(k) == Show::Number {
                outer.push(k);
            }
            out.push_str(text);
            rest = next;
        }
        Some((out, outer))
    }

    /// 앱이 만드는 목록의 스타일: 새 목록은 겹치지 않는다.
    pub fn fresh() -> ListStyle {
        let look = LevelLook { bullet: None, format: "^1.".to_owned(), digits: 0, first: 1 };
        ListStyle { levels: vec![Some(Level { look, head: 0, text: 0, aligned: false, outer: Vec::new() })], parts: Vec::new() }
    }

    /// 깊이의 첫 번호.
    pub fn first(&self, depth: usize) -> u32 {
        self.level(depth).map_or(1, |l| l.look.first)
    }

    pub fn level(&self, depth: usize) -> Option<&Level> {
        self.levels.get(depth)?.as_ref()
    }
}

/// 목록이나 항목의 태그 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wrap {
    pub open: Range<usize>,
    pub close: Range<usize>,
    pub kind: WrapKind,
    pub qname: String,
    /// 이것까지 겹친 목록의 깊이(0부터).
    pub depth: usize,
    /// 목록이면 그 스타일(적히지 않은 안쪽 목록은 바깥 것)과, 그것이 태그에 적혔는가.
    pub style: String,
    pub named: bool,
    /// 이어 세는 목록들의 번호(`ListSpot::list`).
    pub list: u32,
    /// 기호나 번호가 붙는 문단이 있는가(항목의 맨 앞 문단).
    pub headed: bool,
    pub link: Link,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WrapKind {
    List,
    Item,
    /// `text:list-header`: 번호가 없는 항목. 그 문단은 모두 이어지는 문단으로 본다.
    Header,
}

/// 맨 위 목록이 앞 목록을 잇는 방법.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Link {
    pub id: Option<String>,
    pub onward: bool,
    pub after: Option<String>,
}

impl Link {
    fn read(attrs: &Attrs) -> Link {
        Link {
            id: get(attrs, "xml:id").or_else(|| get(attrs, "text:id")).map(str::to_owned),
            onward: get(attrs, "text:continue-numbering") == Some("true"),
            after: get(attrs, "text:continue-list").map(str::to_owned),
        }
    }
}

/// 목록 안의 문단 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAt {
    pub spot: ListSpot,
    /// 감싼 태그들(바깥부터 목록, 항목, 목록, 항목 …). `OdtMap::wraps` 안의 자리다.
    pub(super) path: Vec<usize>,
    /// 항목의 번호. 글머리표와 이어지는 문단은 `None`이다.
    pub number: Option<u32>,
    /// 목록 스타일의 이름(`spot.style`의 것).
    pub(super) style: String,
}

/// 저장본의 항목 세기.
#[derive(Debug, Default)]
pub(super) struct Tally {
    counts: Counts,
    /// 목록마다 깊이마다 지금 항목의 스타일. 건너뛴 깊이는 `None`이다.
    now: HashMap<u32, Vec<Option<String>>>,
    /// 목록마다 그것을 연 스타일의 깊이마다의 첫 번호. 건너뛴 깊이는 여기서 센다.
    roots: HashMap<u32, Vec<u32>>,
}

/// 화면(rhwp)과 LibreOffice가 같은 글자로 보이는 마지막 번호. 그 뒤로는 서로 다르게 돈다(`Z` 다음이 `A`와 `AA`, `하` 다음이 `거`와 `가`).
fn last_alike(digits: u8) -> u32 {
    match digits {
        1 => 20,
        2 | 3 => 3999,
        4 | 5 => 26,
        8 => 14,
        13 => 99,
        16 => 10,
        _ => 9999,
    }
}

impl Tally {
    /// 맨 위 목록 하나를 연다. 앞의 것을 이으면 그대로다.
    pub fn open(&mut self, list: u32, style: Option<&ListStyle>) {
        self.roots.entry(list).or_insert_with(|| style.map_or_else(Vec::new, |s| (0..s.levels.len()).map(|d| s.first(d)).collect()));
    }

    /// 목록 `list`의 깊이 `depth`에 스타일 `name`의 항목 하나를 센다. 그 번호를 준다. 화면이 LibreOffice와 같은 번호를 보일 수 없으면 `None`이다: 함께
    /// 보일 바깥은 같은 스타일의 번호가 있는 항목이어야 하고(화면은 번호 정의마다 센다), 번호는 두 쪽이 같은 글자로 적는 데까지다.
    pub fn item(&mut self, list: u32, depth: u8, start: Option<u32>, name: &str, style: &ListStyle) -> Option<u32> {
        let d = usize::from(depth);
        let now = self.now.entry(list).or_default();
        now.truncate(d);
        now.resize(d, None);
        let known = style.level(d)?.outer.iter().all(|o| now[*o].as_deref() == Some(name));
        now.push(Some(name.to_owned()));
        let root = self.roots.get(&list);
        let n = self.counts.item(list, depth, start, style.first(d), |k| root.and_then(|r| r.get(k)).copied().unwrap_or(1));
        (known && n <= last_alike(style.level(d)?.look.digits)).then_some(n)
    }

    /// 이어지는 문단 하나.
    pub fn follow(&mut self, list: u32, depth: u8) {
        self.counts.follow(list, depth);
    }

    /// 목록 `list`의 깊이 `depth`에 있는 문단부터 새로 센다.
    pub fn restart(&mut self, list: u32, depth: u8) {
        self.counts.cut(list, depth);
    }
}

/// 맨 위 목록들을 차례로 보며 어느 목록을 잇는지 정한다.
#[derive(Debug, Default)]
pub(super) struct Idents {
    last: Option<(String, u32)>,
    by_id: HashMap<String, u32>,
    next: u32,
}

impl Idents {
    pub fn open(&mut self, style: &str, link: &Link) -> u32 {
        let known = link.after.as_ref().and_then(|a| self.by_id.get(a)).copied();
        let last = self.last.as_ref().filter(|(s, _)| link.onward && s == style).map(|l| l.1);
        let list = known.or(last).unwrap_or_else(|| {
            self.next += 1;
            self.next - 1
        });
        if let Some(id) = &link.id {
            self.by_id.insert(id.clone(), list);
        }
        self.last = Some((style.to_owned(), list));
        list
    }

    /// 바로 앞 목록이 `style`의 `list`인가. 그러면 이름 없이도 이어 셀 수 있다.
    pub fn follows(&self, style: &str, list: u32) -> bool {
        self.last.as_ref().is_some_and(|(s, l)| s == style && *l == list)
    }

    pub fn knows(&self, id: &str, list: u32) -> bool {
        self.by_id.get(id) == Some(&list)
    }
}

/// 본문을 읽으며 푼 목록들.
#[derive(Debug, Default)]
pub(super) struct Lists {
    pub wraps: Vec<Wrap>,
    /// 푼 맨 위 목록들의 범위(문서 차례).
    pub tops: Vec<Range<usize>>,
    /// 풀지 않은 목록들(여는 태그의 자리 → 스타일과 잇는 방법, 목록의 번호). 뒤의 목록이 이것을 이을 수 있다.
    pub shut: BTreeMap<usize, (String, Link, u32)>,
    idents: Idents,
    /// 풀지 않은 목록의 번호들. 몇까지 셌는지 모르므로 그것을 잇는 목록도 풀지 않는다.
    blind: BTreeSet<u32>,
    tally: Tally,
    /// 화면이 세는 번호. 화면은 한 항목 안의 둘째 안쪽 목록이 새로 세는 것을 모르므로 번호가 달라지면 풀지 않는다.
    shown: Counts,
}

/// 푼 목록의 문단 하나: 낱말들 안의 범위와 자리.
pub(super) struct Item {
    pub evs: Range<usize>,
    pub at: ListAt,
    /// 한 항목 안의 둘째 안쪽 목록의 첫 문단이라 새로 세는가(LibreOffice가 그렇게 센다).
    restart: bool,
}

/// 여는 태그의 목록 깊이와 항목인지를 따라가며 읽는 것.
struct Open {
    wrap: usize,
    /// 문단이나 안쪽 목록, 목록이면 항목이 있었는가.
    filled: bool,
    /// 항목이면 안쪽 목록이 있었는가.
    nested: bool,
    /// 항목이 정한 번호.
    start: Option<u32>,
}

impl Lists {
    /// 목록 하나의 낱말들(여는 태그부터 닫는 태그까지)을 문단들로 푼다. 풀 수 없거나 `shut`(풀지 말라는 것)이면 `None`이다.
    pub fn explode(&mut self, styles: &BTreeMap<String, ListStyle>, xml: &str, evs: &[Ev], shut: bool) -> Option<Vec<Item>> {
        let top = evs.first()?;
        let EvKind::Open { attrs, .. } = &top.kind else { return None };
        let (style, link) = (get(attrs, "text:style-name").unwrap_or_default().to_owned(), Link::read(attrs));
        let list = self.idents.open(&style, &link);
        self.tally.open(list, styles.get(&style));
        let read = self.read(styles, xml, evs).filter(|_| !shut && !self.blind.contains(&list)).and_then(|(wraps, mut out)| {
            for item in &mut out {
                let at = &mut item.at;
                at.spot.list = list;
                at.spot.style = styles.keys().position(|n| *n == at.style).and_then(|i| u16::try_from(i).ok())?;
                if item.restart {
                    self.tally.restart(list, at.spot.depth);
                }
                if at.spot.follow {
                    self.tally.follow(list, at.spot.depth);
                    self.shown.follow(list, at.spot.depth);
                } else {
                    let style = styles.get(&at.style)?;
                    let n = self.tally.item(list, at.spot.depth, at.spot.start, &at.style, style)?;
                    let shown = self.shown.item(list, at.spot.depth, at.spot.start, style.first(at.spot.depth.into()), |k| style.first(k));
                    at.number = at.spot.ordered.then_some(n);
                    if at.spot.ordered && n != shown {
                        return None;
                    }
                }
            }
            Some((wraps, out))
        });
        let Some((mut wraps, out)) = read else {
            self.blind.insert(list);
            self.shut.insert(top.range.start, (style, link, list));
            return None;
        };
        self.tops.push(top.range.start..evs.last()?.range.end);
        wraps.iter_mut().for_each(|w| w.list = list);
        self.wraps.extend(wraps);
        Some(out)
    }

    /// 태그들과 문단들. 목록과 항목의 번호는 아직 정하지 않았다.
    fn read(&self, styles: &BTreeMap<String, ListStyle>, xml: &str, evs: &[Ev]) -> Option<(Vec<Wrap>, Vec<Item>)> {
        let base = self.wraps.len();
        let mut wraps: Vec<Wrap> = Vec::new();
        let mut open: Vec<Open> = Vec::new();
        let mut out: Vec<Item> = Vec::new();
        let mut restart = false;
        let mut i = 0;
        while let Some(ev) = evs.get(i) {
            let from = i;
            i += 1;
            match &ev.kind {
                EvKind::Open { name, qname, attrs, empty } => {
                    let top = open.last().map(|o| wraps[o.wrap].kind);
                    let kind = match (name.as_str(), top) {
                        ("text:soft-page-break", Some(_)) if *empty => {
                            continue;
                        }
                        ("text:list", None | Some(WrapKind::Item | WrapKind::Header)) => WrapKind::List,
                        ("text:list-item", Some(WrapKind::List)) => WrapKind::Item,
                        // 머리글은 목록의 맨 앞에만 온다.
                        ("text:list-header", Some(WrapKind::List)) if !open.last()?.filled => WrapKind::Header,
                        ("text:p", Some(WrapKind::Item | WrapKind::Header)) => {
                            let end = (from..evs.len()).find(|k| *empty || (*k > from && evs[*k].depth == ev.depth))?;
                            let drawn = |e: &Ev| matches!(&e.kind, EvKind::Open { name, .. } if name.starts_with("draw:"));
                            if evs[from..=end].iter().any(drawn) {
                                return None;
                            }
                            i = end + 1;
                            let lists: Vec<&Open> = open.iter().filter(|o| wraps[o.wrap].kind == WrapKind::List).collect();
                            let (list, item) = (lists.last()?.wrap, open.last()?);
                            let depth = lists.len() - 1;
                            let level = styles.get(&wraps[list].style)?.level(depth)?;
                            // 안쪽 목록 뒤에 오는 문단은 번호가 없다(LibreOffice도 그렇게 본다).
                            let head = wraps[item.wrap].kind == WrapKind::Item && !item.filled;
                            let spot = ListSpot { list: 0, depth: depth as u8, ordered: level.look.bullet.is_none(), follow: !head, style: 0, start: item.start.filter(|_| head) };
                            let at = ListAt {
                                spot,
                                path: open.iter().map(|o| base + o.wrap).collect(),
                                number: None,
                                style: wraps[list].style.clone(),
                            };
                            out.push(Item { evs: from..end + 1, at, restart: std::mem::take(&mut restart) });
                            let item = open.last_mut()?;
                            item.filled = true;
                            wraps[item.wrap].headed |= head;
                            continue;
                        }
                        _ => return None,
                    };
                    if *empty {
                        return None;
                    }
                    let link = Link::read(attrs);
                    let outer = open.iter().rev().find(|o| wraps[o.wrap].kind == WrapKind::List).map(|o| wraps[o.wrap].style.clone());
                    let style = match kind {
                        WrapKind::List => {
                            if open.len() / 2 > MAX_DEPTH || (outer.is_some() && (link.onward || link.after.is_some())) {
                                return None;
                            }
                            get(attrs, "text:style-name").map(str::to_owned).or(outer)?
                        }
                        _ => String::new(),
                    };
                    // 항목 하나만 다른 스타일로 보이는 것은 화면이 하지 못한다.
                    if get(attrs, "text:style-override").is_some() {
                        return None;
                    }
                    let start = match get(attrs, "text:start-value").filter(|_| kind == WrapKind::Item) {
                        Some(v) => Some(v.trim().parse::<u32>().ok().filter(|n| (1..=60_000).contains(n))?),
                        None => None,
                    };
                    if let Some(o) = open.last_mut() {
                        o.filled = true;
                        restart |= kind == WrapKind::List && std::mem::replace(&mut o.nested, true);
                    }
                    wraps.push(Wrap { open: ev.range.clone(), close: 0..0, kind, qname: qname.clone(), depth: open.len() / 2, style, named: get(attrs, "text:style-name").is_some(), list: 0, headed: false, link });
                    open.push(Open { wrap: wraps.len() - 1, filled: false, nested: false, start });
                }
                EvKind::Close { .. } => {
                    let o = open.pop().filter(|o| o.filled)?;
                    wraps[o.wrap].close = ev.range.clone();
                }
                EvKind::Text if xml[ev.range.clone()].trim_ascii().is_empty() => {}
                _ => return None,
            }
        }
        (!out.is_empty()).then_some((wraps, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attrs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    /// 함께 보일 바깥 수준은 점으로 잇는다. 글머리표인 수준은 자리만 남고, 숫자가 없는 수준은 빠진다. `loext:num-list-format`이 있으면 그것이 먼저다.
    #[test]
    fn formats_join_the_outer_levels() {
        let mut s = ListStyle::default();
        let number = "text:list-level-style-number";
        s.open(number, &attrs(&[("text:level", "1"), ("style:num-format", "1"), ("style:num-suffix", ".")]));
        s.open(number, &attrs(&[("text:level", "2"), ("style:num-format", "가, 나, 다, ..."), ("style:num-prefix", "("), ("style:num-suffix", ")"), ("text:display-levels", "2")]));
        s.open("text:list-level-style-bullet", &attrs(&[("text:level", "3"), ("text:bullet-char", "\u{f0a7}")]));
        s.open(number, &attrs(&[("text:level", "4"), ("style:num-format", ""), ("style:num-suffix", "장"), ("text:display-levels", "4")]));
        assert!(s.open(number, &attrs(&[("text:level", "5"), ("style:num-format", "?")])).is_none());
        s.open(number, &attrs(&[("text:level", "6"), ("style:num-format", "i"), ("text:display-levels", "5")]));
        s.open(number, &attrs(&[("text:level", "7"), ("style:num-format", "1"), ("style:num-suffix", "?"), ("loext:num-list-format", "<%1%-%3%/%4%:%7%>")]));
        s.open(number, &attrs(&[("text:level", "8"), ("style:num-format", "1"), ("loext:num-list-format", "%9%")]));
        s.place(1, "style:list-level-properties", &attrs(&[("text:space-before", "0.5in"), ("text:min-label-width", "0.25in")]));
        s.settle();
        let look = |d| s.level(d).map(|l| (l.look.format.as_str(), l.look.digits, l.look.bullet, l.outer.as_slice()));
        assert_eq!([look(0), look(1), look(2)], [Some(("^1.", 0, None, &[][..])), Some(("(^1.^2)", 8, None, &[0])), Some(("", 0, Some('▪'), &[]))]);
        assert_eq!([look(3), look(4), look(7)], [Some(("장", 0, None, &[][..])), None, None]);
        assert_eq!([look(5), look(6)], [Some(("^2..^5.^6", 3, None, &[1, 4][..])), Some(("<^1-/^7>", 0, None, &[0]))]);
        assert_eq!(s.level(1).map(|l| (l.head, l.text)), Some((3600, 5400)));
    }

    /// 이름으로 잇는 것이 앞서고, 이름이 없으면 바로 앞의 같은 스타일만 잇는다.
    #[test]
    fn lists_continue_by_name_or_by_neighbour() {
        let mut i = Idents::default();
        let link = |id: &str, onward, after: &str| Link { id: Some(id.into()), onward, after: Some(after.into()).filter(|a: &String| !a.is_empty()) };
        let got = [("L1", link("a", false, "")), ("L1", link("b", true, "")), ("L2", link("c", true, "")), ("L1", link("d", true, "")), ("L1", link("e", false, "a"))].map(|(s, l)| i.open(s, &l));
        assert_eq!(got, [0, 0, 1, 2, 0]);
        assert!(i.follows("L1", 0) && !i.follows("L2", 0) && i.knows("c", 1));
    }
}
