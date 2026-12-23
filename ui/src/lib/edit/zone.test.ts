// 머리말·꼬리말에 들어가 고치기(N5 ⑥): 편집 세션의 규칙. 화면 쪽은 view/DocView.zone.test.ts.
import { afterEach, describe, expect, test } from 'vitest';
import type { BackendError } from '../backend';
import { FakeBackend, type FakeMargin } from '../backend.fake';
import type { EditCmd, MarginKind, TextPos } from '../protocol';
import { drained, EditorSession } from './editor.svelte';
import { inTableCell, zoneBandText, ZONE_TEXT } from './zoneText';

const body = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
let live: EditorSession[] = [];
afterEach(() => {
  live.forEach((s) => s.dispose());
  live = [];
});

async function setup(margins: Partial<Record<MarginKind, FakeMargin>> = { header: { paras: ['머리말 글'] } }, paras = ['가나다', '라마바']) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', paras).docId;
  for (const w of ['header', 'footer'] as const) if (margins[w]) fake.setMargin(id, w, margins[w]);
  const rejected: BackendError[] = [];
  const notes: string[] = [];
  const open = () => {
    const s = new EditorSession(fake, id, () => {}, undefined, (e) => rejected.push(e));
    s.onNote = (m) => notes.push(m);
    live.push(s);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    return s;
  };
  const editor = open();
  await editor.caretAt(body(1, 2));
  const names = () => fake.calls.map((c) => c.name);
  return { fake, id, editor, open, rejected, notes, names, text: (w: MarginKind = 'header') => fake.marginTextOf(id, w) };
}
const type = async (s: EditorSession, text: string) => {
  s.dispatch({ kind: 'type', text });
  await s.idle();
};
/** 본문 40문단(두 쪽). */
const LONG = Array.from({ length: 40 }, (_, i) => `문단 ${i}`);

describe('들어가고 나오기', () => {
  test('누른 글자에 커서가 서고, 나오면 들어오기 전 본문 자리다. 문서는 바뀌지 않는다', async () => {
    const { fake, id, editor } = await setup();
    const rev = editor.revision;
    expect(await editor.enterZone(0, 'header', { x: 72 + 21, y: 25 })).toBe('in');
    expect(editor.caret).toMatchObject({ zone: 'header', pos: { offset: 2 }, rect: { page: 0 } });
    expect(editor.zone).toMatchObject({ which: 'header', page: 0, apply: 'both' });
    expect(fake.zonePageOf(id)).toBe(0);
    await editor.leaveZone();
    expect(editor.zone).toBeNull();
    expect(editor.caret?.pos).toEqual(body(1, 2));
    expect(editor.caret).not.toHaveProperty('zone');
    expect(editor.returned).toBe(editor.caret);
    expect(fake.calls.some((c) => c.name === 'doc_edit' || c.name === 'doc_compose')).toBe(false);
    expect(editor.revision).toBe(rev);
    expect((await fake.docStatus(id)).status).toMatchObject({ save: { state: 'saved' } });
  });

  test('만들 수 없거나 표 칸 안에 놓였으면 들어가지 않고 커서도 그대로다', async () => {
    const { fake, id, editor } = await setup({ footer: { paras: ['x'], inTable: true } });
    fake.setZoneRules(id, { canMake: false });
    const caret = editor.caret;
    expect(await editor.enterZone(0, 'header')).toBe('none');
    expect(await editor.enterZone(0, 'footer')).toBe('inTable');
    expect(editor.caret).toBe(caret);
    expect(editor.zone).toBeNull();
  });

  test('본문을 누르면 그 자리로, 글 아래를 누르면 가장 가까운 글로, 답이 없는 곳을 누르면 들어오기 전 자리로 나온다', async () => {
    const { editor } = await setup();
    await editor.enterZone(0, 'header');
    editor.dispatch({ kind: 'place', page: 0, x: 72 + 10, y: 75, extend: false });
    await editor.idle();
    expect([editor.zone, editor.caret?.pos]).toEqual([null, body(0, 1)]);
    await editor.enterZone(0, 'header');
    editor.dispatch({ kind: 'place', page: 0, x: 300, y: 1123 - 30, extend: false });
    await editor.idle();
    expect([editor.zone, editor.caret?.pos]).toEqual([null, body(0, 1)]);
    await editor.enterZone(0, 'header');
    editor.dispatch({ kind: 'place', page: 0, x: 72, y: 900, extend: false });
    await editor.idle();
    expect([editor.zone, editor.caret?.pos]).toEqual([null, body(1, 0)]);
  });

  test('들어가 있는 동안은 본문 자리를 묻지 않아 핵심부가 들어온 쪽을 기억한다', async () => {
    const { fake, id, editor } = await setup(undefined, LONG);
    await editor.enterZone(1, 'header', { x: 72, y: 25 });
    await type(editor, '새 ');
    for (const motion of ['right', 'left', 'up', 'down', 'lineEnd', 'lineStart', 'docEnd', 'docStart'] as const) editor.dispatch({ kind: 'move', motion, extend: false });
    editor.dispatch({ kind: 'move', motion: 'right', extend: true });
    await editor.idle();
    expect(fake.zonePageOf(id)).toBe(1);
    expect(editor.caret?.rect?.page).toBe(1);
    expect(editor.selection?.rects[0]?.page).toBe(1);
  });
});

