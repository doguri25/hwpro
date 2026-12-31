//! 머리말·꼬리말·각주·미주의 글 자리(두 번째 바퀴 N5, docs/dev/M5-글자리-넓히기.md).
//!
//! `TextPos`에 새 칸을 더하지 않고 `cell`의 첫 걸음으로 적는다: `{control: 그 컨트롤 순번, cell: 0, para: 안쪽 문단}`.
//! 그래서 이 자리를 모르는 코드는 본문을 고치지 않고 "표가 아니다"로 거절한다. 이 파일이 자리의 종류를 답하고, 어떤 명령이
//! 되는지를 `allows` 한 곳에서 정한다. 모든 고침이 `edit::validate`의 첫 줄에서 `check`를 지난다.
//!
//! 머리말·꼬리말은 글과 모양 명령(`zone_edit.rs`), 커서·선택·이동·글·모양 물음(`caret/zone.rs`, `format_state.rs`)을 받는다.
//! 각주는 글 명령(N6 ①)과 모양 명령(N6 ③), 커서·선택·이동·글·모양 물음(`caret/note.rs`, `format_state.rs`)을 받는다. 각주 첫 문단은
//! 번호가 글 앞에 있어 그 뒤(`floor`)부터가 글 자리다.
//!
//! 머리말·꼬리말에 바로 놓인 표의 칸(14절)은 걸음이 둘이다: `[머리말 걸음, 표 걸음]`. 머리말 글과 같은 명령을 받되, 머리말을 통째로
//! 가리키는 지우기·홀짝과 표 구조·칸 채우기 명령은 받지 않는다. 더 깊은 칸은 글 자리가 아니다.
//!
//! 본문 최상위 표의 칸(한 겹)에 달린 각주(15절)도 걸음이 둘이다: `[표 걸음, 각주 걸음]`. 본문 각주와 같은 명령을 받는다. 다단이 있는
//! 구역의 것은 받지 않는다: rhwp가 그 각주의 줄을 단이 아니라 쪽의 폭으로 잰다.
//!
//! 본문 문단에 바로 달린 미주(18절)는 글 명령(`zone_edit.rs`, `endnote_lines.rs`, `caret/endnote.rs`)과 통째로 지우기(19절)만 받는다. 표 칸과 글상자의
//! 미주, 구역이 여럿이거나 미주가 놓이는 단들의 너비가 서로 다른 문서의 미주는 받지 않는다(`opens_endnotes`).
//!
//! 본문 문단이나 표 칸(모든 깊이)에 붙은 도형의 글상자는 그 걸음의 `cell`이 그 도형 안 글상자의 순번(rhwp `textbox_shape_at`: 묶음이면
//! 자식을 깊이 우선으로 센다)이다. 글상자 안 표의 칸은 걸음이 하나 더 붙는다. 글과 모양 명령(`zone_edit.rs`), 커서·선택·이동(`caret/boxed.rs`)을
//! 받는다. 그 도형까지의 걸음 수는 `box_steps`가 답한다.

use rhwp::model::control::{AutoNumberType, Control};
use rhwp::model::document::{Document, Section};
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::{ShapeObject, TextBox};
use rhwp::DocumentCore;

use super::error::EngineError;
use super::{edit, endnote_lines, picture, table, zone_edit};
use crate::protocol::{CaretZone, EditCmd, PicRef, Placement, TextPos};

/// 글 자리의 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Zone {
    Body,
    /// 표 칸(모든 깊이).
    Cell,
    Header,
    Footer,
    Footnote,
    /// 본문 문단에 바로 달린 미주.
    Endnote,
    /// 머리말·꼬리말에 바로 놓인 표의 칸(한 겹). 길은 `[머리말 걸음, 표 걸음]`.
    HeaderCell,
    FooterCell,
    /// 본문 최상위 표의 칸(한 겹)에 달린 각주. 길은 `[표 걸음, 각주 걸음]`.
    CellFootnote,
    /// 본문이나 표 칸에 붙은 도형의 글상자.
    Box,
    /// 그 글상자 안 표의 칸.
    BoxCell,
}

impl Zone {
    pub(crate) fn is_footnote(self) -> bool {
        matches!(self, Zone::Footnote | Zone::CellFootnote)
    }
}

