// 없는 머리말·꼬리말을 치는 대로 만들고, 띠의 단추로 정리하기(N5 ⑥): 편집 세션의 규칙. 화면 쪽은 view/DocView.zone.test.ts.
import { afterEach, describe, expect, test, vi } from 'vitest';
import type { BackendError } from '../backend';
import { FAKE_FIELD, FakeBackend, type FakeMargin } from '../backend.fake';
import type { EditCmd, MarginKind, TextPos } from '../protocol';
import { drained, EditorSession, ZONE_SLOW_MS } from './editor.svelte';
import type { Intent } from './intentQueue';
import { draftCaret } from './zoneDraft';
import { ZONE_TEXT } from './zoneText';

const body = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
let live: EditorSession[] = [];
afterEach(() => {
  live.forEach((s) => s.dispose());
  live = [];
});

async function setup(margins: Partial<Record<MarginKind, FakeMargin>> = {}, paras = ['가나다', '라마바']) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', paras).docId;
  for (const w of ['header', 'footer'] as const) if (margins[w]) fake.setMargin(id, w, margins[w]);
  const rejected: BackendError[] = [];
  const notes: string[] = [];
  const edited: number[] = [];
  const open = () => {
    const s = new EditorSession(fake, id, (rev, _n, was) => was && edited.push(rev), undefined, (e) => rejected.push(e));
    s.onNote = (m) => notes.push(m);
    live.push(s);
    return s;
  };
  const editor = open();
  await editor.caretAt(body(1, 2));
  /** 보낸 고침(되돌리기·다시 하기·조합도). */
  const sent = () =>
    fake.calls.flatMap((c): string[] => {
      if (c.name === 'doc_edit') return [(c.args as { cmds: EditCmd[] }).cmds.map((x) => (x.kind === 'InsertText' ? `+${x.text}` : x.kind)).join(' ')];
      return c.name === 'doc_undo' || c.name === 'doc_redo' || c.name === 'doc_compose' ? [c.name] : [];
    });
  return { fake, id, editor, open, rejected, notes, edited, sent, text: (w: Parameters<FakeBackend['marginTextOf']>[1] = 'header') => fake.marginTextOf(id, w) };
}
const run = async (s: EditorSession, ...list: Intent[]) => {
  for (const i of list) s.dispatch(i);
  await s.idle();
};
const type = (text: string): Intent => ({ kind: 'type', text });
const compose = (text: string): Intent => ({ kind: 'compose', text });
const undo: Intent = { kind: 'undo' };
const redo: Intent = { kind: 'redo' };
/** 본문 40문단(두 쪽). */
const LONG = Array.from({ length: 40 }, (_, i) => `문단 ${i}`);

