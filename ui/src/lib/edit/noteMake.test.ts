// 각주 넣기·지우기와 번호 뒤에 이어 쓰기(N6 ②): 편집 세션의 규칙. 화면 쪽은 view/DocView.note.test.ts.
import { afterEach, describe, expect, test } from 'vitest';
import type { BackendError } from '../backend';
import { FakeBackend, FAKE_MODEL, type FakeNote } from '../backend.fake';
import type { EditCmd, TextPos } from '../protocol';
import { EditorSession } from './editor.svelte';
import { behindNote, textToCmds } from './textCmds';
import { NOTE_TEXT } from './zoneText';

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
  /** 본문에 각주를 `[n]`으로 끼워 적은 글. 번호와 글자의 앞뒤가 보인다. */
  const seen = () =>
    fake.textOf(id).map((t, p) => {
      const out = Array.from(t);
      const marks = fake.notesOf(id).map((n, i) => ({ ...n, i })).filter((n) => n.para === p);
      for (const n of marks.reverse()) out.splice(n.offset, 0, `[${n.i + 1}]`);
      return out.join('');
    });
  const edits = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  return { fake, id, s, rejected, said, send, seen, edits, notes: () => fake.notesOf(id).map((n) => n.text) };
}
const ONE: FakeNote[] = [{ mark: { para: 0, offset: 2 }, paras: ['  하나'] }];
const move = (motion: 'left' | 'right' | 'lineEnd') => ({ kind: 'move', motion, extend: false }) as const;

describe('넣기', () => {
  test('커서 자리에 넣고 번호 뒤에 선다. 글을 치고 나오면 본문의 번호 뒤에 이어 쓴다', async () => {
    const { s, send, seen, notes, said } = await setup();
    expect(await s.makeNote()).toBe(true);
    expect(s.caret).toMatchObject({ pos: inNote(0, 0, 2), zone: 'footnote' });
    await send({ kind: 'type', text: '출처' });
    await s.leaveZone();
    expect(s.caret).toMatchObject({ pos: body(0, 2), after: 100 });
    await send({ kind: 'type', text: '이' }, { kind: 'type', text: '어' });
    expect([seen(), notes(), said]).toEqual([['가나[1]이어다', '라마바'], ['출처'], []]);
    // 넣기, 각주의 글, 이어 쓴 글이 저마다 되돌리기 한 번이다.
    await send({ kind: 'undo' });
    expect(seen()).toEqual(['가나[1]다', '라마바']);
    expect(s.caret).toMatchObject({ pos: body(0, 2), after: 100 });
    await send({ kind: 'undo' }, { kind: 'undo' });
    expect([seen(), notes()]).toEqual([['가나다', '라마바'], []]);
    await send({ kind: 'redo' });
    expect(seen()).toEqual(['가나[1]다', '라마바']);
  });

  test('번호 뒤라는 것이 맞지 않아 자리를 거절당하면 번호를 잊는다: 다음 글까지 거절되지 않는다', async () => {
    const { fake, s, send, seen, rejected } = await setup(ONE);
    await send(move('right'));
    expect(s.caret).toMatchObject({ pos: body(0, 2), after: 100 });
    // 다른 까닭의 거절은 번호 뒤를 그대로 둔다.
    fake.rejectNextEdit('PART_LOCKED');
    await send({ kind: 'type', text: '이' });
    expect(s.caret).toMatchObject({ pos: body(0, 2), after: 100 });
    fake.rejectNextEdit('BAD_POSITION');
    await send({ kind: 'type', text: '이' });
    expect([s.caret?.pos, s.caret?.after]).toEqual([body(0, 2), undefined]);
    await send({ kind: 'type', text: '이' });
    expect([seen()[0].replace('[1]', ''), rejected.map((e) => e.code)]).toEqual(['가나이다', ['PART_LOCKED', 'BAD_POSITION']]);
  });

  test('조합하는 첫 글자도 번호 뒤다: 미리 보기, 확정, 취소', async () => {
    const { fake, s, send, seen } = await setup();
    await s.makeNote();
    await s.leaveZone();
    await send({ kind: 'compose', text: 'ㅎ' }, { kind: 'compose', text: '하' });
    const composes = fake.calls.filter((c) => c.name === 'doc_compose').map((c) => c.args as { at: TextPos; after?: number });
    expect(composes.length).toBeGreaterThan(0);
    for (const c of composes) expect([c.at, c.after]).toEqual([body(0, 2), 100]);
    await send({ kind: 'compose', text: '' });
    expect(s.caret).toMatchObject({ pos: body(0, 2), after: 100 });
    await send({ kind: 'compose', text: '한' }, { kind: 'type', text: '한' }, { kind: 'type', text: '글' });
    expect(seen()).toEqual(['가나[1]한글다', '라마바']);
  });

  test('글을 골랐으면 지우지 않고 그 끝에 넣는다', async () => {
    const { s, send, seen } = await setup([], body(0, 0));
    await send({ kind: 'move', motion: 'right', extend: true }, { kind: 'move', motion: 'right', extend: true });
    expect(s.selectionText).toBe('가나');
    await s.makeNote();
    expect(seen()).toEqual(['가나[1]다', '라마바']);
  });

  test('있는 각주의 앞뒤에 넣으면 차례대로 번호가 매겨진다', async () => {
    const { s, notes, send } = await setup(ONE);
    await s.makeNote();
    await send({ kind: 'type', text: '앞' });
    expect(notes()).toEqual(['앞', '하나']);
    await s.caretAt(body(0, 1));
    await send(move('right'), move('right'), move('right'));
    expect(s.caret).toMatchObject({ pos: body(0, 2), after: 101 });
    await s.makeNote();
    await send({ kind: 'type', text: '뒤' });
    expect(notes()).toEqual(['앞', '하나', '뒤']);
  });

  test('안 되는 곳에서는 넣기 전에 까닭을 말한다', async () => {
    const lock = await setup();
    lock.fake.lockParagraph(lock.id, 0);
    const odd = await setup();
    odd.fake.setZoneRules(odd.id, { oddNumbers: true });
    const inside = await setup(ONE);
    await inside.send({ kind: 'place', page: 0, x: FAKE_MODEL.originX + 31, y: FAKE_MODEL.pageHeight - FAKE_MODEL.originY - FAKE_MODEL.lineHeight + 5, extend: false });
    expect(inside.s.zoneKind).toBe('footnote');
    const head = await setup();
    head.fake.setMargin(head.id, 'header', { paras: ['머리말'] });
    await head.s.enterZone(0, 'header');
    const draft = await setup();
    draft.fake.setZoneRules(draft.id, {});
    await draft.s.enterZone(0, 'footer');
    for (const [h, text] of [
      [lock, NOTE_TEXT.cannotMake.locked], [odd, NOTE_TEXT.cannotMake.numbers], [inside, NOTE_TEXT.inNote], [head, NOTE_TEXT.inMargin], [draft, NOTE_TEXT.inMargin],
      [await setup([], body(0, 1), 'a.md'), NOTE_TEXT.cannotMake.place],
    ] as const) {
      expect(await h.s.makeNote(), text).toBe(false);
      expect([h.said, h.edits(), h.rejected]).toEqual([[text], [], []]);
    }
  });
});

