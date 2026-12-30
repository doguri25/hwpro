//! 표 칸 안 편집. T2는 자리만 만들고 T3가 채운다. 바꾸기(`ReplaceRange`)는 M3b T2.
//!
//! `edit::validate`·`edit::exec`·`edit::exec_undo`·`edit::container_len`은 위치에 `cell`이 있으면
//! (명령의 모든 위치가 칸 안일 때) 여기로 넘긴다. 칸 안 명령의 정규화·결과 커서·역연산 규칙은
//! 본문과 같다(계획서 "편집 모형", T3 Interfaces). 구역 편집 지도는 `journal.touch`만 한다
//! (칸 편집은 최상위 문단 수를 바꾸지 않는다). 칸 목록 지도는 rhwp를 부르기 전에 `cell_touch`로
//! 항등으로 만들고, 나누기·합치기·여러 문단 지우기(와 그 역연산)가 `cell_split`·`cell_join`·`cell_remove`로 따라간다.
//! `Undo::Fragment`(부모 문단 조각) 되돌리기는 본문 길(`edit::exec_undo`)이 한다.
//!
//! 위치의 `offset`은 칸 문단 `text`의 스칼라 순번이고 rhwp `*_in_cell_by_path`의 `char_offset`과
//! 같은 단위다. 칸 길은 표(`Control::Table`)만 지원한다(글상자·캡션은 `BAD_POSITION`).

use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRun, ParaMeta, Paragraph};
use rhwp::{DocumentCore, HwpError};

use super::edit::{self, Applied, EndKeep, Piece, Protected, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use super::{cut_slot, ends, erase, far_ends, left_marks, look, marks, note_make, pens, slot, swap};
use crate::protocol::{EditCmd, TextPos};

fn rhwp_err(what: &'static str) -> impl Fn(HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("{what}: {e}"))
}

pub(crate) fn path_of(pos: &TextPos) -> Vec<(usize, usize, usize)> {
    pos.cell.iter().map(|s| (s.control as usize, s.cell as usize, s.para as usize)).collect()
}

/// `pos`가 가리키는 칸의 문단들. 구역·문단·표·칸이 없으면 `BAD_POSITION`.
pub(crate) fn cell_paragraphs<'a>(
    core: &'a DocumentCore,
    pos: &TextPos,
) -> Result<&'a [Paragraph], EngineError> {
    let bad = EngineError::bad_position;
    let mut para = core
        .document()
        .sections
        .get(pos.section as usize)
        .and_then(|s| s.paragraphs.get(pos.para as usize))
        .ok_or_else(bad)?;
    let last = pos.cell.len().checked_sub(1).ok_or_else(bad)?;
    for (i, step) in pos.cell.iter().enumerate() {
        let Some(Control::Table(table)) = para.controls.get(step.control as usize) else {
            return Err(bad());
        };
        let paragraphs = &table.cells.get(step.cell as usize).ok_or_else(bad)?.paragraphs;
        if i == last {
            return Ok(paragraphs);
        }
        para = paragraphs.get(step.para as usize).ok_or_else(bad)?;
    }
    Err(bad())
}

/// `pos`가 가리키는 칸 문단.
pub(crate) fn cell_paragraph<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<&'a Paragraph, EngineError> {
    let last = pos.cell.last().ok_or_else(EngineError::bad_position)?;
    cell_paragraphs(core, pos)?.get(last.para as usize).ok_or_else(EngineError::bad_position)
}

fn text_len(p: &Paragraph) -> u32 {
    p.text.chars().count() as u32
}

/// 칸 안 문단 번호와 글 위치만 바꾼 위치.
fn at(pos: &TextPos, cell_para: u32, offset: u32) -> TextPos {
    let mut p = pos.clone();
    if let Some(last) = p.cell.last_mut() {
        last.para = cell_para;
    }
    p.offset = offset;
    p
}

fn cell_para_of(pos: &TextPos) -> u32 {
    pos.cell.last().map_or(0, |s| s.para)
}

