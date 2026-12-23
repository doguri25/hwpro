// 표 격자 계산(순수 함수). 칸은 (줄, 칸) 격자 좌표로 가리키고, 합친 칸은 왼쪽 위 칸이 대표한다.
// 쪽을 넘는 표는 쪽마다 칸 네모가 따로 오므로, 부르는 쪽이 쪽 조각들의 칸을 모아(`TableSession.grid`) 넘긴다.
import type { CellAt, CellRange, TableCellBox } from '../protocol';

export type Dir = 'left' | 'right' | 'up' | 'down';

/** 격자 계산에 드는 것만. `TableItem`이 그대로 들어간다. */
export interface Grid {
  rows: number;
  cols: number;
  cells: TableCellBox[];
}

/** 가로 금의 한 토막(쪽 px). `row` 줄의 아래 끝이고 `h`는 그 줄의 높이다. */
export interface RowLine {
  row: number;
  y: number;
  left: number;
  right: number;
  h: number;
}

/** 세로 금의 한 토막(쪽 px). line은 1..=cols(오른쪽 끝 금이 cols). */
export interface Line {
  line: number;
  x: number;
  top: number;
  bottom: number;
}

const covers = (c: TableCellBox, row: number, col: number) =>
  row >= c.row && row < c.row + c.rowSpan && col >= c.col && col < c.col + c.colSpan;

/** 쪽 조각들의 칸을 모은 격자(두 쪽에 실린 칸은 한 번만). 조각이 없으면 null. */
export function joinGrid(parts: Grid[]): Grid | null {
  if (parts.length === 0) return null;
  const seen = new Set<string>();
  const cells: TableCellBox[] = [];
  for (const t of parts)
    for (const c of t.cells) {
      const k = `${c.row}:${c.col}`;
      if (seen.has(k)) continue;
      seen.add(k);
      cells.push(c);
    }
  return { rows: parts[0].rows, cols: parts[0].cols, cells };
}

/** 두 점을 양끝으로 하는 범위. */
export function rangeOf(a: CellAt, b: CellAt): CellRange {
  return { top: Math.min(a.row, b.row), left: Math.min(a.col, b.col), bottom: Math.max(a.row, b.row), right: Math.max(a.col, b.col) };
}

/** (row, col)을 덮는 칸(합친 칸이면 그 칸). 격자 밖이거나 칸 네모가 없으면 null. */
export function cellAt(table: Grid, row: number, col: number): TableCellBox | null {
  if (row < 0 || col < 0 || row >= table.rows || col >= table.cols) return null;
  return table.cells.find((c) => covers(c, row, col)) ?? null;
}

/** 범위에 걸친 합친 칸을 모두 덮도록 넓힌다(한컴과 같다). 더 넓어지지 않을 때까지 되풀이한다. */
export function expand(table: Grid, range: CellRange): CellRange {
  const r = { ...range };
  for (;;) {
    let grew = false;
    for (const c of table.cells) {
      const bottom = c.row + c.rowSpan - 1;
      const right = c.col + c.colSpan - 1;
      if (c.row > r.bottom || bottom < r.top || c.col > r.right || right < r.left) continue;
      if (c.row < r.top) (r.top = c.row), (grew = true);
      if (c.col < r.left) (r.left = c.col), (grew = true);
      if (bottom > r.bottom) (r.bottom = bottom), (grew = true);
      if (right > r.right) (r.right = right), (grew = true);
    }
    if (!grew) return r;
  }
}

function step(at: CellAt, dir: Dir): CellAt {
  switch (dir) {
    case 'up':
      return { row: at.row - 1, col: at.col };
    case 'down':
      return { row: at.row + 1, col: at.col };
    case 'left':
      return { row: at.row, col: at.col - 1 };
    case 'right':
      return { row: at.row, col: at.col + 1 };
  }
}

const inside = (t: Grid, at: CellAt) => at.row >= 0 && at.col >= 0 && at.row < t.rows && at.col < t.cols;

/**
 * 한 칸짜리 선택을 dir 쪽 이웃 칸으로 옮긴다. 범위의 그 쪽 가장자리 너머 칸(위·아래는 왼쪽 열, 왼쪽·오른쪽은 위 줄)이다.
 * 표 끝이면 그대로(넓힌 범위) 돌려준다.
 */
export function move(table: Grid, range: CellRange, dir: Dir): CellRange {
  const from: CellAt =
    dir === 'up' ? { row: range.top - 1, col: range.left }
    : dir === 'down' ? { row: range.bottom + 1, col: range.left }
    : dir === 'left' ? { row: range.top, col: range.left - 1 }
    : { row: range.top, col: range.right + 1 };
  if (!inside(table, from)) return expand(table, range);
  return expand(table, rangeOf(from, from));
}

/**
 * 닻은 두고 끝을 dir 쪽으로 한 칸 옮긴다. 합친 칸 때문에 넓힌 범위가 그대로면 바뀔 때까지(또는 표 끝까지) 더 간다.
 * 표 끝이면 끝과 범위를 그대로 돌려준다.
 */
export function extend(table: Grid, anchor: CellAt, end: CellAt, dir: Dir): { end: CellAt; range: CellRange } {
  const now = expand(table, rangeOf(anchor, end));
  let e = end;
  for (;;) {
    const next = step(e, dir);
    if (!inside(table, next)) return { end, range: now };
    e = next;
    const r = expand(table, rangeOf(anchor, e));
    if (r.top !== now.top || r.left !== now.left || r.bottom !== now.bottom || r.right !== now.right) return { end: e, range: r };
  }
}

