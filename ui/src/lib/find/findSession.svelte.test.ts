import { describe, expect, test } from 'vitest';
import { FakeBackend } from '../backend.fake';
import type { Backend, EditCmd, FindMatch, FindResult, TextPos } from '../protocol';
import { docOrder, FIND_DEBOUNCE_MS, FindSession, replaceCmds, type Timers } from './findSession.svelte';
import { NONE_HINT } from './findText';

const P = (para: number, offset: number, cell: TextPos['cell'] = []): TextPos => ({ section: 0, para, offset, cell });

/** 손으로 돌리는 시계. */
class FakeTimers implements Timers {
  now = 0;
  private seq = 0;
  private jobs = new Map<number, { at: number; fn: () => void }>();
  set(fn: () => void, ms: number): unknown {
    const h = ++this.seq;
    this.jobs.set(h, { at: this.now + ms, fn });
    return h;
  }
  clear(h: unknown): void {
    this.jobs.delete(h as number);
  }
  advance(ms: number): void {
    this.now += ms;
    for (;;) {
      const due = [...this.jobs.entries()].filter(([, j]) => j.at <= this.now).sort((a, b) => a[1].at - b[1].at)[0];
      if (!due) break;
      this.jobs.delete(due[0]);
      due[1].fn();
    }
  }
  get pending(): number {
    return this.jobs.size;
  }
}

/** 마이크로 작업(가짜 백엔드 응답)을 모두 흘려보낸다. */
const settle = () => new Promise<void>((r) => setTimeout(r, 0));

/** 문단마다 '시험'이 하나씩 든 10문단. */
const TEN = Array.from({ length: 10 }, (_, i) => `시험 문단 ${i}`);

function setup(paras: string[] = TEN, opts: { caret?: TextPos | null; backend?: (fake: FakeBackend) => Backend } = {}) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', paras).docId;
  const timers = new FakeTimers();
  const box = { caret: opts.caret ?? null };
  const backend = opts.backend ? opts.backend(fake) : fake;
  const s = new FindSession(backend, id, () => box.caret, timers);
  return { fake, id, timers, s, box };
}

/** 입력하고 늦춤 시간을 넘겨 결과까지 받는다. */
async function search(t: ReturnType<typeof setup>, raw: string) {
  t.s.setInput(raw);
  t.timers.advance(FIND_DEBOUNCE_MS);
  await settle();
}

const rectCalls = (fake: FakeBackend) => fake.calls.filter((c) => c.name === 'doc_find_rects');

/** doc_find 응답을 손으로 풀어 주는 백엔드(느린 응답 흉내). */
function gated(fake: FakeBackend) {
  const held: (() => void)[] = [];
  let hold = false;
  const backend = new Proxy(fake, {
    get(target, prop) {
      if (prop === 'docFind') {
        return async (docId: string, query: string) => {
          const r = await target.docFind(docId, query);
          if (hold) await new Promise<void>((res) => held.push(res));
          return r;
        };
      }
      const v = Reflect.get(target, prop, target);
      return typeof v === 'function' ? v.bind(target) : v;
    },
  }) as unknown as Backend;
  return {
    backend,
    hold: (v: boolean) => (hold = v),
    release: () => held.splice(0).forEach((f) => f()),
  };
}

describe('docOrder', () => {
  test('follows the core doc_key order', () => {
    expect(docOrder(P(1, 0), P(2, 0))).toBeLessThan(0);
    expect(docOrder(P(1, 5), P(1, 2))).toBeGreaterThan(0);
    expect(docOrder({ ...P(1, 0), section: 1 }, P(9, 9))).toBeGreaterThan(0);
    // 문단 글이 그 문단의 표 칸보다 앞이다.
    expect(docOrder(P(1, 99), P(1, 0, [{ control: 0, cell: 0, para: 0 }]))).toBeLessThan(0);
    expect(docOrder(P(1, 0, [{ control: 0, cell: 1, para: 0 }]), P(1, 9, [{ control: 0, cell: 0, para: 3 }]))).toBeGreaterThan(0);
    expect(docOrder(P(1, 3, [{ control: 0, cell: 0, para: 0 }]), P(1, 3, [{ control: 0, cell: 0, para: 0 }]))).toBe(0);
  });
});

