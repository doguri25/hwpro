import { describe, expect, test } from 'vitest';
import { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import type { Backend, DocTables, EditCmd, EditResult, TableCellBox, TableItem, TableRef } from '../protocol';
import { TableSession } from './tableSession.svelte';

const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));

async function sample(nested = false) {
  const fake = new FakeBackend({ clock: () => 0 });
  const docId = (nested ? fake.addNestedTableSample('t.hwp') : fake.addTableSample('t.hwp')).docId;
  const s = new TableSession(fake, docId);
  s.want([0], 0);
  await wait();
  return { fake, docId, s };
}

const center = (c: TableCellBox) => ({ x: c.x + c.w / 2, y: c.y + c.h / 2 });
const tableCalls = (fake: FakeBackend) => fake.calls.filter((c) => c.name === 'doc_tables');

const ref0: TableRef = { section: 0, para: 1, cell: [], control: 0 };
const pos = { section: 0, para: 1, offset: 0, cell: [] };

function box(row: number, col: number, y: number, rowSpan = 1, colSpan = 1): TableCellBox {
  return { row, col, rowSpan, colSpan, x: 100 + col * 100, y, w: colSpan * 100, h: 20 * rowSpan, minW: 20, align: 'middle', start: pos, end: pos };
}

function piece(page: number, cells: TableCellBox[], over: Partial<TableItem> = {}): TableItem {
  return {
    at: ref0, anchor: pos, page, x: 100, y: 0, w: 200, h: 100, rows: 3, cols: 2, depth: 0, placeW: 600, locked: false, titleRows: 0, splits: true, placement: 'block', over: [], cells, ...over,
  };
}

/** 쪽마다 정해 둔 답을 내는 백엔드. `hold`가 있으면 그 요청은 풀어 줄 때까지 기다린다. */
class StubBackend {
  calls: number[][] = [];
  answer: (pages: number[]) => DocTables;
  hold: ((go: () => void) => void) | null = null;
  constructor(answer: (pages: number[]) => DocTables) {
    this.answer = answer;
  }
  async tables(_docId: string, pages: number[]): Promise<DocTables> {
    this.calls.push(pages);
    const r = this.answer(pages);
    const h = this.hold;
    if (h) await new Promise<void>((go) => h(go));
    return r;
  }
}

/** 0쪽에 0·1줄, 1쪽에 1·2줄(1줄은 두 쪽에 모두 실린다). */
function splitDoc(revision = 1) {
  return (pages: number[]): DocTables => ({
    docId: 'd',
    revision,
    pages: pages.map((page) => ({
      page,
      tables:
        page === 0 ? [piece(0, [box(0, 0, 900), box(0, 1, 900), box(1, 0, 920), box(1, 1, 920)])]
        : page === 1 ? [piece(1, [box(1, 0, 40), box(1, 1, 40), box(2, 0, 60), box(2, 1, 60)])]
        : [],
    })),
  });
}

