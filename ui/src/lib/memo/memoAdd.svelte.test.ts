// 메모 달기(화면 쪽): 편집 세션의 규칙, 낱말 고르기, 막대 명령, 달기 카드, 이름 설정.
import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import { parseCommand, memoItem, type FeatureCommand } from '../chrome/commands';
import { EditorSession } from '../edit/editor.svelte';
import { follow } from '../edit/follow';
import { runFeature, type FeatureCtx } from '../features/barCommands';
import { docCaps } from '../format/docCaps';
import { CHANGES_TEXT } from '../history/changes.svelte';
import type { EditCmd, EditResult, TextPos } from '../protocol';
import MemoSection from '../settings/MemoSection.svelte';
import { SETTINGS_SECTIONS } from '../settings/sections';
import MemoCard from './MemoCard.svelte';
import { readMemoAuthor, writeMemoAuthor } from './memoAuthor';
import { MemoSession, type MemoAdd, type MemoDraftAt } from './memoSession.svelte';
import { MEMO_TEXT } from './memoText';
import { wordAt } from './wordAt';

const body = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
/** 카드가 지키는 자리의 흉내. */
const at = (range: { start: TextPos; end: TextPos } | null): MemoDraftAt => ({ place: { at: () => range, release: () => {} }, quote: '나다', revision: 0 });
let live: EditorSession[] = [];
let dead: (() => void)[] = [];
afterEach(() => {
  live.forEach((s) => s.dispose());
  dead.forEach((f) => f());
  live = [];
  dead = [];
  localStorage.clear();
});

async function setup(paras = ['가나 다라마 바.', '', '끝  '], file = 'a.hwpx') {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable(file, paras).docId;
  const rejected: BackendError[] = [];
  const s = new EditorSession(fake, id, () => {}, undefined, (e) => rejected.push(e));
  live.push(s);
  await s.caretAt(body(0, 0));
  const edits = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  const quotes = async () => (await fake.docMemos(id)).memos.map((m) => [m.quote, m.text, m.author]);
  return { fake, id, s, rejected, edits, quotes };
}

describe('낱말', () => {
  test.each([
    ['낱말 가운데', 4, '다라마'], ['낱말 처음', 3, '다라마'], ['낱말 끝', 6, '다라마'], ['첫 낱말 처음', 0, '가나'],
    ['마침표 뒤', 9, '바'], ['마침표 앞', 8, '바'], ['낱말 뒤 빈칸 다음 낱말 앞', 7, '바'],
  ])('커서가 %s이면 그 낱말', async (_, offset, word) => {
    const { fake, id } = await setup();
    const r = await wordAt(fake, id, body(0, offset));
    expect(r && (await fake.docText(id, r.start, r.end))).toBe(word);
  });

  test.each([['빈 문단', 1, 0], ['낱말에서 떨어진 빈칸', 2, 3]])('%s에는 낱말이 없다', async (_, para, offset) => {
    const { fake, id } = await setup();
    expect(await wordAt(fake, id, body(para, offset))).toBeNull();
  });
});