describe('만들기 전', () => {
  test('여백 안에 커서와 띠가 서고, 문서도 본문의 커서도 그대로다', async () => {
    const { fake, id, editor, sent, edited } = await setup();
    const caret = editor.caret;
    expect(await editor.enterZone(0, 'header')).toBe('draft');
    expect(editor.zone).toMatchObject({ which: 'header', page: 0, exists: false });
    expect([editor.zoneKind, editor.zonePage, editor.inCell]).toEqual(['header', 0, false]);
    expect(editor.caretRect).toEqual(draftCaret(editor.zone!));
    expect(editor.overlayCaret).toEqual(editor.caretRect);
    expect(editor.caret).toBe(caret);
    expect([sent(), edited]).toEqual([[], []]);
    expect((await fake.docStatus(id)).status).toMatchObject({ save: { state: 'saved' } });
  });

  test('이동·지우기·복사·모두 고르기는 아무것도 보내지 않고, 쪽 나누기는 까닭을 말한다', async () => {
    const { fake, editor, notes } = await setup();
    await editor.enterZone(0, 'footer');
    const calls = fake.calls.length;
    await run(
      editor, { kind: 'move', motion: 'left', extend: false }, { kind: 'move', motion: 'lineStart', extend: false }, { kind: 'move', motion: 'docEnd', extend: true },
      { kind: 'backspace' }, { kind: 'delete' }, { kind: 'cut' }, { kind: 'selectAll' }, { kind: 'extendTo', page: 0, x: 90, y: 90 }, { kind: 'paste', text: '' }, compose(''),
    );
    expect(await editor.copyText()).toBeNull();
    expect(await editor.pageBreak()).toBe(false);
    expect(await editor.addPending({ bold: true })).toBe(false);
    expect(fake.calls.length).toBe(calls);
    expect(notes).toEqual([ZONE_TEXT.pageBreak, ZONE_TEXT.notYet('footer')]);
    expect(editor.zone).toMatchObject({ which: 'footer', exists: false });
  });

  test('Esc와 본문 누르기는 그냥 나온다. 같은 여백을 누르면 그대로다', async () => {
    const { editor, sent } = await setup();
    const caret = editor.caret;
    await editor.enterZone(0, 'header');
    await run(editor, { kind: 'place', page: 0, x: 80, y: 20, extend: false, zone: 'header' });
    expect(editor.zone?.exists).toBe(false);
    await editor.leaveZone();
    expect([editor.zone, editor.caret, editor.returned]).toEqual([null, caret, caret]);
    await editor.enterZone(0, 'header');
    await run(editor, { kind: 'place', page: 0, x: 72 + 10, y: 75, extend: false });
    expect([editor.zone, editor.caret?.pos]).toEqual([null, body(0, 1)]);
    await editor.enterZone(0, 'header');
    await run(editor, { kind: 'place', page: 0, x: 300, y: 1123 - 30, extend: false });
    expect([editor.zone, editor.caret?.pos]).toEqual([null, body(0, 1)]);
    expect(sent()).toEqual([]);
  });

  test('있는 머리말에서 없는 꼬리말로 옮기면 머리말의 커서는 남지 않는다', async () => {
    const { editor, text } = await setup({ header: { paras: ['위'] } });
    await editor.enterZone(0, 'header');
    expect(await editor.enterZone(0, 'footer')).toBe('draft');
    expect([editor.zoneKind, editor.caret?.zone, editor.caret?.pos]).toEqual(['footer', undefined, body(1, 2)]);
    await run(editor, type('아래'));
    expect([text('header'), text('footer')]).toEqual([['위'], ['아래']]);
  });

  test('다른 쪽의 같은 여백을 누르면 그 쪽으로 옮긴다', async () => {
    const { editor, fake, id } = await setup({}, LONG);
    await editor.enterZone(0, 'header');
    await run(editor, { kind: 'place', page: 1, x: 80, y: 20, extend: false, zone: 'header' }, type('가'));
    expect([editor.zone?.page, editor.caret?.rect?.page, fake.zonePageOf(id)]).toEqual([1, 1, 1]);
  });
});

