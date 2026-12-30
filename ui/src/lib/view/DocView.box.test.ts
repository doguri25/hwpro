// 본문에 붙은 글상자의 글 고치기의 화면: 쪽 보기를 통째로 띄워 누르기·Esc·글쇠·글자 도구·안 되는 명령을 본다.
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend, FAKE_MODEL } from '../backend.fake';
import type { DocTab } from '../docs/docs.svelte';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { BOX_TEXT } from '../edit/zoneText';
import { FormatSession } from '../format/formatSession.svelte';
import { BOX_LOOK_TEXT, BOX_MAKE_TEXT, TOOL_LABEL } from '../picture/pictureText';
import type { CharProps, EditCmd, PicItem, PicRef, TableCellBox, TableItem, TextPos } from '../protocol';
import { sendTable, type TableHost } from '../table/tableRoutes';
import { TABLE_TEXT } from '../table/tableText';
import { TableSession } from '../table/tableSession.svelte';
import DocView from './DocView.svelte';

vi.setConfig({ testTimeout: 20_000 });

/** 창 크기. jsdom은 배치를 하지 않아 0이라 쪽이 놓이지 않는다. */
const VIEW = { width: 1000, height: 900 };
let cleanup: (() => void)[] = [];

beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class {
    constructor(private cb: ResizeObserverCallback) {}
    observe(el: Element) { this.cb([{ target: el } as ResizeObserverEntry], this as unknown as ResizeObserver); }
    unobserve() {}
    disconnect() {}
  });
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(VIEW.width);
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(VIEW.height);
});
/** 띄운 화면을 내린다. */
const clean = () => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
};
afterEach(() => {
  clean();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const FRAME = { x: 300, y: 400, lines: 2 };
const body = (para: number, offset: number) => ({ section: 0, para, offset, cell: [] });

/** 본문 두 문단. 문단 1의 글자 2에 두 문단짜리 글상자(보이는 줄은 둘). */
const plain = async (fake: FakeBackend): Promise<string> => {
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  fake.setBox(id, { mark: { para: 1, offset: 2 }, paras: ['둘째', '이어서'], frame: FRAME });
  return id;
};
/** 본문 두 문단과, 문단 0에 달려 `y`에 놓인 한 문단짜리 글상자. */
const at = (y: number, lines = 1) => async (fake: FakeBackend): Promise<string> => {
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  fake.setBox(id, { mark: { para: 0, offset: 1 }, paras: ['공고제일호'], frame: { x: 300, y, lines } });
  return id;
};

async function setup(make = plain) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = await make(fake);
  const sum = await fake.docStatus(id);
  const tab: DocTab = {
    docId: id, name: 'a.hwp', format: 'hwp', status: sum.status, newDoc: null, pages: (await fake.docPages(id)).pages,
    livePageCount: null, view: { zoom: 1, scrollTop: 0, page: 0, bar: '' },
  };
  const notes: string[] = [];
  const shaped: CharProps[] = [];
  const fmt = new FormatSession(fake, id, { delayMs: 0 });
  const view = mount(DocView, {
    target: document.body,
    props: { backend: fake, tab, onnotice: (m: string) => notes.push(m), fmt, onformat: (p: CharProps) => shaped.push(p) },
  });
  flushSync();
  cleanup.push(() => void unmount(view));
  const editor = view.editSession()!;
  const scroller = document.querySelector<HTMLElement>('.scroller')!;
  const ta = document.querySelector('textarea')!;
  const settle = async (ms = 0) => {
    for (let i = 0; i < 4; i++) {
      await editor.idle();
      await new Promise((r) => setTimeout(r, i === 0 ? ms : 0));
      flushSync();
    }
  };
  await settle();
  const send = (type: string, x: number, y: number, init: PointerEventInit = {}) => {
    const el = document.querySelector<HTMLElement>('.slot')!;
    const at = { clientX: parseFloat(el.style.left) + x, clientY: parseFloat(el.style.top) - scroller.scrollTop + y, button: 0, bubbles: true, cancelable: true, ...init };
    const to = type === 'pointermove' || type === 'pointerup' ? window : scroller;
    to.dispatchEvent(type === 'dblclick' || type === 'contextmenu' ? new MouseEvent(type, at) : new PointerEvent(type, at));
    flushSync();
  };
  const press = async (x: number, y: number) => {
    send('pointerdown', x, y);
    send('pointerup', x, y);
    await settle();
  };
  const key = async (k: string, init: KeyboardEventInit = {}) => {
    ta.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init }));
    await settle();
  };
  const typed = async (data: string) => {
    ta.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }));
    await settle();
  };
  const said = () => document.querySelector('.note-say')?.textContent;
  return { fake, id, view, editor, scroller, settle, send, press, key, typed, said, notes, fmt, shaped, text: () => fake.marginTextOf(id, 'box') };
}
/** 상자 첫 줄의 둘째 글자 앞. */
const BOX = [FRAME.x + FAKE_MODEL.charWidth + 1, FRAME.y + 5] as const;

test('한 번 누르면 상자에 커서가 서고, 치면 상자에 들어간다. 본문을 누르면 나온다', async () => {
  const h = await setup();
  expect(h.said()).toBe('');
  await h.press(...BOX);
  expect([h.editor.zoneKind, h.said(), document.querySelector('[data-testid="note-band"]'), document.querySelector('.zone-band')]).toEqual(['textBox', BOX_TEXT.entered, null, null]);
  await h.typed('새 ');
  expect(h.text()).toEqual(['둘새 째', '이어서']);
  await h.press(FAKE_MODEL.originX + 11, FAKE_MODEL.originY + 5);
  expect([h.editor.caret?.pos, h.said()]).toEqual([body(0, 1), '']);
});

test('Esc로 그 도형이 달린 본문 자리에 돌아가 이어 친다. 화면은 그 자리가 보이게 넘어간다', async () => {
  const h = await setup();
  await h.press(...BOX);
  h.scroller.scrollTop = 900;
  await h.key('Escape');
  expect([h.editor.caret?.pos, h.editor.zoneKind]).toEqual([body(1, 2), null]);
  expect(h.scroller.scrollTop).toBeLessThan(200);
  await h.typed('끝');
  expect(h.fake.textOf(h.id)).toEqual(['가나다', '라마끝바']);
});

