// 링크와 책갈피 만들기를 편집 세션과 앱 전체로 본다(가짜 뒷단): 무엇에 걸리는가, 고른 것이 그대로인가, 못 하면 까닭을 말하는가.
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from '../edit/editor.svelte';
import type { DocId, EditCmd, TextPos } from '../protocol';
import { key, tabApps, type } from '../view/tabFixture';
import { ANCHOR_TEXT } from './anchorText';

vi.setConfig({ testTimeout: 30_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const body = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
let live: EditorSession[] = [];
beforeEach(() => localStorage.clear());
afterEach(() => {
  live.forEach((s) => s.dispose());
  live = [];
});

describe('편집 세션', () => {
  async function setup(paras = ['가나 다라마 바.', '둘째'], file = 'a.hwpx') {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable(file, paras).docId;
    const rejected: BackendError[] = [];
    const s = new EditorSession(fake, id, () => {}, undefined, (e) => rejected.push(e));
    live.push(s);
    await s.caretAt(body(0, 0));
    const edits = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
    return { fake, id, s, rejected, edits };
  }
  const to = (address: string | null) => ({ act: 'link', address }) as const;

  test('고른 글에 걸고 고른 것과 커서는 그대로다. 되돌리면 없어진다', async () => {
    const { fake, id, s, edits } = await setup();
    await s.pick(body(0, 3), body(0, 6));
    const [sel, caret] = [s.selection, s.caret?.pos];
    expect(await s.anchor(to('https://example.com'))).toBe('linked');
    expect(edits()).toEqual([[{ kind: 'SetLink', start: body(0, 3), end: body(0, 6), address: 'https://example.com' }]]);
    expect([s.selection, s.caret?.pos]).toEqual([sel, caret]);
    expect((await fake.docFormat(id, body(0, 4), body(0, 4))).link).toBe('https://example.com');
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect((await fake.docFormat(id, body(0, 4), body(0, 4))).link).toBeUndefined();
  });

  test('고르지 않으면 커서가 닿은 낱말이고, 커서가 링크 안이면 그 링크의 주소를 바꾸거나 뗀다', async () => {
    const { s, edits } = await setup();
    await s.caretAt(body(0, 4));
    expect(await s.anchor(to(null))).toBe('noLink');
    expect(edits()).toEqual([]);
    expect(await s.anchor(to('https://a.example'))).toBe('linked');
    expect(edits()[0][0]).toMatchObject({ start: body(0, 3), end: body(0, 6) });
    expect(await s.anchor(to('https://b.example'))).toBe('moved');
    expect(edits()[1][0]).toEqual({ kind: 'SetLink', start: body(0, 4), end: body(0, 4), address: 'https://b.example' });
    expect(await s.anchor(to(null))).toBe('unlinked');
    expect(edits()[2][0]).toEqual({ kind: 'SetLink', start: body(0, 4), end: body(0, 4) });
  });

  test('걸 수 없는 까닭마다 답하고 문서는 그대로다', async () => {
    const { fake, id, s, rejected } = await setup(['가나 다라마 바.', '', '셋째']);
    const link = to('https://example.com');
    await s.pick(body(0, 3), body(2, 1));
    expect(await s.anchor(link)).toBe('many');
    await s.caretAt(body(1, 0));
    expect(await s.anchor(link)).toBe('pick');
    await s.pick(body(0, 0), body(0, 2));
    expect(await s.anchor(to('#없는 곳'))).toBe('noMark');
    expect(await s.anchor(to('https://'))).toBe('address');
    expect(await s.anchor(to(null))).toBe('noLink');
    fake.setAnchors(id, { links: [{ start: body(0, 1), end: body(0, 6), address: 'https://a.example' }] });
    expect(await s.anchor(link)).toBe('half');
    fake.lockParagraph(id, 2);
    await s.pick(body(2, 0), body(2, 2));
    expect(await s.anchor(link)).toBe('locked');
    expect([rejected, s.revision]).toEqual([[], 0]);
  });

  test('책갈피를 커서 자리에 달고, 같은 이름은 달지 않고, 지울 때는 지금 자리를 다시 읽는다', async () => {
    const { fake, id, s, edits } = await setup();
    await s.caretAt(body(1, 1));
    expect(await s.anchor({ act: 'mark', name: '둘째 장' })).toBe('marked');
    expect(edits()[0]).toEqual([{ kind: 'AddBookmark', at: body(1, 1), name: '둘째 장' }]);
    expect(await s.anchor({ act: 'mark', name: '둘째 장' })).toBe('taken');
    expect(await s.anchor({ act: 'unmark', name: '셋째 장' })).toBe('noMark');
    await s.caretAt(body(0, 0));
    expect(await s.anchor({ act: 'unmark', name: '둘째 장' })).toBe('unmarked');
    expect(edits().at(-1)).toEqual([{ kind: 'DropBookmark', at: body(1, 1), name: '둘째 장' }]);
    fake.setAnchors(id, { marks: [{ name: '머리', at: body(0, 0), page: 0, fixed: true }] });
    expect(await s.anchor({ act: 'unmark', name: '머리' })).toBe('fixed');
  });
});

describe('앱', () => {
  const { setup } = tabApps();
  const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
  const rows = () => [...document.querySelectorAll('[role="listbox"] [role="option"] .name')].map((o) => o.textContent!.trim());

  async function open(paras: string[], file = '다.hwpx', prepare: (fake: FakeBackend, docId: DocId) => void = () => {}) {
    let docId = '' as DocId;
    const s = await setup({ edit: 0, ask: 0 }, async (fake) => {
      docId = fake.addEditable(file, paras).docId;
      prepare(fake, docId);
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
    const hit = async (k: string) => {
      key(document.activeElement as HTMLElement, k);
      await s.calm();
    };
    const sent = () => s.fake.calls.filter((c) => c.name === 'doc_edit').flatMap((c) => (c.args as { cmds: EditCmd[] }).cmds);
    return { ...s, docId, caret, say, hit, sent };
  }

  test('/링크 주소: 빠진 앞머리를 붙여 걸고 종이로 돌아가 이어 쓴다', async () => {
    const s = await open(['자료는 여기에', '둘째']);
    await s.caret(0, 4, 2);
    await s.say('/링크 example.com');
    expect(rows()).toEqual([]);
    await s.hit('Enter');
    expect(s.sent()).toEqual([{ kind: 'SetLink', start: expect.objectContaining({ offset: 4 }), end: expect.objectContaining({ offset: 6 }), address: 'https://example.com' }]);
    expect(s.notice()).toContain('링크를 걸었습니다');
    expect([bar().value, document.activeElement]).toEqual(['', s.ta()]);
    // 링크 안에 커서를 두면 지금 주소와 떼는 줄이 보인다.
    await s.caret(0, 5);
    await s.say('/링크 ');
    await vi.waitFor(() => expect(rows()).toEqual(['/링크 주소', '/링크 없음']));
    expect(document.querySelector('[role="option"] .hint')?.textContent).toBe('지금은 https://example.com');
    // 안내 줄의 Enter는 아무것도 바꾸지 않는다.
    await s.hit('Enter');
    expect([s.notice(), bar().value, s.sent().length]).toEqual([ANCHOR_TEXT.link.ask, '/링크 ', 1]);
    await s.hit('ArrowDown');
    await s.hit('Enter');
    expect(s.sent()[1]).toMatchObject({ kind: 'SetLink' });
    expect(s.sent()[1]).not.toHaveProperty('address');
    expect(s.notice()).toBe(ANCHOR_TEXT.done.unlinked);
  });

  test('이름만 치고 누른 Enter는 인자를 적을 자리를 만든다', async () => {
    const s = await open(['글']);
    await s.say('/링크');
    await s.hit('Enter');
    expect([bar().value, document.activeElement]).toEqual(['/링크 ', bar()]);
    await s.say('/책갈피');
    await s.hit('Enter');
    expect([bar().value, document.activeElement]).toEqual(['/책갈피 ', bar()]);
    expect(rows()).toEqual(['/책갈피 이름']);
  });

  test('/책갈피: 없는 이름이면 달고 있는 이름이면 가고, 목록에서 골라 링크도 건다', async () => {
    const s = await open(['첫째 문단', '둘째 문단']);
    await s.caret(1, 2);
    await s.say('/책갈피 둘째 장');
    expect(rows()).toEqual(['/책갈피 둘째 장']);
    await s.hit('Enter');
    expect(s.sent()).toEqual([{ kind: 'AddBookmark', at: expect.objectContaining({ para: 1, offset: 2 }), name: '둘째 장' }]);
    expect([s.notice(), document.activeElement]).toEqual([ANCHOR_TEXT.done.marked, s.ta()]);
    await s.caret(0, 0, 2);
    await s.say('/링크 #둘');
    expect(rows()).toEqual(['/링크 #둘째 장']);
    await s.hit('Enter');
    expect(s.sent()[1]).toMatchObject({ kind: 'SetLink', address: '#둘째 장' });
    // 그 자리로 가서 이어 친 글이 거기에 들어간다.
    await s.say('/책갈피 둘째 장');
    await s.hit('Enter');
    expect([s.sent().length, bar().value]).toEqual([2, '']);
    type(s.ta(), '!');
    await s.calm();
    expect((await s.fake.textOf(s.docId))[1]).toBe('둘째! 문단');
    await s.say('/책갈피 지우기 ');
    expect(rows()).toEqual(['/책갈피 지우기 둘째 장']);
    await s.hit('Enter');
    expect(s.sent().at(-1)).toMatchObject({ kind: 'DropBookmark', name: '둘째 장' });
    expect(s.notice()).toBe(ANCHOR_TEXT.done.unmarked);
  });

  test('걸지 못하면 까닭을 말하고 막대의 글은 둔다', async () => {
    const s = await open(['글 하나']);
    await s.caret(0, 1);
    for (const [text, why] of [['/링크 결론', ANCHOR_TEXT.done.address], ['/링크 #없는 곳', ANCHOR_TEXT.done.noMark], ['/책갈피 지우기 없는 곳', ANCHOR_TEXT.done.noMark]] as const) {
      await s.say(text);
      await s.hit('Enter');
      expect([s.notice(), bar().value]).toEqual([why, text]);
    }
    expect(s.sent().filter((c) => c.kind !== 'SetLink')).toEqual([]);
  });

  test('마크다운에서는 줄이 없고 쳐서 내면 까닭을 말한다', async () => {
    const s = await open(['글'], '다.md');
    await s.say('/책갈피 가');
    expect(rows()).toEqual([]);
    await s.hit('Enter');
    expect(s.notice()).not.toBe('');
    expect(s.sent()).toEqual([]);
  });
});
