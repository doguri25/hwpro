//! ODT 문단 더하기·빼기·다시 묶기(O1). 무엇을 어디에 끼우고 뺄지(`plan`)와 저장본에서 무엇을 기대할지(`expected`)를 정한다.
//! zip을 짓고 견주는 일은 `write.rs`가 한다.
//!
//! 고침(`OdtEdits`)은 넷이고, 표 칸 안의 고침은 칸마다 같은 넷을 `cells`에 담는다(칸 지도 위에서 같은 규칙으로 돈다. `table.rs`):
//! - `edited`: 조각 하나의 글만 바꾼다(`write.rs`의 `plan_frag`, F2 그대로).
//! - `added`: 조각 뒤(또는 맨 앞)에 새 문단. 모양은 이웃을 따른다(아래).
//! - `removed`: 조각을 통째로 뺀다. 둘레의 빈틈은 그대로 둔다.
//! - `regrouped`: 이웃한 조각들을 새 문단들로 다시 묶는다(나누기 1→n, 합치기 n→1). 첫 문단은 첫 조각의 여는 태그를 그대로
//!   쓰고 나머지는 새 문단이다. **남은 글자는 자기 `text:span`을 지닌다** — 원래 글과 새 글을 맞춰(`align`) 나뉜 자리와 문단마다
//!   그대로 남은 토막들을 찾고, 나뉜 자리에서 span을 닫고 새 문단에서 다시 연다.
//!
//! 새 문단의 모양(`shape`):
//! - 본문(`text:p`) 뒤: 그 문단의 스타일. 안쪽 전체를 감싼 span(`Frag::outer_span`)이 있으면 같은 span으로 감싼다.
//! - 제목·잠긴 조각 뒤: 가장 가까운 본문 조각의 스타일(없으면 `Standard`). span은 따르지 않는다.
//! - 제목을 가운데에서 나누면 뒷부분도 같은 수준의 제목이다. 제목 끝에서 새로 친 문단은 본문이다.
//! - 쪽·단을 나누는 자동 스타일은 부모 스타일로 내린다(`OdtMap::flowing_style`).
//! - 여는 태그는 새로 적는다: 스타일 이름(제목이면 수준도)과 이름공간 선언만. `xml:id`·`text:id`·번호 다시 매기기 따위는 옮기지
//!   않는다. 나뉜 span의 뒤쪽 태그에서도 `id`를 뺀다.
//!
//! 서식을 조용히 잃지 않기(`Moved`): 지운 글과 새로 친 글을 이웃한 고침끼리 모아, 지운 글이 **다른 서식의** 새 글 안에
//! 네 글자(그보다 짧으면 그 글 전체) 이어서 다시 나오면 "옮긴 글인데 span을 잃는다"고 보고 `ODT_EDIT_UNSUPPORTED`로 거절한다.
//! 나누기를 `edited` + `added`로, 합치기를 `edited` + `removed`로 적어 보낸 경우도 여기서 걸린다.
//! 문단이 어느 조각에서 왔는지 아는 쪽(세션)은 무리의 시작을 `runs`에 적는다(`divide.rs`). 그러면 무리 안에서만 견주고, 우연히
//! 겹치기 쉬운 짧은 글(한 글자, 그리고 온통 새로 친 문단에서는 네 글자보다 짧은 글)은 옮긴 글로 보지 않는다. 그러지 않으면 굵은
//! `을` 하나를 지운 뒤로는 이웃 문단에서 `을`을 칠 수 없다.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use super::ink::{self, Bred, Dyes, Inks, Seat};
use super::object::{self, NewFile, Object};
use super::read::{Frag, FragKind, OdtMap, Span, STANDARD};
use super::reshape::{self, ShapeCell, TableShape};
use super::seen::Seen;
use super::table::OdtCell;
use super::scan::{attr_spans, decode_attr, decode_text, local, EvKind, Walker, TEXT_NS};
use super::write::{collapse, encode, plan_frag, space_run, text_prefix, writable, Item};
use super::weave::{self, Chunk, Place, Step};
use crate::engine::lists::ListSpot;
use crate::protocol::ErrorCode;

/// 저장할 고침. 조각 번호는 `OdtMap::spans` 안의 자리다. `edited`·`added`·`removed`는 마크다운의 `MdEdits`와 같은 모양이다.
/// 한 조각은 `edited`·`removed`·`regrouped` 가운데 한 곳에 한 번만 나온다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OdtEdits {
    /// 글을 바꿀 조각(고칠 수 있는 조각만)과 새 글.
    pub edited: Vec<(usize, String)>,
    /// 새 문단: 이 조각 뒤(`None` = 문서 맨 앞)에 놓을 글. 빈 글은 빈 문단이다. 같은 자리는 적은 차례대로 놓인다.
    /// 잠긴 조각 뒤도 된다. 줄바꿈은 넣을 수 없다. 첫 문단이 쪽을 나누는 스타일이면 맨 앞에는 더할 수 없다.
    pub added: Vec<(Option<usize>, String)>,
    /// 뺄 조각(고칠 수 있는 조각만). 본문 문단이 하나도 남지 않게 되면 거절한다.
    pub removed: Vec<usize>,
    /// 나누기·합치기.
    pub regrouped: Vec<Regroup>,
    /// 무리가 시작하는 조각들: 이 조각부터의 고침에는 앞의 고침에서 옮겨 온 글이 없다고 부르는 쪽이 보장한다. 비었으면 이웃한
    /// 고침을 모두 한 무리로 본다.
    pub runs: BTreeSet<usize>,
    /// 표 칸 안의 고침: (표 조각, `OdtTable::cells` 안의 칸) → 그 칸 지도(`OdtCell::map`)의 고침. 칸 안에 또 칸은 없다.
    pub cells: BTreeMap<(usize, usize), OdtEdits>,
    /// 줄이나 칸을 넣고 뺀 표: 표 조각 → 새 짜임. 남은 칸의 글은 `cells`에 그대로 적는다.
    pub shapes: BTreeMap<usize, TableShape>,
    /// 문단마다 화면 글자의 모양. 없는 문단은 글만 고친다.
    pub inks: BTreeMap<Seat, Inks>,
    /// 화면에 다른 스타일의 문단으로 보이는 새 본문 문단의 스타일 이름(받은 문서에 있는 것). 없는 새 문단은 이웃을 닮는다.
    pub models: BTreeMap<Seat, Model>,
    /// 글 대신 그림이나 새 표가 놓일 새 문단. 그 문단의 글은 비어 있다.
    pub objects: BTreeMap<Seat, Object>,
    /// 목록 안에 놓일 새 문단. 없는 새 문단은 목록 밖이다.
    pub spots: BTreeMap<Seat, ListSpot>,
    /// 없앨 표와 그림 문단(잠긴 조각이지만 통째로 뺄 수 있는 것).
    pub dropped: Vec<usize>,
    /// 크기를 바꿀 그림 문단과 새 크기(HU).
    pub sized: BTreeMap<usize, (u32, u32)>,
    /// `objects`의 그림이 쓰는 파일.
    pub files: Vec<NewFile>,
    /// 화면의 모양을 아는 쪽의 고침이다. 글자마다 모양을 따로 적으므로 서식을 잃을 걱정으로 거절하지 않는다(`Moved`). 적을 수 있는지만 물을
    /// 때는 `inks`를 비워 두어도 된다: 모양은 늘 적을 수 있다.
    pub inked: bool,
    /// 달라진 문단과 표가 화면에 보이던 모양. 있으면 저장본을 다시 읽어 견준다(`seen.rs`).
    pub seen: Option<Arc<Seen>>,
}

/// 새 문단이 이어받을 스타일.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// 받은 문단에 적힌 이름(없을 수 있다).
    pub style: Option<String>,
    /// 쪽 나눔까지 그대로 쓴다. 거짓이면 쪽 나눔만 뺀다(`Shape`).
    pub whole: bool,
}

impl OdtEdits {
    pub fn is_empty(&self) -> bool {
        self.edited.is_empty()
            && self.added.is_empty()
            && self.removed.is_empty()
            && self.regrouped.is_empty()
            && self.cells.values().all(OdtEdits::is_empty)
            && self.shapes.is_empty()
            && self.dropped.is_empty()
            && self.sized.is_empty()
    }

    /// 새 문단이 생길 수 있는가(칸 안까지).
    pub(super) fn makes_paras(&self) -> bool {
        !self.added.is_empty() || !self.regrouped.is_empty() || self.cells.values().any(OdtEdits::makes_paras) || !self.shapes.is_empty()
    }
}

/// 이웃한 조각들(문서 차례, 사이에 보이는 다른 조각 없음, 모두 고칠 수 있음)의 글을 `texts`의 문단들로 다시 묶는다.
/// 첫 글이 첫 조각의 자리와 태그를 이어받는다. 나누기 `[a]` → `[앞, 뒤]`, 합치기 `[a, b]` → `[합친 글]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Regroup {
    pub frags: Vec<usize>,
    pub texts: Vec<String>,
    /// 글마다 첫 조각과 같은 수준의 제목인가. 첫 조각이 제목일 때만 참이 올 수 있고 첫 값은 첫 조각과 맞아야 한다. 비었으면
    /// 제목의 글을 이어받은 문단만 제목으로 본다.
    pub heads: Vec<bool>,
}

/// `content.xml`에서 바꿀 곳 하나(빈 범위면 끼워 넣기).
pub(super) struct Op {
    pub at: Range<usize>,
    pub bytes: Vec<u8>,
}

/// 저장본에서 기대하는 조각 하나.
pub(super) enum Want<'a> {
    /// 안 고친 조각.
    Same(&'a Frag),
    /// 글만 바뀐 조각(여는 태그는 그대로). 서식까지 견줄 것이 있으면 `marks`.
    Edited { frag: &'a Frag, text: String, marks: Marks, inks: Option<Inks> },
    /// 새 문단.
    New { kind: FragKind, qname: String, style: Option<String>, text: String, marks: Marks, inks: Option<Inks> },
    /// 칸 안만 고친 표(`map.spans` 안의 자리).
    Table(usize),
    /// 새 그림이나 새 표. 그림이면 그 문단의 스타일도 본다.
    Object(&'a Object, Option<String>),
    /// 크기만 바꾼 그림 문단(`map.spans` 안의 자리)과 새 크기.
    Sized(usize, (u32, u32)),
}

/// 글자마다 기대하는 서식(감싼 span 태그들). 새로 친 글자는 `None`. 빈 목록이면 견주지 않는다.
pub(super) type Marks = Vec<Option<String>>;

const UNSUPPORTED: ErrorCode = ErrorCode::OdtEditUnsupported;

// ───────────────────────── 문단 안쪽: 서식이 같은 글 토막 ─────────────────────────

#[derive(Clone)]
struct SpanTag {
    /// 스타일 이름. 없으면 빈 글.
    name: String,
    open: String,
    close: String,
    /// 두 번째부터 쓸 여는 태그(`id`를 뺀 것)이자 서식을 견주는 열쇠.
    key: String,
    /// 빈 요소(`<text:span/>`).
    empty: bool,
}

/// 같은 span들 안에서 이어지는 글 하나.
#[derive(Clone)]
struct Run {
    /// 둘러싼 span(바깥부터, `Runs::tags` 안의 자리).
    stack: Vec<usize>,
    raw: String,
    items: Vec<Item>,
    /// 화면에 보이는 글자. 비었으면 빈 span의 자리이거나 보이지 않는 공백, 쪽 자리 표시(`is_mark`)다.
    vis: Vec<char>,
    /// 원문이 아니라 새로 적은 토막이다.
    new: bool,
}

impl Run {
    /// 쪽 자리 표시(`text:soft-page-break`)인가. 글을 고쳐도 그 자리에 그대로 적는다.
    fn is_mark(&self) -> bool {
        self.items.is_empty() && !self.raw.is_empty()
    }

    fn of(stack: Vec<usize>, vis: Vec<char>, prefix: &str) -> Run {
        let (raw, items) = encode(&vis, false, false, prefix);
        Run { stack, raw, items, vis, new: true }
    }
}

#[derive(Default, Clone)]
struct Runs {
    tags: Vec<SpanTag>,
    runs: Vec<Run>,
}

impl Runs {
    fn mark(&self, stack: &[usize]) -> String {
        stack.iter().map(|t| self.tags[*t].key.as_str()).collect()
    }

    fn text(&self) -> Vec<char> {
        self.runs.iter().flat_map(|r| r.vis.iter().copied()).collect()
    }

    fn names<'a>(&'a self, stack: &[usize]) -> Vec<&'a str> {
        stack.iter().map(|t| self.tags[*t].name.as_str()).collect()
    }

    /// 글자마다의 서식.
    fn marks(&self) -> Vec<String> {
        self.runs.iter().flat_map(|r| std::iter::repeat_n(self.mark(&r.stack), r.vis.len())).collect()
    }

    /// 뒤에 다른 문단의 글을 잇는다. 맞닿은 두 글의 서식이 같으면 span 하나로 잇는다.
    fn append(&mut self, other: Runs) {
        let base = self.tags.len();
        let mut same: BTreeMap<usize, usize> = BTreeMap::new();
        if let (Some(a), Some(b)) = (self.runs.last(), other.runs.first()) {
            for (x, y) in a.stack.iter().zip(&b.stack) {
                let (tx, ty) = (&self.tags[*x], &other.tags[*y]);
                if tx.key != ty.key || tx.empty || ty.empty {
                    break;
                }
                same.insert(*y, *x);
            }
        }
        self.tags.extend(other.tags);
        self.runs.extend(other.runs.into_iter().map(|mut r| {
            for t in &mut r.stack {
                *t = same.get(t).copied().unwrap_or(*t + base);
            }
            r
        }));
    }
}

