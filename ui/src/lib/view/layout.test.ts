import { describe, expect, it } from 'vitest';
import type { PageBox } from '../protocol';
import {
  BOTTOM_PAD,
  GRID_GAP,
  PAGE_GAP,
  SPREAD_GAP,
  TOP_PAD,
  ZOOM_MAX,
  ZOOM_MIN,
  clampZoom,
  currentPage,
  defaultZoom,
  gridColumns,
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

describe('layoutPages modes', () => {
  const numbered = (n: number): PageBox[] =>
    Array.from({ length: n }, (_, i) => ({ index: i, width: A4W, height: A4H, pageNumber: i + 10 }));

  it('default_mode_is_single', () => {
    const pages = a4(5);
    expect(layoutPages(pages, 0.7, 1300)).toEqual(layoutPages(pages, 0.7, 1300, 'single'));
    // 한 쪽 보기의 칸에는 줄 정보(rowBottom)가 없다: 기존 소비자가 보던 모양 그대로.
    expect(layoutPages(pages, 1, 1200).slots.every((s) => s.rowBottom === undefined)).toBe(true);
  });

  it('double_pairs_pages', () => {
    const { slots, totalHeight, totalWidth } = layoutPages(a4(5), 0.4, 1400, 'double');
    const w = A4W * 0.4;
    const h = A4H * 0.4;
    expect(slots.map((s) => s.index)).toEqual([0, 1, 2, 3, 4]);
    // 0·1이 한 줄, 2·3이 한 줄, 4는 혼자 왼쪽 자리.
    expect(slots[0].top).toBe(TOP_PAD);
    expect(slots[1].top).toBe(slots[0].top);
    expect(slots[2].top).toBeCloseTo(TOP_PAD + h + PAGE_GAP, 6);
    expect(slots[3].top).toBe(slots[2].top);
    expect(slots[4].top).toBeCloseTo(TOP_PAD + 2 * (h + PAGE_GAP), 6);
    expect(slots[4].left).toBe(slots[0].left);
    // 두 쪽이 가운데 틈을 마주 보고, 펼침면은 창 가운데에 온다.
    expect(slots[1].left - (slots[0].left + w)).toBeCloseTo(SPREAD_GAP, 6);
    expect(slots[0].left + w + SPREAD_GAP / 2).toBeCloseTo(1400 / 2, 6);
    expect(slots[2].left).toBeCloseTo(slots[0].left, 6);
    expect(totalWidth).toBe(1400);
    expect(totalHeight).toBeCloseTo(TOP_PAD + 3 * h + 2 * PAGE_GAP + BOTTOM_PAD, 6);
  });

  it('double_widens_canvas_when_spread_does_not_fit', () => {
    const { slots, totalWidth } = layoutPages(a4(2), 1, 900, 'double');
    expect(totalWidth).toBeCloseTo(2 * A4W + SPREAD_GAP + 48, 6);
    expect(slots[0].left).toBeCloseTo(24, 6);
  });

  it('grid_fits_width', () => {
    const zoom = 0.2;
    const vw = 1200;
    const w = A4W * zoom;
    const cols = gridColumns(a4(30), zoom, vw);
    expect(cols).toBeGreaterThan(2);
    // 한 줄에 cols쪽, 더 놓으면 넘친다.
    expect(cols * w + (cols - 1) * GRID_GAP).toBeLessThanOrEqual(vw - 48 + 1e-6);
    expect((cols + 1) * w + cols * GRID_GAP).toBeGreaterThan(vw - 48);
    const { slots, totalWidth } = layoutPages(a4(30), zoom, vw, 'grid');
    expect(totalWidth).toBe(vw);
    const firstRow = slots.filter((s) => s.top === slots[0].top);
    expect(firstRow).toHaveLength(cols);
    for (const s of slots) {
      expect(s.left).toBeGreaterThanOrEqual(24 - 1e-6);
      expect(s.left + s.width).toBeLessThanOrEqual(vw - 24 + 1e-6);
    }
    // 둘째 줄은 첫째 줄 아래, 같은 가로 칸에 겹치지 않게.
    expect(slots[cols].top).toBeCloseTo(slots[0].top + A4H * zoom + PAGE_GAP, 6);
    expect(slots[cols].left).toBeCloseTo(slots[0].left, 6);
    for (let i = 1; i < cols; i++) expect(slots[i].left).toBeGreaterThanOrEqual(slots[i - 1].left + w);
  });

  it('grid_has_at_least_one_column_and_few_pages_are_centered', () => {
    expect(gridColumns(a4(3), 1, 300)).toBe(1);
    const { slots } = layoutPages(a4(2), 0.2, 1200, 'grid');
    const w = A4W * 0.2;
    const used = 2 * w + GRID_GAP;
    expect(slots[0].left).toBeCloseTo((1200 - used) / 2, 6);
  });

  it('page_numbers_same_in_all_modes', () => {
    const pages = numbered(7);
    for (const mode of ['single', 'double', 'grid'] as const) {
      const { slots } = layoutPages(pages, 0.25, 1300, mode);
      expect(slots.map((s) => s.index)).toEqual(pages.map((p) => p.index));
      // 칸 크기는 쪽 크기×확대 그대로: 쪽 나눔(쪽 크기)이 보기마다 같다.
      for (const s of slots) {
        expect(s.width).toBeCloseTo(A4W * 0.25, 6);
        expect(s.height).toBeCloseTo(A4H * 0.25, 6);
      }
    }
  });

  it('empty_pages_in_every_mode', () => {
    for (const mode of ['single', 'double', 'grid'] as const) {
      const r = layoutPages([], 1, 1000, mode);
      expect(r.slots).toEqual([]);
      expect(r.totalWidth).toBe(1000);
      expect(r.totalHeight).toBe(TOP_PAD + BOTTOM_PAD);
    }
  });

  it('visible_range_and_current_page_work_by_row', () => {
    const { slots } = layoutPages(a4(40), 0.2, 1200, 'grid');
    const rowTops = [...new Set(slots.map((s) => s.top))];
    expect(rowTops.length).toBeGreaterThan(2);
    // 둘째 줄이 화면 가운데에 오게: 현재 쪽은 그 줄(왼쪽부터)에 있다.
    const vh = 100;
    const st = rowTops[1] + 20 - vh / 2;
    const cur = currentPage(slots, st, vh);
    expect(slots[cur].top).toBe(rowTops[1]);
    // 보이는 범위는 줄 단위로 넓어도 화면 밖 줄을 빼먹지 않는다.
    const r = visibleRange(slots, rowTops[1] + 20, vh, 0)!;
    expect(slots[r.first].top).toBe(rowTops[1]);
    expect(slots[r.last].top).toBe(rowTops[1]);
    expect(r.last - r.first + 1).toBe(slots.filter((s) => s.top === rowTops[1]).length);
  });

  it('double_row_with_mixed_heights_keeps_tall_page_visible', () => {
    const pages: PageBox[] = [
      { index: 0, width: 600, height: 1000, pageNumber: 1 },
      { index: 1, width: 600, height: 300, pageNumber: 2 },
      { index: 2, width: 600, height: 300, pageNumber: 3 },
    ];
    const { slots } = layoutPages(pages, 1, 1400, 'double');
    // 줄 높이는 큰 쪽 기준: 작은 쪽 아래로 스크롤해도 큰 쪽(0)이 보이는 범위에 남는다.
    const r = visibleRange(slots, slots[0].top + 500, 200, 0)!;
    expect(r.first).toBe(0);
  });
});
