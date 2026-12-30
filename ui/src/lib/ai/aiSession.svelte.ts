// 말로 고치기(첫 바퀴 D3): 핵심부가 짠 것(`ai_prepare`)을 보내고(`ai_suggest`) 제안을 받아 종이 위 네모와 카드로 보인다.
// 짠 것을 그대로 보내도 되는지는 부르는 쪽이 정한다(`AiTarget.may`, 규칙은 aiPreview.svelte.ts). 정해 주지 않으면 통째로 고른 문단만 보낸다
// (`pickedOnly`).
// 카드는 한 곳씩 보인다: →←로 옮기고(next) Delete로 뺀다(toggle). 아직 보지 않은 곳이 있으면 Enter는 그곳으로 가고, 다 봤으면
// 뺀 것 말고 모두를 `ReplaceRange` 묶음 하나로 보낸다(accept, 되돌리기 한 번에 모두 돌아온다). Esc(dismiss)는 카드만 닫는다.
// 본 것은 카드가 실제로 그린 것이다(drawn). 그린 지 `READ_MS`가 안 된 Enter는 앞의 것을 보고 누른 것이라 듣지 않는다. 창이 뒤에 있는
// 동안은 읽은 것으로 치지 않고, 다시 앞에 온 때부터 잰다(front). 화면이 멈춘 동안 누른 것은 늦게 오므로 누른 때로 가린다(pressedAt).
// 부탁과 제안은 그 문서의 것이고 한 번에 하나다: 다른 문서로 가도 남고, 그 문서로 돌아오면 카드가 다시 뜬다.
// 화면은 문서 글을 모아 보내지 않는다 — 문서 번호와 고른 범위나 커서, 요청 말만 핵심부에 준다. 요청 말·문서 글을 콘솔에 찍지 않는다.
import { untrack } from 'svelte';
import { BackendError, type AiAt, type AiSuggestion } from '../backend';
import { forgotText } from '../find/findText';
import { AI_PROMPT_MAX_CHARS, FIND_RECTS_MAX, type AiPrepared, type AiReady, type AiRest, type DocId, type EditCmd, type EditResult, type FindRange, type FindRects, type SelRect, type TextPos } from '../protocol';
import { marksOf, type Mark } from './aiParts';
import { veiled } from './hiddenText';
import { AI_TEXT, aiErrorText, filled, missText, reviewMissText } from './aiText';

/** 이 세션이 쓰는 백엔드 몫. */
export interface AiBackend {
  aiPrepare(docId: DocId, prompt: string, at: AiAt): Promise<AiPrepared>;
  aiSuggest(docId: DocId, prepId: string): Promise<AiSuggestion>;
  aiCancel(): Promise<void>;
  docFindRects(docId: DocId, ranges: FindRange[]): Promise<FindRects>;
}

/** 반영에 쓰는 편집 세션 몫(`EditorSession`). */
export interface AiEditor {
  readonly revision: number;
  /** 종이에서 조합하고 있는 글. */
  readonly composing: string;
  /** 친 글이나 다른 고침이 아직 핵심부에 닿지 않았다. */
  readonly owes: boolean;
  /** 거절이면 `error`, 내려간 세션이면 둘 다 null. */
  tryBatch(cmds: EditCmd[]): Promise<{ result: EditResult | null; error: BackendError | null }>;
}

/** 짠 것을 어떻게 할까. `go`: 그대로 보낸다. `bare`: 앱이 고른 글에 덧붙인 문단을 빼고 다시 짠다. `hold`: 보내지 않고 보인다. */
export type Verdict = 'go' | 'bare' | 'hold';

/** 고른 글이 문단의 일부뿐이다: 고르지 않은 나머지도 나간다. 앞뒤 끝의 빈칸만 빠진 것은 통째로 고른 것이다. */
export function partly({ kind, parts, selection }: AiReady): boolean {
  return kind === 'selection' && selection.trim() !== parts.flatMap((p) => (p.role === 'target' ? [p.text] : [])).join('\n').trim();
}

