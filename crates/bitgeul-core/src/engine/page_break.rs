//! 쪽 나누기(`EditCmd::PageBreak`, 두 번째 바퀴 N1).
//!
//! - 켜기: 문단 맨 앞이면 그 문단에 표시만 켠다(문단 수·글이 그대로). 가운데·끝이면 그 자리에서 문단을 나누고 뒤
//!   문단에 표시를 켠다. 구역의 첫 문단 맨 앞은 표시가 뜻이 없어(구역이 이미 새 쪽에서 시작한다) 나누는 쪽으로 간다.
//! - 끄기: 그 문단의 쪽 나눔만 끈다. 같은 칸에 든 구역·다단·단 나눔 표시는 지킨다.
//! - 이미 그런 것(켜진 문단 맨 앞에서 켜기, 꺼진 문단에서 끄기)은 할 일이 없다: 기록·수정 번호를 남기지 않는다.
//! - 잠금: 표시만 바꾸면 그 문단의 `Text`, 나누면 `Whole`(문단 나누기와 같다). 맨 앞이 잠겼으면 앞 문단 끝에서
//!   나눈다(`before_locked`). 기록에는 실제로 한 명령이 남아 다시 하기가 같은 일을 한다.
//! - 되돌리기는 늘 명령 전 문서 사본(`Undo::Snapshot`)이다. 옛 값을 다시 넣으면 줄 배치가 원본과 달라진다.
use rhwp::model::control::Control;
use rhwp::model::paragraph::{ColumnBreakType, Paragraph};
use rhwp::DocumentCore;

use super::edit::{split_slot, touch, Applied, EndKeep, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use super::left_marks;
use super::look::keeping_space_marks;
use crate::preserve::{para_breaks, Need, BREAK_COLUMN, BREAK_PAGE};
use crate::protocol::{EditCmd, TextPos};

/// rhwp 조판 부호 이름(지울 때 고른다).
const CODE_NAME: &str = "강제 쪽 나눔";

/// 명령이 지금 문서에서 할 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Nothing,
    /// 문단에 표시만 켠다.
    Mark,
    /// 그 자리에서 문단을 나누고 뒤 문단에 표시를 켠다.
    Split,
    /// 문단의 표시를 끈다.
    Clear,
}

fn body_para<'a>(core: &'a DocumentCore, at: &TextPos) -> Result<&'a Paragraph, EngineError> {
    if !at.cell.is_empty() {
        return Err(EngineError::not_editable());
    }
    core.document()
        .sections
        .get(at.section as usize)
        .and_then(|s| s.paragraphs.get(at.para as usize))
        .ok_or_else(EngineError::bad_position)
}

/// 그 본문 문단에 쪽 나누기가 켜져 있나.
pub(crate) fn starts_page(p: &Paragraph) -> bool {
    para_breaks(p) & BREAK_PAGE != 0
}

fn act(core: &DocumentCore, at: &TextPos, on: bool) -> Result<Act, EngineError> {
    let has = starts_page(body_para(core, at)?);
    Ok(match (on, at.offset) {
        (false, _) if has => Act::Clear,
        (false, _) => Act::Nothing,
        (true, 0) if at.para > 0 && has => Act::Nothing,
        (true, 0) if at.para > 0 => Act::Mark,
        (true, _) => Act::Split,
    })
}

/// 문서를 보지 않는 검사: 표 칸 안에서는 쪽을 나눌 수 없다.
pub(crate) fn precheck(at: &TextPos) -> Result<(), EngineError> {
    if at.cell.is_empty() {
        Ok(())
    } else {
        Err(EngineError::not_editable())
    }
}

/// 이 명령이 묻는 잠금(`lock_queries`). 할 일이 없으면 묻지 않는다.
pub(crate) fn lock_need(core: &DocumentCore, at: &TextPos, on: bool) -> Result<Option<Need>, EngineError> {
    Ok(match act(core, at, on)? {
        Act::Nothing => None,
        Act::Mark | Act::Clear => Some(Need::Text),
        Act::Split => Some(Need::Whole),
    })
}

/// 문단 맨 앞에서 켜려는데 그 문단이 잠겼을 때 대신할 명령: 앞 문단 끝에서 나눈다(새 쪽 맨 위에 빈 문단이 하나 온다).
/// 앞 문단이 이미 빈 문단이면 그 문단에서 새 쪽을 시작한다. 앞 문단에 글 없이 개체만 있으면 그 개체가 새 쪽으로
/// 넘어가므로 하지 않는다.
pub(crate) fn before_locked(core: &DocumentCore, cmd: &EditCmd) -> Option<EditCmd> {
    let EditCmd::PageBreak { at, on: true } = cmd else { return None };
    if at.offset != 0 || at.para == 0 {
        return None;
    }
    let mut prev = TextPos { para: at.para - 1, ..at.clone() };
    let p = body_para(core, &prev).ok()?;
    let len = p.text.chars().count() as u32;
    let structure = |c: &Control| matches!(c, Control::SectionDef(_) | Control::ColumnDef(_));
    if len == 0 && (starts_page(p) || !p.controls.iter().all(structure)) {
        return None;
    }
    prev.offset = len;
    Some(EditCmd::PageBreak { at: prev, on: true })
}

