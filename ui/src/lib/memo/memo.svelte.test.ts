import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import FeatureLayer from '../features/FeatureLayer.svelte';
import type { EditCmd, Memo, SelRect, TextPos } from '../protocol';
import { MemoSession, type MemoChange } from './memoSession.svelte';
import { MEMO_TEXT } from './memoText';

const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const memo = (text: string, start: TextPos | null, n = 2, more: Partial<Memo> = {}): Memo => ({
  author: '', text, quote: start ? '글월' : '', start, end: start && { ...start, offset: start.offset + n }, page: start ? 0 : null, number: 1, ...more,
});
const MEMOS = [memo('첫 메모', at(0, 1), 2, { author: '홍길동' }), memo('둘째\n줄', at(2, 0), 0, { quote: '', number: 2 }), memo('갈 수 없음', null, 0, { number: 3, noEdit: 'place', noDrop: 'place' })];

let dead: (() => void)[] = [];
afterEach(() => {
  dead.forEach((f) => f());
  dead = [];
  vi.useRealTimers();
});

function setup(memos: Memo[] = MEMOS) {
  const backend = new FakeBackend();
  const { docId } = backend.addEditable('a.hwp', ['가나다라', '마바사', '아자차']);
  backend.setMemos(docId, memos);
  const said: string[] = [];
  const revealed: SelRect[][] = [];
  const carets: TextPos[] = [];
  /** 고치기의 답을 미리 정한다. 비었으면 가짜 뒷단이 고친다. */
  const answers: MemoChange[] = [];
  const change = async (id: string, m: Memo, text: string | null): Promise<MemoChange> => {
    const answer = answers.shift();
    if (answer) return answer;
    const at = { at: m.start!, number: m.number };
    await backend.docEdit(id, [text === null ? { kind: 'DropMemo', ...at } : { kind: 'SetMemo', ...at, text }]);
    return 'changed';
  };
  const undo = vi.fn();
  const session = new MemoSession(backend, {
    say: (m) => said.push(m),
    hint: (m) => said.push(m),
    settle: async () => {},
    reveal: (r) => revealed.push(r),
    caretAt: (p) => carets.push(p),
    add: async () => 'added', change, undo, target: async () => null, viewing: () => true, missed: () => {},
  });
  const cmds = () => backend.calls.filter((c) => c.name === 'doc_edit').flatMap((c) => (c.args as { cmds: EditCmd[] }).cmds);
  return { backend, docId, session, said, revealed, carets, answers, undo, cmds };
}

const asked = (b: FakeBackend) => b.calls.filter((c) => c.name === 'doc_memos').length;

