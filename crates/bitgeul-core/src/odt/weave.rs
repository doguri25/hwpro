//! 고친 뒤의 문단들을 목록의 태그로 다시 엮는다. 목록이 있거나 생기는 문서에서 문단이 늘거나 줄 때만 쓴다.
//!
//! 문단마다 어느 목록의 어느 깊이에 있어야 하는지(원문 조각이면 제자리, 새 문단이면 `ListSpot`)를 차례로 받아 앞 문단 뒤에 열린 태그들과
//! 견주어 닫고 연다. 이웃한 두 원문 조각이 그대로면 그 사이의 바이트도 그대로다. 그 밖에는:
//!
//! - 원문의 여는 태그는 처음 열 때 그대로 적는다. 목록 가운데에 본문이 들어와 다시 열 때는 `id`와 첫 번호를 빼고, 맨 위 목록이면 앞을 이어
//!   세게 한다. 문단이 모두 사라진 항목과 목록은 열리지 않으므로 태그도 사라진다. 원문의 태그 바로 앞에 있던 빈칸은 그 태그를 따라다닌다.
//! - 새 항목은 화면에서 그것이 든 목록에 넣는다. 그 목록이 바로 뒤에서 시작하면 그 목록의 첫 항목이 된다. 앱에서 만든 목록(`FRESH`)은 새 스타일로
//!   적는다.
//! - 앞 항목이 나뉘거나 지워져 임자를 잃은 안쪽 목록과 이어지는 문단은 바로 앞 항목에 든다. 앞 항목이 없으면 번호 없는 항목(`text:list-header`)이다.
//!
//! 다 엮은 뒤 저장본을 읽을 때의 셈으로 번호를 세어 화면의 번호와 다르면 거절한다.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::blocks::{attr_value, text_ns_prefix, without};
use super::ink::Dyes;
use super::lists::{Idents, Link, ListAt, ListStyle, Tally, WrapKind};
use super::read::Frag;
use super::write::text_prefix;
use super::OdtMap;
use crate::engine::lists::{Counts, ListSpot, FRESH};
use crate::protocol::ErrorCode;

const UNSUPPORTED: ErrorCode = ErrorCode::OdtEditUnsupported;

/// 고친 뒤의 차례.
pub(super) enum Step<'a> {
    /// 원문의 빈틈.
    Gap(Range<usize>),
    /// 사라진 조각.
    Gone,
    /// 남은 원문 조각.
    Frag(&'a Frag),
    /// 새 문단. 목록 밖이면 `None`이다.
    New(Option<ListSpot>),
}

/// 문단 사이에 놓일 바이트.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Chunk {
    Orig(Range<usize>),
    New(String),
}

/// 저장본에서 문단이 있을 자리: (깊이, 번호가 있는가, 이어지는 문단인가, 번호, 목록 스타일의 이름).
pub(super) type Place = (u8, bool, bool, Option<u32>, String);

/// 문단의 자리.
pub(super) fn place_of(f: &Frag) -> Option<Place> {
    f.list.as_ref().map(|a| (a.spot.depth, a.spot.ordered, a.spot.follow, a.number, a.style.clone()))
}

#[derive(Default)]
pub(super) struct Woven {
    /// 문단마다 그 앞에 놓일 것과, 마지막 문단 뒤에 놓일 것.
    pub gaps: Vec<Vec<Chunk>>,
    pub places: Vec<Option<Place>>,
}

/// 저장본에 열려 있는 태그 하나.
struct Open {
    id: Option<usize>,
    kind: WrapKind,
    qname: String,
    /// 목록의 스타일, 화면에서의 목록 번호, 저장본을 읽을 때의 목록 번호, 번호가 있는가.
    style: String,
    list: u32,
    read: u32,
    ordered: bool,
    /// 항목에 문단이나 안쪽 목록이 있는가. 그 뒤의 문단은 이어지는 문단이다.
    filled: bool,
    /// 항목에 안쪽 목록이 있는가. 그 뒤의 안쪽 목록은 새로 센다.
    nested: bool,
    /// 원문의 첫 번호가 태그에 남아 있는가.
    starts: bool,
}

