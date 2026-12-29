// 표 옮기기와 크기 손잡이의 계산(순수 함수). 자리와 크기는 쪽 px이고, 보낼 때만 HU로 바꾼다.
// 글 사이에 놓인 표(글자처럼, 자리 차지)는 끌면 문단 사이로 옮기고, 둘러싸기 표는 놓은 자리로 간다.
import { HU_PER_PX, TABLE_SIDE_HU, type EditCmd, type TableItem } from '../protocol';
import { LINE_MIN_MOVE } from './lineDrag';

/** 손잡이가 내는 명령. */
export type SeatCmd = Extract<EditCmd, { kind: 'TableSet' | 'TableMove' }>;

/** 문단 사이의 놓을 자리. `x`·`y`·`w`는 놓일 곳을 보이는 선(쪽 px)이다. */
export interface DropSpot {
  para: number;
  after: boolean;
  page: number;
  x: number;
  y: number;
  w: number;
}

const hu = (px: number): number => Math.round(px * HU_PER_PX) + 0;

/**
 * 크기 손잡이를 `dx`·`dy` 끈 새 크기. 표의 변이 가질 수 있는 크기를 벗어나지 않고, 어느 칸도 가장 좁은 너비보다 좁아지지 않고, 놓일 자리보다 넓어지지 않는다. `tall`이 거짓이면(여러
 * 쪽에 걸친 표) 높이는 그대로다.
 */
export function sized(t: TableItem, dx: number, dy: number, tall: boolean): { w: number; h: number } {
  const least = t.w * Math.min(1, Math.max(0, ...t.cells.map((c) => (c.w > 0 ? c.minW / c.w : 0))));
  const most = Math.max(t.w, t.placeW);
  const [min, max] = [TABLE_SIDE_HU.min / HU_PER_PX, TABLE_SIDE_HU.max / HU_PER_PX];
  const side = (px: number) => Math.min(max, Math.max(min, px));
  return { w: side(Math.min(most, Math.max(least, t.w + dx))), h: tall ? side(Math.max(t.rows, t.h + dy)) : t.h };
}

/** 크기 손잡이를 놓을 때 보낼 명령. 바뀐 변만 싣고, 3px 안 움직임이면 null. */
export function sizeCmd(t: TableItem, to: { w: number; h: number }): SeatCmd | null {
  const wide = Math.abs(to.w - t.w) >= LINE_MIN_MOVE;
  const high = Math.abs(to.h - t.h) >= LINE_MIN_MOVE;
  if (!wide && !high) return null;
  return { kind: 'TableSet', table: t.at, ...(wide && { width: hu(to.w) }), ...(high && { height: hu(to.h) }), dx: 0, dy: 0 };
}

/** 끄는 표가 그대로 따라오는가(놓은 자리로 간다). 아니면 문단 사이의 놓을 자리를 찾는다. */
export const floats = (t: TableItem, page: number): boolean => t.placement === 'wrap' && page === t.page;

/** 끈 만큼을 종이 안으로 막는다. 자리를 차지하는 표는 가로로만 밀린다. */
export function shift(t: TableItem, dx: number, dy: number, page: { width: number; height: number }): { dx: number; dy: number } {
  const within = (d: number, at: number, size: number, max: number) => Math.max(-at, Math.min(d, Math.max(-at, max - size - at)));
  return {
    dx: t.placement === 'inline' ? 0 : within(dx, t.x, t.w, page.width),
    dy: t.placement === 'wrap' ? within(dy, t.y, t.h, page.height) : 0,
  };
}

/** 옮기기 손잡이를 놓을 때 보낼 명령. `by`는 `shift`가 막은 거리, `spot`은 문단 사이의 놓을 자리(제자리면 null). */
export function moveCmd(t: TableItem, page: number, by: { dx: number; dy: number }, spot: DropSpot | null): SeatCmd | null {
  if (!floats(t, page) && spot) return { kind: 'TableMove', table: t.at, para: spot.para, after: spot.after };
  if (page !== t.page) return null;
  const [dx, dy] = [by.dx, by.dy].map((d) => (Math.abs(d) >= LINE_MIN_MOVE ? hu(d) : 0));
  return dx === 0 && dy === 0 ? null : { kind: 'TableSet', table: t.at, dx, dy };
}
