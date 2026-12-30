import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { BackendError } from '../backend';
import { FAKE_MODEL, FakeBackend } from '../backend.fake';
import type { PagePlace } from '../edit/geometry';
import { EditorSession } from '../edit/editor.svelte';
import { TABLE_SIDE_HU, type CaretAt, type EditCmd, type TableItem, type TablePlacement, type TextPos } from '../protocol';
import { dropSpot } from './dropSpot';
import { toCmd, type Listed } from './lineDrag';
import { floats, moveCmd, shift, sizeCmd, sized, type SeatCmd } from './seatDrag';
import TableGrips from './TableGrips.svelte';
import { lineDrop, runTable, seatDrop, type TableHost } from './tableRoutes';
import { TableSession } from './tableSession.svelte';
import { announceText, TABLE_TEXT } from './tableText';

const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));
const AT = { section: 0, para: 2, cell: [], control: 0 };
const pos = (para: number, offset = 0): TextPos => ({ section: 0, para, offset, cell: [] });
const item = (over: Partial<TableItem> = {}): TableItem => ({
  at: AT, anchor: pos(2), page: 0, x: 100, y: 200, w: 400, h: 90, rows: 3, cols: 2, depth: 0, placeW: 600, locked: false, titleRows: 0, splits: true, placement: 'block', over: [],
  cells: [0, 1].map((col) => ({ row: 0, col, rowSpan: 1, colSpan: 1, x: 100 + col * 200, y: 200, w: 200, h: 30, minW: 20, align: 'middle', start: pos(2), end: pos(2) })),
  ...over,
});

describe('손잡이 계산', () => {
  test('크기: 가장 좁은 칸과 놓일 자리에서 멈추고, 바뀐 변만 보낸다', () => {
    const t = item();
    expect(sized(t, 50, 10, true)).toEqual({ w: 450, h: 100 });
    expect(sized(t, 900, 0, true).w).toBe(600);
    // 높이는 표의 변이 가질 수 있는 가장 작은 크기에서 멈춘다.
    const least = sized(t, -900, -900, true);
    expect(sizeCmd(t, least)).toEqual({ kind: 'TableSet', table: AT, width: 3_000, height: TABLE_SIDE_HU.min, dx: 0, dy: 0 });
    expect(sized(t, 0, 50, false).h).toBe(90);
    // 이미 놓일 자리보다 넓은 표는 더 넓히지 않지만 줄이지도 않는다.
    expect(sized(item({ placeW: 300 }), 10, 0, true).w).toBe(400);
    expect(sizeCmd(t, { w: 450, h: 91 })).toEqual({ kind: 'TableSet', table: AT, width: 33_750, dx: 0, dy: 0 });
    expect(sizeCmd(t, { w: 402, h: 110 })).toEqual({ kind: 'TableSet', table: AT, height: 8_250, dx: 0, dy: 0 });
    expect(sizeCmd(t, { w: 402, h: 88 })).toBeNull();
  });

  test('옮기기: 둘러싸기는 놓은 자리로, 나머지는 문단 사이로. 자리를 차지하는 표는 가로로 민다', () => {
    const page = { width: 794, height: 1123 };
    const spot = { para: 5, after: true, page: 0, x: 0, y: 0, w: 0 };
    const wrap = item({ placement: 'wrap' });
    expect([floats(wrap, 0), floats(wrap, 1), floats(item(), 0)]).toEqual([true, false, false]);
    expect(shift(wrap, 900, -900, page)).toEqual({ dx: 294, dy: -200 });
    expect(shift(item(), 30, 40, page)).toEqual({ dx: 30, dy: 0 });
    expect(shift(item({ placement: 'inline' }), 30, 40, page)).toEqual({ dx: 0, dy: 0 });
    expect(moveCmd(wrap, 0, { dx: 10, dy: -4 }, null)).toEqual({ kind: 'TableSet', table: AT, dx: 750, dy: -300 });
    expect(moveCmd(wrap, 0, { dx: 2, dy: 1 }, null)).toBeNull();
    // 다른 쪽에 놓으면 그 문단으로 간다.
    expect(moveCmd(wrap, 1, { dx: 0, dy: 0 }, spot)).toEqual({ kind: 'TableMove', table: AT, para: 5, after: true });
    expect(moveCmd(item(), 0, { dx: 30, dy: 0 }, spot)).toEqual({ kind: 'TableMove', table: AT, para: 5, after: true });
    expect(moveCmd(item(), 0, { dx: 30, dy: 0 }, null)).toEqual({ kind: 'TableSet', table: AT, dx: 2_250, dy: 0 });
    expect(moveCmd(item({ placement: 'inline' }), 0, { dx: 0, dy: 0 }, null)).toBeNull();
  });
});