/**
 * 짠 것이 아직 다 보이지 않았을 때: 사용자가 종이에서 통째로 고른 문단만 보낸다. 앱이 덧붙인 문단은 뺀다. 문단의 일부만 골랐으면 그 문단의
 * 나머지는 고른 글이 아니니 보인다(`partly`). 종이에서 잘 보이지 않는 글(흰 종이의 흰 글)이나 숨은 글자가 고른 문단에 들었으면 고른 줄
 * 모르는 글이니 보인다. 고른 칸들도 그렇다: 합친 칸은 고른 범위를 다음 쪽까지 넓힌다. 앞뒤 문단이 빈 줄뿐이면 뺄 글이 없다.
 */
export function pickedOnly(ready: AiReady): Verdict {
  const { kind, parts } = ready;
  if (kind !== 'selection' || partly(ready) || parts.some((p) => p.role === 'target' && (p.faint || veiled(p.text) > 0))) return 'hold';
  return parts.every((p) => p.role === 'target' || !filled(p)) ? 'go' : 'bare';
}

/** 보낼 때 부르는 쪽이 주는 것. */
export interface AiTarget {
  docId: DocId;
  /** 고른 글의 두 끝, 고르지 않았으면 커서만. 밀린 글쇠가 선택을 넓힐 수 있어 `settle` 뒤에 읽는다. */
  range: () => Omit<AiAt, 'typing' | 'bare'>;
  editor: AiEditor;
  /** 밀린 입력이 핵심부에 닿을 때까지 기다린다(수정 번호를 맞추려고). */
  settle?: () => Promise<void>;
  /** 짠 것을 그대로 보내도 되는가. 없으면 통째로 고른 문단만 보낸다. */
  may?: (ready: AiReady) => Verdict;
  /** 보내지 않고 보일 것(보내는 내용 카드). */
  hold?: (ready: AiReady) => void;
  /** 이미 짜서 보인 것. 문서가 그대로면 다시 짜지 않고 이것을 보낸다. */
  made?: AiReady;
  /** 이제 보낸다. */
  leaving?: () => void;
  /** 제안이 막 뜬다(막대를 비울 때). 카드가 초점을 정하기 전에 부른다. */
  arrived?: () => void;
  /** 맞춤법과 문장 검토다(`range`가 `purpose: 'review'`를 준다). 알리는 말이 다르다. */
  review?: boolean;
}

/** 띄운 제안. */
export interface Shown {
  docId: DocId;
  /** 보낼 때의 수정 번호. 다르면 버린다. */
  revision: number;
  resp: AiSuggestion;
  /** 종이 위 표시(네모는 `doc_find_rects`, 찾기 덧그림과 같은 길). */
  marks: Mark[];
  editor: AiEditor;
  settle?: () => Promise<void>;
  /** 맞춤법과 문장 검토의 답이다. */
  review?: boolean;
  /** 고른 글이나 칸만 살핀 검토다. */
  picked?: boolean;
}

/** 검토가 끝나지 않은 문서: 이어서 볼 자리와 처음에 덧붙인 말. */
export interface ReviewRest extends AiRest {
  more: string;
}

/** 부르는 쪽(App)이 주는 것. */
export interface AiHost {
  /** 지금 곳이 보이게 종이를 스크롤한다. */
  reveal?: (rects: SelRect[]) => void;
  /** 그 문서의 제안을 받아도 카드가 곧바로 뜨지 않는 까닭: 다른 문서를 보고 있다(away), 앞에 다른 카드가 있다(behind). */
  waits?: (docId: DocId) => 'away' | 'behind' | null;
  /** 시계(ms). 시험만 바꾼다. */
  now?: () => number;
}

/** 제안을 그린 뒤 이만큼은 Enter와 누름을 듣지 않는다(ms). */
export const READ_MS = 400;

/** 이보다 오래된 때는 믿지 않는다(ms). X 서버의 때는 49.7일마다 처음으로 돌아간다. */
export const STALL_MAX_MS = 60_000;

/** 기다린다는 알림을 두는 시간(ms). 핵심부의 시간 제한(길게 고르면 5분)보다 길다. */
const WAIT_MS = 330_000;