describe('첫 글쇠에서 만들기', () => {
  test('첫 글자에서 만들고 이어 넣는다. 그 뒤는 있는 머리말과 같다', async () => {
    const { editor, sent, text, rejected } = await setup();
    await editor.enterZone(0, 'header');
    await run(editor, type('가'));
    expect(sent()).toEqual(['MakeZone', '+가']);
    expect(text()).toEqual(['가']);
    expect(editor.zone).toMatchObject({ which: 'header', exists: true, apply: 'both', canArrange: true });
    expect(editor.caret).toMatchObject({ zone: 'header', pos: { offset: 1 } });
    await run(editor, type('나'), { kind: 'enter' }, { kind: 'backspace' }, { kind: 'backspace' });
    expect([text(), rejected, editor.error]).toEqual([['가'], [], null]);
  });

  test.each<[string, Intent[], string[], string[]]>([
    ['한글 조합의 시작', [compose('ㅎ')], ['MakeZone', 'doc_compose'], ['ㅎ']],
    ['붙여넣기', [{ kind: 'paste', text: '하나\n둘' }], ['MakeZone', '+하나 SplitParagraph +둘'], ['하나', '둘']],
    ['Enter', [{ kind: 'enter' }], ['MakeZone', 'SplitParagraph'], ['', '']],
    ['쪽 번호', [{ kind: 'zoneTool', tool: 'page', done: () => {} }], ['MakeZone', 'InsertZoneField'], [FAKE_FIELD.page]],
    ['전체 쪽수', [{ kind: 'zoneTool', tool: 'pages', done: () => {} }], ['MakeZone', 'InsertZoneField'], [FAKE_FIELD.pages]],
  ])('%s', async (_, list, want, paras) => {
    const { editor, sent, text } = await setup();
    await editor.enterZone(0, 'footer');
    await run(editor, ...list);
    expect(sent()).toEqual(want);
    expect(text('footer')).toEqual(paras);
  });

  test('답이 늦는 동안 친 글자가 빠지거나 뒤바뀌지 않고, 그동안 여백 자리에 미리 보인다', async () => {
    const { fake, editor, sent, text } = await setup();
    await editor.enterZone(0, 'header');
    await editor.idle(); // 들어가기가 줄에서 내려온 뒤(그 전에 친 글은 놓일 자리를 기다린다)
    const where = editor.caretRect;
    fake.setLatency(15);
    editor.dispatch(type('가'));
    editor.dispatch(type('나'));
    expect([editor.preview, editor.overlayCaret]).toEqual(['가나', where]);
    await new Promise((r) => setTimeout(r, 5));
    editor.dispatch(type('다'));
    editor.dispatch({ kind: 'backspace' });
    editor.dispatch(type('라'));
    await editor.idle();
    expect(sent()[0]).toBe('MakeZone');
    expect(sent().filter((x) => x === 'MakeZone')).toHaveLength(1);
    expect(text()).toEqual(['가나라']);
  });

  test('본문에 막 친 글이 그려지기 전에 없는 머리말로 들어가면 커서는 그 여백에, 친 글은 본문에 보인다', async () => {
    const { editor } = await setup();
    editor.dispatch(type('가'));
    await editor.idle();
    const body = editor.overlayCaret;
    expect(editor.preview).toBe('가');
    await editor.enterZone(0, 'header');
    await editor.idle();
    expect([editor.preview, editor.overlayCaret]).toEqual(['', editor.caretRect]);
    expect(editor.overlayCaret).not.toEqual(body);
    expect(editor.leftRuns).toEqual([{ at: body, text: '가' }]);
  });

  test('답이 늦는 동안의 한글 조합도 차례대로 들어간다', async () => {
    const { fake, editor, text } = await setup();
    await editor.enterZone(0, 'header');
    fake.setLatency(15);
    for (const i of [compose('ㅎ'), compose('하'), compose('한'), type('한'), compose('ㄱ'), compose('그')]) {
      editor.dispatch(i);
      await new Promise((r) => setTimeout(r, 3));
    }
    editor.dispatch(type('글'));
    editor.dispatch(type(' 1'));
    await editor.idle();
    expect(text()).toEqual(['한글 1']);
    expect([editor.composing, editor.caret?.pos.offset]).toEqual(['', 4]);
  });

  test('띠가 만든 사이에 사라지지 않는다', async () => {
    const { fake, editor } = await setup();
    await editor.enterZone(0, 'header');
    fake.setLatency(2);
    editor.dispatch(type('가'));
    for (let i = 0; i < 12; i++) {
      expect(editor.zone?.which).toBe('header');
      await new Promise((r) => setTimeout(r, 1));
    }
    await editor.idle();
  });
});

describe('되돌리기', () => {
  test('한 번이면 만든 것과 이어 친 글이 함께 사라지고 들어오기 전 자리로 나온다. 다시 하면 돌아온다', async () => {
    const { fake, id, editor, text } = await setup();
    await editor.enterZone(0, 'header');
    await run(editor, type('가'));
    await run(editor, type('나'));
    await run(editor, undo);
    expect([text(), editor.zone, editor.caret?.pos]).toEqual([[], null, body(1, 2)]);
    expect(fake.committedTextOf(id)).toEqual(['가나다', '라마바']);
    await run(editor, redo);
    expect([text(), editor.zone?.exists]).toEqual([['가나'], true]);
    await run(editor, undo);
    expect([text(), editor.zone, editor.caret?.pos]).toEqual([[], null, body(1, 2)]);
  });

  test.each<[string, Intent]>([
    ['Enter', { kind: 'enter' }],
    ['쪽 번호', { kind: 'zoneTool', tool: 'page', done: () => {} }],
    ['여러 줄 붙여넣기', { kind: 'paste', text: '하나\n둘' }],
  ])('%s로 시작해도(핵심부는 따로 적는다) 되돌리기도 다시 하기도 한 번이다', async (_, first) => {
    const { editor, text } = await setup();
    await editor.enterZone(0, 'header');
    await run(editor, first);
    const made = text();
    await run(editor, undo);
    expect([text(), editor.zone, editor.caret?.pos]).toEqual([[], null, body(1, 2)]);
    await run(editor, redo);
    expect([text(), editor.zone?.exists]).toEqual([made, true]);
    await run(editor, undo);
    expect(text()).toEqual([]);
  });
});

