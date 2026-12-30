//! 받은 문서(ODT)의 목록을 화면에 보이기. 원문의 목록마다 번호 하나(`ListSpot::list`)를 받아 문단 모양에 잇고, 문단이 나뉘고 합쳐져도
//! 그 문단 모양을 따라 어느 목록의 어느 깊이인지 되읽는다(`DocEngine::list_at`). 기호와 번호의 생김새는 목록 스타일마다의 번호 정의가 정한다.
//!
//! 번호 세기(`Counts`)는 저장본을 읽는 쪽(`odt/lists.rs`)과 화면이 함께 쓴다. rhwp는 번호 정의마다 이어 세므로, 우리 셈과 달라지는 항목에만
//! "새 번호로 시작"을 준다(`DocEngine::renumber_lists`, 고칠 때마다).
//!
//! 본문이나 제목을 새 목록으로 만들면(`head_of`) 그 문단의 모양에 머리만 단다. 그런 문단이 이어진 것이 새 목록 하나다(`FRESH`).

use std::collections::HashMap;

use rhwp::model::paragraph::NumberingRestart;
use rhwp::model::style::{HeadType, ParaShape, NUMBERING_LEVELS};
use rhwp::DocumentCore;

use super::build::{self, ParaKind};
use super::looks::{self, TAG};
use super::DocEngine;

/// 앱에서 새로 만든 목록의 번호.
pub(crate) const FRESH: u32 = u32::MAX;

/// 목록 항목의 문단 모양임을 알리는 왼쪽 여백의 끝 두 자리. 마크다운의 여백(백의 배수, 인용은 2~16)과 겹치지 않는다.
const MARGIN_TAG: i32 = 22;
/// 새 목록의 기호가 놓일 자리(HU의 두 배. 0.6cm쯤).
const FRESH_HEAD: i32 = 3_600;
/// `ParaShape::attr1`에서 머리의 종류와 수준.
const HEAD_BITS: u32 = 0b11111 << 23;

/// 목록 안의 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ListSpot {
    /// 원문 목록의 번호. 번호를 이어 세는 목록들은 하나다.
    pub list: u32,
    /// 0부터.
    pub depth: u8,
    pub ordered: bool,
    /// 항목의 둘째 문단부터(기호와 번호가 없다).
    pub follow: bool,
}

/// 목록 스타일의 수준 하나의 생김새.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelLook {
    /// 글머리표. 번호면 `None`이다.
    pub bullet: Option<char>,
    /// rhwp의 번호 꼴(`^1.`)과 숫자 모양 번호.
    pub format: String,
    pub digits: u8,
    /// 첫 번호.
    pub first: u32,
}

/// 문단 모양에 딸린 목록 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ListLook {
    pub spot: ListSpot,
    /// `Looks::lists` 안의 번호.
    pub style: usize,
}

/// 목록마다 깊이마다의 지금 번호.
#[derive(Debug, Default)]
pub struct Counts(HashMap<u32, Vec<u32>>);

impl Counts {
    /// 항목 하나를 세고 그 번호를 준다. `start`는 항목이 정한 번호, `first`는 그 깊이의 첫 번호다.
    pub fn item(&mut self, list: u32, depth: u8, start: Option<u32>, first: u32) -> u32 {
        let c = self.0.entry(list).or_default();
        let d = usize::from(depth);
        c.truncate(d + 1);
        // 바깥 깊이를 건너뛴 항목의 바깥은 아직 세지 않았다(0).
        let was = c.get(d).copied().filter(|n| *n > 0);
        c.resize(d + 1, 0);
        c[d] = start.unwrap_or_else(|| was.map_or(first, |n| n.saturating_add(1)));
        c[d]
    }

    /// 목록을 처음부터 센다.
    pub fn reset(&mut self, list: u32) {
        self.0.remove(&list);
    }
}

/// rhwp가 번호 정의마다 이어 세는 셈을 흉내 낸 것.
#[derive(Default)]
struct Theirs {
    id: Option<u16>,
    now: [u32; NUMBERING_LEVELS],
    kept: HashMap<u16, [u32; NUMBERING_LEVELS]>,
}

impl Theirs {
    /// 다음 번호를 주고 `want`로 맞춘다.
    fn next(&mut self, id: u16, level: u8, want: u32) -> u32 {
        let level = usize::from(level).min(NUMBERING_LEVELS - 1);
        if self.id != Some(id) {
            if let Some(old) = self.id.replace(id) {
                self.kept.insert(old, self.now);
            }
            let mut fresh = [0; NUMBERING_LEVELS];
            fresh[..level].copy_from_slice(&self.now[..level]);
            self.now = self.kept.get(&id).copied().unwrap_or(fresh);
        }
        let got = self.now[level] + 1;
        self.now[level] = want;
        self.now[level + 1..].fill(0);
        got
    }
}

/// 문단 모양이 목록 항목의 것이면 그 종류.
pub(super) fn tagged(ps: &ParaShape) -> Option<ParaKind> {
    let ordered = match ps.head_type {
        HeadType::Bullet => false,
        HeadType::Number => true,
        _ => {
            let depth = ps.para_level.checked_sub(TAG + 10).filter(|d| usize::from(*d) < NUMBERING_LEVELS)?;
            return Some(ParaKind::Follow { depth });
        }
    };
    (ps.margin_left.rem_euclid(100) == MARGIN_TAG).then_some(ParaKind::Item { depth: ps.para_level, ordered })
}

/// 항목의 왼쪽 여백에 꼬리표를 단다.
pub(super) fn tag_margin(v: i32) -> i32 {
    v.div_euclid(100) * 100 + MARGIN_TAG
}