describe('TableSession', () => {
  test('want asks visible pages ±1, again only on new revision', async () => {
    const { fake, s } = await sample();
    expect(tableCalls(fake).map((c) => (c.args as { pages: number[] }).pages)).toEqual([[0, 1]]);
    expect(s.items.get(0)).toHaveLength(1);
    s.want([0], 0);
    await wait();
    expect(tableCalls(fake)).toHaveLength(1);
    s.want([0], 1);
    await wait();
    expect(tableCalls(fake)).toHaveLength(2);
  });

  test('hit finds deepest table cell', async () => {
    const { s } = await sample(true);
    const list = s.items.get(0)!;
    const outer = list.find((t) => t.depth === 0)!;
    const inner = list.find((t) => t.depth === 1)!;
    const p = center(inner.cells[0]);
    const h = s.hit(0, p.x, p.y)!;
    expect(h.table.depth).toBe(1);
    expect(h.cell).toMatchObject({ row: 0, col: 0 });
    const q = center(outer.cells[0]);
    expect(s.hit(0, q.x, q.y)!.table.depth).toBe(0);
    expect(s.hit(0, 1, 1)).toBeNull();
    expect(s.hit(5, q.x, q.y)).toBeNull();
  });

  test('drag across cells becomes cell selection, same cell stays text', async () => {
    const { s } = await sample();
    const t = s.items.get(0)![0];
    const c10 = t.cells.find((c) => c.row === 1 && c.col === 0)!;
    const c21 = t.cells.find((c) => c.row === 2 && c.col === 1)!;
    s.press(0, c10.x + 2, c10.y + 2);
    expect(s.dragTo(0, c10.x + c10.w - 2, c10.y + c10.h - 2)).toBe('text');
    expect(s.selection).toBeNull();
    const p = center(c21);
    expect(s.dragTo(0, p.x, p.y)).toBe('cells');
    expect(s.selection).toEqual({ table: t.at, range: { top: 1, left: 0, bottom: 2, right: 1 } });
    expect(s.anchor).toEqual({ row: 1, col: 0 });
    // 위 줄의 합친 칸까지 끌면 범위가 합친 칸을 덮는다.
    const c02 = t.cells.find((c) => c.row === 0 && c.col === 2)!;
    const q = center(c02);
    s.dragTo(0, q.x, q.y);
    expect(s.selection!.range).toEqual({ top: 0, left: 0, bottom: 1, right: 2 });
    // 누른 칸으로 돌아오면 한 칸짜리 칸 선택으로 남는다.
    s.dragTo(0, c10.x + 2, c10.y + 2);
    expect(s.selection!.range).toEqual({ top: 1, left: 0, bottom: 1, right: 0 });
    s.release();
    expect(s.dragTo(0, p.x, p.y)).toBeNull();
  });

  test('drag outside any table keeps text selection', async () => {
    const { s } = await sample();
    const t = s.items.get(0)![0];
    s.press(0, 1, 1);
    const p = center(t.cells[0]);
    expect(s.dragTo(0, p.x, p.y)).toBe('text');
    expect(s.selection).toBeNull();
  });

  test('drag inner to outer table lifts to outer', async () => {
    const { s } = await sample(true);
    const list = s.items.get(0)!;
    const outer = list.find((t) => t.depth === 0)!;
    const inner = list.find((t) => t.depth === 1)!;
    const a = center(inner.cells[0]);
    s.press(0, a.x, a.y);
    const b = center(inner.cells[3]);
    expect(s.dragTo(0, b.x, b.y)).toBe('cells');
    expect(s.selection).toEqual({ table: inner.at, range: { top: 0, left: 0, bottom: 1, right: 1 } });
    const c = center(outer.cells[0]);
    expect(s.dragTo(0, c.x, c.y)).toBe('cells');
    // 안쪽 표는 바깥 (1,1) 칸에 들어 있다 → 바깥 표 (0,0)-(1,1)
    expect(s.selection).toEqual({ table: outer.at, range: { top: 0, left: 0, bottom: 1, right: 1 } });
    expect(s.anchor).toEqual({ row: 1, col: 1 });
    // 바깥 (1,1) 칸 안, 안쪽 표 밖으로 돌아오면 같은 칸이라 한 칸 선택
    const host = outer.cells.find((x) => x.row === 1 && x.col === 1)!;
    s.dragTo(0, host.x + host.w - 2, host.y + host.h - 2);
    expect(s.selection).toEqual({ table: outer.at, range: { top: 1, left: 1, bottom: 1, right: 1 } });
  });

  test('arrow moves single cell, shift+arrow extends from anchor', async () => {
    const { s } = await sample();
    const t = s.items.get(0)![0];
    expect(s.key('down', false)).toBe(false); // 선택이 없으면 가져가지 않는다
    s.selectCell(t.at, { row: 1, col: 0 });
    expect(s.selection!.range).toEqual({ top: 1, left: 0, bottom: 1, right: 0 });
    expect(s.key('up', false)).toBe(true);
    expect(s.selection!.range).toEqual({ top: 0, left: 0, bottom: 0, right: 1 }); // 합친 칸
    expect(s.anchor).toEqual({ row: 0, col: 0 });
    s.key('down', false);
    expect(s.selection!.range).toEqual({ top: 1, left: 0, bottom: 1, right: 0 });
    s.key('right', true);
    expect(s.selection!.range).toEqual({ top: 1, left: 0, bottom: 1, right: 1 });
    s.key('down', true);
    expect(s.selection!.range).toEqual({ top: 1, left: 0, bottom: 2, right: 1 });
    expect(s.anchor).toEqual({ row: 1, col: 0 });
    s.key('up', true);
    expect(s.selection!.range).toEqual({ top: 1, left: 0, bottom: 1, right: 1 });
    // 여러 칸 선택에서 화살표 → 닻 칸에서 한 칸 옮김
    s.key('down', true);
    s.key('right', false);
    expect(s.selection!.range).toEqual({ top: 1, left: 1, bottom: 1, right: 1 });
  });

  test('clear returns anchor, adopt takes result cells, cellOf maps caret', async () => {
    const { s } = await sample();
    const t = s.items.get(0)![0];
    s.adopt({ table: t.at, range: { top: 1, left: 1, bottom: 2, right: 2 } });
    expect(s.anchor).toEqual({ row: 1, col: 1 });
    expect(s.clear()).toEqual({ table: t.at, at: { row: 1, col: 1 } });
    expect(s.selection).toBeNull();
    expect(s.clear()).toBeNull();
    const c = t.cells.find((x) => x.row === 2 && x.col === 1)!;
    expect(s.cellOf(c.start)).toEqual({ table: t.at, at: { row: 2, col: 1 } });
    expect(s.cellOf({ section: 0, para: 0, offset: 0, cell: [] })).toBeNull();
    s.adopt(null);
    expect(s.selection).toBeNull();
  });

  test('selection paints on both pages', async () => {
    const stub = new StubBackend(splitDoc());
    const s = new TableSession(stub as unknown as Backend, 'd');
    s.want([0], 1);
    await wait();
    expect(s.byRef(ref0)).toHaveLength(2);
    expect(s.grid(ref0)!.cells).toHaveLength(6); // 두 쪽에 실린 1줄은 한 번만
    s.selectCell(ref0, { row: 0, col: 0 });
    s.key('down', true);
    s.key('down', true);
    expect(s.selection!.range).toEqual({ top: 0, left: 0, bottom: 2, right: 0 });
    const boxes = s.boxes();
    expect(boxes.filter((b) => b.page === 0).map((b) => b.y)).toEqual([900, 920]);
    expect(boxes.filter((b) => b.page === 1).map((b) => b.y)).toEqual([40, 60]);
    expect(boxes.every((b) => b.x === 100 && b.w === 100)).toBe(true);
  });

  test('stale table ref dropped on revision', async () => {
    let tables: TableItem[] = [piece(0, [box(0, 0, 0), box(0, 1, 0), box(1, 0, 20), box(1, 1, 20), box(2, 0, 40), box(2, 1, 40)])];
    let rev = 1;
    const stub = new StubBackend((pages) => ({ docId: 'd', revision: rev, pages: pages.map((page) => ({ page, tables: page === 0 ? tables : [] })) }));
    const s = new TableSession(stub as unknown as Backend, 'd');
    s.want([0], 1);
    await wait();
    s.adopt({ table: ref0, range: { top: 1, left: 0, bottom: 2, right: 1 } });
    // 같은 표가 남아 있으면 다시 찾아 그대로 둔다(줄이 합쳐졌으면 넓힌다).
    rev = 2;
    tables = [piece(0, [box(0, 0, 0), box(0, 1, 0), box(1, 0, 20, 2), box(1, 1, 20), box(2, 1, 40)])];
    s.want([0], 2);
    await wait();
    expect(s.selection).toEqual({ table: ref0, range: { top: 1, left: 0, bottom: 2, right: 1 } });
    s.adopt({ table: ref0, range: { top: 2, left: 1, bottom: 2, right: 1 } });
    // 줄이 줄어 선택이 표 밖이면 버린다.
    rev = 3;
    tables = [piece(0, [box(0, 0, 0), box(0, 1, 0)], { rows: 1 })];
    s.want([0], 3);
    await wait();
    expect(s.selection).toBeNull();
    // 표가 사라지면 버린다.
    s.adopt({ table: ref0, range: { top: 0, left: 0, bottom: 0, right: 0 } });
    rev = 4;
    tables = [];
    s.want([0], 4);
    await wait();
    expect(s.selection).toBeNull();
    expect(s.anchor).toBeNull();
  });

  /** 표 하나(3줄)가 `at` 쪽에 놓인 여섯 쪽 문서. `at`이 null이면 표가 없다. */
  const placed = (at: () => number | null, rev: () => number) =>
    new StubBackend((pages) => ({
      docId: 'd',
      revision: rev(),
      pages: pages.map((page) => ({ page, tables: page === at() ? [piece(page, [0, 1, 2].flatMap((r) => [box(r, 0, r * 20), box(r, 1, r * 20)]))] : [] })),
    }));

  test('고른 표가 화면에서 멀어도 고치면 고르기가 남고, 정말 없어졌을 때만 풀린다', async () => {
    let [at, rev]: [number | null, number] = [0, 1];
    const s = new TableSession(placed(() => at, () => rev) as unknown as Backend, 'd');
    const sel = { table: ref0, range: { top: 0, left: 0, bottom: 1, right: 1 } };
    const edit = async () => (s.want([5], ++rev), await wait());
    s.want([0], rev);
    await wait();
    s.adopt(sel);
    // 넘기기만 해도, 그 뒤 거듭 고쳐도 남는다. 화살표로 고르기를 넓힐 수도 있다(표를 안다).
    s.want([5], rev);
    await wait();
    for (let i = 0; i < 3; i++) (await edit(), expect([i, s.selection, s.grid(ref0)?.rows]).toEqual([i, sel, 3]));
    // 고친 칸이 커져 표가 다음 쪽으로 밀렸다.
    at = 1;
    for (let i = 0; i < 2; i++) (await edit(), expect([i, s.selection, s.byRef(ref0).map((t) => t.page)]).toEqual([i, sel, [1]]));
    expect(s.key('down', true)).toBe(true);
    expect(s.selection!.range.bottom).toBe(2);
    at = null;
    const n = s.moment();
    await edit();
    expect([s.selection, s.lostAt(n)]).toEqual([null, true]);
  });

  test('한 요청에 다 싣지 못할 만큼 여러 쪽에 걸친 칸을 골랐어도, 고치면 남고 표가 없어지면 풀린다', async () => {
    const homes = [2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
    const sel = { table: ref0, range: { top: 0, left: 0, bottom: 19, right: 0 } };
    for (const gone of [false, true]) {
      let rev = 1;
      // 쪽마다 두 줄씩 놓인 표.
      const stub = new StubBackend((pages) => ({
        docId: 'd', revision: rev,
        pages: pages.map((page) => ({ page, tables: homes.includes(page) && !(gone && rev > 1) ? [{ ...piece(page, [0, 1].map((r) => box((page - 2) * 2 + r, 0, r * 20))), rows: 20, cols: 1 }] : [] })),
      }));
      const s = new TableSession(stub as unknown as Backend, 'd');
      for (const p of [3, 6, 9, 11]) (s.want([p], rev), await wait());
      s.adopt(sel);
      s.want([20], ++rev);
      await wait();
      expect([gone, s.selection]).toEqual([gone, gone ? null : sel]);
      expect(Math.max(...stub.calls.map((c) => c.length))).toBeLessThanOrEqual(8);
    }
  });

  test('표가 있는 쪽을 묻지 않은 답으로는 고르기를 풀지 않는다', async () => {
    let rev = 1;
    const stub = placed(() => 3, () => rev);
    const s = new TableSession(stub as unknown as Backend, 'd');
    s.want([0], rev);
    await wait();
    // 묶음이 끝나며 고른 칸이다: 그 표는 아직 목록에 없다.
    const sel = { table: ref0, range: { top: 0, left: 0, bottom: 1, right: 1 } };
    s.adopt(sel);
    s.want([0], ++rev);
    await wait();
    expect(s.selection).toEqual(sel);
    // 그 쪽이 보이면 표를 안다. 거기서 없어지면 푼다.
    s.want([3], rev);
    await wait();
    expect([s.selection, s.grid(ref0)?.rows]).toEqual([sel, 3]);
    stub.answer = (pages) => ({ docId: 'd', revision: rev, pages: pages.map((page) => ({ page, tables: [] })) });
    s.want([0], ++rev);
    await wait();
    expect(s.selection).toBeNull();
  });

  test('통째로 다시 묻는 동안 옛 목록에 있던 쪽으로 넘기면 그 쪽도 묻는다', async () => {
    let rev = 1;
    const stub = placed(() => 0, () => rev);
    const s = new TableSession(stub as unknown as Backend, 'd');
    s.want([0], rev);
    await wait();
    s.want([5], rev);
    await wait();
    let late: (() => void) | null = null;
    stub.hold = (go) => (late = go);
    s.want([5], ++rev);
    await wait();
    // 화면이 표가 있는 쪽으로 돌아온다. 답은 아직이다.
    s.want([0], rev);
    stub.hold = null;
    late!();
    await wait();
    expect([s.items.has(0), s.byRef(ref0).length]).toEqual([true, 1]);
    // 더 물을 것이 없으면 묻지 않는다.
    const n = stub.calls.length;
    s.want([0], rev);
    await wait();
    expect(stub.calls.length).toBe(n);
  });

  test('reload while one is in flight asks once more with the last revision', async () => {
    let rev = 5;
    const stub = new StubBackend((pages) => ({
      docId: 'd',
      revision: rev,
      pages: pages.map((page) => ({ page, tables: page === 0 ? [piece(0, [box(0, 0, 0)], { rows: rev, cols: 1 })] : [] })),
    }));
    const s = new TableSession(stub as unknown as Backend, 'd');
    // 첫 요청은 붙잡아 둔다.
    let late: (() => void) | null = null;
    stub.hold = (go) => (late = go);
    s.want([0], 5);
    await wait();
    expect(stub.calls.length).toBe(1);
    // 오가는 동안 수정 번호가 여러 번 바뀌어도(치는 중) 새 요청은 보내지 않는다.
    stub.hold = null;
    rev = 8;
    s.want([0], 6);
    s.want([0], 7);
    s.want([0], 8);
    await wait();
    expect(stub.calls.length).toBe(1);
    // 첫 답이 오면 그것은 버리고(옛 세대) 마지막 것만 한 번 더 묻는다.
    late!();
    await wait();
    expect(stub.calls.length).toBe(2);
    expect(s.revision).toBe(8);
    expect(s.items.get(0)![0].rows).toBe(8);
  });

  test('old answer ignored', async () => {
    const stub = new StubBackend((pages) => ({
      docId: 'd',
      revision: 6,
      pages: pages.map((page) => ({ page, tables: page === 0 ? [piece(0, [box(0, 0, 0)], { rows: 6, cols: 1 })] : [] })),
    }));
    const s = new TableSession(stub as unknown as Backend, 'd');
    s.want([0], 6);
    await wait();
    expect(s.revision).toBe(6);
    // 모르는 쪽을 묻는 길(통째로가 아님)에서 낮은 수정 번호 답이 늦게 와도 버린다.
    stub.answer = (pages) => ({
      docId: 'd',
      revision: 5,
      pages: pages.map((page) => ({ page, tables: page === 3 ? [piece(3, [box(0, 0, 0)], { rows: 5, cols: 1 })] : [] })),
    });
    s.want([3], 6);
    await wait();
    expect(s.revision).toBe(6);
    expect(s.items.has(3)).toBe(false);
    expect(s.items.get(0)![0].rows).toBe(6);
  });

  test('fetch failure is quiet', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const s = new TableSession(fake, 'nope');
    s.want([0], 0);
    await wait();
    expect(s.items.size).toBe(0);
  });

  test('whenKnown: waits for the reload that brings the cell, gives up when current info lacks it, on failure or late', async () => {
    const { fake, docId, s } = await sample();
    const cell = s.items.get(0)![0].cells[0].start;
    // 이미 알면 곧바로.
    expect(await s.whenKnown(cell, 0)).toBe(true);
    // 표 밖 자리는 기다리지 않는다.
    expect(await s.whenKnown(pos, 99)).toBe(false);
    const unknown = { ...cell, cell: [{ ...cell.cell[0], cell: 999 }] };
    // 이 수정 번호의 목록이 이미 있는데도 모르면 기다리지 않는다.
    expect(await s.whenKnown(unknown, s.revision)).toBe(false);
    // 더 새 수정 번호의 목록을 기다리다가 늦으면 버린다.
    expect(await s.whenKnown(unknown, s.revision + 1, 30)).toBe(false);
    // 목록을 모르는 새 세션: 다시 읽으면 안다.
    const t = new TableSession(fake, docId);
    const known = t.whenKnown(cell, 0);
    t.want([0], 0);
    expect(await known).toBe(true);
    // 묻기가 실패하면(문서 닫힘 따위) 버린다.
    const u = new TableSession(fake, docId);
    const gone = u.whenKnown(cell, 0);
    (fake as unknown as { tables: Backend['tables'] }).tables = async () => {
      throw new BackendError({ code: 'UNKNOWN_DOC', message: '닫힘' });
    };
    u.want([0], 0);
    expect(await gone).toBe(false);
  });
});

