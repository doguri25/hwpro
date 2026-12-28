// 메모 목록(`/메모`)과 달기 카드. 고치거나 지우지 않는다. 문서 글을 콘솔에 찍지 않는다.
import type { DocId, DocMemos, FindRange, FindRects, CaretAt, Memo, NoMemo, SelRect, TextPos } from '../protocol';
import type { TextRange } from './wordAt';
import { MEMO_TEXT } from './memoText';

/** 달기의 답: 달았거나, 고른 글이 없거나, 달 수 없는 까닭이거나, 너무 길거나, 모두 보기이거나, 실패(까닭은 편집 세션이 알린다). */
export type MemoAdd = 'added' | 'pick' | NoMemo | 'long' | 'grid' | 'failed';
/** 달 자리: 고른 글이나 커서가 닿은 낱말, 고른 글만, 또는 그 범위. */
export type MemoTarget = 'word' | 'selection' | TextRange;
/** 달기 카드를 열 때의 자리. `quote`는 고른 글이다. */
export type MemoDraftAt = TextRange & { quote: string; revision: number };
export type MemoAsk = MemoDraftAt | { why: NoMemo };

/** 이 세션이 쓰는 백엔드 몫. */
export interface MemoBackend {
  docMemos(docId: DocId): Promise<DocMemos>;
  docFindRects(docId: DocId, ranges: FindRange[]): Promise<FindRects>;
  docCaret(docId: DocId, pos: TextPos): Promise<CaretAt | null>;
}

export interface MemoHost {
  say(text: string, ms?: number): void;
  /** 묻지 않은 안내 글: 그 문서를 보고 있고 알림 자리가 비었을 때 뜬다. */
  hint(text: string, ms: number, docId: DocId): void;
  /** 그 안내를 거둔다(목록을 열었으니 알릴 것이 없다). */
  unhint?(docId: DocId): void;
  /** 밀린 입력이 핵심부에 닿을 때까지 기다린다. */
  settle(docId: DocId): Promise<void>;
  /** 그 네모가 보이게 스크롤한다. */
  reveal(rects: SelRect[]): void;
  /** 커서를 그 자리에 둔다. 보기만 되는 문서면 아무 일도 없다. */
  caretAt(pos: TextPos): void;
  /** 그 문서에 메모를 단다. */
  add(docId: DocId, text: string, target: MemoTarget): Promise<MemoAdd>;
}

/** 목록을 띄운 채 문서를 고치면 이만큼 조용한 뒤에 다시 읽는다. */
const REREAD_MS = 600;

export class MemoSession {
  /** 띄운 목록(메모가 하나 이상). 없으면 카드가 없다. */
  shown = $state.raw<DocMemos | null>(null);
  docId = $state<DocId | null>(null);
  /** 띄운 달기 카드. `range`가 null이면 그사이 문서를 고쳐 옛 자리를 버린 것이다. */
  draft = $state.raw<{ range: TextRange | null; quote: string; revision: number } | null>(null);
  /** 달기 카드에 적는 글(카드가 다른 카드에 자리를 내주어도 남는다). */
  text = $state('');
  private adding = false;
  at = $state(0);
  /** 지금 메모가 걸린 글의 네모. */
  rects = $state.raw<SelRect[]>([]);

  readonly current = $derived<Memo | null>(this.shown?.memos[this.at] ?? null);

  /** 막 열었을 때 센 메모 수(명령 목록에 `/메모` 줄을 보일지 정한다). */
  counts = $state.raw<Readonly<Record<DocId, number>>>({});