/// rhwp를 부르기 전에 구역 지도와 `pos`가 있는 칸 목록의 지도를 처음이면 항등으로 만든다.
pub(crate) fn touch(core: &DocumentCore, journal: &mut EditJournal, pos: &TextPos) -> Result<(), EngineError> {
    let count = core
        .document()
        .sections
        .get(pos.section as usize)
        .map(|s| s.paragraphs.len())
        .ok_or_else(EngineError::bad_position)?;
    journal.touch(pos.section, count as u32);
    journal.cell_touch(pos, para_count(core, pos)?);
    Ok(())
}

/// 칸 문단을 글 자리 `pos`에서 나눈다(자리 바꾸기는 `edit::split_slot`).
pub(crate) fn split_cell(
    core: &mut DocumentCore,
    pos: &TextPos,
    keep: EndKeep,
    meta: Option<ParaMeta>,
    what: &'static str,
) -> Result<(), EngineError> {
    let slot = edit::split_slot(cell_paragraph(core, pos)?, pos.offset, keep);
    left_marks::carrying(core, pos, keep, |core| {
        core.split_paragraph_in_cell_by_path(pos.section as usize, pos.para as usize, &path_of(pos), slot, meta)
            .map(drop)
            .map_err(rhwp_err(what))
    })
}

/// 칸 안 명령의 위치 검사(모든 위치가 같은 칸, 범위 안). 틀리면 `BAD_POSITION`.
pub(crate) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    for p in &super::edit::positions(cmd) {
        if p.cell.is_empty() {
            return Err(EngineError::bad_position());
        }
        let para = cell_paragraph(core, p)?;
        if p.offset > text_len(para) {
            return Err(EngineError::bad_position());
        }
    }
    if let EditCmd::ReplaceRange { start, end, expect, .. } = cmd {
        edit::check_replace(cell_paragraph(core, start)?, start.offset, end.offset, expect)?;
    }
    Ok(())
}