test('Tab은 다음 칸으로 가지 않고 본문처럼 탭 글자를 넣는다', async () => {
  const h = await setup();
  await h.press(...BOX);
  await h.key('Tab');
  expect([h.text(), h.editor.zoneKind, h.notes]).toEqual([['둘\t째', '이어서'], 'textBox', []]);
});

test('넘친 줄로 내려가면 한 줄로 알린다', async () => {
  const h = await setup();
  await h.press(...BOX);
  await h.key('Enter');
  expect(h.notes).toEqual([]);
  await h.key('Enter');
  await h.typed('넘침');
  expect([h.notes, h.text()]).toEqual([[BOX_TEXT.cut], ['둘', '', '넘침째', '이어서']]);
  expect(h.editor.zoneKind).toBe('textBox');
});

test('글을 고르면 글자 도구가 뜨고, 안 되는 명령은 글상자의 말로 까닭을 말한다', async () => {
  const h = await setup();
  await h.press(...BOX);
  await h.key('a', { ctrlKey: true });
  h.fmt.refresh(h.editor.formatRange(), h.editor.revision);
  await h.settle(400);
  expect(h.editor.selectionText).toBe('둘째\n이어서');
  const bold = document.querySelector<HTMLButtonElement>('[role="toolbar"][aria-label="글자 도구"] button[data-id="bold"]');
  bold!.click();
  expect(h.shaped).toEqual([{ bold: true }]);
  h.fake.calls.length = 0;
  expect(await h.view.pageSetup()).toBe(false);
  expect(await h.view.pageBreak()).toBe(false);
  expect(await h.view.pageNumber()).toBe(false);
  expect(await h.view.footnote('make')).toBe(false);
  expect(h.notes).toEqual([BOX_TEXT.pageSetup, BOX_TEXT.pageBreak, BOX_TEXT.pageNumber, BOX_TEXT.note]);
  expect(h.fake.calls.some((c) => c.name === 'doc_edit')).toBe(false);
});

const FRAMED = { page: 0, height: FAKE_MODEL.lineHeight };
/**
 * 상자의 둘째 문단에 두 줄 두 칸짜리 표가, 첫 문단에 그림이 든 문서. 가짜 문서는 상자 안의 글만 알아, 그 표와 그림의 자리는 여기서 답하고
 * 보낸 명령은 `sent`에 적는다.
 */
async function filled() {
  const h = await setup();
  const { control } = (await h.fake.docHit(h.id, 0, ...BOX))!.pos.cell[0];
  const inBox = (para: number, offset = 0): TextPos => ({ section: 0, para: 1, offset, cell: [{ control, cell: 0, para }] });
  const cell = (i: number, offset = 0): TextPos => ({ ...inBox(1, offset), cell: [...inBox(1).cell, { control: 0, cell: i, para: 0 }] });
  const at: PicRef = { section: 0, para: 1, cell: inBox(1).cell, control: 0 };
  const [x, y] = [FRAME.x, FRAME.y + 40];
  const cells = [0, 1, 2, 3].map((i): TableCellBox => ({
    row: i >> 1, col: i & 1, rowSpan: 1, colSpan: 1, x: x + (i & 1) * 60, y: y + (i >> 1) * 20, w: 60, h: 20, minW: 5, align: 'top', start: cell(i), end: cell(i, 2),
  }));
  const table: TableItem = {
    at, anchor: inBox(1), page: 0, x, y, w: 120, h: 40, rows: 2, cols: 2, depth: 1, placeW: 200, locked: false, inBox: true, titleRows: 0, splits: true, placement: 'block', cells, over: [],
  };
  const pic: PicItem = {
    at: { section: 0, para: 1, cell: inBox(0).cell, control: 0 }, anchor: inBox(0), page: 0, x: x + 150, y, width: 30, height: 30, placement: 'inline', z: 0, natural: [30, 30], locked: false,
    inBox: true, over: [], shape: { crop: { left: 0, top: 0, right: 0, bottom: 0 }, angle: 0, flip: { horz: false, vert: false } },
  };
  const deep = (p: TextPos) => p.cell.length === 2;
  const rectOf = (p: TextPos) => ({ ...FRAMED, x: cells[p.cell[1].cell].x + 2 + p.offset * FAKE_MODEL.charWidth, y: cells[p.cell[1].cell].y + 2 });
  const { docCaret, docHit, docSelect, docEdit } = h.fake;
  const sent: EditCmd[] = [];
  vi.spyOn(h.fake, 'docCaret').mockImplementation(async (...a) => (deep(a[1]) ? { ...rectOf(a[1]), zone: 'textBox' } : docCaret.apply(h.fake, a)));
  vi.spyOn(h.fake, 'docHit').mockImplementation(async (...a) => {
    const hit = cells.find((c) => a[2] >= c.x && a[2] < c.x + c.w && a[3] >= c.y && a[3] < c.y + c.h);
    return hit ? { pos: hit.start, rect: rectOf(hit.start), zone: 'textBox' } : docHit.apply(h.fake, a);
  });
  // 상자의 문단에서 고르면 상자 안이고, 본문에서 고르면 상자가 달린 자리에서 잘린다.
  vi.spyOn(h.fake, 'docSelect').mockImplementation(async (...a) => (deep(a[2]) && !deep(a[1])
    ? { anchor: a[1], focus: a[1].cell.length ? inBox(1) : body(1, 2), rects: [], ...(a[1].cell.length ? { zone: 'textBox' as const } : {}) }
    : docSelect.apply(h.fake, a)));
  vi.spyOn(h.fake, 'tables').mockImplementation(async (docId, pages) => ({ docId, revision: h.editor.revision, pages: pages.map((page) => ({ page, tables: page ? [] : [table] })) }));
  vi.spyOn(h.fake, 'docPictures').mockImplementation(async (docId, pages) => ({ docId, revision: h.editor.revision, pages: pages.map((page) => ({ page, pictures: page ? [] : [pic] })) }));
  // 글을 고치면 목록을 다시 묻는다.
  await h.press(...BOX);
  await h.typed('첫');
  await h.settle(200);
  vi.spyOn(h.fake, 'docEdit').mockImplementation(async (...a) => {
    sent.push(...a[1]);
    const caret = h.editor.caret!;
    const r = await docEdit.call(h.fake, h.id, [{ kind: 'InsertText', at: inBox(0), text: '' }]);
    return { ...r, caret };
  });
  return { ...h, at, cell, inBox, cells, pic, sent };
}
const tools = (label: string) => [...document.querySelectorAll<HTMLButtonElement>(`[role="toolbar"][aria-label="${label}"] button[data-id]`)];

