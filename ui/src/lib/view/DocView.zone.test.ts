// 머리말·꼬리말에 들어가 고치기(N5 ⑥)의 화면: 쪽 보기를 통째로 띄워 두 번 누르기·쪽 번호 판·Esc·글쇠를 본다.
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend, type FakeMargin } from '../backend.fake';
import type { DocTab } from '../docs/docs.svelte';
import type { MarginKind, TextPos } from '../protocol';
import { PAGE_NUMBER_TEXT } from '../edit/pageNumberText';
import { ZONE_TEXT } from '../edit/zoneText';
import { TABLE_TEXT } from '../table/tableText';
import DocView from './DocView.svelte';

/** 창 크기. jsdom은 배치를 하지 않아 0이라 쪽이 놓이지 않는다. */
const VIEW = { width: 1000, height: 900 };
const FOOT = 1123 - 40;
const HEAD = 25;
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

const body = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const LONG = Array.from({ length: 40 }, (_, i) => `문단 ${i}`);

async function setup(margins: Partial<Record<MarginKind, FakeMargin>>, paras = ['가나다', '라마바'], sample = (f: FakeBackend) => f.addEditable('a.hwp', paras)) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = sample(fake).docId;
  for (const w of ['header', 'footer'] as const) if (margins[w]) fake.setMargin(id, w, margins[w]);
  const sum = await fake.docStatus(id);
  const tab: DocTab = {
    docId: id, name: 'a.hwp', format: 'hwp', status: sum.status, newDoc: null, pages: (await fake.docPages(id)).pages,
    livePageCount: null, view: { zoom: 1, scrollTop: 0, page: 0, bar: '' },
  };
  const notes: string[] = [];
  const rejected: string[] = [];
  const view = mount(DocView, {
    target: document.body,
    props: { backend: fake, tab, onnotice: (m: string) => notes.push(m), onEditRejected: (e: Error) => rejected.push(e.message) },
  });
  flushSync();
  cleanup.push(() => void unmount(view));
  const editor = view.editSession()!;
  const scroller = document.querySelector<HTMLElement>('.scroller')!;
  const ta = document.querySelector('textarea')!;
  /** 줄과 화면이 가라앉을 때까지. */
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await editor.idle();
      await new Promise((r) => setTimeout(r, 0));
      flushSync();
    }
  };
  await settle();
  /** 쪽 좌표 → 창 좌표(확대 1). */
  const paper = (page: number) => {
    const el = document.querySelectorAll<HTMLElement>('.slot')[page];
    return { left: parseFloat(el.style.left), top: parseFloat(el.style.top) - scroller.scrollTop };
  };
  const send = (type: string, x: number, y: number, page = 0, init: PointerEventInit = {}) => {
    const p = paper(page);
    const at = { clientX: p.left + x, clientY: p.top + y, button: 0, bubbles: true, cancelable: true, ...init };
    const to = type === 'pointermove' || type === 'pointerup' ? window : scroller;
    to.dispatchEvent(type === 'dblclick' ? new MouseEvent(type, at) : new PointerEvent(type, at));
    flushSync();
  };
  const press = (x: number, y: number, page = 0, init: PointerEventInit = {}) => {
    send('pointerdown', x, y, page, init);
    send('pointerup', x, y, page, init);
  };
  const twice = (x: number, y: number, page = 0, init: PointerEventInit = {}) => {
    press(x, y, page, init);
    press(x, y, page, init);
    send('dblclick', x, y, page, init);
  };
  const key = (k: string, init: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
    (document.activeElement ?? ta).dispatchEvent(e);
    return e;
  };
  const typed = (data: string) => ta.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }));
  const panel = () => document.querySelector(`[aria-label="${PAGE_NUMBER_TEXT.tool}"]`);
  const band = () => document.querySelector('.zone-band')?.textContent?.replace(/\s+/g, ' ').trim() ?? null;
  const said = () => document.querySelector('.zone-say')?.textContent ?? null;
  return { fake, id, view, editor, scroller, ta, settle, send, press, twice, key, typed, panel, band, said, notes, rejected };
}
const HEADER = { header: { paras: ['머리말 글'] } };
const FOOTER = { footer: { paras: ['꼬리말 글'] } };

