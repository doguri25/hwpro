//! 단 메모의 글을 고치고(`EditCmd::SetMemo`) 메모를 지운다(`EditCmd::DropMemo`). 걸린 글과 줄은 그대로다.
//!
//! - 메모는 걸린 글이 시작하는 자리(`at`)와 메모 번호로 가리킨다. 같은 글에 댓글이 겹쳐 달린 문서가 있어 자리만으로는 하나를 고르지 못한다.
//! - 글은 필드의 문단들을 새로 지어 바꾼다. rhwp의 `set_memo_text`는 걸린 문단의 줄을 다시 접어 고치지 않은 줄까지 바꾸므로 쓰지 않는다.
//!   쓴 사람과 단 때는 그대로 둔다.
//! - 지우기는 표지 둘을 뺀다(`lift::memo`). rhwp의 `remove_memo`도 줄을 다시 접는다.
//! - 하지 못하는 메모는 까닭과 함께 목록이 먼저 말한다(`Memo.no_edit`·`no_drop`, [`DocEngine::memo_fixed`]).
//! - hwp는 메모의 글을 걸린 문단과 따로 적으므로, 어느 메모를 고쳤는지 편집 지도에 남긴다(`EditJournal::mark_memo`).

use std::collections::BTreeSet;

use rhwp::model::control::{Control, Field};
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::edit::{self, rhwp_err, Applied};
use super::journal::EditJournal;
use super::memo::is_memo;
use super::memo_make::{check_text, holds, host, trimmed, TEXT_MAX};
use super::note_make::host_mut;
use super::page_break::with_snapshot_of;
use super::zone_make::keeps_lines;
use super::{gap, lift, DocEngine, EngineError};
use crate::preserve::PreserveBase;
use crate::protocol::{EditCmd, MemoFixed, TextPos};

/// 메모를 고치거나 지우는 명령인가.
pub(super) fn is_change(cmd: &EditCmd) -> bool {
    matches!(cmd, EditCmd::SetMemo { .. } | EditCmd::DropMemo { .. })
}

/// 명령이 가리키는 메모(걸린 글의 시작, 번호). `is_change`인 명령에만 있다.
fn target(cmd: &EditCmd) -> Option<(&TextPos, u32)> {
    match cmd {
        EditCmd::SetMemo { at, number, .. } | EditCmd::DropMemo { at, number } => Some((at, *number)),
        _ => None,
    }
}

/// 메모 번호. 번호 칸이 비었으면 명령(`MEMO/모양/번호/…`)의 것이고, 그것도 없으면 0이다.
pub(super) fn number(f: &Field) -> u32 {
    let named = || f.command.strip_prefix("MEMO/").and_then(|c| c.split('/').nth(1)).and_then(|n| n.parse().ok()).unwrap_or(0);
    if f.memo_index != 0 { f.memo_index } else { named() }
}

fn memo_at(p: &Paragraph, c: usize) -> Option<&Field> {
    match p.controls.get(c) {
        Some(Control::Field(f)) if is_memo(f) => Some(f),
        _ => None,
    }
}

/// 문단 `p`에서 `offset`에 걸리기 시작하는 `number`번 메모의 컨트롤 순번. 여러 문단에 걸친 메모는 표지가 놓인 자리다.
fn find(p: &Paragraph, offset: u32, number_of: u32) -> Option<usize> {
    let spots = edit::positions_of(p);
    (0..p.controls.len()).find(|&c| {
        let from = p.field_ranges.iter().find(|r| r.control_idx == c).map_or(spots[c], |r| r.start_char_idx);
        memo_at(p, c).is_some_and(|f| number(f) == number_of) && from == offset as usize
    })
}

/// 글만 든 메모인가: 표나 그림, 필드가 없고 글자 모양과 문단 모양이 하나이며 목록이 보여 주는 만큼의 길이다. 아니면 고친 글에 남지 않는다.
fn plain(paras: &[Paragraph]) -> bool {
    let bare = |p: &Paragraph| p.controls.is_empty() && p.field_ranges.is_empty() && p.orphan_field_ends.is_empty() && !p.text.contains('\u{FFFC}');
    let mut shapes: Vec<(u16, u32)> = paras.iter().flat_map(|p| p.char_shapes.iter().map(|r| (p.para_shape_id, r.char_shape_id))).collect();
    shapes.dedup();
    let len: usize = paras.iter().map(|p| p.text.chars().count() + 1).sum();
    !paras.is_empty() && paras.iter().all(bare) && shapes.len() <= 1 && len <= TEXT_MAX + 1
}

/// 메모 글 `text`의 문단들. 문단 모양과 글자 모양은 고치기 전 첫 문단의 것이다.
fn paragraphs(text: &str, was: &[Paragraph]) -> Vec<Paragraph> {
    let model = was.first().cloned().unwrap_or_default();
    text.split('\n')
        .map(|line| {
            let mut p = Paragraph::new_empty_like(&model);
            if !line.is_empty() {
                p.insert_text_at(0, line);
            }
            p.has_para_text = !line.is_empty();
            p
        })
        .collect()
}

