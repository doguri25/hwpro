//! hwpx 머리(`Contents/header.xml`)의 단위 검사. 병합(`hwpx_header`)을 부르지 않고 O·R0'·R1·병합본의 머리 글만 보고 다시 판단한다.
//!
//! - 병합본의 머리에서 글꼴·테두리 배경·글자 모양·탭·문단 모양 표 끝에 늘어난 요소를 빼고 그 표의 수를 되돌리면 O의 머리와 바이트까지
//!   같다. 수는 늘어난 만큼 늘었다.
//! - 늘어난 요소마다 R1의 같은 자리에 늘어난 요소가 있고 번호가 같다. 그리고 O의 어느 요소 하나를 두고 보아, 속성과 자식마다 R0'에서
//!   R1로 바뀌지 않은 것은 O의 것(O에 없으면 없다), 바뀐 것은 R1의 것이다.
//! - R0'에서 바뀐 자식이 O에 없으면 받지 않는다: rhwp가 채운 기본값과 받은 파일의 뜻이 같은지 모른다. 글자 모양의 밑줄·취소선·
//!   외곽선·그림자만 받는다(없으면 그리지 않는다는 뜻뿐이다). 그때는 R1의 자식이 통째로 있어야 한다.
//! - 늘어난 탭(`tabPr`)은 O와 견주지 않고 R1의 것과 통째로 같아야 한다. 늘어난 것 가운데 끝의 탭은 늘어난
//!   문단 모양이 가리킨다.
//! - 문단 모양에 바로 든 여백의 값을 O가 `hc`가 아닌 접두어로 적었으면("읽히지 않는 여백": 한/글과 rhwp는 그 접두어만 읽는다) 그 여백은
//!   값마다 견주지 않는다. R0'에서 R1로 바뀌지 않았으면 O의 글과 바이트까지 같고, 바뀌었으면 R1의 것과 통째로 같으며 값이 모두 `hc`다.
//!   그 접두어가 머리의 뿌리에 없으면 여백의 태그에 선언되어 있다. 늘어난 요소 안에서 이름공간을 선언하는 것은 이것뿐이다.
//! - 글자 모양의 음영이 '없음'으로 바뀐 것은 rhwp의 `#FFFFFFFF`가 아니라 `none`으로 적혀 있어야 한다(rhwp는 둘을 같은 값으로 읽는다).
//! - 글자 모양의 자식은 O에서 차례가 맞았으면 병합본에서도 정해진 차례다.
//! - 늘어난 요소의 이름은 O나 R1에 나오는 이름공간의 것이다. R1에서 선언하지 않은 접두어의 이름은 아는 이름에 들지 않는다: rhwp는
//!   머리에 다른 접두어(`ns0` 따위)를 쓴 파일의 조각을 접두어째 베껴 적으므로 R1에 그런 이름이 있을 수 있다. O와 병합본에 있으면 거절한다.
//! - 머리가 늘어난 병합본의 본문이 가리키는 번호 가운데 머리의 표에 없는 것은, 받은 파일에서도 본문이 쓰고 머리에 없던 번호다
//!   (`refs_ok`, "처음부터 빈 참조").

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::hwpx::{attr_spans, local, norm_tokens, prefix, root_namespaces, scan_tags, TagKind, Tok};

/// 끝에 늘어날 수 있는 표: (담는 요소, 요소, 수 속성).
const LISTS: [(&str, &str, &str); 5] = [
    ("fontface", "font", "fontCnt"),
    ("borderFills", "borderFill", "itemCnt"),
    ("charProperties", "charPr", "itemCnt"),
    ("tabProperties", "tabPr", "itemCnt"),
    ("paraProperties", "paraPr", "itemCnt"),
];

/// 글자 모양 자식의 차례.
const CHAR_ORDER: [&str; 15] = [
    "fontRef", "ratio", "spacing", "relSz", "offset", "italic", "bold", "underline", "strikeout", "outline", "shadow", "emboss",
    "engrave", "supscript", "subscript",
];

/// 받은 파일에 없으면 '그리지 않음'인 글자 모양 자식.
const DRAWN: [&str; 4] = ["underline", "strikeout", "outline", "shadow"];

/// 문단 여백의 값을 읽는 접두어와 그 이름공간.
const MARGIN: (&str, &str) = ("hc", "http://www.hancom.co.kr/hwpml/2011/core");

/// 표 하나: 담는 요소의 이름(글꼴은 언어까지), 수 속성 값의 자리, 요소마다의 자리.
struct List {
    key: String,
    item: &'static str,
    count: Option<Range<usize>>,
    items: Vec<Range<usize>>,
}