/// 본문 모양 `body`에 새 목록의 머리를 단 것.
fn headed(core: &DocumentCore, body: &ParaShape, ordered: bool) -> Option<ParaShape> {
    let (base, _) = build::ids_of(core, ParaKind::Item { depth: 0, ordered })?;
    let base = core.document().doc_info.para_shapes.get(usize::from(base))?;
    let margin_left = tag_margin(body.margin_left + body.indent.min(0) + FRESH_HEAD);
    Some(ParaShape { raw_data: None, margin_left, indent: 0, head_type: base.head_type, numbering_id: base.numbering_id, para_level: 0, attr1: body.attr1 & !HEAD_BITS | base.attr1 & HEAD_BITS, ..body.clone() })
}

/// 문단 모양 `id`(본문)에 새 목록의 머리를 단 모양의 번호. 없으면 만든다.
pub(super) fn head_of(core: &mut DocumentCore, id: u16, ordered: bool) -> Option<u16> {
    let new = headed(core, core.document().doc_info.para_shapes.get(usize::from(id))?, ordered)?;
    let shapes = &mut core.document_mut().doc_info.para_shapes;
    let at = shapes.iter().position(|s| *s == new).unwrap_or_else(|| {
        shapes.push(new);
        shapes.len() - 1
    });
    u16::try_from(at).ok()
}

/// `head_of`가 만든 모양이면 그 본문 모양의 번호.
fn body_of(core: &DocumentCore, id: u16) -> Option<u16> {
    let shapes = &core.document().doc_info.para_shapes;
    let ps = shapes.get(usize::from(id))?;
    let Some(ParaKind::Item { depth: 0, ordered }) = tagged(ps) else { return None };
    let at = shapes.iter().position(|b| looks::tagged(b) == Some(ParaKind::Body) && headed(core, b, ordered).as_ref() == Some(ps))?;
    u16::try_from(at).ok()
}

impl DocEngine {
    /// 본문 문단 `para`가 받은 문서의 목록에 들었으면 그 자리.
    pub(crate) fn list_at(&self, para: u32) -> Option<ListSpot> {
        let p = self.core.document().sections.first()?.paragraphs.get(para as usize)?;
        self.list_of(p.para_shape_id).map(|l| l.0)
    }

    /// 문단 모양의 목록 자리와 그 깊이의 첫 번호.
    fn list_of(&self, id: u16) -> Option<(ListSpot, u32)> {
        if !self.looked() {
            return None;
        }
        if let Some(l) = self.seeds.lists.get(&id) {
            return Some(*l);
        }
        match tagged(self.core.document().doc_info.para_shapes.get(usize::from(id))?)? {
            ParaKind::Item { depth, ordered } => Some((ListSpot { list: FRESH, depth, ordered, follow: false }, 1)),
            _ => None,
        }
    }

    /// 받은 문서에 목록이 있는가.
    pub(super) fn has_lists(&self) -> bool {
        !self.seeds.lists.is_empty()
    }

    /// 새 목록으로 만든 문단의 본문이었을 때 모양. 그 밖은 그대로다.
    pub(crate) fn plain_shape(&self, id: u16) -> u16 {
        if !self.looked() || self.seeds.lists.contains_key(&id) {
            return id;
        }
        body_of(&self.core, id).unwrap_or(id)
    }

    /// 받은 문서의 목록 번호를 다시 매긴다. 배치가 끝나기 전에 부른다.
    pub(super) fn renumber_lists(&mut self) {
        let Some(sec) = self.core.document().sections.first() else { return };
        let shapes = &self.core.document().doc_info.para_shapes;
        let (mut ours, mut theirs) = (Counts::default(), Theirs::default());
        let mut fresh = None;
        let mut changes = Vec::new();
        for (i, p) in sec.paragraphs.iter().enumerate() {
            let at = self.list_of(p.para_shape_id);
            // 새 목록은 이어진 것끼리 하나다.
            let kind = at.filter(|(s, _)| s.list == FRESH).map(|(s, _)| s.ordered);
            if fresh != kind {
                ours.reset(FRESH);
            }
            fresh = kind;
            let mut want = None;
            if let Some((s, first)) = at.filter(|(s, _)| !s.follow) {
                let start = match self.orig_para(0, i as u32) {
                    Ok(Some(block)) => self.seeds.starts.get(&block).copied(),
                    _ => None,
                };
                let n = ours.item(s.list, s.depth, start, first);
                if s.ordered {
                    let id = shapes.get(usize::from(p.para_shape_id)).map_or(0, |s| s.numbering_id);
                    want = (theirs.next(id, s.depth, n) != n).then_some(NumberingRestart::NewStart(n));
                }
            }
            if p.numbering_restart != want {
                changes.push((i, want));
            }
        }
        if changes.is_empty() {
            return;
        }
        self.journal.watch.lose();
        let paras = &mut self.core.document_mut().sections[0].paragraphs;
        for (i, want) in changes {
            paras[i].numbering_restart = want;
        }
        if let Err(e) = self.core.refresh_section_native(0) {
            eprintln!("빛글: 목록 번호 다시 매기기 실패: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 깊은 항목은 바깥 항목이 바뀌면 처음부터 세고, 항목이 정한 번호에서 이어 센다.
    #[test]
    fn counting_follows_depth_and_starts() {
        let mut c = Counts::default();
        let got: Vec<u32> = [(0, None), (1, None), (1, None), (0, None), (1, None), (0, Some(7)), (0, None), (2, None), (1, None)].map(|(d, s)| c.item(3, d, s, 1)).to_vec();
        assert_eq!(got, [1, 1, 2, 2, 1, 7, 8, 1, 1]);
        assert_eq!((c.item(4, 0, None, 5), c.item(3, 0, None, 1)), (5, 9));
        c.reset(3);
        assert_eq!(c.item(3, 0, None, 1), 1);
    }
}
