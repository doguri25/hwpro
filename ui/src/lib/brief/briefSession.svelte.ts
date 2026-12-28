// 받은 공문의 기한(`/공문`). 규칙으로 찾은 것을 보이고 그 자리로 갈 뿐, 문서를 고치지 않는다. 문서 글을 콘솔에 찍지 않는다.
// 움직임은 메모 목록(`memo/memoSession.svelte.ts`)과 같게 둔다.
import type { CaretAt, DocDue, DocDues, DocId, FindRange, FindRects, SelRect, TextPos } from '../protocol';
import { BRIEF_TEXT } from './briefText';

/** 이 세션이 쓰는 백엔드 몫. */
export interface BriefBackend {
  docDues(docId: DocId): Promise<DocDues>;
  docFindRects(docId: DocId, ranges: FindRange[]): Promise<FindRects>;
  docCaret(docId: DocId, pos: TextPos): Promise<CaretAt | null>;
}

export interface BriefHost {
  say(text: string, ms?: number): void;
  /** 밀린 입력이 핵심부에 닿을 때까지 기다린다. */
  settle(docId: DocId): Promise<void>;
  /** 그 네모가 보이게 스크롤한다. */
  reveal(rects: SelRect[]): void;
  /** 커서를 그 자리에 둔다. 보기만 되는 문서면 아무 일도 없다. */
  caretAt(pos: TextPos): void;
}

/** 목록을 띄운 채 문서를 고치면 이만큼 조용한 뒤에 다시 읽는다. */
const REREAD_MS = 600;

export class BriefSession {
  /** 띄운 목록(기한이 하나 이상). 없으면 카드가 없다. */
  shown = $state.raw<DocDues | null>(null);
  docId = $state<DocId | null>(null);
  at = $state(0);
  /** 지금 기한의 날짜 글 네모. */
  rects = $state.raw<SelRect[]>([]);

  readonly current = $derived<DocDue | null>(this.shown?.dues[this.at] ?? null);

  private gen = 0;
  private looked = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private backend: BriefBackend,
    private host: BriefHost,
  ) {}

  /** `/공문`. 읽었으면(기한이 없어도) true. 없으면 카드 없이 알린다. */
  async open(docId: DocId): Promise<boolean> {
    this.close();
    this.docId = docId;
    const my = this.gen;
    await this.host.settle(docId);
    if (my !== this.gen) return false;
    const read = await this.read();
    if (my !== this.gen) return false;
    if (!read) this.host.say(BRIEF_TEXT.failed, 5000);
    else if (!this.shown) this.host.say(read.outside > 0 ? `${BRIEF_TEXT.none} ${BRIEF_TEXT.unseen}` : BRIEF_TEXT.none, 5000);
    if (!this.shown) this.docId = null;
    else void this.look(true);
    return read !== null;
  }

  close(): void {
    this.gen++;
    this.looked++;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.shown = null;
    this.docId = null;
    this.at = 0;
    this.rects = [];
  }

  /** `i`번 기한으로 옮기고 그 자리를 보인다. */
  select(i: number): void {
    const n = this.shown?.dues.length ?? 0;
    if (n === 0) return;
    this.at = Math.max(0, Math.min(n - 1, i));
    void this.look(true);
  }

  /** 지금 기한의 자리에 커서를 두고 닫는다. */
  go(): boolean {
    const due = this.current;
    if (!due) return false;
    this.close();
    this.host.caretAt(due.start);
    return true;
  }

  /** 문서가 바뀌었다: 조용해지면 다시 읽는다. */
  docChanged(docId: DocId, revision: number): void {
    if (!this.shown || docId !== this.docId || revision === this.shown.revision) return;
    this.rects = [];
    this.looked++;
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      const my = this.gen;
      void this.read().then((read) => {
        if (!read || my !== this.gen) return;
        if (this.shown) void this.look(false);
        else this.close();
      });
    }, REREAD_MS);
  }

  private async read(): Promise<DocDues | null> {
    const my = this.gen;
    if (this.docId === null) return null;
    try {
      const d = await this.backend.docDues(this.docId);
      if (my !== this.gen) return null;
      this.shown = d.dues.length > 0 ? d : null;
      this.at = Math.min(this.at, Math.max(0, d.dues.length - 1));
      return d;
    } catch {
      return null;
    }
  }

  /** 지금 기한의 글 네모를 묻는다. 비면 커서 자리다. */
  private async look(reveal: boolean): Promise<void> {
    const my = ++this.looked;
    const [due, docId] = [this.current, this.docId];
    this.rects = [];
    if (!due || docId === null) return;
    const { start, end } = due;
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