describe('그 안에서 고치기', () => {
  test('치기·조합·지우기·Enter·붙여넣기·잘라내기·되돌리기가 본문과 같은 길로 간다', async () => {
    const { fake, id, editor, text, rejected } = await setup();
    await editor.enterZone(0, 'header');
    await type(editor, 'A');
    editor.dispatch({ kind: 'compose', text: '하' });
    await editor.idle();
    editor.dispatch({ kind: 'compose', text: '한' });
    await editor.idle();
    await type(editor, '한');
    expect(text()).toEqual(['A한머리말 글']);
    editor.dispatch({ kind: 'enter' });
    await editor.idle();
    expect(text()).toEqual(['A한', '머리말 글']);
    editor.dispatch({ kind: 'backspace' });
    editor.dispatch({ kind: 'backspace' });
    editor.dispatch({ kind: 'delete' });
    await editor.idle();
    expect(text()).toEqual(['A리말 글']);
    editor.dispatch({ kind: 'paste', text: '하나\n둘' });
    await editor.idle();
    expect(text()).toEqual(['A하나', '둘리말 글']);
    editor.dispatch({ kind: 'move', motion: 'left', extend: true });
    await editor.idle();
    expect(await editor.copyText()).toBe('둘');
    editor.dispatch({ kind: 'cut' });
    await editor.idle();
    expect(text()).toEqual(['A하나', '리말 글']);
    editor.dispatch({ kind: 'undo' });
    editor.dispatch({ kind: 'undo' });
    await editor.idle();
    expect(text()).toEqual(['A리말 글']);
    expect(editor.zone?.which).toBe('header');
    expect(editor.caret?.zone).toBe('header');
    expect(fake.committedTextOf(id)).toEqual(['가나다', '라마바']);
    expect([rejected, editor.error]).toEqual([[], null]);
  });

  test('모두 고르기와 처음·끝은 머리말 안에서만', async () => {
    const { editor } = await setup({ footer: { paras: ['하나', '둘셋'] } });
    await editor.enterZone(0, 'footer');
    editor.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    editor.dispatch({ kind: 'move', motion: 'right', extend: false });
    editor.dispatch({ kind: 'move', motion: 'down', extend: false });
    await editor.idle();
    expect(editor.caret).toMatchObject({ zone: 'footer', pos: { para: 0, offset: 2, cell: [{ para: 1 }] } });
    editor.dispatch({ kind: 'selectAll' });
    await editor.idle();
    expect(editor.selection).toMatchObject({ zone: 'footer', anchor: { offset: 0, cell: [{ para: 0 }] }, focus: { offset: 2, cell: [{ para: 1 }] } });
    expect(await editor.copyText()).toBe('하나\n둘셋');
    // 접어도 머리말 안이다(접은 자리가 커서와 같을 때와 다를 때).
    for (const motion of ['right', 'left'] as const) {
      editor.dispatch({ kind: 'selectAll' });
      editor.dispatch({ kind: 'move', motion, extend: false });
      await editor.idle();
      expect([editor.hasSelection, editor.caret?.zone, editor.zone?.which]).toEqual([false, 'footer', 'footer']);
    }
  });

  test('누르기와 끌기: 끌기는 들어온 쪽의 머리말 안으로 자른다', async () => {
    const { fake, id, editor } = await setup({ header: { paras: ['하나둘셋', '넷다섯'] } }, LONG);
    await editor.enterZone(0, 'header', { x: 72, y: 25 });
    editor.dispatch({ kind: 'place', page: 0, x: 72 + 11, y: 25, extend: false, zone: 'header' });
    editor.dispatch({ kind: 'extendTo', page: 0, x: 72 + 21, y: 45 });
    await editor.idle();
    expect(await editor.copyText()).toBe('나둘셋\n넷다');
    // 본문과 다음 쪽까지 끌어도 머리말 끝 줄에 머문다.
    editor.dispatch({ kind: 'extendTo', page: 1, x: 72 + 31, y: 10 });
    await editor.idle();
    expect(await editor.copyText()).toBe('나둘셋\n넷다섯');
    expect([fake.zonePageOf(id), editor.zone?.page, editor.error]).toEqual([0, 0, null]);
    // 다른 쪽의 머리말을 누르면 그 쪽으로 옮긴다.
    editor.dispatch({ kind: 'place', page: 1, x: 72, y: 25, extend: false, zone: 'header' });
    await editor.idle();
    expect([fake.zonePageOf(id), editor.zone?.page, editor.caret?.rect?.page]).toEqual([1, 1, 1]);
    expect(fake.calls.some((c) => c.name === 'doc_hit')).toBe(false);
  });

  test('잠긴 머리말: 커서와 고르기는 되고, 치면 본문의 잠긴 문단처럼 알리고 그 자리에 남는다', async () => {
    const { editor, rejected, text } = await setup({ header: { paras: ['잠김'], locked: true } });
    await editor.enterZone(0, 'header');
    expect(editor.zone?.locked).toBe(true);
    editor.dispatch({ kind: 'selectAll' });
    await editor.idle();
    expect(await editor.copyText()).toBe('잠김');
    editor.dispatch({ kind: 'move', motion: 'right', extend: false });
    await type(editor, 'x');
    expect(rejected.map((e) => e.code)).toEqual(['PART_LOCKED']);
    expect(text()).toEqual(['잠김']);
    expect([editor.caret?.zone, editor.zone?.which, editor.preview]).toEqual(['header', 'header', '']);
  });

  test('쪽 나누기와 스타일은 보내지 않고 까닭을 말하며, 쌓아 둔 다음 글 모양은 들어가고 나오며 풀린다', async () => {
    const { fake, id, editor, notes, names, text, rejected } = await setup();
    await editor.addPending({ bold: true });
    await editor.enterZone(0, 'header');
    await type(editor, 'x');
    expect([text(), rejected]).toEqual([['x머리말 글'], []]);
    const before = names().filter((n) => n === 'doc_edit').length;
    expect(await editor.pageBreak()).toBe(false);
    expect(await editor.format({ kind: 'ApplyStyle', start: body(0, 0), end: body(0, 1), style: 1 } as EditCmd)).toBeNull();
    expect(notes).toEqual([ZONE_TEXT.pageBreak, ZONE_TEXT.style]);
    expect(names().filter((n) => n === 'doc_edit').length).toBe(before);
    expect(await editor.addPending({ bold: true })).toBe(true);
    await editor.leaveZone();
    await type(editor, 'y');
    expect((await fake.docFormat(id, body(1, 2), body(1, 3))).chars.bold).toBe(false);
  });

  test('고른 글과 문단의 모양을 바꾸고, 되돌리면 그대로다. 본문은 바뀌지 않는다', async () => {
    const { fake, id, editor, notes, rejected } = await setup({ header: { paras: ['머리말 글'] } });
    await editor.enterZone(0, 'header');
    editor.dispatch({ kind: 'selectAll' });
    await editor.idle();
    const { anchor, focus } = editor.selection!;
    const look = async () => {
      const f = await fake.docFormat(id, anchor, focus);
      return [f.chars.bold, f.paras.align, (await fake.docFormat(id, body(0, 0), body(0, 1))).chars.bold];
    };
    const was = await look();
    const any = { start: body(0, 0), end: body(0, 0) };
    expect(await editor.format({ kind: 'FormatChars', ...any, props: { bold: true } } as EditCmd)).not.toBeNull();
    expect(await editor.format({ kind: 'FormatParas', ...any, props: { align: 'center' } } as EditCmd)).not.toBeNull();
    expect(await look()).toEqual([true, 'center', false]);
    expect([editor.hasSelection, editor.zone?.which]).toEqual([true, 'header']);
    editor.dispatch({ kind: 'undo' });
    editor.dispatch({ kind: 'undo' });
    await editor.idle();
    expect(await look()).toEqual(was);
    expect([notes, rejected, editor.zone?.which]).toEqual([[], [], 'header']);
  });

  test('커서만 놓고 켠 굵게는 다음에 친 글에 들어간다', async () => {
    const { fake, id, editor } = await setup();
    await editor.enterZone(0, 'header');
    const at = editor.caret!.pos;
    expect(await editor.addPending({ bold: true })).toBe(true);
    await type(editor, 'x');
    const bold = async (from: number) => (await fake.docFormat(id, { ...at, offset: from }, { ...at, offset: from + 1 })).chars.bold;
    expect([await bold(at.offset), await bold(at.offset + 1)]).toEqual([true, false]);
  });
});

