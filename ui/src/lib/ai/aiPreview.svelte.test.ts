import { beforeEach, describe, expect, test } from 'vitest';
import { FakeBackend } from '../backend.fake';
import type { AiReady, TextPos } from '../protocol';
import { AiPreview, FIRST_KEY, MOST_MS, PAUSE_MS, type PreviewAsk } from './aiPreview.svelte';
import { READ_MS } from './aiSession.svelte';
import { AI_ERROR_TEXT } from './aiText';

const at = (para: number, offset = 0): TextPos => ({ section: 0, para, offset, cell: [] });
beforeEach(() => localStorage.clear());

/** 손으로 돌리는 시계와 때맞춤. */
function clock() {
  let now = 1000;
  let seq = 0;
  const jobs = new Map<number, { at: number; fn: () => void }>();
  const settle = async () => {
    for (let i = 0; i < 12; i++) await Promise.resolve();
  };
  return {
    now: () => now,
    timers: {
      set: (fn: () => void, ms: number) => (jobs.set(++seq, { at: now + ms, fn }), seq),
      clear: (h: unknown) => void jobs.delete(h as number),
    },
    /** 그만큼 지나게 한다. 그사이에 할 일을 차례로 한다. */
    async pass(ms: number) {
      const end = now + ms;
      for (;;) {
        const due = [...jobs].filter(([, j]) => j.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
        if (!due) break;
        jobs.delete(due[0]);
        now = due[1].at;
        due[1].fn();
        await settle();
      }
      now = end;
      await settle();
    },
  };
}

async function setup(paras = ['제출 기한은 3일이다', '장소는 강당이다', '연락처 010-1234-5678']) {
  const backend = new FakeBackend();
  const { docId } = backend.addEditable('a.hwp', paras);
  const c = clock();
  const p = new AiPreview(backend, { now: c.now, timers: c.timers });
  const ask = (prompt: string, more: Partial<PreviewAsk> = {}): PreviewAsk => ({ docId, prompt, revision: 0, from: at(0), ...more });
  const asked = () => backend.calls.filter((x) => x.name === 'ai_prepare');
  /** 적고 멈춰 띠에 다 보이고, 읽을 만큼 지났다. */
  const look = async (prompt: string, more: Partial<PreviewAsk> = {}) => {
    p.want(ask(prompt, more), false);
    await c.pass(PAUSE_MS);
    if (p.painted) p.drawn(p.painted);
    await c.pass(READ_MS);
  };
  /** 누른 때 다시 짠 것. */
  const fresh = async (prompt: string) => (await backend.aiPrepare(docId, prompt, { from: at(0) })) as AiReady;
  return { backend, docId, c, p, ask, asked, look, fresh };
}

describe('치는 동안 추리기', () => {
  test('멈추면 한 번 묻고, 치는 동안에도 가끔 묻는다. 문서도 저장소도 건드리지 않게 묻는다', async () => {
    const s = await setup();
    s.p.want(s.ask('기한을'), false);
    await s.c.pass(PAUSE_MS - 1);
    expect(s.asked()).toHaveLength(0);
    await s.c.pass(1);
    expect(s.asked().map((x) => x.args)).toEqual([{ docId: s.docId, from: at(0), typing: true }]);
    // 같은 것을 또 주어도 다시 묻지 않는다.
    s.p.want(s.ask('기한을'), false);
    await s.c.pass(1000);
    expect(s.asked()).toHaveLength(1);
    // 쉬지 않고 쳐도 `MOST_MS`마다는 묻는다.
    for (let i = 1; i <= 12; i++) {
      s.p.want(s.ask(`기한을 ${'가'.repeat(i)}`), false);
      await s.c.pass(100);
    }
    expect(s.asked().length).toBeGreaterThanOrEqual(3);
    expect(s.asked().length).toBeLessThanOrEqual(4);
    expect(MOST_MS).toBeLessThan(1000);
  });

  test('조합하는 동안에는 묻지 않고, 조합이 끝나면 밀린 것을 곧바로 묻는다', async () => {
    const s = await setup();
    s.p.want(s.ask('기한을'), true);
    await s.c.pass(3000);
    expect(s.asked()).toHaveLength(0);
    s.p.want(s.ask('기한을'), false);
    await s.c.pass(0);
    expect(s.asked()).toHaveLength(1);
    // 이어 치다 조합에 들어간 채 멈췄다: 그 글은 조합이 끝난 뒤에 묻는다.
    s.p.want(s.ask('기한을 바꿔 '), false);
    s.p.want(s.ask('기한을 바꿔 줘'), true);
    await s.c.pass(3000);
    expect(s.asked()).toHaveLength(1);
    s.p.want(s.ask('기한을 바꿔 줘'), false);
    await s.c.pass(0);
    expect(s.asked()).toHaveLength(2);
  });

  test('같은 문단이면 칠은 그대로 두고, 요청 말에서 더 가린 수는 딱지에 새로 적는다', async () => {
    const s = await setup();
    await s.look('연락처를 바꿔 줘');
    const [painted, seen] = [s.p.painted, s.p.seen(s.c.now())];
    expect([s.p.latest?.masked, seen]).toEqual([1, painted?.key]);
    s.p.want(s.ask('연락처를 010-2222-3333으로 바꿔 줘'), false);
    await s.c.pass(PAUSE_MS);
    expect(s.p.latest?.masked).toBe(2);
    expect(s.p.painted).toBe(painted);
    expect(s.p.seen(s.c.now())).toBe(seen);
    s.p.want(null, false);
    expect(s.p.latest).toBeNull();
  });

  test('AI를 끈 문서면 칠하지 않고 껐다고만 적어 둔다. 막대를 떠나거나 다른 문서로 가면 지운다', async () => {
    const s = await setup();
    s.backend.aiOff.add(s.docId);
    await s.look('기한을 바꿔 줘');
    expect([s.p.off, s.p.painted]).toEqual([AI_ERROR_TEXT.AI_OFF, null]);
    s.p.want(null, false);
    expect(s.p.off).toBeNull();
    await s.look('기한을 바꿔 줘');
    s.p.want(s.ask('기한을 바꿔 줘', { docId: 'd9' }), false);
    expect(s.p.off).toBeNull();
    s.backend.aiOff.clear();
    // 기록이 깨져 모두 막았으면 그 까닭을 적는다.
    s.backend.aiOffAll = 'AI_OFF_UNREAD';
    await s.look('기한을 고쳐 줘');
    expect([s.p.off, s.p.painted]).toEqual([AI_ERROR_TEXT.AI_OFF_UNREAD, null]);
    await s.backend.aiDoc(s.docId, false);
    await s.look('기한을 바꿔 줘');
    expect([s.p.off, s.p.painted === null]).toEqual([null, false]);
  });

  test('찾은 문단 묶음과 네모를 들고 있다. 못 찾았거나 거절되면 조용히 거둔다', async () => {
    const s = await setup();
    await s.look('기한을 바꿔 줘');
    expect(s.p.painted?.ready.parts.map((x) => x.at.para)).toEqual([0]);
    expect(s.p.rects).toHaveLength(1);
    expect(s.p.rects[0].length).toBeGreaterThan(0);
    await s.look('없는말을 바꿔 줘');
    expect([s.p.painted, s.p.rects]).toEqual([null, []]);
    await s.look('기한을 바꿔 줘');
    s.backend.prepareRejects.push('AI_NO_KEY');
    await s.look('장소를 바꿔 줘');
    expect(s.p.painted).toBeNull();
  });

  test('예순네 문단을 넘어도 나눠 물어 모두 칠한다. 네모를 못 받아도 띠는 뜬다', async () => {
    const s = await setup(Array.from({ length: 70 }, (_, i) => `기한 ${i}`));
    await s.look('기한을 바꿔 줘');
    expect([s.p.painted?.ready.parts.length, s.p.rects.length, s.p.rects.every((r) => r.length > 0)]).toEqual([70, 70, true]);
    s.backend.docFindRects = () => Promise.reject(new Error('못 받음'));
    await s.look("'기한 6'을 바꿔 줘");
    expect([s.p.painted?.ready.parts.length, s.p.rects.length, s.p.rects.flat()]).toEqual([11, 11, []]);
    expect(s.p.seen(s.c.now())).not.toBeNull();
  });

  test('문서가 바뀌거나 다른 문서로 가면 옛 칠을 그 자리에서 거두고, 늦게 온 답은 버린다', async () => {
    const s = await setup();
    await s.look('기한을 바꿔 줘');
    s.p.want(s.ask('기한을 바꿔 줘', { revision: 1 }), false);
    expect(s.p.painted).toBeNull();
    s.p.want(null, false);
    await s.look('기한을 바꿔 줘');
    s.p.want(s.ask('기한을 바꿔 줘', { docId: 'd2' }), false);
    expect(s.p.painted).toBeNull();
    s.p.want(null, false);
    // 답이 오기 앞서 적은 것을 지웠다.
    let answer!: () => void;
    const held = new Promise<void>((r) => (answer = r));
    const prepare = s.backend.aiPrepare.bind(s.backend);
    s.backend.aiPrepare = async (...a) => (await held, prepare(...a));
    s.p.want(s.ask('기한을 바꿔 줘'), false);
    await s.c.pass(PAUSE_MS);
    s.p.want(null, false);
    answer();
    await s.c.pass(10);
    expect(s.p.painted).toBeNull();
  });

  test('답을 기다리는 동안 뒤를 더 쳐도 그 답을 보인다(쉬지 않고 쳐도 칠이 뜬다)', async () => {
    const s = await setup();
    const prepare = s.backend.aiPrepare.bind(s.backend);
    s.backend.aiPrepare = async (...a) => {
      await new Promise<void>((r) => void s.c.timers.set(r, 150));
      return prepare(...a);
    };
    for (let i = 0; i < 8; i++) {
      s.p.want(s.ask(`기한을 ${'가'.repeat(i)}`), false);
      await s.c.pass(100);
    }
    expect(s.p.painted?.ready.parts.map((x) => x.at.para)).toEqual([0]);
  });

  test('답의 수정 번호가 화면이 아는 것과 다르면 칠하지 않는다', async () => {
    const s = await setup();
    s.backend.onPrepared = (p) => (p.state === 'ready' ? { ...p, revision: 5 } : p);
    await s.look('기한을 바꿔 줘');
    expect(s.p.painted).toBeNull();
  });
});

describe('보여 준 것만 나간다', () => {
  /** 한 번은 카드를 거쳐 보냈다. */
  const known = () => localStorage.setItem(FIRST_KEY, '1');

  test('띠에 다 보이고 읽을 만큼 지난 뒤에 누른 것만 본 것으로 친다', async () => {
    const s = await setup();
    known();
    s.p.want(s.ask('기한을 바꿔 줘'), false);
    await s.c.pass(PAUSE_MS);
    // 묶음은 왔지만 아직 그려지지 않았다.
    await s.c.pass(5000);
    expect(s.p.seen(s.c.now())).toBeNull();
    s.p.drawn(s.p.painted!);
    await s.c.pass(READ_MS - 1);
    expect(s.p.seen(s.c.now())).toBeNull();
    await s.c.pass(1);
    const seen = s.p.seen(s.c.now());
    expect(seen).not.toBeNull();
    expect(s.p.may(s.docId, await s.fresh('기한을 바꿔 줘'), seen, false)).toBe('go');
    // 화면이 멈춘 동안 누른 것은 늦게 온다: 누른 때로 가린다. 믿을 수 없는 때도 본 것으로 치지 않는다.
    expect(s.p.seen(s.c.now() - 100)).toBeNull();
    await s.c.pass(70_000);
    expect(s.p.seen(s.c.now())).not.toBeNull();
    expect(s.p.seen(s.c.now() - 65_000)).toBeNull();
  });

  test('뒤를 더 쳐도 묶음이 그대로면 본 것이고, 묶음이 바뀌면 새로 봐야 한다', async () => {
    const s = await setup();
    known();
    await s.look('기한을 바꿔');
    const painted = s.p.painted;
    s.p.want(s.ask('기한을 바꿔 줘'), false);
    await s.c.pass(PAUSE_MS);
    expect(s.p.painted).toBe(painted);
    expect(s.p.may(s.docId, await s.fresh('기한을 바꿔 줘'), s.p.seen(s.c.now()), false)).toBe('go');
    // 옛 칠이 아직 떠 있는데 다른 곳을 가리키는 말로 고쳐 곧장 보냈다.
    expect(s.p.may(s.docId, await s.fresh('장소를 바꿔 줘'), s.p.seen(s.c.now()), false)).toBe('hold');
    s.p.want(s.ask('장소를 바꿔 줘'), false);
    await s.c.pass(PAUSE_MS);
    expect(s.p.painted).not.toBe(painted);
    // 옛 칠이 그려졌다는 늦은 소식은 새 묶음의 것이 아니다.
    s.p.drawn(painted!);
    await s.c.pass(1000);
    expect(s.p.seen(s.c.now())).toBeNull();
    // 다 보이지 않게 됐으면(창을 줄였다) 다시 재야 한다.
    s.p.drawn(s.p.painted!);
    await s.c.pass(1000);
    expect(s.p.seen(s.c.now())).not.toBeNull();
    s.p.moved();
    expect(s.p.seen(s.c.now())).toBeNull();
  });

  test('같은 자리라도 글이나 가린 곳이 달라졌으면 다른 묶음이다', async () => {
    const s = await setup();
    known();
    await s.look('연락처를 바꿔 줘');
    const seen = s.p.seen(s.c.now());
    const ready = await s.fresh('연락처를 바꿔 줘');
    expect(ready.parts[0].text).toBe('연락처 〔전화1〕');
    expect(s.p.may(s.docId, ready, seen, false)).toBe('go');
    expect(s.p.may(s.docId, { ...ready, parts: [{ ...ready.parts[0], text: '연락처 〔전화1〕 끝' }] }, seen, false)).toBe('hold');
    expect(s.p.may(s.docId, { ...ready, parts: [{ ...ready.parts[0], role: 'label' }] }, seen, false)).toBe('hold');
    expect(s.p.may('d2', ready, seen, false)).toBe('hold');
  });

  test('고른 칸과 잘 보이지 않는 글이 든 고른 글은 띠에 다 보인 뒤에만 곧장 보낸다', async () => {
    const s = await setup();
    await s.look('기한을 바꿔 줘');
    const seen = s.p.seen(s.c.now());
    const ready = await s.fresh('기한을 바꿔 줘');
    const white: AiReady = { ...ready, kind: 'selection', parts: ready.parts.map((x) => ({ ...x, faint: true })) };
    for (const r of [{ ...ready, kind: 'cells' as const }, white]) {
      expect([s.p.may(s.docId, r, null, false), s.p.may(s.docId, r, seen, false), s.p.may(s.docId, r, seen, true)]).toEqual(['hold', 'go', 'hold']);
      expect(s.p.asks(r)).toBeNull();
    }
    // 추린 것은 잘 보이지 않는 글이 들었어도 띠에 보였으면 여느 때와 같다.
    known();
    expect(s.p.may(s.docId, { ...white, kind: 'word' }, seen, false)).toBe('go');
  });

  test('숨은 글자가 든 고른 글은 띠에 다 보인 뒤에만 곧장 보내고, 부탁하는 말에 들었으면 카드로 보인다', async () => {
    const s = await setup();
    await s.look('기한을 바꿔 줘');
    const seen = s.p.seen(s.c.now());
    const ready = await s.fresh('기한을 바꿔 줘');
    const text = `기한\u200b은 ${ready.parts[0].text}`;
    const veil: AiReady = { ...ready, kind: 'selection', selection: text, parts: [{ ...ready.parts[0], text }] };
    expect(s.p.may(s.docId, veil, null, false)).toBe('hold');
    expect(s.p.may(s.docId, { ...veil, selection: '기한', parts: [{ ...ready.parts[0], text: '기한' }] }, null, false)).toBe('go');
    // 막대의 입력칸은 숨은 글자를 보이지 않는다.
    known();
    expect(s.p.may(s.docId, ready, seen, false)).toBe('go');
    expect(s.p.may(s.docId, { ...ready, request: '기한을\u{e0053} 바꿔 줘' }, seen, false)).toBe('hold');
  });

  test('고른 글에 앱이 덧붙인 앞뒤 문단은 띠에 다 보인 뒤에만 나간다. 아니면 빼고 다시 짠다', async () => {
    const s = await setup();
    // 둘째 문단을 통째로 골랐다.
    const ask = { docId: s.docId, prompt: '더 짧게', revision: 0, from: at(1), to: { ...at(1), offset: [...'장소는 강당이다'].length } };
    s.p.want(ask, false);
    await s.c.pass(PAUSE_MS);
    const ready = s.p.latest!;
    expect([ready.kind, ready.parts.map((x) => x.role)]).toEqual(['selection', ['around', 'target', 'around']]);
    const may = (r: AiReady, look = false) => s.p.may(s.docId, r, s.p.seen(s.c.now()), look);
    // 띠에 다 들지 않으면 `drawn`이 불리지 않는다. 막 그려진 때도 본 것이 아니다.
    await s.c.pass(READ_MS * 3);
    expect(may(ready)).toBe('bare');
    s.p.drawn(s.p.painted!);
    await s.c.pass(READ_MS - 1);
    expect(may(ready)).toBe('bare');
    await s.c.pass(1);
    expect([may(ready), may(ready, true)]).toEqual(['go', 'hold']);
    // 본 뒤에 앞 문단이 바뀌었으면 그것은 보지 않은 글이다.
    expect(may({ ...ready, parts: ready.parts.map((x, i) => (i === 0 ? { ...x, text: '바뀐 글' } : x)) })).toBe('bare');
    // 뺄 글이 없으면 뺀다고 하지 않는다: 문단 사이에 둔 빈 줄도 앞뒤 문단으로 온다.
    const blank = (...which: number[]) => ({ ...ready, parts: ready.parts.map((x, i) => (which.includes(i) ? { ...x, text: ' ', chars: 1 } : x)) });
    expect([may(blank(0, 2)), may(blank(0)), may(blank(2))]).toEqual(['go', 'bare', 'bare']);
    // 뺀 묶음은 고른 문단뿐이라 곧장 나간다.
    const alone = { ...ready, parts: ready.parts.filter((x) => x.role === 'target') };
    expect(may(alone)).toBe('go');
    // 두 글자만 골랐으면 그 문단의 나머지는 고른 글이 아니다: 띠에 다 보았을 때만 간다.
    const few = [...ready.selection].slice(0, 2).join('');
    expect([may({ ...ready, selection: few }), may({ ...alone, selection: few }), may({ ...blank(0, 2), selection: few })]).toEqual(['go', 'hold', 'hold']);
  });

  test('카드가 떠 있는 동안에는 띠에서 본 것이 없다', async () => {
    const s = await setup();
    known();
    await s.look('기한을 바꿔 줘');
    s.p.open(s.docId, '기한을 바꿔 줘', await s.fresh('기한을 바꿔 줘'));
    s.p.drawn(s.p.card!);
    await s.c.pass(READ_MS);
    expect([s.p.read(s.c.now()), s.p.seen(s.c.now())]).toEqual([true, null]);
    // 닫으면 띠를 다시 읽어야 한다.
    s.p.close();
    expect(s.p.seen(s.c.now())).toBeNull();
    s.p.drawn(s.p.painted!);
    await s.c.pass(READ_MS);
    expect(s.p.seen(s.c.now())).not.toBeNull();
  });

  test('처음 한 번, 많은 양, 보자고 한 것은 늘 카드다. 고른 문단은 지금처럼 곧장 보낸다', async () => {
    const s = await setup();
    await s.look('기한을 바꿔 줘');
    const seen = s.p.seen(s.c.now());
    const ready = await s.fresh('기한을 바꿔 줘');
    expect(s.p.may(s.docId, ready, seen, false)).toBe('hold');
    const chosen: AiReady = { ...ready, kind: 'selection', selection: ready.parts.map((x) => x.text).join('\n') };
    expect(s.p.may(s.docId, chosen, null, false)).toBe('go');
    expect(s.p.may(s.docId, chosen, seen, true)).toBe('hold');
    // 고른 글을 보낸 것은 고르지 않은 것을 본 것으로 치지 않는다.
    s.p.open(s.docId, '기한을 바꿔 줘', chosen);
    s.p.sent();
    expect(s.p.may(s.docId, ready, seen, false)).toBe('hold');
    s.p.open(s.docId, '기한을 바꿔 줘', ready);
    expect(s.p.card?.why).toBe('first');
    s.p.sent();
    expect(s.p.card).toBeNull();
    expect(s.p.may(s.docId, ready, seen, false)).toBe('go');
    expect(s.p.may(s.docId, { ...ready, confirm: true }, seen, false)).toBe('hold');
    expect(s.p.may(s.docId, ready, seen, true)).toBe('hold');
    // 다시 켜도 기억한다. 기억하지 못하는 곳이면 늘 카드다.
    const next = new AiPreview(s.backend, { now: s.c.now, timers: s.c.timers });
    expect(next.may(s.docId, ready, seen, false)).toBe('go');
    localStorage.clear();
    expect(new AiPreview(s.backend, { now: s.c.now, timers: s.c.timers }).may(s.docId, ready, seen, false)).toBe('hold');
  });
});

describe('보내는 내용 카드', () => {
  test('그려지고 읽을 만큼 지난 뒤의 Enter만 듣는다', async () => {
    const s = await setup();
    s.p.open(s.docId, '기한을 바꿔 줘', await s.fresh('기한을 바꿔 줘'));
    await s.c.pass(5000);
    expect(s.p.read(s.c.now())).toBe(false);
    s.p.drawn(s.p.card!);
    await s.c.pass(READ_MS - 1);
    expect(s.p.read(s.c.now())).toBe(false);
    await s.c.pass(1);
    expect(s.p.read(s.c.now())).toBe(true);
    // 창이 뒤에 있다 앞에 왔으면 그때부터 다시 잰다.
    s.p.front();
    expect(s.p.read(s.c.now())).toBe(false);
  });

  test('화면이 멈춘 동안 누른 Enter는 버리고, 다시 누르면 듣는다', async () => {
    const s = await setup();
    s.p.open(s.docId, '기한을 바꿔 줘', await s.fresh('기한을 바꿔 줘'));
    s.p.drawn(s.p.card!);
    await s.c.pass(2000);
    expect(s.p.read(s.c.now() - 1900)).toBe(false);
    // 늘 묵은 때를 싣는 입력기에서도 다시 읽을 만큼 지나면 듣는다.
    await s.c.pass(READ_MS);
    expect(s.p.read(s.c.now() - 1900)).toBe(true);
  });

  test('막대 글이 바뀌거나 다른 문서로 가면 닫힌다', async () => {
    const s = await setup();
    const ready = await s.fresh('기한을 바꿔 줘');
    s.p.open(s.docId, '기한을 바꿔 줘', ready);
    s.p.typed(s.docId, '기한을 바꿔 줘');
    expect(s.p.card).not.toBeNull();
    s.p.typed(s.docId, '기한을 바꿔 줘요');
    expect(s.p.card).toBeNull();
    s.p.open(s.docId, '기한을 바꿔 줘', ready);
    s.p.typed('d2', '기한을 바꿔 줘');
    expect(s.p.card).toBeNull();
  });

  test('카드에 보인 것과 글자까지 같을 때만 그대로 보낸다. 다르면 새것을 보이고 다시 읽게 한다', async () => {
    const s = await setup();
    const ready = await s.fresh('기한을 바꿔 줘');
    s.p.open(s.docId, '기한을 바꿔 줘', ready);
    s.p.drawn(s.p.card!);
    await s.c.pass(READ_MS);
    const same = await s.fresh('기한을 바꿔 줘');
    expect(same.prepId).not.toBe(ready.prepId);
    expect(s.p.shows(same)).toBe(true);
    for (const other of [
      { ...same, request: '기한을 바꿔 줘요' },
      { ...same, selection: '기한' },
      { ...same, parts: [...same.parts, ...same.parts] },
      { ...same, parts: [{ ...same.parts[0], text: '다른 글' }] },
    ]) {
      expect(s.p.shows(other)).toBe(false);
    }
    s.p.open(s.docId, '기한을 바꿔 줘', { ...same, parts: [{ ...same.parts[0], text: '다른 글' }] });
    expect(s.p.read(s.c.now())).toBe(false);
  });

  test('카드가 떠 있는 동안에는 새로 추리지 않는다(들고 있는 것이 밀려나지 않게)', async () => {
    const s = await setup();
    s.p.open(s.docId, '기한을 바꿔 줘', await s.fresh('기한을 바꿔 줘'));
    const n = s.asked().length;
    s.p.want(s.ask('기한을 바꿔 줘'), false);
    await s.c.pass(3000);
    expect(s.asked()).toHaveLength(n);
    // 카드에 보인 것은 종이에도 칠한다.
    expect(s.p.painted?.ready.parts.map((x) => x.at.para)).toEqual([0]);
  });
});