test('상자 안 표의 칸에서는 Tab으로 다음 칸에 가고, 표 명령이 그 표에 간다. 자리와 캡션은 없다', async () => {
  const h = await filled();
  await h.press(h.cells[0].x + 5, h.cells[0].y + 5);
  await h.settle(100);
  expect([h.editor.zoneKind, h.editor.inCell]).toEqual(['textBox', true]);
  await h.key('Tab');
  expect(h.editor.caret?.pos).toEqual(h.cell(1));
  await h.key('Tab', { shiftKey: true });
  expect(h.editor.caret?.pos).toEqual(h.cell(0));
  await h.settle(400);
  expect(tools(TABLE_TEXT.toolLabel).map((b) => b.dataset.id)).toEqual(['rowBelow', 'colRight', 'delRows', 'delCols', 'fill', 'look']);
  h.sent.length = 0;
  expect(await h.view.runTableCommand('줄아래', '')).toBe(true);
  expect(h.sent).toEqual([{ kind: 'TableInsertRow', table: h.at, row: 0, below: true }]);
  h.sent.length = 0;
  h.notes.length = 0;
  expect(await h.view.caption('표 1')).toBe(false);
  expect(await h.view.runTableCommand('제목', '줄')).toBe(false);
  expect([h.sent, h.notes]).toEqual([[], [BOX_TEXT.tableSeat, BOX_TEXT.tableSeat]]);
});

test('상자의 글에는 표와 그림을 넣는다', async () => {
  const h = await filled();
  await h.press(...BOX);
  h.sent.length = 0;
  expect(h.editor.inCell).toBe(false);
  expect(await h.view.runTableCommand('표', '3x4')).toBe(true);
  expect(h.sent).toEqual([{ kind: 'TableCreate', at: h.inBox(0, 1), rows: 3, cols: 4 }]);
  h.sent.length = 0;
  await h.view.insertAtCaret([new File([png(40, 20) as BlobPart], 'a.png', { type: 'image/png' })]);
  expect(h.sent).toMatchObject([{ kind: 'InsertPicture', at: h.inBox(0, 1), placement: 'inline' }]);
  expect(h.notes).toEqual(['표 넣음']);
});

test('상자 안의 그림을 고르면 놓는 법과 캡션이 없는 도구가 뜬다', async () => {
  const h = await filled();
  await h.press(h.pic.x + 10, h.pic.y + 10);
  await h.settle(300);
  expect(tools(TOOL_LABEL).map((b) => b.dataset.id)).toEqual(['natural', 'crop', 'turn', 'remove']);
  // 자리를 옮기지 못하므로 왼쪽과 위의 손잡이는 없다.
  expect([...document.querySelectorAll<HTMLElement>('[data-handle]')].map((x) => x.dataset.handle)).toEqual(['e', 's', 'se']);
  h.sent.length = 0;
  expect(await h.view.caption('그림 1')).toBe(false);
  expect([h.sent, h.notes.at(-1)]).toEqual([[], BOX_TEXT.pictureSeat]);
});

/** 머리만 있는 PNG(크기만 읽힌다). */
function png(w: number, h: number): Uint8Array {
  const b = new Uint8Array(33);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  const v = new DataView(b.buffer);
  v.setUint32(16, w);
  v.setUint32(20, h);
  return b;
}
const NUMBER_TOOL = '[aria-label="쪽 번호"]';

/** 표의 둘째 줄 첫 칸과 둘째 칸의 금 위에 글상자가 놓인 문서. 상자의 첫 글자를 눌러 옆 칸까지 끌면 `picked`가 골라져야 한다. */
async function overTable() {
  let d = {} as TableCellBox;
  const h = await setup(async (f) => {
    const id = f.addTableSample('t.hwp').docId;
    d = (await f.tables(id, [0])).pages[0].tables[0].cells.find((c) => c.row === 1 && c.col === 0)!;
    f.setBox(id, { mark: { para: 0, offset: 2 }, paras: ['상자의글자입니다'], frame: { x: d.x + d.w - 40, y: d.y + 2, lines: 1 } });
    return id;
  });
  await h.settle(150);
  const texts = () => h.fake.tableState(h.id, h.fake.tableRefs(h.id)[0]).cells.map((c) => c.text);
  // 상자의 왼쪽 테두리를 비켜 첫 글자의 앞쪽 반을 누른다(테두리를 누르면 상자가 골라진다).
  const [x, y] = [d.x + d.w - 40 + 3, d.y + 8];
  const picked = '상자의글자입니다'.slice(0, Math.floor(61 / FAKE_MODEL.charWidth));
  const slow = (name: 'docHit' | 'docEdit') => {
    const real = h.fake[name].bind(h.fake) as (...a: unknown[]) => Promise<unknown>;
    vi.spyOn(h.fake, name).mockImplementation((async (...a: unknown[]) => (await new Promise((r) => setTimeout(r, 120)), real(...a))) as never);
  };
  return { ...h, texts, x, y, left: d.x + 10, cell: d, picked, slow, rest: '상자의글자입니다'.slice(picked.length) };
}

test('표 위의 상자에서 칸 경계를 넘겨 끌어도 상자의 글을 고른다', async () => {
  const h = await overTable();
  const { x, y, picked } = h;
  const cells = h.texts();
  // 커서가 선 뒤에 끌 때와, 누르고 곧바로 끌 때.
  for (const slow of [true, false]) {
    h.send('pointerdown', x + 1, y);
    if (slow) await h.settle();
    h.send('pointermove', x + 20, y, { buttons: 1 });
    h.send('pointermove', x + 61, y, { buttons: 1 });
    h.send('pointermove', x + 62, y, { buttons: 1 });
    await h.settle();
    h.send('pointermove', x + 61, y, { buttons: 1 });
    h.send('pointerup', x + 61, y);
    await h.settle();
    expect([slow, h.view.pickedCells(), h.editor.selectionText]).toEqual([slow, null, picked]);
  }
  await h.key('Delete');
  expect([h.texts(), h.text()]).toEqual([cells, [h.rest]]);
});