/// 칸 안 명령 하나를 실행하고 역연산을 돌려준다. `validate`를 통과한 명령만 온다.
pub(crate) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<Applied, EngineError> {
    match cmd {
        EditCmd::InsertText { at: p, text } => {
            let caret = at(p, cell_para_of(p), p.offset + text.chars().count() as u32);
            touch(core, journal, p)?;
            let mark = journal.marked().then(|| marks::typed_at(core, p));
            let seam = journal.seam_for(core, p, None);
            slot::typed(core, p, text, seam.as_ref(), |core| {
                core.insert_text_in_cell_by_path(p.section as usize, p.para as usize, &path_of(p), p.offset as usize, text)
                    .map(drop)
                    .map_err(rhwp_err("칸 넣기"))
            })?;
            if let Some(m) = mark {
                marks::settle(core, p, caret.offset - p.offset, m)?;
            }
            Ok(Applied {
                forward: cmd.clone(),
                undo: Undo::Delete { from: p.clone(), to: caret.clone() },
                caret,
            })
        }
        EditCmd::InsertTextAfter { at: p, control, text } => {
            let caret = at(p, cell_para_of(p), p.offset + text.chars().count() as u32);
            touch(core, journal, p)?;
            let seam = journal.seam_for(core, p, Some(*control));
            note_make::put_after(core, p, *control, text, seam.as_ref())?;
            Ok(Applied { forward: cmd.clone(), undo: Undo::Delete { from: p.clone(), to: caret.clone() }, caret })
        }
        EditCmd::DeleteRange { from, to } => {
            let (fp, tp) = (cell_para_of(from), cell_para_of(to));
            if from == to {
                return Ok(Applied {
                    forward: cmd.clone(),
                    undo: Undo::Delete { from: from.clone(), to: to.clone() },
                    caret: from.clone(),
                });
            }
            let from_len = text_len(cell_paragraph(core, from)?);
            if tp == fp + 1 && to.offset == 0 && from.offset == from_len {
                // 문단 경계만 지우면 합치기로 바꿔 실행한다(본문과 같다).
                let join = EditCmd::JoinWithPrevious { at: to.clone() };
                return Ok(Applied { forward: cmd.clone(), ..exec(core, journal, &join)? });
            }
            let plan = edit::plan_protected_delete(
                cell_paragraphs(core, from)?,
                (fp, from.offset),
                (tp, to.offset),
                true,
            )?;
            let undo = if journal.holds(from) { Undo::Held } else { capture_delete(core, from, to)? };
            touch(core, journal, from)?;
            let deleted = match &plan {
                None => look::past_line_breaks(core, from, to, |core| {
                    pens::along(core, from, to, |core| {
                        core.delete_range_in_cell_by_path(
                            from.section as usize,
                            from.para as usize,
                            &path_of(from),
                            fp as usize,
                            from.offset as usize,
                            tp as usize,
                            to.offset as usize,
                        )
                    })
                })
                .map(drop)
                .map_err(|e| (rhwp_err("칸 지우기")(e), false)),
                Some(plan) => delete_protected(core, from, tp, plan),
            };
            if let Err((e, changed)) = deleted {
                if let Undo::Fragment { frag, .. } = undo {
                    if changed {
                        edit::restore_after_failure(core, frag);
                    }
                    core.discard_delete_fragment_native(frag);
                }
                return Err(e);
            }
            // 여러 칸 문단에 걸친 지우기는 `from` 다음 ..= `to` 문단을 없앤다.
            journal.cell_remove(from, tp);
            Ok(Applied { forward: cmd.clone(), undo, caret: from.clone() })
        }
        EditCmd::ReplaceRange { start, end, text, .. } => exec_replace(core, journal, start, end, text),
        EditCmd::SplitParagraph { at: p } => {
            let look = look::look_to_split(cell_paragraph(core, p)?, cell_para_of(p), p.offset);
            touch(core, journal, p)?;
            split_cell(core, p, EndKeep::Inline, None, "칸 나누기")?;
            journal.cell_split(p);
            let next = at(p, cell_para_of(p) + 1, 0);
            Ok(Applied { forward: cmd.clone(), undo: Undo::Join { at: next.clone(), look }, caret: next })
        }
        EditCmd::JoinWithPrevious { at: p } => {
            let cp = cell_para_of(p);
            let prev = cp.checked_sub(1).ok_or_else(EngineError::bad_position)?;
            let prev_para = cell_paragraph(core, &at(p, prev, 0))?;
            let prev_len = text_len(prev_para);
            let whole = edit::has_control_at_end(prev_para) || !look::splits_back(cell_paragraph(core, p)?);
            let meta = cell_paragraph(core, p)?.capture_meta();
            let caret = at(p, prev, prev_len);
            // 앞 문단 끝에 개체가 있거나 뒤 문단에 앞에 남는 것이 있으면 부모 문단 조각으로 되돌린다(본문과 같다).
            let undo = if journal.holds(p) {
                Undo::Held
            } else if whole {
                let (sec, parent) = (p.section as usize, p.para as usize);
                let frag = core
                    .capture_delete_range_native(sec, parent, parent)
                    .map_err(rhwp_err("조각 잡기"))?;
                Undo::Fragment { section: p.section, frag }
            } else {
                let looks = look::looks_of(&cell_paragraphs(core, p)?[prev as usize..=cp as usize], prev);
                Undo::Split { at: caret.clone(), meta, looks }
            };
            touch(core, journal, p)?;
            let (sec, parent) = (p.section as usize, p.para as usize);
            let merged = core.merge_paragraph_in_cell_by_path(sec, parent, &path_of(p));
            if let Err(e) = merged {
                edit::discard_undo(core, &undo);
                return Err(rhwp_err("칸 합치기")(e));
            }
            ends::settle(core, &caret);
            journal.cell_join(p);
            Ok(Applied { forward: cmd.clone(), undo, caret })
        }
        // 그림 명령은 칸 안이어도 `engine/picture.rs`(T3)가 실행한다. 여기까지 오지 않는다.
        EditCmd::InsertPicture { .. } | EditCmd::InsertBox { .. } | EditCmd::SetPicture { .. } | EditCmd::ShapePicture { .. } | EditCmd::PictureCaption { .. } | EditCmd::SetBox { .. } | EditCmd::DeletePicture { .. } => {
            Err(EngineError::bad_position())
        }
        // 칸 안에서는 쪽을 나눌 수 없다(`page_break::precheck`가 먼저 거절한다).
        EditCmd::PageBreak { .. } | EditCmd::MakeToc { .. } | EditCmd::SetPageNumber { .. } | EditCmd::SetPage { .. } => Err(EngineError::not_editable()),
        // 머리말·꼬리말 자리에만 되는 명령이다(표 칸을 가리키면 없는 자리다).
        EditCmd::MakeZone { .. }
        | EditCmd::DropZone { .. }
        | EditCmd::SplitOddEven { .. }
        | EditCmd::HideOnFirst { .. }
        | EditCmd::InsertZoneField { .. }
        // 각주·미주 넣기·지우기는 `edit::exec`가 `note_make.rs`로, 메모는 `memo_make.rs`로 보낸다.
        | EditCmd::MakeNote { .. }
        | EditCmd::DropNote { .. }
        | EditCmd::MakeEndnote { .. }
        | EditCmd::DropEndnote { .. }
        | EditCmd::AddMemo { .. }
        | EditCmd::SetMemo { .. }
        | EditCmd::DropMemo { .. }
        | EditCmd::SetLink { .. }
        | EditCmd::AddBookmark { .. }
        | EditCmd::DropBookmark { .. } => Err(EngineError::bad_position()),
        EditCmd::PasteFormat { .. } | EditCmd::PasteRich { .. } => Err(EngineError::bad_position()),
        // 모양 명령은 칸 길도 `engine/format.rs`가 실행한다(`edit::exec`가 먼저 보낸다).
        EditCmd::FormatChars { .. }
        | EditCmd::FormatParas { .. }
        | EditCmd::ApplyStyle { .. }
        | EditCmd::SetBlockKind { .. } => {
            super::format::exec_plain(core, journal, cmd)
        }
        // 표 명령(M3e)은 `table::exec_table`이 실행한다. 여기로 오지 않는다.
        EditCmd::TableInsertRow { .. }
        | EditCmd::TableInsertCol { .. }
        | EditCmd::TableDeleteRows { .. }
        | EditCmd::TableDeleteCols { .. }
        | EditCmd::TableMerge { .. }
        | EditCmd::TableSplit { .. }
        | EditCmd::TableMoveLine { .. }
        | EditCmd::TableFill { .. }
        | EditCmd::TableBorder { .. }
        | EditCmd::TableCreate { .. }
        | EditCmd::TableAlign { .. }
        | EditCmd::TablePad { .. }
        | EditCmd::TableTitle { .. }
        | EditCmd::TablePaste { .. }
        | EditCmd::TablePasteNew { .. }
        | EditCmd::TableSet { .. }
        | EditCmd::TableCaption { .. }
        | EditCmd::TableMove { .. }
        | EditCmd::TableRowHeight { .. }
        | EditCmd::TableEqualize { .. }
        | EditCmd::TableDelete { .. } => Err(EngineError::bad_position()),
    }
}

