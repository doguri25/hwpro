//! 단위 나무와 모형 순번 짝(M3a T2).
//!
//! 보존 단위 하나(최상위 문단)를 세 종류 마디로 가른다: 문단 마디(자기 조각 + 자식 컨트롤), 컨트롤 마디(자기 조각 +
//! 목록들), 목록 마디(머리 + 문단들). 마디의 `items`는 단위 바이트를 빈틈·겹침 없이 차례로 덮는다
//! (모든 `Own` 조각을 나무 차례로 이어 붙이면 단위 바이트 그대로다).
//!
//! - hwp: 레코드 level로 가른다. 문단(PARA_HEADER, level L)의 level L+1 CTRL_HEADER는 자식 컨트롤, 그 밖의 더 깊은
//!   레코드는 자기 것. 컨트롤 하위 나무의 LIST_HEADER(또는 목록 머리 없이 나온 PARA_HEADER)는 목록.
//!   목록은 머리 뒤 같은 level의 PARA_HEADER들.
//! - hwpx: 요소로 가른다. 문단(`p`) 안 `HOLES` 요소는 자식 컨트롤, 컨트롤 안 `subList`는 목록, 목록 안 `p`는 문단.
//!   접두어는 보지 않는다(지역 이름).
//!
//! 캡션: rhwp가 읽는 규칙을 그대로 쓴다. hwp는 표 컨트롤의 직계 자식 레코드 가운데 직계 HWPTAG_TABLE보다 앞에
//! 시작한 목록(rhwp parser/control.rs), hwpx는 부모 요소가 `tc`가 아닌 표의 `subList`와 `caption` 안의 `subList`
//! (rhwp parser/hwpx/section.rs). hwp 그리기 개체는 자기 SHAPE_COMPONENT(컨트롤 바로 아래)보다 앞에 시작한 직계 목록이 캡션이고,
//! 그 뒤의 목록이 글상자다(rhwp parser/control/shape.rs).
//!
//! 순번 짝(`pair`)은 나무 컨트롤 가운데 표와 모형 `Control::Table`을 나온 차례대로 짝짓는다. 계획 "잠금 지도와 병합
//! 모형"의 규칙 ①~④. 최상위 문단과 표 칸의 그리기 개체도 표와 따로 같은 규칙으로 짝짓는다(⑤, 글상자). 바깥 바이트를 읽으므로 패닉하지 않는다(못 풀면 `None`).

use std::ops::Range;

use super::hwpx::{local, scan_tags, Tag, TagKind};
use super::locks::{CtrlShape, ParaShape};
use super::records::{parse_recs, Rec, TAG_CTRL_HEADER, TAG_LIST_HEADER, TAG_PARA_HEADER, TAG_SHAPE_COMPONENT, TAG_TABLE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Para,
    Ctrl,
    List,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub kind: Kind,
    /// hwp 컨트롤 id 4글자(`"tbl "`), hwpx 요소 지역 이름(`"tbl"`), 그 밖 빈 글.
    pub label: String,
    pub items: Vec<Item>,
    /// 목록: 캡션 목록인가.
    pub caption: bool,
}

#[derive(Debug, Clone)]
pub enum Item {
    /// 자기 조각(단위 안 바이트 범위).
    Own(Range<usize>),
    Child(Node),
}

impl Node {
    pub fn children(&self) -> impl Iterator<Item = &Node> {
        self.items.iter().filter_map(|i| if let Item::Child(c) = i { Some(c) } else { None })
    }

    pub fn own(&self) -> impl Iterator<Item = &Range<usize>> {
        self.items.iter().filter_map(|i| if let Item::Own(r) = i { Some(r) } else { None })
    }

    /// 이 마디가 덮는 단위 안 범위(첫 조각 시작부터 마지막 조각 끝). 조각이 없으면 `0..0`.
    pub fn span(&self) -> Range<usize> {
        match (first_start(self), last_end(self)) {
            (Some(s), Some(e)) => s..e,
            _ => 0..0,
        }
    }

