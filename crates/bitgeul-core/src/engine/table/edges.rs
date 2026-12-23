//! 칸과 칸 사이의 선을 누가 긋는가. 한 자리의 선은 맞닿은 두 칸의 변과 셀 영역의 바깥 변이 함께 정한다.
//!
//! 칸의 변에는 값이 하나뿐이라, 고른 칸보다 길게 걸친 이웃(합친 칸)의 변을 바꾸면 고르지 않은 줄의 선까지 바뀐다.
//! 여기서는 보일 선을 자리(격자의 한 토막)마다 정하고, 그대로 보이게 하는 변의 값을 찾는다.
//! - 고른 칸의 변은 새 선이다.
//! - 이웃의 변이 가로막으면: 그 변의 자리가 모두 한 선이면 그 선으로, 아니면 '없음'으로 하고 맞은편 칸들이 제 선을 긋는다.
//! - 셀 영역의 변은 칸의 선을 덮는다. 새 선이 가려지면 그 변을 '없음'으로 하고, 영역이 긋던 선은 고르지 않은 칸의 변으로 옮긴다.
//! - 칸 사이에 간격이 있는 표는 칸마다 제 네 변을 따로 긋는다. 맞닿은 변이 없으므로 이웃의 변은 건드리지 않는다.
//!
//! 표를 한 장으로 보고 푼다. rhwp는 쪽마다 그 쪽에 든 칸과 영역의 변만으로 맨 윗선과 아랫선을 긋는데, 쪽이 나뉘는 자리는 조판이 정하고
//! 바뀔 수 있어 변의 값에 담지 않는다.

use std::collections::{BTreeMap, BTreeSet};

use rhwp::model::table::Table;

use super::grid::GridCell;
use super::paint::Side;

/// 격자의 한 토막: 누운 선인가, 몇째 금인가, 그 금에서 몇째 칸(줄)인가, 그리고 누구의 것인가.
/// 맞닿은 두 칸이 함께 쓰는 토막은 0이고, 칸 사이에 간격이 있는 표에서는 칸마다(순번 + 1) 제 토막이 있다.
type Bit = (bool, u16, u16, usize);
/// 왼, 오른, 위, 아래.
pub(super) type Sides = [Side; 4];

/// 칸 하나나 셀 영역 하나의 네 변이 지나는 토막.
fn bits([top, left, bottom, right]: [u16; 4], owner: usize) -> [Vec<Bit>; 4] {
    let down = |line: u16| (top..bottom).map(|r| (false, line, r, owner)).collect();
    let across = |line: u16| (left..right).map(|c| (true, line, c, owner)).collect();
    [down(left), down(right), across(top), across(bottom)]
}

/// 표의 선. 칸 순번은 `Table::cells`, 영역 순번은 `Table::zones`의 것이다.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Lines {
    pub cells: Vec<Sides>,
    pub zones: Vec<Sides>,
}

pub(super) struct Edges {
    cells: Vec<[Vec<Bit>; 4]>,
    zones: Vec<[Vec<Bit>; 4]>,
    /// 토막마다 맞닿은 (칸, 변). 앞은 왼쪽이나 위 칸, 뒤는 오른쪽이나 아래 칸.
    owners: BTreeMap<Bit, [Option<(usize, usize)>; 2]>,
}

/// 굵기 번호가 같은 두 선에서 앞서는 종류(rhwp `merge_border`와 같다).
fn rank(kind: u8) -> u8 {
    match kind {
        11 => 4,
        8..=10 => 3,
        12 | 13 => 2,
        _ => 1,
    }
}

/// 맞닿은 두 변에서 보이는 선: 굵은 쪽, 굵기와 종류가 같으면 오른쪽·아래 칸의 것.
/// 종류만 다르면 앞서는 종류, 그것도 같으면 먼저 그려지는(순번이 작은) 칸의 것이다.
fn seen(first: Side, second: Side, first_is_drawn_first: bool) -> Side {
    match (first.kind, second.kind) {
        (0, _) => second,
        (_, 0) => first,
        _ if first.width != second.width => if first.width > second.width { first } else { second },
        (a, b) if a == b => second,
        (a, b) if rank(a) != rank(b) => if rank(a) > rank(b) { first } else { second },
        _ => if first_is_drawn_first { first } else { second },
    }
}

