//! 마크다운의 차례(`EditCmd::MakeToc`): 만들기와 새로 고치기를 여느 편집 명령으로 푼다. 명령이 한 요청이므로 되돌리기 한 번이다.
//!
//! - 차례는 제목으로 가는 링크만 든 겹 글머리표 목록(`- [제목 글](#이름)`)이다. 표시용 주석이나 쪽 번호는 없다.
//! - 깊이는 제목의 겹침으로 센다: 건너뛴 수준은 한 단계만 들어간다. 맨 앞의 제목이 하나뿐인 1수준이면 문서의 이름이라 뺀다. 이름이 없는
//!   제목(기호나 그림뿐)은 가리킬 수 없으므로 없는 것으로 센다. 더 깊이 물어도 세 수준까지 담는다(`DEPTH`).
//! - **있던 차례**는 글로 알아본다: 이어진 목록의 항목이 모두 `#…` 링크 하나뿐이고, 그 절반 이상이 지금 제목으로 간다. 글이 없는 항목은 저장되지 않으므로
//!   세지 않고, 새로 고치면 지우거나 다른 줄로 쓴다.
//! - 새로 고칠 때는 달라진 줄만 고친다. 줄은 제목의 것이다(`own`): 링크가 가는 제목, 아니면 글이 같은 제목, 아니면(제목의 이름이 바뀌었다) 연 때
//!   그 이름이던 제목이나 같은 자리의 제목. 링크의 설명(`"…"`)과 글자 모양은 그 제목을 따라가고, 이미 그 제목으로 가는 링크는 다시 쓰지 않는다. 설명이 있는 줄은 그 제목이
//!   문서에 있는 동안 남는다(세 수준보다 깊어지면 셋째 겹에). 이름이 같은 제목들은 하나만 달라져도 뒤의 이름(`#개요-1`)이 당겨지거나 밀리므로, 지금의 이름보다 그 링크가 가리키던 제목을
//!   먼저 찾는다(`aims`).
//! - 엔진에 넣기 전에 뒤의 모습으로 저장까지 해 보고 다시 읽어, 바라던 항목이 한 목록으로 있는지 본다(`Plan::holds`). 그렇게 적을 수 없으면 첫 줄만
//!   살려 새로 쓰고, 그래도 안 되면 목록을 통째로 새로 쓰고, 다 안 되면 거절한다.

use std::collections::{HashMap, HashSet};

use crate::engine::journal::Origin;
use crate::engine::{DocEngine, EngineError, ParaKind};
use crate::markdown::{has_title, link_address, link_tail, same_text, Block, FragKind, Mark, Rich, SourceMap};
use crate::protocol::{BlockKind, CharProps, EditCmd, ErrorCode, TextPos};

use super::md_blocks::{self, Row};
use super::md_links::{self, Heading, Names};
use super::source::{alike, ends, homes, unsupported, MdDoc, MdPara};

/// 담는 가장 깊은 수준이고, 묻지 않았을 때 담는 수준이다. 이보다 깊은 목록은 고칠 수 없다(`markdown::map`).
const DEPTH: u8 = 3;

/// 제목마다 차례의 깊이(1부터). 앞의 `skip`개는 0이다.
fn depths(heads: &[Heading], skip: usize) -> Vec<u8> {
    let mut open: Vec<u8> = Vec::new();
    let one = |(i, h): (usize, &Heading)| {
        if i < skip {
            return 0;
        }
        open.retain(|l| *l < h.level);
        open.push(h.level);
        open.len() as u8
    };
    heads.iter().enumerate().map(one).collect()
}

fn is_list(kind: ParaKind) -> bool {
    kind.list_depth().is_some()
}

/// 저장되지 않는 빈 문단.
fn unseen(row: &Row) -> bool {
    row.is_empty() && row.kind == ParaKind::Body
}

/// 원문의 목록 번호(기호가 바뀌면 다른 목록이다). 새 문단은 모른다.
fn list_of(md: &MdDoc, row: &Row) -> Option<u32> {
    match &row.origin {
        Origin::Orig { para, cell } if cell.is_empty() => md.map.block_list().get(*para as usize)?.list,
        _ => None,
    }
}

/// 있던 차례의 줄 하나.
struct Line {
    para: usize,
    /// 가리키는 이름(`%XX`를 푼 것).
    name: String,
    /// 링크 원문. 글이 없는 항목이면 비었다.
    tail: String,
}

impl Line {
    fn is_blank(&self) -> bool {
        self.tail.is_empty()
    }
}

/// 글 전체가 `#…` 링크 하나면 가리키는 이름과 링크 원문.
fn target(links: &[String], mut marks: impl Iterator<Item = Mark>) -> Option<(String, String)> {
    let n = marks.next().map(|m| m.link).filter(|n| *n > 0)?;
    if marks.any(|m| m.link != n) {
        return None;
    }
    let tail = links.get(usize::from(n) - 1)?;
    let address = link_address(tail)?;
    let name = address.strip_prefix('#')?;
    Some((crate::link::unescaped(name).unwrap_or_else(|| name.to_owned()), tail.clone()))
}

/// 항목이 `#…` 링크 하나뿐이거나 글이 없으면 그 줄.
fn line_of(links: &[String], para: usize, row: &Row) -> Option<Line> {
    if !matches!(row.kind, ParaKind::Item { ordered: false, .. }) || !row.free || row.holds() {
        return None;
    }
    let (name, tail) = if row.is_empty() { Default::default() } else { target(links, row.text.marks())? };
    Some(Line { para, name, tail })
}

