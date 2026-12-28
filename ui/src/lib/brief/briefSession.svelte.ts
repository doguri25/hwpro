// 받은 공문의 기한과 할 일(`/공문`). 규칙으로 찾은 기한을 보이고 그 자리로 갈 뿐, 문서를 고치지 않는다. 문서 글을 콘솔에 찍지 않는다.
// 움직임은 메모 목록(`memo/memoSession.svelte.ts`)과 같게 둔다. AI가 정리한 할 일은 그 줄에 붙이거나 줄로 더한다(`briefRows.ts`). 보내는 일은
// `briefAi.svelte.ts`가 한다. 받은 답은 문서마다 메모리에만 두고, 문서를 닫거나 다시 열면 지운다.
import {
  FIND_QUERY_MAX_CHARS,
  type BriefAsk,
  type CaretAt,
  type DocBrief,
  type DocDue,
  type DocDues,
  type DocId,
  type FindOptions,
  type FindRange,
  type FindRects,
  type FindResult,
  type SelRect,
  type TextPos,
} from '../protocol';
import type { BriefAi } from './briefAi.svelte';
import { apart, briefRows, type BriefRow } from './briefRows';
import { BRIEF_TEXT } from './briefText';

/** 이 세션이 쓰는 백엔드 몫. */
export interface BriefBackend {
  docDues(docId: DocId): Promise<DocDues>;
  docFindRects(docId: DocId, ranges: FindRange[]): Promise<FindRects>;
  docCaret(docId: DocId, pos: TextPos): Promise<CaretAt | null>;
  docFind(docId: DocId, query: string, options?: FindOptions): Promise<FindResult>;
}

export interface BriefHost {
  /** `docId`를 주면 그 문서의 일이다: 보고 있지 않으면 이름을 붙인다. */
  say(text: string, ms?: number, docId?: DocId): void;
  /** 밀린 입력이 핵심부에 닿을 때까지 기다린다. */
  settle(docId: DocId): Promise<void>;
  /** 핵심부에 아직 닿지 않았거나 답이 오지 않은 편집이 있는가. */
  pending(docId: DocId): boolean;
  /** 화면이 아는 그 문서의 수정 번호. */
  revision(docId: DocId): number;
  /** 그 네모가 보이게 스크롤한다. */
  reveal(rects: SelRect[]): void;
  /** 커서를 그 자리에 둔다. 보기만 되는 문서라 둘 수 없으면 false. */
  caretAt(pos: TextPos): boolean;
  /** 공문 카드가 화면에 보이는가. 열려 있어도 메모 카드나 설정에 가려져 있으면 거짓이다. */
  seen(): boolean;
}

/** 목록을 띄운 채 문서를 고치면 이만큼 조용한 뒤에 다시 읽는다. */
const REREAD_MS = 600;

/** 같은 줄(날짜 글과 둘째 줄이 같은 기한, 같은 할 일, AI 줄)의 차례. 여럿이면 `was`에 가장 가까운 것, 없으면 -1. */
function sameRow(rows: readonly BriefRow[], row: BriefRow, was: number): number {
  const same = (r: BriefRow): boolean => {
    if (row.kind === 'ask') return r.kind === 'ask' ? r.ask === row.ask : r.kind === 'due' && r.asks.includes(row.ask);
    if (row.kind === 'due') return r.kind === 'due' && r.due.text === row.due.text && r.due.label === row.due.label;
    return r.kind === 'ai';
  };
  return rows.reduce((found, r, i) => (same(r) && (found < 0 || Math.abs(i - was) < Math.abs(found - was)) ? i : found), -1);
}

export class BriefSession {
  /** 띄운 목록. 기한을 앞에, 살펴볼 날짜를 뒤에 둔다. 없으면 카드가 없다. */
  shown = $state.raw<DocDues | null>(null);
  docId = $state<DocId | null>(null);
  at = $state(0);
  /** 지금 기한의 날짜 글 네모. */
  rects = $state.raw<SelRect[]>([]);

  /** 문서마다 받은 AI의 답. 메모리에만 있다. */
  private kept = $state.raw<Readonly<Record<DocId, DocBrief>>>({});
  /** 화면이 아는 이 문서의 수정 번호. */
  private revision = $state(0);
  /** 이 문서의 AI의 답. */
  readonly brief = $derived<DocBrief | null>(this.docId === null ? null : (this.kept[this.docId] ?? null));
  /** AI의 답을 받은 뒤 문서가 바뀌었다. */
  readonly changed = $derived(this.brief !== null && this.brief.revision !== this.revision);
  readonly rows = $derived<BriefRow[]>(this.shown ? briefRows(this.shown.dues, this.brief, this.changed) : []);
  readonly row = $derived<BriefRow | null>(this.rows[this.at] ?? null);
  /** 지금 줄이 규칙이 찾은 날짜면 그것. */
  readonly current = $derived<DocDue | null>(this.row?.kind === 'due' ? this.row.due : null);

