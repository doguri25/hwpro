//! 저장할 때 본문 줄의 세로 자리가 쪽마다 다시 시작하게 적는다.
//!
//! 한/글이 적는 줄의 세로 자리(`vertical_pos`)는 쪽마다 0에서 다시 시작하고, 한/글은 적힌 자리를 믿는다. rhwp는 받은 되감김은 지키지만 새로 만들지는
//! 않아, 한 쪽이던 문서가 길어지거나 새 문서에 여러 쪽을 쓰면 자리가 쪽을 넘어서도 계속 쌓인다. 그대로 저장하면 다시 열 때 쪽마다 줄 한둘이 밀려
//! 쪽이 하나 늘기도 한다. 그래서 내보내는 동안만([`PerPage`]) 조판이 나눈 쪽에 맞추어 되감고, 놓을 때 되돌린다.
//!
//! 되감김이 하나도 없는 한 단짜리 구역만 고친다. 하나라도 있으면 한/글이 나눈 쪽이 적혀 있는 것이므로 받은 그대로 둔다. 쌓인 채로 온 구역도(데모 10까지
//! 저장한 것) 줄이 받은 그대로면 두어, 고친 것을 모두 되돌린 저장본이 받은 파일과 같게 한다([`piled`]).

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

use rhwp::model::control::Control;
use rhwp::model::document::Section;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::TextWrap;
use rhwp::model::style::ParaShape;
use rhwp::DocumentCore;
use serde::Deserialize;
use serde_json::Value;

use super::band::common;
use super::host_row::line_of;
use super::journal::EditJournal;
use super::place::first_page;
use super::zone::has_columns;

/// 쪽이 시작하는 줄: (본문 문단, 줄).
pub(super) type Start = (usize, usize);

/// 되감지 않고 쌓인 채 온 구역과 그 줄의 지문([`piled`]).
pub(super) type Piled = BTreeMap<u32, u64>;

/// 내보내는 동안만 세로 자리를 되감아 두는 보호자. 놓을 때 되돌린다(실패·패닉에도).
pub(crate) struct PerPage<'a> {
    core: &'a mut DocumentCore,
    /// (구역, 문단, 본디 자리들).
    was: Vec<(usize, usize, Vec<i32>)>,
}

impl<'a> PerPage<'a> {
    /// `wanted`가 참인 구역만 본다.
    pub(crate) fn new(core: &'a mut DocumentCore, wanted: impl Fn(u32, &Section) -> bool) -> PerPage<'a> {
        let mut was = Vec::new();
        for (s, starts) in page_starts(core).into_iter().enumerate() {
            let Some(section) = core.document().sections.get(s).filter(|sec| starts.len() > 1 && !has_columns(sec) && wanted(s as u32, sec) && !restarts(sec)) else { continue };
            let moves = rewound(section, &starts, &core.document().doc_info.para_shapes);
            let paras = &mut core.document_mut().sections[s].paragraphs;
            for (i, now) in moves {
                let lines = &mut paras[i].line_segs;
                was.push((s, i, lines.iter().map(|l| l.vertical_pos).collect()));
                lines.iter_mut().zip(now).for_each(|(l, v)| l.vertical_pos = v);
            }
        }
        PerPage { core, was }
    }
}

impl Deref for PerPage<'_> {
    type Target = DocumentCore;

    fn deref(&self) -> &DocumentCore {
        self.core
    }
}

impl DerefMut for PerPage<'_> {
    fn deref_mut(&mut self) -> &mut DocumentCore {
        self.core
    }
}

impl Drop for PerPage<'_> {
    fn drop(&mut self) {
        if self.was.is_empty() {
            return;
        }
        let sections = &mut self.core.document_mut().sections;
        for (s, i, v) in self.was.drain(..) {
            sections[s].paragraphs[i].line_segs.iter_mut().zip(v).for_each(|(l, v)| l.vertical_pos = v);
        }
    }
}

/// 저장할 때 쪽마다 되감아 적을 구역인가. 손대지 않은 구역과, 쌓인 채 온 줄이 그대로인 구역은 받은 바이트 그대로이고, 고칠 때마다 되감아 둔 구역(`flow.rs`)은
/// 화면에 보이는 자리 그대로 적는다.
pub(super) fn rewinds(journal: &EditJournal, section: u32, sec: &Section) -> bool {
    let flows = journal.turns.contains_key(&section) && !journal.refolded(section);
    journal.section(section).is_some() && !flows && journal.piled.get(&section) != Some(&print(sec))
}