/// 고칠 수 있는 조각의 안쪽을 읽는다. 읽은 글이 지도의 화면 글과 다르면 거절한다.
fn read_runs(map: &OdtMap, f: &Frag) -> Result<Runs, ErrorCode> {
    runs_in(map, &map.content_xml()[f.range.clone()], &f.plain_text)
}

/// 문단 요소의 바이트 `src`의 안쪽. 글이 `want`가 아니면 거절한다.
fn runs_in(map: &OdtMap, src: &[u8], want: &str) -> Result<Runs, ErrorCode> {
    let src = std::str::from_utf8(src).map_err(|_| ErrorCode::Corrupt)?;
    let mut w = Walker::with_ns(src, &map.ns);
    let mut out = Runs::default();
    let mut stack: Vec<usize> = Vec::new();
    // span마다 열릴 때의 토막 수(안에 토막이 없었는지 본다).
    let mut opened: Vec<usize> = Vec::new();
    let mut open = false;
    let blank = |stack: &[usize]| Run { stack: stack.to_vec(), raw: String::new(), items: Vec::new(), vis: Vec::new(), new: false };
    while let Some(ev) = w.next_ev().map_err(|_| ErrorCode::Corrupt)? {
        if ev.depth == 0 {
            continue;
        }
        let raw = &src[ev.range.clone()];
        let mut add: Vec<Item> = Vec::new();
        match &ev.kind {
            EvKind::Text => {
                let mut s = String::new();
                decode_text(raw, &mut s)?;
                add.extend(s.chars().map(Item::Soft));
            }
            EvKind::CData { inner } => add.extend(src[inner.clone()].chars().map(Item::Soft)),
            EvKind::Open { name, attrs, empty, .. } => match local(name) {
                "span" => {
                    open = false;
                    let style = attrs.iter().find(|(n, _)| n == "text:style-name");
                    out.tags.push(SpanTag {
                        name: style.map_or_else(String::new, |(_, v)| v.clone()),
                        open: raw.to_owned(),
                        close: String::new(),
                        key: without_ids(raw),
                        empty: *empty,
                    });
                    stack.push(out.tags.len() - 1);
                    if *empty {
                        out.runs.push(blank(&stack));
                        stack.pop();
                    } else {
                        opened.push(out.runs.len());
                    }
                    continue;
                }
                "soft-page-break" if *empty => {
                    open = false;
                    out.runs.push(Run { raw: raw.to_owned(), ..blank(&stack) });
                    continue;
                }
                "s" if *empty => add.extend(std::iter::repeat_n(Item::Hard(' '), space_run(attrs))),
                "tab" if *empty => add.push(Item::Hard('\t')),
                "line-break" if *empty => add.push(Item::Hard('\n')),
                _ => return Err(UNSUPPORTED),
            },
            EvKind::Close { name, .. } if local(name) == "span" => {
                open = false;
                if opened.pop() == Some(out.runs.len()) {
                    out.runs.push(blank(&stack));
                }
                let t = stack.pop().ok_or(ErrorCode::Corrupt)?;
                out.tags[t].close = raw.to_owned();
                continue;
            }
            _ => return Err(UNSUPPORTED),
        }
        if !open {
            out.runs.push(blank(&stack));
            open = true;
        }
        if let Some(r) = out.runs.last_mut() {
            r.raw.push_str(raw);
            r.items.extend(add);
        }
    }
    let (text, owners) = collapse(&flat(&out.runs));
    for (c, n) in text.iter().zip(owners) {
        out.runs[n].vis.push(*c);
    }
    if !want.chars().eq(text) {
        return Err(UNSUPPORTED);
    }
    Ok(out)
}

fn flat(runs: &[Run]) -> Vec<(Item, usize)> {
    runs.iter().enumerate().flat_map(|(n, r)| r.items.iter().map(move |it| (*it, n))).collect()
}

/// 여는 태그에서 하나뿐이어야 하는 속성(`xml:id`·`text:id`)을 뺀다.
pub(super) fn without_ids(tag: &str) -> String {
    without(tag, |n| n == "id")
}

/// 여는 태그에서 이름 부분이 `drop`인 속성을 뺀다.
pub(super) fn without(tag: &str, drop: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(tag.len());
    let mut from = 0;
    for (name, whole) in attr_spans(tag) {
        let name = &tag[name];
        if drop(local(name)) && !name.starts_with("xmlns") {
            out.push_str(tag[from..whole.start].trim_ascii_end());
            from = whole.end;
        }
    }
    out.push_str(&tag[from..]);
    out
}

/// 토막들을 문단 안쪽 글로 적는다. 앞 문단에서 이미 연 span(`seen`)은 `id`를 뺀 태그로 다시 연다.
fn render(tags: &[SpanTag], runs: &[Run], seen: &mut HashSet<usize>) -> String {
    let mut out = String::new();
    let mut cur: Vec<usize> = Vec::new();
    for r in runs {
        let keep = cur.iter().zip(&r.stack).take_while(|(a, b)| a == b).count();
        for t in cur.drain(keep..).rev() {
            out.push_str(&tags[t].close);
        }
        for &t in &r.stack[keep..] {
            out.push_str(if seen.insert(t) { &tags[t].open } else { &tags[t].key });
            if !tags[t].empty {
                cur.push(t);
            }
        }
        out.push_str(&r.raw);
    }
    for t in cur.into_iter().rev() {
        out.push_str(&tags[t].close);
    }
    out
}

/// 토막 끝의 낱 공백을, 이웃 토막의 보이는 글자와 맞닿았으면 그대로 적는다.
fn soften(runs: &mut [Run], want: &[char], prefix: &str, which: impl Fn(&Run) -> bool) {
    let mut at = 0;
    for r in runs {
        let end = at + r.vis.len();
        let solid = |c: Option<&char>| c.is_some_and(|c| !c.is_ascii_whitespace());
        let (lead, trail) = (at > 0 && solid(want.get(at - 1)), solid(want.get(end)));
        let both = lead && trail;
        let (lead, trail) = if r.vis.len() == 1 { (both, both) } else { (lead, trail) };
        if which(r) {
            (r.raw, r.items) = encode(&r.vis, lead, trail, prefix);
        }
        at = end;
    }
}

/// 토막들이 화면 글 `want`로 읽히게 맞춘다. 원문 그대로 이어 붙여 되면 그대로, 아니면(나뉜 자리의 공백 따위) 다시 적는다:
/// 앞뒤 토막의 글자와 맞닿은 낱 공백은 그대로 두어 보고, 그래도 어긋나면 토막 끝의 공백을 모두 `text:s`로. 새로 적은 토막의 낱 공백은 처음부터
/// 그대로 적어 본다.
fn settle(mut runs: Vec<Run>, want: &[char], prefix: &str) -> Result<Vec<Run>, ErrorCode> {
    let reads = |runs: &[Run]| collapse(&flat(runs)).0 == want;
    if runs.iter().any(|r| r.new && (r.vis.first() == Some(&' ') || r.vis.last() == Some(&' '))) {
        let mut soft = runs.clone();
        soften(&mut soft, want, prefix, |r| r.new);
        if reads(&soft) {
            return Ok(soft);
        }
    }
    if reads(&runs) {
        return Ok(runs);
    }
    soften(&mut runs, want, prefix, |r| !r.is_mark());
    if reads(&runs) {
        return Ok(runs);
    }
    for r in runs.iter_mut().filter(|r| !r.is_mark()) {
        (r.raw, r.items) = encode(&r.vis, false, false, prefix);
    }
    if reads(&runs) {
        Ok(runs)
    } else {
        Err(UNSUPPORTED)
    }
}

// ───────────────────────── 화면의 모양 입히기 ─────────────────────────

/// 문단 요소 `qname`의 안쪽에 쓸 스타일 `name`의 span.
fn span_tag(qname: &str, name: &str) -> SpanTag {
    let p = text_prefix(qname);
    let el = if p.is_empty() { "span".to_owned() } else { format!("{p}:span") };
    // 기본 이름공간은 속성에 걸리지 않으므로 접두어를 그 자리에서 선언한다.
    let (decl, p) = if p.is_empty() { (format!(" xmlns:text=\"{TEXT_NS}\""), "text") } else { (String::new(), p) };
    let open = if name.is_empty() { format!("<{el}>") } else { format!("<{el}{decl} {p}:style-name=\"{}\">", attr_value(name)) };
    SpanTag { name: name.to_owned(), key: open.clone(), open, close: format!("</{el}>"), empty: false }
}

