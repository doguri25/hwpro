// 머리말·꼬리말에 들어가 고치기(N5 ⑥)의 화면: 쪽 보기를 통째로 띄워 두 번 누르기·쪽 번호 판·Esc·글쇠를 본다.
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FAKE_FIELD, FAKE_MODEL, FakeBackend, type FakeMargin } from '../backend.fake';
import type { DocTab } from '../docs/docs.svelte';
import type { MarginKind, TextPos } from '../protocol';
import { PAGE_NUMBER_TEXT } from '../edit/pageNumberText';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { ZONE_TEXT } from '../edit/zoneText';
import { FormatSession } from '../format/formatSession.svelte';
import { PICTURE_CLOSED_TEXT, PICTURE_GRID_TEXT } from '../picture/pictureText';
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
  const fmt = new FormatSession(fake, id);
  const view = mount(DocView, {
    target: document.body,
    props: { backend: fake, tab, fmt, onformat: () => {}, onnotice: (m: string) => notes.push(m), onEditRejected: (e: Error) => rejected.push(e.message) },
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
  const button = (name: string) => [...document.querySelectorAll<HTMLButtonElement>('.band button')].find((b) => b.textContent === name)!;
  /** 단추를 마우스로 누르듯이. 기본 동작을 막지 않으면 초점이 옮겨 간다. */
  const click = async (name: string) => {
    const b = button(name);
    for (const type of ['pointerdown', 'mousedown'] as const) {
      const e = new (type === 'mousedown' ? MouseEvent : PointerEvent)(type, { bubbles: true, cancelable: true, button: 0 });
      if (b.dispatchEvent(e) && type === 'mousedown') b.focus();
    }
    b.click();
    await settle();
  };
  const on = () => [...document.querySelectorAll('.band button')].filter((b) => b.getAttribute('aria-disabled') !== 'true').map((b) => b.textContent);
  /** 보낸 고침의 종류. */
  const sent = () => fake.calls.flatMap((c) => (c.name === 'doc_edit' ? (c.args as { cmds: { kind: string }[] }).cmds.map((x) => x.kind) : []));
  return { button, click, on, sent, fmt, fake, id, view, editor, scroller, ta, settle, send, press, twice, key, typed, panel, band, said, notes, rejected };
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
    let answer = () => {};
    const late = new Promise<void>((r) => (answer = r));
    let asked = 0;
    h.fake.docHit = async (...a: Parameters<typeof hit>) => {
      asked++;
      await late;
      return hit(...a);
    };
    h.twice(72, FOOT);
    await new Promise((r) => setTimeout(r, 0)); // 줄은 docHit을 기다리므로 비지 않는다
    expect(h.fake.calls.some((c) => c.name === 'doc_zone')).toBe(false);
    h.typed('늦'); // 들어가기를 기다리는 동안 친 글도 꼬리말로 간다
    answer();
    await h.settle();
    expect(asked).toBe(2);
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

  test('만들 수 없으면 들어가지 않고 알린다. 표 칸 안에 놓인 것도 까닭을 말한다', async () => {
    const h = await setup({ footer: { paras: ['x'], inTable: true } });
    h.fake.setZoneRules(h.id, { canMake: false });
    h.twice(300, HEAD);
    await h.settle();
    h.twice(300, FOOT);
    await h.settle();
    expect(h.notes).toEqual([
      '원본 서식을 지키려고 이 쪽에는 머리말을 만들 수 없습니다.',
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

  test('표 도구·그림 고르기가 뜨지 않고, 표 명령은 까닭을 말한다', async () => {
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
    expect(await h.view.pageSetup()).toBe(false);
    expect(await h.view.pageBreak()).toBe(false);
    await h.view.insertAtCaret([new File(['x'], 'a.png', { type: 'image/png' })]);
    expect(h.notes).toEqual([ZONE_TEXT.pageSetup, ZONE_TEXT.pageBreak, ZONE_TEXT.picture]);
    expect(h.fake.calls.filter((c) => c.name === 'doc_edit').length).toBe(edits);
    expect(h.editor.zone?.which).toBe('header');
  });

  test('Ctrl+A로 모두 고르면 글자 도구가 뜨고, 치면 숨는다', async () => {
    const h = await setup(HEADER);
    const tool = () => document.querySelector('[role="toolbar"][aria-label="글자 도구"]');
    h.twice(72, HEAD);
    await h.settle();
    h.key('a', { ctrlKey: true });
    await h.settle();
    h.fmt.refresh(h.editor.formatRange(), h.editor.revision);
    await vi.waitFor(() => expect(tool()).not.toBeNull());
    h.typed('나');
    flushSync();
    expect(tool()).toBeNull();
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
    h.fake.setZoneRules(h.id, { canMake: false });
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

  test('모두 보기에서는 표 명령도 까닭을 말하고 아무것도 보내지 않는다. 표 명령이 아니면 다른 길로 넘긴다', async () => {
    const h = await setup({}, [], (f) => f.addTableSample('t.hwp'));
    await h.view.showAll();
    await h.settle();
    for (const [name, arg] of [['줄아래', ''], ['표', '3x4']]) {
      expect(await h.view.runTableCommand(name, arg)).toBe(false);
      expect(h.notes.pop()).toBe(TABLE_TEXT.grid);
    }
    expect(await h.view.runTableCommand('없는명령', '')).toBe(false);
    expect(h.notes).toEqual([]);
    expect(h.fake.calls.filter((c) => c.name === 'doc_edit')).toEqual([]);
  });

  test('모두 보기로 갔거나 보기가 내려간 뒤에 온 그림은 까닭을 말하고 놓는다', async () => {
    const h = await setup({});
    const picked = () => ({ files: [], done: vi.fn() });
    const [a, b, c] = [picked(), picked(), picked()];
    expect(h.view.gone()).toBe(false);
    await h.view.showAll();
    await h.view.insertAtCaret(a);
    await h.view.dropAt(100, 100, b);
    expect(h.notes).toEqual([PICTURE_GRID_TEXT, PICTURE_GRID_TEXT]);
    cleanup.pop()!();
    flushSync();
    expect(h.view.gone()).toBe(true);
    await h.view.insertAtCaret(c);
    expect(h.notes.at(-1)).toBe(PICTURE_CLOSED_TEXT);
    for (const src of [a, b, c]) expect(src.done).toHaveBeenCalledTimes(1);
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

describe('없는 머리말을 치는 대로 만들기', () => {
  test('두 번 누르면 커서와 띠가 바로 서고 저장할 것은 없다. 첫 글자에서 만든다', async () => {
    const h = await setup({});
    h.twice(300, HEAD);
    await h.settle();
    expect([h.band(), h.said()]).toEqual(['머리말 · 글을 치면 만들어집니다 Esc', '머리말 · 글을 치면 만들어집니다']);
    expect(h.on()).toEqual(['쪽 번호', '전체 쪽수']);
    expect(document.activeElement).toBe(h.ta);
    const caret = document.querySelector<HTMLElement>('.caret')!;
    const z = h.editor.zone!;
    expect([parseFloat(caret.style.left), parseFloat(caret.style.top)]).toEqual([
      parseFloat(document.querySelector<HTMLElement>('.slot')!.style.left) + z.rect.x, parseFloat(document.querySelector<HTMLElement>('.slot')!.style.top) + z.rect.y,
    ]);
    expect([h.sent(), h.notes, (await h.fake.docStatus(h.id)).status.state === 'ready']).toEqual([[], [], true]);
    expect((await h.fake.docStatus(h.id)).status).toMatchObject({ save: { state: 'saved' }, revision: 0 });
    h.key('ArrowLeft');
    h.key('Backspace');
    h.key('Home');
    await h.settle();
    expect(h.sent()).toEqual([]);
    h.typed('가');
    await h.settle();
    expect(h.sent()).toEqual(['MakeZone', 'InsertText']);
    expect([h.fake.marginTextOf(h.id, 'header'), h.band()]).toEqual([['가'], '머리말 · 모든 쪽에 똑같이 바뀝니다 Esc']);
    expect(h.on()).toEqual(['홀짝 따로', '첫 쪽 감추기', '쪽 번호', '전체 쪽수', '지우기']);
  });

  test('Esc는 보던 곳과 본문 커서로 돌려놓는다', async () => {
    const h = await setup({}, LONG);
    await h.editor.caretAt(body(1, 2));
    await h.settle();
    h.scroller.scrollTop = 600;
    h.scroller.dispatchEvent(new Event('scroll'));
    await h.settle();
    expect(await h.view.enterMargin('header')).toBe(true);
    await h.settle();
    expect(h.scroller.scrollTop).toBeLessThan(100);
    h.key('Escape');
    await h.settle();
    expect([h.band(), h.said(), h.editor.caret?.pos, h.scroller.scrollTop]).toEqual([null, '', body(1, 2), 600]);
    expect(h.sent()).toEqual([]);
  });

  test('만들기가 거절되면 까닭 한 줄과 함께 본문의 원래 자리·보던 곳으로 돌아오고, 초점이 남아 이어 칠 수 있다', async () => {
    const h = await setup({}, LONG);
    await h.editor.caretAt(body(20, 2));
    await h.settle();
    h.scroller.scrollTop = 600;
    h.scroller.dispatchEvent(new Event('scroll'));
    await h.settle();
    await h.view.enterMargin('header');
    await h.settle();
    h.fake.rejectNextEdit('PART_LOCKED');
    h.ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    h.ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: 'ㅎ' }));
    await h.settle();
    expect(h.notes).toEqual(['원본 서식을 지키려고 이 쪽에는 머리말을 만들 수 없습니다.']);
    expect([h.band(), h.editor.caret?.pos, h.scroller.scrollTop, h.rejected]).toEqual([null, body(20, 2), 600, []]);
    expect(document.activeElement).toBe(h.ta);
    h.ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '하' }));
    h.ta.dispatchEvent(new CompositionEvent('compositionend', { data: '하' }));
    await h.settle();
    expect([h.fake.textOf(h.id), h.fake.marginTextOf(h.id, 'header')]).toEqual([LONG, []]);
    h.typed('x');
    await h.settle();
    expect(h.fake.textOf(h.id)[20]).toBe('문단x 20');
  });

  test('글자로 시작했다 거절돼도 보던 곳으로 돌아온다', async () => {
    const h = await setup({}, LONG);
    await h.editor.caretAt(body(20, 2));
    await h.settle();
    h.scroller.scrollTop = 600;
    h.scroller.dispatchEvent(new Event('scroll'));
    await h.settle();
    await h.view.enterMargin('header');
    await h.settle();
    h.fake.rejectNextEdit('ZONE_UNSUPPORTED');
    h.typed('가');
    h.typed('나');
    await h.settle();
    expect([h.notes.length, h.band(), h.scroller.scrollTop, h.editor.preview, h.fake.textOf(h.id)]).toEqual([1, null, 600, '', LONG]);
  });

  test('저장 앞(settle)에는 비운 것을 치우고 그 자리에 머문다', async () => {
    const h = await setup({});
    h.twice(300, HEAD);
    await h.settle();
    h.typed('가');
    h.key('Backspace');
    await h.view.settle();
    await h.settle();
    expect([h.fake.marginTextOf(h.id, 'header'), h.band()]).toEqual([[], '머리말 · 글을 치면 만들어집니다 Esc']);
  });

  test('오른쪽 단추 메뉴는 붙여넣기만 켠다', async () => {
    const h = await setup({});
    h.twice(300, HEAD);
    await h.settle();
    h.send('pointerdown', 300, HEAD, 0, { button: 2 });
    const p = document.querySelector<HTMLElement>('.slot')!;
    h.scroller.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: parseFloat(p.style.left) + 300, clientY: parseFloat(p.style.top) + HEAD }));
    await h.settle();
    const menu = document.querySelector(`[aria-label="${PAPER_MENU_TEXT.label}"]`)!;
    expect([...menu.querySelectorAll('button')].filter((b) => b.getAttribute('aria-disabled') !== 'true').map((b) => b.textContent?.trim())).toEqual([PAPER_MENU_TEXT.paste]);
    expect(h.editor.zone?.exists).toBe(false);
  });
});

describe('머리말 안에서 다른 여백을 오른쪽 단추로 누른다', () => {
  const right = async (h: Awaited<ReturnType<typeof setup>>, x: number, y: number, page: number) => {
    h.send('pointerdown', x, y, page, { button: 2 });
    const p = document.querySelectorAll<HTMLElement>('.slot')[page];
    const at = { clientX: parseFloat(p.style.left) + x, clientY: parseFloat(p.style.top) - h.scroller.scrollTop + y };
    h.scroller.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, ...at }));
    await h.settle();
  };
  const menu = () => document.querySelector(`[aria-label="${PAPER_MENU_TEXT.label}"]`);

  test('메뉴를 닫고 이어 치면 들어온 쪽의 머리말에 그대로 있다', async () => {
    const h = await setup({ header: { paras: ['머리말'], apply: 'both' } }, LONG);
    h.twice(72, HEAD, 1);
    await h.settle();
    const top = h.scroller.scrollTop;
    expect([h.fake.zonePageOf(h.id), h.editor.caretRect?.page]).toEqual([1, 1]);
    await right(h, 300, 1123 - 6, 1);
    expect(menu()).not.toBeNull();
    expect([h.fake.zonePageOf(h.id), h.editor.zone?.which]).toEqual([1, 'header']);
    h.key('Escape');
    await h.settle();
    expect(menu()).toBeNull();
    h.typed('새');
    await h.settle();
    expect(h.fake.marginTextOf(h.id, 'header')).toEqual(['새머리말']);
    expect([h.fake.zonePageOf(h.id), h.editor.caretRect?.page, h.editor.zonePage, h.scroller.scrollTop]).toEqual([1, 1, 1, top]);
    h.key('ArrowRight');
    await h.settle();
    expect([h.editor.caretRect?.page, h.scroller.scrollTop]).toEqual([1, top]);
  });

  test('메뉴가 뜨기 전에 친 글도 들어온 쪽의 머리말에 들어가고, 화면은 그대로다', async () => {
    const h = await setup({ header: { paras: ['머리말'], apply: 'both' } }, LONG);
    h.twice(72, HEAD, 1);
    await h.settle();
    const top = h.scroller.scrollTop;
    h.typed('앞');
    const opened = right(h, 300, 1123 - 6, 1);
    h.typed('뒤');
    await opened;
    expect([menu(), h.fake.marginTextOf(h.id, 'header')]).toEqual([null, ['앞뒤머리말']]);
    expect([h.fake.zonePageOf(h.id), h.editor.caretRect?.page, h.scroller.scrollTop]).toEqual([1, 1, top]);
  });

  /** 둘째 쪽 아래 여백에 글상자가 놓인 문서의 둘째 쪽 머리말에 들어가 있다. */
  const withBox = async () => {
    const y = 1123 - 40;
    const h = await setup({ header: { paras: ['머리말'], apply: 'both' } }, LONG, (f) => {
      const sum = f.addEditable('a.hwp', LONG);
      f.setBox(sum.docId, { mark: { para: 25, offset: 1 }, paras: ['상자글'], frame: { x: 300, y, lines: 1 } });
      return sum;
    });
    h.twice(72, HEAD, 1);
    await h.settle();
    expect([h.fake.zonePageOf(h.id), h.editor.zone?.which]).toEqual([1, 'header']);
    return { ...h, y: y + 5 };
  };

  test('그 여백의 글상자면 상자로 옮긴다', async () => {
    const h = await withBox();
    await right(h, 312, h.y, 1);
    expect([menu() !== null, h.editor.zoneKind, h.editor.caret?.pos.offset]).toEqual([true, 'textBox', 1]);
  });

  test('글상자를 눌렀어도 답이 오기 전에 메뉴를 거두었으면 머리말에 그대로 있다', async () => {
    const h = await withBox();
    const opened = right(h, 312, h.y, 1);
    h.key('Escape');
    await opened;
    expect([menu(), h.editor.zone?.which, h.fake.zonePageOf(h.id), h.editor.caretRect?.page]).toEqual([null, 'header', 1, 1]);
  });

  test('그림을 글상자 위에 끌어 놓으면 머리말에서 나와 그 글상자에 넣는다', async () => {
    const h = await withBox();
    const edit = vi.spyOn(h.fake, 'docEdit');
    const box = (await h.fake.docHit(h.id, 1, 312, h.y))!.pos;
    await drop(h, 312, h.y, 1);
    expect([h.editor.zone, edit.mock.calls.at(-1)?.[1]]).toEqual([null, [expect.objectContaining({ kind: 'InsertPicture', at: box, placement: 'inline' })]]);
  });
});