describe('커서를 다시 물을 때와 잃을 때', () => {
  test('커서를 다시 물어도 zone이 남는다(글 자리로 옮기기·보던 자리를 지키는 되돌리기)', async () => {
    const { editor } = await setup();
    await editor.applyBatch([{ kind: 'SetPageNumber', section: 0, pos: 5, style: 0, dash: true }]);
    await editor.enterZone(0, 'header', { x: 72 + 11, y: 25 });
    const pos = editor.caret!.pos;
    await editor.caretAt(pos);
    expect([editor.caret?.zone, editor.zone?.which]).toEqual(['header', 'header']);
    editor.dispatch({ kind: 'undo' });
    await editor.idle();
    expect(editor.caret).toMatchObject({ zone: 'header', pos });
    expect(editor.zone?.which).toBe('header');
  });

  test('본문 고침을 되돌리면 본문으로 나오고, 본문에서 머리말 고침을 되돌리면 머리말로 들어간다', async () => {
    const { editor, text } = await setup();
    await type(editor, 'x');
    await editor.enterZone(0, 'header');
    editor.dispatch({ kind: 'undo' });
    await editor.idle();
    expect([editor.zone, editor.caret?.pos]).toEqual([null, body(1, 2)]);
    await editor.enterZone(0, 'header');
    await type(editor, 'y');
    await editor.leaveZone();
    editor.dispatch({ kind: 'undo' });
    await editor.idle();
    expect(text()).toEqual(['머리말 글']);
    expect([editor.caret?.zone, editor.zone?.which]).toEqual(['header', 'header']);
    await editor.leaveZone();
    expect(editor.caret?.pos).toEqual(body(1, 2));
  });

  test('머리말이 사라졌으면 조용히 본문으로 나온다', async () => {
    const { fake, id, editor, rejected } = await setup();
    await editor.enterZone(0, 'header');
    fake.setMargin(id, 'header', null);
    editor.dispatch({ kind: 'move', motion: 'right', extend: false });
    await editor.idle();
    expect([editor.zone, editor.caret?.pos, editor.error, rejected]).toEqual([null, body(1, 2), null, []]);
    await type(editor, 'z');
    expect(fake.textOf(id)[1]).toBe('라마z바');
  });

  test('탭을 바꿨다 돌아오면(세션을 다시 만들면) 본문이고 오류가 없다. 남은 글은 머리말에 들어간다', async () => {
    const { fake, id, editor, open, text } = await setup();
    await editor.enterZone(0, 'header');
    editor.dispatch({ kind: 'type', text: '끝' });
    editor.dispose();
    const again = open();
    await drained(id);
    await again.idle();
    expect(text()).toEqual(['끝머리말 글']);
    expect([again.zone, again.caret?.pos, again.error, fake.zonePageOf(id)]).toEqual([null, body(0, 0), null, null]);
  });
});