/// 도형 안 `index`번째 글상자. 없거나 세로쓰기(글 방향이 가로가 아님)면 `None`: rhwp가 세로 글의 줄을 저장본과 다르게 잰다.
pub(crate) fn box_of(shape: &ShapeObject, index: u32) -> Option<&TextBox> {
    let text = shape.textbox_shape_at(index as usize)?.drawing()?.text_box.as_ref()?;
    (text.list_attr & 7 == 0).then_some(text)
}

/// 자리의 종류와 그 자리가 든 문단 목록. 마지막 걸음의 문단이 있는지와 `offset`은 보지 않는다(부르는 쪽이 본다).
/// 없는 구역·문단·컨트롤·칸이거나 글 자리가 아닌 컨트롤(그림 따위)이면 `BAD_POSITION`, 받지 않는 자리(본문 문단에 바로 달리지 않은
/// 미주와 `opens_endnotes`가 거른 문서의 미주, 각주·미주 안의 표, 머리말 안 표의 칸보다 깊은 곳, 머리말·각주·글상자 안의 글상자, 세로쓰기 글상자, 두 겹보다 깊은 칸이나 다단 구역의 칸에 달린 각주)면
/// `ZONE_UNSUPPORTED`.
fn locate<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<(Zone, &'a [Paragraph]), EngineError> {
    let bad = EngineError::bad_position;
    let section = core.document().sections.get(pos.section as usize).ok_or_else(bad)?;
    let mut paras = section.paragraphs.as_slice();
    let mut at = pos.para;
    let mut zone = Zone::Body;
    for (depth, step) in pos.cell.iter().enumerate() {
        let control = paras.get(at as usize).and_then(|p| p.controls.get(step.control as usize)).ok_or_else(bad)?;
        let (kind, inner) = match control {
            Control::Table(t) => {
                zone = match zone {
                    Zone::Body | Zone::Cell => Zone::Cell,
                    Zone::Header => Zone::HeaderCell,
                    Zone::Footer => Zone::FooterCell,
                    Zone::Box | Zone::BoxCell => Zone::BoxCell,
                    Zone::Footnote | Zone::Endnote | Zone::HeaderCell | Zone::FooterCell | Zone::CellFootnote => {
                        return Err(EngineError::zone_unsupported());
                    }
                };
                paras = &t.cells.get(step.cell as usize).ok_or_else(bad)?.paragraphs;
                at = step.para;
                continue;
            }
            // 본문과 표 칸(모든 깊이)의 글상자. 글상자 안의 글상자와 머리말·각주의 것은 열지 않는다.
            Control::Shape(s) if matches!(zone, Zone::Body | Zone::Cell) => {
                if s.textbox_shape_at(step.cell as usize).is_none() {
                    return Err(bad());
                }
                paras = &box_of(s, step.cell).ok_or_else(EngineError::zone_unsupported)?.paragraphs;
                at = step.para;
                zone = Zone::Box;
                continue;
            }
            Control::Shape(_) => return Err(EngineError::zone_unsupported()),
            Control::Header(h) => (Zone::Header, &h.paragraphs),
            Control::Footer(f) => (Zone::Footer, &f.paragraphs),
            Control::Footnote(n) if zone == Zone::Cell && depth == 1 && !has_columns(section) => (Zone::CellFootnote, &n.paragraphs),
            Control::Footnote(n) => (Zone::Footnote, &n.paragraphs),
            Control::Endnote(n) if opens_endnotes(core.document()) => (Zone::Endnote, &n.paragraphs),
            Control::Endnote(_) => return Err(EngineError::zone_unsupported()),
            _ if matches!(zone, Zone::Body | Zone::Cell) => return Err(bad()),
            _ => return Err(EngineError::zone_unsupported()),
        };
        // 이 자리는 본문 문단에 바로 붙은 컨트롤의 글이다(칸의 각주만 빼고).
        if zone != Zone::Body && kind != Zone::CellFootnote {
            return Err(EngineError::zone_unsupported());
        }
        if step.cell != 0 {
            return Err(bad());
        }
        (zone, paras, at) = (kind, inner, step.para);
    }
    Ok((zone, paras))
}

/// 다단이 있는 구역인가.
pub(super) fn has_columns(section: &Section) -> bool {
    section.paragraphs.iter().flat_map(|p| &p.controls).any(|c| matches!(c, Control::ColumnDef(d) if d.column_count > 1))
}