describe('빈 채로 나오면 남기지 않는다', () => {
  test('조합을 시작했다 지우고 나오면 되돌리기로 치운다', async () => {
    const { editor, sent, text } = await setup();
    await editor.enterZone(0, 'header');
    await run(editor, compose('ㅎ'));
    await run(editor, compose(''));
    await editor.leaveZone();
    await editor.idle();
    expect(sent().at(-1)).toBe('doc_undo');
    expect([text(), editor.zone, editor.caret?.pos, editor.returned]).toEqual([[], null, body(1, 2), editor.caret]);
    // 다시 하면 빈 것이 돌아오지만 나오면 또 치운다.
    await run(editor, redo);
    expect(editor.zone?.exists).toBe(true);
    await editor.leaveZone();
    await editor.idle();
    expect(text()).toEqual([]);
  });

  test('쳤다 모두 지우고 나오면 지우기 명령으로 치운다. 그것을 되돌리고 나와도 남지 않는다', async () => {
    const { editor, sent, text, rejected } = await setup();
    await editor.enterZone(0, 'header');
    await run(editor, type('가'), { kind: 'backspace' }, { kind: 'enter' });
    await run(editor, { kind: 'place', page: 0, x: 72 + 10, y: 75, extend: false });
    expect(sent().at(-1)).toBe('DropZone');
    expect([text(), editor.caret?.pos]).toEqual([[], body(0, 1)]);
    await run(editor, undo);
    expect([text(), editor.zone?.exists]).toEqual([['', ''], true]);
    await editor.leaveZone();
    await editor.idle();
    expect([text(), rejected]).toEqual([[], []]);
  });

  test('글이나 쪽 번호가 있으면 두고, 전부터 있던 빈 머리말도 건드리지 않는다', async () => {
    const { editor, text } = await setup({ footer: { paras: [''] } });
    await editor.enterZone(0, 'header');
    await run(editor, { kind: 'enter' }, { kind: 'zoneTool', tool: 'page', done: () => {} });
    await editor.leaveZone();
    await editor.enterZone(0, 'footer');
    await editor.leaveZone();
    await editor.idle();
    expect([text('header'), text('footer')]).toEqual([['', FAKE_FIELD.page], ['']]);
  });

  test('나눈 둘이 모두 비었을 때만 둘 다 치운다', async () => {
    const { editor, text } = await setup({}, LONG);
    await editor.enterZone(0, 'header');
    await run(editor, compose('ㅎ'));
    await run(editor, compose(''));
    expect(await editor.zoneTool('oddEven')).toBe(true);
    await editor.enterZone(1, 'header');
    expect(editor.zone?.apply).toBe('even');
    await editor.leaveZone();
    await editor.idle();
    expect([text('header'), text('headerEven')]).toEqual([[], []]);
    await editor.enterZone(0, 'header');
    await run(editor, type('홀'));
    await editor.zoneTool('oddEven');
    await editor.enterZone(1, 'header');
    await run(editor, { kind: 'delete' });
    await editor.leaveZone();
    await editor.idle();
    expect([text('header'), text('headerEven')]).toEqual([['홀'], ['']]);
  });

  test('나누기를 되돌리거나 다시 해도 만든 것을 놓치지 않는다. 나누기의 되돌리기는 만들기까지 되돌리지 않는다', async () => {
    const { editor, text } = await setup({}, LONG);
    await editor.enterZone(1, 'header');
    await run(editor, compose('ㅎ'));
    await run(editor, compose(''));
    await editor.zoneTool('oddEven');
    await run(editor, undo);
    expect([text('header'), text('headerEven'), editor.zone?.oddEven]).toEqual([[''], [], false]);
    await run(editor, redo);
    expect(editor.zone).toMatchObject({ apply: 'even', oddEven: true });
    await editor.leaveZone();
    await editor.idle();
    expect([text('header'), text('headerEven')]).toEqual([[], []]);
  });

  test('나눈 뒤 하나를 지우면 남은 빈 것도 나올 때 치운다', async () => {
    const { editor, text } = await setup({}, LONG);
    await editor.enterZone(0, 'header');
    await run(editor, compose('ㅎ'));
    await run(editor, compose(''));
    await editor.zoneTool('oddEven');
    await editor.zoneTool('drop');
    await editor.idle();
    expect([text('header'), text('headerEven'), editor.zone]).toEqual([[], [], null]);
  });

  test('저장하기 전(tidy)에는 치우되 그 자리에 머물고, 이어 치면 다시 만든다', async () => {
    const { editor, text } = await setup();
    await editor.enterZone(0, 'header');
    await run(editor, type('가'), { kind: 'backspace' });
    await editor.tidy();
    expect(text()).toEqual([]);
    expect(editor.zone).toMatchObject({ which: 'header', exists: false });
    await run(editor, type('나'));
    await editor.tidy();
    expect([text(), editor.zone?.exists]).toEqual([['나'], true]);
  });

  test('탭 바꾸기: 남은 글은 끝까지 넣고, 비었으면 치운다', async () => {
    const a = await setup();
    await a.editor.enterZone(0, 'header');
    a.fake.setLatency(3);
    a.editor.dispatch(type('가'));
    a.editor.dispatch(compose('ㄴ'));
    a.editor.dispose();
    await drained(a.id);
    expect(a.text()).toEqual(['가ㄴ']);
    const b = await setup();
    await b.editor.enterZone(0, 'header');
    await run(b.editor, type('가'));
    b.editor.dispatch({ kind: 'backspace' });
    b.editor.dispose();
    await drained(b.id);
    expect(b.text()).toEqual([]);
    const again = b.open();
    await run(again, type('x'));
    expect(b.fake.textOf(b.id)[0]).toBe('x가나다');
  });

  test('못 치워도 나오고 알리지 않는다', async () => {
    const { fake, editor, rejected, notes, text } = await setup();
    await editor.enterZone(0, 'header');
    await run(editor, type('가'), { kind: 'backspace' });
    fake.rejectNextEdit('PART_LOCKED');
    await editor.leaveZone();
    await editor.idle();
    expect([editor.zone, editor.caret?.pos, text(), rejected, notes, editor.error]).toEqual([null, body(1, 2), [''], [], [], null]);
  });
});