/** 10×10 PNG의 머리(가짜 핵심부는 크기만 읽는다). */
const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 10, 0, 0, 0, 10]);
/** 그림을 그 쪽의 점에 끌어 놓는다. */
async function drop(h: Awaited<ReturnType<typeof setup>>, x: number, y: number, page: number): Promise<void> {
  const p = document.querySelectorAll<HTMLElement>('.slot')[page];
  const file = new File([PNG], '그림.png', { type: 'image/png' });
  await h.view.dropAt(parseFloat(p.style.left) + x, parseFloat(p.style.top) - h.scroller.scrollTop + y, [file]);
  await h.settle();
}
/** 본문 그림이 달린 문단들. */
const pictures = async (h: Awaited<ReturnType<typeof setup>>) =>
  (await h.fake.docPictures(h.id, [0, 1])).pages.flatMap((p) => p.pictures.map((x) => x.anchor.para));

describe('머리말을 고치다 그림을 끌어 놓는다', () => {
  const entered = async () => {
    const h = await setup({ header: { paras: ['머리말'], apply: 'both' } }, LONG);
    h.twice(72, HEAD, 1);
    await h.settle();
    return h;
  };

  // 핵심부는 상자 밖의 여백에도 가장 가까운 본문을 답한다. 그대로 믿으면 보고 있지 않은 본문에 들어간다.
  test.each([
    ['위 여백의 끝', 300, 6, ZONE_TEXT.picture], ['위 여백의 왼쪽', 10, HEAD, ZONE_TEXT.picture], ['머리말 상자', 300, HEAD, ZONE_TEXT.picture],
    ['아래 여백의 끝', 300, 1123 - 6, ZONE_TEXT.picture],
  ])('%s에 놓으면 넣지 않고 까닭을 말하며 머리말에 그대로 있다', async (_, x, y, why) => {
    const h = await entered();
    await drop(h, x, y, 1);
    expect([await pictures(h), h.notes]).toEqual([[], [why]]);
    expect([h.editor.zone?.which, h.fake.zonePageOf(h.id), h.editor.caretRect?.page]).toEqual(['header', 1, 1]);
  });

  test('본문의 글이나 그 옆 여백에 놓으면 나와서 거기에 넣는다', async () => {
    for (const [x, y, para] of [[92, 72 + 5, 20], [10, 72 + 25, 21]] as const) {
      const h = await entered();
      await drop(h, x, y, 1);
      expect([await pictures(h), h.notes, h.editor.zone]).toEqual([[para], [], null]);
      cleanup.splice(0).forEach((f) => f());
      document.body.innerHTML = '';
    }
  });

  test('본문을 고칠 때는 여백에 놓아도 가장 가까운 본문에 넣는다', async () => {
    const h = await setup({}, LONG);
    await drop(h, 300, 6, 1);
    expect([await pictures(h), h.notes]).toEqual([[20], []]);
  });
});

