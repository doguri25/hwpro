//! ODT의 스타일을 풀어 문단과 글자마다의 모양을 정한다(보이기만 한다. 저장은 원문 바이트를 고친다).
//!
//! 스타일은 두 곳에 있다: `styles.xml`(기본값과 이름 있는 스타일)과 `content.xml`의 자동 스타일. 문단의 글자 모양은 기본값 → 부모부터 자기까지의
//! 문단 스타일 → 감싼 `text:span`들의 스타일 차례로 덮어쓴 것이다. 한글과 영문의 값이 따로 있으면(`fo:font-size`와 `style:font-size-asian`)
//! 한글이 든 구간은 한글 쪽을 따른다.
//!
//! 읽지 못하는 값은 없는 것으로 본다: 모양 때문에 문서를 못 여는 일은 없다.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use super::lists::{ListAt, ListStyle};
use super::read::{Frag, FragKind, Span, STANDARD};
use super::scan::{EvKind, Walker};
use super::table::OdtTable;
use super::OdtMap;
use crate::engine::lists::{LevelLook, ListSpot};
use crate::engine::looks::{BlockLook, CellLook, CharLook, FlowLook, Line, Looks, PageLook, ParaLook, Side, Skin, Stroke, StrokeKind, Tone, Valign};

/// 문단 안 구간을 감싼 스타일 이름들(바깥부터).
pub(crate) type Chain = Arc<[String]>;

/// 스타일 사슬이 서로를 가리키는 잘못된 문서에서도 끝나게 하는 한도.
const MAX_PARENTS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Size {
    /// 1/100pt.
    Points(i32),
    /// 부모의 %.
    Percent(i32),
}

/// 한글·영문이 따로인 값.
type Pair<T> = [Option<T>; 2];
const LATIN: usize = 0;
pub(crate) const ASIAN: usize = 1;

#[derive(Debug, Clone, Default)]
struct TextProps {
    size: Pair<Size>,
    bold: Pair<bool>,
    italic: Pair<bool>,
    font: Pair<String>,
    underline: Option<bool>,
    strike: Option<bool>,
    /// `None`인 안쪽 값은 '저절로'(기본 색)다.
    color: Option<Option<u32>>,
    shade: Option<Option<u32>>,
    script: Option<i8>,
    ratio: Option<u8>,
    /// 자간(1/100pt).
    spacing: Option<i32>,
}

#[derive(Debug, Clone, Default)]
struct ParaProps {
    side: Option<Side>,
    left: Option<i32>,
    right: Option<i32>,
    indent: Option<i32>,
    above: Option<i32>,
    below: Option<i32>,
    line: Option<Line>,
    shade: Option<Option<u32>>,
    edges: [Option<Option<Stroke>>; 4],
    new_page: Option<bool>,
}

#[derive(Debug, Clone, Default)]
struct CellProps {
    fill: Option<Option<u32>>,
    lines: [Option<Option<Stroke>>; 4],
    valign: Option<Option<Valign>>,
}

#[derive(Debug, Clone, Default)]
struct Style {
    /// 문단이나 글자 하나에만 걸리는 자동 스타일인가.
    auto: bool,
    parent: Option<String>,
    text: TextProps,
    para: ParaProps,
    cell: CellProps,
    pic: PicProps,
}

/// 그림 틀의 스타일에서 그림을 자르고 뒤집는 것(적힌 그대로).
#[derive(Debug, Clone, Default)]
struct PicProps {
    clip: Option<String>,
    mirror: Option<String>,
}

/// 문서의 스타일 모두.
#[derive(Debug, Default)]
pub(super) struct Styles {
    /// (갈래, 이름) → 스타일. 자동 스타일이 같은 이름의 이름 있는 스타일보다 앞선다.
    named: HashMap<(String, String), Style>,
    defaults: HashMap<String, Style>,
    /// `style:font-face`의 이름 → 글꼴 이름.
    faces: HashMap<String, String>,
    /// 쪽 틀 이름 → 쪽.
    layouts: HashMap<String, PageLook>,
    /// 마스터 쪽 이름 → 쪽 틀 이름.
    masters: HashMap<String, String>,
    first_master: Option<String>,
    /// 목록 스타일. 자동 스타일이 같은 이름의 이름 있는 스타일보다 앞선다.
    pub lists: BTreeMap<String, ListStyle>,
    /// 테두리를 두른 문단 스타일들. 처음 물을 때 푼다.
    edged: OnceLock<HashSet<String>>,
}