    /// 표 컨트롤 마디인가(hwp `"tbl "`, hwpx `tbl`).
    pub fn is_table(&self) -> bool {
        self.kind == Kind::Ctrl && (self.label == "tbl " || self.label == "tbl")
    }

    /// 그리기 개체 마디인가(hwp `"gso "`, hwpx는 `DRAWINGS`). 그림, 묶음, 글상자가 든 도형이 모두 여기 든다.
    pub fn is_drawing(&self) -> bool {
        self.kind == Kind::Ctrl && (self.label == "gso " || DRAWINGS.contains(&self.label.as_str()))
    }
}

fn first_start(n: &Node) -> Option<usize> {
    n.items.iter().find_map(|i| match i {
        Item::Own(r) => Some(r.start),
        Item::Child(c) => first_start(c),
    })
}

fn last_end(n: &Node) -> Option<usize> {
    n.items.iter().rev().find_map(|i| match i {
        Item::Own(r) => Some(r.end),
        Item::Child(c) => last_end(c),
    })
}

// ---- hwp ----

struct HwpParser<'a> {
    b: &'a [u8],
    r: &'a [Rec],
}

impl HwpParser<'_> {
    fn range(&self, i: usize) -> Range<usize> {
        self.r[i].start..self.r[i].end
    }

    /// PARA_HEADER(level L)에서 시작하는 문단. 목록 머리·문단 머리가 컨트롤 밖에 나오면 `None`.
    fn para(&self, i: usize) -> Option<(Node, usize)> {
        let l = self.r[i].level;
        let mut items = vec![Item::Own(self.range(i))];
        let mut j = i + 1;
        while let Some(rec) = self.r.get(j).filter(|r| r.level > l) {
            if rec.level == l + 1 && rec.tag == TAG_CTRL_HEADER {
                let (c, nj) = self.ctrl(j)?;
                items.push(Item::Child(c));
                j = nj;
            } else if rec.tag == TAG_PARA_HEADER || rec.tag == TAG_LIST_HEADER {
                return None;
            } else {
                items.push(Item::Own(self.range(j)));
                j += 1;
            }
        }
        Some((Node { kind: Kind::Para, label: String::new(), items, caption: false }, j))
    }

    /// CTRL_HEADER(level C). 표면 직계 HWPTAG_TABLE보다, 그리기 개체면 직계 SHAPE_COMPONENT보다 앞에 시작한 직계 목록이 캡션.
    fn ctrl(&self, i: usize) -> Option<(Node, usize)> {
        let rec = self.r[i];
        let c = rec.level;
        let label: String = self
            .b
            .get(rec.body..rec.end)
            .and_then(|body| body.get(..4))
            .map(|id| id.iter().rev().map(|x| char::from(*x)).collect())
            .unwrap_or_default();
        // 이 레코드 뒤의 목록부터 칸(글상자)이다.
        let body_tag = match label.as_str() {
            "tbl " => Some(TAG_TABLE),
            "gso " => Some(TAG_SHAPE_COMPONENT),
            _ => None,
        };
        let mut seen_body = false;
        let mut items = vec![Item::Own(self.range(i))];
        let mut j = i + 1;
        while let Some(rec) = self.r.get(j).filter(|r| r.level > c) {
            if rec.tag == TAG_LIST_HEADER || rec.tag == TAG_PARA_HEADER {
                let caption = body_tag.is_some() && !seen_body && rec.level == c + 1;
                let (mut n, nj) = self.list(j)?;
                n.caption = caption;
                items.push(Item::Child(n));
                j = nj;
            } else {
                if Some(rec.tag) == body_tag && rec.level == c + 1 {
                    seen_body = true;
                }
                items.push(Item::Own(self.range(j)));
                j += 1;
            }
        }
        Some((Node { kind: Kind::Ctrl, label, items, caption: false }, j))
    }

    /// LIST_HEADER(level X) 뒤 level X PARA_HEADER들. 머리 없이 PARA_HEADER로 시작하면 자기 조각 없는 목록.
    fn list(&self, i: usize) -> Option<(Node, usize)> {
        let x = self.r[i].level;
        let mut items = Vec::new();
        let mut j = i;
        if self.r[i].tag == TAG_LIST_HEADER {
            items.push(Item::Own(self.range(i)));
            j += 1;
        }
        while self.r.get(j).is_some_and(|r| r.tag == TAG_PARA_HEADER && r.level == x) {
            let (p, nj) = self.para(j)?;
            items.push(Item::Child(p));
            j = nj;
        }
        Some((Node { kind: Kind::List, label: String::new(), items, caption: false }, j))
    }
}