describe('만들기가 거절되면', () => {
  test.each(['PART_LOCKED', 'ZONE_UNSUPPORTED'] as const)('%s: 까닭을 말하고 본문의 원래 자리로 나오며, 친 글은 본문에 새지 않는다', async (code) => {
    const { fake, id, editor, notes, rejected, text } = await setup();
    const caret = editor.caret;
    await editor.enterZone(0, 'header');
    fake.setLatency(10);
    fake.rejectNextEdit(code);
    editor.dispatch(type('가'));
    await new Promise((r) => setTimeout(r, 3));
    for (const i of [type('나'), { kind: 'enter' }, { kind: 'backspace' }, { kind: 'undo' }] satisfies Intent[]) editor.dispatch(i);
    const broke = editor.pageBreak();
    await editor.idle();
    expect(await broke).toBe(false);
    expect(notes).toEqual(['원본 서식을 지키려고 이 쪽에는 머리말을 만들 수 없습니다.']);
    expect([rejected, editor.error, editor.zone, editor.preview]).toEqual([[], null, null, '']);
    expect([editor.caret, editor.returned]).toEqual([caret, caret]);
    expect([text(), fake.committedTextOf(id)]).toEqual([[], ['가나다', '라마바']]);
    // 그 뒤에 친 글은 본문의 것이다.
    await run(editor, type('z'));
    expect(fake.textOf(id)[1]).toBe('라마z바');
  });

  test('조합 중이었으면 그 조합이 끝날 때까지 삼키고, 다음 조합부터 받는다', async () => {
    const { fake, id, editor, notes } = await setup();
    await editor.enterZone(0, 'header');
    fake.rejectNextEdit('PART_LOCKED');
    await run(editor, compose('ㅎ'));
    expect([notes.length, editor.composing, editor.preview]).toEqual([1, '', '']);
    await run(editor, compose('하'));
    await run(editor, compose('한'));
    await run(editor, type('한'));
    expect([fake.committedTextOf(id), fake.textOf(id), editor.preview]).toEqual([['가나다', '라마바'], ['가나다', '라마바'], '']);
    await run(editor, compose('ㄱ'));
    await run(editor, type('글'));
    expect(fake.textOf(id)[1]).toBe('라마글바');
  });

  test.each<[string, (s: EditorSession) => void]>([
    ['누른 곳', (s) => s.dispatch({ kind: 'place', page: 0, x: 72 + 10, y: 75, extend: false })],
    ['무엇이 있는지 묻고 커서를 놓은 곳', (s) => void s.pressTurn(0, 72 + 10, 75, () => s.dispatch({ kind: 'place', page: 0, x: 72 + 10, y: 75, extend: false }))],
  ])('그 뒤에 %s에 친 글은 버리지 않는다', async (_, press) => {
    const { fake, id, editor } = await setup();
    await editor.enterZone(0, 'header');
    fake.setLatency(5);
    fake.rejectNextEdit('PART_LOCKED');
    editor.dispatch(type('가'));
    press(editor);
    editor.dispatch(type('나'));
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['가나나다', '라마바']);
  });

  test('내려간 뒤에 거절되면 조용히 버린다', async () => {
    const { fake, id, editor, notes } = await setup();
    await editor.enterZone(0, 'header');
    fake.setLatency(5);
    fake.rejectNextEdit('PART_LOCKED');
    editor.dispatch(type('가'));
    editor.dispatch(compose('ㄴ'));
    editor.dispose();
    await drained(id);
    expect([fake.committedTextOf(id), notes]).toEqual([['가나다', '라마바'], []]);
  });
});

