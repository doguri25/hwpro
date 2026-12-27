import { describe, expect, it } from 'vitest';
import type { HistoryDiff, HistoryEntry, SaveState } from '../protocol';
import type { AppBackend } from '../backend';
import { ChangesSession, CHANGES_TEXT, changesLines, type ChangesDoc } from './changes.svelte';

const entry = (over: Partial<HistoryEntry>): HistoryEntry => ({ version: 0, atMs: 0, size: 1, sources: [], original: true, readable: true, current: false, ...over });
const diff = (over: Partial<HistoryDiff> = {}): HistoryDiff => ({ docId: 'd', version: 0, revision: 3, tooMany: false, added: 0, changed: 0, removed: 0, marks: [], ...over });
const mark = (y: number) => ({ kind: 'changed' as const, at: { section: 0, para: 0, offset: 0, cell: [] }, page: 0, y, height: 20 });
const doc = (over: Partial<ChangesDoc> = {}): ChangesDoc => ({ docId: 'd', format: 'hwpx', newDoc: false, editable: true, originalKept: true, revision: 3, save: { state: 'saved' }, ...over });

function make(entries: HistoryEntry[], d: HistoryDiff = diff()) {
  const calls: string[] = [];
  const backend = {
    historyList: async () => (calls.push('list'), { docId: 'd', entries }),
    historyDiff: async (_: string, v: number) => (calls.push(`diff ${v}`), d),
  } as unknown as AppBackend;
  return { s: new ChangesSession(backend), calls };
}
const lines = (s: ChangesSession, d = doc()) => changesLines(s, d);