describe('메모 세션', () => {
  test('메모가 든 문서는 열 때 한 번만 몇 개인지 알리고, 없으면 말하지 않는다', async () => {
    const { backend, docId, session, said } = setup();
    await session.tell(docId);
    await session.tell(docId);
    expect(said).toEqual(['메모 3개가 있습니다. /메모로 봅니다.']);
    expect(asked(backend)).toBe(1);
    expect(session.counts).toEqual({ [docId]: 3 });
    const none = setup([]);
    await none.session.tell(none.docId);
    expect(none.said).toEqual([]);
  });

  test('다른 문서의 목록을 띄운 채여도 안내를 버리지 않고, 목록을 연 문서의 안내는 거둔다', async () => {
    const { backend, docId, session, said } = setup();
    const other = backend.addEditable('b.hwp', ['가']).docId;
    backend.setMemos(other, [MEMOS[0]]);
    const pending = session.tell(other);
    await session.open(docId);
    await pending;
    expect(said).toEqual([MEMO_TEXT.opened(1)]);
    const gone: string[] = [];
    const s = new MemoSession(backend, { say: () => {}, hint: () => {}, unhint: (d) => gone.push(d), settle: async () => {}, reveal: () => {}, caretAt: () => {}, add: async () => 'added', change: async () => 'changed', undo: () => {}, target: async () => null, viewing: () => true, missed: () => {} });
    await s.open(docId);
    expect(gone).toEqual([docId]);
  });

  test('목록을 열면 첫 메모의 자리를 보이고, 옮기면 따라간다. 걸린 글이 없으면 커서 자리다', async () => {
    const { docId, session, said, revealed } = setup();
    expect(await session.open(docId)).toBe(true);
    await vi.waitFor(() => expect(revealed).toHaveLength(1));
    expect(session.rects[0]).toMatchObject({ page: 0, width: expect.any(Number) });
    session.select(1);
    await vi.waitFor(() => expect(revealed).toHaveLength(2));
    expect(session.rects[0].width).toBe(3);
    session.select(9);
    await tick();
    expect([session.at, session.rects]).toEqual([2, []]);
    expect(said).toEqual([]);
  });

  test('Enter는 그 자리에 커서를 두고 닫는다. 갈 수 없는 자리면 닫지 않는다', async () => {
    const { docId, session, carets } = setup();
    await session.open(docId);
    session.select(2);
    expect(session.go()).toBe(false);
    expect(session.shown).not.toBeNull();
    session.select(0);
    expect(session.go()).toBe(true);
    expect([carets, session.shown, session.docId]).toEqual([[at(0, 1)], null, null]);
  });

  test('메모가 없으면 없다고, 읽지 못하면 읽지 못했다고 한다', async () => {
    const none = setup([]);
    expect(await none.session.open(none.docId)).toBe(true);
    expect([none.said, none.session.shown, none.session.docId]).toEqual([[MEMO_TEXT.none], null, null]);
    const bad = setup();
    bad.backend.docMemos = () => Promise.reject(new Error('x'));
    expect(await bad.session.open(bad.docId)).toBe(false);
    expect(bad.said).toEqual([MEMO_TEXT.failed]);
    await bad.session.tell('다른 문서');
    expect(bad.said).toHaveLength(1);
  });

  test('띄운 채 문서를 고치면 조용해진 뒤 다시 읽고, 메모가 사라졌으면 닫는다', async () => {
    vi.useFakeTimers();
    const { backend, docId, session } = setup();
    await session.open(docId);
    session.select(1);
    await vi.advanceTimersByTimeAsync(0);
    await backend.docEdit(docId, [{ kind: 'InsertText', at: at(0, 0), text: '새' }]);
    session.docChanged(docId, 1);
    session.docChanged(docId, 1);
    expect(session.rects).toEqual([]);
    await vi.advanceTimersByTimeAsync(700);
    expect([asked(backend), session.at, session.shown?.revision]).toEqual([2, 1, 1]);
    backend.setMemos(docId, []);
    session.docChanged(docId, 2);
    await vi.advanceTimersByTimeAsync(700);
    expect([session.shown, session.docId]).toEqual([null, null]);
  });

  test('고친 글을 적고 목록을 곧바로 새로 읽는다. 그대로면 보내지 않는다', async () => {
    const { docId, session, said, cmds } = setup();
    await session.open(docId);
    session.select(1);
    expect(session.edit()).toBe(true);
    expect(session.words).toBe('둘째\n줄');
    expect(await session.saveEdit()).toBe(true);
    expect([session.editing, cmds()]).toEqual([null, []]);
    session.edit();
    session.words = '  ';
    expect(await session.saveEdit()).toBe(false);
    session.words = '고친 글';
    expect(await session.saveEdit()).toBe(true);
    expect(cmds()).toEqual([{ kind: 'SetMemo', at: at(2, 0), number: 2, text: '고친 글' }]);
    expect([session.editing, session.at, session.current?.text, said]).toEqual([null, 1, '고친 글', [MEMO_TEXT.edited]]);
  });

  test('지우면 센 수도 줄고, 마지막 메모를 지우면 닫힌다', async () => {
    const { docId, session, said, cmds } = setup(MEMOS.slice(0, 2));
    await session.tell(docId);
    await session.open(docId);
    session.select(1);
    expect(await session.remove()).toBe(true);
    expect([session.shown?.memos.map((m) => m.number), session.at, session.counts[docId]]).toEqual([[1], 0, 1]);
    expect(await session.remove()).toBe(true);
    expect([session.shown, session.docId, session.counts[docId]]).toEqual([null, null, 0]);
    expect(cmds().map((c) => c.kind)).toEqual(['DropMemo', 'DropMemo']);
    expect(said.slice(-2)).toEqual([MEMO_TEXT.dropped, MEMO_TEXT.dropped]);
  });

  test('할 수 없는 메모는 보내지 않고 까닭을 말한다. 답이 못 했다면 적은 글을 둔다', async () => {
    const { docId, session, said, cmds, answers } = setup([memo('표가 든 메모', at(0, 0), 1, { noEdit: 'rich', noDrop: 'reply' }), memo('글', at(1, 0), 1, { number: 2 })]);
    await session.open(docId);
    expect([session.edit(), await session.remove()]).toEqual([false, false]);
    expect(said).toEqual([MEMO_TEXT.fixed.rich, MEMO_TEXT.fixed.reply]);
    session.select(1);
    session.edit();
    session.words = '고친 글';
    answers.push('locked');
    expect(await session.saveEdit()).toBe(false);
    expect([session.words, session.editing?.number, said.at(-1), cmds()]).toEqual(['고친 글', 2, MEMO_TEXT.fixed.locked, []]);
  });

  test('고치다 카드를 내주면 적던 글이 남고, 그 메모를 다시 고치면 이어 적는다. Esc면 버린다', async () => {
    const { docId, session, said } = setup();
    const start = async (i: number) => {
      await session.open(docId);
      session.select(i);
      session.edit();
      return session.words;
    };
    await start(0);
    session.words = '적던 글';
    session.yield();
    expect(said).toEqual([MEMO_TEXT.keptEdit]);
    expect([await start(1), await start(0)]).toEqual(['둘째\n줄', '적던 글']);
    session.stopEdit();
    expect(await start(0)).toBe('첫 메모');
    session.yield();
    expect(said).toHaveLength(1);
  });

  test('고치는 사이 문서가 바뀌면 같은 번호의 메모를 따라가고, 없어졌으면 그만둔다', async () => {
    vi.useFakeTimers();
    const { backend, docId, session } = setup();
    await session.open(docId);
    session.edit();
    session.words = '적던 글';
    backend.setMemos(docId, [memo('새 메모', at(0, 0), 1, { number: 9 }), { ...MEMOS[0], start: at(0, 2), end: at(0, 4) }]);
    session.docChanged(docId, 1);
    await vi.advanceTimersByTimeAsync(700);
    expect([session.at, session.editing?.start, session.words]).toEqual([1, at(0, 2), '적던 글']);
    backend.setMemos(docId, [memo('새 메모', at(0, 0), 1, { number: 9 })]);
    session.docChanged(docId, 2);
    await vi.advanceTimersByTimeAsync(700);
    expect([session.editing, session.words, session.at]).toEqual([null, '', 0]);
  });
});

