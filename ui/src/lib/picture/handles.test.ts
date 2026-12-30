import { describe, expect, test } from 'vitest';
import { HANDLES, OVERLAY_TEXT, cellEdge, move, resize, toCommand } from './handles';
import type { TableCellBox } from '../protocol';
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

describe('크기는 쪽 안에서 멈춘다', () => {
  const page = { width: 794, height: 1123 };
  const box = (r: Rect) => [r.left, r.top, r.width, r.height].map(Math.round);
  const drag = (h: (typeof HANDLES)[number], dx: number, dy: number, from: Rect = start, inline = false, free = false) => box(resize(from, h, dx, dy, inline, free, page));

  test('변은 맞은편에서 쪽 끝까지만 커진다', () => {
    expect(drag('e', 5000, 0)).toEqual([100, 200, 694, 120]);
    expect(drag('s', 0, 5000)).toEqual([100, 200, 160, 923]);
    expect(drag('w', -5000, 0)).toEqual([0, 200, 260, 120]);
    expect(drag('n', 0, -5000)).toEqual([100, 0, 160, 320]);
  });

  test('모서리는 먼저 닿는 쪽 끝에서 멈추고 비율을 지킨다. 아래로만 끌어도 옆이 넘치지 않는다', () => {
    const right: Rect = { left: 600, top: 200, width: 80, height: 60 };
    for (const [dx, dy] of [[5000, 5000], [60, 200]]) expect(drag('se', dx, dy, right)).toEqual([600, 200, 194, 146]);
    expect(drag('nw', -5000, -5000)).toEqual([0, 125, 260, 195]);
    // 글상자는 두 변을 따로 막는다.
    expect(drag('se', 5000, 10, right, false, true)).toEqual([600, 200, 194, 70]);
  });

  test('칸 안의 그림은 칸 끝에 닿으면 핵심부처럼 오른쪽과 아래로 커진다. 줄이는 것은 여느 그림과 같다', () => {
    const at = (h: (typeof HANDLES)[number], dx: number, dy: number, edge: { left: number; top: number }) => box(resize(start, h, dx, dy, false, false, { ...page, ...edge }));
    // 칸 끝에 붙어 있다.
    const stuck = { left: 100, top: 200 };
    expect(at('w', -60, 0, stuck)).toEqual([100, 200, 220, 120]);
    expect(at('nw', -40, -30, stuck)).toEqual([100, 200, 200, 150]);
    expect(at('n', 0, -60, stuck)).toEqual([100, 200, 160, 180]);
    expect(at('w', 40, 0, stuck)).toEqual([140, 200, 120, 120]);
    // 칸 끝까지 30px 남았다.
    expect(at('w', -20, 0, { left: 70, top: 200 })).toEqual([80, 200, 180, 120]);
    expect(at('w', -60, 0, { left: 70, top: 200 })).toEqual([70, 200, 220, 120]);
    // 쪽 끝에서 멈춘다.
    expect(at('w', -900, 0, stuck)).toEqual([100, 200, 694, 120]);
    expect(at('sw', -900, 0, stuck)[0] + at('sw', -900, 0, stuck)[2]).toBeLessThanOrEqual(794);
    expect(at('n', 0, -2000, stuck)).toEqual([100, 200, 160, 923]);
    // 끝을 모르면 지금 자리다. 이미 끝을 넘은 그림도 그렇다.
    expect(at('w', -60, 0, { left: Infinity, top: Infinity })).toEqual([100, 200, 220, 120]);
  });

  test('칸의 끝은 칸의 여백 안쪽이다. 문단이 칸의 맨 위에 있을 때만 위쪽 끝을 안다', () => {
    const cell = { x: 90, y: 190, w: 300, h: 200, align: 'top' } as TableCellBox;
    expect(cellEdge(cell, 0)).toEqual({ left: 90 + 6.8, top: 190 + 1.88 });
    expect(cellEdge(cell, 1).top).toBe(Infinity);
    expect(cellEdge({ ...cell, align: 'middle' }, 0).top).toBe(Infinity);
    expect(cellEdge(undefined, 0)).toEqual({ left: Infinity, top: Infinity });
  });

  test('글자처럼 놓인 그림은 왼쪽 위가 제자리라, 커서 아래로 밀릴 수 있는 높이는 쪽 높이까지다', () => {
    const low: Rect = { left: 100, top: 1000, width: 160, height: 120 };
    expect(drag('s', 0, 5000, low, true)).toEqual([100, 1000, 160, 1123]);
    expect(drag('w', -5000, 0, low, true)).toEqual([100, 1000, 694, 120]);
  });

  test('받을 때 이미 넘친 그림은 지금 크기까지만 되고, 줄이는 것은 된다', () => {
    const over: Rect = { left: 700, top: 200, width: 200, height: 100 };
    expect(drag('se', 50, 50, over)).toEqual([700, 200, 200, 100]);
    expect(drag('e', 50, 0, over)).toEqual([700, 200, 200, 100]);
    expect(drag('se', -100, -50, over)).toEqual([700, 200, 100, 50]);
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