describe('띠의 단추', () => {
  test('단추마다 제 명령을 보내고, 눌러도 초점과 고른 글이 남는다', async () => {
    const h = await setup(HEADER, LONG);
    h.twice(72, HEAD);
    await h.settle();
    h.key('ArrowRight', { shiftKey: true });
    await h.settle();
    await h.click('홀짝 따로');
    expect([h.sent(), document.activeElement === h.ta, h.editor.hasSelection]).toEqual([['SplitOddEven'], true, true]);
    expect([h.button('홀짝 따로').getAttribute('aria-pressed'), h.band()]).toEqual(['true', '머리말 · 홀수 쪽에 똑같이 바뀝니다 Esc']);
    await h.click('첫 쪽 감추기');
    expect([h.sent().at(-1), h.button('첫 쪽 감추기').getAttribute('aria-pressed'), h.editor.hasSelection]).toEqual(['HideOnFirst', 'true', true]);
    await h.click('첫 쪽 감추기');
    await h.click('쪽 번호');
    expect(h.sent().slice(-2)).toEqual(['DeleteRange', 'InsertZoneField']);
    await h.click('전체 쪽수');
    expect(h.fake.marginTextOf(h.id, 'header')).toEqual([`${FAKE_FIELD.page}${FAKE_FIELD.pages}리말 글`]);
    expect(h.notes).toEqual([]);
    await h.click('홀짝 따로');
    expect(h.notes.splice(0)).toEqual(['지금 고치던 머리말이 모든 쪽에 쓰이고 다른 쪽 것은 사라졌습니다. Ctrl+Z로 되돌립니다.']);
    await h.click('지우기');
    expect([h.sent().at(-1), h.band(), h.notes]).toEqual(['DropZone', null, ['머리말을 지웠습니다. Ctrl+Z로 되돌립니다.']]);
    expect(document.activeElement).toBe(h.ta);
    expect(h.scroller.scrollTop).toBe(0);
  });

  test('이어받은 것을 지우면 앞 구역도 말한다', async () => {
    const h = await setup({ footer: { paras: ['글'], inherited: true } });
    h.twice(72, FOOT);
    await h.settle();
    await h.click('지우기');
    expect(h.notes).toEqual(['꼬리말을 앞 구역과 함께 지웠습니다. Ctrl+Z로 되돌립니다.']);
  });

  test('꺼진 단추: 구역이 첫 쪽을 감춘다, 정리할 수 없다. 눌러도 보내지 않고 초점이 남는다', async () => {
    const h = await setup({ header: { paras: ['글'] }, footer: { paras: ['글'], fixed: true } });
    h.fake.setZoneRules(h.id, { firstFixed: true });
    h.twice(72, HEAD);
    await h.settle();
    expect(h.on()).toEqual(['홀짝 따로', '쪽 번호', '전체 쪽수', '지우기']);
    await h.click('첫 쪽 감추기');
    h.twice(72, FOOT);
    await h.settle();
    expect(h.on()).toEqual(['쪽 번호', '전체 쪽수']);
    await h.click('지우기');
    expect([h.sent(), h.notes, h.editor.zone?.which, document.activeElement === h.ta]).toEqual([[], [], 'footer', true]);
  });

  test('켜져 있어도 거절되면 그대로 두고 까닭을 말한다', async () => {
    const h = await setup({ header: { paras: ['글'], objects: true } });
    h.twice(72, HEAD);
    await h.settle();
    await h.click('홀짝 따로');
    expect(h.notes.splice(0)).toEqual(['표나 그림이 든 머리말은 나눌 수 없습니다.']);
    h.fake.rejectNextEdit('PART_LOCKED');
    await h.click('지우기');
    expect(h.notes).toEqual(['원본 서식을 지키려고 이 머리말은 지울 수 없습니다.']);
    expect([h.band(), h.rejected, h.fake.marginTextOf(h.id, 'header')]).toEqual(['머리말 · 모든 쪽에 똑같이 바뀝니다 Esc', [], ['글']]);
    expect(h.button('홀짝 따로').getAttribute('aria-pressed')).toBe('false');
  });

  test('단추는 읽기 도구에 보이고 글쇠 차례에는 끼지 않으며, 상태 말은 한 번만 읽힌다', async () => {
    const h = await setup(HEADER);
    h.twice(72, HEAD);
    await h.settle();
    const group = document.querySelector('.band [role="group"]')!;
    expect([group.getAttribute('aria-label'), group.closest('[aria-hidden="true"]')]).toEqual(['머리말 정리', null]);
    expect([...group.querySelectorAll('button')].every((b) => b.tabIndex === -1)).toBe(true);
    expect(document.querySelector('.zone-band')!.getAttribute('aria-hidden')).toBe('true');
    expect(document.querySelectorAll('.zone-say[role="status"]')).toHaveLength(1);
  });

  test('막대의 같은 이름 명령: 안에서는 단추와 같고, 밖에서는 까닭을 말한다', async () => {
    const h = await setup(HEADER);
    expect(await h.view.zoneTool('oddEven')).toBe(false);
    expect(await h.view.zoneTool('drop', 'footer')).toBe(false);
    expect(h.notes.splice(0)).toEqual(['머리말이나 꼬리말에 들어간 뒤에 할 수 있습니다.', '꼬리말에 들어간 뒤에 할 수 있습니다.']);
    h.twice(72, HEAD);
    await h.settle();
    expect(await h.view.pageNumber()).toBe(true);
    expect([h.panel(), h.fake.marginTextOf(h.id, 'header')]).toEqual([null, [`${FAKE_FIELD.page}머리말 글`]]);
    expect(await h.view.zoneTool('drop', 'footer')).toBe(false);
    expect(await h.view.zoneTool('drop', 'header')).toBe(true);
    expect(h.fake.marginTextOf(h.id, 'header')).toEqual([]);
  });
});

