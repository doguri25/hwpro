// 탭마다 하나씩 두는 찾기 상태. 화면 부품·편집 세션·앱에 기대지 않는다(백엔드·문서·커서·시계만 받는다).

import { BackendError } from '../backend';
import { FIND_RECTS_MAX } from '../protocol';
import type { Backend, DocId, EditCmd, FindRange, FindResult, SelRect, TextPos } from '../protocol';
import { parseFindQuery, type FindQuery } from './findQuery';
import { countText as countTextOf, liveText } from './findText';

export const FIND_DEBOUNCE_MS = 120;

/** 핵심부 doc_key(caret.rs:117)와 같은 문서 순서: [구역, 문단, (1, 컨트롤, 칸, 문단)*, 0, 글자]. */
function docKey(p: TextPos): number[] {
  const key = [p.section, p.para];
  for (const s of p.cell) key.push(1, s.control, s.cell, s.para);
  key.push(0, p.offset);
  return key;
}

/** 핵심부 doc_key(caret.rs:117)와 같은 문서 순서. */
export function docOrder(a: TextPos, b: TextPos): number {
  const x = docKey(a);
  const y = docKey(b);
  const n = Math.min(x.length, y.length);
  for (let i = 0; i < n; i++) if (x[i] !== y[i]) return x[i] - y[i];
  return x.length - y.length;
}

export interface Timers {
  set(fn: () => void, ms: number): unknown;
  clear(h: unknown): void;
}

const realTimers: Timers = {
  set: (fn, ms) => setTimeout(fn, ms),
  clear: (h) => clearTimeout(h as ReturnType<typeof setTimeout>),
};

export type ReplacePlan =
  | { kind: 'replace'; cmds: EditCmd[]; replaced: number; locked: number; more: boolean; revision: number }
  | { kind: 'nothing'; locked: number }
  | { kind: 'stale' };

/** 실패는 던지지 않는다(문서가 닫히는 중일 수 있다). 백엔드 오류가 아닌 것(코드 잘못)만 다시 던진다. */
function quiet(e: unknown): void {
  if (!(e instanceof BackendError)) throw e;
}

export class FindSession {
  query = $state.raw<FindQuery | null>(null);
  result = $state.raw<FindResult | null>(null);
  state = $state<'idle' | 'searching' | 'ready'>('idle');
  /** 지금 차례(result.matches 번호). 없으면 -1. */
  current = $state(-1);
  /** 바꾸기에서 뺀 곳(result.matches 번호). */
  excluded = $state.raw<ReadonlySet<number>>(new Set());
  /** 아는 네모(result.matches 번호 → 네모들). result의 수정 번호 것만. */
  rects = $state.raw<ReadonlyMap<number, SelRect[]>>(new Map());
  /** aria-live 글. */
  live = $state('');

  private readonly backend: Backend;
  private readonly docId: DocId;
  private readonly caret: () => TextPos | null;
  private readonly timers: Timers;
  private timer: unknown = null;
  /** 찾기 요청 세대. 찾을 말·문서가 바뀌거나 clear하면 오른다(늦은 응답을 버린다). */
  private gen = 0;
  /** 세션이 아는 가장 새 수정 번호. */
  private known = 0;
  /** 지금 결과에 대해 네모를 묻고 있는 곳. */
  private asking = new Set<number>();
  private disposed = false;

  constructor(backend: Backend, docId: DocId, caret: () => TextPos | null, timers: Timers = realTimers) {
    this.backend = backend;
    this.docId = docId;
    this.caret = caret;
    this.timers = timers;
  }

  get countText(): string {
    return countTextOf(this.current, this.result?.total ?? 0, this.state);
  }

  get replacing(): boolean {
    return this.query !== null && this.query.replace !== null;
  }

