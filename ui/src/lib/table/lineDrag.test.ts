import { describe, expect, test } from 'vitest';
import type { TableCellBox, TableRef } from '../protocol';
import { clamp, mmText, nearLine, newWidths, rowHeight, toCmd, toRowCmd, type LineTable } from './lineDrag';

const ref: TableRef = { section: 0, para: 1, cell: [], control: 0 };
const pos = { section: 0, para: 1, offset: 0, cell: [] };
const cell = (row: number, col: number, x: number, w: number, extra: Partial<TableCellBox> = {}): TableCellBox => ({
  row, col, rowSpan: 1, colSpan: 1, x, y: 100 + row * 20, w, h: 20, minW: 10, align: 'middle', start: pos, end: pos, ...extra,
});

/** 2×3 표: 금 1은 x=200, 금 2는 x=300, 오른쪽 끝 금 3은 x=400. 표 왼쪽 100, 놓일 자리 너비 500. */
const table: LineTable = {
  at: ref, x: 100, placeW: 500, rows: 2, cols: 3,
  cells: [cell(0, 0, 100, 100), cell(0, 1, 200, 100), cell(0, 2, 300, 100), cell(1, 0, 100, 100), cell(1, 1, 200, 100), cell(1, 2, 300, 100)],
};

describe('lineDrag', () => {
  test('a dragged row gets its drawn height plus the move, never outside the allowed range', () => {
    expect(toRowCmd(ref, 1, 20, 2)).toBeNull();
    expect(toRowCmd(ref, 1, 20, 10)).toEqual({ kind: 'TableRowHeight', table: ref, top: 1, bottom: 1, height: 2250 });
    expect(toRowCmd(ref, 1, 20, -500)).toMatchObject({ height: 200 });
    expect(toRowCmd(ref, 1, 20, 5000)).toMatchObject({ height: 56693 });
    expect(rowHeight(20, 5)).toBe(25);
  });
  test('near inner line and right edge', () => {
    expect(nearLine(table, 202, 110)?.line).toBe(1);
    expect(nearLine(table, 297, 130)?.line).toBe(2);
    expect(nearLine(table, 403, 110)?.line).toBe(3);
    // 3px 밖, 표 위아래 밖, 왼쪽 끝 금은 없다.
    expect(nearLine(table, 204, 110)).toBeNull();
    expect(nearLine(table, 200, 90)).toBeNull();
    expect(nearLine(table, 200, 145)).toBeNull();
    expect(nearLine(table, 100, 110)).toBeNull();
    // 허용 폭을 넓히면 잡힌다.
    expect(nearLine(table, 205, 110, 6)?.line).toBe(1);
  });

  test('clamp keeps both neighbours >= minW', () => {
    // 금 1: 왼쪽 칸 100 → 10까지, 오른쪽 칸 100 → 10까지.
    expect(clamp(table, 1, -200)).toBe(-90);
    expect(clamp(table, 1, 200)).toBe(90);
    expect(clamp(table, 1, 25)).toBe(25);
    // 줄마다 너비가 다르면 가장 좁은 칸이 막는다.
    const uneven: LineTable = {
      ...table,
      cells: [cell(0, 0, 100, 100), cell(0, 1, 200, 200, { colSpan: 2 }), cell(1, 0, 100, 100, { minW: 20 }), cell(1, 1, 200, 150), cell(1, 2, 350, 50)],
    };
    expect(clamp(uneven, 1, -500)).toBe(-80);
    expect(clamp(uneven, 1, 500)).toBe(140);
    expect(clamp(uneven, 2, -500)).toBe(-140);
    expect(clamp(uneven, 2, 500)).toBe(40);
  });

  test('right edge clamp to placeW', () => {
    // 표 왼쪽 100 + 놓일 자리 500 = 600까지. 지금 오른쪽 끝은 400.
    expect(clamp(table, 3, 500)).toBe(200);
    expect(clamp(table, 3, -500)).toBe(-90);
  });

  test('small move sends nothing', () => {
    expect(toCmd(table, 1, 0)).toBeNull();
    expect(toCmd(table, 1, 2.9)).toBeNull();
    expect(toCmd(table, 1, -2.9)).toBeNull();
    expect(toCmd(table, 1, 3)).toEqual({ kind: 'TableMoveLine', table: ref, line: 1, delta: 225 });
    expect(toCmd(table, 3, -10.004)).toEqual({ kind: 'TableMoveLine', table: ref, line: 3, delta: -750 });
  });

  test('label shows new widths in mm', () => {
    // 1px = 75HU, 1mm = 7200/25.4 HU.
    expect(mmText(100)).toBe('26.5mm');
    expect(newWidths(table, 1, 25)).toEqual({ left: 125, right: 75 });
    expect(newWidths(table, 3, 10)).toEqual({ left: 110, right: null });
  });
});
