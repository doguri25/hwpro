// 본문에 붙은 글상자의 글 고치기: 편집 세션의 규칙. 화면 쪽은 view/DocView.box.test.ts.
import { afterEach, describe, expect, test } from 'vitest';
import type { BackendError } from '../backend';
import { FakeBackend, FAKE_MODEL, type FakeBox } from '../backend.fake';
import type { TextPos } from '../protocol';
import { EditorSession } from './editor.svelte';
import { BOX_TEXT, inTableCell, isMargin } from './zoneText';

const body = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const inBox = (para: number, offset: number): TextPos => ({ section: 0, para: 1, offset, cell: [{ control: 80, cell: 0, para }] });
let live: EditorSession[] = [];
afterEach(() => {
  live.forEach((s) => s.dispose());
  live = [];
});

/** 본문 문단 1의 글자 2에 달린 두 줄짜리 상자(보이는 줄은 셋). */
const BOX: FakeBox = { mark: { para: 1, offset: 2 }, paras: ['상자 글', '둘째'], frame: { x: 300, y: 400, lines: 3 } };
const X = (col: number) => BOX.frame.x + col * FAKE_MODEL.charWidth + 1;
const Y = (row: number) => BOX.frame.y + row * FAKE_MODEL.lineHeight + 5;

async function setup(box = BOX) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  fake.setBox(id, box);
  const rejected: BackendError[] = [];
  const said: string[] = [];
  const s = new EditorSession(fake, id, () => {}, undefined, (e) => rejected.push(e));
  s.onNote = (m) => said.push(m);
  live.push(s);
  await s.caretAt(body(0, 3));
  const press = async (col: number, row: number, extend = false) => {
    s.dispatch({ kind: 'place', page: 0, x: X(col), y: Y(row), extend });
    await s.idle();
  };
  const send = async (...is: Parameters<EditorSession['dispatch']>[0][]) => {
    is.forEach((i) => s.dispatch(i));
    await s.idle();
  };
  return { fake, id, s, rejected, said, press, send, text: () => fake.marginTextOf(id, 'box') };
}

test('한 번 누르면 상자에 커서가 선다. 머리말의 일도 표 칸의 일도 딸려 오지 않는다', async () => {
  const { fake, s, press } = await setup();
  await press(3, 0);
  expect(s.caret).toMatchObject({ zone: 'textBox', pos: inBox(0, 3) });
  expect([s.zoneKind, s.zone, s.zonePage, s.inCell, inTableCell(s.caret), isMargin(s.zoneKind)]).toEqual(['textBox', null, null, false, false, false]);
  expect(fake.calls.some((c) => c.name === 'doc_zone')).toBe(false);
});

test('상자의 글에도 링크를 걸고 책갈피를 단다', async () => {
  const { fake, id, s, press } = await setup();
  await press(1, 0);
  expect(await s.anchor({ act: 'link', address: 'https://example.com' })).toBe('linked');
  expect((await fake.docFormat(id, inBox(0, 1), inBox(0, 1))).link).toBe('https://example.com');
  expect(await s.anchor({ act: 'mark', name: '상자 안' })).toBe('marked');
  expect((await fake.docBookmarks(id)).bookmarks).toMatchObject([{ name: '상자 안', at: inBox(0, 1) }]);
  expect(s.zoneKind).toBe('textBox');
});

test('나오면 그 도형이 달린 본문 자리다. 이어 치면 본문에 들어간다', async () => {
  const { fake, id, s, press, send, text } = await setup();
  await press(4, 0);
  await send({ kind: 'type', text: '!' });
  await s.leaveZone();
  expect([s.caret?.pos, s.caret?.after, s.zoneKind]).toEqual([body(1, 2), undefined, null]);
  expect(s.returned).toBe(s.caret);
  await send({ kind: 'type', text: '끝' });
  expect([text(), fake.textOf(id)]).toEqual([['상자 글!', '둘째'], ['가나다', '라마끝바']]);
});

test('치기·조합·Enter·붙여넣기·지우기·되돌리기가 본문과 같은 길로 간다', async () => {
  const { s, press, send, text, rejected, said } = await setup();
  await press(0, 0);
  await send({ kind: 'type', text: 'A' }, { kind: 'compose', text: '하' });
  await send({ kind: 'compose', text: '한' });
  await send({ kind: 'type', text: '한' });
  expect(text()).toEqual(['A한상자 글', '둘째']);
  await send({ kind: 'enter' });
  expect(text()).toEqual(['A한', '상자 글', '둘째']);
  await send({ kind: 'backspace' }, { kind: 'backspace' });
  expect(text()).toEqual(['A상자 글', '둘째']);
  await send({ kind: 'paste', text: '가\n나' });
  expect(text()).toEqual(['A가', '나상자 글', '둘째']);
  for (let i = 0; i < 8; i++) await send({ kind: 'undo' });
  expect([text(), rejected, said, s.zoneKind]).toEqual([['상자 글', '둘째'], [], [], 'textBox']);
});

