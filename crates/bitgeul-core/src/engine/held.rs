//! 커서를 지키는 묶음(모두 바꾸기, `EditArgs.caret`): 화면의 커서가 문서 여기저기를 고친 뒤와 되돌린 뒤에 있을 자리.
//!
//! 묶음의 결과 커서가 마지막에 고친 곳이면, 머리말이 끝에 고쳐졌을 때 커서가 머리말로 들어가 다음 글자가 모든 쪽에 찍힌다.
//! `ReplaceRange`는 문단을 늘리거나 줄이지 않으므로 커서가 든 문단의 고침만 센다. 메모가 걸린 글이 사라지면 메모도 빠져 같은 문단의 뒤에
//! 달린 표·각주의 순번이 당겨지므로, 그 안에 선 커서의 길도 옮긴다(`control_shift.rs`). 묶음의 명령은 문서 뒤에서부터 오고(안에 달린
//! 것이 품은 문단의 글보다 먼저다) 자리는 모두 고치기 전의 것이다. 그래서 앞으로 갈 때는 글자 자리를 먼저, 되돌릴 때는 순번을 먼저
//! 옮긴다.

use crate::protocol::{CaretSpot, ControlShift, EditCmd, PicRef, TextPos};

/// `spot`이 `cmds`를 차례로 한 뒤 있을 자리. `back`이면 `cmds`를 차례로 되돌린 뒤의 자리다(끝 명령부터 준다).
/// `shifts`는 그 일이 민 컨트롤 순번이다.
pub(crate) fn follow<'c>(spot: &CaretSpot, cmds: impl Iterator<Item = &'c EditCmd>, shifts: &[ControlShift], back: bool) -> CaretSpot {
    let mut to = spot.clone();
    if back {
        shifts.iter().for_each(|s| slide(&mut to, s));
    }
    for cmd in cmds {
        if let EditCmd::ReplaceRange { start, end, text, .. } = cmd {
            let (old, new) = (end.offset.saturating_sub(start.offset), text.chars().count() as u32);
            step(&mut to.pos, start, if back { (new, old) } else { (old, new) });
        }
    }
    if !back {
        shifts.iter().for_each(|s| slide(&mut to, s));
    }
    to
}

/// 커서의 길이 그 문단에 달린 것을 지나거나 각주 번호 뒤에 서 있으면 순번을 옮긴다. 화면의 셈(`follow.ts`)과 같다. 빠진 것 안에 있었으면
/// 그대로 둔다(부르는 쪽이 없는 자리로 알아본다).
fn slide(spot: &mut CaretSpot, ControlShift { at, delta }: &ControlShift) {
    let PicRef { section, para, cell, control } = at;
    let depth = cell.len();
    if (spot.pos.section, spot.pos.para) != (*section, *para) || !spot.pos.cell.starts_with(cell) {
        return;
    }
    let n = if spot.pos.cell.len() == depth { spot.after.as_mut() } else { spot.pos.cell.get_mut(depth).map(|s| &mut s.control) };
    if let Some(n) = n {
        match delta {
            1.. if *n >= *control => *n += 1,
            ..=-1 if *n > *control => *n -= 1,
            _ => {}
        }
    }
}

/// `at`부터 `was`글자가 `now`글자로 바뀌었다. 바뀐 글의 끝부터는 그만큼 밀리고, 안에 있었으면 그 안에 남는다.
fn step(pos: &mut TextPos, at: &TextPos, (was, now): (u32, u32)) {
    if (pos.section, pos.para, &pos.cell) != (at.section, at.para, &at.cell) || pos.offset <= at.offset {
        return;
    }
    let inside = pos.offset - at.offset;
    pos.offset = at.offset + if inside >= was { inside - was + now } else { inside.min(now) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::CellStep;

    fn at(offset: u32, cell: &[(u32, u32, u32)]) -> TextPos {
        TextPos { section: 0, para: 4, offset, cell: cell.iter().map(|&(control, cell, para)| CellStep { control, cell, para }).collect() }
    }

    /// 칸 문단에서 메모가 빠지면 그 뒤에 달린 표의 칸에 선 커서의 길이 한 걸음만 옮는다. 되돌리면 처음 자리다.
    #[test]
    fn only_the_step_under_the_memo_moves() {
        let gone = |control, delta| ControlShift { at: PicRef { section: 0, para: 4, cell: at(0, &[(2, 1, 3)]).cell, control }, delta };
        let erase = EditCmd::ReplaceRange { start: at(1, &[(2, 1, 3)]), end: at(3, &[(2, 1, 3)]), text: String::new(), expect: "낱말".into() };
        let spot = |pos, after| CaretSpot { pos, after };
        for (from, to) in [
            (spot(at(5, &[(2, 1, 3), (2, 0, 1)]), None), spot(at(5, &[(2, 1, 3), (1, 0, 1)]), None)),
            (spot(at(5, &[(2, 1, 3), (0, 0, 1)]), None), spot(at(5, &[(2, 1, 3), (0, 0, 1)]), None)),
            (spot(at(5, &[(2, 1, 2), (2, 0, 1)]), None), spot(at(5, &[(2, 1, 2), (2, 0, 1)]), None)),
            (spot(at(5, &[(2, 1, 3)]), Some(2)), spot(at(3, &[(2, 1, 3)]), Some(1))),
            (spot(at(5, &[]), Some(2)), spot(at(5, &[]), Some(2))),
        ] {
            assert_eq!(follow(&from, std::iter::once(&erase), &[gone(1, -1)], false), to);
            assert_eq!(follow(&to, std::iter::once(&erase), &[gone(1, 1)], true), from);
        }
    }
}
