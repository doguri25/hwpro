// 녹음 듣기(두 번째 바퀴 H1): 이어 틀기 차례, 늦은 답 버리기, 멈추는 다섯 경우, 지금 줄 셈. `AudioContext`는 가짜다.
import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { RecAudio } from '../protocol';
import FeatureLayer from '../features/FeatureLayer.svelte';
import RecordPanel from './RecordPanel.svelte';
import SummaryCard from './SummaryCard.svelte';
import { CHUNK_MS, PLAY_LEAD_MS, RecPlayer, lineAt, playFrom, type PlayerBuffer, type PlayerContext, type PlayerSource } from './player.svelte';
import { RecSession, type ConsentStore } from './recSession.svelte';
import { SummarySession } from './summarySession.svelte';
import { decodeWav, encodeWav } from './wavPcm';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function settle(): Promise<void> {
  for (let i = 0; i < 12; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

// ---- 가짜 소리 장치 ----
class FakeSource implements PlayerSource {
  buffer: PlayerBuffer | null = null;
  startedAt: number | null = null;
  stopped = false;
  connect() {}
  start(when = 0) {
    this.startedAt = when;
  }
  stop() {
    this.stopped = true;
  }
}
class FakeCtx implements PlayerContext {
  currentTime = 0;
  destination = {};
  resumes = 0;
  suspends = 0;
  sources: FakeSource[] = [];
  resumeFails = false;
  async resume() {
    this.resumes++;
    if (this.resumeFails) throw new Error('장치 없음');
  }
  async suspend() {
    this.suspends++;
  }
  createBuffer(_ch: number, length: number, rate: number): PlayerBuffer {
    const data = new Float32Array(length);
    return { duration: length / rate, getChannelData: () => data };
  }
  createBufferSource() {
    const s = new FakeSource();
    this.sources.push(s);
    return s;
  }
}

/** 손으로 푸는 `recAudio`. */
function lazyBackend(total = 60_000) {
  const asked: { recId: string; fromMs: number; ms: number; ok: (r: RecAudio) => void; no: (e: unknown) => void }[] = [];
  const audio = {
    recAudio(recId: string, fromMs: number, ms: number) {
      return new Promise<RecAudio>((ok, no) => asked.push({ recId, fromMs, ms, ok, no }));
    },
  };
  /** 서버가 하듯 `fromMs`부터 `ms`(끝에서 자름)만큼의 조각. */
  const answer = (i: number): RecAudio => {
    const a = asked[i];
    const got = Math.max(0, Math.min(a.ms, total - a.fromMs));
    return { wav: encodeWav(new Int16Array(got * 16)), fromMs: a.fromMs, ms: got, totalMs: total };
  };
  return { audio, asked, answer, reply: (i: number) => asked[i].ok(answer(i)) };
}

function setup(over: { blocked?: () => boolean; total?: number; ctx?: FakeCtx | (() => never) } = {}) {
  const ctx = over.ctx instanceof FakeCtx ? over.ctx : new FakeCtx();
  const lb = lazyBackend(over.total);
  const said: string[] = [];
  const makeContext = typeof over.ctx === 'function' ? over.ctx : () => ctx;
  const player = new RecPlayer(lb.audio, (m) => void said.push(m), { makeContext, blocked: over.blocked, tickMs: 100 });
  cleanup.push(() => player.dispose());
  /** 소리 시계를 `s`초만큼 나아가게 하고 점검 시계를 돌린다. */
  const advance = async (s: number) => {
    const steps = Math.round(s * 10);
    for (let i = 0; i < steps; i++) {
      ctx.currentTime += 0.1;
      player['tick']();
      await Promise.resolve();
    }
  };
  return { ctx, player, said, advance, ...lb };
}

describe('lineAt·playFrom', () => {
  const lines = [{ startMs: 0 }, { startMs: 5000 }, { startMs: 10_000 }];
  test('지금 줄: 시작이 자리+0.3초보다 늦지 않은 마지막 줄', () => {
    expect(lineAt([], 0)).toBe(-1);
    expect(lineAt(lines, 0)).toBe(0);
    expect(lineAt(lines, 4600)).toBe(0);
    expect(lineAt(lines, 4700)).toBe(1); // 5000 - 300
    expect(lineAt(lines, 9_699)).toBe(1);
    expect(lineAt(lines, 9_700)).toBe(2);
    expect(lineAt(lines, 999_999)).toBe(2);
    expect(lineAt([{ startMs: 9000 }], 0)).toBe(-1);
  });
  test('누른 줄에서 0.3초 앞부터 틀고, 앞이 없으면 0부터. 줄 시작과의 차이는 1초 안', () => {
    expect(playFrom(5000)).toBe(4700);
    expect(playFrom(100)).toBe(0);
    expect(PLAY_LEAD_MS).toBeLessThan(1000);
    // 틀기 시작한 자리가 곧 그 줄이다.
    for (const l of lines) expect(lineAt(lines, playFrom(l.startMs))).toBe(lines.indexOf(l));
  });
});

describe('wavPcm', () => {
  test('만들고 풀면 같은 표본이고, 머리만 있는 WAV는 표본이 없다', () => {
    const pcm = decodeWav(encodeWav([0, 16384, -16384, 32767, -32768]));
    expect(pcm.sampleRate).toBe(16_000);
    expect([...pcm.samples]).toEqual([0, 0.5, -0.5, 32767 / 32768, -1]);
    expect(decodeWav(encodeWav([])).samples.length).toBe(0);
  });
  test('WAV가 아니거나 모양이 다르면 던진다', () => {
    expect(() => decodeWav(btoa('hello world, not a wav'))).toThrow();
    const stereo = atob(encodeWav([1, 2]));
    const bad = stereo.slice(0, 22) + '\u0002' + stereo.slice(23); // 두 채널
    expect(() => decodeWav(btoa(bad))).toThrow();
  });
});

describe('RecPlayer 이어 틀기', () => {
  test('20초 조각을 5초 전에 받아 앞 조각이 끝나는 때에 잇는다. 끝나면 스스로 멈춘다', async () => {
    const s = setup({ total: 50_000 });
    const p = s.player.play('r-1', 3000);
    expect(s.asked).toHaveLength(1);
    expect(s.asked[0]).toMatchObject({ recId: 'r-1', fromMs: 3000, ms: CHUNK_MS });
    s.reply(0);
    expect(await p).toBe(true);
    expect(s.ctx.sources).toHaveLength(1);
    const first = s.ctx.sources[0].startedAt!;
    expect(first).toBeCloseTo(0.05, 5);
    expect(s.player.playing).toEqual({ recId: 'r-1', ms: 3000 });
    // 14.9초 지났을 때(앞 조각 끝까지 5.15초)는 아직 다음 조각을 받지 않는다.
    await s.advance(14.9);
    expect(s.asked).toHaveLength(1);
    // 15.05초: 끝나기 5초 전. 다음 조각(23000부터)을 받는다.
    await s.advance(0.2);
    expect(s.asked).toHaveLength(2);
    expect(s.asked[1]).toMatchObject({ fromMs: 23_000, ms: CHUNK_MS });
    s.reply(1);
    await settle();
    expect(s.ctx.sources).toHaveLength(2);
    // 끊김 없이: 둘째 소리는 첫 소리가 끝나는 때(첫 시작 + 20초)에 시작한다.
    expect(s.ctx.sources[1].startedAt).toBe(first + 20);
    expect(s.player.playing?.recId).toBe('r-1');
    // 자리는 소리 시계를 따른다: 첫 시작 뒤 15.1초 → 3000 + 15100 근처.
    expect(Math.abs(s.player.playing!.ms - (3000 + 15_050))).toBeLessThan(250);
    // 둘째 조각이 끝나기 5초 전: 셋째(43000부터, 파일 끝까지 7초)를 받는다.
    await s.advance(20);
    expect(s.asked).toHaveLength(3);
    expect(s.asked[2].fromMs).toBe(43_000);
    s.reply(2);
    await settle();
    expect(s.ctx.sources[2].startedAt).toBe(first + 40);
    // 파일 끝(셋째가 끝까지 짧다): 더 받지 않고, 다 들리면 스스로 멈춘다.
    await s.advance(11.8); // 셋째 소리(40.05~47.05초)가 아직 나오는 중
    expect(s.asked).toHaveLength(3);
    expect(s.player.playing).not.toBeNull();
    await s.advance(0.3);
    expect(s.player.playing).toBeNull();
  });

  test('오래 들어도 끝난 소리 조각을 쥐고 있지 않는다', async () => {
    const s = setup({ total: 600_000 });
    void s.player.play('r1', 0);
    await settle();
    for (let i = 0; i < 12; i++) {
      s.reply(i);
      await settle();
      expect(s.player['run']!.sources.length).toBeLessThanOrEqual(2);
      await s.advance(i === 0 ? 15.2 : 20);
      await settle();
    }
    expect(s.ctx.sources.length).toBeGreaterThanOrEqual(12);
    expect(s.player.playing!.ms).toBeGreaterThan(200_000);
  }, 30_000); // 4분어치를 100ms씩 흘리므로 기계가 바쁘면 5초를 넘긴다

  test('받기가 늦어 앞 소리가 이미 끝났으면 바로 이어 시작하고 자리를 새로 잡는다', async () => {
    const s = setup({ total: 60_000 });
    const p = s.player.play('r-1', 0);
    s.reply(0);
    await p;
    await s.advance(15.1);
    expect(s.asked).toHaveLength(2);
    await s.advance(7); // 다음 조각이 안 와서 앞 소리가 끝났다(20.05초를 지났다)
    s.reply(1);
    await settle();
    const late = s.ctx.sources[1].startedAt!;
    expect(late).toBeGreaterThan(s.ctx.currentTime - 0.001);
    await s.advance(1);
    // 둘째 조각의 자리(20000)에서 1초쯤 지난 값.
    expect(Math.abs(s.player.playing!.ms - 21_000)).toBeLessThan(250);
  });

  test('줄을 연달아 누르면 앞 소리를 멈추고 앞 요청의 늦은 답은 버린다', async () => {
    const s = setup();
    const a = s.player.play('r-1', 1000);
    const b = s.player.play('r-1', 30_000); // 첫 답이 오기 전에 다른 줄
    expect(s.asked.map((x) => x.fromMs)).toEqual([1000, 30_000]);
    s.reply(1);
    expect(await b).toBe(true);
    s.reply(0); // 늦은 답
    expect(await a).toBe(false);
    await settle();
    expect(s.ctx.sources).toHaveLength(1);
    expect(s.player.playing).toEqual({ recId: 'r-1', ms: 30_000 });
    // 소리가 나는 중에 다른 줄: 앞 소리는 멈추고 새 소리만 남는다.
    const c = s.player.play('r-1', 50_000);
    expect(s.ctx.sources[0].stopped).toBe(true);
    s.reply(2);
    await c;
    expect(s.ctx.sources).toHaveLength(2);
    expect(s.player.playing?.ms).toBe(50_000);
    // 앞 소리가 날려 둔 다음 조각 요청의 답도 버린다.
    const d = setup({ total: 60_000 });
    const p = d.player.play('r-2', 0);
    d.reply(0);
    await p;
    await d.advance(15.1);
    expect(d.asked).toHaveLength(2);
    d.player.stop();
    d.reply(1);
    await settle();
    expect(d.ctx.sources).toHaveLength(1);
    expect(d.player.playing).toBeNull();
  });

  test('녹음 중에는 틀지 않는다', async () => {
    let recording = true;
    const s = setup({ blocked: () => recording });
    expect(await s.player.play('r-1', 0)).toBe(false);
    expect(s.asked).toHaveLength(0);
    expect(s.player.playing).toBeNull();
    recording = false;
    void s.player.play('r-1', 0);
    expect(s.asked).toHaveLength(1);
  });

  test('stop은 소리를 멈추고 자리를 비운다. 틀지 않을 때 불러도 안전하다', async () => {
    const s = setup();
    s.player.stop();
    const p = s.player.play('r-1', 0);
    s.reply(0);
    await p;
    s.player.stop();
    expect(s.ctx.sources[0].stopped).toBe(true);
    expect(s.player.playing).toBeNull();
    expect(s.ctx.suspends).toBeGreaterThan(0);
  });

  test('끝을 넘은 자리는 빈 조각이라 바로 멈추고, 알리지 않는다', async () => {
    const s = setup({ total: 5000 });
    const p = s.player.play('r-1', 9000);
    s.reply(0);
    expect(await p).toBe(false);
    expect(s.player.playing).toBeNull();
    expect(s.said).toEqual([]);
  });
});

describe('RecPlayer 소리를 틀지 못할 때', () => {
  test('소리 장치를 만들 수 없으면 한 줄로 알린다', async () => {
    const s = setup({
      ctx: () => {
        throw new Error('NotSupported');
      },
    });
    expect(await s.player.play('r-1', 0)).toBe(false);
    expect(s.said).toEqual(['소리를 틀지 못했습니다.']);
    expect(s.asked).toHaveLength(0);
    expect(s.player.playing).toBeNull();
  });

  test('장치를 풀지 못하거나 첫 조각을 못 받으면 알리고 멈춘다', async () => {
    const ctx = new FakeCtx();
    ctx.resumeFails = true;
    const a = setup({ ctx });
    const pa = a.player.play('r-1', 0);
    a.reply(0);
    expect(await pa).toBe(false);
    expect(a.said).toEqual(['소리를 틀지 못했습니다.']);
    expect(a.player.playing).toBeNull();

    const b = setup();
    const pb = b.player.play('r-1', 0);
    b.asked[0].no(new Error('NOT_FOUND'));
    expect(await pb).toBe(false);
    expect(b.said).toEqual(['소리를 틀지 못했습니다.']);
    expect(b.player.playing).toBeNull();

    const c = setup();
    const pc = c.player.play('r-1', 0);
    c.asked[0].ok({ wav: btoa('not a wav at all'), fromMs: 0, ms: 100, totalMs: 100 });
    expect(await pc).toBe(false);
    expect(c.said).toEqual(['소리를 틀지 못했습니다.']);
  });

  test('다음 조각만 못 받으면 한 번만 알리고 이어 둔 소리는 끝까지 낸 뒤 멈춘다', async () => {
    const s = setup({ total: 60_000 });
    const p = s.player.play('r-1', 0);
    s.reply(0);
    await p;
    await s.advance(15.1);
    s.asked[1].no(new Error('REC_BUSY'));
    await settle();
    expect(s.said).toEqual(['소리를 틀지 못했습니다.']);
    expect(s.player.playing).not.toBeNull();
    await s.advance(6);
    expect(s.player.playing).toBeNull();
    expect(s.asked).toHaveLength(2);
    expect(s.said).toHaveLength(1);
  });
});

// ---- 화면 ----
function consent(seen = true): ConsentStore {
  return { seen: () => seen, markSeen() {} };
}

/** 가짜 백엔드로 녹음을 하나 만들어 멈춘 상태(줄 셋)로 둔다. */
async function recorded() {
  const backend = new FakeBackend();
  const doc = backend.addEditable('회의.hwp', ['가나다']);
  let now = 1_000;
  backend.recClock = () => now;
  const said: string[] = [];
  const rec = new RecSession(backend, (m) => void said.push(m), { pollMs: 1_000_000, consent: consent() });
  cleanup.push(() => rec.dispose());
  await rec.start(doc.docId);
  backend.pushRecLine({ startMs: 0, endMs: 5000, text: '첫째 줄' });
  backend.pushRecLine({ startMs: 5000, endMs: 10_000, text: '둘째 줄' });
  backend.pushRecLine({ startMs: 10_000, endMs: 14_000, text: '셋째 줄' });
  now += 14_000;
  await rec.poll();
  await rec.stop();
  const recId = rec.info!.recId;
  const lb = lazyBackend(14_000);
  const ctx = new FakeCtx();
  const player = new RecPlayer(lb.audio, (m) => void said.push(m), { makeContext: () => ctx, blocked: () => rec.recording || rec.state === 'starting', tickMs: 100 });
  cleanup.push(() => player.dispose());
  return { backend, doc, rec, recId, said, player, ctx, ...lb, setNow: (n: number) => (now = n) };
}

describe('RecordPanel 줄 누르기', () => {
  async function panel() {
    const r = await recorded();
    const target = document.createElement('div');
    document.body.append(target);
    const comp = mount(RecordPanel, { target, props: { session: r.rec, player: r.player } });
    let alive = true;
    const close = () => {
      if (alive) void unmount(comp);
      alive = false;
    };
    cleanup.push(close);
    await settle();
    const lines = () => [...target.querySelectorAll<HTMLButtonElement>('button.line')];
    return { ...r, target, lines, close };
  }

  test('줄은 단추이고, 누르면 그 줄 시작 0.3초 앞부터 틀며 그 줄이 밝아지고 aria-current를 받는다', async () => {
    const t = await panel();
    expect(t.lines()).toHaveLength(3);
    expect(t.lines().every((b) => !b.disabled)).toBe(true);
    t.lines()[1].click();
    expect(t.asked.at(-1)).toMatchObject({ recId: t.recId, fromMs: 4700 });
    t.reply(0);
    await settle();
    expect(t.player.playing).toEqual({ recId: t.recId, ms: 4700 });
    expect(t.lines().map((b) => b.getAttribute('aria-current'))).toEqual([null, 'true', null]);
    expect(t.lines().map((b) => b.classList.contains('now'))).toEqual([false, true, false]);
    // 소리가 흘러 셋째 줄에 닿으면 밝은 줄이 옮겨 간다(조각은 끝에서 잘려 4.7~14초).
    t.ctx.currentTime = 0.05 + 5.4;
    t.player['tick']();
    await settle();
    expect(t.lines().map((b) => b.getAttribute('aria-current'))).toEqual([null, null, 'true']);
  });

  test('나오는 줄을 다시 누르면 멈춘다. 다른 줄을 누르면 그 줄로 옮겨 튼다', async () => {
    const t = await panel();
    t.lines()[0].click();
    t.reply(0);
    await settle();
    expect(t.lines()[0].getAttribute('aria-current')).toBe('true');
    t.lines()[2].click();
    expect(t.asked.at(-1)!.fromMs).toBe(9700);
    t.reply(1);
    await settle();
    expect(t.lines()[2].getAttribute('aria-current')).toBe('true');
    expect(t.ctx.sources[0].stopped).toBe(true);
    t.lines()[2].click();
    await settle();
    expect(t.player.playing).toBeNull();
    expect(t.lines().every((b) => b.getAttribute('aria-current') === null)).toBe(true);
  });

  test('Esc는 나오는 소리만 멈추고 패널은 그대로다. 한 번 더 누르면 패널이 닫힌다', async () => {
    const t = await panel();
    t.lines()[1].click();
    t.reply(0);
    await settle();
    const section = t.target.querySelector('section') as HTMLElement;
    section.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await settle();
    expect(t.player.playing).toBeNull();
    expect(t.rec.open).toBe(true);
    section.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    expect(t.rec.open).toBe(false);
  });

  test('패널이 사라지면 소리도 멈춘다', async () => {
    const t = await panel();
    t.lines()[0].click();
    t.reply(0);
    await settle();
    expect(t.player.playing).not.toBeNull();
    t.close();
    expect(t.player.playing).toBeNull();
    expect(t.ctx.sources[0].stopped).toBe(true);
  });

  test('녹음 중에는 줄을 누를 수 없고(흐리게, 까닭은 title) 틀어지지도 않는다', async () => {
    const t = await panel();
    t.lines()[0].click();
    t.reply(0);
    await settle();
    // 다시 녹음: 패널의 줄은 새 녹음의 것이 되고 단추는 막힌다.
    await t.rec.start(t.doc.docId);
    t.backend.pushRecLine({ startMs: 0, endMs: 1000, text: '새 줄' });
    await t.rec.poll();
    await settle();
    expect(t.lines()).toHaveLength(1);
    expect(t.lines().every((b) => b.disabled)).toBe(true);
    expect(t.lines()[0].title).toBe('녹음 중에는 들을 수 없습니다. 멈춘 뒤에 눌러 주세요.');
    expect(await t.player.play(t.recId, 0)).toBe(false);
  });

  test('받아 적은 줄에 소리가 없는 plain 패널(player 없음)은 예전처럼 글이다', async () => {
    const r = await recorded();
    const target = document.createElement('div');
    document.body.append(target);
    const comp = mount(RecordPanel, { target, props: { session: r.rec } });
    cleanup.push(() => void unmount(comp));
    await settle();
    expect(target.querySelectorAll('p.line')).toHaveLength(3);
    expect(target.querySelectorAll('button.line')).toHaveLength(0);
  });
});

describe('FeatureLayer: 멈추는 경우와 요약 근거', () => {
  async function layer() {
    const r = await recorded();
    const summary = new SummarySession(r.backend, (m) => void r.said.push(m), { consent: { seen: () => true, markSeen() {} } });
    const target = document.createElement('div');
    document.body.append(target);
    const props = $state<{ rec: RecSession; summary: SummarySession; player: RecPlayer; activeDocId: string | null }>({
      rec: r.rec,
      summary,
      player: r.player,
      activeDocId: r.doc.docId,
    });
    const comp = mount(FeatureLayer, { target, props });
    cleanup.push(() => void unmount(comp));
    await settle();
    return { ...r, summary, target, props, lines: () => [...target.querySelectorAll<HTMLButtonElement>('button.line')] };
  }

  test('탭을 옮기면 멈추고, 녹음을 시작하면 멈춘다', async () => {
    const l = await layer();
    l.lines()[0].click();
    l.reply(0);
    await settle();
    expect(l.player.playing).not.toBeNull();
    l.props.activeDocId = 'other-tab';
    await settle();
    expect(l.player.playing).toBeNull();

    l.lines()[1].click();
    l.reply(1);
    await settle();
    expect(l.player.playing).not.toBeNull();
    void l.rec.start(l.doc.docId);
    await settle();
    expect(l.player.playing).toBeNull();
  });

  test('요약 카드의 근거 시각을 누르면 같은 길로 틀고, 받아 적은 줄이 보이면 그 줄로 옮겨 간다', async () => {
    const l = await layer();
    // 요약 카드를 연다(근거: 첫째·둘째 줄).
    l.backend.summaryRejects = [];
    await l.summary.run(l.recId);
    await settle();
    expect(l.summary.phase).toBe('shown');
    const chips = [...l.target.querySelectorAll<HTMLButtonElement>('button.src')];
    expect(chips.length).toBeGreaterThan(0);
    chips[0].click();
    expect(l.asked.at(-1)).toMatchObject({ recId: l.recId, fromMs: 0 });
    l.reply(l.asked.length - 1);
    await settle();
    expect(l.player.playing?.recId).toBe(l.recId);
    expect(l.target.querySelector('button.line.now, button.line.lit')).not.toBeNull();
    // 카드에서 Esc: 소리만 멈춘다. 카드는 남는다.
    (l.target.querySelector('[data-testid="summary-card"]') as HTMLElement).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await settle();
    expect(l.player.playing).toBeNull();
    expect(l.summary.open).toBe(true);
  });
});

describe('SummaryCard 근거 시각', () => {
  test('player가 있으면 패널에 없는 줄의 시각도 단추이고 틀기만 한다. 녹음 중에는 막힌다', async () => {
    const backend = new FakeBackend();
    const said: string[] = [];
    const summary = new SummarySession(backend, (m) => void said.push(m), { consent: { seen: () => true, markSeen() {} } });
    const lb = lazyBackend(600_000);
    const ctx = new FakeCtx();
    const player = new RecPlayer(lb.audio, () => {}, { makeContext: () => ctx });
    cleanup.push(() => player.dispose());
    backend.audioRejects = [];
    // 요약 응답을 가짜로 주입한다.
    const resp = {
      recId: 'r-9',
      summary: '요약',
      decisions: [{ text: '결정', sources: [{ line: 7, startMs: 192_000 }], grounded: true }],
      todos: [],
    };
    backend.aiSummarize = async () => resp;
    await summary.run('r-9');
    const jumped: number[] = [];
    const target = document.createElement('div');
    document.body.append(target);
    const props = $state({ session: summary, lineCount: 0, onjump: (n: number) => void jumped.push(n), player, recBusy: false });
    const comp = mount(SummaryCard, { target, props });
    cleanup.push(() => void unmount(comp));
    await settle();
    const chip = target.querySelector('button.src') as HTMLButtonElement;
    expect(chip.getAttribute('aria-label')).toBe('03:12부터 듣기');
    chip.click();
    expect(lb.asked[0]).toMatchObject({ recId: 'r-9', fromMs: 191_700 });
    expect(jumped).toEqual([]);
    props.recBusy = true;
    await settle();
    expect((target.querySelector('button.src') as HTMLButtonElement).disabled).toBe(true);
  });
});
