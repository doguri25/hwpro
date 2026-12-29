// 메모 목록(`/메모`: 보기, 고치기, 지우기)과 달기 카드. 문서 글을 콘솔에 찍지 않는다.
import type { DocId, DocMemos, FindRange, FindRects, CaretAt, Memo, MemoFixed, NoMemo, SelRect, TextPos } from '../protocol';
import type { TextRange } from './wordAt';
import { MEMO_TEXT } from './memoText';

/** 달기의 답: 달았거나, 고른 글이 없거나, 달 수 없는 까닭이거나, 너무 길거나, 모두 보기이거나, 실패(까닭은 편집 세션이 알린다). */
export type MemoAdd = 'added' | 'pick' | NoMemo | 'long' | 'grid' | 'changed' | 'failed';
/** 고치기와 지우기의 답: 했거나, 할 수 없는 까닭이거나, 그 메모가 없어졌거나, 너무 길거나, 모두 보기이거나, 고칠 수 없는 문서이거나, 실패. */
export type MemoChange = 'changed' | MemoFixed | 'gone' | 'long' | 'grid' | 'readonly' | 'failed';
/** 카드를 열 때 고른 자리. 뒤의 고침을 따라가며, 셈할 수 없게 됐으면(되돌리기 뒤 등) `at()`이 null이다. */
export interface MemoPlace {
  at(): TextRange | null;
  release(): void;
}
/** 달기 카드의 자리와 그때 고른 글. `revision`은 그 자리를 읽은 때의 것이다. */
export type MemoDraftAt = { place: MemoPlace; quote: string; revision: number };
/** 달 자리: 고른 글(없으면 커서가 닿은 낱말), 또는 카드가 지키는 자리. */
export type MemoTarget = 'word' | MemoDraftAt;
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
  /** 그 문서의 메모를 고치거나(`text`) 지운다(null). */
  change(docId: DocId, memo: Memo, text: string | null): Promise<MemoChange>;
  /** 그 문서의 마지막 고침을 되돌린다. */
  undo(docId: DocId): void;
  /** 지금 고른 글을 달 자리로 묻는다. 고른 글이 없으면 null. */
  target(docId: DocId): Promise<MemoAsk | null>;
  /** 그 문서를 보고 있나. */
  viewing(docId: DocId): boolean;
  /** 보고 있지 않은 문서에서 못 한 일을 이름과 함께 알린다. */
  missed(docId: DocId, text: string, ms?: number): void;
}

/** 목록을 띄운 채 문서를 고치면 이만큼 조용한 뒤에 다시 읽는다. */
const REREAD_MS = 600;