/// 토막들을 `inks`(`ink::settle`을 지난 것)대로 감싼다. 이미 그대로인 토막은 건드리지 않는다. 달라진 것이 없으면 거짓.
fn paint(all: &mut Runs, inks: &Inks, qname: &str, dyes: &Dyes) -> Result<bool, ErrorCode> {
    let have: Vec<_> = all.runs.iter().map(|r| (r.vis.len(), all.names(&r.stack))).collect();
    if inks.is_empty() || ink::same(have, inks) {
        return Ok(false);
    }
    if let Some(i) = ink::hollow(inks) {
        // 글이 없는 문단: 빈 span 하나가 빈 줄의 모양이다.
        let own = all.runs.iter().rev().find(|r| !r.stack.is_empty()).map_or_else(Vec::new, |r| r.stack.clone());
        let mut want: Vec<String> = i.chain.as_ref().map_or_else(|| all.names(&own).into_iter().map(str::to_owned).collect(), |c| c.to_vec());
        want.extend(dyes.name(&i.tone)?);
        let stack = restack(&mut all.tags, &own, &[], &want, qname);
        let marks = std::mem::take(&mut all.runs).into_iter().filter(Run::is_mark).map(|r| Run { stack: Vec::new(), ..r });
        all.runs = marks.chain([Run::of(stack, Vec::new(), text_prefix(qname))]).collect();
        return Ok(true);
    }
    let given = all.tags.len();
    let mut left: Vec<(usize, &ink::Ink)> = inks.iter().map(|(n, i)| (*n as usize, i)).rev().collect();
    let mut out: Vec<Run> = Vec::with_capacity(all.runs.len() + 2);
    // 바로 앞 토막의 span들: 맞닿은 글이 같은 스타일이면 이어서 감싼다.
    let mut prev: Vec<usize> = Vec::new();
    for r in std::mem::take(&mut all.runs) {
        let mut at = 0;
        while at < r.vis.len() {
            let Some((n, i)) = left.last_mut() else { return Err(UNSUPPORTED) };
            let len = (*n).min(r.vis.len() - at);
            let (part, i) = (at..at + len, *i);
            *n -= len;
            if *n == 0 {
                left.pop();
            }
            at += len;
            if len == 0 {
                continue;
            }
            let own: Vec<String> = all.names(&r.stack).into_iter().map(str::to_owned).collect();
            let mut want: Vec<String> = i.chain.as_ref().map_or_else(|| own.clone(), |c| c.to_vec());
            want.extend(dyes.name(&i.tone)?);
            let stack = if want == own { r.stack.clone() } else { restack(&mut all.tags, &r.stack, &prev, &want, qname) };
            prev.clone_from(&stack);
            out.push(if len == r.vis.len() { Run { stack, ..r.clone() } } else { Run::of(stack, r.vis[part].to_vec(), text_prefix(qname)) });
        }
        if r.vis.is_empty() {
            prev.clone_from(&r.stack);
            out.push(r);
        }
    }
    all.runs = out;
    all.join_spans(given);
    Ok(true)
}

impl Runs {
    /// 새로 만든 span(`given`번부터)이 바로 뒤의 같은 스타일 span과 맞닿았으면 그 span에 넣는다.
    fn join_spans(&mut self, given: usize) {
        for i in (1..self.runs.len()).rev() {
            for k in 0..self.runs[i].stack.len() {
                let (a, b) = (&self.runs[i - 1].stack, &self.runs[i].stack);
                let (Some(&x), y) = (a.get(k), b[k]) else { break };
                if x == y {
                    continue;
                }
                if x < given || self.tags[x].name != self.tags[y].name || self.tags[y].empty {
                    break;
                }
                for t in self.runs.iter_mut().flat_map(|r| r.stack.iter_mut()).filter(|t| **t == x) {
                    *t = y;
                }
            }
        }
    }
}

/// 이름이 `want`인 span들. 제 것(`own`)을 먼저, 그다음 바로 앞 토막의 것(`prev`)을 쓰고, 없으면 만든다.
fn restack(tags: &mut Vec<SpanTag>, own: &[usize], prev: &[usize], want: &[String], qname: &str) -> Vec<usize> {
    let mut stack: Vec<usize> = Vec::with_capacity(want.len());
    for (k, name) in want.iter().enumerate() {
        let of = |from: &[usize]| from.get(k).copied().filter(|t| from[..k] == stack[..] && tags[*t].name == *name && !tags[*t].empty);
        let t = of(own).or_else(|| of(prev)).unwrap_or_else(|| {
            tags.push(span_tag(qname, name));
            tags.len() - 1
        });
        stack.push(t);
    }
    stack
}

// ───────────────────────── 원래 글과 새 글 맞추기 ─────────────────────────

/// 새 문단 하나가 이어받는 원래 글 `from..to`와 그 가운데 그대로 남은 토막들(차례대로, 맞닿은 것은 하나로).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Cut {
    pub from: usize,
    pub to: usize,
    pub kept: Vec<Keep>,
}

/// 원래 글 `old..old + len`이 새 문단의 `new..new + len`에 그대로 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Keep {
    pub old: usize,
    pub new: usize,
    pub len: usize,
}

impl Cut {
    /// 그대로 남은 글자 수.
    pub fn len_kept(&self) -> usize {
        self.kept.iter().map(|k| k.len).sum()
    }

    fn keep(&mut self, old: usize, new: usize, len: usize) {
        match self.kept.last_mut() {
            _ if len == 0 => {}
            Some(k) if k.old + k.len == old && k.new + k.len == new => k.len += len,
            _ => self.kept.push(Keep { old, new, len }),
        }
    }

    /// 바뀐 곳들: (원래 글 범위, 새 글 범위). 길이가 `len`인 새 문단에서.
    fn changes(&self, len: usize) -> Vec<(Range<usize>, Range<usize>)> {
        let (mut o, mut n) = (self.from, 0);
        let mut out = Vec::new();
        for k in self.kept.iter().copied().chain([Keep { old: self.to, new: len, len: 0 }]) {
            if o < k.old || n < k.new {
                out.push((o..k.old, n..k.new));
            }
            (o, n) = (k.old + k.len, k.new + k.len);
        }
        out
    }
}

/// `align`이 문단에 나눠 준 한 구간: 앞 `head`자와 뒤 `tail`자가 그대로 남고 사이가 바뀐다.
#[derive(Debug, Clone, Copy)]
struct Part {
    from: usize,
    to: usize,
    head: usize,
    tail: usize,
}

