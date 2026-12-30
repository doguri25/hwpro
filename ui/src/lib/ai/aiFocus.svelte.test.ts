// 제안 카드가 글쇠를 듣는 때를 앱 전체를 띄워 본다: 보지 않은 제안이 들어가거나 버려지지 않아야 한다.
import { describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { commit, compose, key, tabApps, type, type TestApp } from '../view/tabFixture';
import { aiClock } from './aiClock';
import { AI_TEXT } from './aiText';
import { REC_TEXT } from '../rec/recText';

vi.setConfig({ testTimeout: 30_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const card = () => document.querySelector<HTMLElement>('[data-testid="ai-card"]');
/** 카드가 글쇠를 듣는다. 그때 초점은 늘 글을 치는 칸에 있다. */
function hears(): boolean {
  const on = card()?.dataset.listening !== undefined;
  if (on) expect(document.activeElement?.matches('textarea.surface, input[aria-label="입력 막대"]')).toBe(true);
  return on;
}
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

/** 막대에 글을 적는다. */
function put(text: string): void {
  bar().dispatchEvent(new InputEvent('beforeinput', { bubbles: true, cancelable: true }));
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
}

/**
 * 세 문단 문서를 열어 모두(또는 처음부터 `chars` 글자를) 고르고 부탁한다. 답은 `came`을 부를 때 온다. `kept`: 받은 원본을 보관해 둔
 * 문서. `before`: 고르기 전에 하는 일.
 */
async function asked(
  paras = ['가 하나', '나 하나', '다 하나'],
  { kept = false, chars, before }: { kept?: boolean; chars?: number; before?: (s: TestApp) => Promise<void> } = {},
) {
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
    put(text);
    await s.calm();
    hit('Enter');
    await s.calm();
  };
  s.ta().focus();
  await before?.(s);
  await s.calm();
  if (chars === undefined) {
    s.ta().focus();
    key(s.ta(), 'a', { ctrlKey: true, code: 'KeyA' });
  } else {
    s.pressBody(0);
    for (let i = 0; i < chars; i++) key(s.ta(), 'ArrowRight', { shiftKey: true });
  }
  await s.calm();
  await say('더 공손하게');
  if (chars !== undefined) {
    // 문단의 일부만 골랐으니 보낼 글을 카드로 보고 보낸다.
    pass();
    hit('Enter');
    await s.calm();
  }
  expect(s.notice()).toBe(AI_TEXT.asking);
  const text = () => s.fake.textOf(docId).join('/');
  const came = async () => {
    answer();
    await s.calm();
  };
  return { ...s, docId, say, came, text, was: text() };
}
/** 카드를 그리게 하고 읽을 만큼 시계를 돌린다. */
const pass = aiClock();
const read = async (s: Pick<TestApp, 'calm'>) => {
  await s.calm();
  pass();
};

describe('제안 카드가 떠 있는 종이', () => {
  for (const k of ['Enter', 'Delete', 'Backspace', 'Escape']) {
    test(`종이에서 친 ${k}는 문서를 고치지 않고 카드를 부른다`, async () => {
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
      expect(hears()).toBe(true);
      expect(label()).toBe('AI 제안 1 / 3');
      expect(card()!.querySelector('h2')!.textContent).toContain('3곳');
      expect(s.notice()).toBe(AI_TEXT.pending);
      // 카드를 부른 바로 그때의 Enter는 아직 듣지 않고, 읽은 뒤에 듣는다.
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

  test('/쪽으로 종이에 간 뒤에도 같고, 카드가 듣지 않으면 글쇠 표시를 감춘다', async () => {
    const s = await asked();
    await s.came();
    expect(hears()).toBe(true);
    const caps = () => [...card()!.querySelectorAll<HTMLElement>('.keycap, .hint')].map((e) => e.classList.contains('off'));
    expect(caps()).toEqual([false, false, false]);
    await s.say('/쪽 1');
    expect(document.activeElement).toBe(s.ta());
    expect(caps()).toEqual([true, true, true]);
    hit('Delete');
    await s.calm();
    expect(s.text()).toBe(s.was);
    expect(hears()).toBe(true);
    expect(caps()).toEqual([false, false, false]);
  });
});

// 조합 글을 넣고 빼면 글은 그대로여도 문서의 수정 번호가 오른다.
describe('치다 지운 조합 뒤에 부탁하고 다른 문서를 보고 온다', () => {
  const hangul = async (s: TestApp) => {
    s.pressBody(0);
    await s.calm();
    compose(s.ta(), 'ㅎ');
    await s.calm();
    compose(s.ta(), '', false);
    commit(s.ta(), '');
    expect(s.fake.calls.map((c) => c.name)).toContain('doc_compose');
  };
  const visit = async (s: TestApp) => {
    s.go('나.hwp');
    await s.calm();
  };

  test.each([['기다리는 동안', false], ['카드가 뜬 뒤', true]])('%s 다녀와도 제안을 받는다', async (_, first) => {
    const s = await asked(['가 하나'], { before: hangul });
    if (first) await s.came();
    await visit(s);
    if (!first) await s.came();
    const away = s.notice();
    s.go('다.hwp');
    await s.calm();
    expect([away, label()]).toEqual([first ? '' : `다.hwp: ${AI_TEXT.away}`, 'AI 제안']);
    await read(s);
    hit('Enter');
    await s.calm();
    expect([s.text(), s.notice()]).toEqual(['가 하나 (고침)', AI_TEXT.applied(1, 1)]);
  });

  test('다녀온 뒤에 부탁해도 종이에 표시가 뜬다', async () => {
    const s = await asked(['가 하나'], { before: hangul });
    hit('Escape');
    await visit(s);
    s.go('다.hwp');
    await s.calm();
    s.ta().focus();
    key(s.ta(), 'a', { ctrlKey: true, code: 'KeyA' });
    await s.calm();
    await s.say('더 공손하게');
    await s.came();
    expect([label(), document.querySelectorAll('[data-testid="ai-mark"]').length]).toEqual(['AI 제안', 1]);
  });
});

describe('모두 보기의 제안 카드', () => {
  const grid = () => document.querySelector('.scroller[data-view-mode="grid"]');
  const on = () => card()?.dataset.listening !== undefined;
  /** 종이에 초점을 두고 Ctrl+휠로 모두 보기까지 줄인다. */
  const shrink = async (s: TestApp) => {
    s.ta().focus();
    for (let i = 0; i < 60 && !grid(); i++) {
      s.view().dispatchEvent(new WheelEvent('wheel', { ctrlKey: true, deltaY: 100, bubbles: true, cancelable: true }));
      await s.flush();
    }
    await s.calm();
    expect(!!grid()).toBe(true);
  };
  /** 모두 보기에서 카드가 듣는다. `first`: 카드가 뜬 뒤에 모두 보기로 갔다. */
  const all = async (paras?: string[], first = false) => {
    const s = await asked(paras);
    if (first) await s.came();
    await shrink(s);
    if (!first) await s.came();
    expect(on()).toBe(true);
    return s;
  };

  test.each([['그 뒤에 뜬', false], ['먼저 떠 있던', true]])('%s 카드의 글쇠가 모두 듣는다', async (_, first) => {
    const s = await all(undefined, first);
    hit('ArrowRight');
    expect(label()).toBe('AI 제안 2 / 3');
    hit('Delete');
    expect(card()!.querySelector('h2')!.textContent).toContain('2곳');
    for (const k of ['ArrowRight', 'ArrowRight', 'Enter']) {
      hit(k);
      await read(s);
    }
    await s.calm();
    expect([s.text(), card(), !!grid()]).toEqual(['가 하나 (고침)/나 하나/다 하나 (고침)', null, true]);
    // 제안이 없으면 Enter는 여느 때처럼 그 쪽으로 들어간다.
    hit('Enter');
    await s.calm();
    expect(grid()).toBeNull();
    expect(document.activeElement).toBe(s.ta());
  });

  test('Esc는 카드를 닫는다', async () => {
    const s = await all(['가 하나']);
    hit('Escape');
    await s.calm();
    expect([card(), !!grid(), s.text()]).toEqual([null, true, s.was]);
  });

  // 모두 보기의 Enter는 문서를 고치지 않는다: 카드가 듣지 않으면 여느 때처럼 그 쪽을 연다.
  test.each([
    ['막대에 /쪽을 치고 종이로 온', async () => {
      const s = await asked(['가 하나']);
      await s.came();
      await s.say('/쪽');
      s.view().focus();
      return s;
    }],
    ['카드가 듣는 채로 가서 ↓로 넘긴', async () => {
      const s = await all(['가 하나']);
      hit('ArrowDown');
      return s;
    }],
  ] as const)('%s 뒤의 Enter는 카드를 부르지 않고 쪽을 연다. Esc는 카드를 부른다', async (_, start) => {
    const s = await start();
    await read(s);
    expect([document.activeElement === grid(), !!card(), on()]).toEqual([true, true, false]);
    hit('Enter');
    await s.calm();
    expect([!!grid(), !!card(), on(), s.notice() === AI_TEXT.pending, s.text()]).toEqual([false, true, false, false, s.was]);
    await shrink(s);
    expect(on()).toBe(false);
    hit('Escape');
    await s.calm();
    expect([!!grid(), on(), s.notice(), s.text()]).toEqual([true, true, AI_TEXT.pending, s.was]);
  });

  test('제안을 받은 Enter를 누른 채로 있어도 모두 보기에서 나가지 않는다', async () => {
    const s = await all(['가 하나']);
    await read(s);
    hit('Enter');
    await s.calm();
    hit('Enter', { repeat: true });
    await s.calm();
    expect([s.text(), card(), !!grid()]).toEqual(['가 하나 (고침)', null, true]);
  });

  test('찾기를 열면 듣기를 그친다: 막대의 Enter는 제안을 받지 않는다', async () => {
    const s = await all(['가 하나']);
    await read(s);
    hit('f', { ctrlKey: true, code: 'KeyF' });
    await s.calm();
    expect(document.activeElement).toBe(bar());
    hit('Enter');
    await s.calm();
    expect([s.text(), !!card(), on()]).toEqual([s.was, true, false]);
  });
});

describe('다른 창을 보는 사이에 온 제안', () => {
  /** 창이 초점을 잃는다: 초점이 있던 칸은 그대로인데 blur가 온다. */
  const away = () => {
    document.activeElement!.dispatchEvent(new FocusEvent('blur'));
    window.dispatchEvent(new Event('blur'));
    flushSync();
  };
  const back = () => {
    window.dispatchEvent(new Event('focus'));
    document.activeElement!.dispatchEvent(new FocusEvent('focus'));
    document.activeElement!.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
    flushSync();
  };
  /** `place`에서 다른 창으로 가고, 카드가 읽을 만큼 떠 있은 뒤에 돌아온다. */
  const returned = async (place: string) => {
    const s = await asked(['가 하나']);
    if (place === '종이') s.ta().focus();
    away();
    await s.came();
    await read(s);
    back();
    return s;
  };

  test.each(['막대', '종이'])('%s에 있었으면 돌아와 읽고 친 Enter 한 번으로 반영한다. 돌아오자마자 친 Enter는 듣지 않는다', async (place) => {
    const s = await returned(place);
    hit('Enter');
    await s.calm();
    const early = [s.text(), hears(), s.notice()];
    await read(s);
    hit('Enter');
    await s.calm();
    expect([early, s.text()]).toEqual([[s.was, true, ''], '가 하나 (고침)']);
  });

  test('돌아오며 누른 카드의 단추는 보고 누른 것이라 곧바로 듣는다', async () => {
    const s = await returned('막대');
    card()!.querySelector('button.ok')!.dispatchEvent(new MouseEvent('click', { detail: 1, bubbles: true }));
    await s.calm();
    expect(s.text()).toBe('가 하나 (고침)');
  });
});

describe('앞에 다른 것이 있으면 제안 카드는 기다린다', () => {
  test('저장 카드의 되돌리기 물음에 답하는 Enter와 Esc는 그 카드의 것이다', async () => {
    const s = await asked(undefined, { kept: true });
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
    expect(hears()).toBe(true);
  });

  test('바뀐 곳으로 연 저장 카드도 같고, 닫으면 제안 카드가 듣는다', async () => {
    const s = await asked();
    await s.say('/바뀐 곳');
    expect(document.querySelector('.savecard')).not.toBeNull();
    await s.came();
    expect(card()).toBeNull();
    hit('Escape');
    await s.calm();
    expect(hears()).toBe(true);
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
    expect(hears()).toBe(true);
    // 다시 펼치면 카드가 물러나고, Esc는 부채만 접는다.
    await s.say('/기록');
    expect(card()).toBeNull();
    hit('Escape');
    await s.calm();
    expect(fan()).toBeNull();
    expect(hears()).toBe(true);
  });

  test('모습이 있는 부채에서는 화살표와 Delete가 가려진 제안을 건드리지 않는다', async () => {
    const s = await asked(undefined, { kept: true });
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
    expect(hears()).toBe(true);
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
    expect(hears()).toBe(true);
    expect(s.text()).toBe(s.was);
  });
});

describe('스스로 찾아간 단추의 글쇠는 그 단추의 것이다', () => {
  for (const css of ['button.plus', 'button.state']) {
    test(css, async () => {
      const s = await asked(undefined, { kept: true });
      const at = document.querySelector<HTMLButtonElement>(css)!;
      key(document.activeElement as HTMLElement, 'Tab');
      at.focus();
      await s.came();
      expect(label()).toBe('AI 제안 1 / 3');
      await read(s);
      expect([document.activeElement, hears()]).toEqual([at, false]);
      for (const k of [' ', 'Enter', 'Delete']) expect(hit(k).defaultPrevented, k).toBe(false);
      expect(s.text()).toBe(s.was);
    });
  }

  test('그 단추로 연 저장 카드를 닫으면 제안 카드가 듣는다', async () => {
    const s = await asked(undefined, { kept: true });
    const state = document.querySelector<HTMLButtonElement>('button.state')!;
    state.focus();
    await s.came();
    expect(hears()).toBe(false);
    state.click();
    await s.calm();
    expect([!!document.querySelector('.savecard'), card()]).toEqual([true, null]);
    hit('Escape');
    await s.calm();
    expect([document.querySelector('.savecard'), hears()]).toEqual([null, true]);
  });
});

describe('Tab으로 카드 단추에 갔다가 다른 글쇠로 막대에 간다', () => {
  const count = () => document.querySelector('[data-testid="find-count"]')?.textContent;
  // [막대로 가는 글쇠, 기다리는 동안 막대에 적어 둔 글, 막대에 뜨는 글, 거기서 친 Enter가 하는 일]
  test.each([
    ['f', { ctrlKey: true, code: 'KeyF' }, '', '"하나', ['2 / 2', '1 / 2']],
    ['f', { ctrlKey: true, code: 'KeyF' }, '"둘', '"둘', ['1 / 1', '1 / 1']],
    ['g', { altKey: true, code: 'KeyG' }, '', '/쪽 ', null],
  ] as const)('%s %o(적어 둔 글 %j): 막대의 Enter는 제안을 받지 않는다', async (k, init, wrote, shows, steps) => {
    const s = await asked(['하나 둘 하나'], { chars: 2 });
    if (wrote) put(wrote);
    await s.came();
    s.ta().focus();
    hit('Tab', { shiftKey: true });
    expect(document.activeElement).toBe(card()!.querySelector('button.ok'));
    expect(card()!.dataset.listening).toBeDefined();
    await read(s);
    hit(k === 'f' ? 'Control' : 'Alt', init);
    hit(k, init);
    await s.calm();
    expect([document.activeElement, bar().value]).toEqual([bar(), shows]);
    if (steps) await vi.waitFor(() => expect(count()).toBe(steps[0]), 5000);
    hit('Enter');
    await s.calm();
    expect([s.text(), label(), hears()]).toEqual([s.was, 'AI 제안', false]);
    if (steps) expect(count()).toBe(steps[1]);
  });

  test('단추에서 누른 카드의 글쇠와 Tab, 꾸밈 글쇠는 듣기를 끄지 않는다', async () => {
    const s = await asked();
    await s.came();
    s.ta().focus();
    hit('Tab', { shiftKey: true });
    const on = () => card()!.dataset.listening !== undefined;
    for (const [k, init] of [['Shift', { shiftKey: true }], ['Tab', {}], [' ', {}], ['ArrowRight', {}], ['Delete', {}]] as const) {
      hit(k, init);
      expect(on(), k).toBe(true);
    }
    expect(label()).toBe('AI 제안 2 / 3');
    hit('PageDown');
    expect(on()).toBe(false);
  });
});

describe('친 글이 가는 곳', () => {
  // [이어 친 글쇠, 친 글의 답이 온 뒤의 문서]
  test.each([
    ['Enter', '가 하나/네/Q나 하나/다 하나'],
    ['Backspace', '가 하나/Q나 하나/다 하나'],
    ['Delete', '가 하나/네Q 하나/다 하나'],
  ])('카드를 둔 채 종이에서 친 글이 아직 가는 중이면 이어 친 %s도 문서로 간다', async (k, want) => {
    const s = await asked();
    await s.came();
    s.pressBody(1);
    await read(s);
    expect([hears(), !!card()]).toEqual([false, true]);
    let go = () => {};
    s.jam(s.docId, new Promise<void>((r) => (go = r)));
    compose(s.ta(), '네');
    commit(s.ta(), '네');
    hit(k);
    type(s.ta(), 'Q');
    await s.flush(30);
    go();
    await s.calm();
    expect([s.text(), card(), document.activeElement, s.notice()]).toEqual([want, null, s.ta(), AI_TEXT.stale]);
  });

  // 반영의 답이 늦는 문서. [글을 치는 곳, 친 뒤의 문서와 막대]
  test.each([
    ['막대', '가 하나 (고침)', 'QW'],
    ['종이', '가 하나 (고침)QW', ''],
  ])('반영하는 동안 친 글은 %s 한곳에 모두 들어가고 초점도 거기 남는다', async (place, doc, inBar) => {
    const s = await asked(['가 하나']);
    await s.came();
    await read(s);
    expect([hears(), document.activeElement]).toEqual([true, bar()]);
    let go = () => {};
    s.jam(s.docId, new Promise<void>((r) => (go = r)));
    hit('Enter');
    expect(document.activeElement, '이어 치는 글은 반영한 뒤의 문서에 들어간다').toBe(s.ta());
    if (place === '막대') bar().focus();
    for (const c of 'QW') {
      if (place === '종이') type(s.ta(), c);
      else put(bar().value + c);
      await s.flush(20);
    }
    go();
    await s.calm();
    expect([s.text(), bar().value, document.activeElement, card()]).toEqual([doc, inBar, place === '막대' ? bar() : s.ta(), null]);
  });

  // 반영의 답이 늦는 문서에서 그사이 다시 친 글쇠. 카드가 아직 떠 있으니 거기 적힌 글쇠는 카드의 것이다.
  const again = async (paras?: string[]) => {
    const s = await asked(paras ?? ['가 하나']);
    await s.came();
    await read(s);
    let go = () => {};
    s.jam(s.docId, new Promise<void>((r) => (go = r)));
    expect(hears()).toBe(true);
    hit('Enter');
    await s.flush(30);
    expect([document.activeElement, !!card()]).toEqual([s.ta(), true]);
    const done = async () => {
      go();
      await s.calm();
      expect([card(), document.activeElement]).toEqual([null, s.ta()]);
    };
    return { ...s, done };
  };

  test('반영하는 동안 종이에 다시 친 카드의 글쇠는 문서를 고치지 않고, 글쇠 표시는 감춘다', async () => {
    const s = await again();
    const off = card()!.querySelector('.keycap')!.classList.contains('off');
    for (const [k, init] of [['Enter'], ['Enter', { repeat: true }], ['Backspace'], ['Delete'], ['Escape']] as [string, KeyboardEventInit?][]) {
      hit(k, init);
      await s.flush(5);
    }
    await s.done();
    expect([s.text(), s.notice(), off]).toEqual(['가 하나 (고침)', AI_TEXT.applied(1, 1), true]);
    // 반영한 뒤의 Enter는 여느 때처럼 문단을 나눈다.
    hit('Enter');
    await s.calm();
    expect(s.text()).toBe('가 하나 (고침)/');
  });

  test.each([
    ['글자', 'Q', '가 하나 (고침)Q/'],
    ['화살표', 'ArrowLeft', '가 하나 (고침/)'],
  ])('반영하는 동안 %s를 친 뒤의 Enter는 문서의 것이다', async (_, k, want) => {
    const s = await again();
    if (k === 'Q') type(s.ta(), k);
    else hit(k);
    hit('Enter');
    await s.done();
    expect(s.text()).toBe(want);
  });

  test('반영하는 동안 막대에서 친 Esc와 Enter도 버린다', async () => {
    const s = await again();
    bar().focus();
    for (const k of ['Escape', 'Enter']) hit(k);
    await s.flush(30);
    const up = !!card();
    s.ta().focus();
    await s.done();
    expect([s.text(), s.notice(), up]).toEqual(['가 하나 (고침)', AI_TEXT.applied(1, 1), true]);
  });

  describe('제안을 받은 Enter를 누른 채로 있다', () => {
    const repeat = async (s: TestApp, k = 'Enter') => {
      for (let i = 0; i < 3; i++) {
        hit(k, { repeat: true });
        await s.flush(5);
      }
    };
    /** `place`에서 Enter로 받고, 반영이 끝나 카드가 사라진 뒤까지 누르고 있다. */
    const held = async (place: string) => {
      const s = await asked(['가 하나']);
      await s.came();
      await read(s);
      if (place === '종이') s.ta().focus();
      if (place === '카드 단추') card()!.querySelector<HTMLElement>('button.ok')!.focus();
      hit('Enter');
      await repeat(s);
      await s.calm();
      expect([card(), document.activeElement]).toEqual([null, s.ta()]);
      await repeat(s);
      await s.calm();
      return s;
    };

    test.each(['막대', '종이', '카드 단추'])('%s: 뗄 때까지 되풀이는 문서에 들어가지 않고, 새로 누른 Enter는 문단을 나눈다', async (place) => {
      const s = await held(place);
      expect(s.text()).toBe('가 하나 (고침)');
      hit('Enter');
      await repeat(s);
      await s.calm();
      expect(s.text()).toBe('가 하나 (고침)////');
    });

    test('떼는 것을 못 봤어도 새로 누른 Enter부터는 듣는다', async () => {
      const s = await held('종이');
      hit('Shift', { shiftKey: true });
      await repeat(s);
      await s.calm();
      expect(s.text()).toBe('가 하나 (고침)');
      hit('Enter');
      await repeat(s);
      await s.calm();
      expect(s.text()).toBe('가 하나 (고침)////');
    });

    test('막대 명령의 Enter를 누른 채로 있어도 문단을 나누지 않는다', async () => {
      const s = await asked(['가 하나']);
      await s.say('/쪽 1');
      expect(document.activeElement).toBe(s.ta());
      await repeat(s);
      await s.calm();
      expect(s.text()).toBe(s.was);
    });
  });

  for (const place of ['막대', '종이']) {
    for (const how of ['Esc', '취소']) {
      test(`검사 카드를 띄워 둔 채 ${place}에서 ${how}로 제안을 닫으면 이어 친 글은 ${place}에 들어간다`, async () => {
        const s = await asked(['2026.10.1시행', '나 하나']);
        await s.say('/검사');
        const check = () => document.querySelector<HTMLElement>('[data-testid="check-card"]');
        expect(check()).not.toBeNull();
        s.pressBody(1);
        await s.calm();
        await s.came();
        if (place === '막대') bar().focus();
        hit('Enter');
        await s.calm();
        expect([hears(), check()]).toEqual([true, null]);
        const at = place === '막대' ? bar() : s.ta();
        if (how === 'Esc') hit('Escape');
        else {
          const no = card()!.querySelector<HTMLElement>('button.no')!;
          expect(no.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true })), '누름이 초점을 옮기지 않는다').toBe(false);
          no.click();
        }
        await s.calm();
        expect([card(), !!check(), document.activeElement]).toEqual([null, true, at]);
        if (place === '막대') return;
        type(s.ta(), 'Q');
        expect(hit(' ').defaultPrevented).toBe(false);
        type(s.ta(), ' ');
        hit('Enter');
        await s.calm();
        expect(s.text()).toBe('2026.10.1시행/Q /나 하나');
      });
    }
  }
});

describe('거두고 알린다', () => {
  const DOES: [string, (s: Awaited<ReturnType<typeof asked>>) => unknown][] = [
    ['Ctrl+B', (s) => key(s.ta(), 'b', { ctrlKey: true, code: 'KeyB' })],
    ['모두 바꾸기', async (s) => {
      bar().focus();
      put('"하나" "둘"');
      await vi.waitFor(() => expect(bar().closest('.bar')!.textContent).toContain('/ 3'), 5000);
      hit('Enter');
    }],
    ['글자 하나', (s) => type(s.ta(), 'Q')],
    // 핵심부의 번호가 오른 때 이미 쓸 수 없다. 화면이 산 것처럼 보이지 않게 한다.
    ['치다 지운 조합', (s) => (compose(s.ta(), 'ㅎ'), compose(s.ta(), '', false))],
  ];
  for (const [name, does] of DOES) {
    for (const came of [false, true]) {
      test(`${came ? '카드가 뜬' : '답을 기다리는'} 때의 ${name}`, async () => {
        const s = await asked();
        if (came) await s.came();
        const busy = () => bar().closest('.bar')!.getAttribute('aria-busy');
        expect([!!card(), busy()]).toEqual([came, String(!came)]);
        s.pressBody(2);
        if (name === 'Ctrl+B') key(s.ta(), 'End', { shiftKey: true });
        await s.calm();
        await does(s);
        await s.calm();
        expect([card(), busy()]).toEqual([null, 'false']);
        expect(s.notice()).toContain(came ? AI_TEXT.stale : AI_TEXT.staleAsk);
        // 그 일의 답도 함께 보인다.
        if (name === '모두 바꾸기') expect(s.notice()).toMatch(/3곳/);
        if (name !== '모두 바꾸기') expect(document.activeElement).toBe(s.ta());
        // 늦게 온 답은 뜨지 않는다.
        await s.came();
        expect(card()).toBeNull();
      });
    }
  }
});

test.each(['/검사', '/메모', '/요약', '/녹음목록'])('제안 카드가 떠 있을 때 막대에 친 %s: 까닭을 말하고 막대의 글을 남긴다', async (cmd) => {
  const s = await asked(['2026.10.1시행']);
  s.fake.docMemos = async () => ({ docId: s.docId, revision: 0, total: 1, memos: [{ author: '', text: '메모', quote: '', start: null, end: null, page: null, number: 1 }] });
  s.fake.recList = async () => [{ recId: 'r1', docId: s.docId, ms: 1000, hasTranscript: true }] as never;
  await s.came();
  await s.say(cmd);
  expect([s.notice(), bar().value, document.activeElement, label()]).toEqual([REC_TEXT.listBlocked, cmd, bar(), 'AI 제안']);
  expect(s.fake.calls.map((c) => c.name)).not.toContain('ai_summarize');
  // 제안을 치운 뒤 다시 치면 된다.
  hit('Escape');
  await s.calm();
  await s.say('');
  await s.say(cmd);
  expect(document.querySelector('[data-testid$="-card"], [data-testid="rec-list"]')).not.toBeNull();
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
  // 답이 온 뒤 탭을 눌러 돌아오면 카드가 듣는다.
  await s.came();
  expect(card()).toBeNull();
  // 살짝 두드린 누름은 누르자마자 떼어진다: 앞의 것을 닫으려고 누른 것이 아니다.
  const tab = [...document.querySelectorAll<HTMLElement>('[role="tab"]')].find((t) => t.textContent?.includes('다.hwp'))!;
  tab.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, cancelable: true }));
  s.go('다.hwp');
  await s.calm();
  expect(hears()).toBe(true);
});

