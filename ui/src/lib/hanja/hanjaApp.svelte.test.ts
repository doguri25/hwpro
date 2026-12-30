// 한자 바꾸기를 앱 전체로 본다(가짜 뒷단): F9와 `/한자`로 목록이 뜨고, 고르면 그 낱말만 한 번에 바뀌고, 못 바꾸면 까닭을 말한다.
import { beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { DocId } from '../protocol';
import { key, tabApps, type } from '../view/tabFixture';
import { HANJA_TEXT } from './hanjaText';

vi.setConfig({ testTimeout: 30_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

beforeEach(() => localStorage.clear());

const { setup } = tabApps();
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const rows = () => [...document.querySelectorAll('[role="listbox"] [role="option"]')].map((o) => o.textContent!.replace(/\s+/g, ' ').trim());

/** 종이에 칠한 낱말의 네모 수. */
const marks = () => document.querySelectorAll('[data-testid="ai-mark"]').length;

async function open(paras: string[], file = '다.hwpx') {
  let docId = '' as DocId;
  const s = await setup({ edit: 0, ask: 0 }, async (fake) => {
    docId = fake.addEditable(file, paras).docId;
  });
  s.go(file);
  await s.calm();
  const caret = async (para: number, at: number, len = 0) => {
    s.pressBody(para);
    await s.calm();
    s.ta().focus();
    for (let i = 0; i < at; i++) key(s.ta(), 'ArrowRight');
    for (let i = 0; i < len; i++) key(s.ta(), 'ArrowRight', { shiftKey: true });
    await s.calm();
  };
  const say = async (text: string) => {
    bar().focus();
    bar().dispatchEvent(new InputEvent('beforeinput', { bubbles: true, cancelable: true }));
    bar().value = text;
    bar().dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    await s.calm();
  };
  const hit = async (k: string, init: KeyboardEventInit = {}) => {
    key(document.activeElement as HTMLElement, k, init);
    await s.calm();
  };
  const paper = () => s.fake.textOf(docId);
  return { ...s, docId, caret, say, hit, paper };
}

describe('F9', () => {
  test('커서 앞 낱말의 한자를 고르면 그 낱말만 바뀌고, 이어 치면 그 뒤에 들어가고, 한 번에 되돌린다', async () => {
    const s = await open(['우리 학교는 안전', '둘째']);
    await s.caret(0, 6);
    await s.hit('F9');
    await vi.waitFor(() => expect(rows()[0]).toMatch(/^學校/));
    expect(document.activeElement).toBe(bar());
    await s.hit('Enter');
    expect((await s.paper())[0]).toBe('우리 學校는 안전');
    expect([bar().value, document.activeElement]).toEqual(['', s.ta()]);
    type(s.ta(), '급');
    await s.calm();
    expect((await s.paper())[0]).toBe('우리 學校급는 안전');
    await s.hit('z', { ctrlKey: true, code: 'KeyZ' });
    await s.hit('z', { ctrlKey: true, code: 'KeyZ' });
    expect((await s.paper())[0]).toBe('우리 학교는 안전');
  });

  test.each(['HanjaMode', 'F9', '/한자', '/한자 배울'])('%s(으)로 띄우고 Esc 한 번이면 문서로 돌아간다. 이어 치면 낱말은 그대로이고 커서 자리에 들어간다', async (how) => {
    const s = await open(['우리 학교']);
    await s.caret(0, 5);
    if (how.startsWith('/')) await s.say(how);
    else await s.hit(how);
    await vi.waitFor(() => expect(rows().length).toBeGreaterThan(0));
    await vi.waitFor(() => expect(marks()).toBe(1));
    await s.hit('Escape');
    expect([bar().value, rows(), marks(), document.activeElement]).toEqual(['', [], 0, s.ta()]);
    type(s.ta(), '는');
    await s.calm();
    expect(await s.paper()).toEqual(['우리 학교는']);
    await s.hit('Backspace');
    expect(await s.paper()).toEqual(['우리 학교']);
  });

  test('조합 중의 Esc는 조합만 거두고 목록은 그대로다', async () => {
    const s = await open(['우리 학교']);
    await s.caret(0, 5);
    await s.hit('F9');
    await vi.waitFor(() => expect(rows().length).toBeGreaterThan(0));
    await s.hit('Escape', { isComposing: true });
    expect([bar().value, rows().length > 0, document.activeElement]).toEqual(['/한자 ', true, bar()]);
  });

  test('막대에 /한자가 남아 있어도 다른 낱말에서 누르면 그 낱말을 새로 찾는다', async () => {
    const s = await open(['학교', '안전', 'abc']);
    await s.caret(0, 2);
    await s.hit('F9');
    await vi.waitFor(() => expect(rows()[0]).toMatch(/^學校/));
    await s.caret(1, 2);
    await s.hit('F9');
    await vi.waitFor(() => expect(rows()[0]).toMatch(/^安全/));
    await s.hit('Enter');
    expect(await s.paper()).toEqual(['학교', '安全', 'abc']);
    // 바꿀 것이 없는 자리에서 눌렀다가 까닭대로 낱말 뒤에서 다시 눌러도 된다.
    await s.caret(2, 3);
    await s.hit('F9');
    await vi.waitFor(async () => {
      await s.hit('Enter');
      expect(s.notice()).toBe(HANJA_TEXT.none('abc'));
    });
    await s.caret(0, 2);
    await s.hit('F9');
    await vi.waitFor(() => expect(rows()[0]).toMatch(/^學校/));
  });

  test('목록을 둔 채 다른 낱말을 누르고 막대로 돌아오면 그 낱말의 한자가 뜬다', async () => {
    const s = await open(['학교', '안전']);
    await s.caret(0, 2);
    await s.hit('F9');
    await vi.waitFor(() => expect(rows()[0]).toMatch(/^學校/));
    await s.caret(1, 2);
    bar().focus();
    await s.calm();
    await vi.waitFor(() => expect(rows()[0]).toMatch(/^安全/));
  });

  test('찾는 중에 Enter를 눌러도 찾고 나서 까닭을 말한다', async () => {
    const s = await open(['abc']);
    await s.caret(0, 3);
    key(s.ta(), 'F9');
    flushSync();
    key(bar(), 'Enter');
    await s.calm();
    await vi.waitFor(() => expect(s.notice()).toBe(HANJA_TEXT.none('abc')));
  });
});

describe('/한자', () => {
  test('고른 글을 뜻으로 걸러 괄호 꼴로 넣고, 다음에는 그 꼴이 앞에 온다', async () => {
    const s = await open(['가격 조사', '학교']);
    await s.caret(0, 0, 2);
    await s.say('/한자 괄호 값');
    await vi.waitFor(() => expect(rows()[0]).toMatch(/^가격\(價格\)/));
    await s.hit('Enter');
    expect((await s.paper())[0]).toBe('가격(價格) 조사');
    await s.caret(1, 2);
    await s.say('/한자');
    await vi.waitFor(() => expect(rows()[0]).toMatch(/^학교\(學校\)/));
  });

  test('한자에서 하면 한글로 바꾼다', async () => {
    const s = await open(['學校 소식']);
    await s.caret(0, 1);
    await s.say('/한자');
    await vi.waitFor(() => expect(rows()).toHaveLength(1));
    await s.hit('Enter');
    expect(await s.paper()).toEqual(['학교 소식']);
  });

  test('바꿀 것이 없으면 까닭을 말하고 문서는 그대로다', async () => {
    const s = await open(['abc', '둘째 학교']);
    await s.caret(0, 3);
    await s.say('/한자');
    await vi.waitFor(async () => {
      await s.hit('Enter');
      expect(s.notice()).toBe(HANJA_TEXT.none('abc'));
    });
    await s.say('');
    await s.caret(0, 0, 6);
    await s.say('/한자');
    await vi.waitFor(async () => {
      await s.hit('Enter');
      expect(s.notice()).toBe(HANJA_TEXT.many);
    });
    expect(await s.paper()).toEqual(['abc', '둘째 학교']);
  });
});
