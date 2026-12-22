// 녹음 세션(첫 바퀴 E3a): 시작·멈춤과, 녹음 중 1초마다 `rec_status`로 지난 시간과 새 줄을 받아 쌓는다.
// 멈춘 뒤에도 핵심부가 아직 받아 적고 있으면(`transcribing`) 끝날 때까지 이어 물어 늦은 줄을 받는다.
// 소리는 화면으로 오지 않는다(핵심부가 받아 쓴다). 받아 적은 글은 패널에만 보이고, 사용자가 "요약하기"(E3)를 눌렀을 때만
// 핵심부가 가려서 AI로 보낸다.
import { BackendError, type RecInfo, type RecLine, type RecStatus } from '../backend';
import type { DocId } from '../protocol';
import { REC_TEXT, fmtClock, recStartErrorText } from './recText';

export interface RecBackend {
  recStart(docId: DocId): Promise<{ recId: string }>;
  recStop(): Promise<RecInfo>;
  recStatus(since?: number): Promise<RecStatus>;
}

export type RecState = 'idle' | 'starting' | 'recording' | 'stopping' | 'done';

/** "처음 한 번" 안내를 봤는지 기억하는 곳. */
export interface ConsentStore {
  seen(): boolean;
  markSeen(): void;
}

const CONSENT_KEY = 'bitgeul.rec.consent';

export function localConsentStore(key = CONSENT_KEY): ConsentStore {
  return {
    seen() {
      try {
        return localStorage.getItem(key) === '1';
      } catch {
        return false;
      }
    },
    markSeen() {
      try {
        localStorage.setItem(key, '1');
      } catch {
        /* 저장하지 못하면 다음에 또 보일 뿐이다 */
      }
    },
  };
}

export interface RecOptions {
  /** 상태를 묻는 간격(밀리초). 기본 1초. */
  pollMs?: number;
  consent?: ConsentStore;
  /** 클립보드에 쓰기. 기본은 `navigator.clipboard`. */
  writeClipboard?: (text: string) => Promise<void>;
}

export class RecSession {
  state = $state<RecState>('idle');
  /** 지난 시간(밀리초). */
  ms = $state(0);
  lines = $state.raw<RecLine[]>([]);
  /** 처음 녹음이라 안내를 보이는 중. */
  showConsent = $state(false);
  docId = $state<DocId | null>(null);
  info = $state.raw<RecInfo | null>(null);
  /** 멈췄지만 받아 적기가 아직 끝나지 않았다: 늦은 줄이 더 온다. 요약은 끝난 뒤에 한다. */
  finishing = $state(false);

  /** 시작·닫기·내리기마다 는다. 그 전에 보낸 물음의 답은 버린다. */
  private turn = 0;
  private timer: ReturnType<typeof setInterval> | null = null;
  private polling = false;
  private readonly pollMs: number;
  private readonly consent: ConsentStore;
  private readonly writeClipboard: (text: string) => Promise<void>;

  constructor(
    private backend: RecBackend,
    private say: (text: string, ms?: number) => void,
    opts: RecOptions = {},
  ) {
    this.pollMs = opts.pollMs ?? 1000;
    this.consent = opts.consent ?? localConsentStore();
    this.writeClipboard = opts.writeClipboard ?? ((t) => navigator.clipboard.writeText(t));
  }

  /** 패널이 떠 있어야 하는가. */
  get open(): boolean {
    return this.state !== 'idle';
  }

  /** 녹음 중(막대 표시용). 멈추는 중도 소리를 받고 있으므로 포함한다. */
  get recording(): boolean {
    return this.state === 'recording' || this.state === 'stopping';
  }

  /** 받아 적은 글 전체(줄마다 한 줄). */
  get transcript(): string {
    return this.lines.map((l) => l.text).join('\n');
  }

  /** 녹음을 시작한다. 시작했으면 true. 오류는 사용자 말 한 줄로 알리고 false. */
  async start(docId: DocId): Promise<boolean> {
    if (this.state === 'starting' || this.state === 'recording' || this.state === 'stopping') return false;
    this.stopAsking();
    this.state = 'starting';
    try {
      await this.backend.recStart(docId);
    } catch (e) {
      this.state = 'idle';
      this.say(recStartErrorText(e instanceof BackendError ? e.code : undefined), 6000);
      return false;
    }
    this.docId = docId;
    this.ms = 0;
    this.lines = [];
    this.info = null;
    this.showConsent = !this.consent.seen();
    if (this.showConsent) this.consent.markSeen();
    this.state = 'recording';
    this.keepAsking();
    return true;
  }

