// 공문 표기 검사(두 번째 바퀴 K1): `/검사`가 핵심부 규칙(`doc_check`)으로 지금 문서를 살피고, 찾은 곳을 하나씩 카드로 보인다.
// 고치기는 찾아 바꾸기와 같은 `ReplaceRange` 묶음이다(되돌리기 한 번, 잠긴 문단은 건너뛰고 센다). 키도 인터넷도 쓰지 않는다.
// 검사한 때와 수정 번호가 다르면 고치지 않고 다시 검사한다. 문서 글을 콘솔에 찍지 않는다.
import {
  FIND_RECTS_MAX,
  type CheckFinding,
  type CheckResult,
  type DocId,
  type EditCmd,
  type EditResult,
  type FindRange,
  type FindRects,
  type SelRect,
} from '../protocol';
import { CHECK_TEXT } from './checkText';

/** 이 세션이 쓰는 백엔드 몫. */
export interface CheckBackend {
  docCheck(docId: DocId): Promise<CheckResult>;
  docFindRects(docId: DocId, ranges: FindRange[]): Promise<FindRects>;
}

/** 고치기에 쓰는 편집 세션 몫(`EditorSession`). */
export interface CheckEditor {
  readonly revision: number;
  applyBatch(cmds: EditCmd[]): Promise<EditResult | null>;
  dispatch(i: { kind: 'undo' }): void;
}

/** 화면이 주는 것(모두 지금 탭의 것). */
export interface CheckHost {
  say(text: string, ms?: number): void;
  /** 편집 세션. 보기만 되는 문서면 null. */
  editor(): CheckEditor | null;
  /** 밀린 입력이 핵심부에 닿을 때까지 기다린다. */
  settle(docId: DocId): Promise<void>;
  /** 찾은 곳이 보이게 스크롤한다. */
  reveal(rects: SelRect[]): void;
}

/** 카드를 띄운 채 손으로 고치면 이만큼 조용한 뒤에 다시 검사한다. */
const RECHECK_MS = 600;

export class CheckSession {
  /** 띄운 결과(찾은 곳이 하나 이상). 없으면 카드가 없다. */
  shown = $state.raw<CheckResult | null>(null);
  /** 지금 보이는 곳의 차례(0부터). */
  at = $state(0);
  /** 찾은 곳 차례 → 네모. 보이는 쪽의 것만 묻는다. */
  rects = $state.raw<ReadonlyMap<number, SelRect[]>>(new Map());
  /** 문서가 바뀌어 `shown`의 자리가 낡았다(다시 검사하는 중). */
  stale = $state(false);
  /** 고치는 중. 그동안 온 Enter는 버린다. */
  busy = $state(false);
  /** 검사한 문서. */
  docId = $state<DocId | null>(null);

  readonly current = $derived<CheckFinding | null>(this.shown?.findings[this.at] ?? null);