  private told = new Set<DocId>();
  private gen = 0;
  private looked = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private backend: MemoBackend,
    private host: MemoHost,
  ) {}

  /** 막 연 문서에 메모가 있으면 한 번 알린다. */
  async tell(docId: DocId): Promise<void> {
    if (this.told.has(docId)) return;
    this.told.add(docId);
    const n = await this.backend.docMemos(docId).then((m) => m.total, () => 0);
    this.counts = { ...this.counts, [docId]: n };
    if (n > 0 && this.docId !== docId) this.host.hint(MEMO_TEXT.opened(n), 6000, docId);
  }

  /** 문서를 파일에서 다시 열었다: 띄운 목록을 닫고, 다시 준비되면 새로 센다. */
  forget(docId: DocId): void {
    this.told.delete(docId);
    const { [docId]: _, ...rest } = this.counts;
    this.counts = rest;
    if (this.docId === docId) this.close();
  }

  /** `/메모`. 읽었으면(메모가 없어도) true. */
  async open(docId: DocId): Promise<boolean> {
    this.close();
    this.told.add(docId);
    this.host.unhint?.(docId);
    this.docId = docId;
    const my = this.gen;
    await this.host.settle(docId);
    if (my !== this.gen) return false;
    const ok = await this.read();
    if (my !== this.gen) return false;
    if (!ok) this.host.say(MEMO_TEXT.failed, 5000);
    else if (!this.shown) this.host.say(MEMO_TEXT.none, 4000);
    if (!this.shown) this.docId = null;
    else void this.look(true);
    return ok;
  }

  close(): void {
    this.gen++;
    this.looked++;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.shown = null;
    this.docId = null;
    this.draft = null;
    this.text = '';
    this.at = 0;
    this.rects = [];
  }

  /** 메모를 하나 달았다. 센 수는 `/메모`가 달 수 없을 때 목록을 보일지 가른다. */
  added(docId: DocId): void {
    this.counts = { ...this.counts, [docId]: (this.counts[docId] ?? 0) + 1 };
  }

  /** 달기 카드를 연다. 달 글은 종이에 보인다. */
  compose(docId: DocId, { start, end, quote, revision }: MemoDraftAt): void {
    const kept = this.docId === docId ? this.text : '';
    this.close();
    this.text = kept;
    this.docId = docId;
    this.draft = { range: { start, end }, quote, revision };
    const my = ++this.looked;
    void this.backend.docFindRects(docId, [{ start, end }]).then(
      (r) => {
        if (my === this.looked) this.rects = r.rects[0] ?? [];
      },
      () => {},
    );
  }

  /** 카드의 글을 단다. 달았으면 카드를 닫고 true. 못 달았으면 까닭을 말하고 적은 글을 둔다. */
  async submit(): Promise<boolean> {
    const [draft, docId, text] = [this.draft, this.docId, this.text];
    if (!draft || docId === null || this.adding || text.trim() === '') return false;
    this.adding = true;
    const my = this.gen;
    const done = await this.host.add(docId, text, draft.range ?? 'selection').finally(() => (this.adding = false));
    if (done !== 'failed') this.host.say(MEMO_TEXT.added[done], 5000);
    if (done !== 'added') return false;
    this.added(docId);
    if (my === this.gen) this.close();
    return true;
  }

  /** `i`번 메모로 옮기고 그 자리를 보인다. */
  select(i: number): void {
    const n = this.shown?.memos.length ?? 0;
    if (n === 0) return;
    this.at = Math.max(0, Math.min(n - 1, i));
    void this.look(true);
  }

  /** 지금 메모의 자리에 커서를 두고 닫는다. 갈 수 없는 자리면 false이고 닫지 않는다. */
  go(): boolean {
    const m = this.current;
    if (!m?.start) return false;
    const to = m.start;
    this.close();
    this.host.caretAt(to);
    return true;
  }

  /** 문서가 바뀌었다: 조용해지면 자리를 다시 읽는다. */
  docChanged(docId: DocId, revision: number): void {
    if (this.draft?.range && docId === this.docId && revision !== this.draft.revision) {
      this.looked++;
      this.rects = [];
      this.draft = { ...this.draft, range: null };
    }
    if (!this.shown || docId !== this.docId || revision === this.shown.revision) return;
    this.rects = [];
    this.looked++;
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      const my = this.gen;
      void this.read().then((ok) => {
        if (!ok || my !== this.gen) return;
        if (this.shown) void this.look(false);
        else this.close();
      });
    }, REREAD_MS);
  }

  private async read(): Promise<boolean> {
    const my = this.gen;
    if (this.docId === null) return false;
    try {
      const m = await this.backend.docMemos(this.docId);
      if (my !== this.gen) return false;
      this.shown = m.memos.length > 0 ? m : null;
      this.at = Math.min(this.at, Math.max(0, m.memos.length - 1));
      return true;
    } catch {
      return false;
    }
  }

  /** 지금 메모가 걸린 글의 네모를 묻는다. 걸린 글이 없으면 커서 자리다. */
  private async look(reveal: boolean): Promise<void> {
    const my = ++this.looked;
    const [m, docId] = [this.current, this.docId];
    this.rects = [];
    if (!m?.start || !m.end || docId === null) return;
    const { start, end } = m;
    let rects = m.quote === '' ? [] : await this.backend.docFindRects(docId, [{ start, end }]).then((r) => r.rects[0] ?? [], () => []);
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
