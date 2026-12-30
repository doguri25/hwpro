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
use rhwp::renderer::{format_number, NumberFormat};
use rhwp::DocumentCore;

use super::build::{self, ParaKind};
use super::looks::{self, TAG};
use super::DocEngine;

/// 앱에서 새로 만든 목록의 번호.
pub const FRESH: u32 = u32::MAX;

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
    /// 목록 스타일의 번호(`Looks::lists` 안의 자리). 이어 세는 목록이라도 스타일이 다를 수 있다. 새 목록이면 0이다.
    pub style: u16,
    /// 항목이 스스로 정한 번호. 그 항목에서 나뉜 문단은 이것을 잇지 않는다.
    pub start: Option<u32>,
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

/// 번호의 꼴 `format`(`^1.^2)`)에 깊이마다의 번호를 넣은 글. `digits`는 깊이마다의 숫자 모양 번호다.
pub fn label(format: &str, counts: &[u32], digits: impl Fn(usize) -> u8) -> String {
    let mut parts = format.split('^');
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        // 숫자의 자리는 한 글자다.
        let mut rest = part.chars();
        let depth = rest.next().map_or(0, |c| (c as usize).wrapping_sub('1' as usize));
        let n = counts.get(depth).copied().unwrap_or(0);
        out.push_str(&format_number(n as u16, NumberFormat::from_hwp_format(digits(depth))));
        out.push_str(rest.as_str());
    }
    out
}

/// 목록마다의 셈.
#[derive(Debug, Default)]
pub struct Counts(HashMap<u32, Count>);

#[derive(Debug, Default)]
struct Count {
    /// 깊이마다의 지금 번호.
    now: Vec<u32>,
    /// 깊이마다, 센 항목이 나오기 전의 이어지는 문단 수.
    idle: Vec<u32>,
}

impl Counts {
    /// 깊이 `depth`부터 새로 센다.
    pub fn cut(&mut self, list: u32, depth: u8) {
        let c = self.0.entry(list).or_default();
        c.now.truncate(depth.into());
        c.idle.truncate(depth.into());
    }

    /// 이어지는 문단 하나. 번호를 받지 않지만 뒤의 셈을 바꾼다(`item`).
    pub fn follow(&mut self, list: u32, depth: u8) {
        let c = self.0.entry(list).or_default();
        c.idle.resize(usize::from(depth) + 1, 0);
        if let Some(n) = c.idle.last_mut().filter(|_| c.now.len() <= depth.into()) {
            *n += 1;
        }
    }

    /// 항목 하나를 세고 그 번호를 준다. `start`는 항목이 정한 번호, `first`는 그 깊이의 첫 번호다. 바깥 깊이를 건너뛴 항목은 보이지
    /// 않는 바깥 항목을 하나 세고 든 것이고, 그 번호는 `outer`가 정한다. 다만 그 깊이에 이어지는 문단이 둘 넘게 있었으면 세지 않는다: 안쪽을 품어
    /// 항목으로 치는 것은 맨 앞의 문단뿐이다(LibreOffice가 그렇게 센다).
    pub fn item(&mut self, list: u32, depth: u8, start: Option<u32>, first: u32, outer: impl Fn(usize) -> u32) -> u32 {
        let Count { now: c, idle } = self.0.entry(list).or_default();
        let d = usize::from(depth);
        c.truncate(d + 1);
        let was = c.get(d).copied();
        (c.len()..d).for_each(|k| c.push(outer(k).saturating_sub(u32::from(idle.get(k).is_some_and(|n| *n > 1)))));
        idle.truncate(d);
        let n = start.unwrap_or_else(|| was.map_or(first, |n| n.saturating_add(1)));
        c.truncate(d);
        c.push(n);
        n
    }

    /// 목록을 처음부터 센다.
    pub fn reset(&mut self, list: u32) {
        self.0.remove(&list);
    }
}

/// rhwp가 번호 정의마다 이어 세는 셈을 흉내 낸 것.
#[derive(Default)]
pub(super) struct Theirs {
    id: Option<u16>,
    now: [u32; NUMBERING_LEVELS],
    kept: HashMap<u16, [u32; NUMBERING_LEVELS]>,
}

impl Theirs {
    /// 정의 `id`의 다음 항목이 수준 `level`이면 수준마다의 셈. 세지는 않는다.
    pub(super) fn peek(&self, id: u16, level: usize) -> [u32; NUMBERING_LEVELS] {
        let mut now = if self.id == Some(id) { self.now } else { self.kept.get(&id).copied().unwrap_or_else(|| self.outer(level)) };
        now[level] += 1;
        now[level + 1..].fill(0);
        now
    }

