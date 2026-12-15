import { describe, expect, it } from 'vitest';
import type { PageBox } from '../protocol';
import {
  BOTTOM_PAD,
  PAGE_GAP,
  TOP_PAD,
  ZOOM_MAX,
  ZOOM_MIN,
  clampZoom,
  currentPage,
  defaultZoom,
  layoutPages,
  visibleRange,
  zoomAround,
} from './layout';

const A4W = 793.7;
const A4H = 1122.5;
const a4 = (n: number): PageBox[] =>
  Array.from({ length: n }, (_, i) => ({ index: i, width: A4W, height: A4H, pageNumber: i + 1 }));

describe('layoutPages', () => {
  it('stacks_with_gap', () => {
    const { slots, totalHeight } = layoutPages(a4(3), 1, 1200);
    expect(slots).toHaveLength(3);
    expect(slots[0].top).toBe(TOP_PAD);
    expect(slots[1].top).toBeCloseTo(TOP_PAD + A4H + PAGE_GAP, 6);
    expect(totalHeight).toBeCloseTo(TOP_PAD + 3 * A4H + 2 * PAGE_GAP + BOTTOM_PAD, 6);
  });

  it('applies zoom to slot size and height', () => {
    const { slots, totalHeight } = layoutPages(a4(2), 0.5, 1200);
    expect(slots[0].width).toBeCloseTo(A4W / 2, 6);
    expect(slots[0].height).toBeCloseTo(A4H / 2, 6);
    expect(totalHeight).toBeCloseTo(TOP_PAD + 2 * (A4H / 2) + PAGE_GAP + BOTTOM_PAD, 6);
  });

  it('mixed_page_sizes_center_and_stack', () => {
    const pages: PageBox[] = [
      { index: 0, width: A4W, height: A4H, pageNumber: 1 },
      { index: 1, width: 1122.5, height: 793.7, pageNumber: 2 },
    ];
    const wide = layoutPages(pages, 1, 1600);
    expect(wide.slots[0].left).toBeCloseTo((1600 - A4W) / 2, 6);
    expect(wide.slots[1].left).toBeCloseTo((1600 - 1122.5) / 2, 6);
    expect(wide.slots[1].top).toBeGreaterThanOrEqual(wide.slots[0].top + wide.slots[0].height);
    expect(wide.totalWidth).toBe(1600);

    const narrow = layoutPages(pages, 1, 800);
    expect(narrow.slots[1].left).toBe(24);
    expect(narrow.slots[0].left).toBe(24);
    expect(narrow.totalWidth).toBeCloseTo(1122.5 + 48, 6);
    expect(narrow.slots[1].top).toBeGreaterThanOrEqual(narrow.slots[0].top + narrow.slots[0].height);
  });

  it('handles empty', () => {
    const r = layoutPages([], 1, 1000);
    expect(r.slots).toEqual([]);
    expect(r.totalWidth).toBe(1000);
    expect(r.totalHeight).toBe(TOP_PAD + BOTTOM_PAD);
  });
});

describe('visibleRange', () => {
  const { slots } = layoutPages(a4(100), 1, 1200);
  it('visible_range_with_overscan', () => {
    const vh = 900;
    const st = slots[50].top - 100;
    const r = visibleRange(slots, st, vh)!;
    expect(r).not.toBeNull();
    // 앞뒤 한 화면을 포함
    expect(slots[r.first].top + slots[r.first].height).toBeGreaterThan(st - vh);
    expect(slots[r.last].top).toBeLessThan(st + 2 * vh);
    expect(r.first).toBeLessThanOrEqual(50);
    expect(r.last).toBeGreaterThanOrEqual(50);
    // 범위 밖 쪽이 없다
    if (r.first > 0) {
      const p = slots[r.first - 1];
      expect(p.top + p.height).toBeLessThanOrEqual(st - vh);
    }
    if (r.last < slots.length - 1) expect(slots[r.last + 1].top).toBeGreaterThanOrEqual(st + 2 * vh);
    // 위쪽 한 화면(900)은 쪽 하나(1122)보다 작아 앞 쪽(49)이 걸린다
    expect(r.first).toBe(49);
  });
  it('is null for no pages', () => {
    expect(visibleRange([], 0, 900)).toBeNull();
  });
  it('covers the top and the bottom', () => {
    expect(visibleRange(slots, 0, 900)!.first).toBe(0);
    const bottom = visibleRange(slots, 1e9, 900)!;
    expect(bottom.last).toBe(99);
  });
  it('overscan 0 gives only visible pages', () => {
    const r = visibleRange(slots, slots[10].top, 500, 0)!;
    expect(r).toEqual({ first: 10, last: 10 });
  });
});

