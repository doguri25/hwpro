// 보낼 글 보기: 막대에 고칠 말을 치는 동안 핵심부에 보낼 문단을 물어(`ai_prepare`, 통신 없음) 종이의 옅은 칠과 막대의 딱지로 보이고,
// 보내는 내용 카드를 띄운다. 보내는 것은 AiSession이 한다. 여기서는 그대로 보내도 되는지만 가린다(`may`).
//
// 지키는 것: 화면에 보여 준 것만 나간다.
//   가. Enter 한 번으로 보내는 것은, 누른 때에 그려져 있던 묶음(`seen`)이 그때 다시 짠 묶음과 글자까지 같을 때뿐이다. 그려졌다는 것은
//       칠한 문단이 모두 화면 안에 가려지지 않은 채 `SEEN_MS` 넘게 떠 있었다는 뜻이다(`AiPaint`). 적은 말이 바뀐 것은 상관없다(그 글은
//       막대에 보인다).
//   나. 아니면 카드로 보이고, 카드에서 누른 Enter가 보낸다. 카드에 끝까지 보인 것(`SendCard`)과 글자까지 같은 것만 보낸다(`shows`).
//   다. 이 컴퓨터에서 처음 보낼 때, 양이 많을 때, 종이에서 잘 보이지 않는 글(흰 종이의 흰 글처럼)이 들었을 때, 보자고 했을 때
//       (Shift+Enter)는 늘 카드다.
//   라. 고른 글은 사용자가 종이에서 고른 것이니, 다의 경우가 아니면 칠을 다 보지 않았어도 Enter 한 번으로 보낸다. **이때는 고른 글만 나가는
//       것이 아니다: 바로 앞 문단과 바로 뒤 문단도 함께 나간다**(흐름을 보라고 주는 글이고 고치지는 않는다). 그 문단은 화면 밖일 수 있다. 딱지의
//       문단 수와 종이의 점줄 칠, Shift+Enter로 여는 카드가 그것을 보이고, 사용안내에도 적어 둔다. 칸들을 골랐으면 그 칸들의 글만 나간다.
// 문서 글과 적은 말을 콘솔에 찍지 않는다.
import { BackendError, type AiAt } from '../backend';
import type { AiPart, AiPrepared, AiReady, CellSel, DocId, FindRange, FindRects, SelRect, TextPos } from '../protocol';
import type { Timers } from '../find/findSession.svelte';
import { readStored, writeStored } from '../storage';
import { READ_MS, STALL_MAX_MS } from './aiSession.svelte';

/** 치다가 이만큼 멈추면 묻는다. 쉬지 않고 쳐도 `MOST_MS`마다는 묻는다. */
export const PAUSE_MS = 200;
export const MOST_MS = 500;
/** 칠과 딱지가 이만큼 떠 있어야 본 것으로 친다. */
export const SEEN_MS = 300;
/** 고르지 않은 요청을 카드로 보고 보낸 적이 있다. */
export const FIRST_KEY = 'bitgeul.ai.sendSeen';

export interface PreviewBackend {
  aiPrepare(docId: DocId, prompt: string, at: AiAt): Promise<AiPrepared>;
  docFindRects(docId: DocId, ranges: FindRange[]): Promise<FindRects>;
}

/** 물을 것. `from`은 커서나 고른 글의 한쪽 끝, `to`는 다른 끝이다. 칸들을 골랐으면 `cells`뿐이다. */
export interface PreviewAsk {
  docId: DocId;
  prompt: string;
  revision: number;
  from?: TextPos;
  to?: TextPos;
  /** 고른 칸들. */
  cells?: CellSel;
}

/** 종이에 칠한 묶음. */
export interface Painted {
  docId: DocId;
  key: string;
  ready: AiReady;
  /** `ready.parts`와 같은 차례의 네모. 못 받았으면 빈 열. */
  rects: SelRect[][];
}

export interface SendCardState {
  docId: DocId;
  /** 막대에 적은 그대로의 글. */
  prompt: string;
  ready: AiReady;
  /** 묻지 않았는데 카드가 뜬 까닭. */
  why: 'first' | 'many' | null;
}

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);
/** 묶음의 열쇠: 어느 문서의 어느 문단이 어떤 몫으로 어떤 글(가린 뒤)로 나가는가. */
const keyOf = (docId: DocId, parts: AiPart[]): string => JSON.stringify([docId, parts.map((p) => [p.at, p.role, p.text])]);