/// 길이 → HU(1/7200in). `%`나 모르는 단위면 None.
pub(super) fn length(v: &str) -> Option<i32> {
    let v = v.trim();
    let at = v.find(|c: char| c.is_ascii_alphabetic() || c == '%')?;
    let n: f64 = v[..at].trim().parse().ok()?;
    let unit = match &v[at..] {
        "in" | "inch" => 7200.0,
        "cm" => 7200.0 / 2.54,
        "mm" => 720.0 / 2.54,
        "pt" => 100.0,
        "pc" => 1200.0,
        "px" => 75.0,
        _ => return None,
    };
    let hu = (n * unit).round();
    (hu.abs() < 1_000_000.0).then_some(hu as i32)
}

fn percent(v: &str) -> Option<i32> {
    let n: f64 = v.trim().strip_suffix('%')?.trim().parse().ok()?;
    (0.0..=10_000.0).contains(&n).then(|| n.round() as i32)
}

fn color(v: &str) -> Option<u32> {
    let hex = v.trim().strip_prefix('#')?;
    (hex.len() == 6).then(|| u32::from_str_radix(hex, 16).ok()).flatten()
}

fn weight(v: &str) -> bool {
    v == "bold" || v.parse::<u32>().is_ok_and(|n| n >= 600)
}

/// `0.05pt solid #000000`, `none`.
fn stroke(v: &str) -> Option<Stroke> {
    let mut s = Stroke { width: 0, color: 0, kind: StrokeKind::Solid };
    for w in v.split_ascii_whitespace() {
        match w {
            "none" | "hidden" => return None,
            "solid" => {}
            "dashed" => s.kind = StrokeKind::Dash,
            "dotted" => s.kind = StrokeKind::Dot,
            "double" => s.kind = StrokeKind::Double,
            _ => match (color(w), length(w)) {
                (Some(c), _) => s.color = c,
                (_, Some(l)) => s.width = l.max(0) as u32,
                _ => {}
            },
        }
    }
    (s.width > 0).then_some(s)
}

/// 글꼴 이름을 감싼 따옴표와 대체 글꼴을 뗀다: `'함초롬바탕', serif`.
pub(super) fn family(v: &str) -> Option<String> {
    let first = v.split(',').next()?.trim().trim_matches(['\'', '"']).trim();
    (!first.is_empty() && first.chars().count() <= 100).then(|| first.to_owned())
}

pub(super) type Attrs = [(String, String)];

fn attr<'a>(attrs: &'a Attrs, name: &str) -> Option<&'a str> {
    attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.trim())
}

impl TextProps {
    fn read(&mut self, a: &Attrs) {
        let get = |n: &str| attr(a, n);
        for (i, tail) in [(LATIN, ""), (ASIAN, "-asian")] {
            let own = |fo: &str, st: &str| get(&if i == LATIN { fo.to_owned() } else { format!("{st}{tail}") });
            if let Some(v) = own("fo:font-size", "style:font-size") {
                self.size[i] = percent(v).map(Size::Percent).or_else(|| length(v).map(Size::Points));
            }
            if let Some(v) = own("fo:font-weight", "style:font-weight") {
                self.bold[i] = Some(weight(v));
            }
            if let Some(v) = own("fo:font-style", "style:font-style") {
                self.italic[i] = Some(v == "italic" || v == "oblique");
            }
            // 글꼴 이름표(`style:font-name`)가 글꼴 이름보다 앞선다. 이름표는 `@`를 붙여 두었다가 다 읽은 뒤 푼다.
            if let Some(v) = get(&format!("style:font-name{tail}")) {
                self.font[i] = Some(format!("@{v}"));
            } else if let Some(v) = own("fo:font-family", "style:font-family") {
                self.font[i] = family(v);
            }
        }
        if let Some(v) = get("style:text-underline-style") {
            self.underline = Some(v != "none");
        }
        if let Some(v) = get("style:text-line-through-style") {
            self.strike = Some(v != "none");
        } else if let Some(v) = get("style:text-line-through-type") {
            self.strike = Some(v != "none");
        }
        if get("style:use-window-font-color") == Some("true") {
            self.color = Some(None);
        } else if let Some(v) = get("fo:color") {
            self.color = Some(color(v));
        }
        if let Some(v) = get("fo:background-color") {
            self.shade = Some(color(v));
        }
        if let Some(v) = get("style:text-position") {
            let up = v.split_ascii_whitespace().next().unwrap_or_default();
            self.script = Some(match up {
                "super" => 1,
                "sub" => -1,
                _ => up.trim_end_matches('%').parse::<f64>().map_or(0, |n| if n > 0.0 { 1 } else if n < 0.0 { -1 } else { 0 }),
            });
        }
        if let Some(v) = get("style:text-scale").and_then(percent) {
            self.ratio = u8::try_from(v.clamp(50, 200)).ok();
        }
        if let Some(v) = get("fo:letter-spacing") {
            self.spacing = Some(length(v).unwrap_or(0));
        }
    }
}