/// 이어진 목록들(빈 문단은 건너뛴다). 맨 위 항목에서 글머리표·번호가 바뀌거나 원문의 목록이 바뀌면 다른 목록이다.
fn lists(md: &MdDoc, rows: &[Row]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    // 열린 목록의 (번호 목록인가, 원문 목록).
    let mut open: Option<(bool, Option<u32>)> = None;
    for (i, row) in rows.iter().enumerate() {
        if unseen(row) {
            continue;
        }
        if !is_list(row.kind) {
            open = None;
            continue;
        }
        let top = matches!(row.kind, ParaKind::Item { depth: 0, .. }).then(|| (matches!(row.kind, ParaKind::Item { ordered: true, .. }), list_of(md, row)));
        let joins = match (open, top) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some((o, a)), Some((p, b))) => o == p && (a.is_none() || b.is_none() || a == b),
        };
        match out.last_mut() {
            Some(list) if joins => list.push(i),
            _ => out.push(vec![i]),
        }
        // 새로 넣은 항목에 딸린 원래 항목도 어느 목록인지 안다.
        let known = open.filter(|_| joins).and_then(|o| o.1);
        open = Some(match top {
            Some((ordered, id)) => (ordered, id.or(known)),
            None => (open.is_some_and(|o| o.0), known.or_else(|| list_of(md, row))),
        });
    }
    out
}

/// 항목의 글. 줄 나눔은 빈칸으로 본다.
fn text_of(row: &Row) -> String {
    row.text.text.replace('\n', " ")
}

/// 있던 차례 하나와, 목록이 겹친 깊이(1부터).
struct Old {
    lines: Vec<Line>,
    depth: u8,
}

/// 있던 차례들. `skip`은 차례에 담지 않는 앞쪽 제목의 수다.
fn old_tocs(md: &MdDoc, rows: &[Row], heads: &[Heading], names: &Names, skip: usize) -> Vec<Old> {
    let links = md.links();
    let texts: HashSet<&str> = heads[skip..].iter().map(|h| h.label.as_str()).collect();
    let old = |paras: Vec<usize>| {
        let lines = paras.iter().map(|&p| line_of(&links, p, &rows[p])).collect::<Option<Vec<Line>>>()?;
        let hits = lines.iter().filter(|l| names.find(&l.name).is_some_and(|h| h >= skip) || texts.contains(text_of(&rows[l.para]).as_str())).count();
        // 제목의 이름이 바뀌어도 담던 깊이가 줄지 않게, 깊이는 목록의 모습에서도 읽는다.
        let filled = || lines.iter().filter(|l| !l.is_blank());
        let depth = filled().filter_map(|l| rows[l.para].kind.list_depth()).max().map_or(1, |d| d + 1);
        (hits > 0 && hits * 2 >= filled().count()).then_some(Old { lines, depth })
    };
    lists(md, rows).into_iter().filter_map(old).collect()
}

/// 이름과, 그 뒤에 붙은 번호(`개요-1`이면 `개요`와 1). 없으면 0이다.
fn numbered(name: &str) -> (&str, u32) {
    let parts = name.rsplit_once('-').filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit()));
    parts.and_then(|(stem, n)| Some((stem, n.parse().ok()?))).unwrap_or((name, 0))
}