/// 칸 안 바꾸기. rhwp에 공개된 모양 잇는 칸 바꾸기가 없어 지우기 → 넣기 → 구간 입히기로
/// 본문 `replace_text_inheriting_char_shapes`와 같은 규칙을 만든다(새 글자 i = 지운 글자 `min(i, 끝)`의 모양).
/// 글자 모양이 없는 문단은 넣은 글을 그대로 둔다. 중간에 실패하면 옛 글로 되살려 본다.
pub(crate) fn exec_replace(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    start: &TextPos,
    end: &TextPos,
    text: &str,
) -> Result<Applied, EngineError> {
    if let Some(done) = swap::exec(core, journal, start, end, text)? {
        return Ok(done);
    }
    let (sec, parent, path) = (start.section as usize, start.para as usize, path_of(start));
    let (a, b) = (start.offset, end.offset);
    // 옛 글·구간은 rhwp를 부르기 전에 잡는다(조각은 쓰지 않는다).
    let para = cell_paragraph(core, start)?;
    let old_text = edit::range_text(para, a, b);
    let looks = look::looks_of(std::slice::from_ref(para), cell_para_of(start));
    let shaped = !para.char_shapes.is_empty();
    let old_runs = core
        .get_char_shape_runs_in_cell_by_path_native(sec, parent, &path, a as usize, b as usize)
        .map_err(rhwp_err("바꿀 글자 모양 구간"))?;
    let n = text.chars().count() as u32;
    let new_runs = if shaped { inherit_runs(&old_runs, a, n)? } else { None };
    touch(core, journal, start)?;
    look::past_line_breaks(core, start, end, |core| core.delete_text_in_cell_by_path(sec, parent, &path, a as usize, (b - a) as usize))
        .map_err(rhwp_err("칸 바꾸기: 지우기"))?;
    let filled = fill_replacement(core, start, text, new_runs.as_deref());
    let caret = at(start, cell_para_of(start), a + n);
    let old = Piece { text: old_text, runs: old_runs, next_meta: None };
    if let Err(e) = filled {
        // 지운 뒤 실패: 넣은 데까지를 옛 글로 되돌려 본다(되돌리지 못하면 로그만).
        let len = cell_paragraph(core, start).map(text_len).unwrap_or(a);
        let end = at(start, cell_para_of(start), (a + n).min(len).max(a));
        let partial = Undo::Unreplace { start: start.clone(), end, old, looks };
        if let Err(re) = exec_undo(core, journal, &partial) {
            eprintln!("빛글: 실패한 칸 바꾸기 되살리기 실패: {}", re.detail);
        }
        return Err(e);
    }
    let forward = EditCmd::ReplaceRange {
        start: start.clone(),
        end: end.clone(),
        text: text.to_string(),
        expect: old.text.clone(),
    };
    Ok(Applied { forward, undo: Undo::Unreplace { start: start.clone(), end: caret.clone(), old, looks }, caret })
}

