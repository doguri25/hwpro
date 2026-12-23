// 이미 있는 각주의 글 고치기(N6 ①)의 화면: 쪽 보기를 통째로 띄워 누르기·띠·Esc·글쇠·글자 도구·안 되는 명령을 본다.
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend, FAKE_MODEL } from '../backend.fake';
import type { DocTab } from '../docs/docs.svelte';
import { NOTE_TEXT } from '../edit/zoneText';
import { FormatSession } from '../format/formatSession.svelte';
import type { CharProps } from '../protocol';
import DocView from './DocView.svelte';
import { BOTTOM_PAD } from './layout';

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

/** 본문 두 문단. 문단 1의 글자 2에 두 문단짜리 각주. */
async function setup() {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  fake.setNotes(id, [{ mark: { para: 1, offset: 2 }, paras: ['  둘째', '이어서'] }]);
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
  const band = () => [...document.querySelectorAll<HTMLElement>('[data-testid="note-band"]')];
  const said = () => document.querySelector('.note-say')?.textContent;
  return { fake, id, view, editor, scroller, settle, press, key, typed, band, said, notes, fmt, shaped, text: () => fake.marginTextOf(id, 'note0') };
}
/** 각주 첫 줄의 셋째 글자("둘") 앞. */
const NOTE = [FAKE_MODEL.originX + 21, FOOT - 2 * FAKE_MODEL.lineHeight + 5] as const;

describe('각주를 누르고 바로 고치기', () => {
  test('한 번 누르면 그 각주의 띠만 밝히고, 본문을 누르면 거둔다', async () => {
    const h = await setup();
    expect([h.band(), h.said()]).toEqual([[], '']);
    await h.press(...NOTE);
    expect(h.editor.zoneKind).toBe('footnote');
    expect(h.band()).toHaveLength(1);
    expect([h.band()[0].textContent?.trim(), h.band()[0].style.height, h.said()]).toEqual(['각주', `${2 * FAKE_MODEL.lineHeight}px`, NOTE_TEXT.entered]);
    expect([document.querySelector('.veil'), document.querySelector('.zone-band')]).toEqual([null, null]);
    await h.press(FAKE_MODEL.originX + 11, FAKE_MODEL.originY + 5);
    expect([h.editor.caret?.pos, h.band(), h.said()]).toEqual([body(0, 1), [], '']);
  });

  test('치면 각주에 들어가고 띠가 줄을 따라 늘어난다', async () => {
    const h = await setup();
    await h.press(...NOTE);
    await h.typed('새 ');
    await h.key('Enter');
    expect(h.text()).toEqual(['  새 ', '둘째', '이어서']);
    await h.settle(200);
    expect(h.band()[0].style.height).toBe(`${3 * FAKE_MODEL.lineHeight}px`);
  });

  test('Esc로 본문의 그 번호 자리에 돌아가 이어 친다. 화면은 그 자리가 보이게 넘어간다', async () => {
    const h = await setup();
    await h.press(...NOTE);
    h.scroller.scrollTop = 900;
    await h.key('Escape');
    expect([h.editor.caret?.pos, h.editor.zoneKind, h.band()]).toEqual([body(1, 2), null, []]);
    expect(h.scroller.scrollTop).toBeLessThan(200);
    await h.typed('끝');
    expect(h.fake.textOf(h.id)).toEqual(['가나다', '라마끝바']);
  });

  test('글을 고르면 글자 도구가 뜨고, 안 되는 명령은 각주의 말로 까닭을 말한다', async () => {
    const h = await setup();
    await h.press(...NOTE);
    await h.key('a', { ctrlKey: true });
    h.fmt.refresh(h.editor.formatRange(), h.editor.revision);
    await h.settle(400);
    expect(h.editor.selectionText).toBe('둘째\n이어서');
    const bold = document.querySelector<HTMLButtonElement>('[role="toolbar"][aria-label="글자 도구"] button[data-id="bold"]');
    expect(bold).not.toBeNull();
    bold!.click();
    expect(h.shaped).toEqual([{ bold: true }]);
    h.fake.calls.length = 0;
    expect(await h.view.runTableCommand('표', '3x4')).toBe(false);
    expect(await h.view.pageSetup()).toBe(false);
    expect(await h.view.pageBreak()).toBe(false);
    expect(await h.view.pageNumber()).toBe(false);
    await h.view.insertAtCaret([new File(['x'], 'a.png', { type: 'image/png' })]);
    expect(h.notes).toEqual([NOTE_TEXT.table, NOTE_TEXT.pageSetup, NOTE_TEXT.pageBreak, NOTE_TEXT.pageNumber, NOTE_TEXT.picture]);
    expect(h.fake.calls.some((c) => c.name === 'doc_edit')).toBe(false);
  });
});