describe('지우기', () => {
  test('번호 바로 뒤 Backspace와 바로 앞 Delete는 각주를 지우고 알린다. 되돌리기 한 번에 돌아온다', async () => {
    for (const back of [true, false]) {
      const { s, send, seen, notes, said } = await setup(ONE);
      await send(...(back ? [move('right'), { kind: 'backspace' } as const] : [{ kind: 'delete' } as const]));
      expect([seen(), said]).toEqual([['가나다', '라마바'], [NOTE_TEXT.dropped]]);
      expect([s.caret?.pos, s.caret?.after]).toEqual([body(0, 2), undefined]);
      await send({ kind: 'undo' });
      expect([seen(), notes()]).toEqual([['가나[1]다', '라마바'], ['하나']]);
    }
  });

  test('번호 앞 Backspace와 뒤 Delete는 지금처럼 글자를 지우고, 커서는 번호의 같은 쪽에 남는다', async () => {
    const { s, send, seen, said } = await setup(ONE);
    await send({ kind: 'backspace' });
    expect(seen()).toEqual(['가[1]다', '라마바']);
    expect(s.caret?.after).toBeUndefined();
    await send(move('right'), { kind: 'delete' });
    expect(seen()).toEqual(['가[1]', '라마바']);
    expect(s.caret?.after).toBe(100);
    await send({ kind: 'type', text: '뒤' }, { kind: 'backspace' }, { kind: 'type', text: '새' });
    expect([seen(), said]).toEqual([['가[1]새', '라마바'], []]);
  });

  test('낱말 지우기는 번호를 지우지도 넘지도 않는다', async () => {
    const { s, send, seen, said, edits } = await setup(ONE, body(0, 3));
    // 뒤에서 오면 번호 뒤에서 멈추고, 더 눌러도 그대로다.
    await send({ kind: 'backspace', by: 'wordLeft' }, { kind: 'backspace', by: 'wordLeft' });
    expect([seen(), s.caret?.after]).toEqual([['가나[1]', '라마바'], 100]);
    // 앞에서 와도 같다. 문단 끝의 번호 뒤에서는 다음 문단과 합친다.
    await send(move('left'), { kind: 'delete', by: 'wordRight' });
    expect([seen(), edits().length]).toEqual([['가나[1]', '라마바'], 1]);
    await send({ kind: 'move', motion: 'wordRight', extend: false }, { kind: 'delete', by: 'wordRight' });
    expect([seen(), said]).toEqual([['가나[1]라마바'], []]);
    // 줄 처음까지 지워도 커서 바로 앞의 번호는 남는다.
    await send({ kind: 'backspace', by: 'lineStart' });
    expect(seen()).toEqual(['[1]라마바']);
    await send({ kind: 'move', motion: 'wordRight', extend: false }, { kind: 'backspace', by: 'lineStart' });
    expect([seen(), s.caret?.after, said]).toEqual([['[1]라마바'], 100, []]);
  });

  test('문단 맨 앞의 번호 뒤에서 Backspace는 문단을 잇지 않고 각주를 지운다', async () => {
    const { send, seen } = await setup([{ mark: { para: 1, offset: 0 }, paras: ['  처음'] }], body(1, 0));
    await send(move('right'), { kind: 'backspace' });
    expect(seen()).toEqual(['가나다', '라마바']);
    await send({ kind: 'backspace' });
    expect(seen()).toEqual(['가나다라마바']);
  });

  test('안에서 지우면 본문의 그 자리로 나온다. 뒤 각주의 번호가 당겨진다', async () => {
    const { s, send, seen, notes, said } = await setup([...ONE, { mark: { para: 1, offset: 1 }, paras: ['  둘'] }]);
    await send({ kind: 'place', page: 0, x: FAKE_MODEL.originX + 31, y: FAKE_MODEL.pageHeight - FAKE_MODEL.originY - 2 * FAKE_MODEL.lineHeight + 5, extend: false });
    expect(s.caret?.pos).toEqual(inNote(0, 0, 3));
    expect(await s.dropNote()).toBe(true);
    expect([s.caret?.pos, s.zoneKind, seen(), notes(), said]).toEqual([body(0, 2), null, ['가나다', '라[1]마바'], ['둘'], [NOTE_TEXT.dropped]]);
    await send({ kind: 'type', text: '!' }, { kind: 'undo' }, { kind: 'undo' });
    expect(seen()).toEqual(['가나[1]다', '라[2]마바']);
  });

  test('각주 밖이거나 지울 수 없으면 지우기 전에 까닭을 말한다', async () => {
    const out = await setup(ONE);
    expect(await out.s.dropNote()).toBe(false);
    expect([out.said, out.edits()]).toEqual([[NOTE_TEXT.outside], []]);
    const { fake, id, s, send, said, edits } = await setup(ONE);
    await send({ kind: 'place', page: 0, x: FAKE_MODEL.originX + 31, y: FAKE_MODEL.pageHeight - FAKE_MODEL.originY - FAKE_MODEL.lineHeight + 5, extend: false });
    fake.lockParagraph(id, 0);
    expect(s.noteShut).toBeNull();
    await s.askNoteShut();
    expect(s.noteShut).toBe('locked');
    expect(await s.dropNote()).toBe(false);
    await s.leaveZone();
    await s.idle();
    expect(s.noteShut).toBeNull();
    await send({ kind: 'backspace' });
    expect([said, edits()]).toEqual([[NOTE_TEXT.cannotDrop.locked, NOTE_TEXT.cannotDrop.locked], []]);
  });
});