/// 칸 문단의 `at`에 글을 넣기만 한다(누름틀의 안팎은 rhwp가 고른다).
fn insert(core: &mut DocumentCore, at: &TextPos, text: &str, what: &'static str) -> Result<(), EngineError> {
    let (s, p, path, a) = (at.section as usize, at.para as usize, path_of(at), at.offset as usize);
    let put = |core: &mut DocumentCore| core.insert_text_in_cell_by_path(s, p, &path, a, text).map(drop).map_err(rhwp_err(what));
    if far_ends::once(core, at, text, put)? { swap::reflow(core, at) } else { Ok(()) }
}

/// 지운 자리(`start`)에 새 글을 넣고 이은 구간(`runs`, 있으면)을 입힌다.
fn fill_replacement(
    core: &mut DocumentCore,
    start: &TextPos,
    text: &str,
    runs: Option<&str>,
) -> Result<(), EngineError> {
    let n = text.chars().count();
    if n == 0 {
        return Ok(());
    }
    let (sec, parent, path, a) = (start.section as usize, start.para as usize, path_of(start), start.offset as usize);
    insert(core, start, text, "칸 바꾸기: 넣기")?;
    if let Some(runs) = runs {
        core.set_char_shape_runs_in_cell_by_path_native(sec, parent, &path, a, a + n, runs)
            .map_err(rhwp_err("칸 바꾸기: 글자 모양"))?;
    }
    Ok(())
}

/// 옛 구간 JSON(오프셋 `at` 기준)을 새 글 길이 `new_len`에 맞춰 자리대로 이은 구간 JSON(오프셋 `at` 기준).
/// 새 글자 i의 모양 = 옛 글자 `min(i, 옛 길이 - 1)`의 모양. 옛 구간이 비거나 새 글이 비면 None.
pub(crate) fn inherit_runs(old_runs: &str, at: u32, new_len: u32) -> Result<Option<String>, EngineError> {
    let old: Vec<CharShapeRun> = serde_json::from_str(old_runs)
        .map_err(|e| EngineError::edit_failed(format!("글자 모양 구간 읽기: {e}")))?;
    let ids: Vec<u32> = old
        .iter()
        .flat_map(|r| std::iter::repeat_n(r.char_shape_id, r.end_offset.saturating_sub(r.start_offset)))
        .collect();
    let Some(&last) = ids.last() else {
        return Ok(None);
    };
    if new_len == 0 {
        return Ok(None);
    }
    let mut runs: Vec<CharShapeRun> = Vec::new();
    for i in 0..new_len as usize {
        let id = ids.get(i).copied().unwrap_or(last);
        let offset = at as usize + i;
        match runs.last_mut() {
            Some(r) if r.char_shape_id == id => r.end_offset = offset + 1,
            _ => runs.push(CharShapeRun { start_offset: offset, end_offset: offset + 1, char_shape_id: id }),
        }
    }
    serde_json::to_string(&runs)
        .map(Some)
        .map_err(|e| EngineError::edit_failed(format!("글자 모양 구간 쓰기: {e}")))
}