/** 짜는 사이에 문서가 자꾸 바뀌면 이만큼까지만 다시 짠다. */
const PREPARE_TURNS = 3;

/**
 * `busy`: 앞의 부탁이 답을 기다린다. `pending`: 받은 제안을 아직 반영하거나 닫지 않았다. `long`: 부탁 글이 너무 길다. `missed`: 고칠 곳을
 * 추리지 못했다. 모두 보내지 않고 알린다. `held`: 보내지 않고 보일 것으로 넘겼다.
 */
export type SendOutcome = 'missed' | 'held' | 'busy' | 'pending' | 'long' | 'shown' | 'nothing' | 'stale' | 'cancelled' | 'failed';
/** `next`: 아직 보지 않은 곳으로 갔다. `none`: 반영할 것이 없거나, 막 그렸거나, 이미 반영하는 중이다. */
export type AcceptOutcome = 'applied' | 'next' | 'stale' | 'rejected' | 'none';

export class AiSession {
  /** 답을 기다리는 문서(그 문서의 입력 막대가 처리 중 빛을 띤다). 없으면 null. */
  askingDoc = $state<DocId | null>(null);
  readonly asking = $derived(this.askingDoc !== null);
  /** 띄운 제안(카드·네모). */
  shown = $state.raw<Shown | null>(null);
  /** 카드에 보이는 제안의 차례(0부터). */
  at = $state(0);
  /** 뺀 제안의 차례. */
  out = $state.raw<ReadonlySet<number>>(new Set());
  /** 카드에 `READ_MS` 넘게 보인 제안의 차례(지금 곳은 떠날 때 넣는다). */
  private seen = $state.raw<ReadonlySet<number>>(new Set());
  /** 지금 곳을 그린 때. 아직 그리지 않았으면 Infinity. */
  private drawnAt = Infinity;
  /** 창이 앞에 온 때. */
  private frontAt = -Infinity;
  /** 그린 뒤로 늦게 온 것을 한 번 버렸다. */
  private doubted = false;
  private busy = $state(false);
  /** 반영하는 중이다. */
  get applying(): boolean {
    return this.busy;
  }
  /** 길어서 나눠 보는 검토의 남은 곳(문서마다). */
  reviewRest = $state<Readonly<Record<DocId, ReviewRest>>>({});

  private seq = 0;
  private cancelledSeq = 0;
  /** 부탁을 보낼 때의 수정 번호. 아직 보내지 않았으면 null: 그때까지 닿는 고침은 밀려 있던 입력이다. */
  private sentAt = $state<number | null>(null);
  /** 답을 기다리는 문서. 보낼 것을 짜는 동안은 아니다. */
  readonly sentDoc = $derived(this.sentAt === null ? null : this.askingDoc);
  /** 답을 기다리는 동안의 알림. */
  private waiting: string = AI_TEXT.asking;
  /** 되돌릴 수 없게 된 고침이 있다고 알린 문서. 한도에 닿은 뒤에는 고칠 때마다 생기므로 한 번만 알린다. */
  private forgotSaid = new Set<DocId>();

  readonly total = $derived(this.shown?.resp.changes.length ?? 0);
  /** 넣을 제안의 수(뺀 것 말고). */
  readonly left = $derived(this.total - this.out.size);
  /** 지금 곳 다음부터 처음 만나는, 넣을 것인데 아직 보지 않은 제안. 없으면 -1. */
  readonly unseen = $derived.by(() => {
    for (let k = 1; k < this.total; k++) {
      const i = (this.at + k) % this.total;
      if (!this.seen.has(i) && !this.out.has(i)) return i;
    }
    return -1;
  });

  constructor(
    private backend: AiBackend,
    /** 그 문서의 일로 알린다. `tail`: 문서를 고친 탓에 거둔 것이라, 그 고침의 답에 덮이지 않게 이어 보인다. */
    private say: (text: string, ms: number, docId: DocId, tail?: boolean) => void,
    private host: AiHost = {},
  ) {}