describe('두 번 누르기와 쪽 번호 판', () => {
  test('아래 여백 한 번 누르기는 지금과 같이 쪽 번호 판을 연다. 물음도 하나뿐이다', async () => {
    const h = await setup(FOOTER);
    const before = h.fake.calls.length;
    h.press(300, FOOT);
    await h.settle();
    expect(h.panel()).not.toBeNull();
    expect(h.fake.calls.slice(before).map((c) => c.name)).toEqual(['doc_hit', 'doc_page_number']);
    expect([h.editor.zone, h.band()]).toEqual([null, null]);
  });

  test('두 번 누르면 판이 남지 않고 누른 글자로 들어간다', async () => {
    const h = await setup(FOOTER);
    h.press(72 + 21, FOOT);
    await h.settle(); // 첫 누름의 판이 이미 떴다
    expect(h.panel()).not.toBeNull();
    h.press(72 + 21, FOOT);
    h.send('dblclick', 72 + 21, FOOT);
    await h.settle();
    expect(h.panel()).toBeNull();
    expect(h.editor.caret).toMatchObject({ zone: 'footer', pos: { offset: 2 } });
    expect(document.activeElement).toBe(h.ta);
    expect(h.band()).toBe('꼬리말 · 모든 쪽에 똑같이 바뀝니다 Esc');
    expect(h.said()).toBe('꼬리말 · 모든 쪽에 똑같이 바뀝니다');
  });

  test('누름의 docHit이 늦게 끝나도 판이 남지 않고, 들어온 쪽을 잊지 않는다', async () => {
    const h = await setup(FOOTER, LONG);
    const hit = h.fake.docHit.bind(h.fake);
    const late: (() => void)[] = [];
    h.fake.docHit = async (...a: Parameters<typeof hit>) => {
      await new Promise<void>((r) => late.push(r));
      return hit(...a);
    };
    h.twice(72, FOOT);
    await new Promise((r) => setTimeout(r, 0)); // 줄은 docHit을 기다리므로 비지 않는다
    expect(h.fake.calls.some((c) => c.name === 'doc_zone')).toBe(false);
    h.typed('늦'); // 들어가기를 기다리는 동안 친 글도 꼬리말로 간다
    late.forEach((r) => r());
    await h.settle();
    expect(late).toHaveLength(2);
    expect(h.panel()).toBeNull();
    expect(h.editor.zone?.which).toBe('footer');
    expect(h.fake.marginTextOf(h.id, 'footer')).toEqual(['늦꼬리말 글']);
    expect(h.fake.zonePageOf(h.id)).toBe(0);
  });

  test('본문과 종이 밖, Shift, 오른쪽 단추, 종이가 아닌 것(도구)의 두 번 누르기는 들어가지 않는다', async () => {
    const h = await setup({ ...HEADER, ...FOOTER });
    h.twice(80, 80);
    h.twice(-60, HEAD);
    h.twice(80, HEAD, 0, { shiftKey: true });
    h.twice(80, HEAD, 0, { button: 2 });
    h.press(80, 500);
    h.send('dblclick', 80, HEAD); // 마지막 누름과 다른 곳
    await h.settle();
    expect(h.fake.calls.some((c) => c.name === 'doc_zone')).toBe(false);
    expect(h.editor.zone).toBeNull();
  });

  test('없으면 들어가지 않고 알린다. 표 칸 안에 놓인 것도 까닭을 말한다', async () => {
    const h = await setup({ footer: { paras: ['x'], inTable: true } });
    h.twice(300, HEAD);
    await h.settle();
    h.twice(300, FOOT);
    await h.settle();
    expect(h.notes).toEqual([
      '이 쪽에는 머리말이 없습니다. 새로 만들기는 준비 중입니다.',
      '표 안에 놓인 꼬리말은 아직 고칠 수 없습니다.',
    ]);
    expect([h.editor.zone, h.panel(), h.band()]).toEqual([null, null, null]);
  });
});