describe('띠의 단추', () => {
  test('홀짝: 켜면 지금 쪽의 것에 그대로 있고, 끄면 지금 고치던 것이 양쪽용이 된다', async () => {
    const { fake, id, editor, text } = await setup({ header: { paras: ['머리말 글'] } }, LONG);
    await editor.enterZone(1, 'header');
    await run(editor, { kind: 'move', motion: 'right', extend: false }, { kind: 'move', motion: 'right', extend: true });
    expect(await editor.zoneTool('oddEven')).toBe(true);
    expect(editor.zone).toMatchObject({ page: 1, apply: 'even', oddEven: true });
    expect([editor.caret?.pos.offset, await editor.copyText(), fake.zonePageOf(id)]).toEqual([2, '리', 1]);
    expect(editor.returned).toBe(editor.caret);
    await run(editor, type('X'));
    expect([text('header'), text('headerEven')]).toEqual([['머리말 글'], ['머X말 글']]);
    expect(await editor.zoneTool('oddEven')).toBe(true);
    expect(editor.zone).toMatchObject({ page: 1, apply: 'both', oddEven: false });
    expect([text('header'), text('headerEven'), editor.caret?.pos.offset]).toEqual([['머X말 글'], [], 2]);
    await run(editor, undo);
    expect(editor.zone).toMatchObject({ apply: 'even', oddEven: true });
    expect([text('header'), text('headerEven')]).toEqual([['머리말 글'], ['머X말 글']]);
  });

  test('첫 쪽 감추기: 켜고 끄며 커서는 그대로다. 구역이 감추면 보내지 않는다', async () => {
    const { fake, id, editor, sent } = await setup({ footer: { paras: ['아래'] } });
    await editor.enterZone(0, 'footer');
    await run(editor, { kind: 'move', motion: 'right', extend: false });
    expect(await editor.zoneTool('firstHidden')).toBe(true);
    expect(editor.zone).toMatchObject({ firstHidden: 'on', hidden: true });
    expect([editor.caret?.pos.offset, editor.zonePage]).toEqual([1, 0]);
    expect(await editor.zoneTool('firstHidden')).toBe(true);
    expect(editor.zone).toMatchObject({ firstHidden: 'off', hidden: false });
    fake.setZoneRules(id, { firstFixed: true });
    await editor.leaveZone();
    await editor.enterZone(0, 'footer');
    const n = sent().length;
    expect(await editor.zoneTool('firstHidden')).toBe(false);
    expect(sent()).toHaveLength(n);
  });

  test('쪽 번호는 고른 글을 지우고 커서 자리에 넣는다. 조합 중 글도 남는다', async () => {
    const { editor, text } = await setup({ header: { paras: ['가나다'] } });
    await editor.enterZone(0, 'header');
    await run(editor, { kind: 'move', motion: 'right', extend: false }, { kind: 'move', motion: 'right', extend: true });
    expect(await editor.zoneTool('page')).toBe(true);
    expect(text()).toEqual([`가${FAKE_FIELD.page}다`]);
    await run(editor, type('/'));
    expect(await editor.zoneTool('pages')).toBe(true);
    expect(text()).toEqual([`가${FAKE_FIELD.page}/${FAKE_FIELD.pages}다`]);
  });

  test('지우기: 들어오기 전 본문 자리로 나온다. 되돌리면 그 머리말로 들어간다', async () => {
    const { editor, text } = await setup({ header: { paras: ['가나다'] } });
    await editor.enterZone(0, 'header');
    expect(await editor.zoneTool('drop')).toBe(true);
    expect([text(), editor.zone, editor.caret?.pos, editor.returned]).toEqual([[], null, body(1, 2), editor.caret]);
    await run(editor, undo);
    expect([text(), editor.zone?.exists]).toEqual([['가나다'], true]);
  });

  test('꺼진 단추는 보내지 않는다: 만들기 전의 정리, 정리할 수 없는 것, 본문', async () => {
    const { editor, sent } = await setup({ footer: { paras: ['x'], fixed: true } });
    for (const t of ['oddEven', 'firstHidden', 'drop', 'page', 'pages'] as const) expect(await editor.zoneTool(t)).toBe(false);
    await editor.enterZone(0, 'header');
    for (const t of ['oddEven', 'firstHidden', 'drop'] as const) expect(await editor.zoneTool(t)).toBe(false);
    await editor.enterZone(0, 'footer');
    for (const t of ['oddEven', 'firstHidden', 'drop'] as const) expect(await editor.zoneTool(t)).toBe(false);
    expect(sent()).toEqual([]);
  });

  test('켜져 있어도 거절될 수 있다: 커서·선택·띠를 그대로 두고 까닭을 한 줄로 말한다', async () => {
    const { fake, editor, notes, rejected, text } = await setup({ header: { paras: ['가나다'], objects: true } });
    await editor.enterZone(0, 'header');
    await run(editor, { kind: 'move', motion: 'right', extend: true });
    const now = () => [editor.caret, editor.selection, editor.zone, editor.selectionText, editor.revision];
    const before = now();
    expect(await editor.zoneTool('oddEven')).toBe(false);
    expect(notes.splice(0)).toEqual(['표나 그림이 든 머리말은 나눌 수 없습니다.']);
    for (const t of ['oddEven', 'firstHidden', 'page', 'pages', 'drop'] as const) {
      fake.rejectNextEdit('PART_LOCKED');
      expect(await editor.zoneTool(t)).toBe(false);
      expect(notes.splice(0)).toEqual([ZONE_TEXT.cannot[t]('header')]);
    }
    const after = now();
    expect(after.every((x, i) => x === before[i])).toBe(true);
    expect([rejected, text(), editor.error]).toEqual([[], ['가나다'], null]);
    fake.rejectNextEdit('EDIT_FAILED');
    expect(await editor.zoneTool('drop')).toBe(false);
    expect([rejected.map((e) => e.code), notes]).toEqual([['EDIT_FAILED'], []]);
  });
});