  private asking = new Set<number>();
  private gen = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private backend: CheckBackend,
    private host: CheckHost,
  ) {}

  /** 고칠 수 있는 문서인가(보기만이면 카드에 고치기가 없다). */
  get editable(): boolean {
    return this.host.editor() !== null;
  }

  /** 지금 문서에서 이곳을 고칠 수 있는가. */
  fixable(f: CheckFinding): boolean {
    return f.fix !== null && !f.locked && this.editable;
  }

  /** "모두 고치기"가 고칠 곳: 확실하고 잠기지 않은 것. */
  get sure(): CheckFinding[] {
    return this.shown?.findings.filter((f) => f.sure && this.fixable(f)) ?? [];
  }

  /** `/검사`. 살펴보기를 마쳤으면(찾은 곳이 없어도) true. */
  async open(docId: DocId): Promise<boolean> {
    this.close();
    this.docId = docId;
    const my = this.gen;
    await this.host.settle(docId);
    if (my !== this.gen) return false;
    if (!(await this.check(0))) return false;
    if (this.shown) void this.reveal();
    else this.host.say(CHECK_TEXT.nothing, 5000);
    return true;
  }

  /** 카드와 덧그림을 닫는다(문서는 그대로). */
  close(): void {
    this.gen++;
    this.cancelTimer();
    this.shown = null;
    this.docId = null;
    this.forget();
  }

  /** 다음 곳(끝이면 처음)으로. */
  next(dir: 1 | -1 = 1): void {
    const n = this.shown?.findings.length ?? 0;
    if (n === 0 || this.busy) return;
    this.at = (this.at + dir + n) % n;
    void this.reveal();
  }

  /** 지금 곳을 고치고 다음으로 간다. */
  async fix(): Promise<void> {
    const f = this.current;
    if (f && this.fixable(f)) await this.apply([f], this.at, () => (this.shown ? null : CHECK_TEXT.done));
  }

  /** 확실한 곳만 한 묶음으로 고친다. */
  async fixAll(): Promise<void> {
    const list = this.sure;
    const locked = this.shown?.findings.filter((f) => f.sure && f.locked).length ?? 0;
    if (list.length > 0) await this.apply(list, 0, () => CHECK_TEXT.fixedAll(list.length, locked, (this.shown?.total ?? 0) - locked));
  }

  /** 카드에서 누른 되돌리기. 편집이 끝나면 `docChanged`가 와서 다시 검사한다. */
  undo(): void {
    if (!this.busy) this.host.editor()?.dispatch({ kind: 'undo' });
  }

  /** 문서가 바뀌었다. 낡은 자리를 거두고, 조용해지면 다시 검사한다. */
  docChanged(docId: DocId, revision: number): void {
    if (!this.shown || docId !== this.docId || revision === this.shown.revision) return;
    this.stale = true;
    this.cancelTimer();
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.check(this.at).then(
        (ok) => {
          if (ok && !this.shown) this.host.say(CHECK_TEXT.clean, 4000);
        },
        () => {},
      );
    }, RECHECK_MS);
  }

  /** 보이는 쪽 [first, last] ±1쪽에 닿는 곳의 네모를 묻는다(찾기와 같은 규칙). */
  want(first: number, last: number): void {
    const r = this.shown;
    if (!r || this.stale) return;
    const need = r.findings.flatMap((f, i) =>
      this.rects.has(i) || this.asking.has(i) || (f.page !== null && f.lastPage !== null && (f.page > last + 1 || f.lastPage < first - 1)) ? [] : [i],
    );
    for (let k = 0; k < need.length; k += FIND_RECTS_MAX) void this.askRects(r, need.slice(k, k + FIND_RECTS_MAX));
  }

  // ---- 안쪽 ----

  /** 묶음을 보내고 다시 검사한다. `list`는 문서 차례다: 뒤에서부터 넣어 앞 자리가 밀리지 않게 한다. 고친 뒤에는 `at`번째를 보인다. */
  private async apply(list: CheckFinding[], at: number, message: () => string | null): Promise<void> {
    const { docId, shown } = this;
    if (this.busy || docId === null) return;
    this.busy = true;
    try {
      await this.host.settle(docId);
      const ed = this.host.editor();
      // 기다리는 동안 카드가 닫혔다.
      if (!ed || !this.shown || this.docId !== docId) return;
      if (this.shown !== shown || this.stale || ed.revision !== shown.revision) {
        if (await this.check(this.at)) this.host.say(this.shown ? CHECK_TEXT.stale : CHECK_TEXT.clean, 5000);
        void this.reveal();
        return;
      }
      const cmds = [...list]
        .reverse()
        .map((f): EditCmd => ({ kind: 'ReplaceRange', start: f.start, end: f.end, text: f.fix ?? f.text, expect: f.text }));
      // 거절은 편집 세션이 까닭을 알린다.
      const done = (await ed.applyBatch(cmds)) !== null;
      if (!(await this.check(done ? at : this.at))) return;
      const text = done ? message() : null;
      if (text) this.host.say(text, 6000);
      void this.reveal();
    } finally {
      this.busy = false;
    }
  }

  /** 검사해서 결과를 갈아 끼운다. 그사이 닫혔거나 더 새 검사가 떴으면 false. 검사하지 못하면 카드를 닫고 오류를 알린다. */
  private async check(at: number): Promise<boolean> {
    const docId = this.docId;
    if (docId === null) return false;
    this.cancelTimer();
    const my = ++this.gen;
    let r: CheckResult;
    try {
      r = await this.backend.docCheck(docId);
    } catch (e) {
      if (my === this.gen) {
        this.close();
        this.host.say(e instanceof Error ? e.message : String(e), 6000);
      }
      return false;
    }
    if (my !== this.gen) return false;
    this.forget();
    this.at = at < r.findings.length ? at : 0;
    this.shown = r.findings.length > 0 ? r : null;
    return true;
  }

  private forget(): void {
    this.rects = new Map();
    this.asking = new Set();
    this.stale = false;
  }

  private cancelTimer(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
  }

  /** 지금 곳이 보이게 한다. 네모를 모르면 그 하나만 묻는다. */
  private async reveal(): Promise<void> {
    const r = this.shown;
    const i = this.at;
    if (!r) return;
    if (!this.rects.has(i)) await this.askRects(r, [i]);
    const got = this.rects.get(i);
    if (got && this.shown === r && this.at === i && !this.stale) this.host.reveal(got);
  }

  private async askRects(r: CheckResult, idx: number[]): Promise<void> {
    const asking = this.asking;
    for (const i of idx) asking.add(i);
    const res = await this.backend
      .docFindRects(r.docId, idx.map((i) => ({ start: r.findings[i].start, end: r.findings[i].end })))
      .catch(() => null);
    for (const i of idx) asking.delete(i);
    if (!res || res.revision !== r.revision || res.rects.length !== idx.length || this.shown !== r) return;
    const next = new Map(this.rects);
    idx.forEach((i, k) => next.set(i, res.rects[k]));
    this.rects = next;
  }
}
