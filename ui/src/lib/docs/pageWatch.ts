// 연 때의 쪽 수와 달라지면 한 줄 알린다. 치는 동안 오락가락하는 것은 무시하고, 고침이 멎고 잠시 뒤의 값으로 한 번만 말한다.
// 같은 값은 다시 말하지 않고, 처음 쪽 수로 돌아오면 다시 셀 수 있다. 여기서 만든 문서와 마크다운은 알리지 않는다
// (처음부터 쓰는 글이거나 쪽이 원래 모습이 아니다).
export interface WatchedTab {
  docId: string;
  format: string | null;
  newDoc: unknown;
  /** 문서를 연 때의 쪽 정보. */
  pages: { length: number } | null;
}

export const PAGE_WATCH_MS = 1500;

export const pagesChangedText = (from: number, to: number) => `${from}쪽이던 문서가 ${to}쪽이 됐습니다.`;

export class PageWatch {
  private docs = new Map<string, { base: number; said: number; timer?: ReturnType<typeof setTimeout> }>();

  constructor(
    private say: (msg: string, docId: string) => void,
    private delay = PAGE_WATCH_MS,
    /** 말할 때 그 문서가 아직 화면에 있는가. */
    private shown: (docId: string) => boolean = () => true,
    /** 처음 쪽 수로 돌아왔다: 앞에 한 말이 아직 보이지 않았으면 거둔다. */
    private back: (docId: string) => void = () => {},
  ) {}

  /** 고침 뒤 지금 쪽 수. */
  note(tab: WatchedTab, count: number): void {
    const base = tab.pages?.length ?? 0;
    if (base === 0 || tab.newDoc || tab.format === 'md') return;
    let doc = this.docs.get(tab.docId);
    if (!doc || doc.base !== base) {
      clearTimeout(doc?.timer);
      this.docs.set(tab.docId, (doc = { base, said: base }));
    }
    const d = doc;
    clearTimeout(d.timer);
    d.timer = setTimeout(() => {
      if (count === d.said || !this.shown(tab.docId)) return;
      d.said = count;
      if (count !== d.base) this.say(pagesChangedText(d.base, count), tab.docId);
      else this.back(tab.docId);
    }, this.delay);
  }

  /** 문서를 다시 열었다: 새로 센다. */
  forget(docId: string): void {
    clearTimeout(this.docs.get(docId)?.timer);
    this.docs.delete(docId);
  }

  dispose(): void {
    for (const d of this.docs.values()) clearTimeout(d.timer);
    this.docs.clear();
  }
}
