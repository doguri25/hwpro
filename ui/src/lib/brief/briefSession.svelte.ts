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
  /** 핵심부에 아직 닿지 않았거나 답이 오지 않은 편집이 있는가. */
  pending(docId: DocId): boolean;
  /** 그 네모가 보이게 스크롤한다. */
  reveal(rects: SelRect[]): void;
  /** 커서를 그 자리에 둔다. 보기만 되는 문서라 둘 수 없으면 false. */
  caretAt(pos: TextPos): boolean;
}

/** 목록을 띄운 채 문서를 고치면 이만큼 조용한 뒤에 다시 읽는다. */
const REREAD_MS = 600;

/** 같은 기한(날짜 글과 둘째 줄)의 차례. 여럿이면 `was`에 가장 가까운 것, 없으면 -1. */
function sameDue(dues: DocDue[], due: DocDue, was: number): number {
  let found = -1;
  dues.forEach((d, i) => {
    if (d.text === due.text && d.label === due.label && (found < 0 || Math.abs(i - was) < Math.abs(found - was))) found = i;
  });
  return found;
}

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
  /** 문서가 바뀌었는데 아직 다시 읽지 못했다: 목록의 자리가 옛것이다. */
  private stale = false;
  private changes = 0;
  private going = false;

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
    this.stale = false;
    this.going = false;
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

  /**
   * 지금 기한의 자리에 커서를 두고 닫는다. 목록이 옛것이면 먼저 다시 읽느라 뒤에 답한다.
   * 참이면 닫았다(카드는 초점을 돌려준다). 커서를 둘 수 없으면 그 자리를 다시 보이고 남는다.
   */
  go(): boolean | Promise<boolean> {
    const due = this.current;
    if (!due || this.going || this.docId === null) return false;
    if (this.stale || this.host.pending(this.docId)) return this.goFresh(this.docId, due);
    return this.leave(due.start);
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
  private async goFresh(docId: DocId, due: DocDue): Promise<boolean> {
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
    const near = sameDue(read.dues, due, was);
    if (near >= 0) {
      this.at = near;
      return this.leave(read.dues[near].start);
    }
    // 그 기한이 없어졌다: 다른 자리로 데려가지 않고 새 목록을 보인다.
    if (this.shown) {
      void this.look(true);
      return false;
    }
    this.close();
    return true;
  }

  /** 문서가 바뀌었다: 조용해지면 다시 읽는다. */
  docChanged(docId: DocId, revision: number): void {
    if (!this.shown || docId !== this.docId || revision === this.shown.revision) return;
    this.rects = [];
    this.looked++;
    this.stale = true;
    this.changes++;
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
    const changes = this.changes;
    try {
      const d = await this.backend.docDues(this.docId);
      if (my !== this.gen) return null;
      // 묻는 동안 또 바뀌었으면 여전히 옛것이다.
      if (changes === this.changes) this.stale = false;
      // 기한을 먼저, 살펴볼 날짜를 뒤에. 각 단 안은 문서 차례 그대로다.
      const dues = [...d.dues.filter((x) => x.sure), ...d.dues.filter((x) => !x.sure)];
      const next = { ...d, dues };
      // 고른 날짜를 따라간다. 없어졌으면 그 차례에 남는다.
      const chosen = this.current;
      const near = chosen ? sameDue(dues, chosen, this.at) : -1;
      this.shown = dues.length > 0 ? next : null;
      this.at = near >= 0 ? near : Math.min(this.at, Math.max(0, dues.length - 1));
      return next;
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