describe('편집 세션', () => {
  test('고른 글에 명령 하나를 보내고 고른 것과 커서는 그대로다', async () => {
    const { s, edits, quotes } = await setup();
    await s.pick(body(0, 3), body(0, 6));
    const [sel, caret] = [s.selection, s.caret?.pos];
    expect(await s.addMemo('근거 확인', '검토', 'word')).toBe('added');
    expect(edits()).toEqual([[{ kind: 'AddMemo', start: body(0, 3), end: body(0, 6), text: '근거 확인', author: '검토' }]]);
    expect(await quotes()).toEqual([['다라마', '근거 확인', '검토']]);
    expect([s.selection, s.caret?.pos]).toEqual([sel, caret]);
  });

  test('뒤에서부터 고른 글은 앞뒤를 바르게 놓고 보낸다', async () => {
    const { s, edits } = await setup();
    await s.pick(body(0, 6), body(0, 3));
    await s.addMemo('글', '', 'word');
    expect(edits()[0][0]).toMatchObject({ start: body(0, 3), end: body(0, 6), author: '' });
  });

  test('고르지 않으면 커서가 닿은 낱말이고 커서는 그 자리다. 되돌리면 메모가 없어진다', async () => {
    const { s, quotes } = await setup();
    await s.caretAt(body(0, 4));
    expect(await s.addMemo('글', '', 'word')).toBe('added');
    expect(await quotes()).toEqual([['다라마', '글', '']]);
    expect(s.caret?.pos).toEqual(body(0, 4));
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect(await quotes()).toEqual([]);
  });

  test('낱말이 없거나, 카드에서 고른 것이 없어졌으면 보내지 않는다', async () => {
    const { s, edits } = await setup();
    await s.caretAt(body(1, 0));
    expect(await s.addMemo('글', '', 'word')).toBe('pick');
    // 카드의 자리를 잃었고 고른 글도 없다.
    await s.caretAt(body(0, 4));
    expect(await s.addMemo('글', '', { ...at(null), quote: '다라마' })).toBe('pick');
    expect(edits()).toEqual([]);
  });

  test.each([
    ['many', async (h: Awaited<ReturnType<typeof setup>>) => h.s.pick(body(0, 1), body(2, 1))],
    ['locked', async (h: Awaited<ReturnType<typeof setup>>) => (h.fake.lockParagraph(h.id, 0), h.s.pick(body(0, 0), body(0, 2)))],
    ['taken', async (h: Awaited<ReturnType<typeof setup>>) => (await h.s.pick(body(0, 0), body(0, 2)), h.s.addMemo('앞', '', 'word'))],
  ] as const)('달 수 없는 까닭(%s)은 보내기 전에 답한다', async (why, arrange) => {
    const h = await setup();
    await arrange(h);
    const before = h.edits().length;
    expect(await h.s.addMemo('글', '', 'word')).toBe(why);
    expect(h.edits()).toHaveLength(before);
  });

  test('hwp에도 단다', async () => {
    const { s, quotes } = await setup(['가나'], 'a.hwp');
    expect(await s.addMemo('글', '', 'word')).toBe('added');
    expect(await quotes()).toEqual([['가나', '글', '']]);
  });

  test('단 메모를 고치고 지운다. 고른 것과 커서는 그대로이고, 되돌리면 메모도 돌아온다', async () => {
    const { fake, id, s, edits, quotes } = await setup();
    await s.pick(body(0, 3), body(0, 6));
    await s.addMemo('첫 글', '검토', 'word');
    const [sel, caret] = [s.selection, s.caret?.pos];
    const memo = async () => (await fake.docMemos(id)).memos[0];
    expect(await s.changeMemo(await memo(), '고친 글')).toBe('changed');
    expect(edits().at(-1)).toEqual([{ kind: 'SetMemo', at: body(0, 3), number: 1, text: '고친 글' }]);
    expect(await quotes()).toEqual([['다라마', '고친 글', '검토']]);
    expect(await s.changeMemo(await memo(), null)).toBe('changed');
    expect(edits().at(-1)).toEqual([{ kind: 'DropMemo', at: body(0, 3), number: 1 }]);
    expect([await quotes(), s.selection, s.caret?.pos]).toEqual([[], sel, caret]);
    for (const text of ['고친 글', '첫 글']) {
      s.dispatch({ kind: 'undo' });
      await s.idle();
      expect(await quotes()).toEqual([['다라마', text, '검토']]);
    }
  });

  test('목록을 읽은 뒤 자리가 바뀐 메모는 지금 자리로 보내고, 없어진 메모는 보내지 않는다', async () => {
    const { fake, id, s, edits } = await setup();
    await s.pick(body(0, 3), body(0, 6));
    await s.addMemo('글', '', 'word');
    const [memo] = (await fake.docMemos(id)).memos;
    fake.setMemos(id, [{ ...memo, start: body(0, 4), end: body(0, 7) }]);
    expect(await s.changeMemo(memo, '고친 글')).toBe('changed');
    expect(edits().at(-1)?.[0]).toMatchObject({ kind: 'SetMemo', at: body(0, 4) });
    fake.setMemos(id, []);
    const n = edits().length;
    expect([await s.changeMemo(memo, null), await s.changeMemo(memo, '가')]).toEqual(['gone', 'gone']);
    expect(edits()).toHaveLength(n);
  });

  test('할 수 없는 까닭과 너무 긴 글은 보내기 전에 답하고, 실행의 PART_LOCKED는 locked다', async () => {
    const { fake, id, s, edits, rejected } = await setup();
    await s.pick(body(0, 3), body(0, 6));
    await s.addMemo('글', '', 'word');
    const [memo] = (await fake.docMemos(id)).memos;
    const n = edits().length;
    expect(await s.changeMemo(memo, '가'.repeat(4001))).toBe('long');
    fake.setMemos(id, [{ ...memo, noEdit: 'rich', noDrop: 'reply' }]);
    expect([await s.changeMemo(memo, '가'), await s.changeMemo(memo, null)]).toEqual(['rich', 'reply']);
    expect(edits()).toHaveLength(n);
    fake.setMemos(id, [memo]);
    fake.rejectNextEdit('PART_LOCKED');
    expect(await s.changeMemo(memo, null)).toBe('locked');
    expect(rejected).toEqual([]);
  });

  test('4,000자가 넘으면 보내지 않는다', async () => {
    const { s, edits } = await setup();
    expect(await s.addMemo('가'.repeat(4001), '', 'word')).toBe('long');
    expect(edits()).toEqual([]);
    expect(await s.addMemo('가'.repeat(4000), '', 'word')).toBe('added');
  });

  test('실행에서 PART_LOCKED가 오면 locked로 답하고 거절 알림도 선택 풀기도 없다. 다른 거절은 늘 하던 대로다', async () => {
    const { fake, s, rejected } = await setup();
    await s.pick(body(0, 3), body(0, 6));
    fake.rejectNextEdit('PART_LOCKED');
    expect(await s.addMemo('글', '', 'word')).toBe('locked');
    expect([rejected, s.hasSelection]).toEqual([[], true]);
    fake.rejectNextEdit('EDIT_FAILED');
    expect(await s.addMemo('글', '', 'word')).toBe('failed');
    expect(rejected.map((e) => e.code)).toEqual(['EDIT_FAILED']);
  });

  test('앞서 친 글이 먼저 들어간 뒤의 자리에 단다', async () => {
    const { s, quotes } = await setup();
    await s.caretAt(body(0, 6));
    s.dispatch({ kind: 'type', text: '바' });
    expect(await s.addMemo('글', '', 'word')).toBe('added');
    expect(await quotes()).toEqual([['다라마바', '글', '']]);
  });
});

