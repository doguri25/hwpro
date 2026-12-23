// 녹음 요약 세션(첫 바퀴 E3). 자동으로 요약하지 않는다: 사용자가 "요약하기"나 `/요약`을 눌렀을 때만 `ai_summarize`를 부른다.
// 받아 적은 글은 화면이 보내지 않는다 — 녹음 번호만 넘기고 핵심부가 가려서 보낸다.
import { BackendError, type AiCancelTarget, type RecStatus, type RecSummary } from '../backend';
import { copyText } from '../edit/copies';
import { localConsentStore, type ConsentStore } from './recSession.svelte';
import { SUMMARY_TEXT, summaryErrorText, summaryInsertText } from './summaryText';

export interface SummaryBackend {
  aiSummarize(recId: string, again?: boolean): Promise<RecSummary>;
  aiCancel(target?: AiCancelTarget): Promise<void>;
  recStatus(since?: number): Promise<RecStatus>;
}

/** idle: 카드 없음. ask: 처음이라 무엇을 보내는지 먼저 보인다. busy: 답을 기다린다. shown: 요약을 보인다. */
export type SummaryPhase = 'idle' | 'ask' | 'busy' | 'shown';

export interface SummaryOptions {
  consent?: ConsentStore;
  /** 클립보드에 쓰기. 기본은 앱의 복사 차례를 지나 `navigator.clipboard`. */
  writeClipboard?: (text: string) => Promise<void>;
}

export class SummarySession {
  phase = $state<SummaryPhase>('idle');
  /** 카드가 다루는 녹음. */
  recId = $state<string | null>(null);
  resp = $state.raw<RecSummary | null>(null);
  /** 무엇을 보내는지 안내를 본 뒤 한 번이라도 보냈다. 아니면 단추 옆에 안내를 보인다. */
  noticed = $state(false);

  private seq = 0;
  private readonly consent: ConsentStore;
  private readonly writeClipboard: (text: string) => Promise<void>;

  constructor(
    private backend: SummaryBackend,
    private say: (text: string, ms?: number) => void,
    opts: SummaryOptions = {},
  ) {
    this.consent = opts.consent ?? localConsentStore('bitgeul.ai.summary.consent');
    this.writeClipboard = opts.writeClipboard ?? copyText;
    this.noticed = this.consent.seen();
  }

  /** 카드가 떠 있어야 하는가. */
  get open(): boolean {
    return this.phase !== 'idle';
  }

  get busy(): boolean {
    return this.phase === 'busy';
  }

  /** `/요약`: 아직 한 번도 보내지 않았으면 카드가 안내와 단추를 먼저 보이고, 아니면 바로 요약한다. */
  request(recId: string): void {
    if (this.busy) return;
    if (this.noticed) return void this.run(recId);
    this.recId = recId;
    this.resp = null;
    this.phase = 'ask';
  }

  /**
   * 요약한다. 만들어 둔 요약이 있으면 핵심부가 보내지 않고 그것을 준다(`again`이면 새로 만든다).
   * 실패하면 알림 한 줄을 내고, 보이던 요약이 있으면 그것으로 돌아간다.
   */
  async run(recId: string, again = false): Promise<boolean> {
    if (this.busy) return false;
    if (this.recId !== recId) this.resp = null;
    this.recId = recId;
    if (!this.noticed) {
      this.noticed = true;
      this.consent.markSeen();
    }
    const mine = ++this.seq;
    this.phase = 'busy';
    try {
      const r = await this.backend.aiSummarize(recId, again);
      if (mine !== this.seq) return false; // 그만뒀다
      this.resp = r;
      this.phase = 'shown';
      return true;
    } catch (e) {
      if (mine !== this.seq) return false;
      const text = await this.failText(recId, e);
      if (mine !== this.seq) return false;
      this.phase = this.resp ? 'shown' : 'idle';
      this.say(text, 6000);
      return false;
    }
  }

  /** 실패한 까닭 한 줄. `REC_BUSY`는 둘이다: 아직 녹음 중이거나, 멈췄는데 받아 적기가 덜 끝났거나. */
  private async failText(recId: string, e: unknown): Promise<string> {
    if (!(e instanceof BackendError)) return SUMMARY_TEXT.failed;
    if (e.code === 'REC_BUSY') {
      const st = await this.backend.recStatus().catch(() => null);
      const recordingThis = st?.recording && st.recId === recId;
      if (st?.recId && !recordingThis) return SUMMARY_TEXT.finishing;
    }
    return summaryErrorText(e.code, e.message);
  }

  /** 받아 적은 글을 고쳤다. 보이던 요약은 그대로 두고 바뀌었다고만 적는다(스스로 다시 보내지 않는다). */
  textChanged(recId: string): void {
    if (this.resp && this.recId === recId) this.resp = { ...this.resp, stale: true };
  }

  /** 기다리던 요약을 그만둔다. 보이던 요약이 있으면(다시 요약하던 중) 그것으로 돌아간다. */
  cancel(): void {
    if (!this.busy) return;
    this.seq++;
    this.phase = this.resp ? 'shown' : 'idle';
    void this.backend.aiCancel('summary').catch(() => {});
    this.say(SUMMARY_TEXT.cancelled, 3000);
  }

  /** 카드를 닫는다. 요약은 녹음 폴더에 남아 있어 다시 열면 보내지 않고 그대로 보인다. */
  close(): void {
    this.cancel();
    this.phase = 'idle';
    this.resp = null;
    this.recId = null;
  }

  /** 문서에 넣는 글과 같은 글을 클립보드로. */
  async copy(): Promise<boolean> {
    if (!this.resp) return false;
    try {
      await this.writeClipboard(summaryInsertText(this.resp));
    } catch {
      this.say(SUMMARY_TEXT.copyFailed, 4000);
      return false;
    }
    this.say(SUMMARY_TEXT.copied, 3000);
    return true;
  }
}