/// 줄마다 링크가 가리키는 제목. 끊긴 줄이 연 그대로이면 연 때 그 이름이던 제목이다. 이름의 바탕이 같은 제목이 여럿이면 지금의 이름으로는 틀릴 수 있어 다음을 먼저 본다. `deep`은 제목마다의 깊이, `depth`는
/// 차례의 깊이, `asked`는 새로 고칠 깊이다.
/// 1. 연 그대로인 줄이고 바탕이 같은 줄이 그때 다 이어져 있었으면, 연 원문에서 그 이름이던 제목. 그 제목이 지워졌으면 없다.
/// 2. 아니면(다시 연 문서의 낡은 차례이거나 새로 고치며 적은 줄이다) 글이 같은 줄과 제목이 하나씩뿐이면 그것. 아니면 확실한 줄들 사이에 남은 줄과 제목의 수가
///    같을 때 차례대로.
///
/// 다 아니면 지금의 이름을 믿는다(링크와 설명을 옮기지 않는다).
fn aims(md: &MdDoc, rows: &[Row], lines: &[Line], heads: &[Heading], names: &Names, deep: &[u8], (depth, asked): (u8, u8)) -> Vec<Option<usize>> {
    let mut to: Vec<Option<usize>> = lines.iter().map(|l| names.find(&l.name)).collect();
    let texts: Vec<String> = lines.iter().map(|l| text_of(&rows[l.para])).collect();
    // 링크의 이름에서 번호를 뗀 바탕. 제목의 글이 `가-1`이면 그 이름은 번호가 없는 것이다.
    let base = |name: &str, text: &str| if name == md_links::slug(text) { name.to_owned() } else { numbered(name).0.to_owned() };
    let keys: Vec<String> = lines.iter().zip(&texts).map(|(l, t)| base(&l.name, t)).collect();
    let first = md_links::first_headings(md);
    let mut twins: HashSet<String> = HashSet::new();
    for heads in [&first[..], heads] {
        let mut seen = HashSet::new();
        twins.extend(heads.iter().map(|h| md_links::slug(&h.label)).filter(|b| !seen.insert(b.clone())));
    }
    let mut groups: HashMap<&str, Vec<usize>> = HashMap::new();
    for i in (0..lines.len()).filter(|i| !lines[*i].is_blank()) {
        groups.entry(&keys[i]).or_default().push(i);
    }
    // 글이 번호로 끝나는 제목(`개요 1`)의 이름은 이름이 같은 제목들의 번호와 섞인다.
    groups.retain(|key, group| group.len() > 1 || twins.contains(*key) || twins.contains(numbered(key).0));
    let mut cut: Vec<usize> = (0..lines.len()).filter(|i| to[*i].is_none() && !lines[*i].is_blank() && !groups.contains_key(keys[*i].as_str())).collect();
    if groups.is_empty() && cut.is_empty() {
        return to;
    }

    let homes = homes(md, &rows.iter().map(MdPara::from).collect::<Vec<_>>());
    let blocks = md.map.block_list();
    let was = |b: &Block| target(md.map.links(), b.runs.iter().map(|r| r.1)).map(|(name, tail)| (name, tail, b.rich().text.replace('\n', " ")));
    // 링크와 설명이 연 그대로인 줄이면 그때의 글. 새로 고치며 넣은 줄이 옛 줄과 같아 보일 수 있으므로 새 문단은 아니다.
    let kept = |i: usize| {
        let p = lines[i].para;
        let was = homes[p].filter(|_| rows[p].origin != Origin::New).and_then(|b| was(&blocks[b]));
        was.filter(|(_, tail, _)| *tail == lines[i].tail).map(|(_, _, text)| text)
    };
    let same = |i: usize| kept(i).is_some();
    let first_names = Names::new(&first);
    let now: HashMap<usize, usize> = heads.iter().enumerate().filter_map(|(h, x)| Some((homes[x.para as usize]?, h))).collect();
    let opened = |i: usize| first_names.find(&lines[i].name).and_then(|f| now.get(&(first[f].para as usize)).copied());
    // 이름이 바뀌어 끊긴 줄은 연 때의 제목으로. 그 이름을 물려받은 제목으로 가던 줄도 연 그대로이면 함께 제 제목으로 간다. 아니면 두고, 자리로 잇는
    // 데(`adopt`) 맡긴다.
    while let Some(i) = cut.pop() {
        let Some(h) = opened(i).filter(|_| same(i)) else { continue };
        match to.iter().position(|t| *t == Some(h)) {
            None => to[i] = Some(h),
            Some(k) if same(k) && opened(k).is_some_and(|own| own != h) => {
                (to[i], to[k]) = (Some(h), None);
                cut.push(k);
            }
            Some(_) => {}
        }
    }
    // 이 목록들에 있던 줄의 수와, 그때 낡은 줄이 있던 바탕: 링크가 끊겼거나, 글은 다른 제목과 같은데 링크가 가는 제목과는 다르다.
    let from: HashSet<u32> = lines.iter().filter_map(|l| blocks[homes[l.para]?].list).collect();
    let mut count = 0;
    let mut broken: HashSet<String> = HashSet::new();
    for b in blocks.iter().filter(|b| b.list.is_some_and(|l| from.contains(&l))) {
        count += 1;
        let stale = |(name, _, text): &(String, String, String)| first_names.find(name).is_none_or(|f| first[f].label != *text && first.iter().any(|h| h.label == *text));
        broken.extend(was(b).filter(stale).map(|(name, _, text)| base(&name, &text)));
    }
    let filled: Vec<usize> = (0..lines.len()).filter(|i| !lines[*i].is_blank()).collect();
    // 손을 댄 차례가 지금 문서와 딱 맞으면(물은 깊이까지 다 있으면) 이미 새로 고친 것이다. 그때 정한 것을 둔다.
    let intact = filled.len() == count && filled.iter().all(|i| kept(*i).as_ref() == Some(&texts[*i]));
    let right: Option<Vec<usize>> = filled.iter().map(|i| to[*i].filter(|h| heads[*h].label == texts[*i])).collect();
    let full = |v: &[usize]| (0..heads.len()).filter(|h| (1..=asked).contains(&deep[*h])).all(|h| v.binary_search(&h).is_ok());
    if !intact && right.is_some_and(|v| v.is_sorted_by(|a, b| a < b) && full(&v)) {
        return to;
    }

    let mut sure = vec![false; lines.len()];
    let mut loose = vec![false; lines.len()];
    for (key, group) in &groups {
        let number = |i: &usize| if lines[*i].name == *key { 0 } else { numbered(&lines[*i].name).1 };
        // 이름의 번호가 차례대로인가. 새로 고칠 때마다 이렇게 적힌다.
        let rises = group.windows(2).all(|w| number(&w[0]) < number(&w[1]));
        for &i in group {
            if !broken.contains(*key) && !broken.contains(numbered(key).0) && same(i) {
                (to[i], sure[i]) = (opened(i), true);
            } else {
                loose[i] = rises;
            }
        }
    }
    let only = |all: &mut dyn Iterator<Item = usize>| all.next().filter(|_| all.next().is_none());
    let held: HashSet<usize> = (0..lines.len()).filter(|i| sure[*i]).filter_map(|i| to[i]).collect();
    for i in (0..lines.len()).filter(|i| loose[*i]).collect::<Vec<_>>() {
        let line = only(&mut (0..lines.len()).filter(|k| !sure[*k] && texts[*k] == texts[i]));
        let head = only(&mut (0..heads.len()).filter(|h| !held.contains(h) && heads[*h].label == texts[i]));
        if let (Some(_), Some(h)) = (line, head) {
            (to[i], loose[i]) = (Some(h), false);
        }
    }
    let mut by: Vec<Option<usize>> = vec![None; heads.len()];
    for i in (0..lines.len()).filter(|i| !loose[*i]) {
        if let Some(h) = to[i] {
            by[h].get_or_insert(i);
        }
    }
    let firm = in_order(&by.iter().enumerate().filter_map(|(h, i)| Some(((*i)?, h, 1))).collect::<Vec<_>>(), lines.len());
    let (mut a, mut b) = (0, 0);
    let mut pairs: Vec<Vec<(usize, usize)>> = Vec::new();
    for (i, h) in firm.into_iter().chain([(lines.len(), heads.len())]) {
        let olds: Vec<usize> = (a..i).filter(|i| loose[*i] || (to[*i].is_none() && !sure[*i] && !lines[*i].is_blank())).collect();
        // 연 그대로인 줄은 연 뒤에 새로 온 제목의 것일 수 없다.
        let given = olds.iter().all(|i| same(*i));
        let news: Vec<usize> = (b..h).filter(|h| by[*h].is_none() && (1..=depth).contains(&deep[*h]) && !(given && homes[heads[*h].para as usize].is_none())).collect();
        // 글이 줄 하나와 같은 제목이 다른 글의 줄과 짝이 되면 어긋난 것이다.
        let fits = |(i, h): (&usize, &usize)| texts[*i] == heads[*h].label || !olds.iter().any(|i| texts[*i] == heads[*h].label);
        if olds.len() == news.len() && olds.iter().zip(&news).all(fits) {
            pairs.push(olds.into_iter().zip(news).collect());
        }
        (a, b) = (i + 1, h + 1);
    }
    // 링크가 가는 제목에 아무 줄도 남지 않게 되는 짝도 어긋난 것이다.
    let mut taken: HashSet<usize> = (0..heads.len()).filter(|h| by[*h].is_some()).chain(pairs.iter().flatten().map(|x| x.1)).collect();
    let (good, bad): (Vec<_>, Vec<_>) = pairs.into_iter().partition(|p| p.iter().all(|(i, h)| to[*i].is_none_or(|t| t == *h || taken.contains(&t))));
    for (_, h) in bad.iter().flatten() {
        taken.remove(h);
    }
    for (i, h) in good.into_iter().flatten().filter(|(i, _)| loose[*i]).collect::<Vec<_>>() {
        (to[i], loose[i]) = (Some(h), false);
    }
    // 다른 줄이 가져간 제목이면 그 이름은 밀린 것이다.
    for i in (0..lines.len()).filter(|i| loose[*i]) {
        to[i] = to[i].filter(|h| !taken.contains(h));
    }
    // 끊긴 줄의 설명은 글이 같고 설명이 없는 짝(뒤의 것 먼저)의 제목에라도 둔다: 어느 쪽이 남은 것인지 모를 때 글을 잃지 않는 쪽이다.
    for i in (0..lines.len()).filter(|i| loose[*i] && has_title(&lines[*i].tail)) {
        let plain = |k: &usize| loose[*k] && to[*k].is_some_and(|h| heads[h].label == texts[i]) && texts[*k] == texts[i] && !has_title(&lines[*k].tail);
        if let Some(k) = (0..lines.len()).rev().find(|k| to[i].is_none() && plain(k)) {
            to.swap(i, k);
        }
    }
    to
}

