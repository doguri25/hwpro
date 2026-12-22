import { describe, expect, test } from 'vitest';
import { LOOKS, ROWS, isOn, moveCell, nearSpot, picked, sample, type Cell, type NumberLook } from './pageNumber';

const NONE: NumberLook = { pos: 0, style: 0, dash: false };
const spot = (pos: number): Cell => ({ kind: 'spot', pos });

describe('쪽 번호 판의 계산', () => {
  test('두 줄: 위쪽 자리 셋과 모양, 아래쪽 자리 셋과 없애기', () => {
    expect(ROWS[0].map((c) => (c.kind === 'spot' ? c.pos : c.kind === 'look' ? sample(c.style, c.dash) : c.kind))).toEqual([1, 2, 3, '- 1 -', '1', '①', 'Ⅰ', '가']);
    expect(ROWS[1].map((c) => (c.kind === 'spot' ? c.pos : c.kind))).toEqual([4, 5, 6, 'remove']);
  });

  test('없을 때 자리를 고르면 처음 모양, 모양을 고르면 누른 자리에 넣는다', () => {
    expect(picked(spot(6), NONE, 5)).toEqual({ pos: 6, style: 0, dash: true });
    expect(picked({ kind: 'look', style: 1, dash: false }, NONE, 4)).toEqual({ pos: 4, style: 1, dash: false });
    expect(LOOKS[0]).toEqual({ style: 0, dash: true });
  });

  test('있으면 자리는 모양을, 모양은 자리를 지킨다(판에 없는 모양과 자리도)', () => {
    expect(picked(spot(1), { pos: 5, style: 129, dash: true }, 5)).toEqual({ pos: 1, style: 129, dash: true });
    expect(picked({ kind: 'look', style: 8, dash: false }, { pos: 8, style: 0, dash: true }, 5)).toEqual({ pos: 8, style: 8, dash: false });
    expect(picked({ kind: 'remove' }, { pos: 5, style: 0, dash: true }, 5)).toEqual({ pos: 0, style: 0, dash: false });
  });

  test('눌린 칸', () => {
    const now = { pos: 5, style: 0, dash: true };
    expect(ROWS.flat().filter((c) => isOn(c, now))).toEqual([{ kind: 'look', style: 0, dash: true }, spot(5)]);
    expect(ROWS.flat().some((c) => isOn(c, NONE))).toBe(false);
    // 판에 없는 짝(줄표를 두른 ①)은 모양 칸이 눌리지 않는다.
    expect(ROWS.flat().filter((c) => isOn(c, { pos: 5, style: 1, dash: true }))).toEqual([spot(5)]);
  });

  test('누른 곳에서 가까운 자리', () => {
    expect([0, 0.3, 0.5, 0.7, 1].map(nearSpot)).toEqual([4, 4, 5, 6, 6]);
  });

  test('화살표: 끝에서 멈추고, 모양 줄에서 아래로 가면 없애기', () => {
    expect(moveCell(0, 0, 'ArrowLeft')).toEqual({ row: 0, col: 0 });
    expect(moveCell(1, 1, 'ArrowUp')).toEqual({ row: 0, col: 1 });
    expect(moveCell(0, 7, 'ArrowRight')).toEqual({ row: 0, col: 7 });
    expect(moveCell(0, 6, 'ArrowDown')).toEqual({ row: 1, col: 3 });
    expect(moveCell(1, 3, 'Home')).toEqual({ row: 1, col: 0 });
    expect(moveCell(0, 2, 'End')).toEqual({ row: 0, col: 7 });
    expect(moveCell(0, 2, 'Enter')).toBeNull();
  });
});
