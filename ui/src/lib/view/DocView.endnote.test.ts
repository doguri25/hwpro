// 이미 있는 미주의 글 고치기(M5 18절)의 화면: 쪽 보기를 통째로 띄워 누르기·띠·Esc·안 되는 명령을 본다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend, FAKE_MODEL, type FakeNote } from '../backend.fake';
import type { DocTab } from '../docs/docs.svelte';
import type { CaretRect, TextPos } from '../protocol';
import { ENDNOTE_TEXT } from '../edit/zoneText';
import { FormatSession } from '../format/formatSession.svelte';
import DocView from './DocView.svelte';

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
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const body = (para: number, offset: number) => ({ section: 0, para, offset, cell: [] });
const FOOT = FAKE_MODEL.pageHeight - FAKE_MODEL.originY;

/** 본문 두 문단. 문단 1의 글자 2에 두 문단짜리 미주. */
async function setup(more: Partial<FakeNote> = {}, paras = ['가나다', '라마바']) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', paras).docId;
  fake.setNotes(id, [{ mark: { para: 1, offset: 2 }, paras: ['  둘째', '이어서'], end: true, ...more }]);
  const sum = await fake.docStatus(id);
  const tab: DocTab = {
    docId: id, name: 'a.hwp', format: 'hwp', status: sum.status, newDoc: null, pages: (await fake.docPages(id)).pages,
    livePageCount: null, view: { zoom: 1, scrollTop: 0, page: 0, bar: '' },
  };
  const notes: string[] = [];
  const fmt = new FormatSession(fake, id, { delayMs: 0 });
  const view = mount(DocView, {
    target: document.body,
    props: { backend: fake, tab, onnotice: (m: string) => notes.push(m), fmt, onformat: () => {} },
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
  const press = async (x: number, y: number) => {
    const el = document.querySelector<HTMLElement>('.slot')!;
    const at = { clientX: parseFloat(el.style.left) + x, clientY: parseFloat(el.style.top) - scroller.scrollTop + y, button: 0, bubbles: true, cancelable: true };
    scroller.dispatchEvent(new PointerEvent('pointerdown', at));
    window.dispatchEvent(new PointerEvent('pointerup', at));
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
  const band = () => [...document.querySelectorAll<HTMLElement>('[data-testid="note-band"]')];
  const said = () => document.querySelector('.note-say')?.textContent;
  return { fake, id, view, fmt, editor, scroller, settle, press, key, typed, band, said, notes, text: () => fake.marginTextOf(id, 'note0') };
}
/** 미주 첫 줄의 셋째 글자("둘") 앞. */
const NOTE = [FAKE_MODEL.originX + 21, FOOT - 2 * FAKE_MODEL.lineHeight + 5] as const;

test('누르면 미주의 띠를 밝히고 바로 친다. 지우기 단추는 없다', async () => {
  const h = await setup();
  await h.press(...NOTE);
  expect(h.editor.zoneKind).toBe('endnote');
  expect([h.band().map((b) => b.textContent?.trim()), h.said()]).toEqual([['미주'], ENDNOTE_TEXT.entered]);
  expect(document.querySelector('button[aria-label="이 각주 지우기"]')).toBeNull();
  await h.typed('새 ');
  await h.key('Enter');
  expect(h.text()).toEqual(['  새 ', '둘째', '이어서']);
  await h.press(FAKE_MODEL.originX + 11, FAKE_MODEL.originY + 5);
  expect([h.editor.caret?.pos, h.band(), h.said()]).toEqual([body(0, 1), [], '']);
});

test('Esc로 본문의 그 번호 자리에 돌아가고 화면도 따라간다', async () => {
  const h = await setup();
  await h.press(...NOTE);
  h.scroller.scrollTop = 900;
  await h.key('Escape');
  expect([h.editor.caret?.pos, h.editor.zoneKind, h.band()]).toEqual([body(1, 2), null, []]);
  expect(h.scroller.scrollTop).toBeLessThan(200);
  await h.typed('끝');
  expect(h.fake.textOf(h.id)).toEqual(['가나다', '라마끝바']);
});

test('/미주는 커서 자리에 넣고 그 안에 선다. Esc 뒤의 첫 글자는 번호 뒤고, 그 번호 뒤에서 Backspace로 지운다', async () => {
  const h = await setup();
  await h.press(FAKE_MODEL.originX + 11, FAKE_MODEL.originY + 5);
  expect(await h.view.endnote('make')).toBe(true);
  await h.settle(20);
  expect([h.editor.zoneKind, h.band().map((b) => b.textContent?.trim()), h.said()]).toEqual(['endnote', ['미주'], ENDNOTE_TEXT.entered]);
  await h.typed('새 글');
  expect(h.text()).toEqual(['  새 글']);
  await h.key('Escape');
  await h.typed('이');
  expect([h.fake.textOf(h.id)[0], h.fake.notesOf(h.id).map((n) => [n.para, n.offset])]).toEqual(['가이나다', [[0, 1], [1, 2]]]);
  await h.key('Backspace');
  await h.key('Backspace');
  expect([h.fake.textOf(h.id)[0], h.fake.notesOf(h.id).map((n) => n.text), h.notes]).toEqual(['가나다', ['둘째\n이어서'], [ENDNOTE_TEXT.dropped]]);
  // 안에서는 명령으로 지운다.
  await h.press(...NOTE);
  expect(await h.view.endnote('drop')).toBe(true);
  expect([h.editor.caret?.pos, h.band(), h.fake.notesOf(h.id)]).toEqual([body(1, 2), [], []]);
});

test('/미주로 문서 끝에 새 쪽이 생기면 쪽 목록이 늦게 와도 화면이 그 미주로 간다', async () => {
  const h = await setup({}, Array.from({ length: 2 * FAKE_MODEL.parasPerPage }, (_, i) => `글${i}`));
  h.fake.setNotes(h.id, []);
  // 미주가 있으면 마지막 쪽 뒤에 미주만의 쪽이 하나 더 있다.
  const inner = h.fake as unknown as { pagesOf(e: unknown): object[]; anyRect(m: unknown, pos: TextPos): CaretRect | null };
  const [real, rect] = [inner.pagesOf.bind(h.fake), inner.anyRect.bind(h.fake)];
  inner.anyRect = (m, pos) => {
    const r = rect(m, pos);
    return r && pos.cell.length > 0 ? { ...r, page: 2 } : r;
  };
  inner.pagesOf = (e) => {
    const pages = real(e);
    return h.fake.notesOf(h.id).length > 0 ? [...pages, { ...pages[pages.length - 1], index: pages.length }] : pages;
  };
  const list = h.fake.docPages.bind(h.fake);
  h.fake.docPages = async (id) => {
    await new Promise((r) => setTimeout(r, 30));
    return list(id);
  };
  await h.press(FAKE_MODEL.originX + 11, FAKE_MODEL.originY + 5);
  expect(await h.view.endnote('make')).toBe(true);
  await h.settle(60);
  expect([h.editor.zoneKind, h.editor.caretRect?.page]).toEqual(['endnote', 2]);
  const tops = [...document.querySelectorAll<HTMLElement>('.slot')].map((el) => parseFloat(el.style.top));
  expect(h.scroller.scrollTop + VIEW.height).toBeGreaterThan(Math.max(...tops) + FAKE_MODEL.originY);
  expect(h.scroller.scrollTop).toBeGreaterThan(FAKE_MODEL.pageHeight);
  await h.typed('끝주');
  expect([h.text(), h.fake.textOf(h.id)[0]]).toEqual([['  끝주'], '글0']);
});

test('안 되는 명령은 미주의 말로 까닭을 말한다', async () => {
  const h = await setup();
  await h.press(...NOTE);
  h.fake.calls.length = 0;
  expect(await h.view.runTableCommand('표', '3x4')).toBe(false);
  expect(await h.view.pageSetup()).toBe(false);
  expect(await h.view.pageBreak()).toBe(false);
  expect(await h.view.pageNumber()).toBe(false);
  expect(await h.view.footnote('make')).toBe(false);
  expect(await h.view.endnote('make')).toBe(false);
  await h.view.insertAtCaret([new File(['x'], 'a.png', { type: 'image/png' })]);
  expect(h.notes).toEqual([ENDNOTE_TEXT.table, ENDNOTE_TEXT.pageSetup, ENDNOTE_TEXT.pageBreak, ENDNOTE_TEXT.pageNumber, ENDNOTE_TEXT.note, ENDNOTE_TEXT.inside.endnote, ENDNOTE_TEXT.picture]);
  expect(h.fake.calls.some((c) => c.name === 'doc_edit')).toBe(false);
});

test('고칠 수 없는 미주를 누르면 커서는 그대로고 까닭을 한 번 말한다', async () => {
  const h = await setup({ shut: 'place' });
  await h.press(FAKE_MODEL.originX + 11, FAKE_MODEL.originY + 5);
  await h.press(...NOTE);
  expect([h.editor.caret?.pos, h.band(), h.notes]).toEqual([body(0, 1), [], [ENDNOTE_TEXT.shut.place]]);
});

test.each([undefined, 'place', 'layout', 'object', 'locked'] as const)('미주로 시작하는 쪽으로 가도 커서는 본문에 남고, 다시 본문 쪽으로 가면 거기에 친다(%s)', async (shut) => {
  const h = await setup({ shut, locked: shut !== undefined }, Array.from({ length: 2 * FAKE_MODEL.parasPerPage }, (_, i) => `글${i}`));
  // 둘째 쪽은 첫 단 맨 위부터 미주다.
  const real = h.fake.docHit.bind(h.fake);
  const at = await h.fake.docCaret(h.id, { section: 0, para: 1, offset: 2, cell: [{ control: 100, cell: 0, para: 0 }] });
  h.fake.docHit = (id, page, x, y) => (page === 1 ? real(id, at!.page, at!.x + 1, at!.y + 5) : real(id, page, x, y));
  await h.press(FAKE_MODEL.originX + 11, FAKE_MODEL.originY + 25);
  expect(h.editor.caret?.pos).toEqual(body(1, 1));
  expect(await h.view.goToPage(2)).toBeNull();
  await h.key('Shift');
  expect([h.editor.caret?.pos, h.editor.zoneKind, h.band(), h.notes]).toEqual([body(1, 1), null, [], []]);
  expect(h.scroller.scrollTop).toBeGreaterThan(500);
  expect(await h.view.goToPage(1)).toBeNull();
  await h.typed('앞');
  expect([h.fake.textOf(h.id)[0], h.text()]).toEqual(['앞글0', ['  둘째', '이어서']]);
});

test('미주에서 글을 골라도 하나도 듣지 않는 글자 도구는 뜨지 않는다. 본문과 각주에서는 뜬다', async () => {
  const tool = () => document.querySelector('[role="toolbar"][aria-label="글자 도구"]');
  const all = { ctrlKey: true, code: 'KeyA' };
  for (const [end, shown] of [[true, false], [false, true]]) {
    const h = await setup({ end });
    const select = async () => {
      await h.key('a', all);
      h.fmt.refresh({ start: h.editor.selection!.anchor, end: h.editor.selection!.focus }, 0);
      await h.settle(400);
      expect(h.fmt.state?.locked).toBe(false);
    };
    await select();
    expect([end, !!tool()]).toEqual([end, true]);
    await h.press(...NOTE);
    await select();
    expect([end, h.editor.selectionText, !!tool()]).toEqual([end, '둘째\n이어서', shown]);
    cleanup.forEach((f) => f());
    cleanup = [];
  }
});