describe('표 위의 상자를 끌다가 답보다 먼저 뗀다', () => {
  type Over = Awaited<ReturnType<typeof overTable>>;
  const drag = (h: Over, x: number) => {
    h.send('pointerdown', x, h.y);
    h.send('pointermove', x + 19, h.y, { buttons: 1 });
    h.send('pointermove', h.x + 61, h.y, { buttons: 1 });
  };
  const fast = (h: Over, k: string, init: KeyboardEventInit = {}) =>
    document.querySelector('textarea')!.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init }));

  test('답이 늦거나, 앞에 친 글이 아직 들어가는 중이거나, 멈췄다 떼도 상자의 글이 골라진다', async () => {
    for (const how of ['곧바로', '늦은 답', '늦은 고침', '멈췄다 떼기'] as const) {
      const h = await overTable();
      if (how === '늦은 답') h.slow('docHit');
      if (how === '늦은 고침') {
        h.slow('docEdit');
        void h.typed('앞');
      }
      const cells = h.texts();
      drag(h, h.x + 1);
      if (how === '멈췄다 떼기') await h.settle(20);
      h.send('pointerup', h.x + 61, h.y);
      await h.settle(300);
      expect([how, h.editor.zoneKind, h.view.pickedCells(), h.editor.selectionText]).toEqual([how, 'textBox', null, h.picked]);
      await h.key('Delete');
      await h.settle(150);
      expect([how, h.texts(), h.text()]).toEqual([how, cells, [h.rest]]);
      clean();
    }
  });

  test('상자 안에서 Shift를 누른 채 끌어도 상자의 글을 넓혀 고른다', async () => {
    for (const quick of [true, false]) {
      const h = await overTable();
      const cells = h.texts();
      await h.press(h.x + 1, h.y);
      h.send('pointerdown', h.x + 20, h.y, { shiftKey: true });
      if (!quick) await h.settle();
      h.send('pointermove', h.x + 61, h.y, { buttons: 1 });
      if (!quick) await h.settle();
      h.send('pointerup', h.x + 61, h.y);
      await h.settle();
      expect([quick, h.view.pickedCells(), h.editor.selectionText]).toEqual([quick, null, h.picked]);
      await h.key('Delete');
      expect([quick, h.texts(), h.text()]).toEqual([quick, cells, [h.rest]]);
      clean();
    }
  });

  test('떼자마자 누른 글쇠도 칸이 아니라 상자의 글에 한다', async () => {
    const written: string[] = [];
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (t: string) => void written.push(t) } });
    const clip = (type: 'copy' | 'cut') => {
      const e = new Event(type, { bubbles: true, cancelable: true });
      Object.defineProperty(e, 'clipboardData', { value: { getData: () => '', setData: (_: string, t: string) => written.push(t) } });
      document.querySelector('textarea')!.dispatchEvent(e);
    };
    // 하는 일, 고른 글이 남는가, 클립보드에 실리는가.
    const cases: [string, (h: Over) => void, boolean, boolean][] = [
      ['Delete', (h) => fast(h, 'Delete'), false, false],
      ['Ctrl+Backspace', (h) => fast(h, 'Backspace', { ctrlKey: true }), false, false],
      ['복사', () => clip('copy'), true, true],
      ['잘라내기', () => clip('cut'), false, true],
    ];
    for (const [what, act, kept, copied] of cases) {
      written.length = 0;
      const h = await overTable();
      h.slow('docHit');
      const cells = h.texts();
      drag(h, h.x + 1);
      h.send('pointerup', h.x + 61, h.y);
      act(h);
      await h.settle(300);
      expect([what, h.texts(), h.text(), written, h.view.pickedCells()]).toEqual([what, cells, [(kept ? h.picked : '') + h.rest], copied ? [h.picked] : [], null]);
      clean();
    }
  });

  test('떼자마자 치거나 붙인 글도 칸이 아니라 상자의 고른 글을 갈음한다', async () => {
    const paste = (data: Record<string, string>) => {
      const e = new Event('paste', { bubbles: true, cancelable: true });
      Object.defineProperty(e, 'clipboardData', { value: { files: [], items: [], getData: (t: string) => data[t] ?? '', setData: () => {} } });
      document.querySelector('textarea')!.dispatchEvent(e);
    };
    const cases: [string, (h: Over) => void, string][] = [
      ['글자', (h) => void (fast(h, '새'), h.typed('새')), '새'],
      ['글', () => paste({ 'text/plain': '새글' }), '새글'],
      ['표', () => paste({ 'text/plain': '1\t2', 'text/html': '<table><tr><td>1</td><td>2</td></tr></table>' }), '1\t2'],
      // 칸을 고른 때의 글쇠(나누기·합치기)도 여기서는 글자다. 입력기의 것(229)도 그렇다.
      ['s', (h) => void (fast(h, 's', { code: 'KeyS' }) && h.typed('s')), 's'],
      ['m', (h) => void (fast(h, 'm', { code: 'KeyM' }) && h.typed('m')), 'm'],
      ['ㄴ', (h) => void (fast(h, 'Process', { code: 'KeyS', keyCode: 229 }) && h.typed('ㄴ')), 'ㄴ'],
    ];
    for (const [what, act, into] of cases) {
      const h = await overTable();
      h.slow('docHit');
      const cells = h.texts();
      drag(h, h.x + 1);
      h.send('pointerup', h.x + 61, h.y);
      act(h);
      await h.settle(300);
      expect([what, h.texts(), h.text(), h.view.pickedCells()]).toEqual([what, cells, [into + h.rest], null]);
      clean();
    }
  });

  test('앞 누름의 답이 늦게 와도, 누른 곳이 상자면 상자의 글을 고르고 칸이면 칸을 고른다', async () => {
    for (const first of ['칸', '상자'] as const) {
      const h = await overTable();
      h.slow('docHit');
      const cells = h.texts();
      const click = (x: number) => (h.send('pointerdown', x, h.y), h.send('pointerup', x, h.y));
      click(first === '칸' ? h.left : h.x + 1);
      await h.settle(60);
      const from = first === '칸' ? h.x + 1 : h.left;
      h.send('pointerdown', from, h.y);
      await h.settle(90);
      h.send('pointermove', from + 19, h.y, { buttons: 1 });
      h.send('pointermove', h.x + 61, h.y, { buttons: 1 });
      h.send('pointerup', h.x + 61, h.y);
      await h.settle(500);
      expect([first, (await h.view.pickedCells()?.read())?.length ?? 0, h.editor.selectionText]).toEqual([first, first === '칸' ? 0 : 2, first === '칸' ? h.picked : null]);
      await h.key('Delete');
      await h.settle(200);
      const [, , a, b] = cells;
      expect([first, h.texts(), h.text()]).toEqual(first === '칸' ? [first, cells, [h.rest]] : [first, cells.map((t) => (t === a || t === b ? '' : t)), [h.picked + h.rest]]);
      clean();
    }
  });

  test('Esc는 상자에서 나오고, 뒤에 친 글은 그 자리에 들어간다', async () => {
    const h = await overTable();
    h.slow('docHit');
    drag(h, h.x + 1);
    h.send('pointerup', h.x + 61, h.y);
    fast(h, 'Escape');
    await h.typed('끝');
    await h.settle(300);
    expect([h.editor.zoneKind, h.view.pickedCells(), h.text(), h.fake.textOf(h.id)[0].slice(0, 3)]).toEqual([null, null, ['상자의글자입니다'], expect.stringContaining('끝')]);
  });

  test('칸에서 시작한 끌기는 답이 늦어도 칸을 고르고, 떼자마자 누른 Delete는 그 칸들을 비운다', async () => {
    const h = await overTable();
    // 가짜는 이 표의 칸 누르기를 모르므로 핵심부처럼 누른 칸을 답하게 한다.
    const { start: pos, x, y } = h.cell;
    vi.spyOn(h.fake, 'docHit').mockImplementation(async () => (await new Promise((r) => setTimeout(r, 120)), { pos, rect: { page: 0, x, y, height: 20 } }));
    const cells = h.texts();
    drag(h, h.left);
    const { left, right } = h.view.pickedCells()!.cells.range;
    expect(right - left).toBe(1);
    h.send('pointerup', h.x + 61, h.y);
    fast(h, 'Delete');
    await h.typed('뒤');
    await h.settle(300);
    // 뒤에 친 글은 비운 뒤에, 누른 칸(커서가 선 칸)에 들어간다.
    expect(h.texts()).toEqual(cells.map((t) => (t === 'D' ? '뒤' : t === 'E' ? '' : t)));
    expect(h.text()).toEqual(['상자의글자입니다']);
  });
});

