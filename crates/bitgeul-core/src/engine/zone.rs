//! 머리말·꼬리말·각주의 글 자리(두 번째 바퀴 N5, docs/dev/M5-글자리-넓히기.md).
//!
//! `TextPos`에 새 칸을 더하지 않고 `cell`의 첫 걸음으로 적는다: `{control: 그 컨트롤 순번, cell: 0, para: 안쪽 문단}`.
//! 그래서 이 자리를 모르는 코드는 본문을 고치지 않고 "표가 아니다"로 거절한다. 이 파일이 자리의 종류를 답하고, 어떤 명령이
//! 되는지를 `allows` 한 곳에서 정한다. 모든 고침이 `edit::validate`의 첫 줄에서 `check`를 지난다.
//!
//! 머리말·꼬리말은 글과 모양 명령(`zone_edit.rs`), 커서·선택·이동·글·모양 물음(`caret/zone.rs`, `format_state.rs`)을 받는다.
//! 각주의 물음은 `BAD_POSITION`이다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::error::EngineError;
use super::{edit, picture, table, zone_edit};
use crate::protocol::{CaretZone, EditCmd, PicRef, TextPos};

/// 글 자리의 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Zone {
    Body,
    /// 표 칸(모든 깊이).
    Cell,
    Header,
    Footer,
    Footnote,
}

/// 자리의 종류와 그 자리가 든 문단 목록. 마지막 걸음의 문단이 있는지와 `offset`은 보지 않는다(부르는 쪽이 본다).
/// 없는 구역·문단·컨트롤·칸이거나 글 자리가 아닌 컨트롤(그림·글상자 따위)이면 `BAD_POSITION`, 받지 않는 자리(미주, 머리말·각주
/// 안의 표, 칸 안의 각주)면 `ZONE_UNSUPPORTED`.
fn locate<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<(Zone, &'a [Paragraph]), EngineError> {
    let bad = EngineError::bad_position;
    let mut paras = core.document().sections.get(pos.section as usize).ok_or_else(bad)?.paragraphs.as_slice();
    let mut at = pos.para;
    let mut zone = Zone::Body;
    for (i, step) in pos.cell.iter().enumerate() {
        let control = paras.get(at as usize).and_then(|p| p.controls.get(step.control as usize)).ok_or_else(bad)?;
        let (kind, inner) = match control {
            Control::Table(t) => {
                paras = &t.cells.get(step.cell as usize).ok_or_else(bad)?.paragraphs;
                at = step.para;
                zone = Zone::Cell;
                continue;
            }
            Control::Header(h) => (Zone::Header, &h.paragraphs),
            Control::Footer(f) => (Zone::Footer, &f.paragraphs),
            Control::Footnote(n) => (Zone::Footnote, &n.paragraphs),
            Control::Endnote(_) => return Err(EngineError::zone_unsupported()),
            _ => return Err(bad()),
        };
        // 이 자리는 본문 문단에 바로 붙은 컨트롤의 글이고, 그 안으로 더 들어가지 않는다.
        if i > 0 || pos.cell.len() > 1 {
            return Err(EngineError::zone_unsupported());
        }
        if step.cell != 0 {
            return Err(bad());
        }
        return Ok((kind, inner));
    }
    Ok((zone, paras))
}

/// 글 자리의 종류. 오류는 `locate`와 같다.
pub(crate) fn zone_of(core: &DocumentCore, pos: &TextPos) -> Result<Zone, EngineError> {
    locate(core, pos).map(|(zone, _)| zone)
}

/// 그 자리가 든 문단 목록(본문이면 구역의 문단들). 마지막 걸음의 문단이 있는지는 부르는 쪽이 본다.
pub(crate) fn paragraphs<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<&'a [Paragraph], EngineError> {
    locate(core, pos).map(|(_, paras)| paras)
}

/// 화면에 알릴 자리 종류(`Caret.zone`). 본문과 표 칸, 없는 자리면 `None`.
pub(crate) fn caret_zone(core: &DocumentCore, pos: &TextPos) -> Option<CaretZone> {
    match zone_of(core, pos).ok()? {
        Zone::Body | Zone::Cell => None,
        Zone::Header => Some(CaretZone::Header),
        Zone::Footer => Some(CaretZone::Footer),
        Zone::Footnote => Some(CaretZone::Footnote),
    }
}

