//! 본문 편집 명령: 위치 검사, 실행, 역연산 잡기·실행(계획서 "편집 모형").
//!
//! - 위치 검사는 두 단계다. `precheck`는 문서를 보지 않는 검사(줄바꿈 글, 합치기 offset, 범위 순서,
//!   컨테이너 섞임), `validate`는 지금 문서에 맞는지까지 본다. 한 요청의 뒤 명령은 앞 명령 결과 위에서
//!   해석되므로 `DocEngine::apply`가 명령마다 실행 직전에 `validate`를 부른다.
//! - 명령의 모든 위치가 칸 안이면 `cell.rs`로 넘긴다(본문·칸이 섞이면 `BAD_POSITION`).
//! - rhwp 결과 JSON은 읽지 않는다(성공·실패만). 결과 커서는 "편집 모형" 규칙으로 계산한다.
//! - 편집 지도는 rhwp를 부르기 직전에 `touch`(처음이면 항등 지도)하고, 성공한 뒤에 갱신한다.

use rhwp::model::paragraph::ParaMeta;
use rhwp::{DocumentCore, HwpError};

use super::caret::{cmp_pos, same_container};
use super::cell;
use super::error::EngineError;
use super::journal::EditJournal;
use crate::protocol::{EditCmd, TextPos};

/// 역연산 하나. 실행은 `exec_undo`(본문)·`cell::exec_undo`(칸).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Undo {
    /// 넣은 글 지우기(`from == to`면 할 일 없음).
    Delete { from: TextPos, to: TextPos },
    /// 지운 글 되살리기(지울 범위 문단에 컨트롤이 없을 때). `at`에서부터 조각을 차례로 넣는다.
    Reinsert { at: TextPos, pieces: Vec<Piece> },
    /// 나눈 문단 다시 합치기. `at`은 나뉜 뒤 문단의 처음.
    Join { at: TextPos },
    /// 합친 문단 다시 나누기. `at`은 합친 자리, `meta`는 사라졌던 뒤 문단의 메타.
    Split { at: TextPos, meta: ParaMeta },
    /// rhwp 문단 조각(`capture_delete_range_native`)으로 되살리기. 복원은 전체 재조판이라 비싸다.
    Fragment { section: u32, frag: u32 },
}

/// 지운 문단 하나 몫의 글. `runs`는 `get_char_shape_runs_*` JSON 그대로(offset은 원래 문단 기준이며,
/// 되살릴 때 넣는 자리와 같다). `next_meta`가 있으면 이 조각 뒤에서 문단을 나누고 새 문단에 메타를 입힌다.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Piece {
    pub text: String,
    pub runs: String,
    pub next_meta: Option<ParaMeta>,
}

/// 실행한 명령 하나. `forward`는 정규화한 명령(경계 지우기 → 합치기), `caret`은 결과 커서.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Applied {
    pub forward: EditCmd,
    pub undo: Undo,
    pub caret: TextPos,
}

fn rhwp_err(what: &'static str) -> impl Fn(HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("{what}: {e}"))
}

/// 명령에 든 위치들.
pub(crate) fn positions(cmd: &EditCmd) -> Vec<&TextPos> {
    match cmd {
        EditCmd::InsertText { at, .. }
        | EditCmd::SplitParagraph { at }
        | EditCmd::JoinWithPrevious { at } => vec![at],
        EditCmd::DeleteRange { from, to } => vec![from, to],
    }
}

/// 명령이 시작하는 위치(되돌린 뒤 커서·묶기 비교에 쓴다).
pub(crate) fn start_pos(cmd: &EditCmd) -> &TextPos {
    match cmd {
        EditCmd::InsertText { at, .. }
        | EditCmd::SplitParagraph { at }
        | EditCmd::JoinWithPrevious { at } => at,
        EditCmd::DeleteRange { from, .. } => from,
    }
}

/// 칸 안 명령인가. 본문·칸이 섞였으면 `BAD_POSITION`.
pub(crate) fn is_cell_cmd(cmd: &EditCmd) -> Result<bool, EngineError> {
    let ps = positions(cmd);
    let in_cell = !ps[0].cell.is_empty();
    if ps.iter().any(|p| p.cell.is_empty() == in_cell) {
        return Err(EngineError::bad_position());
    }
    Ok(in_cell)
}

/// 아무것도 바꾸지 않는 명령인가(빈 글 넣기, 빈 범위 지우기, 컨테이너 첫 문단에서 합치기).
pub(crate) fn is_noop(cmd: &EditCmd) -> bool {
    match cmd {
        EditCmd::InsertText { text, .. } => text.is_empty(),
        EditCmd::DeleteRange { from, to } => from == to,
        EditCmd::SplitParagraph { .. } => false,
        EditCmd::JoinWithPrevious { at } => at.cell.last().map_or(at.para, |s| s.para) == 0,
    }
}