/// 제목마다 있던 차례의 어느 줄이 그 제목의 것인가: 링크가 가는 제목(`to`)이 먼저이고 글이 같은 제목이 다음이다. 한 제목으로 가는 줄이 여럿이면 설명이
/// 있는 줄이 앞선다. 문서에 있는 제목의 설명을 둘 곳이 없으면 `None`. 함께 주는 것은 제목이 사라진 줄들이다.
fn owners(rows: &[Row], lines: &[Line], heads: &[Heading], to: &[Option<usize>]) -> Option<(Vec<Option<usize>>, Vec<usize>)> {
    let mut own: Vec<Option<usize>> = vec![None; heads.len()];
    let told = |i: &usize| has_title(&lines[*i].tail);
    let (first, second): (Vec<usize>, Vec<usize>) = (0..lines.len()).partition(told);
    let order = || first.iter().chain(&second).copied();
    let mut left = Vec::new();
    for i in order() {
        match to[i] {
            Some(h) if own[h].is_none() => own[h] = Some(i),
            _ => left.push(i),
        }
    }
    let mut alike: HashMap<&str, Vec<usize>> = HashMap::new();
    for (h, head) in heads.iter().enumerate().rev().filter(|(h, _)| own[*h].is_none()) {
        alike.entry(&head.label).or_default().push(h);
    }
    let mut gone = Vec::new();
    for i in left {
        match alike.get_mut(text_of(&rows[lines[i].para]).as_str()).and_then(Vec::pop) {
            Some(h) => own[h] = Some(i),
            None if lines[i].is_blank() => {}
            None if to[i].is_none() => gone.push(i),
            None if told(&i) => return None,
            None => {}
        }
    }
    gone.sort_unstable();
    Some((own, gone))
}

fn at(para: usize, offset: u32) -> TextPos {
    TextPos { section: 0, para: para as u32, offset, cell: vec![] }
}

/// 차례에 놓일 줄 하나.
struct Entry {
    /// 1부터.
    depth: u8,
    head: usize,
    /// 이 제목의 것인 있던 줄.
    own: Option<usize>,
}

/// 줄 하나의 뒤 모습.
struct Want {
    depth: u8,
    text: Rich,
}

/// 글을 `text`로 바꾼다. 바뀌지 않은 앞뒤 글자의 모양은 그대로이고, 새 글자는 바뀐 글자의 모양이 하나이면 그것을 잇는다.
fn reworded(old: &Rich, text: &str) -> Rich {
    let (head, tail) = ends(&old.text, text);
    let marks: Vec<Mark> = old.marks().collect();
    let cut = &marks[head..marks.len() - tail];
    let near = || [head.checked_sub(1).map(|i| marks[i]), marks.get(marks.len() - tail).copied()].into_iter().flatten().collect::<Vec<_>>();
    let all = if cut.is_empty() { near() } else { cut.to_vec() };
    let same = all.first().filter(|m| all.iter().all(|x| x == *m)).copied().unwrap_or_default();
    let n = text.chars().count();
    let mark = |i: usize| if i < head { marks[i] } else if i >= n - tail { marks[marks.len() - (n - i)] } else { Mark { soft: false, ..same } };
    text.chars().enumerate().map(|(i, c)| (c, mark(i))).collect()
}

fn block_of(kind: ParaKind) -> Option<BlockKind> {
    match kind {
        ParaKind::Body => Some(BlockKind::Body),
        ParaKind::Item { depth, ordered: false } => Some(BlockKind::Nested(depth)),
        _ => None,
    }
}

/// 명령을 만들며 뒤의 문단 모습을 함께 만든다.
struct Plan<'a> {
    md: &'a MdDoc,
    rows: Vec<Row>,
    cmds: Vec<EditCmd>,
}

