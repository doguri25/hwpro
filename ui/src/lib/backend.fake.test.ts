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

  test('find nothing for view-only doc', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const old = fake.add({ name: 'b.hwp', pages: [{ index: 0, width: 794, height: 1123, pageNumber: 1 }] });
    const r = await fake.docFind(old.docId, 'x');
    expect([r.total, r.matches.length]).toEqual([0, 0]);
  });
});

const rr = (para: number, a: number, b: number, text: string, expect: string): EditCmd => ({
  kind: 'ReplaceRange', start: pos(para, a), end: pos(para, b), text, expect,
});
const many = () => Array.from({ length: 2500 }, (_, i) => `빛글 시험 ${i}`);

describe('FakeBackend 찾기·바꾸기 모형', () => {
  test('find counts, caps and marks locked', async () => {
    const { fake, id } = setup(many());
    const r = await fake.docFind(id, '시험');
    expect([r.total, r.truncated, r.matches.length]).toEqual([2500, true, 2000]);
    expect(r.matches[0]).toMatchObject({ text: '시험', start: pos(0, 3), end: pos(0, 5), page: 0, lastPage: 0, locked: false });
    expect(r.matches[21].page).toBe(1);
    fake.lockParagraph(id, 1);
    expect((await fake.docFind(id, '시험')).matches[1].locked).toBe(true);
    expect((await fake.docFind(id, '시험')).matches[0].locked).toBe(false);
    expect(fake.findCalls(id)).toBe(3);
  });

  test('find folds case, never overlaps, skips newline and empty queries', async () => {
    const { fake, id } = setup(['aAaA Ab', 'xyz']);
    const r = await fake.docFind(id, 'aa');
    expect(r.matches.map((m) => [m.start.offset, m.end.offset, m.text])).toEqual([[0, 2, 'aA'], [2, 4, 'aA']]);
    expect((await fake.docFind(id, 'AB')).matches[0].text).toBe('Ab');
    expect((await fake.docFind(id, '')).total).toBe(0);
    expect((await fake.docFind(id, 'b\nx')).total).toBe(0);
    expect((await fake.docFind(id, 'b\rx')).total).toBe(0);
    await expect(fake.docFind(id, 'a'.repeat(257))).rejects.toMatchObject({ code: 'BAD_ARGS' });
    expect((await fake.docFind(id, 'a'.repeat(256))).total).toBe(0);
  });

  test('find drops matches that split grapheme clusters', async () => {
    const { fake, id } = setup(['e\u0301x e', '👍🏽 👍']);
    const e = await fake.docFind(id, 'e');
    expect(e.matches.map((m) => [m.start.para, m.start.offset])).toEqual([[0, 4]]);
    const t = await fake.docFind(id, '👍');
    expect(t.matches.map((m) => [m.start.offset, m.end.offset])).toEqual([[3, 4]]);
    expect(e.total).toBe(1);
  });

  test('find clears composition and bumps revision', async () => {
    const { fake, id } = setup(['가']);
    await fake.docCompose(id, pos(0, 1), '나');
    const r = await fake.docFind(id, '가');
    expect(r.revision).toBe(2);
    expect(fake.composingOf(id)).toBeNull();
  });

  test('replace range follows expect and undoes in one step', async () => {
    const { fake, id } = setup(many());
    const cmds = [rr(0, 3, 5, '검사', '시험'), rr(1, 3, 5, '검사', '시험')].reverse();
    const r = await fake.docEdit(id, cmds);
    expect(fake.textOf(id).slice(0, 3)).toEqual(['빛글 검사 0', '빛글 검사 1', '빛글 시험 2']);
    expect(r.revision).toBe(1);
    expect(r.caret.pos).toEqual(pos(0, 5));
    await fake.docUndo(id);
    expect((await fake.docFind(id, '시험')).total).toBe(2500);
    await expect(fake.docEdit(id, [rr(0, 3, 5, '검사', '시엄')])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [rr(0, 3, 3, '검사', '')])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [rr(0, 3, 5, 'a\nb', '시험')])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    expect(fake.textOf(id)[0]).toBe('빛글 시험 0');
    // 지우기(빈 글)와 탭은 된다
    await fake.docEdit(id, [rr(0, 2, 6, '\t', ' 시험 ')]);
    expect(fake.textOf(id)[0]).toBe('빛글\t0');
  });

  test('locked paragraph refuses edits with PART_LOCKED', async () => {
    const { fake, id } = setup(['가나', '다라', '마바']);
    fake.lockParagraph(id, 1);
    await expect(fake.docEdit(id, [rr(1, 0, 1, 'x', '다')])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    await expect(fake.docEdit(id, [ins(1, 0, 'x')])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    await expect(fake.docEdit(id, [rr(0, 0, 1, 'x', '가'), rr(1, 0, 1, 'x', '다')])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    expect(fake.textOf(id)).toEqual(['가나', '다라', '마바']);
    await fake.docEdit(id, [rr(2, 0, 1, 'x', '마')]);
    expect(fake.textOf(id)[2]).toBe('x바');
  });

  test('find rects per range, stale range empty', async () => {
    const { fake, id } = setup(many());
    const r = await fake.docFind(id, '시험');
    const out = await fake.docFindRects(id, [
      { start: r.matches[0].start, end: r.matches[0].end },
      { start: r.matches[25].start, end: r.matches[25].end },
      { start: pos(9999, 0), end: pos(9999, 2) },
      { start: pos(0, 3), end: pos(0, 99) },
      { start: pos(0, 3), end: pos(1, 5) },
    ]);
    expect(out.revision).toBe(0);
    expect(out.rects[0]).toEqual([{ page: 0, x: 102, y: 72, width: 20, height: 20 }]);
    expect(out.rects[1]).toMatchObject([{ page: 1, y: 72 + 5 * 20 }]);
    expect(out.rects.slice(2)).toEqual([[], [], []]);
    await expect(fake.docFindRects(id, Array.from({ length: 65 }, () => ({ start: pos(0, 0), end: pos(0, 1) })))).rejects.toMatchObject({ code: 'BAD_ARGS' });
    expect((await fake.docFindRects(id, [])).rects).toEqual([]);
  });
});

// ---- M3c 그림 모형 ----
function png(w: number, h: number, extra = 0): Uint8Array {
  const b = new Uint8Array(33 + extra);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  const v = new DataView(b.buffer);
  v.setUint32(16, w);
  v.setUint32(20, h);
  return b;
}
function gif(w: number, h: number): Uint8Array {
  const b = new Uint8Array(16);
  b.set([0x47, 0x49, 0x46, 0x38, 0x39, 0x61]);
  new DataView(b.buffer).setUint16(6, w, true);
  new DataView(b.buffer).setUint16(8, h, true);
  return b;
}
function bmp(w: number, h: number): Uint8Array {
  const b = new Uint8Array(54);
  b.set([0x42, 0x4d]);
  const v = new DataView(b.buffer);
  v.setUint32(14, 40, true);
  v.setInt32(18, w, true);
  v.setInt32(22, -h, true);
  return b;
}
function jpeg(w: number, h: number): Uint8Array {
  // SOI, APP0(길이 4), SOF0
  const b = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, h >> 8, h & 255, w >> 8, w & 255, 1, 1, 0x11, 0, 0xff, 0xd9]);
  return b;
}
const ref = (para: number, control = 0) => ({ section: 0, para, cell: [], control });
const insPic = (para: number, offset: number, name: string, width: number | null = null, height: number | null = null, placement: 'inline' | 'wrap' | 'front' = 'inline'): EditCmd => ({
  kind: 'InsertPicture', at: pos(para, offset), name, width, height, placement,
});

