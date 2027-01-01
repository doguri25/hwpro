//! HWPX 머리(`Contents/header.xml`) 덧붙이기 병합(M3d T6, 조사 C3, 스파이크 `format_spike.rs` `hx_delta`·`hx_augment`·
//! `fix_prefixes`).
//!
//! 모양을 바꾸면 rhwp는 새 글자 모양·문단 모양·글꼴을 표 **끝에** 덧붙인다. R1 머리가 R0'와 다르면 `augment_header`가
//! O 머리에 그 덧붙은 요소만 끼운 O'를 만든다. 규칙:
//! 1. 표(요소 이름, 글꼴은 `font#{언어}`)마다 O·R0'의 `id` 열이 같다. R0'→R1은 "같음" 또는 "끝에 덧붙기"이고,
//!    표 밖은 수 속성(`itemCnt`·`fontCnt`)만 빼고 같다. 덧붙은 표는 `allow` 안에 있다. 아니면 거절(까닭 글).
//! 2. 덧붙은 요소마다 R0' 같은 표에서 가장 가까운 요소(속성·자식 차이가 가장 적은 것, 같으면 앞의 것)를 기준으로 고른다.
//!    O의 같은 자리 요소 글을 복사하고, 기준→R1 사이 바뀐 것(속성, 같은 길의 자식 속성, 더하거나 빠진 자식)만 고치고
//!    `id`를 새 것으로 둔다. rhwp가 O와 다르게 쓰는 표현(`shadeColor="none"` → `#FFFFFFFF` 등)은 그래서 O 것이 남는다.
//!    자식의 길은 (이름, 같은 이름 가운데 순번)이다. 바뀐 자식이 O 요소에 없으면 거절한다. 글자 모양의 밑줄·취소선·외곽선·
//!    그림자(`DRAWN`)만은 R1의 자식을 통째로 제 차례에 끼운다: 한/글은 그리지 않는 것을 아예 적지 않기도 하고, 없다는 것은
//!    그리지 않는다는 뜻뿐이다. 다른 자식(장평, 여백 따위)은 rhwp가 채운 기본값이 받은 파일의 뜻과 같은지 모르므로 만들지 않는다.
//!    탭(`tabPr`)은 베끼지 않고 R1 것을 통째로 적는다: 속성 둘과 탭 자리뿐이라 rhwp가 모르는 것이 없고, O에는 탭 자리가 없는 빈 꼴만
//!    있기 쉽다.
//!    문단 모양(`paraPr`)에 바로 든 여백의 값을 O가 `hc`가 아닌 접두어로 적었으면 한/글과 rhwp는 그 값을 읽지 않는다. 그런 여백은 바뀌지
//!    않았으면 그대로 베끼고, 바뀌었으면 R1의 여백을 통째로 `hc`로 적는다([`Differ::margin`]).
//! 3. O 머리 글에서 그 표 마지막 요소 바로 뒤에 끼우고 수 속성을 올린다. R1 조각의 접두어는 O의 같은 URI 접두어로 바꾼다.
//!    나머지 바이트는 O 그대로다.
//! 4. 덧붙은 요소 가운데 R1이 쓰는 마지막 것까지만 넣는다(뒤에서 이어져 쓰이지 않는 것은 뺀다). 가운데 쓰이지 않는
//!    것은 번호를 지키려고 넣는다. 쓰임: `charPr`·`paraPr`·`borderFill`은 R1 본문과 머리의 참조, 글꼴은 남는 `charPr`의
//!    `fontRef`, 탭은 남는 `paraPr`의 `tabPrIDRef`. 그 밖의 허용 표는 모두 넣는다. `borderFill`(M3e 표 칸 배경·테두리)은 배경을 두 번 바꾸면 가운데 것이
//!    쓰이지 않는 구멍이 흔하다. 쓰이지 않는 정의는 보이는 것을 바꾸지 않으므로 쓰이는 가장 큰 번호까지 모두 넣는다.
//!
//! 바깥 바이트를 읽으므로 색인 대신 `get`을 쓰고 패닉하지 않는다.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::hwpx::{attr_spans, local, prefix, read_header, root_namespaces, scan_tags, Tag, TagKind, NS_CORE};

/// 머리 정보 표(접두어 없는 요소 이름)와 그 담는 요소. 글꼴은 `fontface`마다 따로(`font#{언어}`).
const TABLES: &[(&str, &str)] = &[
    ("borderFill", "borderFills"),
    ("charPr", "charProperties"),
    ("tabPr", "tabProperties"),
    ("numbering", "numberings"),
    ("bullet", "bullets"),
    ("paraPr", "paraProperties"),
    ("style", "styles"),
    ("memoPr", "memoProperties"),
];

/// `charPr`의 `fontRef` 속성 → fontface `lang`.
const FONT_LANGS: &[(&str, &str)] = &[
    ("hangul", "HANGUL"),
    ("latin", "LATIN"),
    ("hanja", "HANJA"),
    ("japanese", "JAPANESE"),
    ("other", "OTHER"),
    ("symbol", "SYMBOL"),
    ("user", "USER"),
];

/// 글자 모양(`charPr`)의 자식 가운데 O에 없어도 새로 끼울 수 있는 것.
const DRAWN: &[&str] = &["underline", "strikeout", "outline", "shadow"];

/// 문단 여백의 값이 읽히는 접두어. 한/글과 rhwp는 이름공간이 아니라 이 글자를 본다.
const MARGIN_PREFIX: &str = "hc";

/// 까닭 글이 붙은 거절.
pub type Why = String;

/// `augment_header`의 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Augmented {
    /// O' 머리 글(덧붙일 것이 없으면 O 그대로).
    pub header: String,
    /// 넣은 요소: (표, 개수), 표 이름 차례.
    pub appended: Vec<(String, u32)>,
}

// ---- 요소 나무 ----

struct El {
    tag: Tag,
    /// 요소 끝(빈 꼴이면 태그 끝, 아니면 닫는 태그 끝).
    end: usize,
    children: Vec<usize>,
}

struct Doc<'a> {
    x: &'a str,
    els: Vec<El>,
}

impl<'a> Doc<'a> {
    fn parse(x: &'a str) -> Result<Doc<'a>, Why> {
        let tags = scan_tags(x).map_err(|e| format!("XML: {e}"))?;
        let mut els: Vec<El> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        for t in tags {
            match t.kind {
                TagKind::Open | TagKind::Empty => {
                    let i = els.len();
                    els.push(El { tag: t, end: t.end, children: Vec::new() });
                    if let Some(&p) = stack.last() {
                        if let Some(pe) = els.get_mut(p) {
                            pe.children.push(i);
                        }
                    }
                    if t.kind == TagKind::Open {
                        stack.push(i);
                    }
                }
                TagKind::Close => {
                    let i = stack.pop().ok_or("XML: 짝 없는 닫는 태그")?;
                    let el = els.get_mut(i).ok_or("XML: 요소")?;
                    if el.tag.name(x) != t.name(x) {
                        return Err("XML: 닫는 태그 이름이 다름".into());
                    }
                    el.end = t.end;
                }
            }
        }
        if !stack.is_empty() {
            return Err("XML: 닫히지 않은 요소".into());
        }
        Ok(Doc { x, els })
    }

    fn el(&self, i: usize) -> &El {
        // `i`는 늘 `parse`가 만든 번호다.
        &self.els[i]
    }

    fn name(&self, i: usize) -> &'a str {
        local(self.el(i).tag.name(self.x))
    }