describe('종이 보기 안의 다른 단추', () => {
  const inside = () => [...document.querySelectorAll<HTMLElement>('.scroller:not(.hidden) :is(button, [tabindex], a[href], input, select)')];

  test.each([['카드가 뜬 뒤에 갔다', true], ['가 있는 동안 카드가 떴다', false]])('겹친 종이 단추에 %s: 그 단추의 Enter는 제안을 받지 않는다', async (_, first) => {
    const s = await asked(['가 하나'], { kept: true });
    if (first) await s.came();
    const stack = inside().find((e) => e.closest('.fan-page'))!;
    stack.focus();
    if (!first) await s.came();
    await read(s);
    const lit = card()!.dataset.listening !== undefined;
    hit('Enter');
    await s.calm();
    expect([s.text(), !!document.querySelector('[role="listbox"]'), lit]).toEqual([s.was, true, false]);
  });

  test('모두 보기에는 초점을 받을 다른 것이 없다', async () => {
    const s = await asked(['가 하나'], { kept: true });
    await s.came();
    s.ta().focus();
    for (let i = 0; i < 60 && !document.querySelector('.scroller[data-view-mode="grid"]'); i++) {
      s.view().dispatchEvent(new WheelEvent('wheel', { ctrlKey: true, deltaY: 100, bubbles: true, cancelable: true }));
      await s.flush();
    }
    await s.calm();
    expect(inside().map((e) => e.outerHTML.slice(0, 200))).toEqual([]);
  });
});