fn same_head(a: &[char], b: &[char]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

fn same_tail(a: &[char], b: &[char]) -> usize {
    a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count()
}

/// 원래 글 전체와 새 글 전체를 견준다(글 하나만 고친 조각).
pub(super) fn cut(old: &[char], text: &[char]) -> Cut {
    let p = part(old, 0, old.len(), text);
    let mut c = Cut { from: 0, to: old.len(), kept: Vec::new() };
    c.keep(0, 0, p.head);
    c.keep(old.len() - p.tail, text.len() - p.tail, p.tail);
    c
}

fn part(old: &[char], from: usize, to: usize, text: &[char]) -> Part {
    let o = &old[from..to];
    let head = same_head(o, text);
    let tail = same_tail(&o[head..], &text[head..]);
    Part { from, to, head, tail }
}

/// 나뉜 자리 후보의 한도. 후보 수의 제곱 × 문단 수만큼 본다(글자를 칠 때마다 부른다).
const MAX_SPOTS: usize = 40;
/// 나뉜 자리를 글자마다 재어 보는 한도(글자 수 × 문단 수).
const MAX_PROBE: usize = 2_000_000;

/// 못(`anchors`)의 길이.
const ANCHOR: usize = 4;

/// 네 글자가 나온 자리.
struct Spot {
    /// 원래 글 자리. 원래 글이나 새 글에 두 번 나오면 `None`.
    old: Option<usize>,
    /// 새 글의 (문단, 문단 안 자리).
    new: Option<(usize, usize)>,
}

/// 원래 글과 새 글에 꼭 한 번씩 나오는 네 글자들 가운데 차례가 맞는 가장 긴 줄. 양 끝을 고친 문단의 가운데에 남은 글을 찾는다.
/// 돌려주는 것은 (원래 글 자리, 문단, 문단 안 자리, 길이).
fn anchors(old: &[char], texts: &[Vec<char>]) -> Vec<(usize, usize, usize, usize)> {
    let mut at: HashMap<&[char], Spot> = HashMap::new();
    for (o, w) in old.windows(ANCHOR).enumerate() {
        at.entry(w).and_modify(|e| e.old = None).or_insert(Spot { old: Some(o), new: None });
    }
    if at.is_empty() {
        return Vec::new();
    }
    for (j, t) in texts.iter().enumerate() {
        for (n, w) in t.windows(ANCHOR).enumerate() {
            match at.get_mut(w) {
                Some(e) if e.new.is_some() => e.old = None,
                Some(e) => e.new = Some((j, n)),
                None => {}
            }
        }
    }
    let mut pairs: Vec<((usize, usize), usize)> = at.into_values().filter_map(|e| e.new.zip(e.old)).collect();
    pairs.sort_unstable();
    // 원래 글 자리가 늘어나는 가장 긴 줄: ends[k] = 길이 k+1인 줄의 가장 작은 끝.
    let mut ends: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for (i, (_, o)) in pairs.iter().enumerate() {
        let k = ends.partition_point(|e| pairs[*e].1 < *o);
        prev.push(k.checked_sub(1).map(|k| ends[k]));
        if k == ends.len() {
            ends.push(i);
        } else {
            ends[k] = i;
        }
    }
    let mut chain = Vec::with_capacity(ends.len());
    let mut i = ends.last().copied();
    while let Some(k) = i {
        chain.push(pairs[k]);
        i = prev[k];
    }
    let mut out: Vec<(usize, usize, usize, usize)> = Vec::new();
    for ((j, n), o) in chain.into_iter().rev() {
        match out.last_mut() {
            Some((lo, lj, ln, len)) if o < *lo + *len || (j == *lj && n < *ln + *len) => {
                // 겹친다: 나란하면 늘리고 아니면 버린다.
                if j == *lj && o - *lo == n - *ln {
                    *len = o + ANCHOR - *lo;
                }
            }
            _ => out.push((o, j, n, ANCHOR)),
        }
    }
    out
}

/// 원래 글 `old`(조각 경계 `breaks`)를 `texts`에 나눠 준다. `pins`면 먼저 양쪽에 하나뿐인 글(`anchors`)을 맞추고, 그 사이는
/// 지우고 새로 친 글자 수의 합이 가장 작게 나눈다(`share`).
pub(super) fn align(old: &[char], breaks: &[usize], texts: &[Vec<char>], pins: bool) -> Vec<Cut> {
    let mut cuts = vec![Cut::default(); texts.len()];
    let Some(last) = texts.len().checked_sub(1) else { return cuts };
    let (mut o, mut j, mut n) = (0, 0, 0);
    let pins = if pins { anchors(old, texts) } else { Vec::new() };
    for (o1, j1, n1, len) in pins.into_iter().chain([(old.len(), last, texts[last].len(), 0)]) {
        let between: Vec<&[char]> = if j == j1 {
            vec![&texts[j][n..n1]]
        } else {
            let whole = texts[j + 1..j1].iter().map(Vec::as_slice);
            [&texts[j][n..]].into_iter().chain(whole).chain([&texts[j1][..n1]]).collect()
        };
        let inner: Vec<usize> = breaks.iter().filter(|b| o < **b && **b < o1).map(|b| b - o).collect();
        for (k, p) in share(&old[o..o1], &inner, &between).into_iter().enumerate() {
            let c = &mut cuts[j + k];
            let start = if k == 0 { n } else { 0 };
            if k > 0 {
                c.from = o + p.from;
            }
            c.to = o + p.to;
            c.keep(o + p.from, start, p.head);
            c.keep(o + p.to - p.tail, start + between[k].len() - p.tail, p.tail);
        }
        cuts[j1].keep(o1, n1, len);
        (o, j, n) = (o1 + len, j1, n1 + len);
    }
    cuts
}

/// 원래 글 한 토막을 `texts`에 나눠 준다. 지우고 새로 친 글자 수의 합이 가장 작은 나눔을 고르고, 같으면 앞 문단에 많이 준다.
fn share(old: &[char], breaks: &[usize], texts: &[&[char]]) -> Vec<Part> {
    let (n, len) = (texts.len(), old.len());
    let mut spots = BTreeSet::from([0, len]);
    if n > 1 && len > 0 {
        // 앞에서부터·뒤에서부터 그대로 남은 만큼 나아간 자리, 나눈 자리의 앞뒤 글이 가장 길게 맞는 자리, 조각 경계 차례로.
        let (mut l, mut r) = (0, len);
        let mut ends = Vec::new();
        for (a, b) in texts.iter().zip(texts.iter().rev()) {
            l += same_head(&old[l..], a);
            r -= same_tail(&old[..r], b);
            ends.extend([l, r]);
        }
        let mut scored: Vec<(usize, usize)> = Vec::new();
        if len.saturating_mul(n) <= MAX_PROBE {
            for w in texts.windows(2) {
                let best = (1..len).map(|x| (same_tail(&old[..x], w[0]) + same_head(&old[x..], w[1]), x)).max();
                scored.extend(best.filter(|(score, _)| *score > 1));
            }
            scored.sort_unstable_by(|a, b| b.cmp(a));
        }
        let near = ends.iter().copied().take(MAX_SPOTS / 4);
        let all = near.chain(scored.iter().map(|s| s.1)).chain(breaks.iter().copied()).chain(ends.iter().copied());
        for x in all {
            if spots.len() >= MAX_SPOTS {
                break;
            }
            spots.insert(x);
        }
    }
    let spots: Vec<usize> = spots.into_iter().collect();
    let last = spots.len() - 1;
    // rest[s] = 지금 문단부터 끝까지를 `spots[s]`부터 나눌 때의 가장 작은 값. 뒤 문단부터 채운다.
    let mut rest: Vec<usize> = vec![usize::MAX; spots.len()];
    rest[last] = 0;
    let mut picks: Vec<Vec<usize>> = vec![Vec::new(); n];
    for j in (0..n).rev() {
        let mut now = vec![usize::MAX; spots.len()];
        picks[j] = vec![last; spots.len()];
        let starts = if j == 0 { 0..1 } else { 0..spots.len() };
        for s in starts {
            for e in (s..spots.len()).rev() {
                if rest[e] == usize::MAX {
                    continue;
                }
                let c = part(old, spots[s], spots[e], texts[j]);
                let cost = rest[e] + (c.to - c.from) + texts[j].len() - 2 * (c.head + c.tail);
                if cost < now[s] {
                    now[s] = cost;
                    picks[j][s] = e;
                }
            }
        }
        rest = now;
    }
    let mut s = 0;
    texts
        .iter()
        .enumerate()
        .map(|(j, t)| {
            let e = picks[j][s];
            let c = part(old, spots[s], spots[e], t);
            s = e;
            c
        })
        .collect()
}

// ───────────────────────── 서식을 잃는지 보기 ─────────────────────────

/// 이웃한 고침에서 지운 글과 새로 친 글(각각 서식과 함께).
#[derive(Default)]
struct Moved {
    gone: Vec<(String, String)>,
    /// (글, 서식, 온통 새로 친 문단인가).
    typed: Vec<(String, String, bool)>,
    /// 지금 적는 문단이 원래 글을 하나도 이어받지 않았는가.
    fresh: bool,
    /// 부르는 쪽이 무리를 적어 주었는가(`OdtEdits::runs`).
    tracked: bool,
    /// 보지 않는다(`OdtEdits::inked`).
    off: bool,
}

impl Moved {
    fn gone(&mut self, text: &[char], mark: String) {
        if self.off {
            return;
        }
        self.gone.push((text.iter().collect::<String>().trim().to_owned(), mark));
    }

    fn typed(&mut self, text: &[char], mark: String) {
        if self.off {
            return;
        }
        self.typed.push((text.iter().collect(), mark, self.fresh));
    }

    /// 모은 것을 비우며, 지운 글이 다른 서식의 새 글로 옮겨 갔으면 거절한다.
    fn settle(&mut self) -> Result<(), ErrorCode> {
        let (gone, typed) = (std::mem::take(&mut self.gone), std::mem::take(&mut self.typed));
        if gone.is_empty() || typed.is_empty() {
            return Ok(());
        }
        // 서식마다 새 글을 글에 올 수 없는 글자로 이어 둔다.
        let mut by_mark: BTreeMap<(&str, bool), Vec<char>> = BTreeMap::new();
        for (t, m, fresh) in &typed {
            let all = by_mark.entry((m, *fresh)).or_default();
            all.extend(t.chars());
            all.push('\0');
        }
        let mut parts: BTreeMap<(&str, bool, usize), HashSet<&[char]>> = BTreeMap::new();
        for (g, gm) in &gone {
            let g: Vec<char> = g.chars().collect();
            let k = g.len().min(4);
            if k == 0 {
                continue;
            }
            let chance = |fresh: bool| self.tracked && (k == 1 || (fresh && k < 4));
            for ((m, fresh), all) in by_mark.iter().filter(|((m, fresh), _)| *m != gm.as_str() && !chance(*fresh)) {
                let parts = parts.entry((m, *fresh, k)).or_insert_with(|| all.windows(k).collect());
                if g.windows(k).any(|w| parts.contains(w)) {
                    return Err(UNSUPPORTED);
                }
            }
        }
        Ok(())
    }
}

/// 토막들(`c`의 원래 글 `from..to`)의 바뀐 곳들을 고쳐 새 글 `t`로 만든다.
fn change(all: &Runs, mut runs: Vec<Run>, c: &Cut, t: &[char], prefix: &str, moved: &mut Moved) -> Vec<Run> {
    // 뒤에서부터 고치면 앞쪽 자리는 그대로다.
    for (o, n) in c.changes(t.len()).into_iter().rev() {
        runs = change_one(all, runs, o.start - c.from..o.end - c.from, &t[n], prefix, moved);
    }
    runs
}

/// 토막들의 화면 글 `m0..m1`을 `x`로 바꾼다. 새로 친 글은 바뀐 곳이 시작하는 토막(끼워 넣기면 왼쪽 토막)의 서식을 따른다. 글이
/// 모두 지워진 토막은 버리되 문단이 비면 하나를 남긴다(다음에 칠 글의 서식).
fn change_one(all: &Runs, runs: Vec<Run>, m: Range<usize>, x: &[char], prefix: &str, moved: &mut Moved) -> Vec<Run> {
    let (m0, m1) = (m.start, m.end);
    let mut starts = Vec::with_capacity(runs.len());
    let mut at = 0;
    for r in &runs {
        starts.push(at..at + r.vis.len());
        at += r.vis.len();
    }
    let holds = |r: &Range<usize>| if m0 < m1 || m0 == 0 { r.start <= m0 && m0 < r.end } else { r.start < m0 && m0 <= r.end };
    let open_run = |r: &Run| r.stack.last().is_none_or(|t| !all.tags[*t].empty);
    let target = starts.iter().position(holds).or_else(|| runs.iter().position(open_run));
    let mut out: Vec<Run> = Vec::with_capacity(runs.len() + 1);
    let mut spare = None;
    for (i, (mut r, at)) in runs.into_iter().zip(starts).enumerate() {
        let (a, b) = (m0.clamp(at.start, at.end), m1.clamp(at.start, at.end));
        let put: &[char] = if target == Some(i) { x } else { &[] };
        if a == b && put.is_empty() {
            out.push(r);
            continue;
        }
        let gone: Vec<char> = r.vis.splice(a - at.start..b - at.start, put.iter().copied()).collect();
        if !gone.is_empty() {
            moved.gone(&gone, all.mark(&r.stack));
        }
        if !put.is_empty() {
            moved.typed(put, all.mark(&r.stack));
        }
        if r.is_mark() {
            out.push(Run { vis: Vec::new(), ..r.clone() });
        }
        let r = Run::of(r.stack, r.vis, prefix);
        if r.vis.is_empty() {
            spare.get_or_insert(r);
        } else {
            out.push(r);
        }
    }
    if target.is_none() && !x.is_empty() {
        moved.typed(x, String::new());
        out.push(Run::of(Vec::new(), x.to_vec(), prefix));
    }
    if out.iter().all(Run::is_mark) {
        out.extend(spare);
    }
    out
}

/// 토막들에서 화면 글 `from..to`를 떼어 낸다. 보이지 않는 토막은 그 자리가 끝나는 문단에 하나만 준다(맨 앞 것은 `first`에).
fn slice(runs: &[Run], from: usize, to: usize, first: bool, prefix: &str) -> Vec<Run> {
    let mut out = Vec::new();
    let mut at = 0;
    for r in runs {
        let (s, e) = (at, at + r.vis.len());
        at = e;
        let (a, b) = (from.max(s), to.min(e));
        if s == e {
            if (s == 0 && first) || (from < s && s <= to) {
                out.push(r.clone());
            }
        } else if a == s && b == e {
            out.push(r.clone());
        } else if a < b {
            out.push(Run::of(r.stack.clone(), r.vis[a - s..b - s].to_vec(), prefix));
        }
    }
    out
}

// ───────────────────────── 새 문단의 모양 ─────────────────────────

pub(super) struct Shape {
    kind: FragKind,
    pub qname: String,
    /// 여는 태그에 적은 스타일.
    style: Option<String>,
    /// 글자의 모양을 견줄 받은 스타일. `bred`면 그 바탕이고, 아니면 `style`과 같다.
    base: Option<String>,
    /// `style`이 새로 만드는 스타일이다.
    bred: Option<Bred>,
    pub open: String,
    /// 감쌀 span.
    wrap: Option<SpanTag>,
}

impl Shape {
    /// 여는 태그. 새 스타일을 쓰면 그 정의도 적게 한다.
    fn open(&self, dyes: &Dyes) -> &str {
        if let Some(b) = &self.bred {
            dyes.breed(b);
        }
        &self.open
    }
}

/// 스타일 `name`의 문단에서 나온 새 문단의 스타일: 쪽을 나누지 않는 것이면 그대로, 나누면 쪽 나눔만 뺀 것. `exact`가 아니거나 뺄 것 말고는 적힌
/// 것이 없으면 부모 스타일이다.
pub(super) fn flowing(map: &OdtMap, name: &str, exact: bool) -> (String, Option<Bred>) {
    match ink::bred(map, name).filter(|_| exact) {
        Some(b) => (b.name.clone(), Some(b)),
        None => (map.flowing_style(name), None),
    }
}

/// `m`을 이어받은 새 문단에 적힐 스타일.
pub(super) fn modelled(map: &OdtMap, m: &Model) -> (Option<String>, Option<Bred>) {
    match m.style.as_deref() {
        Some(s) if !m.whole => Some(flowing(map, s, true)).map(|(s, b)| (Some(s), b)).unwrap_or_default(),
        s => (s.map(str::to_owned), None),
    }
}

/// 여는 태그에 적힌 이름공간 선언(원문 글).
fn ns_decls(tag: &str) -> String {
    attr_spans(tag)
        .into_iter()
        .filter(|(n, _)| tag[n.clone()].starts_with("xmlns"))
        .map(|(_, whole)| format!(" {}", &tag[whole]))
        .collect()
}

/// `text:` 이름공간에 걸린 접두어. `attr`이면 속성에 쓸 것(기본 이름공간은 속성에 걸리지 않는다).
pub(super) fn text_ns_prefix(ns: &[(String, String)], attr: bool) -> Option<&str> {
    ns.iter()
        .rev()
        .enumerate()
        .find(|(k, (p, uri))| uri == TEXT_NS && !(attr && p.is_empty()) && !ns[ns.len() - k..].iter().any(|(q, _)| q == p))
        .map(|(_, (p, _))| p.as_str())
}

pub(super) fn attr_value(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push_str(&format!("&#{};", c as u32)),
            _ => out.push(c),
        }
    }
    out
}

/// 가장 가까운 본문 조각(거리가 같으면 뒤의 것). 화면에 보이지 않는 테두리를 두른 것은 다른 것이 없을 때만이다.
pub(super) fn nearest_body(map: &OdtMap, i: usize) -> Option<(usize, &Frag)> {
    let body = |j: usize| map.frag(j).filter(|f| f.shown && f.kind == FragKind::P && f.list.is_none()).map(|f| (j, f));
    let mut edged = None;
    for d in 1..map.spans.len().max(i + 1) {
        for x in [body(i + d), i.checked_sub(d).and_then(body)].into_iter().flatten() {
            if !map.styles().edged(x.1.style.as_deref()) {
                return Some(x);
            }
            edged = edged.or(Some(x));
        }
    }
    edged
}

