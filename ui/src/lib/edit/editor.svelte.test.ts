import { describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import EditSurface from './EditSurface.svelte';
import { FakeBackend, FAKE_MODEL } from '../backend.fake';
import type { EditCmd, EditResult, TextPos } from '../protocol';
import { COMPOSE_LIVE_MAX_MS, drained, EditorSession } from './editor.svelte';
import { BackendError } from '../backend';
import { holdAnswer } from './holdAnswer';
import { LINE_BREAK_TEXT } from './lineBreakText';
import { PAGE_BREAK_TEXT } from './pageBreakText';
import { SLOT_TEXT } from './slotText';
import { UNDO_TEXT } from './undoText';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });

function setup(paras: string[], latency: number, now?: () => number) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', paras).docId;
  fake.setLatency(latency);
  const revs: { rev: number; pageCount: number; edited: boolean }[] = [];
  const s = new EditorSession(fake, id, (rev, pageCount, edited) => revs.push({ rev, pageCount, edited }), now);
  return { fake, id, s, revs };
}

/** 쪽 0의 (para, col) 글자 자리를 누른다. */
function place(s: EditorSession, para: number, col: number, extend = false) {
  s.dispatch({
    kind: 'place',
    page: 0,
    x: FAKE_MODEL.originX + col * FAKE_MODEL.charWidth + 1,
    y: FAKE_MODEL.originY + para * FAKE_MODEL.lineHeight + 5,
    extend,
  });
}

const editCalls = (fake: FakeBackend) => fake.calls.filter((c) => c.name === 'doc_edit');