test('띠의 글과 표 칸 가르기', async () => {
  const { fake, id } = await setup();
  const z = await fake.docZone(id, 0, 'header');
  expect(zoneBandText(z)).toBe('머리말 · 모든 쪽에 똑같이 바뀝니다');
  expect(zoneBandText({ ...z, which: 'footer', apply: 'odd' })).toBe('꼬리말 · 홀수 쪽에 똑같이 바뀝니다');
  expect(zoneBandText({ ...z, apply: 'even' })).toBe('머리말 · 짝수 쪽에 똑같이 바뀝니다');
  expect(zoneBandText({ ...z, inherited: true })).toBe('머리말 · 앞 구역과 함께 바뀝니다');
  expect(zoneBandText({ ...z, inherited: true, hidden: true })).toBe('머리말 · 이 쪽에서는 감춰져 있습니다');
  expect(zoneBandText({ ...z, hidden: true, locked: true })).toBe('머리말 · 원본 서식을 지키려고 이 머리말은 고칠 수 없습니다');
  expect(zoneBandText({ ...z, locked: true, later: true })).toBe('머리말 · 이 구역에는 머리말이 여럿이라 아직 맨 앞의 것만 고칠 수 있습니다');
  expect(ZONE_TEXT.none('footer')).toBe('원본 서식을 지키려고 이 쪽에는 꼬리말을 만들 수 없습니다.');
  expect(ZONE_TEXT.inTable('header')).toBe('표 안에 놓인 머리말은 아직 고칠 수 없습니다.');
  const cell = [{ control: 0, cell: 0, para: 0 }];
  expect(inTableCell(z.caret)).toBe(false);
  expect(inTableCell({ pos: { ...body(0, 0), cell }, rect: null })).toBe(true);
  expect(inTableCell({ pos: body(0, 0), rect: null })).toBe(false);
  expect(inTableCell(null)).toBe(false);
});

