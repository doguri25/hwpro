//! 칸의 글을 고쳤다 되돌릴 때, rhwp가 다시 잰 줄과 "다시 쟀다"는 표시를 고치기 전 것으로 돌리는 일.
//!
//! rhwp는 칸의 글을 고칠 때마다 그 문단의 줄을 다시 재고, 다시 쟀다는 표시를 두 군데에 남긴다: 문단이 드는 잰 값(`layout_space_metrics`)과,
//! 최상위 표를 상자의 주소로 적어 두는 목록(`text_reflowed_tables`). 하나라도 있으면 저장할 때 그 표의 높이를 받은 값이 아니라 새로 잰 값으로
//! 적는다(rhwp `grown_table_heights`). 글을 지워 되돌려도 줄과 표시는 남아서, 되돌린 문서의 저장본이 받은 파일과 달라진다. 그래서 고치기 전에
//! 칸의 줄 배치를 적어 두었다가 되돌린 뒤 그대로 놓고, 고친 칸이 더 없는 표는 목록에서도 뺀다.

use std::collections::HashMap;
use std::ops::Range;

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::cell::cell_paragraphs;
use super::edit::{positions, rhwp_err};
use super::error::EngineError;
use super::format::{is_look, Frame};
use super::journal::JournalSnapshot;
use super::zone_edit::walk_mut;
use crate::protocol::{EditCmd, TextPos};

/// 고칠 문단의 앞뒤로 줄 배치를 모두 적어 두는 문단 수(합치기는 앞 문단까지 고친다). 그 밖의 문단은 줄이 밀리기만 하므로 세로 자리만 적는다.
const AROUND: usize = 1;

/// 칸 하나(또는 그 칸을 품은 바깥 칸)의, 고치기 전의 줄 배치.
#[derive(Debug, Clone, PartialEq)]
struct Lines {
    /// 적어 둔 첫 문단.
    first: TextPos,
    /// 칸의 문단 수. 되돌린 뒤에 다르면 되돌리지 못한 것이라 아무것도 놓지 않는다.
    count: usize,
    /// 문단마다 (글자 수, 줄 배치).
    frames: Vec<(usize, Frame)>,
    /// 나머지 문단들의 줄마다의 세로 자리.
    tops: Vec<i32>,
}

/// 요청 하나가 글을 고칠 칸들의, 고치기 전의 줄 배치.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct CellFrames {
    /// 바깥 칸이 앞이다.
    lists: Vec<Lines>,
    /// 그 칸들이 든 최상위 문단(구역, 문단) 가운데 앞서 칸을 손댔다고 적힌 것이 없는 것.
    clean: Vec<(u32, u32)>,
}

/// 칸을 가리키는 열쇠: 마지막 문단 번호와 글 자리를 뺀 위치.
fn cell_of(at: &TextPos) -> TextPos {
    let mut at = TextPos { offset: 0, ..at.clone() };
    if let Some(last) = at.cell.last_mut() {
        last.para = 0;
    }
    at
}

fn chars(p: &Paragraph) -> usize {
    p.text.chars().count()
}

/// 줄마다의 세로 자리.
fn tops(p: &mut Paragraph) -> impl Iterator<Item = &mut i32> {
    p.line_segs.iter_mut().map(|l| &mut l.vertical_pos).chain(p.source_line_seg_vertical_pos.iter_mut().flatten())
}

impl Lines {
    fn of(core: &DocumentCore, at: &TextPos, paras: Range<usize>) -> Option<Lines> {
        let list = cell_paragraphs(core, at).ok()?;
        let from = paras.start.saturating_sub(AROUND).min(list.len());
        let to = paras.end.saturating_add(AROUND).min(list.len());
        let mut first = TextPos { offset: 0, ..at.clone() };
        first.cell.last_mut()?.para = from as u32;
        let rest = list[..from].iter().chain(&list[to..]);
        let tops = rest.flat_map(|p| p.line_segs.iter().map(|l| l.vertical_pos).chain(p.source_line_seg_vertical_pos.iter().flatten().copied())).collect();
        Some(Lines { first, count: list.len(), frames: list[from..to].iter().map(|p| (chars(p), Frame::of(p))).collect(), tops })
    }

    /// 놓은 것이 있으면 참.
    fn put(&self, core: &mut DocumentCore) -> bool {
        let sec = core.document_mut().sections.get_mut(self.first.section as usize);
        let Some((list, from)) = sec.and_then(|s| walk_mut(&mut s.paragraphs, self.first.para, &self.first.cell)) else { return false };
        let (from, to) = (from as usize, from as usize + self.frames.len());
        if list.len() != self.count || to > list.len() {
            return false;
        }
        let (head, tail) = list.split_at_mut(to);
        let (head, live) = head.split_at_mut(from);
        if live.iter().zip(&self.frames).any(|(p, (n, _))| chars(p) != *n) {
            return false;
        }
        let mut changed = false;
        for (p, (_, f)) in live.iter_mut().zip(&self.frames).filter(|(p, (_, f))| !f.same(p)) {
            f.put(p);
            changed = true;
        }
        let mut rest: Vec<&mut i32> = head.iter_mut().chain(tail).flat_map(tops).collect();
        if rest.len() == self.tops.len() {
            for (y, was) in rest.iter_mut().zip(&self.tops).filter(|(y, was)| **y != *was) {
                **y = *was;
                changed = true;
            }
        }
        changed
    }
}