/// 미주의 글을 고칠 수 있는 문서인가: 미주는 문서 끝에 모여 그려지므로 구역이 하나이고, 미주가 놓이는 단들의 너비가 같아야 줄의 폭을
/// 안다. 너비가 다르면 고친 미주에 밀려 다른 단으로 옮겨 간 뒤 미주의 줄이 저장본에 옛 폭으로 남는다(화면은 rhwp가 그릴 때 다시 접는다).
pub(crate) fn opens_endnotes(doc: &Document) -> bool {
    matches!(&doc.sections[..], [only] if endnote_lines::columns(only).windows(2).all(|w| (w[0] - w[1]).abs() < 0.1))
}

/// 각주를 달 수 있는 글 자리인가: 본문이나 본문 최상위 표의 칸(`Zone::CellFootnote`가 되는 곳).
pub(crate) fn holds_notes(core: &DocumentCore, pos: &TextPos) -> bool {
    let columns = || core.document().sections.get(pos.section as usize).is_none_or(has_columns);
    match zone_of(core, pos) {
        Ok(Zone::Body) => true,
        Ok(Zone::Cell) => pos.cell.len() == 1 && !columns(),
        _ => false,
    }
}

/// 글 자리의 종류. 오류는 `locate`와 같다.
pub(crate) fn zone_of(core: &DocumentCore, pos: &TextPos) -> Result<Zone, EngineError> {
    locate(core, pos).map(|(zone, _)| zone)
}

/// 그 자리가 든 문단 목록(본문이면 구역의 문단들). 마지막 걸음의 문단이 있는지는 부르는 쪽이 본다.
pub(crate) fn paragraphs<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<&'a [Paragraph], EngineError> {
    locate(core, pos).map(|(_, paras)| paras)
}

/// 글상자 자리(그 안 표의 칸도)면 그 도형까지의 걸음 수: 본문의 글상자면 1, 본문 표의 칸에 든 것이면 2.
pub(crate) fn box_steps(core: &DocumentCore, pos: &TextPos) -> Option<usize> {
    if !matches!(zone_of(core, pos), Ok(Zone::Box | Zone::BoxCell)) {
        return None;
    }
    let mut p = core.document().sections.get(pos.section as usize)?.paragraphs.get(pos.para as usize)?;
    for (i, step) in pos.cell.iter().enumerate() {
        match p.controls.get(step.control as usize)? {
            Control::Table(t) => p = t.cells.get(step.cell as usize)?.paragraphs.get(step.para as usize)?,
            _ => return Some(i + 1),
        }
    }
    None
}

/// 화면에 알릴 자리 종류(`Caret.zone`). 본문과 표 칸, 없는 자리면 `None`.
pub(crate) fn caret_zone(core: &DocumentCore, pos: &TextPos) -> Option<CaretZone> {
    match zone_of(core, pos).ok()? {
        Zone::Body | Zone::Cell => None,
        Zone::Header | Zone::HeaderCell => Some(CaretZone::Header),
        Zone::Footer | Zone::FooterCell => Some(CaretZone::Footer),
        Zone::Footnote | Zone::CellFootnote => Some(CaretZone::Footnote),
        Zone::Endnote => Some(CaretZone::Endnote),
        Zone::Box | Zone::BoxCell => Some(CaretZone::TextBox),
    }
}

/// 그 문단에서 글을 고치고 커서가 설 수 있는 가장 앞 글자. 각주·미주 첫 문단이면 번호 바로 뒤이고, 그 밖의 자리면 0이다.
pub(crate) fn floor(core: &DocumentCore, pos: &TextPos) -> u32 {
    let head = pos.cell.last().is_some_and(|s| s.para == 0);
    match locate(core, pos) {
        Ok((Zone::Footnote | Zone::CellFootnote, [first, ..])) if head => after_number(first, AutoNumberType::Footnote),
        // 번호를 붙여 그릴 때 지우는 글자(`endnote_lines::Number::lead`)에도 커서가 서지 않는다.
        Ok((Zone::Endnote, [first, ..])) if head => {
            after_number(first, AutoNumberType::Endnote).max(endnote_lines::lead(first) as u32)
        }
        _ => 0,
    }
}

/// 각주(미주) 첫 문단에서 번호가 끝나는 글자: 번호 컨트롤(`kind`)의 자리표 한 글자와, 번호와 글을 띄우는 빈칸 하나가 있으면 그것까지.
/// 번호가 없으면 0.
pub(crate) fn after_number(p: &Paragraph, kind: AutoNumberType) -> u32 {
    let text: Vec<char> = p.text.chars().collect();
    let number = |c: &Control| matches!(c, Control::AutoNumber(n) if n.number_type == kind);
    let Some(i) = p.controls.iter().position(number) else { return 0 };
    let Some(at) = edit::positions_of(p).get(i).copied() else { return 0 };
    // 글 끝에 놓인 번호는 자리표 뒤를 가리키기도 한다.
    let after = (at + 1).min(text.len());
    (after + usize::from(text.get(after) == Some(&' '))) as u32
}