/// 열 태그.
enum Next {
    /// 원문의 태그.
    Wrap(usize),
    /// 원문 항목의 자리에 문단 없는 항목을.
    Bare(usize),
    /// 원문 항목의 자리에 번호 없는 항목을.
    Header(usize),
    /// 새 항목과 그것이 정한 번호. 참이면 번호 없는 항목이다.
    Item(bool, Option<u32>),
    /// 원문의 안쪽 목록과 같은 새 목록.
    Copy(usize),
    /// 새 안쪽 목록. 바깥 것과 스타일이 다르면 그 이름이다.
    Nested(Option<String>),
    /// 앱에서 만든 목록.
    Fresh(bool),
}

struct Loom<'a> {
    map: &'a OdtMap,
    dyes: &'a Dyes<'a>,
    cur: Vec<Open>,
    opened: HashSet<usize>,
    held: Vec<Range<usize>>,
    /// 앞의 원문 조각 뒤로 원문 그대로인가.
    clean: bool,
    /// 마지막으로 본 원문의 자리와, 그 뒤에 처음 올 원문 문단의 목록 자리.
    pos: usize,
    ahead: Option<&'a ListAt>,
    idents: Idents,
    /// 화면의 목록 번호 → 저장본을 읽을 때의 번호.
    given: HashMap<u32, u32>,
    /// 풀지 않은 목록들의 저장본 번호. 이것을 잇는 목록도 풀리지 않는다.
    blind: HashSet<u32>,
    shown: Counts,
    read: Tally,
    /// 다음 문단부터 저장본의 번호를 새로 센다.
    restart: bool,
    /// 바로 앞 문단이 든 새 목록.
    fresh: Option<bool>,
    /// 앱이 만드는 목록의 스타일(저장본에만 있다).
    fresh_style: ListStyle,
    /// 여기까지 화면의 자리와 번호가 저장본의 것과 같다.
    agreed: bool,
    out: Woven,
}

/// 문단들을 엮는다.
pub(super) fn weave<'a>(map: &'a OdtMap, steps: &[Step<'a>], dyes: &'a Dyes<'a>) -> Result<Woven, ErrorCode> {
    let mut l = Loom {
        map,
        dyes,
        cur: Vec::new(),
        opened: HashSet::new(),
        held: Vec::new(),
        clean: true,
        pos: 0,
        ahead: None,
        idents: Idents::default(),
        given: HashMap::new(),
        blind: HashSet::new(),
        shown: Counts::default(),
        read: Tally::default(),
        restart: false,
        fresh: None,
        fresh_style: ListStyle::fresh(),
        agreed: true,
        out: Woven::default(),
    };
    let mut next: Vec<Option<&ListAt>> = steps.iter().rev().filter_map(|s| if let Step::Frag(f) = s { Some(f.list.as_ref()) } else { None }).collect();
    for s in steps {
        l.ahead = next.last().copied().flatten();
        match s {
            Step::Gap(r) => l.held.push(r.clone()),
            Step::Gone => l.clean = false,
            Step::Frag(f) => {
                next.pop();
                l.pos = f.range.start;
                l.frag(f)?;
            }
            Step::New(spot) => {
                l.clean = false;
                l.new_para(*spot)?;
            }
        }
    }
    let gap = l.gap(0, Vec::new(), None)?;
    l.out.gaps.push(gap);
    if l.agreed { Ok(l.out) } else { Err(UNSUPPORTED) }
}

