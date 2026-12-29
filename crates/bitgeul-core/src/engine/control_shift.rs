//! 쪽 컨트롤(쪽 번호 위치, 머리말·꼬리말, 감추기, 새 번호)이 문단에 끼거나 빠지며, 또는 메모를 달거나 메모가 걸린 글을 빈 글로 바꿔
//! 같은 문단의 컨트롤 순번을 민 것(`EditResult.shifts`).
//!
//! 화면은 표·그림·각주와 그 안의 글 자리를 순번으로 가리킨다. 쪽 컨트롤은 구역 첫 문단의 맨 앞에 놓이므로, 그 문단에 달린 표의 순번이
//! 하나씩 밀리고 화면이 쥔 자리는 옆의 표를 가리키게 된다. 명령마다 어디에 놓고 무엇을 지웠는지 따로 적지 않고, 고치기 앞뒤의
//! 문단마다 컨트롤의 차례를 견줘 셈한다. 그래서 실행·되돌리기·다시 하기가 한 길이다.

use std::collections::HashMap;
use std::mem::{discriminant, Discriminant};

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::{edit, zone, zone_make};
use crate::protocol::{CellStep, ControlShift, EditCmd, PicRef};

/// 컨트롤 하나: 종류와, 머리말·꼬리말이면 제 번호(홀짝을 합치면 둘 가운데 어느 것이 남았는지 번호로 안다).
type Key = (Discriminant<Control>, Option<[u8; 4]>);

/// 문단까지의 길: 최상위 문단과 (그 문단의 몇째 표나 글상자, 칸, 칸 문단)들. 순번이 아니라 같은 종류 가운데 몇째인지로 세어 쪽
/// 컨트롤이나 메모가 끼어도 같다.
type Path = (usize, Vec<(Discriminant<Control>, usize, usize, usize)>);

/// 구역들의 문단마다 컨트롤의 차례(컨트롤이 있는 문단만).
pub(crate) struct Controls {
    sections: Vec<(u32, HashMap<Path, Vec<Key>>)>,
}

/// 컨트롤을 넣거나 뺄 수 있는데 화면이 명령만으로는 그 자리를 모르는 것인가. 저마다 구역 하나만 건드린다.
fn may_shift(cmd: &EditCmd) -> bool {
    match cmd {
        EditCmd::SetPageNumber { .. } | EditCmd::AddMemo { .. } | EditCmd::DropMemo { .. } => true,
        EditCmd::SetLink { .. } | EditCmd::AddBookmark { .. } | EditCmd::DropBookmark { .. } => true,
        EditCmd::ReplaceRange { text, .. } => text.is_empty(),
        _ => zone_make::is_arrange(cmd),
    }
}

/// 이 명령들이 컨트롤을 넣거나 뺄 수 있는 구역들의 지금 차례. 그런 명령이 없으면 비었다.
pub(crate) fn before<'a>(core: &DocumentCore, cmds: impl Iterator<Item = &'a EditCmd>) -> Controls {
    let mut at: Vec<u32> = cmds.filter(|c| may_shift(c)).map(|c| edit::start_pos(c).section).collect();
    at.sort_unstable();
    at.dedup();
    Controls { sections: at.into_iter().map(|s| (s, order(core, s))).collect() }
}

fn key(c: &Control) -> Key {
    let id = match c {
        Control::Header(h) => h.raw_ctrl_extra.first_chunk::<4>(),
        Control::Footer(f) => f.raw_ctrl_extra.first_chunk::<4>(),
        _ => None,
    };
    (discriminant(c), id.copied())
}