test('그림 위의 상자를 누르면 그림이 아니라 상자에 커서가 선다. 그 밖은 그림을 고른다', async () => {
  let p = { x: 0, y: 0 };
  const h = await setup(async (f) => {
    const id = f.addEditable('a.hwp', ['첫째', '둘째 문단']).docId;
    const info = await f.picPut(id, png(300, 120));
    await f.docEdit(id, [{ kind: 'InsertPicture', at: body(1, 1), name: info.name, width: null, height: null, placement: 'front' }]);
    p = (await f.docPictures(id, [0])).pages[0].pictures[0];
    f.setBox(id, { mark: { para: 0, offset: 1 }, paras: ['사진 설명'], frame: { x: p.x + 20, y: p.y + 40, lines: 1 } });
    return id;
  });
  await h.settle(150);
  // 글상자 안에서 글을 쓰는 동안의 테는 고른 것이 아니다.
  const frame = () => document.querySelector('[data-testid="pic-frame"]:not([data-box="writing"])');
  await h.press(p.x + 32, p.y + 45);
  await h.settle(50);
  expect([h.editor.zoneKind, frame() !== null]).toEqual(['textBox', false]);
  await h.press(p.x + 32, p.y + 10);
  await h.settle(50);
  expect([h.editor.zoneKind, frame() !== null]).toEqual([null, true]);
});

test('여백의 상자를 두 번 눌러도 상자에 남고, 빈 여백을 두 번 누르면 머리말·꼬리말에 들어간다', async () => {
  for (const [y, which] of [[10, 'header'], [1123 - 40, 'footer']] as const) {
    for (const quick of [false, true]) {
      const what = `${which} 빠르게=${quick}`;
      const h = await setup(at(y));
      const twice = async (x: number) => {
        for (let i = 0; i < 2; i++) {
          h.send('pointerdown', x, y + 5);
          h.send('pointerup', x, y + 5);
          if (!quick) await h.settle();
        }
        h.send('dblclick', x, y + 5);
      };
      await twice(312);
      await h.typed('새');
      expect([what, h.editor.zoneKind, h.text(), h.fake.marginTextOf(h.id, which), h.notes]).toEqual([what, 'textBox', ['공새고제일호'], [], []]);
      await twice(100);
      await h.settle();
      expect([what, h.editor.zoneKind]).toEqual([what, which]);
      clean();
    }
  }
});

test('여백의 상자를 오른쪽으로 눌러도 상자에 커서가 선다. 빈 여백은 커서를 그대로 둔다', async () => {
  const h = await setup(at(10));
  const menu = async (x: number) => {
    h.send('pointerdown', x, 15, { button: 2 });
    h.send('contextmenu', x, 15, { button: 2 });
    await h.settle(20);
    return document.querySelector(`[role="toolbar"][aria-label="${PAPER_MENU_TEXT.label}"]`) !== null;
  };
  await h.editor.caretAt(body(0, 0));
  expect([await menu(100), h.editor.zoneKind, h.editor.caret?.pos]).toEqual([true, null, body(0, 0)]);
  expect([await menu(312), h.editor.zoneKind, h.editor.caret?.pos.offset]).toEqual([true, 'textBox', 1]);
});