/// 문단 `p`(`row`)를 `want`로 고친다. 같은 것은 건드리지 않는다.
fn write(cmds: &mut Vec<EditCmd>, row: &mut Row, p: usize, want: &Want) {
    let mut run = |row: &mut Row, cmd: EditCmd, a: u32, b: u32| {
        md_blocks::act(&mut row.text, &mut row.blank, row.kind, &cmd, a, b);
        row.touched = true;
        cmds.push(cmd);
    };
    let depth = want.depth - 1;
    let kind = ParaKind::Item { depth, ordered: false };
    if row.kind != kind {
        row.kind = kind;
        run(row, EditCmd::SetBlockKind { start: at(p, 0), end: at(p, 0), block: BlockKind::Nested(depth) }, 0, 0);
    }
    if row.text.text != want.text.text {
        let (old, new) = (row.text.text.clone(), &want.text.text);
        let (head, tail) = ends(&old, new);
        let part = |s: &str| s.chars().skip(head).take(s.chars().count() - head - tail).collect::<String>();
        let (expect, text) = (part(&old), part(new));
        let (a, b) = (head as u32, row.text.len() - tail as u32);
        if a == b {
            run(row, EditCmd::InsertText { at: at(p, a), text }, a, a);
        } else {
            run(row, EditCmd::ReplaceRange { start: at(p, a), end: at(p, b), text, expect }, a, b);
        }
    }
    // 모양이 다른 구간마다. 새로 친 글은 이웃의 모양을 이으므로 모두 정해 준다.
    let mut from = 0;
    let looks: Vec<(Mark, Mark)> = row.text.marks().zip(want.text.marks()).map(|(a, b)| (a.look(), b.look())).collect();
    for part in looks.chunk_by(|a, b| a == b) {
        let to = from + part.len() as u32;
        let (now, m) = part[0];
        if now != m {
            let on = |v: u8| Some(v > 0);
            let props = CharProps { link: Some(m.link), bold: on(m.bold), italic: on(m.italic), strike: on(m.strike), code: on(m.code), ..CharProps::default() };
            run(row, EditCmd::FormatChars { start: at(p, from), end: at(p, to), props }, from, to);
        }
        from = to;
    }
}

impl<'a> Plan<'a> {
    fn new(md: &'a MdDoc, rows: &[Row]) -> Plan<'a> {
        Plan { md, rows: rows.to_vec(), cmds: Vec::new() }
    }

    /// 여기까지에서 다시 시작하는 것.
    fn again(&self) -> Plan<'a> {
        Plan { md: self.md, rows: self.rows.clone(), cmds: self.cmds.clone() }
    }

    fn len(&self, p: usize) -> u32 {
        self.rows[p].text.len()
    }

    /// 줄의 글 앞에서 친 Enter는 원래 문단의 자리를 빈 줄에 내주고 글을 새 문단으로 만든다. 그 글을 제자리로 올려야 받은 줄로 남는다.
    fn settle(&mut self, lines: &mut Vec<Line>, heads: &mut [Heading]) -> Result<(), EngineError> {
        for i in (0..lines.len()).rev() {
            let p = lines[i].para;
            while self.rows[p].is_empty() && self.rows[p].origin != Origin::New && lines.get(i + 1).is_some_and(|n| n.para == p + 1 && self.rows[p + 1].origin == Origin::New) {
                self.pull(p)?;
                lines.remove(i);
                lines[i..].iter_mut().for_each(|l| l.para -= 1);
                heads.iter_mut().filter(|h| h.para as usize > p).for_each(|h| h.para -= 1);
            }
        }
        Ok(())
    }

    fn write(&mut self, p: usize, want: &Want) {
        write(&mut self.cmds, &mut self.rows[p], p, want);
    }

    /// 문단 `p` 뒤(`None`이면 문서 맨 앞)에 줄들을 차례로 넣는다.
    fn insert(&mut self, p: Option<usize>, wants: &[Want]) {
        let mut new = Vec::with_capacity(wants.len());
        let mut add = |cmds: &mut Vec<EditCmd>, cut: TextPos, p: usize, from: &Row, want: &Want| {
            cmds.push(EditCmd::SplitParagraph { at: cut });
            let mut row = from.blank_after();
            write(cmds, &mut row, p, want);
            new.push(row);
        };
        match p {
            Some(p) => {
                let mut end = self.len(p);
                for (k, want) in wants.iter().enumerate() {
                    add(&mut self.cmds, at(p + k, end), p + k + 1, &self.rows[p], want);
                    end = want.text.len();
                }
                self.rows.splice(p + 1..p + 1, new);
            }
            // 맨 앞: 첫 문단 앞을 나눠 한 줄을 넣고, 나머지는 그 줄 뒤에.
            None => {
                let Some((want, rest)) = wants.split_first() else { return };
                add(&mut self.cmds, at(0, 0), 0, &self.rows[0], want);
                self.rows.splice(0..0, new);
                self.insert(Some(0), rest);
            }
        }
    }

    /// 줄 `p`를 지운다.
    fn remove(&mut self, p: usize) -> Result<(), EngineError> {
        if let Some(q) = p.checked_sub(1).filter(|q| !self.rows[*q].holds() || p + 1 == self.rows.len()) {
            self.cmds.push(EditCmd::DeleteRange { from: at(q, self.len(q)), to: at(p, self.len(p)) });
            self.rows.remove(p);
            return Ok(());
        }
        // 앞에 이을 문단이 없다.
        self.pull(p)
    }

    /// 줄 `p`를 지우며 뒤 문단의 글을 이 문단으로 올린다. 이 문단의 자리와 종류가 남으므로 종류를 맞춘다. 저장은 글과 종류가 그대로인 뒤 줄을 원래 조각으로
    /// 본다(`source::settle`).
    fn pull(&mut self, p: usize) -> Result<(), EngineError> {
        let next = self.rows.get(p + 1).filter(|n| !n.holds()).cloned().ok_or_else(unsupported)?;
        self.cmds.push(EditCmd::DeleteRange { from: at(p, 0), to: at(p + 1, 0) });
        self.rows.remove(p + 1);
        let row = &mut self.rows[p];
        (row.text, row.touched) = (next.text, true);
        if row.kind != next.kind {
            row.kind = next.kind;
            self.cmds.push(EditCmd::SetBlockKind { start: at(p, 0), end: at(p, 0), block: block_of(next.kind).ok_or_else(unsupported)? });
        }
        Ok(())
    }