function median(xs: number[]): number {
  const s = [...xs].sort((a, b) => a - b);
  const m = s.length >> 1;
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
}

/** 차례대로 놓인 칸을 격자에서 맞닿은 것끼리 묶는다. 사이에 합친 칸이 지나가면 끊긴다. */
function runs(cells: TableCellBox[], start: (c: TableCellBox) => number, end: (c: TableCellBox) => number): TableCellBox[][] {
  const out: TableCellBox[][] = [];
  for (const c of [...cells].sort((a, b) => start(a) - start(b))) {
    const last = out.at(-1);
    if (last && end(last.at(-1)!) === start(c)) last.push(c);
    else out.push([c]);
  }
  return out;
}

/**
 * 세로 금(쪽 px). `col + colSpan`이 같은 칸들의 오른쪽 x(같은 줄이 아니면 가운뎃값)와 그 칸들의 위·아래 끝이다.
 * 합친 칸이 덮은 자리에는 금이 없으므로, 한 금이 위아래로 끊기면 토막마다 하나씩 낸다. 왼쪽 끝 금은 넣지 않는다.
 */
export function lines(table: Grid): Line[] {
  const out: Line[] = [];
  for (let line = 1; line <= table.cols; line++) {
    const cs = table.cells.filter((c) => c.col + c.colSpan === line);
    const x = median(cs.map((c) => c.x + c.w));
    for (const run of runs(cs, (c) => c.row, (c) => c.row + c.rowSpan))
      out.push({ line, x, top: Math.min(...run.map((c) => c.y)), bottom: Math.max(...run.map((c) => c.y + c.h)) });
  }
  return out;
}

/** 조각에 실린 맨 끝 줄. */
const lastRow = (part: Grid) => Math.max(-1, ...part.cells.map((c) => c.row));

/**
 * 줄마다 그 줄에만 있는 칸의 높이(쪽 px). 쪽에서 나뉜 줄은 조각의 높이를 더하고, 되풀이된 제목 줄(`titleRows`까지)은 한 번만 센다.
 * 앞 조각이 그 제목 줄을 지났으면 되풀이다. 앞 조각이 그 줄에서 끝났으면 이어진 몫일 수도 있으므로, 다음 줄이 함께 있고 높이까지 같을 때만
 * 되풀이로 본다(핵심부 `drawn_cells`와 같은 규칙). 합친 칸뿐인 줄은 없다.
 */
export function rowHeights(parts: readonly Grid[], titleRows = 0): Map<number, number> {
  const out = new Map<number, number>();
  let last = -1;
  let before = new Map<number, number>();
  for (const part of parts) {
    const here = new Map<number, number>();
    for (const c of part.cells) if (c.rowSpan === 1) here.set(c.row, Math.max(here.get(c.row) ?? 0, c.h));
    const end = lastRow(part);
    for (const [row, h] of here) {
      const repeated = row < titleRows && (last > row || (last === row && end > row && Math.abs(h - (before.get(row) ?? 0)) < 0.5));
      if (!repeated) out.set(row, (out.get(row) ?? 0) + h);
    }
    last = Math.max(last, end);
    before = here;
  }
  return out;
}

/** 한 조각의 앞뒤 조각. 없으면 null, 그 쪽의 목록을 아직 모르면 undefined. */
export interface Neighbors {
  prev?: Grid | null;
  next?: Grid | null;
}

/**
 * 한 쪽 조각의 가로 금. 합친 칸이 덮은 자리에서 끊기면 토막마다 하나씩이다. 쪽에서 나뉜 줄은 이 쪽에 보이는 만큼만 높이로 오므로
 * 끌 수 없다: 앞뒤 조각에 같은 줄이 있으면 나뉜 것이고, 앞뒤를 모르면 가장자리 줄도 뺀다. 되풀이되는 제목 줄은 앞 조각이 그 줄을 지났을 때만
 * 끈다: 앞 조각이 그 줄에서 끝났으면 되풀이인지 이어진 몫인지 줄 번호로는 모른다.
 */
export function rowLines(part: Grid, near: Neighbors, titleRows = 0): RowLine[] {
  const heights = rowHeights([part]);
  const body = [...heights.keys()].filter((r) => r >= titleRows);
  const [first, last] = [Math.min(...body), Math.max(...body)];
  const cut = (row: number, other: Grid | null | undefined, edge: number) =>
    other === undefined ? row === edge : !!other?.cells.some((c) => c.row === row && c.rowSpan === 1);
  // 제목 줄 다음 줄이 빠졌으면 제목 줄은 되풀이된 것이다(앞 조각을 몰라도 안다).
  const skipped = lastRow(part) >= titleRows && !part.cells.some((c) => c.row === titleRows);
  const titleCut = (row: number) =>
    (near.prev === undefined ? !skipped : !!near.prev && lastRow(near.prev) === row) || (row === lastRow(part) && cut(row, near.next, row));
  const out: RowLine[] = [];
  for (const [row, h] of heights) {
    if (row < titleRows ? titleCut(row) : cut(row, near.prev, first) || cut(row, near.next, last)) continue;
    const ends = part.cells.filter((c) => c.row + c.rowSpan - 1 === row);
    const y = ends.find((c) => c.rowSpan === 1)!.y + h;
    for (const run of runs(ends, (c) => c.col, (c) => c.col + c.colSpan))
      out.push({ row, y, left: Math.min(...run.map((c) => c.x)), right: Math.max(...run.map((c) => c.x + c.w)), h });
  }
  return out.sort((a, b) => a.row - b.row || a.left - b.left);
}