describe('머리말에 놓인 표의 칸', () => {
  const inCell = (cell: number, offset: number): TextPos => ({ section: 0, para: 0, offset, cell: [{ control: 90, cell: 0, para: 0 }, { control: 0, cell, para: 0 }] });
  async function entered() {
    const s = await setup();
    s.fake.setMarginCells(s.id, 'header', [['가나'], ['다라']]);
    expect(await s.editor.enterZone(0, 'header', { x: 400 + 11, y: 30 })).toBe('in');
    expect(s.editor.caret).toMatchObject({ zone: 'header', pos: inCell(1, 1) });
    return s;
  }

  test('치고 되돌리고 다른 칸을 눌러도 머리말에 머물고, 나오면 본문 자리다', async () => {
    const { fake, id, editor, text } = await entered();
    await type(editor, '마');
    expect(fake.marginTextOf(id, 'headerCell1')).toEqual(['다마라']);
    expect([editor.zone?.which, editor.caret?.pos]).toEqual(['header', inCell(1, 2)]);
    editor.dispatch({ kind: 'undo' });
    await editor.idle();
    expect(fake.marginTextOf(id, 'headerCell1')).toEqual(['다라']);
    expect(editor.inMarginCell).toBe(true);
    editor.dispatch({ kind: 'place', page: 0, x: 300 + 1, y: 30, extend: false, zone: 'header' });
    await editor.idle();
    expect([editor.zone?.which, editor.caret?.pos]).toEqual(['header', inCell(0, 0)]);
    editor.dispatch({ kind: 'place', page: 0, x: 72 + 11, y: 30, extend: false, zone: 'header' });
    await editor.idle();
    expect([editor.inMarginCell, editor.caret?.pos.cell.length]).toEqual([false, 1]);
    expect(text()).toEqual(['머리말 글']);
    await editor.leaveZone();
    expect([editor.zone, editor.caret?.pos]).toEqual([null, body(1, 2)]);
  });

  test('띠의 단추는 칸이 아니라 머리말에 보내고, 쪽 번호는 칸에 넣는다', async () => {
    const { fake, id, editor } = await entered();
    expect(await editor.zoneTool('page')).toBe(true);
    expect(fake.marginTextOf(id, 'headerCell1')).toEqual(['다\uE000라']);
    expect(await editor.zoneTool('firstHidden')).toBe(true);
    expect(await editor.zoneTool('drop')).toBe(true);
    const sent = fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds.at(-1));
    expect(sent.at(-1)).toEqual({ kind: 'DropZone', at: { section: 0, para: 0, offset: 0, cell: [{ control: 90, cell: 0, para: 0 }] } });
    expect([editor.zone, editor.caret?.pos]).toEqual([null, body(1, 2)]);
  });
});