describe('FakeBackend 그림 모형', () => {
  test('picPut sniffs and names by content', async () => {
    const { fake, id } = setup();
    const a = await fake.picPut(id, png(640, 480));
    const b = await fake.picPut(id, png(640, 480));
    expect(a).toEqual(b);
    expect(a).toMatchObject({ format: 'png', widthPx: 640, heightPx: 480, bytes: 33 });
    expect(a.name).toMatch(/^[0-9a-f]{64}$/);
    expect((await fake.picPut(id, png(641, 480))).name).not.toBe(a.name);
    expect(await fake.picPut(id, gif(10, 20))).toMatchObject({ format: 'gif', widthPx: 10, heightPx: 20 });
    expect(await fake.picPut(id, bmp(30, 40))).toMatchObject({ format: 'bmp', widthPx: 30, heightPx: 40 });
    expect(await fake.picPut(id, jpeg(300, 200))).toMatchObject({ format: 'jpeg', widthPx: 300, heightPx: 200 });
    const webp = new TextEncoder().encode('RIFF\0\0\0\0WEBPVP8 ');
    await expect(fake.picPut(id, webp)).rejects.toMatchObject({ code: 'PICTURE_FORMAT' });
    await expect(fake.picPut(id, png(0, 5))).rejects.toMatchObject({ code: 'PICTURE_FORMAT' });
    await expect(fake.picPut(id, png(30001, 5))).rejects.toMatchObject({ code: 'PICTURE_FORMAT' });
    await expect(fake.picPut(id, png(10, 10, 20 * 1024 * 1024))).rejects.toMatchObject({ code: 'PICTURE_TOO_LARGE' });
    const old = fake.add({ name: 'b.hwp', pages: [] });
    await expect(fake.picPut(old.docId, png(1, 1))).rejects.toMatchObject({ code: 'NOT_EDITABLE' });
    await expect(fake.picPut('d99', png(1, 1))).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
  });

  test('insert then docPictures lists it selected-ready', async () => {
    const { fake, id } = setup();
    const info = await fake.picPut(id, png(640, 480));
    const r = await fake.docEdit(id, [insPic(1, 1, info.name)]);
    expect(r.picture).toEqual(ref(1));
    expect(r.revision).toBe(1);
    const list = await fake.docPictures(id, [0, 1]);
    expect(list).toMatchObject({ docId: id, revision: 1 });
    expect(list.pages.map((p) => p.page)).toEqual([0, 1]);
    expect(list.pages[1].pictures).toEqual([]);
    const item = list.pages[0].pictures[0];
    expect(item.at).toEqual(r.picture);
    expect(item).toMatchObject({
      anchor: pos(1, 1), page: 0, x: FAKE_MODEL.originX + 10, y: FAKE_MODEL.originY + 20,
      width: 640, height: 480, placement: 'inline', natural: [640, 480], locked: false,
    });
    // 글 명령은 picture null
    expect((await fake.docEdit(id, [ins(0, 0, 'x')])).picture).toBeNull();
  });

  test('default size shrinks to text width and never enlarges', async () => {
    const { fake, id } = setup(['가', '나', '다']);
    const big = await fake.picPut(id, png(1300, 650));
    const small = await fake.picPut(id, png(100, 50));
    await fake.docEdit(id, [insPic(0, 0, big.name), insPic(1, 0, small.name)]);
    const [a, b] = (await fake.docPictures(id, [0])).pages[0].pictures;
    const textWidth = FAKE_MODEL.pageWidth - 2 * FAKE_MODEL.originX;
    expect(a).toMatchObject({ width: textWidth, height: textWidth / 2 });
    expect(b).toMatchObject({ width: 100, height: 50 });
    // 명시 크기는 HU 그대로 px로 환산
    const c = await fake.docEdit(id, [insPic(2, 0, small.name, 7500, 3750, 'wrap')]);
    const it = (await fake.docPictures(id, [0])).pages[0].pictures.find((p) => p.at.para === 2)!;
    expect(c.picture).toEqual(ref(2));
    expect(it).toMatchObject({ width: 100, height: 50, placement: 'wrap' });
  });

  test('bad insert arguments', async () => {
    const { fake, id } = setup();
    const info = await fake.picPut(id, png(10, 10));
    await expect(fake.docEdit(id, [insPic(0, 0, 'f'.repeat(64))])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(fake.docEdit(id, [insPic(0, 0, info.name, 599, 900)])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [insPic(0, 0, info.name, 900, null)])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(fake.docEdit(id, [insPic(9, 0, info.name)])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    expect((await fake.docStatus(id)).status).toMatchObject({ revision: 0 });
  });

  test('set and delete and undo', async () => {
    const { fake, id } = setup();
    const info = await fake.picPut(id, png(200, 100));
    await fake.docEdit(id, [insPic(0, 0, info.name)]);
    // 크기
    let r = await fake.docEdit(id, [{ kind: 'SetPicture', target: ref(0), width: 7500, height: 3750, natural: false, dx: 0, dy: 0, placement: null }]);
    expect(r.picture).toEqual(ref(0));
    const get = async () => (await fake.docPictures(id, [0])).pages[0].pictures;
    expect(await get()).toMatchObject([{ width: 100, height: 50, placement: 'inline' }]);
    // 글자처럼은 옮기기 무시
    const x0 = (await get())[0].x;
    await fake.docEdit(id, [{ kind: 'SetPicture', target: ref(0), width: null, height: null, natural: false, dx: 750, dy: 750, placement: null }]);
    expect((await get())[0].x).toBe(x0);
    // 배치를 바꾸면 자리는 그대로, 그 뒤 옮기기는 먹는다
    await fake.docEdit(id, [{ kind: 'SetPicture', target: ref(0), width: null, height: null, natural: false, dx: 0, dy: 0, placement: 'wrap' }]);
    expect(await get()).toMatchObject([{ x: x0, placement: 'wrap' }]);
    await fake.docEdit(id, [{ kind: 'SetPicture', target: ref(0), width: null, height: null, natural: false, dx: 750, dy: -150, placement: null }]);
    const moved = (await get())[0];
    expect(moved.x).toBe(x0 + 10);
    expect(moved.y).toBe(FAKE_MODEL.originY - 2);
    // 원래 크기
    await fake.docEdit(id, [{ kind: 'SetPicture', target: ref(0), width: null, height: null, natural: true, dx: 0, dy: 0, placement: null }]);
    expect(await get()).toMatchObject([{ width: 200, height: 100 }]);
    // 되돌리기·다시 하기: 방금 것(원래 크기)
    await fake.docUndo(id);
    expect(await get()).toMatchObject([{ width: 100, height: 50 }]);
    await fake.docRedo(id);
    expect(await get()).toMatchObject([{ width: 200, height: 100 }]);
    // 지우기
    r = await fake.docEdit(id, [{ kind: 'DeletePicture', target: ref(0) }]);
    expect(r.picture).toBeNull();
    expect(await get()).toEqual([]);
    await fake.docUndo(id);
    expect(await get()).toMatchObject([{ width: 200, height: 100, placement: 'wrap' }]);
    await fake.docRedo(id);
    expect(await get()).toEqual([]);
    // 없는 그림
    await expect(fake.docEdit(id, [{ kind: 'DeletePicture', target: ref(0) }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [{ kind: 'SetPicture', target: ref(0), width: 600, height: 600, natural: false, dx: 0, dy: 0, placement: null }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
  });

  test('undo of insert removes the picture and keeps the name usable', async () => {
    const { fake, id } = setup();
    const info = await fake.picPut(id, png(20, 20));
    await fake.docEdit(id, [insPic(0, 0, info.name)]);
    await fake.docUndo(id);
    expect((await fake.docPictures(id, [0])).pages[0].pictures).toEqual([]);
    await fake.docRedo(id);
    expect((await fake.docPictures(id, [0])).pages[0].pictures).toHaveLength(1);
  });

  test('floating picture is clamped inside the page', async () => {
    const { fake, id } = setup();
    const info = await fake.picPut(id, png(100, 100));
    await fake.docEdit(id, [insPic(0, 0, info.name, null, null, 'front')]);
    await fake.docEdit(id, [{ kind: 'SetPicture', target: ref(0), width: null, height: null, natural: false, dx: 75 * 5000, dy: -75 * 5000, placement: null }]);
    const it = (await fake.docPictures(id, [0])).pages[0].pictures[0];
    expect(it.x).toBe(FAKE_MODEL.pageWidth - 100);
    expect(it.y).toBe(0);
  });

  test('text edits keep pictures with their paragraph', async () => {
    const { fake, id } = setup(['가나', '다라']);
    const info = await fake.picPut(id, png(20, 20));
    await fake.docEdit(id, [insPic(1, 1, info.name)]);
    await fake.docEdit(id, [{ kind: 'SplitParagraph', at: pos(0, 1) }]);
    let it = (await fake.docPictures(id, [0])).pages[0].pictures[0];
    expect(it.anchor).toEqual(pos(2, 1));
    await fake.docEdit(id, [ins(2, 0, 'ab')]);
    it = (await fake.docPictures(id, [0])).pages[0].pictures[0];
    expect(it.anchor).toEqual(pos(2, 3));
    await fake.docEdit(id, [{ kind: 'JoinWithPrevious', at: pos(2, 0) }]);
    it = (await fake.docPictures(id, [0])).pages[0].pictures[0];
    expect(it.anchor).toEqual(pos(1, 4));
    // 그림이 든 문단을 통째로 지우면 그림도 사라진다
    await fake.docEdit(id, [{ kind: 'DeleteRange', from: pos(0, 0), to: pos(1, 5) }]);
    expect((await fake.docPictures(id, [0])).pages[0].pictures).toEqual([]);
    await fake.docUndo(id);
    expect((await fake.docPictures(id, [0])).pages[0].pictures).toHaveLength(1);
  });

  test('locked paragraph picture is locked and commands refuse', async () => {
    const { fake, id } = setup(['가나', '다라']);
    const info = await fake.picPut(id, png(20, 20));
    await fake.docEdit(id, [insPic(1, 0, info.name)]);
    fake.lockParagraph(id, 1);
    const it = (await fake.docPictures(id, [0])).pages[0].pictures[0];
    expect(it.locked).toBe(true);
    await expect(fake.docEdit(id, [{ kind: 'DeletePicture', target: it.at }])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    await expect(fake.docEdit(id, [{ kind: 'SetPicture', target: it.at, width: null, height: null, natural: true, dx: 0, dy: 0, placement: null }])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    await expect(fake.docEdit(id, [insPic(1, 0, info.name)])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    // 잠기지 않은 문단은 된다
    await fake.docEdit(id, [insPic(0, 0, info.name)]);
    expect((await fake.docPictures(id, [0])).pages[0].pictures.map((p) => p.locked)).toEqual([false, true]);
  });

  test('docPictures argument and page rules', async () => {
    const { fake, id } = setup();
    expect((await fake.docPictures(id, [])).pages).toEqual([]);
    expect((await fake.docPictures(id, [7])).pages).toEqual([{ page: 7, pictures: [] }]);
    await expect(fake.docPictures(id, Array.from({ length: 9 }, (_, i) => i))).rejects.toMatchObject({ code: 'BAD_ARGS' });
    const old = fake.add({ name: 'b.hwp', pages: [] });
    await expect(fake.docPictures(old.docId, [0])).rejects.toMatchObject({ code: 'NOT_EDITABLE' });
  });

  test('failNextPicture makes next insert reject with code', async () => {
    const { fake, id } = setup();
    const info = await fake.picPut(id, png(20, 20));
    fake.failNextPicture('PICTURE_UNRENDERABLE');
    await expect(fake.docEdit(id, [insPic(0, 0, info.name)])).rejects.toMatchObject({ code: 'PICTURE_UNRENDERABLE' });
    expect((await fake.docPictures(id, [0])).pages[0].pictures).toEqual([]);
    expect((await fake.docStatus(id)).status).toMatchObject({ revision: 0 });
    // 한 번만 먹는다
    await fake.docEdit(id, [insPic(0, 0, info.name)]);
    expect((await fake.docPictures(id, [0])).pages[0].pictures).toHaveLength(1);
  });

  test('revert original drops pictures; page svg draws them', async () => {
    const { fake, id } = setup();
    const info = await fake.picPut(id, png(20, 20));
    await fake.docEdit(id, [insPic(0, 0, info.name)]);
    expect((await fake.pageSvg(id, 0)).svg).toContain('data-picture');
    fake.setOriginalKept(id, true);
    await fake.docRevertOriginal(id);
    expect((await fake.docPictures(id, [0])).pages[0].pictures).toEqual([]);
    expect((await fake.pageSvg(id, 0)).svg).not.toContain('data-picture');
  });
});