/// 받은 문서에서 자리가 쌓인 채 온 구역들. 저장 기준을 만들 때 정한다.
pub(super) fn piled(core: &DocumentCore, starts: &[Vec<Option<Start>>]) -> Piled {
    let sections = &core.document().sections;
    let many = starts.iter().enumerate().filter(|(_, starts)| starts.len() > 1);
    many.filter_map(|(s, _)| Some((s as u32, sections.get(s).filter(|sec| !restarts(sec))?))).map(|(s, sec)| (s, print(sec))).collect()
}

/// 구역의 본문 줄이 어디서 시작해 어느 높이에 있는지를 줄인 지문.
pub(super) fn print(section: &Section) -> u64 {
    let mut h = DefaultHasher::new();
    for p in &section.paragraphs {
        p.line_segs.len().hash(&mut h);
        p.line_segs.iter().for_each(|l| (l.text_start, l.vertical_pos).hash(&mut h));
    }
    h.finish()
}

/// 본문 줄의 자리가 앞 줄보다 위로 돌아가는 데가 있는가.
fn restarts(section: &Section) -> bool {
    let v = section.paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| l.vertical_pos);
    v.clone().zip(v.skip(1)).any(|(a, b)| b < a)
}

/// 쪽의 첫 줄이 쪽의 맨 위에 오게 옮긴 자리. 바뀌는 문단만 준다. 문단이 쪽의 맨 위에서 시작하면 문단 위 간격만큼 내려온 자리다(한/글도 그렇게 적는다).
fn rewound(section: &Section, starts: &[Option<Start>], shapes: &[ParaShape]) -> Vec<(usize, Vec<i32>)> {
    // 문단 모양은 간격을 두 배로 적는다.
    let above = |p: &Paragraph| shapes.get(usize::from(p.para_shape_id)).map_or(0, |s| s.spacing_before / 2);
    // 자리를 따로 차지하는 표나 그림이 쪽의 맨 위에 있으면 되감지 않는다. 앞 쪽에서 이어진 자리에서는 rhwp가 표를 놓고 그 줄을 표 아래에 두지만, 쪽의 처음에서
    // 되감긴 자리에서는 줄을 표의 옆에 숨겨, 표 뒤의 글이 화면보다 한 줄 올라간다.
    let apart = |p: &Paragraph| p.controls.iter().filter_map(common).any(|c| !c.treat_as_char && c.text_wrap == TextWrap::TopAndBottom);
    let first = |p: &&Paragraph, l: usize| l > 0 || !apart(p);
    let at = |(p, l): Start| section.paragraphs.get(p).filter(|p| first(p, l)).and_then(|p| Some(p.line_segs.get(l)?.vertical_pos - if l == 0 { above(p) } else { 0 }));
    let mut turns = starts.iter().skip(1).flatten().filter_map(|s| Some((*s, at(*s)?))).peekable();
    let mut base = 0;
    let mut out = Vec::new();
    for (i, p) in section.paragraphs.iter().enumerate() {
        let now: Vec<i32> = (0..p.line_segs.len())
            .map(|l| {
                while let Some((_, top)) = turns.next_if(|(s, _)| *s <= (i, l)) {
                    base = top;
                }
                p.line_segs[l].vertical_pos - base
            })
            .collect();
        if base != 0 && now.iter().zip(&p.line_segs).any(|(n, l)| *n != l.vertical_pos) {
            out.push((i, now));
        }
    }
    out
}

/// 구역 하나의 쪽들.
#[derive(Debug, Clone, Default)]
pub(super) struct Pages {
    /// 문서에서 센 첫 쪽의 번호.
    pub first: usize,
    /// 쪽마다의 첫 줄([`page_starts`]).
    pub starts: Vec<Option<Start>>,
}

/// 쪽을 나눈 뒤 구역마다 한 번만 센 쪽들. 쪽을 다시 나누면 잊는다.
#[derive(Default)]
pub(super) struct Starts(RefCell<BTreeMap<u32, Rc<Pages>>>);

impl Starts {
    pub(super) fn of(&self, core: &DocumentCore, section: u32) -> Rc<Pages> {
        Rc::clone(self.0.borrow_mut().entry(section).or_insert_with(|| Rc::new(section_pages(core, section as usize))))
    }