  /** 입력 막대의 고치기 Enter, 또는 보내는 내용 카드의 Enter. 보내도 되는 것이 아니면 보내지 않고 `hold`로 넘긴다. */
  async send(prompt: string, t: AiTarget): Promise<SendOutcome> {
    if (this.askingDoc !== null) {
      // 짜는 동안이면 곧 카드나 알림이 뜬다.
      if (this.sentDoc !== null) this.say(AI_TEXT.busy, WAIT_MS, this.askingDoc);
      return 'busy';
    }
    if (this.shown) {
      this.say(AI_TEXT.pending, 6000, this.shown.docId);
      return 'pending';
    }
    const { docId } = t;
    if ([...prompt.trim()].length > AI_PROMPT_MAX_CHARS) {
      this.say(AI_TEXT.promptLong, 6000, docId);
      return 'long';
    }
    const my = ++this.seq;
    this.askingDoc = docId;
    this.sentAt = null;
    this.waiting = t.review ? AI_TEXT.reviewing : AI_TEXT.asking;
    try {
      let ready: AiPrepared;
      let verdict: Verdict = 'hold';
      /** 고른 글이나 칸만 살핀다: 나눠 보던 문서의 남은 곳은 그대로다. */
      let picked = false;
      /** 앞뒤 문단을 빼고 다시 짜는 고른 글. */
      let bare: ReturnType<AiTarget['range']> | null = null;
      for (let turn = 1; ; ) {
        await t.settle?.();
        // 기다리는 동안 그만뒀으면 보내지 않는다: 핵심부의 그만두기는 이미 간 요청에만 듣는다.
        if (my <= this.cancelledSeq) return 'cancelled';
        const made = turn === 1 && !bare && t.made?.revision === t.editor.revision ? t.made : null;
        const range = t.range();
        picked = !!(range.to || range.cells);
        ready = made ?? (await this.backend.aiPrepare(docId, prompt, bare ? { ...bare, bare: true } : range));
        if (my <= this.cancelledSeq) return 'cancelled';
        if (ready.state === 'miss') {
          this.say(t.review ? reviewMissText(ready) : missText(ready), 7000, docId);
          return 'missed';
        }
        // 짜는 사이에 문서가 바뀌었으면 아직 아무것도 보내지 않았으니 조용히 처음부터 다시 짠다.
        if (t.editor.revision !== ready.revision) {
          if (turn++ === PREPARE_TURNS) {
            this.say(AI_TEXT.staleAsk, 6000, docId);
            return 'stale';
          }
          bare = null;
          continue;
        }
        if (bare && JSON.stringify(t.range()) !== JSON.stringify(bare)) {
          this.say(AI_TEXT.movedAsk, 6000, docId);
          return 'stale';
        }
        verdict = (t.may ?? pickedOnly)(ready);
        if (verdict !== 'bare' || bare) break;
        bare = range;
      }
      if (verdict !== 'go') {
        this.say('', 1, docId);
        t.hold?.(ready);
        return 'held';
      }
      // 고른 글은 띠를 보지 않고도 보낸다. 거기서 잠긴 문단이 빠진 것은 여기서 말한다.
      if ((ready.kind === 'selection' || ready.kind === 'review') && ready.locked) this.waiting += ` ${AI_TEXT.sendLocked(ready.locked)}`;
      this.say(this.waiting, WAIT_MS, docId);
      const revision = (this.sentAt = ready.revision);
      t.leaving?.();
      const resp = await this.backend.aiSuggest(docId, ready.prepId);
      if (my <= this.cancelledSeq) return 'cancelled';
      if (t.editor.revision !== revision) {
        this.say(AI_TEXT.stale, 5000, docId);
        return 'stale';
      }
      if (t.review && !picked) this.setRest(docId, ready.rest ? { ...ready.rest, more: prompt } : null);
      if (resp.changes.length === 0) {
        const said = t.review ? [AI_TEXT.reviewNothing, picked ? '' : this.restText(docId)].filter(Boolean).join(' ') : resp.note || AI_TEXT.nothing;
        this.say(said, 6000, docId);
        return 'nothing';
      }
      const marks = await this.withRects(docId, revision, marksOf(resp.changes));
      if (my <= this.cancelledSeq) return 'cancelled';
      if (t.editor.revision !== revision) {
        this.say(AI_TEXT.stale, 5000, docId);
        return 'stale';
      }
      const waits = this.host.waits?.(docId);
      this.say(waits ? AI_TEXT[waits] : '', waits ? 8000 : 1, docId);
      t.arrived?.();
      this.at = 0;
      this.out = new Set();
      this.seen = new Set();
      this.drawnAt = Infinity;
      this.shown = { docId, revision, resp, marks, editor: t.editor, settle: t.settle, review: t.review, picked };
      return 'shown';
    } catch (e) {
      if (my <= this.cancelledSeq) return 'cancelled';
      if (e instanceof BackendError) {
        this.say(aiErrorText(e.code, e.message), 6000, docId);
        return e.code === 'AI_STALE' ? 'stale' : e.code === 'AI_CANCELLED' ? 'cancelled' : 'failed';
      }
      this.say(e instanceof Error ? e.message : AI_TEXT.nothing, 6000, docId);
      return 'failed';
    } finally {
      if (my === this.seq) {
        this.askingDoc = null;
        this.sentAt = null;
      }
    }
  }