/// hwp 단위(최상위 문단 레코드들) → 나무. 레코드를 못 풀거나, 첫 레코드가 문단 머리가 아니거나,
/// level이 한 번에 둘 이상 깊어지거나, 레코드를 다 쓰지 못하면 `None`.
pub fn hwp_tree(unit: &[u8]) -> Option<Node> {
    let r = parse_recs(unit).ok()?;
    let first = r.first()?;
    if first.tag != TAG_PARA_HEADER {
        return None;
    }
    if r.windows(2).any(|w| w[1].level > w[0].level + 1) {
        return None;
    }
    let p = HwpParser { b: unit, r: &r };
    let (n, end) = p.para(0)?;
    (end == r.len()).then_some(n)
}

// ---- hwpx ----

/// 문단 안에서 자식 컨트롤로 떼는 요소(지역 이름).
const HOLES: &[&str] = &[
    "tbl", "pic", "rect", "line", "ellipse", "arc", "polygon", "curve", "connectLine", "container", "equation", "ole",
    "chart", "textart", "video", "ctrl", "secPr",
];

/// `HOLES` 가운데 그리기 개체.
const DRAWINGS: &[&str] = &[
    "pic", "rect", "line", "ellipse", "arc", "polygon", "curve", "connectLine", "container", "ole", "chart", "textart", "video",
];

struct XmlParser<'a> {
    x: &'a str,
    t: Vec<Tag>,
    /// 태그마다 짝 태그 순번(빈 요소는 자기).
    m: Vec<usize>,
}

impl<'a> XmlParser<'a> {
    fn new(x: &'a str) -> Option<Self> {
        let t = scan_tags(x).ok()?;
        let mut m = vec![usize::MAX; t.len()];
        let mut st: Vec<usize> = Vec::new();
        for (i, tg) in t.iter().enumerate() {
            match tg.kind {
                TagKind::Open => st.push(i),
                TagKind::Close => {
                    let o = st.pop()?;
                    if t[o].name(x) != tg.name(x) {
                        return None;
                    }
                    m[o] = i;
                    m[i] = o;
                }
                TagKind::Empty => m[i] = i,
            }
        }
        st.is_empty().then_some(XmlParser { x, t, m })
    }