    fn span(&self, i: usize) -> Range<usize> {
        self.el(i).tag.start..self.el(i).end
    }

    fn text(&self, i: usize) -> &'a str {
        self.x.get(self.span(i)).unwrap_or("")
    }

    fn empty_form(&self, i: usize) -> bool {
        self.el(i).tag.kind == TagKind::Empty
    }

    /// 속성: 접두어 없는 이름 → (원래 이름, 값 범위, 이름 범위).
    fn attrs(&self, i: usize) -> BTreeMap<&'a str, (&'a str, Range<usize>, Range<usize>)> {
        attr_spans(self.x, &self.el(i).tag)
            .into_iter()
            .filter_map(|(n, v)| {
                let full = self.x.get(n.clone())?;
                Some((local(full), (full, v, n)))
            })
            .collect()
    }

    fn attr(&self, i: usize, name: &str) -> Option<&'a str> {
        self.attrs(i).get(name).and_then(|(_, v, _)| self.x.get(v.clone()))
    }

    /// 자식 순번마다 길 열쇠(이름, 같은 이름 가운데 순번).
    fn child_keys(&self, i: usize) -> Vec<((&'a str, usize), usize)> {
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        self.el(i)
            .children
            .iter()
            .map(|&c| {
                let n = self.name(c);
                let k = seen.entry(n).or_default();
                let key = (n, *k);
                *k += 1;
                (key, c)
            })
            .collect()
    }

    /// 자식 태그 사이의 빈칸 아닌 글(차례대로, 다듬어서).
    fn own_text(&self, i: usize) -> String {
        let el = self.el(i);
        if el.tag.kind == TagKind::Empty {
            return String::new();
        }
        let mut out = String::new();
        let mut at = el.tag.end;
        let close_start = self.x.get(..el.end).and_then(|s| s.rfind("</")).unwrap_or(el.end);
        for &c in el.children.iter().chain(std::iter::once(&usize::MAX)) {
            let next = if c == usize::MAX { close_start } else { self.el(c).tag.start };
            if let Some(s) = self.x.get(at..next) {
                let s = s.trim();
                if !s.is_empty() {
                    out.push_str(s);
                    out.push('\u{1}');
                }
            }
            if c != usize::MAX {
                at = self.el(c).end;
            }
        }
        out
    }

    fn subtree_size(&self, i: usize) -> usize {
        1 + self.el(i).children.iter().map(|&c| self.subtree_size(c)).sum::<usize>()
    }

    /// 이름이 `name`인 모든 요소(문서 차례).
    fn all(&self, name: &str) -> impl Iterator<Item = usize> + '_ {
        let name = name.to_string();
        (0..self.els.len()).filter(move |&i| self.name(i) == name)
    }
}

// ---- 표 ----

struct Table {
    container: Option<usize>,
    items: Vec<usize>,
}

fn tables(d: &Doc<'_>) -> Result<BTreeMap<String, Table>, Why> {
    let mut out = BTreeMap::new();
    for (k, ff) in d.all("fontface").enumerate() {
        let key = format!("font#{}", d.attr(ff, "lang").map_or_else(|| k.to_string(), str::to_string));
        let items = d.el(ff).children.iter().copied().filter(|&c| d.name(c) == "font").collect();
        if out.insert(key.clone(), Table { container: Some(ff), items }).is_some() {
            return Err(format!("{key} 겹침"));
        }
    }
    for (t, cont) in TABLES {
        let c = d.all(cont).next();
        let items = c.map_or_else(Vec::new, |c| d.el(c).children.iter().copied().filter(|&i| d.name(i) == *t).collect());
        out.insert((*t).to_string(), Table { container: c, items });
    }
    Ok(out)
}

fn base_name(key: &str) -> &str {
    key.split('#').next().unwrap_or(key)
}

fn ids(d: &Doc<'_>, t: &Table) -> Vec<Option<String>> {
    t.items.iter().map(|&i| d.attr(i, "id").map(str::to_string)).collect()
}

/// 표 요소를 빼고 수 속성 값을 가린 나머지(표 밖 견주기).
fn rest(d: &Doc<'_>, t: &BTreeMap<String, Table>) -> String {
    let mut cut: Vec<Range<usize>> = t.values().flat_map(|v| v.items.iter().map(|&i| d.span(i))).collect();
    cut.sort_by_key(|r| r.start);
    let mut s = String::with_capacity(d.x.len());
    let mut at = 0;
    for r in cut {
        if r.start < at {
            continue;
        }
        s.push_str(d.x.get(at..r.start).unwrap_or(""));
        at = r.end;
    }
    s.push_str(d.x.get(at..).unwrap_or(""));
    mask_counts(&s)
}

fn mask_counts(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let p = match (rest.find(" itemCnt=\""), rest.find(" fontCnt=\"")) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => break,
        };
        let q = p + 10;
        out.push_str(rest.get(..q).unwrap_or(""));
        let e = rest.get(q..).and_then(|r| r.find('"')).map_or(rest.len(), |k| q + k);
        out.push('#');
        rest = rest.get(e..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

fn count_attr(key: &str) -> &'static str {
    if key.starts_with("font#") {
        "fontCnt"
    } else {
        "itemCnt"
    }
}

fn count_of(d: &Doc<'_>, key: &str, t: &Table) -> Option<usize> {
    t.container.and_then(|c| d.attr(c, count_attr(key))).and_then(|v| v.parse().ok())
}

/// R0'→R1 머리 정보: 표마다 덧붙은 R1 요소 번호. "같음"이면 빈 지도.
fn delta(
    r0: &Doc<'_>,
    t0: &BTreeMap<String, Table>,
    r1: &Doc<'_>,
    t1: &BTreeMap<String, Table>,
) -> Result<BTreeMap<String, Vec<usize>>, Why> {
    if !t0.keys().eq(t1.keys()) {
        return Err("표 구성 다름".into());
    }
    let mut added = BTreeMap::new();
    for (name, a) in t0 {
        let b = t1.get(name).ok_or("표 구성 다름")?;
        if b.items.len() < a.items.len() {
            return Err(format!("{name} 줄어듦"));
        }
        if a.items.iter().zip(&b.items).any(|(&i, &j)| r0.text(i) != r1.text(j)) {
            return Err(format!("{name} 있던 요소 바뀜"));
        }
        let new = b.items.get(a.items.len()..).unwrap_or(&[]).to_vec();
        // 수 속성은 덧붙은 만큼만 늘어야 한다.
        if let (Some(c0), Some(c1)) = (count_of(r0, name, a), count_of(r1, name, b)) {
            if c1 != c0 + new.len() {
                return Err(format!("{name} 수 속성"));
            }
        }
        if !new.is_empty() {
            added.insert(name.clone(), new);
        }
    }
    if rest(r0, t0) != rest(r1, t1) {
        return Err("표 밖 다름".into());
    }
    Ok(added)
}