/// 문서를 보지 않는 검사. 틀리면 `BAD_POSITION`.
pub(crate) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    is_cell_cmd(cmd)?;
    match cmd {
        EditCmd::InsertText { text, .. } => {
            // 줄바꿈은 나누기 명령으로 온다. 탭 말고 다른 제어 글자도 받지 않는다.
            if text.chars().any(|c| c.is_control() && c != '\t') {
                return Err(EngineError::bad_position());
            }
        }
        EditCmd::DeleteRange { from, to } => {
            if !same_container(from, to) || cmp_pos(from, to).is_gt() {
                return Err(EngineError::bad_position());
            }
        }
        EditCmd::SplitParagraph { .. } => {}
        EditCmd::JoinWithPrevious { at } => {
            if at.offset != 0 {
                return Err(EngineError::bad_position());
            }
        }
    }
    Ok(())
}

/// 지금 문서에 맞는지까지 본다. 틀리면 `BAD_POSITION`.
pub(crate) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    precheck(cmd)?;
    if is_cell_cmd(cmd)? {
        return cell::validate(core, cmd);
    }
    for p in positions(cmd) {
        let (_, len) = container_len(core, p)?;
        if p.offset > len {
            return Err(EngineError::bad_position());
        }
    }
    Ok(())
}

/// `pos`의 컨테이너 문단 수와 그 문단 길이. 없는 구역·문단이면 `BAD_POSITION`.
pub(crate) fn container_len(core: &DocumentCore, pos: &TextPos) -> Result<(u32, u32), EngineError> {
    if !pos.cell.is_empty() {
        return Ok((cell::para_count(core, pos)?, cell::para_len(core, pos)?));
    }
    let count = core
        .get_paragraph_count_native(pos.section as usize)
        .map_err(|_| EngineError::bad_position())?;
    if pos.para as usize >= count {
        return Err(EngineError::bad_position());
    }
    let len = core
        .get_paragraph_length_native(pos.section as usize, pos.para as usize)
        .map_err(|_| EngineError::bad_position())?;
    Ok((count as u32, len as u32))
}

fn body_para_len(core: &DocumentCore, section: u32, para: u32) -> Result<u32, EngineError> {
    core.get_paragraph_length_native(section as usize, para as usize)
        .map(|n| n as u32)
        .map_err(rhwp_err("문단 길이"))
}

fn touch(core: &DocumentCore, journal: &mut EditJournal, section: u32) -> Result<(), EngineError> {
    let count = core.get_paragraph_count_native(section as usize).map_err(rhwp_err("문단 수"))?;
    journal.touch(section, count as u32);
    Ok(())
}

fn at(pos: &TextPos, para: u32, offset: u32) -> TextPos {
    TextPos { section: pos.section, para, offset, cell: pos.cell.clone() }
}

fn noop(cmd: &EditCmd) -> Applied {
    let p = start_pos(cmd).clone();
    Applied { forward: cmd.clone(), undo: Undo::Delete { from: p.clone(), to: p.clone() }, caret: p }
}

/// 명령 하나를 실행한다. `validate`를 통과한 명령만 온다.
pub(crate) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<Applied, EngineError> {
    if is_cell_cmd(cmd)? {
        return cell::exec(core, journal, cmd);
    }
    if is_noop(cmd) {
        return Ok(noop(cmd));
    }
    let s = |p: &TextPos| p.section as usize;
    match cmd {
        EditCmd::InsertText { at: p, text } => {
            let caret = at(p, p.para, p.offset + text.chars().count() as u32);
            touch(core, journal, p.section)?;
            core.insert_text_native(s(p), p.para as usize, p.offset as usize, text)
                .map_err(rhwp_err("넣기"))?;
            Ok(Applied {
                forward: cmd.clone(),
                undo: Undo::Delete { from: p.clone(), to: caret.clone() },
                caret,
            })
        }
        EditCmd::DeleteRange { from, to } => {
            let from_len = body_para_len(core, from.section, from.para)?;
            if to.para == from.para + 1 && to.offset == 0 && from.offset == from_len {
                // 문단 경계만 지우면 합치기로 바꿔 실행한다(되돌리기가 정확해지도록).
                return exec(core, journal, &EditCmd::JoinWithPrevious { at: to.clone() });
            }
            let undo = capture_delete(core, from, to)?;
            touch(core, journal, from.section)?;
            let deleted = core.delete_range_native(
                s(from),
                from.para as usize,
                from.offset as usize,
                to.para as usize,
                to.offset as usize,
                None,
            );
            if let Err(e) = deleted {
                if let Undo::Fragment { frag, .. } = undo {
                    core.discard_delete_fragment_native(frag);
                }
                return Err(rhwp_err("지우기")(e));
            }
            journal.remove(from.section, from.para, to.para);
            Ok(Applied { forward: cmd.clone(), undo, caret: from.clone() })
        }
        EditCmd::SplitParagraph { at: p } => {
            touch(core, journal, p.section)?;
            core.split_paragraph_native(s(p), p.para as usize, p.offset as usize, None)
                .map_err(rhwp_err("나누기"))?;
            journal.split(p.section, p.para);
            let next = at(p, p.para + 1, 0);
            Ok(Applied { forward: cmd.clone(), undo: Undo::Join { at: next.clone() }, caret: next })
        }
        EditCmd::JoinWithPrevious { at: p } => {
            let prev_len = body_para_len(core, p.section, p.para - 1)?;
            let meta = core.document().sections[s(p)].paragraphs[p.para as usize].capture_meta();
            touch(core, journal, p.section)?;
            core.merge_paragraph_native(s(p), p.para as usize).map_err(rhwp_err("합치기"))?;
            journal.join(p.section, p.para);
            let caret = at(p, p.para - 1, prev_len);
            Ok(Applied {
                forward: cmd.clone(),
                undo: Undo::Split { at: caret.clone(), meta },
                caret,
            })
        }
    }
}