describe('EditorSession', () => {
  test('slow document skips compose requests', async () => {
    expect(COMPOSE_LIVE_MAX_MS).toBe(40);
    const { fake, id, s } = setup([''], 80);
    s.dispatch({ kind: 'type', text: 'x' });
    await s.idle();
    s.setPaperRevision(0, s.revision);
    s.dispatch({ kind: 'compose', text: '하' });
    s.dispatch({ kind: 'compose', text: '한' });
    await s.idle();
    expect(fake.calls.some((c) => c.name === 'doc_compose')).toBe(false);
    expect(s.preview).toBe('한');
    s.dispatch({ kind: 'type', text: '한' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['x한']);
  });

  test('fast document sends compose', async () => {
    const { fake, id, s } = setup([''], 0);
    s.dispatch({ kind: 'compose', text: '하' });
    await s.idle();
    expect(fake.calls.some((c) => c.name === 'doc_compose')).toBe(true);
    expect(fake.composingOf(id)?.text).toBe('하');
    s.dispatch({ kind: 'type', text: '하' });
    await s.idle();
    expect(fake.committedTextOf(id)).toEqual(['하']);
    expect(fake.composingOf(id)).toBeNull();
  });

  test('typing fast sends at most one request at a time', async () => {
    const { fake, id, s } = setup([''], 30, () => 0);
    fake.inFlightMax = 0;
    for (const ch of '가나다라마바사아자차') s.dispatch({ kind: 'type', text: ch });
    await s.idle();
    expect(fake.inFlightMax).toBe(1);
    expect(fake.textOf(id)).toEqual(['가나다라마바사아자차']);
    expect(editCalls(fake).length).toBeLessThan(10);
    expect(s.caret?.pos).toEqual(pos(0, 10));
  });

  test('backspace at paragraph start joins', async () => {
    const { fake, id, s } = setup(['ab', 'cd'], 30, () => 0);
    place(s, 1, 0);
    s.dispatch({ kind: 'backspace' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['abcd']);
    expect(s.caret?.pos).toEqual(pos(0, 2));
    const last = editCalls(fake).at(-1)!.args as { cmds: EditCmd[] };
    expect(last.cmds).toEqual([{ kind: 'JoinWithPrevious', at: pos(1, 0) }]);
  });

  describe('문단 안 줄 나눔(Shift+Enter)', () => {
    const last = (fake: FakeBackend) => (editCalls(fake).at(-1)?.args as { cmds: EditCmd[] } | undefined)?.cmds;

    test('줄 나눔 글자 하나를 넣고, 이어 친 글과 섞이지 않으며, Backspace로 지운다', async () => {
      const { fake, id, s } = setup(['abcd'], 5);
      place(s, 0, 2);
      for (const i of [{ kind: 'type', text: 'x' }, { kind: 'enter', soft: true }, { kind: 'type', text: 'y' }] as const) s.dispatch(i);
      await s.idle();
      expect(fake.textOf(id)).toEqual(['abx\nycd']);
      expect(editCalls(fake).map((c) => (c.args as { cmds: EditCmd[] }).cmds[0])).toContainEqual({ kind: 'InsertText', at: pos(0, 3), text: '\n' });
      expect(s.caret?.pos).toEqual(pos(0, 5));
      s.dispatch({ kind: 'backspace' });
      s.dispatch({ kind: 'backspace' });
      await s.idle();
      expect(fake.textOf(id)).toEqual(['abxcd']);
    });

    test('고른 글이 있으면 그 자리에 넣는다', async () => {
      const { fake, id, s } = setup(['abcd'], 0);
      place(s, 0, 1);
      place(s, 0, 3, true);
      s.dispatch({ kind: 'enter', soft: true });
      await s.idle();
      expect(last(fake)).toEqual([{ kind: 'DeleteRange', from: pos(0, 1), to: pos(0, 3) }, { kind: 'InsertText', at: pos(0, 1), text: '\n' }]);
      expect(fake.textOf(id)).toEqual(['a\nd']);
      expect(s.hasSelection).toBe(false);
    });

    test('커서에서 켠 다음 글 모양은 줄을 나눠도, 문단을 나눠도 남는다', async () => {
      const { s } = setup(['ab'], 0);
      place(s, 0, 2);
      s.pending = { bold: true };
      s.dispatch({ kind: 'enter', soft: true });
      await s.idle();
      expect(s.pending).toEqual({ bold: true });
      s.dispatch({ kind: 'enter' });
      await s.idle();
      expect(s.pending).toEqual({ bold: true });
    });

    test('적을 수 없는 형식이면 까닭을 알리고, 문서에는 아무것도 보내지 않는다(고른 글도 그대로)', async () => {
      const { fake, id, s } = setup(['abcd'], 0);
      const said: string[] = [];
      s.onNote = (m) => said.push(m);
      s.breaks = false;
      place(s, 0, 1);
      place(s, 0, 3, true);
      s.dispatch({ kind: 'enter', soft: true });
      await s.idle();
      expect(said).toEqual([LINE_BREAK_TEXT.none]);
      expect(editCalls(fake)).toEqual([]);
      expect(s.hasSelection).toBe(true);
      expect(fake.textOf(id)).toEqual(['abcd']);
    });
  });

  describe('쪽 나누기(N1)', () => {
    const cmdsOf = (fake: FakeBackend) => editCalls(fake).map((c) => (c.args as { cmds: EditCmd[] }).cmds);

    test('가운데면 문단을 나누고, 되돌리기 한 번이면 처음으로', async () => {
      const { fake, id, s, revs } = setup(['abcd', 'ef'], 0);
      place(s, 0, 2);
      s.dispatch({ kind: 'pageBreak' });
      await s.idle();
      expect(cmdsOf(fake)).toEqual([[{ kind: 'PageBreak', at: pos(0, 2), on: true }]]);
      expect(fake.textOf(id)).toEqual(['ab', 'cd', 'ef']);
      expect(s.caret).toMatchObject({ pos: pos(1, 0), rect: { page: 1 } });
      expect(revs.at(-1)).toMatchObject({ pageCount: 2, edited: true });
      s.dispatch({ kind: 'undo' });
      await s.idle();
      expect(fake.textOf(id)).toEqual(['abcd', 'ef']);
      expect(revs.at(-1)).toMatchObject({ pageCount: 1 });
    });

    test('맨 앞이면 글은 그대로고, backspace는 쪽 나눔부터 지운 다음에 합친다', async () => {
      const { fake, id, s, revs } = setup(['ab', 'cd'], 0);
      place(s, 1, 0);
      await expect(s.pageBreak()).resolves.toBe(true);
      expect(fake.textOf(id)).toEqual(['ab', 'cd']);
      expect(revs.at(-1)!.pageCount).toBe(2);
      s.dispatch({ kind: 'backspace' });
      await s.idle();
      expect(cmdsOf(fake).at(-1)).toEqual([{ kind: 'PageBreak', at: pos(1, 0), on: false }]);
      expect(fake.textOf(id)).toEqual(['ab', 'cd']);
      expect(revs.at(-1)!.pageCount).toBe(1);
      expect(s.caret?.pos).toEqual(pos(1, 0));
      s.dispatch({ kind: 'backspace' });
      await s.idle();
      expect(cmdsOf(fake).at(-1)).toEqual([{ kind: 'JoinWithPrevious', at: pos(1, 0) }]);
      expect(fake.textOf(id)).toEqual(['abcd']);
    });

    test('잇달아 누른 backspace도 차례대로: 쪽 나눔 → 합치기', async () => {
      const { fake, id, s } = setup(['ab', 'cd'], 5);
      place(s, 1, 0);
      s.dispatch({ kind: 'pageBreak' });
      s.dispatch({ kind: 'backspace' });
      s.dispatch({ kind: 'backspace' });
      await s.idle();
      expect(cmdsOf(fake).map((c) => c[0].kind)).toEqual(['PageBreak', 'PageBreak', 'JoinWithPrevious']);
      expect(fake.textOf(id)).toEqual(['abcd']);
    });

    test('쪽 나눔을 묻지 못하면 지금처럼 합친다', async () => {
      const { fake, id, s } = setup(['ab', 'cd'], 0);
      place(s, 1, 0);
      await s.idle();
      fake.docFormat = () => Promise.reject(new Error('못 물음'));
      s.dispatch({ kind: 'backspace' });
      await s.idle();
      expect(fake.textOf(id)).toEqual(['abcd']);
    });

    test('선택이 있으면 지우고 그 자리에서 나눈다(되돌리기 한 번)', async () => {
      const { fake, id, s } = setup(['abcd'], 0);
      place(s, 0, 1);
      place(s, 0, 3, true);
      s.dispatch({ kind: 'pageBreak' });
      await s.idle();
      expect(cmdsOf(fake)).toEqual([[
        { kind: 'DeleteRange', from: pos(0, 1), to: pos(0, 3) }, { kind: 'InsertText', at: pos(0, 1), text: '' }, { kind: 'PageBreak', at: pos(0, 1), on: true },
      ]]);
      expect(fake.textOf(id)).toEqual(['a', 'd']);
      s.dispatch({ kind: 'undo' });
      await s.idle();
      expect(fake.textOf(id)).toEqual(['abcd']);
    });

    test('지켜지는 문단 맨 앞: 앞 문단 끝에서 나누고 빈 문단이 생긴 것을 알린다', async () => {
      const { fake, id, s } = setup(['ab', 'cd'], 0);
      const notes: string[] = [];
      s.onNote = (m) => notes.push(m);
      fake.lockParagraph(id, 1);
      place(s, 1, 0);
      await expect(s.pageBreak()).resolves.toBe(true);
      expect(fake.textOf(id)).toEqual(['ab', '', 'cd']);
      expect(s.caret?.pos).toEqual(pos(1, 0));
      expect(notes).toEqual([PAGE_BREAK_TEXT.movedUp]);
    });

    test('나눌 수 없으면 거절을 알리고 문서는 그대로, 표 칸 안이면 보내지 않는다', async () => {
      const fake = new FakeBackend({ clock: () => 0 });
      const id = fake.addEditable('a.hwp', ['ab', 'cd']).docId;
      const codes: string[] = [];
      const notes: string[] = [];
      const s = new EditorSession(fake, id, () => {}, undefined, (e) => codes.push(e.code));
      s.onNote = (m) => notes.push(m);
      fake.lockParagraph(id, 0);
      fake.lockParagraph(id, 1);
      place(s, 1, 0);
      await expect(s.pageBreak()).resolves.toBe(false);
      expect(codes).toEqual(['PART_LOCKED']);
      expect(fake.textOf(id)).toEqual(['ab', 'cd']);
      const sent = editCalls(fake).length;
      s.caret = { pos: { section: 0, para: 1, offset: 0, cell: [{ control: 0, cell: 0, para: 0 }] }, rect: null };
      await expect(s.pageBreak()).resolves.toBe(false);
      expect(editCalls(fake)).toHaveLength(sent);
      expect(notes).toEqual([PAGE_BREAK_TEXT.inCell]);
      s.dispose();
      await expect(s.pageBreak()).resolves.toBe(false);
    });
  });

  test('backspace inside paragraph deletes one char', async () => {
    const { fake, id, s } = setup(['abc'], 30, () => 0);
    place(s, 0, 2);
    s.dispatch({ kind: 'backspace' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['ac']);
  });

  test('delete at paragraph end joins next', async () => {
    const { fake, id, s } = setup(['ab', 'cd'], 30, () => 0);
    place(s, 0, 2);
    s.dispatch({ kind: 'delete' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['abcd']);
  });

  test('delete at document end does nothing', async () => {
    const { fake, s } = setup(['ab'], 30, () => 0);
    place(s, 0, 2);
    s.dispatch({ kind: 'delete' });
    await s.idle();
    expect(editCalls(fake)).toHaveLength(0);
  });

  describe('낱말과 줄 단위', () => {
    const word = (motion: 'wordLeft' | 'wordRight', extend = false) => ({ kind: 'move', motion, extend }) as const;
    const back = (by: 'wordLeft' | 'lineStart') => ({ kind: 'backspace', by }) as const;
    const ahead = { kind: 'delete', by: 'wordRight' } as const;
    async function at(paras: string[], para: number, offset: number) {
      const r = setup(paras, 0, () => 0);
      await r.s.caretAt(pos(para, offset));
      const run = async (...is: Parameters<EditorSession['dispatch']>[0][]) => {
        is.forEach((i) => r.s.dispatch(i));
        await r.s.idle();
        return r.fake.textOf(r.id);
      };
      return { ...r, run };
    }

    test('지운 낱말은 저마다 되돌리기 한 번에 돌아온다', async () => {
      const { s, run } = await at(['가나 다라, 마바 abc'], 0, 9);
      const steps = ['가나 다라, 마바 abc', '가나 다라,  abc', '가나 다라, abc', '가나 다라, ', '가나 다라'];
      expect(await run(back('wordLeft'))).toEqual([steps[1]]);
      // 빈칸에서 시작하면 빈칸만 지운다.
      expect(await run(ahead)).toEqual([steps[2]]);
      expect(await run(ahead)).toEqual([steps[3]]);
      expect(s.caret?.pos).toEqual(pos(0, 7));
      expect(await run(back('wordLeft'))).toEqual([steps[4]]);
      for (const text of [steps[3], steps[2], steps[1], steps[0]]) expect(await run({ kind: 'undo' })).toEqual([text]);
    });

    test('문단 처음과 끝에서는 보통 지우기처럼 문단을 합친다', async () => {
      const left = await at(['가나', '다라 마'], 1, 0);
      expect(await left.run(back('wordLeft'))).toEqual(['가나다라 마']);
      const line = await at(['가나', '다라 마'], 1, 0);
      expect(await line.run(back('lineStart'))).toEqual(['가나다라 마']);
      const right = await at(['가나', '다라 마'], 0, 2);
      expect(await right.run(ahead)).toEqual(['가나다라 마']);
      // 새 쪽에서 시작하는 문단이면 쪽 나눔부터 지운다.
      const page = await at(['가나'], 0, 2);
      await page.run({ kind: 'pageBreak' }, { kind: 'type', text: '다' }, { kind: 'move', motion: 'lineStart', extend: false });
      expect(await page.run(back('wordLeft'))).toEqual(['가나', '다']);
      expect(await page.run(back('wordLeft'))).toEqual(['가나다']);
      // 문서의 처음과 끝.
      const only = await at(['가나'], 0, 0);
      expect(await only.run(back('lineStart'))).toEqual(['가나']);
      expect(await only.run({ kind: 'move', motion: 'docEnd', extend: false }, ahead)).toEqual(['가나']);
    });

    test('줄 처음까지 지운다', async () => {
      const { s, run } = await at(['가나', '다라 마바'], 1, 4);
      expect(await run(back('lineStart'))).toEqual(['가나', '바']);
      expect(s.caret?.pos).toEqual(pos(1, 0));
      expect(await run({ kind: 'undo' })).toEqual(['가나', '다라 마바']);
    });

    test('고른 글이 있으면 그것만 지운다', async () => {
      for (const i of [back('wordLeft'), back('lineStart'), ahead]) {
        const { run } = await at(['가나 다라 마바'], 0, 4);
        expect(await run({ kind: 'move', motion: 'right', extend: true }, i)).toEqual(['가나 다 마바']);
      }
    });

    test('이동은 낱말마다 서고 Shift는 고른 곳을 넓힌다', async () => {
      const { s, run } = await at(['가나 다라, 마바', '사'], 0, 0);
      const seen: TextPos[] = [];
      for (let i = 0; i < 5; i++) {
        await run(word('wordRight'));
        seen.push(s.caret!.pos);
      }
      expect(seen).toEqual([pos(0, 3), pos(0, 5), pos(0, 7), pos(0, 9), pos(1, 0)]);
      await run(word('wordLeft'), word('wordLeft', true), word('wordLeft', true));
      expect([s.selectionText, s.caret?.pos]).toEqual([', 마바', pos(0, 5)]);
      // 고른 채 그냥 옮기면 그쪽 끝에서 떠난다.
      await run(word('wordRight'));
      expect([s.selection, s.caret?.pos]).toEqual([null, pos(1, 0)]);
      await run({ kind: 'move', motion: 'left', extend: true }, word('wordLeft'));
      expect(s.caret?.pos).toEqual(pos(0, 7));
    });
  });

  test('selection replaced by typed text', async () => {
    const { fake, id, s } = setup(['hello'], 30, () => 0);
    place(s, 0, 1);
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    await s.idle();
    expect(s.selectionText).toBe('el');
    s.dispatch({ kind: 'type', text: 'X' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['hXlo']);
    expect(s.selection).toBeNull();
    expect(s.selectionText).toBeNull();
    const last = editCalls(fake).at(-1)!.args as { cmds: EditCmd[] };
    expect(last.cmds.map((c) => c.kind)).toEqual(['DeleteRange', 'InsertText']);
  });

  // 핵심부는 지운 글이 누름틀의 안이었는지 밖이었는지를 이어지는 글까지만 기억한다(`engine/seam.rs`).
  test.each(['eraseSelection', 'backspace', 'delete', 'cut'] as const)('고른 글만 지우면(%s) 그 자리에 이어 칠 것이라고 알린다', async (kind) => {
    const { fake, id, s } = setup(['abcd'], 0);
    place(s, 0, 1);
    place(s, 0, 3, true);
    s.dispatch({ kind });
    await s.idle();
    expect((editCalls(fake).at(-1)!.args as { cmds: EditCmd[] }).cmds).toEqual([
      { kind: 'DeleteRange', from: pos(0, 1), to: pos(0, 3) }, { kind: 'InsertText', at: pos(0, 1), text: '' },
    ]);
    expect([fake.textOf(id), s.caret?.pos]).toEqual([['ad'], pos(0, 1)]);
    // 고른 것이 없으면 글자 하나를 지울 뿐이다.
    s.dispatch({ kind: 'backspace' });
    await s.idle();
    expect((editCalls(fake).at(-1)!.args as { cmds: EditCmd[] }).cmds).toHaveLength(1);
  });

  test('paste with newlines is one request', async () => {
    const { fake, id, s } = setup(['ab'], 30, () => 0);
    place(s, 0, 1);
    await s.idle();
    fake.calls = [];
    s.dispatch({ kind: 'paste', text: '가\r\n나' });
    await s.idle();
    const edits = editCalls(fake);
    expect(edits).toHaveLength(1);
    expect((edits[0].args as { cmds: EditCmd[] }).cmds.map((c) => c.kind)).toEqual(['InsertText', 'SplitParagraph', 'InsertText']);
    expect(fake.textOf(id)).toEqual(['a가', '나b']);
    expect(s.caret?.pos).toEqual(pos(1, 1));
  });

  test('undo after typing', async () => {
    const { fake, id, s } = setup(['ab'], 30, () => 0);
    place(s, 0, 2);
    s.dispatch({ kind: 'type', text: 'cd' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['abcd']);
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['ab']);
    s.dispatch({ kind: 'redo' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['abcd']);
  });

  test('compose then commit', async () => {
    const { fake, id, s } = setup(['ab'], 30);
    place(s, 0, 1);
    s.dispatch({ kind: 'compose', text: '하' });
    s.dispatch({ kind: 'compose', text: '한' });
    s.dispatch({ kind: 'type', text: '한' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['a한b']);
    expect(fake.composingOf(id)).toBeNull();
    expect(s.composing).toBe('');
  });

  test('live compose then commit uses the anchor', async () => {
    const { fake, id, s } = setup(['ab'], 0);
    place(s, 0, 1);
    await s.idle();
    s.dispatch({ kind: 'compose', text: '하' });
    await s.idle();
    s.dispatch({ kind: 'compose', text: '한' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['a한b']);
    s.dispatch({ kind: 'type', text: '한' });
    s.dispatch({ kind: 'compose', text: '그' });
    await s.idle();
    s.dispatch({ kind: 'type', text: '글' });
    await s.idle();
    expect(fake.committedTextOf(id)).toEqual(['a한글b']);
    expect(s.caret?.pos).toEqual(pos(0, 3));
  });

  test('넓히기의 답이 오기 전에 시작한 조합도 고른 글을 갈음한다', async () => {
    const { fake, id, s } = setup(['가나다'], 5);
    place(s, 0, 0);
    await s.idle();
    place(s, 0, 2, true);
    s.dispatch({ kind: 'compose', text: '하' });
    await s.idle();
    s.dispatch({ kind: 'type', text: '한' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['한다']);
  });

  test('앞선 일이 고르지 않았으면 조합은 아무것도 지우지 않고, 켜 둔 글자 모양도 그대로다', async () => {
    const { fake, id, s } = setup(['가나다'], 5);
    place(s, 0, 1);
    await s.idle();
    void s.inTurn(() => Promise.resolve(), () => {});
    void s.formatWith(async () => ({ pending: { bold: true } }));
    s.dispatch({ kind: 'compose', text: '하' });
    s.dispatch({ kind: 'type', text: '한' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['가한나다']);
    const cmds = editCalls(fake).map((c) => (c.args as { cmds: EditCmd[] }).cmds);
    expect(cmds.map((l) => l.map((c) => c.kind))).toEqual([['InsertText', 'FormatChars']]);
  });

  test('누른 곳을 묻기만 하면 켜 둔 글자 모양이 남고, 커서를 놓으면 풀린다', async () => {
    const { fake, id, s } = setup(['가나다'], 5);
    place(s, 0, 1);
    for (const act of [() => {}, () => place(s, 0, 1)]) {
      void s.formatWith(async () => ({ pending: { bold: true } }));
      void s.pressTurn(0, 300, 1100, act);
      s.dispatch({ kind: 'type', text: '한' });
      await s.idle();
    }
    expect(fake.textOf(id)).toEqual(['가한한나다']);
    const cmds = editCalls(fake).map((c) => (c.args as { cmds: EditCmd[] }).cmds);
    expect(cmds.map((l) => l.map((c) => c.kind))).toEqual([['InsertText', 'FormatChars'], ['InsertText']]);
  });

  test('누른 곳의 답이 오지 않은 채 세션이 내려가면 아무 일도 하지 않고 풀린다', async () => {
    const { fake, s } = setup(['가나다'], 5);
    place(s, 0, 1);
    await s.idle();
    fake.docHit = () => new Promise(() => {});
    const act = vi.fn();
    const both = [s.pressTurn(0, 300, 1100, act), s.pressTurn(0, 300, 1100, act)];
    await Promise.resolve();
    s.dispose();
    await Promise.all(both);
    expect(act).not.toHaveBeenCalled();
  });

  test('cancelled live compose clears the slot', async () => {
    const { fake, id, s } = setup(['ab'], 0);
    s.dispatch({ kind: 'compose', text: '하' });
    await s.idle();
    s.dispatch({ kind: 'compose', text: '' });
    await s.idle();
    expect(fake.composingOf(id)).toBeNull();
    expect(fake.textOf(id)).toEqual(['ab']);
    expect(s.caret?.pos).toEqual(pos(0, 0));
  });

  test('shift move extends selection', async () => {
    const { fake, s } = setup(['hello', 'world'], 30, () => 0);
    place(s, 0, 4);
    s.dispatch({ kind: 'move', motion: 'down', extend: true });
    await s.idle();
    const extend = () => (fake.calls.filter((c) => c.name === 'doc_move').at(-1)?.args as { extend?: boolean }).extend;
    expect(extend()).toBe(true);
    expect(s.selection?.anchor).toEqual(pos(0, 4));
    expect(s.selection?.focus).toEqual(pos(1, 4));
    expect(s.selection?.rects).toHaveLength(2);
    expect(s.caret?.pos).toEqual(pos(1, 4));
    expect(s.selectionText).toBe('o\nworl');
    s.dispatch({ kind: 'move', motion: 'left', extend: false });
    await s.idle();
    expect(s.selection).toBeNull();
    s.dispatch({ kind: 'move', motion: 'down', extend: false });
    await s.idle();
    expect(extend()).toBeUndefined();
  });

  test('shift click and drag extend from the anchor', async () => {
    const { s } = setup(['hello'], 30, () => 0);
    place(s, 0, 1);
    place(s, 0, 3, true);
    await s.idle();
    expect(s.selection?.anchor).toEqual(pos(0, 1));
    expect(s.selection?.focus).toEqual(pos(0, 3));
    s.dispatch({ kind: 'extendTo', page: 0, x: FAKE_MODEL.originX + 40 + 1, y: FAKE_MODEL.originY + 5 });
    await s.idle();
    expect(s.selection?.focus).toEqual(pos(0, 4));
    expect(s.selectionText).toBe('ell');
  });

  test('preview cleared when revision drawn', async () => {
    const { s } = setup([''], 30, () => 0);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    await s.idle();
    const start = s.caret!.rect!;
    s.dispatch({ kind: 'type', text: '가' });
    expect(s.preview).toBe('가');
    await s.idle();
    // 결과는 왔지만 쪽 그림은 아직 옛것: 미리 보이는 글은 옛 커서 자리에서 그대로 보인다.
    expect(s.preview).toBe('가');
    expect(s.overlayCaret).toEqual(start);
    s.setPaperRevision(0, s.revision - 1);
    expect(s.preview).toBe('가');
    s.setPaperRevision(0, s.revision);
    expect(s.preview).toBe('');
    expect(s.overlayCaret).toEqual(s.caret!.rect);
  });

  describe('커서가 새로 놓이는 동안 친 글', () => {
    const long = Array.from({ length: 60 }, (_, i) => `p${i}`); // 한 쪽에 20문단: 세 쪽
    async function atStart(latency: number) {
      const t = setup(long, latency, () => 0);
      t.s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
      await t.s.idle();
      return { ...t, start: t.s.caret!.rect! };
    }
    /** 셋째 쪽 첫 줄을 누른다. */
    const far = (s: EditorSession) => s.dispatch({ kind: 'place', page: 2, x: FAKE_MODEL.originX + 1, y: FAKE_MODEL.originY + 5, extend: false });

    // 옛 자리에 미리 보이면 화면이 그 자리를 따라가고, 글이 든 쪽은 화면 밖이라 그려지지 않아 끝내 돌아오지 않는다(`/쪽 3` 뒤에 바로 친 글).
    for (const [name, go] of [
      ['누르기', far],
      ['문서 끝으로', (s: EditorSession) => s.dispatch({ kind: 'move', motion: 'docEnd', extend: false })],
    ] as const)
      for (const kind of ['type', 'compose'] as const)
        test(`${name} 뒤의 ${kind === 'type' ? '글쇠' : '조합'}는 옛 자리에 보이지 않고 놓인 뒤 그 자리에 보인다`, async () => {
          const { s, fake, start } = await atStart(30);
          const seen: string[] = [];
          const stop = $effect.root(() => {
            $effect(() => void seen.push(`${s.preview}@${s.overlayCaret?.page}`));
          });
          go(s);
          s.dispatch({ kind, text: '가' });
          flushSync();
          expect(s.preview).toBe('');
          expect(s.overlayCaret).toEqual(start);
          const answer = holdAnswer(fake, kind === 'type' ? 'docEdit' : 'docCompose');
          await answer.asked;
          flushSync();
          // 놓였고 글의 답은 아직이다: 새 자리에 미리 보인다.
          expect(s.preview).toBe('가');
          expect(s.overlayCaret?.page).toBe(2);
          answer.free();
          await s.idle();
          flushSync();
          s.setPaperRevision(2, s.revision);
          expect(s.preview).toBe('');
          expect(s.overlayCaret).toEqual(s.caret!.rect);
          expect(seen.filter((x) => x.startsWith('가') && !x.endsWith('@2'))).toEqual([]);
          stop();
        });

    const leftOf = (s: EditorSession) => s.leftRuns.map((r) => [r.text, r.at.page]);

    test('아직 안 그려진 글을 두고 다른 쪽으로 가면 그 글은 제자리에 남고, 커서와 새 글은 새 자리에 보인다', async () => {
      const { s } = await atStart(0);
      s.dispatch({ kind: 'type', text: '가' });
      await s.idle();
      expect(s.preview).toBe('가');
      far(s);
      await s.idle();
      // 첫 쪽은 화면 밖으로 나가 다시 그려지지 않을 수 있다: 그 글이 커서를 붙들지 않는다. 보이는 쪽이면 그려질 때까지 남는다.
      expect([s.preview, s.overlayCaret?.page, leftOf(s)]).toEqual(['', 2, [['가', 0]]]);
      s.dispatch({ kind: 'type', text: '나' });
      expect([s.preview, s.overlayCaret?.page]).toEqual(['나', 2]);
      await s.idle();
      s.setPaperRevision(2, s.revision);
      expect([s.preview, leftOf(s)]).toEqual(['', [['가', 0]]]);
      s.setPaperRevision(0, s.revision);
      expect(leftOf(s)).toEqual([]);
    });

    test('다음 쪽으로 넘친 글자를 지워 그 쪽이 없어져도, 떠난 글은 보이던 쪽이 그려지면 빠진다', async () => {
      const { s, fake } = await atStart(0);
      const edit = fake.docEdit.bind(fake);
      // 친 글자가 줄을 넘겨 커서는 다음 쪽에 선다.
      fake.docEdit = async (...a) => {
        const r = await edit(...a);
        return { ...r, caret: { ...r.caret, rect: { ...r.caret.rect!, page: 1 } } };
      };
      s.dispatch({ kind: 'type', text: '가' });
      await s.idle();
      fake.docEdit = edit;
      s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
      await s.idle();
      expect(leftOf(s)).toEqual([['가', 0]]);
      s.setPaperRevision(0, s.revision);
      expect(leftOf(s)).toEqual([]);
    });

    test('같은 쪽에서 옮긴 뒤 친 글도 새 자리에 보이고, 앞서 친 글은 그려질 때까지 제자리에 남는다', async () => {
      const { s, start } = await atStart(0);
      s.dispatch({ kind: 'type', text: '()' });
      await s.idle();
      s.dispatch({ kind: 'move', motion: 'left', extend: false });
      s.dispatch({ kind: 'type', text: 'a' });
      const inside = { ...start, x: start.x + FAKE_MODEL.charWidth };
      await s.idle();
      expect([s.preview, s.overlayCaret]).toEqual(['a', inside]);
      expect(s.leftRuns).toEqual([{ at: start, text: '()' }]);
      s.setPaperRevision(0, s.revision);
      expect([s.preview, s.leftRuns, s.overlayCaret]).toEqual(['', [], s.caret!.rect]);
    });

    test('커서를 옮기지 않는 일(복사)은 미리 보이는 글을 건드리지 않는다', async () => {
      const { s, start } = await atStart(0);
      s.dispatch({ kind: 'type', text: '가' });
      s.dispatch({ kind: 'probe', done: () => {} });
      s.dispatch({ kind: 'type', text: '나' });
      await s.idle();
      expect([s.preview, s.overlayCaret, s.leftRuns]).toEqual(['가나', start, []]);
    });

    test.each<[string, (s: EditorSession) => void]>([
      ['글쇠', (s) => s.dispatch({ kind: 'type', text: 'x' })],
      ['Enter', (s) => s.dispatch({ kind: 'enter' })],
    ])('여러 쪽을 골라 %s로 갈아 치고 답이 오기 전에 친 글은 고른 끝이 아니라 커서에 보인다', async (_, first) => {
      const { s, fake } = await atStart(0);
      s.dispatch({ kind: 'extendTo', page: 2, x: FAKE_MODEL.originX + 1, y: FAKE_MODEL.originY + 5 });
      await s.idle();
      expect(s.caret!.rect!.page).toBe(2);
      const answer = holdAnswer(fake, 'docEdit');
      first(s);
      await answer.asked;
      s.dispatch({ kind: 'type', text: 'y' });
      answer.free();
      await s.idle();
      expect([s.preview, s.overlayCaret?.page]).toEqual(['y', 0]);
    });

    test('느린 문서에서 고른 글 위에 조합한 글은 고른 글의 처음에 보인다', async () => {
      const { s, fake } = setup(['hello'], 60);
      place(s, 0, 0);
      await s.idle();
      const start = s.caret!.rect!;
      s.dispatch({ kind: 'extendTo', page: 0, x: FAKE_MODEL.originX + 31, y: FAKE_MODEL.originY + 5 });
      await s.idle();
      expect(s.overlayCaret).not.toEqual(start);
      s.dispatch({ kind: 'compose', text: 'ㅎ' });
      await s.idle();
      expect(fake.calls.some((c) => c.name === 'doc_compose')).toBe(false);
      s.setPaperRevision(0, s.revision);
      expect([s.preview, s.overlayCaret]).toEqual(['ㅎ', start]);
    });

    test('커서를 옮기는 제 차례의 일(표 Tab)을 기다리는 글도 옛 자리에 보이지 않는다', async () => {
      const { s } = await atStart(0);
      const gate = Promise.withResolvers<void>();
      const turn = s.inTurn(() => gate.promise, () => void s.caretAt(pos(3, 0)), { moves: true });
      s.dispatch({ kind: 'type', text: '가' });
      expect(s.preview).toBe('');
      gate.resolve();
      await turn;
      await s.idle();
      expect([s.preview, s.caret!.pos]).toEqual(['가', pos(3, 1)]);
      expect(s.overlayCaret?.y).toBeGreaterThan(FAKE_MODEL.originY);
    });

    test('되돌리기가 커서를 다른 쪽으로 옮긴 뒤에 친 글도 새 자리에 보인다', async () => {
      const { s } = await atStart(0);
      far(s);
      s.dispatch({ kind: 'type', text: '가' });
      await s.idle();
      s.setPaperRevision(2, s.revision);
      s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
      await s.idle();
      s.dispatch({ kind: 'undo' });
      s.dispatch({ kind: 'type', text: '나' });
      await s.idle();
      expect([s.preview, s.overlayCaret?.page]).toEqual(['나', 2]);
    });

    test('누르기 앞에 친 글은 답을 기다리는 동안에도 그대로 보인다', async () => {
      const { s, start } = await atStart(30);
      s.dispatch({ kind: 'type', text: '가' });
      far(s);
      s.dispatch({ kind: 'type', text: '나' });
      expect(s.preview).toBe('가');
      expect(s.overlayCaret).toEqual(start);
      await s.idle();
      expect([s.preview, s.overlayCaret?.page]).toEqual(['나', 2]);
    });
  });

  test('종이에 그려진 조합 글을 고쳐 쓰는 동안에는 새 글을 그 글의 처음 자리에 덮어 보인다', async () => {
    const { s } = setup(['ab'], 0);
    place(s, 0, 1);
    await s.idle();
    const start = s.caret!.rect!;
    s.dispatch({ kind: 'compose', text: '그' });
    await s.idle();
    s.setPaperRevision(0, s.revision);
    expect(s.preview).toBe('');
    // 답이 오기 전: 종이에는 아직 '그'가 있다. 그 뒤가 아니라 그 위에 보여야 '그글'로 겹치지 않는다.
    s.dispatch({ kind: 'compose', text: '글' });
    expect(s.preview).toBe('글');
    expect(s.overlayCaret).toEqual(start);
    await s.idle();
    s.setPaperRevision(0, s.revision);
    expect(s.preview).toBe('');
    s.dispatch({ kind: 'type', text: '글' });
    expect(s.overlayCaret).toEqual(start);
    await s.idle();
  });

  test('onRevision reports edits but not moves; compose is not an edit', async () => {
    const { s, revs } = setup(['ab'], 0);
    s.dispatch({ kind: 'move', motion: 'right', extend: false });
    await s.idle();
    expect(revs).toEqual([]);
    s.dispatch({ kind: 'compose', text: '하' });
    await s.idle();
    expect(revs).toEqual([{ rev: 1, pageCount: 1, edited: false }]);
    s.dispatch({ kind: 'type', text: '하' });
    await s.idle();
    expect(revs.at(-1)).toEqual({ rev: 2, pageCount: 1, edited: true });
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect(revs.at(-1)).toEqual({ rev: 3, pageCount: 1, edited: true });
  });

  test('backend error is kept and the queue goes on', async () => {
    const { fake, id, s } = setup(['ab'], 0);
    s.dispatch({ kind: 'place', page: 5, x: 0, y: 0, extend: false }); // 없는 쪽
    s.dispatch({ kind: 'type', text: 'z' });
    await s.idle();
    expect(s.error?.code).toBe('PAGE_OUT_OF_RANGE');
    expect(fake.textOf(id)).toEqual(['zab']);
  });
});

describe('EditorSession: 선택한 채 화살표', () => {
  test('왼쪽은 선택의 앞 끝으로, 오른쪽은 뒤 끝으로 접는다(한 칸 더 가지 않는다)', async () => {
    const { s } = setup(['hello world'], 0, () => 0);
    place(s, 0, 2);
    for (let n = 0; n < 3; n++) s.dispatch({ kind: 'move', motion: 'right', extend: true }); // 선택 2~5, 커서 5
    s.dispatch({ kind: 'move', motion: 'left', extend: false });
    await s.idle();
    expect(s.selection).toBeNull();
    expect(s.caret?.pos).toEqual(pos(0, 2));
    expect(s.caret?.rect).not.toBeNull();

    place(s, 0, 5);
    for (let n = 0; n < 2; n++) s.dispatch({ kind: 'move', motion: 'left', extend: true }); // 선택 3~5, 커서 3
    s.dispatch({ kind: 'move', motion: 'right', extend: false });
    await s.idle();
    expect(s.selection).toBeNull();
    expect(s.caret?.pos).toEqual(pos(0, 5));
    expect(s.caret?.rect).not.toBeNull();

    // 커서가 이미 그 끝에 있어도 한 칸 더 가지 않는다.
    place(s, 0, 2);
    for (let n = 0; n < 3; n++) s.dispatch({ kind: 'move', motion: 'right', extend: true }); // 커서 5
    s.dispatch({ kind: 'move', motion: 'right', extend: false });
    await s.idle();
    expect(s.caret?.pos).toEqual(pos(0, 5));
    // 선택이 풀린 뒤의 화살표는 평소처럼 한 칸 옮긴다.
    s.dispatch({ kind: 'move', motion: 'right', extend: false });
    await s.idle();
    expect(s.caret?.pos).toEqual(pos(0, 6));
  });

  test('위는 선택의 앞 끝에서, 아래는 뒤 끝에서 옮긴다', async () => {
    const { s } = setup(['hello', 'world', 'again'], 0, () => 0);
    place(s, 1, 1);
    for (let n = 0; n < 2; n++) s.dispatch({ kind: 'move', motion: 'right', extend: true }); // 선택 1:1~1:3, 커서 1:3
    s.dispatch({ kind: 'move', motion: 'up', extend: false });
    await s.idle();
    expect(s.selection).toBeNull();
    expect(s.caret?.pos).toEqual(pos(0, 1));

    place(s, 1, 3);
    for (let n = 0; n < 2; n++) s.dispatch({ kind: 'move', motion: 'left', extend: true }); // 선택 1:1~1:3, 커서 1:1
    s.dispatch({ kind: 'move', motion: 'down', extend: false });
    await s.idle();
    expect(s.selection).toBeNull();
    expect(s.caret?.pos).toEqual(pos(2, 3));
  });
});

describe('EditorSession: 고침 거절', () => {
  function setupR(paras: string[]) {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', paras).docId;
    const rejected: BackendError[] = [];
    const s = new EditorSession(fake, id, () => {}, () => 0, (e) => rejected.push(e));
    return { fake, id, s, rejected };
  }

  test('거절(EDIT_FAILED)은 error에 남기지 않고 알리며, 미리 보기를 치우고 이어서 편집된다', async () => {
    const { fake, id, s, rejected } = setupR(['abc']);
    s.dispatch({ kind: 'type', text: 'x' });
    await s.idle();
    s.setPaperRevision(0, s.revision);
    expect(s.caret?.pos).toEqual(pos(0, 1));
    fake.rejectNextEdit('EDIT_FAILED');
    s.dispatch({ kind: 'type', text: 'y' });
    await s.idle();
    expect(rejected.length).toBe(1);
    expect(rejected[0].code).toBe('EDIT_FAILED');
    expect(rejected[0].message).toBe('이 고침을 적용하지 못했습니다. 문서는 고치기 전 그대로입니다.');
    expect(s.error).toBeNull();
    expect(s.preview).toBe('');
    expect(fake.textOf(id)).toEqual(['xabc']);
    // 커서는 문서 상태에 다시 맞춘다(doc_caret으로 사각형을 다시 묻는다).
    expect(fake.calls.at(-1)?.name).toBe('doc_caret');
    expect(s.caret?.pos).toEqual(pos(0, 1));
    expect(s.caret?.rect).not.toBeNull();
    s.dispatch({ kind: 'type', text: 'z' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['xzabc']);
    expect(rejected.length).toBe(1);
  });

  test('조합 중 확정이 거절되면 조합 칸의 임시 글을 비운다', async () => {
    const { fake, id, s, rejected } = setupR(['abc']);
    s.dispatch({ kind: 'compose', text: '하' });
    await s.idle();
    expect(fake.composingOf(id)?.text).toBe('하');
    fake.rejectNextEdit('EDIT_FAILED');
    s.dispatch({ kind: 'type', text: '하' });
    await s.idle();
    expect(rejected.length).toBe(1);
    expect(fake.composingOf(id)).toBeNull();
    expect(fake.textOf(id)).toEqual(['abc']);
    expect(s.preview).toBe('');
    expect(s.composing).toBe('');
    s.dispatch({ kind: 'type', text: '한' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['한abc']);
  });

  test('선택 지우기가 거절되면 선택을 거두고 커서(focus)에서 이어서 친다', async () => {
    const { fake, id, s, rejected } = setupR(['abcdef']);
    place(s, 0, 1);
    place(s, 0, 4, true);
    await s.idle();
    expect(s.hasSelection).toBe(true);
    fake.rejectNextEdit('EDIT_FAILED');
    s.dispatch({ kind: 'backspace' });
    await s.idle();
    expect(rejected.length).toBe(1);
    expect(s.hasSelection).toBe(false);
    expect(s.caret?.pos).toEqual(pos(0, 4));
    s.dispatch({ kind: 'type', text: 'Q' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['abcdQef']);
  });

  test('BAD_POSITION도 거절로 다룬다', async () => {
    const { fake, s, rejected } = setupR(['abc']);
    fake.rejectNextEdit('BAD_POSITION');
    s.dispatch({ kind: 'enter' });
    await s.idle();
    expect(rejected.map((e) => e.code)).toEqual(['BAD_POSITION']);
    expect(s.error).toBeNull();
  });

  test('치명 오류(ENGINE_GONE·ENGINE_PANIC·UNKNOWN_DOC)는 error에 남고 알리지 않는다', async () => {
    for (const code of ['ENGINE_GONE', 'ENGINE_PANIC', 'UNKNOWN_DOC'] as const) {
      const { fake, s, rejected } = setupR(['abc']);
      fake.rejectNextEdit(code);
      s.dispatch({ kind: 'type', text: 'y' });
      await s.idle();
      expect(s.error?.code).toBe(code);
      expect(rejected.length).toBe(0);
    }
  });

  test('PART_LOCKED(잠긴 문단)는 핵심부 문구 그대로 거절로 알리고, 다른 문단은 이어서 고친다', async () => {
    const { fake, id, s, rejected } = setupR(['abc', 'def']);
    fake.rejectNextEdit('PART_LOCKED');
    s.dispatch({ kind: 'type', text: 'y' });
    await s.idle();
    expect(rejected.map((e) => e.code)).toEqual(['PART_LOCKED']);
    expect(rejected[0].message).toBe('이 부분은 고치면 원본 서식이 달라질 수 있어 잠겨 있습니다. 다른 부분은 고칠 수 있습니다.');
    expect(s.error).toBeNull();
    expect(s.preview).toBe('');
    expect(fake.textOf(id)).toEqual(['abc', 'def']);
    place(s, 1, 0);
    s.dispatch({ kind: 'type', text: 'z' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['abc', 'zdef']);
  });

  describe('누름틀 안에서 막힌 나누기', () => {
    const LOCKED = '이 부분은 고치면 원본 서식이 달라질 수 있어 잠겨 있습니다. 다른 부분은 고칠 수 있습니다.';
    const table: EditCmd = { kind: 'TableCreate', at: pos(0, 1), rows: 2, cols: 2 };
    const acts: [string, (s: EditorSession) => unknown, string][] = [
      ['Enter', (s) => s.dispatch({ kind: 'enter' }), SLOT_TEXT.noSplit.enter],
      ['쪽 나누기', (s) => s.pageBreak(), SLOT_TEXT.noSplit.pageBreak],
      ['표 만들기', (s) => s.applyBatch([table]), SLOT_TEXT.noSplit.table],
      ['글자', (s) => s.dispatch({ kind: 'type', text: 'y' }), LOCKED],
      ['Shift+Enter', (s) => s.dispatch({ kind: 'enter', soft: true }), LOCKED],
      ['딴 자리의 표', (s) => s.applyBatch([{ ...table, at: pos(1, 0) } as EditCmd]), LOCKED],
    ];
    test.each(acts)('%s: 틀 안이면 까닭을, 틀 밖이면 핵심부 문구를 알린다', async (_, act, inside) => {
      for (const slot of [true, false]) {
        const { fake, id, s, rejected } = setupR(['abc', 'def']);
        const real = fake.docCaret.bind(fake);
        if (slot) vi.spyOn(fake, 'docCaret').mockImplementation(async (...a) => ({ ...(await real(...a))!, slot: true }));
        place(s, 0, 1);
        fake.rejectNextEdit('PART_LOCKED');
        void act(s);
        await s.idle();
        expect(rejected.map((e) => [e.code, e.message])).toEqual([['PART_LOCKED', slot ? inside : LOCKED]]);
        expect([fake.textOf(id), s.caret?.pos]).toEqual([['abc', 'def'], pos(0, 1)]);
      }
    });

    test('돌려받는 거절(표 명령)도 까닭을 말하고, 고른 글이 있거나 다른 까닭이면 그대로 둔다', async () => {
      const { fake, s, rejected } = setupR(['abc', 'def']);
      const real = fake.docCaret.bind(fake);
      vi.spyOn(fake, 'docCaret').mockImplementation(async (...a) => ({ ...(await real(...a))!, slot: true }));
      place(s, 0, 1);
      fake.rejectNextEdit('PART_LOCKED');
      expect((await s.tryBatch([table])).error?.message).toBe(SLOT_TEXT.noSplit.table);
      expect(rejected).toEqual([]);
      fake.rejectNextEdit('EDIT_FAILED');
      s.dispatch({ kind: 'enter' });
      await s.idle();
      s.selection = { anchor: pos(0, 0), focus: pos(0, 1), rects: [] };
      fake.rejectNextEdit('PART_LOCKED');
      s.dispatch({ kind: 'enter' });
      await s.idle();
      expect(rejected.map((e) => e.code)).toEqual(['EDIT_FAILED', 'PART_LOCKED']);
      expect(rejected.map((e) => e.message)).not.toContain(SLOT_TEXT.noSplit.enter);
    });
  });

  test('첫 고침에서 보기만으로 바뀌면 NOT_EDITABLE을 거절로 알린다(문서는 그대로)', async () => {
    const { fake, id, s, rejected } = setupR(['abc']);
    fake.switchViewOnlyOnNextEdit(id);
    s.dispatch({ kind: 'type', text: 'y' });
    await s.idle();
    expect(rejected.map((e) => e.code)).toEqual(['NOT_EDITABLE']);
    expect(rejected[0].message).toBe('이 문서는 아직 고칠 수 없습니다.');
    expect(s.error).toBeNull();
    expect(fake.textOf(id)).toEqual(['abc']);
    const st = (await fake.docStatus(id)).status;
    expect(st.state === 'ready' && st.editable).toEqual({ editable: false, reason: 'NOT_PRESERVABLE' });
  });
});


describe('EditorSession: 내려간 뒤에도 고침을 끝까지 보낸다', () => {
  test('글 세 번(첫 요청이 나는 동안 둘이 줄에) → dispose → 세 글이 순서대로 들어가고 화면 상태는 그대로', async () => {
    const { fake, id, s, revs } = setup(['ab'], 30, () => 0);
    s.dispatch({ kind: 'type', text: 'x' });
    s.dispatch({ kind: 'type', text: 'y' });
    s.dispatch({ kind: 'type', text: 'z' });
    expect(fake.inFlight).toBe(1);
    const caret = s.caret;
    const preview = s.preview;
    const revision = s.revision;
    s.dispose();
    await s.idle();
    expect(fake.textOf(id)).toEqual(['xyzab']);
    expect(revs).toEqual([]);
    expect(s.caret).toBe(caret);
    expect(s.preview).toBe(preview);
    expect(s.revision).toBe(revision);
  });

  test('내려간 뒤의 나누기·글 넣기는 앞선 결과의 커서로 이어진다', async () => {
    const { fake, id, s } = setup(['ab'], 30, () => 0);
    s.dispatch({ kind: 'type', text: 'x' });
    s.dispatch({ kind: 'enter' });
    s.dispatch({ kind: 'type', text: 'y' });
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    s.dispatch({ kind: 'backspace' });
    s.dispose();
    await s.idle();
    // 커서 옮기기는 버리고, 지우기는 앞선 결과의 커서(y 뒤)에서.
    expect(fake.textOf(id)).toEqual(['x', 'ab']);
    expect(fake.calls.filter((c) => c.name === 'doc_move' || c.name === 'doc_hit').length).toBeLessThanOrEqual(1);
  });

  test('owes: 고치기·복사가 줄에 섰거나 날고 있을 때만 참이다(커서 옮기기는 아니다)', async () => {
    const { s } = setup(['ab'], 5);
    await s.idle();
    expect(s.owes).toBe(false);
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    s.dispatch({ kind: 'selectAll' });
    void s.tidy();
    expect([s.quiet, s.owes]).toEqual([false, false]);
    const copied = s.copyText();
    expect(s.owes).toBe(true);
    await copied;
    await s.idle();
    s.dispatch({ kind: 'type', text: 'x' });
    // 이미 보낸 것도 친다.
    expect(s.owes).toBe(true);
    await s.idle();
    expect(s.owes).toBe(false);
  });

  test('조합 중 dispose: 조합 글이 한 번 확정으로 들어간다(빠른 문서)', async () => {
    const { fake, id, s } = setup(['ab'], 0);
    s.dispatch({ kind: 'compose', text: '하' });
    await s.idle();
    s.dispatch({ kind: 'compose', text: '한' });
    s.dispose();
    // 입력칸이 없어지며 늦게 온 확정(compositionend)은 받지 않는다(두 번 들어가지 않게).
    s.dispatch({ kind: 'type', text: '한' });
    await s.idle();
    expect(fake.committedTextOf(id)).toEqual(['한ab']);
    expect(fake.composingOf(id)).toBeNull();
  });

  test('조합 중 dispose: 느린 문서(조합을 보내지 않던 때)도 한 번 확정으로 들어간다', async () => {
    const { fake, id, s } = setup(['ab'], 80);
    s.dispatch({ kind: 'type', text: 'x' });
    await s.idle();
    s.dispatch({ kind: 'compose', text: '하' });
    s.dispatch({ kind: 'compose', text: '한' });
    s.dispose();
    await s.idle();
    expect(fake.committedTextOf(id)).toEqual(['x한ab']);
    expect(fake.composingOf(id)).toBeNull();
  });

  test('내려간 세션의 "다 보냄" 약속은 줄이 빈 뒤 풀리고, UNKNOWN_DOC이 나도 풀린다', async () => {
    const { fake, id, s } = setup(['ab'], 20, () => 0);
    s.dispatch({ kind: 'type', text: 'x' });
    s.dispatch({ kind: 'type', text: 'y' });
    s.dispose();
    let done = false;
    const p = drained(id).then(() => (done = true));
    await Promise.resolve();
    expect(done).toBe(false);
    await p;
    expect(fake.textOf(id)).toEqual(['xyab']);

    const b = setup(['ab'], 20, () => 0);
    b.fake.rejectNextEdit('UNKNOWN_DOC');
    b.s.dispatch({ kind: 'type', text: 'x' });
    b.s.dispatch({ kind: 'type', text: 'y' });
    b.s.dispose();
    await drained(b.id);
    expect(b.s.error).toBeNull();
  });

  test('서식까지 붙이는 중에 내려가도 붙고, 모양이 거절되면 글만 붙는다. 뒤에 조합하던 글이 그 뒤에 들어간다', async () => {
    for (const lost of [false, true]) {
      const { fake, id, s } = setup(['가나', ''], 0);
      const said: string[] = [];
      s.onNote = (m) => said.push(m);
      const { revision } = await fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 2), props: { bold: true } }]);
      const known = { text: '가나', cells: false, rich: fake.docCopyRich(id, revision, pos(0, 0), pos(0, 2)) };
      await s.caretAt(pos(1, 0));
      const h = holdAnswer(fake, 'docEdit', 1, lost ? new BackendError({ code: 'BAD_ARGS', message: '' }) : undefined);
      s.dispatch({ kind: 'paste', text: '가나', rich: { known } });
      s.dispatch({ kind: 'compose', text: '다' });
      await h.asked;
      s.dispose();
      h.free();
      await drained(id);
      expect(fake.committedTextOf(id)).toEqual(['가나', '가나다']);
      expect((await fake.docFormat(id, pos(1, 0), pos(1, 2))).chars.bold).toBe(!lost);
      expect(said).toEqual([]);
    }
  });

  test('같은 문서의 새 세션은 옛 세션이 다 보낸 뒤 첫 요청을 보낸다', async () => {
    const { fake, id, s } = setup([''], 20, () => 0);
    s.dispatch({ kind: 'type', text: 'a' });
    s.dispatch({ kind: 'type', text: 'b' });
    s.dispose();
    const s2 = new EditorSession(fake, id, () => {}, () => 0);
    s2.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    s2.dispatch({ kind: 'type', text: 'c' });
    await s2.idle();
    expect(fake.textOf(id)).toEqual(['abc']);
    const order = fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: { text?: string }[] }).cmds[0].text);
    expect(order).toEqual(['a', 'b', 'c']);
  });
});

describe('EditorSession: 복사할 글', () => {
  test('줄이 비지 않았을 때 복사하면 줄이 빈 뒤의 선택 글', async () => {
    const { s } = setup(['hello'], 30, () => 0);
    place(s, 0, 1);
    await s.idle();
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    await s.idle();
    expect(s.selectionText).toBe('e');
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    // 아직 옛 선택('e')을 들고 있다: 동기 길로 쓰면 안 된다.
    expect(s.copyTextNow()).toBeNull();
    expect(await s.copyText()).toBe('el');
    await s.idle();
    expect(s.copyTextNow()).toBe('el');
  });

  test('복사 뒤에 온 누르기는 복사할 글에 끼지 않는다(복사 때까지의 줄만 기다린다)', async () => {
    const { s } = setup(['hello'], 30, () => 0);
    place(s, 0, 1);
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    const p = s.copyText();
    place(s, 0, 4);
    expect(await p).toBe('el');
    await s.idle();
    expect(s.hasSelection).toBe(false);
  });

  test('선택이 없으면 null', async () => {
    const { s } = setup(['hello'], 30, () => 0);
    place(s, 0, 1);
    expect(await s.copyText()).toBeNull();
  });
});

describe('EditorSession: 묶음 명령(모두 바꾸기용)', () => {
  function setupB(paras: string[]) {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', paras).docId;
    const revs: { rev: number; pageCount: number; edited: boolean }[] = [];
    const rejected: BackendError[] = [];
    const s = new EditorSession(fake, id, (rev, pageCount, edited) => revs.push({ rev, pageCount, edited }), () => 0, (e) => rejected.push(e));
    return { fake, id, s, revs, rejected };
  }
  // 가짜가 받는 명령으로 만든 "바꾸기" 한 곳: 지우고 같은 자리에 넣는다.
  const swap = (para: number, from: number, to: number, text: string): EditCmd[] => [
    { kind: 'DeleteRange', from: pos(para, from), to: pos(para, to) },
    { kind: 'InsertText', at: pos(para, from), text },
  ];

  test('batch is one docEdit and one onRevision(edited)', async () => {
    const { fake, id, s, revs } = setupB(['abc', 'def']);
    const r = await s.applyBatch([...swap(1, 0, 1, 'X'), ...swap(0, 0, 1, 'Y')]);
    expect(editCalls(fake)).toHaveLength(1);
    expect((editCalls(fake)[0].args as { cmds: EditCmd[] }).cmds).toHaveLength(4);
    expect(fake.textOf(id)).toEqual(['Ybc', 'Xef']);
    expect(r?.revision).toBe(s.revision);
    expect(revs).toHaveLength(1);
    expect(revs[0]).toMatchObject({ edited: true, rev: r!.revision });
    expect(s.caret?.pos).toEqual(r!.caret.pos);
  });

  test('쪽 번호는 보던 곳을 지킨다: 커서·선택은 같은 것이고 수정 번호만 오른다', async () => {
    const { fake, id, s, revs } = setupB(['abc', 'def']);
    await s.caretAt(pos(1, 1));
    s.dispatch({ kind: 'move', motion: 'lineEnd', extend: true });
    await s.idle();
    const { caret, selection, selectionText } = s;
    expect(selectionText).toBe('ef');
    const r = await s.applyBatch([{ kind: 'SetPageNumber', section: 0, pos: 5, style: 0, dash: true }]);
    expect(r?.caret.pos).toEqual(pos(0, 0));
    expect([s.caret, s.selection, s.selectionText]).toEqual([caret, selection, selectionText]);
    expect(s.caret).toBe(caret);
    expect(revs).toEqual([{ rev: 1, pageCount: 1, edited: true }]);
    // 이어서 친 글은 그 선택에 들어간다.
    s.dispatch({ kind: 'type', text: 'Z' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['abc', 'dZ']);
  });

  test('용지가 바뀌면 커서·선택은 같은 글 자리에서 네모만 다시 재고, 다 잰 뒤에 끝난다', async () => {
    const { fake, id, s } = setupB(['abc', 'def']);
    const stays: (Promise<void> | undefined)[] = [];
    (s as unknown as { onRevision: (...a: unknown[]) => void }).onRevision = (_r, _p, _e, stay) => stays.push(stay as Promise<void> | undefined);
    await s.caretAt(pos(1, 1));
    s.dispatch({ kind: 'move', motion: 'lineEnd', extend: true });
    await s.idle();
    const { caret, selection } = s;
    // 글이 다시 접힌 것처럼 네모를 옮겨 준다.
    const [docCaret, docSelect] = [fake.docCaret.bind(fake), fake.docSelect.bind(fake)];
    let shift = 40;
    fake.docCaret = async (d, p) => { const r = await docCaret(d, p); return r && { ...r, y: r.y + shift }; };
    fake.docSelect = async (d, a, b) => { const r = await docSelect(d, a, b); return { ...r, rects: r.rects.map((q) => ({ ...q, y: q.y + shift })) }; };
    const { docId: _d, revision: _r, section: _s, ...now } = await fake.docPageSetup(id, 0);
    const set = (landscape: boolean): EditCmd => ({ kind: 'SetPage', section: 0, width: now.width, height: now.height, landscape, margins: now.margins });
    const r = await s.applyBatch([set(true)]);
    expect(r?.keepCaret).toBe(true);
    expect(s.caret).toEqual({ pos: caret!.pos, rect: { ...caret!.rect!, y: caret!.rect!.y + 40 } });
    expect(s.selection).toMatchObject({ anchor: selection!.anchor, focus: selection!.focus });
    expect(s.selection!.rects[0].y).toBe(selection!.rects[0].y + 40);
    expect(stays).toEqual([expect.any(Promise)]);
    // 되돌리기도 같다. 네모가 그대로면 커서를 새로 넣지 않는다(화면이 따라 움직이지 않는다).
    const same = s.caret;
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect(s.caret).toBe(same);
    expect(stays).toHaveLength(2);
    // 거절되면 커서·선택은 건드리지 않는다.
    shift = 80;
    fake.rejectNextEdit('PART_LOCKED');
    expect((await s.tryBatch([set(true)])).error?.code).toBe('PART_LOCKED');
    expect(s.caret).toBe(same);
    expect(s.hasSelection).toBe(true);
  });

  test('모두 바꾸기와 그 되돌리기는 커서를 있던 글 자리에 둔다: 다음 글자가 머리말에 들어가지 않는다', async () => {
    const { fake, id, s } = setupB(['시험 하나', '시험 둘']);
    fake.setMargin(id, 'header', { paras: ['시험 머리말'] });
    await s.caretAt(pos(1, 4));
    const found = (await fake.docFind(id, '시험')).matches;
    expect(found.map((m) => m.zone)).toEqual([undefined, 'header', undefined]);
    // 마지막으로 고치는 곳이 머리말이다.
    const cmds = [found[2], found[0], found[1]].map((m): EditCmd => ({ kind: 'ReplaceRange', start: m.start, end: m.end, text: '연습용', expect: m.text }));
    const r = await s.applyBatch(cmds, 'everywhere');
    expect((editCalls(fake).at(-1)!.args as { caret?: unknown }).caret).toEqual({ pos: pos(1, 4) });
    // 앞의 글이 한 글자 길어진 만큼만 옮겨 간다.
    expect([r?.heldCaret, s.caret?.pos, s.zone]).toEqual([true, pos(1, 5), null]);
    expect(s.returned).toBe(s.caret);
    expect([fake.textOf(id), fake.marginTextOf(id, 'header')]).toEqual([['연습용 하나', '연습용 둘'], ['연습용 머리말']]);
    // 되돌리기, 다시 하기, 또 되돌리기도 같다.
    for (const [kind, at] of [['undo', 4], ['redo', 5], ['undo', 4]] as const) {
      s.dispatch({ kind });
      await s.idle();
      expect([s.caret?.pos, s.zone], kind).toEqual([pos(1, at), null]);
    }
    s.dispatch({ kind: 'type', text: '!' });
    await s.idle();
    expect([fake.textOf(id), fake.marginTextOf(id, 'header')]).toEqual([['시험 하나', '시험 둘!'], ['시험 머리말']]);
  });

  test('여러 줄을 누름틀에 이어 넣었으면 그때마다 말한다', async () => {
    const { fake, s } = setupB(['abc']);
    const said: string[] = [];
    s.onNote = (m) => said.push(m);
    const real = fake.docEdit.bind(fake);
    const edit = vi.spyOn(fake, 'docEdit');
    await s.caretAt(pos(0, 0));
    for (const joined of [1, 3]) {
      edit.mockImplementationOnce(async (...a) => ({ ...(await real(...a)), joined }));
      s.dispatch({ kind: 'paste', text: '홍길동\n이몽룡' });
      await s.idle();
    }
    expect(said).toEqual([SLOT_TEXT.joined, SLOT_TEXT.joined]);
    s.dispatch({ kind: 'paste', text: '가\n나' });
    await s.idle();
    expect(said).toHaveLength(2);
  });

  test('되돌리기 기록이 사라지면 한 번 말한다. 모두 바꾸기는 답으로 알려 부른 쪽이 말한다', async () => {
    const { fake, s } = setupB(['abc']);
    const said: string[] = [];
    s.onNote = (m) => said.push(m);
    const tell = (name: 'docEdit' | 'docRedo', forgot: number) => {
      const real = fake[name].bind(fake) as (...a: unknown[]) => Promise<EditResult | null>;
      vi.spyOn(fake, name).mockImplementationOnce(async (...a: unknown[]) => ({ ...(await real(...a))!, forgot }));
    };
    await s.caretAt(pos(0, 0));
    const swap: EditCmd[] = [{ kind: 'ReplaceRange', start: pos(0, 0), end: pos(0, 1), text: 'x', expect: 'a' }];
    tell('docEdit', 4);
    expect((await s.applyBatch(swap, 'everywhere'))?.forgot).toBe(4);
    expect(said).toEqual([]);
    s.dispatch({ kind: 'undo' });
    tell('docRedo', 2);
    s.dispatch({ kind: 'redo' });
    await s.idle();
    expect(said).toEqual([UNDO_TEXT.forgot(2)]);
    tell('docEdit', 1);
    s.dispatch({ kind: 'type', text: '!' });
    await s.idle();
    expect(said).toHaveLength(1);
  });

  test('보통 묶음은 커서를 보내지 않는다', async () => {
    const { fake, s } = setupB(['abc']);
    const r = await s.applyBatch(swap(0, 0, 1, 'X'));
    expect([(editCalls(fake)[0].args as { caret?: unknown }).caret, r?.heldCaret]).toEqual([undefined, undefined]);
  });

  test('batch waits behind queued typing', async () => {
    const { fake, id, s } = setupB(['abc']);
    s.dispatch({ kind: 'type', text: '가' });
    const p = s.applyBatch(swap(0, 1, 2, 'X'));
    await p;
    const kinds = editCalls(fake).map((c) => (c.args as { cmds: EditCmd[] }).cmds[0].kind);
    expect(kinds).toEqual(['InsertText', 'DeleteRange']);
    expect(fake.textOf(id)).toEqual(['가Xbc']);
  });

  test('rejected batch resolves null and reports once', async () => {
    const { fake, id, s, rejected } = setupB(['abc']);
    fake.rejectNextEdit('PART_LOCKED');
    expect(await s.applyBatch(swap(0, 0, 1, 'X'))).toBeNull();
    expect(rejected.map((e) => e.code)).toEqual(['PART_LOCKED']);
    expect(s.error).toBeNull();
    expect(fake.textOf(id)).toEqual(['abc']);
    // 거절 뒤에도 줄은 이어서 받는다.
    expect(await s.applyBatch(swap(0, 0, 1, 'X'))).not.toBeNull();
    expect(fake.textOf(id)).toEqual(['Xbc']);
  });

  test('tryBatch hands a rejection back without reporting it', async () => {
    const { fake, id, s, rejected } = setupB(['abc']);
    fake.rejectNextEdit('PART_LOCKED');
    const out = await s.tryBatch(swap(0, 0, 1, 'X'));
    expect(out.result).toBeNull();
    expect(out.error?.code).toBe('PART_LOCKED');
    expect(rejected).toEqual([]);
    expect(fake.textOf(id)).toEqual(['abc']);
    const ok = await s.tryBatch(swap(0, 0, 1, 'X'));
    expect(ok.error).toBeNull();
    expect(ok.result?.revision).toBe(s.revision);
    // 보통 묶음의 거절은 지금처럼 알린다.
    fake.rejectNextEdit('PART_LOCKED');
    expect(await s.applyBatch(swap(0, 0, 1, 'Y'))).toBeNull();
    expect(rejected.map((e) => e.code)).toEqual(['PART_LOCKED']);
  });

  test('applyBatch returns the cells of a table result', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addTableSample('t.hwp').docId;
    const s = new EditorSession(fake, id, () => {});
    const table = { section: 0, para: 1, cell: [], control: 0 };
    const range = { top: 1, left: 0, bottom: 2, right: 1 };
    const r = await s.applyBatch([{ kind: 'TableFill', table, range, color: '#fff2cc' }]);
    expect(r?.cells).toEqual({ table, range });
    expect(s.caret?.pos.cell.length).toBe(1);
    const t = await s.applyBatch([{ kind: 'TableInsertRow', table, row: 0, below: true }]);
    expect(t?.cells).toBeNull();
  });

  test('a batch that names a spot leaves the caret there, also when the session is left midway or nothing is sent', async () => {
    const cut: EditCmd[] = [{ kind: 'DeleteRange', from: pos(0, 1), to: pos(0, 4) }];
    for (const [cmds, left, want] of [[cut, false, 'a가ef'], [cut, true, 'a가ef'], [[], false, 'abc가def']] as const) {
      const { fake, id, s } = setupB(['abcdef', 'xyz']);
      place(s, 1, 2);
      await s.idle();
      // 그 자리도 묶음을 따라간다: 지운 글 안이면 지운 곳이다.
      const sent = s.applyBatch([...cmds], pos(0, 3));
      if (!left) {
        await sent;
        expect([s.caret?.pos, s.returned === s.caret]).toEqual([pos(0, cmds.length > 0 ? 1 : 3), true]);
      }
      s.dispatch({ kind: 'type', text: '가' });
      if (left) s.dispose();
      await drained(id);
      await s.idle();
      expect([left, fake.textOf(id)]).toEqual([left, [want, 'xyz']]);
    }
  });

  test('batch does not erase the selection first', async () => {
    const { fake, id, s } = setupB(['abcdef']);
    place(s, 0, 1);
    place(s, 0, 4, true);
    await s.idle();
    expect(s.hasSelection).toBe(true);
    await s.applyBatch(swap(0, 5, 6, 'Z'));
    const cmds = (editCalls(fake).at(-1)!.args as { cmds: EditCmd[] }).cmds;
    expect(cmds).toEqual(swap(0, 5, 6, 'Z'));
    expect(fake.textOf(id)).toEqual(['abcdeZ']);
    expect(s.hasSelection).toBe(false);
  });

  test('batch ends composition first (same rule as other edits)', async () => {
    const { fake, id, s } = setupB(['abc']);
    s.dispatch({ kind: 'compose', text: '하' });
    await s.idle();
    expect(fake.composingOf(id)?.text).toBe('하');
    await s.applyBatch(swap(0, 0, 1, 'X'));
    expect(s.composing).toBe('');
    expect(fake.composingOf(id)).toBeNull();
    expect(fake.textOf(id)).toEqual(['Xbc']);
  });

  test('cleared queue answers pending batch with null', async () => {
    // 내려가기 전에 줄에 넣은 묶음은 치명 오류로 줄이 비워지면 null로 답한다.
    const fake2 = new FakeBackend({ clock: () => 0 });
    const id2 = fake2.addEditable('b.hwp', ['abc']).docId;
    const s2 = new EditorSession(fake2, id2, () => {}, () => 0);
    fake2.rejectNextEdit('ENGINE_GONE');
    s2.dispatch({ kind: 'type', text: 'y' });
    const p = s2.applyBatch(swap(0, 0, 1, 'X'));
    s2.dispose();
    expect(await p).toBeNull();
    expect(fake2.textOf(id2)).toEqual(['abc']);
  });

  test('disposed session does not take new batches', async () => {
    const { fake, s } = setupB(['abc']);
    s.dispose();
    expect(await s.applyBatch(swap(0, 0, 1, 'X'))).toBeNull();
    expect(editCalls(fake)).toHaveLength(0);
  });
});

describe('EditorSession pictures (M3c)', () => {
  function png(w: number, h: number): Uint8Array {
    const b = new Uint8Array(33);
    b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
    const v = new DataView(b.buffer);
    v.setUint32(16, w);
    v.setUint32(20, h);
    return b;
  }

  test('applyBatch returns the picture of the result', async () => {
    const { fake, id, s } = setup(['가나다'], 0);
    const info = await fake.picPut(id, png(10, 10));
    const r = await s.applyBatch([{ kind: 'InsertPicture', at: pos(0, 1), name: info.name, width: null, height: null, placement: 'inline' }]);
    expect(r?.picture).toEqual({ section: 0, para: 0, cell: [], control: 0 });
    const t = await s.applyBatch([{ kind: 'InsertText', at: pos(0, 0), text: 'x' }]);
    expect(t?.picture).toBeNull();
  });

  test('caretAt puts the caret at a position and drops the selection', async () => {
    const { s } = setup(['가나다', '라마'], 0);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    await s.idle();
    expect(s.hasSelection).toBe(true);
    await s.caretAt(pos(1, 1));
    expect(s.caret?.pos).toEqual(pos(1, 1));
    expect(s.caret?.rect).not.toBeNull();
    expect(s.hasSelection).toBe(false);
  });

  test('text typed right after caretAt goes to the new position (M3e: Tab then type)', async () => {
    const { fake, id, s } = setup(['가나다', '라마'], 0);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    await s.idle();
    // 옮기기를 기다리지 않고 바로 친다(e2e에서 Shift+Tab 뒤 글이 앞 칸에 들어가던 경우).
    const moved = s.caretAt(pos(1, 1));
    s.dispatch({ kind: 'type', text: 'x' });
    await moved;
    await s.idle();
    expect(await fake.docText(id, pos(1, 0), pos(1, 3))).toBe('라x마');
    expect(await fake.docText(id, pos(0, 0), pos(0, 3))).toBe('가나다');
    expect(s.caret?.pos).toEqual(pos(1, 2));
  });
});

describe('EditorSession format (M3d)', () => {
  const cellPos = (para: number, offset: number): TextPos => ({ section: 0, para: 0, offset, cell: [{ control: 0, cell: 1, para }] });
  const bold: EditCmd = { kind: 'FormatChars', start: pos(0, 0), end: pos(0, 0), props: { bold: true } };
  const sentFormat = (fake: FakeBackend) =>
    editCalls(fake)
      .map((c) => (c.args as { cmds: EditCmd[] }).cmds)
      .flat()
      .filter((c) => c.kind === 'FormatChars' || c.kind === 'FormatParas' || c.kind === 'ApplyStyle');

  test('format sends the current selection (not the given range) and keeps the selection', async () => {
    const { fake, id, s } = setup(['가나다라'], 0);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    s.dispatch({ kind: 'move', motion: 'right', extend: false });
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    const r = await s.format(bold);
    expect(r?.revision).toBe(1);
    expect(sentFormat(fake)).toEqual([{ ...bold, start: pos(0, 1), end: pos(0, 3) }]);
    expect((await fake.docFormat(id, pos(0, 1), pos(0, 3))).chars.bold).toBe(true);
    // 모양은 글을 옮기지 않으니 선택은 그대로 남는다(다음 모양을 이어 입힐 수 있게).
    expect(s.hasSelection).toBe(true);
    expect(s.selection?.anchor).toEqual(pos(0, 1));
    expect(s.selection?.focus).toEqual(pos(0, 3));
    expect(s.caret?.pos).toEqual(pos(0, 3));
    expect(s.selection?.rects.length).toBeGreaterThan(0);
    expect(s.selectionText).toBe('나다');
  });

  test('format sends clamped selection, in document order', async () => {
    const { fake, s } = setup(['가나다라', '마바'], 0);
    // 뒤에서 앞으로 고른 선택: 보낼 때는 문서 차례로.
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    s.dispatch({ kind: 'move', motion: 'up', extend: true });
    await s.idle();
    const anchor = s.selection!.anchor;
    const focus = s.selection!.focus;
    expect(anchor.para).toBe(1);
    await s.format({ kind: 'FormatParas', start: pos(0, 0), end: pos(0, 0), props: { align: 'center' } });
    const [c] = sentFormat(fake) as Extract<EditCmd, { kind: 'FormatParas' }>[];
    expect(c.start).toEqual(focus);
    expect(c.end).toEqual(anchor);
  });

  test('selection clamped to cell before format', async () => {
    // 칸 안에서 시작해 칸 밖까지 끈 선택(가짜 백엔드는 칸이 없으므로 고르기·편집만 흉내 낸다).
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['가나다라']).docId;
    const sent: EditCmd[][] = [];
    const cellEnd = cellPos(0, 4);
    const be = Object.create(fake) as FakeBackend;
    be.docSelect = async (_d, anchor) => ({ anchor, focus: cellEnd, rects: [{ page: 0, x: 0, y: 0, width: 10, height: 10 }] });
    be.docCaret = async () => ({ page: 0, x: 0, y: 0, height: 10 });
    be.docText = async () => '나다라';
    be.docEdit = async (docId, cmds) => {
      sent.push(cmds);
      return { docId, revision: 1, caret: { pos: cellEnd, rect: null }, pageCount: 1, picture: null, skipped: 0, cells: null };
    };
    const s = new EditorSession(be, id, () => {});
    s.selection = { anchor: cellPos(0, 1), focus: pos(0, 2), rects: [] };
    await s.format(bold);
    expect(sent).toEqual([[{ ...bold, start: cellPos(0, 1), end: cellEnd }]]);
    expect(s.selection?.focus).toEqual(cellEnd);
  });

  test('paragraph format with caret only uses the caret', async () => {
    const { fake, s } = setup(['가나', '다라'], 0);
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    await s.format({ kind: 'FormatParas', start: pos(0, 0), end: pos(0, 0), props: { align: 'right' } });
    const [c] = sentFormat(fake) as Extract<EditCmd, { kind: 'FormatParas' }>[];
    expect(c.start).toEqual(pos(1, 2));
    expect(c.end).toEqual(pos(1, 2));
    expect(s.hasSelection).toBe(false);
  });

  test('format waits for queued typing first', async () => {
    const { fake, id, s } = setup(['ab'], 5);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    s.dispatch({ kind: 'type', text: 'x' });
    await s.format({ kind: 'FormatParas', start: pos(0, 0), end: pos(0, 0), props: { align: 'center' } });
    const kinds = editCalls(fake).map((c) => (c.args as { cmds: EditCmd[] }).cmds.map((x) => x.kind));
    expect(kinds).toEqual([['InsertText'], ['FormatParas']]);
    expect(fake.textOf(id)).toEqual(['xab']);
  });

  test('rejected format reports and returns null', async () => {
    const { fake, id } = setup(['가나'], 0);
    const seen: string[] = [];
    const s2 = new EditorSession(fake, id, () => {}, undefined, (e) => seen.push(e.code));
    s2.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    s2.dispatch({ kind: 'move', motion: 'right', extend: true });
    fake.rejectNextEdit('PART_LOCKED');
    expect(await s2.format(bold)).toBeNull();
    expect(seen).toEqual(['PART_LOCKED']);
  });

  test('disposed session does not format', async () => {
    const { fake, s } = setup(['가나'], 0);
    s.dispose();
    expect(await s.format(bold)).toBeNull();
    expect(editCalls(fake)).toHaveLength(0);
  });
});

describe('EditorSession format during composition (M3d)', () => {
  test('ctrl+b during composition commits then formats, text once', async () => {
    // 앱의 길: 조합 중 모양 단축키 → 편집면의 확정(힘준 commitComposition: 입력기가 확정하지 않으면 조합 글을 넣는다) → format.
    // 선택 없이 낸 글자 명령(굵게)은 "다음 글 모양"(T15)이라 여기서는 문단 명령으로 차례를 본다.
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['ab']).docId;
    const s = new EditorSession(fake, id, () => {});
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    await s.idle();
    const scroller = document.createElement('div');
    document.body.append(scroller);
    const places = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
    const comp = mount(EditSurface, { target: scroller, props: { editor: s, backend: fake, docId: id, places, scroller, isMac: false } });
    const surface = comp as unknown as { commitComposition(force?: boolean): void };
    flushSync();
    try {
      const ta = scroller.querySelector('textarea')!;
      ta.focus();
      ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
      ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '한' }));
      await s.idle();
      surface.commitComposition(true);
      await s.format({ kind: 'FormatParas', start: pos(0, 0), end: pos(0, 0), props: { align: 'center' } });
      // 입력기가 늦게 같은 확정을 보내도 두 번 들어가지 않는다.
      ta.dispatchEvent(new CompositionEvent('compositionend', { data: '한' }));
      await s.idle();
      const cmds = editCalls(fake).map((c) => (c.args as { cmds: EditCmd[] }).cmds.map((x) => x.kind));
      expect(cmds).toEqual([['InsertText'], ['FormatParas']]);
      expect(fake.committedTextOf(id)).toEqual(['한ab']);
      expect((await fake.docFormat(id, pos(0, 0), pos(0, 0))).paras.align).toBe('center');
    } finally {
      unmount(comp);
      s.dispose();
      scroller.remove();
    }
  });
});

describe('EditorSession formatRange and EditSurface signals (M3d)', () => {
  test('formatRange: sorted selection, else caret', async () => {
    const { s } = setup(['가나다'], 0);
    expect(s.formatRange()).toBeNull();
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    await s.idle();
    expect(s.formatRange()).toEqual({ start: pos(0, 3), end: pos(0, 3) });
    s.dispatch({ kind: 'move', motion: 'left', extend: true });
    s.dispatch({ kind: 'move', motion: 'left', extend: true });
    await s.idle();
    expect(s.formatRange()).toEqual({ start: pos(0, 1), end: pos(0, 3) });
  });

  test('surface reports selection end box, typing and dragging', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['가나다라']).docId;
    const s = new EditorSession(fake, id, () => {});
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    await s.idle();
    const scroller = document.createElement('div');
    document.body.append(scroller);
    const places = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
    const seen: { typing: boolean; dragging: boolean; end: { left: number; top: number; width: number; height: number } | null } = {
      typing: false,
      dragging: false,
      end: null,
    };
    const props = {
      editor: s, backend: fake, docId: id, places, scroller, isMac: false,
      get typing() { return seen.typing; }, set typing(v: boolean) { seen.typing = v; },
      get dragging() { return seen.dragging; }, set dragging(v: boolean) { seen.dragging = v; },
      get selectionEnd() { return seen.end; }, set selectionEnd(v) { seen.end = v; },
    };
    const comp = mount(EditSurface, { target: scroller, props });
    flushSync();
    try {
      const ta = scroller.querySelector('textarea')!;
      ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', shiftKey: true, bubbles: true, cancelable: true }));
      await s.idle();
      flushSync();
      expect(seen.end).toEqual({ left: FAKE_MODEL.originX + FAKE_MODEL.charWidth, top: FAKE_MODEL.originY, width: 1, height: FAKE_MODEL.lineHeight });
      expect(seen.typing).toBe(false);
      ta.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data: 'x', bubbles: true, cancelable: true }));
      flushSync();
      expect(seen.typing).toBe(true);
      await s.idle();
      flushSync();
      expect(seen.end).toBeNull();
      ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true, cancelable: true }));
      flushSync();
      expect(seen.typing).toBe(false);
    } finally {
      unmount(comp);
      s.dispose();
      scroller.remove();
    }
  });
});