    /// 처음 나오는 정의가 물려받는 바깥 수준의 셈.
    pub(super) fn outer(&self, level: usize) -> [u32; NUMBERING_LEVELS] {
        let mut now = self.now;
        now[level..].fill(0);
        now
    }

    /// 정의 `id`의 항목을 세어 `now`가 되었다.
    pub(super) fn count(&mut self, id: u16, now: [u32; NUMBERING_LEVELS]) {
        if let Some(old) = self.id.replace(id).filter(|old| *old != id) {
            self.kept.insert(old, self.now);
        }
        self.now = now;
    }

    /// 다음 번호를 주고 `want`로 맞춘다.
    fn next(&mut self, id: u16, level: u8, want: u32) -> u32 {
        let level = usize::from(level).min(NUMBERING_LEVELS - 1);
        let mut now = self.peek(id, level);
        let got = std::mem::replace(&mut now[level], want);
        self.count(id, now);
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

/// 본문 모양 `body`에 새 목록의 머리를 단 것. 기호의 자리는 저장본과 같이 본문의 여백과 첫 줄 들여쓰기에 더한다(`odt/ink.rs`의 `list`).
fn headed(core: &DocumentCore, body: &ParaShape, ordered: bool) -> Option<ParaShape> {
    let (base, _) = build::ids_of(core, ParaKind::Item { depth: 0, ordered })?;
    let base = core.document().doc_info.para_shapes.get(usize::from(base))?;
    let margin_left = tag_margin((body.margin_left + body.indent + FRESH_HEAD).max(0));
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
        let s = self.list_of(p.para_shape_id)?;
        // 다른 자리로 옮긴 문단은 새 문단으로 적으므로 제 번호를 잃는다.
        let own = || self.seeds.starts.get(&self.orig_para(0, para).ok()??).filter(|(was, _)| *was == s).map(|(_, n)| *n);
        Some(ListSpot { start: if self.seeds.starts.is_empty() { None } else { own() }, ..s })
    }

    /// 문단 모양의 목록 자리. 항목이 정한 번호는 모른다.
    fn list_of(&self, id: u16) -> Option<ListSpot> {
        if !self.looked() {
            return None;
        }
        if let Some(l) = self.seeds.lists.get(&id) {
            return Some(*l);
        }
        match tagged(self.core.document().doc_info.para_shapes.get(usize::from(id))?)? {
            ParaKind::Item { depth, ordered } => Some(ListSpot { list: FRESH, depth, ordered, follow: false, style: 0, start: None }),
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
            let at = self.list_at(i as u32);
            // 새 목록은 이어진 것끼리 하나다.
            let kind = at.filter(|s| s.list == FRESH).map(|s| s.ordered);
            if fresh != kind {
                ours.reset(FRESH);
            }
            fresh = kind;
            let mut want = None;
            if let Some(s) = at.filter(|s| s.follow) {
                ours.follow(s.list, s.depth);
            }
            if let Some(s) = at.filter(|s| !s.follow) {
                let firsts = self.seeds.firsts.get(usize::from(s.style)).filter(|_| s.list != FRESH);
                let first = |d: usize| firsts.and_then(|f| f.get(d)).copied().unwrap_or(1);
                let n = ours.item(s.list, s.depth, s.start, first(s.depth.into()), first);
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
        let got: Vec<u32> = [(0, None), (1, None), (1, None), (0, None), (1, None), (0, Some(7)), (0, None), (2, None), (1, None)].map(|(d, s)| c.item(3, d, s, 1, |_| 1)).to_vec();
        // 바깥을 건너뛴 항목 뒤의 바깥 항목은 둘째다.
        assert_eq!(got, [1, 1, 2, 2, 1, 7, 8, 1, 2]);
        assert_eq!((c.item(4, 1, None, 7, |_| 5), c.item(4, 0, None, 1, |_| 1), c.item(3, 0, None, 1, |_| 1)), (7, 6, 9));
        c.reset(3);
        assert_eq!(c.item(3, 0, None, 1, |_| 1), 1);
        // 이어지는 문단 하나 아래의 안쪽 항목은 바깥을 하나 센 것이고, 둘 아래면 아니다.
        for (idle, want) in [(1, 2), (2, 1), (3, 1)] {
            c.reset(3);
            (0..idle).for_each(|_| c.follow(3, 0));
            assert_eq!((c.item(3, 1, None, 1, |_| 1), c.item(3, 0, None, 1, |_| 1)), (1, want), "{idle}");
        }
        // 이미 센 깊이의 것은 세지 않는다.
        (0..2).for_each(|_| c.follow(3, 0));
        assert_eq!((c.item(3, 1, None, 1, |_| 1), c.item(3, 0, None, 1, |_| 1)), (1, 2));
    }
}
