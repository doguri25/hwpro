// 탭마다 하나씩 두는 찾기 상태. 화면 부품·편집 세션·앱에 기대지 않는다(백엔드·문서·커서·시계만 받는다).

import { BackendError } from '../backend';
import { FIND_RECTS_MAX } from '../protocol';
import type { Backend, DocId, EditCmd, FindMatch, FindRange, FindResult, SelRect, TextPos } from '../protocol';
import { docOrder, FindMark, placeKey, type Follow } from './findMarks';
import { parseFindQuery, type FindQuery } from './findQuery';
import { countText as countTextOf, freedText, liveText, NONE_HINT, onEveryPage, placeText, tallyOf, unreadText, whereText, type FindTally } from './findText';

export const FIND_DEBOUNCE_MS = 120;

export interface Timers {
  set(fn: () => void, ms: number): unknown;
  clear(h: unknown): void;
}

const realTimers: Timers = {
  set: (fn, ms) => setTimeout(fn, ms),
  clear: (h) => clearTimeout(h as ReturnType<typeof setTimeout>),
};

export type ReplacePlan =
  /** `same`: 이미 바꿀 말과 같아 두는 곳. */
  | { kind: 'replace'; cmds: EditCmd[]; replaced: number; same: number; locked: number; revision: number; tally: FindTally }
  | { kind: 'nothing'; same: number; locked: number }
  | { kind: 'unread'; rest: string }
  /** 문서가 고쳐지며 빼 둔 `count`곳의 자리를 잃었다. */
  | { kind: 'freed'; count: number }
  /** 계획하는 사이 막대 글이 바뀌었다. */
  | { kind: 'busy' }
  | { kind: 'stale' };

/** 묶음 빈칸과 고정폭 빈칸. 찾기는 보통 빈칸과 같게 본다. */
const HARD_SPACE = /[\u00a0\u2007]/;
const size = (s: string): number => [...s].length;

/**
 * 찾은 곳 하나를 바꾸는 명령들(뒤엣것부터). 찾은 글에 묶음 빈칸이 있고 낱말 수가 그대로면 달라진 낱말만 바꾼다: 사용자가 적은 것은
 * 보통 빈칸이라 통째로 바꾸면 묶음 빈칸이 풀린다.
 */
export function replaceCmds({ start, end, text }: FindMatch, to: string): EditCmd[] {
  const whole: EditCmd[] = [{ kind: 'ReplaceRange', start, end, text: to, expect: text }];
  if (!HARD_SPACE.test(text)) return whole;
  const old = text.split(/[ \u00a0\u2007]/);
  const now = to.split(' ');
  if (old.length !== now.length || old.some((w, i) => w === '' && now[i] !== '')) return whole;
  const cmds: EditCmd[] = [];
  let at = start.offset;
  old.forEach((w, i) => {
    const next = at + size(w);
    if (w !== now[i]) cmds.unshift({ kind: 'ReplaceRange', start: { ...start, offset: at }, end: { ...end, offset: next }, text: now[i], expect: w });
    at = next + 1;
  });
  return cmds.length > 0 ? cmds : whole;
}

/** 실패는 던지지 않는다(문서가 닫히는 중일 수 있다). 백엔드 오류가 아닌 것(코드 잘못)만 다시 던진다. */
function quiet(e: unknown): void {
  if (!(e instanceof BackendError)) throw e;
}

/** 다시 찾지 않아도 되는가(바꿀 말만 다르다). */
const sameFind = (a: FindQuery, b: FindQuery): boolean =>
  a.find === b.find && (['ignoreSpace', 'matchCase', 'wholeWord'] as const).every((k) => a.options[k] === b.options[k]);

export class FindSession {
  query = $state.raw<FindQuery | null>(null);
  result = $state.raw<FindResult | null>(null);
  state = $state<'idle' | 'searching' | 'ready'>('idle');
  /** 지금 차례(result.matches 번호). 없거나, 있던 곳이 고쳐져 다음 곳과의 사이(`gap`)에 서 있으면 -1. */
  current = $state(-1);
  /** 바꾸기에서 뺀 곳(result.matches 번호). */
  excluded = $state.raw<ReadonlySet<number>>(new Set());
  /** 문서가 고쳐지며 자리를 잃어 도로 들어간 뺀 곳의 수. 말하고 나면 0이다. */
  freed = $state(0);
  /** 아는 네모(result.matches 번호 → 네모들). result의 수정 번호 것만. */
  rects = $state.raw<ReadonlyMap<number, SelRect[]>>(new Map());
  /** aria-live 글. */
  live = $state('');
  /** 지금 보이는 쪽(처음과 끝, 0부터). 아직 모르면 null. */
  view = $state.raw<[number, number] | null>(null);