describe('EditorSession next-glyph format (M3d T15)', () => {
  const sentCmds = (fake: FakeBackend) => editCalls(fake).map((c) => (c.args as { cmds: EditCmd[] }).cmds);

  test('ctrl+b with caret then type', async () => {
    const { fake, id, s } = setup(['ab'], 0);
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    await s.idle();
    expect(await s.addPending({ bold: true })).toBe(true);
    expect(s.pending).toEqual({ bold: true });
    s.dispatch({ kind: 'type', text: 'x' });
    await s.idle();
    expect(sentCmds(fake)).toEqual([
      [
        { kind: 'InsertText', at: pos(0, 2), text: 'x' },
        { kind: 'FormatChars', start: pos(0, 2), end: pos(0, 3), props: { bold: true } },
      ],
    ]);
    expect(fake.textOf(id)).toEqual(['abx']);
    expect((await fake.docFormat(id, pos(0, 2), pos(0, 3))).chars.bold).toBe(true);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 2))).chars.bold).toBe(false);
    expect(s.caret?.pos).toEqual(pos(0, 3));
    // 되돌리기 한 번에 글과 모양이 함께 사라진다.
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['ab']);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 2))).chars.bold).toBe(false);
  });

  test('pending survives own typing, dropped on click', async () => {
    const { fake, id, s } = setup(['ab', 'cd'], 0);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    await s.idle();
    s.addPending({ italic: true });
    s.dispatch({ kind: 'type', text: '가' });
    await s.idle();
    expect(s.pending).toEqual({ italic: true });
    s.dispatch({ kind: 'type', text: '나' });
    await s.idle();
    expect(s.pending).toEqual({ italic: true });
    expect(sentCmds(fake).map((c) => c.map((x) => x.kind))).toEqual([
      ['InsertText', 'FormatChars'],
      ['InsertText', 'FormatChars'],
    ]);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 2))).chars.italic).toBe(true);
    // 누르기(다른 자리로 커서 옮기기)면 풀린다. 그 뒤 친 글은 모양 없이 들어간다.
    place(s, 1, 1);
    expect(s.pending).toBeNull();
    s.dispatch({ kind: 'type', text: '다' });
    await s.idle();
    expect(sentCmds(fake).at(-1)).toEqual([{ kind: 'InsertText', at: pos(1, 1), text: '다' }]);
    expect(fake.textOf(id)).toEqual(['가나ab', 'c다d']);
    // 화살표·선택도 푼다.
    for (const i of [
      { kind: 'move', motion: 'left', extend: false },
      { kind: 'move', motion: 'left', extend: true },
      { kind: 'backspace' },
    ] as const) {
      // 선택이 남아 있으면(앞의 넓히기 뒤) 받지 않는다. 받았으면 이 의도가 제 차례에 푼다.
      expect(await s.addPending({ bold: true }), i.kind).toBe(!s.hasSelection);
      s.dispatch(i);
      await s.idle();
      expect(s.pending, i.kind).toBeNull();
    }
  });

  test('pending dropped on tab switch and undo', async () => {
    const { fake, id, s } = setup(['ab'], 0);
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    await s.idle();
    await s.addPending({ bold: true });
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect(s.pending).toBeNull();
    s.dispatch({ kind: 'redo' });
    await s.idle();
    // 탭 바꾸기: 편집 세션이 내려가고 돌아오면 새 세션이다. 다음 글 모양은 문서마다·세션마다 따로다.
    s.addPending({ bold: true });
    s.dispose();
    await drained(id);
    const back = new EditorSession(fake, id, () => {});
    expect(back.pending).toBeNull();
    back.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    back.dispatch({ kind: 'type', text: 'x' });
    await back.idle();
    expect(sentCmds(fake).at(-1)).toEqual([{ kind: 'InsertText', at: pos(0, 2), text: 'x' }]);
    // 다른 문서의 세션은 이 문서의 다음 글 모양을 보지 않는다.
    const other = fake.addEditable('b.hwp', ['']).docId;
    const s2 = new EditorSession(fake, other, () => {});
    back.addPending({ italic: true });
    expect(s2.pending).toBeNull();
    back.dispose();
    s2.dispose();
  });

  test('selection or other edits refuse/drop pending; paragraph format keeps it', async () => {
    const { fake, s } = setup(['abcd'], 0);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    await s.idle();
    expect(await s.addPending({ bold: true })).toBe(false);
    expect(s.pending).toBeNull();
    s.dispatch({ kind: 'move', motion: 'right', extend: false });
    await s.idle();
    s.addPending({ bold: true });
    await s.format({ kind: 'FormatParas', start: pos(0, 0), end: pos(0, 0), props: { align: 'center' } });
    expect(s.pending).toEqual({ bold: true });
    await s.applyBatch([{ kind: 'InsertText', at: pos(0, 0), text: 'z' }]);
    expect(s.pending).toBeNull();
    s.addPending({ bold: true });
    await s.caretAt(pos(0, 0));
    expect(s.pending).toBeNull();
    expect(editCalls(fake).length).toBe(2);
  });

  test.each(['enter', 'pageBreak'] as const)('굵은 제목 뒤에 굵게를 끄고 문단이나 쪽을 나누면(%s) 본문은 굵지 않다', async (kind) => {
    for (const doc of [['제목'], ['제목뒤']]) {
      const { fake, id, s } = setup(doc, 0);
      place(s, 0, 0);
      place(s, 0, 2, true);
      await s.format({ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 0), props: { bold: true } });
      place(s, 0, 2);
      await s.idle();
      await s.addPending({ bold: false });
      s.dispatch({ kind });
      s.dispatch({ kind: 'type', text: '본문' });
      await s.idle();
      expect(fake.textOf(id)).toEqual(['제목', `본문${doc[0].slice(2)}`]);
      expect(sentCmds(fake).at(-1)).toEqual([
        { kind: 'InsertText', at: pos(1, 0), text: '본문' },
        { kind: 'FormatChars', start: pos(1, 0), end: pos(1, 2), props: { bold: false } },
      ]);
    }
  });

  /** 굵은 글에서 '제목' 뒤에 굵게를 끄고 Enter를 친 세션. 커서는 `rest` 앞이고, 거기 넣는 글은 그 모양을 잇는다(가짜 백엔드의 빈 문단은 잇지 않는다). */
  async function afterBoldTitle(rest = '뒤') {
    const t = setup([`제목${rest}`], 0);
    place(t.s, 0, 0);
    place(t.s, 0, 2 + rest.length, true);
    await t.s.format({ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 0), props: { bold: true } });
    place(t.s, 0, 2);
    await t.s.idle();
    await t.s.addPending({ bold: false });
    t.s.dispatch({ kind: 'enter' });
    await t.s.idle();
    const bold = async (para: number, from: number, to: number) => (await t.fake.docFormat(t.id, pos(para, from), pos(para, to))).chars.bold;
    return { ...t, bold };
  }

  test('굵은 제목 뒤에 굵게를 끄고 Enter를 친 다음 붙인 글도 굵지 않다. 다음 글 모양은 풀리고, 되돌리기는 한 번이다', async () => {
    for (const rest of ['', '뒤']) {
      const { fake, id, s, bold } = await afterBoldTitle(rest);
      s.dispatch({ kind: 'paste', text: '본문\n둘째\n셋째' });
      await s.idle();
      expect(fake.textOf(id)).toEqual(['제목', '본문', '둘째', `셋째${rest}`]);
      expect(s.caret?.pos).toEqual(pos(3, 2));
      expect([await bold(0, 0, 2), await bold(1, 0, 2), await bold(2, 0, 2), await bold(3, 0, 2)]).toEqual([true, false, false, false]);
      // 뒤에 있던 글은 제 모양이다.
      if (rest) expect(await bold(3, 2, 3)).toBe(true);
      expect(s.pending).toBeNull();
      s.dispatch({ kind: 'undo' });
      await s.idle();
      expect(fake.textOf(id)).toEqual(['제목', rest]);
    }
  });

  test('서식까지 붙이면 붙인 글의 모양이 이기고, 글만 붙게 되면 다음 글 모양을 따른다', async () => {
    const { fake, id, s, bold } = await afterBoldTitle('');
    const rich = fake.docCopyRich(id, s.revision, pos(0, 0), pos(0, 2));
    s.dispatch({ kind: 'paste', text: '제목', rich: { known: { text: '제목', cells: false, rich } } });
    await s.idle();
    expect(sentCmds(fake).at(-1)!.map((c) => c.kind)).toEqual(['PasteRich']);
    expect(await bold(1, 0, 2)).toBe(true);
    expect(s.pending).toBeNull();

    const b = await afterBoldTitle();
    b.s.dispatch({ kind: 'paste', text: '바깥', rich: { known: null } });
    await b.s.idle();
    expect(b.fake.textOf(b.id)).toEqual(['제목', '바깥뒤']);
    expect(await b.bold(1, 0, 2)).toBe(false);
  });

  test('다음 글 모양을 정하고 붙인 바로 뒤에 내려가도 그 모양으로 붙는다', async () => {
    const { fake, id, s, bold } = await afterBoldTitle();
    s.dispatch({ kind: 'paste', text: '본문' });
    s.dispose();
    await drained(id);
    expect(fake.committedTextOf(id)).toEqual(['제목', '본문뒤']);
    expect(await bold(1, 0, 2)).toBe(false);
  });

  test('pending off after inherited bold still sends bold:false', async () => {
    const { fake, id, s } = setup(['ab'], 0);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: true });
    await s.format({ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 0), props: { bold: true } });
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    await s.idle();
    // 굵게 켬 → 끔: 굵은 글 뒤라 친 글이 굵게를 물려받으므로 끔을 꼭 보낸다.
    void s.addPending({ bold: true });
    await s.addPending({ bold: false });
    expect(s.pending).toEqual({ bold: false });
    s.dispatch({ kind: 'type', text: 'c' });
    await s.idle();
    expect(sentCmds(fake).at(-1)).toEqual([
      { kind: 'InsertText', at: pos(0, 2), text: 'c' },
      { kind: 'FormatChars', start: pos(0, 2), end: pos(0, 3), props: { bold: false } },
    ]);
    expect((await fake.docFormat(id, pos(0, 2), pos(0, 3))).chars.bold).toBe(false);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 2))).chars.bold).toBe(true);
  });

  test('ime commit carries pending', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['ab']).docId;
    const s = new EditorSession(fake, id, () => {});
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    await s.idle();
    const scroller = document.createElement('div');
    document.body.append(scroller);
    const places = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
    const comp = mount(EditSurface, { target: scroller, props: { editor: s, backend: fake, docId: id, places, scroller, isMac: false } });
    flushSync();
    try {
      s.addPending({ bold: true });
      const ta = scroller.querySelector('textarea')!;
      ta.focus();
      ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
      ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '하' }));
      ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '한' }));
      await s.idle();
      // 조합 중(임시 글)에는 다음 글 모양이 남아 있다.
      expect(s.pending).toEqual({ bold: true });
      ta.dispatchEvent(new CompositionEvent('compositionend', { data: '한' }));
      await s.idle();
      expect(sentCmds(fake)).toEqual([
        [
          { kind: 'InsertText', at: pos(0, 0), text: '한' },
          { kind: 'FormatChars', start: pos(0, 0), end: pos(0, 1), props: { bold: true } },
        ],
      ]);
      expect(fake.committedTextOf(id)).toEqual(['한ab']);
      expect((await fake.docFormat(id, pos(0, 0), pos(0, 1))).chars.bold).toBe(true);
      expect((await fake.docFormat(id, pos(0, 1), pos(0, 3))).chars.bold).toBe(false);
      expect(s.pending).toEqual({ bold: true });
    } finally {
      unmount(comp);
      s.dispose();
      scroller.remove();
    }
  });
});

