import { afterEach, describe, expect, test, vi } from 'vitest';
import { FakeBackend, FAKE_MODEL } from './backend.fake';
import { FontSubs } from './fonts/substitutes.svelte';
import { FIXED_FONTS } from './protocol';
import type { CellPad, CharProps, EditCmd, ParaProps, TableRef, TextPos } from './protocol';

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

  test('용지: 지금 값, 바꾸기·되돌리기·다시 하기, 같은 값은 기록하지 않음, 거절(N4)', async () => {
    const { fake, id } = setup();
    const before = await fake.docPageSetup(id, 0);
    expect(before).toMatchObject({ docId: id, revision: 0, section: 0, width: 59528, height: 84188, landscape: false, locked: false });
    const cmd = (over: Partial<Extract<EditCmd, { kind: 'SetPage' }>>): EditCmd => ({
      kind: 'SetPage', section: 0, width: before.width, height: before.height, landscape: before.landscape, margins: before.margins, ...over,
    });
    const same = await fake.docEdit(id, [cmd({})]);
    expect(same.revision).toBe(0);
    expect(await fake.docUndo(id)).toBeNull();
    const margins = { ...before.margins, left: 7087, right: 7087 };
    const r = await fake.docEdit(id, [cmd({ landscape: true, margins })]);
    expect(r.revision).toBe(1);
    expect(await fake.docPageSetup(id, 0)).toMatchObject({ revision: 1, landscape: true, margins });
    // 본문 자리와 쪽 크기도 따라 바뀌고, 답은 보던 자리를 지키라고 한다(되돌리기·다시 하기도).
    const body = (await fake.docPageSetup(id, 0)).body;
    expect([body.x, body.width].map(Math.round)).toEqual([Math.round(7087 / 75), Math.round((84188 - 2 * 7087) / 75)]);
    expect((await fake.docPages(id)).pages[0]).toMatchObject({ width: 1123, height: 794 });
    expect(r.keepCaret).toBe(true);
    expect((await fake.docUndo(id))?.keepCaret).toBe(true);
    expect(await fake.docPageSetup(id, 0)).toMatchObject({ landscape: false, margins: before.margins });
    await fake.docRedo(id);
    expect(await fake.docPageSetup(id, 0)).toMatchObject({ landscape: true, margins });
    for (const bad of [{ width: -1 }, { width: 1417324 }, { margins: { ...margins, left: 80000 } }, { height: 20000 }]) {
      await expect(fake.docEdit(id, [cmd({ landscape: false, ...bad })])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    }
    await expect(fake.docEdit(id, [cmd({ section: 1 })])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docPageSetup(id, 1)).rejects.toMatchObject({ code: 'PAGE_OUT_OF_RANGE' });
    fake.configurePage(id, (p) => ({ section: 1, sections: 3, mirrored: true, wide: p.landscape ? 0 : 2, locked: true }));
    expect(await fake.docPageSetup(id, 0)).toMatchObject({ section: 1, sections: 3, mirrored: true, wide: 0, locked: true });
    await expect(fake.docEdit(id, [cmd({ section: 1, landscape: false })])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    const old = fake.add({ name: 'b.hwp', pages: [{ index: 0, width: 794, height: 1123, pageNumber: 1 }] });
    expect((await fake.docPageSetup(old.docId, 0)).locked).toBe(true);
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
    // 머리말·꼬리말 상자 안은 답이 없고, 글이 없는 다른 곳은 가장 가까운 본문이다(진짜 핵심부와 같다).
    expect(await fake.docHit(id, 0, 100, 30)).toBeNull();
    expect(await fake.docHit(id, 0, 100, 1123 - 30)).toBeNull();
    expect((await fake.docHit(id, 0, 100, 10))?.pos).toEqual(pos(0, 2));
    expect((await fake.docHit(id, 0, 10, 30))?.pos).toEqual(pos(0, 0));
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
    // 저장할 수 없는 상태(problem)에서는 받은 원본으로 되돌리기도 막힌다(지난 모습으로 돌아가기와 같은 규칙).
    await expect(fake.docRevertOriginal(id)).rejects.toMatchObject({ code: 'RESTORE_BLOCKED' });
    expect(fake.textOf(id)).toEqual(['x안녕', '세상']);
    fake.setSaveState(id, { state: 'pending' });
    const back = await fake.docRevertOriginal(id);
    expect(back.docId).toBe(id);
    expect(fake.textOf(id)).toEqual(['안녕', '세상']);
  });

  test('docRevertOriginal은 historyRestore와 같은 거절 규칙: NO_ORIGINAL이 먼저, 막히면 아무것도 바꾸지 않는다', async () => {
    const { fake, id } = setup(['가']);
    await fake.docEdit(id, [ins(0, 1, '나')]);
    fake.setSaveState(id, { state: 'needsLocation', reason: 'NO_LOCATION' });
    // 보관된 원본이 없으면 NO_ORIGINAL이 앞선다.
    await expect(fake.docRevertOriginal(id)).rejects.toMatchObject({ code: 'NO_ORIGINAL' });
    fake.setOriginalKept(id, true);
    const listed = (await fake.historyList(id)).entries.map((x) => x.version);
    await expect(fake.docRevertOriginal(id)).rejects.toMatchObject({ code: 'RESTORE_BLOCKED' });
    fake.setSaveState(id, { state: 'problem', reason: 'CHANGED_ON_DISK' });
    await expect(fake.docRevertOriginal(id)).rejects.toMatchObject({ code: 'RESTORE_BLOCKED' });
    expect(fake.textOf(id)).toEqual(['가나']);
    expect((await fake.historyList(id)).entries.map((x) => x.version)).toEqual(listed);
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

describe('FakeBackend: 본문 밖까지 찾기·바꾸기', () => {
  test('머리말·꼬리말·표 칸·각주·글상자를 찾고, 잠긴 것과 안 보이는 것을 가른다', async () => {
    const { fake, id } = setup(Array.from({ length: 25 }, () => '글'));
    fake.setMargin(id, 'header', { paras: ['글 머리말'] });
    fake.setMarginCells(id, 'header', [['칸 글']]);
    fake.setMargin(id, 'footer', { paras: ['글 꼬리말'], later: true });
    fake.setNotes(id, [{ paras: ['# 글 각주'], mark: { para: 21, offset: 1 } }]);
    fake.setBox(id, { paras: ['글 상자'], mark: { para: 2, offset: 0 }, frame: { x: 100, y: 200, lines: 3 } });
    const out = (await fake.docFind(id, '글')).matches.filter((m) => m.zone);
    expect(out.map((m) => [m.zone, m.page, m.lastPage, m.locked])).toEqual([
      ['header', 0, 1, false], ['header', 0, 1, false], ['footer', 0, 1, true], ['textBox', 0, 0, false], ['footnote', 1, 1, false],
    ]);
    fake.setMargin(id, 'footer', { paras: ['글 꼬리말'], hiddenOn: [0, 1] });
    expect((await fake.docFind(id, '꼬리말')).matches[0]).toMatchObject({ page: null, lastPage: null, hidden: true });
    // 번호 자리표와 빈칸은 글이 아니다.
    expect((await fake.docFind(id, '# 글')).total).toBe(0);
    // 네모는 달라는 쪽마다 하나.
    const [head] = out;
    const rects = await fake.docFindRects(id, [{ start: head.start, end: head.end }], [0, 1]);
    expect(rects.rects[0].map((r) => r.page)).toEqual([0, 1]);
  });

  test('묶음 빈칸은 빈칸이고, 찾는 법 셋을 따른다', async () => {
    const { fake, id } = setup(['제\u00a01\u2007조 제 1 조', 'AI ai FAIR', '가나 가 나', '3 13 3명']);
    const texts = async (q: string, o = {}) => (await fake.docFind(id, q, o)).matches.map((m) => m.text);
    expect(await texts('제 1 조')).toEqual(['제\u00a01\u2007조', '제 1 조']);
    expect(await texts('AI', { matchCase: true })).toEqual(['AI', 'AI']);
    expect(await texts('AI', { wholeWord: true })).toEqual(['AI', 'ai']);
    expect(await texts('가나', { ignoreSpace: true })).toEqual(['가나', '가 나']);
    expect(await texts('3', { wholeWord: true })).toEqual(['3', '3']);
    expect(await texts(' ', { ignoreSpace: true })).toEqual([]);
  });

  test('여러 그릇을 고친 묶음도 되돌리기 하나다', async () => {
    const { fake, id } = setup(['글']);
    fake.setMargin(id, 'header', { paras: ['글'] });
    const cmds = (await fake.docFind(id, '글')).matches.map((m): EditCmd => ({ kind: 'ReplaceRange', start: m.start, end: m.end, text: '말', expect: m.text }));
    const spot = { pos: pos(0, 1) };
    expect(await fake.docEdit(id, cmds.reverse(), spot)).toMatchObject({ heldCaret: true, caret: { pos: pos(0, 1) } });
    expect([fake.textOf(id), fake.marginTextOf(id, 'header')]).toEqual([['말'], ['말']]);
    expect(await fake.docUndo(id, spot)).toMatchObject({ heldCaret: true, caret: { pos: pos(0, 1) } });
    expect([fake.textOf(id), fake.marginTextOf(id, 'header')]).toEqual([['글'], ['글']]);
    expect(await fake.docRedo(id, spot)).toMatchObject({ heldCaret: true });
    expect([fake.textOf(id), fake.marginTextOf(id, 'header')]).toEqual([['말'], ['말']]);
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

describe('FakeBackend 모양 모형', () => {
  const bold = (s: TextPos, e: TextPos, v = true): EditCmd => ({ kind: 'FormatChars', start: s, end: e, props: { bold: v } });
  const paras = (s: TextPos, e: TextPos, props: ParaProps): EditCmd => ({ kind: 'FormatParas', start: s, end: e, props });
  const rev = async (fake: FakeBackend, id: string) => {
    const st = (await fake.docStatus(id)).status;
    return st.state === 'ready' ? st.revision : -1;
  };

  test('bold range then undo', async () => {
    const { fake, id } = setup(['가나다라마바']);
    const r = await fake.docEdit(id, [bold(pos(0, 2), pos(0, 5))]);
    expect(r.revision).toBe(1);
    expect(r.skipped).toBe(0);
    let f = await fake.docFormat(id, pos(0, 2), pos(0, 5));
    expect(f.chars.bold).toBe(true);
    expect(f.revision).toBe(1);
    f = await fake.docFormat(id, pos(0, 0), pos(0, 6));
    expect(f.chars.bold).toBeNull();
    expect(f.charsFirst.bold).toBe(false);
    const u = await fake.docUndo(id);
    expect(u?.revision).toBe(2);
    expect(u?.caret.pos).toEqual(pos(0, 2));
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 6))).chars.bold).toBe(false);
    const re = await fake.docRedo(id);
    expect(re?.revision).toBe(3);
    expect((await fake.docFormat(id, pos(0, 2), pos(0, 5))).chars.bold).toBe(true);
  });

  test('same value keeps revision and history', async () => {
    const { fake, id } = setup(['가나다']);
    await fake.docEdit(id, [bold(pos(0, 0), pos(0, 3))]);
    const r = await fake.docEdit(id, [bold(pos(0, 1), pos(0, 2))]);
    expect(r.revision).toBe(1);
    expect(await rev(fake, id)).toBe(1);
    // 빈 구간만 있어도 같은 값이다
    expect((await fake.docEdit(id, [bold(pos(0, 1), pos(0, 1), false)])).revision).toBe(1);
    // 되돌리기 한 번이면 처음으로 간다(같은 값 요청은 기록을 만들지 않았다)
    await fake.docUndo(id);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 3))).chars.bold).toBe(false);
    // 아직 저장 표시도 그대로: 같은 값은 고침이 아니다
    const other = setup(['가']);
    await other.fake.docEdit(other.id, [bold(pos(0, 0), pos(0, 1), false)]);
    expect((await other.fake.docStatus(other.id)).status).toMatchObject({ revision: 0, save: { state: 'saved' } });
  });

  test('mixed range then bold turns all on', async () => {
    const { fake, id } = setup(['가나다라']);
    await fake.docEdit(id, [bold(pos(0, 0), pos(0, 2))]);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 4))).chars.bold).toBeNull();
    await fake.docEdit(id, [bold(pos(0, 0), pos(0, 4))]);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 4))).chars.bold).toBe(true);
  });

  test('one request is one undo, across paragraphs', async () => {
    const { fake, id } = setup(['가나', '다라', '마바']);
    await fake.docEdit(id, [
      { kind: 'FormatChars', start: pos(0, 1), end: pos(2, 1), props: { italic: true, size: 1400, color: '#ff0000' } },
      paras(pos(0, 0), pos(2, 0), { align: 'center' }),
    ]);
    const f = await fake.docFormat(id, pos(0, 1), pos(2, 1));
    expect(f.chars).toMatchObject({ italic: true, size: 1400, color: '#ff0000', bold: false });
    expect(f.paras.align).toBe('center');
    await fake.docUndo(id);
    const g = await fake.docFormat(id, pos(0, 0), pos(2, 2));
    expect(g.chars).toMatchObject({ italic: false, size: 1000, color: '#000000' });
    expect(g.paras.align).toBe('justify');
  });

  test('caret state uses previous char; first value is the first char', async () => {
    const { fake, id } = setup(['가나다']);
    await fake.docEdit(id, [bold(pos(0, 0), pos(0, 1))]);
    expect((await fake.docFormat(id, pos(0, 1), pos(0, 1))).chars.bold).toBe(true);
    expect((await fake.docFormat(id, pos(0, 2), pos(0, 2))).chars.bold).toBe(false);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 0))).chars.bold).toBe(true);
    const f = await fake.docFormat(id, pos(0, 0), pos(0, 3));
    expect(f.chars.bold).toBeNull();
    expect(f.charsFirst.bold).toBe(true);
  });

  test('paragraph format: caret hits one paragraph, range covers all', async () => {
    const { fake, id } = setup(['가', '나', '다', '라']);
    await fake.docEdit(id, [paras(pos(1, 0), pos(1, 0), { align: 'right' })]);
    await fake.docEdit(id, [paras(pos(2, 0), pos(3, 1), { lineSpacing: { kind: 'fixed', value: 2000 }, indent: -500, spaceAfter: 300 })]);
    const all = await fake.docFormat(id, pos(0, 0), pos(3, 1));
    expect(all.paras.align).toBeNull();
    expect(all.paras.lineSpacing).toBeNull();
    const last = await fake.docFormat(id, pos(2, 0), pos(3, 0));
    expect(last.paras).toMatchObject({ lineSpacing: { kind: 'fixed', value: 2000 }, indent: -500, spaceAfter: 300, align: 'justify' });
    expect((await fake.docFormat(id, pos(1, 0), pos(1, 0))).paras.align).toBe('right');
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 0))).paras.align).toBe('justify');
  });

  test('locked paragraph is skipped and counted', async () => {
    const { fake, id } = setup(['가나', '다라', '마바']);
    fake.lockParagraph(id, 1);
    const r = await fake.docEdit(id, [bold(pos(0, 0), pos(2, 2))]);
    expect(r.skipped).toBe(1);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 2))).chars.bold).toBe(true);
    expect((await fake.docFormat(id, pos(1, 0), pos(1, 2))).chars.bold).toBe(false);
    expect((await fake.docFormat(id, pos(2, 0), pos(2, 2))).chars.bold).toBe(true);
    const f = await fake.docFormat(id, pos(1, 0), pos(1, 2));
    expect(f.locked).toBe(true);
    expect((await fake.docFormat(id, pos(0, 0), pos(2, 2))).locked).toBe(false);
    const p = await fake.docEdit(id, [paras(pos(0, 0), pos(2, 0), { align: 'left' })]);
    expect(p.skipped).toBe(1);
    // 잠긴 문단만이면 PART_LOCKED, 수정 번호 그대로
    const before = await rev(fake, id);
    await expect(fake.docEdit(id, [bold(pos(1, 0), pos(1, 2), false)])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    await expect(fake.docEdit(id, [paras(pos(1, 0), pos(1, 0), { align: 'center' })])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    await expect(fake.docEdit(id, [{ kind: 'ApplyStyle', start: pos(1, 0), end: pos(1, 0), style: 1 }])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    expect(await rev(fake, id)).toBe(before);
  });

  test('서식 붙이기: 모두 잠긴 범위는 건너뛰고, 요청 전부가 그러면 PART_LOCKED', async () => {
    const { fake, id } = setup(['가나', '다라', '마바']);
    await fake.docEdit(id, [bold(pos(0, 0), pos(0, 2))]);
    await fake.docCopyFormat(id, pos(0, 0), pos(0, 2));
    fake.lockParagraph(id, 2);
    const put = (p: number): EditCmd => ({ kind: 'PasteFormat', start: pos(p, 0), end: pos(p, 2) });
    const r = await fake.docEdit(id, [put(1), put(2)]);
    expect(r.skipped).toBe(1);
    expect((await fake.docFormat(id, pos(1, 0), pos(1, 2))).chars.bold).toBe(true);
    const before = await rev(fake, id);
    await expect(fake.docEdit(id, [put(2)])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    expect(await rev(fake, id)).toBe(before);
    expect((await fake.docFormat(id, pos(2, 0), pos(2, 2))).chars.bold).toBe(false);
  });

  test('docFonts는 글에 쓰인 글꼴만이고, 그린 글꼴의 대체 알림에 쓰인다', async () => {
    const { fake, id } = setup(['가나', '다라']);
    const fonts = async () => (await fake.docCatalog(id)).docFonts;
    expect(await fonts()).toEqual([{ name: '함초롬바탕', drawn: '함초롬바탕' }]);
    const font = (p: number): EditCmd => ({ kind: 'FormatChars', start: pos(p, 0), end: pos(p, 2), props: { font: '함초롬돋움' } });
    await fake.docEdit(id, [font(0)]);
    expect((await fonts()).map((f) => f.name)).toEqual(['함초롬바탕', '함초롬돋움']);
    await fake.docEdit(id, [font(1)]);
    expect((await fonts()).map((f) => f.name)).toEqual(['함초롬돋움']);
    const subs = new FontSubs(() => false);
    const page = document.createElement('div');
    page.innerHTML = '<svg><text font-family="\'함초롬돋움\',sans-serif">가</text></svg>';
    subs.seen('a', page);
    subs.docFonts('a', await fonts());
    expect(subs.list('a').map((x) => x.name)).toEqual(['함초롬돋움']);
  });

  test('catalog lists styles fonts colors', async () => {
    const { fake, id } = setup(['가나다라']);
    let c = await fake.docCatalog(id);
    expect(c.docId).toBe(id);
    expect(c.styles.map((s) => s.id)).toEqual([0, 1, 2]);
    for (const f of FIXED_FONTS) expect(c.fonts).toContain(f);
    expect(new Set(c.fonts).size).toBe(c.fonts.length);
    expect(c.colors).toEqual([]);
    expect(c.bullet).not.toBeNull();
    expect(c.numbering).not.toBeNull();
    expect(c.fontAddable).toBe(true);
    const cols = ['#ff0000', '#0000ff', '#00ff00', '#123456', '#abcdef'];
    for (let i = 0; i < 5; i++) {
      await fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 0), end: pos(0, i === 0 ? 3 : 1), props: { color: cols[i] } }]);
    }
    c = await fake.docCatalog(id);
    expect(c.colors.length).toBeLessThanOrEqual(4);
    expect(c.colors).not.toContain('#000000');
    expect(c.revision).toBe(5);
  });

  test('colors count only used, black excluded, most used first', async () => {
    const { fake, id } = setup(['가나다라마']);
    await fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 1), props: { color: '#0000ff' } }]);
    await fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 1), end: pos(0, 4), props: { color: '#c00000' } }]);
    expect((await fake.docCatalog(id)).colors).toEqual(['#c00000', '#0000ff']);
  });

  test('apply unknown style -> STYLE_NOT_FOUND', async () => {
    const { fake, id } = setup(['가']);
    const ap = (style: number): EditCmd => ({ kind: 'ApplyStyle', start: pos(0, 0), end: pos(0, 0), style });
    await expect(fake.docEdit(id, [ap(9)])).rejects.toMatchObject({ code: 'STYLE_NOT_FOUND' });
    expect(await rev(fake, id)).toBe(0);
    await fake.docEdit(id, [ap(1)]);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 0))).style).toBe(1);
    // 같은 스타일은 같은 값
    expect((await fake.docEdit(id, [ap(1)])).revision).toBe(1);
    await fake.docUndo(id);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 0))).style).toBe(0);
  });

  test('style survives split and join of text edits', async () => {
    const { fake, id } = setup(['가나다']);
    await fake.docEdit(id, [{ kind: 'ApplyStyle', start: pos(0, 0), end: pos(0, 0), style: 2 }]);
    await fake.docEdit(id, [{ kind: 'SplitParagraph', at: pos(0, 1) }]);
    expect((await fake.docFormat(id, pos(1, 0), pos(1, 0))).style).toBe(2);
    await fake.docUndo(id);
    await fake.docUndo(id);
    expect(fake.textOf(id)).toEqual(['가나다']);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 0))).style).toBe(0);
  });

  test('size out of range -> BAD_ARGS', async () => {
    const { fake, id } = setup(['가나']);
    const sz = (size: number): EditCmd => ({ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 2), props: { size } });
    await expect(fake.docEdit(id, [sz(99)])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(fake.docEdit(id, [sz(409_601)])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(fake.docEdit(id, [sz(1000.5)])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await fake.docEdit(id, [sz(100)]);
    await fake.docEdit(id, [sz(409_600)]);
    expect(await rev(fake, id)).toBe(2);
  });

  test('bad props: empty, spacing, ratio, color, line, head', async () => {
    const { fake, id } = setup(['가나']);
    const fc = (props: CharProps): EditCmd => ({ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 2), props });
    const bad = async (c: EditCmd) => expect(fake.docEdit(id, [c])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await bad(fc({}));
    await bad(fc({ bold: null, size: null }));
    await bad(fc({ spacing: -51 }));
    await bad(fc({ spacing: 51 }));
    await bad(fc({ ratio: 49 }));
    await bad(fc({ ratio: 201 }));
    await bad(fc({ color: 'red' }));
    await bad(fc({ color: '#FF0000' }));
    await bad(fc({ color: '#f00' }));
    await bad(fc({ font: '' }));
    for (const shade of ['#000000', '#ffffff', '#FFFF00', 'yellow', '']) await bad(fc({ shade }));
    const fp = (props: ParaProps): EditCmd => ({ kind: 'FormatParas', start: pos(0, 0), end: pos(0, 0), props });
    await bad(fp({}));
    await bad(fp({ lineSpacing: { kind: 'percent', value: 501 } }));
    await bad(fp({ lineSpacing: { kind: 'fixed', value: 409_601 } }));
    await bad(fp({ indent: 20_001 }));
    await bad(fp({ indent: -20_001 }));
    await bad(fp({ marginLeft: -1 }));
    await bad(fp({ marginRight: 20_001 }));
    await bad(fp({ spaceBefore: -1 }));
    await bad(fp({ head: { kind: 'level', value: 7 } }));
    expect(await rev(fake, id)).toBe(0);
    await fake.docEdit(id, [fp({ lineSpacing: { kind: 'percent', value: 0 }, indent: -20_000, marginLeft: 20_000 })]);
    expect(await rev(fake, id)).toBe(1);
  });

  test('취소선과 형광펜: 켜고, 섞이면 null, 서식 옮기기로도 간다', async () => {
    const { fake, id } = setup(['가나다', '라마']);
    const put = (props: CharProps, e = 2) => fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 0), end: pos(0, e), props }]);
    await put({ strike: true, shade: '#ffff00' });
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 2))).chars).toMatchObject({ strike: true, shade: '#ffff00' });
    const mixed = await fake.docFormat(id, pos(0, 0), pos(0, 3));
    expect(mixed.chars).toMatchObject({ strike: null, shade: null });
    expect('strike' in mixed).toBe(false); // 한글 문서의 답
    await fake.docCopyFormat(id, pos(0, 1), pos(0, 1));
    await fake.docEdit(id, [{ kind: 'PasteFormat', start: pos(1, 0), end: pos(1, 2) }]);
    expect((await fake.docFormat(id, pos(1, 0), pos(1, 2))).chars).toMatchObject({ strike: true, shade: '#ffff00' });
    await put({ strike: false, shade: 'none' });
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 3))).chars).toMatchObject({ strike: false, shade: 'none' });
    const at = await rev(fake, id);
    expect((await put({ shade: 'none' })).revision).toBe(at); // 지울 것이 없다
  });

  test('커서가 칠한 글 안이면 그 이어진 칠을, 잠긴 문단이 끼면 열린 문단의 값을 답한다', async () => {
    const { fake, id } = setup(['가나다라마', '바사']);
    const put = (p: number, s: number, e: number, props: CharProps) => fake.docEdit(id, [{ kind: 'FormatChars', start: pos(p, s), end: pos(p, e), props }]);
    await put(0, 1, 4, { shade: '#ffff00' });
    const run = async (o: number, e = o) => (await fake.docFormat(id, pos(0, o), pos(0, e))).shadeRun;
    expect([await run(0), await run(1), await run(2), await run(3), await run(4), await run(2, 3)]).toEqual([undefined, undefined, [1, 4], [1, 4], undefined, undefined]);
    await put(0, 0, 5, { bold: true });
    fake.lockParagraph(id, 1);
    expect((await fake.docFormat(id, pos(0, 0), pos(1, 2))).chars.bold).toBe(true);
    expect((await fake.docFormat(id, pos(0, 5), pos(1, 2))).chars.bold).toBe(false); // 열린 문단에 고른 글이 없다
  });

  test('range errors are BAD_POSITION', async () => {
    const { fake, id } = setup(['가나', '다라']);
    await expect(fake.docEdit(id, [bold(pos(1, 0), pos(0, 1))])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [bold(pos(0, 0), pos(0, 3))])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [bold(pos(0, 0), pos(2, 0))])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [bold(pos(0, 0), { section: 0, para: 0, offset: 1, cell: [{ section: 0, para: 0, control: 0, cell: 0 } as never] })])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docFormat(id, pos(1, 0), pos(0, 0))).rejects.toMatchObject({ code: 'BAD_POSITION' });
    expect(await rev(fake, id)).toBe(0);
  });

  test('font: unknown, not allowed, added', async () => {
    const { fake, id } = setup(['가나']);
    const fc = (font: string): EditCmd => ({ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 2), props: { font } });
    await expect(fake.docEdit(id, [fc('없는글꼴')])).rejects.toMatchObject({ code: 'FONT_NOT_FOUND' });
    fake.configureFormat(id, { fontAddable: false });
    await expect(fake.docEdit(id, [fc('궁서')])).rejects.toMatchObject({ code: 'FONT_NOT_ALLOWED' });
    // 글꼴을 바꿀 수 없는 문서는 문서에 이미 있는 글꼴도 막는다(핵심부 규칙, 조율자 결정)
    await expect(fake.docEdit(id, [fc('함초롬바탕'), bold(pos(0, 0), pos(0, 1))])).rejects.toMatchObject({ code: 'FONT_NOT_ALLOWED' });
    // 막힌 문서에서는 없는 이름도 FONT_NOT_FOUND보다 FONT_NOT_ALLOWED가 먼저다
    await expect(fake.docEdit(id, [fc('없는글꼴')])).rejects.toMatchObject({ code: 'FONT_NOT_ALLOWED' });
    expect(await rev(fake, id)).toBe(0);
    expect((await fake.docCatalog(id)).fontAddable).toBe(false);
    fake.configureFormat(id, { fontAddable: true });
    await fake.docEdit(id, [fc('궁서')]);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 2))).chars.font).toBe('궁서');
    // 다시 막으면 한 번 들어온 글꼴도 바꿀 수 없다
    fake.configureFormat(id, { fontAddable: false });
    await expect(fake.docEdit(id, [fc('궁서')])).rejects.toMatchObject({ code: 'FONT_NOT_ALLOWED' });
    await expect(fake.docEdit(id, [fc('굴림')])).rejects.toMatchObject({ code: 'FONT_NOT_ALLOWED' });
    expect(await rev(fake, id)).toBe(1);
  });

  test('check order follows the core: range, values, position, lock, document', async () => {
    const { fake, id } = setup(['가나', '다라']);
    const fc = (s: TextPos, e: TextPos, props: CharProps): EditCmd => ({ kind: 'FormatChars', start: s, end: e, props });
    const code = async (c: EditCmd) => {
      try {
        await fake.docEdit(id, [c]);
        return 'ok';
      } catch (e) {
        return (e as { code: string }).code;
      }
    };
    // ② 범위 규칙(거꾸로)이 ③ 값보다 먼저
    expect(await code(fc(pos(1, 0), pos(0, 1), { size: 1 }))).toBe('BAD_POSITION');
    // ③ 값이 ④ 문서 위치보다 먼저
    expect(await code(fc(pos(0, 0), pos(5, 0), { size: 1 }))).toBe('BAD_ARGS');
    expect(await code(fc(pos(0, 0), pos(5, 0), { bold: true }))).toBe('BAD_POSITION');
    // ③ 값이 ⑤ 잠금보다 먼저, ⑤ 잠금이 ⑥ 글꼴·스타일보다 먼저
    fake.lockParagraph(id, 1);
    expect(await code(fc(pos(1, 0), pos(1, 2), { size: 1 }))).toBe('BAD_ARGS');
    expect(await code(fc(pos(1, 0), pos(1, 2), { font: '없는글꼴' }))).toBe('PART_LOCKED');
    expect(await code({ kind: 'ApplyStyle', start: pos(1, 0), end: pos(1, 0), style: 9 })).toBe('PART_LOCKED');
    fake.configureFormat(id, { bullet: null });
    expect(await code({ kind: 'FormatParas', start: pos(1, 0), end: pos(1, 0), props: { head: { kind: 'bullet', value: 1 } } })).toBe('PART_LOCKED');
    expect(await code({ kind: 'FormatParas', start: pos(0, 0), end: pos(0, 0), props: { head: { kind: 'bullet', value: 1 } } })).toBe('NO_BULLET');
    // 입힐 글이 없는 빈 범위는 글꼴을 보지 않는다(같은 값)
    expect(await code(fc(pos(0, 1), pos(0, 1), { font: '없는글꼴' }))).toBe('ok');
    expect(await rev(fake, id)).toBe(0);
  });

  test('bullet, number and level', async () => {
    const { fake, id } = setup(['가', '나']);
    const cat = await fake.docCatalog(id);
    const head = (h: ParaProps['head'], s = pos(0, 0), e = pos(1, 0)): EditCmd => ({ kind: 'FormatParas', start: s, end: e, props: { head: h } });
    await fake.docEdit(id, [head({ kind: 'bullet', value: cat.bullet! }, pos(0, 0), pos(0, 0))]);
    let f = await fake.docFormat(id, pos(0, 0), pos(1, 0));
    expect(f.paras.head).toBeNull();
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 0))).paras.head).toBe('bullet');
    // 수준: 머리 없는 문단은 건너뛰되 세지 않는다
    const r = await fake.docEdit(id, [head({ kind: 'level', value: 2 })]);
    expect(r.skipped).toBe(0);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 0))).paras.level).toBe(2);
    expect((await fake.docFormat(id, pos(1, 0), pos(1, 0))).paras.level).toBe(0);
    await fake.docEdit(id, [head({ kind: 'number', value: cat.numbering! })]);
    f = await fake.docFormat(id, pos(0, 0), pos(1, 0));
    expect(f.paras.head).toBe('number');
    await fake.docEdit(id, [head({ kind: 'off' })]);
    expect((await fake.docFormat(id, pos(0, 0), pos(1, 0))).paras.head).toBe('none');
    fake.configureFormat(id, { bullet: null, numbering: null });
    await expect(fake.docEdit(id, [head({ kind: 'bullet', value: 1 })])).rejects.toMatchObject({ code: 'NO_BULLET' });
    await expect(fake.docEdit(id, [head({ kind: 'number', value: 1 })])).rejects.toMatchObject({ code: 'NO_NUMBERING' });
    const c2 = await fake.docCatalog(id);
    expect(c2.bullet).toBeNull();
    expect(c2.numbering).toBeNull();
  });

  test('typing inherits the char before; split and join carry shapes', async () => {
    const { fake, id } = setup(['가나다']);
    await fake.docEdit(id, [bold(pos(0, 0), pos(0, 2))]);
    await fake.docEdit(id, [ins(0, 2, 'xy')]);
    expect((await fake.docFormat(id, pos(0, 2), pos(0, 4))).chars.bold).toBe(true);
    await fake.docEdit(id, [ins(0, 5, 'z')]);
    expect((await fake.docFormat(id, pos(0, 5), pos(0, 6))).chars.bold).toBe(false);
    await fake.docEdit(id, [{ kind: 'SplitParagraph', at: pos(0, 4) }]);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 4))).chars.bold).toBe(true);
    expect((await fake.docFormat(id, pos(1, 0), pos(1, 2))).chars.bold).toBe(false);
    await fake.docEdit(id, [{ kind: 'JoinWithPrevious', at: pos(1, 0) }]);
    expect(fake.textOf(id)).toEqual(['가나xy다z']);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 4))).chars.bold).toBe(true);
    expect((await fake.docFormat(id, pos(0, 4), pos(0, 6))).chars.bold).toBe(false);
    await fake.docEdit(id, [{ kind: 'DeleteRange', from: pos(0, 1), to: pos(0, 5) }]);
    expect(fake.textOf(id)).toEqual(['가z']);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 2))).chars.bold).toBeNull();
    await fake.docUndo(id);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 4))).chars.bold).toBe(true);
  });

  test('format does not disturb pictures; text-only edits still bump', async () => {
    const { fake, id } = setup(['가나']);
    const info = await fake.picPut(id, png(20, 20));
    await fake.docEdit(id, [insPic(0, 1, info.name)]);
    await fake.docEdit(id, [bold(pos(0, 0), pos(0, 2))]);
    expect((await fake.docPictures(id, [0])).pages[0].pictures).toHaveLength(1);
    const r = await fake.docEdit(id, [ins(0, 0, '')]);
    expect(r.revision).toBe(3);
  });

  test('view-only doc answers format queries as locked; plain doc too', async () => {
    const { fake, id } = setup(['가나']);
    fake.switchViewOnlyOnNextEdit(id);
    await expect(fake.docEdit(id, [bold(pos(0, 0), pos(0, 1))])).rejects.toMatchObject({ code: 'NOT_EDITABLE' });
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 1))).locked).toBe(true);
    expect((await fake.docCatalog(id)).styles.length).toBeGreaterThan(0);
    const old = fake.add({ name: 'b.hwp', pages: [{ index: 0, width: 794, height: 1123, pageNumber: 1 }] });
    expect((await fake.docFormat(old.docId, pos(0, 0), pos(0, 0))).locked).toBe(true);
    await expect(fake.docFormat('nope', pos(0, 0), pos(0, 0))).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
  });

  test('not ready doc: NOT_READY', async () => {
    let now = 0;
    const fake = new FakeBackend({ clock: () => now });
    const d = fake.add({ name: 'c.hwp', pages: [], openMs: 100 });
    await expect(fake.docFormat(d.docId, pos(0, 0), pos(0, 0))).rejects.toMatchObject({ code: 'NOT_READY' });
    await expect(fake.docCatalog(d.docId)).rejects.toMatchObject({ code: 'NOT_READY' });
    now = 200;
    expect((await fake.docCatalog(d.docId)).docId).toBe(d.docId);
  });

  test('format sample doc and revert original', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const d = fake.addFormatSample('s.hwp');
    const id = d.docId;
    const c = await fake.docCatalog(id);
    expect(c.styles).toHaveLength(3);
    expect(c.colors).toHaveLength(2);
    expect(c.bullet).not.toBeNull();
    const n = fake.textOf(id).length;
    const locked = [...Array(n).keys()].filter((p) => fake.isLocked(id, p));
    expect(locked).toHaveLength(1);
    const r = await fake.docEdit(id, [bold(pos(0, 0), pos(n - 1, 1))]);
    expect(r.skipped).toBe(1);
    fake.setOriginalKept(id, true);
    await fake.docRevertOriginal(id);
    expect((await fake.docCatalog(id)).colors).toHaveLength(2);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 1))).chars.bold).toBe(true);
    expect((await fake.docStatus(id)).status).toMatchObject({ revision: 0 });
  });
});