  private gen = 0;
  private looked = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;
  /** 문서가 바뀌었는데 아직 다시 읽지 못했다: 목록의 자리가 옛것이다. */
  private stale = false;
  private changes = 0;
  private going = false;

  constructor(
    private backend: BriefBackend,
    private host: BriefHost,
    private ai: Pick<BriefAi, 'waiting' | 'showing' | 'prepare' | 'cancel' | 'forget'>,
  ) {}

  /** 이 문서의 답을 기다린다. */
  get waiting(): boolean {
    return this.docId !== null && this.ai.waiting === this.docId;
  }

  /** 보내는 내용 카드가 떠 있는 동안에는 물러난다: 그 카드에 보인 글만 보인 것으로 친다. */
  get aside(): boolean {
    return this.ai.showing;
  }

  /** `/공문`. 읽었으면(기한이 없어도) 카드를 띄우고 true. AI의 답을 받아 두었으면 보내지 않고 함께 보인다. */
  async open(docId: DocId): Promise<boolean> {
    this.close();
    this.docId = docId;
    const my = this.gen;
    await this.host.settle(docId);
    if (my !== this.gen) return false;
    const read = await this.read();
    if (my !== this.gen) return false;
    if (!read) {
      this.host.say(BRIEF_TEXT.failed, 5000);
      this.docId = null;
      return false;
    }
    void this.look(true);
    return true;
  }

  close(): void {
    this.gen++;
    this.looked++;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.stale = false;
    this.going = false;
    this.shown = null;
    this.docId = null;
    this.at = 0;
    this.rects = [];
  }

  /** 문서 글을 짜서 보내는 내용 카드로 보인다(`/요약`, AI 줄). */
  ask(docId: DocId): Promise<boolean> {
    return this.ai.prepare(docId);
  }

  /** 그 문서의 답을 기다리는 중이면 그만두고 true. */
  giveUp(docId: DocId | null): boolean {
    return this.ai.cancel(docId);
  }

  /** AI의 답이 왔다. AI 줄에서 기다리고 있었으면 처음부터 보이고, 다른 줄을 보고 있었으면 그 줄에 남는다. */
  answered(docId: DocId, brief: DocBrief): void {
    const [row, was] = [this.row, this.at];
    this.kept = { ...this.kept, [docId]: brief };
    const open = !!this.shown && this.docId === docId;
    if (!open || !this.host.seen()) this.host.say(BRIEF_TEXT.arrived, 8000, docId);
    if (!open) return;
    this.at = row && row.kind !== 'ai' ? Math.max(0, sameRow(this.rows, row, was)) : 0;
    // 기다리는 동안 문서를 고치고 있었을 수 있다: 칠만 하고 종이를 옮기지 않는다.
    void this.look(false);
  }

  /** 문서를 닫았거나 다시 열었다: 옛 자리와 받은 답을 지운다. */
  forget(docId: DocId): void {
    this.ai.forget(docId);
    if (this.docId === docId) this.close();
    if (!(docId in this.kept)) return;
    const { [docId]: _, ...rest } = this.kept;
    this.kept = rest;
  }

  /** `i`번 줄로 옮기고 그 자리를 보인다. */
  select(i: number): void {
    const n = this.rows.length;
    if (n === 0) return;
    this.at = Math.max(0, Math.min(n - 1, i));
    void this.look(true);
  }

  /**
   * 지금 줄의 자리에 커서를 두고 닫는다. 목록이 옛것이면 먼저 다시 읽느라 뒤에 답한다.
   * 참이면 닫았다(카드는 초점을 돌려준다). 커서를 둘 수 없으면 그 자리를 다시 보이고 남는다. AI 줄이면 보낼 글을 보인다.
   */
  go(): boolean | Promise<boolean> {
    const row = this.row;
    if (!row || this.going || this.docId === null) return false;
    if (row.kind === 'ai') {
      void this.ask(this.docId);
      return false;
    }
    if (row.kind === 'ask') return this.goAsk(this.docId, row.ask);
    if (this.stale || this.host.pending(this.docId)) return this.goFresh(this.docId, row);
    return this.leave(row.due.start);
  }

  /** AI가 정리한 할 일의 자리(`seek`)로 간다. */
  private goAsk(docId: DocId, ask: BriefAsk): boolean | Promise<boolean> {
    const place = ask.due ?? ask.quote;
    const made = this.brief?.revision;
    if (!ask.grounded || !place || made === undefined) {
      this.host.say(BRIEF_TEXT.ungrounded, 5000);
      return false;
    }
    if (!this.host.pending(docId) && this.host.revision(docId) === made) return this.leave(place.start);
    const my = this.gen;
    this.going = true;
    return this.host.settle(docId).then(async () => {
      const found = my === this.gen ? await this.seek(docId, ask, made) : null;
      if (my !== this.gen) return false;
      this.going = false;
      if (found) return this.leave(found.start);
      this.host.say(BRIEF_TEXT.lost, 5000);
      return false;
    });
  }