test('아래 여백의 상자는 글이 없는 곳을 눌러도 커서가 서고, 빈 여백은 쪽 번호 판을 연다', async () => {
  const y = 1123 - 50;
  const h = await setup(at(y, 2));
  await h.press(312, y + FAKE_MODEL.lineHeight + 5);
  await h.settle(20);
  expect([h.editor.zoneKind, document.querySelector(NUMBER_TOOL) !== null]).toEqual(['textBox', false]);
  await h.press(100, y + 5);
  await h.settle(20);
  expect([h.editor.zoneKind, document.querySelector(NUMBER_TOOL) !== null]).toEqual([null, true]);
});

test('넘친 줄에 커서를 두고 표의 금을 끌어도 글상자 안임을 잊지 않는다', async () => {
  const h = await setup(async (f) => {
    const id = f.addTableSample('t.hwp').docId;
    f.setBox(id, { mark: { para: 0, offset: 2 }, paras: ['하나', '둘', '셋'], frame: { x: 300, y: 600, lines: 2 } });
    return id;
  });
  const tables = new TableSession(h.fake, h.id);
  tables.want([0], h.editor.revision);
  await h.press(304, 605 + FAKE_MODEL.lineHeight);
  await h.key('ArrowDown');
  await h.settle(20);
  expect([h.editor.zoneKind, h.editor.caretRect]).toEqual(['textBox', null]);
  const host: TableHost = { editor: h.editor, tables, say: () => {}, rejected: () => {} };
  expect(await sendTable(host, { kind: 'TableMoveLine', table: h.fake.tableRefs(h.id)[0], line: 1, delta: 750 }, null)).toBe(true);
  expect([h.editor.zoneKind, h.editor.inCell]).toEqual(['textBox', false]);
});

/** 표의 금 손잡이를 누르고 `dx`·`dy`만큼 끌어 놓는다(쪽 px). 손잡이의 `up`만큼 아래를 누른다. */
async function pull(h: Awaited<ReturnType<typeof setup>>, el: HTMLElement, dx: number, dy: number, up = 2): Promise<void> {
  const slot = document.querySelector<HTMLElement>('.slot')!;
  const x = parseFloat(slot.style.left);
  const y = parseFloat(slot.style.top);
  const from = { x: parseFloat(el.style.left) + parseFloat(el.style.width) / 2, y: parseFloat(el.style.top) + up };
  const at = { clientX: from.x, clientY: from.y - h.scroller.scrollTop, button: 0, bubbles: true, cancelable: true };
  el.dispatchEvent(new PointerEvent('pointerdown', at));
  h.send('pointermove', from.x - x + dx, from.y - y + dy, { buttons: 1 });
  h.send('pointerup', from.x - x + dx, from.y - y + dy);
  await h.settle(60);
}
const lineHandle = (line: number) => document.querySelector<HTMLElement>(`[data-testid="table-line-handle"][data-line="${line}"]`)!;
const rowHandle = (row: number) => document.querySelector<HTMLElement>(`[data-testid="table-row-handle"][data-row="${row}"]`)!;

test('표의 금을 끌어 놓거나 되돌려도 화면과 커서가 그대로다', async () => {
  const h = await setup(async (f) => f.addTableSample('t.hwp').docId);
  await h.settle(150);
  const cells = async () => (await h.fake.tables(h.id, [0])).pages[0].tables[0].cells;
  const cell = async (row: number, col: number) => (await cells()).find((c) => c.row === row && c.col === col)!;
  // 커서는 끄는 금보다 아래 줄에 있어, 줄이 자라면 함께 내려간다.
  await h.editor.caretAt((await cell(2, 1)).start);
  const caret = h.editor.caret!.pos;
  expect(caret.cell).toHaveLength(1);
  const top = h.editor.caretRect!.y;
  h.scroller.scrollTop = 250;
  h.scroller.dispatchEvent(new Event('scroll'));
  await h.settle(150);
  const tall = (await cell(1, 0)).h;
  await pull(h, rowHandle(1), 0, 20);
  expect((await cell(1, 0)).h).toBeCloseTo(tall + 20);
  expect([h.scroller.scrollTop, h.editor.caret!.pos, h.editor.caretRect!.y]).toEqual([250, caret, top + 20]);
  const wide = (await cell(1, 0)).w;
  await pull(h, lineHandle(1), 10, 0);
  expect((await cell(1, 0)).w).toBeCloseTo(wide + 10);
  expect([h.scroller.scrollTop, h.editor.caret!.pos]).toEqual([250, caret]);
  // 되돌리고 다시 해도 표의 첫 칸으로 끌려가지 않는다.
  for (const k of ['z', 'z', 'y', 'y']) {
    await h.key(k, { ctrlKey: true });
    expect([k, h.editor.caret!.pos]).toEqual([k, caret]);
  }
  expect((await cell(1, 0)).h).toBeCloseTo(tall + 20);
  expect(h.scroller.scrollTop).toBe(250);
});

test('표의 금 위에 놓인 글상자를 누르면 글상자에 들어간다. 그 밖의 같은 금은 끌린다', async () => {
  const h = await setup(async (f) => {
    const id = f.addTableSample('t.hwp').docId;
    const c = (await f.tables(id, [0])).pages[0].tables[0].cells.find((x) => x.row === 1 && x.col === 0)!;
    f.setBox(id, { mark: { para: 0, offset: 2 }, paras: ['상자의 글'], frame: { x: c.x + c.w - 40, y: c.y, lines: 1 } });
    return id;
  });
  await h.settle(150);
  const width = async () => (await h.fake.tables(h.id, [0])).pages[0].tables[0].cells.find((c) => c.row === 1 && c.col === 0)!;
  const before = await width();
  const el = lineHandle(1);
  const slot = document.querySelector<HTMLElement>('.slot')!;
  const inBox = parseFloat(slot.style.top) + before.y - parseFloat(el.style.top) + 5;
  await pull(h, el, 0, 0, inBox);
  expect(h.editor.zoneKind).toBe('textBox');
  // 상자 안에서 끌면 금이 아니라 상자의 글을 고른다.
  await pull(h, lineHandle(1), 30, 0, inBox);
  expect([h.editor.zoneKind, h.editor.hasSelection, (await width()).w]).toEqual(['textBox', true, before.w]);
  expect(h.fake.calls.some((c) => c.name === 'doc_edit')).toBe(false);
  await pull(h, lineHandle(1), 10, 0, inBox + FAKE_MODEL.lineHeight);
  expect((await width()).w).toBeCloseTo(before.w + 10);
});

