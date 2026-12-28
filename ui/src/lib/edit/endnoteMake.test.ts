// 미주 넣기·지우기와 번호 뒤에 이어 쓰기(M5 19절): 편집 세션의 규칙. 각주와 같은 길은 noteMake.test.ts가, 화면은 view/DocView.endnote.test.ts가 본다.
import { afterEach, describe, expect, test } from 'vitest';
import type { BackendError } from '../backend';
import { FakeBackend, FAKE_MODEL, type FakeNote } from '../backend.fake';
import type { EditCmd, TextPos } from '../protocol';
import { EditorSession } from './editor.svelte';
import { ENDNOTE_TEXT, NOTE_TEXT } from './zoneText';

const body = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const inNote = (note: number, host: number, offset: number): TextPos => ({
  section: 0, para: host, offset, cell: [{ control: 100 + note, cell: 0, para: 0 }],
});
let live: EditorSession[] = [];
afterEach(() => {
  live.forEach((s) => s.dispose());
  live = [];
});

async function setup(notes: FakeNote[] = [], at = body(0, 2), file = 'a.hwp') {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable(file, ['가나다', '라마바']).docId;
  if (notes.length > 0) fake.setNotes(id, notes);
  const rejected: BackendError[] = [];
  const said: string[] = [];
  const s = new EditorSession(fake, id, () => {}, undefined, (e) => rejected.push(e));
  s.onNote = (m) => said.push(m);
  live.push(s);
  await s.caretAt(at);
  const send = async (...is: Parameters<EditorSession['dispatch']>[0][]) => {
    is.forEach((i) => s.dispatch(i));
    await s.idle();
  };
  const edits = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  /** 끝에서 `n`째 각주·미주의 첫 줄에 들어간다. */
  const enter = (n = 1) => send({ kind: 'place', page: 0, x: FAKE_MODEL.originX + 31, y: FAKE_MODEL.pageHeight - FAKE_MODEL.originY - n * FAKE_MODEL.lineHeight + 5, extend: false });
  return { fake, id, s, rejected, said, send, edits, enter, notes: () => fake.notesOf(id).map((n) => [n.para, n.offset, n.text]) };
}
const END: FakeNote = { mark: { para: 0, offset: 2 }, paras: ['  미주'], end: true };
const FOOT: FakeNote = { mark: { para: 0, offset: 2 }, paras: ['  각주'] };
const right = { kind: 'move', motion: 'right', extend: false } as const;

describe('넣기', () => {
  test('커서 자리에 넣고 번호 뒤에 선다. 글을 치고 나오면 본문의 번호 뒤에 이어 쓴다', async () => {
    const { fake, id, s, send, notes, said, edits } = await setup();
    expect(await s.makeNote('endnote')).toBe(true);
    expect(s.caret).toMatchObject({ pos: inNote(0, 0, 2), zone: 'endnote' });
    await send({ kind: 'type', text: '출처' });
    await s.leaveZone();
    expect(s.caret).toMatchObject({ pos: body(0, 2), after: 100 });
    await send({ kind: 'type', text: '이' }, { kind: 'type', text: '어' });
    expect([fake.textOf(id)[0], notes(), said]).toEqual(['가나이어다', [[0, 2, '출처']], []]);
    expect(edits()[0]).toEqual([{ kind: 'MakeEndnote', at: body(0, 2) }]);
    await send({ kind: 'undo' }, { kind: 'undo' }, { kind: 'undo' });
    expect([fake.textOf(id)[0], notes()]).toEqual(['가나다', []]);
    await send({ kind: 'redo' });
    expect(notes()).toEqual([[0, 2, '']]);
  });

  test('각주 번호 뒤에 넣으면 그 뒤에 선다', async () => {
    const { s, send, notes, edits } = await setup([FOOT]);
    await send(right);
    expect(await s.makeNote('endnote')).toBe(true);
    expect([edits()[0], notes()]).toEqual([[{ kind: 'MakeEndnote', at: body(0, 2), after: 100 }], [[0, 2, '각주'], [0, 2, '']]]);
    expect(s.zoneKind).toBe('endnote');
  });

  test('안 되는 곳에서는 넣기 전에 까닭을 말한다', async () => {
    const lock = await setup();
    lock.fake.lockParagraph(lock.id, 0);
    const odd = await setup();
    odd.fake.setZoneRules(odd.id, { endnotes: 'numbers' });
    const layout = await setup();
    layout.fake.setZoneRules(layout.id, { endnotes: 'layout' });
    const [inFoot, inEnd] = [await setup([FOOT]), await setup([END])];
    await inFoot.enter();
    await inEnd.enter();
    expect([inFoot.s.zoneKind, inEnd.s.zoneKind]).toEqual(['footnote', 'endnote']);
    const box = await setup();
    box.fake.setBox(box.id, { mark: { para: 0, offset: 3 }, paras: ['상자'], frame: { x: 300, y: 300, lines: 2 } });
    await box.send({ kind: 'place', page: 0, x: 305, y: 305, extend: false });
    const head = await setup();
    head.fake.setMargin(head.id, 'header', { paras: ['머리말'] });
    await head.s.enterZone(0, 'header');
    const draft = await setup();
    draft.fake.setZoneRules(draft.id, {});
    await draft.s.enterZone(0, 'footer');
    const { cannotMake, inside } = ENDNOTE_TEXT;
    for (const [h, text] of [
      [lock, cannotMake.locked], [odd, cannotMake.numbers], [layout, cannotMake.layout], [inFoot, inside.footnote], [inEnd, inside.endnote],
      [box, inside.textBox], [head, inside.header], [draft, inside.footer], [await setup([], body(0, 1), 'a.md'), cannotMake.place],
    ] as const) {
      expect(await h.s.makeNote('endnote'), text).toBe(false);
      expect([h.said, h.edits(), h.rejected]).toEqual([[text], [], []]);
    }
    // 미주를 넣을 수 없는 문서에도 각주는 넣는다.
    expect(await odd.s.makeNote()).toBe(true);
  });
});