/// 이 종류의 자리에서 되는 명령인가. 새 명령이 생기면 아래 `match`가 컴파일되지 않아 여기서 정하게 된다.
#[deny(clippy::wildcard_enum_match_arm)]
pub(crate) fn allows(zone: Zone, cmd: &EditCmd) -> bool {
    // 본문과 표 칸은 지금처럼 명령마다의 검사가 가른다.
    if matches!(zone, Zone::Body | Zone::Cell) {
        return true;
    }
    match cmd {
        // 글 고치기: 머리말·꼬리말만 열었다. 각주는 N6에서 연다.
        EditCmd::InsertText { .. }
        | EditCmd::DeleteRange { .. }
        | EditCmd::ReplaceRange { .. }
        | EditCmd::SplitParagraph { .. }
        | EditCmd::JoinWithPrevious { .. }
        // 글자·문단 모양(⑤). 저장 검증이 안쪽 모양까지 견준다(`preserve::note_format_walk`).
        | EditCmd::FormatChars { .. }
        | EditCmd::FormatParas { .. }
        // 쪽 번호 필드, 지우기, 홀짝(④).
        | EditCmd::InsertZoneField { .. }
        | EditCmd::DropZone { .. }
        | EditCmd::SplitOddEven { .. } => matches!(zone, Zone::Header | Zone::Footer),
        // 글 자리가 아니라 쪽과 구역을 가리킨다.
        EditCmd::MakeZone { .. } | EditCmd::HideOnFirst { .. } => false,
        // 첫 판에서는 열지 않는다.
        EditCmd::ApplyStyle { .. }
        | EditCmd::SetBlockKind { .. }
        | EditCmd::InsertPicture { .. }
        | EditCmd::SetPicture { .. }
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
        | EditCmd::TableDelete { .. }
        | EditCmd::PageBreak { .. }
        | EditCmd::SetPageNumber { .. }
        | EditCmd::SetPage { .. } => false,
    }
}

/// 명령의 모든 자리가 그 명령을 받는 종류인가. 아니면 `ZONE_UNSUPPORTED`(없는 자리면 `BAD_POSITION`). 한 구역에 종류와 적용
/// 쪽이 같은 머리말·꼬리말이 둘 이상이면 앞엣것만 받는다(`zone_edit::is_first`). 지우기는 컨트롤을 바로 가리키므로 뒤엣것도 된다.
/// 그림·표를 가리키는 명령은 `edit::positions`가 칸 길을 떼고 품은 본문 문단만 주므로 그 길을 따로 본다.
pub(crate) fn check(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError> {
    let host = |r: &PicRef| TextPos { section: r.section, para: r.para, offset: 0, cell: r.cell.clone() };
    let target = picture::target_of(cmd).or_else(|| table::table_of(cmd)).map(host);
    let any = matches!(cmd, EditCmd::DropZone { .. });
    for pos in edit::positions(cmd).iter().chain(target.as_ref()) {
        let zone = zone_of(core, pos)?;
        if !allows(zone, cmd) || (!any && matches!(zone, Zone::Header | Zone::Footer) && !zone_edit::is_first(core, pos)) {
            return Err(EngineError::zone_unsupported());
        }
    }
    Ok(())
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
            ] {
                let pos = at(spot, &core);
                assert_eq!(zone_of(&core, &pos), Ok(zone), "{spot:?} hwpx={hwpx}");
                assert_eq!(caret_zone(&core, &pos), shown, "{spot:?} hwpx={hwpx}");
                assert_eq!(paragraphs(&core, &pos).unwrap()[0].text, text, "{spot:?} hwpx={hwpx}");
            }
            for spot in [ZoneSpot::Endnote, ZoneSpot::TableInHeader, ZoneSpot::NoteInCell] {
                let pos = at(spot, &core);
                assert_eq!(zone_of(&core, &pos).unwrap_err().code, ErrorCode::ZoneUnsupported, "{spot:?} hwpx={hwpx}");
                assert_eq!(caret_zone(&core, &pos), None, "{spot:?} hwpx={hwpx}");
            }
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