/// 문서 차례의 표들.
fn lists(x: &str) -> Option<Vec<List>> {
    let mut out: Vec<List> = Vec::new();
    // 열린 요소마다: 표를 담는 요소면 그 순번, 표의 요소면 시작 자리.
    let mut open: Vec<(Option<usize>, Option<usize>)> = Vec::new();
    for t in scan_tags(x).ok()? {
        let name = local(t.name(x));
        if t.kind == TagKind::Close {
            let (_, start) = open.pop()?;
            if let (Some(start), Some((Some(list), _))) = (start, open.last()) {
                out.get_mut(*list)?.items.push(start..t.end);
            }
            continue;
        }
        let parent = open.last().and_then(|(list, _)| *list);
        let is_item = parent.is_some_and(|l| out.get(l).is_some_and(|l| l.item == name));
        let list = LISTS.iter().find(|(c, ..)| *c == name).map(|&(c, item, count)| {
            let spans = attr_spans(x, &t);
            let value = |k: &str| spans.iter().find(|(n, _)| x.get(n.clone()) == Some(k)).map(|(_, v)| v.clone());
            let lang = value("lang").and_then(|v| x.get(v)).unwrap_or("");
            out.push(List { key: format!("{c} {lang}"), item, count: value(count), items: Vec::new() });
            out.len() - 1
        });
        if t.kind == TagKind::Open {
            open.push((list, is_item.then_some(t.start)));
        } else if let (true, Some(l)) = (is_item, parent) {
            out.get_mut(l)?.items.push(t.start..t.end);
        }
    }
    Some(out)
}

/// 이름으로 찾는 표들. 이름이 겹치면 `None`.
fn named(all: &[List]) -> Option<BTreeMap<&str, &List>> {
    let map: BTreeMap<_, _> = all.iter().map(|l| (l.key.as_str(), l)).collect();
    (map.len() == all.len()).then_some(map)
}

/// 요소 하나(접두어를 뗀 이름, 이름순 속성, 자식, 자기 글).
#[derive(Debug, Default, PartialEq)]
struct El {
    name: String,
    attrs: BTreeMap<String, String>,
    kids: Vec<El>,
    text: String,
}

fn element(x: &str) -> Option<El> {
    let mut stack = vec![El::default()];
    for t in norm_tokens(x).ok()? {
        match t {
            Tok::Open(name, attrs) => stack.push(El { name, attrs: attrs.into_iter().collect(), ..El::default() }),
            Tok::Close(_) => {
                let done = stack.pop()?;
                stack.last_mut()?.kids.push(done);
            }
            Tok::Text(s) => stack.last_mut()?.text.push_str(&s),
        }
    }
    let mut root = stack.pop().filter(|_| stack.is_empty())?;
    root.kids.pop().filter(|_| root.kids.is_empty())
}

impl El {
    /// 자식마다 (이름, 같은 이름 가운데 순번).
    fn keyed(&self) -> BTreeMap<(&str, usize), &El> {
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        self.kids
            .iter()
            .map(|k| {
                let n = seen.entry(&k.name).or_default();
                *n += 1;
                ((k.name.as_str(), *n - 1), k)
            })
            .collect()
    }

    /// 글자 모양이면 아는 자식의 차례가 맞는가.
    fn in_order(&self) -> bool {
        let at: Vec<usize> = self.kids.iter().filter_map(|k| CHAR_ORDER.iter().position(|n| *n == k.name)).collect();
        self.name != "charPr" || at.is_sorted()
    }
}