describe('넣고 지우기(N6 ②)', () => {
  const button = () => document.querySelector<HTMLButtonElement>('button[aria-label="이 각주 지우기"]');

  test('/각주는 커서 자리에 넣고 그 안에 선다. Esc 뒤의 첫 글자는 번호 뒤다', async () => {
    const h = await setup();
    await h.press(FAKE_MODEL.originX + 11, FAKE_MODEL.originY + 5);
    expect(await h.view.footnote('make')).toBe(true);
    await h.settle();
    expect([h.editor.zoneKind, h.band().length, h.said(), document.activeElement?.tagName]).toEqual(['footnote', 1, NOTE_TEXT.entered, 'TEXTAREA']);
    await h.typed('출처');
    await h.key('Escape');
    expect([h.editor.caret?.pos, h.editor.caret?.after]).toEqual([body(0, 1), 100]);
    await h.typed('끝');
    expect(h.fake.textOf(h.id)).toEqual(['가끝나다', '라마바']);
    expect(h.fake.notesOf(h.id).map((n) => [n.para, n.offset, n.text])).toEqual([[0, 1, '출처'], [1, 2, '둘째\n이어서']]);
    expect(h.notes).toEqual([]);
  });

  test('넣은 뒤 각주의 커서는 입력 막대에 가리지 않는 높이에 온다', async () => {
    const h = await setup();
    await h.press(FAKE_MODEL.originX + 11, FAKE_MODEL.originY + 5);
    await h.view.footnote('make');
    await h.settle();
    const caret = document.querySelector<HTMLElement>('.caret')!;
    const bottom = parseFloat(caret.style.top) + parseFloat(caret.style.height) - h.scroller.scrollTop;
    expect(bottom).toBeGreaterThan(0);
    expect(bottom).toBeLessThanOrEqual(VIEW.height - BOTTOM_PAD);
  });

  test('띠의 단추로 지우면 본문의 그 자리로 나오고 한 줄로 알린다', async () => {
    const h = await setup();
    expect(button()).toBeNull();
    await h.press(...NOTE);
    const b = button()!;
    expect([b.textContent, b.tabIndex, b.getAttribute('aria-disabled')]).toEqual([NOTE_TEXT.drop, -1, 'false']);
    b.click();
    await h.settle();
    expect([h.editor.caret?.pos, h.editor.zoneKind, h.fake.notesOf(h.id), h.notes, button()]).toEqual([body(1, 2), null, [], [NOTE_TEXT.dropped], null]);
    await h.key('z', { ctrlKey: true });
    expect(h.fake.notesOf(h.id)).toHaveLength(1);
  });

  test('지울 수 없는 각주의 단추는 올려 놓으면 꺼지고 까닭을 단다', async () => {
    const h = await setup();
    await h.press(...NOTE);
    h.fake.lockParagraph(h.id, 1);
    button()!.dispatchEvent(new PointerEvent('pointerenter'));
    await h.settle();
    expect([button()!.getAttribute('aria-disabled'), button()!.title]).toEqual(['true', NOTE_TEXT.cannotDrop.locked]);
    button()!.click();
    await h.settle();
    expect([h.fake.notesOf(h.id).length, h.notes]).toEqual([1, []]);
    // 막대로 쳐도 까닭을 말한다.
    expect(await h.view.footnote('drop')).toBe(false);
    expect(h.notes).toEqual([NOTE_TEXT.cannotDrop.locked]);
  });
});