describe('줄의 제 차례에 볼 칸 고르기', () => {
  const at = (row: number, col: number) => ({ row, col });
  const one = (row: number, col: number) => ({ table: ref0, range: { top: row, left: col, bottom: row, right: col } });

  async function doc() {
    const cells = [0, 1, 2].flatMap((r) => [0, 1].map((c) => box(r, c, r * 20)));
    const stub = new StubBackend((pages) => ({ docId: 'd', revision: 1, pages: pages.map((page) => ({ page, tables: page === 0 ? [piece(0, cells)] : [] })) }));
    const s = new TableSession(stub as unknown as Backend, 'd');
    s.want([0], 1);
    await wait();
    return s;
  }

  test('앞선 일이 뒤늦게 고른 칸은 보이고, 뒤에 누른 칸은 그 일이 덮지 못한다', async () => {
    const s = await doc();
    s.selectCell(ref0, at(0, 0));
    const paste = s.moment();
    const erase = s.moment();
    expect([s.seen(paste), s.seen(erase)]).toEqual([one(0, 0), one(0, 0)]);
    s.choose(paste, one(1, 0));
    expect([s.selection, s.seen(paste), s.seen(erase)]).toEqual([one(1, 0), one(1, 0), one(1, 0)]);
    // 그 뒤에 사용자가 다른 칸을 눌렀다: 늦게 끝난 일의 고르기는 그 일의 자리에만 남는다.
    s.selectCell(ref0, at(2, 1));
    s.choose(erase, one(1, 1));
    expect([s.selection, s.anchor, s.seen(paste), s.seen(erase)]).toEqual([one(2, 1), at(2, 1), one(1, 0), one(1, 1)]);
    // 푼 것도 고르기다.
    s.clear();
    s.choose(paste, one(0, 1));
    expect([s.selection, s.seen(s.moment())]).toEqual([null, null]);
  });

  test('제 차례에 듣는 글쇠는 그 일의 고르기를 옮기고, 화면의 것은 건드리지 않는다', async () => {
    const s = await doc();
    s.selectCell(ref0, at(0, 0));
    const n = s.moment();
    s.selectCell(ref0, at(2, 0));
    s.asOf(n, () => {
      expect(s.selection).toEqual(one(0, 0));
      s.key('right', true);
      expect(s.moment()).toBe(n);
    });
    expect([s.seen(n)?.range, s.selection]).toEqual([{ top: 0, left: 0, bottom: 0, right: 1 }, one(2, 0)]);
  });

  test('고르기를 바꿀 수 있는 일은 그 일이 끝날 때까지(실패해도) 오는 중이다', async () => {
    const s = await doc();
    let fail: (e: Error) => void = () => {};
    const work = s.comes(new Promise<void>((_, no) => (fail = no)));
    expect([s.coming, s.asOf(s.moment(), () => s.coming)]).toEqual([true, false]);
    fail(new Error('그만'));
    await expect(work).rejects.toThrow('그만');
    expect(s.coming).toBe(false);
  });

  test('같은 문단에 그림이 들고 나면 고른 표와 칸의 자리가 함께 옮겨지고, 지워진 표의 고르기는 풀린다', async () => {
    const { fake, docId } = await sample();
    const s = new TableSession(fake, docId);
    s.want([0], 0);
    await wait();
    const t = s.items.get(0)![0];
    s.selectCell(t.at, at(1, 0));
    const n = s.moment();
    s.clear();
    const pic = { section: 0, para: t.at.para, cell: [], control: 0 };
    const caret = { pos: { section: 0, para: t.at.para, offset: 0, cell: [] }, rect: null };
    const result = { picture: pic, caret, cells: null, skipped: 0 } as unknown as EditResult;
    s.follow([{ kind: 'InsertPicture', at: caret.pos, pic: 'p' } as unknown as EditCmd], result);
    const control = t.at.control + 1;
    const moved = s.items.get(0)![0];
    expect([s.seen(n)?.table.control, moved.at.control, ...moved.cells.map((c) => c.end.cell[0].control)]).toEqual([control, control, ...t.cells.map(() => control)]);
    s.follow([{ kind: 'TableDelete', table: moved.at }], { ...result, picture: null } as EditResult);
    expect(s.seen(n)).toBeNull();
  });

  test('되돌린 뒤에는 고르기가 없고, 목록이 다시 올 때까지 가진 목록을 믿지 않는다', async () => {
    const { fake, s } = await sample();
    const t = s.items.get(0)![0];
    const cell = t.cells[0].start;
    s.selectCell(t.at, at(0, 0));
    const n = s.moment();
    s.forget();
    expect([s.selection, s.seen(n)]).toEqual([null, null]);
    expect(await s.whenKnown(cell, 0, 20)).toBe(false);
    const before = tableCalls(fake).length;
    expect(await s.know(t.at, () => ({ top: 0, left: 0, bottom: 0, right: 0 }), 0, 0)).not.toBeNull();
    expect(tableCalls(fake).length).toBeGreaterThan(before);
    const known = s.whenKnown(cell, 0);
    s.reload();
    expect(await known).toBe(true);
  });

  test('칸을 넣은 답이 누른 뒤에 와도, 새 목록이 오면 끌어 칸을 고른다', async () => {
    for (const nested of [false, true]) {
      const { s } = await sample(nested);
      const t = s.items.get(0)!.find((x) => x.depth === (nested ? 1 : 0))!;
      const [from, to] = [center(t.cells[0]), center(t.cells.find((c) => c.row === 1 && c.col === 1)!)];
      s.press(0, from.x, from.y);
      expect(s.dragTo(0, from.x + 1, from.y)).toBe('text');
      const caret = { pos: t.cells[0].start, rect: null };
      s.follow([{ kind: 'TableInsertCol', table: t.at, col: 0, right: true }], { caret, cells: null, skipped: 0 } as unknown as EditResult);
      expect(s.dragTo(0, to.x, to.y)).toEqual({ page: 0, ...from });
      s.reload();
      await wait();
      expect([s.stale, s.dragTo(0, to.x, to.y), s.selection?.table]).toEqual([false, 'cells', t.at]);
      s.clear();
      // 미뤄 둔 끌기가 칸을 골랐으면, 이어서 누른 칸으로 돌아와도 칸 고르기다.
      s.press(0, from.x, from.y);
      s.follow([{ kind: 'TableInsertCol', table: t.at, col: 0, right: true }], { caret, cells: null, skipped: 0 } as unknown as EditResult);
      const pressed = s.dragTo(0, to.x, to.y) as { page: number; x: number; y: number };
      s.reload();
      await wait();
      expect(s.chooseDrag(s.moment(), pressed, { page: 0, ...to })).toEqual(t.cells[0].start);
      expect([s.dragTo(0, from.x + 1, from.y), s.selection?.range]).toEqual(['cells', { top: 0, left: 0, bottom: t.cells[0].rowSpan - 1, right: t.cells[0].colSpan - 1 }]);
    }
  });

  test('표 위에 놓인 글상자를 누르면 칸을 끌어 고르지 않는다', async () => {
    const cells = [0, 1, 2].flatMap((r) => [0, 1].map((c) => box(r, c, r * 20)));
    const item = piece(0, cells, { over: [[150, 5, 80, 10]] });
    const s = new TableSession(new StubBackend((pages) => ({ docId: 'd', revision: 1, pages: pages.map((page) => ({ page, tables: page === 0 ? [item] : [] })) })) as unknown as Backend, 'd');
    s.want([0], 1);
    await wait();
    s.press(0, 160, 10);
    expect([s.dragTo(0, 250, 50), s.selection]).toEqual(['text', null]);
    s.press(0, 110, 10);
    expect([s.dragTo(0, 250, 50), s.selection?.range]).toEqual(['cells', { top: 0, left: 0, bottom: 2, right: 1 }]);
  });
});