  private readonly backend: Backend;
  private readonly docId: DocId;
  private readonly caret: () => TextPos | null;
  private readonly timers: Timers;
  private timer: unknown = null;
  /** 찾기 요청 세대. 찾을 말·문서가 바뀌거나 clear하면 오른다(늦은 응답을 버린다). */
  private gen = 0;
  /** 세션이 아는 가장 새 수정 번호. */
  private known = 0;
  /** 지금 결과에 대해 네모를 물었거나 묻고 있는 곳과 그때의 쪽(쪽마다 그려지는 것만, 아니면 빈 글). */
  private asked = new Map<number, string>();
  /** 지금 차례가 있는(있던) 곳과, `current`가 -1일 때 그 뒤 첫 곳의 번호. */
  private here: FindMark | null = null;
  private gap = 0;
  /** 뺀 곳들. 지금 찾은 곳이 아닌 것도 들고 있는다(고치던 낱말이 도로 같아지면 도로 뺀다). */
  private marks: FindMark[] = [];
  private disposed = false;

  constructor(backend: Backend, docId: DocId, caret: () => TextPos | null, timers: Timers = realTimers, private readonly follow: Follow = () => null) {
    this.backend = backend;
    this.docId = docId;
    this.caret = caret;
    this.timers = timers;
  }

  get countText(): string {
    const place = this.state === 'ready' ? placeText(this.result?.matches[this.current]) : '';
    return countTextOf(this.current, this.result?.total ?? 0, this.state) + (place && ` · ${place}`);
  }

  /** 막대 아래의 작은 글줄. */
  get whereText(): string {
    return [freedText(this.freed), this.foundText].filter(Boolean).join(' · ');
  }

  private get foundText(): string {
    const r = this.result;
    const q = this.query;
    if (!r || !q) return unreadText(q?.rest ?? '');
    if (r.total === 0 && this.state === 'ready' && !q.options.ignoreSpace && size(q.find) > 1) return unreadText(q.rest) || NONE_HINT;
    return whereText(tallyOf(r.matches, this.view, (i) => this.rects.get(i)), q.options, r.matches.length, r.total, q.rest);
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
    if (prev !== null && sameFind(prev, q)) return;
    this.cancelTimer();
    this.gen++;
    this.forget();
    // 찾는 법만 바꾼 것이면 뺀 곳은 그대로다.
    if (prev !== null && prev.find !== q.find) this.dropMarks();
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
    // 찾은 답이 이 고침의 답을 앞질러 왔으면 지킴이들이 이제야 옮겨졌다.
    if (this.result?.revision === revision) this.place(this.result);
    if (revision <= seen) return;
    if (this.query === null || this.query.find === '') return;
    this.refind();
  }

  /** 차례를 옮긴다(돌아 감기). 찾은 곳이 없으면 null. */
  step(dir: 1 | -1): number | null {
    const r = this.result;
    if (!r || r.matches.length === 0) return null;
    const n = r.matches.length;
    this.turn(r, ((this.current < 0 ? this.gap - (dir === 1 ? 0 : 1) : this.current + dir) + n) % n);
    this.live = liveText(this.current, r.total, true, undefined, r.matches[this.current]);
    return this.current;
  }

  /** 지금 보이는 쪽. */
  see(first: number, last: number): void {
    if (this.view?.[0] !== first || this.view[1] !== last) this.view = [first, last];
  }

  /**
   * 보이는 쪽 [firstPage, lastPage] ±1쪽에 길잡이가 닿고 네모를 모르는 곳을 64개씩 묻는다. 길잡이가 없는 곳은 늘 묻는다. 머리말·꼬리말은
   * 쪽마다 그려지므로 보이는 쪽이 바뀌면 그 쪽들의 것으로 다시 묻는다.
   */
  want(firstPage: number, lastPage: number): void {
    const r = this.result;
    if (this.disposed || !r) return;
    const lo = firstPage - 1;
    const hi = lastPage + 1;
    const pages: [number, number] = [Math.max(0, lo), hi];
    const need: { once: number[]; every: number[] } = { once: [], every: [] };
    r.matches.forEach((m, i) => {
      const every = onEveryPage(m);
      if (m.hidden || this.asked.get(i) === (every ? String(pages) : '')) return;
      if (m.page === null || m.lastPage === null || (m.page <= hi && m.lastPage >= lo)) need[every ? 'every' : 'once'].push(i);
    });
    for (let k = 0; k < need.once.length; k += FIND_RECTS_MAX) void this.askRects(r, need.once.slice(k, k + FIND_RECTS_MAX));
    for (let k = 0; k < need.every.length; k += FIND_RECTS_MAX) void this.askRects(r, need.every.slice(k, k + FIND_RECTS_MAX), pages);
  }