    fn lname(&self, i: usize) -> &'a str {
        local(self.t[i].name(self.x))
    }

    fn end_of(&self, i: usize) -> usize {
        self.t[self.m[i]].end
    }

    /// 열린(또는 빈) 태그 `i`에서 시작하는 문단. 컨트롤 밖에 `subList`나 `p`가 있으면 `None`.
    fn para(&self, i: usize) -> Option<Node> {
        let e = self.m[i];
        let mut items = Vec::new();
        let mut own = self.t[i].start;
        let mut j = i + 1;
        while j < e {
            let n = self.lname(j);
            if self.t[j].kind != TagKind::Close && HOLES.contains(&n) {
                items.push(Item::Own(own..self.t[j].start));
                items.push(Item::Child(self.ctrl(j)?));
                own = self.end_of(j);
                j = self.m[j] + 1;
                continue;
            }
            if n == "subList" || n == "p" {
                return None;
            }
            j += 1;
        }
        items.push(Item::Own(own..self.t[e].end));
        Some(Node { kind: Kind::Para, label: String::new(), items, caption: false })
    }

    /// 컨트롤 요소. 안의 `subList`는 목록(부모 요소로 캡션을 가린다). 목록 밖 `p`가 있으면 `None`.
    fn ctrl(&self, i: usize) -> Option<Node> {
        let label = self.lname(i).to_string();
        let table = label == "tbl";
        let e = self.m[i];
        let mut items = Vec::new();
        let mut own = self.t[i].start;
        // 컨트롤 안에서 지금 열린 요소들(지역 이름).
        let mut open: Vec<&str> = Vec::new();
        let mut j = i + 1;
        while j < e {
            let n = self.lname(j);
            let kind = self.t[j].kind;
            if kind != TagKind::Close && n == "subList" {
                let parent = open.last().copied().unwrap_or(label.as_str());
                let mut l = self.list(j)?;
                l.caption = (table && parent != "tc") || parent == "caption";
                items.push(Item::Own(own..self.t[j].start));
                items.push(Item::Child(l));
                own = self.end_of(j);
                j = self.m[j] + 1;
                continue;
            }
            if n == "p" {
                return None;
            }
            match kind {
                TagKind::Open => open.push(n),
                TagKind::Close => {
                    open.pop();
                }
                TagKind::Empty => {}
            }
            j += 1;
        }
        items.push(Item::Own(own..self.t[e].end));
        Some(Node { kind: Kind::Ctrl, label, items, caption: false })
    }

    /// `subList` 요소. 안의 `p`는 문단.
    fn list(&self, i: usize) -> Option<Node> {
        let e = self.m[i];
        let mut items = Vec::new();
        let mut own = self.t[i].start;
        let mut j = i + 1;
        while j < e {
            if self.t[j].kind != TagKind::Close && self.lname(j) == "p" {
                items.push(Item::Own(own..self.t[j].start));
                items.push(Item::Child(self.para(j)?));
                own = self.end_of(j);
                j = self.m[j] + 1;
                continue;
            }
            j += 1;
        }
        items.push(Item::Own(own..self.t[e].end));
        Some(Node { kind: Kind::List, label: String::new(), items, caption: false })
    }
}

/// hwpx 단위 XML(최상위 `p` 요소 하나) → 나무. 요소 짝이 맞지 않거나, 단위가 `p` 요소 하나로 시작해 끝나지 않거나,
/// 목록 밖에 `p`·`subList`가 있으면 `None`.
pub fn hwpx_tree(unit: &str) -> Option<Node> {
    let p = XmlParser::new(unit)?;
    let first = p.t.first()?;
    if first.start != 0 || first.kind == TagKind::Close || p.lname(0) != "p" || p.end_of(0) != unit.len() {
        return None;
    }
    p.para(0)
}

// ---- 모양 견주기 ----

/// 목록 둘의 문단 짝: R 문단마다 짝인 원본 문단의 순번. 앞에서 같은 것끼리, 뒤에서 같은 것끼리 짓고, 남은 가운데는 수가 같을 때만
/// 차례로 짓는다(없으면 새 문단이거나 가릴 수 없는 것). `same(i, j)`는 원본 문단 i와 R 문단 j가 같은가.
pub(super) fn pair_paras(n0: usize, n1: usize, same: impl Fn(usize, usize) -> bool) -> Vec<Option<usize>> {
    let short = n0.min(n1);
    let head = (0..short).take_while(|&i| same(i, i)).count();
    let tail = (1..=short - head).take_while(|&k| same(n0 - k, n1 - k)).count();
    (0..n1)
        .map(|j| match j {
            _ if j < head || n0 == n1 => Some(j),
            _ if j >= n1 - tail => Some(j + n0 - n1),
            _ => None,
        })
        .collect()
}

