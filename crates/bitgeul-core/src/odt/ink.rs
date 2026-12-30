//! 화면의 글자 모양을 원문의 스타일로 적기. 화면 글자마다 원문의 어느 `text:span` 스타일들 안에 있어야 하는지(`Ink::chain`)와 그 위에 덧입힐
//! 것(`Ink::tone`)을 받아, 덧입힐 것마다 자동 스타일(`office:automatic-styles`) 하나를 만들어 글자를 한 겹 더 감싼다(`blocks.rs`의 `paint`).
//!
//! - 받은 스타일은 고치지 않는다: 같은 스타일을 쓰는 다른 글까지 바뀐다. 새 스타일의 이름은 문서에 없는 것(`BG1`…)이다.
//! - 새 스타일에는 덧입힌 값만 적는다. 나머지는 밖의 스타일을 잇는다. 한글·영문·그 밖의 글자(asian, complex)에 같은 값을 준다. 글꼴은 저마다다.
//! - 문단 스타일이 다른 문단으로 옮겨 온 글은 화면에서 옛 모양을 지니므로, 새 자리의 스타일과 달라진 만큼을 덧입힌다(`settle`).
//! - 저장본은 다시 읽어 글자마다 화면과 같은 모양으로 풀리는지 본다(`matches`).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use super::look::{family, lacking, length, Attrs, Chain, Styles};
use super::read::Frag;
use super::blocks::attr_value;
use super::scan::{attr_spans, local, EvKind, Walker, TEXT_NS};
use super::OdtMap;
use crate::engine::looks::{CharLook, Tone};
use crate::engine::seen::worn;
use crate::protocol::ErrorCode;

const STYLE_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
/// `Dyes::style`에서 목록 스타일의 갈래.
const LIST: &str = "list";
const FO_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0";

/// 화면 글자 하나의 모양.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ink {
    /// 감싼 글자 스타일들(바깥부터). 모르면(`None`) 글을 고친 결과를 그대로 둔다.
    pub chain: Option<Chain>,
    /// 스타일만으로 보이던 모양과 그것을 본 쪽(한글·영문).
    pub look: Option<Arc<(CharLook, usize)>>,
    /// 사용자가 덧입힌 것.
    pub tone: Tone,
    /// 받은 모양이 아닌 글자면, 스타일이 말하지 않는 값에 화면이 쓰는 모양.
    pub base: Option<Arc<CharLook>>,
}

/// 문단 스타일이 `style`이고 `chain`으로 감싼 글자가 보이는 모양. `i`가 받은 모양이 아니면 스타일이 말하지 않는 값까지 채운다.
fn resolved(styles: &Styles, style: Option<&str>, chain: &Chain, side: usize, i: &Ink) -> CharLook {
    let look = styles.char_look(style, chain, side);
    i.base.as_ref().map_or_else(|| look.clone(), |b| worn(&look, b))
}

/// 문단 하나의 모양: (글자 수, 모양). 비었으면 모른다. 글이 없는 문단은 빈 줄의 모양 하나가 길이 0으로 든다.
pub type Inks = Vec<(u32, Ink)>;

/// 글이 없는 문단의 빈 줄 모양.
pub(super) fn hollow(inks: &Inks) -> Option<&Ink> {
    match inks.as_slice() {
        [(0, i)] => Some(i),
        _ => None,
    }
}

/// 고친 뒤의 문단 하나를 가리키는 이름(`OdtEdits` 안의 자리).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Seat {
    /// `edited`에 든 조각.
    Frag(usize),
    /// `added` 안의 자리.
    Added(usize),
    /// `regrouped` 안의 자리와 그 안의 문단.
    Group(usize, usize),
}