describe('FakeBackend 표 모형 (M3e)', () => {
  const T0 = { section: 0, para: 1, cell: [], control: 0 };
  const range = (top: number, left: number, bottom: number, right: number) => ({ top, left, bottom, right });
  const sample = () => {
    const fake = new FakeBackend({ clock: () => 0 });
    return { fake, id: fake.addTableSample('t.hwp').docId };
  };
  const rowTotals = (fake: FakeBackend, id: string, ref: TableRef = T0) => {
    const st = fake.tableState(id, ref);
    return Array.from({ length: st.rows }, (_, r) =>
      st.cells.filter((c) => c.row <= r && r < c.row + c.rowSpan).reduce((s, c) => s + c.width, 0),
    );
  };
  const listOf = async (fake: FakeBackend, id: string, pages = [0]) => (await fake.tables(id, pages)).pages[0].tables;

  test('sample doc has a 3x3 table with one merged cell', async () => {
    const { fake, id } = sample();
    const st = fake.tableState(id, T0);
    expect([st.rows, st.cols, st.cells.length]).toEqual([3, 3, 8]);
    expect(st.cells.filter((c) => c.colSpan > 1 || c.rowSpan > 1)).toHaveLength(1);
    expect(fake.tableRefs(id)).toEqual([T0]);
    const nested = new FakeBackend({ clock: () => 0 });
    const nid = nested.addNestedTableSample('n.hwp').docId;
    const items = await listOf(nested, nid);
    expect(items.map((x) => x.depth)).toEqual([0, 1]);
    expect(items[1].at.cell).toEqual([{ control: 0, cell: 3, para: 0 }]);
  });

  test('fake insert row / delete rows / last row', async () => {
    const { fake, id } = sample();
    let r = await fake.docEdit(id, [{ kind: 'TableInsertRow', table: T0, row: 0, below: true }]);
    expect(fake.tableState(id, T0).rows).toBe(4);
    expect(r.revision).toBe(1);
    expect(r.cells).toBeNull();
    // 새 줄 1의 첫 칸(칸 번호 2)에서 시작한다.
    expect(r.caret.pos).toMatchObject({ para: 1, offset: 0, cell: [{ control: 0, cell: 2, para: 0 }] });
    expect(rowTotals(fake, id)).toEqual(Array(4).fill(rowTotals(fake, id)[0]));
    r = await fake.docEdit(id, [{ kind: 'TableDeleteRows', table: T0, top: 1, bottom: 2 }]);
    expect(fake.tableState(id, T0).rows).toBe(2);
    expect(fake.tableState(id, T0).cells.filter((c) => c.row === 1).map((c) => c.text)).toEqual(['G', 'H', 'I']);
    const rev = r.revision;
    await expect(fake.docEdit(id, [{ kind: 'TableDeleteRows', table: T0, top: 0, bottom: 1 }])).rejects.toMatchObject({ code: 'LAST_ROW' });
    await expect(fake.docEdit(id, [{ kind: 'TableDeleteCols', table: T0, left: 0, right: 2 }])).rejects.toMatchObject({ code: 'LAST_COL' });
    expect((await fake.docStatus(id)).status).toMatchObject({ revision: rev });
    await expect(fake.docEdit(id, [{ kind: 'TableDeleteRows', table: T0, top: 1, bottom: 5 }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
  });

  test('insert row inside a vertical merge grows the merge; delete anchor row keeps the cell', async () => {
    const { fake, id } = sample();
    await fake.docEdit(id, [{ kind: 'TableMerge', table: T0, range: range(1, 0, 2, 0) }]);
    expect(fake.tableState(id, T0).cells.find((c) => c.rowSpan === 2)).toBeTruthy();
    await fake.docEdit(id, [{ kind: 'TableInsertRow', table: T0, row: 1, below: true }]);
    expect(fake.tableState(id, T0).cells.find((c) => c.rowSpan > 1)).toMatchObject({ row: 1, rowSpan: 3 });
    await fake.docEdit(id, [{ kind: 'TableDeleteRows', table: T0, top: 1, bottom: 1 }]);
    expect(fake.tableState(id, T0).cells.find((c) => c.rowSpan > 1)).toMatchObject({ row: 1, rowSpan: 2 });
  });

  test('insert col keeps others; delete cols through a horizontal merge', async () => {
    const { fake, id } = sample();
    const before = rowTotals(fake, id)[0];
    await fake.docEdit(id, [{ kind: 'TableInsertCol', table: T0, col: 0, right: true }]);
    const st = fake.tableState(id, T0);
    expect(st.cols).toBe(4);
    // 합친 칸(0,0)-(0,1) 사이에 새 금이 끼어 칸 수가 3으로 늘고 너비가 같이 는다.
    expect(st.cells.find((c) => c.text === '합침')).toMatchObject({ colSpan: 3 });
    expect(rowTotals(fake, id).every((x) => x === rowTotals(fake, id)[0])).toBe(true);
    expect(rowTotals(fake, id)[0]).toBeGreaterThan(before);
    await fake.docEdit(id, [{ kind: 'TableDeleteCols', table: T0, left: 1, right: 1 }]);
    expect(fake.tableState(id, T0).cols).toBe(3);
    expect(fake.tableState(id, T0).cells.find((c) => c.text === '합침')).toMatchObject({ colSpan: 2 });
    expect(rowTotals(fake, id)[1]).toBe(rowTotals(fake, id)[0]);
  });

  test('insert col fits to the place width, or refuses with TABLE_TOO_NARROW', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['가', '나']).docId;
    await fake.docEdit(id, [{ kind: 'TableCreate', at: pos(1, 0), rows: 1, cols: 20 }]);
    const ref = fake.tableRefs(id)[0];
    await fake.docEdit(id, [{ kind: 'TableInsertCol', table: ref, col: 0, right: true }]);
    expect(rowTotals(fake, id, ref)[0]).toBeLessThanOrEqual(650 * 75);
    let narrow = false;
    for (let i = 0; i < 12 && !narrow; i++) {
      const rev = (await fake.docStatus(id)).status;
      try {
        await fake.docEdit(id, [{ kind: 'TableInsertCol', table: ref, col: 0, right: true }]);
      } catch (e) {
        narrow = true;
        expect(e).toMatchObject({ code: 'TABLE_TOO_NARROW' });
        expect((await fake.docStatus(id)).status).toEqual(rev);
      }
    }
    expect(narrow).toBe(true);
  });

  test('fake merge not rect', async () => {
    const { fake, id } = sample();
    // 합친 칸(0,0)-(0,1)을 반만 걸치는 범위
    await expect(fake.docEdit(id, [{ kind: 'TableMerge', table: T0, range: range(0, 1, 1, 1) }])).rejects.toMatchObject({ code: 'CELLS_NOT_RECT' });
    await expect(fake.docEdit(id, [{ kind: 'TableMerge', table: T0, range: range(1, 1, 1, 1) }])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    expect((await fake.docStatus(id)).status).toMatchObject({ revision: 0 });
    const r = await fake.docEdit(id, [{ kind: 'TableMerge', table: T0, range: range(1, 0, 2, 1) }]);
    expect(r.cells).toEqual({ table: T0, range: range(1, 0, 2, 1) });
    expect(fake.tableState(id, T0).cells.find((c) => c.rowSpan === 2 && c.colSpan === 2)).toMatchObject({ text: 'D\nE\nG\nH' });
    expect(r.caret.pos.cell).toHaveLength(1);
  });

  test('split: unmerge, into counts, too narrow, bad args', async () => {
    const { fake, id } = sample();
    let r = await fake.docEdit(id, [{ kind: 'TableSplit', table: T0, at: { row: 0, col: 1 }, into: null }]);
    expect(fake.tableState(id, T0).cells).toHaveLength(9);
    expect(r.cells).toEqual({ table: T0, range: range(0, 0, 0, 1) });
    await expect(fake.docEdit(id, [{ kind: 'TableSplit', table: T0, at: { row: 0, col: 0 }, into: null }])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    r = await fake.docEdit(id, [{ kind: 'TableSplit', table: T0, at: { row: 1, col: 1 }, into: [2, 1] }]);
    let st = fake.tableState(id, T0);
    expect([st.rows, st.cols, st.cells.length]).toEqual([4, 3, 10]);
    expect(r.cells).toEqual({ table: T0, range: range(1, 1, 2, 1) });
    expect(rowTotals(fake, id).every((x) => x === rowTotals(fake, id)[0])).toBe(true);
    r = await fake.docEdit(id, [{ kind: 'TableSplit', table: T0, at: { row: 0, col: 2 }, into: [1, 2] }]);
    st = fake.tableState(id, T0);
    expect([st.rows, st.cols]).toEqual([4, 4]);
    expect(rowTotals(fake, id).every((x) => x === rowTotals(fake, id)[0])).toBe(true);
    const rev = (await fake.docStatus(id)).status;
    await expect(fake.docEdit(id, [{ kind: 'TableSplit', table: T0, at: { row: 3, col: 0 }, into: [1, 10] }])).rejects.toMatchObject({ code: 'TABLE_TOO_NARROW' });
    await expect(fake.docEdit(id, [{ kind: 'TableSplit', table: T0, at: { row: 3, col: 0 }, into: [11, 1] }])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    expect((await fake.docStatus(id)).status).toEqual(rev);
  });

  test('split a merged cell into counts', async () => {
    const { fake, id } = sample();
    await fake.docEdit(id, [{ kind: 'TableMerge', table: T0, range: range(1, 0, 2, 1) }]);
    await fake.docEdit(id, [{ kind: 'TableSplit', table: T0, at: { row: 1, col: 1 }, into: [2, 2] }]);
    const st = fake.tableState(id, T0);
    expect(st.cells).toHaveLength(8);
    expect(st.cells.every((c) => c.rowSpan === 1 && c.colSpan === 1)).toBe(false);
    expect([st.rows, st.cols]).toEqual([3, 3]);
  });

  test('fake move line keeps total width', async () => {
    const { fake, id } = sample();
    const total = rowTotals(fake, id)[0];
    const r = await fake.docEdit(id, [{ kind: 'TableMoveLine', table: T0, line: 1, delta: 750 }]);
    expect(r.cells).toBeNull();
    expect(rowTotals(fake, id)).toEqual([total, total, total]);
    const st = fake.tableState(id, T0);
    // 금 1을 가로지르는 합친 칸은 그대로다.
    expect(st.cells.find((c) => c.text === '합침')!.width).toBe(total - st.cells.find((c) => c.text === 'C')!.width);
    const d = st.cells.find((c) => c.text === 'D')!;
    expect(d.width).toBe(Math.floor(total / 3) + 750);
    expect(st.cells.find((c) => c.text === 'E')!.width).toBe(Math.floor(total / 3) - 750);
    const rev = (await fake.docStatus(id)).status;
    await expect(fake.docEdit(id, [{ kind: 'TableMoveLine', table: T0, line: 1, delta: -30000 }])).rejects.toMatchObject({ code: 'TABLE_TOO_NARROW' });
    // 오른쪽 끝 금은 표 너비를 바꾼다. 0은 할 일이 없다.
    await fake.docEdit(id, [{ kind: 'TableMoveLine', table: T0, line: 3, delta: -500 }]);
    expect(rowTotals(fake, id)).toEqual([total - 500, total - 500, total - 500]);
    const rev2 = (await fake.docStatus(id)).status;
    await fake.docEdit(id, [{ kind: 'TableMoveLine', table: T0, line: 2, delta: 0 }]);
    expect((await fake.docStatus(id)).status).toEqual(rev2);
    expect(rev).not.toEqual(rev2);
    await expect(fake.docEdit(id, [{ kind: 'TableMoveLine', table: T0, line: 4, delta: 1 }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
  });

  test('title: the top rows, shown by the page tables', async () => {
    const { fake, id } = sample();
    const rows = async () => (await fake.tables(id, [0])).pages[0].tables[0].titleRows;
    expect(await rows()).toBe(0);
    await fake.docEdit(id, [{ kind: 'TableTitle', table: T0, rows: 1 }]);
    expect(await rows()).toBe(1);
    await fake.docUndo(id);
    expect(await rows()).toBe(0);
    const all = fake.tableState(id, T0).rows;
    await expect(fake.docEdit(id, [{ kind: 'TableTitle', table: T0, rows: all }])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(fake.docEdit(id, [{ kind: 'TableTitle', table: T0, rows: all + 1 }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
  });

  test('pad: only the given sides; no room for text is refused', async () => {
    const { fake, id } = sample();
    const pads = () => fake.tableState(id, T0).cells.map((c) => c.pad);
    const before = pads();
    const r = await fake.docEdit(id, [{ kind: 'TablePad', table: T0, range: range(0, 0, 0, 0), pad: { left: 850, right: null, top: null, bottom: 0 } }]);
    expect(r.cells).toEqual({ table: T0, range: range(0, 0, 0, 0) });
    expect(pads()[0]).toEqual([850, before[0][1], before[0][2], 0]);
    expect(pads().slice(1)).toEqual(before.slice(1));
    await fake.docUndo(id);
    expect(pads()).toEqual(before);
    const none = { left: null, right: null, top: null, bottom: null };
    const refused = (pad: CellPad) => fake.docEdit(id, [{ kind: 'TablePad', table: T0, range: range(0, 0, 0, 0), pad }]);
    await expect(refused(none)).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(refused({ ...none, top: 5670 })).rejects.toMatchObject({ code: 'BAD_ARGS' });
  });

  test('align: cells in the range, shown by the page tables', async () => {
    const { fake, id } = sample();
    const aligns = async () => (await fake.tables(id, [0])).pages[0].tables[0].cells.map((c) => c.align);
    const before = await aligns();
    const r = await fake.docEdit(id, [{ kind: 'TableAlign', table: T0, range: range(1, 0, 1, 1), align: 'bottom' }]);
    expect(r.cells).toEqual({ table: T0, range: range(1, 0, 1, 1) });
    const after = await aligns();
    expect(after.filter((a) => a === 'bottom')).toHaveLength(2);
    await fake.docUndo(id);
    expect(await aligns()).toEqual(before);
  });

  test('fill and border: values, cells selection, noop', async () => {
    const { fake, id } = sample();
    let r = await fake.docEdit(id, [{ kind: 'TableFill', table: T0, range: range(1, 0, 1, 1), color: '#fff2cc' }]);
    expect(r.cells).toEqual({ table: T0, range: range(1, 0, 1, 1) });
    expect(fake.tableState(id, T0).cells.filter((c) => c.fill === '#fff2cc').map((c) => c.text)).toEqual(['D', 'E']);
    const rev = r.revision;
    r = await fake.docEdit(id, [{ kind: 'TableFill', table: T0, range: range(1, 0, 1, 1), color: '#fff2cc' }]);
    expect(r.revision).toBe(rev);
    await fake.docEdit(id, [{ kind: 'TableFill', table: T0, range: range(1, 0, 1, 1), color: null }]);
    expect(fake.tableState(id, T0).cells.every((c) => c.fill === null)).toBe(true);
    await fake.docEdit(id, [{ kind: 'TableBorder', table: T0, range: range(1, 1, 1, 1), border: 'none' }]);
    expect(fake.tableState(id, T0).cells.find((c) => c.text === 'E')!.sides).toEqual([false, false, false, false]);
    r = await fake.docEdit(id, [{ kind: 'TableBorder', table: T0, range: range(1, 1, 1, 1), border: 'outside' }]);
    expect(fake.tableState(id, T0).cells.find((c) => c.text === 'E')!.sides).toEqual([true, true, true, true]);
    expect(r.cells).toEqual({ table: T0, range: range(1, 1, 1, 1) });
    await expect(fake.docEdit(id, [{ kind: 'TableFill', table: T0, range: range(0, 0, 3, 0), color: null }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [{ kind: 'TableFill', table: T0, range: range(0, 0, 0, 0), color: 'red' }])).rejects.toMatchObject({ code: 'BAD_ARGS' });
  });

  test('fake create 3x4 and delete', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['앞', '뒤']).docId;
    await expect(fake.docEdit(id, [{ kind: 'TableCreate', at: pos(1, 0), rows: 0, cols: 3 }])).rejects.toMatchObject({ code: 'TABLE_SIZE' });
    await expect(fake.docEdit(id, [{ kind: 'TableCreate', at: pos(1, 0), rows: 3, cols: 21 }])).rejects.toMatchObject({ code: 'TABLE_SIZE' });
    const r = await fake.docEdit(id, [{ kind: 'TableCreate', at: pos(1, 0), rows: 3, cols: 4 }]);
    const ref = fake.tableRefs(id)[0];
    expect(ref).toEqual({ section: 0, para: 1, cell: [], control: 0 });
    const st = fake.tableState(id, ref);
    expect([st.rows, st.cols, st.cells.length]).toEqual([3, 4, 12]);
    expect(rowTotals(fake, id, ref)[0]).toBe(650 * 75 - 566);
    expect(r.cells).toBeNull();
    expect(r.caret.pos).toMatchObject({ para: 1, cell: [{ control: 0, cell: 0, para: 0 }] });
    const d = await fake.docEdit(id, [{ kind: 'TableDelete', table: ref }]);
    expect(fake.tableRefs(id)).toEqual([]);
    expect(d.caret.pos).toEqual(pos(1, 0));
    await expect(fake.docEdit(id, [{ kind: 'TableDelete', table: ref }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
  });

  test('nested table: create inside a cell, row ops by path, delete', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addNestedTableSample('n.hwp').docId;
    const inner = { section: 0, para: 1, cell: [{ control: 0, cell: 3, para: 0 }], control: 0 };
    expect(fake.tableState(id, inner).rows).toBe(2);
    await fake.docEdit(id, [{ kind: 'TableInsertRow', table: inner, row: 1, below: true }]);
    expect(fake.tableState(id, inner).rows).toBe(3);
    // 칸 안에 새 표. 좁은 칸에는 20칸을 넣을 수 없다.
    const at = { section: 0, para: 1, offset: 0, cell: [{ control: 0, cell: 0, para: 0 }] };
    await expect(fake.docEdit(id, [{ kind: 'TableCreate', at, rows: 1, cols: 20 }])).rejects.toMatchObject({ code: 'TABLE_TOO_NARROW' });
    const r = await fake.docEdit(id, [{ kind: 'TableCreate', at, rows: 2, cols: 2 }]);
    const made = { section: 0, para: 1, cell: [{ control: 0, cell: 0, para: 0 }], control: 0 };
    expect(fake.tableState(id, made).cells).toHaveLength(4);
    expect(r.caret.pos.cell).toEqual([{ control: 0, cell: 0, para: 0 }, { control: 0, cell: 0, para: 0 }]);
    // 바깥 줄을 넣어도 안쪽 표는 따라간다(칸 번호는 밀린다).
    await fake.docEdit(id, [{ kind: 'TableInsertRow', table: T0, row: 0, below: false }]);
    expect(fake.tableState(id, { ...inner, cell: [{ control: 0, cell: 5, para: 0 }] }).rows).toBe(3);
    await expect(fake.docEdit(id, [{ kind: 'TableInsertRow', table: inner, row: 0, below: true }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await fake.docEdit(id, [{ kind: 'TableDelete', table: { ...inner, cell: [{ control: 0, cell: 5, para: 0 }] } }]);
    expect((await listOf(fake, id)).map((x) => x.depth)).toEqual([0, 1]);
  });

  test('fake tables boxes inside table box', async () => {
    const { fake, id } = sample();
    const [item] = await listOf(fake, id);
    expect(item).toMatchObject({ at: T0, rows: 3, cols: 3, depth: 0, locked: false, page: 0 });
    expect(item.anchor).toEqual(pos(1, 0));
    expect(item.cells).toHaveLength(8);
    expect(item.placeW).toBe(650);
    for (const c of item.cells) {
      expect(c.x).toBeGreaterThanOrEqual(item.x);
      expect(c.y).toBeGreaterThanOrEqual(item.y);
      expect(c.x + c.w).toBeLessThanOrEqual(item.x + item.w + 1e-6);
      expect(c.y + c.h).toBeLessThanOrEqual(item.y + item.h + 1e-6);
      expect(c.minW).toBeCloseTo(2020 / 75);
      expect(c.start.cell).toHaveLength(1);
      expect(c.end.offset).toBeGreaterThanOrEqual(0);
    }
    // 표는 앵커 문단 줄 아래에서 시작한다.
    expect(item.y).toBeGreaterThan(FAKE_MODEL.originY + FAKE_MODEL.lineHeight);
    expect((await fake.tables(id, [0, 0, 1])).pages.map((p) => [p.page, p.tables.length])).toEqual([[0, 1], [1, 0]]);
    expect((await fake.tables(id, [])).pages).toEqual([]);
    await expect(fake.tables(id, Array.from({ length: 9 }, (_, i) => i))).rejects.toMatchObject({ code: 'BAD_ARGS' });
    // 칸 안 표는 바깥 표 칸 안에 들어간다.
    const nested = new FakeBackend({ clock: () => 0 });
    const nid = nested.addNestedTableSample('n.hwp').docId;
    const [outer, inner] = await listOf(nested, nid);
    const host = outer.cells[3];
    expect(inner.x).toBeGreaterThanOrEqual(host.x);
    expect(inner.y).toBeGreaterThanOrEqual(host.y);
    expect(inner.x + inner.w).toBeLessThanOrEqual(host.x + host.w);
    expect(inner.y + inner.h).toBeLessThanOrEqual(host.y + host.h);
    expect(inner.placeW).toBeCloseTo((host.w * 75 - 1020) / 75);
    // 놓인 문단이 잠기면 locked.
    fake.lockParagraph(id, 1);
    expect((await listOf(fake, id))[0].locked).toBe(true);
  });

  test('table commands lock, ref and mix rules', async () => {
    const { fake, id } = sample();
    await expect(fake.docEdit(id, [{ kind: 'TableDelete', table: { ...T0, control: 1 } }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [{ kind: 'TableDelete', table: { ...T0, para: 0 } }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    // 둘 이상이거나 글 명령과 섞이면 BAD_ARGS, 그림 명령과 섞이면 그림 규칙이 먼저라 BAD_POSITION(핵심부 `apply`와 같다).
    const del: EditCmd = { kind: 'TableDelete', table: T0 };
    await expect(fake.docEdit(id, [del, del])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(fake.docEdit(id, [del, ins(0, 0, 'x')])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(fake.docEdit(id, [del, { kind: 'DeletePicture', target: ref(0) }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    await expect(fake.docEdit(id, [{ kind: 'DeletePicture', target: ref(0) }, del])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    expect((await fake.docStatus(id)).status).toMatchObject({ revision: 0 });
    fake.lockParagraph(id, 1);
    await expect(fake.docEdit(id, [del])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    await expect(fake.docEdit(id, [{ kind: 'TableCreate', at: pos(1, 0), rows: 1, cols: 1 }])).rejects.toMatchObject({ code: 'PART_LOCKED' });
    expect(fake.tableRefs(id)).toHaveLength(1);
  });

  test('fake undo restores table', async () => {
    const { fake, id } = sample();
    const snap = () => JSON.stringify(fake.tableState(id, T0));
    const first = snap();
    await fake.docEdit(id, [{ kind: 'TableInsertRow', table: T0, row: 2, below: true }]);
    const second = snap();
    expect(second).not.toBe(first);
    await fake.docEdit(id, [{ kind: 'TableDelete', table: T0 }]);
    expect(fake.tableRefs(id)).toEqual([]);
    let r = await fake.docUndo(id);
    expect(snap()).toBe(second);
    expect(r!.caret.pos.para).toBe(1);
    r = await fake.docUndo(id);
    expect(snap()).toBe(first);
    r = await fake.docRedo(id);
    expect(snap()).toBe(second);
    await fake.docRedo(id);
    expect(fake.tableRefs(id)).toEqual([]);
    // 표 명령 뒤 글 편집은 표 자리를 따라간다.
    await fake.docUndo(id);
    await fake.docEdit(id, [{ kind: 'SplitParagraph', at: pos(0, 1) }]);
    expect(fake.tableRefs(id)[0].para).toBe(2);
  });

  test('doc caret works inside a table cell', async () => {
    const { fake, id } = sample();
    const [item] = await listOf(fake, id);
    const rect = await fake.docCaret(id, item.cells[3].start);
    expect(rect!.x).toBeGreaterThan(item.cells[3].x);
    expect(rect!.y).toBeGreaterThanOrEqual(item.cells[3].y);
    await expect(fake.docCaret(id, { ...item.cells[0].start, cell: [{ control: 0, cell: 99, para: 0 }] })).rejects.toMatchObject({ code: 'BAD_POSITION' });
  });
});

describe('FakeBackend 새 문서 모형 (M3f)', () => {
  test('doc_new는 새 문서 1, 2를 만들고 newDoc을 단다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const a = await fake.docNew();
    const b = await fake.docNew('hwp');
    expect([a.name, b.name]).toEqual(['새 문서 1', '새 문서 2']);
    expect(a.format).toBe('hwpx');
    expect(b.format).toBe('hwp');
    expect(a.newDoc).toEqual({ untitled: true, blank: true });
    expect(a.existing).toBe(false);
    expect(fake.textOf(a.docId)).toEqual(['']);
    const st = await fake.docStatus(a.docId);
    expect(st.status).toMatchObject({ state: 'ready', editable: { editable: true }, originalKept: false });
    await expect(fake.docRevertOriginal(a.docId)).rejects.toMatchObject({ code: 'NO_ORIGINAL' });
  });

  test('doc_new는 hwpx·hwp 밖의 형식을 BAD_ARGS로 거절한다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    await expect(fake.docNew('hwp3' as unknown as 'hwp')).rejects.toMatchObject({ code: 'BAD_ARGS' });
    expect(await fake.docList()).toEqual([]);
  });

  test("doc_new 'md'·'odt'는 그 형식의 새 문서를 만든다", async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const s = await fake.docNew('md');
    expect([s.name, s.format, s.newDoc]).toEqual(['새 문서 1', 'md', { untitled: true, blank: true }]);
    const o = await fake.docNew('odt');
    expect([o.name, o.format, o.newDoc]).toEqual(['새 문서 2', 'odt', { untitled: true, blank: true }]);
  });

  test('고치면 blank가 false가 되고 모두 되돌리면 다시 true', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const s = await fake.docNew();
    await fake.docEdit(s.docId, [ins(0, 0, '가')]);
    expect((await fake.docStatus(s.docId)).newDoc).toEqual({ untitled: true, blank: false });
    await fake.docUndo(s.docId);
    expect((await fake.docStatus(s.docId)).newDoc).toEqual({ untitled: true, blank: true });
  });

  test('손대지 않은 새 문서를 닫으면 번호가 돌아온다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const a = await fake.docNew();
    await fake.docClose(a.docId);
    expect((await fake.docNew()).name).toBe('새 문서 1');
  });

  test('고친 이름 없는 문서를 닫으면 남은 파일로 치고 번호를 피한다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const a = await fake.docNew();
    const b = await fake.docNew();
    await fake.docEdit(a.docId, [ins(0, 0, '가')]);
    await fake.docClose(a.docId);
    await fake.docClose(b.docId); // 손대지 않음: 파일 없음
    expect((await fake.docNew()).name).toBe('새 문서 2');
    expect((await fake.docNew()).name).toBe('새 문서 3');
  });

  test('고쳤다가 모두 되돌린 뒤 닫으면 파일이 없다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const a = await fake.docNew();
    await fake.docEdit(a.docId, [ins(0, 0, '가')]);
    await fake.docUndo(a.docId);
    await fake.docClose(a.docId);
    expect((await fake.docNew()).name).toBe('새 문서 1');
  });

  test('열린 번호와 남은 파일 번호를 모두 피한 가장 작은 번호', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const a = await fake.docNew();
    const b = await fake.docNew();
    const c = await fake.docNew();
    await fake.docEdit(b.docId, [ins(0, 0, '나')]);
    await fake.docClose(b.docId); // 2 파일 남음
    await fake.docClose(c.docId); // 3 없음
    expect(a.name).toBe('새 문서 1');
    expect((await fake.docNew()).name).toBe('새 문서 3');
  });

  test('doc_discard는 이름 없는 문서를 닫고 파일도 남기지 않는다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const a = await fake.docNew();
    await fake.docEdit(a.docId, [ins(0, 0, '가')]);
    await fake.docDiscard(a.docId);
    await expect(fake.docStatus(a.docId)).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
    expect((await fake.docNew()).name).toBe('새 문서 1');
  });

  test('doc_discard는 이름 없는 문서만 받는다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const recv = fake.addEditable('a.hwp', ['가']);
    await expect(fake.docDiscard(recv.docId)).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(fake.docDiscard('nope')).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
    expect(await fake.docList()).toHaveLength(1);
    const a = await fake.docNew();
    await fake.devSaveAs(a.docId, '/x/이름.hwpx');
    await expect(fake.docDiscard(a.docId)).rejects.toMatchObject({ code: 'BAD_ARGS' });
    expect(await fake.docList()).toHaveLength(2);
  });

  test('이름을 정하면 untitled가 false가 되고 이름이 바뀐다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const a = await fake.docNew();
    await fake.docEdit(a.docId, [ins(0, 0, '가')]);
    const r = await fake.devSaveAs(a.docId, '/work/이름.hwpx');
    expect(r.name).toBe('이름.hwpx');
    expect(r.newDoc).toEqual({ untitled: false, blank: false });
    expect(r.format).toBe('hwpx');
    expect((await fake.docStatus(a.docId)).status).toMatchObject({ originalKept: false, save: { state: 'saved' } });
    // 옛 번호는 돌아온다(이름 없는 파일을 지웠다)
    expect((await fake.docNew()).name).toBe('새 문서 1');
    await expect(fake.docRevertOriginal(a.docId)).rejects.toMatchObject({ code: 'NO_ORIGINAL' });
  });

  test('손대지 않은 새 문서도 이름을 정할 수 있다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const a = await fake.docNew('hwp');
    const r = await fake.devSaveAs(a.docId, '/work/빈.hwp');
    expect(r.name).toBe('빈.hwp');
    expect(r.newDoc).toEqual({ untitled: false, blank: true });
  });

  test('받은 문서의 devSaveAs는 지금처럼 거절한다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const recv = fake.addEditable('a.hwp', ['가']);
    await expect(fake.devSaveAs(recv.docId, '/x/b.hwp')).rejects.toMatchObject({ code: 'NOT_EDITABLE' });
  });

  test('failNextDocNew는 다음 doc_new 하나만 EDIT_FAILED로 실패시킨다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    fake.failNextDocNew();
    await expect(fake.docNew()).rejects.toMatchObject({ code: 'EDIT_FAILED' });
    expect(await fake.docList()).toEqual([]);
    expect((await fake.docNew()).name).toBe('새 문서 1');
    fake.failNextDocNew('BAD_ARGS');
    await expect(fake.docNew()).rejects.toMatchObject({ code: 'BAD_ARGS' });
  });

  test('받은 문서의 요약은 newDoc이 null이다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const recv = fake.addEditable('a.hwp', ['가']);
    expect(recv.newDoc).toBeNull();
  });
});

describe('FakeBackend 지난 모습 모형 (M3g)', () => {
  const rep = (para: number, from: number, to: number, text: string, expect: string): EditCmd => ({
    kind: 'ReplaceRange', start: pos(para, from), end: pos(para, to), text, expect,
  });
  const count = async (fake: FakeBackend, id: string) => {
    const st = (await fake.docStatus(id)).status;
    return st.state === 'ready' ? st.historyCount : -1;
  };

  test('받은 문서를 고쳐 저장할 때마다 모습이 하나씩 는다', async () => {
    const { fake, id } = setup(['가', '나']);
    expect(await count(fake, id)).toBe(0);
    expect((await fake.historyList(id)).entries).toEqual([]);
    await fake.docEdit(id, [ins(0, 1, 'A')]);
    await fake.docFlush(id);
    expect(await count(fake, id)).toBe(2);
    await fake.docEdit(id, [ins(0, 2, 'B')]);
    await fake.docFlush(id);
    expect(await count(fake, id)).toBe(3);
    const { entries } = await fake.historyList(id);
    expect(entries.map((x) => x.version)).toEqual([2, 1, 0]);
    expect(entries.map((x) => x.original)).toEqual([false, false, true]);
    expect(entries[2].sources).toEqual([]);
    expect(entries[0].sources).toEqual(['typed']);
    expect(entries.every((x) => x.readable)).toBe(true);
    expect(entries.map((x) => x.current)).toEqual([true, false, false]);
    expect((await fake.docStatus(id)).status).toMatchObject({ originalKept: true, historyFailed: false });
    // 바뀌지 않은 저장은 모습을 만들지 않는다.
    await fake.docFlush(id);
    expect(await count(fake, id)).toBe(3);
  });

  test('시각은 setHistoryClock으로 정하고 0번은 처음 보관한 때', async () => {
    const { fake, id } = setup(['가']);
    fake.setHistoryClock(1000);
    await fake.docEdit(id, [ins(0, 1, 'a')]);
    await fake.docFlush(id);
    fake.setHistoryClock(5000);
    await fake.docEdit(id, [ins(0, 2, 'b')]);
    await fake.docFlush(id);
    expect((await fake.historyList(id)).entries.map((x) => x.atMs)).toEqual([5000, 1000, 1000]);
  });

  test('찾아 바꾸기 고침은 replace 출처, 둘이 섞이면 둘 다', async () => {
    const { fake, id } = setup(['가나다']);
    await fake.docEdit(id, [rep(0, 0, 1, '하', '가')]);
    await fake.docFlush(id);
    await fake.docEdit(id, [rep(0, 1, 2, '하', '나')]);
    await fake.docEdit(id, [ins(0, 0, 'x')]);
    await fake.docFlush(id);
    const e = (await fake.historyList(id)).entries;
    expect(e[1].sources).toEqual(['replace']);
    expect(e[0].sources).toEqual(['typed', 'replace']);
  });

  test('쪽 그림은 그 모습의 문단 글을 늘어놓는다', async () => {
    const { fake, id } = setup(['가', '나']);
    await fake.docEdit(id, [ins(0, 1, '다')]);
    await fake.docFlush(id);
    const old = await fake.historyPageSvg(id, 0, 0);
    expect(old).toMatchObject({ docId: id, version: 0, page: 0, pageCount: 1 });
    expect(old.svg).toContain('<svg');
    expect(old.svg).toContain('>가<');
    expect(old.svg).not.toContain('가다');
    expect((await fake.historyPageSvg(id, 1, 0)).svg).toContain('가다');
    await expect(fake.historyPageSvg(id, 0, 1)).rejects.toMatchObject({ code: 'PAGE_OUT_OF_RANGE' });
    await expect(fake.historyPageSvg(id, 9, 0)).rejects.toMatchObject({ code: 'BAD_ARGS' });
  });

  test('historyDiff는 문단 글로 견주고 지금 문서 자리를 준다', async () => {
    // 가짜 쪽 좌표: 문단 i → y = 40 + 24*i (한 쪽 안), 높이 24.
    const { fake, id } = setup(['가', '나', '다', '라']);
    await fake.docEdit(id, [ins(0, 1, '1')]);
    await fake.docFlush(id);
    // 지금 문서: 0번 모습 대비 문단 0 바뀜, 문단 1 지움, 문단 끝에 새 문단.
    await fake.docEdit(id, [{ kind: 'DeleteRange', from: pos(1, 0), to: pos(2, 0) }]);
    await fake.docEdit(id, [{ kind: 'SplitParagraph', at: pos(2, 1) }]);
    await fake.docEdit(id, [ins(3, 0, '마')]);
    const d = await fake.historyDiff(id, 0);
    expect(fake.textOf(id)).toEqual(['가1', '다', '라', '마']);
    expect(d).toMatchObject({ docId: id, version: 0, tooMany: false, revision: 4 });
    expect([d.added, d.changed, d.removed]).toEqual([1, 1, 1]);
    // 문서 차례: 0 바뀜, 1 앞 지움(나), 3 더함
    expect(d.marks.map((m) => m.kind)).toEqual(['changed', 'removed', 'added']);
    expect(d.marks[0]).toMatchObject({ page: 0, y: 40, height: 24, at: pos(0, 0) });
    expect(d.marks[1]).toMatchObject({ page: 0, y: 40 + 24, height: 0, at: pos(1, 0) });
    expect(d.marks[2]).toMatchObject({ page: 0, y: 40 + 24 * 3, height: 24, at: pos(3, 0) });
    // 지금과 같은 모습과는 다른 곳이 없다.
    await fake.docFlush(id);
    const same = await fake.historyDiff(id, (await fake.historyList(id)).entries[0].version);
    expect([same.added, same.changed, same.removed, same.marks.length]).toEqual([0, 0, 0, 0]);
    await expect(fake.historyDiff(id, 99)).rejects.toMatchObject({ code: 'BAD_ARGS' });
  });

  test('historyDiff는 이웃한 같은 종류를 한 띠로 합치고 문단 수로 센다', async () => {
    const { fake, id } = setup(['가']);
    await fake.docEdit(id, [ins(0, 1, 'x')]);
    await fake.docFlush(id);
    await fake.docEdit(id, [{ kind: 'SplitParagraph', at: pos(0, 2) }, { kind: 'SplitParagraph', at: pos(1, 0) }]);
    const d = await fake.historyDiff(id, 1);
    expect([d.added, d.changed, d.removed]).toEqual([2, 0, 0]);
    expect(d.marks).toHaveLength(1);
    expect(d.marks[0]).toMatchObject({ kind: 'added', y: 40 + 24, height: 48 });
  });

  test('historyRestore는 그 글로 바꾸고 before를 준다, 다시 before로 가면 되돌아온다', async () => {
    const { fake, id } = setup(['가']);
    fake.setHistoryClock(100);
    await fake.docEdit(id, [ins(0, 1, '나')]);
    await fake.docFlush(id); // v1 = 가나
    fake.setHistoryClock(200);
    await fake.docEdit(id, [ins(0, 2, '다')]); // 저장 안 된 고침(가나다)
    const r = await fake.historyRestore(id, 0);
    // 저장 안 된 고침은 먼저 저장되어 v2 가 된다 → before 2.
    expect(r.before).toBe(2);
    expect(r.targetAtMs).toBe(100);
    expect(r.summary.docId).toBe(id);
    expect(fake.textOf(id)).toEqual(['가']);
    expect(r.summary.status).toMatchObject({ state: 'ready', revision: 0, save: { state: 'saved' }, historyCount: 4 });
    let e = (await fake.historyList(id)).entries;
    expect(e.map((x) => x.version)).toEqual([3, 2, 1, 0]);
    expect(e[0].sources).toEqual(['restore']);
    expect(e[0].current).toBe(true);
    expect(e[3].current).toBe(false);
    const back = await fake.historyRestore(id, r.before);
    expect(fake.textOf(id)).toEqual(['가나다']);
    expect(back.before).toBe(3);
    e = (await fake.historyList(id)).entries;
    expect(e[0]).toMatchObject({ version: 4, sources: ['restore'], current: true });
    // 지금과 같은 모습으로 돌아가면 새 모습을 만들지 않는다.
    const same = await fake.historyRestore(id, 4);
    expect(same.before).toBe(4);
    expect((await fake.historyList(id)).entries).toHaveLength(5);
  });

  test('docRevertOriginal은 revert 출처로 같은 기록에 남긴다', async () => {
    const { fake, id } = setup(['가']);
    await fake.docEdit(id, [ins(0, 1, '나')]);
    await fake.docFlush(id);
    await fake.docEdit(id, [ins(0, 2, '다')]); // 저장 전
    await fake.docRevertOriginal(id);
    expect(fake.textOf(id)).toEqual(['가']);
    const e = (await fake.historyList(id)).entries;
    expect(e.map((x) => x.version)).toEqual([3, 2, 1, 0]);
    expect(e[0]).toMatchObject({ sources: ['revert'], current: true });
    expect(e[1].sources).toEqual(['typed']);
    // 받은 그대로로 다시 돌아가기를 눌러도 쌓이지 않는다.
    await fake.docRevertOriginal(id);
    expect((await fake.historyList(id)).entries).toHaveLength(4);
  });

  test('새 문서는 빈 목록이고 historyRestore는 BAD_ARGS', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const doc = await fake.docNew('hwpx');
    await fake.docEdit(doc.docId, [ins(0, 0, '글')]);
    await fake.docFlush(doc.docId);
    expect((await fake.historyList(doc.docId)).entries).toEqual([]);
    expect(await count(fake, doc.docId)).toBe(0);
    await expect(fake.historyRestore(doc.docId, 0)).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(fake.historyRestore(doc.docId, 1)).rejects.toMatchObject({ code: 'BAD_ARGS' });
    // 이름을 정해 저장해도 그 세션은 그대로다.
    await fake.devSaveAs(doc.docId, '/work/x.hwpx');
    expect((await fake.historyList(doc.docId)).entries).toEqual([]);
  });

  test('없는 문서·보기 전용 문서·닫기', async () => {
    const { fake, id } = setup();
    await expect(fake.historyList('nope')).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
    await expect(fake.historyClose('nope')).resolves.toBeUndefined();
    await expect(fake.historyClose(id)).resolves.toBeUndefined();
    expect(fake.calls.map((c) => c.name)).toContain('history_close');
    const view = fake.add({ name: 'v.hwp', pages: [{ index: 0, width: 794, height: 1123, pageNumber: 1 }] });
    expect((await fake.historyList(view.docId)).entries).toEqual([]);
    await expect(fake.historyRestore(view.docId, 0)).rejects.toMatchObject({ code: 'BAD_ARGS' });
  });

  test('읽을 수 없는 모습은 readable false, 쪽 그림·견주기·돌아가기 모두 HISTORY_UNREADABLE', async () => {
    const { fake, id } = setup(['가']);
    await fake.docEdit(id, [ins(0, 1, '나')]);
    await fake.docFlush(id);
    fake.markUnreadable(id, 0);
    const e = (await fake.historyList(id)).entries;
    expect(e.map((x) => x.readable)).toEqual([true, false]);
    await expect(fake.historyPageSvg(id, 0, 0)).rejects.toMatchObject({ code: 'HISTORY_UNREADABLE' });
    await expect(fake.historyDiff(id, 0)).rejects.toMatchObject({ code: 'HISTORY_UNREADABLE' });
    await expect(fake.historyRestore(id, 0)).rejects.toMatchObject({ code: 'HISTORY_UNREADABLE' });
    expect(fake.textOf(id)).toEqual(['가나']);
    await expect(fake.historyPageSvg(id, 1, 0)).resolves.toMatchObject({ version: 1 });
    expect(() => fake.markUnreadable(id, 42)).toThrow();
  });

  test('failNextHistory 뒤 저장은 saved이고 historyFailed true, 다음 저장에 false', async () => {
    const { fake, id } = setup(['가']);
    fake.failNextHistory();
    await fake.docEdit(id, [ins(0, 1, '나')]);
    const r = await fake.docFlush(id);
    expect(r.status).toMatchObject({ state: 'ready', save: { state: 'saved' }, historyFailed: true });
    expect((await fake.historyList(id)).entries.filter((x) => !x.original)).toHaveLength(0);
    await fake.docEdit(id, [ins(0, 2, '다')]);
    const r2 = await fake.docFlush(id);
    expect(r2.status).toMatchObject({ save: { state: 'saved' }, historyFailed: false });
    const e = (await fake.historyList(id)).entries;
    expect(e.map((x) => x.version)).toEqual([1, 0]);
    expect(e[0].sources).toEqual(['typed']);
  });

  test('저장 상태가 needsLocation·problem이면 historyRestore는 RESTORE_BLOCKED', async () => {
    const { fake, id } = setup(['가']);
    await fake.docEdit(id, [ins(0, 1, '나')]);
    await fake.docFlush(id);
    fake.setSaveState(id, { state: 'needsLocation', reason: 'READ_ONLY' });
    await expect(fake.historyRestore(id, 0)).rejects.toMatchObject({ code: 'RESTORE_BLOCKED' });
    fake.setSaveState(id, { state: 'problem', reason: 'READ_ONLY' });
    await expect(fake.historyRestore(id, 0)).rejects.toMatchObject({ code: 'RESTORE_BLOCKED' });
    expect(fake.textOf(id)).toEqual(['가나']);
    expect((await fake.historyList(id)).entries).toHaveLength(2);
  });

  test('보기 전용으로 바뀐 문서의 historyRestore는 NOT_EDITABLE', async () => {
    const { fake, id } = setup(['가']);
    await fake.docEdit(id, [ins(0, 1, '나')]);
    await fake.docFlush(id);
    fake.switchViewOnlyOnNextEdit(id);
    await expect(fake.docEdit(id, [ins(0, 0, 'x')])).rejects.toMatchObject({ code: 'NOT_EDITABLE' });
    await expect(fake.historyRestore(id, 0)).rejects.toMatchObject({ code: 'NOT_EDITABLE' });
  });

  test('slowThumbs는 쪽 그림만 늦춘다', async () => {
    vi.useFakeTimers();
    const { fake, id } = setup(['가']);
    await fake.docEdit(id, [ins(0, 1, '나')]);
    await fake.docFlush(id);
    fake.slowThumbs(50);
    let done = false;
    const p = fake.historyPageSvg(id, 0, 0).then((r) => {
      done = true;
      return r;
    });
    await vi.advanceTimersByTimeAsync(49);
    expect(done).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect((await p).version).toBe(0);
    fake.slowThumbs(0);
    await expect(fake.historyList(id)).resolves.toBeTruthy();
  });

  test('setOriginalKept로 받은 원본이 있는 문서는 0번이 목록에 있다', async () => {
    const { fake, id } = setup(['가']);
    fake.setOriginalKept(id, true);
    const e = (await fake.historyList(id)).entries;
    expect(e).toHaveLength(1);
    expect(e[0]).toMatchObject({ version: 0, original: true, current: true, sources: [] });
    expect(await count(fake, id)).toBe(1);
  });

  test('모든 기록 명령이 부른 이름을 남긴다', async () => {
    const { fake, id } = setup(['가']);
    await fake.docEdit(id, [ins(0, 1, '나')]);
    await fake.docFlush(id);
    fake.calls.length = 0;
    await fake.historyList(id);
    await fake.historyPageSvg(id, 0, 0);
    await fake.historyDiff(id, 0);
    await fake.historyRestore(id, 0);
    await fake.historyClose(id);
    expect(fake.calls.map((c) => c.name)).toEqual(['history_list', 'history_page_svg', 'history_diff', 'history_restore', 'history_close']);
  });
});