/// 마디 종류·라벨·캡션 표시·자식 수가 재귀로 같은가.
pub fn same_shape(a: &Node, b: &Node) -> bool {
    a.kind == b.kind
        && a.label == b.label
        && a.caption == b.caption
        && a.children().count() == b.children().count()
        && a.children().zip(b.children()).all(|(x, y)| same_shape(x, y))
}

// ---- 순번 짝 ----

/// 문단 하나의 짝. `controls`는 모형 `Paragraph::controls` 순번마다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PairPara {
    pub controls: Vec<Option<PairTable>>,
}

/// 짝지은 표나 그리기 개체. `cells`는 모형 칸(글상자) 순번마다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairTable {
    /// 문단 마디의 몇째 컨트롤 마디인가.
    pub tree: u32,
    pub cells: Vec<PairCell>,
}

/// 짝지은 칸. `paras`는 칸 문단 순번마다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairCell {
    /// 컨트롤 마디의 몇째 목록 마디인가(캡션 목록도 센 순번).
    pub tree: u32,
    pub paras: Vec<PairPara>,
}

/// 문단 마디와 모형 문단의 순번 짝.
/// ① 나무의 표 컨트롤과 모형 표를 나온 차례대로 짝짓는다(표 수가 다르면 그 문단의 모든 컨트롤이 짝 없음).
/// ② 짝지은 표의 캡션 아닌 목록을 칸 차례대로 모형 칸과 짝짓는다(수가 다르면 그 표 짝 없음).
/// ③ 칸 목록의 문단 수가 모형 칸 문단 수와 같아야 한다(다르면 그 표 짝 없음). ④ 칸 문단마다 재귀.
/// ⑤ 그리기 개체(모형은 최상위 문단과 표 칸의 것을 안다. 글상자 안의 것은 모른다)도 표와 따로 ①~④대로 짝짓는다. 칸 자리에 글상자가 온다. 글상자가 없는 것은 수만
/// 센다(짝 없음).
pub fn pair(para: &Node, model: &ParaShape) -> PairPara {
    let mut controls: Vec<Option<PairTable>> = vec![None; model.controls.len()];
    let (mut tables, mut drawings) = (Vec::new(), Vec::new());
    for (k, c) in model.controls.iter().enumerate() {
        match c {
            CtrlShape::Table { cells } => tables.push((k, cells)),
            CtrlShape::Drawing { boxes } => drawings.push((k, boxes)),
            CtrlShape::HeadFoot { .. } | CtrlShape::Footnote | CtrlShape::Endnote | CtrlShape::Other => {}
        }
    }
    for (is, shapes) in [(Node::is_table as fn(&Node) -> bool, tables), (Node::is_drawing, drawings)] {
        let nodes: Vec<(usize, &Node)> = para.children().enumerate().filter(|(_, c)| is(c)).collect();
        if nodes.len() != shapes.len() {
            continue;
        }
        for ((ti, node), (mk, cells)) in nodes.into_iter().zip(shapes) {
            controls[mk] = if node.is_drawing() && cells.is_empty() { None } else { pair_table(ti, node, cells) };
        }
    }
    PairPara { controls }
}