// ---- 접두어 ----

/// R1 접두어 → O 접두어(같은 URI). O에 없는 URI의 접두어는 지도에 없다.
fn prefix_map(o: &str, r1: &str) -> Result<BTreeMap<String, String>, Why> {
    let on = root_namespaces(o).map_err(|e| format!("O 이름공간: {e}"))?;
    let rn = root_namespaces(r1).map_err(|e| format!("R1 이름공간: {e}"))?;
    Ok(rn
        .iter()
        .filter_map(|(p, uri)| {
            let q = if on.get(p) == Some(uri) { Some(p.clone()) } else { on.iter().find(|(_, u)| *u == uri).map(|(q, _)| q.clone()) };
            q.map(|q| (p.clone(), q))
        })
        .collect())
}

fn fix_name(name: &str, pmap: &BTreeMap<String, String>) -> Result<String, Why> {
    match name.split_once(':') {
        None => Ok(name.to_string()),
        Some(("xml", _)) => Ok(name.to_string()),
        Some((p, l)) => pmap.get(p).map(|q| format!("{q}:{l}")).ok_or_else(|| format!("O에 접두어 {p}의 이름공간이 없음")),
    }
}

/// R1 조각의 요소·속성 접두어를 O 것으로 바꾼다. 이름공간 선언이 있으면 거절.
fn fix_fragment(frag: &str, pmap: &BTreeMap<String, String>) -> Result<String, Why> {
    let tags = scan_tags(frag).map_err(|e| format!("XML: {e}"))?;
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for t in &tags {
        let n = t.name(frag);
        let f = fix_name(n, pmap)?;
        if f != n {
            edits.push((t.name.0..t.name.1, f));
        }
        for (nr, _) in attr_spans(frag, t) {
            let an = frag.get(nr.clone()).unwrap_or("");
            if an == "xmlns" || an.starts_with("xmlns:") {
                return Err("조각 안 이름공간 선언".into());
            }
            let f = fix_name(an, pmap)?;
            if f != an {
                edits.push((nr, f));
            }
        }
    }
    apply_edits(frag, 0, edits)
}

// ---- 고치기 ----

/// `x[base..]`에 고침들(절대 자리)을 입힌 글. 겹치면 거절. 같은 자리 끼우기는 넣은 차례대로.
fn apply_edits(x: &str, base: usize, mut edits: Vec<(Range<usize>, String)>) -> Result<String, Why> {
    let mut idx: Vec<usize> = (0..edits.len()).collect();
    idx.sort_by_key(|&i| (edits[i].0.start, edits[i].0.end, i));
    let mut out = String::with_capacity(x.len() + 64);
    let mut at = base;
    for i in idx {
        let (r, s) = std::mem::take(&mut edits[i]);
        if r.start < at {
            return Err("고칠 곳이 겹침".into());
        }
        out.push_str(x.get(at..r.start).ok_or("고칠 자리")?);
        out.push_str(&s);
        at = r.end;
    }
    out.push_str(x.get(at..).ok_or("고칠 자리")?);
    Ok(out)
}

/// 기준(R0') 요소 → 새(R1) 요소 차이를 O 요소에 입히는 일.
struct Differ<'d, 'a> {
    b: &'d Doc<'a>,
    n: &'d Doc<'a>,
    o: &'d Doc<'a>,
    pmap: &'d BTreeMap<String, String>,
    /// O의 뿌리에서 접두어 `hc`가 가리키는 것.
    hc: Option<&'d str>,
    /// O 글 기준 고침. `None`이면 값만 센다.
    edits: Option<Vec<(Range<usize>, String)>>,
}

impl Differ<'_, '_> {
    fn push(&mut self, r: Range<usize>, s: String) {
        if let Some(e) = self.edits.as_mut() {
            e.push((r, s));
        }
    }

    fn applying(&self) -> bool {
        self.edits.is_some()
    }

    /// R1의 자식 `nk[pos]`를 O 요소 `oi`에 제 차례(R1에서 앞선 자식의 바로 뒤, 없으면 뒤따르는 자식의 앞)로 끼운다. `ok`는 O에
    /// 있는 자식, `after`는 앞선 자식의 끝. O의 자식이 R1과 차례가 다르면 끼울 자리를 모르므로 거절한다.
    fn plant(
        &mut self,
        oi: usize,
        nk: &[((&str, usize), usize)],
        pos: usize,
        ok: &BTreeMap<(&str, usize), usize>,
        after: Option<usize>,
    ) -> Result<(), Why> {
        let o = self.o;
        let ((name, _), nc) = nk.get(pos).ok_or("자식 자리")?;
        if DRAWN.contains(name) && !nk.iter().filter_map(|(k, _)| ok.get(k)).is_sorted() {
            return Err(format!("자식 차례({name})"));
        }
        let at = match after {
            Some(e) => e,
            None => match nk.iter().skip(pos + 1).find_map(|(k, _)| ok.get(k)) {
                Some(&c) => o.el(c).tag.start,
                None if !o.empty_form(oi) => o.el(oi).tag.end,
                None => return Err(format!("{} 빈 꼴 요소에 자식", o.name(oi))),
            },
        };
        let frag = fix_fragment(self.n.text(*nc), self.pmap)?;
        self.push(at..at, frag);
        Ok(())
    }

    /// O의 여백 `oc`에, 읽히지 않는 접두어로 적은 값이 있는가. 접두어가 없는 것은 읽힌다.
    fn unread(&self, oc: usize) -> bool {
        let o = self.o;
        o.el(oc).children.iter().any(|&c| prefix(o.el(c).tag.name(o.x)).is_some_and(|p| p != MARGIN_PREFIX))
    }

    /// R1의 여백 `nc`를 읽히는 접두어로 적은 글. O의 뿌리에 그 접두어가 없으면 여백의 태그에 선언한다: 받은 뿌리는 고치지 않는다.
    fn margin(&self, nc: usize) -> Result<String, Why> {
        let n = self.n;
        if n.el(nc).children.iter().any(|&c| prefix(n.el(c).tag.name(n.x)) != Some(MARGIN_PREFIX)) {
            return Err("여백의 접두어".into());
        }
        let mut pmap = self.pmap.clone();
        pmap.insert(MARGIN_PREFIX.into(), MARGIN_PREFIX.into());
        let mut frag = fix_fragment(n.text(nc), &pmap)?;
        match self.hc {
            Some(NS_CORE) => {}
            Some(_) => return Err("여백의 접두어가 다른 것을 가리킴".into()),
            None => {
                let at = scan_tags(&frag).ok().and_then(|t| Some(t.first()?.name.1)).ok_or("여백")?;
                frag.insert_str(at, &format!(" xmlns:{MARGIN_PREFIX}=\"{NS_CORE}\""));
            }
        }
        Ok(frag)
    }