  /** 요청 중 Esc: 핵심부에 그만두라고 하고 답이 와도 버린다. 그 문서가 기다리는 요청이 없으면 아무것도 하지 않고 false. */
  cancel(docId: DocId | null): boolean {
    if (this.askingDoc === null || this.askingDoc !== docId) return false;
    this.drop(docId, AI_TEXT.cancelled, 4000);
    return true;
  }

  /** 기다리는 부탁을 거두고 알린다. 핵심부에도 그만두라고 하고, 늦게 온 답은 버린다. */
  private drop(docId: DocId, text: string, ms: number, tail = false): void {
    this.cancelledSeq = this.seq;
    this.askingDoc = null;
    this.say(text, ms, docId, tail);
    void this.backend.aiCancel().catch(() => {});
  }

  /** 그 문서를 닫았거나 다시 열었다: 부탁은 그만두고 제안은 거둔다. */
  forget(docId: DocId): void {
    this.cancel(docId);
    this.forgotSaid.delete(docId);
    this.setRest(docId, null);
    if (this.shown?.docId === docId) this.shown = null;
  }

  /** 기다리는 채 다른 문서로 갔다: 어느 문서의 일인지 다시 알린다. */
  remind(): void {
    if (this.askingDoc !== null) this.say(this.waiting, WAIT_MS, this.askingDoc);
  }

  /** 카드가 지금 곳을 화면에 그렸다. 카드를 막 불렀을 때도 불러 읽는 시간을 다시 잰다. */
  drawn(): void {
    if (!this.shown) return;
    this.undrawn();
    this.drawnAt = this.now();
    this.doubted = false;
    const rects = this.shown.marks.find((m) => m.i === this.at && m.rects.length > 0)?.rects;
    if (rects) this.host.reveal?.(rects);
  }

  /** 지금 곳이 화면에서 사라졌다(다른 곳을 그리거나 카드가 물러난다). */
  undrawn(): void {
    this.look();
    this.drawnAt = Infinity;
  }

  /** 창이 앞에 왔거나(true) 뒤로 갔다(false). */
  front(on: boolean): void {
    if (on) this.frontAt = this.now();
    else this.look();
  }

  /**
   * 글쇠나 마우스를 눌렀다. `at`: 누른 때. 읽기 전에 누른 것이 멈춘 화면 탓에 이제야 왔으면 지금부터 다시 잰다. 묵은 때를 싣는
   * 입력기도 있어(M2 조사 7.8) 그린 뒤 한 번만 그렇게 한다: 그런 곳에서도 다시 친 Enter는 듣는다.
   */
  pressedAt(at: number): void {
    const now = this.now();
    if (this.doubted || now - at > STALL_MAX_MS) return;
    const again = (since: number) => {
      if (now - since < READ_MS || at - since >= READ_MS) return since;
      this.doubted = true;
      return now;
    };
    this.drawnAt = again(this.drawnAt);
    this.frontAt = again(this.frontAt);
  }