test('끌기와 Shift 고르기는 그 상자 안에 머문다. 본문에서 상자 위로 끌어도 고른 것은 그대로다', async () => {
  const { s, press, send } = await setup();
  await press(1, 0);
  await press(2, 1, true);
  expect([s.selection?.anchor, s.selection?.focus]).toEqual([inBox(0, 1), inBox(1, 2)]);
  expect(await s.copyText()).toBe('자 글\n둘째');
  await send({ kind: 'extendTo', page: 0, x: FAKE_MODEL.originX + 1, y: FAKE_MODEL.originY + 5 });
  expect(s.caret?.pos).toEqual(inBox(0, 0));

  await s.caretAt(body(0, 0));
  await send({ kind: 'move', motion: 'right', extend: true });
  await send({ kind: 'extendTo', page: 0, x: X(1), y: Y(1) });
  expect([s.selection?.anchor, s.selection?.focus]).toEqual([body(0, 0), body(0, 1)]);
});

describe('여러 줄을 끌다 상자 옆으로 벗어나면 그 줄까지만 고른다', () => {
  /** 네 줄이 다 보이는 상자. */
  const FOUR: FakeBox = { mark: { para: 1, offset: 2 }, paras: ['첫째 줄', '둘째 줄', '셋째 줄', '넷째 줄'], frame: { x: 300, y: 400, lines: 4 } };
  const [LEFT, RIGHT] = [BOX.frame.x - 20, 700];

  test('같은 자리로 되풀이해 끌어도 같고, 위나 아래로 벗어나면 글의 처음이나 끝까지다', async () => {
    const { s, press, send } = await setup(FOUR);
    const drag = (x: number, y: number) => send({ kind: 'extendTo', page: 0, x, y });
    await press(1, 0);
    await drag(X(3), Y(2));
    for (const [x, y, want] of [
      [RIGHT, Y(2), '째 줄\n둘째 줄\n셋째 줄'],
      [RIGHT, Y(2), '째 줄\n둘째 줄\n셋째 줄'],
      [LEFT, Y(2), '째 줄\n둘째 줄\n'],
      [RIGHT, Y(1), '째 줄\n둘째 줄'],
      [RIGHT, Y(0), '째 줄'],
      [LEFT, Y(0), '첫'],
      [RIGHT, Y(4), '째 줄\n둘째 줄\n셋째 줄\n넷째 줄'],
      // 끝까지 고른 뒤에 줄의 높이로 돌아오면 다시 그 줄까지다.
      [RIGHT, Y(2), '째 줄\n둘째 줄\n셋째 줄'],
      [LEFT, FAKE_MODEL.originY + 5, '첫'],
    ] as const) {
      await drag(x, y);
      expect([x, y, s.selectionText]).toEqual([x, y, want]);
    }
    // 아래 줄에서 위로 끌 때도 같다.
    await press(1, 2);
    for (const [x, y, want] of [[LEFT, Y(1), '둘째 줄\n셋'], [LEFT, Y(1), '둘째 줄\n셋'], [RIGHT, Y(1), '\n셋'], [LEFT, Y(3), '째 줄\n']] as const) {
      await drag(x, y);
      expect([x, y, s.selectionText]).toEqual([x, y, want]);
    }
    expect(s.zoneKind).toBe('textBox');
  });

  test('줄이 접히는 곳의 자리는 앞줄 끝에 서지만, 누른 줄을 따른다', async () => {
    // 한 문단이 네 글자씩 세 줄로 접힌다. 접히는 곳(4와 8)의 커서는 앞줄 끝이고, 핵심부는 방금 누르거나 옮겨 간 줄을 안다.
    const { fake, s } = await setup({ ...FOUR, paras: ['가나다라마바사아자차카타'] });
    let seat = { offset: 0, row: 0 };
    const at = (row: number, col: number) => ({ page: 0, x: X(col) - 1, y: Y(row) - 5, height: FAKE_MODEL.lineHeight });
    const rowOf = (offset: number) => (seat.offset === offset ? seat.row : Math.max(0, Math.ceil(offset / 4) - 1));
    const stand = (row: number, offset: number) => ((seat = { offset, row }), at(row, offset - row * 4));
    const [realHit, realMove] = [fake.docHit.bind(fake), fake.docMove.bind(fake)];
    fake.docHit = async (id, page, x, y) => {
      const row = Math.floor((y - BOX.frame.y) / FAKE_MODEL.lineHeight);
      if (x < BOX.frame.x || x >= BOX.frame.x + 200 || row < 0 || row > 2) return realHit(id, page, x, y);
      const offset = row * 4 + Math.min(Math.floor((x - BOX.frame.x) / FAKE_MODEL.charWidth), 4);
      return { pos: inBox(0, offset), rect: stand(row, offset), zone: 'textBox' };
    };
    fake.docCaret = async (_id, { offset }) => ({ ...at(rowOf(offset), offset - rowOf(offset) * 4), zone: 'textBox' }) as Awaited<ReturnType<FakeBackend['docCaret']>>;
    fake.docMove = async (id, pos, motion, x) => {
      const row = rowOf(pos.offset);
      const to = motion === 'lineStart' ? row * 4 : motion === 'lineEnd' ? row * 4 + 4 : null;
      return to === null ? realMove(id, pos, motion, x) : { pos: { ...pos, offset: to }, rect: stand(row, to), preferredX: null, zone: 'textBox' };
    };
    const send = async (i: Parameters<EditorSession['dispatch']>[0]) => (s.dispatch(i), s.idle());
    for (const [col, row, x, want] of [
      [0, 0, RIGHT, [0, 8]], [2, 0, RIGHT, [2, 8]], [4, 0, RIGHT, [4, 8]],
      [0, 0, LEFT, [0, 4]], [2, 0, LEFT, [2, 4]], [4, 2, LEFT, [12, 4]], [0, 2, LEFT, [8, 4]], [0, 2, RIGHT, [8, 8]],
    ] as const) {
      await send({ kind: 'place', page: 0, x: X(col), y: Y(row), extend: false });
      await send({ kind: 'extendTo', page: 0, x: X(1), y: Y(1) });
      for (let i = 0; i < 2; i++) await send({ kind: 'extendTo', page: 0, x, y: Y(1) });
      expect([col, row, x, s.caret?.pos.offset]).toEqual([col, row, x, want[1]]);
    }
  });
});