/// 지우기 전에 역연산을 잡는다. 범위 문단에 컨트롤이 하나라도 있으면 문단 조각, 아니면 글·글자 모양 구간.
fn capture_delete(core: &mut DocumentCore, from: &TextPos, to: &TextPos) -> Result<Undo, EngineError> {
    let sec = from.section as usize;
    let paragraphs = &core.document().sections[sec].paragraphs;
    let has_controls =
        (from.para..=to.para).any(|p| !paragraphs[p as usize].controls.is_empty());
    if has_controls {
        let frag = core
            .capture_delete_range_native(sec, from.para as usize, to.para as usize)
            .map_err(rhwp_err("조각 잡기"))?;
        return Ok(Undo::Fragment { section: from.section, frag });
    }
    let mut pieces = Vec::with_capacity((to.para - from.para + 1) as usize);
    for p in from.para..=to.para {
        let len = body_para_len(core, from.section, p)?;
        let start = if p == from.para { from.offset } else { 0 };
        let end = if p == to.para { to.offset } else { len };
        let (text, runs) = if start == end {
            (String::new(), "[]".to_string())
        } else {
            let text = core
                .get_text_range_native(sec, p as usize, start as usize, (end - start) as usize)
                .map_err(rhwp_err("지울 글"))?;
            let runs = core
                .get_char_shape_runs_native(sec, p as usize, start as usize, end as usize)
                .map_err(rhwp_err("글자 모양 구간"))?;
            (text, runs)
        };
        let next_meta = (p < to.para)
            .then(|| core.document().sections[sec].paragraphs[(p + 1) as usize].capture_meta());
        pieces.push(Piece { text, runs, next_meta });
    }
    Ok(Undo::Reinsert { at: from.clone(), pieces })
}

/// 역연산의 기준 위치(본문·칸 가르기에 쓴다). 조각은 늘 본문 길로 되돌린다.
fn undo_pos(u: &Undo) -> Option<&TextPos> {
    match u {
        Undo::Delete { from, .. } => Some(from),
        Undo::Reinsert { at, .. } | Undo::Join { at } | Undo::Split { at, .. } => Some(at),
        Undo::Fragment { .. } => None,
    }
}