  private setRest(docId: DocId, rest: ReviewRest | null): void {
    // 문서가 닫힐 때 부르는 쪽은 효과 안이다: 바뀔 것이 없으면 쓰지 않는다.
    if (!rest && !(docId in untrack(() => this.reviewRest))) return;
    const { [docId]: _, ...others } = untrack(() => this.reviewRest);
    this.reviewRest = rest ? { ...others, [docId]: rest } : others;
  }

  private restText(docId: DocId): string {
    const rest = this.reviewRest[docId];
    return rest ? AI_TEXT.reviewLeft(rest.count) : '';
  }

  /** 다음(1)·앞(-1) 곳으로. 끝이면 처음으로 돈다. */
  next(dir: 1 | -1 = 1): void {
    if (this.shown) this.show((this.at + dir + this.total) % this.total);
  }

  /** 그 곳을 빼거나 다시 넣고 카드에 보인다. 종이 위 표시를 누르면 그 차례로 부른다. */
  toggle(i = this.at): void {
    if (!this.shown || this.busy) return;
    const out = new Set(this.out);
    if (!out.delete(i)) out.add(i);
    this.out = out;
    this.show(i);
  }

  /** 검토 카드의 Delete: 넘기고, 아직 보지 않은 곳이 있으면 그리로 간다. 넘긴 곳에서는 다시 받는다. */
  skip(): void {
    const again = this.out.has(this.at);
    this.toggle();
    if (!again && this.unseen !== -1) this.show(this.unseen);
  }

  /**
   * 카드의 Enter. 아직 보지 않은 곳이 있으면 그곳을 보인다. 다 봤으면 빼지 않은 제안의 바뀔 글자만(`edits`) 묶음 하나로 보낸다:
   * 문서 뒤쪽부터 넣어 앞 자리가 밀리지 않게 한다. 거절되면 문서는 그대로이므로 카드를 그대로 둔다. `pressed`: 카드의 단추를 마우스로
   * 눌렀다. 보고 누른 것이니 창이 뒤에 있는 동안 읽은 것도 친다. `here`: 아직 보지 않은 곳은 두고 여태 본 것만 넣는다(검토의 '여기까지
   * 반영').
   */
  async accept(pressed = false, here = false): Promise<AcceptOutcome> {
    const s = this.shown;
    if (pressed) this.frontAt = -Infinity;
    if (!s || this.busy || !this.read()) return 'none';
    this.look();
    const empty = () => {
      this.say(s.review ? AI_TEXT.reviewEmpty : AI_TEXT.empty, 5000, s.docId);
      return 'none' as const;
    };
    if (this.left === 0) return empty();
    if (!here && this.unseen !== -1) {
      this.show(this.unseen);
      return 'next';
    }
    const { total } = this;
    const picked = s.resp.changes.filter((_, i) => !this.out.has(i) && (!here || this.seen.has(i)));
    const left = picked.length;
    if (left === 0) return empty();
    const cmds: EditCmd[] = picked
      .flatMap((c) => c.edits)
      .sort((a, b) => comparePos(b.start, a.start))
      .map((e) => ({ kind: 'ReplaceRange', start: e.start, end: e.end, text: e.text, expect: e.expect }));
    this.busy = true;
    try {
      // 방금 친 글이 아직 가는 중이면 닿은 뒤에 견준다. 아니면 기다리지 않고 곧바로 줄에 넣는다: 이어 친 글이 앞에 서면 제안이 낡는다.
      if (s.editor.owes) await s.settle?.();
      if (this.shown !== s) return 'none';
      const result = s.editor.revision === s.revision ? (await s.editor.tryBatch(cmds)).result : null;
      // 거절됐거나 편집 세션이 아직 없다. 문서가 그대로면 제안도 맞으니 남겨 둔다.
      if (!result && s.editor.revision === s.revision) {
        this.say(AI_TEXT.rejected, 6000, s.docId);
        return 'rejected';
      }
      if (this.shown === s) this.shown = null;
      if (!result) {
        this.say(AI_TEXT.stale, 5000, s.docId);
        return 'stale';
      }
      // 편집 세션도 사라진 기록을 알리지만 이 알림에 덮인다.
      const forgot = result.forgot && !this.forgotSaid.has(s.docId) ? forgotText(result.forgot) : '';
      if (forgot) this.forgotSaid.add(s.docId);
      const more = s.resp.more ? AI_TEXT.moreLeft(s.resp.more) : '';
      const said = s.review ? AI_TEXT.reviewed(left, total) : AI_TEXT.applied(left, total);
      const rest = s.review && !s.picked ? this.restText(s.docId) : '';
      this.say([said, more, rest, forgot].filter(Boolean).join(' '), more || rest || forgot ? 8000 : 5000, s.docId);
      return 'applied';
    } finally {
      this.busy = false;
    }
  }