    /// 차이 수. 고치는 중이면 O 요소 `oi`에 입힌다(`oi`가 없는데 차이가 있으면 거절).
    fn diff(&mut self, bi: usize, ni: usize, oi: Option<usize>, root: bool) -> Result<usize, Why> {
        let (b, n, o) = (self.b, self.n, self.o);
        if b.own_text(bi) != n.own_text(ni) {
            return Err(format!("{} 글 다름", n.name(ni)));
        }
        let mut cost = 0usize;
        let (ba, na) = (b.attrs(bi), n.attrs(ni));
        let oa = oi.map(|i| o.attrs(i)).unwrap_or_default();
        for (k, (nf, nv, _)) in &na {
            if root && *k == "id" {
                continue;
            }
            let nval = n.x.get(nv.clone()).unwrap_or("");
            if ba.get(k).and_then(|(_, v, _)| b.x.get(v.clone())) == Some(nval) {
                continue;
            }
            // rhwp는 음영 없음을 `#FFFFFFFF`로 쓴다. 한/글이 쓰는 말로 적는다(다시 열면 같은 값이다).
            let nval = if root && n.name(ni) == "charPr" && *k == "shadeColor" && nval == "#FFFFFFFF" { "none" } else { nval };
            cost += 1;
            if !self.applying() {
                continue;
            }
            let oi = oi.ok_or("자식 모양")?;
            if nval.contains('"') {
                return Err("속성 값에 따옴표".into());
            }
            match oa.get(k) {
                Some((_, ov, _)) => self.push(ov.clone(), nval.to_string()),
                None => {
                    let t = &o.el(oi).tag;
                    let at = if t.kind == TagKind::Empty { t.end.saturating_sub(2) } else { t.end.saturating_sub(1) };
                    let name = fix_name(nf, self.pmap)?;
                    self.push(at..at, format!(" {name}=\"{nval}\""));
                }
            }
        }
        for k in ba.keys() {
            if (root && *k == "id") || na.contains_key(k) {
                continue;
            }
            cost += 1;
            if let (true, Some((_, ov, on))) = (self.applying(), oa.get(k)) {
                // 이름 앞 빈칸부터 닫는 따옴표까지.
                let ws = o.x.get(..on.start).map_or(on.start, |s| s.trim_end().len());
                self.push(ws..ov.end + 1, String::new());
            }
        }
        // 자식: (이름, 순번)으로 짝짓는다.
        let bk: BTreeMap<_, usize> = b.child_keys(bi).into_iter().collect();
        let ok: BTreeMap<_, usize> = oi.map(|i| o.child_keys(i).into_iter().collect()).unwrap_or_default();
        let nk = n.child_keys(ni);
        let mut last_o_end: Option<usize> = None;
        for (pos, (key, nc)) in nk.iter().enumerate() {
            match bk.get(key) {
                Some(&bc) => {
                    let oc = ok.get(key).copied();
                    let unread = root && n.name(ni) == "paraPr" && key.0 == "margin" && oc.is_some_and(|oc| self.unread(oc));
                    let c = if self.applying() && (oc.is_none() || unread) {
                        let mut probe = Differ { b, n, o, pmap: self.pmap, hc: self.hc, edits: None };
                        let c = probe.diff(bc, *nc, None, false)?;
                        if c > 0 {
                            match (oi, oc) {
                                (_, Some(oc)) => {
                                    let margin = self.margin(*nc)?;
                                    self.push(o.span(oc), margin);
                                }
                                // O에 없는 자식: 차이가 없거나, 글자 모양의 그리기 자식이어야 한다.
                                (Some(oi), None) if root && n.name(ni) == "charPr" && DRAWN.contains(&key.0) => {
                                    self.plant(oi, &nk, pos, &ok, last_o_end)?;
                                }
                                _ => return Err(format!("자식 모양({})", key.0)),
                            }
                        }
                        c
                    } else {
                        self.diff(bc, *nc, oc, false)?
                    };
                    cost += c;
                    if let Some(oc) = oc {
                        last_o_end = Some(o.el(oc).end);
                    }
                }
                None => {
                    cost += n.subtree_size(*nc);
                    if !self.applying() {
                        continue;
                    }
                    self.plant(oi.ok_or("자식 모양")?, &nk, pos, &ok, last_o_end)?;
                }
            }
        }
        let nkeys: BTreeSet<_> = nk.iter().map(|(k, _)| *k).collect();
        for (key, _) in b.child_keys(bi) {
            if nkeys.contains(&key) {
                continue;
            }
            cost += 1;
            if let (true, Some(&oc)) = (self.applying(), ok.get(&key)) {
                self.push(o.span(oc), String::new());
            }
        }
        Ok(cost)
    }
}

// ---- 쓰임 ----

/// 머리 정보 참조 속성 → 표.
const REFS: &[(&str, &str)] =
    &[("charPrIDRef", "charPr"), ("paraPrIDRef", "paraPr"), ("borderFillIDRef", "borderFill")];

/// R1 머리 안에서 `charPr`·`paraPr`·`borderFill`을 가리키는 값(스타일, 글자 모양의 테두리 등).
fn header_internal_refs(d: &Doc<'_>, used: &mut BTreeMap<String, BTreeSet<String>>) {
    for i in 0..d.els.len() {
        for (k, (_, v, _)) in d.attrs(i) {
            if let Some((_, t)) = REFS.iter().find(|(a, _)| *a == k) {
                used.entry((*t).to_string()).or_default().insert(d.x.get(v).unwrap_or("").to_string());
            }
        }
    }
}

/// 덧붙은 요소 가운데 넣을 수(쓰이는 마지막 것까지).
fn keep_len(r1: &Doc<'_>, new: &[usize], used: Option<&BTreeSet<String>>) -> usize {
    let Some(used) = used else { return 0 };
    new.iter().rposition(|&i| r1.attr(i, "id").is_some_and(|id| used.contains(id))).map_or(0, |p| p + 1)
}

// ---- 공개 ----