impl Loom<'_> {
    fn ordered(&self, style: &str, depth: usize) -> bool {
        self.map.styles().lists.get(style).and_then(|s| s.level(depth)).is_some_and(|l| l.look.bullet.is_none())
    }

    fn frag(&mut self, f: &Frag) -> Result<(), ErrorCode> {
        let wraps = &self.map.lists.wraps;
        let Some(at) = &f.list else {
            let gap = self.gap(0, Vec::new(), None)?;
            // 풀지 않은 목록도 뒤의 목록이 잇는 목록이다.
            if let Some((style, link, list)) = self.map.lists.shut.get(&f.range.start) {
                let read = self.idents.open(style, link);
                // 화면에 번호가 없으므로 셈으로는 알 수 없다: 잇던 목록을 잇고, 잇지 않던 것은 잇지 않아야 한다.
                let known = self.given.values().any(|r| *r == read);
                self.agreed &= self.given.get(list).map_or(!known, |r| *r == read);
                self.given.insert(*list, read);
                self.blind.insert(read);
            }
            self.put(gap, None);
            self.clean = true;
            return Ok(());
        };
        let keep = self.shared(at);
        let rest = at.path.iter().enumerate().skip(keep).map(|(k, id)| {
            let last = k + 1 == at.path.len();
            match wraps[*id].kind {
                WrapKind::Item if last && at.spot.follow => Next::Header(*id),
                WrapKind::Item if !last && self.spent(*id) => Next::Bare(*id),
                _ => Next::Wrap(*id),
            }
        });
        let rest = rest.collect();
        let gap = self.gap(keep, rest, Some(f.range.start))?;
        self.put(gap, Some(at.spot));
        // 항목이 번호 없는 항목이 되었으면 닫는 태그도 달라진다.
        self.clean = self.cur.len() == at.path.len() && self.cur.iter().zip(&at.path).all(|(c, id)| c.id == Some(*id) && c.qname == wraps[*id].qname);
        Ok(())
    }

    /// 이미 열렸거나 첫 문단을 잃은 항목인가.
    fn spent(&self, id: usize) -> bool {
        self.opened.contains(&id) || self.map.lists.wraps[id].headed
    }

    /// 원문의 문단이 그대로 들 수 있는, 지금 열려 있는 태그의 수.
    fn shared(&self, at: &ListAt) -> usize {
        let same = |(k, (id, c)): &(usize, (&usize, &Open))| {
            let (w, last) = (&self.map.lists.wraps[**id], k + 1 == at.path.len());
            // 임자를 잃은 것은 열려 있는 앞 항목에 든다. 머리말도 그렇다: 목록의 맨 앞에만 올 수 있다.
            let items = w.kind != WrapKind::List && c.kind != WrapKind::List;
            let orphan = items && if last { at.spot.follow } else { self.spent(**id) || w.kind == WrapKind::Header };
            c.id == Some(**id) || orphan
        };
        at.path.iter().zip(&self.cur).enumerate().take_while(same).count()
    }

    fn new_para(&mut self, spot: Option<ListSpot>) -> Result<(), ErrorCode> {
        let Some(s) = spot else {
            let gap = self.gap(0, Vec::new(), None)?;
            self.put(gap, None);
            return Ok(());
        };
        let at = usize::from(s.depth) * 2;
        let style = if s.list == FRESH { "" } else { self.map.styles().lists.keys().nth(s.style.into()).ok_or(UNSUPPORTED)? };
        let like = |c: &Open| if s.list == FRESH { c.ordered == s.ordered } else { c.style == style };
        let inside = self.cur.first().is_some_and(|c| c.list == s.list && (at > 0 || like(c)));
        let (mut keep, mut rest) = (0, Vec::new());
        // 다음 안쪽 목록을 감쌀 목록의 스타일.
        let mut outer = String::new();
        let wraps = &self.map.lists.wraps;
        // 여는 태그들이 바로 뒤의 원문 문단이 들 태그들과 같은 동안은 그것을 먼저 연다: 그래야 그 문단이 같은 목록에 이어 든다.
        let mut path = self.ahead.map(|n| n.path.as_slice());
        if inside {
            keep = if self.cur.get(at).is_some_and(like) { at + 1 + usize::from(s.follow) } else { self.cur.len().min(at) };
            outer.clone_from(&self.cur[(keep.max(1) - 1) / 2 * 2].style);
        } else {
            let top = self.top(s, style)?;
            if let Next::Wrap(i) = top {
                outer.clone_from(&wraps[i].style);
                path = path.filter(|p| p.first() == Some(&i));
            }
            rest.push(top);
        }
        if inside && self.ahead.is_none_or(|n| self.shared(n) != keep) {
            path = None;
        }
        while keep + rest.len() <= at {
            let k = keep + rest.len();
            let own = path.and_then(|p| p.get(k)).copied().filter(|i| !self.opened.contains(i));
            if k % 2 == 1 {
                let whole = own.filter(|i| !self.spent(*i) && wraps[*i].kind == WrapKind::Item);
                rest.push(whole.map_or(Next::Item(false, None), Next::Wrap));
            } else if let Some(i) = own.filter(|i| k < at || wraps[*i].style == style) {
                outer.clone_from(&wraps[i].style);
                rest.push(Next::Wrap(i));
            } else {
                rest.push(self.inner(s.list, k / 2, style, &outer));
                style.clone_into(&mut outer);
                path = None;
            }
        }
        if keep + rest.len() == at + 1 {
            rest.push(Next::Item(s.follow, s.start));
        }
        let gap = self.gap(keep, rest, None)?;
        self.put(gap, Some(s));
        Ok(())
    }

    /// 새 항목이 들 맨 위 목록: 바로 뒤에서 처음 열릴 그 목록이고, 없으면 앞에서 닫힌 것이다.
    fn top(&self, s: ListSpot, style: &str) -> Result<Next, ErrorCode> {
        if s.list == FRESH {
            return Ok(Next::Fresh(s.ordered));
        }
        let wraps = &self.map.lists.wraps;
        let mut own = wraps.iter().enumerate().filter(|(_, w)| w.list == s.list && w.kind == WrapKind::List && w.depth == 0 && (s.depth > 0 || w.style == style));
        let ahead = own.clone().find(|(i, w)| w.open.start > self.pos && !self.opened.contains(i));
        let id = ahead.or_else(|| own.clone().rfind(|(i, _)| self.opened.contains(i))).or_else(|| own.next());
        id.map(|(i, _)| Next::Wrap(i)).ok_or(UNSUPPORTED)
    }

    /// 스타일이 `outer`인 목록 안에 넣을, 깊이가 `depth`이고 스타일이 `style`인 새 목록. 그 목록에 그런 태그가 있으면 베낀다.
    fn inner(&self, list: u32, depth: usize, style: &str, outer: &str) -> Next {
        let fits = |w: &super::lists::Wrap| w.list == list && w.kind == WrapKind::List && w.depth == depth && (if w.named { &w.style } else { outer }) == style;
        self.map.lists.wraps.iter().position(fits).map_or_else(|| Next::Nested(Some(style.to_owned()).filter(|s| s != outer)), Next::Copy)
    }

    /// 열린 태그를 앞의 `keep`개만 남기고 닫은 뒤 `rest`를 연다. 그 사이의 바이트를 준다. `frag`는 그 뒤에 올 원문 조각의 자리다.
    fn gap(&mut self, keep: usize, rest: Vec<Next>, frag: Option<usize>) -> Result<Vec<Chunk>, ErrorCode> {
        let held = std::mem::take(&mut self.held);
        let mut out: Vec<Chunk> = Vec::new();
        let verbatim = self.clean && rest.iter().all(|n| matches!(n, Next::Wrap(i) if !self.opened.contains(i)));
        if verbatim {
            out.extend(held.into_iter().map(Chunk::Orig));
        } else {
            for c in self.cur[keep..].iter().rev() {
                out.extend(c.id.and_then(|i| self.blank(self.map.lists.wraps[i].close.start)));
                out.push(Chunk::New(format!("</{}>", c.qname)));
            }
            // 목록 밖의 빈칸은 그대로 둔다.
            for r in held {
                let mut at = r.start;
                for top in self.map.lists.tops.iter().filter(|t| t.end > r.start && t.start < r.end) {
                    if top.start > at {
                        out.push(Chunk::Orig(at..top.start));
                    }
                    at = at.max(top.end);
                }
                if at < r.end {
                    out.push(Chunk::Orig(at..r.end));
                }
            }
        }
        self.cur.truncate(keep);
        for next in rest {
            // 맨 위 목록 앞의 빈칸은 위에서 놓았다.
            let before = match &next {
                Next::Wrap(i) if !self.opened.contains(i) && !self.cur.is_empty() => self.blank(self.map.lists.wraps[*i].open.start),
                _ => None,
            };
            let tag = self.open(next)?;
            if !verbatim {
                out.extend(before);
                out.push(tag);
            }
        }
        if !verbatim && !self.cur.is_empty() {
            out.extend(frag.and_then(|at| self.blank(at)));
        }
        Ok(out)
    }

    /// 목록 안에서 원문의 `at` 바로 앞에 있는 빈칸.
    fn blank(&self, at: usize) -> Option<Chunk> {
        let from = self.map.xml()[..at].trim_ascii_end().len();
        (from < at).then_some(Chunk::Orig(from..at))
    }

    /// 태그 하나를 연다.
    fn open(&mut self, next: Next) -> Result<Chunk, ErrorCode> {
        let wraps = &self.map.lists.wraps;
        let depth = self.cur.len() / 2;
        let again = |id: usize| without(&self.map.xml()[wraps[id].open.clone()], |n| matches!(n, "id" | "start-value" | "continue-numbering" | "continue-list"));
        let prefixed = |name: &str| {
            let p = self.cur.last().map(|c| text_prefix(&c.qname)).or_else(|| text_ns_prefix(&self.map.ns, false)).unwrap_or_default();
            if p.is_empty() { name.to_owned() } else { format!("{p}:{name}") }
        };
        let plain = |kind: WrapKind| Open {
            id: None,
            kind,
            qname: prefixed(if kind == WrapKind::Item { "list-item" } else { "list-header" }),
            style: String::new(),
            list: 0,
            read: 0,
            ordered: false,
            filled: false,
            nested: false,
            starts: false,
        };
        let style = self.cur.iter().rev().find(|c| c.kind == WrapKind::List).map_or_else(String::new, |c| c.style.clone());
        let (list, read) = self.cur.first().map_or((0, 0), |c| (c.list, c.read));
        let (open, tag) = match next {
            Next::Item(header, start) => {
                let o = plain(if header { WrapKind::Header } else { WrapKind::Item });
                let p = text_ns_prefix(&self.map.ns, true).ok_or(UNSUPPORTED)?;
                let tag = format!("<{}{}>", o.qname, start.map_or_else(String::new, |n| format!(" {p}:start-value=\"{n}\"")));
                (Open { starts: start.is_some(), ..o }, Chunk::New(tag))
            }
            Next::Header(id) | Next::Bare(id) => {
                let o = plain(if matches!(next, Next::Bare(_)) { WrapKind::Item } else { WrapKind::Header });
                let tag = format!("<{}>", o.qname);
                self.opened.insert(id);
                (Open { id: Some(id), ..o }, Chunk::New(tag))
            }
            Next::Nested(name) => {
                let qname = prefixed("list");
                let p = text_ns_prefix(&self.map.ns, true).ok_or(UNSUPPORTED)?;
                let tag = Chunk::New(format!("<{qname}{}>", name.as_ref().map_or_else(String::new, |n| format!(" {p}:style-name=\"{}\"", attr_value(n)))));
                let style = name.unwrap_or(style);
                let ordered = self.ordered(&style, depth);
                (Open { id: None, kind: WrapKind::List, qname, style, list, read, ordered, filled: false, nested: false, starts: false }, tag)
            }
            Next::Copy(id) => {
                let w = &wraps[id];
                let style = if w.named { w.style.clone() } else { style };
                let ordered = self.ordered(&style, depth);
                (Open { id: None, kind: WrapKind::List, qname: w.qname.clone(), style, list, read, ordered, filled: false, nested: false, starts: false }, Chunk::New(again(id)))
            }
            Next::Fresh(ordered) => {
                let style = self.dyes.list(ordered);
                let read = self.idents.open(&style, &Link::default());
                self.read.open(read, Some(&self.fresh_style));
                let qname = prefixed("list");
                let p = text_ns_prefix(&self.map.ns, true).ok_or(UNSUPPORTED)?;
                let tag = format!("<{qname} {p}:style-name=\"{}\">", attr_value(&style));
                (Open { id: None, kind: WrapKind::List, qname, style, list: FRESH, read, ordered, filled: false, nested: false, starts: false }, Chunk::New(tag))
            }
            Next::Wrap(id) => {
                let w = &wraps[id];
                let first = !self.opened.contains(&id);
                let mut tag = if first { Chunk::Orig(w.open.clone()) } else { Chunk::New(again(id)) };
                let mut own = (list, read);
                if w.kind == WrapKind::List && w.depth == 0 {
                    own.0 = w.list;
                    own.1 = if first {
                        self.idents.open(&w.style, &w.link)
                    } else {
                        let (link, more) = self.onward(id)?;
                        tag = Chunk::New(again(id).replacen('>', &format!("{more}>"), usize::from(!more.is_empty())));
                        self.idents.open(&w.style, &link)
                    };
                    self.read.open(own.1, self.map.styles().lists.get(&w.style));
                    self.given.insert(w.list, own.1);
                    self.agreed &= !self.blind.contains(&own.1);
                }
                self.opened.insert(id);
                let ordered = w.kind == WrapKind::List && self.ordered(&w.style, depth);
                (Open { id: Some(id), kind: w.kind, qname: w.qname.clone(), style: w.style.clone(), list: own.0, read: own.1, ordered, filled: false, nested: false, starts: first }, tag)
            }
        };
        if let (WrapKind::List, Some(item)) = (open.kind, self.cur.last_mut()) {
            item.filled = true;
            self.restart |= std::mem::replace(&mut item.nested, true);
        }
        self.cur.push(open);
        Ok(tag)
    }

    /// 다시 여는 맨 위 목록이 앞의 것을 잇는 방법과 그 속성.
    fn onward(&self, id: usize) -> Result<(Link, String), ErrorCode> {
        let w = &self.map.lists.wraps[id];
        let p = text_ns_prefix(&self.map.ns, true).ok_or(UNSUPPORTED)?;
        let read = self.given.get(&w.list).copied().ok_or(UNSUPPORTED)?;
        if self.idents.follows(&w.style, read) {
            return Ok((Link { onward: true, ..Link::default() }, format!(" {p}:continue-numbering=\"true\"")));
        }
        match w.link.id.as_ref().filter(|i| self.idents.knows(i, read)) {
            Some(i) => Ok((Link { after: Some(i.clone()), ..Link::default() }, format!(" {p}:continue-list=\"{}\"", attr_value(i)))),
            // 번호가 달라지면 끝에서 거절한다.
            None => Ok((Link::default(), String::new())),
        }
    }

    /// 문단 하나를 놓고, 화면의 자리와 번호를 저장본의 것과 견준다.
    fn put(&mut self, gap: Vec<Chunk>, spot: Option<ListSpot>) {
        self.out.gaps.push(gap);
        let fresh = spot.filter(|s| s.list == FRESH).map(|s| s.ordered);
        if fresh != self.fresh {
            self.shown.reset(FRESH);
        }
        self.fresh = fresh;
        let depth = (self.cur.len() / 2).saturating_sub(1);
        let list = self.cur.get(depth * 2);
        let style = list.and_then(|l| self.map.styles().lists.get(&l.style)).unwrap_or(&self.fresh_style);
        let (read, ordered) = self.cur.first().zip(list).map_or((0, false), |(t, l)| (t.read, l.ordered));
        if std::mem::take(&mut self.restart) {
            self.read.restart(read, depth as u8);
        }
        let mut known = true;
        let start = spot.and_then(|s| s.start);
        let place = self.cur.split_last_mut().map(|(item, above)| {
            let follow = std::mem::replace(&mut item.filled, true) || item.kind == WrapKind::Header;
            let name = above.last().map_or("", |l| l.style.as_str());
            if follow {
                self.read.follow(read, depth as u8);
            }
            let n = (!follow).then(|| self.read.item(read, depth as u8, start.filter(|_| item.starts), name, style));
            known = n != Some(None);
            (depth as u8, ordered, follow, n.flatten().filter(|_| ordered), name.to_owned())
        });
        let names = &self.map.styles().lists;
        let want = spot.map(|s| {
            if s.follow {
                self.shown.follow(s.list, s.depth);
            }
            let n = (!s.follow).then(|| self.shown.item(s.list, s.depth, start, style.first(s.depth.into()), |k| style.first(k))).filter(|_| s.ordered);
            // 새 목록의 스타일은 엮으면서 정한 것이다.
            let name = if s.list == FRESH { place.as_ref().map(|p| p.4.clone()) } else { names.keys().nth(s.style.into()).cloned() };
            (s.depth, s.ordered, s.follow, n, name.unwrap_or_default())
        });
        self.agreed &= known;
        self.agreed &= place == want;
        self.out.places.push(want);
    }
}
