import { afterEach, describe, expect, test, vi } from 'vitest';
import { FakeBackend, FAKE_MODEL } from './backend.fake';
import type { EditCmd, TextPos } from './protocol';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const ins = (para: number, offset: number, text: string): EditCmd => ({ kind: 'InsertText', at: pos(para, offset), text });

function setup(paras = ['안녕', '세상']) {
  const fake = new FakeBackend({ clock: () => 0 });
  const doc = fake.addEditable('a.hwp', paras);
  return { fake, id: doc.docId };
}

afterEach(() => vi.useRealTimers());

describe('FakeBackend 편집 모형', () => {
  test('addEditable makes editable ready doc; old docs stay NOT_EDITABLE', async () => {
    const { fake, id } = setup();
    const st = await fake.docStatus(id);
    expect(st.status).toMatchObject({
      state: 'ready', pageCount: 1, revision: 0, editable: { editable: true, reason: null },
      save: { state: 'saved' }, originalKept: false,
    });
    const old = fake.add({ name: 'b.hwp', pages: [{ index: 0, width: 794, height: 1123, pageNumber: 1 }] });
    await expect(fake.docEdit(old.docId, [ins(0, 0, 'x')])).rejects.toMatchObject({ code: 'NOT_EDITABLE' });
  });

  test('insert and split change text', async () => {
    const { fake, id } = setup();
    const r1 = await fake.docEdit(id, [ins(0, 1, 'ab')]);
    expect(fake.textOf(id)).toEqual(['안ab녕', '세상']);
    expect(r1.revision).toBe(1);
    expect(r1.caret.pos).toEqual(pos(0, 3));
    const r2 = await fake.docEdit(id, [{ kind: 'SplitParagraph', at: pos(0, 3) }]);
    expect(fake.textOf(id)).toEqual(['안ab', '녕', '세상']);
    expect(r2.caret.pos).toEqual(pos(1, 0));
    expect(r2.revision).toBe(2);
  });

  test('commands resolve against previous results within one request', async () => {
    const { fake, id } = setup(['가']);
    const r = await fake.docEdit(id, [ins(0, 1, '나'), { kind: 'SplitParagraph', at: pos(0, 2) }, ins(1, 0, '다')]);
    expect(fake.textOf(id)).toEqual(['가나', '다']);
    expect(r.revision).toBe(1);
    expect(r.caret.pos).toEqual(pos(1, 1));
  });

  test('delete, join and boundary delete', async () => {
    const { fake, id } = setup(['가나다', '라마', '바']);
    let r = await fake.docEdit(id, [{ kind: 'DeleteRange', from: pos(0, 1), to: pos(0, 2) }]);
    expect(fake.textOf(id)).toEqual(['가다', '라마', '바']);
    expect(r.caret.pos).toEqual(pos(0, 1));
    r = await fake.docEdit(id, [{ kind: 'DeleteRange', from: pos(0, 2), to: pos(1, 0) }]);
    expect(fake.textOf(id)).toEqual(['가다라마', '바']);
    r = await fake.docEdit(id, [{ kind: 'JoinWithPrevious', at: pos(1, 0) }]);
    expect(fake.textOf(id)).toEqual(['가다라마바']);
    expect(r.caret.pos).toEqual(pos(0, 4));
    await fake.docEdit(id, [{ kind: 'JoinWithPrevious', at: pos(0, 0) }]);
    expect(fake.textOf(id)).toEqual(['가다라마바']);
  });

  test('delete across paragraphs merges ends', async () => {
    const { fake, id } = setup(['가나', '다라', '마바']);
    await fake.docEdit(id, [{ kind: 'DeleteRange', from: pos(0, 1), to: pos(2, 1) }]);
    expect(fake.textOf(id)).toEqual(['가바']);
  });

  test('bad positions throw BAD_POSITION and leave the doc untouched', async () => {
    const { fake, id } = setup();
    await expect(fake.docEdit(id, [ins(0, 0, 'x'), ins(5, 0, 'y')])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [ins(0, 9, 'y')])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    expect(fake.textOf(id)).toEqual(['안녕', '세상']);
    expect((await fake.docStatus(id)).status).toMatchObject({ revision: 0 });
  });

  test('compose then edit commits once', async () => {
    const { fake, id } = setup(['가']);
    const r1 = await fake.docCompose(id, pos(0, 1), '하');
    expect(r1.revision).toBe(1);
    expect(r1.caret.pos).toEqual(pos(0, 2));
    const r2 = await fake.docCompose(id, pos(0, 1), '한');
    expect(r2.revision).toBe(2);
    expect(fake.textOf(id)).toEqual(['가한']);
    expect(fake.committedTextOf(id)).toEqual(['가']);
    const r3 = await fake.docEdit(id, [ins(0, 1, '한')]);
    expect(fake.textOf(id)).toEqual(['가한']);
    expect(fake.composingOf(id)).toBeNull();
    expect(r3.revision).toBe(3);
    // 조합 취소
    await fake.docCompose(id, pos(0, 2), '가');
    await fake.docCompose(id, pos(0, 2), '');
    expect(fake.textOf(id)).toEqual(['가한']);
  });

  test('queries see composition; commands use text without it', async () => {
    const { fake, id } = setup(['가']);
    await fake.docCompose(id, pos(0, 1), '한글');
    expect(await fake.docText(id, pos(0, 0), pos(0, 3))).toBe('가한글');
    await expect(fake.docCompose(id, pos(0, 3), 'x')).rejects.toMatchObject({ code: 'BAD_POSITION' });
  });

  test('undo restores snapshot, redo reapplies, empty gives null', async () => {
    const { fake, id } = setup(['가']);
    expect(await fake.docUndo(id)).toBeNull();
    expect(await fake.docRedo(id)).toBeNull();
    await fake.docEdit(id, [ins(0, 1, '나')]);
    await fake.docEdit(id, [{ kind: 'SplitParagraph', at: pos(0, 2) }]);
    const u = await fake.docUndo(id);
    expect(fake.textOf(id)).toEqual(['가나']);
    expect(u?.revision).toBe(3);
    await fake.docUndo(id);
    expect(fake.textOf(id)).toEqual(['가']);
    const r = await fake.docRedo(id);
    expect(fake.textOf(id)).toEqual(['가나']);
    expect(r?.caret.pos).toEqual(pos(0, 2));
    await fake.docEdit(id, [ins(0, 0, 'x')]);
    expect(await fake.docRedo(id)).toBeNull();
  });

  test('undo clears composition first', async () => {
    const { fake, id } = setup(['가']);
    await fake.docEdit(id, [ins(0, 1, '나')]);
    await fake.docCompose(id, pos(0, 2), '다');
    await fake.docUndo(id);
    expect(fake.textOf(id)).toEqual(['가']);
    expect(fake.composingOf(id)).toBeNull();
  });

  test('hit maps x,y to offset', async () => {
    const { fake, id } = setup(['가나다라마', '바사']);
    const c = await fake.docHit(id, 0, 72 + 35, 72 + 5);
    expect(c?.pos).toEqual(pos(0, 3));
    expect(c?.rect).toEqual({ page: 0, x: 102, y: 72, height: 20 });
    expect((await fake.docHit(id, 0, 500, 72 + 25))?.pos).toEqual(pos(1, 2));
    expect(await fake.docHit(id, 0, 100, 10)).toBeNull();
    expect(await fake.docHit(id, 0, 100, 72 + 20 * 5)).toBeNull();
    await expect(fake.docHit(id, 3, 100, 100)).rejects.toMatchObject({ code: 'PAGE_OUT_OF_RANGE' });
  });

  test('pages: 20 paragraphs each', async () => {
    const { fake, id } = setup(Array.from({ length: 45 }, (_, i) => `p${i}`));
    expect((await fake.docPages(id)).pageCount).toBe(3);
    expect((await fake.docHit(id, 2, 80, 72))?.pos).toEqual(pos(40, 0));
    expect(FAKE_MODEL.pageWidth).toBe(794);
  });

  test('pageSvg rev follows revision', async () => {
    const { fake, id } = setup(['가&나']);
    expect((await fake.pageSvg(id, 0)).rev).toBe(0);
    await fake.docEdit(id, [ins(0, 0, 'x')]);
    const s = await fake.pageSvg(id, 0);
    expect(s.rev).toBe(1);
    expect(s.svg).toContain('<text x="72"');
    expect(s.svg).toContain('x가&amp;나');
  });

  test('select clamps focus and returns one rect per paragraph', async () => {
    const { fake, id } = setup(['가나다', '라마']);
    const s = await fake.docSelect(id, pos(0, 1), pos(9, 9));
    expect(s.focus).toEqual(pos(1, 2));
    expect(s.rects).toEqual([
      { page: 0, x: 82, y: 72, width: 20, height: 20 },
      { page: 0, x: 72, y: 92, width: 20, height: 20 },
    ]);
    await expect(fake.docSelect(id, pos(9, 0), pos(0, 0))).rejects.toMatchObject({ code: 'BAD_POSITION' });
  });

  test('move: left/right cross paragraphs, up/down keep x', async () => {
    const { fake, id } = setup(['가나다', '라']);
    expect((await fake.docMove(id, pos(1, 0), 'left', null)).pos).toEqual(pos(0, 3));
    expect((await fake.docMove(id, pos(0, 3), 'right', null)).pos).toEqual(pos(1, 0));
    expect((await fake.docMove(id, pos(1, 1), 'right', null)).pos).toEqual(pos(1, 1));
    const d = await fake.docMove(id, pos(0, 3), 'down', null);
    expect(d.pos).toEqual(pos(1, 1));
    expect(d.preferredX).toBe(102);
    const u = await fake.docMove(id, pos(1, 1), 'up', d.preferredX);
    expect(u.pos).toEqual(pos(0, 3));
    expect((await fake.docMove(id, pos(0, 1), 'docEnd', null)).pos).toEqual(pos(1, 1));
  });

  test('move left/right uses one code point', async () => {
    const { fake, id } = setup(['a😀b']);
    expect((await fake.docMove(id, pos(0, 1), 'right', null)).pos).toEqual(pos(0, 2));
  });

  test('docText joins paragraphs with newline', async () => {
    const { fake, id } = setup(['가나', '다라', '마']);
    expect(await fake.docText(id, pos(0, 1), pos(2, 1))).toBe('나\n다라\n마');
  });

  test('edits mark save pending; handles set save state and original', async () => {
    const { fake, id } = setup();
    await fake.docEdit(id, [ins(0, 0, 'x')]);
    expect((await fake.docStatus(id)).status).toMatchObject({ save: { state: 'pending' } });
    fake.setSaveState(id, { state: 'problem', reason: 'READ_ONLY' });
    fake.setOriginalKept(id, true);
    expect((await fake.docStatus(id)).status).toMatchObject({
      save: { state: 'problem', reason: 'READ_ONLY' }, originalKept: true,
    });
    const back = await fake.docRevertOriginal(id);
    expect(back.docId).toBe(id);
    expect(fake.textOf(id)).toEqual(['안녕', '세상']);
  });

  test('calls record names in start order', async () => {
    const { fake, id } = setup();
    await fake.docEdit(id, [ins(0, 0, 'x')]);
    await fake.docHit(id, 0, 80, 80);
    await fake.docCompose(id, pos(0, 1), 'y');
    expect(fake.calls.map((c) => c.name)).toEqual(['doc_edit', 'doc_hit', 'doc_compose']);
  });

  test('latency delays responses and inFlightMax sees overlap', async () => {
    vi.useFakeTimers();
    const { fake, id } = setup();
    fake.setLatency(50);
    let done = false;
    const p1 = fake.docEdit(id, [ins(0, 0, 'x')]).then(() => (done = true));
    const p2 = fake.docHit(id, 0, 80, 80);
    await vi.advanceTimersByTimeAsync(49);
    expect(done).toBe(false);
    expect(fake.inFlight).toBe(2);
    await vi.advanceTimersByTimeAsync(1);
    await Promise.all([p1, p2]);
    expect(done).toBe(true);
    expect(fake.inFlight).toBe(0);
    expect(fake.inFlightMax).toBe(2);
    expect(fake.calls.map((c) => c.name)).toEqual(['doc_edit', 'doc_hit']);
  });
});