impl ParaProps {
    fn read(&mut self, a: &Attrs) {
        let get = |n: &str| attr(a, n);
        if let Some(v) = get("fo:text-align") {
            self.side = match v {
                "start" | "left" => Some(Side::Left),
                "center" => Some(Side::Center),
                "end" | "right" => Some(Side::Right),
                "justify" => Some(Side::Justify),
                _ => self.side,
            };
        }
        let all = get("fo:margin").and_then(length);
        for (slot, name) in [
            (&mut self.left, "fo:margin-left"),
            (&mut self.right, "fo:margin-right"),
            (&mut self.above, "fo:margin-top"),
            (&mut self.below, "fo:margin-bottom"),
        ] {
            *slot = get(name).and_then(length).or(all).or(*slot);
        }
        if let Some(v) = get("fo:text-indent").and_then(length) {
            self.indent = Some(v);
        }
        if let Some(v) = get("fo:line-height") {
            self.line = percent(v).map(Line::Percent).or_else(|| length(v).map(Line::Fixed)).or_else(|| (v == "normal").then_some(Line::Percent(100)));
        } else if let Some(v) = get("style:line-height-at-least").and_then(length) {
            self.line = Some(Line::AtLeast(v));
        }
        if let Some(v) = get("fo:background-color") {
            self.shade = Some(color(v));
        }
        borders(a, &mut self.edges);
        if let Some(v) = get("fo:break-before") {
            self.new_page = Some(v == "page");
        }
    }
}

/// 왼쪽, 오른쪽, 위, 아래 테두리.
fn borders(a: &Attrs, slots: &mut [Option<Option<Stroke>>; 4]) {
    let all = attr(a, "fo:border").map(stroke);
    for (slot, name) in slots.iter_mut().zip(["fo:border-left", "fo:border-right", "fo:border-top", "fo:border-bottom"]) {
        *slot = attr(a, name).map(stroke).or(all).or(*slot);
    }
}

impl CellProps {
    fn read(&mut self, a: &Attrs) {
        let get = |n: &str| attr(a, n);
        if let Some(v) = get("fo:background-color") {
            self.fill = Some(color(v));
        }
        borders(a, &mut self.lines);
        if let Some(v) = get("style:vertical-align") {
            self.valign = Some(match v {
                "middle" => Some(Valign::Middle),
                "bottom" => Some(Valign::Bottom),
                _ => None,
            });
        }
    }
}

fn page(a: &Attrs) -> Option<PageLook> {
    let get = |n: &str| attr(a, n).and_then(length);
    let (width, height) = (get("fo:page-width")?, get("fo:page-height")?);
    let all = get("fo:margin");
    let side = |n: &str| get(n).or(all).unwrap_or(0).clamp(0, 60_000) as u32;
    let margins = [side("fo:margin-left"), side("fo:margin-right"), side("fo:margin-top"), side("fo:margin-bottom")];
    let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    // 글이 들어갈 자리가 없는 쪽은 따르지 않는다.
    let fits = |whole: u32, a: u32, b: u32| (7_200..=300_000).contains(&whole) && whole >= a + b + 5_000;
    (fits(width, margins[0], margins[1]) && fits(height, margins[2], margins[3])).then_some(PageLook { width, height, margins })
}

