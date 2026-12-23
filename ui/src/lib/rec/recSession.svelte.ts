// 녹음 세션(첫 바퀴 E3a, 둘째 판): 시작·멈춤과, 녹음 중 1초마다 `rec_status`로 지난 시간과 새 줄을 받아 쌓는다.
// 멈춘 뒤에도 핵심부가 아직 받아 적거나 바로잡고 있으면(`transcribing`) 끝날 때까지 이어 물어 늦은 줄을 받는다.
// 줄 목록이 통째로 바뀌면(`rev`) 처음부터 다시 받아 한 번에 바꾼다(그 사이 옛 줄을 비우지 않아 화면이 깜박이지 않는다).
// 음성 모델이 없으면 패널의 카드가 묻고 받는다. 녹음 중에 받으면 핵심부가 처음부터 따라잡고, 멈춘 뒤에 받으면 여기서 `rec_transcribe`를 부른다.
// 소리는 화면으로 오지 않는다(핵심부가 받아 쓴다). 받아 적은 글은 패널에만 보이고, 사용자가 "요약하기"(E3)를 눌렀을 때만
// 핵심부가 가려서 AI로 보낸다.
import { BackendError, type RecInfo, type RecItem, type RecLine, type RecOpened, type RecStage, type RecStatus, type RecTail } from '../backend';
import { copyText } from '../edit/copies';
import type { DocId, LineEdit, RecEdited } from '../protocol';
import { MODEL_TEXT } from '../settings/modelText';
import { ModelState, type ModelBackend } from '../settings/modelState.svelte';
import { REC_TEXT, fmtClock, recStartErrorText } from './recText';

export interface RecBackend extends ModelBackend {
  recStart(docId: DocId): Promise<{ recId: string }>;
  recStop(): Promise<RecInfo>;
  recStatus(since?: number): Promise<RecStatus>;
  recTranscribe(recId: string): Promise<RecInfo>;
  recOpen(recId: string): Promise<RecOpened>;
  recEdit(recId: string, edits: LineEdit[], spread: boolean): Promise<RecEdited>;
}

/** 방금 고친 낱말(R3b). `count`는 손수 고친 곳까지, `undo`는 함께 바뀐 곳만 되돌리는 고침. */
export interface WordFix {
  line: number;
  from: string;
  to: string;
  count: number;
  undo: LineEdit[];
}

/** 답의 단계. 옛 핵심부는 주지 않으므로 전사가 도는지와 줄 수로 어림한다. */
function stageOf(r: RecStatus, lines: number): RecStage {
  if (r.stage) return r.stage;
  if (r.transcribing) return r.recording ? 'live' : 'catchup';
  if (lines === 0) return 'off';
  return r.recording ? 'live' : 'done';
}

export type RecState = 'idle' | 'starting' | 'recording' | 'stopping' | 'done';

/** "처음 한 번" 안내를 봤는지 기억하는 곳. */
export interface ConsentStore {
  seen(): boolean;
  markSeen(): void;
}