  /** 찾은 곳 하나의 네모(머리말·꼬리말이면 보고 있는 쪽의 것, 거기 없으면 가장 가까운 쪽의 것). 모르면 그 하나만 묻는다. 못 얻으면 빈 열. */
  async rectsFor(i: number): Promise<SelRect[]> {
    const r = this.result;
    if (this.disposed || !r || i < 0 || i >= r.matches.length || r.matches[i].hidden) return [];
    const pages = onEveryPage(r.matches[i]) ? (this.view ?? undefined) : undefined;
    const known = this.rects.get(i);
    if (known && (!pages || known.some((b) => b.page >= pages[0] && b.page <= pages[1]))) return known;
    return (await this.askRects(r, [i], pages))?.[0] ?? [];
  }

  /** 바꾸기 중 찾은 곳을 빼거나 다시 넣는다. 잠긴 곳은 그대로. */
  toggle(i: number): void {
    const r = this.result;
    // 문서가 앞서 나갔으면 이 번호의 자리는 옛 자리다(새 결과가 곧 온다).
    if (!this.replacing || !r || r.revision < this.known || i < 0 || i >= r.matches.length || r.matches[i].locked) return;
    // 풀린 것을 보고 다시 고르는 중이다.
    this.freed = 0;
    const next = new Set(this.excluded);
    const { start } = r.matches[i];
    if (next.delete(i)) {
      this.marks = this.marks.filter((m) => {
        const off = placeKey(m.at() ?? m.start) === placeKey(start);
        if (off) m.release();
        return !off;
      });
    } else {
      next.add(i);
      this.marks.push(new FindMark(start, this.follow));
    }
    this.excluded = next;
  }

  /**
   * 모두 바꾸기 계획. 결과의 수정 번호가 편집 세션 것과 다르면 stale을 돌려주고 다시 찾는다. 받은 것이 전부가 아니면 나머지를 이어 받는다:
   * 앞의 것만 바꾸고 다시 찾으면, 바꿀 말이 찾을 말을 품을 때 바꾼 곳을 또 바꾼다. 이어 받을 때만 기다린다(다 받았으면 Enter를 누른 그 틈에
   * 보내, 바로 탭을 떠나도 바뀐다).
   */
  plan(editorRevision: number): ReplacePlan | Promise<ReplacePlan> {
    const q = this.query;
    const r = this.result;
    if (this.disposed || q === null || q.replace === null || q.find === '') return { kind: 'nothing', same: 0, locked: 0 };
    if (q.rest !== '') return { kind: 'unread', rest: q.rest };
    if (!r || r.revision !== editorRevision) return this.outdated(editorRevision);
    if (this.freed > 0) {
      const count = this.freed;
      this.freed = 0;
      return { kind: 'freed', count };
    }
    return r.matches.length < r.total ? this.gather(q, r) : this.planOf(q, r, r.matches, this.excluded);
  }

  /** 나머지를 이어 받아 계획한다. */
  private async gather(q: FindQuery, r: FindResult): Promise<ReplacePlan> {
    const { excluded } = this;
    const all = [...r.matches];
    while (all.length < r.total) {
      const next = await this.ask(q, all.length);
      if (this.disposed || this.query !== q) return { kind: 'busy' };
      if (next.revision !== r.revision || next.matches.length === 0) return this.outdated(next.revision);
      all.push(...next.matches);
    }
    return this.planOf(q, r, all, excluded);
  }

  /** `excluded`는 `all`의 번호다. */
  private planOf(q: FindQuery, r: FindResult, all: readonly FindMatch[], excluded: ReadonlySet<number>): ReplacePlan {
    const locked = all.filter((m) => m.locked).length;
    const open = all.map((m, i) => ({ m, i })).filter(({ m, i }) => !m.locked && !excluded.has(i));
    const text = q.replace ?? '';
    const take = open.filter(({ m }) => m.text !== text).sort((a, b) => docOrder(b.m.start, a.m.start));
    const same = open.length - take.length;
    if (take.length === 0) return { kind: 'nothing', same, locked };
    const tally = tallyOf(take.map(({ m }) => m), this.view, (k) => this.rects.get(take[k].i));
    return { kind: 'replace', cmds: take.flatMap(({ m }) => replaceCmds(m, text)), replaced: take.length, same, locked, revision: r.revision, tally };
  }

  /** 찾기를 멈추고 모두 잊는다. */
  clear(): void {
    this.cancelTimer();
    this.gen++;
    this.query = null;
    this.forget();
    this.dropMarks();
    this.state = 'idle';
  }

  dispose(): void {
    this.clear();
    this.disposed = true;
  }

  // ---- 안쪽 ----

