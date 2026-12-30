// 보낼 글 보기: 막대에 고칠 말을 치는 동안 핵심부에 보낼 문단을 물어(`ai_prepare`, 통신 없음) 막대 바로 위의 '보낼 글' 띠에 글자 그대로 적고,
// 종이에는 그 자리를 옅게 칠한다. 보내는 것은 AiSession이 한다. 여기서는 그대로 보내도 되는지만 가린다(`may`).
//
// 지키는 것: 화면에 보여 준 글만 나간다. 종이에서 보이는지는 어림하지 않는다(무엇이든 글을 가릴 수 있다). 우리가 띠와 카드에 적은 글만 본
// 것으로 친다.
//   가. Enter 한 번으로 보내는 것은, 누른 때에 띠에 모두 보인 채 `READ_MS` 넘게 떠 있던 묶음(`seen`)이 그때 다시 짠 묶음과 글자까지 같을
//       때뿐이다. 적은 말이 바뀐 것은 상관없다(그 글은 막대에 보인다. 숨은
//       글자가 들었으면 막대에는 보이지 않으니 나를 따른다).
//   나. 아니면 카드로 펴고, 카드에서 누른 Enter가 보낸다. 카드에 끝까지 보인 것(`SendCard`)과 글자까지 같은 것만 보낸다(`shows`).
//   다. 고르지 않고 처음 보낼 때와 양이 많을 때(`asks`), 보자고 했을 때(Shift+Enter)는 띠에 다 보였어도 카드로 묻는다.
//   라. 통째로 고른 문단은 사용자가 종이에서 고른 것이니 띠를 다 보지 않았어도 Enter 한 번으로 보낸다. 앱이 거기 덧붙이는 바로 앞뒤 문단(흐름을
//       보라고 주는 글이고 고치지는 않는다)은 가대로 다 보였을 때만 함께 나가고, 아니면 빼고 다시 짜서 보낸다(`pickedOnly`). 문단의 일부만
//       골랐으면 그 문단의 나머지는 고른 글이 아니므로 가를 따른다. 고른 문단에 종이에서 잘 보이지 않는 글(흰 종이의 흰 글)이나 숨은
//       글자가 들었으면 고른 줄 모르는 글이니 그것도 가를 따른다. 칸들을 골랐을 때도 그렇다: 합친 칸은 고른 범위를 다음 쪽까지 넓힌다.
//   마. 맞춤법과 문장 검토(`review`)와 받은 공문 정리(`brief`), 양식 채우기(`fill`)는 글이 통째로 나가므로 늘 나와 같다: 카드로만 보이고 카드의 Enter로만 보낸다(`brief/briefAi.svelte.ts`).
// 문서 글과 적은 말을 콘솔에 찍지 않는다.
import { BackendError, type AiAt } from '../backend';
import type { AiPart, AiPrepared, AiReady, CellSel, DocId, FindRange, FindRects, SelRect, TextPos } from '../protocol';
import type { Timers } from '../find/findSession.svelte';
import { readStored, writeStored } from '../storage';
import { findRects, pickedOnly, READ_MS, STALL_MAX_MS, type Verdict } from './aiSession.svelte';
import { aiErrorText } from './aiText';
import { veiled } from './hiddenText';

/** 치다가 이만큼 멈추면 묻는다. 쉬지 않고 쳐도 `MOST_MS`마다는 묻는다. */
export const PAUSE_MS = 200;
export const MOST_MS = 500;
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

