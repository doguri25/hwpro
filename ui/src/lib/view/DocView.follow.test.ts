// 화면이 커서를 따라가는 때와 따라가지 않는 때: 조합하던 채 넘긴 화면, 치지 않고 옮겨진 커서, 새로 생긴 쪽.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend, FAKE_MODEL } from '../backend.fake';
import type { DocTab } from '../docs/docs.svelte';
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

/** 네 쪽짜리 문서. */
async function setup() {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', Array.from({ length: 4 * FAKE_MODEL.parasPerPage }, (_, i) => `글${i}`)).docId;
  const sum = await fake.docStatus(id);
  const tab: DocTab = {
    docId: id, name: 'a.hwp', format: 'hwp', status: sum.status, newDoc: null, pages: (await fake.docPages(id)).pages,
    livePageCount: null, view: { zoom: 1, scrollTop: 0, page: 0, bar: '' },
  };
  const view = mount(DocView, { target: document.body, props: { backend: fake, tab, fmt: new FormatSession(fake, id, { delayMs: 0 }), onformat: () => {} } });
  flushSync();
  cleanup.push(() => void unmount(view));
  const editor = view.editSession()!;
  const scroller = document.querySelector<HTMLElement>('.scroller')!;
  const ta = document.querySelector('textarea')!;
  /** 사건 사이에 화면이 한 번 도는 틈. */
  const beat = async () => {
    await Promise.resolve();
    flushSync();
  };
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await editor.idle();
      await new Promise((r) => setTimeout(r));
      flushSync();
    }
  };
  await settle();
  // 보이는 쪽 둘레만 놓인다: 모두 같은 크기라 처음 둘의 간격으로 셈한다.
  const [first, second] = [...document.querySelectorAll<HTMLElement>('.slot')].map((el) => parseFloat(el.style.top));
  const topOf = (page: number) => first + page * (second - first);
  /** 사람이 화면을 그 쪽까지 넘긴다. */
  const scrollTo = async (top: number) => {
    scroller.scrollTop = top;
    scroller.dispatchEvent(new Event('scroll'));
    await settle();
  };
  /** 창 좌표로 누른다: 창에서 `y`만큼 아래. */
  const press = async (y: number) => {
    const at = { clientX: parseFloat(document.querySelector<HTMLElement>('.slot')!.style.left) + FAKE_MODEL.originX + 11, clientY: y, button: 0, bubbles: true, cancelable: true };
    scroller.dispatchEvent(new PointerEvent('pointerdown', at));
    window.dispatchEvent(new PointerEvent('pointerup', at));
    await settle();
  };
  const ime = (type: string, data: string) => ta.dispatchEvent(new CompositionEvent(type, { data, bubbles: true }));
  const typed = async (data: string) => {
    ta.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }));
    await settle();
  };
  const compose = async (...steps: string[]) => {
    ime('compositionstart', '');
    for (const s of steps) {
      ime('compositionupdate', s);
      await settle();
    }
  };
  return { fake, id, view, editor, scroller, beat, settle, topOf, scrollTo, press, ime, typed, compose, text: () => fake.textOf(id) };
}
const LINE = FAKE_MODEL.originY + 5;

test.each([['웹킷이 바로 확정', ['글']], ['ibus: 빈 끝이 앞선다', ['', '글']]] as const)('조합하던 채 넘긴 화면을 누르면 화면은 그대로고 누른 곳에 친다(%s)', async (_, ends) => {
  const h = await setup();
  await h.press(h.topOf(0) + LINE);
  await h.compose('ㄱ', '그', '글');
  const top = h.topOf(2);
  await h.scrollTo(top);
  for (const e of ends) {
    h.ime('compositionend', e);
    await h.beat();
    expect(h.scroller.scrollTop).toBe(top);
  }
  await h.settle();
  expect(h.scroller.scrollTop).toBe(top);
  await h.press(LINE);
  expect([h.editor.caret?.pos.para, h.scroller.scrollTop]).toEqual([2 * FAKE_MODEL.parasPerPage, top]);
  await h.typed('Z');
  expect([h.text()[0], h.text()[2 * FAKE_MODEL.parasPerPage]]).toEqual(['글글0', `글Z${2 * FAKE_MODEL.parasPerPage}`]);
  expect(h.scroller.scrollTop).toBe(top);
});

