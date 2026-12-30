// 이미 있는 각주의 글(N6 ①)과 모양(N6 ③) 고치기: 편집 세션의 규칙. 화면 쪽은 view/DocView.note.test.ts.
import { afterEach, describe, expect, test } from 'vitest';
import type { BackendError } from '../backend';
import { FakeBackend, FAKE_MODEL, type FakeNote } from '../backend.fake';
import type { EditCmd, TextPos } from '../protocol';
import { EditorSession } from './editor.svelte';
import { inTableCell, NOTE_TEXT, noObjectsIn, refusedIn, ZONE_TEXT } from './zoneText';

const body = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const inNote = (note: number, host: number, para: number, offset: number): TextPos => ({
  section: 0, para: host, offset, cell: [{ control: 100 + note, cell: 0, para }],
});
let live: EditorSession[] = [];
afterEach(() => {
  live.forEach((s) => s.dispose());
  live = [];
});

/** 본문 문단 0의 글자 1과 문단 1의 글자 2에 각주. 둘째 각주는 두 문단이다. */
const NOTES: FakeNote[] = [
  { mark: { para: 0, offset: 1 }, paras: ['  첫 각주'] },
  { mark: { para: 1, offset: 2 }, paras: ['  둘째', '이어서'] },
];
const FOOT = FAKE_MODEL.pageHeight - FAKE_MODEL.originY;
/** 각주 줄 셋의 y(위에서부터). */
const Y = [3, 2, 1].map((n) => FOOT - n * FAKE_MODEL.lineHeight + 5);
const X = (col: number) => FAKE_MODEL.originX + col * FAKE_MODEL.charWidth + 1;

async function setup(notes = NOTES) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  fake.setNotes(id, notes);
  const rejected: BackendError[] = [];
  const said: string[] = [];
  const s = new EditorSession(fake, id, () => {}, undefined, (e) => rejected.push(e));
  s.onNote = (m) => said.push(m);
  live.push(s);
  await s.caretAt(body(0, 3));
  const press = async (col: number, row: number, extend = false) => {
    s.dispatch({ kind: 'place', page: 0, x: X(col), y: Y[row], extend });
    await s.idle();
  };
  const send = async (...is: Parameters<EditorSession['dispatch']>[0][]) => {
    is.forEach((i) => s.dispatch(i));
    await s.idle();
  };
  return { fake, id, s, rejected, said, press, send, text: (i: number) => fake.marginTextOf(id, `note${i}`) };
}

describe('들어가고 나오기', () => {
  test('한 번 누르면 그 각주에 커서가 선다. 머리말의 띠·정리·표 칸 일은 딸려 오지 않는다', async () => {
    const { fake, s, press } = await setup();
    await press(3, 1);
    expect(s.caret).toMatchObject({ zone: 'footnote', pos: inNote(1, 1, 0, 3) });
    expect([s.zoneKind, s.zone, s.zonePage, s.inCell, inTableCell(s.caret)]).toEqual(['footnote', null, null, false, false]);
    expect(fake.calls.some((c) => c.name === 'doc_zone')).toBe(false);
  });

  test('나오면 본문의 그 각주 번호 자리다. 다른 각주로 옮겨 갔으면 옮겨 간 각주의 것이다', async () => {
    const { s, press } = await setup();
    await press(3, 0);
    await s.leaveZone();
    expect([s.caret?.pos, s.zoneKind]).toEqual([body(0, 1), null]);
    await press(3, 0);
    await press(1, 2);
    expect(s.caret?.pos).toEqual(inNote(1, 1, 1, 1));
    await s.leaveZone();
    expect(s.caret?.pos).toEqual(body(1, 2));
    expect(s.returned).toBe(s.caret);
  });

  test('나와서 이어 치면 본문에 들어간다', async () => {
    const { fake, id, s, press, send, text } = await setup();
    await press(5, 1);
    await send({ kind: 'type', text: '!' });
    await s.leaveZone();
    await send({ kind: 'type', text: '끝' });
    expect([text(1)[0], fake.textOf(id)]).toEqual(['  둘째!', ['가나다', '라마끝바']]);
  });

  test('각주에서 머리말로 갔다 나오면 그 각주의 번호로 돌아온다', async () => {
    const { fake, id, s, press } = await setup();
    fake.setMargin(id, 'header', { paras: ['머리말'] });
    await press(3, 1);
    expect(await s.enterZone(0, 'header')).toBe('in');
    await s.leaveZone();
    expect(s.caret?.pos).toEqual(body(1, 2));
  });
});

