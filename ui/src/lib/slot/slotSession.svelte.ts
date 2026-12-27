// 받은 양식의 채울 곳(누름틀): 열 때 남은 수를 알리고, Tab·Shift+Tab과 `/채울곳`으로 옮겨 다닌다.
// 받을 때 빈 곳이 하나라도 있던 문서에서만 Tab을 받는다. 다 채워 돌아온 문서에서는 Tab이 지금처럼 다음 칸으로 간다.
import type { EditorSession } from '../edit/editor.svelte';
import { SLOT_TEXT } from '../edit/slotText';
import type { DocId, SlotAt, TextPos } from '../protocol';

/** 이 세션이 쓰는 백엔드 몫. */
export interface SlotBackend {
  docSlot(docId: DocId, from: TextPos | null, dir: 1 | -1, empty: boolean): Promise<SlotAt | null>;
}

export interface SlotHost {
  say(text: string, ms?: number): void;
  /** 묻지 않은 안내 글: 그 문서를 보고 있고 알림 자리가 비었을 때 뜬다. */
  hint(text: string, ms: number, docId: DocId): void;
  /** 그 안내를 거둔다(벌써 옮겨 다닌다). */
  unhint(docId: DocId): void;
  /** 화면 낭독기에만 읽힌다. */
  read(text: string): void;
}

/** 편집 세션에서 쓰는 몫. */
export type SlotEditor = Pick<EditorSession, 'inTurn' | 'turnSpot' | 'unplaced' | 'caretAt' | 'pick'>;

/** 고치기가 이만큼 그치면 남은 수를 다시 센다. */
const RECOUNT_MS = 600;

export class SlotSession {
  /** 받을 때 빈 곳이 있던 문서와 지금 남은 수. */
  left = $state.raw<Readonly<Record<DocId, number>>>({});

  private told = new Set<DocId>();
  private timers = new Map<DocId, ReturnType<typeof setTimeout>>();

  constructor(
    private backend: SlotBackend,
    private host: SlotHost,
  ) {}

  /** Tab으로 옮겨 다니는 문서인가. */
  isForm(docId: DocId): boolean {
    return Object.hasOwn(this.left, docId);
  }

  /** 막 연 문서에 빈 곳이 있으면 한 번 알린다. 커서와 쪽은 그대로다. */
  async tell(docId: DocId): Promise<void> {
    if (this.told.has(docId)) return;
    this.told.add(docId);
    const n = await this.count(docId);
    if (n === 0 || !this.told.has(docId)) return;
    this.left = { ...this.left, [docId]: n };
    this.host.hint(SLOT_TEXT.opened(n), 6000, docId);
  }

  /** 문서를 파일에서 다시 열었다: 다시 준비되면 새로 센다. */
  forget(docId: DocId): void {
    this.told.delete(docId);
    clearTimeout(this.timers.get(docId));
    this.timers.delete(docId);
    const { [docId]: _, ...rest } = this.left;
    this.left = rest;
  }

  /** 문서가 바뀌었다: 조용해지면 남은 수를 다시 센다. */
  docChanged(docId: DocId): void {
    if (!this.isForm(docId)) return;
    clearTimeout(this.timers.get(docId));
    this.timers.set(docId, setTimeout(() => {
      this.timers.delete(docId);
      void this.count(docId).then((n) => this.note(docId, n));
    }, RECOUNT_MS));
  }

  /**
   * Tab(`back`이면 Shift+Tab). 제 차례의 커서로 정한다: 커서를 아직 놓지 않았으면 첫 빈 곳, 채울 곳 안이면 다음(앞) 채울 곳이다. 더 갈
   * 곳이 없으면 그대로 두고 알린다. 채울 곳 밖이면 `miss`를 부른다(그 글쇠는 지금 길로 간다).
   */
  step(docId: DocId, ed: SlotEditor, back: boolean, miss: () => void): Promise<void> {
    let to: SlotAt | null = null;
    return ed.inTurn(
      async (here) => {
        const { zone } = ed.turnSpot;
        if (zone && zone !== 'textBox') return;
        const from = ed.unplaced ? null : here;
        to = await this.ask(docId, from, from && back ? -1 : 1, from === null);
      },
      () => {
        if (!to) return miss();
        this.host.unhint(docId);
        if (to.moved) this.go(docId, ed, to);
        else this.host.say(back ? SLOT_TEXT.first : SLOT_TEXT.last(to.left), 4000);
      },
    );
  }

  /** `/채울곳`: 커서 뒤의 첫 빈 곳으로 간다(끝까지 없으면 처음부터). 갔거나 빈 곳이 없으면 true, 묻지 못했으면 false. */
  async next(docId: DocId, ed: SlotEditor): Promise<boolean> {
    let to: SlotAt | null | undefined;
    await ed.inTurn(
      async (here) => {
        const { zone } = ed.turnSpot;
        to = await this.backend.docSlot(docId, zone && zone !== 'textBox' ? null : here, 1, true);
      },
      () => {
        this.host.unhint(docId);
        if (to) this.go(docId, ed, to);
        else this.host.say(SLOT_TEXT.none, 4000);
      },
    );
    return to !== undefined;
  }

  private go(docId: DocId, ed: SlotEditor, to: SlotAt): void {
    this.note(docId, to.left);
    // 값이 있으면 통째로 고른다: 바로 치면 갈아 끼운다.
    void (to.filled ? ed.pick(to.start, to.end) : ed.caretAt(to.start));
    this.host.read(SLOT_TEXT.at(to.index, to.total, to.guide));
  }

  /** 묻지 못했으면(닫히는 중 따위) null. */
  private ask(docId: DocId, from: TextPos | null, dir: 1 | -1, empty: boolean): Promise<SlotAt | null> {
    return this.backend.docSlot(docId, from, dir, empty).catch(() => null);
  }

  private async count(docId: DocId): Promise<number> {
    return (await this.ask(docId, null, 1, true))?.left ?? 0;
  }

  private note(docId: DocId, n: number): void {
    if (this.isForm(docId) && this.left[docId] !== n) this.left = { ...this.left, [docId]: n };
  }
}