impl Styles {
    /// `styles.xml`이나 `content.xml`을 훑어 스타일을 더한다. 잘못된 곳을 만나면 거기까지 읽은 것만 쓴다.
    pub fn read(&mut self, xml: &str) {
        let mut w = Walker::new(xml);
        // 열린 스타일: (갈래, 이름. 기본값이면 None).
        let mut open: Option<(String, Option<String>)> = None;
        let mut layout: Option<String> = None;
        // 열린 목록 스타일의 이름과 그 안의 열린 수준.
        let (mut list, mut level) = (None::<String>, None::<usize>);
        let mut auto = false;
        while let Ok(Some(ev)) = w.next_ev() {
            let EvKind::Open { name, attrs, .. } = &ev.kind else { continue };
            match name.as_str() {
                // 본문에는 스타일이 없다.
                "office:body" => break,
                "office:styles" => auto = false,
                "office:automatic-styles" => auto = true,
                "style:font-face" => {
                    if let (Some(n), Some(f)) = (attr(attrs, "style:name"), attr(attrs, "svg:font-family").and_then(family)) {
                        self.faces.insert(n.to_owned(), f);
                    }
                }
                "style:style" | "style:default-style" => {
                    let kind = attr(attrs, "style:family").unwrap_or_default().to_owned();
                    let own = (name == "style:style").then(|| attr(attrs, "style:name").unwrap_or_default().to_owned());
                    if let Some(n) = &own {
                        let parent = attr(attrs, "style:parent-style-name").map(str::to_owned);
                        self.named.insert((kind.clone(), n.clone()), Style { parent, auto, ..Style::default() });
                    }
                    open = Some((kind, own));
                }
                "style:page-layout" => layout = attr(attrs, "style:name").map(str::to_owned),
                "style:page-layout-properties" => {
                    if let (Some(n), Some(p)) = (layout.take(), page(attrs)) {
                        self.layouts.insert(n, p);
                    }
                }
                "style:master-page" => {
                    if let (Some(n), Some(l)) = (attr(attrs, "style:name"), attr(attrs, "style:page-layout-name")) {
                        self.first_master.get_or_insert_with(|| n.to_owned());
                        self.masters.insert(n.to_owned(), l.to_owned());
                    }
                    open = None;
                }
                "style:text-properties" | "style:paragraph-properties" | "style:table-cell-properties" | "style:graphic-properties" => {
                    let Some((kind, own)) = &open else { continue };
                    let style = match own {
                        Some(n) => self.named.entry((kind.clone(), n.clone())).or_default(),
                        None => self.defaults.entry(kind.clone()).or_default(),
                    };
                    match name.as_str() {
                        "style:text-properties" => style.text.read(attrs),
                        "style:paragraph-properties" => style.para.read(attrs),
                        "style:graphic-properties" => {
                            style.pic.clip = attr(attrs, "fo:clip").map(str::to_owned);
                            style.pic.mirror = attr(attrs, "style:mirror").map(str::to_owned);
                        }
                        _ => style.cell.read(attrs),
                    }
                }
                "text:list-style" => {
                    (open, level) = (None, None);
                    list = attr(attrs, "style:name").map(str::to_owned);
                    if let Some(n) = &list {
                        self.lists.insert(n.clone(), ListStyle::default());
                    }
                }
                "style:list-level-properties" | "style:list-level-label-alignment" => {
                    if let Some((s, d)) = list.as_ref().and_then(|n| self.lists.get_mut(n)).zip(level) {
                        s.place(d, name, attrs);
                    }
                }
                n if n.starts_with("text:list-level-style-") => {
                    open = None;
                    level = list.as_ref().and_then(|l| self.lists.get_mut(l)).and_then(|s| s.open(n, attrs));
                }
                "text:outline-style" => (open, list) = (None, None),
                // 목록·번호 스타일의 안쪽 값은 문단의 것이 아니다.
                n if n.starts_with("text:") || n.starts_with("number:") || n.starts_with("draw:") => open = None,
                _ => {}
            }
        }
        self.lists.values_mut().for_each(ListStyle::settle);
    }

    /// 부모부터 자기까지.
    fn chain(&self, kind: &str, name: Option<&str>) -> Vec<&Style> {
        let mut out = Vec::new();
        let mut name = name.map(str::to_owned);
        while let Some(s) = name.take().and_then(|n| self.named.get(&(kind.to_owned(), n))) {
            out.push(s);
            if out.len() >= MAX_PARENTS {
                break;
            }
            name = s.parent.clone();
        }
        out.reverse();
        out
    }

    fn font(&self, v: &Option<String>) -> Option<String> {
        match v.as_deref()?.strip_prefix('@') {
            Some(n) => self.faces.get(n).cloned().or_else(|| family(n)),
            None => v.clone(),
        }
    }