test('메모를 단 답이 민 순번을 자리가 따라간다', () => {
  const cell: TextPos = { section: 0, para: 0, offset: 1, cell: [{ control: 0, cell: 0, para: 0 }] };
  const cmd: EditCmd = { kind: 'AddMemo', start: body(0, 0), end: body(0, 2), text: '글' };
  const result = { shifts: [{ at: { section: 0, para: 0, cell: [], control: 0 }, delta: 1 }] } as unknown as EditResult;
  expect(follow(cell, cmd, result)?.cell[0].control).toBe(1);
  expect(follow(body(0, 3), cmd, result)).toEqual(body(0, 3));
  // 지우면 뒤 표의 순번이 당겨지고, 고치면 아무것도 움직이지 않는다.
  const less = { shifts: [{ at: { section: 0, para: 0, cell: [], control: 0 }, delta: -1 }] } as unknown as EditResult;
  const after: TextPos = { ...cell, cell: [{ control: 1, cell: 0, para: 0 }] };
  expect(follow(after, { kind: 'DropMemo', at: body(0, 0), number: 1 }, less)?.cell[0].control).toBe(0);
  expect(follow(after, { kind: 'SetMemo', at: body(0, 0), number: 1, text: '글' }, null)).toEqual(after);
});

describe('막대 명령', () => {
  function ctx(outcome: MemoAdd, o: { editable?: boolean; target?: unknown; counts?: number; format?: string } = {}) {
    const said: string[] = [];
    const add = vi.fn(async () => outcome);
    const memo = { shown: null as unknown, counts: o.counts ? { d: o.counts } : {}, open: vi.fn(async () => ((memo.shown = {}), true)), compose: vi.fn(), added: vi.fn(), hasKept: () => false };
    const view = { memo: add, memoTarget: vi.fn(async () => o.target ?? null) };
    const status = { state: 'ready', editable: { editable: o.editable ?? true, reason: null } };
    const makeRoom = vi.fn();
    const c = {
      tab: { docId: 'd', name: 'a.hwpx', status, format: o.format ?? 'hwpx' }, view, memo, layer: { hasRoom: () => true, makeRoom },
      say: (m: string) => said.push(m), focusDoc: vi.fn(),
    } as unknown as FeatureCtx;
    const run = (text: string) => runFeature(parseCommand(text) as FeatureCommand, c);
    return { run, said, add, memo, view, makeRoom, focus: c.focusDoc as ReturnType<typeof vi.fn> };
  }

  test('`/메모 내용`은 달고 알리고 막대를 비우고 종이로 간다. 이름은 설정의 것이다', async () => {
    writeMemoAuthor('  검토 담당  ');
    const h = ctx('added');
    expect(await h.run('/메모 근거 확인  부탁')).toBe(true);
    expect(h.add).toHaveBeenCalledWith('근거 확인  부탁', '검토 담당', 'word');
    expect(h.said).toEqual(['메모를 달았습니다. Ctrl+Z로 되돌립니다.']);
    expect(h.focus).toHaveBeenCalled();
    expect(h.memo.added).toHaveBeenCalledWith('d');
    expect(h.memo.open).not.toHaveBeenCalled();
  });

  test.each([
    ['pick', '메모를 달 글을 먼저 고르세요.'],
    ['many', '메모는 한 문단 안에서만 달 수 있습니다. 한 문단만 고르세요.'],
    ['taken', '이미 메모가 달린 글입니다. /메모로 확인하세요.'],
    ['crossed', '링크나 누름틀에 반만 걸친 글에는 메모를 달 수 없습니다. 통째로 고르거나 그 안에서만 고르세요.'],
    ['place', '여기에는 아직 메모를 달 수 없습니다. 본문이나 표 칸의 글을 고르세요.'],
    ['locked', '원본 서식을 지키려고 이 문단에는 메모를 달 수 없습니다.'],
    ['format', '이 형식에는 아직 메모를 달 수 없습니다. 달린 메모는 /메모로 봅니다.'],
    ['long', '메모는 4,000자까지 적을 수 있습니다.'],
  ] as const)('%s면 까닭을 알리고 막대의 글을 남긴다', async (why, text) => {
    const h = ctx(why);
    expect(await h.run('/메모 글')).toBe(false);
    expect(h.said).toEqual([text]);
    expect(h.focus).not.toHaveBeenCalled();
  });

  test('보기만 되는 문서는 까닭을 말하고 묻지 않는다', async () => {
    const h = ctx('added', { editable: false });
    expect(await h.run('/메모 글')).toBe(false);
    expect(h.add).not.toHaveBeenCalled();
    expect(h.said).toHaveLength(1);
  });

  const ok = at({ start: body(0, 0), end: body(0, 2) });

  test('고른 채 `/메모`만이면 빈 글 칸의 카드를 연다', async () => {
    const h = ctx('added', { target: ok });
    expect(await h.run('/메모')).toBe(true);
    expect(h.memo.compose).toHaveBeenCalledWith('d', ok);
    expect(h.makeRoom).toHaveBeenCalledWith('memo');
    expect(h.memo.open).not.toHaveBeenCalled();
  });

  test.each([['고르지 않았다', null, 0], ['이미 메모', { why: 'taken' }, 0], ['달지 못하는 형식', { why: 'format' }, 0], ['잠겼지만 볼 메모가 있다', { why: 'locked' }, 2]])(
    '`/메모`만이고 %s이면 지금처럼 목록',
    async (_, target, counts) => {
      const h = ctx('added', { target, counts });
      expect(await h.run('/메모')).toBe(true);
      expect(h.memo.open).toHaveBeenCalledWith('d');
      expect(h.memo.compose).not.toHaveBeenCalled();
    },
  );

  test('`/메모`만이고 달 수 없고 볼 것도 없으면 까닭', async () => {
    const h = ctx('added', { target: { why: 'many' } });
    expect(await h.run('/메모')).toBe(false);
    expect(h.said).toEqual([MEMO_TEXT.added.many]);
    expect(h.memo.open).not.toHaveBeenCalled();
  });
});

