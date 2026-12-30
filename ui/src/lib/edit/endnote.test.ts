// 이미 있는 미주의 글 고치기(M5 18절): 편집 세션의 규칙. 화면 쪽은 view/DocView.endnote.test.ts. 각주와 같은 길은 note.test.ts가 본다.
import { afterEach, describe, expect, test } from 'vitest';
import type { BackendError } from '../backend';
import { FakeBackend, FAKE_MODEL, type FakeNote } from '../backend.fake';
import type { EditCmd, EndnoteShut, TextPos } from '../protocol';
import { EditorSession } from './editor.svelte';
import { ENDNOTE_TEXT, noObjectsIn, refusedIn } from './zoneText';

const body = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const inNote = (para: number, offset: number): TextPos => ({ section: 0, para: 1, offset, cell: [{ control: 100, cell: 0, para }] });
let live: EditorSession[] = [];
afterEach(() => {
  live.forEach((s) => s.dispose());
  live = [];
});

const X = (col: number) => FAKE_MODEL.originX + col * FAKE_MODEL.charWidth + 1;
/** 미주 두 줄의 y(위에서부터). */
const Y = [2, 1].map((n) => FAKE_MODEL.pageHeight - FAKE_MODEL.originY - n * FAKE_MODEL.lineHeight + 5);

/** 문단 1의 글자 2에 두 문단짜리 미주. */
async function setup(more: Partial<FakeNote> = {}) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  fake.setNotes(id, [{ mark: { para: 1, offset: 2 }, paras: ['  첫 미주', '이어서'], end: true, ...more }]);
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
  const edits = () => fake.calls.filter((c) => c.name === 'doc_edit').length;
  return { fake, id, s, rejected, said, press, send, edits, text: () => fake.marginTextOf(id, 'note0') };
}

test('누르고 바로 친다. 조합·Enter·지우기·되돌리기가 되고, 나오면 본문의 그 번호 자리다', async () => {
  const { fake, id, s, press, send, text, said, rejected } = await setup();
  await press(4, 0);
  expect([s.caret?.pos, s.zoneKind, s.zone]).toEqual([inNote(0, 4), 'endnote', null]);
  await send({ kind: 'compose', text: '하' });
  await send({ kind: 'type', text: '한' }, { kind: 'enter' });
  expect(text()).toEqual(['  첫 한', '미주', '이어서']);
  await send({ kind: 'backspace' }, { kind: 'backspace' });
  expect(text()).toEqual(['  첫 미주', '이어서']);
  for (let i = 0; i < 4; i++) await send({ kind: 'undo' });
  expect(text()).toEqual(['  첫 미주', '이어서']);
  await press(1, 1);
  await s.leaveZone();
  expect([s.caret?.pos, s.zoneKind]).toEqual([body(1, 2), null]);
  expect(s.returned).toBe(s.caret);
  await send({ kind: 'type', text: '끝' });
  expect([fake.textOf(id), said, rejected]).toEqual([['가나다', '라마끝바'], [], []]);
});

test('밖으로 끌면 그쪽 끝까지만 고르고, 본문에서 시작해 미주 위로 끌면 고른 것이 그대로다', async () => {
  const { s, press, send } = await setup();
  await press(4, 0);
  await send({ kind: 'extendTo', page: 0, x: X(1), y: 80 });
  expect([s.selectionText, s.zoneKind]).toEqual(['첫 ', 'endnote']);
  await send({ kind: 'selectAll' });
  expect(s.selectionText).toBe('첫 미주\n이어서');
  await send({ kind: 'place', page: 0, x: X(0), y: 75, extend: false }, { kind: 'extendTo', page: 0, x: X(2), y: 95 });
  await press(3, 0, true);
  expect([s.selectionText, s.zoneKind]).toEqual(['가나다\n라마', null]);
});

/** 문단 0과 1, 2에 미주 하나씩. 오른쪽 단(x 400부터)은 위에서부터 셋째 미주, 왼쪽 단 위(y 300까지)는 본문이다. */
async function columns() {
  const h = await setup();
  h.fake.setNotes(h.id, [0, 1, 1].map((para, i) => ({ mark: { para, offset: i }, paras: [`  미주 ${i}`, '가운데', '이어서'], end: true })));
  const real = h.fake.docHit.bind(h.fake);
  const last = FAKE_MODEL.pageHeight - FAKE_MODEL.originY - 3 * FAKE_MODEL.lineHeight + 5;
  h.fake.docHit = (id, page, x, y) => real(id, page, x > 400 ? x - 400 : x, x > 400 ? last : y);
  const y = (note: number, line: number) => last - (6 - 3 * note - line) * FAKE_MODEL.lineHeight;
  const drag = (x: number, at: number) => h.send({ kind: 'extendTo', page: 0, x, y: at });
  return { ...h, y, drag };
}