describe('EditorSession format keeps the pressed order (M3d)', () => {
  const sentCmds = (fake: FakeBackend) => editCalls(fake).map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  const chars = (props: Extract<EditCmd, { kind: 'FormatChars' }>['props']): EditCmd => ({ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 0), props });

  test('format commands sent back to back all apply, each on the selection the one before left', async () => {
    // 단축키 셋을 잇달아: 앞 모양 명령의 고침 답이 온 바로 그때(선택 네모를 다시 묻기 전) 다음 모양 명령이 온다.
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['가나다라', '마바']).docId;
    fake.setLatency(5);
    const be = Object.create(fake) as FakeBackend;
    const s = new EditorSession(be, id, () => {});
    const next: (() => Promise<EditResult | null>)[] = [
      () => s.format(chars({ italic: true })),
      () => s.format({ kind: 'FormatParas', start: pos(0, 0), end: pos(0, 0), props: { align: 'center' } }),
    ];
    const later: Promise<EditResult | null>[] = [];
    be.docEdit = async (docId, cmds) => {
      const r = await fake.docEdit(docId, cmds);
      const press = next.shift();
      if (press) later.push(press());
      return r;
    };
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    s.dispatch({ kind: 'move', motion: 'lineEnd', extend: true });
    const first = await s.format(chars({ bold: true }));
    await s.idle();
    // 둘째가 버려지면 셋째는 눌리지 않는다(고침이 없으니). 끝날 때까지 몇 번만 기다린다.
    for (let k = 0; k < 10 && later.length < 2; k++) {
      await Promise.all(later);
      await s.idle();
    }
    const rs = [first, ...(await Promise.all(later))];
    await s.idle();
    expect(rs.map((r) => r !== null)).toEqual([true, true, true]);
    const st = await fake.docFormat(id, pos(0, 0), pos(0, 4));
    expect([st.chars.bold, st.chars.italic, st.paras.align]).toEqual([true, true, 'center']);
    expect((await fake.docFormat(id, pos(1, 0), pos(1, 2))).chars.bold).toBe(false);
    expect(s.selection?.anchor).toEqual(pos(0, 0));
    expect(s.selection?.focus).toEqual(pos(0, 4));
  });

  test('text typed while the format query is out wears the next-glyph format, every letter', async () => {
    // 단축키의 지금 값 묻기(docFormat)가 끝나기 전에 글쇠가 온다.
    const { fake, id, s } = setup(['ab'], 5);
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    await s.idle();
    const asked: (string | null)[] = [];
    const done = s.formatWith(async (r, pending) => {
      const st = await fake.docFormat(id, r.start, r.end);
      asked.push(JSON.stringify(pending));
      return { pending: { bold: !(pending?.bold ?? st.chars.bold) } };
    });
    for (const ch of 'xyz') s.dispatch({ kind: 'type', text: ch });
    const out = await done;
    await s.idle();
    expect(out?.ok).toBe(true);
    expect(asked).toEqual(['null']);
    expect(fake.textOf(id)).toEqual(['abxyz']);
    expect(sentCmds(fake)).toEqual([
      [
        { kind: 'InsertText', at: pos(0, 2), text: 'xyz' },
        { kind: 'FormatChars', start: pos(0, 2), end: pos(0, 5), props: { bold: true } },
      ],
    ]);
    expect((await fake.docFormat(id, pos(0, 2), pos(0, 5))).chars.bold).toBe(true);
  });

  test('pressed order: text before the shortcut stays plain, a click after it drops the pending', async () => {
    const { fake, id, s } = setup(['ab', 'cd'], 5);
    s.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    s.dispatch({ kind: 'type', text: 'x' });
    const on = s.addPending({ bold: true });
    s.dispatch({ kind: 'type', text: 'y' });
    place(s, 0, 0);
    s.dispatch({ kind: 'type', text: 'z' });
    expect(await on).toBe(true);
    await s.idle();
    expect(fake.textOf(id)).toEqual(['zab', 'cdxy']);
    expect(sentCmds(fake).map((c) => c.map((x) => x.kind))).toEqual([['InsertText'], ['InsertText', 'FormatChars'], ['InsertText']]);
    expect((await fake.docFormat(id, pos(1, 3), pos(1, 4))).chars.bold).toBe(true);
    expect((await fake.docFormat(id, pos(1, 2), pos(1, 3))).chars.bold).toBe(false);
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 1))).chars.bold).toBe(false);
    expect(s.pending).toBeNull();
  });

  test('a click after the shortcut does not steal it: the shortcut wears the selection it was pressed on', async () => {
    const { fake, id, s } = setup(['가나다라'], 5);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    const r = s.format(chars({ bold: true }));
    place(s, 0, 4);
    expect(await r).not.toBeNull();
    await s.idle();
    expect((await fake.docFormat(id, pos(0, 0), pos(0, 2))).chars.bold).toBe(true);
    expect((await fake.docFormat(id, pos(0, 2), pos(0, 4))).chars.bold).toBe(false);
    expect(s.hasSelection).toBe(false);
    expect(s.caret?.pos).toEqual(pos(0, 4));
  });

  test('커서가 든 칠을 지우는 명령은 제 범위에 가고 커서는 그대로다. 이어 치거나 누르면 그 자리에서 이어진다', async () => {
    const { fake, id, s } = setup(['가나다라마'], 5);
    await fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 1), end: pos(0, 4), props: { shade: '#ffff00' } }]);
    for (const [at, next] of [[2, () => s.dispatch({ kind: 'type', text: 'x' })], [3, () => place(s, 0, 0)]] as const) {
      await fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 1), end: pos(0, 4), props: { shade: '#ffff00' } }]);
      place(s, 0, at);
      await s.idle();
      const done = s.formatWith(async (r) => {
        const run = (await fake.docFormat(id, r.start, r.end)).shadeRun!;
        return { own: true, cmd: { kind: 'FormatChars', start: pos(0, run[0]), end: pos(0, run[1]), props: { shade: 'none' } } };
      });
      next();
      expect((await done)?.result).not.toBeNull();
      await s.idle();
      expect(sentCmds(fake).filter((c) => c[0].kind === 'FormatChars').at(-1)).toEqual([
        { kind: 'FormatChars', start: pos(0, 1), end: pos(0, 4), props: { shade: 'none' } },
      ]);
      expect((await fake.docFormat(id, pos(0, 0), pos(0, 5))).chars.shade).toBe('none');
      if (at === 2) {
        expect([fake.textOf(id), s.caret?.pos]).toEqual([['가나x다라마'], pos(0, 3)]);
        s.dispatch({ kind: 'undo' });
        await s.idle();
      } else expect(s.caret?.pos).toEqual(pos(0, 0));
    }
  });

  test('a click before the shortcut wins: the shortcut sees the caret it left', async () => {
    const { s } = setup(['가나다라'], 5);
    s.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    s.dispatch({ kind: 'move', motion: 'right', extend: true });
    place(s, 0, 3);
    const seen: unknown[] = [];
    const out = await s.formatWith(async (r) => {
      seen.push(r);
      return { pending: { bold: true } };
    });
    expect(seen).toEqual([{ start: pos(0, 3), end: pos(0, 3) }]);
    expect(out?.ok).toBe(true);
    expect(s.pending).toEqual({ bold: true });
  });
});