  /** 카드의 Esc: 카드와 표시만 닫는다(문서·기록 그대로). */
  dismiss(): void {
    const s = this.shown;
    this.shown = null;
    const rest = s?.review && !s.picked ? this.restText(s.docId) : '';
    if (s && rest) this.say(rest, 6000, s.docId);
  }

  /**
   * 문서가 바뀌었다. 답을 기다리는 문서면 부탁을 거둔다: 수정 번호는 되돌려도 앞으로만 가므로 그 답이 쓰일 길이 없다. 카드를 띄운
   * 문서면 제안의 자리가 낡았으니 거둔다. 이 카드가 하는 고침이면 `accept`가 마무리한다.
   */
  docChanged(docId: DocId, revision: number): void {
    if (this.askingDoc === docId && this.sentAt !== null && revision > this.sentAt) return this.drop(docId, AI_TEXT.staleAsk, 6000, true);
    if (this.busy || this.shown?.docId !== docId || revision === this.shown.revision) return;
    this.shown = null;
    this.say(AI_TEXT.stale, 5000, docId, true);
  }

  // ---- 안쪽 ----

  private now(): number {
    return this.host.now?.() ?? performance.now();
  }

  /** 지금 곳을 읽을 만큼 떠 있었다. */
  private read(): boolean {
    return this.now() - Math.max(this.drawnAt, this.frontAt) >= READ_MS;
  }

  /** 여태 읽은 것을 본 것으로 적는다. */
  private look(): void {
    if (this.read()) this.seen = new Set(this.seen).add(this.at);
  }

  private show(i: number): void {
    if (i === this.at) return;
    this.undrawn();
    this.at = i;
  }

  /** 표시마다 네모를 채운다. 못 받은 것은 비워 둔다(카드만으로도 고칠 수 있다). */
  private async withRects(docId: DocId, revision: number, marks: Mark[]): Promise<Mark[]> {
    const rects = await findRects(this.backend, docId, revision, marks.map((m) => m.range));
    return marks.map((m, k) => ({ ...m, rects: rects[k] }));
  }
}

/** 범위마다의 네모. 한 번에 `FIND_RECTS_MAX`곳까지 나눠 묻고, 못 받은 곳은 빈 열이다. */
export async function findRects(
  backend: { docFindRects(docId: DocId, ranges: FindRange[]): Promise<FindRects> },
  docId: DocId,
  revision: number,
  ranges: FindRange[],
): Promise<SelRect[][]> {
  const out: SelRect[][] = [];
  for (let k = 0; k < ranges.length; k += FIND_RECTS_MAX) {
    const part = ranges.slice(k, k + FIND_RECTS_MAX);
    const got = await backend.docFindRects(docId, part).catch(() => null);
    out.push(...(got?.revision === revision && got.rects.length === part.length ? got.rects : part.map(() => [])));
  }
  return out;
}

/** 같은 컨테이너 안 문서 차례(구역 → 문단(칸이면 칸 문단) → 글자). */
function comparePos(a: TextPos, b: TextPos): number {
  const leaf = (p: TextPos) => (p.cell.length ? p.cell[p.cell.length - 1].para : p.para);
  return a.section - b.section || a.para - b.para || leaf(a) - leaf(b) || a.offset - b.offset;
}