impl Edges {
    pub fn new(table: &Table, grid: &[GridCell]) -> Edges {
        let (rows, cols, apart) = (table.row_count, table.col_count, table.cell_spacing > 0);
        let rect = |g: &GridCell| [g.row, g.col, g.row.saturating_add(g.row_span).min(rows), g.col.saturating_add(g.col_span).min(cols)];
        let mut cells = vec![<[Vec<Bit>; 4]>::default(); table.cells.len()];
        let mut owners: BTreeMap<Bit, [Option<(usize, usize)>; 2]> = BTreeMap::new();
        for g in grid {
            let sides = bits(rect(g), if apart { g.idx + 1 } else { 0 });
            for (i, side) in sides.iter().enumerate() {
                // 칸의 왼·위 변에서 이 칸은 뒤(오른쪽·아래) 칸이다.
                let slot = usize::from(i % 2 == 0);
                side.iter().for_each(|b| owners.entry(*b).or_default()[slot] = Some((g.idx, i)));
            }
            cells[g.idx] = sides;
        }
        // 영역의 끝 주소는 칸 주소다. 그 칸이 합친 칸이면 걸친 끝까지가 영역이다.
        let zone = |z: &rhwp::model::table::TableZone| {
            let end = table.cells.iter().find(|c| (c.row, c.col) == (z.end_row, z.end_col));
            let (h, w) = end.map_or((1, 1), |c| (c.row_span.max(1), c.col_span.max(1)));
            let all = [z.start_row, z.start_col, z.end_row.saturating_add(h).min(rows), z.end_col.saturating_add(w).min(cols)];
            if !apart {
                return bits(all, 0);
            }
            // 간격이 있으면 영역에 통째로 든 칸들의 바깥 변이 영역의 변이다.
            let mut out = <[Vec<Bit>; 4]>::default();
            let inside = |c: &[u16; 4]| c[0] >= all[0] && c[1] >= all[1] && c[2] <= all[2] && c[3] <= all[3];
            for (g, c) in grid.iter().map(|g| (g, rect(g))).filter(|(_, c)| inside(c)) {
                for (i, k) in [1, 3, 0, 2].into_iter().enumerate() {
                    if c[k] == all[k] {
                        out[i].extend(&cells[g.idx][i]);
                    }
                }
            }
            out
        };
        let zones = table.zones.iter().map(zone).collect();
        Edges { cells, zones, owners }
    }

    /// 토막 `bit`를 덮은 영역의 변(영역, 변). 뒤의 영역이 앞의 것을 덮고, '없음'은 덮지 않는다.
    fn cover(&self, lines: &Lines, bit: Bit) -> Option<(usize, usize)> {
        let sides = (0..self.zones.len()).rev().flat_map(|z| (0..4).rev().map(move |i| (z, i)));
        sides.into_iter().find(|(z, i)| lines.zones[*z][*i].kind != 0 && self.zones[*z][*i].contains(&bit))
    }

    /// 토막 `bit`에 보이는 선.
    fn shown(&self, lines: &Lines, bit: Bit) -> Side {
        if let Some((z, i)) = self.cover(lines, bit) {
            return lines.zones[z][i];
        }
        let [first, second] = self.owners.get(&bit).copied().unwrap_or_default();
        let side = |at: Option<(usize, usize)>| at.map_or(Side::NONE, |(c, i)| lines.cells[c][i]);
        seen(side(first), side(second), first.map(|x| x.0) < second.map(|x| x.0))
    }

