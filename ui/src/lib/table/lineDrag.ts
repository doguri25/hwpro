// 칸 금 끌기 계산(순수 함수). 자리·너비는 쪽 px이고, 보낼 때만 HU(`HU_PER_PX`)로 바꾼다.
// 금 번호는 1..=cols(오른쪽 끝 금이 cols). 금 L을 dx 옮기면 L에서 끝나는 칸은 dx만큼 넓어지고 L에서 시작하는 칸은
// 그만큼 좁아진다(핵심부 `TableMoveLine`과 같다). 오른쪽 끝 금은 표 너비를 바꾼다.
// 가로 금은 그 줄의 높이만 바꾸고 아래 줄은 밀린다(`TableRowHeight`).
import { HU_PER_PX, ROW_HEIGHT_MAX_HU, ROW_HEIGHT_MIN_HU } from '../protocol';
import type { EditCmd, TableItem, TableRef } from '../protocol';
import { lines, type Grid, type Line } from './grid';

/** 금 끌기가 내는 명령. */
export type LineCmd = Extract<EditCmd, { kind: 'TableMoveLine' | 'TableRowHeight' }>;

/** 금을 누를 때의 표 목록(수정 번호와 쪽마다의 표). 놓은 명령의 줄·칸 번호는 여기서 읽은 것이다. */
export interface Listed {
  revision: number;
  items: ReadonlyMap<number, TableItem[]>;
}

/** 금 끌기에 드는 것만. 쪽 조각들의 칸을 모은 격자(`TableSession.grid`)에 표 왼쪽·놓일 자리 너비를 더한 것. */
export interface LineTable extends Grid {
  at: TableRef;
  x: number;
  placeW: number;
}

/** 금 가까이로 치는 거리(쪽 px). */
export const LINE_TOL = 3;
/** 가로 금은 더 가깝게 친다. 줄이 낮아 글을 누르려다 잡히기 쉽다. */
export const ROW_TOL = 2;
/** 이만큼(쪽 px) 안 움직임은 보내지 않는다. */
export const LINE_MIN_MOVE = 3;

/** (x, y)에서 tol 안의 세로 금. 금의 위아래 밖이면 없다. 여럿이면 가까운 것. */
export function nearLine(table: Grid, x: number, y: number, tol = LINE_TOL): Line | null {
  let best: Line | null = null;
  for (const l of lines(table)) {
    if (y < l.top || y > l.bottom) continue;
    const d = Math.abs(x - l.x);
    if (d <= tol && (!best || d < Math.abs(x - best.x))) best = l;
  }
  return best;
}

const leftOf = (t: Grid, line: number) => t.cells.filter((c) => c.col + c.colSpan === line);
const rightOf = (t: Grid, line: number) => (line < t.cols ? t.cells.filter((c) => c.col === line) : []);

/**
 * 끄는 양을 막는다. 왼쪽 칸들과 오른쪽 칸들이 모두 자기 `minW` 이상이어야 하고,
 * 오른쪽 끝 금은 표 왼쪽 + `placeW`를 넘지 않는다.
 */
export function clamp(table: LineTable, line: number, dx: number): number {
  let lo = -Infinity;
  let hi = Infinity;
  for (const c of leftOf(table, line)) lo = Math.max(lo, c.minW - c.w);
  for (const c of rightOf(table, line)) hi = Math.min(hi, c.w - c.minW);
  if (line >= table.cols) {
    const right = Math.max(...leftOf(table, line).map((c) => c.x + c.w));
    if (Number.isFinite(right)) hi = Math.min(hi, table.x + table.placeW - right);
  }
  // 이미 막힌 표(칸이 minW보다 좁게 열린 문서)는 움직이지 않는다.
  if (lo > hi) return 0;
  return Math.min(hi, Math.max(lo, dx));
}

/** 놓을 때 보낼 명령. 3px 안 움직임이면 null. */
export function toCmd(table: { at: TableRef }, line: number, dxPx: number): LineCmd | null {
  if (Math.abs(dxPx) < LINE_MIN_MOVE) return null;
  const delta = Math.round(dxPx * HU_PER_PX);
  if (delta === 0) return null;
  return { kind: 'TableMoveLine', table: table.at, line, delta };
}

/** 줄 높이 `h`에서 `dy`만큼 끈 새 높이(쪽 px). */
export const rowHeight = (h: number, dy: number): number => Math.min(ROW_HEIGHT_MAX_HU / HU_PER_PX, Math.max(ROW_HEIGHT_MIN_HU / HU_PER_PX, h + dy));

/** 가로 금을 놓을 때 보낼 명령. 3px 안 움직임이면 null. */
export function toRowCmd(table: TableRef, row: number, h: number, dy: number): LineCmd | null {
  if (Math.abs(dy) < LINE_MIN_MOVE) return null;
  return { kind: 'TableRowHeight', table, top: row, bottom: row, height: Math.round(rowHeight(h, dy) * HU_PER_PX) };
}

/**
 * 딱지에 보일 두 이웃 칸의 새 너비(쪽 px). 위 줄부터 보아 처음 만나는 왼쪽 칸과 오른쪽 칸이다.
 * 오른쪽 끝 금이면 right는 null.
 */
export function newWidths(table: Grid, line: number, dx: number): { left: number | null; right: number | null } {
  const first = <T extends { row: number }>(xs: T[]) => [...xs].sort((a, b) => a.row - b.row)[0];
  const l = first(leftOf(table, line));
  const r = first(rightOf(table, line));
  return { left: l ? l.w + dx : null, right: r ? r.w - dx : null };
}

/** 쪽 px → `12.3mm`(1px = 75HU, 1인치 = 7200HU = 25.4mm). */
export function mmText(px: number): string {
  return `${((px * HU_PER_PX * 25.4) / 7200).toFixed(1)}mm`;
}