describe('번호 뒤', () => {
  test('번호로 끝나는 문단에 Backspace로 다음 문단을 이으면 번호 뒤에서 이어 친다', async () => {
    const { fake, id, s, send, notes } = await setup([END]);
    await send(right, { kind: 'enter' }, { kind: 'backspace' });
    expect([fake.textOf(id), s.caret?.pos, s.caret?.after]).toEqual([['가나다', '라마바'], body(0, 2), 100]);
    await send({ kind: 'type', text: '마' });
    expect([fake.textOf(id), notes()]).toEqual([['가나마다', '라마바'], [[0, 2, '미주']]]);
  });

  test('되돌리거나 다시 한 뒤에도 커서는 번호 뒤다', async () => {
    const { s, send } = await setup([END]);
    await send(right, { kind: 'delete' }, { kind: 'undo' });
    expect([s.caret?.pos, s.caret?.after]).toEqual([body(0, 2), 100]);
    await send({ kind: 'enter' }, { kind: 'backspace' }, { kind: 'undo' }, { kind: 'redo' });
    expect([s.caret?.pos, s.caret?.after]).toEqual([body(0, 2), 100]);
  });
});

describe('지우기', () => {
  test('번호 바로 뒤 Backspace와 바로 앞 Delete는 미주를 지우고 알린다. 되돌리기 한 번에 돌아온다', async () => {
    for (const back of [true, false]) {
      const { s, send, notes, said, edits } = await setup([END]);
      await send(...(back ? [right, { kind: 'backspace' } as const] : [{ kind: 'delete' } as const]));
      expect([notes(), said, edits()]).toEqual([[], [ENDNOTE_TEXT.dropped], [[{ kind: 'DropEndnote', at: body(0, 2), control: 100 }]]]);
      expect([s.caret?.pos, s.caret?.after]).toEqual([body(0, 2), undefined]);
      await send({ kind: 'undo' });
      expect(notes()).toEqual([[0, 2, '미주']]);
    }
  });

  test('나란한 각주와 미주는 바로 앞의 것부터 하나씩 지운다', async () => {
    for (const [pair, said] of [[[FOOT, END], [ENDNOTE_TEXT.dropped, NOTE_TEXT.dropped]], [[END, FOOT], [NOTE_TEXT.dropped, ENDNOTE_TEXT.dropped]]] as const) {
      const h = await setup([...pair]);
      await h.send(right, right, { kind: 'backspace' });
      expect([h.notes().length, h.s.caret?.after]).toEqual([1, 100]);
      await h.send({ kind: 'backspace' });
      expect([h.notes(), h.said, h.rejected]).toEqual([[], said, []]);
    }
  });

  test('안에서 지우면 본문의 그 자리로 나온다. 그 밖이거나 종류가 다르면 까닭을 말한다', async () => {
    const h = await setup([END, { ...FOOT, mark: { para: 1, offset: 1 } }]);
    expect(await h.s.dropNote('endnote')).toBe(false);
    await h.enter(1);
    expect([h.s.zoneKind, await h.s.dropNote('endnote')]).toEqual(['footnote', false]);
    await h.enter(2);
    expect([h.s.zoneKind, await h.s.dropNote()]).toEqual(['endnote', false]);
    expect([h.said, h.edits()]).toEqual([[ENDNOTE_TEXT.outside, ENDNOTE_TEXT.outside, NOTE_TEXT.outside], []]);
    expect(await h.s.dropNote('endnote')).toBe(true);
    expect([h.s.caret?.pos, h.s.zoneKind, h.notes(), h.said.at(-1)]).toEqual([body(0, 2), null, [[1, 1, '각주']], ENDNOTE_TEXT.dropped]);
  });

  test('지울 수 없으면 지우기 전에 까닭을 말하고, 막대의 줄이 물을 값도 같다', async () => {
    for (const why of ['locked', 'layout', 'numbers'] as const) {
      const h = await setup([END]);
      await h.enter();
      if (why === 'locked') h.fake.lockParagraph(h.id, 0);
      else h.fake.setZoneRules(h.id, { endnotes: why });
      expect(h.s.noteShut).toBeNull();
      await h.s.askNoteShut();
      expect(h.s.noteShut).toBe(why);
      expect(await h.s.dropNote('endnote')).toBe(false);
      await h.s.leaveZone();
      await h.send({ kind: 'backspace' });
      expect([h.said, h.edits()]).toEqual([[ENDNOTE_TEXT.cannotDrop[why], ENDNOTE_TEXT.cannotDrop[why]], []]);
    }
  });

  test('문단은 열렸는데 그 미주만 지울 수 없으면(안의 그림이 잠긴 그림의 번호를 당긴다) 그것도 먼저 말한다', async () => {
    const h = await setup([END]);
    h.fake.setZoneRules(h.id, { endnoteKept: true });
    await h.send(right, { kind: 'backspace' });
    await h.enter();
    await h.s.askNoteShut();
    expect([h.s.noteShut, await h.s.dropNote('endnote')]).toEqual(['locked', false]);
    expect([h.said, h.edits()]).toEqual([[ENDNOTE_TEXT.cannotDrop.locked, ENDNOTE_TEXT.cannotDrop.locked], []]);
    // 새로 넣는 것은 된다.
    await h.s.leaveZone();
    expect(await h.s.makeNote('endnote')).toBe(true);
  });
});
