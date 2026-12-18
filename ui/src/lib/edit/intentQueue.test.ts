import { describe, expect, test } from 'vitest';
import { IntentQueue, typeCmds } from './intentQueue';
import type { EditCmd, TextPos } from '../protocol';

describe('IntentQueue', () => {
  test('merges type intents while one is in flight', () => {
    const q = new IntentQueue();
    q.push({ kind: 'type', text: '처음' });
    expect(q.take()).toEqual({ kind: 'type', text: '처음' });
    expect(q.busy).toBe(true);
    q.push({ kind: 'type', text: '가' });
    q.push({ kind: 'type', text: '나' });
    q.push({ kind: 'type', text: '다' });
    expect(q.take()).toBeNull(); // 날고 있는 것이 있다
    q.done();
    expect(q.busy).toBe(false);
    expect(q.take()).toEqual({ kind: 'type', text: '가나다' });
    expect(q.size).toBe(0);
  });

  test('front puts intents pushed inside it ahead of waiting ones, in push order', () => {
    const q = new IntentQueue();
    q.push({ kind: 'undo' });
    q.take();
    q.push({ kind: 'type', text: '뒤' });
    q.front(() => {
      q.push({ kind: 'enter' });
      q.push({ kind: 'delete' });
    });
    q.push({ kind: 'backspace' });
    q.done();
    expect([q.take(), (q.done(), q.take()), (q.done(), q.take()), (q.done(), q.take())]).toEqual([
      { kind: 'enter' },
      { kind: 'delete' },
      { kind: 'type', text: '뒤' },
      { kind: 'backspace' },
    ]);
  });

  test('compose replaced by later compose', () => {
    const q = new IntentQueue();
    q.push({ kind: 'undo' });
    q.take();
    q.push({ kind: 'compose', text: '하' });
    q.push({ kind: 'compose', text: '한' });
    expect(q.size).toBe(1);
    q.done();
    expect(q.take()).toEqual({ kind: 'compose', text: '한' });
  });

  test('compose followed by type drops the compose', () => {
    const q = new IntentQueue();
    q.push({ kind: 'undo' });
    q.take();
    q.push({ kind: 'compose', text: '하' });
    q.push({ kind: 'compose', text: '한' });
    q.push({ kind: 'type', text: '한' });
    q.done();
    expect(q.take()).toEqual({ kind: 'type', text: '한' });
    expect(q.size).toBe(0);
  });

  test('extendTo keeps only last', () => {
    const q = new IntentQueue();
    q.push({ kind: 'place', page: 0, x: 1, y: 1, extend: false });
    q.take();
    q.push({ kind: 'extendTo', page: 0, x: 2, y: 2 });
    q.push({ kind: 'extendTo', page: 0, x: 3, y: 3 });
    q.push({ kind: 'extendTo', page: 1, x: 4, y: 4 });
    expect(q.size).toBe(1);
    q.done();
    expect(q.take()).toEqual({ kind: 'extendTo', page: 1, x: 4, y: 4 });
  });

  test('order preserved across kinds', () => {
    const q = new IntentQueue();
    q.push({ kind: 'undo' });
    q.take();
    q.push({ kind: 'type', text: '가' });
    q.push({ kind: 'move', motion: 'left', extend: false });
    q.push({ kind: 'type', text: '나' });
    const out = [];
    for (;;) {
      q.done();
      const i = q.take();
      if (!i) break;
      out.push(i);
    }
    expect(out).toEqual([
      { kind: 'type', text: '가' },
      { kind: 'move', motion: 'left', extend: false },
      { kind: 'type', text: '나' },
    ]);
  });

  test('pendingText includes in-flight type', () => {
    const q = new IntentQueue();
    q.push({ kind: 'type', text: '가' });
    q.take();
    q.push({ kind: 'type', text: '나' });
    q.push({ kind: 'enter' });
    q.push({ kind: 'type', text: '다' });
    expect(q.pendingText()).toBe('가나다');
    q.done();
    expect(q.pendingText()).toBe('나다');
  });

  test('compose before a non-type intent is kept', () => {
    const q = new IntentQueue();
    q.push({ kind: 'undo' });
    q.take();
    q.push({ kind: 'compose', text: '하' });
    q.push({ kind: 'move', motion: 'right', extend: false });
    q.push({ kind: 'compose', text: '가' });
    expect(q.size).toBe(3);
  });

  test('batch keeps its place behind queued typing and is not merged', () => {
    const q = new IntentQueue();
    const cmds = [{ kind: 'DeleteRange' as const, from: { section: 0, para: 0, offset: 0, cell: [] }, to: { section: 0, para: 0, offset: 1, cell: [] } }];
    q.push({ kind: 'type', text: '가' });
    q.push({ kind: 'batch', cmds, done: () => {} });
    q.push({ kind: 'type', text: '나' });
    expect(q.take()).toEqual({ kind: 'type', text: '가' });
    q.done();
    expect(q.take()?.kind).toBe('batch');
    q.done();
    expect(q.take()).toEqual({ kind: 'type', text: '나' });
  });

  test('clear answers dropped batches with (null, null)', () => {
    const q = new IntentQueue();
    q.push({ kind: 'undo' });
    q.take();
    const got: unknown[][] = [];
    q.push({ kind: 'batch', cmds: [], done: (r, e) => got.push([r, e]) });
    q.clear();
    expect(got).toEqual([[null, null]]);
    expect(q.size).toBe(0);
  });

  test('clear answers dropped format commands with null; type does not merge across a format command', () => {
    const q = new IntentQueue();
    q.push({ kind: 'type', text: '가' });
    const got: unknown[] = [];
    q.push({ kind: 'format', build: async () => null, done: (r) => got.push(r) });
    q.push({ kind: 'type', text: '나' });
    expect(q.take()).toEqual({ kind: 'type', text: '가' });
    q.done();
    expect(q.take()?.kind).toBe('format');
    q.done();
    q.push({ kind: 'format', build: async () => null, done: (r) => got.push(r) });
    q.clear();
    expect(got).toEqual([null]);
    expect(q.take()).toBeNull();
  });

  test('type intents merge only when their next-glyph format is the same', () => {
    const q = new IntentQueue();
    q.push({ kind: 'undo' });
    q.take();
    q.push({ kind: 'type', text: '가', pending: { bold: true } });
    q.push({ kind: 'type', text: '나', pending: { bold: true } });
    q.push({ kind: 'type', text: '다' });
    q.push({ kind: 'type', text: '라', pending: { italic: true } });
    q.done();
    expect(q.take()).toEqual({ kind: 'type', text: '가나', pending: { bold: true } });
    q.done();
    expect(q.take()).toEqual({ kind: 'type', text: '다' });
    q.done();
    expect(q.take()).toEqual({ kind: 'type', text: '라', pending: { italic: true } });
    expect(q.pendingText()).toBe('라');
  });

  test('typeCmds: pending adds FormatChars over just the inserted text', () => {
    const p = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
    const erase: EditCmd[] = [{ kind: 'DeleteRange', from: p(0, 1), to: p(0, 3) }];
    expect(typeCmds([], p(0, 2), '한글', null)).toEqual([{ kind: 'InsertText', at: p(0, 2), text: '한글' }]);
    expect(typeCmds(erase, p(0, 1), '한글', { bold: false, size: 1400 })).toEqual([
      ...erase,
      { kind: 'InsertText', at: p(0, 1), text: '한글' },
      { kind: 'FormatChars', start: p(0, 1), end: p(0, 3), props: { bold: false, size: 1400 } },
    ]);
  });
});