describe('들어가 있는 동안', () => {
  test('두 번 누르기 뒤 끌면 그 안의 글을 고르고, 그 여백을 눌러도 쪽 번호 판은 뜨지 않는다', async () => {
    const h = await setup(FOOTER);
    h.twice(72, FOOT);
    await h.settle();
    h.send('pointerdown', 72 + 11, FOOT);
    h.send('pointermove', 72 + 31, FOOT, 0, { buttons: 1 });
    h.send('pointerup', 72 + 31, FOOT);
    await h.settle();
    expect(await h.editor.copyText()).toBe('리말');
    h.press(72, FOOT);
    await h.settle();
    expect(h.panel()).toBeNull();
    expect(h.editor.caret).toMatchObject({ zone: 'footer', pos: { offset: 0 } });
    // 본문을 누르면 그 자리로 나온다.
    h.press(72 + 11, 80);
    await h.settle();
    expect([h.editor.zone, h.editor.caret?.pos, h.band()]).toEqual([null, body(0, 1), null]);
  });

  test('머리말에 있다가 아래 여백을 한 번 누르면 나와서 쪽 번호 판을 연다', async () => {
    const h = await setup(HEADER);
    h.twice(72, HEAD);
    await h.settle();
    h.press(300, FOOT);
    await h.settle();
    expect(h.editor.zone).toBeNull();
    expect(h.panel()).not.toBeNull();
  });

  test('Tab은 탭 글자, Mod+Enter는 안내, Mod+A는 머리말 안을 모두 고르기', async () => {
    const h = await setup(HEADER);
    h.twice(72, HEAD);
    await h.settle();
    expect(h.key('Tab').defaultPrevented).toBe(true);
    await h.settle();
    expect(h.fake.marginTextOf(h.id, 'header')).toEqual(['\t머리말 글']);
    expect(h.key('Enter', { ctrlKey: true }).defaultPrevented).toBe(true);
    await h.settle();
    expect(h.notes).toEqual([ZONE_TEXT.pageBreak]);
    expect(h.fake.marginTextOf(h.id, 'header')).toEqual(['\t머리말 글']);
    h.key('a', { ctrlKey: true });
    await h.settle();
    expect(await h.editor.copyText()).toBe('\t머리말 글');
  });

  test('표 도구·글자 도구·그림 고르기가 뜨지 않고, 표 명령은 까닭을 말한다', async () => {
    const h = await setup(HEADER, [], (f) => f.addTableSample('a.hwp'));
    h.twice(72, HEAD);
    await h.settle();
    h.key('a', { ctrlKey: true });
    await h.settle();
    expect(h.editor.hasSelection).toBe(true);
    expect(document.querySelector(`[aria-label="${TABLE_TEXT.toolLabel}"]`)).toBeNull();
    expect(document.querySelector('[role="toolbar"]')).toBeNull();
    const edits = h.fake.calls.filter((c) => c.name === 'doc_edit').length;
    expect(await h.view.runTableCommand('표', '3x4')).toBe(false);
    expect(h.notes).toEqual([ZONE_TEXT.table]);
    h.notes.length = 0;
    expect(h.view.pageNumber()).toBe(false);
    expect(await h.view.pageSetup()).toBe(false);
    expect(await h.view.pageBreak()).toBe(false);
    await h.view.insertAtCaret([new File(['x'], 'a.png', { type: 'image/png' })]);
    expect(h.notes).toEqual([ZONE_TEXT.pageNumber, ZONE_TEXT.pageSetup, ZONE_TEXT.pageBreak, ZONE_TEXT.picture]);
    expect(h.fake.calls.filter((c) => c.name === 'doc_edit').length).toBe(edits);
    expect(h.editor.zone?.which).toBe('header');
  });

  test('치기는 편집 표시를 켜고, 잠긴 머리말은 띠가 말한다', async () => {
    const h = await setup({ header: { paras: ['잠김'], locked: true } });
    h.twice(72, HEAD);
    await h.settle();
    expect(h.band()).toBe('머리말 · 원본 서식을 지키려고 이 머리말은 고칠 수 없습니다 Esc');
    h.typed('x');
    await h.settle();
    expect(h.rejected).toHaveLength(1);
    expect(h.editor.zone?.which).toBe('header');
  });
});