/// 역연산 하나를 실행하고 그 뒤 커서를 돌려준다(Delete → from, Reinsert → 되살린 글 끝,
/// Join → 합친 자리, Split → 나눈 자리, Fragment → 되살린 첫 문단 처음).
///
/// 편집 지도는 할 수 있는 만큼만 따라간다: Reinsert가 다시 만든 문단과 Fragment가 되살린 문단은
/// 원본 번호를 모르므로(None이거나 그대로) 되돌리기(T5)·실패 되돌리기(`apply`)는 이것을 부른 뒤
/// 미리 떠 둔 `JournalSnapshot`으로 지도를 되돌려야 한다.
pub(crate) fn exec_undo(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    u: &Undo,
) -> Result<TextPos, EngineError> {
    if undo_pos(u).is_some_and(|p| !p.cell.is_empty()) {
        return cell::exec_undo(core, journal, u);
    }
    match u {
        Undo::Delete { from, to } => {
            if from == to {
                return Ok(from.clone());
            }
            touch(core, journal, from.section)?;
            core.delete_range_native(
                from.section as usize,
                from.para as usize,
                from.offset as usize,
                to.para as usize,
                to.offset as usize,
                None,
            )
            .map_err(rhwp_err("되돌리기: 지우기"))?;
            journal.remove(from.section, from.para, to.para);
            Ok(from.clone())
        }
        Undo::Reinsert { at: start, pieces } => {
            let sec = start.section as usize;
            touch(core, journal, start.section)?;
            let mut cur = start.clone();
            for piece in pieces {
                let n = piece.text.chars().count() as u32;
                if n > 0 {
                    core.insert_text_native(sec, cur.para as usize, cur.offset as usize, &piece.text)
                        .map_err(rhwp_err("되돌리기: 넣기"))?;
                    core.set_char_shape_runs_native(
                        sec,
                        cur.para as usize,
                        cur.offset as usize,
                        (cur.offset + n) as usize,
                        &piece.runs,
                    )
                    .map_err(rhwp_err("되돌리기: 글자 모양"))?;
                    cur.offset += n;
                }
                if let Some(meta) = &piece.next_meta {
                    core.split_paragraph_native(
                        sec,
                        cur.para as usize,
                        cur.offset as usize,
                        Some(meta.clone()),
                    )
                    .map_err(rhwp_err("되돌리기: 나누기"))?;
                    journal.split(cur.section, cur.para);
                    cur = at(&cur, cur.para + 1, 0);
                }
            }
            Ok(cur)
        }
        Undo::Join { at: p } => {
            let prev_len = body_para_len(core, p.section, p.para - 1)?;
            touch(core, journal, p.section)?;
            core.merge_paragraph_native(p.section as usize, p.para as usize)
                .map_err(rhwp_err("되돌리기: 합치기"))?;
            journal.join(p.section, p.para);
            Ok(at(p, p.para - 1, prev_len))
        }
        Undo::Split { at: p, meta } => {
            touch(core, journal, p.section)?;
            core.split_paragraph_native(
                p.section as usize,
                p.para as usize,
                p.offset as usize,
                Some(meta.clone()),
            )
            .map_err(rhwp_err("되돌리기: 나누기"))?;
            journal.split(p.section, p.para);
            Ok(p.clone())
        }
        Undo::Fragment { section, frag } => {
            let json = core
                .restore_delete_fragment_native(*frag)
                .map_err(rhwp_err("되돌리기: 조각"))?;
            // 결과 JSON의 paraIdx만 커서에 쓴다(없으면 구역 처음).
            let para = serde_json::from_str::<serde_json::Value>(&json)
                .ok()
                .and_then(|v| v.get("paraIdx").and_then(|p| p.as_u64()))
                .unwrap_or(0) as u32;
            Ok(TextPos { section: *section, para, offset: 0, cell: Vec::new() })
        }
    }
}

/// 역연산이 들고 있는 rhwp 문단 조각을 버린다(기록에서 빠질 때 불러야 메모리가 풀린다).
pub(crate) fn discard_undo(core: &mut DocumentCore, u: &Undo) {
    if let Undo::Fragment { frag, .. } = u {
        core.discard_delete_fragment_native(*frag);
    }
}

// ---- 시험용 보기(testkit) ----

/// 시험용: 마지막 `apply`가 실행한 명령과 역연산의 모양.
#[cfg(feature = "testkit")]
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub struct AppliedView {
    pub forward: EditCmd,
    pub undo: UndoView,
    pub caret: TextPos,
}

#[cfg(feature = "testkit")]
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub enum UndoView {
    Delete { from: TextPos, to: TextPos },
    Reinsert { at: TextPos, pieces: Vec<PieceView> },
    Join { at: TextPos },
    Split { at: TextPos },
    Fragment { section: u32 },
}

#[cfg(feature = "testkit")]
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub struct PieceView {
    pub text: String,
    pub runs: String,
    pub next_meta: bool,
}

#[cfg(feature = "testkit")]
impl Applied {
    pub(crate) fn view(&self) -> AppliedView {
        let undo = match &self.undo {
            Undo::Delete { from, to } => UndoView::Delete { from: from.clone(), to: to.clone() },
            Undo::Reinsert { at, pieces } => UndoView::Reinsert {
                at: at.clone(),
                pieces: pieces
                    .iter()
                    .map(|p| PieceView {
                        text: p.text.clone(),
                        runs: p.runs.clone(),
                        next_meta: p.next_meta.is_some(),
                    })
                    .collect(),
            },
            Undo::Join { at } => UndoView::Join { at: at.clone() },
            Undo::Split { at, .. } => UndoView::Split { at: at.clone() },
            Undo::Fragment { section, .. } => UndoView::Fragment { section: *section },
        };
        AppliedView { forward: self.forward.clone(), undo, caret: self.caret.clone() }
    }
}
