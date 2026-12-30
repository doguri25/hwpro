// 고르지 않고 말로 고치기를 앱 전체를 띄워 본다. 지키는 것 하나: 화면에 보여 주지 않은 글은 나가지 않는다.
import { beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { AiReady } from '../protocol';
import { FAKE_MODEL } from '../backend.fake';
import { clip, compose, key, tabApps, type, type TestApp } from '../view/tabFixture';
import { aiClock } from './aiClock';
import { FIRST_KEY } from './aiPreview.svelte';
import { READ_MS } from './aiSession.svelte';
import { AI_ERROR_TEXT, AI_TEXT } from './aiText';
import { sized } from './sendSize';

vi.setConfig({ testTimeout: 60_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const pass = aiClock();
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const chip = () => document.querySelector<HTMLButtonElement>('[data-testid="send-chip"]')?.textContent ?? null;
const paints = () => [...document.querySelectorAll<HTMLElement>('[data-testid="ai-paint"]')];
const sendCard = () => document.querySelector<HTMLElement>('[data-testid="send-card"]');
const strip = () => document.querySelector<HTMLElement>('[data-testid="send-strip"]');
/** 띠나 카드의 줄마다 적힌 글(딱지까지). */
const rows = () => all('send-row').map((t) => t!.trim());
const all = (id: string) => [...document.querySelectorAll<HTMLElement>(`[data-testid="${id}"]`)].map((e) => e.textContent);
const answer = () => document.querySelector<HTMLElement>('[data-testid="ai-card"]');
/** 막대가 화면 읽기로 알리는 글. */
const live = () => document.querySelector<HTMLElement>('[data-testid="find-live"]')!;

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
  /** 치다 멈춰 띠가 그려졌다. 볼 시간은 아직 지나지 않았다. */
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
/** 띠나 카드에 적힌 문단 글과, 카드에 적힌 부탁하는 말. */
const written = () => ({ parts: all('send-part'), request: all('send-request')[0] });
const sentParts = (r: AiReady) => r.parts.map((p) => p.text);
const partsOf = (r: AiReady) => ({ parts: sentParts(r), request: r.request });

beforeEach(() => localStorage.clear());

describe('보고 보내기', () => {
  test('처음에는 카드로 보이고 거기 적힌 그대로 보낸다. 반영은 Ctrl+Z 한 번에 돌아온다', async () => {
    const s = await open(PARAS, { known: false });
    put('문의를 고쳐 줘');
    expect([chip(), paints().length]).toEqual([null, 0]);
    await s.settle();
    expect([chip(), paints().length]).toEqual(['1문단 보냄 · 가림 1곳', 1]);
    expect([all('send-part'), all('send-go')[0]]).toEqual([['문의 〔전화1〕'], `Enter${AI_TEXT.sendOpen}`]);
    expect(document.activeElement).toBe(bar());
    pass();
    enter();
    await s.calm();
    expect([!!strip(), !!sendCard()]).toEqual([false, true]);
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
    expect([all('send-part'), all('send-go')[0]]).toEqual([['장소는 강당이다'], `Enter${AI_TEXT.sendOk}`]);
    pass();
    enter();
    await s.calm();
    expect([s.sent().length, !!answer(), !!sendCard(), !!strip()]).toEqual([2, true, false, false]);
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
    // 막 떴으면(두 번 누르기의 둘째 누름일 수 있다) 초점만 막대로 돌린다.
    s.ta().focus();
    flushSync();
    expect([!!sendCard(), document.activeElement === bar()]).toEqual([true, true]);
    pass();
    pass();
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
    expect([rows(), all('send-chosen')]).toEqual([['앞뒤 글제출 기한은 3일이다', '장소는 강당이다', '앞뒤 글문의 〔전화1〕'], ['장소']]);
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
    // 문단을 통째로 고르면 카드를 거치지 않고 치자마자 친 Enter도 나간다. 앱이 덧붙인 앞뒤 글은 아직 보이지 않았으니 빼고 보낸다.
    s.pressBody(1);
    key(s.ta(), 'End', { shiftKey: true });
    await s.calm();
    put('더 짧게');
    enter();
    await s.calm();
    expect([s.sent().slice(1).map(sentParts), !!answer(), !!sendCard()]).toEqual([[['장소는 강당이다']], true, false]);
    key(bar(), 'Escape');
    await s.calm();
    // 띠가 막 그려진 때도 그렇고, 다 보인 채 읽을 만큼 지난 뒤에는 앞뒤 글까지 나간다. 어느 쪽이든 Enter 한 번이다.
    for (const [read, want] of [[false, ['장소는 강당이다']], [true, ['제출 기한은 3일이다', '장소는 강당이다', '문의 〔전화1〕']]] as const) {
      put(`더 짧게 ${read}`);
      await s.settle();
      expect(all('send-go')[0]).toBe(`Enter${AI_TEXT.sendOk}`);
      if (read) pass();
      enter();
      await s.calm();
      expect([sentParts(s.sent().at(-1)!), !!answer(), !!sendCard()]).toEqual([want, true, false]);
      key(bar(), 'Escape');
      await s.calm();
    }
    // 고르지 않은 요청을 본 것으로 치지는 않는다.
    expect([s.sent().length, localStorage.getItem(FIRST_KEY)]).toEqual([4, null]);
  });

  test('문단의 일부만 골랐으면 고르지 않은 나머지가 띠나 카드에 보인 뒤에만 나간다', async () => {
    const s = await open(PARAS, { known: false });
    s.pressBody(1);
    for (let i = 0; i < 2; i++) key(s.ta(), 'ArrowRight', { shiftKey: true });
    await s.calm();
    const three = ['제출 기한은 3일이다', '장소는 강당이다', '문의 〔전화1〕'];
    // 치자마자, 그리고 띠가 막 그려진 때 누른 Enter는 카드로 편다.
    for (const drawn of [false, true]) {
      put(`더 짧게 ${drawn}`);
      if (drawn) await s.settle();
      enter();
      await s.calm();
      expect([s.sent(), written().parts, all('send-chosen')]).toEqual([[], three, ['장소']]);
      expect(sendCard()!.querySelector('.why')!.textContent).toBe(AI_TEXT.sendPartly);
      key(bar(), 'Escape');
      await s.calm();
    }
    // 띠에 다 보인 채 읽을 만큼 지났으면 지금처럼 한 번이다.
    put('더 짧게');
    await s.settle();
    expect(all('send-go')[0]).toBe(`Enter${AI_TEXT.sendOk}`);
    pass();
    enter();
    await s.calm();
    expect([s.sent().map(sentParts), !!sendCard(), !!answer()]).toEqual([[three], false, true]);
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

  test('띠가 막 그려진 때와 묶음이 바뀐 직후의 Enter. 다른 곳을 가리키게 고쳐 쓰고 곧장 친 Enter', async () => {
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
    // 옛 띠(장소)가 읽을 만큼 떠 있다.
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

  test('옛 띠와 칠이 남아 있을 수 없다: 문서를 고치면 그 자리에서 걷히고, 고친 글은 다시 봐야 나간다', async () => {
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

  test('화면 밖 문단도 띠에 글자 그대로 보였으면 Enter 한 번이다', async () => {
    const paras = Array.from({ length: 60 }, (_, i) => (i === 0 || i === 55 ? `기한 ${i}` : `글 ${i}`));
    const s = await open(paras);
    put('기한을 고쳐 줘');
    await s.settle();
    pass();
    expect([chip(), all('send-part')]).toEqual(['2문단 보냄', ['기한 0', '기한 55']]);
    enter();
    await s.calm();
    expect([s.sent().map((r) => r.parts.map((p) => p.text)), !!sendCard()]).toEqual([[['기한 0', '기한 55']], false]);
  });

  test('종이에서 잘 보이지 않는 글은 띠에 적고 표시만 붙인다. 고른 글에 들었으면 띠에 보인 뒤에만 곧장 나간다', async () => {
    const s = await open();
    const white = (text: string) => void (s.fake.onPrepared = (r) => (r.state === 'ready' ? { ...r, parts: r.parts.map((p) => ({ ...p, faint: p.text === text })) } : r));
    white(PARAS[0]);
    put('기한을 고쳐 줘');
    await s.settle();
    expect(rows()).toEqual([`${AI_TEXT.faint}${PARAS[0]}`]);
    pass();
    enter();
    await s.calm();
    expect([s.sent().length, !!sendCard()]).toEqual([1, false]);
    key(bar(), 'Escape');
    // 고른 글은 멀쩡하고 앱이 덧붙인 앞 문단에 들었으면, 그 문단을 빼고 나간다.
    s.pressBody(1);
    key(s.ta(), 'End', { shiftKey: true });
    await s.calm();
    put('더 공손하게');
    enter();
    await s.calm();
    expect([s.sent().slice(1).map(sentParts), !!sendCard()]).toEqual([[['장소는 강당이다']], false]);
    key(bar(), 'Escape');
    await s.calm();
    // 고른 글에 들었으면 고른 줄 모르는 글이다.
    white(PARAS[1]);
    put('더 짧게');
    enter();
    await held(s, ['제출 기한은 3일이다', '장소는 강당이다', '문의 〔전화1〕'], 2);
    key(bar(), 'Escape');
    await s.settle();
    pass();
    enter();
    await s.calm();
    expect([s.sent().length, !!sendCard()]).toEqual([3, false]);
  });

  test('표의 값은 이름표를 앞에 붙여 한 줄로 적고, 어느 값에도 붙지 않은 이름표와 보이지 않는 글자도 빠뜨리지 않는다', async () => {
    const s = await open(['이름', '김하나', '연락처', '남은 이름표', '', '흰\u200b\u{e0041}\u{e0042}글']);
    const labels: Record<string, number[]> = { 김하나: [0, 2] };
    s.fake.onPrepared = (r) =>
      r.state === 'ready'
        ? { ...r, parts: r.parts.map((p) => ({ ...p, role: ['이름', '연락처', '남은 이름표'].includes(p.text) ? ('label' as const) : p.role, labels: labels[p.text] ?? [] })) }
        : r;
    s.pressBody(0);
    key(s.ta(), 'a', { ctrlKey: true, code: 'KeyA' });
    await s.calm();
    put('더 공손하게');
    await s.settle();
    expect(rows()).toEqual(['이름 · 연락처: 김하나', '이름표남은 이름표', `흰${AI_TEXT.hidden(3)}글`]);
  });

  const rest = () => all('send-rest')[0] ?? null;

  test('띠에 다 들지 않으면 얼마나 남았는지 적고, Enter는 보내지 않고 카드로 편다. 띠를 눌러도 편다', async () => {
    const undo = sized(100);
    try {
      const s = await open(Array.from({ length: 70 }, (_, i) => `기한 ${i}`));
      s.fake.onPrepared = (r) => (r.state === 'ready' ? { ...r, confirm: false } : r);
      put('기한을 고쳐 줘');
      await s.settle();
      expect([!!strip(), rest(), all('send-go')[0], paints().length]).toEqual([true, '아래로 67문단 더', `Enter${AI_TEXT.sendOpen}`, 70]);
      pass();
      pass();
      enter();
      await s.calm();
      expect([s.sent(), !!sendCard(), !!strip()]).toEqual([[], true, false]);
      key(bar(), 'Escape');
      await s.settle();
      strip()!.click();
      await s.calm();
      expect([s.sent(), !!sendCard(), document.activeElement === bar()]).toEqual([[], true, true]);
      // 카드가 떠 있을 때 막대의 Enter 단추는 카드의 Enter다: 끝까지 보기 전에는 보내지 않는다.
      pass();
      document.querySelector<HTMLButtonElement>('button.enter')!.click();
      await s.calm();
      expect([s.sent(), !!sendCard(), rest() !== '아래로 67문단 더']).toEqual([[], true, true]);
      key(bar(), 'Escape');
      // 종이에서 고른 글은 띠에 다 들지 않아도 Enter 한 번이고, 띠도 그렇게 말한다.
      s.pressBody(0);
      key(s.ta(), 'a', { ctrlKey: true, code: 'KeyA' });
      await s.calm();
      put('더 짧게');
      await s.settle();
      expect([rest(), all('send-go')[0]]).toEqual(['아래로 67문단 더', `Enter${AI_TEXT.sendOk}`]);
      expect([chip(), all('send-size')[0]]).toEqual(['70문단 보냄', '70문단 · 340자']);
      enter();
      await s.calm();
      expect([s.sent().length, !!sendCard()]).toEqual([1, false]);
      key(bar(), 'Escape');
      await s.calm();
      // 앱이 덧붙인 앞뒤 글이 있으면 다 보이지 않았으니 빼고 보내고, 띠가 그렇게 말한다. 아무리 오래 두어도 그렇다.
      s.pressBody(3);
      for (let i = 0; i < 9; i++) key(s.ta(), 'ArrowDown', { shiftKey: true });
      await s.calm();
      const heard: string[] = [];
      new MutationObserver(() => heard.push(live().textContent!)).observe(live(), { subtree: true, childList: true, characterData: true });
      put('더 쉽게');
      await s.settle();
      expect([rest(), all('send-go')[0]]).toEqual(['아래로 8문단 더', `Enter${AI_TEXT.sendBare}`]);
      // 수도 나가는 것만 센다. 재기 전의 수를 먼저 읽어 주지도 않는다.
      expect([chip(), all('send-size')[0]]).toEqual(['고른 9문단 보냄', '고른 9문단']);
      expect(heard.filter((t) => t !== '')).toEqual(['보낼 글 고른 9문단. 앞뒤 글은 빼고 보냅니다']);
      // 카드는 앞뒤 글까지 보내므로 모두 센다. 돌아오면 띠는 다시 고른 것만 센다.
      enter({ shiftKey: true });
      await s.settle();
      expect([!!sendCard(), all('send-size')[0]?.split(' · ')[0]]).toEqual([true, '11문단']);
      key(bar(), 'Escape');
      await s.settle();
      expect([!!strip(), chip(), all('send-size')[0]]).toEqual([true, '고른 9문단 보냄', '고른 9문단']);
      expect([rows()[0], strip()!.textContent]).toEqual(['앞뒤 글기한 2', expect.not.stringContaining('기한 13')]);
      pass();
      pass();
      enter();
      await s.calm();
      expect([sentParts(s.sent()[1]), !!sendCard()]).toEqual([Array.from({ length: 9 }, (_, i) => `기한 ${i + 3}`), false]);
    } finally {
      undo();
    }
  });

  test('문단의 일부만 고른 글이 띠에 다 들지 않으면 띠는 모두 보기라고 하고, Enter는 카드로 편다. 끝까지 보인 뒤에만 나간다', async () => {
    const undo = sized(100);
    try {
      const paras = Array.from({ length: 12 }, (_, i) => `기한 ${i}`);
      const s = await open(paras);
      // 셋째 문단의 가운데부터 여덟째 문단의 가운데까지.
      s.pressBody(2);
      key(s.ta(), 'ArrowRight');
      for (let i = 0; i < 5; i++) key(s.ta(), 'ArrowDown', { shiftKey: true });
      await s.calm();
      put('더 쉽게');
      await s.settle();
      expect([rest(), all('send-go')[0]]).toEqual(['아래로 5문단 더', `Enter${AI_TEXT.sendOpen}`]);
      // 카드에서 앞뒤 글까지 나가므로 수도 모두 센다.
      expect([chip(), all('send-size')[0]?.split(' · ')[0], live().textContent]).toEqual(['8문단 보냄', '8문단', '보낼 글 8문단']);
      pass();
      pass();
      enter();
      await s.calm();
      expect([s.sent(), !!sendCard(), !!strip()]).toEqual([[], true, false]);
      const seen = new Set<string | null>();
      for (let k = 0; k < 9 && sendCard(); k++) {
        expect(s.sent()).toEqual([]);
        all('send-part').forEach((t) => seen.add(t));
        pass();
        enter();
        await s.calm();
      }
      expect(s.sent().map(sentParts)).toEqual([paras.slice(1, 9)]);
      expect([...seen]).toEqual(paras.slice(1, 9));
    } finally {
      undo();
    }
  });

  test('카드가 한 화면을 넘으면 끝까지 내려 본 뒤의 Enter만 보낸다. Enter는 아래로 넘긴다', async () => {
    const undo = sized(100);
    try {
      const paras = Array.from({ length: 10 }, (_, i) => `기한 ${i}`);
      const s = await open(paras);
      put('기한을 고쳐 줘');
      await s.settle();
      pass();
      enter({ shiftKey: true });
      await s.calm();
      const ok = () => sendCard()!.querySelector('button.ok')!.textContent;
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
      undo();
    }
  });

  test('아무렇게나 해도 나간 글은 그때 화면에 보이던 글이다', async () => {
    const s = await open(PARAS, { edit: 5 });
    let seed = 20261227;
    const dice = (n: number) => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) % n;
    let [sends, chosen] = [0, 0];
    // 종이에서 통째로 고른 문단. 그 글은 고를 때 본 것이다.
    let picked: number | null = null;
    for (let i = 0; i < 260; i++) {
      const n = s.sent().length;
      // 띠나 카드에 적혀 있던 글. 칠은 보지 않는다.
      const before = all('send-part');
      switch (dice(14)) {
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
          picked = null;
          break;
        case 5:
          s.go('나.hwp');
          s.go('다.hwp');
          bar().focus();
          break;
        case 6:
          enter({ shiftKey: true });
          break;
        case 7:
        case 8:
          // 통째로 고르면 종이에서 본 것이고, 한 글자만 고르면 그 문단의 나머지는 본 것이 아니다.
          picked = dice(3);
          s.pressBody(picked);
          if (dice(2)) key(s.ta(), 'End', { shiftKey: true });
          else {
            key(s.ta(), 'ArrowRight', { shiftKey: true });
            picked = null;
          }
          bar().focus();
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
        const { kind, parts } = s.sent()[n];
        if (kind === 'selection') {
          chosen++;
          expect(parts.filter((p) => p.at.para !== picked && p.text && !before.includes(p.text))).toEqual([]);
        } else expect(before).toEqual(parts.map((p) => p.text).filter(Boolean));
      }
      if (answer()) {
        key(bar(), 'Escape');
        flushSync();
        document.querySelector<HTMLButtonElement>('[data-testid="ai-card"] button.no:last-of-type')?.click();
        flushSync();
      }
    }
    expect([sends > 10, chosen > 3]).toEqual([true, true]);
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
    expect(await s.fake.aiDoc(s.docId)).toEqual({ off: true, why: 'AI_OFF' });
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

  test('다른 문서를 보는 동안 끔을 적지 못했으면 어느 문서인지 말하고, 다른 답에 밀려도 이어 보인다', async () => {
    const s = await open();
    s.fake.aiOffLost.add(s.docId);
    type(s.ta(), '새 ');
    s.go('나.hwp');
    await s.flush(600);
    await s.calm();
    expect(s.notice()).toBe(`다.hwp: ${AI_TEXT.offLost}`);
    await command(s, '/ai');
    expect(s.notice()).toBe(`${AI_TEXT.isOn}. 다.hwp: ${AI_TEXT.offLost}`);
  });

  test('끈 문서를 고치고 바로 닫을 때 끔을 적지 못했으면, 뒤에 남은 문서의 일로 읽히지 않게 이름을 붙인다', async () => {
    const s = await open();
    s.fake.aiOffLost.add(s.docId);
    type(s.ta(), '새 ');
    key(s.ta(), 'w', { ctrlKey: true, code: 'KeyW' });
    await s.flush(600);
    await s.calm();
    expect(document.querySelector('[role="tablist"]')!.textContent).not.toContain('다.hwp');
    expect(s.notice()).toBe(`다.hwp: ${AI_TEXT.offLost}`);
  });

  test('보고 있는 동안 뜬 알림도 이름을 붙여, 다른 문서로 옮긴 뒤에 그 문서의 일로 읽히지 않는다', async () => {
    const s = await open();
    s.fake.aiOffLost.add(s.docId);
    type(s.ta(), '새 ');
    await s.flush(2000);
    await s.calm();
    expect(s.notice()).toBe(`다.hwp: ${AI_TEXT.offLost}`);
    s.go('나.hwp');
    expect(s.notice()).toBe(`다.hwp: ${AI_TEXT.offLost}`);
  });

  test('/ai만 치고 Enter를 누르면 켜져 있는지 보여 줄 뿐 끄지 않는다', async () => {
    const s = await open();
    const asked = () => s.fake.calls.filter((c) => c.name === 'ai_doc').map((c) => c.args);
    await command(s, '/ai');
    expect(asked()).toEqual([{ docId: s.docId }]);
    expect([s.notice(), [...s.fake.aiOff]]).toEqual([AI_TEXT.isOn, []]);
    s.fake.aiOff.add(s.docId);
    await command(s, '/ai');
    expect(asked()).toEqual([{ docId: s.docId }, { docId: s.docId }]);
    expect([s.notice(), [...s.fake.aiOff]]).toEqual([AI_ERROR_TEXT.AI_OFF, [s.docId]]);
  });

  test('누르고 있는 Enter로는 끈 기록을 비우지 않는다. 물음을 본 뒤 새로 누른 Enter로만 비운다', async () => {
    const s = await open();
    s.fake.aiOff.add(s.docId);
    const cleared = () => s.fake.calls.filter((c) => c.name === 'ai_off_clear').length;
    const real = performance.now.bind(performance);
    let ahead = 0;
    const clock = vi.spyOn(performance, 'now').mockImplementation(() => real() + ahead);
    put('/ai 끈 기록 비우기');
    enter();
    await s.calm();
    expect([s.notice(), bar().value]).toEqual([AI_TEXT.offClearAsk, '/ai 끈 기록 비우기']);
    for (let i = 0; i < 3; i++) {
      ahead += READ_MS;
      enter({ repeat: true });
      await s.calm();
    }
    expect([cleared(), [...s.fake.aiOff]]).toEqual([0, [s.docId]]);
    enter();
    await s.calm();
    expect([cleared(), [...s.fake.aiOff], s.notice()]).toEqual([1, [], AI_TEXT.offCleared]);
    clock.mockRestore();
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

test('고른 글에서 잠긴 문단이 빠졌으면 띠를 보지 않고 보냈어도 말한다. 다른 문서로 가도 그 말이 남는다', async () => {
  const s = await open();
  s.fake.onPrepared = (p) => (p.state === 'ready' ? { ...p, locked: 1 } : p);
  const suggest = s.fake.aiSuggest.bind(s.fake);
  s.fake.aiSuggest = async (...a) => suggest(...a).then(() => new Promise(() => {}));
  s.pressBody(0);
  key(s.ta(), 'ArrowDown', { shiftKey: true });
  await s.calm();
  put('더 공손하게');
  enter();
  await s.calm();
  const said = `${AI_TEXT.asking} 잠긴 1문단은 빠졌습니다.`;
  expect([s.sent().length, s.notice()]).toEqual([1, said]);
  s.go('나.hwp');
  await s.calm();
  expect(s.notice()).toBe(`다.hwp: ${said}`);
});

describe('고른 칸에 부탁하기', () => {
  /** 표 문서에서 (1,1)부터 (2,2)까지 네 칸(E, F, H, I)을 끌어 고른다. */
  async function picked() {
    const s = await setup({ edit: 2, ask: 1 });
    const init = (at: [number, number]) => ({ ...s.pointOf(...at), button: 0, buttons: 1, bubbles: true, cancelable: true });
    const drag = async (from: [number, number], to: [number, number]) => {
      s.view().dispatchEvent(new PointerEvent('pointerdown', init(from)));
      window.dispatchEvent(new PointerEvent('pointermove', init(from)));
      window.dispatchEvent(new PointerEvent('pointermove', init(to)));
      window.dispatchEvent(new PointerEvent('pointerup', { ...init(to), buttons: 0 }));
      await s.calm();
    };
    await drag([1, 1], [2, 2]);
    const asked = () => s.fake.calls.filter((c) => c.name === 'ai_prepare').map((c) => c.args as Record<string, unknown>);
    const sent = () => s.fake.aiSent.map((r) => r.parts.map((p) => p.text));
    return { ...s, asked, sent, drag };
  }
  const range = { top: 1, left: 1, bottom: 2, right: 2 };

  test('고른 칸들의 글만 나간다. 띠에 다 보인 뒤에는 Enter 한 번이고, 그 전에는 카드다', async () => {
    const s = await picked();
    put('더 공손하게 고쳐 줘');
    enter();
    await s.calm();
    expect([s.sent(), !!sendCard()]).toEqual([[], true]);
    key(bar(), 'Escape');
    await s.flush(230);
    await s.calm();
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
    expect(all('send-part')).toEqual(['E', 'F', 'H', 'I']);
    expect(s.asked().at(-1)).toMatchObject({ cells: { range } });
    expect([chip(), paints().length]).toEqual(['4문단 보냄', 4]);
    pass();
    enter();
    await s.calm();
    expect(s.asked().at(-1)).toMatchObject({ cells: { range } });
    expect([s.sent(), !!sendCard()]).toEqual([[['E', 'F', 'H', 'I']], false]);
    expect(answer()?.textContent).toContain('AI 제안 1 / 4');
  });

  test('제안을 넘겨 보고 닫은 뒤에도 고른 칸이 남아, 이어 하는 부탁도 그 칸들의 것이다', async () => {
    const s = await picked();
    const again = async (prompt: string) => {
      put(prompt);
      enter({ shiftKey: true });
      await s.calm();
      const got = s.asked().at(-1);
      pass();
      enter();
      await s.calm();
      expect(answer()?.textContent).toContain('AI 제안 1 / 4');
      return got;
    };
    await again('더 공손하게 고쳐 줘');
    key(bar(), 'ArrowRight');
    await s.calm();
    expect(answer()?.textContent).toContain('AI 제안 2 / 4');
    key(bar(), 'Escape');
    await s.calm();
    expect(await again('날짜를 모두 2027년으로 바꿔 줘')).toMatchObject({ cells: { range } });
    key(bar(), 'Escape');
    await s.calm();
    // 기다리는 사이 다른 칸을 골랐으면 푼다: 제안은 거기 것이 아니다.
    put('고쳐 줘');
    enter({ shiftKey: true });
    await s.calm();
    let come!: () => void;
    const gate = new Promise<void>((r) => (come = r));
    const suggest = s.fake.aiSuggest.bind(s.fake);
    s.fake.aiSuggest = async (...a) => suggest(...a).then((r) => gate.then(() => r));
    pass();
    enter();
    await s.calm();
    await s.drag([2, 1], [2, 2]);
    expect(document.querySelectorAll('[data-testid="table-cell-sel"]')).toHaveLength(2);
    come();
    await s.calm();
    expect(answer()?.textContent).toContain('AI 제안 1 / 4');
    expect(document.querySelectorAll('[data-testid="table-cell-sel"]')).toHaveLength(0);
  });

  test('잠겨서 빠진 문단이 있으면 띠와 카드가 몇인지 말한다', async () => {
    const s = await picked();
    s.fake.onPrepared = (p) => (p.state === 'ready' ? { ...p, locked: 2 } : p);
    put('더 공손하게');
    await s.flush(230);
    await s.calm();
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
    expect(strip()?.textContent).toContain('잠긴 2문단은 빠졌습니다');
    expect(live().textContent).toBe('보낼 글 4문단. 잠긴 2문단은 빠졌습니다.');
    enter({ shiftKey: true });
    await s.calm();
    expect(sendCard()?.querySelector('.why')?.textContent).toBe('잠긴 2문단은 빠졌습니다.');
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
    expect([s.fake.aiSent, all('send-part')]).toEqual([[], ['ㄷ', 'ㄹ', 'ㅁ', 'ㅂ']]);
    pass();
    enter();
    await s.calm();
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