describe('번호 뒤에서 하는 다른 일', () => {
  test('화살표는 번호의 앞과 뒤에 한 번씩 선다', async () => {
    const { s, send } = await setup(ONE, body(0, 1));
    const spots: unknown[] = [];
    for (const m of ['right', 'right', 'right', 'left', 'left', 'left'] as const) {
      await send(move(m));
      spots.push([s.caret?.pos.offset, s.caret?.after]);
    }
    expect(spots).toEqual([[2, undefined], [2, 100], [3, undefined], [2, 100], [2, undefined], [1, undefined]]);
  });

  test('Enter는 번호를 앞 문단에 두고, 붙여 넣은 글도 번호 뒤에 들어간다', async () => {
    const { s, send, seen } = await setup(ONE);
    await send(move('right'), { kind: 'enter' });
    expect([seen(), s.caret?.pos]).toEqual([['가나[1]', '다', '라마바'], body(1, 0)]);
    await send({ kind: 'type', text: '!' });
    expect(seen()).toEqual(['가나[1]', '!다', '라마바']);
    const paste = await setup(ONE);
    await paste.send(move('right'), { kind: 'paste', text: '한 줄\n두 줄' });
    expect(paste.seen()).toEqual(['가나[1]한 줄', '두 줄다', '라마바']);
  });

  test('번호로 끝나는 문단에 Backspace로 다음 문단을 이으면 번호 뒤에서 이어 친다', async () => {
    const { s, send, seen } = await setup(ONE);
    await send(move('right'), { kind: 'enter' }, { kind: 'backspace' });
    expect([seen(), s.caret?.pos, s.caret?.after]).toEqual([['가나[1]다', '라마바'], body(0, 2), 100]);
    await send({ kind: 'type', text: '마' });
    expect(seen()).toEqual(['가나[1]마다', '라마바']);
    // 이은 문단이 번호로 시작하면 커서는 전처럼 그 앞이다.
    const next = await setup([{ mark: { para: 1, offset: 0 }, paras: ['  하나'] }], body(1, 0));
    await next.send({ kind: 'backspace' });
    expect([next.seen(), next.s.caret?.pos, next.s.caret?.after]).toEqual([['가나다[1]라마바'], body(0, 3), undefined]);
  });

  test('되돌리거나 다시 한 뒤에도 번호의 같은 쪽에서 이어 친다', async () => {
    const all = (extend = true) => ({ kind: 'move', motion: 'right', extend }) as const;
    // [이름, 앞서 하는 일, 되돌릴 일, 되돌린 뒤 이어 친 글, 다시 한 뒤 이어 친 글]
    const cases = [
      ['번호 뒤 Delete', [all(false)], [{ kind: 'delete' }], ['가나[1]마다'], ['가나[1]마']],
      ['번호 뒤부터 골라 지우기', [all(false), all()], [{ kind: 'delete' }], ['가나[1]마다'], ['가나[1]마']],
      ['번호 앞부터 골라 지우기', [all(), all()], [{ kind: 'delete' }], ['가나마[1]다'], ['가나[1]마']],
      ['번호 앞부터 골라 잘라내기', [all(), all()], [{ kind: 'cut' }], ['가나마[1]다'], ['가나[1]마']],
      ['번호 뒤부터 골라 쪽 나누기', [all(false), all()], [{ kind: 'pageBreak' }], ['가나[1]마다'], null],
      ['번호 앞부터 골라 쪽 나누기', [all(), all()], [{ kind: 'pageBreak' }], ['가나마[1]다'], null],
      ['번호 뒤부터 바꿔 치기', [all(false), all()], [{ kind: 'type', text: '새' }], ['가나[1]마다'], ['가나[1]새마']],
      ['번호 앞부터 바꿔 치기', [all(), all()], [{ kind: 'type', text: '새' }], ['가나마[1]다'], ['가나새마[1]']],
      ['번호로 끝나는 문단에 잇기', [all(false), { kind: 'enter' }], [{ kind: 'backspace' }], ['가나[1]', '마다'], ['가나[1]마다']],
    ] as const;
    for (const [name, first, act, undone, redone] of cases) {
      for (const redo of redone ? [false, true] : [false]) {
        const { send, seen } = await setup(ONE);
        await send(...first);
        await send(...act);
        await send({ kind: 'undo' }, ...(redo ? [{ kind: 'redo' } as const] : []), { kind: 'type', text: '마' });
        expect(seen().slice(0, -1), `${name} 다시=${redo}`).toEqual(redo ? redone : undone);
      }
    }
  });

  test('각주가 든 문단을 걸쳐 지우면 각주도 사라지고 뒤 번호가 당겨진다', async () => {
    const all: FakeNote[] = [[0, 0, '하나'], [0, 2, '둘'], [1, 1, '셋']].map(([para, offset, t]) => ({ mark: { para: Number(para), offset: Number(offset) }, paras: [`  ${t}`] }));
    const { fake, id, send, seen, notes } = await setup(all, body(0, 1));
    await send({ kind: 'enter' });
    expect(seen()).toEqual(['[1]가', '나[2]다', '라[3]마바']);
    await fake.docEdit(id, [{ kind: 'DeleteRange', from: body(0, 1), to: body(2, 1) }]);
    expect([seen(), notes()]).toEqual([['[1]가[2]마바'], ['하나', '셋']]);
    await fake.docUndo(id);
    expect([seen(), notes()]).toEqual([['[1]가', '나[2]다', '라[3]마바'], ['하나', '둘', '셋']]);
  });

  test('번호 뒤부터 고른 글을 바꿔 쳐도 번호 뒤다', async () => {
    const { send, seen } = await setup(ONE);
    await send(move('right'), { kind: 'move', motion: 'right', extend: true }, { kind: 'type', text: '새' });
    expect(seen()).toEqual(['가나[1]새', '라마바']);
  });

  test('번호 뒤부터 고른 글 위에서 한글을 조합해도 번호 뒤다', async () => {
    const { fake, s, send, seen } = await setup(ONE);
    await send(move('right'), { kind: 'move', motion: 'right', extend: true });
    await send({ kind: 'compose', text: 'ㅈ' }, { kind: 'compose', text: '자' });
    const composes = fake.calls.filter((c) => c.name === 'doc_compose').map((c) => c.args as { at: TextPos; after?: number });
    expect(composes.map((c) => [c.at, c.after])).toEqual(composes.map(() => [body(0, 2), 100]));
    await send({ kind: 'type', text: '자' }, { kind: 'type', text: '리' });
    expect([composes.length > 0, seen(), s.caret?.after]).toEqual([true, ['가나[1]자리', '라마바'], undefined]);
  });

  test('번호 뒤부터 고른 글을 지우거나 잘라낸 뒤 이어 치고 붙인 글도 번호 뒤다', async () => {
    for (const kind of ['delete', 'backspace', 'cut'] as const) {
      const { s, send, seen } = await setup(ONE);
      await send(move('right'), { kind: 'move', motion: 'right', extend: true }, { kind });
      expect([kind, seen(), s.caret?.after]).toEqual([kind, ['가나[1]', '라마바'], 100]);
      await send({ kind: 'type', text: '새' }, { kind: 'paste', text: ' 글' });
      expect([kind, seen()]).toEqual([kind, ['가나[1]새 글', '라마바']]);
    }
  });

  test('고른 글만 지울 때도 번호의 어느 쪽에서부터 골랐는지 빈 넣기로 말한다', async () => {
    const cut = { kind: 'DeleteRange', from: body(0, 2), to: body(0, 3) };
    const [front, behind] = [{ kind: 'InsertText', at: body(0, 2), text: '' }, { kind: 'InsertTextAfter', at: body(0, 2), control: 100, text: '' }];
    const more = { kind: 'move', motion: 'right', extend: true } as const;
    for (const [from, put] of [[more, front], [move('right'), behind]] as const) {
      for (const kind of ['delete', 'backspace', 'cut', 'eraseSelection', 'pageBreak'] as const) {
        const { send, edits } = await setup(ONE);
        await send(from, more, { kind });
        const page = kind === 'pageBreak' ? [{ kind: 'PageBreak', at: body(0, 2), on: true }] : [];
        expect(edits(), kind).toEqual([[cut, put, ...page]]);
      }
    }
  });

  test('번호 뒤부터 고른 글을 지운 뒤의 Backspace는 번호 앞 글자가 아니라 각주를 지운다', async () => {
    const { send, seen, said } = await setup(ONE);
    await send(move('right'), { kind: 'move', motion: 'right', extend: true }, { kind: 'backspace' }, { kind: 'backspace' });
    expect([seen(), said]).toEqual([['가나', '라마바'], [NOTE_TEXT.dropped]]);
  });

  test('behindNote: 번호 뒤가 아니면 그대로, 뒤면 첫 넣기나 나누기만 바꾼다', () => {
    const cmds = textToCmds(body(0, 2), '가\n나');
    expect(behindNote(cmds, undefined)).toBe(cmds);
    expect(behindNote(cmds, 7)).toEqual([{ kind: 'InsertTextAfter', at: body(0, 2), control: 7, text: '가' }, ...cmds.slice(1)]);
    const cut: EditCmd = { kind: 'DeleteRange', from: body(0, 2), to: body(0, 3) };
    expect(behindNote([cut], 7)).toEqual([cut]);
    expect(behindNote([cut, { kind: 'SplitParagraph', at: body(0, 2) }], 7).map((c) => c.kind)).toEqual([
      'DeleteRange', 'InsertTextAfter', 'SplitParagraph', 'DeleteRange', 'InsertText',
    ]);
  });
});