impl CellFrames {
    /// `cmds`가 글을 고칠 칸들. 모양이나 표의 짜임을 고치는 명령은 되돌릴 때 스스로 처음 것을 통째로 되살린다.
    pub(crate) fn of<'a>(core: &DocumentCore, map: &JournalSnapshot, cmds: impl IntoIterator<Item = &'a EditCmd>) -> CellFrames {
        let mut spans: Vec<(TextPos, Range<usize>)> = Vec::new();
        let mut known: HashMap<TextPos, usize> = HashMap::new();
        for at in cmds.into_iter().filter(|c| !is_look(c)).flat_map(positions) {
            for depth in 1..=at.cell.len() {
                let at = TextPos { cell: at.cell[..depth].to_vec(), ..at.clone() };
                let k = at.cell[depth - 1].para as usize;
                let i = *known.entry(cell_of(&at)).or_insert_with(|| {
                    spans.push((at, k..k + 1));
                    spans.len() - 1
                });
                let span = &mut spans[i].1;
                *span = span.start.min(k)..span.end.max(k + 1);
            }
        }
        let lists: Vec<Lines> = spans.into_iter().filter_map(|(at, span)| Lines::of(core, &at, span)).collect();
        let mut clean: Vec<(u32, u32)> = lists.iter().map(|l| (l.first.section, l.first.para)).collect();
        clean.sort_unstable();
        clean.dedup();
        // 앞의 본문을 지우면 rhwp가 바로 뒤의, 쪽을 넘는 표도 목록에 올린다. 그때 빼면 지운 뒤의 모습과 달라진다.
        clean.retain(|(s, p)| map.cells_unmapped(*s, *p) && !map.lost_before(*s, *p));
        CellFrames { lists, clean }
    }

    /// `at`이 든 칸 문단의 줄 배치를 적어 두었는가.
    pub(crate) fn holds(&self, at: &TextPos) -> bool {
        let para = |p: &TextPos| p.cell.last().map_or(0, |s| s.para as usize);
        self.lists.iter().any(|l| cell_of(&l.first) == cell_of(at) && (para(&l.first)..para(&l.first) + l.frames.len()).contains(&para(at)))
    }

    /// 글을 되돌린 뒤, 배치 안에서 부른다.
    pub(crate) fn put(&self, core: &mut DocumentCore) -> Result<(), EngineError> {
        let mut changed: Vec<u32> = Vec::new();
        for l in &self.lists {
            if l.put(core) {
                changed.push(l.first.section);
            }
        }
        for paras in self.clean.chunk_by(|a, b| a.0 == b.0) {
            if forget(core, paras)? {
                changed.push(paras[0].0);
            }
        }
        changed.sort_unstable();
        changed.dedup();
        changed.into_iter().try_for_each(|s| core.refresh_section_native(s as usize).map_err(rhwp_err("되돌리기: 칸의 줄 맞추기")))
    }
}

/// 다시 잰 문단이 남아 있는가(안쪽 표까지).
fn remade(paras: &[Paragraph]) -> bool {
    let inside = |c: &Control| matches!(c, Control::Table(t) if t.cells.iter().any(|c| remade(&c.paragraphs)));
    paras.iter().any(|p| !p.layout_space_metrics.is_empty() || p.controls.iter().any(inside))
}

/// `hosts`(한 구역의 최상위 문단들)의 표들을, 고친 칸이 더 없으면 rhwp의 다시 잰 표 목록에서 뺀다. 공개된 길은 표가 든 문단을 지울 때뿐이고 목록은 상자의 주소로
/// 찾으므로, 표의 속을 새 상자로 옮긴 뒤 옛 상자만 든 문단을 끼웠다 지운다. 그동안 줄을 다시 재므로 문서의 문단들은 빼 둔다. rhwp가 구역이
/// 처음과 같음을 스스로 알아보았으면(`raw_stream`) 표시도 이미 지웠다. 뺀 것이 있으면 참이고, 그러면 구역을 다시 맞춰야 한다.
fn forget(core: &mut DocumentCore, hosts: &[(u32, u32)]) -> Result<bool, EngineError> {
    let Some(s) = hosts.first().map(|h| h.0 as usize) else { return Ok(false) };
    let sec = core.document_mut().sections.get_mut(s).ok_or_else(EngineError::bad_position)?;
    if sec.raw_stream.is_some() {
        return Ok(false);
    }
    let mut old: Vec<Control> = Vec::new();
    for (_, p) in hosts {
        for c in &mut sec.paragraphs.get_mut(*p as usize).ok_or_else(EngineError::bad_position)?.controls {
            let Control::Table(t) = c else { continue };
            if !t.cells.iter().any(|c| remade(&c.paragraphs)) {
                let fresh = Box::new(std::mem::take(t.as_mut()));
                old.push(Control::Table(std::mem::replace(t, fresh)));
            }
        }
    }
    if old.is_empty() {
        return Ok(false);
    }
    let at = sec.paragraphs.len();
    let stand = (0..at).map(|_| Paragraph::new_empty()).collect();
    let real = std::mem::replace(&mut sec.paragraphs, stand);
    let done = core.insert_paragraph_native(s, at).and_then(|_| {
        core.document_mut().sections[s].paragraphs[at].controls = old;
        core.delete_paragraph_native(s, at)
    });
    core.document_mut().sections[s].paragraphs = real;
    done.map(|_| true).map_err(rhwp_err("다시 잰 표에서 빼기"))
}