/// 있어야 할 자식.
enum Want<'a> {
    Same(&'a El),
    Grown(&'a El, &'a El, &'a El),
    /// 읽히지 않는 여백: [`margin_ok`]가 본다.
    Margin,
}

/// `x`는 O 요소 `o`에 R0' `b` → R1 `n`의 차이만 입힌 것인가. `root`는 표의 요소인가(번호는 따로 본다). `unread`면 O의 여백은 읽히지 않는 것이다.
fn grown(o: &El, b: &El, n: &El, x: &El, root: bool, unread: bool) -> bool {
    if o.name != b.name || b.name != n.name || n.name != x.name || b.text != n.text || x.text != o.text {
        return false;
    }
    let names: BTreeSet<&String> = [o, b, n, x].iter().flat_map(|e| e.attrs.keys()).filter(|k| !(root && *k == "id")).collect();
    let attr_ok = |k: &String| {
        let changed = b.attrs.get(k) != n.attrs.get(k);
        let want = if changed { n.attrs.get(k) } else { o.attrs.get(k) }.map(String::as_str);
        let unshaded = root && changed && o.name == "charPr" && k == "shadeColor" && want == Some("#FFFFFFFF");
        x.attrs.get(k).map(String::as_str) == if unshaded { Some("none") } else { want }
    };
    if !names.into_iter().all(attr_ok) {
        return false;
    }
    let (ok, bk, nk) = (o.keyed(), b.keyed(), n.keyed());
    let keys: BTreeSet<_> = ok.keys().chain(bk.keys()).chain(nk.keys()).copied().collect();
    let mut want: BTreeMap<&str, Vec<Want<'_>>> = BTreeMap::new();
    for key in keys {
        let one = match (ok.get(&key), bk.get(&key), nk.get(&key)) {
            (Some(_), Some(_), Some(_)) if unread && key.0 == "margin" => Want::Margin,
            (Some(o), Some(b), Some(n)) => Want::Grown(o, b, n),
            (Some(o), None, None) => Want::Same(o),
            (None, None, Some(n)) => Want::Same(n),
            (None, Some(b), Some(n)) if b == n => continue,
            (None, Some(_), Some(n)) if root && o.name == "charPr" && DRAWN.contains(&key.0) => Want::Same(n),
            (_, Some(_), None) => continue,
            _ => return false,
        };
        want.entry(key.0).or_default().push(one);
    }
    let have = x.keyed();
    have.len() == want.values().map(Vec::len).sum::<usize>()
        && want.iter().all(|(name, all)| {
            all.iter().enumerate().all(|(i, w)| {
                have.get(&(*name, i)).is_some_and(|x| match w {
                    Want::Same(e) => e == x,
                    Want::Grown(o, b, n) => grown(o, b, n, x, false, false),
                    Want::Margin => true,
                })
            })
        })
        && (x.in_order() || !o.in_order())
}

/// 문단 모양 `x`에 바로 든 여백의 자리와 그 값들의 접두어. 없거나 둘이면 `None`.
fn margin(x: &str) -> Option<(Range<usize>, Vec<Option<&str>>)> {
    let mut found: Option<(Range<usize>, Vec<Option<&str>>)> = None;
    let (mut depth, mut inside) = (0, false);
    for t in scan_tags(x).ok()? {
        let name = t.name(x);
        if t.kind == TagKind::Close {
            depth -= 1;
            if depth == 1 && std::mem::take(&mut inside) {
                found.as_mut()?.0.end = t.end;
            }
            continue;
        }
        if depth == 1 && local(name) == "margin" {
            if found.replace((t.start..t.end, Vec::new())).is_some() {
                return None;
            }
            inside = t.kind == TagKind::Open;
        } else if depth == 2 && inside {
            found.as_mut()?.1.push(prefix(name));
        }
        depth += i32::from(t.kind == TagKind::Open);
    }
    found
}

/// O의 문단 모양 `o`의 여백이 읽히지 않는 것인가.
fn unread(o: &str) -> bool {
    margin(o).is_some_and(|(_, values)| values.iter().any(|p| p.is_some_and(|p| p != MARGIN.0)))
}

/// 읽히지 않는 여백이 있는 문단 모양 `o`에서 늘어난 `x`의 여백이 맞는가(모듈 주석). `b`와 `n`은 R0'와 R1의 것이다.
fn margin_ok(o: &str, b: &str, n: &str, x: &str) -> Option<bool> {
    let text = |x: &'_ str| margin(x).and_then(|(r, _)| x.get(r).map(str::to_string));
    let (b, n) = (element(&text(b)?)?, element(&text(n)?)?);
    Some(if b == n { text(o)? == text(x)? } else { element(&text(x)?)? == n && margin(x)?.1.iter().all(|p| *p == Some(MARGIN.0)) })
}

/// 이름을 어디서 모으는가.
#[derive(Clone, Copy, PartialEq, Eq)]
enum From {
    /// 받은 머리.
    Received,
    /// rhwp가 쓴 머리: 선언하지 않은 접두어의 이름은 건너뛴다.
    Rhwp,
    /// 병합본에 늘어난 요소 하나: 이름공간을 새로 선언할 수 없다.
    Piece,
}

/// 글 안 요소들의 (이름공간, 이름). 뿌리의 선언 `ns`로 푼다. 선언하지 않은 접두어가 있으면(`From::Rhwp` 말고) `None`. `declaring`은 뿌리에 없는
/// [`MARGIN`]을 선언해도 되는 여백의 자리다.
fn names<'a>(x: &'a str, ns: &'a BTreeMap<String, String>, from: From, declaring: Option<Range<usize>>) -> Option<BTreeSet<(&'a str, &'a str)>> {
    let mut out = BTreeSet::new();
    let mut declared = false;
    for t in scan_tags(x).ok()? {
        let name = t.name(x);
        for (n, v) in attr_spans(x, &t) {
            let n = x.get(n)?;
            if from == From::Piece && n.starts_with("xmlns") {
                let here = declaring.as_ref().is_some_and(|r| r.start == t.start) && !ns.contains_key(MARGIN.0);
                if !here || declared || n.strip_prefix("xmlns:") != Some(MARGIN.0) || x.get(v)? != MARGIN.1 {
                    return None;
                }
                declared = true;
            }
        }
        let within = declared && declaring.as_ref().is_some_and(|r| r.contains(&t.start));
        let uri = match prefix(name) {
            Some(p) if within && p == MARGIN.0 => MARGIN.1,
            Some(p) => match ns.get(p) {
                Some(uri) => uri.as_str(),
                None if from == From::Rhwp => continue,
                None => return None,
            },
            None => "",
        };
        out.insert((uri, local(name)));
    }
    Some(out)
}

/// 병합본의 머리 `x`가 규칙을 지키는가(모듈 주석). `r0`·`r1`은 rhwp가 쓴 고치기 전과 뒤의 머리.
pub(super) fn header_ok(o: &str, r0: &str, r1: &str, x: &str) -> bool {
    x == o || check(o, r0, r1, x).unwrap_or(false)
}