describe('나오기', () => {
  test('Esc는 들어오기 전 본문 자리와 보던 곳으로 돌려놓고, 저장할 것이 생기지 않는다', async () => {
    const h = await setup(HEADER, LONG);
    await h.editor.caretAt(body(1, 2));
    await h.settle();
    h.scroller.scrollTop = 1000;
    h.scroller.dispatchEvent(new Event('scroll'));
    await h.settle();
    h.twice(72, HEAD, 1);
    await h.settle();
    expect(h.editor.zone).toMatchObject({ which: 'header', page: 1 });
    expect(h.key('Escape').defaultPrevented).toBe(true);
    await h.settle();
    expect([h.editor.zone, h.editor.caret?.pos, h.scroller.scrollTop]).toEqual([null, body(1, 2), 1000]);
    expect(h.fake.calls.some((c) => c.name === 'doc_edit' || c.name === 'doc_compose')).toBe(false);
    expect((await h.fake.docStatus(h.id)).status).toMatchObject({ save: { state: 'saved' }, revision: 0 });
  });

  test('조합 중 Esc는 조합만 푼다', async () => {
    const h = await setup(HEADER);
    h.twice(72, HEAD);
    await h.settle();
    h.ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    h.ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '하' }));
    h.key('Escape', { isComposing: true });
    h.ta.dispatchEvent(new CompositionEvent('compositionend', { data: '' }));
    await h.settle();
    expect(h.editor.zone?.which).toBe('header');
    expect(h.fake.marginTextOf(h.id, 'header')).toEqual(['머리말 글']);
    h.key('Escape');
    await h.settle();
    expect(h.editor.zone).toBeNull();
  });

  test('본문에서 Esc는 지금처럼 위로 올라간다', async () => {
    const h = await setup(HEADER);
    const up = vi.fn();
    window.addEventListener('keydown', up, { once: true });
    expect(h.key('Escape').defaultPrevented).toBe(false);
    expect(up).toHaveBeenCalledTimes(1);
  });

  test('명령은 지금 보는 쪽의 것에 들어가고, 모두 보기에서는 까닭을 말하며, 모두 보기로 가면 나온다', async () => {
    const h = await setup(FOOTER, LONG);
    h.scroller.scrollTop = 1150;
    h.scroller.dispatchEvent(new Event('scroll'));
    await h.settle();
    expect(await h.view.enterMargin('footer')).toBe(true);
    await h.settle();
    expect(h.editor.zone).toMatchObject({ which: 'footer', page: 1 });
    expect(await h.view.enterMargin('header')).toBe(false);
    expect(h.notes).toEqual([ZONE_TEXT.none('header')]);
    await h.view.showAll();
    await h.settle();
    expect(h.editor.zone).toBeNull();
    expect(await h.view.enterMargin('footer')).toBe(false);
    expect(h.notes.at(-1)).toBe(ZONE_TEXT.grid);
  });

  test('감춘 쪽에 들어가면 그 쪽에 머물고 띠가 감춰져 있다고 말한다', async () => {
    const h = await setup({ header: { paras: ['글'], hiddenOn: [0] } }, LONG);
    h.twice(72, HEAD);
    await h.settle();
    expect(h.editor.caret?.rect?.page).toBe(1);
    expect(h.scroller.scrollTop).toBe(0);
    expect(h.band()).toBe('머리말 · 이 쪽에서는 감춰져 있습니다 Esc');
    h.typed('새');
    await h.settle();
    expect(h.scroller.scrollTop).toBeGreaterThan(0);
  });
});