    /// 있던 줄들 `old`를 `wants`로. `kept`(줄, 항목)는 제자리에서 고치는 짝으로 둘 다 차례대로다. 짝과 짝 사이의 줄은 차례로 다른 항목으로 고치고, 남는 것을
    /// 넣거나 지운다.
    fn mend(&mut self, old: &[usize], wants: &[Want], kept: &[(usize, usize)]) -> Result<(), EngineError> {
        let mut stops = kept.to_vec();
        stops.push((old.len(), wants.len()));
        // 뒤에서부터 고친다: 앞 문단의 번호가 그대로다.
        for k in (0..stops.len()).rev() {
            let (i, j) = stops[k];
            if i < old.len() {
                self.write(old[i], &wants[j]);
            }
            let (a, b) = k.checked_sub(1).map_or((0, 0), |k| (stops[k].0 + 1, stops[k].1 + 1));
            let (olds, news) = (&old[a..i], &wants[b..j]);
            let pairs = olds.len().min(news.len());
            if news.len() > pairs {
                // 앞 줄(고치는 것이나 제자리의 것) 뒤에, 없으면 첫 항목 앞 문단 뒤에.
                let after = (a + pairs).checked_sub(1).map(|i| old[i]).or_else(|| old[0].checked_sub(1));
                self.insert(after, &news[pairs..]);
            }
            for &p in olds[pairs..].iter().rev() {
                self.remove(p)?;
            }
            for x in (0..pairs).rev() {
                self.write(olds[x], &news[x]);
            }
        }
        Ok(())
    }

    /// 저장까지 해 보고 다시 읽어, 바라던 줄들이 다른 것이 섞이지 않은 한 목록으로 새로 있는가. `was`는 고치기 전을 같은 길로 읽은 것이고, `had`면 그 목록이
    /// 글이 없는 항목만 빼면 이미 그대로였다.
    fn holds(&self, was: &SourceMap, wants: &[Want], had: bool) -> bool {
        let links = self.md.links();
        md_blocks::try_save(self.md, &self.rows).is_some_and(|now| {
            let (before, after) = (found(was, wants, &links), found(&now, wants, &links));
            (after == before + 1 || (had && after > 0 && after == before)) && bare_marks(&now) <= bare_marks(was)
        })
    }
}

/// `wants` 그대로인 목록의 수.
fn found(map: &SourceMap, wants: &[Want], links: &[String]) -> usize {
    let texts: Vec<Rich> = wants.iter().map(|w| w.text.tidy()).collect();
    let is = |b: &Block, w: &Want, t: &Rich| {
        let bullet = matches!(&b.kind, FragKind::ListItemPara { marker } if !marker.starts_with(|c: char| c.is_ascii_digit()));
        bullet && b.depth == w.depth && same_text(&b.rich(), map.links(), t, links)
    };
    let lists = map.block_list().chunk_by(|a, b| a.list == b.list).filter(|l| l[0].list.is_some() && l.len() == wants.len());
    lists.filter(|l| l.iter().zip(wants).zip(&texts).all(|((b, w), t)| is(b, w, t))).count()
}

/// 기호만 있는 목록 줄의 수. 지운 항목의 기호를 남겨야 뒤가 살아나는 때가 있는데(`markdown::Keep`), 차례에는 그런 줄을 두지 않는다.
fn bare_marks(map: &SourceMap) -> usize {
    map.bytes().split(|b| matches!(b, b'\n' | b'\r')).filter(|l| matches!(l.trim_ascii(), b"-" | b"*" | b"+")).count()
}

/// 차례가 뒤바뀌지 않는 가장 무거운 짝들. `pairs`는 (줄, 항목, 무게)이고 항목의 차례다.
fn in_order(pairs: &[(usize, usize, u64)], lines: usize) -> Vec<(usize, usize)> {
    // 줄 번호의 앞부분마다 가장 무거운 사슬의 (무게, 끝 짝 + 1).
    let mut best = vec![(0u64, 0usize); lines + 1];
    let mut prev = vec![0; pairs.len()];
    for (k, (i, _, w)) in pairs.iter().enumerate() {
        let (mut top, mut x) = ((0, 0), *i);
        while x > 0 {
            top = top.max(best[x]);
            x &= x - 1;
        }
        prev[k] = top.1;
        let mut x = i + 1;
        while x <= lines {
            best[x] = best[x].max((top.0 + w, k + 1));
            x += 1 << x.trailing_zeros();
        }
    }
    let (mut top, mut x) = ((0, 0), lines);
    while x > 0 {
        top = top.max(best[x]);
        x &= x - 1;
    }
    let mut out = Vec::new();
    let mut k = top.1;
    while k > 0 {
        out.push((pairs[k - 1].0, pairs[k - 1].1));
        k = prev[k - 1];
    }
    out.reverse();
    out
}

/// 제목이 사라진 줄 `gone`을, 이름이 바뀐 것으로 보이는 제목에 잇는다: 제자리의 짝 사이에서 남은 줄과 남은 항목의 수가 같으면 차례대로, 다르면 글이 닮은 것만.
fn adopt(rows: &[Row], lines: &[Line], heads: &[Heading], gone: &[usize], entries: &mut [Entry], kept: &[(usize, usize)]) {
    let (mut a, mut b) = (0, 0);
    for (i, j) in kept.iter().copied().chain([(lines.len(), entries.len())]) {
        let olds = &gone[gone.partition_point(|g| *g < a)..gone.partition_point(|g| *g < i)];
        let news: Vec<usize> = (b..j).filter(|j| entries[*j].own.is_none()).collect();
        if olds.len() == news.len() {
            news.iter().zip(olds).for_each(|(j, i)| entries[*j].own = Some(*i));
        } else {
            let mut rest = &news[..];
            for old in olds {
                let text = text_of(&rows[lines[*old].para]);
                if let Some(n) = rest.iter().position(|j| alike(&text, &heads[entries[*j].head].label)) {
                    entries[rest[n]].own = Some(*old);
                    rest = &rest[n + 1..];
                }
            }
        }
        (a, b) = (i + 1, j + 1);
    }
}