test('넘친 줄로 커서가 내려가면 한 번만 알린다. 다시 보였다가 또 넘치면 다시 알린다', async () => {
  const { press, send, said, s, text } = await setup();
  await press(2, 1);
  await send({ kind: 'enter' });
  expect([said, s.caret?.rect === null]).toEqual([[], false]);
  await send({ kind: 'enter' }, { kind: 'type', text: '넘침' });
  expect([said, s.caret?.rect]).toEqual([[BOX_TEXT.cut], null]);
  expect(s.zoneKind).toBe('textBox');
  expect(text()).toEqual(['상자 글', '둘째', '', '넘침']);
  for (let i = 0; i < 4 && s.caret?.rect === null; i++) await send({ kind: 'backspace' });
  expect(s.caret?.rect).not.toBeNull();
  await send({ kind: 'enter' });
  expect(said).toEqual([BOX_TEXT.cut, BOX_TEXT.cut]);
});

test('쪽 나누기와 각주 넣기는 보내지 않고 까닭을 말한다', async () => {
  const { fake, s, press, send, said, rejected } = await setup();
  await press(1, 0);
  const before = fake.calls.filter((c) => c.name === 'doc_edit').length;
  await send({ kind: 'pageBreak' });
  expect(await s.makeNote()).toBe(false);
  expect(await s.dropNote()).toBe(false);
  expect(said.slice(0, 2)).toEqual([BOX_TEXT.pageBreak, BOX_TEXT.note]);
  expect([fake.calls.filter((c) => c.name === 'doc_edit').length - before, rejected]).toEqual([0, []]);
});

test('잠긴 상자는 거절만 알리고 커서는 그 안에 남는다', async () => {
  const { s, press, send, rejected, text } = await setup({ ...BOX, locked: true });
  await press(1, 0);
  await send({ kind: 'type', text: '가' });
  expect([rejected.map((e) => e.code), text(), s.zoneKind, s.caret?.pos]).toEqual([['PART_LOCKED'], BOX.paras, 'textBox', inBox(0, 1)]);
});
