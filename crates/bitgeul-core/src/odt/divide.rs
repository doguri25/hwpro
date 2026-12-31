//! 한 무리의 문단을 고침으로 나누기(O2). 세션은 지금 문단마다 어느 원본 조각에서 왔는지(또는 새 문단인지)만 안다. 원본 문단
//! 하나와 뒤따르는 새 문단들, 그 뒤에서 사라진 원본 조각들이 한 무리다(`session/odt_blocks.rs`). 무리 안에서 어느 문단이 어느
//! 조각의 자리를 이어받을지 여기서 정한다.
//!
//! - 문단은 자기 글이 나온 조각에 앉는다. 사라진 조각의 글이 그대로 남은 문단은, 종류가 같고 앞 문단이 앉은 조각의 글은 없을 때
//!   그 사라진 조각에 앉는다. 그래서 새 문단을 다음 원본과 합치거나 첫 문단을 줄째로 지워도 남은 글의 문단 스타일과 span이 남는다.
//!   무리의 글을 통틀어 맞춰서(`align`) 어디서 왔는지 모르면 조각 하나하나와 견주어 가장 비슷한 것을 고른다.
//! - 앞 문단의 글이 나온 조각에는 앉지 않는다: 합친 뒤 다시 나눈 자리가 조각 한가운데면 앞 문단 쪽 글이 제 span을 잃는다.
//! - 앉지 않은 문단은 앞 문단의 조각에서 나뉜 새 문단이고(`regrouped`), 앞에 앉은 문단이 없으면 무리의 맨 앞(문서 맨 앞이나 잠긴
//!   조각 뒤)에 더한다(`added`).
//! - 아무도 앉지 않은 조각은 앞 조각에 합쳐지거나, 앞이 없거나 앞 글이 그대로면 뺀다(`removed`).
//! - 목록의 문단은 같은 목록의 같은 깊이에서 온 조각에만 앉는다. 자리가 바뀐 문단은 새 문단으로 적는다(`OdtEdits::spots`).
//! - 제목인 새 문단은 같은 수준의 제목 조각에 딸려야만 제목으로 저장된다. 딸릴 곳이 없으면 본문이고, 그 사실을 돌려준다(화면을
//!   저장본에 맞춘다).
//! - 그래서 제목의 자리를 먼저 정한다(`homes`). 다른 문단은 제목들 사이의 조각에만 앉고, 못 앉으면 새 문단으로 적는다.

use std::collections::{BTreeMap, HashMap};

use super::blocks::{align, cut, Model, OdtEdits, Regroup};
use super::ink::{untouched, Inks, Seat};
use super::object::Object;
use super::read::{Frag, FragKind, OdtMap};
use crate::engine::lists::ListSpot;
use super::write::can_edit;

/// 문단의 갈래.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Rank {
    #[default]
    Body,
    /// 1~6.
    Heading(u8),
    List(ListSpot),
}

impl Rank {
    pub fn of(f: &Frag) -> Rank {
        match (f.kind, &f.list) {
            (FragKind::H { level }, _) => Rank::Heading(level),
            (_, Some(at)) => Rank::List(at.spot),
            _ => Rank::Body,
        }
    }

    pub fn heading(self) -> bool {
        matches!(self, Rank::Heading(_))
    }

    /// 그 문단에서 나온 새 문단의 갈래: 항목이 정한 번호는 잇지 않는다.
    pub fn fresh(self) -> Rank {
        match self {
            Rank::List(s) => Rank::List(ListSpot { start: None, ..s }),
            _ => self,
        }
    }

    pub fn spot(self) -> Option<ListSpot> {
        match self {
            Rank::List(s) => Some(s),
            _ => None,
        }
    }
}

/// 화면의 문단 모양: 모양 번호와, 새 쪽에서 시작하는가.
pub(crate) type Frame = (u16, bool);

/// 문단 하나: 글과 갈래, 글자의 모양(모르면 비었다), 화면의 문단 모양(모르면 `None`), 글 대신 놓인 새 그림이나 표, 꼭 써야 하는 스타일(그림이 빠진
/// 문단이 쓰던 것. 조각에 앉지 않는다).
pub(crate) type Para<'a> = (&'a str, Rank, &'a Inks, Option<Frame>, Option<&'a Object>, Option<&'a Model>);