/// 고침을 받은 뒤 커서를 둘 자리. 빈 글 넣기는 아무것도 바꾸지 않는다.
fn put_caret(pos: TextPos) -> EditCmd {
    EditCmd::InsertText { at: pos, text: String::new() }
}

/// `MakeToc` 하나를 푼다.
pub(super) fn expand(md: &MdDoc, engine: &DocEngine, caret: &TextPos, depth: Option<u8>, refresh: bool) -> Result<Vec<EditCmd>, EngineError> {
    crate::engine::toc_precheck(caret, depth, refresh)?;
    let rows = md_blocks::rows(md, engine);
    let count = rows.len();
    let p = caret.para as usize;
    if caret.section != 0 || p >= rows.len() {
        return Err(EngineError::bad_position());
    }
    let mut heads = md_links::headings(md, engine);
    heads.retain(|h| !h.slug.is_empty() && !h.label.is_empty());
    let names = Names::new(&heads);
    let title = heads.first().is_some_and(|h| h.level == 1) && heads.iter().filter(|h| h.level == 1).count() == 1;
    let mut skip = usize::from(title);
    let mut olds = old_tocs(md, &rows, &heads, &names, skip);
    let here = olds.iter().position(|o| caret.cell.is_empty() && o.lines.iter().any(|l| l.para == p));
    if here.is_none() && refresh && olds.is_empty() {
        return Err(EngineError::new(ErrorCode::NoToc, "차례로 보이는 목록이 없음"));
    }
    let mut old = here.or(refresh.then_some(0)).map(|i| olds.swap_remove(i));
    if old.is_none() && is_list(rows[p].kind) {
        return Err(EngineError::not_editable());
    }
    let below = old.as_ref().and_then(|o| o.lines.last()).is_some_and(|l| p > l.para);
    let mut start = Plan::new(md, &rows);
    if let Some(old) = &mut old {
        start.settle(&mut old.lines, &mut heads)?;
    }
    let (rows, old) = (start.rows.clone(), old.as_ref());
    let lines = old.map_or(&[][..], |o| &o.lines);
    let deepest = old.map_or(DEPTH, |o| o.depth);
    // 설명을 단 문서의 이름이 맨 바깥에 있으면 목록의 깊이가 제목의 깊이보다 하나 크다.
    let outer = skip == 1 && lines.iter().any(|l| has_title(&l.tail) && names.find(&l.name) == Some(0));
    let asked = depth.unwrap_or(deepest - u8::from(outer)).clamp(1, DEPTH - u8::from(outer));
    let to = aims(md, &rows, lines, &heads, &names, &depths(&heads, skip), (deepest, asked));
    let (own, gone) = owners(&rows, lines, &heads, &to).ok_or_else(unsupported)?;
    let told = |h: usize| own[h].is_some_and(|i| has_title(&lines[i].tail));
    // 설명을 달아 담은 문서의 이름은 계속 담는다.
    let named = skip == 1 && told(0);
    skip -= usize::from(named);
    let deep = depths(&heads, skip);
    let limit = match (depth, old) {
        (Some(d), _) => d.saturating_add(u8::from(named)).min(DEPTH),
        (None, None) => DEPTH,
        // 담던 줄은 제목의 겹침이 바뀌어 깊어져도 담고, 문서의 이름만 담지는 않는다.
        (None, Some(o)) => own.iter().zip(&deep).filter(|(o, _)| o.is_some()).map(|(_, d)| *d).max().unwrap_or(0).max(o.depth).max(1 + u8::from(named)).min(DEPTH),
    };
    let mut takes: Vec<bool> = deep.iter().map(|d| (1..=limit).contains(d)).collect();
    // 설명이 있는 줄은 더 깊어도 바깥 줄과 함께 남는다.
    for h in (skip..heads.len()).filter(|h| told(*h)) {
        let (mut at, mut d) = (h, deep[h]);
        takes[at] = true;
        while d > 1 {
            at = (0..at).rev().find(|k| deep[*k] == d - 1).unwrap_or(at);
            d -= 1;
            takes[at] |= d <= DEPTH;
        }
    }
    let mut entries: Vec<Entry> = (skip..heads.len()).filter(|h| takes[*h]).map(|h| Entry { depth: deep[h].min(DEPTH), head: h, own: own[h] }).collect();
    if entries.is_empty() {
        return Err(EngineError::new(ErrorCode::NoHeadings, "제목이 없음"));
    }
    let Some(_) = old else { return lay(md, rows, p, &wants(md, &[], &[], &heads, &names, &entries)?) };

    let before = |entries: &[Entry], same: &dyn Fn(usize, usize) -> bool| {
        // 그대로인 줄을 하나라도 더 남기는 쪽이 앞선다.
        let weigh = |(j, e): (usize, &Entry)| e.own.map(|i| (i, j, 1 + if same(i, j) { entries.len() as u64 } else { 0 }));
        in_order(&entries.iter().enumerate().filter_map(weigh).collect::<Vec<_>>(), lines.len())
    };
    let kept = before(&entries, &|_, _| false);
    adopt(&rows, lines, &heads, &gone, &mut entries, &kept);
    let wants = wants(md, &rows, lines, &heads, &names, &entries)?;
    let item = |d: u8| ParaKind::Item { depth: d - 1, ordered: false };
    let same = |i: usize, j: usize| {
        let row = &rows[lines[i].para];
        row.kind == item(wants[j].depth) && row.text.same_look(&wants[j].text)
    };
    let filled: Vec<usize> = (0..lines.len()).filter(|i| !lines[*i].is_blank()).collect();
    let had = filled.len() == wants.len() && filled.iter().enumerate().all(|(j, i)| same(*i, j));
    let mut kept = before(&entries, &same);
    let paras: Vec<usize> = lines.iter().map(|l| l.para).collect();
    let (first, last) = (paras[0], paras[paras.len() - 1]);
    // 바로 위가 다른 글머리표 목록이면 그 바로 뒤의 새 줄은 그 목록에 붙는다(첫 줄 앞에 넣은 것도, 첫 줄을 지워 맨 앞이 된 것도): 받은 첫 줄을 새 첫
    // 줄로 고치고 나머지를 그 뒤에 둔다.
    let fresh = |i: usize| rows[paras[i]].origin == Origin::New;
    if kept.first().is_some_and(|&(i, j)| if i == 0 { j > 0 } else { fresh(i) && !fresh(0) }) && below_bullets(&rows, first) {
        kept.remove(0);
    }
    let mut plan = start.again();
    plan.mend(&paras, &wants, &kept)?;
    if plan.cmds.is_empty() {
        return Ok(vec![put_caret(caret.clone())]);
    }
    let was = md_blocks::try_save(md, &rows).ok_or_else(unsupported)?;
    if !plan.holds(&was, &wants, had) {
        // 남긴 줄의 들여쓰기 따위가 맞지 않거나, 넣은 줄만 남아 이웃 목록의 기호를 이었다: 받은 첫 줄만 고쳐 쓰고 나머지는 그 목록의 꼴로 새로 넣는다.
        plan = start.again();
        let keep = (0..paras.len()).find(|i| !fresh(*i)).unwrap_or(0);
        let at = paras[keep] - keep;
        paras.iter().rev().filter(|p| **p != paras[keep]).try_for_each(|&p| plan.remove(p))?;
        plan.insert(Some(at), &wants[1..]);
        plan.write(at, &wants[0]);
        if !plan.holds(&was, &wants, had) {
            // 새 목록을 뒤에 넣고 옛 줄을 지운다.
            plan = start.again();
            plan.insert(Some(last), &wants);
            paras.iter().rev().try_for_each(|&p| plan.remove(p))?;
            if !plan.holds(&was, &wants, had) {
                return Err(unsupported());
            }
        }
    }
    let mut to = caret.clone();
    if below {
        to.para = (p + plan.rows.len() - count) as u32;
    } else if caret.cell.is_empty() && p >= first {
        to = at(first, 0);
    }
    plan.cmds.push(put_caret(to));
    Ok(plan.cmds)
}