describe('놓을 문단 사이 찾기', () => {
  /** 문단마다의 첫 줄(쪽, 위). 줄 높이는 20이다. */
  const LINES: Record<number, [number, number]> = { 0: [0, 100], 1: [0, 120], 2: [0, 290], 3: [0, 310], 4: [0, 480], 5: [1, 100] };
  const backend = (hit: { para: number; y?: number; cell?: boolean; zone?: boolean; section?: number } | null) => ({
    docHit: async () =>
      hit && {
        pos: { section: hit.section ?? 0, para: hit.para, offset: 0, cell: hit.cell ? [{ control: 0, cell: 1, para: 0 }] : [] },
        rect: { page: 0, x: 80, y: hit.y ?? LINES[hit.para][1], height: 20 },
        ...(hit.zone && { zone: 'textBox' as const }),
      },
    docCaret: async (_d: string, p: TextPos): Promise<CaretAt | null> => {
      const l = LINES[p.para];
      if (!l) throw new BackendError({ code: 'BAD_POSITION', message: '' });
      return { page: l[0], x: 80, y: l[1], height: 20 };
    },
  });
  // 2번 문단에 끄는 표(200~290), 4번 문단에 딴 표(390~480)가 있다.
  const list = [item(), item({ at: { ...AT, para: 4 }, y: 390, h: 90 })];
  const at = (hit: Parameters<typeof backend>[0], y: number, page = 0) => dropSpot({ backend: backend(hit), docId: 'd', on: (p) => (p === 0 ? list : []) }, AT, page, 100, y);

  test('문단의 위쪽 반이면 앞, 아래쪽 반이면 뒤다', async () => {
    expect(await at({ para: 0 }, 105)).toMatchObject({ para: 0, after: false, y: 100, w: 600 });
    expect(await at({ para: 0 }, 115)).toMatchObject({ para: 0, after: true, y: 120 });
    // 여러 줄인 문단: 다음 문단(4번)은 표에서 시작한다.
    expect(await at({ para: 3, y: 350 }, 340)).toMatchObject({ para: 3, after: false, y: 310 });
    expect(await at({ para: 3, y: 370 }, 380)).toMatchObject({ para: 3, after: true, y: 390 });
  });

  test('다른 표 위에서는 그 표의 앞뒤다. 다음 문단이 없거나 다른 쪽이면 그 줄까지로 본다', async () => {
    expect(await at({ para: 4, cell: true }, 400)).toMatchObject({ para: 4, after: false, y: 390 });
    expect(await at({ para: 4, cell: true }, 470)).toMatchObject({ para: 4, after: true, y: 480 });
    expect(await at({ para: 5, y: 100 }, 119, 1)).toMatchObject({ para: 5, after: true, page: 1 });
  });

  test('제 문단, 글상자나 여백, 다른 구역이면 놓을 곳이 없다', async () => {
    // 표의 높이 안에서 옆으로만 움직였다.
    expect(await at({ para: 3 }, 250)).toBeNull();
    for (const hit of [{ para: 2, cell: true }, { para: 0, zone: true }, { para: 0, section: 1 }, null]) expect(await at(hit, 100)).toBeNull();
  });
});

