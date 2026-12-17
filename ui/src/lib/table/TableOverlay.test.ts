import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { PagePlace } from '../edit/geometry';
import type { Backend, DocTables, TableCellBox, TableRef } from '../protocol';
import TableOverlay from './TableOverlay.svelte';
import { TableSession } from './tableSession.svelte';

const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));
let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

const ref0: TableRef = { section: 0, para: 1, cell: [], control: 0 };
const pos = { section: 0, para: 1, offset: 0, cell: [] };
const box = (row: number, col: number, y: number): TableCellBox => ({
  row, col, rowSpan: 1, colSpan: 1, x: 100 + col * 100, y, w: 100, h: 20, minW: 20, start: pos, end: pos,
});

/** 0쪽에 0·1줄, 1쪽에 1·2줄이 실린 3×2 표. */
const splitBackend = {
  async tables(_d: string, pages: number[]): Promise<DocTables> {
    return {
      docId: 'd',
      revision: 1,
      pages: pages.map((page) => ({
        page,
        tables:
          page > 1 ? []
          : [{
              at: ref0, anchor: pos, page, x: 100, y: 0, w: 200, h: 100, rows: 3, cols: 2, depth: 0, placeW: 600, locked: false,
              cells: page === 0 ? [box(0, 0, 900), box(0, 1, 900), box(1, 0, 920), box(1, 1, 920)] : [box(1, 0, 40), box(1, 1, 40), box(2, 0, 60), box(2, 1, 60)],
            }],
      })),
    };
  },
} as unknown as Backend;

const places: PagePlace[] = [
  { page: 0, left: 10, top: 0, scale: 2, width: 1588, height: 2246 },
  { page: 1, left: 10, top: 2300, scale: 2, width: 1588, height: 2246 },
];

function mountOverlay(session: TableSession, extra: Record<string, unknown> = {}) {
  const parent = document.createElement('div');
  document.body.append(parent);
  const comp = mount(TableOverlay, { target: parent, props: { places, session, ...extra } });
  flushSync();
  cleanup.push(() => void unmount(comp));
  return parent;
}

const painted = (parent: HTMLElement) => [...parent.querySelectorAll<HTMLElement>('[data-testid="table-cell-sel"]')];

describe('TableOverlay', () => {
  test('selection paints on both pages', async () => {
    const s = new TableSession(splitBackend, 'd');
    s.want([0], 1);
    await wait();
    const parent = mountOverlay(s);
    expect(painted(parent)).toHaveLength(0);
    s.adopt({ table: ref0, range: { top: 0, left: 1, bottom: 2, right: 1 } });
    flushSync();
    const boxes = painted(parent);
    expect(boxes.map((b) => b.dataset.page)).toEqual(['0', '0', '1', '1']);
    // 화면 자리 = 쪽 자리 + 쪽 px × 배율
    expect(boxes.map((b) => parseFloat(b.style.top))).toEqual([1800, 1840, 2380, 2420]);
    expect(boxes.every((b) => parseFloat(b.style.left) === 410 && parseFloat(b.style.width) === 200)).toBe(true);
    // 배치되지 않은 쪽은 칠하지 않는다.
    const one = mountOverlay(s, { places: [places[1]] });
    expect(painted(one).map((b) => b.dataset.page)).toEqual(['1', '1']);
  });

  test('overlay announces 칸 2줄 3칸 고름', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const docId = fake.addTableSample('t.hwp').docId;
    const s = new TableSession(fake, docId);
    s.want([0], 0);
    await wait();
    const parent = mountOverlay(s, { places: [places[0]] });
    const live = parent.querySelector<HTMLElement>('[data-testid="table-live"]')!;
    expect(live.getAttribute('aria-live')).toBe('polite');
    expect(live.textContent).toBe('');
    const t = s.items.get(0)![0];
    s.adopt({ table: t.at, range: { top: 1, left: 0, bottom: 2, right: 2 } });
    flushSync();
    expect(live.textContent).toBe('칸 2줄 3칸 고름');
    expect(painted(parent)).toHaveLength(6);
    s.clear();
    flushSync();
    expect(live.textContent).toBe('칸 고르기 풀림');
    expect(painted(parent)).toHaveLength(0);
  });

  test('labels come from props', async () => {
    const s = new TableSession(splitBackend, 'd');
    s.want([0], 1);
    await wait();
    const parent = mountOverlay(s, { labels: { chosen: (r: number, c: number) => `${r}x${c}`, cleared: 'off' } });
    s.adopt({ table: ref0, range: { top: 0, left: 0, bottom: 0, right: 1 } });
    flushSync();
    expect(parent.querySelector('[data-testid="table-live"]')!.textContent).toBe('1x2');
    s.adopt(null);
    flushSync();
    expect(parent.querySelector('[data-testid="table-live"]')!.textContent).toBe('off');
  });
});