describe('currentPage', () => {
  const { slots } = layoutPages(a4(5), 1, 1200);
  it('current_page_middle_line', () => {
    const vh = 800;
    expect(currentPage(slots, 0, vh)).toBe(0);
    // 가운데 선이 3쪽(index 2) 안에 있게
    const st = slots[2].top + 300 - vh / 2;
    expect(currentPage(slots, st, vh)).toBe(2);
  });
  it('picks the nearest page when the middle line is in a gap or padding', () => {
    const vh = 100;
    // 쪽 0 아래 틈 가운데 근처, 쪽 0 쪽이 더 가깝다
    const gapY = slots[0].top + slots[0].height + 4;
    expect(currentPage(slots, gapY - vh / 2, vh)).toBe(0);
    const gapY2 = slots[1].top - 4;
    expect(currentPage(slots, gapY2 - vh / 2, vh)).toBe(1);
    expect(currentPage(slots, -500, vh)).toBe(0);
    expect(currentPage(slots, 1e9, vh)).toBe(4);
  });
  it('returns 0 for no pages', () => {
    expect(currentPage([], 0, 800)).toBe(0);
  });
});

describe('zoom', () => {
  const page: PageBox = { index: 0, width: A4W, height: A4H, pageNumber: 1 };
  it('default_zoom_examples', () => {
    expect(defaultZoom(page, 1440)).toBeCloseTo(1.016, 3);
    expect(defaultZoom(page, 960)).toBeCloseTo(0.677, 3);
    expect(defaultZoom(page, 4000)).toBe(1.25);
    expect(defaultZoom(page, 200)).toBe(0.5);
  });
  it('clampZoom', () => {
    expect(clampZoom(0.01)).toBe(ZOOM_MIN);
    expect(clampZoom(100)).toBe(ZOOM_MAX);
    expect(clampZoom(1.5)).toBe(1.5);
    expect(clampZoom(NaN)).toBe(1);
  });
  it('zoom_around_keeps_anchor', () => {
    const old = { zoom: 1, scrollTop: 1234, scrollLeft: 1000 };
    const anchor = { x: 300, y: 410 };
    for (const nz of [1.1, 2, 0.5, 4, 0.25]) {
      const r = zoomAround(old, nz, anchor);
      const k = nz / old.zoom;
      // 앵커 아래 문서 좌표(확대 1 기준)가 전후로 같다
      const before = { x: (old.scrollLeft + anchor.x) / old.zoom, y: (old.scrollTop + anchor.y) / old.zoom };
      const after = { x: (r.scrollLeft + anchor.x) / nz, y: (r.scrollTop + anchor.y) / nz };
      expect(Math.abs(after.x - before.x) * nz).toBeLessThan(1);
      expect(Math.abs(after.y - before.y) * nz).toBeLessThan(1);
      expect(k).toBeGreaterThan(0);
    }
  });
  it('zoom_around never returns negative scroll', () => {
    const r = zoomAround({ zoom: 1, scrollTop: 0, scrollLeft: 0 }, 0.25, { x: 10, y: 10 });
    expect(r.scrollTop).toBeGreaterThanOrEqual(0);
    expect(r.scrollLeft).toBeGreaterThanOrEqual(0);
  });
});