/** 띠에 적은 묶음. */
export interface Painted {
  docId: DocId;
  key: string;
  ready: AiReady;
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
/** 보일 글과 나갈 글이 글자까지 같은가. */
export function sameShown(a: AiReady, b: AiReady): boolean {
  const text = (r: AiReady) => [r.kind, r.parts.map((p) => [p.at, p.role, p.text]), r.selection, r.request];
  return same(text(a), text(b));
}
/** 묶음의 열쇠: 어느 문서의 어느 문단이 어떤 몫으로 어떤 글(가린 뒤)로 나가는가. */
const keyOf = (docId: DocId, parts: AiPart[]): string => JSON.stringify([docId, parts.map((p) => [p.at, p.role, p.text])]);

export class AiPreview {
  painted = $state.raw<Painted | null>(null);
  /** 띠에 적은 문단을 담은 가장 새 답. 문단이 같으면 띠는 두고 이것만 바뀐다: 요청 말에서 가린 수는 치는 대로 달라진다. */
  latest = $state.raw<AiReady | null>(null);
  /** 종이에 칠할 네모(`painted.ready.parts`와 같은 차례). 자리만 알리므로 늦게 오거나 못 받아도 된다. */
  rects = $state.raw<SelRect[][]>([]);
  card = $state.raw<SendCardState | null>(null);
  /** 띠나 카드가 막대 위로 덮은 높이(px)와, 그렇게 잰 것. */
  tall = $state(0);
  measured = $state.raw<Painted | SendCardState | null>(null);
  /** 그렇게 재니 다 보였으면 null. 아니면 아래로 넘겨 볼 문단 수, 건너뛴 곳이 위에 있으면 -1. */
  rest = $state<number | null>(null);
  /** 띠에 다 들지 않아, Enter가 앞뒤 글을 빼고 고른 문단만 보낸다(위의 라). */
  readonly bare = $derived(this.latest !== null && this.measured === this.painted && this.rest !== null && pickedOnly(this.latest) === 'bare');
  /** 물어보니 AI를 끈 문서였다. */
  off = $state<string | null>(null);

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
  /** 띠에 모두, 또는 카드에 지금 보이는 글이 그려진 때. 아직이면 Infinity. */
  private shownAt = Infinity;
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
      this.off = null;
      this.halt();
      if (!this.card) this.paint(null);
      return;
    }
    if (this.last && (this.last.docId !== ask.docId || this.last.revision !== ask.revision)) {
      this.gen++;
      if (this.last.docId !== ask.docId) this.off = null;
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
    let off: string | null = null;
    try {
      ready = await this.backend.aiPrepare(docId, prompt, { ...(from ? { from } : {}), ...(to ? { to } : {}), ...(cells ? { cells } : {}), typing: true });
    } catch (e) {
      // 키가 없거나 문서가 앞서 나갔다. 치는 동안에는 알리지 않는다.
      if (!(e instanceof BackendError)) throw e;
      if (['AI_OFF', 'AI_OFF_FULL', 'AI_OFF_UNREAD'].includes(e.code)) off = aiErrorText(e.code, e.message);
    }
    if (gen !== this.gen) return;
    this.off = off;
    if (ready?.state !== 'ready' || ready.revision !== revision) return this.paint(null);
    await this.show(docId, ready);
  }

  /** 묶음을 띠에 적고 종이에 칠한다. 이미 적은 것과 같으면 그대로 둔다(본 시간을 잃지 않는다). */
  private async show(docId: DocId, ready: AiReady): Promise<void> {
    const key = keyOf(docId, ready.parts);
    if (this.painted?.key === key && this.painted.ready.revision === ready.revision) {
      this.latest = ready;
      return;
    }
    const p = { docId, key, ready };
    this.paint(p);
    const ranges = ready.parts.map(({ at, chars }) => ({ start: { ...at, offset: 0 }, end: { ...at, offset: chars } }));
    const rects = await findRects(this.backend, docId, ready.revision, ranges);
    if (this.painted === p) this.rects = rects;
  }

  private paint(p: Painted | null): void {
    if (p === null && this.painted === null) return;
    this.painted = p;
    this.latest = p?.ready ?? null;
    this.rects = [];
    if (!this.card) this.shownAt = Infinity;
  }

  /** `pressed`(글쇠나 단추를 누른 때)에 띠에서 보고 있던 묶음의 열쇠. 볼 만큼 떠 있지 않았거나 그때를 믿을 수 없으면 null. */
  seen(pressed: number): string | null {
    const now = this.now();
    if (!this.painted || this.card || now - pressed > STALL_MAX_MS) return null;
    return Math.min(pressed, now) - this.shownAt >= READ_MS ? this.painted.key : null;
  }

