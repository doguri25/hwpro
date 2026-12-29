// 문서 글이나 붙여 넣은 자료를 통째로 보내는 일(받은 공문 정리, 양식 채우기)의 앞뒤: 짜서(`ai_prepare`, 통신 없음) 보내는 내용 카드로 보이고,
// 카드의 Enter로만 보낸다.
//
// 지키는 것: 카드에 보인 글만 나간다. 나가는 것은 카드에 보인 묶음(`prepId`)이고, 보인 뒤 문서가 바뀌어 다시 짰으면 글자까지 같을 때만
// 보낸다. 다르면 새것을 보이고 다시 묻는다. 카드가 닫혔으면(돌아가기, 이어 친 글, 다른 문서) 보내지 않는다.
// 받은 답은 부르는 쪽에 건넨다(`answered`). 문서 글과 답을 콘솔에 찍지 않는다.
import { BackendError, type AiCancelTarget } from '../backend';
import type { AiPrepared, AiReady, DocId, ErrorCode } from '../protocol';
import { sameShown, type AiPreview } from './aiPreview.svelte';

/** 보내는 일 하나. */
export interface CardJob<T> {
  kind: AiReady['kind'] & AiCancelTarget;
  /** 짠다. 통신은 없다. */
  make(docId: DocId): Promise<AiPrepared>;
  /** 짜 둔 것을 그대로 보낸다. */
  send(docId: DocId, prepId: string): Promise<T>;
  cancel(target: AiCancelTarget): Promise<void>;
  text: { busy: string; blank: string; notDone: string; cancelled: string };
  error(code: ErrorCode, message: string): string;
}

export interface CardHost<T> {
  /** 그 문서의 일을 알린다. 보고 있지 않은 문서면 이름을 붙인다. */
  say(text: string, ms: number, docId: DocId): void;
  /** 밀린 입력이 핵심부에 닿을 때까지 기다린다. */
  settle(docId: DocId): Promise<void>;
  /** 지금을 적어 둔다. 부르면 그 뒤에 글쇠·누름이 없었고 그 문서를 그대로 보고 있는지 답한다. */
  mark(): () => boolean;
  /** 막대에 적힌 글. 카드를 띄운 뒤 달라지면 카드는 닫힌다(`AiPreview.typed`). */
  barText(): string;
  /** 카드를 띄웠다: 글쇠를 듣는 막대로 초점을 옮긴다. */
  opened(): void;
  /** 카드에 보인 글이 떠났다: 답은 부른 카드에서 기다린다. */
  left(): void;
  answered(docId: DocId, answer: T): void;
}

/** 짜는 사이에 문서가 자꾸 바뀌면 이만큼만 다시 해 본다. */
const TURNS = 3;

export class CardSend<T> {
  /** 답을 기다리는 문서. 한 번에 하나만 보낸다. */
  waiting = $state<DocId | null>(null);
  private seq = 0;
  private asks = 0;

  constructor(
    private job: CardJob<T>,
    private view: Pick<AiPreview, 'card' | 'open' | 'close' | 'sent'>,
    private host: CardHost<T>,
  ) {}

  /** 보내는 내용 카드가 이 일로 떠 있다. */
  get showing(): boolean {
    return this.view.card?.ready.kind === this.job.kind;
  }

  /** 문서 글을 짜서 카드로 보인다. 아직 아무것도 나가지 않는다. 그사이 다른 일을 시작했으면 띄우지 않는다. */
  async prepare(docId: DocId): Promise<boolean> {
    if (this.waiting !== null) {
      if (this.waiting !== docId) this.host.say(this.job.text.busy, 5000, docId);
      return false;
    }
    const my = ++this.asks;
    const still = this.host.mark();
    const ready = await this.make(docId);
    if (!ready || my !== this.asks || this.waiting !== null || !still()) return false;
    this.show(docId, ready);
    return true;
  }

  private show(docId: DocId, ready: AiReady): void {
    this.view.open(docId, this.host.barText(), ready);
    this.host.opened();
  }

  /** 짠다. 못 짰으면 알리고 null. */
  private async make(docId: DocId): Promise<AiReady | null> {
    try {
      await this.host.settle(docId);
      const made = await this.job.make(docId);
      if (made.state === 'ready') return made;
      this.host.say(this.job.text.blank, 5000, docId);
    } catch (e) {
      this.fail(docId, e);
    }
    return null;
  }

  /** 보내는 내용 카드의 Enter. */
  async send(): Promise<void> {
    const card = this.view.card;
    if (!card || card.ready.kind !== this.job.kind || this.waiting !== null) return;
    const { docId } = card;
    const my = ++this.seq;
    const still = this.host.mark();
    this.waiting = docId;
    /** 카드를 떠나보낸 뒤로는 그만두었는지만, 그 전에는 카드가 그대로 떠 있는지도 본다. */
    let left = false;
    const live = () => my === this.seq && (left || this.view.card === card);
    const stop = () => void (my === this.seq && (this.waiting = null));
    let ready: AiReady | null = card.ready;
    await this.host.settle(docId).catch(() => {});
    for (let turn = 1; ready; turn++) {
      if (!live()) return stop();
      if (!sameShown(card.ready, ready)) {
        stop();
        // 보인 것과 다른 글이다. 그사이 다른 일을 하고 있으면 카드로 가로막지 않고 알리기만 한다.
        if (!left || still()) return this.show(docId, ready);
        return this.host.say(this.job.error('AI_STALE', ''), 7000, docId);
      }
      if (!left) {
        left = true;
        this.view.sent();
        this.host.left();
      }
      try {
        const answer = await this.job.send(docId, ready.prepId);
        if (!live()) return;
        stop();
        return this.host.answered(docId, answer);
      } catch (e) {
        if (!live()) return;
        // 짠 뒤에 문서가 바뀌어 핵심부가 보내지 않았다: 다시 짜서 보인 글과 같은지 본다.
        if (!(e instanceof BackendError) || e.code !== 'AI_STALE' || turn === TURNS) {
          stop();
          return this.fail(docId, e);
        }
      }
      ready = await this.make(docId);
    }
    stop();
  }

  private fail(docId: DocId, e: unknown): void {
    this.host.say(e instanceof BackendError ? this.job.error(e.code, e.message) : this.job.text.notDone, 7000, docId);
  }

  /** 그 문서의 답을 기다리는 중이면 그만두고 true. */
  cancel(docId: DocId | null): boolean {
    if (docId === null || this.waiting !== docId) return false;
    this.drop();
    this.host.say(this.job.text.cancelled, 3000, docId);
    return true;
  }

  private drop(): void {
    this.seq++;
    this.waiting = null;
    void this.job.cancel(this.job.kind).catch(() => {});
  }

  /** 문서를 닫았거나 다시 열었다: 알리지 않고 거둔다. */
  forget(docId: DocId): void {
    this.asks++;
    if (this.waiting === docId) this.drop();
    if (this.showing && this.view.card?.docId === docId) this.view.close();
  }
}
