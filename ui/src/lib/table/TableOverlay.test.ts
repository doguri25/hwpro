import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { PagePlace } from '../edit/geometry';
import type { Backend, DocTables, EditCmd, TableCellBox, TableRef } from '../protocol';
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
  row, col, rowSpan: 1, colSpan: 1, x: 100 + col * 100, y, w: 100, h: 20, minW: 20, align: 'middle', start: pos, end: pos,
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
              at: ref0, anchor: pos, page, x: 100, y: 0, w: 200, h: 100, rows: 3, cols: 2, depth: 0, placeW: 600, locked: false, titleRows: 0, splits: true, over: [],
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

  describe('line drag', () => {
    const flat: PagePlace[] = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
    const pointer = (target: EventTarget, type: string, x: number, y: number) =>
      target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0 }));

    async function setup(lock = false, extra: Record<string, unknown> = {}) {
      const fake = new FakeBackend({ clock: () => 0 });
      const docId = fake.addTableSample('t.hwp').docId;
      if (lock) fake.lockParagraph(docId, 1);
      const s = new TableSession(fake, docId);
      s.want([0], 0);
      await wait();
      const sent: EditCmd[] = [];
      const revs: number[] = [];
      const parent = mountOverlay(s, { places: flat, onLineDrop: (c: EditCmd, rev: number) => (sent.push(c), revs.push(rev)), ...extra });
      return { fake, docId, s, parent, sent, revs, t: s.items.get(0)![0] };
    }
    const handles = (parent: HTMLElement) => [...parent.querySelectorAll<HTMLElement>('[data-testid="table-line-handle"]')];

    test('handles sit on vertical lines with col-resize cursor', async () => {
      const { parent, t } = await setup();
      const hs = handles(parent);
      expect(hs.map((h) => h.dataset.line)).toEqual(['1', '2', '3']);
      expect(hs.every((h) => h.style.cursor === 'col-resize')).toBe(true);
      // 가운데가 금 자리(오른쪽 끝 금은 표 오른쪽).
      const right = hs[2];
      expect(parseFloat(right.style.left) + parseFloat(right.style.width) / 2).toBeCloseTo(t.x + t.w);
    });

    test('drag previews line and widths, drops one TableMoveLine', async () => {
      const { parent, sent, t } = await setup();
      const h = handles(parent)[1];
      const x = parseFloat(h.style.left) + parseFloat(h.style.width) / 2;
      const y = t.y + 5;
      let parentDown = 0;
      parent.addEventListener('pointerdown', () => parentDown++);
      pointer(h, 'pointerdown', x, y);
      expect(parentDown).toBe(0);
      pointer(window, 'pointermove', x + 20, y);
      flushSync();
      const preview = parent.querySelector<HTMLElement>('[data-testid="table-line-preview"]')!;
      expect(preview).not.toBeNull();
      expect(parseFloat(preview.style.left)).toBeCloseTo(x + 20);
      const label = parent.querySelector<HTMLElement>('[data-testid="table-line-label"]')!;
      expect(label.textContent).toMatch(/^\d+\.\dmm · \d+\.\dmm$/);
      pointer(window, 'pointerup', x + 20, y);
      flushSync();
      expect(parent.querySelector('[data-testid="table-line-preview"]')).toBeNull();
      expect(sent).toEqual([{ kind: 'TableMoveLine', table: t.at, line: 2, delta: 1500 }]);
    });

    test('row handles drag the height and show it in millimetres', async () => {
      const { parent, sent, t } = await setup();
      const hs = [...parent.querySelectorAll<HTMLElement>('[data-testid="table-row-handle"]')];
      expect(hs.map((h) => h.dataset.row)).toEqual(['0', '1', '2']);
      expect(hs.every((h) => h.style.cursor === 'row-resize')).toBe(true);
      const row = t.cells.find((c) => c.row === 1)!;
      const y = row.y + row.h;
      expect(parseFloat(hs[1].style.top) + parseFloat(hs[1].style.height) / 2).toBeCloseTo(y);
      pointer(hs[1], 'pointerdown', t.x + 5, y);
      pointer(window, 'pointermove', t.x + 5, y + 20);
      flushSync();
      expect(parseFloat(parent.querySelector<HTMLElement>('[data-testid="table-row-preview"]')!.style.top)).toBeCloseTo(y + 20);
      expect(parent.querySelector('[data-testid="table-line-label"]')!.textContent).toBe(`${(((row.h + 20) * 75 * 25.4) / 7200).toFixed(1)}mm`);
      pointer(window, 'pointerup', t.x + 5, y + 20);
      flushSync();
      expect(parent.querySelector('[data-testid="table-row-preview"]')).toBeNull();
      expect(sent).toEqual([{ kind: 'TableRowHeight', table: t.at, top: 1, bottom: 1, height: Math.round((row.h + 20) * 75) }]);
    });

    test('small move sends nothing', async () => {
      const { parent, sent, t } = await setup();
      const h = handles(parent)[0];
      const x = parseFloat(h.style.left) + parseFloat(h.style.width) / 2;
      pointer(h, 'pointerdown', x, t.y + 5);
      pointer(window, 'pointermove', x + 2, t.y + 5);
      pointer(window, 'pointerup', x + 2, t.y + 5);
      expect(sent).toEqual([]);
    });

    test('a drop names the revision the line was drawn from', async () => {
      const { parent, revs, t, fake, docId, s } = await setup();
      const h = handles(parent)[0];
      const x = parseFloat(h.style.left) + parseFloat(h.style.width) / 2;
      pointer(h, 'pointerdown', x, t.y + 5);
      pointer(window, 'pointermove', x + 30, t.y + 5);
      // 끄는 사이 문서가 바뀌고 목록이 다시 왔다.
      const r = await fake.docEdit(docId, [{ kind: 'TableInsertRow', table: t.at, row: 0, below: false }]);
      s.want([0], r.revision);
      await wait();
      pointer(window, 'pointerup', x + 30, t.y + 5);
      expect([revs, s.revision]).toEqual([[0], 1]);
    });

    test('Esc lets go without sending, and the key goes no further', async () => {
      const { parent, sent, t } = await setup();
      const h = handles(parent)[0];
      const x = parseFloat(h.style.left) + parseFloat(h.style.width) / 2;
      let seen = 0;
      const outer = () => seen++;
      window.addEventListener('keydown', outer);
      cleanup.push(() => window.removeEventListener('keydown', outer));
      const esc = () => {
        const e = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
        document.body.dispatchEvent(e);
        return e.defaultPrevented;
      };
      pointer(h, 'pointerdown', x, t.y + 5);
      pointer(window, 'pointermove', x + 30, t.y + 5);
      flushSync();
      expect(parent.querySelector('[data-testid="table-line-preview"]')).not.toBeNull();
      expect([esc(), seen]).toEqual([true, 0]);
      flushSync();
      expect(parent.querySelector('[data-testid="table-line-preview"]')).toBeNull();
      pointer(window, 'pointerup', x + 30, t.y + 5);
      expect(sent).toEqual([]);
      // 끌지 않을 때의 Esc는 건드리지 않는다.
      expect([esc(), seen]).toEqual([false, 1]);
    });

    test('a press on a line covered by a picture or a text box goes to the paper', async () => {
      let answer: boolean | Promise<boolean> = true;
      const asked: unknown[] = [];
      const { parent, sent, t } = await setup(false, { covered: (...at: unknown[]) => (asked.push(at), answer) });
      const h = handles(parent)[0];
      const x = parseFloat(h.style.left) + parseFloat(h.style.width) / 2;
      const y = t.y + 5;
      const paper: string[] = [];
      parent.addEventListener('pointerdown', (e) => paper.push(`down ${(e as MouseEvent).clientX - x}`));
      const up = () => paper.push('up');
      window.addEventListener('pointerup', up);
      cleanup.push(() => window.removeEventListener('pointerup', up));
      const drag = () => {
        pointer(h, 'pointerdown', x, y);
        pointer(window, 'pointermove', x + 30, y);
        flushSync();
      };
      const shown = () => parent.querySelector('[data-testid="table-line-preview"]') !== null;
      drag();
      expect([asked, paper, shown()]).toEqual([[[0, x, y]], ['down 0'], false]);
      pointer(window, 'pointerup', x + 30, y);
      // 답을 기다리는 동안은 끌리고, 글상자라는 답이 오면 끌기를 거두고 누름을 넘긴다.
      paper.length = 0;
      answer = Promise.resolve(true);
      drag();
      expect(shown()).toBe(true);
      await wait();
      flushSync();
      expect([paper, shown()]).toEqual([['down 0'], false]);
      pointer(window, 'pointerup', x + 30, y);
      // 답보다 먼저 놓았으면 누름과 뗌을 함께 넘긴다.
      paper.length = 0;
      drag();
      pointer(window, 'pointerup', x + 30, y);
      await wait();
      expect(paper).toEqual(['up', 'down 0', 'up']);
      // 빈 금이면 그대로 끌린다.
      paper.length = 0;
      answer = Promise.resolve(false);
      drag();
      pointer(window, 'pointerup', x + 30, y);
      expect(sent).toEqual([]);
      await wait();
      expect([paper, sent.map((c) => c.kind)]).toEqual([['up'], ['TableMoveLine']]);
    });

    test('a row cut by the page edge has no handle on either page', async () => {
      const mounted = async (backend: Backend, pages: number[]) => {
        const s = new TableSession(backend, 'd');
        s.want(pages, 1);
        await wait();
        const parent = mountOverlay(s, { onLineDrop: () => {} });
        return [...parent.querySelectorAll<HTMLElement>('[data-testid="table-row-handle"]')].map((h) => [h.dataset.page, h.dataset.row]);
      };
      expect(await mounted(splitBackend, [0, 1])).toEqual([['0', '0'], ['1', '2']]);
      // 한 줄짜리 표가 두 쪽에 걸쳤다.
      const one = {
        async tables(d: string, pages: number[]) {
          const got = await splitBackend.tables(d, pages);
          for (const p of got.pages) for (const t of p.tables) t.cells = [box(0, 0, p.page ? 40 : 900)];
          return got;
        },
      } as unknown as Backend;
      expect(await mounted(one, [0, 1])).toEqual([]);
    });

    test('locked table shows no resize cursor', async () => {
      const { parent } = await setup(true);
      expect(handles(parent)).toHaveLength(0);
    });

    test('no drop hook, no handles', async () => {
      const s = new TableSession(splitBackend, 'd');
      s.want([0], 1);
      await wait();
      expect(handles(mountOverlay(s))).toHaveLength(0);
    });
  });
});