  /**
   * 할 일의 지금 자리. 문서가 그때 그대로면 거기 적힌 기한, 없으면 그 일을 하라고 적은 곳(근거)이다. 바뀌었으면 근거 글의 첫 줄을 다시 찾아
   * 처음 자리에 가장 가까운 곳이다. 날짜는 짧아서 그 기한을 지운 뒤에도 시행일자 같은 다른 글과 맞으므로 날짜로는 찾지 않는다. 없으면 null.
   */
  private async seek(docId: DocId, ask: BriefAsk, made: number): Promise<FindRange | null> {
    if (this.host.revision(docId) === made) return ask.due ?? ask.quote ?? null;
    const place = ask.quote;
    if (!place) return null;
    const words = [...(place.text.split(/[\r\n]/).find((l) => l.trim()) ?? '')].slice(0, FIND_QUERY_MAX_CHARS).join('');
    const found = await this.backend.docFind(docId, words, { ignoreSpace: true }).catch(() => null);
    const [first, ...rest] = (found?.matches ?? []).filter((m) => !m.zone);
    if (!first) return null;
    return rest.reduce((best, m) => (apart(m.start, place.start) < apart(best.start, place.start) ? m : best), first);
  }

  private leave(pos: TextPos): boolean {
    if (!this.host.caretAt(pos)) {
      void this.look(true);
      return false;
    }
    this.close();
    return true;
  }

  /** 밀린 편집이 닿기를 기다려 다시 읽고, 같은 기한(날짜 글과 둘째 줄, 차례가 가장 가까운 것)의 새 자리로 간다. */
  private async goFresh(docId: DocId, row: BriefRow & { kind: 'due' }): Promise<boolean> {
    const my = this.gen;
    const was = this.at;
    this.going = true;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    await this.host.settle(docId);
    if (my !== this.gen) return false;
    const read = await this.read();
    if (my !== this.gen) return false;
    this.going = false;
    if (!read) return false;
    const near = this.rows[sameRow(this.rows, row, was)];
    if (near?.kind === 'due') {
      this.at = this.rows.indexOf(near);
      return this.leave(near.due.start);
    }
    // 그 기한이 없어졌다: 다른 자리로 데려가지 않고 새 목록을 보인다.
    void this.look(true);
    return false;
  }

  /** 문서가 바뀌었다: 조용해지면 다시 읽는다. */
  docChanged(docId: DocId, revision: number): void {
    if (!this.shown || docId !== this.docId || revision === this.shown.revision) return;
    this.rects = [];
    this.looked++;
    this.stale = true;
    this.revision = revision;
    this.changes++;
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      const my = this.gen;
      void this.read().then((read) => {
        if (read && my === this.gen) void this.look(false);
      });
    }, REREAD_MS);
  }

  private async read(): Promise<DocDues | null> {
    const my = this.gen;
    if (this.docId === null) return null;
    const changes = this.changes;
    try {
      const d = await this.backend.docDues(this.docId);
      if (my !== this.gen) return null;
      // 묻는 동안 또 바뀌었으면 여전히 옛것이다.
      if (changes === this.changes) this.stale = false;
      // 기한을 먼저, 살펴볼 날짜를 뒤에. 각 단 안은 문서 차례 그대로다.
      const dues = [...d.dues.filter((x) => x.sure), ...d.dues.filter((x) => !x.sure)];
      const next = { ...d, dues };
      // 고른 줄을 따라간다. 없어졌으면 그 차례에 남는다.
      const [chosen, was] = [this.row, this.at];
      this.shown = next;
      this.revision = d.revision;
      const near = chosen ? sameRow(this.rows, chosen, was) : -1;
      this.at = near >= 0 ? near : Math.min(was, this.rows.length - 1);
      return next;
    } catch {
      return null;
    }
  }

  /** 지금 줄의 글 네모를 묻는다. 비면 커서 자리다. */
  private async look(reveal: boolean): Promise<void> {
    const my = ++this.looked;
    const [row, docId, made] = [this.row, this.docId, this.brief?.revision];
    this.rects = [];
    if (!row || row.kind === 'ai' || docId === null) return;
    let place: FindRange | null = null;
    if (row.kind === 'due') place = row.due;
    else if (row.ask.grounded && made !== undefined) {
      place = await this.seek(docId, row.ask, made);
      if (my !== this.looked) return;
    }
    if (!place) return;
    const { start, end } = place;
    let rects = await this.backend.docFindRects(docId, [{ start, end }]).then((r) => r.rects[0] ?? [], () => []);
    if (my !== this.looked) return;
    if (rects.length === 0) {
      const c = await this.backend.docCaret(docId, start).catch(() => null);
      if (my !== this.looked) return;
      if (c) rects = [{ page: c.page, x: c.x, y: c.y, width: 3, height: c.height }];
    }
    this.rects = rects;
    if (reveal && rects.length > 0) this.host.reveal(rects);
  }
}
