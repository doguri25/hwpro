// 표 칸에 달린 각주(M5 15절): 들어가고 나오기, 넣기와 지우기의 편집 세션 규칙. 본문의 각주는 note.test.ts와 noteMake.test.ts.
import { afterEach, describe, expect, test } from 'vitest';
import { FakeBackend, FAKE_MODEL, type FakeNote } from '../backend.fake';
import type { CellStep, EditCmd, TextPos } from '../protocol';
import { EditorSession } from './editor.svelte';
import { inTableCell, NOTE_TEXT } from './zoneText';

const CELL: CellStep = { control: 0, cell: 2, para: 0 };
const inCell = (offset: number): TextPos => ({ section: 0, para: 1, offset, cell: [CELL] });
const inNote = (note: number, offset: number): TextPos => ({ section: 0, para: 1, offset, cell: [CELL, { control: 100 + note, cell: 0, para: 0 }] });
let live: EditorSession[] = [];
afterEach(() => {
  live.forEach((s) => s.dispose());
  live = [];
});

/** 표 앞 문단의 각주 하나와, 표의 셋째 칸("D") 글 뒤에 달린 각주 하나. */
const NOTES: FakeNote[] = [
  { mark: { para: 0, offset: 1 }, paras: ['  본문 것'] },
  { mark: { para: 1, offset: 1, cell: [CELL] }, paras: ['  칸 것'] },
];

async function setup(notes = NOTES) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addTableSample('t.hwp').docId;
  fake.setNotes(id, notes);
  const said: string[] = [];
  const s = new EditorSession(fake, id, () => {}, undefined, () => {});
  s.onNote = (m) => said.push(m);
  live.push(s);
  await s.caretAt(inCell(1));
  const send = async (...is: Parameters<EditorSession['dispatch']>[0][]) => {
    is.forEach((i) => s.dispatch(i));
    await s.idle();
  };
  const last = FAKE_MODEL.pageHeight - FAKE_MODEL.originY - FAKE_MODEL.lineHeight + 5;
  const press = () => send({ kind: 'place', page: 0, x: FAKE_MODEL.originX + 3 * FAKE_MODEL.charWidth + 1, y: last, extend: false });
  const cmds = () => fake.calls.filter((c) => c.name === 'doc_edit').flatMap((c) => (c.args as { cmds: EditCmd[] }).cmds);
  return { fake, id, s, said, send, press, cmds, notes: () => fake.notesOf(id).map((n) => n.text) };
}

describe('표 칸의 각주', () => {
  test('누르면 그 각주에 서고, 나오면 칸 안의 번호 뒤다', async () => {
    const { s, press, send, notes } = await setup();
    await press();
    expect(s.caret).toMatchObject({ zone: 'footnote', pos: inNote(1, 3) });
    expect([s.zoneKind, inTableCell(s.caret)]).toEqual(['footnote', false]);
    await send({ kind: 'type', text: '!' });
    expect(notes()).toEqual(['본문 것', '칸! 것']);
    await s.leaveZone();
    expect(s.caret).toMatchObject({ pos: inCell(1), after: 101 });
    expect([s.zoneKind, inTableCell(s.caret)]).toEqual([null, true]);
  });

  test('들어가 있는 각주와 번호 뒤에서 지운다. 칸 문단에 묻고, 커서는 칸에 선다', async () => {
    const { fake, s, press, send, notes, said } = await setup();
    await press();
    expect(await s.dropNote()).toBe(true);
    expect([notes(), s.caret?.pos, said]).toEqual([['본문 것'], inCell(1), [NOTE_TEXT.dropped]]);
    expect(fake.calls.filter((c) => c.name === 'doc_format').map((c) => (c.args as { start: TextPos }).start)).toContainEqual(inCell(0));
    await send({ kind: 'undo' });
    expect(notes()).toEqual(['본문 것', '칸 것']);
    await press();
    await s.leaveZone();
    await send({ kind: 'backspace' });
    expect([notes(), s.caret?.pos]).toEqual([['본문 것'], inCell(1)]);
  });

  test('칸의 커서 자리에 넣고, 이어 쓰는 글은 번호 뒤에 넣는다', async () => {
    const { s, send, notes, cmds } = await setup([NOTES[0]]);
    expect(await s.makeNote()).toBe(true);
    expect(s.caret).toMatchObject({ zone: 'footnote', pos: inNote(1, 2) });
    await send({ kind: 'type', text: '새 것' });
    expect(notes()).toEqual(['본문 것', '새 것']);
    await s.leaveZone();
    await send({ kind: 'type', text: '이' });
    expect(cmds().slice(-1)).toEqual([{ kind: 'InsertTextAfter', at: inCell(1), control: 101, text: '이' }]);
  });

  test('핵심부가 안 된다고 한 칸(칸 안 표)에서는 넣기 전에 까닭을 말한다', async () => {
    const { fake, id, s, cmds, said } = await setup([]);
    await fake.docEdit(id, [{ kind: 'TableCreate', at: inCell(0), rows: 1, cols: 1 }]);
    const before = cmds().length;
    await s.caretAt({ ...inCell(0), cell: [CELL, { control: 0, cell: 0, para: 0 }] });
    expect(await s.makeNote()).toBe(false);
    expect([said, cmds().length]).toEqual([[NOTE_TEXT.cannotMake.place], before]);
  });
});