describe('그 안에서 고치기', () => {
  test('치기·조합·Enter·붙여넣기·지우기·되돌리기가 본문과 같은 길로 간다', async () => {
    const { s, press, send, text, rejected } = await setup();
    await press(0, 0); // 번호를 눌러도 그 뒤다
    expect(s.caret?.pos.offset).toBe(2);
    await send({ kind: 'type', text: 'A' }, { kind: 'compose', text: '하' });
    await send({ kind: 'compose', text: '한' });
    await send({ kind: 'type', text: '한' });
    expect(text(0)).toEqual(['  A한첫 각주']);
    await send({ kind: 'enter' });
    expect(text(0)).toEqual(['  A한', '첫 각주']);
    await send({ kind: 'backspace' }, { kind: 'backspace' });
    expect(text(0)).toEqual(['  A첫 각주']);
    await send({ kind: 'paste', text: '가\n나' });
    expect(text(0)).toEqual(['  A가', '나첫 각주']);
    for (let i = 0; i < 8; i++) await send({ kind: 'undo' });
    expect(text(0)).toEqual(['  첫 각주']);
    await send({ kind: 'enter', soft: true });
    expect(text(0)).toEqual(['  \n첫 각주']);
    await send({ kind: 'undo' });
    expect([text(1), rejected]).toEqual([['  둘째', '이어서'], []]);
    expect(s.zoneKind).toBe('footnote');
  });

  test('번호는 지워지지 않는다: 맨 앞의 Backspace는 아무 일도 없고, 모두 골라 지워도 남는다', async () => {
    const { fake, s, press, send, text, rejected } = await setup();
    await press(2, 1);
    const edits = () => fake.calls.filter((c) => c.name === 'doc_edit').length;
    await send({ kind: 'backspace' });
    expect(edits()).toBe(0);
    await send({ kind: 'selectAll' });
    expect(s.selectionText).toBe('둘째\n이어서');
    await send({ kind: 'backspace' });
    expect(text(1)).toEqual(['  ']);
    await send({ kind: 'backspace' }, { kind: 'type', text: '새 글' });
    expect([text(1), rejected]).toEqual([['  새 글'], []]);
  });

  test('낱말로 지우고 되돌린다. 번호 앞으로는 가지 않는다', async () => {
    const { s, press, send, text } = await setup();
    await press(2, 0);
    await send({ kind: 'move', motion: 'lineEnd', extend: false }, { kind: 'backspace', by: 'wordLeft' }, { kind: 'backspace', by: 'wordLeft' });
    expect([text(0), s.caret?.pos]).toEqual([['  '], inNote(0, 0, 0, 2)]);
    await send({ kind: 'backspace', by: 'wordLeft' }, { kind: 'backspace', by: 'lineStart' }, { kind: 'move', motion: 'wordLeft', extend: false });
    expect([text(0), s.caret?.pos]).toEqual([['  '], inNote(0, 0, 0, 2)]);
    await send({ kind: 'undo' }, { kind: 'undo' });
    expect(text(0)).toEqual(['  첫 각주']);
  });

  test('화살표는 각주 안에서만 움직인다', async () => {
    const { s, press, send } = await setup();
    await press(3, 1);
    for (const motion of ['up', 'up', 'left', 'left', 'lineStart', 'docStart'] as const) await send({ kind: 'move', motion, extend: false });
    expect(s.caret?.pos).toEqual(inNote(1, 1, 0, 2));
    for (const motion of ['down', 'down', 'docEnd', 'right'] as const) await send({ kind: 'move', motion, extend: false });
    expect(s.caret?.pos).toEqual(inNote(1, 1, 1, 3));
  });
});