// 안내의 말이 바뀌면(참석자에게 알리기를 더했다) 이름도 바꿔, 옛 안내를 본 사람에게도 한 번 보인다.
const CONSENT_KEY = 'bitgeul.rec.consent.2';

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
  /** 클립보드에 쓰기. 기본은 앱의 복사 차례를 지나 `navigator.clipboard`. */
  writeClipboard?: (text: string) => Promise<void>;
  /** 음성 모델 상태. 앱은 설정 구역과 함께 쓰는 하나를 넘긴다. */
  model?: ModelState;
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
  /** 아직 확정되지 않은 글. */
  tail = $state.raw<RecTail | null>(null);
  /** 마이크에서 소리가 들어오지 않는다. */
  silent = $state(false);
  /** 전사가 어디까지 왔는가. 첫 답을 받기 전에는 null. */
  stage = $state<RecStage | null>(null);
  /** 글로 바꾼 소리의 끝(ms). 핵심부가 알려 주지 않으면 null. */
  heardMs = $state<number | null>(null);
  /** 줄 목록이 통째로 바뀐 횟수(핵심부가 센 것). */
  rev = $state(0);
  /** 이 녹음의 전사가 처음에는 모델이 없어 쉬었다(나중에 처음부터 따라잡는다). */
  late = $state(false);
  /** 운영체제가 마이크를 막아 시작하지 못했다. */
  denied = $state(false);
  /** 지금 녹음 중인 것의 번호(지난 녹음 목록에서 뺀다). */
  nowId = $state<string | null>(null);
  /** 지난 녹음을 연 것이면 그 녹음(방금 녹음한 것이면 null). */
  opened = $state.raw<RecItem | null>(null);
  /** 모델 받기를 시작하지 못했다는 한 줄. */
  modelNote = $state('');
  /** 방금 고친 낱말의 알림. 다음에 고치거나 때가 지나면 사라진다. */
  fix = $state.raw<WordFix | null>(null);
  /** 받아 적은 글을 고쳤다: 다시 받아 적으면 고친 글이 사라진다. */
  edited = $state(false);
  /** 글을 고쳤을 때(앱이 요약 카드에 알린다). */
  onedit: ((recId: string) => void) | null = null;
  /** 날고 있는 고침. 글을 쓰기(넣기·복사·요약) 전에 기다린다. */
  saving: Promise<unknown> | null = null;
  readonly model: ModelState;
  private readonly ownModel: boolean;

  /** 패널을 닫은 뒤 모델이 놓이면 글로 바꿀 녹음. */
  private owed: string | null = null;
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
    this.writeClipboard = opts.writeClipboard ?? copyText;
    this.ownModel = !opts.model;
    this.model = opts.model ?? new ModelState(backend);
    this.model.onready = () => void this.modelReady();
  }

  /** 패널이 떠 있어야 하는가. */
  get open(): boolean {
    return this.state !== 'idle' || this.denied;
  }

  /** 받아 적을 음성 모델이 없어(받는 중 포함) 이 녹음이 글이 되지 못하고 있다: 패널이 카드로 묻는다. */
  get needModel(): boolean {
    const m = this.model.status;
    if (!m?.available || m.present || (this.stage !== 'off' && this.stage !== 'waiting')) return false;
    return this.recording || (this.state === 'done' && this.lines.length === 0);
  }

  /** 멈춘 녹음을 글로 바꿀 수 있다(아직 글이 없거나 실패했고, 모델이 있다). */
  get canTranscribe(): boolean {
    if (this.state !== 'done' || this.finishing || !this.model.status?.present) return false;
    return this.stage === 'failed' || (this.stage === 'off' && this.lines.length === 0);
  }

  /** 녹음 중(막대 표시용). 멈추는 중도 소리를 받고 있으므로 포함한다. */
  get recording(): boolean {
    return this.state === 'recording' || this.state === 'stopping';
  }

  /** 받아 적은 글 전체(줄마다 한 줄). */
  get transcript(): string {
    return this.lines.map((l) => l.text).filter((t) => t !== '').join('\n');
  }

  /** 받아 적은 글을 고칠 수 있다: 멈췄고, 받아 적기와 바로잡기가 끝났다(바로잡은 글이 줄을 통째로 바꾸므로). */
  get canEdit(): boolean {
    return this.state === 'done' && !this.finishing && this.info !== null && this.lines.length > 0;
  }

  /** 아직 고칠 수 없는 까닭을 알린다. */
  sayWhyNot(): void {
    if (this.finishing) this.say(REC_TEXT.editBusy, 4000);
  }

  /** 한 줄을 고친다. `was`는 고치기 시작할 때 보던 글이다. 고친 것이 낱말이면 핵심부가 다른 줄의 같은 낱말도 바꾼다. */
  async edit(line: number, was: string, text: string): Promise<boolean> {
    if (!this.canEdit || !this.lines[line]) return false;
    // 답을 기다리는 사이 옛 글이 비치지 않게 먼저 바꿔 둔다.
    if (this.lines[line].text === was) this.lines = this.lines.map((l, i) => (i === line ? { ...l, text } : l));
    const r = await this.send([{ line, was, text }], true);
    if (!r) return false;
    if (r !== 'left') this.fix = r.word && { ...r.word, line, undo: r.undo };
    return true;
  }

  /** 함께 바뀐 곳만 되돌린다. 방금 손수 고친 곳은 남는다. */
  async undoFix(): Promise<boolean> {
    const undo = this.fix?.undo ?? [];
    if (!this.canEdit || undo.length === 0) return false;
    if (!(await this.send(undo, false))) return false;
    this.fix = null;
    this.say(REC_TEXT.fixUndone, 4000);
    return true;
  }

  /** 고침을 보내고 답의 줄로 바꾼다. 못 했으면 알리고 저장된 글을 다시 읽는다. 그사이 다른 녹음으로 갔으면 `left`. */
  private async send(edits: LineEdit[], spread: boolean): Promise<RecEdited | 'left' | null> {
    const recId = this.info!.recId;
    const turn = this.turn;
    const run = this.backend.recEdit(recId, edits, spread);
    const settled = run.catch(() => {});
    this.saving = settled;
    try {
      const r = await run;
      this.onedit?.(recId);
      if (turn !== this.turn) return 'left';
      this.edited = true;
      this.setLines(r.lines);
      return r;
    } catch (e) {
      const code = e instanceof BackendError ? e.code : undefined;
      this.say(code === 'REC_BUSY' ? REC_TEXT.editBusy : code === 'BAD_ARGS' ? REC_TEXT.editMoved : REC_TEXT.editFailed, 6000);
      const now = await this.backend.recOpen(recId).catch(() => null);
      if (turn === this.turn) this.setLines(now?.lines ?? this.lines.map((l, i) => ({ ...l, text: edits.find((x) => x.line === i)?.was ?? l.text })));
      return null;
    } finally {
      if (this.saving === settled) this.saving = null;
    }
  }

  private setLines(lines: RecLine[]): void {
    this.lines = lines;
    if (this.info) this.info = { ...this.info, hasTranscript: this.transcript !== '' };
  }

  /** 녹음을 시작한다. 시작했으면 true. 오류는 사용자 말 한 줄로 알리고 false. */
  async start(docId: DocId): Promise<boolean> {
    if (this.state === 'starting' || this.state === 'recording' || this.state === 'stopping') return false;
    const before = { state: this.state, finishing: this.finishing };
    this.stopAsking();
    this.denied = false;
    this.state = 'starting';
    let recId: string;
    try {
      recId = (await this.backend.recStart(docId)).recId;
    } catch (e) {
      // 시작하지 못했으면 보이던 녹음을 그대로 둔다(바로잡는 중이면 이어 묻는다).
      this.state = before.state;
      this.finishing = before.finishing;
      if (this.finishing) this.keepAsking();
      const code = e instanceof BackendError ? e.code : undefined;
      // 권한은 한 줄 알림이 아니라 패널에 남겨 둔다(맥은 설정을 여는 단추와 함께).
      if ((code as string) === 'MIC_DENIED') this.denied = true;
      else {
        // 녹음 중이 아닌데 바쁘면 앞 녹음을 받아 적는 중이다(패널을 닫았어도 이어진다).
        const st = code === 'REC_BUSY' ? await this.backend.recStatus().catch(() => null) : null;
        this.say(st && !st.recording && st.transcribing ? REC_TEXT.startBusy : recStartErrorText(code), 6000);
      }
      return false;
    }
    this.clear();
    this.docId = docId;
    this.nowId = recId;
    this.showConsent = !this.consent.seen();
    if (this.showConsent) this.consent.markSeen();
    this.state = 'recording';
    this.keepAsking();
    void this.model.refresh();
    return true;
  }

  /** 앞 녹음의 것을 비운다. */
  private clear(): void {
    this.state = 'idle';
    this.showConsent = false;
    this.lines = [];
    this.info = null;
    this.docId = null;
    this.ms = 0;
    this.tail = null;
    this.silent = false;
    this.stage = null;
    this.heardMs = null;
    this.rev = 0;
    this.late = false;
    this.denied = false;
    this.nowId = null;
    this.opened = null;
    this.modelNote = '';
    this.fix = null;
    this.edited = false;
  }

  /** 지난 녹음을 멈춘 상태로 연다. 녹음 중이면 열지 않는다. 열었으면 true. */
  async openPast(recId: string): Promise<boolean> {
    if (this.recording || this.state === 'starting') {
      this.say(REC_TEXT.listRecording, 5000);
      return false;
    }
    const turn = this.turn;
    let got: RecOpened;
    let now: RecStatus | null;
    try {
      got = await this.backend.recOpen(recId);
      // 모델이 있는지도 알고 연다: 글이 없는 녹음이면 "글로 받아 적기"가 처음부터 보여야 한다.
      [now] = await Promise.all([this.backend.recStatus(0).catch(() => null), this.model.refresh()]);
    } catch (e) {
      if (turn !== this.turn) return false;
      this.say(e instanceof BackendError && e.code === 'REC_BUSY' ? REC_TEXT.listRecording : REC_TEXT.openFailed, 5000);
      return false;
    }
    if (turn !== this.turn) return false;
    this.stopAsking();
    this.clear();
    const { item, lines } = got;
    this.opened = item;
    this.info = { recId, docId: '', ms: item.ms, hasTranscript: item.hasTranscript };
    this.ms = item.ms;
    this.lines = lines;
    this.stage = lines.length > 0 ? 'done' : 'off';
    this.state = 'done';
    // 핵심부가 바로 그 녹음을 아직 받아 적고 있으면 끝까지 이어 본다.
    if (now?.transcribing && now.recId === recId) {
      this.lines = now.lines ?? lines;
      this.rev = now.rev ?? 0;
      this.stage = stageOf(now, this.lines.length);
      this.heardMs = now.transcribedMs ?? null;
      this.finishing = true;
      this.keepAsking();
    }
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

  /** 새 줄을 받아 쌓는다(목록이 통째로 바뀌었으면 처음부터 다시 받아 바꾼다). 묻는 사이 닫거나 새로 시작했으면 버리고 null. */
  private async pull(): Promise<RecStatus | null> {
    const turn = this.turn;
    let r = await this.backend.recStatus(this.lines.length);
    if (turn !== this.turn) return null;
    const changed = this.lines.length > 0 && (r.rev ?? 0) !== this.rev;
    if (changed) {
      r = await this.backend.recStatus(0);
      if (turn !== this.turn) return null;
    }
    const got = r.lines ?? [];
    if (changed) this.lines = got;
    else if (got.length > 0) this.lines = [...this.lines, ...got];
    this.rev = r.rev ?? 0;
    this.ms = this.info?.ms ?? r.ms; // 멈춘 뒤에는 저장된 길이 그대로
    this.tail = r.tail?.text ? r.tail : null;
    this.silent = r.recording && !!r.silent;
    this.heardMs = r.transcribedMs ?? null;
    this.stage = stageOf(r, this.lines.length);
    if (this.stage === 'live') this.late = false;
    else if (this.stage === 'off' || this.stage === 'waiting') {
      this.late = true;
      // 받는 중인데 아직 모른다(설정에서 받기 시작했거나 앱을 다시 켰다): 물어 두면 `ModelState`가 이어 본다.
      if (this.stage === 'waiting' && !this.model.status?.downloading) void this.model.refresh();
    }
    return r;
  }

  /** 받아 적기가 끝났다. 멈춘 순간에는 글이 없었어도 그 뒤에 왔으면 요약할 수 있다. */
  private finished(): void {
    this.clearTimer();
    this.finishing = false;
    this.tail = null;
    if (this.info && this.lines.length > 0) this.info = { ...this.info, hasTranscript: true };
  }

  /** 카드의 "받기". */
  async getModel(): Promise<void> {
    this.modelNote = '';
    if (!(await this.model.download())) this.modelNote = MODEL_TEXT.failed;
  }

  /** 없던 모델이 놓였다. 녹음 중이면 핵심부가 스스로 따라잡는다. 멈춘 녹음(패널을 닫았어도)은 글로 바꾸게 한다. */
  private async modelReady(): Promise<void> {
    const owed = this.owed;
    this.owed = null;
    if (this.state === 'done') {
      if (this.lines.length === 0) await this.transcribe();
    } else if (this.state === 'idle' && owed !== null) {
      // 닫은 뒤라 보일 곳이 없다. 못 했으면 나중에 다시 할 수 있다.
      await this.backend.recTranscribe(owed).catch(() => {});
    }
  }

  /** 멈춘 녹음을 처음부터 다시 듣고 글로 바꾸게 하고, 끝날 때까지 묻는다. 시작했으면 true. */
  async transcribe(): Promise<boolean> {
    const info = this.info;
    if (this.state !== 'done' || !info || (this.finishing && this.stage !== 'waiting')) return false;
    const turn = this.turn;
    try {
      await this.backend.recTranscribe(info.recId);
    } catch (e) {
      const code = e instanceof BackendError ? e.code : undefined;
      // 바쁘다는 것이 이 녹음 때문이면(핵심부가 먼저 시작했다) 그것을 이어 본다.
      const now = code === 'REC_BUSY' ? await this.backend.recStatus(0).catch(() => null) : null;
      if (turn !== this.turn) return false;
      if (!(now?.transcribing && now.recId === info.recId)) {
        if (code === 'MODEL_MISSING') void this.model.refresh();
        this.say(code === 'REC_BUSY' ? REC_TEXT.transcribeBusy : REC_TEXT.transcribeFailed, 5000);
        return false;
      }
    }
    if (turn !== this.turn) return false;
    this.fix = null;
    this.edited = false;
    this.stage = 'refine';
    this.heardMs = 0;
    this.finishing = true;
    this.keepAsking();
    return true;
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
    this.tail = null;
    this.silent = false;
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
    if (this.info && this.needModel && this.model.status?.downloading) this.owed = this.info.recId;
    this.clear();
    return true;
  }

  /** 받아 적은 글 전체를 클립보드로. 글이 없으면 아무것도 하지 않는다. */
  async copy(): Promise<boolean> {
    if (this.saving) await this.saving;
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
    this.clearTimer();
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
    this.model.onready = null;
    if (this.ownModel) this.model.dispose();
  }
}