  /** 결과와 거기 붙은 번호들(차례, 네모, 뺀 곳의 번호)을 잊는다. 뺀 곳의 자리는 `marks`에 남는다. */
  private forget(): void {
    this.result = null;
    this.here?.release();
    this.here = null;
    this.current = -1;
    this.excluded = new Set();
    this.rects = new Map();
    this.asked = new Map();
    this.live = '';
  }

  private dropMarks(): void {
    for (const m of this.marks) m.release();
    this.marks = [];
    this.freed = 0;
  }

  /** `revision`까지 바뀐 문서에서 다시 찾는다. */
  private outdated(revision: number): ReplacePlan {
    this.known = Math.max(this.known, revision);
    this.refind();
    return { kind: 'stale' };
  }

  private ask(q: FindQuery, skip?: number): Promise<FindResult> {
    return this.backend.docFind(this.docId, q.find, Object.keys(q.options).length > 0 ? q.options : undefined, skip);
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
      r = await this.ask(q);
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
    const sameRevision = this.result !== null && this.result.revision === r.revision;
    this.result = r;
    if (!sameRevision) {
      this.rects = new Map();
      this.asked = new Map();
    }
    if (!keepCurrent) this.turn(r, this.firstCurrent(r));
    this.place(r);
    this.state = 'ready';
    this.live = liveText(this.current, r.total, false, tallyOf(r.matches, null));
  }

  /** 차례를 `i`에 둔다. */
  private turn(r: FindResult, i: number): void {
    this.here?.release();
    this.here = i < 0 ? null : new FindMark(r.matches[i].start, this.follow);
    this.current = i;
  }

  /** 지금 차례와 뺀 곳을 `r`의 번호로 옮긴다. 번호가 아니라 자리를 지킨다: 앞에서 하나가 생기거나 없어지면 번호는 밀린다. */
  private place(r: FindResult): void {
    const ids = new Map(r.matches.map((m, i) => [placeKey(m.start), i]));
    const idAt = (p: TextPos) => ids.get(placeKey(p)) ?? -1;
    const kept = this.marks.filter((m) => m.at() !== null);
    this.freed += this.marks.length - kept.length;
    for (const m of this.marks) if (!kept.includes(m)) m.release();
    this.marks = kept;
    this.excluded = new Set(kept.map((m) => idAt(m.at()!)).filter((i) => i >= 0 && !r.matches[i].locked));
    const at = this.here?.at() ?? null;
    if (!this.here || !at) {
      // 셈할 수 없는 고침(되돌리기 따위)이 끼었다: 옛 자리에 있는 것, 없으면 커서 뒤의 것.
      const old = this.here ? idAt(this.here.start) : -1;
      this.turn(r, old >= 0 ? old : this.firstCurrent(r));
      return;
    }
    this.here.start = at;
    this.current = idAt(at);
    const next = r.matches.findIndex((m) => docOrder(m.start, at) > 0);
    this.gap = next < 0 ? r.matches.length : next;
  }

  /** 커서 자리 이후 첫 곳(없으면 처음). 찾은 곳이 없으면 -1. */
  private firstCurrent(r: FindResult): number {
    if (r.matches.length === 0) return -1;
    const c = this.caret();
    if (c === null) return 0;
    const i = r.matches.findIndex((m) => docOrder(m.start, c) >= 0);
    return i < 0 ? 0 : i;
  }

  /**
   * 결과 `r`의 찾은 곳 `idx`들(64개 이하)의 네모를 묻는다. 결과가 바뀌었거나 수정 번호가 다르면 버린다. `pages`는 그 쪽들의 네모만 묻는
   * 것이고, 그사이 다른 쪽을 물었으면 늦은 답은 적어 두지 않는다. 버렸거나 묻지 못했으면 null.
   */
  private async askRects(r: FindResult, idx: number[], pages?: [number, number]): Promise<SelRect[][] | null> {
    const [asked, key] = [this.asked, pages ? String(pages) : ''];
    for (const i of idx) asked.set(i, key);
    const ranges: FindRange[] = idx.map((i) => ({ start: r.matches[i].start, end: r.matches[i].end }));
    let got: SelRect[][] | null = null;
    try {
      const res = await this.backend.docFindRects(this.docId, ranges, pages);
      if (res.docId === this.docId && res.revision === r.revision && res.rects.length === idx.length) got = res.rects;
    } catch (e) {
      quiet(e);
    }
    const mine = (i: number) => asked.get(i) === key;
    if (got === null) idx.filter(mine).forEach((i) => asked.delete(i));
    if (got === null || this.disposed || this.result !== r) return null;
    const next = new Map(this.rects);
    idx.forEach((i, k) => mine(i) && next.set(i, got[k]));
    this.rects = next;
    return got;
  }
}