/// 이 종류의 자리에서 되는 명령인가. 새 명령이 생기면 아래 `match`가 컴파일되지 않아 여기서 정하게 된다.
#[deny(clippy::wildcard_enum_match_arm)]
pub(crate) fn allows(zone: Zone, cmd: &EditCmd) -> bool {
    // 본문과 표 칸은 지금처럼 명령마다의 검사가 가른다.
    if matches!(zone, Zone::Body | Zone::Cell) {
        return true;
    }
    match cmd {
        // 글 고치기: 머리말·꼬리말(N5 ②), 각주(N6 ①), 머리말 안 표의 칸(14절), 글상자(16절). 글자·문단 모양: 머리말·꼬리말(N5 ⑤),
        // 각주(N6 ③), 그 칸과 글상자. 저장 검증이 안쪽 모양까지 견준다(`preserve::note_format_walk`, `box_walk`).
        EditCmd::InsertText { .. }
        | EditCmd::DeleteRange { .. }
        | EditCmd::ReplaceRange { .. }
        | EditCmd::SplitParagraph { .. }
        | EditCmd::JoinWithPrevious { .. } => true,
        // 미주는 아직 글만 고친다(18절).
        EditCmd::PasteFormat { .. } | EditCmd::PasteRich { .. } | EditCmd::FormatChars { .. } | EditCmd::FormatParas { .. } => {
            zone != Zone::Endnote
        }
        // 쪽 번호 필드(N5 ④). 머리말 안 표의 칸에도 넣는다.
        EditCmd::InsertZoneField { .. } => {
            matches!(zone, Zone::Header | Zone::Footer | Zone::HeaderCell | Zone::FooterCell)
        }
        // 지우기, 홀짝(N5 ④): 머리말을 통째로 가리킨다.
        EditCmd::DropZone { .. } | EditCmd::SplitOddEven { .. } => matches!(zone, Zone::Header | Zone::Footer),
        // 각주 안에서 그 각주를 통째로 지운다(N6 ②).
        EditCmd::DropNote { .. } => zone.is_footnote(),
        EditCmd::DropEndnote { .. } => zone == Zone::Endnote,
        // 본문과 표 칸에만 넣는다(칸은 `holds_notes`가 가르고, 미주는 본문에만 넣는다).
        EditCmd::MakeNote { .. } | EditCmd::MakeEndnote { .. } | EditCmd::InsertTextAfter { .. } => false,
        // 본문과 본문 최상위 표의 칸에만 단다(`memo_make::holds`).
        EditCmd::AddMemo { .. } | EditCmd::SetMemo { .. } | EditCmd::DropMemo { .. } => false,
        // 각주의 번호 앞에는 걸지 않는다(`anchor::validate`).
        EditCmd::SetLink { .. } | EditCmd::AddBookmark { .. } | EditCmd::DropBookmark { .. } => zone != Zone::Endnote,
        // 글 자리가 아니라 쪽과 구역을 가리킨다.
        EditCmd::MakeZone { .. } | EditCmd::HideOnFirst { .. } => false,
        // 글상자 안의 그림과 표(글자처럼 놓은 것만). 그림의 자리와 캡션, 표의 배치는 바꾸지 않는다.
        EditCmd::InsertPicture { placement: Placement::Inline, .. }
        | EditCmd::SetPicture { dx: 0, dy: 0, placement: None | Some(Placement::Inline), .. }
        | EditCmd::ShapePicture { .. }
        | EditCmd::DeletePicture { .. }
        | EditCmd::TableCreate { .. }
        | EditCmd::TableInsertRow { .. }
        | EditCmd::TableInsertCol { .. }
        | EditCmd::TableDeleteRows { .. }
        | EditCmd::TableDeleteCols { .. }
        | EditCmd::TableMerge { .. }
        | EditCmd::TableSplit { .. }
        | EditCmd::TableMoveLine { .. }
        | EditCmd::TableFill { .. }
        | EditCmd::TableBorder { .. }
        | EditCmd::TableAlign { .. }
        | EditCmd::TablePad { .. }
        | EditCmd::TableRowHeight { .. }
        | EditCmd::TableEqualize { .. }
        | EditCmd::TablePaste { .. }
        | EditCmd::TableDelete { .. } => matches!(zone, Zone::Box | Zone::BoxCell),
        // 첫 판에서는 열지 않는다.
        EditCmd::ApplyStyle { .. }
        | EditCmd::SetBlockKind { .. }
        | EditCmd::InsertPicture { .. }
        | EditCmd::InsertBox { .. }
        | EditCmd::SetPicture { .. }
        | EditCmd::PictureCaption { .. }
        | EditCmd::SetBox { .. }
        | EditCmd::TableTitle { .. }
        | EditCmd::TablePasteNew { .. }
        | EditCmd::TableSet { .. }
        | EditCmd::TableCaption { .. }
        | EditCmd::TableMove { .. }
        | EditCmd::PageBreak { .. }
        | EditCmd::MakeToc { .. }
        | EditCmd::SetPageNumber { .. }
        | EditCmd::SetPage { .. } => false,
    }
}

