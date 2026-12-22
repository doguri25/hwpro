import { describe, expect, test } from 'vitest';
import type { PagePlace } from './geometry';
import { inSelection, isMenuKey, paperMenuItems } from './paperMenu';

const off = (editable: boolean, hasSelection: boolean) =>
  paperMenuItems({ editable, hasSelection }).filter((i) => i.disabled).map((i) => i.id);

describe('paperMenuItems', () => {
  test('켜고 끄기 표', () => {
    expect(paperMenuItems({ editable: true, hasSelection: true }).map((i) => i.label)).toEqual(['잘라내기', '복사', '붙여넣기', '모두 고르기']);
    expect(off(true, true)).toEqual([]);
    expect(off(true, false)).toEqual(['cut', 'copy']);
    expect(off(false, true)).toEqual(['cut', 'paste', 'selectAll']);
    expect(off(false, false)).toEqual(['cut', 'copy', 'paste', 'selectAll']);
  });
});

describe('inSelection', () => {
  const places: PagePlace[] = [
    { page: 0, left: 10, top: 0, scale: 2, width: 200, height: 400 },
    { page: 1, left: 10, top: 500, scale: 2, width: 200, height: 400 },
  ];
  const rects = [
    { page: 0, x: 50, y: 10, width: 40, height: 10 },
    { page: 0, x: 0, y: 20, width: 30, height: 10 },
    { page: 1, x: 0, y: 0, width: 20, height: 10 },
  ];
  test('여러 줄·여러 쪽의 네모 안만 안이다', () => {
    expect(inSelection(places, rects, 10 + 120, 30)).toBe(true);
    expect(inSelection(places, rects, 10 + 30, 50)).toBe(true);
    expect(inSelection(places, rects, 10 + 30, 510)).toBe(true);
    // 첫 줄의 고르기 앞, 둘째 줄의 고르기 뒤, 쪽 사이 틈
    expect(inSelection(places, rects, 10 + 30, 30)).toBe(false);
    expect(inSelection(places, rects, 10 + 120, 50)).toBe(false);
    expect(inSelection(places, rects, 10 + 30, 470)).toBe(false);
    expect(inSelection(places, [], 10, 10)).toBe(false);
  });
});

test('isMenuKey: 메뉴 키와 Shift+F10', () => {
  const k = (key: string, m: Partial<KeyboardEvent> = {}) => isMenuKey({ key, shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, ...m });
  expect(k('ContextMenu')).toBe(true);
  expect(k('F10', { shiftKey: true })).toBe(true);
  expect(k('F10')).toBe(false);
  expect(k('F10', { shiftKey: true, ctrlKey: true })).toBe(false);
});