describe('메모 카드', () => {
  async function card(memos?: Memo[]) {
    const t = setup(memos);
    const target = document.body.appendChild(document.createElement('div'));
    const back = vi.fn();
    const layer = mount(FeatureLayer, { target, props: { memo: t.session, activeDocId: t.docId, onfocusreturn: back } });
    dead.push(() => {
      void unmount(layer);
      target.remove();
    });
    await t.session.open(t.docId);
    flushSync();
    await tick();
    const press = (key: string, more: KeyboardEventInit = {}) => {
      document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more }));
      flushSync();
    };
    /** 카드가 띄운 일이 끝날 때까지. */
    const calm = async () => {
      for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
      flushSync();
    };
    const field = () => target.querySelector('textarea');
    const write = (text: string) => {
      field()!.value = text;
      field()!.dispatchEvent(new Event('input', { bubbles: true }));
      flushSync();
    };
    const button = (name: string) => [...target.querySelectorAll('button')].find((b) => b.textContent === name)!;
    const list = () => target.querySelector('[role="listbox"]');
    return { ...t, target, back, press, calm, field, write, button, list, picked: () => target.querySelector('[aria-selected="true"]')?.textContent?.replace(/\s+/g, ' ').trim() };
  }

  test('쪽·쓴 이·걸린 글·메모를 보이고 목록이 초점을 받는다', async () => {
    const { target, picked } = await card();
    expect(document.activeElement).toBe(target.querySelector('[role="listbox"]'));
    expect(target.querySelector('h2')?.textContent).toBe('메모 3개');
    expect(picked()).toBe('1쪽 홍길동 글월 첫 메모');
    expect(target.querySelectorAll('[role="option"]')[2].textContent).toContain(MEMO_TEXT.nowhere);
  });

  // 제목이나 안내 글을 누르면 초점은 카드로 간다.
  test.each(['목록', '카드'])('초점이 %s에 있어도 ↑↓로 옮기고 Enter로 가며 Esc로 닫는다. 닫히면 초점을 종이로 돌린다', async (where) => {
    const open = async () => {
      const c = await card();
      if (where === '카드') c.target.querySelector<HTMLElement>('[data-testid="memo-card"]')!.focus();
      expect(document.activeElement?.getAttribute('role')).toBe(where === '카드' ? null : 'listbox');
      return c;
    };
    const { press, picked, target, back, carets } = await open();
    press('ArrowDown');
    expect(picked()).toBe('1쪽 둘째 줄');
    press('End');
    press('Enter');
    expect(target.querySelector('[data-testid="memo-card"]')).not.toBeNull();
    press('ArrowUp');
    press('Enter');
    expect([target.querySelector('[data-testid="memo-card"]'), back.mock.calls.length, carets]).toEqual([null, 1, [at(2, 0)]]);
    const again = await open();
    again.press('Escape');
    expect([again.target.querySelector('[data-testid="memo-card"]'), again.back.mock.calls.length, again.carets]).toEqual([null, 1, []]);
  });

  test('메모의 글은 글자로만 그린다', async () => {
    const { target } = await card([memo('<img src=x onerror=alert(1)>', at(0, 0))]);
    expect(target.querySelector('img')).toBeNull();
    expect(target.textContent).toContain('<img src=x');
  });

  test('F2로 고치고 Enter로 적으면 목록이 초점을 받는다. Esc면 그대로다', async () => {
    const h = await card();
    h.press('F2');
    await h.calm();
    expect(document.activeElement).toBe(h.field());
    expect([h.field()!.value, h.target.querySelector('h2')?.textContent, h.list()]).toEqual(['첫 메모', MEMO_TEXT.editTitle, null]);
    h.write('고친 글');
    // 조합 중의 Enter와 Shift+Enter는 글의 것이다.
    h.press('Enter', { isComposing: true });
    h.press('Enter', { shiftKey: true });
    await h.calm();
    expect(h.cmds()).toEqual([]);
    h.press('Enter');
    await h.calm();
    expect(h.cmds()).toHaveLength(1);
    expect(document.activeElement).toBe(h.list());
    expect(h.picked()).toBe('1쪽 홍길동 글월 고친 글');
    h.press('F2');
    await h.calm();
    h.write('버릴 글');
    h.press('Escape');
    await h.calm();
    expect([document.activeElement === h.list(), h.cmds().length, h.picked()]).toEqual([true, 1, '1쪽 홍길동 글월 고친 글']);
  });

  test('단추로도 고치고 지운다. 고치다 다른 곳으로 가면 초점을 가져오지 않는다', async () => {
    const h = await card();
    h.button(MEMO_TEXT.edit).click();
    await h.calm();
    h.write('고친 글');
    h.press('Enter');
    const other = document.body.appendChild(document.createElement('input'));
    dead.push(() => other.remove());
    other.focus();
    await h.calm();
    expect([h.picked(), document.activeElement]).toEqual(['1쪽 홍길동 글월 고친 글', other]);
    h.button(MEMO_TEXT.drop).focus();
    h.button(MEMO_TEXT.drop).click();
    await h.calm();
    expect(h.cmds().map((c) => c.kind)).toEqual(['SetMemo', 'DropMemo']);
    expect([h.picked(), document.activeElement]).toEqual(['1쪽 둘째 줄', h.list()]);
  });

  test('Delete로 지우고, 마지막을 지우면 닫히며 초점이 종이로 간다. Ctrl+Z는 문서의 고침을 되돌린다', async () => {
    const h = await card(MEMOS.slice(0, 2));
    h.press('Delete');
    await h.calm();
    expect(h.picked()).toBe('1쪽 둘째 줄');
    h.press('z', { ctrlKey: true, code: 'KeyZ' });
    expect(h.undo).toHaveBeenCalledWith(h.docId);
    h.press('Backspace');
    await h.calm();
    expect([h.target.querySelector('[data-testid="memo-card"]'), h.back.mock.calls.length]).toEqual([null, 1]);
  });

  test('할 수 없는 단추는 흐리고, 누르면 까닭을 말한다. 갈 수 없는 자리에는 단추가 없다', async () => {
    const h = await card([memo('표가 든 메모', at(0, 0), 1, { noEdit: 'rich' }), memo('갈 수 없음', null, 0, { number: 2, noEdit: 'place', noDrop: 'place' })]);
    expect(['고치기', '지우기'].map((name) => h.button(name).getAttribute('aria-disabled'))).toEqual(['true', 'false']);
    h.button(MEMO_TEXT.edit).click();
    await h.calm();
    expect([h.said, h.field()]).toEqual([[MEMO_TEXT.fixed.rich], null]);
    h.press('ArrowDown');
    expect([h.target.querySelectorAll('button').length, h.target.textContent?.includes(MEMO_TEXT.help)]).toEqual([0, true]);
  });
});