/// 문단 스타일 `style`의 문단에 놓일 때 덧입힐 것을 정한다. 이것을 지나면 `tone`은 저장할 것 그대로이고 `look`은 다 덧입힌 화면의 모양이다(문단
/// 스타일이 이미 주는 것은 `tone`에서 빠진다).
pub(super) fn settle(styles: &Styles, style: Option<&str>, inks: &Inks) -> Inks {
    let one = |i: &Ink| match (&i.chain, &i.look) {
        (Some(c), Some(l)) => {
            let shown = l.0.with(&i.tone);
            let tone = lacking(&resolved(styles, style, c, l.1, i), &shown, &i.tone);
            Ink { tone, look: Some(Arc::new((shown, l.1))), ..i.clone() }
        }
        _ => i.clone(),
    };
    inks.iter().map(|(n, i)| (*n, one(i))).collect()
}

/// 구간마다의 스타일 이름들(`have`)이 이미 `inks`(`settle`을 지난 것)대로인가.
pub(super) fn same<'a>(have: impl IntoIterator<Item = (usize, Vec<&'a str>)>, inks: &Inks) -> bool {
    let fits = |i: &Ink, names: &[&str]| i.tone == Tone::default() && i.chain.as_ref().is_none_or(|c| c.iter().map(String::as_str).eq(names.iter().copied()));
    if let Some(i) = hollow(inks) {
        // 글이 없으면 마지막 빈 span이 빈 줄의 모양이다.
        return fits(i, &have.into_iter().map(|h| h.1).filter(|n| !n.is_empty()).last().unwrap_or_default());
    }
    let mut want = inks.iter().flat_map(|(n, i)| std::iter::repeat_n(i, *n as usize));
    have.into_iter().all(|(n, names)| (0..n).all(|_| want.next().is_none_or(|i| fits(i, &names))))
}

/// 원문 조각이 이미 화면의 모양 그대로인가.
pub(crate) fn untouched(map: &OdtMap, f: &Frag, inks: &Inks) -> bool {
    inks.is_empty() || same(runs_of(f), &settle(map.styles(), f.style.as_deref(), inks))
}

fn runs_of(f: &Frag) -> impl Iterator<Item = (usize, Vec<&str>)> {
    f.runs.iter().map(|(n, c)| (*n as usize, c.iter().map(String::as_str).collect()))
}

/// 저장본의 문단 `f`가 화면과 같게 보이는가. `inks`는 `settle`을 지난 것이다. 이름이 아니라 푼 모양을 견준다.
pub(super) fn matches(styles: &Styles, f: &Frag, inks: &Inks) -> bool {
    // 글이 없는 문단은 빈 줄 하나를 견준다.
    let (bare, empty) = (Chain::default(), hollow(inks).is_some());
    let len = |n: &u32| (*n as usize).max(usize::from(empty));
    let mut got = f.runs.iter().flat_map(|(n, c)| std::iter::repeat_n(c, len(n)));
    let mut last: Option<(&Ink, &Chain, bool)> = None;
    inks.iter().flat_map(|(n, i)| std::iter::repeat_n(i, len(n))).all(|i| {
        let Some(c) = got.next().or(empty.then_some(&bare)) else { return false };
        if let Some((a, b, ok)) = last {
            if std::ptr::eq(a, i) && Arc::ptr_eq(b, c) {
                return ok;
            }
        }
        let own = usize::from(i.tone != Tone::default());
        let framed = i.chain.as_ref().is_none_or(|w| c.len() == w.len() + own && c[..w.len()] == w[..]);
        let shown = match (&i.look, &i.chain) {
            (Some(l), Some(_)) => l.0.agrees(&resolved(styles, f.style.as_deref(), c, l.1, i)),
            // 감싼 스타일을 모르면 덧입힌 값만 본다.
            _ => {
                let got = styles.char_look(f.style.as_deref(), c, 1);
                got.with(&i.tone).agrees(&got)
            }
        };
        last = Some((i, c, framed && shown));
        framed && shown
    })
}

pub(super) fn points(hundredths: i32) -> String {
    let (sign, v) = (if hundredths < 0 { "-" } else { "" }, hundredths.unsigned_abs());
    let mut s = format!("{sign}{}.{:02}", v / 100, v % 100);
    while s.ends_with('0') {
        s.pop();
    }
    format!("{}pt", s.trim_end_matches('.'))
}

fn hex(rgb: u32) -> String {
    format!("#{rgb:06x}")
}