/// 칸 안에서 개체를 지키는 계획대로 지운다: 칸 문단 합치기 → 안쪽 표·그림 지우기 → 글만 지우기.
/// 실패하면 오류와, 그 전에 문서를 바꿨는지를 돌려준다.
fn delete_protected(
    core: &mut DocumentCore,
    from: &TextPos,
    tp: u32,
    plan: &Protected,
) -> Result<(), (EngineError, bool)> {
    let (s, parent) = (from.section as usize, from.para as usize);
    let fp = cell_para_of(from);
    let mut changed = false;
    for _ in fp..tp {
        core.merge_paragraph_in_cell_by_path(s, parent, &path_of(&at(from, fp + 1, 0)))
            .map_err(|e| (rhwp_err("칸 지우기: 합치기")(e), changed))?;
        changed = true;
    }
    ends::settle(core, from);
    let json = path_json(from);
    for &(i, is_table) in plan.interior.iter().rev() {
        let delete = |core: &mut DocumentCore| {
            let deleted = if is_table {
                core.delete_cell_table_control_by_path_native(s, parent, &json, i)
            } else {
                core.delete_cell_picture_control_by_path_native(s, parent, &json, i)
            };
            deleted.map_err(rhwp_err("칸 지우기: 개체"))
        };
        cut_slot::cut_at(core, from, i, delete).map_err(|e| (e, changed))?;
        changed = true;
    }
    if plan.end > from.offset {
        let end = TextPos { offset: plan.end, ..from.clone() };
        pens::along(core, from, &end, |core| {
            core.delete_text_in_cell_by_path(s, parent, &path_of(from), from.offset as usize, (plan.end - from.offset) as usize)
        })
        .map_err(|e| (rhwp_err("칸 지우기: 글")(e), changed))?;
    }
    Ok(())
}