    /// 문단 스타일 `para`의 문단 안 구간 하나의 글자 모양. `side`는 볼 쪽(한글·영문)이다.
    pub fn char_look(&self, para: Option<&str>, spans: &[String], side: usize) -> CharLook {
        let default = self.defaults.get("paragraph");
        let mut all: Vec<&Style> = default.into_iter().collect();
        all.extend(self.chain("paragraph", para));
        for s in spans {
            all.extend(self.chain("text", Some(s)));
        }
        let mut size = [None::<i32>; 2];
        let mut p = TextProps::default();
        for t in all.iter().map(|s| &s.text) {
            for i in [LATIN, ASIAN] {
                size[i] = match t.size[i] {
                    Some(Size::Points(v)) => Some(v),
                    Some(Size::Percent(v)) => Some(size[i].unwrap_or(1200) * v / 100),
                    None => size[i],
                };
                p.bold[i] = t.bold[i].or(p.bold[i]);
                p.italic[i] = t.italic[i].or(p.italic[i]);
                if t.font[i].is_some() {
                    p.font[i].clone_from(&t.font[i]);
                }
            }
            p.underline = t.underline.or(p.underline);
            p.strike = t.strike.or(p.strike);
            p.color = t.color.or(p.color);
            p.shade = t.shade.or(p.shade);
            p.script = t.script.or(p.script);
            p.ratio = t.ratio.or(p.ratio);
            p.spacing = t.spacing.or(p.spacing);
        }
        // 그쪽 값이 없으면 다른 쪽을 본다.
        let size = size[side].or(size[1 - side]).filter(|s| *s > 0);
        fn pick<T: Copy>(v: Pair<T>, side: usize) -> Option<T> {
            v[side].or(v[1 - side])
        }
        CharLook {
            size,
            bold: pick(p.bold, side),
            italic: pick(p.italic, side),
            underline: p.underline.unwrap_or(false),
            strike: p.strike.unwrap_or(false),
            color: p.color.flatten(),
            shade: p.shade.flatten(),
            fonts: (self.font(&p.font[ASIAN]), self.font(&p.font[LATIN])),
            script: p.script.unwrap_or(0),
            ratio: p.ratio,
            spacing: p.spacing.filter(|s| *s != 0).map(|s| gap_percent(s, size)),
        }
    }

    /// 그림 틀의 스타일 `style`이 정하는 (`fo:clip`, `style:mirror`).
    pub fn picture(&self, style: Option<&str>) -> (Option<&str>, Option<&str>) {
        let all = || self.defaults.get("graphic").into_iter().chain(self.chain("graphic", style));
        (all().filter_map(|s| s.pic.clip.as_deref()).next_back(), all().filter_map(|s| s.pic.mirror.as_deref()).next_back())
    }

    /// 글자 스타일 `name`이 있는가.
    pub fn has_text(&self, name: &str) -> bool {
        self.has_named("text", name)
    }

    pub fn has_named(&self, family: &str, name: &str) -> bool {
        self.named.contains_key(&(family.to_owned(), name.to_owned()))
    }

    pub(super) fn para_look(&self, para: Option<&str>) -> ParaLook {
        let mut p = ParaProps::default();
        for t in self.defaults.get("paragraph").into_iter().chain(self.chain("paragraph", para)).map(|s| &s.para) {
            p.side = t.side.or(p.side);
            p.left = t.left.or(p.left);
            p.right = t.right.or(p.right);
            p.indent = t.indent.or(p.indent);
            p.above = t.above.or(p.above);
            p.below = t.below.or(p.below);
            p.line = t.line.or(p.line);
            p.shade = t.shade.or(p.shade);
            for (now, new) in p.edges.iter_mut().zip(t.edges) {
                *now = new.or(*now);
            }
        }
        // 쪽 나누기는 그 문단의 스타일에만 걸린 것을 본다: 부모의 것은 이어받지만 드물고, 새 문단마다 쪽이 바뀌어 보이면 안 된다.
        let new_page = self.chain("paragraph", para).last().and_then(|s| s.para.new_page).unwrap_or(false);
        ParaLook {
            side: p.side,
            left: p.left.unwrap_or(0),
            right: p.right.unwrap_or(0),
            indent: p.indent.unwrap_or(0),
            above: p.above,
            below: p.below,
            line: p.line,
            shade: p.shade.flatten(),
            edges: p.edges.map(Option::flatten),
            new_page,
            list: None,
        }
    }

    /// 문단 스타일 `style`이 화면에 그리지 않는 테두리를 두르는가. 새 문단은 다른 본보기가 있으면 이런 문단을 닮지 않는다.
    pub(super) fn edged(&self, style: Option<&str>) -> bool {
        let own = |s: Option<&str>| self.para_look(s).edges != [None; 4];
        let all = self.edged.get_or_init(|| self.named.keys().filter(|(family, name)| family == "paragraph" && own(Some(name))).map(|k| k.1.clone()).collect());
        style.map_or_else(|| own(None), |s| all.contains(s))
    }

