//! 표 격자(M3e): 칸마다 (줄, 칸, 합친 수, 너비, 모형 순번)와 격자 점 → 칸, 네모 범위 검사, 세로 금 자리, 최소 칸 너비.
//!
//! 모형 칸 순번(`idx`)은 줄 우선 차례라 줄·칸 연산 뒤 밀린다. 명령을 받을 때마다 `grid_of`로 다시 구한다.

use rhwp::model::table::{Cell, Table};

use crate::protocol::{CellRange, CELL_MIN_TEXT_HU};

/// 격자 위 칸 하나. 합친 칸은 왼쪽 위 좌표다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GridCell {
    pub row: u16,
    pub col: u16,
    pub row_span: u16,
    pub col_span: u16,
    /// 칸 너비(HU).
    pub width: u32,
    /// 모형 칸 순번(`Table::cells`).
    pub idx: usize,
}

impl GridCell {
    /// 격자 점 (r, c)를 덮는가.
    pub(crate) fn covers(&self, r: u16, c: u16) -> bool {
        self.row <= r && r < self.row.saturating_add(self.row_span.max(1)) && self.col <= c && c < self.col.saturating_add(self.col_span.max(1))
    }
}

/// 표 하나의 격자.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Grid {
    pub rows: u16,
    pub cols: u16,
    pub cells: Vec<GridCell>,
}

/// 모형 표의 격자.
pub(crate) fn grid_of(table: &Table) -> Grid {
    let cells = table
        .cells
        .iter()
        .enumerate()
        .map(|(idx, c)| GridCell {
            row: c.row,
            col: c.col,
            row_span: c.row_span.max(1),
            col_span: c.col_span.max(1),
            width: c.width,
            idx,
        })
        .collect();
    Grid { rows: table.row_count, cols: table.col_count, cells }
}

/// 격자 점 (r, c)를 덮는 칸의 모형 순번. 격자 밖이거나 덮는 칸이 없으면 None.
pub(crate) fn cell_at(grid: &Grid, r: u16, c: u16) -> Option<usize> {
    if r >= grid.rows || c >= grid.cols {
        return None;
    }
    grid.cells.iter().find(|g| g.covers(r, c)).map(|g| g.idx)
}

/// 범위를 반만 걸친 합친 칸이 없는가(범위 안 칸이 모두 범위 안에 통째로 든다).
#[allow(dead_code)] // T4·T5·T8이 쓴다(T3은 자리만 만든다).
pub(crate) fn is_rect(grid: &Grid, range: &CellRange) -> bool {
    grid.cells.iter().all(|g| {
        let (r1, c1) = (g.row.saturating_add(g.row_span) - 1, g.col.saturating_add(g.col_span) - 1);
        let meets = g.row <= range.bottom && range.top <= r1 && g.col <= range.right && range.left <= c1;
        let inside = range.top <= g.row && r1 <= range.bottom && range.left <= g.col && c1 <= range.right;
        !meets || inside
    })
}

/// 세로 금마다(0 = 왼쪽 끝 … `cols` = 오른쪽 끝) HU 자리. 칸 하나만 걸친 금이라도 줄마다 자리가 다르면 None.
/// 왼쪽 끝은 늘 0이다.
#[allow(dead_code)] // T4·T5·T8이 쓴다(T3은 자리만 만든다).
pub(crate) fn col_lines(grid: &Grid) -> Vec<Option<u32>> {
    let cols = usize::from(grid.cols);
    let mut lines: Vec<Option<u32>> = vec![None; cols + 1];
    let mut mixed = vec![false; cols + 1];
    if let Some(l) = lines.first_mut() {
        *l = Some(0);
    }
    for r in 0..grid.rows {
        let mut row: Vec<&GridCell> = grid.cells.iter().filter(|g| g.row <= r && r < g.row.saturating_add(g.row_span)).collect();
        row.sort_by_key(|g| g.col);
        let mut x = 0u32;
        for g in row {
            x = x.saturating_add(g.width);
            let k = usize::from(g.col.saturating_add(g.col_span));
            if k > cols {
                continue;
            }
            match lines[k] {
                None if !mixed[k] => lines[k] = Some(x),
                Some(v) if v != x => {
                    lines[k] = None;
                    mixed[k] = true;
                }
                _ => {}
            }
        }
    }
    lines
}

/// 칸의 최소 너비(HU): 실제 안 여백(칸이 제 여백을 쓰면 칸 것, 아니면 표 것) 왼쪽 + 오른쪽 + `CELL_MIN_TEXT_HU`.
pub(crate) fn min_width(table: &Table, cell: &Cell) -> u32 {
    let pad = if cell.apply_inner_margin { &cell.padding } else { &table.padding };
    let side = |v: i16| u32::from(v.max(0).unsigned_abs());
    side(pad.left) + side(pad.right) + CELL_MIN_TEXT_HU
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(row: u16, col: u16, row_span: u16, col_span: u16, width: u32, idx: usize) -> GridCell {
        GridCell { row, col, row_span, col_span, width, idx }
    }

    /// 3×3: (0,0)–(1,0) 세로 합침, (0,1)–(0,2) 가로 합침.
    fn sample() -> Grid {
        Grid {
            rows: 3,
            cols: 3,
            cells: vec![
                g(0, 0, 2, 1, 100, 0),
                g(0, 1, 1, 2, 200, 1),
                g(1, 1, 1, 1, 100, 2),
                g(1, 2, 1, 1, 100, 3),
                g(2, 0, 1, 1, 100, 4),
                g(2, 1, 1, 1, 100, 5),
                g(2, 2, 1, 1, 100, 6),
            ],
        }
    }

    #[test]
    fn cell_at_follows_spans() {
        let grid = sample();
        assert_eq!(cell_at(&grid, 1, 0), Some(0));
        assert_eq!(cell_at(&grid, 0, 2), Some(1));
        assert_eq!(cell_at(&grid, 2, 2), Some(6));
        assert_eq!(cell_at(&grid, 3, 0), None);
    }

    #[test]
    fn rect_rejects_half_merged() {
        let grid = sample();
        let r = |top, left, bottom, right| CellRange { top, left, bottom, right };
        assert!(is_rect(&grid, &r(0, 0, 1, 2)));
        assert!(!is_rect(&grid, &r(0, 0, 0, 0)), "세로 합친 칸을 반만");
        assert!(!is_rect(&grid, &r(0, 1, 0, 1)), "가로 합친 칸을 반만");
        assert!(is_rect(&grid, &r(2, 0, 2, 2)));
    }

    #[test]
    fn col_lines_marks_uneven() {
        let grid = sample();
        assert_eq!(col_lines(&grid), vec![Some(0), Some(100), Some(200), Some(300)]);
        let mut uneven = sample();
        uneven.cells[6].width = 150;
        assert_eq!(col_lines(&uneven), vec![Some(0), Some(100), Some(200), None]);
    }
}