describe('끌기', () => {
  test('각주 밖으로 끌면 그쪽 끝까지만 고르고, 커서는 각주에 남는다', async () => {
    const { s, press, send, rejected } = await setup();
    await press(3, 1);
    await send({ kind: 'extendTo', page: 0, x: X(1), y: 80 }); // 본문
    expect([s.selectionText, s.zoneKind]).toEqual(['둘', 'footnote']);
    await send({ kind: 'extendTo', page: 0, x: X(2), y: Y[0] }); // 앞 각주
    expect(s.selectionText).toBe('둘');
    await send({ kind: 'extendTo', page: 0, x: X(2), y: Y[2] });
    expect(s.selectionText).toBe('째\n이어');
    await send({ kind: 'extendTo', page: 0, x: X(2), y: FOOT + 30 }); // 글이 없는 아래
    expect(s.selectionText).toBe('째\n이어서');
    expect([s.selection?.anchor, s.error, rejected]).toEqual([inNote(1, 1, 0, 3), null, []]);
  });

  test('여러 줄 각주를 끌다 옆의 종이 여백으로 벗어나면 그 줄까지만 고른다. 되풀이해도 같다', async () => {
    const { fake, s, send } = await setup([{ mark: { para: 0, offset: 1 }, paras: ['  첫 각주', '둘째 줄', '셋째 줄', '넷째 줄'] }]);
    // 각주 영역의 좌우 밖은 본문 자리가 답이다(핵심부와 같다).
    const real = fake.docHit.bind(fake);
    const [left, right] = [FAKE_MODEL.originX - 20, 700];
    fake.docHit = (id, page, x, y) => real(id, page, x, x < FAKE_MODEL.originX || x > 600 ? 80 : y);
    const y = (row: number) => FOOT - (4 - row) * FAKE_MODEL.lineHeight + 5;
    await send({ kind: 'place', page: 0, x: X(3), y: y(0), extend: false }, { kind: 'extendTo', page: 0, x: X(3), y: y(1) });
    for (const [x, at, want] of [
      [right, y(1), ' 각주\n둘째 줄'],
      [right, y(1), ' 각주\n둘째 줄'],
      [left, y(2), ' 각주\n둘째 줄\n'],
      [left, y(0), '첫'],
      [right, 80, '첫'],
      [right, FOOT + 30, ' 각주\n둘째 줄\n셋째 줄\n넷째 줄'],
    ] as const) {
      await send({ kind: 'extendTo', page: 0, x, y: at });
      expect([x, at, s.selectionText]).toEqual([x, at, want]);
    }
    expect(s.zoneKind).toBe('footnote');
  });

  test('본문에서 시작해 각주 위로 끌면 고른 것이 그대로다', async () => {
    const { s, send, press } = await setup();
    await send({ kind: 'place', page: 0, x: X(0), y: 75, extend: false }, { kind: 'extendTo', page: 0, x: X(2), y: 95 });
    expect(s.selectionText).toBe('가나다\n라마');
    await press(3, 1, true);
    expect([s.selectionText, s.zoneKind]).toEqual(['가나다\n라마', null]);
  });
});

