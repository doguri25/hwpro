// 쪽 번호 판의 계산(그리기는 PageNumberTool.svelte): 자리·모양 목록, 고른 칸이 만드는 값, 화살표 이동.
import type { PageNumberState } from '../protocol';

/** 자리와 모양. `pos` 0은 없음. */
export type NumberLook = Pick<PageNumberState, 'pos' | 'style' | 'dash'>;

/** 고를 수 있는 여섯 자리(HWP 표 150). 앞 셋이 종이 위쪽 줄, 뒤 셋이 아래쪽 줄이다. */
export const SPOTS: readonly { pos: number; label: string }[] = [
  { pos: 1, label: '왼쪽 위' },
  { pos: 2, label: '가운데 위' },
  { pos: 3, label: '오른쪽 위' },
  { pos: 4, label: '왼쪽 아래' },
  { pos: 5, label: '가운데 아래' },
  { pos: 6, label: '오른쪽 아래' },
];

/** 번호 모양(HWP 표 134)의 첫 번호. */
const FIRST = ['1', '①', 'Ⅰ', 'ⅰ', 'A', 'a', 'Ⓐ', 'ⓐ', '가', '㉮', 'ㄱ', '㉠', '일', '一', '㊀', '갑', '甲'];

/** 그 모양의 첫 번호 견본(`- 1 -`). */
export function sample(style: number, dash: boolean): string {
  const n = FIRST[style] ?? '1';
  return dash ? `- ${n} -` : n;
}

/** 고를 수 있는 모양. 처음 것이 새로 넣을 때의 모양이다(한컴 한글의 처음 값과 같다). */
export const LOOKS: readonly { style: number; dash: boolean }[] = [
  { style: 0, dash: true },
  { style: 0, dash: false },
  { style: 1, dash: false },
  { style: 2, dash: false },
  { style: 8, dash: false },
];

/** 종이의 가로 자리(0~1)에서 가까운 아래쪽 자리. */
export const nearSpot = (ratio: number): number => (ratio < 1 / 3 ? 4 : ratio > 2 / 3 ? 6 : 5);

/** 판의 칸: 윗줄은 위쪽 자리 셋과 모양들, 아랫줄은 아래쪽 자리 셋과 없애기. */
export type Cell = { kind: 'spot'; pos: number } | { kind: 'look'; style: number; dash: boolean } | { kind: 'remove' };
export const ROWS: readonly (readonly Cell[])[] = [
  [...SPOTS.slice(0, 3).map((s): Cell => ({ kind: 'spot', pos: s.pos })), ...LOOKS.map((l): Cell => ({ kind: 'look', ...l }))],
  [...SPOTS.slice(3).map((s): Cell => ({ kind: 'spot', pos: s.pos })), { kind: 'remove' }],
];

/** 칸을 고르면 될 값. 자리는 지금 모양을, 모양은 지금 자리를 지킨다. 아직 없으면 `near` 자리에 처음 모양으로 넣는다. */
export function picked(cell: Cell, now: NumberLook, near: number): NumberLook {
  if (cell.kind === 'remove') return { pos: 0, style: 0, dash: false };
  if (cell.kind === 'look') return { pos: now.pos || near, style: cell.style, dash: cell.dash };
  return now.pos ? { ...now, pos: cell.pos } : { ...LOOKS[0], pos: cell.pos };
}

/** 지금 값과 같은 칸인가. */
export function isOn(cell: Cell, now: NumberLook): boolean {
  if (now.pos === 0 || cell.kind === 'remove') return false;
  return cell.kind === 'spot' ? cell.pos === now.pos : cell.style === now.style && cell.dash === now.dash;
}

/** 화살표·Home·End로 옮길 칸. 끝에서 멈춘다. 받지 않는 글쇠면 null. */
export function moveCell(row: number, col: number, key: string): { row: number; col: number } | null {
  const last = ROWS[row].length - 1;
  switch (key) {
    case 'ArrowLeft':
      return { row, col: Math.max(0, col - 1) };
    case 'ArrowRight':
      return { row, col: Math.min(last, col + 1) };
    case 'Home':
      return { row, col: 0 };
    case 'End':
      return { row, col: last };
    case 'ArrowUp':
      return { row: 0, col };
    case 'ArrowDown':
      return { row: 1, col: Math.min(col, ROWS[1].length - 1) };
    default:
      return null;
  }
}