  /** 한 번 묻는다(녹음 중이거나, 멈춘 뒤 받아 적기를 마무리하는 중일 때). 앞의 물음이 끝나기 전에는 겹쳐 부르지 않는다. */
  async poll(): Promise<void> {
    if (this.polling || !(this.state === 'recording' || this.finishing)) return;
    this.polling = true;
    try {
      const r = await this.pull();
      if (r && this.finishing && !r.transcribing) this.finished();
    } catch {
      /* 한 번 못 받아도 다음에 다시 묻는다 */
    } finally {
      this.polling = false;
    }
  }

  /** 새 줄을 받아 쌓는다. 묻는 사이 닫거나 새로 시작했으면 버리고 null. */
  private async pull(): Promise<RecStatus | null> {
    const turn = this.turn;
    const r = await this.backend.recStatus(this.lines.length);
    if (turn !== this.turn) return null;
    this.ms = this.info?.ms ?? r.ms; // 멈춘 뒤에는 저장된 길이 그대로
    const more = r.lines ?? [];
    if (more.length > 0) this.lines = [...this.lines, ...more];
    return r;
  }

  /** 받아 적기가 끝났다. 멈춘 순간에는 글이 없었어도 그 뒤에 왔으면 요약할 수 있다. */
  private finished(): void {
    this.clearTimer();
    this.finishing = false;
    if (this.info && this.lines.length > 0) this.info = { ...this.info, hasTranscript: true };
  }

  /** 녹음을 멈춘다. */
  async stop(): Promise<boolean> {
    if (this.state !== 'recording') return false;
    this.state = 'stopping';
    this.clearTimer();
    // 지금 도는 물음이 있으면 끝나기를 기다린다(줄이 겹쳐 쌓이지 않게).
    while (this.polling) await new Promise((r) => setTimeout(r, 5));
    try {
      this.info = await this.backend.recStop();
    } catch (e) {
      if (e instanceof BackendError && e.code === 'BAD_ARGS') {
        this.state = 'idle'; // 이미 멈춰 있었다
      } else {
        this.state = 'recording';
        this.keepAsking();
        this.say(REC_TEXT.stopFailed, 6000);
      }
      return false;
    }
    this.ms = this.info.ms;
    // 멈추는 사이 전사기가 낸 줄을 받는다. 아직 받아 적는 중이면(핵심부는 20초까지만 기다린다) 끝날 때까지 이어 묻는다.
    try {
      const r = await this.pull();
      if (r?.transcribing) {
        this.finishing = true;
        this.keepAsking();
      } else if (r) this.finished();
    } catch {
      /* 못 받아도 저장은 끝났다 */
    }
    this.state = 'done';
    return true;
  }

  /** 패널을 닫는다. 녹음 중이면 닫지 않고 false(알림 한 줄). */
  close(): boolean {
    if (this.state === 'recording' || this.state === 'stopping' || this.state === 'starting') {
      this.say(REC_TEXT.stillRecording, 4000);
      return false;
    }
    this.stopAsking();
    this.state = 'idle';
    this.showConsent = false;
    this.lines = [];
    this.info = null;
    this.docId = null;
    this.ms = 0;
    return true;
  }

  /** 받아 적은 글 전체를 클립보드로. 글이 없으면 아무것도 하지 않는다. */
  async copy(): Promise<boolean> {
    const text = this.transcript;
    if (text === '') return false;
    try {
      await this.writeClipboard(text);
    } catch {
      this.say(REC_TEXT.copyFailed, 4000);
      return false;
    }
    this.say(REC_TEXT.copied, 3000);
    return true;
  }

  /** 지난 시간 글. */
  get clock(): string {
    return fmtClock(this.ms);
  }

  private keepAsking(): void {
    this.timer = setInterval(() => void this.poll(), this.pollMs);
  }

  /** 묻기를 그치고, 날고 있는 물음의 답도 버린다. */
  private stopAsking(): void {
    this.clearTimer();
    this.finishing = false;
    this.turn++;
  }

  private clearTimer(): void {
    if (this.timer !== null) clearInterval(this.timer);
    this.timer = null;
  }

  /** 앱을 내릴 때. */
  dispose(): void {
    this.stopAsking();
  }
}
