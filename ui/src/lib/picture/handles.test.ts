import { describe, expect, test } from 'vitest';
import { HANDLES, OVERLAY_TEXT, move, resize, toCommand } from './handles';
import type { Rect } from '../chrome/contextTool';
import type { PicRef } from '../protocol';

const start: Rect = { left: 100, top: 200, width: 160, height: 120 };
const ref: PicRef = { section: 0, para: 3, cell: [], control: 0 };

describe('resize', () => {
  test('corner keeps ratio, edge one axis, min 8px', () => {
    // 모서리(오른쪽 아래): 비율 4:3 유지, 왼쪽 위 고정.
    const se = resize(start, 'se', 40, 0, false);
    expect(se.left).toBe(100);
    expect(se.top).toBe(200);
    expect(se.width).toBeCloseTo(200);
    expect(se.height).toBeCloseTo(150);
    // 모서리(왼쪽 위): 오른쪽 아래 고정.
    const nw = resize(start, 'nw', -40, -10, false);
    expect(nw.width).toBeCloseTo(200);
    expect(nw.height).toBeCloseTo(150);
    expect(nw.left + nw.width).toBeCloseTo(260);
    expect(nw.top + nw.height).toBeCloseTo(320);
    // 변: 한 축만.
    expect(resize(start, 'e', 30, 50, false)).toEqual({ left: 100, top: 200, width: 190, height: 120 });
    expect(resize(start, 's', 30, 50, false)).toEqual({ left: 100, top: 200, width: 160, height: 170 });
    expect(resize(start, 'w', 30, 50, false)).toEqual({ left: 130, top: 200, width: 130, height: 120 });
    expect(resize(start, 'n', 30, -50, false)).toEqual({ left: 100, top: 150, width: 160, height: 170 });
    // 가장 작게 8px: 변은 그 축만, 반대쪽 변은 그대로.
    expect(resize(start, 'e', -500, 0, false).width).toBe(8);
    const w = resize(start, 'w', 500, 0, false);
    expect(w.width).toBe(8);
    expect(w.left + w.width).toBe(260);
    // 모서리는 비율을 지키며 짧은 변이 8px에서 멈춘다.
    const tiny = resize(start, 'se', -1000, -1000, false);
    expect(tiny.height).toBeCloseTo(8);
    expect(tiny.width).toBeCloseTo(8 * (160 / 120));
    const tinyNe = resize(start, 'ne', -1000, 1000, false);
    expect(tinyNe.left).toBe(100);
    expect(tinyNe.top + tinyNe.height).toBeCloseTo(320);
  });

  test('inline resize anchors top-left even from nw handle', () => {
    const nw = resize(start, 'nw', -40, -30, true);
    expect(nw.left).toBe(100);
    expect(nw.top).toBe(200);
    expect(nw.width).toBeCloseTo(200);
    expect(nw.height).toBeCloseTo(150);
    // 바깥으로 끌면 커지고 안으로 끌면 작아진다(손잡이 방향은 그대로).
    const w = resize(start, 'w', 20, 0, true);
    expect(w).toEqual({ left: 100, top: 200, width: 140, height: 120 });
    const n = resize(start, 'n', 0, -20, true);
    expect(n).toEqual({ left: 100, top: 200, width: 160, height: 140 });
  });
});

describe('move', () => {
  test('move clamps to page', () => {
    const page = { width: 794, height: 1123 };
    expect(move(start, 10, -20, page)).toEqual({ left: 110, top: 180, width: 160, height: 120 });
    expect(move(start, -500, -500, page)).toEqual({ left: 0, top: 0, width: 160, height: 120 });
    expect(move(start, 5000, 5000, page)).toEqual({ left: 794 - 160, top: 1123 - 120, width: 160, height: 120 });
    // 쪽보다 큰 그림은 왼쪽 위에 붙인다.
    expect(move({ left: 0, top: 0, width: 900, height: 50 }, 30, 0, page).left).toBe(0);
  });
});

describe('toCommand', () => {
  test('toCommand rounds to HU and omits unchanged', () => {
    expect(toCommand(ref, start, { ...start }, false)).toBeNull();
    // 이동만: 크기는 null, dx/dy는 HU(1px = 75HU) 반올림.
    expect(toCommand(ref, start, { ...start, left: 110.004, top: 180 }, false)).toEqual({
      kind: 'SetPicture', target: ref, width: null, height: null, natural: false, dx: 750, dy: -1500, placement: null,
    });
    // 크기만.
    expect(toCommand(ref, start, { ...start, width: 200.4, height: 150 }, false)).toEqual({
      kind: 'SetPicture', target: ref, width: 15030, height: 11250, natural: false, dx: 0, dy: 0, placement: null,
    });
    // 왼쪽 위 손잡이(떠 있는 그림): 크기와 자리가 함께.
    const nw = resize(start, 'nw', -40, -30, false);
    expect(toCommand(ref, start, nw, false)).toMatchObject({ width: 15000, height: 11250, dx: -3000, dy: -2250 });
    // 글자처럼: 자리는 보내지 않는다.
    expect(toCommand(ref, start, { ...start, left: 150 }, true)).toBeNull();
    expect(toCommand(ref, start, { ...start, left: 150, width: 170 }, true)).toMatchObject({ width: 12750, height: 9000, dx: 0, dy: 0 });
    // 반올림하면 같은 값이면 바뀐 것이 아니다.
    expect(toCommand(ref, start, { ...start, left: 100.001, width: 160.001 }, false)).toBeNull();
  });
});

test('handle labels follow the glossary', () => {
  expect(HANDLES).toEqual(['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w']);
  expect(HANDLES.map((h) => OVERLAY_TEXT.handles[h])).toEqual([
    '크기 조절: 왼쪽 위', '크기 조절: 위', '크기 조절: 오른쪽 위', '크기 조절: 오른쪽',
    '크기 조절: 오른쪽 아래', '크기 조절: 아래', '크기 조절: 왼쪽 아래', '크기 조절: 왼쪽',
  ]);
  expect(OVERLAY_TEXT.locked).toBe('잠긴 그림입니다. 고칠 수 없습니다.');
});