/// O 머리 `o`, R0' 머리 `r0`, R1 머리 `r1`로 O'를 만든다. `used`는 R1 본문(구역 XML 전부)이 쓰는 머리 참조
/// (표 이름 → 번호들, `charPr`·`paraPr`·`borderFill`을 본다). `allow`는 덧붙기를 받는 표(`HEADER_APPEND`).
pub fn augment_header(
    o: &str,
    r0: &str,
    r1: &str,
    used: &BTreeMap<&str, BTreeSet<String>>,
    allow: &[&str],
) -> Result<Augmented, Why> {
    let (od, d0, d1) = (Doc::parse(o)?, Doc::parse(r0)?, Doc::parse(r1)?);
    let (to, t0, t1) = (tables(&od)?, tables(&d0)?, tables(&d1)?);
    let added = if r0 == r1 { BTreeMap::new() } else { delta(&d0, &t0, &d1, &t1)? };
    if r0 != r1 && added.is_empty() {
        return Err("수 속성만 다름".into());
    }
    if let Some(name) = added.keys().find(|k| !allow.contains(&base_name(k))) {
        return Err(format!("{} 덧붙음(허용 밖)", base_name(name)));
    }
    if !to.keys().eq(t0.keys()) {
        return Err("O·R0' 표 구성 다름".into());
    }
    for (name, a) in &to {
        let b = t0.get(name).ok_or("O·R0' 표 구성 다름")?;
        if ids(&od, a) != ids(&d0, b) {
            return Err(format!("O·R0' 번호 다름({})", base_name(name)));
        }
    }

    // 넣을 수: charPr·paraPr·borderFill은 쓰임, 글꼴은 남는 charPr의 fontRef, 탭은 남는 paraPr의 tabPrIDRef, 그 밖은 모두.
    let mut used_all: BTreeMap<String, BTreeSet<String>> =
        used.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect();
    header_internal_refs(&d1, &mut used_all);
    let mut keep: BTreeMap<String, usize> = BTreeMap::new();
    for t in ["charPr", "paraPr", "borderFill"] {
        if let Some(new) = added.get(t) {
            keep.insert(t.to_string(), keep_len(&d1, new, used_all.get(t)));
        }
    }
    let char_items = t1.get("charPr").map(|t| t.items.as_slice()).unwrap_or(&[]);
    let char_live = char_items.len() - added.get("charPr").map_or(0, |v| v.len() - keep.get("charPr").copied().unwrap_or(0));
    let mut fonts: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for &c in char_items.get(..char_live).unwrap_or(&[]) {
        for &fr in d1.el(c).children.iter().filter(|&&f| d1.name(f) == "fontRef") {
            for (attr, lang) in FONT_LANGS {
                if let Some(v) = d1.attr(fr, attr) {
                    fonts.entry(format!("font#{lang}")).or_default().insert(v.to_string());
                }
            }
        }
    }
    if let Some(new) = added.get("tabPr") {
        let paras = t1.get("paraPr").map(|t| t.items.as_slice()).unwrap_or(&[]);
        let live = paras.len() - added.get("paraPr").map_or(0, |v| v.len() - keep.get("paraPr").copied().unwrap_or(0));
        let tabs: BTreeSet<String> =
            paras.get(..live).unwrap_or(&[]).iter().filter_map(|&p| d1.attr(p, "tabPrIDRef").map(str::to_string)).collect();
        keep.insert("tabPr".to_string(), keep_len(&d1, new, Some(&tabs)));
    }
    for (name, new) in &added {
        if !keep.contains_key(name) {
            let n = if name.starts_with("font#") { keep_len(&d1, new, fonts.get(name)) } else { new.len() };
            keep.insert(name.clone(), n);
        }
    }

    let pmap = prefix_map(o, r1)?;
    let o_ns = root_namespaces(o).map_err(|e| format!("O 이름공간: {e}"))?;
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut appended = Vec::new();
    for (name, new) in &added {
        let k = keep.get(name).copied().unwrap_or(0);
        if k == 0 {
            continue;
        }
        let (a, b) = (to.get(name).ok_or("표")?, t0.get(name).ok_or("표")?);
        let o_ids: BTreeSet<String> = ids(&od, a).into_iter().flatten().collect();
        let mut pieces = String::new();
        for &ni in new.iter().take(k) {
            let id = d1.attr(ni, "id").ok_or_else(|| format!("{name} 새 요소에 id 없음"))?;
            if o_ids.contains(id) {
                return Err(format!("{name} 새 id {id}가 O에 있음"));
            }
            if d1.attrs(ni).contains_key("binaryItemIDRef") {
                return Err(format!("{name} 새 요소가 묶음 항목을 가리킴"));
            }
            if name == "tabPr" {
                pieces.push_str(&fix_fragment(d1.text(ni), &pmap)?);
                continue;
            }
            // 가장 가까운 기준(차이 수가 가장 적은 것, 같으면 앞의 것).
            let mut best: Option<(usize, usize)> = None;
            for (pos, &bi) in b.items.iter().enumerate() {
                let mut c = Differ { b: &d0, n: &d1, o: &od, pmap: &pmap, hc: None, edits: None };
                if let Ok(cost) = c.diff(bi, ni, None, true) {
                    if best.is_none_or(|(_, bc)| cost < bc) {
                        best = Some((pos, cost));
                    }
                }
            }
            let (pos, _) = best.ok_or_else(|| format!("{name} 기준 요소 없음"))?;
            let (bi, oi) = (*b.items.get(pos).ok_or("기준")?, *a.items.get(pos).ok_or("기준")?);
            let mut c = Differ { b: &d0, n: &d1, o: &od, pmap: &pmap, hc: o_ns.get(MARGIN_PREFIX).map(String::as_str), edits: Some(Vec::new()) };
            c.diff(bi, ni, Some(oi), true)?;
            let mut el_edits = c.edits.unwrap_or_default();
            let (_, idv, _) = od.attrs(oi).get("id").cloned().ok_or("O 요소에 id 없음")?;
            el_edits.push((idv, id.to_string()));
            let span = od.span(oi);
            let text = od.x.get(..span.end).ok_or("O 요소")?;
            pieces.push_str(&apply_edits(text, span.start, el_edits)?);
        }
        // 끼울 자리: O 표 마지막 요소 뒤, 없으면 담는 요소 여는 태그 뒤.
        let cont = a.container.ok_or_else(|| format!("O에 {name} 담는 요소 없음"))?;
        let at = match a.items.last() {
            Some(&l) => od.el(l).end,
            None if !od.empty_form(cont) => od.el(cont).tag.end,
            None => return Err(format!("O {name} 담는 요소가 빈 꼴")),
        };
        edits.push((at..at, pieces));
        if let Some((_, v, _)) = od.attrs(cont).get(count_attr(name)).cloned() {
            let old: usize = od.x.get(v.clone()).and_then(|s| s.parse().ok()).ok_or("수 속성 값")?;
            if old != a.items.len() {
                return Err(format!("{name} 수 속성이 요소 수와 다름"));
            }
            edits.push((v, (old + k).to_string()));
        }
        appended.push((name.clone(), k as u32));
    }
    let header = if edits.is_empty() { o.to_string() } else { apply_edits(o, 0, edits)? };
    Ok(Augmented { header, appended })
}

