// 메모 달기를 앱 전체로 본다(가짜 뒷단): 적은 글은 Esc·달기 성공·문서 닫기로만 사라지고, 카드에 적힌 글과 다른 글에는 달지 않고,
// 달지 못했으면 초점도 글도 제자리다.
import { describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { DocId, EditCmd } from '../protocol';
import { key, tabApps, type } from '../view/tabFixture';
import { MEMO_TEXT } from './memoText';

vi.setConfig({ testTimeout: 30_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const KEPT = '적던 메모는 남아 있습니다. 글을 고르고 /메모를 치면 이어 적습니다.';
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const field = () => document.querySelector<HTMLTextAreaElement>('[data-testid="memo-card"] textarea');
const quoted = () => document.querySelector('[data-testid="memo-card"] .target')?.textContent;

async function open(paras = ['수신 담당', '예산 삼억 기한 내일', '끝 문단'], file = '다.hwpx', delay = { edit: 0, ask: 0 }) {
  let docId = '' as DocId;
  const s = await setup(delay, async (fake) => void (docId = fake.addEditable(file, paras).docId));
  s.go(file);
  await s.calm();
  /** 본문 `para`의 `from`부터 `len` 글자를 고른다. */
  const select = async (para: number, from: number, len: number) => {
    s.pressBody(para);
    await s.calm();
    s.ta().focus();
    for (let i = 0; i < from; i++) key(s.ta(), 'ArrowRight');
    for (let i = 0; i < len; i++) key(s.ta(), 'ArrowRight', { shiftKey: true });
    await s.calm();
  };
  /** 막대에 적고 Enter. 기다리지 않는다. */
  const send = (text: string) => {
    bar().focus();
    bar().dispatchEvent(new InputEvent('beforeinput', { bubbles: true, cancelable: true }));
    bar().value = text;
    bar().dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    key(bar(), 'Enter');
  };
  const run = async (text: string) => {
    send(text);
    await s.calm();
  };
  /** 지금 초점이 있는 곳에 글쇠를 친다. */
  const hit = async (k: string, init: KeyboardEventInit = {}) => {
    key(document.activeElement as HTMLElement, k, init);
    await s.calm();
  };
  const write = async (text: string) => {
    const f = field()!;
    f.value = text;
    f.dispatchEvent(new Event('input', { bubbles: true }));
    await s.calm();
  };
  const enterCard = async () => {
    field()!.focus();
    await hit('Enter');
  };
  const memos = async () => (await s.fake.docMemos(docId)).memos.map((m) => [m.quote, m.text]);
  const cmds = () => s.fake.calls.filter((c) => c.name === 'doc_edit').flatMap((c) => (c.args as { cmds: EditCmd[] }).cmds.map((x) => x.kind));
  return { ...s, docId, select, send, run, hit, write, enterCard, memos, cmds };
}

describe('초점', () => {
  test('막대에서 달지 못하면 초점이 막대에 남는다', async () => {
    const s = await open();
    s.pressBody(0);
    await s.calm();
    s.ta().focus();
    key(s.ta(), 'a', { ctrlKey: true, code: 'KeyA' });
    await s.calm();
    await s.run('/메모 근거');
    expect(s.notice()).toBe(MEMO_TEXT.added.many);
    expect([document.activeElement, bar().value]).toEqual([bar(), '/메모 근거']);
  });

  test('카드에서 달지 못하면 초점이 글 칸에 남는다', async () => {
    const s = await open();
    await s.select(1, 3, 2);
    await s.run('/메모');
    await s.write('가'.repeat(4001));
    await s.enterCard();
    expect(s.notice()).toBe(MEMO_TEXT.added.long);
    expect(document.activeElement).toBe(field());
  });

  test('달리는 동안 막대에 새로 친 글과 초점은 그대로다', async () => {
    const s = await open(undefined, undefined, { edit: 300, ask: 0 });
    await s.select(1, 3, 2);
    s.send('/메모 근거');
    await s.flush(100);
    bar().value = '/메모 두 번';
    bar().dispatchEvent(new Event('input', { bubbles: true }));
    await s.flush(500);
    await s.calm();
    expect(await s.memos()).toEqual([['삼억', '근거']]);
    expect([document.activeElement, bar().value]).toEqual([bar(), '/메모 두 번']);
  });

  test.each([
    ['달았으면 말하지 않고', undefined, ''],
    ['못 달았으면 문서 이름과 함께 말하고', 'PART_LOCKED', `다.hwpx: ${MEMO_TEXT.added.locked}`],
  ] as const)('그사이 다른 탭으로 갔고 %s', async (_, code, said) => {
    const s = await open(undefined, undefined, { edit: 300, ask: 0 });
    await s.select(1, 3, 2);
    if (code) s.fake.rejectNextEdit(code);
    s.send('/메모 근거');
    await s.flush(100);
    s.go('나.hwp');
    await s.flush(600);
    await s.calm();
    expect(s.notice()).toBe(said);
  });

  test.each(['/메모 근거', '/굵게'])('`%s`의 Enter를 바로 또 눌러도 고른 글은 그대로다', async (command) => {
    const s = await open();
    await s.select(1, 3, 2);
    s.send(command);
    await s.flush(60);
    await s.hit('Enter');
    expect(s.cmds()).not.toContain('DeleteRange');
    // 잠시 뒤의 Enter는 사람이 고른 글을 바꾸려는 것이다.
    await s.flush(600);
    await s.hit('Enter');
    expect(s.cmds()).toContain('DeleteRange');
  });

  test('떠 있는 달기 카드에서 다시 `/메모`를 치면 초점이 글 칸에 온다', async () => {
    const s = await open();
    await s.select(1, 3, 2);
    await s.run('/메모');
    await s.select(2, 0, 1);
    await s.run('/메모');
    expect(quoted()).toBe('끝');
    expect(document.activeElement).toBe(field());
  });
});

describe('어디에 다는가', () => {
  test('커서를 놓은 적이 없으면 첫 낱말에 달지 않는다', async () => {
    const s = await open();
    await s.select(1, 3, 2);
    s.go('나.hwp');
    await s.calm();
    s.go('다.hwpx');
    await s.calm();
    await s.run('/메모 근거');
    expect(s.notice()).toBe(MEMO_TEXT.added.pick);
    expect(await s.memos()).toEqual([]);
  });

  async function card(delay?: { edit: number; ask: number }) {
    const s = await open(undefined, undefined, delay);
    await s.select(1, 6, 2);
    await s.run('/메모');
    await s.write('근거');
    return s;
  }

  test('카드를 띄운 뒤 다른 글을 골라 굵게 해도 카드의 글에 단다', async () => {
    const s = await card();
    await s.select(1, 3, 2);
    await s.hit('b', { ctrlKey: true, code: 'KeyB' });
    await s.enterCard();
    expect(await s.memos()).toEqual([['기한', '근거']]);
  });

  test('앞쪽에 친 글의 답이 오기 전에 Enter를 눌러도 카드의 글에 단다', async () => {
    const s = await card({ edit: 200, ask: 0 });
    s.pressBody(1);
    await s.flush(20);
    s.ta().focus();
    type(s.ta(), '새');
    await s.flush(20);
    field()!.focus();
    key(field()!, 'Enter');
    await s.flush(700);
    await s.calm();
    expect(await s.memos()).toEqual([['기한', '근거']]);
  });

  test('카드의 글이 바뀌었으면 새 글을 보이고 다음 Enter에 단다', async () => {
    const s = await card();
    await s.select(1, 6, 0);
    await s.hit('Delete');
    await s.select(2, 0, 1);
    await s.enterCard();
    expect(await s.memos()).toEqual([]);
    expect([quoted(), s.notice()]).toEqual(['끝', '고른 글이 바뀌었습니다. 맞으면 Enter를 한 번 더 누르세요.']);
    await s.enterCard();
    expect(await s.memos()).toEqual([['끝', '근거']]);
  });

  test('자리를 잃어도 지금 고른 글이 카드의 글과 같으면 단다. 고른 글이 없으면 고르라고 한다', async () => {
    const s = await card();
    s.pressBody(1);
    await s.calm();
    s.ta().focus();
    type(s.ta(), '새');
    await s.calm();
    await s.hit('z', { ctrlKey: true, code: 'KeyZ' });
    s.pressBody(2);
    await s.calm();
    await s.enterCard();
    // 되돌리기 뒤에는 자리를 셈하지 못할 수 있다. 달았다면 카드의 글이고, 아니면 고르라고 한다.
    expect([await s.memos(), s.notice()]).toEqual([[], MEMO_TEXT.added.pick]);
    await s.select(1, 6, 2);
    await s.enterCard();
    expect(await s.memos()).toEqual([['기한', '근거']]);
  });
});

describe('적던 글', () => {
  async function typed() {
    const s = await open();
    await s.select(1, 3, 2);
    await s.run('/메모');
    await s.write('길게 적은 글');
    return s;
  }
  const reopen = async (s: Awaited<ReturnType<typeof typed>>) => {
    await s.select(2, 0, 1);
    await s.run('/메모');
    return field()?.value;
  };

  test('고른 글 없이 `/메모`를 쳐도 남고, 남았다고 알린다', async () => {
    const s = await typed();
    s.pressBody(0);
    await s.calm();
    await s.run('/메모');
    expect(field()).toBeNull();
    expect(s.notice()).toBe(KEPT);
    expect(await reopen(s)).toBe('길게 적은 글');
    expect(quoted()).toBe('끝');
  });

  test('탭을 다녀와도 남는다', async () => {
    const s = await typed();
    s.go('나.hwp');
    await s.calm();
    s.go('다.hwpx');
    await s.calm();
    expect(await reopen(s)).toBe('길게 적은 글');
  });

  test('Esc는 버린다', async () => {
    const s = await typed();
    field()!.focus();
    await s.hit('Escape');
    expect(await reopen(s)).toBe('');
  });
});

test('워드에서 붙인 줄 바꿈과 보이지 않는 글자는 걸러 단다', async () => {
  const s = await open();
  await s.select(1, 3, 2);
  await s.run('/메모');
  await s.write('첫 줄\u000b둘째\u0001\uFFFC 줄');
  await s.enterCard();
  expect(await s.memos()).toEqual([['삼억', '첫 줄\n둘째 줄']]);
});

describe('달 수 없는 까닭', () => {
  test('hwp에서 고르고 `/메모`를 치면 형식 때문이라고 한다', async () => {
    const s = await open(['가나 다라'], '다.hwp');
    await s.select(0, 0, 2);
    await s.run('/메모');
    expect(s.notice()).toBe(MEMO_TEXT.added.format);
  });

  test('메모를 되돌린 뒤에도 여러 문단이라고 한다', async () => {
    const s = await open();
    await s.select(1, 3, 2);
    await s.run('/메모 근거');
    await s.hit('z', { ctrlKey: true, code: 'KeyZ' });
    s.pressBody(0);
    await s.calm();
    s.ta().focus();
    key(s.ta(), 'a', { ctrlKey: true, code: 'KeyA' });
    await s.calm();
    await s.run('/메모');
    expect(s.notice()).toBe(MEMO_TEXT.added.many);
  });

  test.each(['다.md', '다.odt'])('%s의 `/메모 글`은 서식 말이 아니라 형식 말을 한다', async (file) => {
    const s = await open(['가나 다라'], file);
    await s.select(0, 0, 2);
    await s.run('/메모 글');
    expect(s.notice()).toBe(MEMO_TEXT.added.format);
  });
});