describe('FindSession', () => {
  test('debounces typing and finds once', async () => {
    const t = setup();
    const { s, fake, id, timers } = t;
    s.setInput('"시');
    s.setInput('"시험');
    expect(s.state).toBe('searching');
    expect(s.countText).toBe('…');
    timers.advance(119);
    expect(fake.findCalls(id)).toBe(0);
    timers.advance(1);
    await settle();
    expect(fake.findCalls(id)).toBe(1);
    expect(fake.calls.find((c) => c.name === 'doc_find')?.args).toEqual({ docId: id, query: '시험' });
    expect(s.state).toBe('ready');
    expect(s.countText).toBe('1 / 10');
    expect(s.live).toBe('10곳을 찾았습니다.');
  });

  test('empty find text does not search', async () => {
    const t = setup();
    await search(t, '"');
    expect(t.fake.findCalls(t.id)).toBe(0);
    expect(t.s.state).toBe('idle');
    expect(t.s.countText).toBe('');
  });

  test('no matches shows 없음', async () => {
    const t = setup();
    await search(t, '"없는 말');
    expect(t.s.countText).toBe('없음');
    expect(t.s.current).toBe(-1);
    expect(t.s.live).toBe('찾은 곳이 없습니다.');
    expect(t.s.step(1)).toBeNull();
  });

  test('first current is at or after caret', async () => {
    const t = setup(TEN, { caret: P(4, 0) });
    await search(t, '"시험');
    expect(t.s.current).toBe(4);
    t.box.caret = P(9, 5);
    t.s.clear();
    await search(t, '"시험');
    expect(t.s.current).toBe(0); // 뒤에 없으면 처음
  });

  test('step wraps both ways and updates live text', async () => {
    const t = setup();
    await search(t, '"시험');
    const { s } = t;
    expect(s.step(-1)).toBe(9);
    expect(s.countText).toBe('10 / 10');
    expect(s.step(1)).toBe(0);
    expect(s.countText).toBe('1 / 10');
    expect(s.live).toBe('1번째, 모두 10곳');
  });

  test('drops results older than the revision it knows', async () => {
    let g!: ReturnType<typeof gated>;
    const t = setup(TEN, { backend: (f) => (g = gated(f)).backend });
    g.hold(true);
    t.s.setInput('"시험');
    t.timers.advance(FIND_DEBOUNCE_MS);
    await settle();
    // 첫 응답이 오기 전에 문서가 바뀐다.
    g.hold(false);
    const r = await t.fake.docEdit(t.id, [{ kind: 'InsertText', at: P(0, 0), text: '시험' }]);
    t.s.docChanged(r.revision);
    await settle();
    expect(t.fake.findCalls(t.id)).toBe(2);
    expect(t.s.result?.revision).toBe(r.revision);
    expect(t.s.result?.total).toBe(11);
    g.release(); // 느린 첫 응답(수정 번호 0)
    await settle();
    expect(t.s.result?.revision).toBe(r.revision);
    expect(t.s.result?.total).toBe(11);
  });

  test('late response after query change, clear or dispose is dropped', async () => {
    let g!: ReturnType<typeof gated>;
    const t = setup(TEN, { backend: (f) => (g = gated(f)).backend });
    g.hold(true);
    await search(t, '"시험');
    t.s.setInput('"문단');
    expect(t.s.result).toBeNull();
    g.release();
    await settle();
    expect(t.s.result).toBeNull();
    expect(t.s.state).toBe('searching');

    t.timers.advance(FIND_DEBOUNCE_MS);
    await settle();
    t.s.clear();
    g.release();
    await settle();
    expect(t.s.result).toBeNull();
    expect(t.s.state).toBe('idle');

    await search(t, '"시험');
    t.s.dispose();
    g.release();
    await settle();
    expect(t.s.result).toBeNull();
    t.s.setInput('"시험');
    t.timers.advance(FIND_DEBOUNCE_MS);
    expect(t.timers.pending).toBe(0);
  });

  test('docChanged re-finds immediately and keeps the current index', async () => {
    const t = setup();
    await search(t, '"시험');
    t.s.step(1);
    t.s.step(1);
    expect(t.s.current).toBe(2);
    const r = await t.fake.docEdit(t.id, [{ kind: 'InsertText', at: P(9, 0), text: 'x' }]);
    t.s.docChanged(r.revision);
    await settle();
    expect(t.fake.findCalls(t.id)).toBe(2);
    expect(t.s.result?.revision).toBe(r.revision);
    expect(t.s.current).toBe(2);
    // 이미 아는 수정 번호는 다시 찾지 않는다.
    t.s.docChanged(r.revision);
    await settle();
    expect(t.fake.findCalls(t.id)).toBe(2);
  });

  test('docChanged keeps current only while in range', async () => {
    const t = setup();
    await search(t, '"시험');
    t.s.step(-1);
    expect(t.s.current).toBe(9);
    const r = await t.fake.docEdit(t.id, [{ kind: 'DeleteRange', from: P(9, 0), to: P(9, 2) }]);
    t.s.docChanged(r.revision);
    await settle();
    expect(t.s.result?.total).toBe(9);
    expect(t.s.current).toBe(0);
  });

  test('changing only the replacement does not re-find', async () => {
    const t = setup();
    await search(t, '"시험');
    expect(t.s.replacing).toBe(false);
    t.s.setInput('"시험" "검');
    t.s.setInput('"시험" "검사');
    t.timers.advance(500);
    await settle();
    expect(t.fake.findCalls(t.id)).toBe(1);
    expect(t.s.replacing).toBe(true);
    expect(t.s.query).toEqual({ find: '시험', replace: '검사', options: {}, rest: '' });
    expect(t.s.state).toBe('ready');
  });

  test('non-find input clears', async () => {
    const t = setup();
    await search(t, '"시험');
    t.s.setInput('굵게');
    expect(t.s.query).toBeNull();
    expect(t.s.result).toBeNull();
    expect(t.s.state).toBe('idle');
  });

  test('failed find stays quiet and idle', async () => {
    const t = setup();
    await search(t, '"' + '가'.repeat(300)); // BAD_ARGS
    expect(t.fake.findCalls(t.id)).toBe(1);
    expect(t.s.state).toBe('idle');
    expect(t.s.result).toBeNull();
    expect(t.s.countText).toBe('');
  });

  test('want asks matches whose page span touches view', async () => {
    // 한 쪽에 20문단. 0쪽, 3쪽(길잡이 3~4로 늘림), 5쪽, 7쪽, 8쪽에 하나씩.
    const paras = Array.from({ length: 180 }, (_, i) => ([0, 65, 100, 150, 170].includes(i) ? '시험' : '-'));
    const t = setup(paras, {
      backend: (f) =>
        new Proxy(f, {
          get(target, prop) {
            if (prop === 'docFind') {
              return async (docId: string, q: string): Promise<FindResult> => {
                const r = await target.docFind(docId, q);
                return { ...r, matches: r.matches.map((m) => (m.start.para === 65 ? { ...m, lastPage: 4 } : m)) };
              };
            }
            const v = Reflect.get(target, prop, target);
            return typeof v === 'function' ? v.bind(target) : v;
          },
        }) as unknown as Backend,
    });
    await search(t, '"시험');
    t.s.want(5, 6);
    await settle();
    const asked = rectCalls(t.fake).map((c) => (c.args as { ranges: { start: TextPos }[] }).ranges.map((r) => r.start.para));
    expect(asked).toEqual([[65, 100, 150]]);
    expect([...t.s.rects.keys()].sort()).toEqual([1, 2, 3]);
    expect(t.s.rects.get(2)?.[0].page).toBe(5);
    // 이미 아는 곳은 다시 묻지 않는다.
    t.s.want(5, 6);
    await settle();
    expect(rectCalls(t.fake)).toHaveLength(1);
  });

  test('want splits into requests of 64 and skips known and in-flight', async () => {
    const t = setup(['시험'.repeat(100)]);
    await search(t, '"시험');
    expect(t.s.result?.total).toBe(100);
    t.s.want(0, 0);
    t.s.want(0, 0); // 아직 오는 중인 것도 다시 묻지 않는다
    await settle();
    const sizes = rectCalls(t.fake).map((c) => (c.args as { ranges: unknown[] }).ranges.length);
    expect(sizes).toEqual([64, 36]);
    expect(t.s.rects.size).toBe(100);
  });

  test('match without page hint is always wanted', async () => {
    const t = setup(TEN, {
      backend: (f) =>
        new Proxy(f, {
          get(target, prop) {
            if (prop === 'docFind') {
              return async (docId: string, q: string): Promise<FindResult> => {
                const r = await target.docFind(docId, q);
                return { ...r, matches: r.matches.map((m, i) => (i === 3 ? { ...m, page: null, lastPage: null } : m)) };
              };
            }
            const v = Reflect.get(target, prop, target);
            return typeof v === 'function' ? v.bind(target) : v;
          },
        }) as unknown as Backend,
    });
    await search(t, '"시험');
    t.s.want(40, 41);
    await settle();
    expect([...t.s.rects.keys()]).toEqual([3]);
  });

  test('rects of another revision are dropped', async () => {
    const t = setup();
    await search(t, '"시험');
    await t.fake.docEdit(t.id, [{ kind: 'InsertText', at: P(0, 0), text: 'x' }]);
    t.s.want(0, 0);
    await settle();
    expect(rectCalls(t.fake)).toHaveLength(1);
    expect(t.s.rects.size).toBe(0);
    expect(await t.s.rectsFor(0)).toEqual([]);
  });

  test('rectsFor asks only that one when unknown', async () => {
    const t = setup();
    await search(t, '"시험');
    const r = await t.s.rectsFor(4);
    expect(r).toHaveLength(1);
    expect(rectCalls(t.fake)).toHaveLength(1);
    expect((rectCalls(t.fake)[0].args as { ranges: unknown[] }).ranges).toHaveLength(1);
    expect(await t.s.rectsFor(4)).toEqual(r);
    expect(rectCalls(t.fake)).toHaveLength(1);
    expect(await t.s.rectsFor(99)).toEqual([]);
  });

  test('toggle ignores locked and works only in replace mode', async () => {
    const t = setup();
    t.fake.lockParagraph(t.id, 3);
    await search(t, '"시험');
    t.s.toggle(2);
    expect(t.s.excluded.size).toBe(0); // 찾기 방식
    t.s.setInput('"시험" "검사');
    t.s.toggle(3);
    expect(t.s.excluded.size).toBe(0); // 잠긴 곳
    t.s.toggle(2);
    expect([...t.s.excluded]).toEqual([2]);
    t.s.toggle(2);
    expect(t.s.excluded.size).toBe(0);
    t.s.toggle(42);
    expect(t.s.excluded.size).toBe(0);
  });

  test('plan builds reversed ReplaceRange with expect and skips excluded/locked', async () => {
    const t = setup();
    t.fake.lockParagraph(t.id, 1);
    await search(t, '"시험" "검사');
    t.s.toggle(5);
    const rev = t.s.result!.revision;
    const p = await t.s.plan(rev);
    expect(p).toMatchObject({ kind: 'replace', replaced: 8, same: 0, locked: 1, revision: rev });
    if (p.kind !== 'replace') throw new Error('replace');
    expect(p.cmds).toHaveLength(8);
    expect(p.cmds[0]).toMatchObject({ kind: 'ReplaceRange', expect: '시험', text: '검사', start: P(9, 0), end: P(9, 2) });
    const starts = p.cmds.map((c) => (c as Extract<EditCmd, { kind: 'ReplaceRange' }>).start);
    for (let i = 1; i < starts.length; i++) expect(docOrder(starts[i - 1], starts[i])).toBeGreaterThan(0);
    expect(starts.map((x) => x.para)).toEqual([9, 8, 7, 6, 4, 3, 2, 0]);
  });

  test('plan uses the found text as expect', async () => {
    const t = setup(['ABC abc Abc']);
    await search(t, '"abc" "x');
    const p = await t.s.plan(t.s.result!.revision);
    if (p.kind !== 'replace') throw new Error('replace');
    expect(p.cmds.map((c) => (c as Extract<EditCmd, { kind: 'ReplaceRange' }>).expect)).toEqual(['Abc', 'abc', 'ABC']);
  });

  test('plan with only locked matches is empty', async () => {
    const t = setup();
    for (let i = 0; i < 10; i++) t.fake.lockParagraph(t.id, i);
    await search(t, '"시험" "검사');
    const rev = t.s.result!.revision;
    expect(await t.s.plan(rev)).toEqual({ kind: 'nothing', same: 0, locked: 10 });
    expect(t.fake.findCalls(t.id)).toBe(1);
  });

  test('알아듣지 못한 말이 남으면 바꾸지 않고 그 말을 말한다. 찾기는 그대로 한다', async () => {
    const t = setup();
    await search(t, '"시험" 나머지');
    expect([t.s.countText, t.s.whereText]).toEqual(['1 / 10', '알아듣지 못한 말: 나머지']);
    t.s.setInput('"시험" "검사" 온 낱말만 나머지');
    t.timers.advance(FIND_DEBOUNCE_MS);
    await settle();
    expect(await t.s.plan(t.s.result!.revision)).toEqual({ kind: 'unread', rest: '나머지' });
    // 못 찾았을 때도 도움말보다 먼저다.
    await search(t, '"없는 말" 나머지');
    expect(t.s.whereText).toBe('알아듣지 못한 말: 나머지');
  });

  test('replace plan refuses when revision moved and re-finds', async () => {
    const t = setup();
    await search(t, '"시험" "검사');
    const rev = t.s.result!.revision;
    expect(await t.s.plan(rev + 1)).toEqual({ kind: 'stale' });
    await settle();
    expect(t.fake.findCalls(t.id)).toBe(2);
  });

  test('2,000곳이 넘으면 나머지를 이어 받아 모두 한 번에 바꾼다', async () => {
    const t = setup(Array.from({ length: 45 }, () => '시험'.repeat(100)));
    t.fake.lockParagraph(t.id, 44);
    await search(t, '"시험" "시험지');
    expect([t.s.result?.total, t.s.result?.matches.length, t.s.countText]).toEqual([4500, 2000, '1 / 4,500']);
    t.s.toggle(0);
    const p = await t.s.plan(t.s.result!.revision);
    expect(p).toMatchObject({ kind: 'replace', replaced: 4399, locked: 100 });
    if (p.kind !== 'replace') throw new Error('replace');
    expect(new Set(p.cmds.map((c) => JSON.stringify((c as Extract<EditCmd, { kind: 'ReplaceRange' }>).start))).size).toBe(4399);
    expect(p.tally.places).toEqual([{ place: 'body', count: 4399 }]);
    expect(t.fake.calls.filter((c) => c.name === 'doc_find').map((c) => (c.args as { skip?: number }).skip)).toEqual([undefined, 2000, 4000]);
  });

  test('이어 받는 사이 문서나 찾을 말이 바뀌면 바꾸지 않는다', async () => {
    const t = setup(Array.from({ length: 45 }, () => '시험'.repeat(100)));
    await search(t, '"시험" "검사');
    const p = t.s.plan(t.s.result!.revision);
    void t.fake.docEdit(t.id, [{ kind: 'InsertText', at: P(0, 0), text: 'x' }]);
    expect(await p).toEqual({ kind: 'stale' });
    await settle();
    const q = t.s.plan(t.s.result!.revision);
    t.s.setInput('"시험" "검사지');
    expect(await q).toEqual({ kind: 'busy' });
  });

  test('이미 바꿀 말과 같은 곳은 바꾸지 않고 따로 센다', async () => {
    const t = setup(['ai AI Ai AI']);
    await search(t, '"ai" "AI"');
    const p = await t.s.plan(t.s.result!.revision);
    expect(p).toMatchObject({ kind: 'replace', replaced: 2, same: 2, tally: { places: [{ place: 'body', count: 2 }] } });
    await search(t, '"AI" "AI" 대소문자');
    expect(await t.s.plan(t.s.result!.revision)).toEqual({ kind: 'nothing', same: 2, locked: 0 });
  });

  test('clear stops timers and forgets results', async () => {
    const t = setup();
    await search(t, '"시험');
    t.s.want(0, 0);
    await settle();
    t.s.setInput('"문단');
    t.s.clear();
    expect(t.timers.pending).toBe(0);
    t.timers.advance(500);
    await settle();
    expect(t.fake.findCalls(t.id)).toBe(1);
    expect(t.s.query).toBeNull();
    expect(t.s.result).toBeNull();
    expect(t.s.state).toBe('idle');
    expect(t.s.current).toBe(-1);
    expect(t.s.rects.size).toBe(0);
    expect(t.s.excluded.size).toBe(0);
    expect(t.s.live).toBe('');
    expect(t.s.countText).toBe('');
  });
});

