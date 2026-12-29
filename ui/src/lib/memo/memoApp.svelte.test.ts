// 메모 달기를 앱 전체로 본다(가짜 뒷단): 적은 글은 Esc·달기 성공·문서 닫기로만 사라지고, 카드에 적힌 글과 다른 글에는 달지 않고,
// 달지 못했으면 초점도 글도 제자리다.
import { describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { FakeBackend } from '../backend.fake';
import type { DocId, EditCmd } from '../protocol';
import { key, tabApps, type } from '../view/tabFixture';
import { MemoSession } from './memoSession.svelte';
import { MEMO_TEXT } from './memoText';

vi.setConfig({ testTimeout: 30_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const KEPT = '적던 메모는 남아 있습니다. 글을 고르고 /메모를 치면 이어 적습니다.';
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const field = () => document.querySelector<HTMLTextAreaElement>('[data-testid="memo-card"] textarea');
const quoted = () => document.querySelector('[data-testid="memo-card"] .target')?.textContent;

async function open(
  paras = ['수신 담당', '예산 삼억 기한 내일', '끝 문단'],
  file = '다.hwpx',
  delay = { edit: 0, ask: 0 },
  more?: (fake: FakeBackend, docId: DocId) => Promise<void>,
) {
  let docId = '' as DocId;
  const s = await setup(delay, async (fake) => {
    docId = fake.addEditable(file, paras).docId;
    await more?.(fake, docId);
  });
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
    // 곧바로 온 Enter는 새 글을 보기 전의 것이다.
    await s.enterCard();
    expect(await s.memos()).toEqual([]);
    await s.flush(600);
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
  test('링크에 반만 걸친 글이면 까닭을 말한다(hwp)', async () => {
    const s = await open(['가나 다라'], '다.hwp');
    const state = s.fake.docFormat.bind(s.fake);
    s.fake.docFormat = async (...args) => ({ ...(await state(...args)), noMemo: 'crossed' });
    await s.select(0, 0, 2);
    await s.run('/메모');
    expect([s.notice(), field()]).toEqual([MEMO_TEXT.added.crossed, null]);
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

describe('보기 전에 온 Enter', () => {
  async function restored() {
    const s = await open();
    await s.select(1, 3, 2);
    await s.run('/메모');
    await s.write('아직 덜 쓴 긴 글');
    s.pressBody(0);
    await s.calm();
    await s.run('/메모');
    await s.select(2, 0, 1);
    s.send('/메모');
    await s.flush(120);
    return s;
  }

  test('되살린 글의 카드에 곧바로 온 Enter 하나는 달지 않는다. 다음 Enter는 단다', async () => {
    const s = await restored();
    await s.hit('Enter');
    expect([await s.memos(), field()!.value]).toEqual([[], '아직 덜 쓴 긴 글']);
    await s.hit('Enter');
    expect(await s.memos()).toEqual([['끝', '아직 덜 쓴 긴 글']]);
  });

  test('글을 고친 뒤의 Enter는 바로 단다', async () => {
    const s = await restored();
    key(field()!, 'End');
    await s.write('다 쓴 글');
    await s.enterCard();
    expect(await s.memos()).toEqual([['끝', '다 쓴 글']]);
  });
});

describe('달리는 동안', () => {
  async function pending() {
    const s = await open(undefined, undefined, { edit: 250, ask: 0 });
    await s.select(1, 3, 2);
    await s.run('/메모');
    await s.write('근거 확인');
    field()!.focus();
    key(field()!, 'Enter');
    await s.flush(80);
    return s;
  }
  const done = async (s: Awaited<ReturnType<typeof open>>) => {
    await s.flush(500);
    await s.calm();
  };

  test('카드에 이어 친 글은 카드에 남는다', async () => {
    const s = await pending();
    await s.write('근거 확인 둘째 줄');
    await done(s);
    expect(await s.memos()).toEqual([['삼억', '근거 확인']]);
    expect([field()?.value, document.activeElement]).toEqual(['근거 확인 둘째 줄', field()]);
  });

  test('이어 치고 탭을 옮겨도 다시 열면 있다', async () => {
    const s = await pending();
    await s.write('근거 확인 둘째 줄');
    s.go('나.hwp');
    await done(s);
    s.go('다.hwpx');
    await s.calm();
    await s.select(2, 0, 1);
    await s.run('/메모');
    expect(field()?.value).toBe('근거 확인 둘째 줄');
  });

  test('`/메모 글`의 Enter를 한 번 더 눌러도 끝나면 종이로 간다', async () => {
    const s = await open(undefined, undefined, { edit: 250, ask: 0 });
    await s.select(1, 3, 2);
    s.send('/메모 근거');
    await s.flush(120);
    key(bar(), 'Enter');
    await done(s);
    expect(await s.memos()).toEqual([['삼억', '근거']]);
    expect([document.activeElement, bar().value]).toEqual([s.ta(), '']);
  });

  test('다른 문서의 카드에서 누른 Enter도 단다', async () => {
    let other = '' as DocId;
    const s = await open(undefined, undefined, { edit: 1200, ask: 0 }, async (fake) => void (other = fake.addEditable('라.hwpx', ['하나 둘']).docId));
    await s.select(1, 3, 2);
    await s.run('/메모');
    await s.write('앞 문서');
    field()!.focus();
    key(field()!, 'Enter');
    await s.flush(50);
    s.go('라.hwpx');
    await s.calm();
    await s.select(0, 0, 2);
    await s.run('/메모');
    await s.write('뒤 문서');
    field()!.focus();
    key(field()!, 'Enter');
    await s.flush(2600);
    await s.calm();
    expect((await s.fake.docMemos(other)).memos.map((m) => m.text)).toEqual(['뒤 문서']);
  });
});

describe('삼킨 Enter와 Esc', () => {
  test.each(['/메모 근거', '/굵게'])('`%s` 뒤의 둘째 Enter를 누르고 있어도 고른 글은 그대로다', async (command) => {
    const s = await open();
    await s.select(1, 3, 2);
    s.send(command);
    await s.flush(60);
    await s.hit('Enter');
    for (let i = 0; i < 3; i++) await s.hit('Enter', { repeat: true });
    expect(s.cmds().filter((c) => c === 'DeleteRange' || c === 'SplitParagraph')).toEqual([]);
  });

  test('명령이 실패한 뒤 Esc로 돌아와 누른 Enter는 듣는다', async () => {
    const s = await open();
    await s.select(1, 3, 2);
    await s.run(`/메모 ${'가'.repeat(4001)}`);
    expect(s.notice()).toBe(MEMO_TEXT.added.long);
    await s.hit('Escape');
    expect(document.activeElement).toBe(s.ta());
    await s.hit('Enter');
    expect(s.cmds()).toContain('DeleteRange');
  });
});

describe('카드의 자리는 커서가 어디 있든 된다', () => {
  async function card(more?: (fake: FakeBackend, docId: DocId) => Promise<void>) {
    const s = await open(undefined, undefined, undefined, more);
    await s.select(1, 3, 2);
    await s.run('/메모');
    await s.write('근거');
    return s;
  }

  test.each(['/각주', '/머리말'])('`%s`에 들어가 있어도 단다', async (command) => {
    const s = await card();
    s.pressBody(2);
    await s.calm();
    await s.run(command);
    expect(document.activeElement).toBe(s.ta());
    type(s.ta(), '글');
    await s.calm();
    await s.enterCard();
    expect(await s.memos()).toEqual([['삼억', '근거']]);
  });

  test('그림을 골라 두고도 단다', async () => {
    let spot = { x: 0, y: 0 };
    const s = await card(async (fake, id) => {
      const png = new Uint8Array(33);
      png.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
      new DataView(png.buffer).setUint32(16, 100);
      new DataView(png.buffer).setUint32(20, 60);
      const info = await fake.picPut(id, png);
      await fake.docEdit(id, [{ kind: 'InsertPicture', at: { section: 0, para: 2, offset: 1, cell: [] }, name: info.name, width: null, height: null, placement: 'front' }]);
      spot = (await fake.docPictures(id, [0])).pages[0].pictures[0];
    });
    s.press(spot.x + 10, spot.y + 10);
    await s.calm();
    expect(document.querySelector('[data-testid="pic-frame"]')).not.toBeNull();
    await s.enterCard();
    expect(await s.memos()).toEqual([['삼억', '근거']]);
  });
});

test('문서를 닫으면 그 문서에 적던 글을 버린다', async () => {
  const drop = vi.spyOn(MemoSession.prototype, 'drop');
  const s = await open();
  await s.select(1, 3, 2);
  await s.run('/메모');
  await s.write('적던 글');
  s.ta().focus();
  await s.hit('w', { ctrlKey: true, code: 'KeyW' });
  await s.flush(100);
  await s.calm();
  expect(drop).toHaveBeenCalledWith(s.docId);
  expect((drop.mock.contexts[0] as MemoSession).hasKept(s.docId)).toBe(false);
});

test('`/검사`로 카드가 바뀌면 적던 메모가 남았다고 알린다', async () => {
  const s = await open(['수신 담당', '예산 삼억 기한 내일', '첨부 문단']);
  await s.select(1, 3, 2);
  await s.run('/메모');
  await s.write('적던 글');
  await s.run('/검사');
  expect(field()).toBeNull();
  expect(s.notice()).toBe(KEPT);
});

test('가짜 뒷단의 메모 달기 답은 핵심부처럼 커서를 두라고 한다', async () => {
  const s = await open();
  const at = (offset: number) => ({ section: 0, para: 1, offset, cell: [] });
  const r = await s.fake.docEdit(s.docId, [{ kind: 'AddMemo', start: at(0), end: at(2), text: '글' }]);
  expect(r.keepCaret).toBe(true);
});

test('목록에서 고치고 지우고 되돌린다', async () => {
  const s = await open(undefined, '라.hwp');
  await s.select(1, 3, 2);
  await s.run('/메모 근거');
  expect(await s.memos()).toEqual([['삼억', '근거']]);
  await s.run('/메모');
  // 이미 메모가 달린 글이라 목록이 뜬다.
  const list = () => document.querySelector('[data-testid="memo-card"] [role="listbox"]');
  expect(document.activeElement).toBe(list());
  await s.hit('F2');
  expect([document.activeElement, field()!.value]).toEqual([field(), '근거']);
  await s.write('근거 자료');
  await s.hit('Enter');
  expect([await s.memos(), s.notice()]).toEqual([[['삼억', '근거 자료']], MEMO_TEXT.edited]);
  expect(document.activeElement).toBe(list());
  await s.hit('Delete');
  expect([await s.memos(), s.notice(), list()]).toEqual([[], MEMO_TEXT.dropped, null]);
  // 카드가 닫히면 초점은 종이에 있어 Ctrl+Z가 듣는다.
  await s.hit('z', { ctrlKey: true, code: 'KeyZ' });
  expect(await s.memos()).toEqual([['삼억', '근거 자료']]);
  expect(s.cmds()).toEqual(['AddMemo', 'SetMemo', 'DropMemo']);
});