test('두 단에서 옆 단의 다음 미주로 끌면 끝까지, 앞 미주로 끌면 처음까지 고른다. 되풀이해 물어도 같다', async () => {
  const { s, send, y, drag } = await columns();
  await send({ kind: 'place', page: 0, x: X(3), y: y(1, 0), extend: false });
  expect(s.caret?.pos.cell[0].control).toBe(101);
  for (const at of [90, 90, y(1, 1), y(0, 0), 900]) {
    await drag(400 + X(3), at);
    expect([at, s.selectionText]).toEqual([at, '주 1\n가운데\n이어서']);
  }
  for (const at of [y(0, 1), y(0, 0), y(0, 0), 80, 80]) {
    await drag(X(1), at);
    expect([at, s.selectionText]).toEqual([at, '미']);
  }
});

test('글이 없는 곳으로 끌면 누르기 시작한 줄보다 위인지 아래인지로 정하고, 되풀이해도 뒤집히지 않는다', async () => {
  const { fake, s, send, y, drag } = await columns();
  await send({ kind: 'place', page: 0, x: X(3), y: y(1, 0), extend: false });
  fake.docHit = async () => null;
  for (const at of [y(1, 1), y(1, 1), y(1, 1) - 1]) {
    await drag(X(1), at);
    expect(s.selectionText).toBe('주 1\n가운데\n이어서');
  }
  await drag(X(1), y(0, 1));
  expect(s.selectionText).toBe('미');
});

test('본문에만 놓는 누르기는 미주에 들어가지도 까닭을 말하지도 않는다', async () => {
  for (const shut of [undefined, 'place', 'layout', 'object', 'locked'] as const) {
    const { s, send, said } = await setup({ shut, locked: shut !== undefined });
    await send({ kind: 'place', page: 0, x: X(4), y: Y[0], extend: false, body: true });
    expect([shut, s.caret?.pos, s.zoneKind, said]).toEqual([shut, body(0, 3), null, []]);
    await send({ kind: 'place', page: 0, x: X(1), y: 85, extend: false, body: true });
    expect(s.caret?.pos).toEqual(body(0, 1));
  }
});

describe('고칠 수 없는 미주', () => {
  test.each<EndnoteShut>(['place', 'layout'])('%s: 들어가지 않고 까닭을 한 줄로 말한다', async (shut) => {
    const { s, press, said, edits } = await setup({ shut });
    await press(4, 0);
    expect([s.caret?.pos, s.zoneKind, said, edits()]).toEqual([body(0, 3), null, [ENDNOTE_TEXT.shut[shut]], 0]);
    await press(4, 0, true);
    expect([s.caret?.pos, s.hasSelection]).toEqual([body(0, 3), false]);
  });

  test.each<EndnoteShut>(['object', 'locked'])('%s: 커서는 서서 고르고 복사할 수 있다. 치기 전에 까닭을 말하고 같은 문단에서는 되풀이하지 않는다', async (shut) => {
    const { s, press, send, said } = await setup({ shut, locked: true });
    await press(4, 0);
    expect([s.zoneKind, said]).toEqual(['endnote', [ENDNOTE_TEXT.shut[shut]]]);
    await press(3, 0);
    expect(said).toHaveLength(1);
    await press(1, 1);
    expect(said).toHaveLength(2);
    await send({ kind: 'selectAll' });
    expect(s.selectionText).toBe('첫 미주\n이어서');
  });

  test('머리말에 있다가 눌러도 머리말에 남지 않는다', async () => {
    const { fake, id, s, press, said } = await setup({ shut: 'layout' });
    fake.setMargin(id, 'header', { paras: ['머리말'] });
    expect(await s.enterZone(0, 'header')).toBe('in');
    await press(4, 0);
    expect([s.zoneKind, s.caret?.pos, said]).toEqual([null, body(0, 3), [ENDNOTE_TEXT.shut.layout]]);
  });
});

test('아직 안 되는 일은 핵심부에 보내지 않고 미주의 말로 까닭을 말한다', async () => {
  const { s, press, send, said, edits, rejected } = await setup();
  await press(4, 0);
  await send({ kind: 'selectAll' });
  const at = { start: body(0, 0), end: body(0, 0) };
  expect(await s.format({ kind: 'FormatChars', ...at, props: { bold: true } } as unknown as EditCmd)).toBeNull();
  expect(await s.addPending({ bold: true })).toBe(false);
  expect(await s.format({ kind: 'ApplyStyle', ...at, style: 1 })).toBeNull();
  expect(await s.pageBreak()).toBe(false);
  expect(await s.makeNote()).toBe(false);
  expect(said).toEqual([ENDNOTE_TEXT.shape, ENDNOTE_TEXT.shape, ENDNOTE_TEXT.shape, ENDNOTE_TEXT.pageBreak, ENDNOTE_TEXT.note]);
  expect([edits(), rejected, s.selectionText]).toEqual([0, [], '첫 미주\n이어서']);
  for (const what of ['style', 'pageBreak', 'pageSetup', 'ai', 'summary'] as const) expect(refusedIn('endnote', what)).toMatch(/^미주/);
  for (const what of ['table', 'picture'] as const) expect(noObjectsIn('endnote', what)).toMatch(/^미주/);
});