  /** 띠에 다 보였어도 카드로 한 번 더 물을 까닭. */
  asks(ready: AiReady): SendCardState['why'] {
    if (['selection', 'cells', 'review', 'brief', 'fill'].includes(ready.kind)) return null;
    return ready.confirm ? 'many' : this.isFirst() ? 'first' : null;
  }

  /** 카드를 띄우지 않고 곧장 보내도 되는가. `seen`은 누른 때에 보고 있던 묶음, `look`은 보자고 한 것(Shift+Enter, 딱지). */
  may(docId: DocId, ready: AiReady, seen: string | null, look: boolean): Verdict {
    if (look || ['review', 'brief', 'fill'].includes(ready.kind) || this.asks(ready) || veiled(ready.request) > 0) return 'hold';
    return seen === keyOf(docId, ready.parts) ? 'go' : pickedOnly(ready);
  }

  private isFirst(): boolean {
    return !this.known && readStored(FIRST_KEY) !== '1';
  }

  // ---- 보내는 내용 카드 ----

  /** 카드를 띄우거나 새것으로 바꾼다. 다시 그려지고 읽을 만큼 지나야 보낸다. */
  open(docId: DocId, prompt: string, ready: AiReady): void {
    this.halt();
    this.card = { docId, prompt, ready, why: this.asks(ready) };
    this.shownAt = Infinity;
    this.doubted = false;
    // 문서 전체를 칠하면 어디를 보라는 것인지 알 수 없다. 그 글은 카드에 다 적힌다.
    if (['review', 'brief', 'fill'].includes(ready.kind)) this.paint(null);
    else void this.show(docId, ready);
  }

  close(): void {
    if (!this.card) return;
    this.card = null;
    this.shownAt = Infinity;
  }

  /** 그 문서의 막대 글. 카드에 적힌 것과 다르면 카드는 옛것이다. */
  typed(docId: DocId | null, prompt: string): void {
    if (this.card && (this.card.docId !== docId || this.card.prompt !== prompt)) this.close();
  }

  /** 처음 보이는 글이 생겼다(새로 적었다, 카드를 아래로 굴렸다). 그려지고(`drawn`) 읽을 만큼 지나야 다음 Enter를 듣는다. */
  moved(): void {
    this.shownAt = Infinity;
  }

  /** `SendCard`가 그린 뒤에 부른다. 띠는 모두 보일 때만 부른다. */
  drawn(of: Painted | SendCardState): void {
    if (of === (this.card ?? this.painted)) this.shownAt = this.now();
  }

  /** 창이 앞에 왔다: 그때부터 읽은 것이다. */
  front(): void {
    if (this.shownAt !== Infinity) this.shownAt = this.now();
  }

  /**
   * 카드에서 누른 것을 들어도 되는가. `pressed`: 누른 때. 읽기 전에 누른 것이 멈춘 화면 탓에 이제야 왔으면 지금부터 다시 잰다. 늘 묵은 때를
   * 싣는 입력기도 있어 한 번만 그렇게 한다(AiSession.pressedAt과 같다).
   */
  read(pressed: number): boolean {
    const now = this.now();
    if (now - this.shownAt < READ_MS) return false;
    if (this.doubted || now - pressed > STALL_MAX_MS || pressed - this.shownAt >= READ_MS) return true;
    this.doubted = true;
    this.shownAt = now;
    return false;
  }

  /** 카드에 보인 것과 글자까지 같은가. */
  shows(ready: AiReady): boolean {
    return !!this.card && sameShown(this.card.ready, ready);
  }

  /** 카드에 보인 것이 떠난다. */
  sent(): void {
    if (this.card && !['selection', 'cells', 'review', 'brief', 'fill'].includes(this.card.ready.kind)) {
      this.known = true;
      writeStored(FIRST_KEY, '1');
    }
    this.close();
  }
}