/// `map`이 덮는 칸을 닮은 새 칸의 문단이 스타일을 이을 조각: 목록 밖의 첫 문단. 목록이나 제목만 든 칸이면 없고 기본 스타일을 쓴다. 화면의 새 칸도
/// 이것을 닮는다(`look.rs`).
pub(super) fn cell_heir(map: &OdtMap) -> Option<&Frag> {
    heir_at(map).and_then(|i| map.frag(i))
}

fn heir_at(map: &OdtMap) -> Option<usize> {
    map.spans.iter().position(|s| matches!(s, Span::Frag(f) if f.shown && f.kind == FragKind::P && f.list.is_none()))
}

/// 조각 `near`를 이웃으로 하는 새 문단의 모양. `exact`면 화면의 문단 모양을 아는 쪽의 고침이라 쪽 나눔을 뺀 나머지가 같은 스타일을 쓴다. `heading`이면 제목을 나눈 뒷부분이라 제목 그대로다.
/// `spot`은 새 문단이 놓일 목록이 있는가다. 목록 항목 뒤의 목록 밖 문단은 항목이 아니라 본문을 닮는다.
fn shape(map: &OdtMap, near: Option<usize>, heading: bool, model: Option<&Model>, spot: bool, exact: bool) -> Result<Shape, ErrorCode> {
    let xml = map.xml();
    let own = near.and_then(|i| map.frag(i)).filter(|f| spot || f.list.is_none()).filter(|f| f.kind == FragKind::P || (heading && f.kind != FragKind::Locked));
    let donor = own.or_else(|| near.and_then(|i| nearest_body(map, i)).map(|x| x.1));
    let mut ns = map.ns.to_vec();
    let (kind, qname, style, decls) = match donor {
        Some(f) => {
            let tag = &xml[f.open_tag.clone()];
            for (n, whole) in attr_spans(tag) {
                let value = whole.end - 1;
                let from = whole.start + tag[whole.clone()].find(['"', '\'']).ok_or(ErrorCode::Corrupt)? + 1;
                match tag[n].split_once(':') {
                    Some(("xmlns", p)) => ns.push((p.to_owned(), decode_attr(&tag[from..value])?)),
                    None if tag[whole].starts_with("xmlns") => ns.push((String::new(), decode_attr(&tag[from..value])?)),
                    _ => {}
                }
            }
            (f.kind, f.qname.clone(), f.style.clone(), ns_decls(tag))
        }
        None => {
            let p = text_ns_prefix(&ns, false).ok_or(UNSUPPORTED)?;
            let qname = if p.is_empty() { "p".to_owned() } else { format!("{p}:p") };
            (FragKind::P, qname, Some(STANDARD.to_owned()), String::new())
        }
    };
    let own_model = Model { style, whole: false };
    let model = model.filter(|_| kind == FragKind::P);
    let (style, bred) = match model {
        None if !exact => (own_model.style.as_deref().map(|s| map.flowing_style(s)), None),
        m => modelled(map, m.unwrap_or(&own_model)),
    };
    let base = if bred.is_some() { model.map_or(own_model.style, |m| m.style.clone()) } else { style.clone() };
    let mut attrs: Vec<(String, String)> = style.iter().map(|s| ("style-name".to_owned(), s.clone())).collect();
    if let (Some(f), FragKind::H { .. }) = (donor, kind) {
        let mut w = Walker::with_ns(&xml[f.open_tag.clone()], &map.ns);
        if let Some(EvKind::Open { attrs: old, .. }) = w.next_ev()?.map(|e| e.kind) {
            let kept = old.into_iter().filter(|(n, _)| matches!(n.as_str(), "text:outline-level" | "text:is-list-header"));
            attrs.extend(kept.map(|(n, v)| (local(&n).to_owned(), v)));
        }
    }
    let mut open = format!("<{qname}{decls}");
    if !attrs.is_empty() {
        let own = Some(text_prefix(&qname)).filter(|p| !p.is_empty());
        let p = own.or_else(|| text_ns_prefix(&ns, true)).ok_or(UNSUPPORTED)?;
        for (n, v) in &attrs {
            open.push_str(&format!(" {p}:{n}=\"{}\"", attr_value(v)));
        }
    }
    open.push('>');
    let wrap = own.and_then(|f| f.outer_span.as_ref().map(|s| (f, s))).map(|(f, s)| {
        let open = without_ids(&xml[s.open.clone()]);
        // 안쪽 전체를 감쌌으므로 어느 글자든 맨 바깥 스타일이 그것이다.
        let name = f.runs.first().and_then(|r| r.1.first()).cloned().unwrap_or_default();
        SpanTag { name, key: open.clone(), open, close: xml[s.close.clone()].to_owned(), empty: false }
    });
    Ok(Shape { kind, qname, style, base, bred, open, wrap })
}

/// 다시 묶을 때 새 문단의 모양(이어받는 것·새로 친 것)을 한 번씩만 정한다.
fn shape_once<'s, 'm>(known: &'s mut Shapes<'m>, map: &OdtMap, near: Option<usize>, keeps: bool, model: Option<&'m Model>, spot: bool) -> Result<&'s Shape, ErrorCode> {
    let exact = known.exact;
    let known = &mut known.known;
    let k = match known.iter().position(|(key, _)| *key == (keeps, model, spot)) {
        Some(k) => k,
        None => {
            known.push(((keeps, model, spot), shape(map, near, keeps, model, spot, exact)?));
            known.len() - 1
        }
    };
    Ok(&known[k].1)
}

/// 새 문단의 태그를 가르는 것: 첫 조각을 잇는가, 따로 정한 스타일, 목록 안인가.
type ShapeKey<'m> = (bool, Option<&'m Model>, bool);

/// 한 자리에서 만든 새 문단의 태그들.
struct Shapes<'m> {
    exact: bool,
    known: Vec<(ShapeKey<'m>, Shape)>,
}

impl Shapes<'_> {
    fn new(edits: &OdtEdits) -> Self {
        Shapes { exact: edits.inked, known: Vec::new() }
    }
}

/// 새 문단들을 차례대로 적는다.
fn new_paras<'t>(shape: &Shape, texts: impl IntoIterator<Item = (&'t str, Option<&'t Inks>)>, moved: &mut Moved, dyes: &Dyes) -> Result<Vec<u8>, ErrorCode> {
    let prefix = text_prefix(&shape.qname);
    let mut out = String::new();
    for (t, inks) in texts {
        let chars = new_text(t)?;
        moved.typed(&chars, shape.wrap.as_ref().map_or_else(String::new, |w| w.key.clone()));
        let tags: Vec<SpanTag> = shape.wrap.iter().cloned().collect();
        let mut all = Runs { runs: vec![Run::of((0..tags.len()).collect(), chars.clone(), prefix)], tags };
        if let Some(inks) = inks {
            paint(&mut all, &ink::settle(dyes.styles(), shape.base.as_deref(), inks), &shape.qname, dyes)?;
        }
        let runs = settle(all.runs, &chars, prefix)?;
        out.push_str(&format!("{}{}</{}>", shape.open(dyes), render(&all.tags, &runs, &mut HashSet::new()), shape.qname));
    }
    Ok(out.into_bytes())
}

/// 새 칸의 문단에 적을 수 있는 글인가.
pub(crate) fn plain_ok(t: &str) -> bool {
    new_text(t).is_ok()
}

/// 새 문단에 넣을 수 있는 글인가.
fn new_text(t: &str) -> Result<Vec<char>, ErrorCode> {
    if t.chars().all(writable) {
        Ok(t.chars().collect())
    } else {
        Err(UNSUPPORTED)
    }
}

// ───────────────────────── 고침 늘어놓기 ─────────────────────────

enum Touch<'a> {
    Edited(&'a str),
    /// 그림의 크기만 바뀐다.
    Sized((u32, u32)),
    Removed,
    /// 다시 묶는 첫 조각(`Layout::groups` 안의 자리).
    Head(usize),
    /// 다시 묶여 앞 조각으로 들어간 조각.
    Joined,
}

struct Group {
    /// `OdtEdits::regrouped` 안의 자리.
    at: usize,
    texts: Vec<Vec<char>>,
    heads: Vec<bool>,
    runs: Runs,
    /// 첫 조각의 글자 수.
    first_len: usize,
    cuts: Vec<Cut>,
}

impl Group {
    /// 첫 조각이 그대로인가(뒤에 새 문단이 붙거나 뒤 조각만 사라짐).
    fn head_same(&self, f: &Frag) -> bool {
        self.cuts[0].len_kept() == self.first_len && self.texts[0].len() == self.first_len && f.plain_text.chars().eq(self.texts[0].iter().copied())
    }

    /// 첫 조각의 바이트까지 그대로인가: 글도 모양도 같다.
    fn head_kept(&self, map: &OdtMap, f: &Frag, inks: Option<&Inks>) -> bool {
        self.head_same(f) && inks.is_none_or(|i| ink::untouched(map, f, i))
    }

    /// 새 문단 `j`가 첫 조각의 글(과 span)을 이어받는가. 아니면 새로 친 본문 문단이다.
    fn keeps(&self, f: &Frag, j: usize) -> bool {
        let c = &self.cuts[j];
        f.kind == FragKind::P || self.heads.get(j).copied().unwrap_or(!c.kept.is_empty() && c.from < self.first_len)
    }
}