describe('EditorSession onUndoEmpty (M3g 돌아간 뒤 Ctrl+Z 이어 받기)', () => {
  test('되돌릴 것이 없고 onUndoEmpty가 true를 주면 그것만 한다', async () => {
    const { fake, id, s, revs } = setup(['ab'], 0, () => 0);
    place(s, 0, 1);
    await s.idle();
    const caret = s.caret;
    const rev = s.revision;
    const seen = revs.length;
    let calls = 0;
    s.onUndoEmpty = () => {
      calls++;
      return true;
    };
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect(calls).toBe(1);
    expect(fake.textOf(id)).toEqual(['ab']);
    expect(s.revision).toBe(rev);
    expect(revs.length).toBe(seen);
    expect(s.caret).toEqual(caret);
    expect(editCalls(fake)).toHaveLength(0);
    // 다시 하기가 빈 때는 부르지 않는다.
    s.dispatch({ kind: 'redo' });
    await s.idle();
    expect(calls).toBe(1);
  });

  test('되돌릴 것이 있으면 onUndoEmpty를 부르지 않는다', async () => {
    const { fake, id, s } = setup(['ab'], 0, () => 0);
    let calls = 0;
    s.onUndoEmpty = () => {
      calls++;
      return true;
    };
    place(s, 0, 2);
    s.dispatch({ kind: 'type', text: 'c' });
    await s.idle();
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['ab']);
    expect(calls).toBe(0);
    // 이제 비었다: 그때는 부른다.
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect(calls).toBe(1);
  });

  test('onUndoEmpty가 없거나 false면 지금처럼 아무 일도 없다', async () => {
    const { fake, id, s } = setup(['ab'], 0, () => 0);
    s.dispatch({ kind: 'undo' });
    await s.idle();
    s.onUndoEmpty = () => false;
    s.dispatch({ kind: 'undo' });
    await s.idle();
    expect(fake.textOf(id)).toEqual(['ab']);
  });
});
