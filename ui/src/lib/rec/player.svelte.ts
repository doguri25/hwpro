// 녹음 듣기(두 번째 바퀴 H1): 받아 적은 줄이나 요약의 근거 시각을 누르면 그때부터 소리를 튼다.
// 핵심부(`rec_audio`)가 주는 16kHz 한 채널 WAV 조각을 WebAudio로 튼다. CSP에 `media-src`가 없어 `<audio>`는 쓰지 않는다.
// - 20초 조각을 이어 튼다: 앞 조각이 끝나기 5초 전에 다음 조각을 받아 앞 조각이 끝나는 때에 맞춰 `start(when)`로 잇는다.
// - 줄을 연달아 누르면 앞 소리와 앞 요청의 늦은 답을 버린다(차례 번호 `turn`).
// - 멈춤: 다시 누르기·Esc(화면 쪽이 `stop`을 부른다)·끝·녹음 시작·패널 닫기·탭 옮기기. 끝나면 스스로 멈춘다.
// - 소리를 어디에도 옮겨 적지 않는다. 받은 조각은 `AudioBuffer`에만 둔다.
import type { RecAudio } from '../protocol';
import { REC_TEXT } from './recText';
import { decodeWav } from './wavPcm';

/** 누른 줄의 시작보다 이만큼(ms) 앞에서 튼다: 말머리가 잘리지 않고, 줄 시작과의 차이는 1초 안이다. */
export const PLAY_LEAD_MS = 300;
/** 한 번에 받는 조각 길이(ms). */
export const CHUNK_MS = 20_000;
/** 앞 조각이 끝나기 이만큼(초) 전에 다음 조각을 받기 시작한다. */
export const PREFETCH_S = 5;

/** `ms` 자리에서 지금 나오는 줄의 번호(없으면 -1): 시작이 `ms + PLAY_LEAD_MS`보다 늦지 않은 마지막 줄. */
export function lineAt(lines: readonly { startMs: number }[], ms: number): number {
  let found = -1;
  for (let i = 0; i < lines.length; i++) if (lines[i].startMs - PLAY_LEAD_MS <= ms) found = i;
  return found;
}

/** 줄 시작에서 튼 자리(ms). */
export function playFrom(startMs: number): number {
  return Math.max(0, Math.round(startMs) - PLAY_LEAD_MS);
}

// ---- 시험이 가짜를 넣을 수 있게 WebAudio에서 쓰는 만큼만 적는다 ----
export interface PlayerBuffer {
  readonly duration: number;
  getChannelData(channel: number): Float32Array;
}
export interface PlayerSource {
  buffer: PlayerBuffer | null;
  connect(destination: unknown): unknown;
  start(when?: number): void;
  stop(when?: number): void;
  disconnect?(): void;
}
export interface PlayerContext {
  readonly currentTime: number;
  readonly destination: unknown;
  resume(): Promise<void>;
  suspend?(): Promise<void>;
  close?(): Promise<void>;
  createBuffer(channels: number, length: number, sampleRate: number): PlayerBuffer;
  createBufferSource(): PlayerSource;
}

export interface PlayerBackend {
  recAudio(recId: string, fromMs: number, ms: number): Promise<RecAudio>;
}

export interface PlayerOptions {
  /** 소리 장치(`AudioContext`)를 만든다. 기본은 브라우저의 것. 없거나 던지면 알리고 틀지 않는다. */
  makeContext?: () => PlayerContext;
  /** 참이면 틀지 않는다(녹음 중). */
  blocked?: () => boolean;
  /** 자리를 갱신하고 끝·다음 조각을 살피는 간격(ms). 기본 100. */
  tickMs?: number;
}

/** 틀고 있는 한 번. 멈추면 버린다. */
interface Run {
  turn: number;
  recId: string;
  ctx: PlayerContext;
  /** 다음에 받을 자리(ms). */
  nextMs: number;
  /** 지금까지 이은 소리가 끝나는 때(ctx 시각). */
  endTime: number;
  /** 소리 자리 `anchorMs`가 들리는 ctx 시각. 끊김 없이 이으면 그대로고, 늦어 끊겼으면 새로 잡는다. */
  anchorTime: number;
  anchorMs: number;
  sources: PlayerSource[];
  /** 다음 조각 요청이 날고 있다. */
  pending: boolean;
  /** 더 받을 조각이 없다(파일 끝이거나 받기 실패). */
  last: boolean;
  told: boolean;
}

function browserContext(): PlayerContext {
  const w = window as unknown as { AudioContext?: new () => PlayerContext; webkitAudioContext?: new () => PlayerContext };
  const Ctor = w.AudioContext ?? w.webkitAudioContext;
  if (!Ctor) throw new Error('AudioContext 없음');
  return new Ctor();
}

export class RecPlayer {
  /** 지금 나오는 녹음 번호와 자리(ms). 멈췄으면 null. */
  playing = $state.raw<{ recId: string; ms: number } | null>(null);

  private turn = 0;
  private run: Run | null = null;
  private ctx: PlayerContext | null = null;
  private timer: ReturnType<typeof setInterval> | null = null;
  private readonly makeContext: () => PlayerContext;
  private readonly blocked: () => boolean;
  private readonly tickMs: number;

  constructor(
    private backend: PlayerBackend,
    private say: (text: string, ms?: number) => void,
    opts: PlayerOptions = {},
  ) {
    this.makeContext = opts.makeContext ?? browserContext;
    this.blocked = opts.blocked ?? (() => false);
    this.tickMs = opts.tickMs ?? 100;
  }