describe('첫 문단에 표가 둘인 문서: 쪽 번호와 머리말이 표의 순번을 밀어도 고른 칸과 커서는 그 표에 있다', () => {
  /** 아래 표의 첫 칸에 커서를 둔 문서. */
  async function below(margins: Parameters<typeof setup>[0] = {}) {
    const h = await setup(margins, [], (f) => f.addFrontTablesSample('a.hwp'));
    const texts = () => h.fake.tableRefs(h.id).map((t) => h.fake.tableState(h.id, t).cells.map((c) => c.text));
    const cell = async (row: number, col: number) => {
      const t = (await h.fake.tables(h.id, [0])).pages[0].tables[1];
      // 가짜는 칸을 누른 자리를 모른다.
      await h.editor.caretAt(t.cells.find((x) => x.row === row && x.col === col)!.end);
      await h.settle();
    };
    await cell(0, 0);
    /** 쪽 번호 판을 열어 하나를 고르고 닫는다. */
    const pick = async (label: string) => {
      expect(await h.view.pageNumber()).toBe(true);
      await h.settle();
      const b = [...h.panel()!.querySelectorAll('button')].find((x) => (x.getAttribute('aria-label') ?? x.textContent?.trim()) === label)!;
      b.click();
      await h.settle();
      h.key('Escape');
      await h.settle();
    };
    const press = async (k: string, init: KeyboardEventInit = {}) => {
      h.key(k, init);
      await h.settle();
    };
    const type = async (text: string) => {
      h.typed(text);
      await h.settle();
    };
    /** 표마다의 순번. */
    const at = () => h.fake.tableRefs(h.id).map((t) => t.control);
    return { ...h, texts, cell, pick, press, type, at };
  }
  const [TOP, LOW] = [['가', '나', '다', '라'], ['1', '2', '3', '4']];
  const SPOT = '가운데 아래';

  test('고른 칸을 지우면 고른 표의 칸이 빈다. 되돌리고 다시 해도 고른 표 그대로다', async () => {
    const h = await below();
    await h.cell(1, 0);
    await h.press('F5');
    await h.press('ArrowRight', { shiftKey: true });
    expect(await h.view.pickedCells()?.read()).toHaveLength(2);
    expect(h.at()).toEqual([0, 1]);
    await h.pick(SPOT);
    expect(h.at()).toEqual([1, 2]);
    expect((await h.view.pickedCells()?.read())?.map((c) => c.from.cell[0].control)).toEqual([2, 2]);
    await h.press('Delete');
    expect(h.texts()).toEqual([TOP, ['1', '2', '', '']]);
    await h.press('z', { ctrlKey: true });
    expect(h.texts()).toEqual([TOP, LOW]);
    await h.press('z', { ctrlKey: true });
    expect(h.at()).toEqual([0, 1]);
  });

  test('쪽 번호를 되돌리거나 다시 해도 고른 칸은 그 표의 것이다', async () => {
    const h = await below();
    await h.cell(1, 0);
    await h.press('F5');
    await h.pick(SPOT);
    await h.press('z', { ctrlKey: true });
    expect(h.at()).toEqual([0, 1]);
    expect((await h.view.pickedCells()?.read())?.map((c) => c.from.cell[0].control)).toEqual([1]);
    await h.press('z', { ctrlKey: true, shiftKey: true });
    expect(h.at()).toEqual([1, 2]);
    await h.press('Delete');
    expect(h.texts()).toEqual([TOP, ['1', '2', '', '4']]);
  });

  test('쪽 번호를 넣고 되돌리고 없앤 뒤에 친 글도 커서가 있던 칸에 들어간다', async () => {
    const h = await below();
    await h.pick(SPOT);
    await h.press('z', { ctrlKey: true });
    expect(h.at()).toEqual([0, 1]);
    await h.type('a');
    expect(h.texts()).toEqual([TOP, ['1a', '2', '3', '4']]);
    await h.pick(SPOT);
    expect(h.at()).toEqual([1, 2]);
    await h.type('b');
    expect(h.texts()).toEqual([TOP, ['1ab', '2', '3', '4']]);
    await h.pick(PAGE_NUMBER_TEXT.remove);
    expect(h.at()).toEqual([0, 1]);
    await h.type('c');
    expect(h.texts()).toEqual([TOP, ['1abc', '2', '3', '4']]);
    expect(h.rejected).toEqual([]);
  });

  test('머리말을 만들고, 첫 쪽에서 감추고, 지우고, 되돌려도 돌아온 커서는 그 칸이다', async () => {
    const h = await below();
    h.twice(300, HEAD);
    await h.settle();
    await h.type('머');
    expect(h.at()).toEqual([1, 2]);
    await h.press('Escape');
    await h.type('a');
    expect(h.texts()).toEqual([TOP, ['1a', '2', '3', '4']]);
    h.twice(300, HEAD);
    await h.settle();
    await h.click('첫 쪽 감추기');
    expect(h.at()).toEqual([2, 3]);
    await h.press('Escape');
    await h.type('b');
    expect(h.texts()).toEqual([TOP, ['1ab', '2', '3', '4']]);
    expect(await h.view.enterMargin('header')).toBe(true);
    await h.settle();
    await h.click('지우기');
    expect(h.at()).toEqual([0, 1]);
    // 되돌리면 그 머리말로 들어간다.
    await h.press('z', { ctrlKey: true });
    expect([h.at(), h.editor.zone?.which]).toEqual([[2, 3], 'header']);
    await h.press('Escape');
    await h.type('c');
    expect(h.texts()).toEqual([TOP, ['1abc', '2', '3', '4']]);
    expect(await h.view.enterMargin('header')).toBe(true);
    await h.settle();
    await h.click('지우기');
    await h.type('d');
    expect(h.texts()).toEqual([TOP, ['1abcd', '2', '3', '4']]);
    expect(h.rejected).toEqual([]);
  });

  test('만들었다가 비운 채 나와도 고른 칸이 그 표의 것이다', async () => {
    const h = await below();
    h.twice(300, HEAD);
    await h.settle();
    await h.type('머');
    await h.press('Backspace');
    await h.cell(1, 0);
    expect(h.at()).toEqual([0, 1]);
    await h.press('F5');
    await h.press('Delete');
    expect(h.texts()).toEqual([TOP, ['1', '2', '', '4']]);
  });
});