/// 무리 하나.
pub(crate) struct Run<'a> {
    /// 이 잠긴 조각 뒤의 새 문단들인가. `None`이면 `paras`의 첫 문단이 `frags`의 첫 조각이다.
    pub after: Option<usize>,
    /// 고칠 수 있는 조각들(`OdtMap::spans` 안의 자리, 문서 차례).
    pub frags: &'a [usize],
    pub paras: &'a [Para<'a>],
    /// 첫 문단이 첫 조각을 떠날 수 없다(문서의 첫 무리가 아니거나, 첫 조각 앞에 문단을 둘 수 없는 문서).
    pub pinned: bool,
    /// 조각마다 화면에서의 문단 모양. 비었으면 모른다.
    pub frames: &'a [Option<Frame>],
    /// 화면의 문단 모양마다 그 모양인 본문 조각의 스타일.
    pub models: &'a BTreeMap<Frame, Model>,
}

/// 화면의 문단 모양 `frames`마다 새 본문 문단이 이어받을 스타일. 쪽을 나누지 않는 조각의 것이 앞선다: 그 밖의 조각에서는 쪽 나눔을 뺀 스타일을 새로
/// 만들어야 한다.
pub(crate) fn models(map: &OdtMap, frags: &[usize], frames: &[Option<Frame>]) -> BTreeMap<Frame, Model> {
    let mut out = BTreeMap::new();
    let all = || frags.iter().zip(frames).filter_map(|(i, f)| Some(((*f)?, map.frag(*i).filter(|f| f.kind == FragKind::P && f.shown)?)));
    let flows = |f: &Frag| f.style.as_deref().is_none_or(|s| map.flowing_style(s) == s);
    for (frame, f) in all().filter(|(_, f)| flows(f)).chain(all().filter(|(_, f)| !flows(f))) {
        for (frame, whole) in [(frame, frame.1), ((frame.0, false), false)] {
            out.entry(frame).or_insert_with(|| Model { style: f.style.clone(), whole });
        }
    }
    out
}

/// 문단마다 자기 글이 나온 조각들(차례대로).
fn touched(run: &Run, bases: &[&str]) -> Vec<Vec<usize>> {
    // 조각이 하나면 옮겨 앉을 곳이 없다: 글을 맞춰 보지 않는다(글자를 칠 때마다 부른다).
    if bases.len() < 2 && run.after.is_none() {
        let same = |t: &str| bases.first().is_some_and(|b| *b == t && !b.is_empty());
        return run.paras.iter().map(|p| if same(p.0) { vec![0] } else { Vec::new() }).collect();
    }
    let old: Vec<Vec<char>> = bases.iter().map(|b| b.chars().collect()).collect();
    let texts: Vec<Vec<char>> = run.paras.iter().map(|p| p.0.chars().collect()).collect();
    let mut ends = Vec::with_capacity(old.len());
    for t in &old {
        ends.push(ends.last().copied().unwrap_or(0) + t.len());
    }
    let breaks = ends.split_last().map_or(&[][..], |(_, b)| b);
    align(&old.concat(), breaks, &texts, true)
        .iter()
        .zip(&texts)
        .map(|(c, t)| {
            let mut out: Vec<usize> = Vec::new();
            for k in &c.kept {
                let (a, b) = (ends.partition_point(|e| *e <= k.old), ends.partition_point(|e| *e < k.old + k.len));
                out.extend((a..=b).filter(|i| !old[*i].is_empty()));
            }
            out.dedup();
            if out.is_empty() {
                // 조각마다 따로 견준다. 같은 만큼 비슷하면 앞의 것이다.
                let mut best = 0;
                for (i, o) in old.iter().enumerate() {
                    let like = cut(o, t).len_kept();
                    if like > best {
                        (best, out) = (like, vec![i]);
                    }
                }
            }
            out
        })
        .collect()
}

/// 제목 문단마다 딸릴 제목 조각. `suits(j, i)`는 문단 `j`의 갈래와 모양이 조각 `i`의 것인가다. 앞 제목의 조각에서 나뉜 제목은 그 조각이고, 자기 글이 나온
/// 조각이 없으면(새로 썼다) 앞 제목 뒤의 첫 조각이다. 제목이 아니거나 딸릴 조각이 없으면 `None`.
fn homes(run: &Run, touched: &[Vec<usize>], suits: impl Fn(usize, usize) -> bool) -> Vec<Option<usize>> {
    let mut prev = run.pinned.then_some(0);
    let mut free = 0;
    let mut out = Vec::with_capacity(run.paras.len());
    for (j, p) in run.paras.iter().enumerate() {
        if !p.1.heading() || p.4.is_some() || p.5.is_some() {
            out.push(None);
            continue;
        }
        let mine = &touched[j];
        let next = prev.map_or(0, |c| c + 1);
        let same = prev.filter(|c| (j == 0 && run.pinned) || suits(j, *c));
        let own = || mine.iter().copied().find(|i| *i >= next.max(free) && suits(j, *i));
        let home = same.filter(|c| (j == 0 && run.pinned) || mine.contains(c)).or_else(own).or(same).or_else(|| (next..run.frags.len()).find(|i| suits(j, *i)));
        free = mine.last().map_or(free, |i| free.max(i + 1));
        prev = home.or(prev);
        out.push(home);
    }
    out
}