describe('본문 밖까지 찾기', () => {
  /** 두 쪽짜리 글에 모든 쪽의 머리말, 그려지지 않는 짝수 꼬리말, 둘째 쪽의 각주를 둔 것. */
  function wide() {
    const t = setup(Array.from({ length: 40 }, (_, i) => (i === 0 || i === 30 ? '시험 글' : '글')));
    t.fake.setMargin(t.id, 'header', { paras: ['시험 머리말'] });
    t.fake.setMargin(t.id, 'footer', { paras: ['시험 꼬리말'], hiddenOn: [0, 1] });
    t.fake.setNotes(t.id, [{ paras: ['# 시험 각주'], mark: { para: 30, offset: 2 } }]);
    return t;
  }

  test('차례 글과 글줄이 자리 이름과 수를 말한다', async () => {
    const t = wide();
    t.s.see(0, 0);
    await search(t, '"시험');
    expect(t.s.result?.matches.map((m) => m.zone)).toEqual([undefined, 'header', 'footer', undefined, 'footnote']);
    expect(t.s.countText).toBe('1 / 5');
    expect(t.s.whereText).toBe('본문 2곳 · 머리말 1곳 · 꼬리말 1곳 · 각주 1곳 · 다른 쪽 2곳 · 안 보이는 1곳');
    t.s.step(1);
    expect([t.s.countText, t.s.live]).toEqual(['2 / 5 · 머리말', '2번째, 머리말, 모두 5곳']);
    t.s.step(1);
    expect(t.s.countText).toBe('3 / 5 · 안 보이는 꼬리말');
    // 보는 쪽이 바뀌면 다른 쪽의 수도 바뀐다.
    t.s.see(0, 1);
    expect(t.s.whereText).not.toContain('다른 쪽');
  });

  test('머리말의 네모는 보이는 쪽의 것을 묻고, 쪽이 바뀌면 다시 묻는다. 안 보이는 것은 묻지 않는다', async () => {
    const t = wide();
    await search(t, '"시험');
    t.s.want(0, 0);
    await settle();
    const asked = () => rectCalls(t.fake).map((c) => c.args as { ranges: unknown[]; pages?: [number, number] }).map((a) => [a.ranges.length, a.pages]);
    // 이웃 쪽까지: 본문 둘과 각주 하나, 머리말 하나.
    expect(asked()).toEqual([[3, undefined], [1, [0, 1]]]);
    expect(t.s.rects.get(1)?.map((r) => r.page)).toEqual([0, 1]);
    t.s.want(0, 0);
    await settle();
    expect(asked()).toHaveLength(2);
    t.s.want(5, 6);
    await settle();
    expect(asked().slice(2)).toEqual([]); // 머리말이 보이는 쪽(0~1)이 아니면 묻지 않는다
    t.s.want(1, 1);
    await settle();
    expect(asked().slice(2)).toEqual([[1, [0, 2]]]);
    expect(await t.s.rectsFor(2)).toEqual([]);
  });

  test('여러 쪽에 걸친 문단 안의 것은 네모를 알면 그 쪽으로 세고, 쪽을 모르는 머리말은 늘 묻는다', async () => {
    const t = wide();
    const find = t.fake.docFind.bind(t.fake);
    t.fake.docFind = async (...a) => {
      const r = await find(...a);
      const matches = r.matches.map((m) => (m.zone === undefined ? { ...m, page: 0, lastPage: 1 } : m.zone === 'header' ? { ...m, page: null, lastPage: null } : m));
      return { ...r, matches };
    };
    t.s.see(0, 0);
    await search(t, '"시험" "실습"');
    // 본문 둘 가운데 하나는 둘째 쪽이다. 각주도 둘째 쪽이다.
    expect(t.s.whereText).toContain('다른 쪽 1곳 이상');
    t.s.want(0, 0);
    await settle();
    expect(t.s.whereText).toMatch(/다른 쪽 2곳 ·/);
    const p = await t.s.plan(t.s.result!.revision);
    expect(p.kind === 'replace' && [p.tally.away, p.tally.unsure]).toEqual([2, 0]);
    t.s.want(7, 8);
    await settle();
    expect(rectCalls(t.fake).at(-1)?.args).toMatchObject({ pages: [6, 9] });
  });

  test('찾는 법을 핵심부에 보내고, 바뀌면 다시 찾는다', async () => {
    const t = setup(['띄 어 쓰기 띄어쓰기', 'AI ai']);
    await search(t, '"띄어쓰기"');
    expect(t.s.result?.total).toBe(1);
    await search(t, '"띄어쓰기" 띄어쓰기 무시');
    expect(t.fake.calls.filter((c) => c.name === 'doc_find').at(-1)?.args).toMatchObject({ query: '띄어쓰기', options: { ignoreSpace: true } });
    expect(t.s.result?.matches.map((m) => m.text)).toEqual(['띄 어 쓰기', '띄어쓰기']);
    expect(t.s.whereText).toBe('띄어쓰기 무시');
    await search(t, '"AI" 대소문자');
    expect(t.s.result?.total).toBe(1);
  });

  test('못 찾으면 띄어쓰기 무시를 알려 준다', async () => {
    const t = setup(['띄 어 쓰기']);
    await search(t, '"띄어쓰기"');
    expect([t.s.countText, t.s.whereText]).toEqual(['없음', NONE_HINT]);
    await search(t, '"없는 말" 띄어쓰기 무시');
    expect(t.s.whereText).toBe('띄어쓰기 무시');
    await search(t, '"없"');
    expect(t.s.whereText).toBe('');
  });

  test('바꾸기 계획은 바꾸는 것만 센다', async () => {
    const t = wide();
    t.s.see(0, 0);
    await search(t, '"시험" "실습"');
    t.s.toggle(0);
    const p = await t.s.plan(t.s.result!.revision);
    if (p.kind !== 'replace') throw new Error('replace');
    expect(p.tally.places.map((x) => [x.place, x.count])).toEqual([['body', 1], ['header', 1], ['footer', 1], ['footnote', 1]]);
    expect([p.tally.away, p.tally.hidden]).toEqual([2, 1]);
    // 문서 차례의 뒤에서부터.
    const starts = p.cmds.map((c) => (c as Extract<EditCmd, { kind: 'ReplaceRange' }>).start);
    for (let i = 1; i < starts.length; i++) expect(docOrder(starts[i - 1], starts[i])).toBeGreaterThan(0);
  });
});

describe('replaceCmds: 묶음 빈칸을 지킨다', () => {
  const found = (text: string): FindMatch => ({ start: P(0, 3), end: P(0, 3 + [...text].length), text, page: 0, lastPage: 0, locked: false });
  const short = (cmds: EditCmd[]) => cmds.map((c) => (c.kind === 'ReplaceRange' ? [c.start.offset, c.end.offset, c.expect, c.text] : c));

  test('달라진 낱말만 뒤에서부터 바꾼다', () => {
    expect(short(replaceCmds(found('제\u00a01\u00a0조'), '제 2 조'))).toEqual([[5, 6, '1', '2']]);
    expect(short(replaceCmds(found('가\u2007나 다'), '라 나 마'))).toEqual([[7, 8, '다', '마'], [3, 4, '가', '라']]);
  });
  test('보통 빈칸뿐이거나 낱말 수가 다르거나 같은 말이면 통째로 바꾼다', () => {
    for (const [text, to] of [['가 나', '다 나'], ['가\u00a0나', '가나다'], ['가\u00a0나', '가 나'], ['가\u00a0나', '가 나 다']]) {
      expect(short(replaceCmds(found(text), to)), text).toEqual([[3, 3 + [...text].length, text, to]]);
    }
  });
});