/// hwpx 문서에 새 글꼴을 넣어도 저장이 받는가: O·R0' 머리의 fontface 구성(언어)과 언어마다 글꼴 `id` 열이 같고,
/// 일곱 언어가 다 있으며 O fontface가 빈 꼴이 아니다. rhwp는 새 글꼴을 일곱 언어 칸마다 넣으므로 빈 언어 칸이 있으면
/// R1에 fontface가 새로 생겨 머리 병합이 거절한다(`tests/format_save_hwpx.rs` `new_font_table_shape_probe`).
/// 읽지 못하면 거짓.
pub fn font_addable(orig: &[u8], r0: &[u8]) -> bool {
    let (Ok(o), Ok(r)) = (read_header(orig), read_header(r0)) else { return false };
    let (Ok(od), Ok(rd)) = (Doc::parse(&o), Doc::parse(&r)) else { return false };
    let (Ok(to), Ok(tr)) = (tables(&od), tables(&rd)) else { return false };
    let fo: Vec<&String> = to.keys().filter(|k| k.starts_with("font#")).collect();
    let fr: Vec<&String> = tr.keys().filter(|k| k.starts_with("font#")).collect();
    fo == fr
        && FONT_LANGS.iter().all(|(_, l)| to.contains_key(&format!("font#{l}")))
        && fo.iter().all(|k| match (to.get(*k), tr.get(*k)) {
            (Some(a), Some(b)) => {
                a.container.is_some_and(|c| !od.empty_form(c)) && !a.items.is_empty() && ids(&od, a) == ids(&rd, b)
            }
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = r#"xmlns:hh="http://www.hancom.co.kr/hwpml/2011/head" xmlns:hc="http://www.hancom.co.kr/hwpml/2011/core""#;

    fn head(ns: &str, body: &str) -> String {
        format!(r#"<?xml version="1.0"?><hh:head {ns}><hh:refList>{body}</hh:refList></hh:head>"#)
    }

    fn chars(items: &[&str]) -> String {
        format!(r#"<hh:charProperties itemCnt="{}">{}</hh:charProperties>"#, items.len(), items.concat())
    }

    fn used(t: &'static str, v: &[&str]) -> BTreeMap<&'static str, BTreeSet<String>> {
        BTreeMap::from([(t, v.iter().map(|s| s.to_string()).collect())])
    }

    const ALLOW: &[&str] = &["charPr", "paraPr", "font"];

    const O0: &str = r#"<hh:charPr id="0" height="1000" shadeColor="none"><hh:fontRef hangul="0"/><hh:underline type="NONE" shape="3D"/></hh:charPr>"#;
    const R0: &str = r##"<hh:charPr id="0" height="1000" shadeColor="#FFFFFFFF"><hh:fontRef hangul="0"/><hh:underline type="NONE" shape="SOLID"/></hh:charPr>"##;
    const R1: &str = r##"<hh:charPr id="1" height="1000" shadeColor="#FFFFFFFF"><hh:fontRef hangul="0"/><hh:bold/><hh:underline type="NONE" shape="SOLID"/></hh:charPr>"##;

    #[test]
    fn appended_charpr_copies_o_base_and_changes_only_diff() {
        let o = head(NS, &chars(&[O0]));
        let r0 = head(NS, &chars(&[R0]));
        let r1 = head(NS, &chars(&[R0, R1]));
        let a = augment_header(&o, &r0, &r1, &used("charPr", &["1"]), ALLOW).unwrap();
        let want = r#"<hh:charPr id="1" height="1000" shadeColor="none"><hh:fontRef hangul="0"/><hh:bold/><hh:underline type="NONE" shape="3D"/></hh:charPr>"#;
        assert_eq!(a.header, head(NS, &chars(&[O0, want])));
        assert_eq!(a.appended, vec![("charPr".to_string(), 1)]);
    }

    #[test]
    fn attr_change_add_remove_and_child_removed() {
        let o0 = r##"<hh:charPr id="0" height="1000" textColor="#000000" x="1"><hh:italic/><hh:fontRef hangul="0"/></hh:charPr>"##;
        let r0 = r##"<hh:charPr id="0" height="1000" textColor="#000000" x="1"><hh:italic/><hh:fontRef hangul="0"/></hh:charPr>"##;
        let r1 = r##"<hh:charPr id="1" height="2000" textColor="#000000" y="2"><hh:fontRef hangul="0" latin="3"/></hh:charPr>"##;
        let o = head(NS, &chars(&[o0]));
        let a = augment_header(&o, &head(NS, &chars(&[r0])), &head(NS, &chars(&[r0, r1])), &used("charPr", &["1"]), ALLOW)
            .unwrap();
        let want = r##"<hh:charPr id="1" height="2000" textColor="#000000" y="2"><hh:fontRef hangul="0" latin="3"/></hh:charPr>"##;
        assert_eq!(a.header, head(NS, &chars(&[o0, want])));
    }

    /// 새 글자 모양의 지운 음영은 한/글의 말(`none`)로 적는다. 받은 요소와 바뀌지 않은 값은 그대로다.
    #[test]
    fn a_cleared_shade_is_written_as_none() {
        let shaded = |s: &str, c: &str| s.replace("\"none\"", &format!("\"{c}\"")).replace("#FFFFFFFF", c);
        for (new, want) in [("#FFFFFFFF", "none"), ("#D9D9D9", "#D9D9D9")] {
            let (o, r0) = (shaded(O0, "#FFFF00"), shaded(R0, "#FFFF00"));
            let r1 = head(NS, &chars(&[&r0, &shaded(R1, new)]));
            let a = augment_header(&head(NS, &chars(&[&o])), &head(NS, &chars(&[&r0])), &r1, &used("charPr", &["1"]), ALLOW).unwrap();
            assert!(a.header.contains(&o), "{}", a.header);
            assert!(a.header.contains(&format!("id=\"1\" height=\"1000\" shadeColor=\"{want}\"")), "{}", a.header);
        }
    }

    #[test]
    fn closest_base_chosen() {
        let a0 = r#"<hh:charPr id="0" height="1000"><hh:fontRef hangul="0"/></hh:charPr>"#;
        let a1 = r#"<hh:charPr id="1" height="2000"><hh:fontRef hangul="1"/><hh:italic/></hh:charPr>"#;
        let o1 = r#"<hh:charPr id="1" height="2000" o="yes"><hh:fontRef hangul="1"/><hh:italic/></hh:charPr>"#;
        let n = r#"<hh:charPr id="2" height="2000"><hh:fontRef hangul="1"/><hh:italic/><hh:bold/></hh:charPr>"#;
        let o = head(NS, &chars(&[a0, o1]));
        let a = augment_header(&o, &head(NS, &chars(&[a0, a1])), &head(NS, &chars(&[a0, a1, n])), &used("charPr", &["2"]), ALLOW)
            .unwrap();
        assert!(a.header.contains(r#"<hh:charPr id="2" height="2000" o="yes"><hh:fontRef hangul="1"/><hh:italic/><hh:bold/></hh:charPr>"#), "{}", a.header);
    }

    #[test]
    fn prefix_follows_o() {
        let ons = r#"xmlns:ns0="http://www.hancom.co.kr/hwpml/2011/head""#;
        let o0 = r#"<ns0:charPr id="0" height="1000"><ns0:fontRef hangul="0"/></ns0:charPr>"#;
        let o = format!(
            r#"<?xml version="1.0"?><ns0:head {ons}><ns0:refList><ns0:charProperties itemCnt="1">{o0}</ns0:charProperties></ns0:refList></ns0:head>"#
        );
        let r0 = r#"<hh:charPr id="0" height="1000"><hh:fontRef hangul="0"/></hh:charPr>"#;
        let r1 = r#"<hh:charPr id="1" height="1000"><hh:fontRef hangul="0"/><hh:bold/></hh:charPr>"#;
        let a = augment_header(&o, &head(NS, &chars(&[r0])), &head(NS, &chars(&[r0, r1])), &used("charPr", &["1"]), ALLOW)
            .unwrap();
        assert!(
            a.header.contains(r#"<ns0:charProperties itemCnt="2"><ns0:charPr id="0" height="1000"><ns0:fontRef hangul="0"/></ns0:charPr><ns0:charPr id="1" height="1000"><ns0:fontRef hangul="0"/><ns0:bold/></ns0:charPr></ns0:charProperties>"#),
            "{}",
            a.header
        );
    }

    #[test]
    fn table_shape_change_refused() {
        let bf = |ids: &[u32]| {
            let items: String = ids.iter().map(|i| format!(r#"<hh:borderFill id="{i}"/>"#)).collect();
            format!(r#"<hh:borderFills itemCnt="{}">{items}</hh:borderFills>"#, ids.len())
        };
        let r0 = head(NS, &format!("{}{}", bf(&[1]), chars(&[R0])));
        let r1 = head(NS, &format!("{}{}", bf(&[1, 2]), chars(&[R0])));
        let err = augment_header(&r0, &r0, &r1, &BTreeMap::new(), ALLOW).unwrap_err();
        assert!(err.contains("borderFill"), "{err}");
        // 새 표(fontface 언어)가 생김.
        let r1 = head(NS, &format!(r#"<hh:fontfaces itemCnt="1"><hh:fontface lang="HANGUL" fontCnt="1"><hh:font id="0" face="가"/></hh:fontface></hh:fontfaces>{}"#, chars(&[R0])));
        assert_eq!(augment_header(&r0, &r0, &r1, &BTreeMap::new(), ALLOW).unwrap_err(), "표 구성 다름");
    }

    #[test]
    fn changed_existing_element_refused() {
        let r0 = head(NS, &chars(&[R0]));
        let r1 = head(NS, &chars(&[&R0.replace("1000", "1100"), R1]));
        let err = augment_header(&r0, &r0, &r1, &used("charPr", &["1"]), ALLOW).unwrap_err();
        assert!(err.contains("있던 요소 바뀜"), "{err}");
        // 표 밖이 바뀜.
        let r1 = head(NS, &format!("<hh:x/>{}", chars(&[R0, R1])));
        assert_eq!(augment_header(&r0, &r0, &r1, &used("charPr", &["1"]), ALLOW).unwrap_err(), "표 밖 다름");
        // O·R0' 번호 다름.
        let o = head(NS, &chars(&[&R0.replace("id=\"0\"", "id=\"5\"")]));
        let r1 = head(NS, &chars(&[R0, R1]));
        assert!(augment_header(&o, &r0, &r1, &used("charPr", &["1"]), ALLOW).unwrap_err().contains("번호 다름"));
        // 기준에 있던 자식이 O에 없는데 그 자식이 바뀜.
        let o = head(NS, &chars(&[r#"<hh:charPr id="0" height="1000" shadeColor="none"></hh:charPr>"#]));
        let r1 = head(NS, &chars(&[R0, &R1.replace(r#"<hh:fontRef hangul="0"/>"#, r#"<hh:fontRef hangul="1"/>"#)]));
        assert!(augment_header(&o, &r0, &r1, &used("charPr", &["1"]), ALLOW).unwrap_err().contains("자식 모양"));
    }

    /// 받은 파일의 글자 모양에 그리기 자식이 없으면, 켠 것만 정해진 차례로 끼운다.
    #[test]
    fn a_missing_drawn_child_is_planted_in_order() {
        const KIDS: [(&str, &str, &str); 4] = [
            ("underline", r#"<hh:underline type="NONE"/>"#, r#"<hh:underline type="BOTTOM"/>"#),
            ("strikeout", r#"<hh:strikeout shape="NONE"/>"#, r#"<hh:strikeout shape="SOLID"/>"#),
            ("outline", r#"<hh:outline type="NONE"/>"#, r#"<hh:outline type="SOLID"/>"#),
            ("shadow", r#"<hh:shadow type="NONE"/>"#, r#"<hh:shadow type="DROP"/>"#),
        ];
        let shape = |id: u32, bold: &str, on: &[usize], all: bool, tail: &str| {
            let kids: String = KIDS.iter().enumerate().filter(|(i, _)| all || on.contains(i)).map(|(i, k)| if on.contains(&i) { k.2 } else { k.1 }).collect();
            format!(r#"<hh:charPr id="{id}"><hh:fontRef hangul="0"/>{bold}{kids}{tail}</hh:charPr>"#)
        };
        let one = |o0: &str, r0: &str, r1: &str| {
            augment_header(&head(NS, &chars(&[o0])), &head(NS, &chars(&[r0])), &head(NS, &chars(&[r0, r1])), &used("charPr", &["1"]), ALLOW)
        };
        let cases: Vec<Vec<usize>> = (0..4).map(|i| vec![i]).chain([vec![0, 3], vec![0, 1, 2, 3]]).collect();
        for on in &cases {
            for bold in ["", "<hh:bold/>"] {
                for tail in ["", "<hh:supscript/>"] {
                    let a = one(&shape(0, "", &[], false, tail), &shape(0, "", &[], true, tail), &shape(1, bold, on, true, tail)).unwrap();
                    assert_eq!(a.header, head(NS, &chars(&[&shape(0, "", &[], false, tail), &shape(1, bold, on, false, tail)])), "{on:?}");
                }
            }
        }
        // 일부만 있는 문서: 있는 것은 고치고 없는 것은 그 사이에 끼운다.
        let o0 = r#"<hh:charPr id="0"><hh:fontRef hangul="0"/><hh:underline type="NONE" o="1"/><hh:shadow type="NONE" o="1"/></hh:charPr>"#;
        let a = one(o0, &shape(0, "", &[], true, ""), &shape(1, "", &[0, 1], true, "")).unwrap();
        let want = r#"<hh:charPr id="1"><hh:fontRef hangul="0"/><hh:underline type="BOTTOM" o="1"/><hh:strikeout shape="SOLID"/><hh:shadow type="NONE" o="1"/></hh:charPr>"#;
        assert_eq!(a.header, head(NS, &chars(&[o0, want])));
        // 자식 차례가 다른 문서에는 끼울 자리를 모른다.
        let o0 = r#"<hh:charPr id="0"><hh:shadow type="NONE"/><hh:fontRef hangul="0"/></hh:charPr>"#;
        assert!(one(o0, &shape(0, "", &[], true, ""), &shape(1, "", &[0], true, "")).unwrap_err().contains("자식 차례"));
        // 글자 모양이 아닌 요소와 다른 자식은 그대로 거절한다.
        let paras = |items: &[&str]| head(NS, &format!(r#"<hh:paraProperties itemCnt="{}">{}</hh:paraProperties>"#, items.len(), items.concat()));
        for (name, off, on) in [("margin", "0", "5"), ("underline", "NONE", "BOTTOM")] {
            let p = |id: u32, kid: &str| format!(r#"<hh:paraPr id="{id}"><hh:align a="1"/>{kid}</hh:paraPr>"#);
            let kid = |v: &str| format!(r#"<hh:{name} type="{v}"/>"#);
            let (r0, r1) = (paras(&[&p(0, &kid(off))]), paras(&[&p(0, &kid(off)), &p(1, &kid(on))]));
            let got = augment_header(&paras(&[&p(0, "")]), &r0, &r1, &used("paraPr", &["1"]), ALLOW);
            assert!(got.unwrap_err().contains("자식 모양"), "{name}");
        }
    }

    fn faces(langs: &[(&str, &[&str])]) -> String {
        let mut s = format!(r#"<hh:fontfaces itemCnt="{}">"#, langs.len());
        for (l, fs) in langs {
            s.push_str(&format!(r#"<hh:fontface lang="{l}" fontCnt="{}">"#, fs.len()));
            for (i, f) in fs.iter().enumerate() {
                s.push_str(&format!(r#"<hh:font id="{i}" face="{f}" type="TTF"><hh:typeInfo w="1"/></hh:font>"#));
            }
            s.push_str("</hh:fontface>");
        }
        s.push_str("</hh:fontfaces>");
        s
    }

    #[test]
    fn font_appended_per_lang_and_fontcnt() {
        let c0 = r#"<hh:charPr id="0"><hh:fontRef hangul="0" latin="0"/></hh:charPr>"#;
        let c1 = r#"<hh:charPr id="1"><hh:fontRef hangul="1" latin="1"/></hh:charPr>"#;
        let r0 = head(NS, &format!("{}{}", faces(&[("HANGUL", &["가"]), ("LATIN", &["가"])]), chars(&[c0])));
        let r1h = faces(&[("HANGUL", &["가"]), ("LATIN", &["가"])]).replace(
            "</hh:fontface>",
            r#"<hh:font id="1" face="새" type="TTF" isEmbedded="0"/></hh:fontface>"#,
        );
        let r1h = r1h.replace("fontCnt=\"1\"", "fontCnt=\"2\"");
        let r1 = head(NS, &format!("{r1h}{}", chars(&[c0, c1])));
        let a = augment_header(&r0, &r0, &r1, &used("charPr", &["1"]), ALLOW).unwrap();
        assert_eq!(
            a.appended,
            vec![("charPr".to_string(), 1), ("font#HANGUL".to_string(), 1), ("font#LATIN".to_string(), 1)]
        );
        assert_eq!(a.header.matches("fontCnt=\"2\"").count(), 2);
        // 기준(O 0번 글꼴)을 복사하고 바뀐 것만: face, isEmbedded 더함, typeInfo 뺌.
        assert_eq!(a.header.matches(r#"<hh:font id="1" face="새" type="TTF" isEmbedded="0"></hh:font>"#).count(), 2, "{}", a.header);
    }

    #[test]
    fn unreferenced_appended_dropped() {
        let r0 = head(NS, &chars(&[R0]));
        let r1b = R1.replace("id=\"1\"", "id=\"2\"").replace("<hh:bold/>", "<hh:italic/>");
        let r1 = head(NS, &chars(&[R0, R1, &r1b]));
        // 아무도 안 씀 → 넣지 않음(O 그대로).
        let a = augment_header(&r0, &r0, &r1, &BTreeMap::new(), ALLOW).unwrap();
        assert_eq!(a.header, r0);
        assert!(a.appended.is_empty());
        // 앞 것만 씀 → 앞 것만.
        let a = augment_header(&r0, &r0, &r1, &used("charPr", &["1"]), ALLOW).unwrap();
        assert_eq!(a.appended, vec![("charPr".to_string(), 1)]);
        assert!(a.header.contains("itemCnt=\"2\""));
        // 뒤 것만 씀 → 번호를 지키려고 둘 다.
        let a = augment_header(&r0, &r0, &r1, &used("charPr", &["2"]), ALLOW).unwrap();
        assert_eq!(a.appended, vec![("charPr".to_string(), 2)]);
        assert!(a.header.contains("itemCnt=\"3\""));
    }

    const HP: &str = r#"xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph""#;
    const TAB0: &str = r#"<hh:tabPr id="0" autoTabLeft="0" autoTabRight="0"/>"#;
    const TAB1: &str = r#"<hh:tabPr id="1" autoTabLeft="0" autoTabRight="0"><hp:switch><hp:default><hh:tabItem pos="85040" type="RIGHT" leader="DASH"/></hp:default></hp:switch></hh:tabPr>"#;

    fn with_tabs(ns: &str, tabs: &[&str], refs: &[u32]) -> String {
        let paras: String = refs.iter().enumerate().map(|(i, t)| format!(r#"<hh:paraPr id="{i}" tabPrIDRef="{t}"/>"#)).collect();
        head(
            ns,
            &format!(
                r#"<hh:tabProperties itemCnt="{}">{}</hh:tabProperties><hh:paraProperties itemCnt="{}">{paras}</hh:paraProperties>"#,
                tabs.len(),
                tabs.concat(),
                refs.len()
            ),
        )
    }

    /// 새 탭은 R1 것을 통째로 적는다. 남는 문단 모양이 쓰지 않으면 넣지 않고, 이름공간이 없거나 허용하지 않으면 거절한다.
    #[test]
    fn a_new_tab_is_written_whole() {
        let ns = format!("{NS} {HP}");
        let allow: Vec<&str> = ALLOW.iter().copied().chain(["tabPr"]).collect();
        let (r0, r1) = (with_tabs(&ns, &[TAB0], &[0]), with_tabs(&ns, &[TAB0, TAB1], &[0, 1]));
        let a = augment_header(&r0, &r0, &r1, &used("paraPr", &["1"]), &allow).unwrap();
        assert_eq!(a.header, r1);
        assert_eq!(a.appended, vec![("paraPr".to_string(), 1), ("tabPr".to_string(), 1)]);
        // 되돌려 아무 문단도 새 모양을 쓰지 않는다.
        assert_eq!(augment_header(&r0, &r0, &r1, &used("paraPr", &["0"]), &allow).unwrap().header, r0);
        // 접두어는 O의 것이다.
        let own = |h: &str| h.replace("xmlns:hp=", "xmlns:p=").replace("hp:", "p:");
        assert_eq!(augment_header(&own(&r0), &r0, &r1, &used("paraPr", &["1"]), &allow).unwrap().header, own(&r1));
        // O에 그 이름공간이 없다.
        let bare = with_tabs(NS, &[TAB0], &[0]);
        assert!(augment_header(&bare, &r0, &r1, &used("paraPr", &["1"]), &allow).unwrap_err().contains("이름공간"));
        assert!(augment_header(&r0, &r0, &r1, &used("paraPr", &["1"]), ALLOW).unwrap_err().contains("허용 밖"));
        // 있던 탭이 바뀌었다.
        let changed = r1.replace(r#"id="0" autoTabLeft="0""#, r#"id="0" autoTabLeft="1""#);
        assert!(augment_header(&r0, &r0, &changed, &used("paraPr", &["1"]), &allow).unwrap_err().contains("있던 요소 바뀜"));
    }

    #[test]
    fn count_mismatch_and_text_refused() {
        let r0 = head(NS, &chars(&[R0]));
        let r1 = head(NS, &chars(&[R0, R1])).replace("itemCnt=\"2\"", "itemCnt=\"5\"");
        assert!(augment_header(&r0, &r0, &r1, &used("charPr", &["1"]), ALLOW).unwrap_err().contains("수 속성"));
        // 기준과 새 요소의 글이 다르면 거절(머리 요소에는 글이 없다).
        let r1 = head(NS, &chars(&[R0, &R1.replace("<hh:bold/>", "<hh:bold/>x")]));
        assert!(augment_header(&r0, &r0, &r1, &used("charPr", &["1"]), ALLOW).is_err());
    }
}