    /// 목록 안의 문단. 기호와 글의 자리는 목록 스타일이 정한다. 문단의 여백은 LibreOffice가 하는 대로 따른다: 새 방식(`label-alignment`)의 목록에서는
    /// 그 문단에만 걸린 것(자동 스타일)이 목록의 것을 대신하고, 옛 방식에서는 목록의 것에 더해진다.
    pub(super) fn item_look(&self, para: Option<&str>, at: &ListAt) -> ParaLook {
        let look = self.para_look(para);
        let level = self.lists.get(&at.style).and_then(|s| s.level(usize::from(at.spot.depth)));
        let (head, text) = match level {
            Some(l) if l.aligned => {
                let own = self.chain("paragraph", para).last().filter(|s| s.auto).map_or((None, None), |s| (s.para.left, s.para.indent));
                let text = own.0.unwrap_or(l.text);
                (text + own.1.unwrap_or(l.head - l.text), text)
            }
            _ => {
                let (head, text) = level.map_or((0, 0), |l| (l.head, l.text));
                (head + look.left + look.indent, text + look.left)
            }
        };
        ParaLook { left: if at.spot.follow { text } else { head }.max(0), indent: 0, list: Some(ListSpot { start: None, ..at.spot }), ..look }
    }

    pub(super) fn cell_look(&self, style: Option<&str>) -> (Skin, Option<Valign>) {
        let mut c = CellProps::default();
        let mut seen = false;
        for s in self.defaults.get("table-cell").into_iter().chain(self.chain("table-cell", style)) {
            c.fill = s.cell.fill.or(c.fill);
            for (now, new) in c.lines.iter_mut().zip(s.cell.lines) {
                *now = new.or(*now);
            }
            c.valign = s.cell.valign.or(c.valign);
            seen = true;
        }
        // 스타일이 있는 칸에 선이 없으면 선이 없는 칸이다. 스타일을 모르는 칸은 기본 선으로 둔다.
        let lines = seen.then(|| c.lines.map(Option::flatten));
        (Skin { fill: c.fill.flatten(), lines }, c.valign.flatten())
    }

    /// 첫 문단의 마스터 쪽. 문단이 말하지 않으면 `Standard`나 첫 마스터 쪽이다.
    fn page(&self) -> Option<PageLook> {
        let of = |m: &str| self.masters.get(m).and_then(|l| self.layouts.get(l)).copied();
        of("Standard").or_else(|| of(self.first_master.as_deref()?))
    }
}

/// 자간(1/100pt)을 글자 크기의 %로.
fn gap_percent(gap: i32, size: Option<i32>) -> i8 {
    let size = size.unwrap_or(1100).max(1);
    ((gap * 100 + gap.signum() * size / 2) / size).clamp(-50, 50) as i8
}

impl CharLook {
    /// `t`를 덧입힌 모양.
    pub(super) fn with(&self, t: &Tone) -> CharLook {
        let size = t.size.or(self.size);
        CharLook {
            size,
            bold: t.bold.or(self.bold),
            italic: t.italic.or(self.italic),
            underline: t.underline.unwrap_or(self.underline),
            strike: t.strike.unwrap_or(self.strike),
            color: t.color.unwrap_or(self.color),
            shade: t.shade.unwrap_or(self.shade),
            fonts: (t.fonts.0.clone().or_else(|| self.fonts.0.clone()), t.fonts.1.clone().or_else(|| self.fonts.1.clone())),
            script: t.script.unwrap_or(self.script),
            ratio: t.ratio.or(self.ratio),
            spacing: t.spacing.map_or(self.spacing, |s| Some(gap_percent(s, size))),
        }
    }

    /// 화면에서 같게 보이는가. 자간은 %로 옮기며 1만큼 어긋날 수 있다.
    pub(super) fn agrees(&self, got: &CharLook) -> bool {
        let gap = |l: &CharLook| i32::from(l.spacing.unwrap_or(0));
        let near = (gap(self) - gap(got)).abs() <= 1;
        lacking(got, &CharLook { spacing: if near { got.spacing } else { self.spacing }, ..self.clone() }, &Tone::default()) == Tone::default()
    }
}