/// 문단 `p` 바로 위(빈 문단은 건너뛴다)가 글머리표 목록인가.
fn below_bullets(rows: &[Row], p: usize) -> bool {
    let above = rows[..p].iter().rev().filter(|r| !unseen(r)).map(|r| r.kind).take_while(|k| is_list(*k));
    above.map(|k| matches!(k, ParaKind::Item { depth: 0, .. }).then_some(k)).find_map(|k| k).is_some_and(|k| k == ParaKind::Item { depth: 0, ordered: false })
}

/// 항목마다의 뒤 모습. 있던 줄의 글이 제목과 같으면 그대로 두고, 그 제목으로 가는 링크도 그대로 둔다.
fn wants(md: &MdDoc, rows: &[Row], lines: &[Line], heads: &[Heading], names: &Names, entries: &[Entry]) -> Result<Vec<Want>, EngineError> {
    let one = |e: &Entry| {
        let head = &heads[e.head];
        let own = e.own.map(|i| (&lines[i], &rows[lines[i].para]));
        let text = match own {
            Some((_, row)) if text_of(row) == head.label => row.text.clone(),
            Some((_, row)) => reworded(&row.text, &head.label),
            None => Rich::from(head.label.as_str()),
        };
        let tail = match own {
            Some((line, _)) if names.find(&line.name) == Some(e.head) => line.tail.clone(),
            own => link_tail(&format!("#{}", head.slug), own.map_or("", |o| &o.0.tail)).ok_or_else(unsupported)?,
        };
        let link = md.link_number(tail).ok_or_else(unsupported)?;
        let text = text.chars().map(|(c, m)| (c, Mark { link, ..m })).collect();
        Ok(Want { depth: e.depth, text })
    };
    entries.iter().map(one).collect()
}

/// 새 차례를 커서 문단 `p`의 뒤에(빈 문단이면 그 자리에) 넣는다.
fn lay(md: &MdDoc, rows: Vec<Row>, p: usize, wants: &[Want]) -> Result<Vec<EditCmd>, EngineError> {
    let here = rows[p].is_empty() && rows[p].free;
    if !here && !rows[p].open() {
        return Err(EngineError::part_locked(0, p as u32));
    }
    // 글머리표 목록 바로 옆에 두면 다시 읽을 때 한 목록이 되어 차례를 알아볼 수 없다.
    let joins = |r: &&Row| is_list(r.kind) && !matches!(r.kind, ParaKind::Item { depth: 0, ordered: true });
    let before = rows[..p + usize::from(!here)].iter().rev().find(|r| !unseen(r));
    let after = rows[p + 1..].iter().find(|r| !unseen(r));
    if before.iter().chain(&after).any(joins) {
        return Err(EngineError::not_editable());
    }
    let mut plan = Plan::new(md, &rows);
    let end = if here {
        plan.write(p, &wants[0]);
        plan.insert(Some(p), &wants[1..]);
        p + wants.len()
    } else {
        plan.insert(Some(p), wants);
        p + wants.len() + 1
    };
    let was = md_blocks::try_save(md, &rows).ok_or_else(unsupported)?;
    if !plan.holds(&was, wants, false) {
        return Err(unsupported());
    }
    let caret = if end < plan.rows.len() { at(end, 0) } else { at(end - 1, plan.len(end - 1)) };
    plan.cmds.push(put_caret(caret));
    Ok(plan.cmds)
}
