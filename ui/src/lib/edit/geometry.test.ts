import { describe, expect, it } from 'vitest';
import {
  caretBox,
  firstOnPages,
  matchBoxes,
  nearestRects,
  picBox,
  placesFrom,
  scrollToReveal,
  selBoxes,
  toPage,
  toScreen,
  type PagePlace,
} from './geometry';

function twoPages(scale: number): PagePlace[] {
  // 쪽 크기 800x1000(쪽 좌표), 쪽 사이 틈 28px(화면)
  const w = 800 * scale;
  const h = 1000 * scale;
  return [
    { page: 0, left: 50, top: 100, scale, width: w, height: h },
    { page: 1, left: 50, top: 100 + h + 28, scale, width: w, height: h },
  ];
}

describe('toPage / toScreen', () => {
  for (const scale of [0.5, 1, 2]) {
    it(`toPage inverts toScreen (scale ${scale})`, () => {
      const places = twoPages(scale);
      for (const p of places) {
        const s = toScreen(p, 123.5, 456.25);
        const back = toPage(places, s.x, s.y)!;
        expect(back.page).toBe(p.page);
        expect(back.x).toBeCloseTo(123.5, 6);
        expect(back.y).toBeCloseTo(456.25, 6);
      }
    });
  }

  it('gap between pages maps to nearest page', () => {
    const places = twoPages(1); // 쪽0: 100~1100, 쪽1: 1128~2128
    expect(toPage(places, 100, 1105)!.page).toBe(0);
    expect(toPage(places, 100, 1122)!.page).toBe(1);
  });

  it('clamps into the nearest page', () => {
    const places = twoPages(1);
    const above = toPage(places, 10, 0)!; // 첫 쪽 위·왼쪽 바깥
    expect(above).toEqual({ page: 0, x: 0, y: 0 });
    const right = toPage(places, 5000, 500)!;
    expect(right.page).toBe(0);
    expect(right.x).toBe(800);
    expect(right.y).toBe(400);
    const below = toPage(places, 100, 9999)!;
    expect(below).toEqual({ page: 1, x: 50, y: 1000 });
  });

  it('returns null without pages', () => {
    expect(toPage([], 1, 1)).toBeNull();
  });
});

describe('caretBox / selBoxes', () => {
  it('caretBox scales and offsets', () => {
    const places = twoPages(2);
    expect(caretBox(places, { page: 0, x: 10, y: 20, height: 16 })).toEqual({ left: 70, top: 140, height: 32 });
    expect(caretBox(places, { page: 7, x: 0, y: 0, height: 1 })).toBeNull();
  });

  it('selBoxes scales', () => {
    const places = twoPages(0.5);
    const boxes = selBoxes(places, [
      { page: 0, x: 100, y: 200, width: 300, height: 20 },
      { page: 9, x: 0, y: 0, width: 1, height: 1 }, // 없는 쪽은 건너뜀
    ]);
    expect(boxes).toEqual([{ left: 100, top: 200, width: 150, height: 10 }]);
  });
});

describe('placesFrom', () => {
  it('maps layout slots to places', () => {
    const places = placesFrom(
      [{ index: 3, top: 96, left: 24, width: 400, height: 500 }],
      0.5,
    );
    expect(places).toEqual([{ page: 3, left: 24, top: 96, scale: 0.5, width: 400, height: 500 }]);
  });
});

describe('scrollToReveal', () => {
  it('returns null when already visible', () => {
    expect(scrollToReveal(0, 800, 300, 20)).toBeNull();
  });
  it('scrolls down when below', () => {
    // 보이는 칸 0~800, 커서 780~800 → 아래 여백 48을 두려면 800+48-800 = 48
    expect(scrollToReveal(0, 800, 780, 20)).toBe(780 + 20 + 48 - 800);
  });
  it('scrolls up when above', () => {
    expect(scrollToReveal(500, 800, 480, 20)).toBe(480 - 48);
  });
  it('never goes negative', () => {
    expect(scrollToReveal(100, 800, 10, 20)).toBe(0);
  });
});

