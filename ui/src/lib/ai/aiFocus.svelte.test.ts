// 제안 카드가 초점과 글쇠를 받는 때를 앱 전체를 띄워 본다: 보지 않은 제안이 들어가거나 버려지지 않아야 한다.
import { describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { compose, key, sleep, tabApps, type, type TestApp } from '../view/tabFixture';
import { READ_MS } from './aiSession.svelte';
import { AI_TEXT } from './aiText';

vi.setConfig({ testTimeout: 30_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const card = () => document.querySelector<HTMLElement>('[data-testid="ai-card"]');
const onCard = () => !!card()?.contains(document.activeElement);
const label = () => card()?.querySelector('.label')?.textContent;
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const button = (name: string) => [...document.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === name);
/** 초점이 있는 곳에 글쇠를 친다. 단추 위의 Enter는 브라우저처럼 누름으로 바꾼다. */
function hit(k: string, init: KeyboardEventInit = {}): KeyboardEvent {
  const el = document.activeElement as HTMLElement;
  const e = key(el, k, init);
  if (k === 'Enter' && !e.defaultPrevented && el instanceof HTMLButtonElement) el.click();
  flushSync();
  return e;
}

/** 세 문단 문서를 열어 모두 고르고 부탁한다. 답은 `came`을 부를 때 온다. `kept`: 받은 원본을 보관해 둔 문서. */
async function asked(paras = ['가 하나', '나 하나', '다 하나'], kept = false) {
  const s = await setup({ edit: 2, ask: 1 });
  const { docId } = s.fake.addEditable('다.hwp', paras);
  s.fake.setOriginalKept(docId, kept);
  s.fake.emitDocsAdded([await s.fake.docStatus(docId)]);
  await s.calm();
  let answer = () => {};
  const gate = new Promise<void>((r) => (answer = r));
  const suggest = s.fake.aiSuggest.bind(s.fake);
  s.fake.aiSuggest = async (...a) => {
    await gate;
    return suggest(...a);
  };
  const say = async (text: string) => {
    bar().focus();
    bar().value = text;
    bar().dispatchEvent(new Event('input', { bubbles: true }));
    await s.calm();
    hit('Enter');
    await s.calm();
  };
  s.ta().focus();
  key(s.ta(), 'a', { ctrlKey: true, code: 'KeyA' });
  await s.calm();
  await say('더 공손하게');
  expect(s.notice()).toBe(AI_TEXT.asking);
  const text = () => s.fake.textOf(docId).join('/');
  const came = async () => {
    answer();
    await s.calm();
  };
  return { ...s, docId, say, came, text, was: text() };
}
/** 읽을 만큼 기다린다. */
const read = (s: Pick<TestApp, 'flush'>) => s.flush(READ_MS + 60);

describe('제안 카드가 떠 있는 종이', () => {
  for (const k of ['Enter', 'Delete', 'Backspace', 'Escape']) {
    test(`종이에서 친 ${k}는 문서를 고치지 않고 카드로 간다`, async () => {
      const s = await asked();
      await s.came();
      expect(label()).toBe('AI 제안 1 / 3');
      await read(s);
      s.pressBody(1);
      await s.calm();
      expect(document.activeElement).toBe(s.ta());
      hit(k);
      await s.calm();
      expect(s.text()).toBe(s.was);
      expect(onCard()).toBe(true);
      expect(label()).toBe('AI 제안 1 / 3');
      expect(card()!.querySelector('h2')!.textContent).toContain('3곳');
      expect(s.notice()).toBe(AI_TEXT.pending);
      // 카드로 옮긴 바로 그때의 Enter는 아직 듣지 않고, 읽은 뒤에 듣는다.
      hit('Enter');
      expect(label()).toBe('AI 제안 1 / 3');
      await read(s);
      hit('Enter');
      await s.calm();
      expect(label()).toBe('AI 제안 2 / 3');
    });
  }

  test('글자를 치거나 조합하면 지금처럼 문서가 고쳐지고 제안을 거둔다', async () => {
    const s = await asked();
    await s.came();
    s.pressBody(1);
    await s.calm();
    type(s.ta(), 'Q');
    await s.calm();
    expect(s.text()).toContain('Q');
    expect(card()).toBeNull();
    expect(s.notice()).toBe(AI_TEXT.stale);
    // 제안이 없으면 Enter는 여느 때처럼 문단을 나눈다.
    key(s.ta(), 'Enter');
    await s.calm();
    expect(s.text().split('/')).toHaveLength(4);
  });

  test('/쪽으로 종이에 간 뒤에도 같고, 카드에 초점이 없으면 글쇠 표시를 감춘다', async () => {
    const s = await asked();
    await s.came();
    expect(onCard()).toBe(true);
    const caps = () => [...card()!.querySelectorAll<HTMLElement>('.keycap, .hint')].map((e) => e.classList.contains('off'));
    expect(caps()).toEqual([false, false, false]);
    await s.say('/쪽 1');
    expect(document.activeElement).toBe(s.ta());
    expect(caps()).toEqual([true, true, true]);
    hit('Delete');
    await s.calm();
    expect(s.text()).toBe(s.was);
    expect(onCard()).toBe(true);
    expect(caps()).toEqual([false, false, false]);
  });
});

describe('앞에 다른 것이 있으면 제안 카드는 기다린다', () => {
  test('저장 카드의 되돌리기 물음에 답하는 Enter와 Esc는 그 카드의 것이다', async () => {
    const s = await asked(undefined, true);
    document.querySelector<HTMLButtonElement>('button.state')!.click();
    await s.calm();
    button('받은 원본으로 되돌리기')!.click();
    await s.calm();
    const yes = button('되돌리기')!;
    expect(document.activeElement).toBe(yes);
    await s.came();
    await read(s);
    expect(card()).toBeNull();
    expect(document.activeElement).toBe(yes);
    expect(s.notice()).toBe(AI_TEXT.behind);
    // Esc는 물음을 거두고, 한 번 더 누르면 저장 카드를 닫는다. 제안은 그대로다.
    hit('Escape');
    hit('Escape');
    await s.calm();
    expect(document.querySelector('.savecard')).toBeNull();
    expect(label()).toBe('AI 제안 1 / 3');
    expect(onCard()).toBe(true);
  });

  test('바뀐 곳으로 연 저장 카드도 같고, 닫으면 제안 카드가 초점을 갖는다', async () => {
    const s = await asked();
    await s.say('/바뀐 곳');
    expect(document.querySelector('.savecard')).not.toBeNull();
    await s.came();
    expect(card()).toBeNull();
    hit('Escape');
    await s.calm();
    expect(onCard()).toBe(true);
  });

  test('기록 부채: Esc는 부채를 접고, 그 뒤에 카드가 뜬다', async () => {
    const s = await asked();
    await s.say('/기록');
    const fan = () => document.querySelector('[role="listbox"]');
    expect(fan()).not.toBeNull();
    await s.came();
    expect(card()).toBeNull();
    expect(s.notice()).toBe(AI_TEXT.behind);
    await read(s);
    // 모습이 없는 부채의 Enter는 닫기다. 제안은 들어가지 않는다.
    expect(document.activeElement).toBe(button('닫기'));
    hit('Enter');
    await s.calm();
    expect(fan()).toBeNull();
    expect(s.text()).toBe(s.was);
    expect(label()).toBe('AI 제안 1 / 3');
    expect(onCard()).toBe(true);
    // 다시 펼치면 카드가 물러나고, Esc는 부채만 접는다.
    await s.say('/기록');
    expect(card()).toBeNull();
    hit('Escape');
    await s.calm();
    expect(fan()).toBeNull();
    expect(onCard()).toBe(true);
  });

  test('모습이 있는 부채에서는 화살표와 Delete가 가려진 제안을 건드리지 않는다', async () => {
    const s = await asked(undefined, true);
    await s.say('/기록');
    expect(document.querySelectorAll('[role="listbox"] [role="option"]').length).toBeGreaterThan(0);
    await s.came();
    expect(card()).toBeNull();
    for (const k of ['ArrowRight', 'ArrowRight', 'Delete']) hit(k);
    hit('Escape');
    await s.calm();
    expect(document.querySelector('[role="listbox"]')).toBeNull();
    expect(label()).toBe('AI 제안 1 / 3');
    expect(card()!.querySelector('h2')!.textContent).toContain('3곳');
    expect(onCard()).toBe(true);
    // 보지 않은 곳은 그대로 보지 않은 것이다: 읽은 뒤의 Enter는 반영이 아니라 다음 곳이다.
    await read(s);
    hit('Enter');
    await s.calm();
    expect(label()).toBe('AI 제안 2 / 3');
    expect(s.text()).toBe(s.was);
  });

  test('표기 검사 카드에서 일하는 동안 온 제안은 그 카드를 닫은 뒤에 뜬다', async () => {
    const s = await asked(['2026.10.1 시행', '나 하나']);
    await s.say('/검사');
    const check = () => document.querySelector<HTMLElement>('[data-testid="check-card"]');
    expect(check()?.contains(document.activeElement)).toBe(true);
    await s.came();
    expect(card()).toBeNull();
    expect(check()?.contains(document.activeElement)).toBe(true);
    expect(s.notice()).toBe(AI_TEXT.behind);
    hit('Escape');
    await s.calm();
    expect(check()).toBeNull();
    expect(onCard()).toBe(true);
    expect(s.text()).toBe(s.was);
  });
});

test('다른 단추에 있는 초점은 가져가지 않는다', async () => {
  const s = await asked();
  const plus = document.querySelector<HTMLButtonElement>('button.plus')!;
  plus.focus();
  await s.came();
  expect(label()).toBe('AI 제안 1 / 3');
  await sleep(40);
  expect(document.activeElement).toBe(plus);
});

test('한 문서가 답을 기다려도 다른 문서에서는 오른쪽 누르기 메뉴가 뜬다', async () => {
  const s = await asked();
  const menu = () => document.querySelector(`[aria-label="${PAPER_MENU_TEXT.label}"]`);
  const right = async () => {
    const p = s.point(200, 200);
    s.view().dispatchEvent(new MouseEvent('contextmenu', { ...p, button: 2, bubbles: true, cancelable: true }));
    await s.calm();
  };
  await right();
  expect(menu()).toBeNull();
  s.go('나.hwp');
  await s.calm();
  s.pressBody(0);
  await s.calm();
  await right();
  expect(menu()).not.toBeNull();
  // 답이 온 뒤 탭을 눌러 돌아오면 카드가 초점을 갖는다.
  await s.came();
  expect(card()).toBeNull();
  s.go('다.hwp');
  await s.calm();
  expect(onCard()).toBe(true);
});