  /** 막대 글이 바뀌었다. 찾을 말이 바뀌면 120ms 뒤 찾는다. 바꿀 말만 바뀌면 다시 찾지 않는다. */
  setInput(raw: string): void {
    if (this.disposed) return;
    const q = parseFindQuery(raw);
    if (q === null) {
      this.clear();
      return;
    }
    const prev = this.query;
    this.query = q;
    if (prev !== null && prev.find === q.find) return;
    this.cancelTimer();
    this.gen++;
    this.forget();
    if (q.find === '') {
      this.state = 'idle';
      return;
    }
    this.state = 'searching';
    this.timer = this.timers.set(() => {
      this.timer = null;
      void this.run(false);
    }, FIND_DEBOUNCE_MS);
  }

  /** 문서가 바뀌었다(편집·되돌리기·다시 하기·원본으로 되돌리기). 결과보다 새 번호면 곧바로 다시 찾는다. */
  docChanged(revision: number): void {
    if (this.disposed) return;
    const seen = Math.max(this.known, this.result?.revision ?? 0);
    this.known = Math.max(this.known, revision);
    if (revision <= seen) return;
    if (this.query === null || this.query.find === '') return;
    this.refind();
  }

  /** 차례를 옮긴다(돌아 감기). 찾은 곳이 없으면 null. */
  step(dir: 1 | -1): number | null {
    const r = this.result;
    if (!r || r.matches.length === 0) return null;
    const n = r.matches.length;
    this.current = this.current < 0 ? (dir === 1 ? 0 : n - 1) : (this.current + dir + n) % n;
    this.live = liveText(this.current, r.total, true);
    return this.current;
  }

  /** 보이는 쪽 [firstPage, lastPage] ±1쪽에 길잡이가 닿고 네모를 모르는 곳을 64개씩 묻는다. 길잡이가 없는 곳은 늘 묻는다. */
  want(firstPage: number, lastPage: number): void {
    const r = this.result;
    if (this.disposed || !r) return;
    const lo = firstPage - 1;
    const hi = lastPage + 1;
    const need: number[] = [];
    r.matches.forEach((m, i) => {
      if (this.rects.has(i) || this.asking.has(i)) return;
      if (m.page === null || m.lastPage === null || (m.page <= hi && m.lastPage >= lo)) need.push(i);
    });
    for (let k = 0; k < need.length; k += FIND_RECTS_MAX) void this.askRects(r, need.slice(k, k + FIND_RECTS_MAX));
  }

  /** 찾은 곳 하나의 네모. 모르면 그 하나만 묻는다. 못 얻으면 빈 열. */
  async rectsFor(i: number): Promise<SelRect[]> {
    const known = this.rects.get(i);
    if (known) return known;
    const r = this.result;
    if (this.disposed || !r || i < 0 || i >= r.matches.length) return [];
    await this.askRects(r, [i]);
    return this.rects.get(i) ?? [];
  }

  /** 바꾸기 중 찾은 곳을 빼거나 다시 넣는다. 잠긴 곳은 그대로. */
  toggle(i: number): void {
    const r = this.result;
    if (!this.replacing || !r || i < 0 || i >= r.matches.length || r.matches[i].locked) return;
    const next = new Set(this.excluded);
    if (next.has(i)) next.delete(i);
    else next.add(i);
    this.excluded = next;
  }

  /** 모두 바꾸기 계획. 결과의 수정 번호가 편집 세션 것과 다르면 stale을 돌려주고 다시 찾는다. */
  plan(editorRevision: number): ReplacePlan {
    const q = this.query;
    const r = this.result;
    if (this.disposed || q === null || q.replace === null || q.find === '') return { kind: 'nothing', locked: 0 };
    if (!r || r.revision !== editorRevision) {
      this.known = Math.max(this.known, editorRevision);
      this.refind();
      return { kind: 'stale' };
    }
    const locked = r.matches.filter((m) => m.locked).length;
    const take = r.matches
      .map((m, i) => ({ m, i }))
      .filter(({ m, i }) => !m.locked && !this.excluded.has(i))
      .sort((a, b) => docOrder(b.m.start, a.m.start));
    if (take.length === 0) return { kind: 'nothing', locked };
    const text = q.replace;
    const cmds: EditCmd[] = take.map(({ m }) => ({ kind: 'ReplaceRange', start: m.start, end: m.end, text, expect: m.text }));
    return { kind: 'replace', cmds, replaced: cmds.length, locked, more: r.total > r.matches.length, revision: r.revision };
  }