/// `style:text-properties`의 속성들.
fn attrs(t: &Tone) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut three = |name: &str, v: String| {
        out.push((format!("fo:{name}"), v.clone()));
        out.push((format!("style:{name}-asian"), v.clone()));
        out.push((format!("style:{name}-complex"), v));
    };
    if let Some(s) = t.size {
        three("font-size", points(s));
    }
    if let Some(b) = t.bold {
        three("font-weight", if b { "bold" } else { "normal" }.into());
    }
    if let Some(i) = t.italic {
        three("font-style", if i { "italic" } else { "normal" }.into());
    }
    let mut put = |name: &str, v: &str| out.push((name.to_owned(), v.to_owned()));
    let quoted = |f: &String| format!("'{f}'");
    if let Some(f) = &t.fonts.1 {
        put("fo:font-family", &quoted(f));
        put("style:font-family-complex", &quoted(f));
    }
    if let Some(f) = &t.fonts.0 {
        put("style:font-family-asian", &quoted(f));
    }
    match t.underline {
        Some(true) => {
            put("style:text-underline-style", "solid");
            put("style:text-underline-width", "auto");
            put("style:text-underline-color", "font-color");
        }
        Some(false) => put("style:text-underline-style", "none"),
        None => {}
    }
    match t.strike {
        Some(true) => {
            put("style:text-line-through-style", "solid");
            put("style:text-line-through-type", "single");
        }
        Some(false) => {
            put("style:text-line-through-style", "none");
            put("style:text-line-through-type", "none");
        }
        None => {}
    }
    match t.color {
        Some(Some(c)) => put("fo:color", &hex(c)),
        Some(None) => put("style:use-window-font-color", "true"),
        None => {}
    }
    if let Some(c) = t.shade {
        put("fo:background-color", &c.map_or("transparent".to_owned(), hex));
    }
    match t.script {
        Some(1..) => put("style:text-position", "super 58%"),
        Some(0) => put("style:text-position", "0% 100%"),
        Some(_) => put("style:text-position", "sub 58%"),
        None => {}
    }
    if let Some(r) = t.ratio {
        put("style:text-scale", &format!("{r}%"));
    }
    if let Some(s) = t.spacing {
        put("fo:letter-spacing", &if s == 0 { "normal".to_owned() } else { points(s) });
    }
    out
}

/// 되읽어 같은 값인가(따옴표나 쉼표가 든 글꼴 이름은 적을 수 없다).
fn readable(t: &Tone, attrs: &Attrs) -> bool {
    let fonts = [&t.fonts.0, &t.fonts.1].into_iter().flatten().all(|f| family(&format!("'{f}'")).as_ref() == Some(f) && !f.contains(['\'', '"']));
    let lengths = attrs.iter().filter(|a| a.1.ends_with("pt")).all(|a| [t.size, t.spacing].contains(&length(&a.1)));
    fonts && lengths && t.size.is_none_or(|s| s > 0) && t.ratio.is_none_or(|r| (50..=200).contains(&r))
}

/// 끼울 곳과 그 바이트.
pub(super) type Splice = (Range<usize>, Vec<u8>);

