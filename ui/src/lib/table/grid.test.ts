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
    // 가로로 합친 칸이 가운데를 지나면 금은 그 위아래 둘이다.
    const passed: Grid = { rows: 3, cols: 2, cells: [box(0, 0), box(0, 1), box(1, 0, 1, 2), box(2, 0), box(2, 1)] };
    expect(lines(passed).filter((l) => l.line === 1)).toEqual([{ line: 1, x: 100, top: 0, bottom: 20 }, { line: 1, x: 100, top: 40, bottom: 60 }]);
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
  const none = { prev: null, next: null };
  const rowsOf = (part: Grid, near: Parameters<typeof rowLines>[1] = none, titles = 0) => rowLines(part, near, titles).map((l) => l.row);
  const col = (rows: [number, number][], n = 6): Grid => {
    let y = 0;
    return { rows: n, cols: 1, cells: rows.map(([r, h]) => box(r, 0, (y += h) - h, h)) };
  };

  test('a line runs under the cells that end at the row, broken where a merged cell passes', () => {
    const t: Grid = { rows: 3, cols: 2, cells: [box(0, 0, 10, 20), box(0, 1, 10, 50, { rowSpan: 2 }), box(1, 0, 30, 30), box(2, 0, 60, 20, { colSpan: 2, w: 100 })] };
    expect(rowLines(t, none)).toEqual([
      { row: 0, y: 30, left: 100, right: 150, h: 20 },
      { row: 1, y: 60, left: 100, right: 200, h: 30 },
      { row: 2, y: 80, left: 100, right: 200, h: 20 },
    ]);
    // 가운데 칸만 두 줄을 합쳤다: 줄 0의 금은 그 칸을 지나가지 않는다.
    const middle: Grid = { rows: 2, cols: 3, cells: [box(0, 0, 10, 20), box(0, 1, 10, 40, { rowSpan: 2 }), box(0, 2, 10, 20), box(1, 0, 30, 20), box(1, 2, 30, 20)] };
    expect(rowLines(middle, none).map((l) => [l.row, l.left, l.right])).toEqual([[0, 100, 150], [0, 200, 250], [1, 100, 250]]);
    const merged: Grid = { rows: 2, cols: 1, cells: [box(0, 0, 10, 40, { rowSpan: 2 })] };
    expect([rowLines(merged, none), [...rowHeights([merged])]]).toEqual([[], []]);
  });

  test('a row cut by a page edge has no line on either page', () => {
    // 1줄 표, 줄 0이 나뉜 3줄 표, 제목 줄 다음 줄이 나뉜 표의 둘째 쪽.
    expect(rowsOf(col([[0, 90]], 1), { prev: col([[0, 800]], 1), next: null })).toEqual([]);
    expect(rowsOf(col([[0, 800]], 1), { prev: null, next: col([[0, 90]], 1) })).toEqual([]);
    expect(rowsOf(col([[0, 90], [1, 20], [2, 20]], 3), { prev: col([[0, 800]], 3), next: null })).toEqual([1, 2]);
    expect(rowsOf(col([[0, 20], [1, 90], [2, 20]], 3), { prev: col([[0, 20], [1, 700]], 3), next: null }, 1)).toEqual([0, 2]);
    // 되풀이되는 제목 줄은 다음 쪽에도 있지만 나뉜 것이 아니다.
    expect(rowsOf(col([[0, 20], [1, 700]], 3), { prev: null, next: col([[0, 20], [1, 90], [2, 20]], 3) }, 1)).toEqual([0]);
    // 줄이 쪽 끝에서 끝나고 다음 쪽은 새 줄로 시작하면 두 쪽 모두 온전하다.
    expect(rowsOf(col([[0, 20], [1, 20]], 4), { prev: null, next: col([[2, 20], [3, 20]], 4) })).toEqual([0, 1]);
  });

  test('a title row that is itself cut by the page has no line, and its pieces add up', () => {
    const [a, b] = [col([[0, 800]], 1), col([[0, 90]], 1)];
    expect([rowsOf(a, { prev: null, next: b }, 1), rowsOf(b, { prev: a, next: null }, 1)]).toEqual([[], []]);
    expect([...rowHeights([a, b], 1)]).toEqual([[0, 890]]);
    // 제목 줄 0은 되풀이되고 제목 줄 1이 나뉘었다. 앞뒤 쪽을 아직 모르면 나뉘었을 수 있는 제목 줄도 끌 수 없다.
    const [c, d] = [col([[0, 20], [1, 700]], 4), col([[0, 20], [1, 90], [2, 30], [3, 30]], 4)];
    expect([rowsOf(c, { prev: null, next: d }, 2), rowsOf(d, { prev: c, next: null }, 2)]).toEqual([[0], [0, 2, 3]]);
    expect([rowsOf(c, { prev: null }, 2), rowsOf(d, { next: null }, 2)]).toEqual([[0], [3]]);
    expect([...rowHeights([c, d], 2)]).toEqual([[0, 20], [1, 790], [2, 30], [3, 30]]);
    // 제목 줄만 앞 쪽에 온전히 실렸으면 다음 쪽의 것이 되풀이인지 줄 번호로는 모른다: 금은 두지 않고, 높이가 같으면 되풀이로 센다.
    const [e, f] = [col([[0, 20]], 3), col([[0, 20], [1, 30], [2, 30]], 3)];
    expect([rowsOf(e, { prev: null, next: f }, 1), rowsOf(f, { prev: e, next: null }, 1)]).toEqual([[], [1, 2]]);
    expect([...rowHeights([e, f], 1)]).toEqual([[0, 20], [1, 30], [2, 30]]);
    // 정말 되풀이된 제목 줄은 두 쪽에서 모두 끌리고 한 번만 센다.
    const [g, h] = [col([[0, 20], [1, 30], [2, 30]], 5), col([[0, 20], [3, 30], [4, 30]], 5)];
    expect([rowsOf(g, { prev: null, next: h }, 1), rowsOf(h, { prev: g, next: null }, 1)]).toEqual([[0, 1, 2], [0, 3, 4]]);
    expect(rowHeights([g, h], 1).get(0)).toBe(20);
  });

  test('a merged cell across the page edge does not hide the cut row', () => {
    const [head, tail] = [
      { rows: 2, cols: 2, cells: [box(0, 0, 0, 100, { rowSpan: 2 }), box(0, 1, 0, 40), box(1, 1, 40, 60)] },
      { rows: 2, cols: 2, cells: [box(0, 0, 0, 40, { rowSpan: 2 }), box(1, 1, 0, 40)] },
    ];
    expect([rowsOf(head, { prev: null, next: tail }), rowsOf(tail, { prev: head, next: null })]).toEqual([[0], []]);
  });

  test('rows at the edge have no line until the neighbouring page is known', () => {
    const part = col([[2, 20], [3, 20], [4, 20]]);
    expect(rowsOf(part, {})).toEqual([3]);
    expect(rowsOf(part, { prev: null })).toEqual([2, 3]);
    expect(rowsOf(col([[0, 20], [2, 20], [3, 20], [4, 20]]), {}, 1)).toEqual([0, 3]);
  });

  test('heights add up over the pieces of a row, repeated title rows once', () => {
    expect([...rowHeights([col([[0, 20], [1, 400]]), col([[0, 20], [1, 160], [2, 30]])], 1)]).toEqual([[0, 20], [1, 560], [2, 30]]);
  });
});
