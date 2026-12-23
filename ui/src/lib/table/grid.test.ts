import { describe, expect, test } from 'vitest';
import type { TableCellBox } from '../protocol';
import { cellAt, expand, extend, lines, move, rangeOf, rowHeights, rowLines, type Grid } from './grid';

const pos = { section: 0, para: 0, offset: 0, cell: [] };

function box(row: number, col: number, rowSpan = 1, colSpan = 1, x = col * 100, y = row * 20, w = colSpan * 100, h = rowSpan * 20): TableCellBox {
  return { row, col, rowSpan, colSpan, x, y, w, h, minW: 20, align: 'middle', start: pos, end: pos };
}

/** 3×3, 첫 줄 앞 두 칸 합침, (0,2)~(1,2) 세로 합침. */
const merged: Grid = {
  rows: 3,
  cols: 3,
  cells: [box(0, 0, 1, 2), box(0, 2, 2, 1), box(1, 0), box(1, 1), box(2, 0), box(2, 1), box(2, 2)],
};

describe('grid', () => {
  test('rangeOf normalizes two points', () => {
    expect(rangeOf({ row: 2, col: 0 }, { row: 0, col: 1 })).toEqual({ top: 0, left: 0, bottom: 2, right: 1 });
  });

  test('cellAt finds covering merged cell', () => {
    expect(cellAt(merged, 0, 1)).toMatchObject({ row: 0, col: 0, colSpan: 2 });
    expect(cellAt(merged, 1, 2)).toMatchObject({ row: 0, col: 2, rowSpan: 2 });
    expect(cellAt(merged, 3, 0)).toBeNull();
  });

  test('expand covers merged cells', () => {
    // (1,1)-(1,2)인데 (1,2)는 (0,2)부터 2줄 합침 → 위로 넓어지고, 그러면 (0,0)-(0,1) 합친 칸도 걸친다.
    expect(expand(merged, { top: 1, left: 1, bottom: 1, right: 2 })).toEqual({ top: 0, left: 0, bottom: 1, right: 2 });
    // 계획의 예: (0,0)-(0,1)인데 (0,1)이 2줄 합침 → (0,0)-(1,1)
    const g: Grid = { rows: 2, cols: 2, cells: [box(0, 0), box(0, 1, 2, 1), box(1, 0)] };
    expect(expand(g, { top: 0, left: 0, bottom: 0, right: 1 })).toEqual({ top: 0, left: 0, bottom: 1, right: 1 });
    expect(expand(merged, { top: 2, left: 0, bottom: 2, right: 0 })).toEqual({ top: 2, left: 0, bottom: 2, right: 0 });
  });

  test('move steps a single cell and stays at edges', () => {
    const one = { top: 1, left: 1, bottom: 1, right: 1 };
    expect(move(merged, one, 'up')).toEqual({ top: 0, left: 0, bottom: 0, right: 1 });
    expect(move(merged, one, 'right')).toEqual({ top: 0, left: 2, bottom: 1, right: 2 });
    expect(move(merged, one, 'down')).toEqual({ top: 2, left: 1, bottom: 2, right: 1 });
    // 합친 칸 오른쪽 끝에서 오른쪽 → 그대로
    const m = { top: 0, left: 2, bottom: 1, right: 2 };
    expect(move(merged, m, 'right')).toEqual(m);
    // 합친 칸 아래로 → 그 칸 아래 줄
    expect(move(merged, m, 'down')).toEqual({ top: 2, left: 2, bottom: 2, right: 2 });
    expect(move(merged, { top: 0, left: 0, bottom: 0, right: 1 }, 'up')).toEqual({ top: 0, left: 0, bottom: 0, right: 1 });
  });

  test('extend moves end from anchor and skips steps that change nothing', () => {
    const a = { row: 2, col: 0 };
    const r1 = extend(merged, a, a, 'right');
    expect(r1).toEqual({ end: { row: 2, col: 1 }, range: { top: 2, left: 0, bottom: 2, right: 1 } });
    const r2 = extend(merged, a, r1.end, 'up');
    expect(r2.range).toEqual({ top: 1, left: 0, bottom: 2, right: 1 });
    const r3 = extend(merged, a, r2.end, 'up');
    expect(r3.range).toEqual({ top: 0, left: 0, bottom: 2, right: 1 });
    // 줄어들기
    const r4 = extend(merged, a, r3.end, 'down');
    expect(r4.range).toEqual({ top: 1, left: 0, bottom: 2, right: 1 });
    // 끝에 닿으면 그대로
    const r5 = extend(merged, a, a, 'left');
    expect(r5).toEqual({ end: a, range: { top: 2, left: 0, bottom: 2, right: 0 } });
  });

  test('lines: inner lines and right edge with median x', () => {
    const ls = lines(merged);
    expect(ls.map((l) => l.line)).toEqual([1, 2, 3]);
    expect(ls[0]).toEqual({ line: 1, x: 100, top: 20, bottom: 60 }); // 첫 줄은 합친 칸이라 금이 없다
    expect(ls[1]).toEqual({ line: 2, x: 200, top: 0, bottom: 60 });
    expect(ls[2]).toEqual({ line: 3, x: 300, top: 0, bottom: 60 });
    // 줄마다 x가 조금 다르면 가운뎃값
    const g: Grid = { rows: 3, cols: 1, cells: [box(0, 0, 1, 1, 0, 0, 101), box(1, 0, 1, 1, 0, 20, 99), box(2, 0, 1, 1, 0, 40, 100)] };
    expect(lines(g)[0].x).toBe(100);
  });
});

describe('row lines', () => {
  const pos = { section: 0, para: 1, offset: 0, cell: [] };
  const box = (row: number, col: number, y: number, h: number, more: Partial<TableCellBox> = {}): TableCellBox => ({
    row, col, rowSpan: 1, colSpan: 1, x: 100 + col * 50, y, w: 50, h, minW: 10, align: 'middle', start: pos, end: pos, ...more,
  });
  test('a line runs under every cell that ends at the row; rows made only of merged cells have none', () => {
    const t: Grid = { rows: 3, cols: 2, cells: [box(0, 0, 10, 20), box(0, 1, 10, 50, { rowSpan: 2 }), box(1, 0, 30, 30), box(2, 0, 60, 20, { colSpan: 2, w: 100 })] };
    expect(rowLines(t)).toEqual([
      { row: 0, y: 30, left: 100, right: 150, h: 20 },
      { row: 1, y: 60, left: 100, right: 200, h: 30 },
      { row: 2, y: 80, left: 100, right: 200, h: 20 },
    ]);
    const merged: Grid = { rows: 2, cols: 1, cells: [box(0, 0, 10, 40, { rowSpan: 2 })] };
    expect([rowLines(merged), [...rowHeights(merged)]]).toEqual([[], []]);
  });
  test('rows cut by a page edge have no line', () => {
    const part = (rows: number[]): Grid => ({ rows: 6, cols: 1, cells: rows.map((r, i) => box(r, 0, i * 20, 20)) });
    expect(rowLines(part([0, 1, 2])).map((l) => l.row)).toEqual([0, 1]);
    // 되풀이된 제목 줄 0 뒤에 줄 2가 이어진다.
    expect(rowLines(part([0, 2, 3, 4])).map((l) => l.row)).toEqual([3]);
    expect(rowLines(part([3, 4, 5])).map((l) => l.row)).toEqual([4, 5]);
    expect(rowLines(part([3, 4, 5]), part([5])).map((l) => l.row)).toEqual([4]);
  });
});