fn pair_table(ti: usize, tnode: &Node, cells: &[Vec<ParaShape>]) -> Option<PairTable> {
    let lists: Vec<(usize, &Node)> = tnode.children().enumerate().filter(|(_, l)| !l.caption).collect();
    if lists.len() != cells.len() {
        return None;
    }
    let mut out = Vec::with_capacity(cells.len());
    for ((li, list), paras) in lists.into_iter().zip(cells) {
        if list.children().count() != paras.len() {
            return None;
        }
        out.push(PairCell {
            tree: u32::try_from(li).ok()?,
            paras: list.children().zip(paras).map(|(p, m)| pair(p, m)).collect(),
        });
    }
    Some(PairTable { tree: u32::try_from(ti).ok()?, cells: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(kind: Kind, label: &str, at: usize, children: Vec<Node>, caption: bool) -> Node {
        let mut items = vec![Item::Own(at..at + 1)];
        items.extend(children.into_iter().map(Item::Child));
        Node { kind, label: label.into(), items, caption }
    }

    fn para(children: Vec<Node>) -> Node {
        leaf(Kind::Para, "", 0, children, false)
    }

    fn list(n: usize, caption: bool) -> Node {
        leaf(Kind::List, "", 0, (0..n).map(|_| para(vec![])).collect(), caption)
    }

    fn table(lists: Vec<Node>) -> Node {
        leaf(Kind::Ctrl, "tbl ", 0, lists, false)
    }

    fn mtable(cells: &[usize]) -> CtrlShape {
        CtrlShape::Table { cells: cells.iter().map(|n| vec![ParaShape::default(); *n]).collect() }
    }

    #[test]
    fn pair_skips_caption_list_by_hand() {
        let root = para(vec![leaf(Kind::Ctrl, "secd", 0, vec![], false), table(vec![list(1, true), list(2, false), list(1, false)])]);
        let m = ParaShape { controls: vec![CtrlShape::Other, mtable(&[2, 1])] };
        let p = pair(&root, &m);
        assert_eq!(p.controls[0], None);
        let t = p.controls[1].as_ref().expect("표 짝");
        assert_eq!(t.tree, 1);
        assert_eq!(t.cells.iter().map(|c| c.tree).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(t.cells[0].paras.len(), 2);
    }

    #[test]
    fn caption_only_counts_as_tree_position() {
        // 캡션만 있고 칸이 없는 표와 칸 하나인 모형 → 짝 없음.
        let root = para(vec![table(vec![list(1, true)])]);
        let p = pair(&root, &ParaShape { controls: vec![mtable(&[1])] });
        assert_eq!(p.controls, vec![None]);
    }

    #[test]
    fn same_shape_sees_caption_and_label() {
        let a = para(vec![table(vec![list(1, true), list(1, false)])]);
        let b = para(vec![table(vec![list(1, false), list(1, false)])]);
        assert!(same_shape(&a, &a.clone()));
        assert!(!same_shape(&a, &b));
        let c = para(vec![leaf(Kind::Ctrl, "gso ", 0, vec![list(1, false), list(1, false)], false)]);
        assert!(!same_shape(&b, &c));
    }

    #[test]
    fn span_of_nested_nodes() {
        let n = Node {
            kind: Kind::Para,
            label: String::new(),
            items: vec![
                Item::Own(0..3),
                Item::Child(Node { kind: Kind::Ctrl, label: "tbl ".into(), items: vec![Item::Own(3..7)], caption: false }),
                Item::Own(7..9),
            ],
            caption: false,
        };
        assert_eq!(n.span(), 0..9);
        assert_eq!(n.children().next().map(Node::span), Some(3..7));
        assert_eq!(n.own().cloned().collect::<Vec<_>>(), vec![0..3, 7..9]);
    }

    #[test]
    fn hwpx_caption_by_parent() {
        let x = r#"<hp:p><hp:run><hp:tbl><hp:caption><hp:subList><hp:p/></hp:subList></hp:caption><hp:tr><hp:tc><hp:subList><hp:p/><hp:p/></hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p>"#;
        let t = hwpx_tree(x).expect("나무");
        let tbl = t.children().next().expect("표");
        assert_eq!(tbl.label, "tbl");
        assert_eq!(tbl.children().map(|l| (l.caption, l.children().count())).collect::<Vec<_>>(), vec![(true, 1), (false, 2)]);
        // 표 아닌 개체의 글상자 목록은 캡션이 아니다.
        let y = r#"<hp:p><hp:run><hp:rect><hp:drawText><hp:subList><hp:p/></hp:subList></hp:drawText></hp:rect></hp:run></hp:p>"#;
        let r = hwpx_tree(y).expect("나무");
        assert!(r.children().next().is_some_and(|c| c.children().all(|l| !l.caption)));
    }
}