  /** 그 녹음의 `fromMs`부터 튼다. 앞에 나오던 소리와 앞 요청의 답은 버린다. 틀기 시작했으면 true. */
  async play(recId: string, fromMs: number): Promise<boolean> {
    if (this.blocked()) return false;
    this.halt();
    const turn = this.turn;
    const from = Math.max(0, Math.round(fromMs));
    let ctx: PlayerContext;
    try {
      this.ctx ??= this.makeContext();
      ctx = this.ctx;
    } catch {
      this.ctx = null;
      this.say(REC_TEXT.playFailed, 5000);
      return false;
    }
    const run: Run = { turn, recId, ctx, nextMs: from, endTime: 0, anchorTime: 0, anchorMs: from, sources: [], pending: false, last: false, told: false };
    this.run = run;
    this.playing = { recId, ms: from };
    this.timer = setInterval(() => this.tick(), this.tickMs);
    // 장치 풀기(첫 누름의 사용자 동작 안에서)와 첫 조각 받기를 함께 한다.
    const resumed = ctx.resume().then(
      () => true,
      () => false,
    );
    const ok = await this.fetchNext(run, true);
    if (turn !== this.turn) return false;
    if (!ok || !(await resumed)) {
      if (turn === this.turn) this.fail(run, true);
      return false;
    }
    return true;
  }

  /** 멈춘다. 틀고 있지 않아도 안전하다. */
  stop(): void {
    this.halt();
  }

  /** 앱을 내릴 때. */
  dispose(): void {
    this.halt();
    const ctx = this.ctx;
    this.ctx = null;
    void ctx?.close?.().catch(() => {});
  }

  /** 소리·시계·요청의 답을 모두 버린다. */
  private halt(): void {
    this.turn++;
    if (this.timer !== null) clearInterval(this.timer);
    this.timer = null;
    const run = this.run;
    this.run = null;
    if (run) {
      for (const s of run.sources) {
        try {
          s.stop();
          s.disconnect?.();
        } catch {
          /* 아직 시작하지 않았거나 이미 끝난 소리 */
        }
      }
      // 소리 장치를 쉬게 한다(다음 `play`가 다시 푼다).
      void run.ctx.suspend?.().catch(() => {});
    }
    if (this.playing !== null) this.playing = null;
  }

  /** 알리고 멈춘다. 이미 이어 둔 소리가 있으면(다음 조각만 못 받았으면) 그 소리는 끝까지 낸다. */
  private fail(run: Run, stopNow: boolean): void {
    if (!run.told) {
      run.told = true;
      this.say(REC_TEXT.playFailed, 5000);
    }
    run.last = true;
    if (stopNow || run.sources.length === 0) this.halt();
  }

  /** 다음 조각을 받아 앞 소리 끝에 잇는다. 받아서 이었으면 true(받을 것이 더 없어도). */
  private async fetchNext(run: Run, first: boolean): Promise<boolean> {
    run.pending = true;
    let chunk: RecAudio;
    try {
      chunk = await this.backend.recAudio(run.recId, run.nextMs, CHUNK_MS);
    } catch {
      if (run.turn === this.turn) {
        run.pending = false;
        if (!first) this.fail(run, false);
      }
      return false;
    }
    if (run.turn !== this.turn) return false; // 그 사이 멈췄거나 다른 줄을 눌렀다: 늦은 답은 버린다
    run.pending = false;
    try {
      const pcm = decodeWav(chunk.wav);
      if (pcm.samples.length === 0) {
        // 끝을 넘은 자리다: 더 틀 것이 없다.
        run.last = true;
        if (first) this.halt();
        return true;
      }
      const ctx = run.ctx;
      const buf = ctx.createBuffer(1, pcm.samples.length, pcm.sampleRate);
      buf.getChannelData(0).set(pcm.samples);
      const src = ctx.createBufferSource();
      src.buffer = buf;
      src.connect(ctx.destination);
      const now = ctx.currentTime;
      // 앞 소리가 끝나는 때에 잇는다. 이미 지났으면(받기가 늦었다) 지금 바로 시작하고 자리를 새로 잡는다.
      let when = run.endTime;
      if (run.sources.length === 0 || when < now + 0.01) {
        when = now + (run.sources.length === 0 ? 0.05 : 0.02);
        run.anchorTime = when;
        run.anchorMs = chunk.fromMs;
      }
      src.start(when);
      run.sources.push(src);
      // 다음 조각은 앞 조각이 끝나기 5초 전에 받으므로 살아 있는 소리는 많아야 둘이다. 끝난 것을 놓아 긴 녹음에서도 메모리가 늘지 않게 한다.
      if (run.sources.length > 2) run.sources.shift()?.disconnect?.();
      run.endTime = when + buf.duration;
      run.nextMs = chunk.fromMs + chunk.ms;
      if (run.nextMs >= chunk.totalMs) run.last = true;
    } catch {
      this.fail(run, first);
      return false;
    }
    return true;
  }

  private tick(): void {
    const run = this.run;
    if (!run || run.turn !== this.turn) return;
    const now = run.ctx.currentTime;
    if (run.sources.length > 0) {
      const heard = Math.min(Math.max(0, now - run.anchorTime), run.endTime - run.anchorTime);
      const ms = Math.round(run.anchorMs + heard * 1000);
      if (this.playing?.ms !== ms) this.playing = { recId: run.recId, ms };
      if (run.last && now >= run.endTime) return this.halt(); // 끝나면 스스로 멈춘다
      if (!run.last && !run.pending && now >= run.endTime - PREFETCH_S) void this.fetchNext(run, false);
    }
  }
}
