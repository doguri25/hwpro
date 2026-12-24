// 제안 카드가 글쇠를 듣는 규칙(cardFocus.ts)을 앱 전체를 띄워 표로 본다: [초점이 있던 곳] × [앞에 열린 것] × [글쇠].
// 어느 자리에서든 세 가지가 늘 성립해야 한다.
//   1. 읽지 않은 제안이 문서에 들어가지 않는다(물러난 검사 카드의 고침도).
//   2. 친 글은 종이나 막대에 들어간다.
//   3. 글쇠만으로 카드를 받을 수도 닫을 수도 있다.
import { flushSync } from 'svelte';
import { beforeEach, describe, expect, test, vi } from 'vitest';
import { commit, compose, key, tabApps, type, type TestApp } from '../view/tabFixture';
import { READ_MS } from './aiSession.svelte';
import { AI_TEXT } from './aiText';

vi.setConfig({ testTimeout: 120_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const apps = tabApps();
/** 표가 길어 짧게 쉰다(그리기 한 번은 넘게). */
async function setup() {
  const s = await apps.setup({ edit: 2, ask: 1 });
  return { ...s, calm: () => s.calm(6, 4) };
}
/** 읽을 만큼 기다리는 대신 시계를 돌린다. */
let ahead = 0;
beforeEach(() => {
  ahead = 0;
  const now = performance.now.bind(performance);
  vi.spyOn(performance, 'now').mockImplementation(() => now() + ahead);
});
const read = () => void (ahead += READ_MS + 60);

const find = <T extends HTMLElement>(css: string) => document.querySelector<T>(css);
const card = () => find('[data-testid="ai-card"]');
const check = () => find('[data-testid="check-card"]');
const bar = () => find<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const state = () => find<HTMLButtonElement>('button.state')!;
const active = () => document.activeElement as HTMLElement;
const on = (box: HTMLElement | null) => !!box?.contains(active());
/** 카드에 적힌 글쇠가 보인다. */
const caps = () => [...card()!.querySelectorAll('.keycap')].every((e) => !e.classList.contains('off'));
const inText = () => active() instanceof HTMLTextAreaElement || active() === bar();
/** 카드가 글쇠를 듣는다. 그때 적힌 글쇠가 보이고 초점은 글을 치는 칸에 있다. */
function hears(): boolean {
  const is = card()?.dataset.listening !== undefined;
  if (is) expect([caps(), inText()]).toEqual([true, true]);
  return is;
}

/**
 * 웹뷰처럼 글쇠 하나를 친다: 막지 않은 글쇠는 그때 초점이 있는 곳에서 제 할 일을 한다. 단추를 누르는 것은 초점이 그대로일 때뿐이다.
 * 초점이 글 칸에 없으면 입력기가 꺼져 있어 한글 첫 글쇠가 조합(229)이 아니라 로마자로 온다: 글쇠 도중 초점이 글 칸으로 가면 그 로마자가 들어간다.
 */
function press(k: string): void {
  const from = active();
  if (k === '조합' && !inText()) k = 'r';
  const e = k === '조합' ? key(from, 'Process', { keyCode: 229 }) : key(from, k);
  const at = active();
  if (e.defaultPrevented) return;
  if (at instanceof HTMLTextAreaElement) {
    if (k === '조합') commit((compose(at, '하'), at), '하');
    else if (k.length === 1) type(at, k);
  } else if (at instanceof HTMLInputElement) {
    if (k === '조합') compose(at, '하');
    if (k === 'Backspace') write(at.value.slice(0, -1));
    else if (k === '조합' || k.length === 1) write(at.value + (k === '조합' ? '하' : k));
  } else if (at instanceof HTMLButtonElement && at === from && (k === 'Enter' || k === ' ')) at.click();
  flushSync();
}
function write(text: string): void {
  bar().dispatchEvent(new InputEvent('beforeinput', { bubbles: true, cancelable: true }));
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
}
async function say(s: TestApp, text: string) {
  bar().focus();
  write(text);
  await s.calm();
  press('Enter');
  await s.calm();
}

/** 손댄 이름 없는 문서(닫으면 묻는다)를 열어 모두 고르고 부탁한다. 답은 `came`을 부를 때 온다. 표기 검사가 고칠 날짜가 들어 있다. */
let count = 0;
async function asked(s: TestApp, paras = ['2026.10.1시행']) {
  // 앞 차례가 막대에 글을 적어 남긴 카드를 치운다.
  for (let i = 0; i < 2 && card(); i++) press('Escape');
  const { docId } = s.fake.addEditable(`새 문서 ${++count}`, paras);
  type Entry = { model: { initial: string[] }; newDoc?: object };
  const entry = (s.fake as unknown as { find(id: string): Entry }).find(docId);
  entry.model.initial = [''];
  entry.newDoc = { untitled: true, number: count, format: 'hwpx' };
  const before = s.fake.aiSuggest;
  let answer = () => {};
  const gate = new Promise<void>((r) => (answer = r));
  s.fake.aiSuggest = async (...a) => {
    await gate;
    s.fake.aiSuggest = before;
    return s.fake.aiSuggest(...a);
  };
  s.fake.emitDocsAdded([await s.fake.docStatus(docId)]);
  await s.calm();
  s.ta().focus();
  key(s.ta(), 'a', { ctrlKey: true, code: 'KeyA' });
  await s.calm();
  await say(s, '더 공손하게');
  expect(s.notice()).toContain(AI_TEXT.asking);
  const text = () => s.fake.textOf(docId).join('/');
  return { text, was: text(), came: async () => (answer(), await s.calm()) };
}

/** 초점이 있던 곳. */
const PLACES: Record<string, (s: TestApp) => unknown> = {
  종이: (s) => s.ta().focus(),
  '빈 막대': () => bar().focus(),
  '글이 든 막대': () => (bar().focus(), write('적던 말')),
  '상태 단추': () => state().focus(),
  '검사 카드': async (s) => check() ?? (await say(s, '/검사')),
  '아무 데도 없음': () => active().blur(),
};
/** 앞에 열린 것: 여는 길과, 떠 있는지. */
const FRONTS: Record<string, { open: (s: TestApp) => unknown; up: () => boolean }> = {
  없음: { open: () => {}, up: () => false },
  '저장 카드': { open: () => state().click(), up: () => !!find('.savecard') },
  '기록 부채': { open: (s) => say(s, '/기록'), up: () => !!find('[role="listbox"]') || !!find('[data-testid="fan"]') },
  '닫기 물음': { open: () => void key(active(), 'w', { ctrlKey: true, code: 'KeyW' }), up: () => !!find('.closecard') },
  '검사 카드': { open: (s) => say(s, '/검사'), up: () => on(check()) },
};
/** 말이 안 되어 뺀 짝과 까닭. */
const NOT: Record<string, string> = {
  '검사 카드 × 없음': '검사 카드가 바로 앞에 열린 것이다(검사 카드 × 검사 카드에서 본다)',
  '상태 단추 × 없음': '스스로 찾아간 단추라 거기서 친 글쇠는 그 단추의 것이다(aiFocus.svelte.test.ts에서 본다)',
  '상태 단추 × 검사 카드': '검사 카드를 두고 단추로 가면 앞에 열린 것이 없다: 위와 같다',
  '종이 × 기록 부채': '부채는 막대의 명령으로 열고 열리면 초점을 가져간다: 앞서 있던 곳이 남지 않는다(빈 막대에서 본다)',
  '상태 단추 × 기록 부채': '위와 같다',
  '아무 데도 없음 × 기록 부채': '위와 같다',
  '아무 데도 없음 × 검사 카드':
    '검사 카드를 두고 초점만 사라지는 길이 없다(카드를 누르면 카드가, 종이를 누르면 종이가 갖는다). 하던 단추가 잠깐 사라진 때와 가르지 못해 제안은 기다린다',
};

/** 부탁한 뒤 `place`에 초점을 두고 `front`를 연 채 답을 받고, 앞의 것을 글쇠로 닫아 카드가 뜬 데까지. */
async function scene(s: TestApp, place: string, front: string) {
  const d = await asked(s);
  const f = FRONTS[front];
  // 검사 카드는 막대에서 열리며 초점을 가져가므로 먼저 열고 초점을 옮긴다. 부채도 막대에서 연다: 막대에 적는 것은 그 뒤다.
  const late = front === '검사 카드' || (front === '기록 부채' && place === '글이 든 막대');
  if (late) await f.open(s);
  await PLACES[place](s);
  await s.calm();
  if (!late) await f.open(s);
  await s.calm();
  const held = f.up();
  expect(held, '앞에 열렸다').toBe(front !== '없음' && !(front === '검사 카드' && place !== '검사 카드'));
  const at = active();
  await d.came();
  if (held) {
    expect(card(), '기다린다').toBeNull();
    expect(s.notice()).toBe(AI_TEXT.behind);
    expect(active(), '하던 일의 초점은 그대로다').toBe(at);
    if (front !== '검사 카드') expect(check(), '물러난 카드가 다시 뜨지 않는다').toBeNull();
    read();
    for (let i = 0; i < 3 && f.up(); i++) {
      press('Escape');
      await s.calm();
    }
  }
  expect(f.up()).toBe(false);
  expect(card(), '카드가 떴다').not.toBeNull();
  expect(d.text()).toBe(d.was);
  return d;
}
/** AI 제안이나 표기 검사의 고침이 들어간 글. */
const FIXED = /고침|2026\. 10/;
const typed = (d: { text: () => string }) => d.text() + bar().value;

describe.each(Object.keys(PLACES))('초점이 있던 곳: %s', (place) => {
  test.each(Object.keys(FRONTS).filter((f) => !NOT[`${place} × ${f}`]))('앞에 열린 것: %s', async (front) => {
    const s = await setup();
    // 2. 친 글은 들어가고, 1. 제안은 들어가지 않는다.
    for (const [k, c] of [['Q', 'Q'], ['조합', '하'], [' ', ' ']]) {
      const d = await scene(s, place, front);
      read();
      const n = (t: string) => t.split(c).length;
      const before = n(typed(d));
      // 이어 친다: 제안을 거두며 물러났던 검사 카드가 돌아와도 초점은 글에 남는다.
      for (let i = 0; i < 3; i++) {
        press(k);
        await s.calm();
      }
      expect(n(typed(d)), `${k}: 친 글이 들어간다`).toBe(before + 3);
      expect(d.text(), `${k}: 제안도 표기 고침도 들어가지 않는다`).not.toMatch(FIXED);
      if (d.text() !== d.was) expect([card(), s.notice()], `${k}: 거두고 알린다`).toEqual([null, AI_TEXT.stale]);
    }
    // 막 떴을 때의 Enter는 앞의 것을 보고 친 것이다.
    const take = await scene(s, place, front);
    press('Enter');
    await s.calm();
    expect(take.text(), '곧바로 친 Enter').toBe(take.was);
    // 3. 글쇠만으로 받는다.
    for (let i = 0; i < 2 && card(); i++) {
      read();
      const shown = hears();
      press('Enter');
      await s.calm();
      expect(take.text() !== take.was, '카드에 Enter가 적혀 있을 때만 받는다').toBe(shown);
    }
    expect(take.text()).toBe('2026.10.1시행 (고침)');
    // 3. 글쇠만으로 닫는다. 빼고 넣은 뒤에도 같다.
    for (const k of ['Escape', 'Delete', 'Backspace']) {
      const d = await scene(s, place, front);
      read();
      press(k);
      await s.calm();
      for (let i = 0; i < 2 && card(); i++) {
        read();
        press('Escape');
        await s.calm();
      }
      expect([card(), d.text()], `${k} 뒤에 닫는다`).toEqual([null, d.was]);
      // 물러났던 검사 카드가 돌아와도 초점은 글을 치는 칸에 있고, 이어 친 글쇠가 그 카드의 고침을 넣지 않는다.
      expect(inText()).toBe(true);
      press(' ');
      press('Enter');
      await s.calm();
      expect(d.text()).not.toMatch(FIXED);
    }
  });
});

describe('종이나 막대에서 카드를 부른 뒤 이어 친 글', () => {
  for (const [place, keys] of [['종이', ['Enter', 'Delete', 'Backspace', 'Escape']], ['막대', ['Enter']]] as const) {
    test(`${place}에서 친 글쇠로 부른 뒤`, async () => {
      const s = await setup();
      for (const first of keys) {
        for (const [k, c] of [['Q', 'Q'], ['조합', '하'], [' ', ' ']]) {
          const d = await asked(s, ['가 하나', '나 하나']);
          await d.came();
          read();
          if (place === '종이') s.pressBody(1);
          else bar().focus();
          await s.calm();
          press(first);
          await s.calm();
          expect([hears(), d.text()], first).toEqual([true, d.was]);
          read();
          const at = card()!.querySelector('.label')!.textContent;
          const n = (t: string) => t.split(c).length;
          const before = n(typed(d));
          for (let i = 0; i < 3; i++) {
            press(k);
            await s.calm();
            read();
          }
          expect(n(typed(d)), `${first} 뒤의 ${k}`).toBe(before + 3);
          expect(typed(d)).not.toMatch(FIXED);
          if (place === '종이') expect([active(), card(), s.notice()]).toEqual([s.ta(), null, AI_TEXT.stale]);
          // 막대에 적는 글은 문서를 고치지 않으므로 제안은 남는다.
          else expect([active(), card()!.querySelector('.label')!.textContent]).toEqual([bar(), at]);
        }
      }
    });
  }
});

describe('앞에 열린 것을 두고 종이나 막대를 누른다', () => {
  // 닫기 물음과 부채는 종이를 눌러도 닫히지 않으므로 카드가 뜨지 않는다.
  for (const front of ['저장 카드', '검사 카드']) {
    for (const place of ['종이', '막대']) {
      test(`${front}에서 ${place}: 카드는 뜨지만 누른 곳의 글쇠를 듣지 않는다`, async () => {
        const s = await setup();
        const enter = async () => {
          const d = await asked(s);
          await FRONTS[front].open(s);
          await s.calm();
          await d.came();
          expect(card()).toBeNull();
          read();
          if (place === '종이') s.pressBody(0);
          else {
            // 브라우저는 누른 칸에 초점을 준다.
            bar().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, cancelable: true }));
            bar().focus();
          }
          await s.calm();
          expect([!!card(), active()]).toEqual([true, place === '종이' ? s.ta() : bar()]);
          expect([hears(), caps()]).toEqual([false, false]);
          read();
          return d;
        };
        for (const [k, c] of [['Q', 'Q'], ['조합', '하'], [' ', ' ']]) {
          const d = await enter();
          const before = typed(d).split(c).length;
          press(k);
          await s.calm();
          expect(typed(d).split(c).length, k).toBe(before + 1);
          expect(d.text()).not.toMatch(FIXED);
        }
        // 그 자리의 Enter는 카드를 부르기만 한다.
        const d = await enter();
        press('Enter');
        await s.calm();
        expect([hears(), d.text()]).toEqual([true, d.was]);
        read();
        press('Enter');
        await s.calm();
        expect(d.text()).toContain('고침');
      });
    }
  }
});