/// 새 자동 스타일들. 처음 쓰일 때 이름을 얻는다.
pub(super) struct Dyes<'a> {
    /// 받은 `content.xml`. 정의 없이 쓰이는 이름도 새 이름으로 쓰지 않는다: 그 글이 새 스타일을 입는다.
    xml: &'a str,
    styles: &'a Styles,
    used: RefCell<Vec<(Tone, String)>>,
    /// 글자가 아닌 것의 스타일: (갈래와 속성 요소, 이름).
    more: RefCell<Vec<((&'static str, String), String)>>,
    /// 쪽 나눔만 뺀 문단 스타일들.
    bred: RefCell<Vec<Bred>>,
    /// 화면의 문단 모양을 아는 쪽의 고침인가(`OdtEdits::inked`).
    exact: bool,
    /// 개체에 준 이름의 번호.
    names: RefCell<BTreeMap<&'static str, (String, usize)>>,
}

impl<'a> Dyes<'a> {
    pub fn new(map: &'a OdtMap, exact: bool) -> Dyes<'a> {
        Dyes { xml: map.xml(), styles: map.styles(), used: RefCell::default(), more: RefCell::default(), bred: RefCell::default(), exact, names: RefCell::default() }
    }

    pub fn exact(&self) -> bool {
        self.exact
    }

    /// `b`를 문서 머리에 적게 한다.
    pub fn breed(&self, b: &Bred) {
        let mut bred = self.bred.borrow_mut();
        if !bred.iter().any(|x| x.name == b.name) {
            bred.push(b.clone());
        }
    }

    pub fn styles(&self) -> &'a Styles {
        self.styles
    }

    fn written(&self, name: &str) -> bool {
        self.xml.contains(&format!("\"{name}\"")) || self.xml.contains(&format!("'{name}'"))
    }

    /// 덧입힐 것의 스타일 이름. 덧입힐 것이 없으면 `None`, 적을 수 없는 값이면 거절한다.
    pub fn name(&self, t: &Tone) -> Result<Option<String>, ErrorCode> {
        if *t == Tone::default() {
            return Ok(None);
        }
        let mut used = self.used.borrow_mut();
        if let Some((_, n)) = used.iter().find(|u| u.0 == *t) {
            return Ok(Some(n.clone()));
        }
        if !readable(t, &attrs(t)) {
            return Err(ErrorCode::OdtEditUnsupported);
        }
        let taken = |n: &String| self.styles.has_text(n) || self.written(n) || used.iter().any(|u| u.1 == *n);
        let name = (1..).map(|i| format!("BG{i}")).find(|n| !taken(n)).unwrap_or_default();
        used.push((t.clone(), name.clone()));
        Ok(Some(name))
    }

    /// 글자가 아닌 것(표와 칸)의 스타일 이름. 같은 것은 하나만 만든다.
    pub fn style(&self, family: &'static str, props: String) -> String {
        let mut more = self.more.borrow_mut();
        if let Some(m) = more.iter().find(|m| m.0 .0 == family && m.0 .1 == props) {
            return m.1.clone();
        }
        let taken = |n: &String| self.styles.has_named(family, n) || self.written(n) || (family == LIST && self.styles.lists.contains_key(n)) || more.iter().any(|m| m.0 .0 == family && m.1 == *n);
        let name = (1..).map(|i| format!("BG{i}")).find(|n| !taken(n)).unwrap_or_default();
        more.push(((family, props), name.clone()));
        name
    }

    /// 새 목록 스타일의 이름. 자리는 문단의 여백에 더해지는 옛 방식으로 적는다: 새 방식(`label-alignment`)에서는 문단 스타일의 여백이 목록의 자리를 없애거나
    /// 쓰이지 않아, 여백이 있는 본문을 목록으로 만들면 자리가 달라진다.
    pub fn list(&self, ordered: bool) -> String {
        let props = (1..=10).map(|n| {
            let place = format!("<style:list-level-properties text:space-before=\"{:.3}cm\" text:min-label-width=\"0.635cm\"/>", f64::from(n) * 0.635);
            if ordered {
                format!("<text:list-level-style-number text:level=\"{n}\" style:num-suffix=\".\" style:num-format=\"1\">{place}</text:list-level-style-number>")
            } else {
                let c = ['•', '◦', '▪'][(n as usize - 1) % 3];
                format!("<text:list-level-style-bullet text:level=\"{n}\" text:bullet-char=\"{c}\">{place}</text:list-level-style-bullet>")
            }
        });
        self.style(LIST, props.collect())
    }

    /// 새 개체의 이름: `first`가 준 이름부터 하나씩 센다.
    pub fn once(&self, stem: &'static str, first: impl FnOnce() -> String) -> String {
        let mut names = self.names.borrow_mut();
        let (name, n) = names.entry(stem).or_insert_with(|| (first(), 0));
        let from: usize = name.strip_prefix(stem).and_then(|n| n.parse().ok()).unwrap_or(1);
        *n += 1;
        format!("{stem}{}", from + *n - 1)
    }

    /// 새 스타일들을 문서 머리에 끼울 곳과 바이트. 새 스타일이 없으면 `None`.
    pub fn place(&self, xml: &str) -> Result<Option<Splice>, ErrorCode> {
        let (used, more, bred) = (self.used.borrow(), self.more.borrow(), self.bred.borrow());
        if used.is_empty() && more.is_empty() && bred.is_empty() {
            return Ok(None);
        }
        let spot = Spot::find(xml).ok_or(ErrorCode::OdtEditUnsupported)?;
        let mut out = spot.head;
        for (t, name) in used.iter() {
            out.push_str(&format!("<style:style{} style:name=\"{name}\" style:family=\"text\"><style:text-properties", spot.decls));
            for (k, v) in attrs(t) {
                out.push_str(&format!(" {k}=\"{}\"", v.replace('&', "&amp;").replace('<', "&lt;")));
            }
            out.push_str("/></style:style>");
        }
        for ((_, props), name) in more.iter().filter(|m| m.0 .0 == LIST) {
            out.push_str(&format!("<text:list-style{} xmlns:text=\"{TEXT_NS}\" style:name=\"{name}\">{props}</text:list-style>", spot.decls));
        }
        for ((family, props), name) in more.iter().filter(|m| m.0 .0 != LIST) {
            out.push_str(&format!("<style:style{} style:name=\"{name}\" style:family=\"{family}\">{props}</style:style>", spot.decls));
        }
        bred.iter().for_each(|b| out.push_str(&b.xml));
        out.push_str(&spot.tail);
        Ok(Some((spot.at, out.into_bytes())))
    }
}

/// 받은 문단 스타일에서 쪽 나눔만 뺀 새 스타일. 새 쪽에서 시작하는 문단을 나눈 뒷부분이 쓴다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Bred {
    pub name: String,
    /// 정의. 원문의 것에서 이름과 쪽 나눔만 다르다.
    xml: String,
}