/// `have`를 `want`로 보이게 하려면 덧입힐 것. 원하는 값을 모르면 덧입히지 않는다. `own`은 사용자가 덧입힌 것이다.
pub(super) fn lacking(have: &CharLook, want: &CharLook, own: &Tone) -> Tone {
    fn new<T: PartialEq + Clone>(want: &Option<T>, have: &Option<T>) -> Option<T> {
        want.clone().filter(|w| have.as_ref() != Some(w))
    }
    // 말하지 않은 굵기와 기울임은 보통이다: 바탕이 켜 두었으면 끈다.
    let off = |want: Option<bool>, have: Option<bool>| (want.is_none() && have == Some(true)).then_some(false);
    let gap = want.spacing.unwrap_or(0);
    Tone {
        size: new(&want.size, &have.size),
        bold: new(&want.bold, &have.bold).or(off(want.bold, have.bold)),
        italic: new(&want.italic, &have.italic).or(off(want.italic, have.italic)),
        underline: (want.underline != have.underline).then_some(want.underline),
        strike: (want.strike != have.strike).then_some(want.strike),
        color: (want.color != have.color).then_some(want.color),
        shade: (want.shade != have.shade).then_some(want.shade),
        fonts: (new(&want.fonts.0, &have.fonts.0), new(&want.fonts.1, &have.fonts.1)),
        script: (want.script != have.script).then_some(want.script),
        ratio: Some(want.ratio.unwrap_or(100)).filter(|r| *r != have.ratio.unwrap_or(100)),
        // 크기가 달라지면 %가 같아도 길이는 다르다. 사용자가 바꾼 것은 그대로 적는다.
        spacing: own.spacing.or_else(|| (gap != have.spacing.unwrap_or(0)).then_some(i32::from(gap) * want.size.unwrap_or(1100) / 100)),
    }
}

/// 화면의 글자 모양 하나가 나온 곳: 감싼 스타일들, 본 쪽(한글·영문), 그 모양.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Root {
    pub chain: Chain,
    pub side: usize,
    pub look: CharLook,
}

/// 모양 표: 같은 모양은 한 번호다.
struct Pool<T> {
    all: Vec<T>,
    at: HashMap<T, usize>,
}

impl<T: Clone + Eq + std::hash::Hash> Pool<T> {
    fn id(&mut self, v: T) -> usize {
        *self.at.entry(v).or_insert_with_key(|k| {
            self.all.push(k.clone());
            self.all.len() - 1
        })
    }
}

/// 글자마다 볼 쪽. 한글·한자는 한글 쪽, 영문자와 숫자는 영문 쪽이고, 공백과 문장 부호는 앞 글자(없으면 뒤 글자)를 따른다.
pub(crate) fn sides(text: &str) -> Vec<usize> {
    let own = |c: char| match c {
        _ if c.is_ascii_alphanumeric() => Some(LATIN),
        _ if c as u32 >= 0x1100 && c.is_alphanumeric() => Some(ASIAN),
        _ => None,
    };
    let mut last = text.chars().find_map(own).unwrap_or(ASIAN);
    text.chars()
        .map(|c| {
            last = own(c).unwrap_or(last);
            last
        })
        .collect()
}

/// 이보다 많은 문단 모양은 스타일마다 가르지 않는다: 화면 문서의 문단 모양이 많을수록 고칠 때마다 느려지고, 65,535개를 넘을 수 없다.
const MANY_PARAS: usize = 4_000;

struct Maker<'a> {
    styles: &'a Styles,
    /// 모습이 같아도 감싼 스타일이 다르면 따로 센다: 저장할 때 글자마다 어느 스타일로 감쌀지 화면에서 되읽는다.
    chars: Pool<Root>,
    /// 문단도 스타일의 이름마다 따로 센다: 글자 모양이나 화면에 그리지 않는 테두리만 다른 스타일이 하나로 섞이면 새 문단이 엉뚱한 스타일로 저장된다.
    paras: Pool<(Option<String>, ParaLook)>,
    /// 문단 스타일 이름 → 문단 모양 번호.
    seen: HashMap<Option<String>, usize>,
}