struct Layout<'a> {
    touched: BTreeMap<usize, Touch<'a>>,
    groups: Vec<Group>,
    /// 조각 뒤에 더할 문단들: (`OdtEdits::added` 안의 자리, 글).
    after: BTreeMap<usize, Vec<(usize, &'a str)>>,
    front: Vec<(usize, &'a str)>,
    /// 맨 앞에 더할 문단이 놓일 구간 자리(그 구간 바로 앞). 첫 보이는 조각이고, 없으면 꼬리 빈틈이다.
    front_at: usize,
}

fn open_frag(map: &OdtMap, i: usize) -> Result<&Frag, ErrorCode> {
    let f = map.frag(i).ok_or(UNSUPPORTED)?;
    if f.editable && f.kind != FragKind::Locked {
        Ok(f)
    } else {
        Err(ErrorCode::PartLocked)
    }
}

/// 고침이 말이 되는지 보고 자리마다 늘어놓는다.
fn layout<'a>(map: &OdtMap, edits: &'a OdtEdits) -> Result<Layout<'a>, ErrorCode> {
    let shown = |s: &Span| matches!(s, Span::Frag(f) if f.shown);
    let front_at = map.spans.iter().position(shown).unwrap_or(map.spans.len().saturating_sub(1));
    let mut l =
        Layout { touched: BTreeMap::new(), groups: Vec::new(), after: BTreeMap::new(), front: Vec::new(), front_at };
    let mut seen = HashSet::new();
    let mut once = |i: usize| if seen.insert(i) { Ok(()) } else { Err(UNSUPPORTED) };
    for (i, text) in &edits.edited {
        once(*i)?;
        let f = open_frag(map, *i)?;
        // 글도 모양도 같으면 고친 것이 아니다.
        if f.plain_text != *text || edits.inks.get(&Seat::Frag(*i)).is_some_and(|inks| !ink::untouched(map, f, inks)) {
            l.touched.insert(*i, Touch::Edited(text));
        }
    }
    for i in &edits.removed {
        once(*i)?;
        open_frag(map, *i)?;
        l.touched.insert(*i, Touch::Removed);
    }
    for i in &edits.dropped {
        once(*i)?;
        // 보호한 표는 그대로 둔다. 쪽 모양을 정하는 첫 표도 뺄 수 없다.
        let table = map.table(*i).is_some_and(|t| !t.frame.guarded);
        if !table && map.picture(*i).is_none() {
            return Err(ErrorCode::PartLocked);
        }
        l.touched.insert(*i, Touch::Removed);
    }
    for (i, size) in &edits.sized {
        once(*i)?;
        map.picture(*i).ok_or(ErrorCode::PartLocked)?;
        l.touched.insert(*i, Touch::Sized(*size));
    }
    for (k, g) in edits.regrouped.iter().enumerate() {
        let (Some(&head), Some(&last), false) = (g.frags.first(), g.frags.last(), g.texts.is_empty()) else {
            return Err(UNSUPPORTED);
        };
        let texts = g.texts.iter().map(|t| new_text(t)).collect::<Result<Vec<_>, _>>()?;
        for i in &g.frags {
            once(*i)?;
        }
        // 한 무리는 한 묶음 안에서 새로 시작하지 않는다.
        if g.frags[1..].iter().any(|i| edits.runs.contains(i)) {
            return Err(UNSUPPORTED);
        }
        // 문서 차례이고, 사이에 보이는 다른 조각이 없다.
        let between = map.spans.iter().enumerate().take(last.saturating_add(1)).skip(head).filter(|(_, s)| shown(s)).map(|(i, _)| i);
        if !between.eq(g.frags.iter().copied()) {
            return Err(UNSUPPORTED);
        }
        let xml = map.content_xml();
        let decls = |f: &Frag| std::str::from_utf8(&xml[f.open_tag.clone()]).map(ns_decls).map_err(|_| ErrorCode::Corrupt);
        let first = open_frag(map, head)?;
        let heading = first.kind != FragKind::P;
        if !g.heads.is_empty() && (g.heads.len() != texts.len() || g.heads[0] != heading || (!heading && g.heads.contains(&true))) {
            return Err(UNSUPPORTED);
        }
        let mut runs = read_runs(map, first)?;
        let first_len = runs.text().len();
        let mut breaks = Vec::new();
        for &i in &g.frags[1..] {
            let f = open_frag(map, i)?;
            // 뒤 문단의 태그에만 선언된 접두어는 앞 문단 안에서 뜻을 잃는다.
            if decls(f)? != decls(first)? {
                return Err(UNSUPPORTED);
            }
            breaks.push(runs.text().len());
            runs.append(read_runs(map, f)?);
            l.touched.insert(i, Touch::Joined);
        }
        l.touched.insert(head, Touch::Head(l.groups.len()));
        // 못은 문단의 출처를 아는 쪽의 고침에만 쓴다. 그 밖에는 어느 글자가 남은 것인지 애매하면 거절한다.
        let cuts = align(&runs.text(), &breaks, &texts, !edits.runs.is_empty());
        l.groups.push(Group { at: k, texts, heads: g.heads.clone(), runs, first_len, cuts });
    }
    for (k, (at, text)) in edits.added.iter().enumerate() {
        match at {
            None if map.no_body => return Err(UNSUPPORTED),
            None => l.front.push((k, text)),
            // 선언 요소 사이에는 문단이 올 수 없다.
            Some(i) if !map.spans.get(*i).is_some_and(shown) => return Err(UNSUPPORTED),
            Some(i) => l.after.entry(*i).or_default().push((k, text)),
        }
    }
    // 첫 문단의 자동 스타일이 쪽을 나누면 문서의 쪽 모양(여백·머리말)도 거기서 정해진다. 그 앞에 문단이 오면 그 문단이 다음 쪽으로
    // 밀리고, 그것을 빼면 쪽 모양이 사라진다.
    let breaks = |f: &Frag| f.style.as_deref().is_some_and(|s| map.flowing_style(s) != s);
    // 그림이 빠지고 남은 문단은 그 스타일 그대로 그 자리에 있다.
    let heir = l.after.get(&front_at).and_then(|a| edits.models.get(&Seat::Added(a.first()?.0)));
    let heir = heir.is_some_and(|m| m.whole && map.frag(front_at).is_some_and(|f| f.style == m.style));
    if (map.frag(front_at).is_some_and(breaks) || map.breaking_table(front_at))
        && (!l.front.is_empty() || (matches!(l.touched.get(&front_at), Some(Touch::Removed)) && !heir))
    {
        return Err(UNSUPPORTED);
    }
    let kept = map.spans.iter().enumerate().any(|(i, s)| {
        matches!(s, Span::Frag(f) if f.shown && f.kind != FragKind::Locked)
            && !matches!(l.touched.get(&i), Some(Touch::Removed | Touch::Joined))
    });
    if !(edits.removed.is_empty() && edits.dropped.is_empty()) && !kept && edits.added.is_empty() {
        return Err(UNSUPPORTED);
    }
    Ok(l)
}

/// 빈 요소의 태그(`<a b="c"/>`)를 여는 태그로.
pub(super) fn opened(tag: &[u8]) -> Vec<u8> {
    let mut out = tag.strip_suffix(b"/>").unwrap_or(tag).trim_ascii_end().to_vec();
    out.push(b'>');
    out
}

/// 조각 `f`의 여는 태그를 그대로 두고 안쪽만 `inner`로 바꾼 바이트.
fn with_inner(xml: &[u8], f: &Frag, inner: &str) -> Vec<u8> {
    let tag = &xml[f.open_tag.clone()];
    let mut out = Vec::with_capacity(tag.len() + inner.len() + f.qname.len() + 4);
    if f.empty_element {
        out.extend_from_slice(&opened(tag));
    } else {
        out.extend_from_slice(tag);
    }
    out.extend_from_slice(inner.as_bytes());
    if f.empty_element {
        out.extend_from_slice(format!("</{}>", f.qname).as_bytes());
    } else {
        out.extend_from_slice(&xml[f.inner_range.end..f.range.end]);
    }
    out
}

/// 새 문단 하나의 바이트와 놓일 목록.
type Fresh = (Vec<u8>, Option<ListSpot>);

/// 다시 묶은 문단들: 첫 조각을 바꿀 바이트(그대로면 `None`)와 그 뒤에 놓을 새 문단들.
fn write_group(map: &OdtMap, i: usize, g: &Group, edits: &OdtEdits, moved: &mut Moved, dyes: &Dyes) -> Result<(Option<Vec<u8>>, Vec<Fresh>), ErrorCode> {
    let f = open_frag(map, i)?;
    let inks = |j: usize| edits.inks.get(&Seat::Group(g.at, j));
    let prefix = text_prefix(&f.qname);
    // 첫 조각 전체를 감싼 span: 빈 새 문단도 이것으로 감싼다.
    let outer: Vec<usize> = match (&f.outer_span, g.runs.runs.iter().find(|r| !r.is_mark() || !r.stack.is_empty())) {
        (Some(_), Some(r)) => r.stack.iter().take(1).copied().collect(),
        _ => Vec::new(),
    };
    // 통째로 새로 친 문단은 나뉜 자리 앞 글자의 서식을 잇는다(화면도 그렇다).
    let before = |to: usize| {
        let mut at = 0;
        let mut last = None;
        for r in &g.runs.runs {
            if at >= to && last.is_some() {
                break;
            }
            at += r.vis.len();
            if !r.vis.is_empty() {
                last = Some(r);
            }
        }
        last.map_or_else(Vec::new, |r| r.stack.clone())
    };
    let mut seen = HashSet::new();
    // 모양을 입히며 새 span을 더한다. 앞 문단에서 연 span의 번호는 그대로다.
    let mut tags = g.runs.tags.clone();
    let (mut head, mut rest) = (None, Vec::new());
    let mut shapes = Shapes::new(edits);
    for (j, (c, t)) in g.cuts.iter().zip(&g.texts).enumerate() {
        let seat = Seat::Group(g.at, j);
        if let Some(o) = edits.objects.get(&seat) {
            if j == 0 {
                return Err(UNSUPPORTED);
            }
            rest.push((put_object(map, o, shape_once(&mut shapes, map, Some(i), false, edits.models.get(&seat), false)?, Some(i), dyes)?.into_bytes(), None));
            continue;
        }
        let keeps = j == 0 || g.keeps(f, j);
        let part = slice(&g.runs.runs, c.from, c.to, j == 0, prefix);
        moved.fresh = j > 0 && c.from == c.to;
        if !keeps {
            for r in part.iter().filter(|r| !r.vis.is_empty()) {
                moved.gone(&r.vis, g.runs.mark(&r.stack));
            }
        }
        let runs = if !keeps {
            Vec::new()
        } else if part.iter().all(Run::is_mark) {
            let stack = if t.is_empty() { outer.clone() } else { before(c.from) };
            if !t.is_empty() {
                moved.typed(t, g.runs.mark(&stack));
            }
            part.into_iter().chain([Run::of(stack, t.clone(), prefix)]).collect()
        } else {
            change(&g.runs, part, c, t, prefix, moved)
        };
        let mut dress = |runs: Vec<Run>, style: Option<&str>| -> Result<Vec<Run>, ErrorCode> {
            let Some(own) = inks(j) else { return Ok(runs) };
            let mut all = Runs { tags: std::mem::take(&mut tags), runs };
            paint(&mut all, &ink::settle(dyes.styles(), style, own), &f.qname, dyes)?;
            tags = all.tags;
            Ok(all.runs)
        };
        if j == 0 {
            if g.head_kept(map, f, inks(0)) {
                seen.extend(runs.iter().flat_map(|r| r.stack.iter().copied()));
            } else {
                let runs = dress(runs, f.style.as_deref())?;
                head = Some(with_inner(map.content_xml(), f, &render(&tags, &settle(runs, t, prefix)?, &mut seen)));
            }
            continue;
        }
        let spot = edits.spots.get(&seat).copied();
        let shape = shape_once(&mut shapes, map, Some(i), keeps, edits.models.get(&seat), spot.is_some())?;
        if keeps {
            let runs = dress(runs, shape.base.as_deref())?;
            let inner = render(&tags, &settle(runs, t, prefix)?, &mut seen);
            rest.push((format!("{}{inner}</{}>", shape.open(dyes), shape.qname).into_bytes(), spot));
        } else {
            let text: String = t.iter().collect();
            rest.push((new_paras(shape, [(text.as_str(), inks(j))], moved, dyes)?, spot));
        }
    }
    moved.fresh = false;
    Ok((head, rest))
}

/// 고칠 칸.
pub(super) fn open_cell(map: &OdtMap, (frag, cell): (usize, usize)) -> Result<&OdtCell, ErrorCode> {
    let c = map.table(frag).and_then(|t| t.cells.get(cell)).ok_or(UNSUPPORTED)?;
    if c.locked {
        Err(ErrorCode::PartLocked)
    } else {
        Ok(c)
    }
}

/// 칸 요소의 원문에서 안쪽만 고친 것.
pub(super) fn cell_bytes(map: &OdtMap, c: &OdtCell, e: &OdtEdits, dyes: &Dyes) -> Result<String, ErrorCode> {
    if !e.cells.is_empty() || !e.shapes.is_empty() || !e.objects.is_empty() || !e.dropped.is_empty() {
        return Err(UNSUPPORTED);
    }
    let xml = map.xml();
    let utf8 = |b: Vec<u8>| String::from_utf8(b).map_err(|_| ErrorCode::Corrupt);
    let inner = plan_flow(&c.map, e, dyes)?;
    if c.empty_element {
        if inner.is_empty() {
            return Ok(xml[c.range.clone()].to_owned());
        }
        // `<table:table-cell/>`: 여는·닫는 태그로 풀어 쓴다.
        let mut bytes = opened(xml[c.open_tag.clone()].as_bytes());
        bytes.extend(inner.into_iter().flat_map(|o| o.bytes));
        bytes.extend_from_slice(format!("</{}>", c.qname).as_bytes());
        return utf8(bytes);
    }
    let mut out = Vec::with_capacity(c.range.len() + 64);
    let mut at = c.range.start;
    for o in inner {
        out.extend_from_slice(&xml.as_bytes()[at..o.at.start]);
        out.extend_from_slice(&o.bytes);
        at = o.at.end;
    }
    out.extend_from_slice(&xml.as_bytes()[at..c.range.end]);
    utf8(out)
}