export class AiPreview {
  painted = $state.raw<Painted | null>(null);
  /** 칠한 문단을 담은 가장 새 답. 문단이 같으면 칠은 두고 이것만 바뀐다: 요청 말에서 가린 수는 치는 대로 달라진다. */
  latest = $state.raw<AiReady | null>(null);
  card = $state.raw<SendCardState | null>(null);
  /** 물어보니 AI를 끈 문서였다. */
  off = $state(false);

  private readonly now: () => number;
  private readonly timers: Timers;
  private timer: unknown = null;
  private gen = 0;
  /** 마지막으로 받은 물을 것. */
  private last: PreviewAsk | null = null;
  /** `last`를 아직 묻지 않았다. 그렇게 된 때는 `since`. */
  private dirty = false;
  private since = 0;
  private composing = false;
  /** 조합하는 동안 물을 때가 지났다. */
  private due = false;
  /** 칠이 그려진 때. 아직이면 Infinity. */
  private drawnAt = Infinity;
  /** 카드가 그려진 때. */
  private cardAt = Infinity;
  /** 멈춘 화면 탓에 늦게 온 글쇠를 한 번 버렸다. */
  private doubted = false;
  private known = false;

  constructor(
    private backend: PreviewBackend,
    host: { now?: () => number; timers?: Timers } = {},
  ) {
    this.now = host.now ?? (() => this.clock());
    this.timers = host.timers ?? { set: (fn, ms) => setTimeout(fn, ms), clear: (h) => clearTimeout(h as ReturnType<typeof setTimeout>) };
  }

  /** 시험이 갈아 끼운다. */
  clock(): number {
    return performance.now();
  }

  /**
   * 지금 막대에 적힌 것. 물을 것이 없으면(막대를 떠났다, 다른 방식이다, 고칠 수 없는 문서다) null. 문서가 바뀌었거나 다른 문서면 옛 칠을 그
   * 자리에서 거둔다. 적은 말만 바뀌었으면 새 답이 올 때까지 둔다: 보낼 때 다시 견주므로 옛 칠로 다른 글이 나가지 않는다.
   */
  want(ask: PreviewAsk | null, composing: boolean): void {
    this.composing = composing;
    if (!ask) {
      this.last = null;
      this.off = false;
      this.halt();
      if (!this.card) this.paint(null);
      return;
    }
    if (this.last && (this.last.docId !== ask.docId || this.last.revision !== ask.revision)) {
      this.gen++;
      this.off &&= this.last.docId === ask.docId;
      this.paint(null);
    }
    if (!same(this.last, ask)) {
      if (!this.dirty) this.since = this.now();
      this.last = ask;
      this.dirty = true;
    }
    if (!this.dirty || composing || this.card) return;
    if (this.due || this.now() - this.since >= MOST_MS) return this.run();
    this.stop();
    this.timer = this.timers.set(() => {
      this.timer = null;
      if (this.composing) this.due = true;
      else if (!this.card) this.run();
    }, PAUSE_MS);
  }

  private stop(): void {
    if (this.timer !== null) this.timers.clear(this.timer);
    this.timer = null;
  }

  /** 물을 것을 거두고, 가는 중인 물음의 답은 버린다. 적은 말만 바뀐 때는 버리지 않는다: 뒤를 더 쳐도 대개 같은 곳이다. */
  private halt(): void {
    this.stop();
    this.dirty = this.due = false;
    this.gen++;
  }

  private run(): void {
    this.halt();
    void this.ask(this.last!, this.gen);
  }

  private async ask({ docId, prompt, revision, from, to, cells }: PreviewAsk, gen: number): Promise<void> {
    let ready: AiPrepared | null = null;
    let off = false;
    try {
      ready = await this.backend.aiPrepare(docId, prompt, { ...(from ? { from } : {}), ...(to ? { to } : {}), ...(cells ? { cells } : {}), typing: true });
    } catch (e) {
      // 키가 없거나 문서가 앞서 나갔다. 치는 동안에는 알리지 않는다.
      if (!(e instanceof BackendError)) throw e;
      off = e.code === 'AI_OFF';
    }
    if (gen !== this.gen) return;
    this.off = off;
    if (ready?.state !== 'ready' || ready.revision !== revision) return this.paint(null);
    await this.show(docId, ready, gen);
  }

  /** 묶음을 칠한다. 이미 칠한 것과 같으면 그대로 둔다(본 시간을 잃지 않는다). */
  private async show(docId: DocId, ready: AiReady, gen: number): Promise<void> {
    const key = keyOf(docId, ready.parts);
    if (this.painted?.key === key && this.painted.ready.revision === ready.revision) {
      this.latest = ready;
      return;
    }
    const ranges = ready.parts.map(({ at, chars }) => ({ start: { ...at, offset: 0 }, end: { ...at, offset: chars } }));
    const got = await this.backend.docFindRects(docId, ranges).catch(() => null);
    if (gen !== this.gen) return;
    const ok = got?.revision === ready.revision && got.rects.length === ranges.length;
    this.paint({ docId, key, ready, rects: ok ? got.rects : ranges.map(() => []) });
  }

