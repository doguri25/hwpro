import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import FeatureLayer from '../features/FeatureLayer.svelte';
import type { Memo, SelRect, TextPos } from '../protocol';
import { MemoSession } from './memoSession.svelte';
import { MEMO_TEXT } from './memoText';

const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const memo = (text: string, start: TextPos | null, n = 2, more: Partial<Memo> = {}): Memo => ({
  author: '', text, quote: start ? '글월' : '', start, end: start && { ...start, offset: start.offset + n }, page: start ? 0 : null, ...more,
});
const MEMOS = [memo('첫 메모', at(0, 1), 2, { author: '홍길동' }), memo('둘째\n줄', at(2, 0), 0, { quote: '' }), memo('갈 수 없음', null)];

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
  const session = new MemoSession(backend, {
    say: (m) => said.push(m),
    hint: (m) => said.push(m),
    settle: async () => {},
    reveal: (r) => revealed.push(r),
    caretAt: (p) => carets.push(p),
    add: async () => 'added', target: async () => null, viewing: () => true, missed: () => {},
  });
  return { backend, docId, session, said, revealed, carets };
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
    const s = new MemoSession(backend, { say: () => {}, hint: () => {}, unhint: (d) => gone.push(d), settle: async () => {}, reveal: () => {}, caretAt: () => {}, add: async () => 'added', target: async () => null, viewing: () => true, missed: () => {} });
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
    const press = (key: string) => {
      document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
      flushSync();
    };
    return { ...t, target, back, press, picked: () => target.querySelector('[aria-selected="true"]')?.textContent?.replace(/\s+/g, ' ').trim() };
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
});
