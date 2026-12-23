//! 커서를 지키는 묶음(모두 바꾸기, `EditArgs.caret`): 화면의 커서가 문서 여기저기를 고친 뒤와 되돌린 뒤에 있을 자리.
//!
//! 묶음의 결과 커서가 마지막에 고친 곳이면, 머리말이 끝에 고쳐졌을 때 커서가 머리말로 들어가 다음 글자가 모든 쪽에 찍힌다.
//! `ReplaceRange`는 문단을 늘리거나 줄이지 않으므로 커서가 든 문단의 고침만 센다.

use crate::protocol::{CaretSpot, EditCmd, TextPos};

/// `spot`이 `cmds`를 차례로 한 뒤 있을 자리. `back`이면 `cmds`를 차례로 되돌린 뒤의 자리다(끝 명령부터 준다).
pub(crate) fn follow<'c>(spot: &CaretSpot, cmds: impl Iterator<Item = &'c EditCmd>, back: bool) -> CaretSpot {
    let mut to = spot.clone();
    for cmd in cmds {
        if let EditCmd::ReplaceRange { start, end, text, .. } = cmd {
            let (old, new) = (end.offset.saturating_sub(start.offset), text.chars().count() as u32);
            step(&mut to.pos, start, if back { (new, old) } else { (old, new) });
        }
    }
    to
}

/// `at`부터 `was`글자가 `now`글자로 바뀌었다. 바뀐 글의 끝부터는 그만큼 밀리고, 안에 있었으면 그 안에 남는다.
fn step(pos: &mut TextPos, at: &TextPos, (was, now): (u32, u32)) {
    if (pos.section, pos.para, &pos.cell) != (at.section, at.para, &at.cell) || pos.offset <= at.offset {
        return;
    }
    let inside = pos.offset - at.offset;
    pos.offset = at.offset + if inside >= was { inside - was + now } else { inside.min(now) };
}