describe('달기 카드', () => {
  async function card(outcomes: MemoAdd[] = ['added']) {
    const fake = new FakeBackend();
    const id = fake.addEditable('a.hwpx', ['가나다라']).docId;
    const said: string[] = [];
    const add = vi.fn(async () => outcomes.shift() ?? 'added');
    const host = { say: (m: string) => said.push(m), hint: () => {}, settle: async () => {}, reveal: () => {}, caretAt: () => {}, add, change: async () => 'changed' as const, undo: () => {}, target: async () => null, viewing: () => true, missed: () => {} };
    const session = new MemoSession(fake, host);
    const draft = at({ start: body(0, 1), end: body(0, 3) });
    session.compose(id, draft);
    const closed = vi.fn();
    const target = document.body.appendChild(document.createElement('div'));
    const c = mount(MemoCard, { target, props: { session, onclose: closed } });
    dead.push(() => (unmount(c), target.remove()));
    flushSync();
    const field = target.querySelector('textarea')!;
    const type = (v: string) => {
      field.value = v;
      field.dispatchEvent(new Event('input', { bubbles: true }));
      flushSync();
    };
    const press = async (key: string, more: KeyboardEventInit = {}) => {
      const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more });
      field.dispatchEvent(e);
      await tick();
      await new Promise((r) => setTimeout(r, 0));
      flushSync();
      return e.defaultPrevented;
    };
    return { id, session, said, add, closed, target, field, type, press, draft };
  }

  test('글 칸에 초점이 오고, Enter면 달고 닫는다', async () => {
    const h = await card();
    expect(document.activeElement).toBe(h.field);
    expect(h.target.textContent).toContain('나다');
    h.type('둘째\n줄');
    await h.press('Enter');
    expect(h.add).toHaveBeenCalledWith(h.id, '둘째\n줄', h.draft);
    expect(h.said).toEqual([MEMO_TEXT.added.added]);
    // 닫는 것은 부른 쪽이다(Enter로 닫았다고 알린다). 적던 글은 버렸다.
    expect([h.closed.mock.calls, h.session.text]).toEqual([[[true]], '']);
  });

  test('조합 중의 Enter, Shift+Enter, 빈 글의 Enter는 달지 않는다', async () => {
    const h = await card();
    h.type('글');
    expect(await h.press('Enter', { isComposing: true })).toBe(false);
    expect(await h.press('Enter', { keyCode: 229 })).toBe(false);
    expect(await h.press('Enter', { shiftKey: true })).toBe(false);
    h.type('  ');
    await h.press('Enter');
    expect(h.add).not.toHaveBeenCalled();
  });

  test('달지 못하면 까닭을 말하고 적은 글을 둔다', async () => {
    const h = await card(['locked']);
    h.type('글');
    await h.press('Enter');
    expect(h.said).toEqual([MEMO_TEXT.added.locked]);
    expect([h.field.value, h.closed.mock.calls.length]).toEqual(['글', 0]);
  });

  test('같은 문서에서 카드를 다시 불러도 적은 글은 남는다', async () => {
    const h = await card();
    h.type('적던 글');
    h.session.compose(h.id, at({ start: body(0, 0), end: body(0, 1) }));
    expect(h.session.text).toBe('적던 글');
  });

  test('단 뒤에는 문서의 메모 수가 는다', async () => {
    const h = await card();
    h.type('글');
    await h.press('Enter');
    expect(h.session.counts[h.id]).toBe(1);
  });

  test('Esc는 버리고 닫는다', async () => {
    const h = await card();
    h.type('글');
    await h.press('Escape');
    expect([h.closed.mock.calls.length, h.add.mock.calls.length]).toEqual([1, 0]);
    expect([h.session.draft, h.session.text, h.session.hasKept(h.id)]).toEqual([null, '', false]);
  });

  test('띄운 채 문서를 고쳐도 같은 자리를 보낸다(자리를 지키는 것은 편집 세션이다)', async () => {
    const h = await card();
    h.session.docChanged(h.id, 1);
    h.type('글');
    await h.press('Enter');
    expect(h.add).toHaveBeenCalledWith(h.id, '글', expect.objectContaining({ place: h.draft.place, quote: '나다' }));
  });
});