test('넘긴 뒤 조합만 끝나면 화면은 그대로고, 다음 글쇠부터 커서로 돌아간다', async () => {
  const h = await setup();
  await h.press(h.topOf(0) + LINE);
  await h.compose('ㄱ', '글');
  const top = h.topOf(2);
  await h.scrollTo(top);
  h.ime('compositionend', '글');
  await h.settle();
  expect(h.scroller.scrollTop).toBe(top);
  await h.typed('Z');
  expect(h.scroller.scrollTop).toBeLessThan(200);
  expect(h.text()[0]).toBe('글글Z0');
});

test('넘긴 뒤에도 이어 조합하거나 새 글을 치면 커서로 돌아간다', async () => {
  const h = await setup();
  await h.press(h.topOf(0) + LINE);
  await h.compose('ㄱ');
  await h.scrollTo(h.topOf(2));
  h.ime('compositionupdate', '가');
  await h.settle();
  expect(h.scroller.scrollTop).toBeLessThan(200);
  // 빈칸까지 한 번에 확정하는 것(맥)은 새로 친 것이다.
  await h.scrollTo(h.topOf(2));
  h.ime('compositionend', '가 ');
  await h.settle();
  expect(h.scroller.scrollTop).toBeLessThan(200);
});

test('조합을 끝내고 넘긴 뒤 그 자리에 하는 명령은 커서로 돌아간다', async () => {
  const h = await setup();
  await h.press(h.topOf(0) + LINE);
  await h.compose('글');
  await h.scrollTo(h.topOf(2));
  h.ime('compositionend', '글');
  await h.settle();
  await h.editor.applyBatch([{ kind: 'InsertText', at: h.editor.caret!.pos, text: '명령' }]);
  await h.settle();
  expect(h.scroller.scrollTop).toBeLessThan(200);
});

test.each([['느린', 60], ['빠른', 0]] as const)('모두 바꾸기 뒤 다른 쪽을 보다가 조합하면 첫 글자부터 커서로 돌아간다(%s 문서)', async (_, ms) => {
  const h = await setup();
  await h.press(h.topOf(0) + LINE);
  await h.scrollTo(h.topOf(2));
  const real = h.fake.docEdit.bind(h.fake);
  h.fake.docEdit = async (...a) => {
    await new Promise((r) => setTimeout(r, ms));
    return real(...a);
  };
  const para = 3 * FAKE_MODEL.parasPerPage;
  await h.editor.applyBatch([{ kind: 'InsertText', at: { section: 0, para, offset: 0, cell: [] }, text: '앞' }], 'everywhere');
  await h.settle();
  expect(h.scroller.scrollTop).toBe(h.topOf(2));
  await h.compose('ㅎ');
  expect(h.scroller.scrollTop).toBeLessThan(200);
});

test.each([['화면이 따라간다', false], ['그사이 넘긴 화면은 그대로다', true]] as const)('문서 끝에 새 쪽이 생기고 쪽 목록이 늦게 오면 %s', async (_, away) => {
  const h = await setup();
  await h.scrollTo(h.topOf(3));
  await h.press(FAKE_MODEL.originY + (FAKE_MODEL.parasPerPage - 1) * FAKE_MODEL.lineHeight + 5);
  expect(h.editor.caret?.pos.para).toBe(4 * FAKE_MODEL.parasPerPage - 1);
  const real = h.fake.docPages.bind(h.fake);
  let answer!: () => void;
  h.fake.docPages = async (id) => {
    await new Promise<void>((r) => (answer = r));
    return real(id);
  };
  h.editor.dispatch({ kind: 'pageBreak' });
  await h.settle();
  expect(h.editor.caretRect?.page).toBe(4);
  const to = away ? h.topOf(1) : null;
  if (to !== null) await h.scrollTo(to);
  answer();
  await h.settle();
  if (to !== null) expect(h.scroller.scrollTop).toBe(to);
  else expect(h.scroller.scrollTop + VIEW.height).toBeGreaterThan(h.topOf(4) + FAKE_MODEL.originY);
});
