// 받은 양식의 채울 곳(누름틀): 열 때 남은 수를 알리고, Tab·Shift+Tab과 `/채울곳`으로 옮겨 다닌다.
// 받을 때 빈 곳이 하나라도 있던 문서에서만 Tab을 받는다. 다 채워 돌아온 문서에서는 Tab이 지금처럼 다음 칸으로 간다.
import type { EditorSession } from '../edit/editor.svelte';
import { SLOT_TEXT } from '../edit/slotText';
import { inTableCell } from '../edit/zoneText';
import type { DocId, SlotAt, TextPos } from '../protocol';

/** 이 세션이 쓰는 백엔드 몫. */
export interface SlotBackend {
  docSlot(docId: DocId, from: TextPos | null, dir: 1 | -1, empty: boolean, enter: boolean, start?: TextPos): Promise<SlotAt | null>;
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

/** 제 차례의 커서가 머리말·꼬리말·각주 안인가(채울 곳을 세지 않는 곳). */
const inMargin = (ed: SlotEditor): boolean => ![null, 'textBox'].includes(ed.turnSpot.zone);

export class SlotSession {
  /** 받을 때 빈 곳이 있던 문서와 지금 남은 수. */
  left = $state.raw<Readonly<Record<DocId, number>>>({});

  private told = new Set<DocId>();
  /** 채울 곳으로 옮긴 적이 있거나 고친 문서. */
  private begun = new Set<DocId>();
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
    this.begun.delete(docId);
    clearTimeout(this.timers.get(docId));
    this.timers.delete(docId);
    const { [docId]: _, ...rest } = this.left;
    this.left = rest;
  }

  /** 문서가 바뀌었다: 조용해지면 남은 수를 다시 센다. */
  docChanged(docId: DocId): void {
    this.begun.add(docId);
    if (!this.isForm(docId)) return;
    clearTimeout(this.timers.get(docId));
    this.timers.set(docId, setTimeout(() => {
      this.timers.delete(docId);
      void this.count(docId).then((n) => this.note(docId, n));
    }, RECOUNT_MS));
  }

  /**
   * Tab(`back`이면 Shift+Tab). 제 차례의 커서로 정한다(`find`). 더 갈 곳이 없으면 그대로 두고 알린다. 갈 채울 곳이 없으면 `miss`를 부른다(그
   * 글쇠는 지금 길로 간다). 묻지 못했으면(닫히는 중 따위) 아무것도 하지 않는다: 채울 곳 안이었을 수 있는데 탭 글자나 줄이 들어간다.
   */
  step(docId: DocId, ed: SlotEditor, back: boolean, miss: () => void): Promise<void> {
    let to: SlotAt | null | undefined;
    return ed.inTurn(
      async (here) => {
        to = inMargin(ed) ? null : await this.find(docId, ed, ed.unplaced ? null : here, back).catch(() => undefined);
      },
      () => {
        if (to === undefined) return;
        if (!to) return miss();
        this.host.unhint(docId);
        if (to.moved) this.go(docId, ed, to);
        else this.host.say(back ? SLOT_TEXT.first : SLOT_TEXT.last(to.left, to.ready, to.filled), 4000);
      },
      { moves: true, keeps: true },
    );
  }

  /**
   * Tab이 갈 곳. 커서를 아직 놓지 않았으면(`here`가 null) 첫 빈 곳, 다 찼으면 첫 채울 곳이다. 채울 곳 안이면 다음(앞) 채울 곳이다. 밖이면
   * 없는데(null), 아직 옮기지도 고치지도 않은 문서의 Tab은 커서 뒤의 첫 빈 곳으로 간다: 열 때의 알림을 보고 다른 곳을 누른 뒤에 누른 것이다.
   * 표의 칸에서는 다음 칸이 먼저다: 그 표의 남은 칸을 건너뛰거나 문서 앞쪽으로 되돌아가지 않는다. 칸이 하나뿐인 표는 본문과 같다.
   */
  private async find(docId: DocId, ed: SlotEditor, here: TextPos | null, back: boolean): Promise<SlotAt | null> {
    const { caret, start } = ed.turnSpot;
    const inCell = inTableCell(caret);
    const blank = async () => {
      const to = await this.backend.docSlot(docId, here, 1, true, true, start);
      return to && to.ready > 0 && !(inCell && to.skips) ? to : null;
    };
    if (!here) return (await blank()) ?? this.backend.docSlot(docId, null, 1, false, true);
    const to = await this.backend.docSlot(docId, here, back ? -1 : 1, false, true, start);
    return to || back || this.begun.has(docId) ? to : blank();
  }

  /**
   * `/채울곳`: 커서 뒤의 첫 빈 곳으로 간다(끝까지 없으면 처음부터). 커서를 아직 놓지 않았으면 맨 앞의 빈 곳이다. 갔거나 갈 곳이 없으면 true,
   * 묻지 못했으면 false.
   */
  async next(docId: DocId, ed: SlotEditor): Promise<boolean> {
    let to: SlotAt | null | undefined;
    await ed.inTurn(
      async (here) => {
        const from = ed.unplaced || inMargin(ed) ? null : here;
        to = await this.backend.docSlot(docId, from, 1, true, true, from ? ed.turnSpot.start : undefined);
      },
      () => {
        this.host.unhint(docId);
        if (to && to.ready > 0) return this.go(docId, ed, to);
        this.host.say(to ? SLOT_TEXT.held(to.left) : SLOT_TEXT.none, 4000);
      },
      { moves: true },
    );
    return to !== undefined;
  }

  private go(docId: DocId, ed: SlotEditor, to: SlotAt): void {
    this.begun.add(docId);
    this.note(docId, to.left);
    // 값이 있으면 통째로 고른다: 바로 치면 갈아 끼운다. 번호 바로 뒤에서 시작하는 틀이면 커서도 번호 뒤에 둔다.
    void (to.filled ? ed.pick(to.start, to.end, to.after) : ed.caretAt(to.start, undefined, false, to.after));
    this.host.read(SLOT_TEXT.at(to.index, to.total, to.guide));
  }

  private async count(docId: DocId): Promise<number> {
    return (await this.backend.docSlot(docId, null, 1, true, false).catch(() => null))?.left ?? 0;
  }

  private note(docId: DocId, n: number): void {
    if (this.isForm(docId) && this.left[docId] !== n) this.left = { ...this.left, [docId]: n };
  }
}