/// 새 문단 자리에 놓을 그림 문단이나 표. `shape`는 그 자리의 새 본문 문단이다.
fn put_object(map: &OdtMap, o: &Object, shape: &Shape, near: Option<usize>, dyes: &Dyes) -> Result<String, ErrorCode> {
    match o {
        Object::Picture(p) => object::picture(map, p, (shape.open(dyes), &shape.qname), dyes),
        Object::Table(t) => object::table(map, t, |c| table_paras(map, near, c, dyes), dyes),
    }
}

/// 새 표의 칸 하나에 놓을 문단들.
fn table_paras(map: &OdtMap, near: Option<usize>, cell: &ShapeCell, dyes: &Dyes) -> Result<String, ErrorCode> {
    let one = String::new();
    let texts = if cell.paras.is_empty() { std::slice::from_ref(&one) } else { &cell.paras[..] };
    let mut out = Vec::new();
    for (i, t) in texts.iter().enumerate() {
        let shape = Shape { wrap: None, ..shape(map, near, false, cell.models.get(i).and_then(Option::as_ref), false, dyes.exact())? };
        out.extend(new_paras(&shape, [(t.as_str(), cell.inks.get(i))], &mut Moved { off: true, ..Moved::default() }, dyes)?);
    }
    String::from_utf8(out).map_err(|_| ErrorCode::Corrupt)
}

/// 새 칸에 놓을 문단들. `map`은 모양을 이어받을 칸의 지도다. `inks`는 문단마다의 모양이다(모르면 비었다).
pub(super) fn new_cell_paras(map: &OdtMap, texts: &[&str], inks: &[Inks], dyes: &Dyes) -> Result<String, ErrorCode> {
    let shape = shape(map, heir_at(map), false, None, false, dyes.exact())?;
    // 이웃 칸의 글을 감싼 글자 모양은 잇지 않는다: 새 칸은 그 칸의 문단 스타일대로 시작한다.
    let each = texts.iter().enumerate().map(|(i, t)| (*t, inks.get(i)));
    let bytes = new_paras(&Shape { wrap: None, ..shape }, each, &mut Moved { off: true, ..Moved::default() }, dyes)?;
    String::from_utf8(bytes).map_err(|_| ErrorCode::Corrupt)
}

/// 고침을 `content.xml`에서 바꿀 곳들로 옮긴다(앞에서부터, 겹치지 않음). 적을 수 없으면 까닭. 문서를 짓지 않는다.
pub(super) fn plan(map: &OdtMap, edits: &OdtEdits) -> Result<Vec<Op>, ErrorCode> {
    let (dye, mut ops) = plan_dyed(map, edits)?;
    // 새 자동 스타일은 문서 머리에 있어 늘 맨 앞이다.
    if let Some(dye) = dye {
        ops.insert(0, dye);
    }
    debug_assert!(ops.windows(2).all(|w| w[0].at.end <= w[1].at.start), "바꿀 곳이 겹침");
    Ok(ops)
}

/// `plan`과 같고, 문서 머리에 끼울 새 스타일을 따로 준다.
pub(super) fn plan_dyed(map: &OdtMap, edits: &OdtEdits) -> Result<(Option<Op>, Vec<Op>), ErrorCode> {
    let dyes = Dyes::new(map, edits.inked);
    let ops = plan_body(map, edits, &dyes)?;
    Ok((dyes.place(map.xml())?.map(|(at, bytes)| Op { at, bytes }), ops))
}

fn plan_body(map: &OdtMap, edits: &OdtEdits, dyes: &Dyes) -> Result<Vec<Op>, ErrorCode> {
    let mut ops = plan_flow(map, edits, dyes)?;
    for (i, shape) in &edits.shapes {
        let f = map.frag(*i).ok_or(UNSUPPORTED)?;
        ops.push(Op { at: f.range.clone(), bytes: reshape::write(map, *i, edits, shape, dyes)?.into_bytes() });
    }
    for (at, e) in edits.cells.iter().filter(|(at, _)| !edits.shapes.contains_key(&at.0)) {
        let c = open_cell(map, *at)?;
        // 칸 안에는 글만 있다.
        if !e.cells.is_empty() || !e.objects.is_empty() || !e.dropped.is_empty() {
            return Err(UNSUPPORTED);
        }
        let inner = plan_flow(&c.map, e, dyes)?;
        if !c.empty_element || inner.is_empty() {
            ops.extend(inner);
            continue;
        }
        ops.push(Op { at: c.range.clone(), bytes: cell_bytes(map, c, e, dyes)?.into_bytes() });
    }
    if !edits.cells.is_empty() || !edits.shapes.is_empty() {
        ops.sort_by_key(|o| (o.at.start, o.at.end));
    }
    Ok(ops)
}

/// 본문이나 칸 하나의 고침.
fn plan_flow(map: &OdtMap, edits: &OdtEdits, dyes: &Dyes) -> Result<Vec<Op>, ErrorCode> {
    let l = layout(map, edits)?;
    let mut ops: Vec<Op> = Vec::new();
    let mut moved = Moved { tracked: !edits.runs.is_empty(), off: edits.inked, ..Moved::default() };
    // `near` 곁에 더할 문단들.
    let added = |near: Option<usize>, texts: &[(usize, &str)], moved: &mut Moved| {
        let mut shapes = Shapes::new(edits);
        let mut out: Vec<Fresh> = Vec::new();
        for (k, t) in texts {
            let seat = Seat::Added(*k);
            let spot = edits.spots.get(&seat).copied();
            let shape = shape_once(&mut shapes, map, near, false, edits.models.get(&seat), spot.is_some())?;
            if let Some(o) = edits.objects.get(&seat) {
                out.push((put_object(map, o, shape, near, dyes)?.into_bytes(), None));
                continue;
            }
            out.push((new_paras(shape, [(*t, edits.inks.get(&seat))], moved, dyes)?, spot));
        }
        Ok::<_, ErrorCode>(out)
    };
    // 목록의 태그를 다시 엮어야 하면 바꿀 곳 대신 차례를 모은다.
    let woven = weaves(map, edits);
    let mut parts: Vec<Laid> = Vec::new();
    for (i, span) in map.spans.iter().enumerate() {
        if edits.runs.contains(&i) {
            moved.settle()?;
        }
        if i == l.front_at && !l.front.is_empty() {
            let near = map.frag(i).filter(|f| f.shown).map(|_| i);
            let at = span.range().start;
            moved.fresh = true;
            let new = added(near, &l.front, &mut moved)?;
            moved.fresh = false;
            if woven {
                parts.extend(new.into_iter().map(Laid::New));
            } else {
                ops.push(Op { at: at..at, bytes: new.into_iter().flat_map(|n| n.0).collect() });
            }
        }
        let Span::Frag(f) = span else {
            if woven {
                parts.push(Laid::Gap(span.range()));
            }
            continue;
        };
        let mut tail: Vec<Fresh> = Vec::new();
        match l.touched.get(&i) {
            None if f.shown => moved.settle()?,
            None | Some(Touch::Joined) => {}
            Some(Touch::Edited(text)) => {
                if !edits.inked {
                    note_edit(map, f, text, &mut moved)?;
                }
                if let Some(bytes) = write_edit(map, i, text, edits, dyes)? {
                    ops.push(Op { at: f.range.clone(), bytes });
                }
            }
            Some(Touch::Sized(size)) => {
                let tag = map.picture(i).ok_or(UNSUPPORTED)?.tag.clone();
                ops.push(Op { at: tag.clone(), bytes: object::sized(&map.xml()[tag], *size)?.into_bytes() });
            }
            Some(Touch::Removed) if !f.editable => {}
            Some(Touch::Removed) => {
                let runs = read_runs(map, f)?;
                for r in runs.runs.iter().filter(|r| !r.vis.is_empty()) {
                    moved.gone(&r.vis, runs.mark(&r.stack));
                }
            }
            Some(Touch::Head(g)) => {
                let (head, rest) = write_group(map, i, &l.groups[*g], edits, &mut moved, dyes)?;
                ops.extend(head.map(|bytes| Op { at: f.range.clone(), bytes }));
                tail = rest;
            }
        }
        if let Some(texts) = l.after.get(&i) {
            moved.fresh = true;
            tail.extend(added(Some(i), texts, &mut moved)?);
            moved.fresh = false;
        }
        let gone = matches!(l.touched.get(&i), Some(Touch::Removed | Touch::Joined));
        if woven {
            parts.push(if gone { Laid::Gone } else { Laid::Frag(f, std::mem::take(&mut ops)) });
            parts.extend(tail.into_iter().map(Laid::New));
            continue;
        }
        let bytes: Vec<u8> = tail.into_iter().flat_map(|n| n.0).collect();
        if gone {
            ops.push(Op { at: f.range.clone(), bytes });
        } else if !bytes.is_empty() {
            ops.push(Op { at: f.range.end..f.range.end, bytes });
        }
    }
    moved.settle()?;
    if woven { lay(map, parts, dyes) } else { Ok(ops) }
}

/// 목록의 태그를 다시 엮어야 하는 고침인가: 목록이 있거나 생기는 문서에서 문단이 늘거나 준다.
pub(crate) fn weaves(map: &OdtMap, edits: &OdtEdits) -> bool {
    let moves = !(edits.added.is_empty() && edits.removed.is_empty() && edits.regrouped.is_empty() && edits.dropped.is_empty());
    moves && !(map.lists.wraps.is_empty() && edits.spots.is_empty())
}

/// 고친 뒤의 차례와 그 바이트.
enum Laid<'a> {
    Gap(Range<usize>),
    Gone,
    /// 남은 조각과 그 안에서 바꿀 곳들.
    Frag(&'a Frag, Vec<Op>),
    New(Fresh),
}

/// 엮은 차례를 바꿀 곳들로 옮긴다. 원문의 바이트가 제 차례로 이어지는 곳은 바꾸지 않는다.
fn lay(map: &OdtMap, parts: Vec<Laid>, dyes: &Dyes) -> Result<Vec<Op>, ErrorCode> {
    let steps: Vec<Step> = parts
        .iter()
        .map(|p| match p {
            Laid::Gap(r) => Step::Gap(r.clone()),
            Laid::Gone => Step::Gone,
            Laid::Frag(f, _) => Step::Frag(f),
            Laid::New((_, spot)) => Step::New(*spot),
        })
        .collect();
    let mut gaps = weave::weave(map, &steps, dyes)?.gaps.into_iter();
    let xml = map.content_xml();
    let mut ops: Vec<Op> = Vec::new();
    let mut at = map.spans.first().map_or(0, |s| s.range().start);
    let mut new: Vec<u8> = Vec::new();
    // 제자리보다 앞당겨 적는 원문(닫는 태그 앞의 빈칸처럼)이 뒤에 올 조각의 자리(`limit`)를 넘으면 베껴 적는다.
    let keep = |at: &mut usize, new: &mut Vec<u8>, ops: &mut Vec<Op>, r: Range<usize>, limit: usize| {
        if r.start < *at || r.end > limit {
            new.extend_from_slice(&xml[r]);
            return;
        }
        if *at < r.start || !new.is_empty() {
            ops.push(Op { at: *at..r.start, bytes: std::mem::take(new) });
        }
        *at = r.end;
    };
    let chunks = |gap: Option<Vec<Chunk>>, at: &mut usize, new: &mut Vec<u8>, ops: &mut Vec<Op>, limit: usize| {
        for c in gap.unwrap_or_default() {
            match c {
                Chunk::Orig(r) => keep(at, new, ops, r, limit),
                Chunk::New(s) => new.extend_from_slice(s.as_bytes()),
            }
        }
    };
    let mut limits: Vec<usize> = parts.iter().rev().filter_map(|p| if let Laid::Frag(f, _) = p { Some(f.range.start) } else { None }).collect();
    for p in parts {
        let limit = limits.last().copied().unwrap_or(usize::MAX);
        match p {
            Laid::Gap(_) | Laid::Gone => {}
            Laid::Frag(f, inner) => {
                limits.pop();
                chunks(gaps.next(), &mut at, &mut new, &mut ops, limit);
                chunks(Some(vec![Chunk::Orig(f.range.clone())]), &mut at, &mut new, &mut ops, usize::MAX);
                ops.extend(inner);
            }
            Laid::New((bytes, _)) => {
                chunks(gaps.next(), &mut at, &mut new, &mut ops, limit);
                new.extend(bytes);
            }
        }
    }
    chunks(gaps.next(), &mut at, &mut new, &mut ops, usize::MAX);
    let end = map.spans.last().map_or(at, |s| s.range().end);
    if at < end || !new.is_empty() {
        ops.push(Op { at: at..end, bytes: new });
    }
    Ok(ops)
}