/// 머리의 표를 번호로 가리키는 속성과 그 표의 요소.
const REFS: [(&str, &str); 9] = [
    ("charPrIDRef", "charPr"),
    ("paraPrIDRef", "paraPr"),
    ("styleIDRef", "style"),
    ("borderFillIDRef", "borderFill"),
    ("tabPrIDRef", "tabPr"),
    ("numberingIDRef", "numbering"),
    ("outlineShapeIDRef", "numbering"),
    ("bulletIDRef", "bullet"),
    ("memoShapeIDRef", "memoPr"),
];

/// 본문 `sections`가 가리키지만 머리 `head`의 표에 없는 (요소, 번호)들. 요소가 하나도 없는 표는 세지 않는다. 읽지 못하면 `None`.
fn empty_refs<S: AsRef<str>>(head: &str, sections: &[S]) -> Option<BTreeSet<(&'static str, String)>> {
    let mut ids: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for t in scan_tags(head).ok()?.iter().filter(|t| t.kind != TagKind::Close) {
        if let Some((_, el)) = REFS.iter().find(|(_, el)| *el == local(t.name(head))) {
            let id = attr_spans(head, t).into_iter().find(|(n, _)| head.get(n.clone()) == Some("id")).and_then(|(_, v)| head.get(v));
            ids.entry(el).or_default().extend(id);
        }
    }
    let mut out = BTreeSet::new();
    for x in sections.iter().map(AsRef::as_ref) {
        for t in scan_tags(x).ok()?.iter().filter(|t| t.kind != TagKind::Close) {
            for (n, v) in attr_spans(x, t) {
                let Some((_, el)) = REFS.iter().find(|(a, _)| Some(*a) == x.get(n.clone()).map(local)) else { continue };
                let v = x.get(v)?;
                if ids.get(el).is_some_and(|ids| !ids.is_empty() && !ids.contains(v)) {
                    out.insert((*el, v.to_string()));
                }
            }
        }
    }
    Some(out)
}

/// 머리가 늘어난 병합본(머리와 구역들)의 빈 참조가 모두 받은 파일에도 있던 것인가(모듈 주석).
pub(super) fn refs_ok<S: AsRef<str>>(o: (&str, &[S]), x: (&str, &[S])) -> bool {
    empty_refs(o.0, o.1).zip(empty_refs(x.0, x.1)).is_some_and(|(o, x)| x.is_subset(&o))
}