/// 문서를 보지 않는 검사.
pub(super) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    match cmd {
        EditCmd::SetMemo { text, .. } => check_text(text),
        _ => Ok(()),
    }
}

/// 가리킨 메모가 문서에 있는가.
pub(super) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    let (at, n) = target(cmd).ok_or_else(EngineError::bad_position)?;
    if !holds(core, at) {
        super::zone::zone_of(core, at)?;
        return Err(EngineError::zone_unsupported());
    }
    host(core, at).and_then(|p| find(p, at.offset, n)).map(drop).ok_or_else(EngineError::bad_position)
}

/// 명령을 실행한다. 다시 하기도 이것을 부른다. 실패하면 사본으로 되돌리고 그 오류로 답한다.
pub(super) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Applied, EngineError> {
    let (at, n) = target(cmd).ok_or_else(EngineError::bad_position)?;
    let s = at.section as usize;
    let ((), undo) = with_snapshot_of(core, journal, &[at.section], |core, journal| {
        edit::touch(core, journal, at.section)?;
        let p = host_mut(core, at)?;
        let c = find(p, at.offset, n).ok_or_else(EngineError::bad_position)?;
        match (cmd, &mut p.controls[c]) {
            (EditCmd::SetMemo { text, .. }, Control::Field(f)) => {
                f.memo_paragraphs = paragraphs(trimmed(text), &f.memo_paragraphs);
                journal.mark_memo(n);
            }
            _ => {
                lift::memo(p, c).ok_or_else(|| EngineError::edit_failed("메모 지우기: 표지의 자리를 모름"))?;
                // 컨트롤 순번이 밀리므로 그 문단이 품은 칸 목록 지도를 버린다(`memo_make::exec`와 같다).
                journal.forget_cell_lists(at.section, at.para);
            }
        }
        if let Some(section) = core.document_mut().sections.get_mut(s) {
            section.raw_stream = None;
        }
        core.refresh_section_native(s).map_err(rhwp_err("메모 바꾸기: 다시 맞추기"))
    })?;
    Ok(Applied { forward: cmd.clone(), undo, caret: at.clone() })
}

impl DocEngine {
    /// `at`에서 시작하는 필드 `f`의 메모를 고치거나(`drop`이 거짓) 지울 수 없는 까닭. 기준(`base`)이 아직 없으면 잠긴 문단인지는 모른다: 그때는
    /// 명령이 `PART_LOCKED`로 답한다. `shared`는 [`DocEngine::shared_numbers`]다.
    pub(super) fn memo_fixed(&self, base: Option<&PreserveBase>, at: &TextPos, f: &Field, drop: bool, shared: &BTreeSet<u32>) -> Option<MemoFixed> {
        if !holds(&self.core, at) {
            return Some(MemoFixed::Place);
        }
        let p = host(&self.core, at)?;
        let Some(range) = find(p, at.offset, number(f)).and_then(|c| p.field_ranges.iter().find(|r| r.control_idx == c)) else {
            return Some(MemoFixed::Place);
        };
        let open = base.is_none_or(|b| self.whole_open(b, at.section, at.para) && b.memos_open());
        if !self.editability().editable || !open || shared.contains(&number(f)) {
            return Some(MemoFixed::Locked);
        }
        if !drop {
            return (!plain(&f.memo_paragraphs)).then_some(MemoFixed::Rich);
        }
        let linked = self.core.document().memo_parents.iter().any(|(a, b)| *a == f.field_id || *b == f.field_id);
        if linked {
            return Some(MemoFixed::Reply);
        }
        gap::raw_of(p, range).is_none().then_some(MemoFixed::Locked)
    }

    /// 메모를 고치거나 지우기 앞에 본다. 답은 줄이 저장본에 남지 않는 문단이라 저장해 봐야 하는가다.
    pub(super) fn before_change(&self, base: &PreserveBase, cmd: &EditCmd) -> Result<bool, EngineError> {
        let bad = EngineError::bad_position;
        let (at, n) = target(cmd).ok_or_else(bad)?;
        let p = host(&self.core, at).ok_or_else(bad)?;
        let f = find(p, at.offset, n).and_then(|c| memo_at(p, c)).ok_or_else(bad)?;
        match self.memo_fixed(Some(base), at, f, matches!(cmd, EditCmd::DropMemo { .. }), &self.shared_numbers()) {
            None => Ok(!keeps_lines(p)),
            Some(MemoFixed::Place) => Err(EngineError::zone_unsupported()),
            Some(MemoFixed::Locked) => Err(self.memo_locked(at)),
            Some(MemoFixed::Rich | MemoFixed::Reply) => Err(EngineError::not_editable()),
        }
    }
}
