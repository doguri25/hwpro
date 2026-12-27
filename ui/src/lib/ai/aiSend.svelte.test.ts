// 고르지 않고 말로 고치기를 앱 전체를 띄워 본다. 지키는 것 하나: 화면에 보여 주지 않은 글은 나가지 않는다.
import { beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { AiReady } from '../protocol';
import { FAKE_MODEL } from '../backend.fake';
import { clip, compose, key, tabApps, type, type TestApp } from '../view/tabFixture';
import { aiClock } from './aiClock';
import { FIRST_KEY } from './aiPreview.svelte';
import { AI_ERROR_TEXT, AI_TEXT } from './aiText';

vi.setConfig({ testTimeout: 60_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const pass = aiClock();
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const chip = () => document.querySelector<HTMLButtonElement>('[data-testid="send-chip"]')?.textContent ?? null;
const paints = () => [...document.querySelectorAll<HTMLElement>('[data-testid="ai-paint"]')];
const sendCard = () => document.querySelector<HTMLElement>('[data-testid="send-card"]');
const all = (id: string) => [...document.querySelectorAll<HTMLElement>(`[data-testid="${id}"]`)].map((e) => e.textContent);
const answer = () => document.querySelector<HTMLElement>('[data-testid="ai-card"]');

/** 막대에 글을 적는다. */
function put(text: string): void {
  bar().focus();
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
}
const enter = (init: KeyboardEventInit = {}) => key(bar(), 'Enter', init);

const PARAS = ['제출 기한은 3일이다', '장소는 강당이다', '문의 010-1234-5678', '끝'];

async function open(paras = PARAS, { known = true, edit = 2 } = {}) {
  if (known) localStorage.setItem(FIRST_KEY, '1');
  const s = await setup({ edit, ask: 1 });
  const { docId } = s.fake.addEditable('다.hwp', paras);
  s.fake.emitDocsAdded([await s.fake.docStatus(docId)]);
  await s.calm();
  s.pressBody(paras.length - 1);
  await s.calm();
  const sent = () => s.fake.aiSent;
  /** 치다 멈춰 칠이 그려졌다. 볼 시간은 아직 지나지 않았다. */
  const settle = async () => {
    await s.flush(230);
    await s.calm();
    // 그려졌다는 것은 다음 그림 뒤에 알려진다.
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
    await s.calm();
  };
  const text = () => s.fake.textOf(docId).join('/');
  return { ...s, docId, sent, settle, text, was: text() };
}
/** 카드에 적힌 문단 글과 부탁하는 말. */
const written = () => ({ parts: all('send-part'), request: all('send-request')[0] });
const partsOf = (r: AiReady) => ({ parts: r.parts.map((p) => p.text), request: r.request });

beforeEach(() => localStorage.clear());

describe('보고 보내기', () => {
  test('처음에는 카드로 보이고 거기 적힌 그대로 보낸다. 반영은 Ctrl+Z 한 번에 돌아온다', async () => {
    const s = await open(PARAS, { known: false });
    put('문의를 고쳐 줘');
    expect([chip(), paints().length]).toEqual([null, 0]);
    await s.settle();
    expect([chip(), paints().length]).toEqual(['1문단 보냄 · 가림 1곳', 1]);
    pass();
    enter();
    await s.calm();
    expect(written()).toEqual({ parts: ['문의 〔전화1〕'], request: '문의를 고쳐 줘' });
    expect(sendCard()!.textContent).toContain(AI_TEXT.sendFirst);
    expect(sendCard()!.textContent).toContain(AI_TEXT.sendNote);
    expect(document.activeElement).toBe(bar());
    // 카드를 부른 Enter가 되풀이되거나 막 뜬 카드에 친 Enter로는 보내지 않는다.
    enter({ repeat: true });
    enter();
    await s.calm();
    expect([s.sent(), !!sendCard()]).toEqual([[], true]);
    pass();
    enter({ repeat: true });
    enter({ shiftKey: true });
    await s.calm();
    expect(s.sent()).toEqual([]);
    const seen = written();
    enter();
    await s.calm();
    expect(s.sent().map(partsOf)).toEqual([seen]);
    expect([!!sendCard(), !!answer(), bar().value, chip()]).toEqual([false, true, '', null]);
    pass();
    enter();
    await s.calm();
    expect(s.text()).toBe('제출 기한은 3일이다/장소는 강당이다/문의 010-1234-5678 (고침)/끝');
    s.ta().focus();
    key(s.ta(), 'z', { ctrlKey: true, code: 'KeyZ' });
    await s.calm();
    expect(s.text()).toBe(s.was);
    // 다음부터는 Enter 한 번이다.
    put('장소를 고쳐 줘');
    await s.settle();
    pass();
    enter();
    await s.calm();
    expect([s.sent().length, !!answer(), !!sendCard()]).toEqual([2, true, false]);
  });

  test('Esc는 막대 글을 그대로 두고 카드만 닫는다. 막대 글을 고치거나 종이로 가도 닫힌다', async () => {
    const s = await open(PARAS, { known: false });
    const up = async () => {
      put('기한을 고쳐 줘');
      await s.settle();
      enter();
      await s.calm();
      expect(!!sendCard()).toBe(true);
    };
    await up();
    key(bar(), 'Escape');
    expect([!!sendCard(), bar().value]).toEqual([false, '기한을 고쳐 줘']);
    await up();
    put('기한을 고쳐 줘요');
    expect(sendCard()).toBeNull();
    await up();
    s.ta().focus();
    flushSync();
    expect(sendCard()).toBeNull();
    await s.settle();
    expect([s.sent(), chip(), paints().length]).toEqual([[], null, 0]);
  });

  test('고른 글은 지금처럼 Enter 한 번이고, Shift+Enter와 딱지는 앞뒤 글까지 보이는 카드를 연다', async () => {
    const s = await open(PARAS, { known: false });
    s.pressBody(1);
    for (let i = 0; i < 2; i++) key(s.ta(), 'ArrowRight', { shiftKey: true });
    await s.calm();
    put('더 공손하게');
    await s.settle();
    expect([chip(), paints().map((p) => p.dataset.role)]).toEqual(['3문단 보냄 · 가림 1곳', ['around', 'target', 'around']]);
    enter({ shiftKey: true });
    await s.calm();
    expect(written()).toEqual({ parts: ['제출 기한은 3일이다', '장소는 강당이다', '문의 〔전화1〕'], request: '더 공손하게' });
    expect(all('send-chosen')).toEqual(['장소']);
    key(bar(), 'Escape');
    document.querySelector<HTMLButtonElement>('[data-testid="send-chip"]')!.click();
    await s.calm();
    expect(!!sendCard()).toBe(true);
    pass();
    enter();
    await s.calm();
    expect(s.sent().map((r) => [r.kind, r.selection])).toEqual([['selection', '장소']]);
    expect(!!answer()).toBe(true);
    key(bar(), 'Escape');
    await s.calm();
    // 카드를 거치지 않고 치자마자 친 Enter도 나간다. 고르지 않은 요청을 본 것으로 치지는 않는다.
    put('더 짧게');
    enter();
    await s.calm();
    expect([s.sent().length, !!answer()]).toEqual([2, true]);
    expect(localStorage.getItem(FIRST_KEY)).toBeNull();
  });

  test('추리지 못하면 까닭을 알리고, 키가 없으면 딱지 없이 설정을 안내한다', async () => {
    const s = await open();
    put('없는말을 고쳐 줘');
    await s.settle();
    expect(chip()).toBeNull();
    enter();
    await s.calm();
    expect(s.notice()).toBe("'없는말'을 문서에서 찾지 못했습니다. 고칠 곳을 선택하고 다시 적어 주세요.");
    s.fake.prepareRejects.push('AI_NO_KEY', 'AI_NO_KEY');
    put('기한을 고쳐 줘');
    await s.settle();
    expect(chip()).toBeNull();
    enter();
    await s.calm();
    expect(s.notice()).toBe(AI_ERROR_TEXT.AI_NO_KEY);
    expect([s.sent(), !!sendCard()]).toEqual([[], false]);
  });
});

describe('보지 않은 것은 나가지 않는다', () => {
  /** Enter 뒤에 아무것도 나가지 않고 카드가 떠서, 나갈 글을 보인다. */
  async function held(s: Awaited<ReturnType<typeof open>>, parts: string[], n = 0) {
    await s.calm();
    expect([s.sent().length, sendCard() ? written().parts : null]).toEqual([n, parts]);
  }

  test('빠르게 치고 곧장 친 Enter', async () => {
    const s = await open();
    put('기한을 고쳐 줘');
    enter();
    await held(s, [PARAS[0]]);
  });

  test('칠이 막 그려진 때와 묶음이 바뀐 직후의 Enter. 다른 곳을 가리키게 고쳐 쓰고 곧장 친 Enter', async () => {
    const s = await open();
    put('기한을 고쳐 줘');
    await s.settle();
    expect(paints()).toHaveLength(1);
    enter();
    await held(s, [PARAS[0]]);
    key(bar(), 'Escape');
    await s.settle();
    pass();
    put('장소를 고쳐 줘');
    await s.settle();
    enter();
    await held(s, [PARAS[1]]);
    key(bar(), 'Escape');
    await s.settle();
    pass();
    // 옛 칠(장소)이 볼 만큼 떠 있다.
    expect(paints()).toHaveLength(1);
    put('기한을 고쳐 줘');
    enter();
    await held(s, [PARAS[0]]);
  });

  test('뒤를 더 쳤을 뿐이면 Enter 한 번이다', async () => {
    const s = await open();
    put('기한을');
    await s.settle();
    pass();
    put('기한을 고쳐 줘');
    enter();
    await s.calm();
    expect(s.sent().map(partsOf)).toEqual([{ parts: [PARAS[0]], request: '기한을 고쳐 줘' }]);
  });

  test('탭을 바꾼 뒤의 Enter: 그 문서의 것은 아직 보지 않았다', async () => {
    const s = await open();
    s.go('나.hwp');
    await s.calm();
    put('문서를 고쳐 줘');
    s.go('다.hwp');
    await s.calm();
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    s.go('나.hwp');
    bar().focus();
    flushSync();
    expect(paints()).toHaveLength(0);
    enter();
    await held(s, ['둘째 문서']);
    // 카드를 둔 채 다른 문서로 가면 카드는 닫힌다. 거기서 친 Enter는 그 문서의 것이고, 다시 봐야 한다.
    pass();
    s.go('다.hwp');
    expect(sendCard()).toBeNull();
    bar().focus();
    enter();
    await held(s, [PARAS[0]]);
  });

  test('짜는 동안 다른 문서로 가거나 막대 글을 고치면 아무것도 나가지 않고 카드도 뜨지 않는다', async () => {
    const s = await open();
    put('기한을 고쳐 줘');
    enter();
    s.go('나.hwp');
    await s.calm();
    expect([s.sent(), !!sendCard()]).toEqual([[], false]);
    s.go('다.hwp');
    await s.calm();
    put('기한을 고쳐 줘');
    enter();
    put('기한을 고쳐 줘요');
    await s.calm();
    expect([s.sent(), !!sendCard()]).toEqual([[], false]);
  });

  test('종이에 옛 칠이 남아 있을 수 없다: 문서를 고치면 그 자리에서 걷히고, 고친 글은 다시 봐야 나간다', async () => {
    const s = await open(PARAS, { edit: 40 });
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    // 막대에 있던 채로 종이의 글이 바뀐다(가는 중이던 글쇠).
    s.pressBody(0);
    type(s.ta(), '새 ');
    bar().focus();
    flushSync();
    pass();
    enter();
    await held(s, [`새 ${PARAS[0]}`]);
    pass();
    // 카드가 떠 있는 동안 바뀌어도 그렇다: 새것을 보이고 다시 읽게 한다.
    await s.fake.docEdit(s.docId, []).catch(() => {});
    type(s.ta(), '또 ');
    await s.calm();
    expect(!!sendCard()).toBe(true);
    enter();
    await held(s, [`새 또 ${PARAS[0]}`]);
    enter();
    await held(s, [`새 또 ${PARAS[0]}`]);
    pass();
    enter();
    await s.calm();
    expect(s.sent().map((r) => r.parts[0].text)).toEqual([`새 또 ${PARAS[0]}`]);
  });

  test('답을 기다리는 동안 문서를 고치면 부탁을 거두고, 다시 보내지 않는다', async () => {
    const s = await open();
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    let come!: () => void;
    const gate = new Promise<void>((r) => (come = r));
    const suggest = s.fake.aiSuggest.bind(s.fake);
    s.fake.aiSuggest = async (...a) => {
      const r = suggest(...a);
      await gate;
      return r;
    };
    enter();
    await s.calm();
    expect([s.sent().length, chip(), s.notice()]).toEqual([1, null, AI_TEXT.asking]);
    s.pressBody(3);
    type(s.ta(), 'Q');
    await s.calm();
    expect(s.notice()).toBe(AI_TEXT.staleAsk);
    come();
    await s.calm();
    expect([s.sent().length, !!answer(), bar().value]).toEqual([1, false, '기한을 고쳐 줘']);
    expect(s.text()).toContain('Q');
  });

  test('조합을 끝내는 Enter와 누르고 있는 Enter의 되풀이는 보내기가 아니다', async () => {
    const s = await open();
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    enter({ isComposing: true });
    const e = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
    Object.defineProperty(e, 'keyCode', { value: 229 });
    bar().dispatchEvent(e);
    enter({ repeat: true });
    enter({ repeat: true, shiftKey: true });
    await s.calm();
    expect([s.sent(), !!sendCard()]).toEqual([[], false]);
    // Enter 단추에 초점을 두고 누르고 있어도 같다.
    const button = document.querySelector<HTMLButtonElement>('button.enter')!;
    expect(key(button, 'Enter', { repeat: true }).defaultPrevented).toBe(true);
    // 조합 중에는 새로 추리지 않는다. 끝나면 추린다.
    compose(bar(), '장');
    put('장소를');
    await s.settle();
    expect(paraOf(s, paints()[0])).toBe(0);
    bar().dispatchEvent(new CompositionEvent('compositionend', { data: '장소를', bubbles: true }));
    flushSync();
    await s.settle();
    expect(paraOf(s, paints()[0])).toBe(1);
  });

  test('화면이 멈춘 동안 누른 Enter는 누른 때로 가린다', async () => {
    const s = await open();
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    const late = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
    // 시계는 0에서 그렸고 지금은 400이다. 누른 것은 10이었다.
    Object.defineProperty(late, 'timeStamp', { value: 10 });
    bar().dispatchEvent(late);
    await held(s, [PARAS[0]]);
  });

  test('화면 밖 문단이 끼어 있으면 카드로 보인다', async () => {
    const paras = Array.from({ length: 60 }, (_, i) => (i === 0 || i === 55 ? `기한 ${i}` : `글 ${i}`));
    const s = await open(paras);
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    expect(chip()).toBe('2문단 보냄');
    enter();
    await held(s, ['기한 0', '기한 55']);
  });

  /** 종이 위 이 네모에 떠 있는 것. */
  function float([left, top, width, height]: [number, number, number, number]): HTMLElement {
    const el = document.body.appendChild(document.createElement('div'));
    el.dataset.floats = '';
    el.getBoundingClientRect = () => new DOMRect(left, top, width, height);
    return el;
  }
  const area = (p: HTMLElement) => ['left', 'top', 'width', 'height'].map((k) => parseFloat(p.style.getPropertyValue(k)));
  const recheck = (s: { flush(ms?: number): Promise<void> }) => s.flush(230);

  test('떠 있는 것이 칠한 문단을 가리면 카드로 보인다. 걷히면 그때부터 다시 본 것이고 Enter 한 번이다', async () => {
    const s = await open();
    put('기한을 고쳐 줘');
    await s.settle();
    const [left, top, width, height] = area(paints()[0]);
    // 칠의 오른쪽 끝만 살짝 가렸다.
    const over = float([left + width - 8, top - 200, 300, 200 + height / 2]);
    await recheck(s);
    pass();
    enter();
    await held(s, [PARAS[0]]);
    key(bar(), 'Escape');
    await s.settle();
    pass();
    enter();
    await held(s, [PARAS[0]]);
    key(bar(), 'Escape');
    // 보이지 않거나 닿지 않는 것은 가리지 않는다. 걷힌 바로 뒤에는 아직 보지 않은 것이다.
    over.style.opacity = '0';
    const aside = float([left + width + 6, top, 300, 200]);
    await s.settle();
    await recheck(s);
    enter();
    await held(s, [PARAS[0]]);
    key(bar(), 'Escape');
    await s.settle();
    await recheck(s);
    pass();
    enter();
    await s.calm();
    expect([s.sent().length, !!sendCard()]).toEqual([1, false]);
    over.remove();
    aside.remove();
  });

  test('본 뒤에 떠올라 가린 것이 있어도 카드로 보인다', async () => {
    const s = await open();
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    const [left, top] = area(paints()[0]);
    const over = float([left, top, 40, 10]);
    await recheck(s);
    enter();
    await held(s, [PARAS[0]]);
    over.remove();
  });

  test('종이에서 잘 보이지 않는 글이 든 문단은 늘 카드로 보이고 까닭을 적는다. 고른 글도 그렇다', async () => {
    const s = await open();
    s.fake.onPrepared = (r) => (r.state === 'ready' ? { ...r, parts: r.parts.map((p) => ({ ...p, faint: p.text === PARAS[0] })) } : r);
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    enter();
    await held(s, [PARAS[0]]);
    expect(sendCard()!.textContent).toContain('종이에서 잘 보이지 않는 글이 들어 있습니다.');
    expect(sendCard()!.querySelectorAll('li .dim')).toHaveLength(1);
    key(bar(), 'Escape');
    // 고른 글은 멀쩡해도 함께 나가는 앞 문단에 들었다.
    s.pressBody(1);
    for (let i = 0; i < 2; i++) key(s.ta(), 'ArrowRight', { shiftKey: true });
    await s.calm();
    put('더 공손하게');
    await s.settle();
    pass();
    enter();
    await held(s, ['제출 기한은 3일이다', '장소는 강당이다', '문의 〔전화1〕']);
    pass();
    enter();
    await s.calm();
    expect(s.sent()).toHaveLength(1);
  });

  test('칠한 네모가 글의 줄보다 적거나 너무 낮으면 다 보인 것이 아니다', async () => {
    const s = await open();
    let lines = 2;
    s.fake.onPrepared = (r) => (r.state === 'ready' ? { ...r, parts: r.parts.map((p) => ({ ...p, lines })) } : r);
    put('기한을 고쳐 줘');
    await s.settle();
    expect(paints()).toHaveLength(1);
    pass();
    enter();
    await held(s, [PARAS[0]]);
    key(bar(), 'Escape');
    lines = 1;
    const rects = s.fake.docFindRects.bind(s.fake);
    s.fake.docFindRects = async (...a) => {
      const r = await rects(...a);
      return { ...r, rects: r.rects.map((l) => l.map((b) => ({ ...b, height: 2 }))) };
    };
    put('장소를 고쳐 줘');
    await s.settle();
    pass();
    enter();
    await held(s, [PARAS[1]]);
  });

  test('글을 덮은 그림이 있으면 카드로 보인다', async () => {
    const s = await open();
    await s.fake.docEdit(s.docId, []).catch(() => {});
    const pictures = s.fake.docPictures.bind(s.fake);
    let on = true;
    s.fake.docPictures = async (...a) => {
      const r = await pictures(...a);
      const item = {
        at: { section: 0, para: 3, cell: [], control: 0 }, anchor: { section: 0, para: 3, offset: 0, cell: [] }, page: 0,
        x: 0, y: 0, width: 794, height: 1123, placement: on ? ('front' as const) : ('wrap' as const), z: 2,
        natural: null, locked: false, over: [],
      };
      return { ...r, pages: r.pages.map((p) => (p.page === 0 ? { ...p, pictures: [item] } : p)) };
    };
    // 글을 고쳐 그림 자리를 다시 묻게 한다.
    s.pressBody(3);
    type(s.ta(), '가');
    await s.calm();
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    enter();
    await held(s, [PARAS[0]]);
    key(bar(), 'Escape');
    on = false;
    s.pressBody(3);
    type(s.ta(), '나');
    await s.calm();
    put('기한을 고쳐 줘');
    await s.settle();
    // 가린 것이 걷혔는지는 0.1초마다 다시 잰다.
    await s.flush(150);
    await s.calm();
    pass();
    enter();
    await s.calm();
    expect(s.sent()).toHaveLength(1);
  });

  test('카드가 한 화면을 넘으면 끝까지 내려 본 뒤의 Enter만 보낸다. Enter는 아래로 넘긴다', async () => {
    // 한 화면은 100px, 글은 문단마다 20px다.
    const list = (el: Element) => el.classList.contains('body') && !!el.closest('.send');
    const rows = () => document.querySelectorAll('.send li').length;
    const size = (name: 'clientHeight' | 'scrollHeight' | 'offsetTop' | 'offsetHeight', px: (el: HTMLElement) => number | null) => {
      const mine = Object.getOwnPropertyDescriptor(HTMLElement.prototype, name);
      const was = mine ?? Object.getOwnPropertyDescriptor(Element.prototype, name)!;
      const get = function (this: HTMLElement) {
        return px(this) ?? (was.get ? was.get.call(this) : was.value);
      };
      Object.defineProperty(HTMLElement.prototype, name, { configurable: true, get });
      return () => {
        if (mine) Object.defineProperty(HTMLElement.prototype, name, mine);
        else delete (HTMLElement.prototype as unknown as Record<string, unknown>)[name];
      };
    };
    const row = (el: Element) => (el.matches('.send li') ? [...el.parentElement!.children].indexOf(el) : null);
    const sizes = [
      size('clientHeight', (el) => (list(el) ? 100 : null)),
      size('scrollHeight', (el) => (list(el) ? rows() * 20 : null)),
      size('offsetTop', (el) => (row(el) === null ? null : row(el)! * 20)),
      size('offsetHeight', (el) => (row(el) === null ? null : 20)),
    ];
    try {
      const paras = Array.from({ length: 10 }, (_, i) => `기한 ${i}`);
      const s = await open(paras);
      put('기한을 고쳐 줘');
      await s.settle();
      pass();
      enter({ shiftKey: true });
      await s.calm();
      const ok = () => sendCard()!.querySelector('button.ok')!.textContent;
      const rest = () => sendCard()!.querySelector('[data-testid="send-rest"]')?.textContent ?? null;
      expect(ok()).toContain(AI_TEXT.sendDown);
      expect(rest()).toMatch(/^아래로 [67]문단 더$/);
      const body = sendCard()!.querySelector<HTMLElement>('.body')!;
      let pages = 0;
      while (rest() !== null) {
        const was = body.scrollTop;
        // 막 보인 화면에서 친 Enter는 넘기지도 보내지도 않는다.
        enter();
        expect([body.scrollTop, s.sent().length]).toEqual([was, 0]);
        pass();
        enter();
        await s.calm();
        expect(body.scrollTop - was).toBeGreaterThan(0);
        expect(body.scrollTop - was).toBeLessThan(100);
        expect([s.sent().length, ++pages < 6]).toEqual([0, true]);
      }
      expect(ok()).toContain(AI_TEXT.sendOk);
      // 끝을 막 보았다.
      enter();
      await s.calm();
      expect(s.sent()).toHaveLength(0);
      pass();
      enter();
      await s.calm();
      expect(s.sent()).toHaveLength(1);
    } finally {
      for (const undo of sizes) undo();
    }
  });

  test('아무렇게나 해도 나간 글은 그때 화면에 보이던 글이다', async () => {
    const s = await open(PARAS, { edit: 5 });
    let seed = 20261227;
    const dice = (n: number) => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) % n;
    const mask = (t: string) => t.replace(/01[016-9]-\d{3,4}-\d{4}/g, '〔전화1〕');
    /** 지금 화면이 보이는 보낼 글: 카드가 있으면 카드에 적힌 것, 없으면 칠한 줄의 종이 글. */
    const onScreen = (): string[] => {
      if (sendCard()) return written().parts as string[];
      return paints().map((p) => mask(s.fake.textOf(s.docId)[paraOf(s, p)]));
    };
    let sends = 0;
    for (let i = 0; i < 200; i++) {
      const n = s.sent().length;
      const before = onScreen();
      switch (dice(12)) {
        case 0:
        case 1:
          if (!answer()) put(`${['기한', '장소', '문의', '없는말', '이 문단'][dice(5)]}을 고쳐 줘${'요'.repeat(dice(3))}`);
          break;
        case 2:
          await s.settle();
          break;
        case 3:
          await s.settle();
          pass();
          break;
        case 4:
          s.pressBody(dice(4));
          type(s.ta(), '가');
          bar().focus();
          break;
        case 5:
          s.go('나.hwp');
          s.go('다.hwp');
          bar().focus();
          break;
        case 6:
          enter({ shiftKey: true });
          break;
        default:
          // 읽을 만큼 두고 누르기도 하고 곧장 누르기도 한다.
          if (dice(3)) pass();
          bar().focus();
          enter();
      }
      flushSync();
      await s.calm(3, 5);
      if (s.sent().length > n) {
        sends++;
        expect(s.sent().length).toBe(n + 1);
        expect(before).toEqual(s.sent()[n].parts.map((p) => p.text));
      }
      if (answer()) {
        key(bar(), 'Escape');
        flushSync();
        document.querySelector<HTMLButtonElement>('[data-testid="ai-card"] button.no:last-of-type')?.click();
        flushSync();
      }
    }
    expect(sends).toBeGreaterThan(5);
  });
});

/** 칠한 자리가 가짜 종이의 몇째 문단인가. */
function paraOf(s: TestApp, paint: HTMLElement): number {
  const slot = s.view().querySelector<HTMLElement>('.slot[data-page="0"]')!.style;
  const scale = parseFloat(slot.width) / 794;
  const para = (parseFloat(paint.style.top) + 2 - parseFloat(slot.top)) / scale - FAKE_MODEL.originY;
  expect(Math.abs(para / FAKE_MODEL.lineHeight - Math.round(para / FAKE_MODEL.lineHeight))).toBeLessThan(0.05);
  return Math.round(para / FAKE_MODEL.lineHeight);
}

describe('문서마다 AI 끄기', () => {
  const where = () => document.querySelector<HTMLElement>('[data-testid="find-where"]')?.textContent ?? null;
  const command = async (s: Awaited<ReturnType<typeof open>>, text: string) => {
    put(text);
    enter();
    await s.calm();
  };

  test('/ai 끄기면 딱지도 칠도 없이 까닭을 보이고, Enter로도 보내지 않는다. /ai 켜기면 그대로 돌아온다', async () => {
    const s = await open();
    await command(s, '/ai 끄기');
    expect(bar().value).toBe('');
    expect(document.body.textContent).toContain(AI_TEXT.offDone);
    put('기한을 고쳐 줘');
    await s.settle();
    expect([chip(), paints().length, where()]).toEqual([null, 0, AI_ERROR_TEXT.AI_OFF]);
    pass();
    enter();
    enter({ shiftKey: true });
    await s.calm();
    expect([s.sent(), !!sendCard(), bar().value]).toEqual([[], false, '기한을 고쳐 줘']);
    // 알림이 같은 말을 하는 동안에는 막대 아래에 또 적지 않는다.
    expect([s.notice(), where()]).toEqual([AI_ERROR_TEXT.AI_OFF, null]);
    // 다른 문서는 그대로다. 그 문서의 막대에는 까닭도 뜨지 않는다.
    const other = s.fake.addEditable('라.hwp', PARAS);
    s.fake.emitDocsAdded([await s.fake.docStatus(other.docId)]);
    await s.calm();
    put('기한을 고쳐 줘');
    await s.settle();
    expect([chip(), where()]).toEqual(['1문단 보냄', null]);
    expect(await s.fake.aiDoc(s.docId)).toEqual({ off: true });
    s.fake.aiOff.add(other.docId);
    await command(s, '/ai 켜기');
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    enter();
    await s.calm();
    expect(s.sent()).toHaveLength(1);
    expect(s.fake.aiOff).toEqual(new Set([s.docId]));
  });

  test('답을 기다리는 동안 끄면 그 부탁을 그만두고, 늦게 온 답은 버린다', async () => {
    const s = await open();
    let come!: () => void;
    const gate = new Promise<void>((r) => (come = r));
    const suggest = s.fake.aiSuggest.bind(s.fake);
    s.fake.aiSuggest = async (...a) => {
      const r = suggest(...a);
      await gate;
      return r;
    };
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    enter();
    await s.calm();
    expect(s.fake.calls.some((c) => c.name === 'ai_suggest')).toBe(true);
    await command(s, '/ai 끄기');
    expect(s.fake.calls.some((c) => c.name === 'ai_cancel')).toBe(true);
    expect(document.body.textContent).toContain(AI_TEXT.offDone);
    come();
    await s.calm();
    expect([!!answer(), s.text()]).toEqual([false, s.was]);
  });
});

describe('고른 칸에 부탁하기', () => {
  /** 표 문서에서 (1,1)부터 (2,2)까지 네 칸(E, F, H, I)을 끌어 고른다. */
  async function picked() {
    const s = await setup({ edit: 2, ask: 1 });
    const init = (r: number, c: number) => ({ ...s.pointOf(r, c), button: 0, buttons: 1, bubbles: true, cancelable: true });
    s.view().dispatchEvent(new PointerEvent('pointerdown', init(1, 1)));
    window.dispatchEvent(new PointerEvent('pointermove', init(1, 1)));
    window.dispatchEvent(new PointerEvent('pointermove', init(2, 2)));
    window.dispatchEvent(new PointerEvent('pointerup', { ...init(2, 2), buttons: 0 }));
    await s.calm();
    const asked = () => s.fake.calls.filter((c) => c.name === 'ai_prepare').map((c) => c.args as Record<string, unknown>);
    const sent = () => s.fake.aiSent.map((r) => r.parts.map((p) => p.text));
    return { ...s, asked, sent };
  }
  const range = { top: 1, left: 1, bottom: 2, right: 2 };

  test('고른 칸들의 글만 나가고, 고른 글처럼 Enter 한 번이다', async () => {
    const s = await picked();
    put('더 공손하게 고쳐 줘');
    await s.flush(230);
    await s.calm();
    expect(s.asked().at(-1)).toMatchObject({ cells: { range } });
    expect([chip(), paints().length]).toEqual(['4문단 보냄', 4]);
    pass();
    enter();
    await s.calm();
    expect(s.asked().at(-1)).toMatchObject({ cells: { range } });
    expect([s.sent(), !!sendCard()]).toEqual([[['E', 'F', 'H', 'I']], false]);
    expect(answer()?.textContent).toContain('AI 제안 1 / 4');
  });

  test('Shift+Enter로 나갈 글을 보고 보낸다', async () => {
    const s = await picked();
    put('표를 고쳐 줘');
    enter({ shiftKey: true });
    await s.calm();
    expect([all('send-part'), s.sent()]).toEqual([['E', 'F', 'H', 'I'], []]);
    pass();
    enter();
    await s.calm();
    expect(s.sent()).toEqual([['E', 'F', 'H', 'I']]);
  });

  test('붙여 넣기가 고를 칸이 아직 오지 않았으면 기다렸다가 그 칸들을 보낸다', async () => {
    const s = await setup({ edit: 40, ask: 2 });
    s.pressCell(1, 1);
    await s.calm();
    clip(s.ta(), 'paste', { 'text/plain': 'ㄷ\tㄹ\nㅁ\tㅂ' });
    put('고쳐 줘');
    enter();
    await s.calm(12);
    expect(s.fake.aiSent.map((r) => r.parts.map((p) => p.text))).toEqual([['ㄷ', 'ㄹ', 'ㅁ', 'ㅂ']]);
  });

  test('다른 문서로 옮기면 앞 문서에서 고른 칸을 쓰지 않는다', async () => {
    const s = await picked();
    s.go('나.hwp');
    await s.calm();
    put('둘째를 고쳐 줘');
    await s.flush(230);
    await s.calm();
    expect(s.asked().at(-1)).not.toHaveProperty('cells');
    expect(paints()).toHaveLength(1);
  });

  test('빈 칸만 골랐으면 보내지 않고 직접 적으라고 한다', async () => {
    const s = await picked();
    key(s.ta(), 'Delete');
    await s.calm();
    put('고쳐 줘');
    enter();
    await s.calm();
    expect([s.sent(), s.notice()]).toEqual([[], '고른 칸이 비어 있습니다. 빈 칸에는 직접 적어 주세요.']);
  });
});