fn check(o: &str, r0: &str, r1: &str, x: &str) -> Option<bool> {
    let (lo, lb, ln, lx) = (lists(o)?, lists(r0)?, lists(r1)?, lists(x)?);
    // 병합본의 표는 O와 같은 차례다. rhwp가 쓴 두 벌은 늘 rhwp의 차례이므로 이름으로 짝짓는다.
    let (names_o, by_b, by_n) = (named(&lo)?, named(&lb)?, named(&ln)?);
    if !lo.iter().map(|l| &l.key).eq(lx.iter().map(|l| &l.key)) || !by_b.keys().eq(names_o.keys()) || !by_n.keys().eq(names_o.keys()) {
        return Some(false);
    }
    let (o_ns, r_ns, x_ns) = (root_namespaces(o).ok()?, root_namespaces(r1).ok()?, root_namespaces(x).ok()?);
    let mut known = names(o, &o_ns, From::Received, None)?;
    known.extend(names(r1, &r_ns, From::Rhwp, None)?);
    // O로 되돌릴 고침(뒤에서부터 입힌다).
    let mut back: Vec<(Range<usize>, &str)> = Vec::new();
    for (o_list, x_list) in lo.iter().zip(&lx) {
        let (b_list, n_list) = (by_b.get(o_list.key.as_str())?, by_n.get(o_list.key.as_str())?);
        let had = o_list.items.len();
        let extra = x_list.items.get(had..)?;
        if extra.is_empty() {
            continue;
        }
        if b_list.items.len() != had {
            return Some(false);
        }
        if let (Some(c), Some(d)) = (&o_list.count, &x_list.count) {
            let value = |x: &str, r: &Range<usize>| x.get(r.clone())?.parse::<usize>().ok();
            if value(x, d)? != value(o, c)? + extra.len() {
                return Some(false);
            }
            back.push((d.clone(), o.get(c.clone())?));
        }
        let part = |x: &str, all: &[Range<usize>]| all.iter().map(|r| element(x.get(r.clone())?)).collect::<Option<Vec<El>>>();
        let bases: Vec<((El, El), (&Range<usize>, &Range<usize>))> =
            part(o, &o_list.items)?.into_iter().zip(part(r0, &b_list.items)?).zip(o_list.items.iter().zip(&b_list.items)).collect();
        for (i, r) in extra.iter().enumerate() {
            let (text, asked_text) = (x.get(r.clone())?, r1.get(n_list.items.get(had + i)?.clone())?);
            let (new, asked) = (element(text)?, element(asked_text)?);
            let named = |declaring| names(text, &x_ns, From::Piece, declaring).is_some_and(|n| n.is_subset(&known));
            let fits = |((oe, be), (or, br)): &((El, El), (&Range<usize>, &Range<usize>))| {
                let (Some(ot), Some(bt)) = (o.get((*or).clone()), r0.get((*br).clone())) else { return false };
                let unread = o_list.item == "paraPr" && unread(ot);
                let margins = || margin_ok(ot, bt, asked_text, text) == Some(true) && named(margin(text).map(|(r, _)| r));
                grown(oe, be, &asked, &new, true, unread) && if unread { margins() } else { named(None) }
            };
            if new.attrs.get("id") != asked.attrs.get("id") || !if o_list.item == "tabPr" { new == asked && named(None) } else { bases.iter().any(fits) } {
                return Some(false);
            }
            back.push((r.clone(), ""));
        }
    }
    // 아무도 가리키지 않는 탭은 되돌린 고침의 찌꺼기다. 늘어난 것 가운데 끝의 탭은 늘어난 문단 모양이 가리킨다.
    let grown_in = |item: &str| {
        let (o_list, x_list) = lo.iter().zip(&lx).find(|(o, _)| o.item == item)?;
        x_list.items.get(o_list.items.len()..)?.iter().map(|r| element(x.get(r.clone())?)).collect::<Option<Vec<El>>>()
    };
    if let Some(last) = grown_in("tabPr").and_then(|mut t| t.pop()) {
        let id = last.attrs.get("id")?;
        if !grown_in("paraPr")?.iter().any(|p| p.attrs.get("tabPrIDRef") == Some(id)) {
            return Some(false);
        }
    }
    back.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut bare = x.to_string();
    for (r, s) in back {
        bare.replace_range(r, s);
    }
    Some(bare == o)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = r#"xmlns:hh="http://www.hancom.co.kr/hwpml/2011/head""#;
    /// 받은 파일: 밑줄·그림자가 없다. `x`는 rhwp가 모르는 속성, `ext`는 모르는 자식.
    const O0: &str = r#"<hh:charPr id="0" height="1000" shadeColor="none" x="1"><hh:fontRef hangul="0"/><hh:ext/></hh:charPr>"#;
    const B0: &str = r##"<hh:charPr id="0" height="1000" shadeColor="#FFFFFFFF"><hh:fontRef hangul="0"/><hh:underline type="NONE" color="#000000"/><hh:shadow type="NONE" color="#000000"/></hh:charPr>"##;
    const N1: &str = r##"<hh:charPr id="1" height="1000" shadeColor="#FFFFFFFF"><hh:fontRef hangul="0"/><hh:bold/><hh:underline type="BOTTOM" color="#000000"/><hh:shadow type="NONE" color="#000000"/></hh:charPr>"##;
    const X1: &str = r##"<hh:charPr id="1" height="1000" shadeColor="none" x="1"><hh:fontRef hangul="0"/><hh:bold/><hh:underline type="BOTTOM" color="#000000"/><hh:ext/></hh:charPr>"##;

    fn head(items: &[&str]) -> String {
        format!(
            r#"<?xml version="1.0"?><hh:head {NS}><hh:refList><hh:charProperties itemCnt="{}">{}</hh:charProperties></hh:refList><hh:tail/></hh:head>"#,
            items.len(),
            items.concat()
        )
    }

    fn ok(x: &str) -> bool {
        header_ok(&head(&[O0]), &head(&[B0]), &head(&[B0, N1]), x)
    }

    #[test]
    fn what_was_not_changed_stays_and_what_was_changed_is_new() {
        assert!(ok(&head(&[O0])), "덧붙이지 않은 것");
        assert!(ok(&head(&[O0, X1])));
    }

    #[test]
    fn anything_else_is_refused() {
        let swap = |a: &str, b: &str| {
            assert!(X1.contains(a), "{a}");
            head(&[O0, &X1.replace(a, b)])
        };
        let good = head(&[O0, X1]);
        for (what, x) in [
            ("바뀌지 않은 속성", swap("shadeColor=\"none\"", "shadeColor=\"#FFFFFFFF\"")),
            ("모르는 속성이 빠짐", swap(" x=\"1\"", "")),
            ("모르는 자식이 빠짐", swap("<hh:ext/>", "")),
            ("바뀐 자식이 빠짐", swap(r##"<hh:underline type="BOTTOM" color="#000000"/>"##, "")),
            ("바뀐 자식의 값", swap("BOTTOM", "TOP")),
            ("바뀌지 않은 자식이 생김", swap("<hh:ext/>", r##"<hh:shadow type="NONE" color="#000000"/><hh:ext/>"##)),
            ("없던 자식", swap("<hh:bold/>", "<hh:bold/><hh:italic/>")),
            ("차례", head(&[O0, r##"<hh:charPr id="1" height="1000" shadeColor="none" x="1"><hh:fontRef hangul="0"/><hh:underline type="BOTTOM" color="#000000"/><hh:bold/><hh:ext/></hh:charPr>"##])),
            ("번호", swap("id=\"1\"", "id=\"2\"")),
            ("글", swap("<hh:bold/>", "<hh:bold/>글")),
            ("이름공간", swap("<hh:bold/>", "<hq:bold/>")),
            ("이름공간 선언", swap("<hh:bold/>", "<hh:bold xmlns:q=\"u\"/>")),
            ("있던 요소", good.replacen("height=\"1000\"", "height=\"1100\"", 1)),
            ("표 밖", good.replace("<hh:tail/>", "<hh:tail a=\"1\"/>")),
            ("표 사이 빈칸", good.replace("</hh:charPr><hh:charPr", "</hh:charPr> <hh:charPr")),
            ("수", good.replace("itemCnt=\"2\"", "itemCnt=\"3\"")),
            ("R1에 없는 요소", head(&[O0, X1, &X1.replace("id=\"1\"", "id=\"2\"")])),
        ] {
            assert!(!ok(&x), "{what}");
        }
        // 고치지 않았는데 늘었다.
        assert!(!header_ok(&head(&[O0]), &head(&[B0]), &head(&[B0]), &good));
    }

    /// 늘어난 탭은 R1의 것과 통째로 같고 늘어난 문단 모양이 가리켜야 한다.
    #[test]
    fn a_grown_tab_is_the_asked_one_and_is_used() {
        const TAB0: &str = r#"<hh:tabPr id="0" autoTabLeft="0"/>"#;
        const TAB1: &str = r#"<hh:tabPr id="1" autoTabLeft="0"><hh:tabItem pos="100" type="RIGHT"/></hh:tabPr>"#;
        let head = |tabs: &[&str], refs: &[u32]| {
            let paras: String = refs.iter().enumerate().map(|(i, t)| format!(r#"<hh:paraPr id="{i}" tabPrIDRef="{t}"/>"#)).collect();
            format!(
                r#"<?xml version="1.0"?><hh:head {NS}><hh:tabProperties itemCnt="{}">{}</hh:tabProperties><hh:paraProperties itemCnt="{}">{paras}</hh:paraProperties></hh:head>"#,
                tabs.len(),
                tabs.concat(),
                refs.len()
            )
        };
        let (o, n) = (head(&[TAB0], &[0]), head(&[TAB0, TAB1], &[0, 1]));
        let ok = |x: &str| header_ok(&o, &o, &n, x);
        assert!(ok(&n));
        for (what, x) in [
            ("자리가 다름", n.replace("pos=\"100\"", "pos=\"200\"")),
            ("탭 자리가 없음", head(&[TAB0, r#"<hh:tabPr id="1" autoTabLeft="0"/>"#], &[0, 1])),
            ("번호가 다름", n.replace("tabPr id=\"1\"", "tabPr id=\"2\"")),
            ("있던 탭이 바뀜", n.replacen("autoTabLeft=\"0\"", "autoTabLeft=\"1\"", 1)),
            ("쓰지 않는 탭", head(&[TAB0, TAB1], &[0])),
            ("수가 다름", n.replacen("itemCnt=\"2\"", "itemCnt=\"3\"", 1)),
        ] {
            assert!(!ok(&x), "{what}");
        }
    }

    /// 여백의 값을 읽히지 않는 접두어로 적은 문단 모양: 바뀐 여백만 R1의 것으로, 읽히는 접두어로 적는다.
    #[test]
    fn an_unread_margin_is_written_whole_or_left_alone() {
        const CORE: &str = "http://www.hancom.co.kr/hwpml/2011/core";
        let head = |names: &str, items: &[&str]| {
            format!(r#"<?xml version="1.0"?><hh:head {NS} {names}><hh:paraProperties itemCnt="{}">{}</hh:paraProperties></hh:head>"#, items.len(), items.concat())
        };
        let para = |id: u32, align: &str, margin: &str| format!(r#"<hh:paraPr id="{id}"><hh:align horizontal="{align}"/>{margin}</hh:paraPr>"#);
        let margin = |names: &str, p: &str, indent: i32, left: i32| format!(r#"<hh:margin{names}><{p}:intent value="{indent}"/><{p}:left value="{left}"/></hh:margin>"#);
        let (ns1, hc) = (format!("xmlns:ns1=\"{CORE}\""), format!(" xmlns:hc=\"{CORE}\""));
        // 받은 파일의 값은 rhwp가 읽지 않아 R0'에는 0이다.
        let o0 = para(0, "LEFT", &margin("", "ns1", -500, 3000));
        let b0 = para(0, "LEFT", &margin("", "hc", 0, 0));
        let (o, b) = (head(&ns1, &[&o0]), head(&hc, &[&b0]));
        let asked = |p: &str| head(&hc, &[&b0, p]);
        let ok = |n: &str, x: &str| header_ok(&o, &b, n, &head(&ns1, &[&o0, x]));

        let moved = asked(&para(1, "LEFT", &margin("", "hc", 0, 2000)));
        assert!(ok(&moved, &para(1, "LEFT", &margin(&hc, "hc", 0, 2000))));
        for (what, x) in [
            ("읽히지 않는 접두어", margin("", "ns1", 0, 2000)),
            ("읽히지 않던 값이 살아남", margin(&hc, "hc", -500, 2000)),
            ("다른 값", margin(&hc, "hc", 0, 2100)),
            ("받은 여백", margin("", "ns1", -500, 3000)),
            ("선언이 없음", margin("", "hc", 0, 2000)),
            ("다른 이름공간", margin(" xmlns:hc=\"u\"", "hc", 0, 2000)),
            ("선언 둘", margin(&format!("{hc} xmlns:q=\"u\""), "hc", 0, 2000)),
            ("한 값만", margin(&hc, "hc", 0, 2000).replace("hc:left", "ns1:left")),
            ("값의 태그에 선언", margin("", "hc", 0, 2000).replace("<hc:left", &format!("<hc:left{hc}"))),
            ("여백 둘", margin(&hc, "hc", 0, 2000).repeat(2)),
        ] {
            assert!(!ok(&moved, &para(1, "LEFT", &x)), "{what}");
        }
        let elsewhere = para(1, "LEFT", &margin("", "hc", 0, 2000)).replace("<hh:paraPr", &format!("<hh:paraPr{hc}"));
        assert!(!ok(&moved, &elsewhere), "문단 모양의 태그에 선언");

        // 여백은 그대로 둔 모양: 받은 글이 남는다.
        let centred = asked(&para(1, "CENTER", &margin("", "hc", 0, 0)));
        assert!(ok(&centred, &para(1, "CENTER", &margin("", "ns1", -500, 3000))));
        assert!(!ok(&centred, &para(1, "CENTER", &margin(&hc, "hc", 0, 0))), "바뀌지 않은 여백을 새로 적음");
        assert!(!ok(&centred, &para(1, "CENTER", &margin(&hc, "hc", -500, 3000))), "읽히지 않던 값이 살아남");

        // 읽히는 접두어로 적은 파일에는 이 규칙이 없다: 값마다 O의 것이고, 선언할 수 없다.
        let (read, seen) = (para(0, "LEFT", &margin("", "hc", -500, 3000)), head(hc.trim(), &[&para(0, "LEFT", &margin("", "hc", -500, 3000))]));
        let n = head(hc.trim(), &[&read, &para(1, "LEFT", &margin("", "hc", -500, 2000))]);
        let ok = |names: &str| header_ok(&seen, &seen, &n, &head(hc.trim(), &[&read, &para(1, "LEFT", &margin(names, "hc", -500, 2000))]));
        assert!(ok(""));
        assert!(!ok(&hc), "쓸데없는 선언");
    }

    /// 받은 파일의 표 차례가 rhwp와 달라도 이름으로 짝짓는다. 병합본의 차례는 받은 파일과 같아야 한다.
    #[test]
    fn lists_in_another_order_are_paired_by_name() {
        const FONTS: &str = r#"<hh:fontfaces itemCnt="1"><hh:fontface lang="HANGUL" fontCnt="1"><hh:font id="0" face="가"/></hh:fontface></hh:fontfaces>"#;
        // `fonts_first`: rhwp의 차례.
        let head = |fonts_first: bool, fonts: &str, items: &[&str]| {
            let chars = format!(r#"<hh:charProperties itemCnt="{}">{}</hh:charProperties>"#, items.len(), items.concat());
            let (a, b) = if fonts_first { (fonts, chars.as_str()) } else { (chars.as_str(), fonts) };
            format!(r#"<?xml version="1.0"?><hh:head {NS}><hh:refList>{a}{b}</hh:refList></hh:head>"#)
        };
        let (o, b, n) = (head(false, FONTS, &[O0]), head(true, FONTS, &[B0]), head(true, FONTS, &[B0, N1]));
        assert!(header_ok(&o, &b, &n, &head(false, FONTS, &[O0, X1])));
        assert!(!header_ok(&o, &b, &n, &head(true, FONTS, &[O0, X1])), "병합본의 차례가 O와 다름");
        assert!(!header_ok(&o, &b, &n, &head(false, FONTS, &[O0, &X1.replace("BOTTOM", "TOP")])), "바뀐 값");
        assert!(!header_ok(&o, &b, &n, &head(false, &FONTS.replace("가", "나"), &[O0, X1])), "다른 표의 값");
        assert!(!header_ok(&o, &b, &head(true, "", &[B0, N1]), &head(false, FONTS, &[O0, X1])), "R1에 표가 없음");
        assert!(!header_ok(&o, &head(true, "", &[B0]), &n, &head(false, FONTS, &[O0, X1])), "R0'에 표가 없음");
        let twice = head(true, &FONTS.repeat(2), &[B0, N1]);
        assert!(!header_ok(&o, &b, &twice, &head(false, FONTS, &[O0, X1])), "R1에 같은 표가 둘");
    }

    /// R1에만 있는, 선언하지 않은 접두어의 조각은 아는 이름이 되지 않을 뿐이다. 병합본과 O에서는 막는다.
    #[test]
    fn an_undeclared_prefix_counts_only_in_what_rhwp_wrote() {
        let lost = |h: String| h.replace("<hh:tail/>", "<ns0:tail/>");
        let (o, b, n) = (head(&[O0]), lost(head(&[B0])), lost(head(&[B0, N1])));
        assert!(header_ok(&o, &b, &n, &head(&[O0, X1])));
        assert!(!header_ok(&o, &b, &n, &head(&[O0, &X1.replace("<hh:bold/>", "<ns0:bold/>")])), "늘어난 요소의 접두어");
        assert!(!header_ok(&lost(o), &b, &n, &lost(head(&[O0, X1]))), "받은 머리의 접두어");
        // 그 이름을 병합본이 새로 쓰면 막는다.
        let named = X1.replace("<hh:bold/>", "<hh:tail/>");
        let (n, x) = (head(&[B0, &N1.replace("<hh:bold/>", "<ns0:mark/>")]), named.replace("hh:tail", "ns0:mark"));
        assert!(!header_ok(&head(&[O0]), &head(&[B0]), &n, &head(&[O0, &x])));
    }

    /// 머리가 늘어난 저장본에 새로 생긴 빈 참조는 막고, 받은 파일에도 있던 것은 둔다.
    #[test]
    fn only_the_received_empty_references_stay() {
        let head = |n: usize| (0..n).map(|i| format!("<hh:charPr id=\"{i}\"/>")).collect::<String>() + "<hh:borderFill id=\"1\"/>";
        let body = |char: u32, border: u32| vec![format!("<hp:run charPrIDRef=\"{char}\"/><hp:tc borderFillIDRef=\"{border}\" memoShapeIDRef=\"9\"/>")];
        let ok = |o: &[String], x: &[String]| refs_ok((&head(2), o), (&head(3), x));
        assert!(ok(&body(0, 0), &body(2, 0)), "처음부터 빈 테두리 0번, 늘어난 글자 모양 2번");
        assert!(!ok(&body(0, 1), &body(2, 0)), "새로 빈 테두리");
        assert!(!ok(&body(0, 0), &body(3, 0)), "없는 글자 모양");
        assert!(!refs_ok((&head(2), &body(0, 0)), ("<hh:broken", &body(0, 0))), "읽지 못하는 머리");
    }

    /// 받은 파일에 없는 자식이라도 그리기 자식이 아니면(장평, 글꼴) 새로 만들지 않는다.
    #[test]
    fn a_missing_child_with_a_real_default_is_not_invented() {
        let b = B0.replace("<hh:underline", r#"<hh:ratio hangul="100"/><hh:underline"#);
        let n = N1.replace("<hh:bold/>", r#"<hh:ratio hangul="90"/><hh:bold/>"#);
        let x = X1.replace("<hh:bold/>", r#"<hh:ratio hangul="90"/><hh:bold/>"#);
        assert!(!header_ok(&head(&[O0]), &head(&[&b]), &head(&[&b, &n]), &head(&[O0, &x])));
        // 바뀌지 않았으면 O처럼 없는 채로 둔다.
        let n = N1.replace("<hh:bold/>", r#"<hh:ratio hangul="100"/><hh:bold/>"#);
        assert!(header_ok(&head(&[O0]), &head(&[&b]), &head(&[&b, &n]), &head(&[O0, X1])));
    }

    /// 음영을 지운 것은 `none`으로만 적는다. 색이 바뀐 것과 바뀌지 않은 것은 그 규칙에 들지 않는다.
    #[test]
    fn a_cleared_shade_is_none_and_nothing_else() {
        let shaded = |s: &str, c: &str| s.replace("shadeColor=\"none\"", &format!("shadeColor=\"{c}\"")).replace("#FFFFFFFF", c);
        let ok = |o: &str, n: &str, x: &str| {
            let (o, b) = (shaded(O0, o), shaded(B0, o));
            header_ok(&head(&[&o]), &head(&[&b]), &head(&[&b, &shaded(N1, n)]), &head(&[&o, &shaded(X1, x)]))
        };
        assert!(ok("#FFFF00", "#FFFFFFFF", "none"));
        assert!(ok("#FFFF00", "#D9D9D9", "#D9D9D9"));
        for (what, o, n, x) in [
            ("rhwp의 꼴 그대로", "#FFFF00", "#FFFFFFFF", "#FFFFFFFF"),
            ("지우지 않고 남음", "#FFFF00", "#FFFFFFFF", "#FFFF00"),
            ("흰색으로 바뀜", "#FFFF00", "#FFFFFFFF", "#FFFFFF"),
            ("흰색은 없음이 아니다", "#FFFF00", "#FFFFFF", "none"),
            ("색이 사라짐", "#FFFF00", "#D9D9D9", "none"),
            ("바뀌지 않았는데 지워짐", "#FFFF00", "#FFFF00", "none"),
            ("받은 꼴이 바뀜", "#FFFFFFFF", "#FFFFFFFF", "none"),
        ] {
            assert!(!ok(o, n, x), "{what}");
        }
    }
}