describe('matchBoxes', () => {
  const places2: PagePlace[] = [
    { page: 0, left: 10, top: 20, scale: 2, width: 800, height: 1100 },
    { page: 1, left: 10, top: 1200, scale: 2, width: 800, height: 1100 },
  ];
  it('boxes on two pages', () => {
    const r = matchBoxes(places2, [
      { page: 0, x: 500, y: 1080, width: 40, height: 20 },
      { page: 1, x: 72, y: 72, width: 30, height: 20 },
    ]);
    expect(r.boxes).toHaveLength(2);
    expect(r.boxes[1]).toEqual({ left: 10 + 72 * 2, top: 1200 + 72 * 2, width: 60, height: 40 });
    expect(r.tail).toEqual({ left: r.boxes[1].left + r.boxes[1].width, top: r.boxes[1].top, height: r.boxes[1].height });
  });
  it('boxes skip pages not laid out', () => {
    const r = matchBoxes(places2.slice(0, 1), [
      { page: 0, x: 5, y: 5, width: 10, height: 10 },
      { page: 3, x: 5, y: 5, width: 10, height: 10 },
    ]);
    expect(r.boxes).toHaveLength(1);
    expect(r.tail).toEqual({ left: r.boxes[0].left + r.boxes[0].width, top: r.boxes[0].top, height: r.boxes[0].height });
  });
  it('no visible page gives no boxes and no tail', () => {
    expect(matchBoxes(places2, [{ page: 9, x: 0, y: 0, width: 1, height: 1 }])).toEqual({ boxes: [], tail: null });
  });
});

describe('쪽마다 그려지는 것의 네모', () => {
  // 쪽 0~9: 높이 1000, 틈 28. 쪽마다 머리말 한 곳이 두 줄이다.
  const ten: PagePlace[] = Array.from({ length: 10 }, (_, page) => ({ page, left: 0, top: 24 + page * 1028, scale: 1, width: 800, height: 1000 }));
  const line = (page: number, y: number) => ({ page, x: 100, y, width: 40, height: 20 });
  const rects = [3, 4, 5, 6].flatMap((p) => [line(p, 60), line(p, 80)]);
  it('쪽마다 첫 네모', () => {
    expect(firstOnPages(rects).map((r) => [r.page, r.y])).toEqual([[3, 60], [4, 60], [5, 60], [6, 60]]);
    expect(firstOnPages([])).toEqual([]);
  });
  it('이미 보이는 쪽의 것을 고른다', () => {
    const near = (top: number) => nearestRects(ten, rects, top, 800, 140).map((r) => [r.page, r.y]);
    // 5쪽 머리에 있다: 앞 쪽의 것이 아니다.
    expect(near(ten[5].top - 100)).toEqual([[5, 60], [5, 80]]);
    // 4쪽의 아래와 5쪽의 머리말이 함께 보인다.
    expect(near(ten[5].top - 400)).toEqual([[5, 60], [5, 80]]);
    // 어느 것도 안 보이면 덜 움직이는 쪽.
    expect(near(ten[5].top + 150)[0]).toEqual([5, 60]);
    expect(near(ten[5].top + 250)[0]).toEqual([6, 60]);
    // 아는 쪽보다 앞이나 뒤에 있으면 끝의 것.
    expect(near(0)[0]).toEqual([3, 60]);
    expect(near(ten[9].top)[0]).toEqual([6, 60]);
  });
  it('배치된 쪽이 없으면 없다', () => expect(nearestRects([], rects, 0, 800, 140)).toEqual([]));
});

describe('picBox', () => {
  const item = {
    at: { section: 0, para: 0, cell: [], control: 0 }, anchor: { section: 0, para: 0, offset: 0, cell: [] },
    page: 1, x: 100, y: 200, width: 160, height: 120, placement: 'wrap' as const, z: 1, natural: null, locked: false, over: [],
  };
  it('maps a picture to the scroll content box of its page', () => {
    const places = twoPages(0.5);
    expect(picBox(places, item)).toEqual({ left: 50 + 50, top: places[1].top + 100, width: 80, height: 60 });
  });
  it('is null when the page is not placed', () => {
    expect(picBox(twoPages(1).slice(0, 1), item)).toBeNull();
  });
});