describe('글자와 문단 모양', () => {
  const chars = (props: object) => ({ kind: 'FormatChars', start: body(0, 0), end: body(0, 0), props }) as unknown as EditCmd;
  const bold = async (fake: FakeBackend, id: string, start: TextPos, end: TextPos) => (await fake.docFormat(id, start, end)).chars.bold;

  test('고른 글에 입히고 고른 것은 남는다. 본문과 다른 각주는 그대로고 되돌리기 한 번이다', async () => {
    const { fake, id, s, press, send, text, said, rejected } = await setup();
    await press(3, 1);
    await send({ kind: 'selectAll' });
    expect(s.formatRange()).toEqual({ start: inNote(1, 1, 0, 2), end: inNote(1, 1, 1, 3) });
    expect(await s.format(chars({ bold: true }))).not.toBeNull();
    expect([s.selectionText, s.zoneKind, text(1)]).toEqual(['둘째\n이어서', 'footnote', ['  둘째', '이어서']]);
    expect(await bold(fake, id, inNote(1, 1, 0, 2), inNote(1, 1, 1, 3))).toBe(true);
    // 번호의 모양은 그대로다.
    expect(await bold(fake, id, inNote(1, 1, 0, 0), inNote(1, 1, 0, 2))).toBe(false);
    expect([await bold(fake, id, inNote(0, 0, 0, 2), inNote(0, 0, 0, 6)), await bold(fake, id, body(1, 0), body(1, 3))]).toEqual([false, false]);
    await send({ kind: 'undo' });
    expect(await bold(fake, id, inNote(1, 1, 0, 2), inNote(1, 1, 1, 3))).toBe(false);
    await send({ kind: 'redo' });
    expect(await bold(fake, id, inNote(1, 1, 0, 2), inNote(1, 1, 1, 3))).toBe(true);
    expect([said, rejected]).toEqual([[], []]);
  });

  test('선택 없이 켠 모양은 다음에 친 글에 입고, 각주를 나가면 풀린다', async () => {
    const { fake, id, s, press, send, text, rejected } = await setup();
    await press(6, 0);
    expect(await s.addPending({ bold: true })).toBe(true);
    await send({ kind: 'type', text: '굵게' });
    expect(text(0)).toEqual(['  첫 각주굵게']);
    expect([await bold(fake, id, inNote(0, 0, 0, 6), inNote(0, 0, 0, 8)), await bold(fake, id, inNote(0, 0, 0, 2), inNote(0, 0, 0, 6))]).toEqual([true, false]);
    await send({ kind: 'undo' });
    expect(text(0)).toEqual(['  첫 각주']);
    expect(await s.addPending({ bold: true })).toBe(true);
    await s.leaveZone();
    await send({ kind: 'type', text: '끝' });
    expect(await bold(fake, id, body(0, 1), body(0, 2))).toBe(false);
    expect(rejected).toEqual([]);
  });

  test('문단 모양은 커서가 든 각주 문단에 입는다', async () => {
    const { fake, id, s, press } = await setup();
    await press(1, 2);
    const cmd = { kind: 'FormatParas', start: body(0, 0), end: body(0, 0), props: { align: 'center' } } as unknown as EditCmd;
    expect(await s.format(cmd)).not.toBeNull();
    const align = async (at: TextPos) => (await fake.docFormat(id, at, at)).paras.align;
    expect([await align(inNote(1, 1, 1, 0)), await align(inNote(1, 1, 0, 2)), await align(body(1, 0))]).toEqual(['center', 'justify', 'justify']);
  });
});

describe('아직 안 되는 일', () => {
  test('스타일과 쪽 나누기는 핵심부에 보내지 않고 까닭을 말한다', async () => {
    const { fake, s, press, send, said, rejected } = await setup();
    await press(3, 1);
    await send({ kind: 'selectAll' });
    const edits = () => fake.calls.filter((c) => c.name === 'doc_edit').length;
    expect(await s.format({ kind: 'ApplyStyle', start: body(0, 0), end: body(0, 0), style: 1 })).toBeNull();
    expect(await s.pageBreak()).toBe(false);
    expect([edits(), rejected]).toEqual([0, []]);
    expect(said).toEqual([NOTE_TEXT.style, NOTE_TEXT.pageBreak]);
    expect(s.selectionText).toBe('둘째\n이어서');
  });

  test('각주와 머리말은 저마다의 말로 까닭을 말한다', () => {
    for (const what of ['table', 'picture'] as const) {
      expect(noObjectsIn('footnote', what)).toMatch(/^각주/);
      expect([noObjectsIn('header', what), noObjectsIn('footer', what)]).toEqual([ZONE_TEXT[what], ZONE_TEXT[what]]);
    }
    for (const what of ['style', 'pageBreak', 'pageSetup', 'ai', 'summary'] as const) {
      expect(refusedIn('footnote', what)).toMatch(/^각주/);
      expect([refusedIn('header', what), refusedIn('footer', what)]).toEqual([ZONE_TEXT[what], ZONE_TEXT[what]]);
    }
  });

  test('잠긴 각주를 고치면 거절이 알려지고 커서는 각주에 남는다', async () => {
    const { s, send, text, rejected } = await setup([{ ...NOTES[0], locked: true }]);
    s.dispatch({ kind: 'place', page: 0, x: X(3), y: Y[2], extend: false });
    await send({ kind: 'type', text: '가' });
    expect(rejected.map((e) => e.code)).toEqual(['PART_LOCKED']);
    expect([text(0), s.zoneKind, s.caret?.pos.offset]).toEqual([['  첫 각주'], 'footnote', 3]);
  });
});