/// 명령의 모든 자리가 그 명령을 받는 종류인가. 아니면 `ZONE_UNSUPPORTED`(없는 자리면 `BAD_POSITION`). 한 구역에 종류와 적용
/// 쪽이 같은 머리말·꼬리말이 둘 이상이면 앞엣것만 받는다(`zone_edit::is_first`). 지우기는 컨트롤을 바로 가리키므로 뒤엣것도 된다.
/// 각주와 미주에서 개체를 품은 문단을 손대는 명령도 받지 않는다(`touches_object`).
/// 그림·표를 가리키는 명령은 `edit::positions`가 칸 길을 떼고 품은 본문 문단만 주므로 그 길을 따로 본다.
pub(crate) fn check(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    let host = |r: &PicRef| TextPos { section: r.section, para: r.para, offset: 0, cell: r.cell.clone() };
    let target = picture::target_of(cmd).or_else(|| table::table_of(cmd)).map(host);
    let any = matches!(cmd, EditCmd::DropZone { .. });
    let drops = matches!(cmd, EditCmd::DropNote { .. } | EditCmd::DropEndnote { .. });
    for pos in edit::positions(cmd).iter().chain(target.as_ref()) {
        let (zone, paras) = locate(core, pos)?;
        if !allows(zone, cmd)
            || (!any && zone_edit::is_margin(core, pos) && !zone_edit::is_first(core, pos))
            || ((zone.is_footnote() || zone == Zone::Endnote) && !drops && touches_object(paras, cmd))
        {
            return Err(EngineError::zone_unsupported());
        }
    }
    Ok(())
}

/// 명령이 손대는 문단(합치기는 앞 문단도) 가운데 표·그림·글상자·수식·양식 개체를 품은 것이 있는가. rhwp가 그런 각주 문단의 줄을
/// 다시 재면 표가 화면에서 사라지고, 저장본도 똑같이 그려져 화면 견줌으로는 잡히지 않는다. 같은 각주의 다른 문단은 괜찮다. 미주도 같다.
fn touches_object(paras: &[Paragraph], cmd: &EditCmd) -> bool {
    let at = edit::positions(cmd);
    let leaves = || at.iter().filter_map(|p| p.cell.last()).map(|s| s.para as usize);
    let (Some(first), Some(last)) = (leaves().min(), leaves().max()) else { return false };
    let first = first.saturating_sub(usize::from(matches!(cmd, EditCmd::JoinWithPrevious { .. })));
    paras.iter().take(last + 1).skip(first).any(holds_object)
}

fn holds_object(p: &Paragraph) -> bool {
    let object = |c: &Control| {
        matches!(c, Control::Table(_) | Control::Picture(_) | Control::Shape(_) | Control::Equation(_) | Control::Form(_))
    };
    p.controls.iter().any(object)
}