/// 글이나 모양을 바꾼 조각의 새 바이트. 그대로면 `None`. 글 노드 하나만 고쳐서 되면 그렇게 하고(`plan_frag`), 여러 서식에 걸친 고침은
/// 모양을 아는 쪽의 것일 때만 토막마다 다시 적는다.
fn write_edit(map: &OdtMap, i: usize, text: &str, edits: &OdtEdits, dyes: &Dyes) -> Result<Option<Vec<u8>>, ErrorCode> {
    let f = map.frag(i).ok_or(UNSUPPORTED)?;
    let plain = plan_frag(map, i, text);
    let inks = edits.inks.get(&Seat::Frag(i));
    if !edits.inked || (inks.is_none() && plain.is_ok()) {
        return plain;
    }
    let prefix = text_prefix(&f.qname);
    let new = new_text(text)?;
    let (mut all, bytes) = match plain {
        Ok(Some(b)) => (runs_in(map, &b, text)?, Some(b)),
        Ok(None) => (read_runs(map, f)?, None),
        Err(UNSUPPORTED) => {
            let all = read_runs(map, f)?;
            let c = cut(&all.text(), &new);
            let runs = change(&all, all.runs.clone(), &c, &new, prefix, &mut Moved { off: true, ..Moved::default() });
            (Runs { runs, ..all }, None)
        }
        Err(e) => return Err(e),
    };
    let painted = match inks {
        Some(inks) => paint(&mut all, &ink::settle(dyes.styles(), f.style.as_deref(), inks), &f.qname, dyes)?,
        None => false,
    };
    if !painted && (bytes.is_some() || f.plain_text == text) {
        return Ok(bytes);
    }
    let inner = render(&all.tags, &settle(all.runs, &new, prefix)?, &mut HashSet::new());
    Ok(Some(with_inner(map.content_xml(), f, &inner)))
}

/// 글만 바꾼 조각에서 지운 글과 새로 친 글을 적어 둔다.
fn note_edit(map: &OdtMap, f: &Frag, text: &str, moved: &mut Moved) -> Result<(), ErrorCode> {
    let runs = read_runs(map, f)?;
    let new: Vec<char> = text.chars().collect();
    let old = runs.text();
    let c = cut(&old, &new);
    let parts = runs.runs.clone();
    change(&runs, parts, &c, &new, text_prefix(&f.qname), moved);
    Ok(())
}

// ───────────────────────── 저장본에서 기대하는 것 ─────────────────────────

/// 저장본에서 기대하는 것 모두.
pub(super) struct Expected<'a> {
    /// 조각마다 (그 앞 빈틈 바이트, 조각)과 마지막 빈틈.
    pub frags: Vec<(Vec<u8>, Want<'a>)>,
    pub tail: Vec<u8>,
    /// 조각마다의 목록 자리. 비었으면 원문 그대로다.
    pub places: Vec<Option<Place>>,
}

/// 고침 뒤에 있어야 할 조각들의 차례. 적은 바이트(`plan`)는 문서 머리에 더한 새 스타일(`dye`)만 본다.
pub(super) fn expected<'a>(map: &'a OdtMap, edits: &'a OdtEdits, dye: Option<&Op>) -> Result<Expected<'a>, ErrorCode> {
    let l = layout(map, edits)?;
    let mut out: Vec<(Vec<u8>, Want<'a>)> = Vec::new();
    let mut gap: Vec<u8> = Vec::new();
    let mut steps: Vec<Step<'a>> = Vec::new();
    let own = |style: Option<&str>, seat: Seat| edits.inks.get(&seat).filter(|i| !i.is_empty()).map(|i| ink::settle(map.styles(), style, i));
    let fresh = |s: &Shape, text: String, marks: Marks, seat: Seat| Want::New {
        inks: own(s.base.as_deref(), seat),
        kind: s.kind,
        qname: s.qname.clone(),
        style: s.style.clone(),
        text,
        marks,
    };
    let fresh_all = |out: &mut Vec<(Vec<u8>, Want<'a>)>, steps: &mut Vec<Step<'a>>, gap: &mut Vec<u8>, near: Option<usize>, texts: &[(usize, &str)]| {
        if !texts.is_empty() {
            let mut shapes = Shapes::new(edits);
            for (k, t) in texts {
                let spot = edits.spots.get(&Seat::Added(*k)).copied();
                let s = shape_once(&mut shapes, map, near, false, edits.models.get(&Seat::Added(*k)), spot.is_some())?;
                steps.push(Step::New(spot));
                if let Some(o) = edits.objects.get(&Seat::Added(*k)) {
                    out.push((std::mem::take(gap), Want::Object(o, s.style.clone())));
                    continue;
                }
                out.push((std::mem::take(gap), fresh(s, t.to_string(), Marks::new(), Seat::Added(*k))));
            }
        }
        Ok::<(), ErrorCode>(())
    };
    for (i, span) in map.spans.iter().enumerate() {
        if i == l.front_at {
            let near = map.frag(i).filter(|f| f.shown).map(|_| i);
            fresh_all(&mut out, &mut steps, &mut gap, near, &l.front)?;
        }
        let Span::Frag(f) = span else {
            let (r, xml) = (span.range(), map.content_xml());
            steps.push(Step::Gap(r.clone()));
            match dye.filter(|d| r.start <= d.at.start && d.at.end <= r.end) {
                Some(d) => gap.extend([&xml[r.start..d.at.start], &d.bytes, &xml[d.at.end..r.end]].concat()),
                None => gap.extend_from_slice(map.slice(span)),
            }
            continue;
        };
        steps.push(if matches!(l.touched.get(&i), Some(Touch::Removed | Touch::Joined)) { Step::Gone } else { Step::Frag(f) });
        match l.touched.get(&i) {
            None if edits.shapes.contains_key(&i) || edits.cells.range((i, 0)..=(i, usize::MAX)).next().is_some() => {
                out.push((std::mem::take(&mut gap), Want::Table(i)));
            }
            None => out.push((std::mem::take(&mut gap), Want::Same(f))),
            Some(Touch::Edited(t)) => {
                out.push((std::mem::take(&mut gap), Want::Edited { frag: f, text: t.to_string(), marks: Marks::new(), inks: own(f.style.as_deref(), Seat::Frag(i)) }));
            }
            Some(Touch::Sized(size)) => out.push((std::mem::take(&mut gap), Want::Sized(i, *size))),
            Some(Touch::Removed | Touch::Joined) => {}
            Some(Touch::Head(g)) => {
                let g = &l.groups[*g];
                let old = g.runs.marks();
                let mut shapes = Shapes::new(edits);
                for (j, (c, t)) in g.cuts.iter().zip(&g.texts).enumerate() {
                    let text: String = t.iter().collect();
                    let keeps = j == 0 || g.keeps(f, j);
                    let mut marks: Marks = vec![None; t.len()];
                    let seat = Seat::Group(g.at, j);
                    let spot = edits.spots.get(&seat).copied();
                    if j > 0 {
                        steps.push(Step::New(spot));
                    }
                    if let Some(o) = edits.objects.get(&seat) {
                        let style = shape_once(&mut shapes, map, Some(i), false, edits.models.get(&seat), false)?.style.clone();
                        out.push((std::mem::take(&mut gap), Want::Object(o, style)));
                        continue;
                    }
                    // 모양을 따로 적었으면 그것을 본다.
                    let inks = edits.inks.get(&seat).filter(|i| !i.is_empty());
                    for k in c.kept.iter().filter(|_| keeps && inks.is_none()) {
                        for i in 0..k.len {
                            marks[k.new + i] = Some(old[k.old + i].clone());
                        }
                    }
                    let want = if j > 0 {
                        fresh(shape_once(&mut shapes, map, Some(i), keeps, edits.models.get(&seat), spot.is_some())?, text, marks, seat)
                    } else if g.head_kept(map, f, inks) {
                        Want::Same(f)
                    } else {
                        Want::Edited { frag: f, text, marks, inks: own(f.style.as_deref(), seat) }
                    };
                    out.push((std::mem::take(&mut gap), want));
                }
            }
        }
        if let Some(texts) = l.after.get(&i) {
            fresh_all(&mut out, &mut steps, &mut gap, Some(i), texts)?;
        }
    }
    if !weaves(map, edits) {
        return Ok(Expected { frags: out, tail: gap, places: Vec::new() });
    }
    // 빈틈은 목록의 태그를 다시 엮은 것이다.
    let woven = weave::weave(map, &steps, &Dyes::new(map, edits.inked))?;
    let xml = map.content_xml();
    let bytes = |gap: &[Chunk]| {
        let mut b = Vec::new();
        for c in gap {
            match c {
                Chunk::New(s) => b.extend_from_slice(s.as_bytes()),
                Chunk::Orig(r) => match dye.filter(|d| r.start <= d.at.start && d.at.end <= r.end) {
                    Some(d) => b.extend([&xml[r.start..d.at.start], &d.bytes, &xml[d.at.end..r.end]].concat()),
                    None => b.extend_from_slice(&xml[r.clone()]),
                },
            }
        }
        b
    };
    let mut gaps = woven.gaps.iter().map(|g| bytes(g));
    let frags = out.into_iter().map(|(_, w)| (gaps.next().unwrap_or_default(), w)).collect();
    Ok(Expected { frags, tail: gaps.next().unwrap_or_default(), places: woven.places })
}

/// 저장본 조각의 글자마다 서식이 기대와 같은가.
pub(super) fn marks_match(map: &OdtMap, f: &Frag, marks: &Marks) -> bool {
    if marks.iter().all(Option::is_none) {
        return true;
    }
    read_runs(map, f).is_ok_and(|r| {
        let got = r.marks();
        got.len() == marks.len() && got.iter().zip(marks).all(|(g, w)| w.as_ref().is_none_or(|w| w == g))
    })
}

/// `content.xml` 전체에서 하나뿐이어야 하는 속성 값(`xml:id`·`text:id`)을 차례 없이 모은다.
pub(super) fn ids(map: &OdtMap) -> Result<Vec<String>, ErrorCode> {
    let mut w = Walker::with_ns(map.xml(), &map.ns);
    let mut out = Vec::new();
    while let Some(ev) = w.next_ev()? {
        if let EvKind::Open { attrs, .. } = ev.kind {
            out.extend(attrs.into_iter().filter(|(n, _)| n == "xml:id" || n == "text:id").map(|(n, v)| n + "=" + &v));
        }
    }
    out.sort_unstable();
    Ok(out)
}