/// 쪽을 나누는 자동 스타일 `from`에서 쪽 나눔만 뺀 것. 그 밖에 적힌 것이 없으면(부모 스타일과 같으면) `None`. 이름은 문서와 `from`만으로 정해진다.
pub(super) fn bred(map: &OdtMap, from: &str) -> Option<Bred> {
    let src = &map.xml()[map.break_at(from)?..];
    let taken = |n: &String| map.styles().has_named("paragraph", n) || map.xml().contains(&format!("\"{n}\"")) || map.xml().contains(&format!("'{n}'"));
    let name = (1..).map(|i| format!("{from}BG{i}")).find(|n| !taken(n))?;
    let mut w = Walker::with_ns(src, &map.ns);
    let (mut out, mut at, mut own) = (String::new(), 0, false);
    while let Some(ev) = w.next_ev().ok()? {
        let ends = match &ev.kind {
            EvKind::Open { name: kind, empty, .. } => {
                let (tag, head) = (&src[ev.range.clone()], ev.depth == 0);
                own |= !head && !kind.ends_with("-properties");
                for (n, whole) in attr_spans(tag).into_iter().filter(|(n, _)| !tag[n.clone()].starts_with("xmlns")) {
                    let put = match local(&tag[n.clone()]) {
                        "name" if head => format!("{}=\"{}\"", &tag[n.clone()], attr_value(&name)),
                        "master-page-name" if head => String::new(),
                        "break-before" | "break-after" | "page-number" if kind == "style:paragraph-properties" => String::new(),
                        "family" | "parent-style-name" | "display-name" if head => continue,
                        // LibreOffice가 고친 때를 적어 둔 것이다.
                        "rsid" | "paragraph-rsid" => continue,
                        _ => {
                            own = true;
                            continue;
                        }
                    };
                    // 뺀 속성 앞의 빈칸도 뺀다.
                    let from = ev.range.start + if put.is_empty() { tag[..whole.start].trim_end().len() } else { whole.start };
                    out.push_str(&src[at..from]);
                    out.push_str(&put);
                    at = ev.range.start + whole.end;
                }
                head && *empty
            }
            EvKind::Close { .. } => ev.depth == 0,
            _ => false,
        };
        if ends {
            out.push_str(&src[at..ev.range.end]);
            return own.then_some(Bred { name, xml: out });
        }
    }
    None
}