/// 각주·미주 문단이고 개체를 품어 손대지 않는 자리인가(`touches_object`). 모양 물음이 잠겼다고 답하게 한다.
pub(crate) fn is_shut_note(core: &DocumentCore, pos: &TextPos) -> bool {
    let Ok((Zone::Footnote | Zone::CellFootnote | Zone::Endnote, paras)) = locate(core, pos) else { return false };
    pos.cell.last().and_then(|s| paras.get(s.para as usize)).is_some_and(holds_object)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{CellStep, ErrorCode};
    use crate::testkit::{zone_fixture, ZoneSpot};

    fn at(spot: ZoneSpot, core: &DocumentCore) -> TextPos {
        spot.find(core)
    }

    #[test]
    fn tells_the_kind_and_the_paragraphs() {
        for hwpx in [false, true] {
            let core = DocumentCore::from_bytes(&zone_fixture(hwpx)).unwrap();
            for (spot, zone, shown, text) in [
                (ZoneSpot::Body, Zone::Body, None, "표 앞 문단"),
                (ZoneSpot::Cell, Zone::Cell, None, "칸2"),
                (ZoneSpot::Header, Zone::Header, Some(CaretZone::Header), "머리말 글"),
                (ZoneSpot::Footer, Zone::Footer, Some(CaretZone::Footer), "꼬리말 글"),
                (ZoneSpot::Footnote, Zone::Footnote, Some(CaretZone::Footnote), "  각주 글"),
                (ZoneSpot::TableInHeader, Zone::HeaderCell, Some(CaretZone::Header), "칸1"),
                (ZoneSpot::NoteInCell, Zone::CellFootnote, Some(CaretZone::Footnote), "  각주 글"),
                (ZoneSpot::Endnote, Zone::Endnote, Some(CaretZone::Endnote), "  "),
            ] {
                let pos = at(spot, &core);
                assert_eq!(zone_of(&core, &pos), Ok(zone), "{spot:?} hwpx={hwpx}");
                assert_eq!(caret_zone(&core, &pos), shown, "{spot:?} hwpx={hwpx}");
                assert_eq!(paragraphs(&core, &pos).unwrap()[0].text, text, "{spot:?} hwpx={hwpx}");
            }
        }
    }

    #[test]
    fn the_floor_is_after_the_note_number() {
        for hwpx in [false, true] {
            let mut core = DocumentCore::from_bytes(&zone_fixture(hwpx)).unwrap();
            for (spot, want) in [(ZoneSpot::Body, 0), (ZoneSpot::Cell, 0), (ZoneSpot::Header, 0), (ZoneSpot::NoteInCell, 2), (ZoneSpot::Footnote, 2), (ZoneSpot::Endnote, 2)] {
                assert_eq!(floor(&core, &at(spot, &core)), want, "{spot:?} hwpx={hwpx}");
            }
            let note = at(ZoneSpot::Footnote, &core);
            let (p, c) = (note.para as usize, note.cell[0].control as usize);
            // (고침, 그 뒤의 글, 바닥): 번호 앞에 글, 띄우는 빈칸 없음, 번호뿐, 번호 없음.
            type Do = fn(&mut DocumentCore, usize, usize);
            let steps: [(Do, &str, u32); 4] = [
                (|d, p, c| drop(d.insert_text_in_footnote_native(0, p, c, 0, 0, "주 ")), "주   각주 글", 4),
                (|d, p, c| drop(d.delete_text_in_footnote_native(0, p, c, 0, 3, 1)), "주  각주 글", 3),
                (|d, p, c| drop(d.delete_text_in_footnote_native(0, p, c, 0, 3, 9)), "주  ", 3),
                (|d, p, c| drop(d.delete_text_in_footnote_native(0, p, c, 0, 0, 3)), "", 0),
            ];
            for (step, text, want) in steps {
                step(&mut core, p, c);
                assert_eq!((paragraphs(&core, &note).unwrap()[0].text.as_str(), floor(&core, &note)), (text, want), "hwpx={hwpx}");
            }
            core.split_paragraph_in_footnote_native(0, p, c, 0, 0, None).unwrap();
            assert_eq!(floor(&core, &TextPos { cell: vec![CellStep { para: 1, ..note.cell[0] }], ..note }), 0);
        }
    }

    #[test]
    fn a_place_that_is_not_there_is_a_bad_position() {
        let core = DocumentCore::from_bytes(&zone_fixture(false)).unwrap();
        let head = at(ZoneSpot::Header, &core);
        let step = head.cell[0];
        let with = |s: CellStep| TextPos { cell: vec![s], ..head.clone() };
        for pos in [
            TextPos { section: 9, ..head.clone() },
            TextPos { para: 99, ..head.clone() },
            with(CellStep { control: 99, ..step }),
            // 머리말에는 칸이 하나(0)뿐이다.
            with(CellStep { cell: 1, ..step }),
            // 구역 정의는 글 자리가 아니다.
            with(CellStep { control: 0, ..step }),
        ] {
            assert_eq!(zone_of(&core, &pos).unwrap_err().code, ErrorCode::BadPosition, "{pos:?}");
        }
    }
}