test('금이 지나는 상자를 누르고 바로 한 것도 앞 커서 자리나 앞서 고른 글이 아니라 상자에 한다', async () => {
  // 상자의 '상자' 뒤를 누른다. 앞서 본문 첫 문단을 골라 두었는가, 하는 일, 상자에 남는 글.
  const cases: [boolean, (h: Awaited<ReturnType<typeof setup>>) => unknown, string][] = [
    [false, (h) => h.typed('새'), '새'],
    [true, (h) => h.typed('새'), '새'],
    [true, () => document.querySelector('textarea')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Backspace', bubbles: true, cancelable: true })), ''],
  ];
  for (const [picked, act, into] of cases)
    for (const which of ['세로 금', '가로 금']) {
      const h = await setup(async (f) => {
        const id = f.addTableSample('t.hwp').docId;
        const c = (await f.tables(id, [0])).pages[0].tables[0].cells.find((x) => x.row === 1 && x.col === 0)!;
        f.setBox(id, { mark: { para: 0, offset: 2 }, paras: ['상자의 글'], frame: { x: c.x + c.w - 40, y: which === '세로 금' ? c.y : c.y - 8, lines: 1 } });
        return id;
      });
      await h.settle(150);
      const cell = (await h.fake.tables(h.id, [0])).pages[0].tables[0].cells.find((c) => c.row === 1 && c.col === 0)!;
      await h.editor.caretAt({ section: 0, para: 0, offset: 0, cell: [] });
      if (picked) await h.key('End', { shiftKey: true });
      expect(h.editor.hasSelection).toBe(picked);
      const body = h.fake.textOf(h.id)[0];
      h.fake.setLatency(30);
      const el = which === '세로 금' ? lineHandle(1) : rowHandle(0);
      const slot = document.querySelector<HTMLElement>('.slot')!;
      const [left, top] = [parseFloat(slot.style.left), parseFloat(slot.style.top)];
      const [x, y] = which === '세로 금' ? [cell.x + cell.w, cell.y + 5] : [cell.x + cell.w - 15, cell.y];
      const at = { clientX: left + x, clientY: top + y - h.scroller.scrollTop, button: 0, bubbles: true, cancelable: true };
      el.dispatchEvent(new PointerEvent('pointerdown', at));
      window.dispatchEvent(new PointerEvent('pointerup', at));
      void act(h);
      await h.settle(400);
      const [text] = h.text();
      expect([which, picked, h.editor.zoneKind, h.fake.textOf(h.id)[0]]).toEqual([which, picked, 'textBox', body]);
      expect([which, picked, text.length, text.includes('새')]).toEqual([which, picked, into === '' ? 4 : 6, into !== '']);
      clean();
    }
});

// ---- 글상자 만들기, 크기와 자리 ----

const FRAME_EL = '[data-testid="pic-frame"]';
/** 글상자가 없는 본문 두 문단. */
const none = async (fake: FakeBackend): Promise<string> => fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
/** 그 문서에 마지막으로 보낸 고침들. */
const sent = (h: Awaited<ReturnType<typeof setup>>) => h.fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds[0]);
const grip = (q: string) => document.querySelector<HTMLElement>(`${FRAME_EL} ${q}`)!;
const drag = async (h: Awaited<ReturnType<typeof setup>>, el: HTMLElement, dx: number, dy: number) => {
  const at = (type: string, x: number, y: number) => new PointerEvent(type, { clientX: x, clientY: y, button: 0, bubbles: true, cancelable: true });
  el.dispatchEvent(at('pointerdown', 400, 400));
  window.dispatchEvent(at('pointermove', 400 + dx, 400 + dy));
  window.dispatchEvent(at('pointerup', 400 + dx, 400 + dy));
  flushSync();
  await h.settle(150);
};

test('/글상자는 커서 자리에 글상자를 넣고 그 안에 커서를 둔다. 친 글이 들어가고, 되돌리면 사라진다', async () => {
  const h = await setup(none);
  await h.press(FAKE_MODEL.originX + 11, FAKE_MODEL.originY + 5);
  expect(await h.view.textBox()).toBe(true);
  await h.settle(150);
  expect(sent(h)).toEqual([{ kind: 'InsertBox', at: body(0, 1), width: 17008, height: 7087, placement: 'inline' }]);
  expect([h.editor.zoneKind, h.notes]).toEqual(['textBox', [BOX_MAKE_TEXT.made]]);
  // 안에서 글을 쓰는 동안에도 테와 손잡이가 보인다. 도구는 고른 뒤에 뜬다.
  expect([document.querySelector<HTMLElement>(FRAME_EL)?.dataset.box, document.querySelector(`[aria-label="${BOX_MAKE_TEXT.toolLabel}"]`)]).toEqual(['writing', null]);
  await h.typed('안내');
  expect(h.text()).toEqual(['안내']);
  // 이미 글상자 안이면 그 상자를 고른다.
  expect(await h.view.textBox()).toBe(true);
  await h.settle(150);
  expect([sent(h).length, document.querySelector<HTMLElement>(FRAME_EL)?.dataset.box]).toEqual([2, 'chosen']);
  const tools = [...document.querySelectorAll<HTMLButtonElement>(`[aria-label="${BOX_MAKE_TEXT.toolLabel}"] button`)].map((b) => b.dataset.id);
  expect(tools).toEqual(['inline', 'wrap', 'front', 'line', 'fill', 'remove']);
  await h.key('Escape');
  await h.key('z', { ctrlKey: true });
  await h.key('z', { ctrlKey: true });
  expect([h.fake.textOf(h.id), document.querySelector(FRAME_EL)]).toEqual([['가나다', '라마바'], null]);
});

