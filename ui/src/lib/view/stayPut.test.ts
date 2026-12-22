import { describe, expect, test } from 'vitest';
import { currentPage, type Slot } from './layout';
import { spotOf, topOf } from './stayPut';

const VH = 800;
/** 높이 `h`인 쪽 `n`장(처음 96px, 틈 28px). */
const pages = (n: number, h: number): Slot[] => Array.from({ length: n }, (_, i) => ({ index: i, top: 96 + i * (h + 28), left: 0, width: 100, height: h }));

describe('보던 자리 지키기', () => {
  test('커서가 화면에 있었으면 다른 쪽으로 옮겨 가도 같은 높이에 둔다', () => {
    const before = spotOf(pages(3, 1000), { top: 1500, height: 20 }, 1200, VH)!;
    expect(before.caretY).toBe(300);
    expect(topOf(before, pages(4, 700), { top: 1810, height: 20 }, VH)).toBe(1510);
    // 문서 처음보다 위로는 가지 않는다.
    expect(topOf(before, pages(4, 700), { top: 200, height: 20 }, VH)).toBe(0);
    // 바뀐 커서 자리를 모르면 쪽을 지킨다.
    expect(currentPage(pages(4, 700), topOf(before, pages(4, 700), null, VH)!, VH)).toBe(1);
  });

  test('커서가 화면 밖(또는 끝이 잘림)이면 보던 쪽을 지킨다', () => {
    const slots = pages(3, 1000);
    for (const caret of [null, { top: 100, height: 20 }, { top: 2090, height: 20 }]) {
      const spot = spotOf(slots, caret, 1300, VH)!; // 둘째 쪽(1124~2124)의 57.6%가 가운데
      expect(spot).toMatchObject({ caretY: null, page: 1 });
      expect(topOf(spot, pages(3, 1500), caret, VH)).toBeCloseTo(1624 + 0.576 * 1500 - 400);
      expect(topOf(spot, slots, caret, VH)).toBeCloseTo(1300);
    }
  });

  test('쪽의 위 끝이 보였으면 그 높이에 둔다', () => {
    const slots = pages(3, 1000);
    const at = slots[1].top - 96;
    expect(topOf(spotOf(slots, null, at, VH)!, pages(3, 700), null, VH)).toBe(pages(3, 700)[1].top - 96);
    expect(topOf(spotOf(slots, null, 0, VH)!, pages(3, 700), null, VH)).toBe(0);
  });

  test('쪽이 아주 낮아져도 보던 쪽 번호가 바뀌지 않는다', () => {
    const slots = pages(5, 1000);
    for (const from of [500, 1000, 1500, 2000, 2600]) {
      const spot = spotOf(slots, null, from, VH)!;
      for (const h of [400, 700, 1600]) {
        const next = pages(5, h);
        expect(currentPage(next, topOf(spot, next, null, VH)!, VH), `${from} ${h}`).toBe(spot.page);
      }
    }
  });

  test('보던 쪽이 없어졌으면 마지막 쪽을 본다', () => {
    const slots = pages(5, 1000);
    const spot = spotOf(slots, null, slots[4].top - 96, VH)!;
    expect(spot.page).toBe(4);
    expect(topOf(spot, pages(2, 1000), null, VH)).toBe(1124 - 96);
    expect(spotOf([], null, 0, VH)).toBeNull();
    expect(topOf(spot, [], null, VH)).toBeNull();
  });
});