describe('표 손잡이', () => {
  let cleanup: (() => void)[] = [];
  afterEach(() => {
    cleanup.forEach((f) => f());
    cleanup = [];
    document.body.innerHTML = '';
  });
  const flat: PagePlace[] = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
  const pointer = (target: EventTarget, type: string, x: number, y: number) =>
    target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0 }));

  type Setup = Awaited<ReturnType<typeof setup>>;
  async function setup(placement?: TablePlacement) {
    const fake = new FakeBackend({ clock: () => 0 });
    const docId = fake.addTableSample('t.hwp').docId;
    const said: string[] = [];
    const rejected: BackendError[] = [];
    let tables: TableSession;
    const editor: EditorSession = new EditorSession(fake, docId, () => tables.want([0], editor.revision));
    tables = new TableSession(fake, docId);
    tables.want([0], 0);
    await wait();
    const host: TableHost = { editor, tables, say: (m) => said.push(m), rejected: (e) => rejected.push(e) };
    if (placement) {
      await editor.applyBatch([{ kind: 'TableSet', table: tables.items.get(0)![0].at, dx: 0, dy: 0, placement }]);
      await wait();
    }
    const t = tables.items.get(0)![0];
    const sent: SeatCmd[] = [];
    const parent = document.createElement('div');
    document.body.append(parent);
    const listed = (): Listed => ({ revision: tables.revision, items: tables.items });
    const comp = mount(TableGrips, {
      target: parent,
      props: {
        places: flat, parts: tables.byRef(t.at), listed,
        spotAt: (page: number, x: number, y: number) => dropSpot({ backend: fake, docId, on: (p) => tables.items.get(p) ?? [] }, t.at, page, x, y),
        ondrop: (c: SeatCmd, was: Listed) => (sent.push(c), void seatDrop(host, c, was)),
      },
    });
    flushSync();
    cleanup.push(() => void unmount(comp));
    const q = (id: string) => parent.querySelector<HTMLElement>(`[data-testid="${id}"]`);
    const settle = async () => {
      await wait();
      await editor.idle();
      await wait();
      flushSync();
    };
    return { fake, docId, editor, tables, host, t, sent, said, rejected, q, settle, listed };
  }
  const lineY = (n: number) => FAKE_MODEL.originY + n * FAKE_MODEL.lineHeight;

  test('옮기기 손잡이를 다른 문단에 놓으면 선을 보이다가 그 앞뒤로 옮긴다. 칸은 고르지 않는다', async () => {
    const s = await setup();
    pointer(s.q('table-grip-move')!, 'pointerdown', s.t.x - 10, s.t.y + 5);
    pointer(window, 'pointermove', s.t.x, lineY(6) + FAKE_MODEL.lineHeight - 1);
    await wait();
    flushSync();
    expect(s.q('table-drop-line')).not.toBeNull();
    expect(parseFloat(s.q('table-drop-line')!.style.top)).toBe(lineY(7));
    pointer(window, 'pointerup', s.t.x, lineY(6) + FAKE_MODEL.lineHeight - 1);
    await s.settle();
    expect(s.sent).toEqual([{ kind: 'TableMove', table: s.t.at, para: 6, after: true }]);
    expect(s.q('table-drop-line')).toBeNull();
    expect(s.fake.textOf(s.docId)).toEqual(['표 앞 문단입니다.', '', '', '', '', '표 뒤 문단입니다.', '']);
    expect(s.fake.tableRefs(s.docId)).toEqual([{ section: 0, para: 6, cell: [], control: 0 }]);
    expect(s.tables.selection).toBeNull();
    expect(s.said).toEqual([announceText.moved]);
  });

  test.each([
    ['손잡이', (s: Setup) => void seatDrop(s.host, { kind: 'TableMove', table: s.t.at, para: 6, after: true }, s.listed()), 6],
    ['/표 아래로', (s: Setup) => void runTable(s.host, { name: '표 옮기기', down: true }), 2],
    ['/표 위로', (s: Setup) => void runTable(s.host, { name: '표 옮기기', down: false }), 0],
  ])('옮긴 뒤 커서는 있던 칸, 있던 글자에 그대로다. 이어 친 글이 거기 들어가고 다른 칸은 그대로다: %s', async (_, move, para) => {
    const s = await setup();
    const texts = () => s.fake.tableState(s.docId, { section: 0, para, cell: [], control: 0 }).cells.map((c) => c.text);
    const cell = s.t.cells[4];
    await s.editor.caretAt({ ...cell.start, offset: 1 });
    // 칸을 골라 둔 채 옮겨도 고른 것은 풀린다.
    s.tables.adopt({ table: s.t.at, range: { top: 0, left: 0, bottom: 1, right: 1 } });
    move(s);
    // 답이 오기 전에 친 글도 같은 칸에 들어간다.
    s.editor.dispatch({ kind: 'type', text: '가' });
    await s.settle();
    expect(s.said).toEqual([announceText.moved]);
    expect(s.fake.tableRefs(s.docId)).toEqual([{ section: 0, para, cell: [], control: 0 }]);
    expect(s.tables.selection).toBeNull();
    expect(s.editor.caret!.pos).toEqual({ section: 0, para, offset: 2, cell: [{ control: 0, cell: cell.start.cell[0].cell, para: 0 }] });
    expect(texts()).toEqual(['합침', 'C', 'D', 'E', 'F가', 'G', 'H', 'I']);
  });

  test('자리를 차지하는 표를 옆으로 끌면 그만큼 밀고, 둘러싸기 표는 놓은 자리로 간다', async () => {
    const s = await setup();
    pointer(s.q('table-grip-move')!, 'pointerdown', 200, s.t.y + 5);
    pointer(window, 'pointermove', 220, s.t.y + 8);
    flushSync();
    expect(parseFloat(s.q('table-ghost')!.style.left)).toBe(s.t.x + 20);
    pointer(window, 'pointerup', 220, s.t.y + 8);
    await s.settle();
    expect(s.sent).toEqual([{ kind: 'TableSet', table: s.t.at, dx: 1_500, dy: 0 }]);
    const w = await setup('wrap');
    pointer(w.q('table-grip-move')!, 'pointerdown', 200, 300);
    pointer(window, 'pointerup', 210, 340);
    await w.settle();
    expect(w.sent).toEqual([{ kind: 'TableSet', table: w.t.at, dx: 750, dy: 3_000 }]);
    expect(w.said).toEqual([announceText.moved]);
  });

  test('크기 손잡이는 새 크기를 mm로 보이고 놓으면 바꾼다. Esc나 제자리 놓기는 아무것도 하지 않는다', async () => {
    const s = await setup();
    const [x, y] = [s.t.x + s.t.w, s.t.y + s.t.h];
    const grip = s.q('table-grip-size')!;
    pointer(grip, 'pointerdown', x, y);
    pointer(window, 'pointermove', x - 60, y + 30);
    flushSync();
    expect(s.q('table-size-label')!.textContent).toMatch(/^\d+\.\dmm × \d+\.\dmm$/);
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    flushSync();
    expect(s.q('table-ghost')).toBeNull();
    pointer(window, 'pointerup', x - 60, y + 30);
    pointer(grip, 'pointerdown', x, y);
    pointer(window, 'pointerup', x + 1, y + 1);
    pointer(s.q('table-grip-move')!, 'pointerdown', x, y);
    pointer(window, 'pointerup', x + 1, y);
    await s.settle();
    expect(s.sent).toEqual([]);
    pointer(grip, 'pointerdown', x, y);
    pointer(window, 'pointerup', x - 60, y + 30);
    await s.settle();
    expect(s.sent).toHaveLength(1);
    expect(s.said).toEqual([announceText.sized]);
    const now = s.tables.items.get(0)![0];
    expect([now.w, now.h]).toEqual([expect.closeTo(s.t.w - 60, 0), expect.closeTo(s.t.h + 30, 0)]);
  });

  test('누른 뒤 표가 달라졌으면 옮기지 않고 알린다. 글만 바뀌었으면 옮긴다', async () => {
    const s = await setup();
    const was = s.listed();
    const cmd: SeatCmd = { kind: 'TableSet', table: s.t.at, dx: 750, dy: 0 };
    await s.editor.applyBatch([{ kind: 'InsertText', at: pos(0), text: '글' }]);
    await seatDrop(s.host, cmd, was);
    expect(s.said).toEqual([announceText.moved]);
    await s.editor.applyBatch([{ kind: 'TableInsertRow', table: s.t.at, row: 0, below: true } satisfies EditCmd]);
    await seatDrop(s.host, cmd, was);
    await lineDrop(s.host, toCmd(s.t, 1, 10)!, was);
    expect(s.said.slice(1)).toEqual([TABLE_TEXT.seatStale, TABLE_TEXT.lineStale]);
  });
});