describe('그 밖', () => {
  test('이름 칸은 비어 있고, 적으면 남고, 남는다는 도움말이 있다', () => {
    expect(readMemoAuthor()).toBe('');
    const target = document.body.appendChild(document.createElement('div'));
    const c = mount(MemoSection, { target });
    dead.push(() => (unmount(c), target.remove()));
    flushSync();
    const field = target.querySelector('input')!;
    expect([field.value, field.maxLength]).toEqual(['', 64]);
    expect(target.textContent).toContain('비워 두면 이름 없이 답니다. 적은 이름은 문서에 남아 받는 사람에게 보입니다.');
    field.value = '검토\u0007';
    field.dispatchEvent(new Event('input', { bubbles: true }));
    expect(readMemoAuthor()).toBe('검토');
    expect(SETTINGS_SECTIONS.map((s) => s.id)).toContain('memo');
  });

  test('달 수 있는 형식은 hwp와 hwpx다', () => {
    expect(['hwpx', 'hwp', 'md', 'odt'].map((f) => docCaps(f).addMemo)).toEqual([true, true, false, false]);
  });

  test('명령 줄은 달 수 있으면 달기도 말한다', () => {
    expect(memoItem().hint).toBe(MEMO_TEXT.commandHint);
    expect(memoItem({ add: true }).hint).toBe(MEMO_TEXT.addHint);
  });

  test('바뀐 곳 카드의 세지 않는 것에 메모가 있다', () => {
    expect(CHANGES_TEXT.unseen).toContain('각주·메모·용지');
  });

});