describe('바뀐 곳 견주기', () => {
  it('받은 원본(0번)과 견주고 바뀐 곳을 세며, 하나씩 돌아 옮긴다', async () => {
    const { s, calls } = make([entry({ version: 2, original: false, current: true }), entry({})], diff({ changed: 2, marks: [mark(40), mark(80)] }));
    await s.open(doc());
    expect(calls).toEqual(['list', 'diff 0']);
    expect(lines(s).title).toBe('글이 바뀐 곳 2 · 나머지 글은 원본 그대로');
    expect(lines(s).note).toBe(CHANGES_TEXT.unseen);
    expect(s.current?.y).toBe(40);
    s.step(1);
    expect(s.current?.y).toBe(80);
    s.step(1);
    expect(s.current?.y).toBe(40);
    s.step(-1);
    expect(s.current?.y).toBe(80);
    s.close();
    expect(s.diff).toBeNull();
    expect(s.current).toBeNull();
  });

  it('파일이 받은 원본과 같으면 견주지 않고 "원본 그대로"', async () => {
    const { s, calls } = make([entry({ current: true })]);
    await s.open(doc());
    expect(calls).toEqual(['list']);
    expect(lines(s).title).toBe('원본 그대로');
    expect(lines(s).note).toBeNull();
  });

  it('바뀐 글이 0곳이어도 파일이 다를 수 있으면 글만 그대로라고 한다', async () => {
    const { s } = make([entry({ version: 1, original: false, current: true }), entry({})]);
    await s.open(doc());
    expect(lines(s).title).toBe('글은 원본 그대로');
    expect(lines(s).note).toBe(CHANGES_TEXT.unseen);
  });

  it('저장 전·저장 거절에는 "원본 그대로"를 말하지 않는다', async () => {
    const { s } = make([entry({ current: true })], diff({ changed: 1, marks: [mark(40)] }));
    const cases: SaveState[] = [{ state: 'pending' }, { state: 'problem', reason: 'WRITE_FAILED' }];
    for (const save of cases) {
      await s.open(doc({ save }));
      expect(lines(s, doc({ save })).title).not.toContain('원본 그대로');
      expect(lines(s, doc({ save })).title).toContain(save.state === 'pending' ? '아직 저장 전' : '저장되지 않았습니다');
    }
  });

  it('견준 뒤에 고치면 낡은 답을 보이지 않는다', async () => {
    const { s } = make([entry({})], diff({ changed: 1, marks: [mark(40)] }));
    await s.open(doc());
    expect(s.shown(3)?.marks).toHaveLength(1);
    expect(s.shown(4)).toBeNull();
    expect(lines(s, doc({ revision: 4 })).title).toBe(CHANGES_TEXT.stale);
  });

  it('닫은 뒤 늦게 온 답은 버린다', async () => {
    const { s } = make([entry({})]);
    const p = s.open(doc());
    s.close();
    await p;
    expect(s.docId).toBeNull();
    expect(s.diff).toBeNull();
  });

  it('새 문서·마크다운·보관본 없음은 까닭을 말한다', async () => {
    const { s, calls } = make([]);
    await s.open(doc({ newDoc: true }));
    expect(lines(s).title).toBe(CHANGES_TEXT.newDoc);
    await s.open(doc({ format: 'md' }));
    expect(lines(s).title).toBe(CHANGES_TEXT.format);
    expect(calls).toEqual([]);
    await s.open(doc({ originalKept: false, revision: 0 }));
    expect(lines(s, doc({ revision: 0 })).title).toBe(CHANGES_TEXT.untouched);
    expect(lines(s, doc({ revision: 1 })).title).toBe(CHANGES_TEXT.stale);
    await s.open(doc({ originalKept: false, save: { state: 'pending' } }));
    expect(lines(s, doc({ save: { state: 'pending' } })).title).toBe(CHANGES_TEXT.notYet);
    await s.open(doc());
    expect(lines(s).title).toBe(CHANGES_TEXT.noOriginal);
  });

  it('수는 더하고 바꾸고 지운 문단이며, 표시가 모자라면 그렇게 적는다', async () => {
    const { s } = make([entry({})], diff({ changed: 3, added: 1, removed: 1, marks: [mark(40), mark(80)] }));
    await s.open(doc());
    expect(lines(s)).toEqual({ title: '글이 바뀐 곳 5 · 나머지 글은 원본 그대로', note: `${CHANGES_TEXT.fewer} ${CHANGES_TEXT.unseen}`, count: 2 });
    expect(CHANGES_TEXT.unseen).toContain('표나 글상자는 안의 글을 몇 군데 고쳐도 한 곳');
    const many = make([entry({})], diff({ changed: 600, marks: Array.from({ length: 500 }, (_, i) => mark(i)) })).s;
    await many.open(doc());
    expect(lines(many).title).toContain('600');
    expect(lines(many).note).toContain(CHANGES_TEXT.capped);
  });

  it('첫 저장 전에 연 카드는 저장이 끝나면 "파일은 원본 그대로"라고 하지 않는다', async () => {
    const { s } = make([]);
    const before = doc({ originalKept: false, revision: 1, save: { state: 'pending' } });
    await s.open(before);
    expect(lines(s, before).title).toBe(CHANGES_TEXT.notYet);
    expect(CHANGES_TEXT.notYet).not.toContain('원본 그대로');
    expect(lines(s, doc({ revision: 1 })).title).toBe(CHANGES_TEXT.savedSince);
  });

  it('너무 많으면 그렇게 말한다', async () => {
    const { s } = make([entry({})], diff({ tooMany: true }));
    await s.open(doc());
    expect(lines(s).title).toBe(CHANGES_TEXT.tooMany);
  });

  it('파일이 밖에서 바뀐 것을 알면 "원본 그대로"라고 하지 않는다', async () => {
    const same = make([entry({ current: true })]).s;
    await same.open(doc());
    expect(lines(same, doc({ outside: true })).title).toBe('이 파일이 밖에서 바뀌었습니다. 불러오면 견줄 수 있습니다');
    for (const [changed, want] of [[0, '파일은 밖에서 바뀌었습니다'], [2, '글이 바뀐 곳 2 · 파일은 밖에서 바뀌었습니다']] as const) {
      const { s } = make([entry({})], diff({ changed }));
      await s.open(doc());
      expect(lines(s, doc({ outside: true })).title).toBe(want);
    }
  });
});