/// rhwp `*_by_path_native`(JSON 경로)가 받는 칸 경로.
fn path_json(pos: &TextPos) -> String {
    let steps: Vec<String> = pos
        .cell
        .iter()
        .map(|s| {
            let (c, ci, cp) = (s.control, s.cell, s.para);
            format!(r#"{{"controlIdx":{c},"cellIdx":{ci},"cellParaIdx":{cp}}}"#)
        })
        .collect();
    format!("[{}]", steps.join(","))
}

/// 지우기 전에 역연산을 잡는다. 범위의 칸 문단에 컨트롤(안쪽 표 등)이 있으면 부모 최상위 문단 조각,
/// 아니면 글·글자 모양 구간.
fn capture_delete(core: &mut DocumentCore, from: &TextPos, to: &TextPos) -> Result<Undo, EngineError> {
    let (fp, tp) = (cell_para_of(from), cell_para_of(to));
    let paragraphs = cell_paragraphs(core, from)?;
    let has_controls = (fp..=tp).any(|p| {
        paragraphs.get(p as usize).is_none_or(look::needs_fragment)
    });
    if has_controls {
        let frag = core
            .capture_delete_range_native(from.section as usize, from.para as usize, from.para as usize)
            .map_err(rhwp_err("조각 잡기"))?;
        return Ok(Undo::Fragment { section: from.section, frag });
    }
    let path = path_of(from);
    let mut pieces = Vec::with_capacity((tp - fp + 1) as usize);
    for p in fp..=tp {
        let here = at(from, p, 0);
        let len = text_len(cell_paragraph(core, &here)?);
        let start = if p == fp { from.offset } else { 0 };
        let end = if p == tp { to.offset } else { len };
        let (text, runs) = if start == end {
            (String::new(), "[]".to_string())
        } else {
            let mut path_p = path.clone();
            if let Some(last) = path_p.last_mut() {
                last.2 = p as usize;
            }
            let text = core
                .get_text_in_cell_by_path(
                    from.section as usize,
                    from.para as usize,
                    &path_p,
                    start as usize,
                    (end - start) as usize,
                )
                .map_err(rhwp_err("지울 글"))?;
            let runs = core
                .get_char_shape_runs_in_cell_by_path_native(
                    from.section as usize,
                    from.para as usize,
                    &path_p,
                    start as usize,
                    end as usize,
                )
                .map_err(rhwp_err("글자 모양 구간"))?;
            (text, runs)
        };
        let next_meta = if p < tp {
            Some(cell_paragraph(core, &at(from, p + 1, 0))?.capture_meta())
        } else {
            None
        };
        pieces.push(Piece { text, runs, next_meta });
    }
    let looks = look::looks_of(&cell_paragraphs(core, from)?[fp as usize..=tp as usize], fp);
    Ok(Undo::Reinsert { at: from.clone(), pieces, looks })
}

/// 칸 안 역연산 하나(`Delete`·`Reinsert`·`Join`·`Split`·`Unreplace`)를 실행하고 커서를 돌려준다.
pub(crate) fn exec_undo(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    u: &Undo,
) -> Result<TextPos, EngineError> {
    match u {
        Undo::Delete { from, to } => {
            if from == to {
                return Ok(from.clone());
            }
            // 넣은 글만 지운다(같은 자리의 개체는 남긴다). 넣기는 한 칸 문단 안이다.
            if cell_para_of(from) != cell_para_of(to) || to.offset < from.offset {
                return Err(EngineError::edit_failed("되돌리기: 넣은 글 범위가 한 칸 문단이 아님"));
            }
            touch(core, journal, from)?;
            let n = to.offset - from.offset;
            let cut = |core: &mut DocumentCore| {
                core.delete_text_in_cell_by_path(from.section as usize, from.para as usize, &path_of(from), from.offset as usize, n as usize)
            };
            erase::taking_back(core, from, n, |core| look::past_line_breaks(core, from, to, cut)).map_err(rhwp_err("되돌리기: 칸 지우기"))?;
            Ok(from.clone())
        }
        Undo::Reinsert { at: start, pieces, looks } => {
            let (sec, parent) = (start.section as usize, start.para as usize);
            touch(core, journal, start)?;
            let mut cur = start.clone();
            for piece in pieces {
                let n = piece.text.chars().count() as u32;
                if n > 0 {
                    insert(core, &cur, &piece.text, "되돌리기: 칸 넣기")?;
                    core.set_char_shape_runs_in_cell_by_path_native(
                        sec,
                        parent,
                        &path_of(&cur),
                        cur.offset as usize,
                        (cur.offset + n) as usize,
                        &piece.runs,
                    )
                    .map_err(rhwp_err("되돌리기: 칸 글자 모양"))?;
                    cur.offset += n;
                }
                if let Some(meta) = &piece.next_meta {
                    split_cell(core, &cur, EndKeep::Nothing, Some(meta.clone()), "되돌리기: 칸 나누기")?;
                    journal.cell_split(&cur);
                    cur = at(&cur, cell_para_of(&cur) + 1, 0);
                }
            }
            look::put_looks(core, start, looks)?;
            Ok(cur)
        }
        Undo::Join { at: p, look } => {
            let prev = cell_para_of(p).checked_sub(1).ok_or_else(EngineError::bad_position)?;
            let prev_len = text_len(cell_paragraph(core, &at(p, prev, 0))?);
            touch(core, journal, p)?;
            core.merge_paragraph_in_cell_by_path(p.section as usize, p.para as usize, &path_of(p))
                .map_err(rhwp_err("되돌리기: 칸 합치기"))?;
            journal.cell_join(p);
            let joined = at(p, prev, prev_len);
            ends::settle(core, &joined);
            look::put_joined(core, &joined, look)?;
            Ok(joined)
        }
        Undo::Split { at: p, meta, looks } => {
            touch(core, journal, p)?;
            split_cell(core, p, EndKeep::Nothing, Some(meta.clone()), "되돌리기: 칸 나누기")?;
            journal.cell_split(p);
            look::put_looks(core, p, looks)?;
            Ok(p.clone())
        }
        Undo::Unreplace { start, end, old, looks } => {
            if cell_para_of(start) != cell_para_of(end) || end.offset < start.offset {
                return Err(EngineError::edit_failed("되돌리기: 바꾼 글 범위가 한 칸 문단이 아님"));
            }
            let (sec, parent, path) = (start.section as usize, start.para as usize, path_of(start));
            let n = old.text.chars().count() as u32;
            touch(core, journal, start)?;
            if end.offset > start.offset {
                core.delete_text_in_cell_by_path(
                    sec,
                    parent,
                    &path,
                    start.offset as usize,
                    (end.offset - start.offset) as usize,
                )
                .map_err(rhwp_err("되돌리기: 칸 바꾼 글 지우기"))?;
            }
            if n > 0 {
                insert(core, start, &old.text, "되돌리기: 칸 옛 글 넣기")?;
                if !cell_paragraph(core, start)?.char_shapes.is_empty() {
                    core.set_char_shape_runs_in_cell_by_path_native(
                        sec,
                        parent,
                        &path,
                        start.offset as usize,
                        (start.offset + n) as usize,
                        &old.runs,
                    )
                    .map_err(rhwp_err("되돌리기: 칸 글자 모양"))?;
                }
            }
            look::put_looks(core, start, looks)?;
            Ok(at(start, cell_para_of(start), start.offset + n))
        }
        // 조각·그림·표·문단 사본 역연산은 본문 길(`edit::exec_undo`)이 되돌린다.
        Undo::Fragment { .. } | Undo::PicRestore { .. } | Undo::Snapshot { .. } | Undo::Paragraph { .. } | Undo::Paras(_) | Undo::Typed { .. } | Undo::Held => {
            Err(EngineError::unsupported())
        }
        // 모양 역연산은 칸 길도 `format.rs`가 되돌린다.
        Undo::Restyle { saves } => super::format::undo_restyle(core, journal, saves),
    }
}

/// `pos`가 가리키는 칸 문단의 길이(스칼라 수).
pub(crate) fn para_len(core: &DocumentCore, pos: &TextPos) -> Result<u32, EngineError> {
    cell_paragraph(core, pos).map(text_len)
}

/// `pos`가 가리키는 칸의 문단 수.
pub(crate) fn para_count(core: &DocumentCore, pos: &TextPos) -> Result<u32, EngineError> {
    cell_paragraphs(core, pos).map(|p| p.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Vec<(usize, usize, u32)> {
        let runs: Vec<CharShapeRun> = serde_json::from_str(json).unwrap();
        runs.iter().map(|r| (r.start_offset, r.end_offset, r.char_shape_id)).collect()
    }

    const OLD: &str = r#"[{"startOffset":0,"endOffset":1,"charShapeId":7},{"startOffset":1,"endOffset":2,"charShapeId":9}]"#;

    #[test]
    fn inherit_runs_follows_positions() {
        assert_eq!(parse(&inherit_runs(OLD, 0, 3).unwrap().unwrap()), vec![(0, 1, 7), (1, 3, 9)]);
        assert_eq!(parse(&inherit_runs(OLD, 0, 1).unwrap().unwrap()), vec![(0, 1, 7)]);
        assert_eq!(parse(&inherit_runs(OLD, 0, 2).unwrap().unwrap()), vec![(0, 1, 7), (1, 2, 9)]);
        // 새 자리 기준 오프셋.
        assert_eq!(parse(&inherit_runs(OLD, 5, 3).unwrap().unwrap()), vec![(5, 6, 7), (6, 8, 9)]);
        // 같은 모양이 이어지면 한 구간.
        let same = r#"[{"startOffset":3,"endOffset":5,"charShapeId":2}]"#;
        assert_eq!(parse(&inherit_runs(same, 3, 4).unwrap().unwrap()), vec![(3, 7, 2)]);
    }

    #[test]
    fn inherit_runs_empty_is_none() {
        assert_eq!(inherit_runs("[]", 0, 3).unwrap(), None);
        assert_eq!(inherit_runs(OLD, 0, 0).unwrap(), None);
        assert!(inherit_runs("아님", 0, 1).is_err());
    }
}
