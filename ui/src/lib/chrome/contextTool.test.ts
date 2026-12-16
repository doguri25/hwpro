import { describe, expect, test } from 'vitest';
import { nextIndex, nextIndex2, placeTool, type ToolItem } from './contextTool';

const view = { left: 0, top: 100, width: 800, height: 600 };
const tool = { width: 200, height: 36 };

describe('placeTool', () => {
  test('above, flips below, clamps horizontally', () => {
    const a = placeTool({ left: 300, top: 300, width: 100, height: 80 }, tool, view, 8);
    expect(a).toEqual({ left: 250, top: 256, below: false });
    // 위에 자리가 없다(보이는 영역 맨 위 가까이).
    const b = placeTool({ left: 300, top: 110, width: 100, height: 80 }, tool, view, 8);
    expect(b).toEqual({ left: 250, top: 198, below: true });
    // 가로 자름
    // 보이는 영역 안쪽 8px 여백까지만 간다.
    expect(placeTool({ left: 0, top: 300, width: 20, height: 20 }, tool, view).left).toBe(8);
    expect(placeTool({ left: 790, top: 300, width: 20, height: 20 }, tool, view).left).toBe(592);
    // 띠가 영역보다 넓으면 왼쪽 여백에 붙인다.
    expect(placeTool({ left: 50, top: 300, width: 20, height: 20 }, { width: 900, height: 36 }, view).left).toBe(8);
    // 영역이 스크롤돼 있어도(view.left가 0이 아님) 같다.
    const scrolled = { left: 400, top: 100, width: 800, height: 600 };
    expect(placeTool({ left: 400, top: 300, width: 10, height: 20 }, tool, scrolled).left).toBe(408);
    expect(placeTool({ left: 1195, top: 300, width: 10, height: 20 }, tool, scrolled).left).toBe(992);
    // 여백 인자를 줄 수 있다.
    expect(placeTool({ left: 0, top: 300, width: 20, height: 20 }, tool, view, 8, 0).left).toBe(0);
  });
});

const items = (d: boolean[]): ToolItem[] => d.map((disabled, i) => ({ id: `i${i}`, label: `l${i}`, disabled }));

describe('nextIndex', () => {
  test('skips disabled and wraps', () => {
    const it = items([false, true, false, false, true]);
    expect(nextIndex(it, 0, 'ArrowRight')).toBe(2);
    expect(nextIndex(it, 3, 'ArrowRight')).toBe(0);
    expect(nextIndex(it, 0, 'ArrowLeft')).toBe(3);
    expect(nextIndex(it, 2, 'ArrowLeft')).toBe(0);
    expect(nextIndex(it, 2, 'Home')).toBe(0);
    expect(nextIndex(it, 0, 'End')).toBe(3);
  });
  test('stays when nothing is enabled or list is empty', () => {
    expect(nextIndex(items([true, true]), 1, 'ArrowRight')).toBe(1);
    expect(nextIndex([], 0, 'End')).toBe(0);
  });
});

describe('nextIndex2', () => {
  const sub = items([true, false, false]);
  test('down enters the first enabled sub item, up returns to main', () => {
    expect(nextIndex2(sub, { row: 0, i: 6, main: 6 }, 'ArrowDown')).toEqual({ row: 1, i: 1, main: 6 });
    expect(nextIndex2(sub, { row: 1, i: 2, main: 6 }, 'ArrowUp')).toEqual({ row: 0, i: 6, main: 6 });
  });
  test('nowhere to go gives null', () => {
    expect(nextIndex2([], { row: 0, i: 0, main: 0 }, 'ArrowDown')).toBeNull();
    expect(nextIndex2(items([true, true]), { row: 0, i: 0, main: 0 }, 'ArrowDown')).toBeNull();
    expect(nextIndex2(sub, { row: 1, i: 1, main: 0 }, 'ArrowDown')).toBeNull();
    expect(nextIndex2(sub, { row: 0, i: 0, main: 0 }, 'ArrowUp')).toBeNull();
  });
});