    /// 쪽을 다시 나누기 전이나 뒤에 부른다.
    pub(super) fn forget(&self) {
        self.0.borrow_mut().clear();
    }
}

/// 쪽의 맨 위에 놓인 것의 문단.
#[derive(Clone, Copy, PartialEq, Deserialize)]
struct First {
    sec: usize,
    para: usize,
}

fn first_of(core: &DocumentCore, page: usize) -> Option<First> {
    serde_json::from_str(&core.get_position_of_page_native(page).ok()?).ok()
}

/// 구역마다, 쪽의 첫 줄. 앞 쪽에서 이어진 표나, 앞 쪽에 줄을 둔 문단의 개체가 쪽의 맨 위에 있으면 그 뒤의 글이 어느 높이에 놓이는지 여기서는 모르므로
/// `None`이다.
pub(super) fn page_starts(core: &DocumentCore) -> Vec<Vec<Option<Start>>> {
    let asked = Asked::default();
    let mut out = vec![Vec::new(); core.document().sections.len()];
    for page in 0..core.page_count() as usize {
        let Some(first) = first_of(core, page) else { return Vec::new() };
        let Some(starts) = out.get_mut(first.sec) else { return Vec::new() };
        let start = asked.line(core, page, first, starts.is_empty()).map(|l| (first.para, l));
        starts.push(start);
    }
    out
}

/// [`page_starts`]에서 구역 하나만. 고칠 때마다 부르므로 다른 구역의 쪽은 보지 않는다.
fn section_pages(core: &DocumentCore, section: usize) -> Pages {
    let count = core.page_count() as usize;
    // 쪽은 구역의 차례로 이어진다.
    let edge = |past: bool| {
        let (mut lo, mut hi) = (0, count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let sec = first_of(core, mid)?.sec;
            if sec < section || past && sec == section { lo = mid + 1 } else { hi = mid }
        }
        Some(lo)
    };
    let Some((first, end)) = edge(false).zip(edge(true)) else { return Pages::default() };
    let asked = Asked::default();
    let start = |page: usize| {
        let at = first_of(core, page)?;
        Some((at.para, asked.line(core, page, at, page == first)?))
    };
    Pages { first, starts: (first..end).map(start).collect() }
}

/// 커서가 설 수 있는 쪽의 첫 자리(`page_caret_starts`).
#[derive(Clone, Copy, Deserialize)]
struct Spot {
    list: u32,
    para: usize,
    pos: u32,
}

/// 쪽의 첫 줄을 세는 동안 rhwp에 물은 것. 모든 쪽의 커서 자리를 묻는 일(표만 이어지는 쪽마다 문서를 모두 훑는다)과 쪽 하나를 다시 재는 일([`measured`])은
/// 그것으로만 아는 쪽이 있을 때만 한다.
#[derive(Default)]
struct Asked {
    spots: OnceCell<Vec<Option<Spot>>>,
    /// 표만 이어지는 쪽의 수(어림).
    long: OnceCell<usize>,
    /// 쪽 하나를 다시 잰 횟수.
    pages: Cell<usize>,
}

impl Asked {
    /// 쪽 `page`의 첫 줄. `fresh`는 구역의 첫 쪽인가.
    fn line(&self, core: &DocumentCore, page: usize, first: First, fresh: bool) -> Option<usize> {
        let p = core.document().sections.get(first.sec)?.paragraphs.get(first.para)?;
        let lines = p.line_segs.len();
        if lines == 0 || fresh && first.para == 0 || p.controls.is_empty() && lines == 1 {
            return (lines > 0).then_some(0);
        }
        // 앞 쪽에 놓인 것이 있는 문단인가.
        let split = first_page(core, (first.sec as u32, first.para as u32)).is_some_and(|at| (at as usize) < page);
        if !split && sole(p) {
            return Some(0);
        }
        if lines == 1 {
            return None;
        }
        let line = if self.dear(core) { measured(core, page, first.para, p)? } else { self.caret(core, page, first, p)? };
        // 앞 쪽에서 시작한 문단의 개체만 넘어왔다.
        (line > 0 || !split || p.controls.is_empty()).then_some(line)
    }

