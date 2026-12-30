//! 고친 뒤의 문단들을 목록의 태그로 다시 엮는다. 목록이 있거나 생기는 문서에서 문단이 늘거나 줄 때만 쓴다.
//!
//! 문단마다 어느 목록의 어느 깊이에 있어야 하는지(원문 조각이면 제자리, 새 문단이면 `ListSpot`)를 차례로 받아 앞 문단 뒤에 열린 태그들과
//! 견주어 닫고 연다. 이웃한 두 원문 조각이 그대로면 그 사이의 바이트도 그대로다. 그 밖에는:
//!
//! - 원문의 여는 태그는 처음 열 때 그대로 적는다. 목록 가운데에 본문이 들어와 다시 열 때는 `id`와 첫 번호를 빼고, 맨 위 목록이면 앞을 이어
//!   세게 한다. 문단이 모두 사라진 항목과 목록은 열리지 않으므로 태그도 사라진다.
//! - 새 항목은 화면에서 그것이 든 목록에 넣는다. 그 목록이 바로 뒤에서 시작하면 그 목록의 첫 항목이 된다. 앱에서 만든 목록(`FRESH`)은 새 스타일로
//!   적는다.
//! - 앞 항목이 나뉘거나 지워져 임자를 잃은 안쪽 목록과 이어지는 문단은 바로 앞 항목에 든다. 앞 항목이 없으면 번호 없는 항목(`text:list-header`)이다.
//!
//! 다 엮은 뒤 저장본을 읽을 때의 셈으로 번호를 세어 화면의 번호와 다르면 거절한다.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::blocks::{attr_value, text_ns_prefix, without};
use super::ink::Dyes;
use super::lists::{Idents, Link, WrapKind};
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

/// 저장본에서 문단이 있을 자리: (깊이, 번호가 있는가, 이어지는 문단인가, 번호).
pub(super) type Place = (u8, bool, bool, Option<u32>);

/// 문단의 자리.
pub(super) fn place_of(f: &Frag) -> Option<Place> {
    f.list.as_ref().map(|a| (a.spot.depth, a.spot.ordered, a.spot.follow, a.number))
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
    /// 항목에 문단이 있는가.
    headed: bool,
}

/// 열 태그.
enum Next {
    /// 원문의 태그.
    Wrap(usize),
    /// 원문 항목의 자리에 문단 없는 항목을.
    Bare(usize),
    /// 원문 항목의 자리에 번호 없는 항목을.
    Header(usize),
    /// 새 항목. 참이면 번호 없는 것이다.
    Item(bool),
    /// 원문의 안쪽 목록과 같은 새 목록.
    Copy(usize),
    /// 스타일을 적지 않은 안쪽 목록.
    Nested,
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
    /// 마지막으로 본 원문의 자리.
    pos: usize,
    idents: Idents,
    /// 화면의 목록 번호 → 저장본을 읽을 때의 번호.
    given: HashMap<u32, u32>,
    shown: Counts,
    read: Counts,
    /// 바로 앞 문단이 든 새 목록.
    fresh: Option<bool>,
    /// 여기까지 화면의 자리와 번호가 저장본의 것과 같다.
    agreed: bool,
    out: Woven,
}