  private paint(p: Painted | null): void {
    if (p === null && this.painted === null) return;
    this.painted = p;
    this.latest = p?.ready ?? null;
    this.drawnAt = Infinity;
  }

  /** 칠한 문단이 모두 화면에 그려졌다(`AiPaint`가 그린 뒤에 부른다). */
  drawn(p: Painted): void {
    if (p === this.painted) this.drawnAt = this.now();
  }

  /** 칠한 문단 가운데 화면에 없는 것이 있다. */
  undrawn(): void {
    this.drawnAt = Infinity;
  }

  /** `pressed`(글쇠나 단추를 누른 때)에 보고 있던 묶음의 열쇠. 볼 만큼 떠 있지 않았거나 그때를 믿을 수 없으면 null. */
  seen(pressed: number): string | null {
    const now = this.now();
    const old = now - pressed > STALL_MAX_MS;
    return this.painted && !old && Math.min(pressed, now) - this.drawnAt >= SEEN_MS ? this.painted.key : null;
  }

  /** 카드를 띄우지 않고 곧장 보내도 되는가. `seen`은 누른 때에 보고 있던 묶음, `look`은 보자고 한 것(Shift+Enter, 딱지). */
  may(docId: DocId, ready: AiReady, seen: string | null, look: boolean): boolean {
    if (look || ready.parts.some((p) => p.faint)) return false;
    if (ready.kind === 'selection') return true;
    return !this.isFirst() && !ready.confirm && seen === keyOf(docId, ready.parts);
  }

  private isFirst(): boolean {
    return !this.known && readStored(FIRST_KEY) !== '1';
  }

  // ---- 보내는 내용 카드 ----

  /** 카드를 띄우거나 새것으로 바꾼다. 다시 그려지고 읽을 만큼 지나야 보낸다. */
  open(docId: DocId, prompt: string, ready: AiReady): void {
    this.halt();
    const why = ready.kind === 'selection' ? null : ready.confirm ? 'many' : this.isFirst() ? 'first' : null;
    this.card = { docId, prompt, ready, why };
    this.cardAt = Infinity;
    this.doubted = false;
    void this.show(docId, ready, this.gen);
  }

  close(): void {
    this.card = null;
  }

  /** 그 문서의 막대 글. 카드에 적힌 것과 다르면 카드는 옛것이다. */
  typed(docId: DocId | null, prompt: string): void {
    if (this.card && (this.card.docId !== docId || this.card.prompt !== prompt)) this.close();
  }

  /** 카드에 처음 보이는 글이 생겼다(아래로 굴렸다). 그려지고(`cardDrawn`) 읽을 만큼 지나야 다음 Enter를 듣는다. */
  cardMoved(): void {
    this.cardAt = Infinity;
  }

  cardDrawn(): void {
    this.cardAt = this.now();
  }

  /** 창이 앞에 왔다: 그때부터 읽은 것이다. */
  front(): void {
    if (this.cardAt !== Infinity) this.cardAt = this.now();
  }

  /**
   * 카드에서 누른 것을 들어도 되는가. `pressed`: 누른 때. 읽기 전에 누른 것이 멈춘 화면 탓에 이제야 왔으면 지금부터 다시 잰다. 늘 묵은 때를
   * 싣는 입력기도 있어 한 번만 그렇게 한다(AiSession.pressedAt과 같다).
   */
  read(pressed: number): boolean {
    const now = this.now();
    if (now - this.cardAt < READ_MS) return false;
    if (this.doubted || now - pressed > STALL_MAX_MS || pressed - this.cardAt >= READ_MS) return true;
    this.doubted = true;
    this.cardAt = now;
    return false;
  }

  /** 카드에 보인 것과 글자까지 같은가. */
  shows(ready: AiReady): boolean {
    const c = this.card;
    const text = (r: AiReady) => [r.kind, r.parts.map((p) => [p.at, p.role, p.text]), r.selection, r.request];
    return !!c && same(text(c.ready), text(ready));
  }

  /** 카드에 보인 것이 떠난다. */
  sent(): void {
    if (this.card && this.card.ready.kind !== 'selection') {
      this.known = true;
      writeStored(FIRST_KEY, '1');
    }
    this.close();
  }
}