impl Maker<'_> {
    fn char_id(&mut self, style: Option<&str>, chain: &Chain, side: usize) -> usize {
        self.chars.id(Root { chain: chain.clone(), side, look: self.styles.char_look(style, chain, side) })
    }

    fn para_id(&mut self, style: Option<&str>, look: ParaLook) -> usize {
        let own = (self.paras.all.len() < MANY_PARAS).then(|| style.unwrap_or_default().to_owned());
        self.paras.id((own, look))
    }

    /// 스타일이 `style`인 빈 문단.
    fn bare(&mut self, style: Option<&str>) -> BlockLook {
        let para = self.para_id(style, self.styles.para_look(style));
        let [rest_latin, rest] = [LATIN, ASIAN].map(|side| self.char_id(style, &Chain::default(), side));
        BlockLook { para, runs: Vec::new(), rest, rest_latin }
    }

    fn frag(&mut self, f: &Frag) -> BlockLook {
        let style = f.style.as_deref();
        let para = match (&f.list, self.seen.get(&f.style)) {
            (Some(at), _) => self.para_id(style, self.styles.item_look(style, at)),
            (None, Some(p)) => *p,
            (None, None) => {
                let p = self.para_id(style, self.styles.para_look(style));
                self.seen.insert(f.style.clone(), p);
                p
            }
        };
        let mut runs: Vec<(u32, usize)> = Vec::with_capacity(f.runs.len());
        let mut sides = sides(&f.plain_text).into_iter();
        for (n, chain) in &f.runs {
            if *n == 0 {
                runs.push((0, self.char_id(style, chain, ASIAN)));
            }
            let mut last = None;
            for side in sides.by_ref().take(*n as usize) {
                match runs.last_mut() {
                    Some((n, _)) if last == Some(side) => *n += 1,
                    _ => runs.push((1, self.char_id(style, chain, side))),
                }
                last = Some(side);
            }
        }
        let rest = self.char_id(style, &Chain::default(), ASIAN);
        let rest_latin = self.char_id(style, &Chain::default(), LATIN);
        BlockLook { para, runs, rest, rest_latin }
    }

    fn flow(&mut self, map: &OdtMap) -> Vec<FlowLook> {
        let mut out = Vec::new();
        for (i, s) in map.spans.iter().enumerate() {
            let Span::Frag(f) = s else { continue };
            if !f.shown {
                continue;
            }
            out.push(match (map.table(i), f.kind) {
                (Some(t), _) => FlowLook::Table(self.table(t)),
                (None, FragKind::Locked) => FlowLook::Plain,
                (None, _) => FlowLook::Para(self.frag(f)),
            });
        }
        out
    }

    fn table(&mut self, t: &OdtTable) -> Vec<CellLook> {
        let cell = |g: &super::table::GridCell| {
            let Some(c) = g.cell.map(|c| &t.cells[c]) else { return CellLook::default() };
            let (skin, valign) = self.styles.cell_look(c.style.as_deref());
            let paras = self.flow(&c.map).into_iter().map_while(|f| if let FlowLook::Para(b) = f { Some(b) } else { None });
            let paras = paras.collect();
            // 새 칸은 이 칸이 잠겼어도(목록이나 제목이 들어서) 저장본이 이을 스타일을 입는다.
            let heir = super::blocks::cell_heir(&c.map).map_or(Some(STANDARD), |f| f.style.as_deref());
            CellLook { paras, skin, valign, heir: Some(self.bare(heir)) }
        };
        t.grid.iter().map(cell).collect()
    }
}

/// 문서의 모양 모두와 글자 모양마다 나온 곳. 블록 차례는 `OdtMap::blocks`와 같다.
pub(super) fn looks(map: &OdtMap, styles: &Styles) -> (Looks, Vec<Root>) {
    let mut m = Maker { styles, chars: Pool { all: Vec::new(), at: HashMap::new() }, paras: Pool { all: Vec::new(), at: HashMap::new() }, seen: HashMap::new() };
    let blocks = m.flow(map);
    let shown: Vec<usize> = map.spans.iter().enumerate().filter(|(_, s)| matches!(s, Span::Frag(f) if f.shown)).map(|x| x.0).collect();
    let beside = |i: &usize| {
        let (near, _) = map.frag(*i).filter(|f| f.kind != FragKind::P || f.list.is_some()).and_then(|_| super::blocks::nearest_body(map, *i))?;
        shown.binary_search(&near).ok()
    };
    let beside = shown.iter().map(beside).collect();
    let bodies = || map.spans.iter().filter_map(|s| if let Span::Frag(f) = s { Some(f) } else { None }).filter(|f| f.shown && f.kind == FragKind::P && f.list.is_none());
    let body = bodies().find(|f| !styles.edged(f.style.as_deref())).or_else(|| bodies().next());
    let spare = m.bare(body.map_or(Some(STANDARD), |f| f.style.as_deref()));
    let spare = (spare.para, spare.rest);
    let chars = m.chars.all.iter().map(|r| r.look.clone()).collect();
    let latin = m.chars.all.iter().map(|r| r.side == LATIN).collect();
    let empty = || LevelLook { bullet: None, format: String::new(), digits: 0, first: 1 };
    let lists = styles.lists.values().map(|s| s.levels.iter().map(|l| l.as_ref().map_or_else(empty, |l| l.look.clone())).collect()).collect();
    let starts = (0..).zip(&shown).filter_map(|(b, i)| map.frag(*i)?.list.as_ref().and_then(|l| Some((b, (ListSpot { start: None, ..l.spot }, l.spot.start?))))).collect();
    (Looks { chars, latin, paras: m.paras.all.into_iter().map(|p| p.1).collect(), blocks, beside, spare: Some(spare), page: styles.page(), lists, starts }, m.chars.all)
}