describe('답이 늦을 때(큰 문서)', () => {
  /** 다음 `doc_edit`의 답을 붙잡아 둔다. 돌려준 함수를 부르면 답이 온다. */
  const holdNext = (fake: FakeBackend) => {
    const real = fake.docEdit.bind(fake);
    let go!: () => void;
    const gate = new Promise<void>((r) => (go = r));
    fake.docEdit = async (...a) => {
      fake.docEdit = real;
      await gate;
      return real(...a);
    };
    return go;
  };
  afterEach(() => void vi.useRealTimers());

  test('만드는 동안만 늦다고 알리고, 그동안 친 글도 차례로 들어간다', async () => {
    const { fake, editor, text } = await setup();
    await editor.enterZone(0, 'header');
    const go = holdNext(fake);
    vi.useFakeTimers();
    for (const c of '가나다') editor.dispatch(type(c));
    await vi.advanceTimersByTimeAsync(ZONE_SLOW_MS - 1);
    expect(editor.zoneSlow).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(editor.zoneSlow).toBe(true);
    vi.useRealTimers();
    go();
    await editor.idle();
    expect(editor.zoneSlow).toBe(false);
    expect(text()).toEqual(['가나다']);
  });

  test('쪽 번호와 지우기도 알리고, 답이 오면 알림이 사라진다', async () => {
    const { fake, editor } = await setup({ header: { paras: ['머리'] } });
    await editor.enterZone(0, 'header');
    for (const id of ['page', 'drop'] as const) {
      const go = holdNext(fake);
      vi.useFakeTimers();
      const done = editor.zoneTool(id);
      await vi.advanceTimersByTimeAsync(ZONE_SLOW_MS);
      expect(editor.zoneSlow, id).toBe(true);
      vi.useRealTimers();
      go();
      await done;
      expect(editor.zoneSlow, id).toBe(false);
    }
  });
});