/// 문단들을 엮는다.
pub(super) fn weave(map: &OdtMap, steps: &[Step], dyes: &Dyes) -> Result<Woven, ErrorCode> {
    let mut l = Loom {
        map,
        dyes,
        cur: Vec::new(),
        opened: HashSet::new(),
        held: Vec::new(),
        clean: true,
        pos: 0,
        idents: Idents::default(),
        given: HashMap::new(),
        shown: Counts::default(),
        read: Counts::default(),
        fresh: None,
        agreed: true,
        out: Woven::default(),
    };
    for s in steps {
        match s {
            Step::Gap(r) => l.held.push(r.clone()),
            Step::Gone => l.clean = false,
            Step::Frag(f) => {
                l.pos = f.range.start;
                l.frag(f)?;
            }
            Step::New(spot) => {
                l.clean = false;
                l.new_para(*spot)?;
            }
        }
    }
    let gap = l.gap(0, Vec::new())?;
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
            let gap = self.gap(0, Vec::new())?;
            // 풀지 않은 목록도 뒤의 목록이 잇는 목록이다.
            if let Some((style, link)) = self.map.lists.shut.get(&f.range.start) {
                self.idents.open(style, link);
            }
            self.put(gap, None, None);
            self.clean = true;
            return Ok(());
        };
        let (mut keep, mut rest) = (0, Vec::new());
        for (k, id) in at.path.iter().enumerate() {
            let w = &wraps[*id];
            let own = k + 1 == at.path.len() && !at.spot.follow;
            if let Some(c) = self.cur.get(k).filter(|_| keep == k) {
                // 임자를 잃은 것은 열려 있는 앞 항목에 든다.
                let orphan = w.kind != WrapKind::List && c.kind != WrapKind::List && !own && (w.headed || self.opened.contains(id));
                if c.id == Some(*id) || orphan {
                    keep += 1;
                    continue;
                }
            }
            rest.push(match w.kind {
                WrapKind::Item if k + 1 == at.path.len() && at.spot.follow => Next::Header(*id),
                WrapKind::Item if !own && w.headed => Next::Bare(*id),
                _ => Next::Wrap(*id),
            });
        }
        let gap = self.gap(keep, rest)?;
        self.put(gap, Some(at.spot), at.start);
        self.clean = self.cur.iter().map(|c| c.id).eq(at.path.iter().map(|id| Some(*id)));
        Ok(())
    }

    fn new_para(&mut self, spot: Option<ListSpot>) -> Result<(), ErrorCode> {
        let Some(s) = spot else {
            let gap = self.gap(0, Vec::new())?;
            self.put(gap, None, None);
            return Ok(());
        };
        let depth = usize::from(s.depth);
        let at = depth * 2;
        let inside = self.cur.first().is_some_and(|c| c.list == s.list && (s.list != FRESH || c.ordered == s.ordered));
        let (mut keep, mut rest) = (0, Vec::new());
        if inside {
            keep = self.cur.len().min(at);
            if self.cur.get(at).is_some_and(|c| c.ordered == s.ordered) {
                keep = at + 1 + usize::from(s.follow);
            } else if at == 0 {
                return Err(UNSUPPORTED);
            }
        } else {
            rest.push(self.top(s)?);
        }
        while keep + rest.len() <= at {
            let k = (keep + rest.len()) / 2;
            rest.push(if (keep + rest.len()) % 2 == 1 { Next::Item(false) } else { self.inner(s, k, k == depth) });
        }
        if keep + rest.len() == at + 1 {
            rest.push(Next::Item(s.follow));
        }
        let gap = self.gap(keep, rest)?;
        self.put(gap, Some(s), None);
        Ok(())
    }

    /// 새 항목이 들 맨 위 목록: 바로 뒤에서 처음 열릴 그 목록이고, 없으면 앞에서 닫힌 것이다.
    fn top(&self, s: ListSpot) -> Result<Next, ErrorCode> {
        if s.list == FRESH {
            return Ok(Next::Fresh(s.ordered));
        }
        let wraps = &self.map.lists.wraps;
        let mut own = wraps.iter().enumerate().filter(|(_, w)| w.list == s.list && w.kind == WrapKind::List && w.depth == 0);
        let ahead = own.clone().find(|(i, w)| w.open.start > self.pos && !self.opened.contains(i));
        let id = ahead.or_else(|| own.rfind(|(i, _)| self.opened.contains(i))).or_else(|| own.next());
        id.map(|(i, _)| Next::Wrap(i)).ok_or(UNSUPPORTED)
    }

    /// 깊이 `depth`의 새 안쪽 목록. `last`면 번호가 있는지도 맞아야 한다.
    fn inner(&self, s: ListSpot, depth: usize, last: bool) -> Next {
        let fits = |w: &super::lists::Wrap| w.list == s.list && w.kind == WrapKind::List && w.depth == depth && (!last || self.ordered(&w.style, depth) == s.ordered);
        self.map.lists.wraps.iter().position(fits).map_or(Next::Nested, Next::Copy)
    }

    /// 열린 태그를 앞의 `keep`개만 남기고 닫은 뒤 `rest`를 연다. 그 사이의 바이트를 준다.
    fn gap(&mut self, keep: usize, rest: Vec<Next>) -> Result<Vec<Chunk>, ErrorCode> {
        let held = std::mem::take(&mut self.held);
        let mut out: Vec<Chunk> = Vec::new();
        let verbatim = self.clean && rest.iter().all(|n| matches!(n, Next::Wrap(i) if !self.opened.contains(i)));
        if verbatim {
            out.extend(held.into_iter().map(Chunk::Orig));
        } else {
            out.extend(self.cur[keep..].iter().rev().map(|c| Chunk::New(format!("</{}>", c.qname))));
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
            let tag = self.open(next)?;
            if !verbatim {
                out.push(tag);
            }
        }
        Ok(out)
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
            headed: false,
        };
        let style = self.cur.iter().rev().find(|c| c.kind == WrapKind::List).map_or_else(String::new, |c| c.style.clone());
        let (list, read) = self.cur.first().map_or((0, 0), |c| (c.list, c.read));
        let (open, tag) = match next {
            Next::Item(header) => {
                let o = plain(if header { WrapKind::Header } else { WrapKind::Item });
                let tag = format!("<{}>", o.qname);
                (o, Chunk::New(tag))
            }
            Next::Header(id) | Next::Bare(id) => {
                let o = plain(if matches!(next, Next::Bare(_)) { WrapKind::Item } else { WrapKind::Header });
                let tag = format!("<{}>", o.qname);
                self.opened.insert(id);
                (Open { id: Some(id), ..o }, Chunk::New(tag))
            }
            Next::Nested => {
                let qname = prefixed("list");
                let (ordered, tag) = (self.ordered(&style, depth), Chunk::New(format!("<{qname}>")));
                (Open { id: None, kind: WrapKind::List, qname, style, list, read, ordered, headed: false }, tag)
            }
            Next::Copy(id) => {
                let w = &wraps[id];
                let ordered = self.ordered(&w.style, depth);
                (Open { id: None, kind: WrapKind::List, qname: w.qname.clone(), style: w.style.clone(), list, read, ordered, headed: false }, Chunk::New(again(id)))
            }
            Next::Fresh(ordered) => {
                let style = self.dyes.list(ordered);
                let read = self.idents.open(&style, &Link::default());
                let qname = prefixed("list");
                let p = text_ns_prefix(&self.map.ns, true).ok_or(UNSUPPORTED)?;
                let tag = format!("<{qname} {p}:style-name=\"{}\">", attr_value(&style));
                (Open { id: None, kind: WrapKind::List, qname, style, list: FRESH, read, ordered, headed: false }, Chunk::New(tag))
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
                    self.given.insert(w.list, own.1);
                }
                self.opened.insert(id);
                let ordered = w.kind == WrapKind::List && self.ordered(&w.style, depth);
                (Open { id: Some(id), kind: w.kind, qname: w.qname.clone(), style: w.style.clone(), list: own.0, read: own.1, ordered, headed: false }, tag)
            }
        };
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
    fn put(&mut self, gap: Vec<Chunk>, spot: Option<ListSpot>, start: Option<u32>) {
        self.out.gaps.push(gap);
        let fresh = spot.filter(|s| s.list == FRESH).map(|s| s.ordered);
        if fresh != self.fresh {
            self.shown.reset(FRESH);
        }
        self.fresh = fresh;
        let first = |style: &str, depth: usize| self.map.styles().lists.get(style).and_then(|s| s.level(depth)).map_or(1, |l| l.look.first);
        let depth = (self.cur.len() / 2).saturating_sub(1);
        let style = self.cur.iter().rev().find(|c| c.kind == WrapKind::List).map_or("", |c| c.style.as_str());
        let first = first(style, depth);
        let (read, ordered) = self.cur.first().zip(self.cur.get(depth * 2)).map_or((0, false), |(t, l)| (t.read, l.ordered));
        let place = self.cur.last_mut().map(|item| {
            let follow = item.kind == WrapKind::Header || std::mem::replace(&mut item.headed, true);
            let n = (!follow).then(|| self.read.item(read, depth as u8, start, first)).filter(|_| ordered);
            (depth as u8, ordered, follow, n)
        });
        let want = spot.map(|s| {
            let n = (!s.follow).then(|| self.shown.item(s.list, s.depth, start, first)).filter(|_| s.ordered);
            (s.depth, s.ordered, s.follow, n)
        });
        self.agreed &= place == want;
        self.out.places.push(want);
    }
}