/// 표시를 끈다. rhwp의 지우기는 같은 칸의 다른 나눔 표시(구역 0x01·다단 0x02·단 0x08)까지 0으로 만들므로 되살린다.
fn clear(core: &mut DocumentCore, s: usize, p: usize) -> Result<(), EngineError> {
    let failed = |e: rhwp::HwpError| EngineError::edit_failed(format!("쪽 나눔 지우기: {e}"));
    let keep = core.document().sections[s].paragraphs[p].raw_break_type & !BREAK_PAGE;
    let kinds = [CODE_NAME.to_string()];
    let index = core
        .control_codes_native(&kinds)
        .iter()
        .position(|c| c.section == s && c.para == p && c.path.is_empty())
        .ok_or_else(|| EngineError::edit_failed("쪽 나눔 지우기: 조판 부호를 찾지 못함"))?;
    if core.erase_control_codes_native(&kinds, Some(&[index])).map_err(failed)? != 1 {
        return Err(EngineError::edit_failed("쪽 나눔 지우기: 지운 수가 하나가 아님"));
    }
    if keep == 0 {
        return Ok(());
    }
    let para = &mut core.document_mut().sections[s].paragraphs[p];
    para.raw_break_type = keep;
    // rhwp가 파일에서 읽을 때와 같은 차례(단 → 구역 → 다단).
    para.column_type = if keep & BREAK_COLUMN != 0 {
        ColumnBreakType::Column
    } else if keep & 0x01 != 0 {
        ColumnBreakType::Section
    } else if keep & 0x02 != 0 {
        ColumnBreakType::MultiColumn
    } else {
        ColumnBreakType::None
    };
    core.refresh_section_native(s).map_err(failed)
}

fn run(core: &mut DocumentCore, journal: &mut EditJournal, at: &TextPos, act: Act) -> Result<TextPos, EngineError> {
    let (s, p) = (at.section as usize, at.para as usize);
    let failed = |e: rhwp::HwpError| EngineError::edit_failed(format!("쪽 나누기: {e}"));
    touch(core, journal, at.section)?;
    match act {
        Act::Nothing => Ok(at.clone()),
        Act::Mark => {
            core.mark_page_break_at_paragraph_start_native(s, p).map_err(failed)?;
            Ok(at.clone())
        }
        Act::Clear => {
            clear(core, s, p)?;
            Ok(at.clone())
        }
        Act::Split => {
            let slot = split_slot(body_para(core, at)?, at.offset, EndKeep::All);
            left_marks::carrying(core, at, EndKeep::All, |core| core.insert_page_break_native(s, p, slot).map(drop).map_err(failed))?;
            journal.split(at.section, at.para);
            Ok(TextPos { para: at.para + 1, offset: 0, ..at.clone() })
        }
    }
}

/// 명령을 실행한다. 할 일이 없었으면 `None`(문서·지도 그대로). 실패하면 사본으로 되돌리고 그 오류로 답한다.
pub(crate) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<Option<Applied>, EngineError> {
    let EditCmd::PageBreak { at, on } = cmd else {
        return Err(EngineError::bad_position());
    };
    let act = act(core, at, *on)?;
    if act == Act::Nothing {
        return Ok(None);
    }
    let (caret, undo) = with_snapshot(core, journal, at.section, |core, journal| {
        keeping_space_marks(core, at, (at.para, at.para), |core| run(core, journal, at, act))
    })?;
    Ok(Some(Applied { forward: cmd.clone(), undo, caret }))
}

/// 명령 전 문서 사본을 떠 두고 `run`을 돌린다. 되면 그 사본이 되돌리기가 되고, 실패하면 사본으로 되돌리고 그 오류로 답한다.
pub(crate) fn with_snapshot<T>(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    section: u32,
    run: impl FnOnce(&mut DocumentCore, &mut EditJournal) -> Result<T, EngineError>,
) -> Result<(T, Undo), EngineError> {
    with_snapshot_of(core, journal, &[section], run)
}

/// `with_snapshot`과 같다. 구역 여럿을 손대는 명령이 쓴다(`sections`는 손댈 수 있는 구역 모두).
pub(crate) fn with_snapshot_of<T>(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    sections: &[u32],
    run: impl FnOnce(&mut DocumentCore, &mut EditJournal) -> Result<T, EngineError>,
) -> Result<(T, Undo), EngineError> {
    let before = journal.snapshot(sections);
    let id = core.save_snapshot_native();
    match run(core, journal) {
        Ok(v) => Ok((v, Undo::Snapshot { id, journal: before })),
        Err(e) => {
            if let Err(r) = core.restore_snapshot_native(id) {
                eprintln!("빛글: 실패한 명령 되살리기 실패: {r}");
            }
            core.discard_snapshot_native(id);
            journal.restore(&before);
            Err(e)
        }
    }
}