/// 컨트롤이 품은 문단 목록들: 표의 칸들, 글상자 하나. 각주와 머리말·꼬리말은 그 안에 다시 순번으로 가리키는 것을 두지 않는다.
fn lists(c: &Control) -> Vec<&[Paragraph]> {
    match c {
        Control::Table(t) => t.cells.iter().map(|cell| cell.paragraphs.as_slice()).collect(),
        Control::Shape(s) => zone::box_of(s, 0).map(|b| b.paragraphs.as_slice()).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// 구역의 모든 문단(표 칸과 글상자 안까지)을 바깥 것부터 `f(길, 순번으로 적은 자리, 문단)`로 훑는다.
fn walk(core: &DocumentCore, section: u32, f: &mut dyn FnMut(&Path, &PicRef, &Paragraph)) {
    fn go(p: &Paragraph, path: &mut Path, at: &mut PicRef, f: &mut dyn FnMut(&Path, &PicRef, &Paragraph)) {
        f(path, at, p);
        for (i, c) in p.controls.iter().enumerate() {
            let kind = discriminant(c);
            let nth = p.controls[..i].iter().filter(|b| discriminant(*b) == kind).count();
            for (k, paras) in lists(c).into_iter().enumerate() {
                for (q, inner) in paras.iter().enumerate() {
                    path.1.push((kind, nth, k, q));
                    at.cell.push(CellStep { control: i as u32, cell: k as u32, para: q as u32 });
                    go(inner, path, at, f);
                    at.cell.pop();
                    path.1.pop();
                }
            }
        }
    }
    let Some(s) = core.document().sections.get(section as usize) else { return };
    for (i, p) in s.paragraphs.iter().enumerate() {
        go(p, &mut (i, vec![]), &mut PicRef { section, para: i as u32, cell: vec![], control: 0 }, f);
    }
}

/// 구역의 문단마다 컨트롤의 차례.
fn order(core: &DocumentCore, section: u32) -> HashMap<Path, Vec<Key>> {
    let mut paras = HashMap::new();
    walk(core, section, &mut |path, _, p| {
        if !p.controls.is_empty() {
            paras.insert(path.clone(), p.controls.iter().map(key).collect());
        }
    });
    paras
}

impl Controls {
    pub(crate) fn of(core: &DocumentCore, section: u32) -> Self {
        Controls { sections: vec![(section, order(core, section))] }
    }

    /// 이때부터 지금까지 민 것(차례대로 맞춘다). 바깥 문단의 것이 먼저이고, 자리는 앞엣것까지 맞춘 뒤의 순번이다.
    pub(crate) fn shifts(&self, core: &DocumentCore) -> Vec<ControlShift> {
        let mut out = Vec::new();
        for (section, paras) in &self.sections {
            walk(core, *section, &mut |path, at, p| {
                let was = paras.get(path).map_or(&[][..], Vec::as_slice);
                let now: Vec<Key> = p.controls.iter().map(key).collect();
                out.extend(moved(was, &now).into_iter().map(|(control, delta)| ControlShift {
                    at: PicRef { control: control as u32, ..at.clone() },
                    delta,
                }));
            });
        }
        out
    }
}

/// 차례 `was`를 `now`로 만드는 빼기(뒤에서부터)와 끼우기(앞에서부터). 남는 것은 무게가 가장 큰 공통 차례로 고른다: 표·그림처럼 늘
/// 남는 것이 먼저, 그다음이 화면이 그 안을 가리키는 머리말·꼬리말이다.
fn moved(was: &[Key], now: &[Key]) -> Vec<(usize, i8)> {
    if was == now {
        return Vec::new();
    }
    let front = was.iter().zip(now).take_while(|(a, b)| a == b).count();
    let back = was[front..].iter().rev().zip(now[front..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&was[front..was.len() - back], &now[front..now.len() - back]);
    // 쪽 컨트롤 하나를 넣거나 뺄 때는 늘 이 길이다.
    if a.is_empty() || b.is_empty() {
        let gone = (0..a.len()).rev().map(|i| (front + i, -1));
        return gone.chain((0..b.len()).map(|j| (front + j, 1))).collect();
    }
    let page = |c: &Key| {
        let of = |c: Control| discriminant(&c);
        [of(Control::PageNumberPos(Default::default())), of(Control::PageHide(Default::default())), of(Control::NewNumber(Default::default()))]
            .contains(&c.0)
    };
    let weight = |c: &Key| match c {
        (_, Some(_)) => 1u64 << 16,
        c if page(c) => 1,
        _ => 1 << 32,
    };
    // `best[i][j]`: `a[i..]`와 `b[j..]`에서 함께 남길 수 있는 무게.
    let mut best = vec![vec![0u64; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let keep = if a[i] == b[j] { best[i + 1][j + 1] + weight(&a[i]) } else { 0 };
            best[i][j] = keep.max(best[i + 1][j]).max(best[i][j + 1]);
        }
    }
    let (mut i, mut j, mut gone, mut come) = (0, 0, Vec::new(), Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] && best[i][j] == best[i + 1][j + 1] + weight(&a[i]) {
            (i, j) = (i + 1, j + 1);
        } else if j == b.len() || (i < a.len() && best[i + 1][j] >= best[i][j + 1]) {
            gone.push((front + i, -1));
            i += 1;
        } else {
            come.push((front + j, 1));
            j += 1;
        }
    }
    gone.into_iter().rev().chain(come).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rhwp::model::header_footer::Header;

    fn header(id: u8) -> Control {
        Control::Header(Box::new(Header { raw_ctrl_extra: vec![id, 0, 0, 0], ..Default::default() }))
    }

    fn keys(all: &[Control]) -> Vec<Key> {
        all.iter().map(key).collect()
    }

    #[test]
    fn the_kept_ones_are_chosen_by_what_the_screen_points_at() {
        let number = || Control::PageNumberPos(Default::default());
        let table = || Control::Table(Default::default());
        // 새 쪽 번호를 머리말 앞에 놓고 뒤의 것을 지웠다: 머리말이 남는다.
        assert_eq!(moved(&keys(&[header(1), number(), table()]), &keys(&[number(), header(1), table()])), [(1, -1), (0, 1)]);
        // 거꾸로도 같다.
        assert_eq!(moved(&keys(&[number(), header(1)]), &keys(&[header(1), number()])), [(0, -1), (1, 1)]);
        // 홀짝을 합쳤다: 번호가 다른 앞의 것이 빠졌다.
        assert_eq!(moved(&keys(&[header(1), header(2), table()]), &keys(&[header(2), table()])), [(0, -1)]);
        // 둘을 뺄 때는 뒤에서부터, 넣을 때는 앞에서부터.
        assert_eq!(moved(&keys(&[header(1), header(2), table()]), &keys(&[table()])), [(1, -1), (0, -1)]);
        assert_eq!(moved(&keys(&[table()]), &keys(&[header(1), header(2), table()])), [(0, 1), (1, 1)]);
        assert_eq!(moved(&keys(&[table(), number()]), &keys(&[table(), number()])), []);
    }
}
