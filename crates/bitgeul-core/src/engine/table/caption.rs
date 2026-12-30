//! 표의 캡션 달기·고치기·없애기(`TableCaption`). 글과 번호의 규칙은 `engine/caption.rs`에 있다.

use rhwp::DocumentCore;
use serde_json::json;

use super::paint::unchanged;
use super::{bad_args, model, model_mut, resolve, rhwp_refused, run_as, TableAt};
use crate::engine::caption::{self, GAP, WIDTH};
use crate::engine::edit::Applied;
use crate::engine::error::EngineError;
use crate::engine::journal::EditJournal;
use crate::protocol::{CaptionSet, CaptionSide, CellRange, CellSel, EditCmd, TableRef};

pub(super) fn precheck(table: &TableRef, set: Option<&CaptionSet>) -> Result<(), EngineError> {
    // rhwp는 칸 안의 표에 캡션을 달지 못한다.
    if !table.cell.is_empty() {
        return Err(bad_args("칸 안 표의 캡션"));
    }
    caption::precheck(set)
}

/// rhwp의 표 속성 JSON이 쓰는 번호.
fn code(side: CaptionSide) -> u8 {
    match side {
        CaptionSide::Left => 0,
        CaptionSide::Right => 1,
        CaptionSide::Top => 2,
        CaptionSide::Bottom => 3,
    }
}

pub(super) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    table: &TableRef,
    set: Option<&CaptionSet>,
) -> Result<(Applied, Option<CellSel>), EngineError> {
    let at = resolve(core, table)?;
    let now = caption::info_of(model(core, table)?.caption.as_ref());
    let want = match set {
        Some(set) => caption::plan(now.as_ref(), set, CaptionSide::Top)?,
        None => None,
    };
    if want.is_none() && (set.is_some() || now.is_none()) {
        return Ok((unchanged(table, &at.grid, &CellRange { top: 0, left: 0, bottom: 0, right: 0 }), None));
    }
    let look = caption::look(core);
    let op = |core: &mut DocumentCore, at: &TableAt| {
        let set_props = |core: &mut DocumentCore, props: serde_json::Value| {
            core.set_table_properties_native(at.section as usize, at.para as usize, at.control(), &props.to_string())
                .map(drop)
                .map_err(rhwp_refused("표의 캡션"))
        };
        let Some(want) = want else { return set_props(core, json!({ "hasCaption": false })) };
        if now.is_none() {
            set_props(core, json!({ "hasCaption": true, "captionSpacing": GAP, "captionWidth": WIDTH }))?;
        }
        let caption = model_mut(core, table)?.caption.as_mut().ok_or_else(|| EngineError::edit_failed("표의 캡션이 없음"))?;
        caption::write(look, caption, &want.text, now.is_none())?;
        // 자리를 주면 같은 값이어도 rhwp가 캡션의 줄과 표가 놓인 줄을 다시 잰다.
        set_props(core, json!({ "captionDirection": code(want.side) }))
    };
    Ok((run_as(core, journal, cmd, table, true, op, |_| (0, 0))?, None))
}