    /// 커서의 자리로 안 첫 줄. 커서가 다른 문단에 서면 앞 쪽에서 이어진 표로 시작하는 쪽이다.
    fn caret(&self, core: &DocumentCore, page: usize, first: First, p: &Paragraph) -> Option<usize> {
        let spots = self.spots.get_or_init(|| core.page_caret_starts().ok().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default());
        let before: usize = core.document().sections[..first.sec].iter().map(|s| s.paragraphs.len()).sum();
        let s = (*spots.get(page)?).filter(|s| s.list == 0 && s.para == before + first.para)?;
        let line = p.line_segs.iter().rposition(|l| l.text_start <= s.pos)?;
        if plain(p, s.pos, line) { Some(line) } else { measured(core, page, first.para, p) }
    }

    /// 모든 쪽의 커서 자리를 묻는 것보다 쪽 하나를 다시 재는 것이 싼가.
    fn dear(&self, core: &DocumentCore) -> bool {
        /// 다시 재는 쪽 하나가 표만 이어지는 쪽 몇에 맞먹는가.
        const WORTH: usize = 4;
        if self.spots.get().is_some() {
            return false;
        }
        let long = *self.long.get_or_init(|| {
            let tables = |f: &First| core.document().sections[f.sec].paragraphs.get(f.para).is_some_and(|p| p.controls.iter().any(|c| matches!(c, Control::Table(_))));
            let firsts: Vec<Option<First>> = (0..core.page_count() as usize).map(|page| first_of(core, page)).collect();
            firsts.windows(2).filter(|w| w[0] == w[1] && w[1].as_ref().is_some_and(tables)).count()
        });
        self.pages.set(self.pages.get() + 1);
        self.pages.get() * WORTH <= long
    }
}

/// 쪽에 처음 나오는 문단이면 늘 첫 줄에서 시작하는가. 글자처럼 놓인 개체가 뒤 줄에 있으면 그 개체가 쪽의 맨 위에 적힐 수 있다.
fn sole(p: &Paragraph) -> bool {
    let inline = |(_, c): &(usize, &Control)| common(c).is_some_and(|c| c.treat_as_char);
    p.controls.iter().enumerate().filter(inline).all(|(k, _)| line_of(p, k).unwrap_or(0) == 0)
}

/// 커서의 자리 `pos`가 든 줄 `line`을 쪽의 첫 줄로 믿어도 되는가. rhwp는 커서를 문단 앞머리의 개체들 뒤로 밀어 놓지만, 개체마다 여덟 자가 가장 멀다. 그보다
/// 뒤의 자리는 정말 쪽을 시작한 줄이다. 앞 쪽에서 이어진 표는 커서의 자리가 건너뛰고, 문단의 가운데에 글자처럼 놓인 표에서 시작하는 쪽은 문단의 처음이라 한다.
fn plain(p: &Paragraph, pos: u32, line: usize) -> bool {
    const SLOT: usize = 8;
    let inline = |c: &Control| common(c).is_some_and(|c| c.treat_as_char);
    let table = p.controls.iter().any(|c| matches!(c, Control::Table(_)));
    !table && (pos as usize > p.controls.len() * SLOT || line == 0 && !p.controls.iter().any(inline))
}

/// 쪽 `page`를 다시 재어 안, 맨 위에 놓인 문단 `p`(`para`번)의 줄. 앞 쪽에서 이어진 표를 지나 처음 놓인 것이 다른 문단이면 없다.
fn measured(core: &DocumentCore, page: usize, para: usize, p: &Paragraph) -> Option<usize> {
    let pages = core.dump_page_items_json(Some(u32::try_from(page).ok()?));
    let items: Vec<&Value> = pages.get(0)?.get("columns")?.as_array()?.iter().filter_map(|c| c.get("items")?.as_array()).flatten().collect();
    let number = |item: &Value, key: &str| item.get(key).and_then(Value::as_u64).map(|n| n as usize);
    let kind = |item: &Value| item.get("kind").and_then(Value::as_str).unwrap_or_default().to_owned();
    let passed = |item: &&&Value| item.get("isContinuation").and_then(Value::as_bool).unwrap_or(false) || number(item, "paraIndex").is_none();
    let here = items.iter().find(|item| !passed(item)).filter(|item| number(item, "paraIndex") == Some(para))?;
    let line = |item: &Value| match kind(item).as_str() {
        "fullParagraph" => Some(0),
        "partialParagraph" => number(item, "startLine"),
        _ => {
            let k = number(item, "controlIndex")?;
            let inline = p.controls.get(k).and_then(common).is_some_and(|c| c.treat_as_char);
            if inline { line_of(p, k) } else { Some(0) }
        }
    };
    line(items[0]).or_else(|| line(here))
}