/// 무리를 고침으로 옮겨 `out`에 더하고, 문단마다 실제로 저장될 갈래를 준다. 적을 수 있는지는 `can_write`가 본다.
pub(crate) fn divide(map: &OdtMap, run: &Run, out: &mut OdtEdits) -> Vec<Rank> {
    let n = run.frags.len();
    let base = |i: usize| map.frag(run.frags[i]).map_or("", |f| f.plain_text.as_str());
    let level = |i: usize| map.frag(run.frags[i]).map_or(Rank::Body, Rank::of);
    // 조각의 글 그대로인가.
    let whole = |j: usize, i: usize| run.paras[j].0 == base(i) && !base(i).is_empty();
    let touched = touched(run, &(0..n).map(base).collect::<Vec<_>>());

    let mut levels = Vec::with_capacity(run.paras.len());
    // (앉은 조각, 그 조각에서 나온 문단들). 조각이 없으면 무리의 맨 앞에 더할 문단들이다.
    let mut seats: Vec<(Option<usize>, Vec<Para>)> = vec![(None, Vec::new())];
    // 앞 문단들의 글이 나온 조각은 여기 앞이다. 그 조각에 앉으면 앞 문단의 글이 제 서식을 잃는다.
    let mut free = 0;
    // 화면의 문단 모양이 그 조각의 것과 같은가. 어느 조각의 모양인지 모르면 가리지 않는다.
    let like = |j: usize, i: usize| run.paras[j].3.is_some() && run.frames.get(i).copied().flatten() == run.paras[j].3;
    let known: Vec<bool> = (0..run.paras.len()).map(|j| (0..n).any(|i| like(j, i)) || run.paras[j].3.is_some_and(|f| run.models.contains_key(&f))).collect();
    let suits = |j: usize, i: usize| level(i) == run.paras[j].1 && (!known[j] || like(j, i));
    // 본문은 어디에나 새로 적을 수 있지만 제목은 같은 수준의 제목 조각이 있어야 제목으로 남는다. 그래서 제목의 자리를 먼저 정하고 다른 문단은 그
    // 사이에만 앉는다: 제목 아래에서 앞으로 옮긴 글이 제 조각에 앉으면 제목이 갈 데가 없다.
    let homes = homes(run, &touched, suits);
    let mut roofs = homes.clone();
    for j in (1..roofs.len()).rev() {
        roofs[j - 1] = roofs[j - 1].or(roofs[j]);
    }
    let mut floor = 0;
    // 조각의 글과 모양을 그대로 지닌 마지막 문단.
    let last: HashMap<&str, usize> = run.paras.iter().enumerate().map(|(j, p)| (p.0, j)).collect();
    let kept_after = |i: usize, j: usize| last.get(base(i)).is_some_and(|k| *k > j && whole(*k, i) && suits(*k, i));
    for (j, &(text, want, inks, frame, object, given)) in run.paras.iter().enumerate() {
        let now = seats.last().and_then(|s| s.0);
        let mine = &touched[j];
        let (known, fits) = (known[j], |i: usize| !known[j] || like(j, i));
        let mut want = if want.heading() && !(now.unwrap_or(0)..n).any(|i| level(i) == want) { Rank::Body } else { want };
        let open = free.max(floor)..roofs[j].unwrap_or(n);
        let seat = if object.is_some() || given.is_some() {
            // 그림과 표, 그림이 빠진 문단은 조각의 자리를 잇지 않는다.
            None
        } else if j == 0 && run.pinned {
            Some(0)
        } else if want.heading() {
            homes[j].filter(|h| now.is_none_or(|c| *h > c))
        } else if now.is_some_and(|c| level(c) == want && fits(c) && (mine.contains(&c) || (known && !mine.iter().any(|i| *i > c && open.contains(i) && fits(*i) && level(*i) == want)))) {
            // 앞 문단의 조각에서 나뉜 것으로 적어야 화면의 문단 모양이 된다. 글자의 모양은 따로 적는다.
            None
        } else {
            let next = open.start.max(now.map_or(0, |c| c + 1))..open.end;
            // 첫 문단은 첫 조각에 앉는다. 그 글을 뒤 문단이 그대로 지녔으면(문서 맨 앞에서 Enter) 뒤 문단에 내준다. 화면의 문단 모양이 첫 조각의 것이
            // 아니면(첫 줄을 지워 뒤 문단이 올라온 뒤 새로 썼다) 새 문단으로 적는다: 첫 조각에 앉으면 지운 줄의 스타일이 저장본에 남는다.
            let first = j == 0
                && run.after.is_none()
                && n > 0
                && level(0) == want
                && fits(0)
                && !(1..run.paras.len()).any(|k| whole(k, 0) && run.paras[k].1 == want);
            // 자기 글이 나온 첫 조각.
            let mut ours = mine.iter().copied().filter(|i| next.contains(i));
            let own = ours.clone().find(|i| fits(*i) && level(*i) == want).or(ours.next().filter(|i| fits(*i) && mine.first() == Some(i)));
            own.filter(|i| level(*i) == want).or(first.then_some(0))
        };
        let past = mine.last().map_or(free, |i| free.max(i + 1));
        // 앉지 않은 문단은 뒤 문단이 그대로 지닌 조각을 지나치지 않는다.
        free = if seat.is_some() { past } else { (free..past).find(|i| kept_after(*i, j)).unwrap_or(past) };
        floor = homes[j].map_or(floor, |h| h + 1);
        if seat.is_some() {
            seats.push((seat, Vec::new()));
        }
        if let Some((at, paras)) = seats.last_mut() {
            // 조각에 앉은 문단은 그 조각의 태그를 이어받고, 뒤따르는 새 문단은 같은 수준의 제목이거나 본문이다.
            let here = at.map(level).unwrap_or_default();
            if seat.is_some() || (want.heading() && here != want) {
                want = if seat.is_some() { here } else { Rank::Body };
            }
            paras.push((text, want, inks, frame, object, given));
        }
        levels.push(want);
    }

    let model = |out: &mut OdtEdits, at: Seat, p: &Para| {
        if let Some(m) = p.5.or_else(|| run.models.get(&p.3?)) {
            out.models.insert(at, m.clone());
        }
    };
    let spot = |out: &mut OdtEdits, at: Seat, p: &Para| {
        if let Some(s) = p.1.spot().filter(|_| p.4.is_none()) {
            out.spots.insert(at, s);
        }
    };
    let object = |out: &mut OdtEdits, at: Seat, p: &Para| {
        if let Some(o) = p.4 {
            out.objects.insert(at, o.clone());
        }
    };
    let mut end = n;
    for (seat, paras) in seats.into_iter().rev() {
        let Some(s) = seat else {
            for p in &paras {
                note(out, Seat::Added(out.added.len()), p.2);
                model(out, Seat::Added(out.added.len()), p);
                object(out, Seat::Added(out.added.len()), p);
                spot(out, Seat::Added(out.added.len()), p);
                out.added.push((run.after, p.0.to_owned()));
            }
            out.removed.extend(&run.frags[..end]);
            break;
        };
        let frags = &run.frags[s..end];
        end = s;
        let kept = |i: usize, p: &Para| map.frag(run.frags[i]).is_some_and(|f| untouched(map, f, p.2));
        match (frags, paras.as_slice()) {
            ([_], [p]) if p.0 == base(s) && kept(s, p) => {}
            // 글 하나만 고친 것이면 한 토막 안의 고침만 받는다(`plan_frag`). 나뉘고 합쳐진 무리에서는 토막마다 다시 적는 길도 있다.
            ([f], [p]) if (n == 1 && run.paras.len() == 1) || p.0 == base(s) || can_edit(map, *f, p.0) => {
                note(out, Seat::Frag(*f), p.2);
                out.edited.push((*f, p.0.to_owned()));
            }
            ([f, rest @ ..], [p]) if p.0 == base(s) => {
                out.removed.extend(rest);
                if !kept(s, p) {
                    note(out, Seat::Frag(*f), p.2);
                    out.edited.push((*f, p.0.to_owned()));
                }
            }
            _ => {
                for (j, p) in paras.iter().enumerate() {
                    note(out, Seat::Group(out.regrouped.len(), j), p.2);
                    object(out, Seat::Group(out.regrouped.len(), j), p);
                    // 첫 문단은 조각의 태그를 그대로 쓴다.
                    if j > 0 {
                        spot(out, Seat::Group(out.regrouped.len(), j), p);
                    }
                    if j > 0 && !p.1.heading() && (p.3 != run.frames.get(s).copied().flatten() || level(s) != Rank::Body || p.5.is_some()) {
                        model(out, Seat::Group(out.regrouped.len(), j), p);
                    }
                }
                out.regrouped.push(Regroup {
                    frags: frags.to_vec(),
                    texts: paras.iter().map(|p| p.0.to_owned()).collect(),
                    heads: paras.iter().map(|p| p.1.heading()).collect(),
                });
            }
        }
    }
    levels
}

fn note(out: &mut OdtEdits, at: Seat, inks: &Inks) {
    if !inks.is_empty() {
        out.inks.insert(at, inks.clone());
    }
}