test('손잡이를 끌어 크기를 바꿔도 커서는 상자 안에 있어 이어 친다. 지우기 글쇠는 글을 지운다', async () => {
  const h = await setup();
  await h.press(...BOX);
  await h.settle(150);
  await drag(h, grip('[data-handle="se"]'), 40, 30);
  const [cmd] = sent(h) as Extract<EditCmd, { kind: 'SetPicture' }>[];
  const was = { width: 20 * FAKE_MODEL.charWidth, height: FRAME.lines * FAKE_MODEL.lineHeight };
  // 모서리는 두 변을 따로 바꾼다(비율을 지키지 않는다).
  expect(cmd).toMatchObject({ kind: 'SetPicture', width: (was.width + 40) * 75, height: (was.height + 30) * 75, dx: 0, dy: 0, placement: null });
  expect([h.editor.zoneKind, document.querySelector<HTMLElement>(FRAME_EL)?.dataset.box]).toEqual(['textBox', 'writing']);
  await h.key('Backspace');
  expect(h.text()).toEqual(['째', '이어서']);
});

test('테두리를 누르면 골라지고, 끌면 옮겨지고, Delete는 상자를 지운다. 안을 누르면 글을 고친다', async () => {
  const h = await setup();
  await h.settle(150);
  await h.press(FRAME.x + 60, FRAME.y - 2);
  await h.settle(150);
  expect(document.querySelector<HTMLElement>(FRAME_EL)?.dataset.box).toBe('chosen');
  await drag(h, grip('[data-side="n"]'), 15, 20);
  expect(sent(h)).toEqual([expect.objectContaining({ kind: 'SetPicture', dx: 15 * 75, dy: 20 * 75, width: null })]);
  await h.press(BOX[0] + 15, BOX[1] + 20);
  await h.settle(150);
  expect([h.editor.zoneKind, document.querySelector<HTMLElement>(FRAME_EL)?.dataset.box]).toEqual(['textBox', 'writing']);
  await h.press(FRAME.x + 75, FRAME.y + 18);
  await h.key('Delete');
  expect([h.text(), document.querySelector(FRAME_EL)]).toEqual([[], null]);
  expect(h.fake.textOf(h.id)).toEqual(['가나다', '라마바']);
});

test('표 칸 안에도 넣고 쓴다. 테는 그 상자를 두르고, Esc는 그 칸으로 나온다', async () => {
  const h = await setup(async (f) => f.addTableSample('t.hwp').docId);
  await h.settle(150);
  const cell = (await h.fake.tables(h.id, [0])).pages[0].tables[0].cells[0];
  await h.editor.caretAt(cell.start);
  expect(await h.view.textBox()).toBe(true);
  await h.settle(150);
  expect(sent(h)).toEqual([expect.objectContaining({ kind: 'InsertBox', at: cell.start })]);
  await h.typed('칸 안내');
  await h.settle(150);
  expect([h.text(), h.editor.zoneKind, h.editor.boxAt?.cell]).toEqual([['칸 안내'], 'textBox', cell.start.cell]);
  expect(document.querySelector<HTMLElement>(FRAME_EL)?.dataset.box).toBe('writing');
  await h.key('Escape');
  await h.settle(150);
  expect([h.editor.zoneKind, h.editor.caret?.pos.cell]).toEqual([null, cell.start.cell]);
});

test('선과 배경을 도구와 막대로 바꾼다. 글을 쓰는 중에도 되고, 고른 글상자가 없으면 까닭을 말한다', async () => {
  const h = await setup();
  await h.settle(150);
  expect(await h.view.textBox('배경 노랑')).toBe(false);
  expect(h.notes.splice(0)).toEqual([BOX_LOOK_TEXT.pick]);
  // 글을 쓰는 중: 커서는 상자 안에 그대로다.
  await h.press(...BOX);
  await h.settle(150);
  expect(await h.view.textBox('배경 노랑')).toBe(true);
  await h.settle(150);
  expect(sent(h).at(-1)).toMatchObject({ kind: 'SetBox', fill: { color: '#fff2cc' } });
  expect([h.editor.zoneKind, document.querySelector<HTMLElement>(FRAME_EL)?.dataset.box]).toEqual(['textBox', 'writing']);
  // 이미 그런 모양이면 그렇다고 말한다. 못 읽는 글은 보내지 않는다.
  expect([await h.view.textBox('배경 노랑'), await h.view.textBox('선 물결')]).toEqual([true, false]);
  expect(h.notes.splice(0)).toEqual([BOX_LOOK_TEXT.unchanged, BOX_LOOK_TEXT.lineArg]);
  // 고른 뒤에는 도구의 둘째 줄에 지금 모양이 눌려 보인다.
  await h.view.textBox();
  await h.settle(150);
  const button = (id: string) => document.querySelector<HTMLButtonElement>(`[aria-label="${BOX_MAKE_TEXT.toolLabel}"] button[data-id="${id}"]`);
  button('fill')!.click();
  flushSync();
  expect(button('fill:#fff2cc')?.getAttribute('aria-pressed')).toBe('true');
  button('line')!.click();
  flushSync();
  expect(button('line:solid')?.getAttribute('aria-pressed')).toBe('true');
  button('line:none')!.click();
  await h.settle(150);
  expect(sent(h).at(-1)).toMatchObject({ kind: 'SetBox', edge: { line: null } });
  expect([button('line:none')?.getAttribute('aria-pressed'), button('line:solid')?.getAttribute('aria-pressed')]).toEqual(['true', 'false']);
  await h.key('z', { ctrlKey: true });
  await h.key('z', { ctrlKey: true });
  const [box] = (await h.fake.docPictures(h.id, [0])).pages[0].pictures;
  expect(box.look).toEqual({ line: { style: 'solid', width: 1, color: '#000000' }, fill: '#ffffff', fancy: false });
});

test('잠긴 상자는 글만 고친다', async () => {
  const k = await setup(async (f) => {
    const id = f.addEditable('a.hwp', ['가나다', '라마바']).docId;
    f.setBox(id, { mark: { para: 1, offset: 2 }, paras: ['둘째'], frame: FRAME, locked: true });
    return id;
  });
  await k.settle(150);
  await k.press(FRAME.x + 60, FRAME.y - 2);
  expect([document.querySelector<HTMLElement>(FRAME_EL)?.dataset.locked, k.notes.splice(0)]).toEqual(['true', [BOX_MAKE_TEXT.locked]]);
  expect(await k.view.textBox('선 점선')).toBe(false);
  expect([k.notes, sent(k)]).toEqual([[BOX_LOOK_TEXT.locked], []]);
});