  /** 찾기를 멈추고 모두 잊는다. */
  clear(): void {
    this.cancelTimer();
    this.gen++;
    this.query = null;
    this.forget();
    this.state = 'idle';
  }

  dispose(): void {
    this.clear();
    this.disposed = true;
  }

  // ---- 안쪽 ----

  /** 결과·차례·네모·뺀 곳을 잊는다. */
  private forget(): void {
    this.result = null;
    this.current = -1;
    this.excluded = new Set();
    this.rects = new Map();
    this.asking = new Set();
    this.live = '';
  }

  private cancelTimer(): void {
    if (this.timer !== null) {
      this.timers.clear(this.timer);
      this.timer = null;
    }
  }

  /** 같은 찾을 말로 곧바로 다시 찾는다(문서가 바뀜). 지금 결과는 응답이 올 때까지 둔다. */
  private refind(): void {
    this.cancelTimer();
    this.gen++;
    this.state = 'searching';
    void this.run(true);
  }

  private async run(keepCurrent: boolean): Promise<void> {
    const q = this.query;
    if (this.disposed || q === null || q.find === '') return;
    const g = ++this.gen;
    let r: FindResult;
    try {
      r = await this.backend.docFind(this.docId, q.find);
    } catch (e) {
      quiet(e);
      if (g !== this.gen) return;
      this.forget();
      this.state = 'idle';
      return;
    }
    if (g !== this.gen || this.disposed) return;
    if (r.docId !== this.docId || r.revision < this.known) return;
    this.known = r.revision;
    const prev = this.current;
    const sameRevision = this.result !== null && this.result.revision === r.revision;
    this.result = r;
    if (!sameRevision) {
      this.rects = new Map();
      this.asking = new Set();
      this.excluded = new Set();
    }
    this.current = keepCurrent && prev >= 0 && prev < r.matches.length ? prev : this.firstCurrent(r);
    this.state = 'ready';
    this.live = liveText(this.current, r.total, false);
  }

  /** 커서 자리 이후 첫 곳(없으면 처음). 찾은 곳이 없으면 -1. */
  private firstCurrent(r: FindResult): number {
    if (r.matches.length === 0) return -1;
    const c = this.caret();
    if (c === null) return 0;
    const i = r.matches.findIndex((m) => docOrder(m.start, c) >= 0);
    return i < 0 ? 0 : i;
  }

  /** 결과 `r`의 찾은 곳 `idx`들(64개 이하)의 네모를 묻는다. 결과가 바뀌었거나 수정 번호가 다르면 버린다. */
  private async askRects(r: FindResult, idx: number[]): Promise<void> {
    if (idx.length === 0) return;
    for (const i of idx) this.asking.add(i);
    const asking = this.asking;
    const ranges: FindRange[] = idx.map((i) => ({ start: r.matches[i].start, end: r.matches[i].end }));
    let got: SelRect[][] | null = null;
    try {
      const res = await this.backend.docFindRects(this.docId, ranges);
      if (res.docId === this.docId && res.revision === r.revision && res.rects.length === idx.length) got = res.rects;
    } catch (e) {
      quiet(e);
    }
    for (const i of idx) asking.delete(i);
    if (got === null || this.disposed || this.result !== r) return;
    const next = new Map(this.rects);
    idx.forEach((i, k) => next.set(i, got[k]));
    this.rects = next;
  }
}