    /// `want`(칸, 변, 새 선)만 바뀌어 보이고 나머지 선은 그대로 보이게 하는 변의 값. 그런 값이 없으면 None.
    pub fn plan(&self, now: &Lines, want: &[(usize, usize, Side)]) -> Option<Lines> {
        let mut show: BTreeMap<Bit, Side> = self.owners.keys().map(|b| (*b, self.shown(now, *b))).collect();
        let mut fresh = BTreeSet::new();
        let mut out = now.clone();
        for (cell, side, line) in want {
            out.cells[*cell][*side] = *line;
            for bit in &self.cells[*cell][*side] {
                show.insert(*bit, *line);
                fresh.insert(*bit);
            }
        }
        let chosen: BTreeSet<(usize, usize)> = want.iter().map(|(c, i, _)| (*c, *i)).collect();
        for (bits, sides) in self.zones.iter().zip(&mut out.zones) {
            for (bits, side) in bits.iter().zip(sides) {
                if side.kind != 0 && bits.iter().any(|b| fresh.contains(b) && show.get(b) != Some(side)) {
                    *side = Side::NONE;
                }
            }
        }
        // 고른 칸의 변만 맞닿은 이웃의 변은 같은 선으로 맞춘다(굵은 쪽이 보이므로 이웃에 다른 선을 남기지 않는다).
        let even = |(cell, side): (usize, usize)| {
            let mut lines = self.cells[cell][side].iter().map(|b| show[b]);
            lines.next().filter(|first| lines.all(|l| l == *first))
        };
        let near = |bit: &Bit| self.owners[bit].into_iter().flatten().filter(|o| !chosen.contains(o)).collect::<Vec<_>>();
        for owner in fresh.iter().flat_map(near) {
            if self.cells[owner.0][owner.1].iter().all(|b| fresh.contains(b)) {
                if let Some(line) = even(owner) {
                    out.cells[owner.0][owner.1] = line;
                }
            }
        }
        // 다르게 보이는 토막마다 그 양쪽 변을 고친다. 고친 변이 다른 토막을 바꾸면 그 토막을 다시 본다.
        // 위의 영역이 비켜서 드러난 아래 영역의 변도 비운다. 그 변이 긋던 다른 토막은 다음 바퀴에 칸의 변이 맡는다.
        loop {
            let wrong: Vec<Bit> = show.iter().filter(|(b, line)| self.shown(&out, **b) != **line).map(|(b, _)| *b).collect();
            if wrong.is_empty() {
                return Some(out);
            }
            let before = out.clone();
            for (z, i) in wrong.iter().filter_map(|b| self.cover(&before, *b)) {
                out.zones[z][i] = Side::NONE;
            }
            for owner in wrong.iter().flat_map(near) {
                out.cells[owner.0][owner.1] = even(owner).unwrap_or(Side::NONE);
            }
            if out == before {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rhwp::model::table::{Cell, TableZone};

    const THIN: Side = Side { kind: 1, width: 1, color: 0 };
    const RED: Side = Side { kind: 1, width: 10, color: 0xff };
    const RED_THIN: Side = Side { kind: 1, width: 1, color: 0xff };

    /// 칸마다 (줄, 칸, 걸친 줄, 걸친 칸).
    fn table(rows: u16, cols: u16, cells: &[[u16; 4]]) -> (Table, Vec<GridCell>) {
        let cell = |c: &[u16; 4]| Cell { row: c[0], col: c[1], row_span: c[2], col_span: c[3], ..Default::default() };
        let t = Table { row_count: rows, col_count: cols, cells: cells.iter().map(cell).collect(), ..Default::default() };
        let g = super::super::grid::grid_of(&t).cells;
        (t, g)
    }

    fn lines(t: &Table, side: Side) -> Lines {
        Lines { cells: vec![[side; 4]; t.cells.len()], zones: Vec::new() }
    }

    /// 고른 변만 새 선으로 보이고 나머지 토막은 그대로 보이는가.
    fn check(e: &Edges, now: &Lines, want: &[(usize, usize, Side)]) -> Lines {
        let out = e.plan(now, want).expect("풀이");
        let fresh: BTreeMap<Bit, Side> = want.iter().flat_map(|(c, i, s)| e.cells[*c][*i].iter().map(|b| (*b, *s))).collect();
        for bit in e.owners.keys() {
            assert_eq!(e.shown(&out, *bit), *fresh.get(bit).unwrap_or(&e.shown(now, *bit)), "{bit:?}");
        }
        out
    }

    #[test]
    fn a_longer_neighbor_keeps_the_other_rows() {
        // 오른 칸이 두 줄을 합친 2줄 2칸 표에서 (0,0)의 오른쪽만.
        let (t, g) = table(2, 2, &[[0, 0, 1, 1], [0, 1, 2, 1], [1, 0, 1, 1]]);
        let e = Edges::new(&t, &g);
        for new in [RED, RED_THIN, Side::NONE] {
            check(&e, &lines(&t, THIN), &[(0, 1, new)]);
            // (1,0)의 오른쪽을 합친 칸만 긋고 있던 표.
            let mut now = lines(&t, THIN);
            now.cells[2][1] = Side::NONE;
            let out = check(&e, &now, &[(0, 1, new)]);
            assert_eq!(out.cells[2][1] == THIN, new != RED, "합친 칸의 변을 비울 때만 (1,0)이 제 선을 긋는다");
        }
        // 이웃이 딱 맞으면 그 변도 같은 선이다.
        let out = check(&e, &lines(&t, THIN), &[(0, 3, RED)]);
        assert_eq!(out.cells[2][2], RED);
    }

    #[test]
    fn a_zone_side_gives_way_to_the_chosen_line() {
        let grid: Vec<[u16; 4]> = (0..9).map(|i| [i / 3, i % 3, 1, 1]).collect();
        let (mut t, g) = table(3, 3, &grid);
        t.zones = vec![TableZone { start_row: 0, start_col: 0, end_row: 2, end_col: 2, border_fill_id: 1 }];
        let e = Edges::new(&t, &g);
        let mut now = lines(&t, THIN);
        now.zones = vec![[RED_THIN; 4]];
        // 가운데 칸 위쪽만: 나머지 두 칸의 위쪽은 영역이 긋던 선 그대로다.
        let out = check(&e, &now, &[(1, 2, RED)]);
        assert_eq!(out.zones[0], [RED_THIN, RED_THIN, Side::NONE, RED_THIN]);
        assert_eq!((out.cells[0][2], out.cells[2][2]), (RED_THIN, RED_THIN));
        // 영역 안쪽 선은 영역을 건드리지 않는다.
        assert_eq!(check(&e, &now, &[(4, 1, RED)]).zones, now.zones);
    }

    #[test]
    fn a_zone_under_another_zone_gives_way_too() {
        // 뒤의 영역(표 전체)이 앞의 영역을 덮는다. 뒤의 왼변을 비우면 앞의 왼변이 드러난다.
        const DOT: Side = Side { kind: 3, width: 1, color: 0 };
        let zone = |end_row| TableZone { start_row: 0, start_col: 0, end_row, end_col: 1, border_fill_id: 1 };
        let grid: Vec<[u16; 4]> = (0..6).map(|i| [i / 2, i % 2, 1, 1]).collect();
        for ends in [vec![0, 2], vec![0, 0, 2], vec![0, 1, 2]] {
            let (mut t, g) = table(3, 2, &grid);
            t.zones = ends.iter().map(|end| zone(*end)).collect();
            let e = Edges::new(&t, &g);
            let mut now = lines(&t, Side::NONE);
            now.zones = vec![[THIN; 4]; ends.len() - 1];
            now.zones.push([DOT; 4]);
            for new in [Side::NONE, RED] {
                let all: Vec<_> = (0..4).map(|i| (2, i, new)).collect();
                check(&e, &now, &all);
            }
        }
    }

    #[test]
    fn cells_with_space_between_keep_their_own_lines() {
        let whole = |t: &Table| vec![TableZone { start_row: 0, start_col: 0, end_row: t.row_count - 1, end_col: 1, border_fill_id: 1 }];
        for cells in [vec![[0, 0, 1, 1], [0, 1, 1, 1], [1, 0, 1, 1], [1, 1, 1, 1]], vec![[0, 0, 1, 1], [0, 1, 2, 1], [1, 0, 1, 1]]] {
            for zones in [false, true] {
                let (mut t, g) = table(2, 2, &cells);
                t.cell_spacing = 300;
                let mut now = lines(&t, THIN);
                if zones {
                    // 영역의 변은 그 변에 닿은 칸마다 따로 긋는다. 오른쪽 아래 칸이 합친 칸이면 끝 주소는 그 칸이다.
                    t.zones = whole(&t);
                    t.zones[0].end_row = cells[cells.len() - 1][0].min(cells.iter().rfind(|c| c[1] == 1).unwrap()[0]);
                    now.zones = vec![[RED_THIN; 4]];
                }
                let e = Edges::new(&t, &g);
                for new in [Side::NONE, RED] {
                    let all: Vec<_> = (0..4).map(|i| (0, i, new)).collect();
                    let out = check(&e, &now, &all);
                    if !zones {
                        assert_eq!(out.cells[1..], now.cells[1..], "다른 칸의 변은 그대로다");
                    }
                }
            }
        }
    }

    #[test]
    fn crossed_merges_with_no_answer_are_refused() {
        // 왼 칸은 0~1줄·2줄, 오른 칸은 0줄·1~2줄. (0,1)의 왼쪽만 바꾸면 1줄의 선을 그을 칸이 (0,0)뿐인데 그 변은 0줄에도 걸친다.
        let (t, g) = table(3, 2, &[[0, 0, 2, 1], [0, 1, 1, 1], [1, 1, 2, 1], [2, 0, 1, 1]]);
        let e = Edges::new(&t, &g);
        let mut now = lines(&t, THIN);
        assert!(e.plan(&now, &[(1, 0, Side::NONE)]).is_some(), "1줄은 (1,1)이 긋는다");
        now.cells[2][0] = Side::NONE;
        now.cells[3][1] = Side::NONE;
        assert_eq!(e.plan(&now, &[(1, 0, Side::NONE)]), None);
    }
}
