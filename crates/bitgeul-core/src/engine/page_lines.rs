//! 저장할 때 본문 줄의 세로 자리가 쪽마다 다시 시작하게 적는다.
//!
//! 한/글이 적는 줄의 세로 자리(`vertical_pos`)는 쪽마다 0에서 다시 시작하고, 한/글은 적힌 자리를 믿는다. rhwp는 받은 되감김은 지키지만 새로 만들지는
//! 않아, 한 쪽이던 문서가 길어지거나 새 문서에 여러 쪽을 쓰면 자리가 쪽을 넘어서도 계속 쌓인다. 그대로 저장하면 다시 열 때 쪽마다 줄 한둘이 밀려
//! 쪽이 하나 늘기도 한다. 그래서 내보내는 동안만([`PerPage`]) 조판이 나눈 쪽에 맞추어 되감고, 놓을 때 되돌린다.
//!
//! 되감김이 하나도 없는 한 단짜리 구역만 고친다. 하나라도 있으면 한/글이 나눈 쪽이 적혀 있는 것이므로 받은 그대로 둔다. 쌓인 채로 온 구역도(데모 10까지
//! 저장한 것) 줄이 받은 그대로면 두어, 고친 것을 모두 되돌린 저장본이 받은 파일과 같게 한다([`piled`]).

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::{Deref, DerefMut};

use rhwp::model::document::{Document, Section};
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::ParaShape;
use rhwp::DocumentCore;
use serde::Deserialize;

use super::journal::EditJournal;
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
    let at = |(p, l): Start| section.paragraphs.get(p).and_then(|p| Some(p.line_segs.get(l)?.vertical_pos - if l == 0 { above(p) } else { 0 }));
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

/// 구역마다, 쪽의 첫 줄. 앞 쪽에서 이어진 표가 쪽의 맨 위에 있으면 그 뒤의 글이 어느 높이에 놓이는지 여기서는 모르므로 `None`이다.
pub(super) fn page_starts(core: &DocumentCore) -> Vec<Vec<Option<Start>>> {
    #[derive(Deserialize)]
    struct Spot {
        list: u32,
        para: usize,
        pos: u32,
    }
    #[derive(Deserialize)]
    struct First {
        sec: usize,
        para: usize,
    }
    let doc: &Document = core.document();
    let spots: Vec<Option<Spot>> = core.page_caret_starts().ok().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    let mut out = vec![Vec::new(); doc.sections.len()];
    for (page, spot) in spots.into_iter().enumerate() {
        let Some(first) = core.get_position_of_page_native(page).ok().and_then(|j| serde_json::from_str::<First>(&j).ok()) else { return Vec::new() };
        let Some(starts) = out.get_mut(first.sec) else { return Vec::new() };
        let before: usize = doc.sections[..first.sec].iter().map(|s| s.paragraphs.len()).sum();
        let own = spot.filter(|s| s.list == 0 && s.para == before + first.para);
        starts.push(own.and_then(|s| {
            let lines = &doc.sections[first.sec].paragraphs.get(first.para)?.line_segs;
            Some((first.para, lines.iter().rposition(|l| l.text_start <= s.pos)?))
        }));
    }
    out
}