export class MemoSession {
  /** 띄운 목록(메모가 하나 이상). 없으면 카드가 없다. */
  shown = $state.raw<DocMemos | null>(null);
  docId = $state<DocId | null>(null);
  /** 띄운 달기 카드. */
  draft = $state.raw<MemoDraftAt | null>(null);
  /** 달기 카드에 적는 글. */
  text = $state('');
  /** 목록에서 고치는 중인 메모. 글은 `words`에 적는다. */
  editing = $state.raw<Memo | null>(null);
  words = $state('');
  /** 고치거나 지우는 중이다. 겹친 것을 막는다. */
  private changing = false;
  /** 내린 카드에 적던 글(문서마다). Esc, 달기 성공, 문서 닫기로만 버린다. */
  private kept = new Map<DocId, string>();
  /** 고치다 내린 글(문서마다 하나). 그 메모를 다시 고치면 이어 적는다. Esc, 고치기 성공, 문서 닫기로만 버린다. */
  private keptEdit = new Map<DocId, { number: number; words: string }>();
  /** 달리는 중인 문서. 같은 문서의 겹친 달기만 막는다. */
  private adding = new Set<DocId>();
  /** 이때 전에 온 카드의 Enter 하나는 삼킨다: 되살린 글이나 바뀐 자리를 아직 보지 못했다. 0이면 없다. */
  private holdUntil = 0;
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
    else if (this.kept.has(docId)) this.host.say(MEMO_TEXT.kept, 6000);
    else if (!this.shown) this.host.say(MEMO_TEXT.none, 4000);
    if (!this.shown) this.docId = null;
    else void this.look(true);
    return ok;
  }

  /** 카드를 내린다. 적던 글은 문서에 남긴다. */
  close(): void {
    if (this.draft && this.docId !== null) {
      if (this.text.trim() === '') this.kept.delete(this.docId);
      else this.kept.set(this.docId, this.text);
      this.draft.place.release();
    }
    if (this.unsaved) this.keptEdit.set(this.docId!, { number: this.editing!.number, words: this.words });
    this.gen++;
    this.looked++;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.shown = null;
    this.docId = null;
    this.draft = null;
    this.editing = null;
    this.text = '';
    this.words = '';
    this.at = 0;
    this.rects = [];
  }

  /** 다른 카드에 자리를 내준다. 적던 글이 있으면 남았다고 알린다. */
  yield(): void {
    const left = this.draft && this.text.trim() !== '' ? MEMO_TEXT.kept : this.unsaved ? MEMO_TEXT.keptEdit : null;
    this.close();
    if (left !== null) this.host.say(left, 6000);
  }

  /** 고치는 칸에 아직 적지 않은 글이 있나. */
  private get unsaved(): boolean {
    return this.docId !== null && this.editing !== null && this.words.trim() !== '' && this.words !== this.editing.text;
  }

  /** Esc: 적던 글을 버리고 닫는다. */
  discard(): void {
    if (this.draft) this.text = '';
    this.close();
  }

  /** 문서를 닫았다. */
  drop(docId: DocId): void {
    if (this.docId === docId) this.close();
    this.kept.delete(docId);
    this.keptEdit.delete(docId);
  }

  /** 그 문서에 적던 메모가 있나. */
  hasKept(docId: DocId): boolean {
    return this.kept.has(docId) || (this.draft !== null && this.docId === docId && this.text.trim() !== '');
  }

  /** 메모를 하나 달았다. 센 수는 `/메모`가 달 수 없을 때 목록을 보일지 가른다. */
  added(docId: DocId): void {
    this.counts = { ...this.counts, [docId]: (this.counts[docId] ?? 0) + 1 };
  }

  /** 달기 카드를 연다. 달 글은 종이에 보인다. 같은 문서에 적던 글은 이어 적는다. */
  compose(docId: DocId, at: MemoDraftAt): void {
    this.close();
    this.text = this.kept.get(docId) ?? '';
    this.docId = docId;
    this.draft = at;
    if (this.text !== '') this.hold();
    this.mark();
  }

  private hold(): void {
    this.holdUntil = performance.now() + 500;
  }

  /** 카드에서 다른 글쇠를 치거나 글을 고치거나 눌렀다: 보고 있다. */
  release(): void {
    this.holdUntil = 0;
  }

  /** 카드가 가리키는 글을 종이에 보인다. */
  private mark(): void {
    const my = ++this.looked;
    this.rects = [];
    const [range, docId] = [this.draft?.place.at(), this.docId];
    if (!range || docId === null) return;
    void this.backend.docFindRects(docId, [range]).then(
      (r) => {
        if (my === this.looked) this.rects = r.rects[0] ?? [];
      },
      () => {},
    );
  }

  /** 카드의 글을 단다. 달았고 그 카드가 그대로면 true(부른 쪽이 닫는다). 못 달았으면 까닭을 말하고 적은 글을 둔다. */
  async submit(): Promise<boolean> {
    const [draft, docId, text] = [this.draft, this.docId, this.text];
    if (!draft || docId === null || this.adding.has(docId) || text.trim() === '') return false;
    const held = performance.now() < this.holdUntil;
    this.holdUntil = 0;
    if (held) return false;
    this.adding.add(docId);
    const my = this.gen;
    try {
      let done = await this.host.add(docId, text, draft);
      if (done === 'changed') {
        // 카드의 글이 바뀌었다: 지금 고른 글을 보이고, 다음 Enter에 단다.
        const next = await this.host.target(docId);
        if (next && !('why' in next)) {
          if (my !== this.gen) return next.place.release(), false;
          this.draft?.place.release();
          this.draft = next;
          this.hold();
          this.mark();
        } else done = next ? next.why : 'pick';
      }
      if (done !== 'failed') {
        if (this.host.viewing(docId)) this.host.say(MEMO_TEXT.added[done], 5000);
        else if (done !== 'added') this.host.missed(docId, MEMO_TEXT.added[done], 5000);
      }
      if (done !== 'added') return false;
      this.added(docId);
      // 달리는 사이에 이어 친 글은 버리지 않는다(카드를 두거나, 내렸으면 남긴 글로 둔다).
      if (my === this.gen || this.kept.get(docId) === text) this.kept.delete(docId);
      if (my !== this.gen || this.text !== text) return false;
      this.text = '';
      return true;
    } finally {
      this.adding.delete(docId);
    }
  }

  /** `i`번 메모로 옮기고 그 자리를 보인다. */
  select(i: number): void {
    const n = this.shown?.memos.length ?? 0;
    if (n === 0) return;
    this.at = Math.max(0, Math.min(n - 1, i));
    void this.look(true);
  }

  /** 지금 메모를 고치기 시작한다. 고칠 수 없으면 까닭을 말하고 false. */
  edit(): boolean {
    const m = this.current;
    if (!m || this.changing) return false;
    if (m.noEdit) return this.host.say(MEMO_TEXT.fixed[m.noEdit], 5000), false;
    const kept = this.keptEdit.get(this.docId ?? '');
    this.editing = m;
    this.words = kept?.number === m.number ? kept.words : m.text;
    return true;
  }

  /** 고치던 글을 버리고 목록으로 돌아간다. */
  stopEdit(): void {
    if (this.docId !== null) this.keptEdit.delete(this.docId);
    this.editing = null;
    this.words = '';
  }

  /** 고친 글을 적는다. 적었으면(그대로여도) 목록으로 돌아가고 true. 못 적었으면 까닭을 말하고 적은 글을 둔다. */
  async saveEdit(): Promise<boolean> {
    const [m, words] = [this.editing, this.words];
    if (!m || words.trim() === '') return false;
    if (words !== m.text && !(await this.change(m, words))) return false;
    if (this.editing?.number === m.number) this.stopEdit();
    return true;
  }

  /** 지금 메모를 지운다. */
  async remove(): Promise<boolean> {
    const m = this.current;
    if (!m) return false;
    if (m.noDrop) return this.host.say(MEMO_TEXT.fixed[m.noDrop], 5000), false;
    return this.change(m, null);
  }

  private async change(m: Memo, text: string | null): Promise<boolean> {
    const docId = this.docId;
    if (docId === null || this.changing) return false;
    this.changing = true;
    const my = this.gen;
    try {
      const done = await this.host.change(docId, m, text);
      if (done !== 'changed') {
        if (done !== 'failed') this.host.say(MEMO_TEXT.fixed[done], 5000);
        return false;
      }
      if (text === null) this.counts = { ...this.counts, [docId]: Math.max(0, (this.counts[docId] ?? 1) - 1) };
      this.host.say(text === null ? MEMO_TEXT.dropped : MEMO_TEXT.edited, 5000);
      // 목록을 곧바로 새로 읽는다. 마지막 메모를 지웠으면 보일 것이 없다.
      if (my === this.gen && (await this.read()) && my === this.gen) {
        if (this.shown) void this.look(false);
        else this.close();
      }
      return true;
    } finally {
      this.changing = false;
    }
  }

  /** 카드에서 누른 되돌리기. 문서가 바뀌면 `docChanged`가 와서 목록을 다시 읽는다. */
  undo(): void {
    if (this.docId !== null && !this.changing) this.host.undo(this.docId);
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
    if (this.draft && docId === this.docId && revision !== this.draft.revision) {
      this.draft = { ...this.draft, revision };
      this.mark();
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
      // 고치는 중이면 그 메모를 따라간다. 없어졌으면 고치던 것도 거둔다.
      const mine = this.editing;
      if (mine) {
        const same = (x: Memo, y: Memo) => x.number === y.number && JSON.stringify(x.start) === JSON.stringify(y.start);
        const near = m.memos.findIndex((x) => same(x, mine));
        const i = near < 0 ? m.memos.findIndex((x) => x.number === mine.number) : near;
        if (i < 0) this.stopEdit();
        else [this.at, this.editing] = [i, m.memos[i]];
      }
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
