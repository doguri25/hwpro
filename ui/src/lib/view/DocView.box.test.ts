// 본문에 붙은 글상자의 글 고치기의 화면: 쪽 보기를 통째로 띄워 누르기·Esc·글쇠·글자 도구·안 되는 명령을 본다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend, FAKE_MODEL } from '../backend.fake';
import type { DocTab } from '../docs/docs.svelte';
import { BOX_TEXT } from '../edit/zoneText';
import { FormatSession } from '../format/formatSession.svelte';
import type { CharProps } from '../protocol';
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

const FRAME = { x: 300, y: 400, lines: 2 };
const body = (para: number, offset: number) => ({ section: 0, para, offset, cell: [] });

/** 본문 두 문단. 문단 1의 글자 2에 두 문단짜리 글상자(보이는 줄은 둘). */
async function setup() {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  fake.setBox(id, { mark: { para: 1, offset: 2 }, paras: ['둘째', '이어서'], frame: FRAME });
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
  const said = () => document.querySelector('.note-say')?.textContent;
  return { fake, id, view, editor, scroller, settle, press, key, typed, said, notes, fmt, shaped, text: () => fake.marginTextOf(id, 'box') };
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
  expect(await h.view.runTableCommand('표', '3x4')).toBe(false);
  expect(await h.view.pageSetup()).toBe(false);
  expect(await h.view.pageBreak()).toBe(false);
  expect(await h.view.pageNumber()).toBe(false);
  await h.view.insertAtCaret([new File(['x'], 'a.png', { type: 'image/png' })]);
  expect(await h.view.footnote('make')).toBe(false);
  expect(h.notes).toEqual([BOX_TEXT.table, BOX_TEXT.pageSetup, BOX_TEXT.pageBreak, BOX_TEXT.pageNumber, BOX_TEXT.picture, BOX_TEXT.note]);
  expect(h.fake.calls.some((c) => c.name === 'doc_edit')).toBe(false);
});