/// 자동 스타일 묶음의 끝.
struct Spot {
    at: Range<usize>,
    /// 새 스타일의 앞뒤에 놓을 것(빈 묶음을 풀거나 묶음을 새로 만든다).
    head: String,
    tail: String,
    /// 여기 걸리지 않은 이름공간 선언.
    decls: String,
}

impl Spot {
    fn find(xml: &str) -> Option<Spot> {
        let mut w = Walker::new(xml);
        let mut inside = None;
        while let Some(ev) = w.next_ev().ok()? {
            let plain = |at: Range<usize>, w: &Walker| Spot { at, head: String::new(), tail: String::new(), decls: decls(w) };
            match &ev.kind {
                EvKind::Open { name, qname, empty, .. } if name == "office:automatic-styles" && inside.is_none() => {
                    if *empty {
                        let tag = &xml[ev.range.clone()];
                        let head = format!("{}>", tag.strip_suffix("/>")?.trim_end());
                        return Some(Spot { head, tail: format!("</{qname}>"), ..plain(ev.range.clone(), &w) });
                    }
                    inside = Some(ev.depth);
                }
                EvKind::Close { .. } if inside == Some(ev.depth) => return Some(plain(ev.range.start..ev.range.start, &w)),
                EvKind::Open { name, qname, .. } if name == "office:body" => {
                    let own = qname.strip_suffix("body")?;
                    let (head, tail) = (format!("<{own}automatic-styles>"), format!("</{own}automatic-styles>"));
                    return Some(Spot { head, tail, ..plain(ev.range.start..ev.range.start, &w) });
                }
                _ => {}
            }
        }
        None
    }
}

/// `style:`과 `fo:`가 제 이름공간에 걸려 있지 않으면 그 선언.
fn decls(w: &Walker) -> String {
    let bound = |p: &str, uri: &str| w.ns_in_scope().iter().rev().find(|n| n.0 == p).is_some_and(|n| n.1 == uri);
    [("style", STYLE_NS), ("fo", FO_NS)].into_iter().filter(|(p, uri)| !bound(p, uri)).map(|(p, uri)| format!(" xmlns:{p}=\"{uri}\"")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_written_as_lengths_and_colours() {
        assert_eq!([points(1050), points(1200), points(-5), points(0)], ["10.5pt", "12pt", "-0.05pt", "0pt"]);
        assert_eq!(hex(0xFF), "#0000ff");
        let t = Tone { fonts: (Some("가'나".into()), None), ..Tone::default() };
        assert!(!readable(&t, &attrs(&t)));
        let t = Tone { size: Some(1050), spacing: Some(-31), fonts: (Some("함초롬바탕".into()), None), ..Tone::default() };
        assert!(readable(&t, &attrs(&t)));
    }

    /// 묶음이 비었거나 없거나 접두어가 달라도 자리를 찾는다.
    #[test]
    fn the_spot_is_found_in_any_head() {
        let ns = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"";
        let full = format!("<office:d {ns} xmlns:style=\"{STYLE_NS}\"><office:automatic-styles><a/></office:automatic-styles><office:body/></office:d>");
        let s = Spot::find(&full).unwrap();
        assert_eq!((&full[..s.at.start], s.at.len(), s.decls.as_str()), (&full[..full.find("</office:auto").unwrap()], 0, &*format!(" xmlns:fo=\"{FO_NS}\"")));
        let none = "<o:d xmlns:o=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"><o:automatic-styles /><o:body/></o:d>";
        let s = Spot::find(none).unwrap();
        assert_eq!((&none[s.at.clone()], &*s.head, &*s.tail), ("<o:automatic-styles />", "<o:automatic-styles>", "</o:automatic-styles>"));
        let none = none.replace("<o:automatic-styles />", "");
        let s = Spot::find(&none).unwrap();
        assert_eq!((s.at.start, &*s.head), (none.find("<o:body").unwrap(), "<o:automatic-styles>"));
        assert!(Spot::find("<x/>").is_none());
    }
}
