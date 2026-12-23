// 용지와 여백의 지금 값과 바꾸기. 여백 금(MarginLines)과 `/용지` 판(PageSetupTool)이 함께 쓴다.
// - 묻기: 금이 필요한 쪽만, 수정 번호마다 한 번.
// - 바꾸기: 고른 값(`chosen`)이 바로 보이고, 핵심부의 답(1초쯤 걸릴 수 있다)을 기다리는 동안 더 고른 것은 마지막 것만 보낸다.
//   거절되면 문서의 값으로 돌아가고 까닭을 한 번 알린다.
import type { BackendError } from '../backend';
import type { Backend, DocId, PageSetup } from '../protocol';
import type { EditorSession } from './editor.svelte';
import { sameVals, valsOf, type PageVals } from './pageSetup';
import { PAGE_SETUP_TEXT } from './pageSetupText';

/** 답을 이만큼(ms) 기다려도 오지 않으면 바꾸는 중이라고 말한다. */
const SLOW_MS = 1000;

const FATAL: ReadonlySet<string> = new Set(['ENGINE_GONE', 'ENGINE_PANIC', 'UNKNOWN_DOC']);

interface Want {
  section: number;
  vals: PageVals;
  /** 종이에서 끌어 바꾸는 것이면 끌기 전의 넓은 표 수(늘면 알린다). 판에서 고른 것은 판의 알림 줄이 말한다. */
  wide: number | null;
}

export class PageSetupSession {
  /** 쪽마다 마지막으로 받은 답. */
  private known = $state.raw<ReadonlyMap<number, PageSetup>>(new Map());
  /** 고른 값. 답이 와서 문서의 값을 다시 받을 때까지 문서의 값 대신 보인다. */
  chosen = $state.raw<{ section: number; vals: PageVals } | null>(null);
  /** 판이 다루는 쪽의 지금 용지. 판이 닫혀 있으면 null. */
  panel = $state.raw<PageSetup | null>(null);
  private panelPage = 0;
  private panelSeq = 0;
  private asking = new Map<number, { rev: number; answer: Promise<PageSetup | null> }>();
  private wanted: readonly number[] = [];
  private refreshed: Promise<unknown> = Promise.resolve();
  private next: Want | null = null;
  busy = false;
  /** 답이 늦어지고 있다(판의 알림 줄이 말한다). */
  slow = $state(false);

  constructor(
    private backend: Pick<Backend, 'docPageSetup'>,
    private docId: DocId,
    private editor: Pick<EditorSession, 'revision' | 'tryBatch'>,
    /** 알린다. `done`은 못 한 일이 아닌 것(한 일, 기다리라는 말). */
    private say: (msg: string, done?: boolean) => void,
    /** 거절의 오류(보기만으로 바뀌었을 수 있다: 위쪽이 탭 상태를 다시 묻는다). */
    private refused: (e: BackendError) => void = () => {},
  ) {}

  /** 지금 문서와 맞는 그 쪽의 용지(바꾸는 중이면 바꾸기 전 것). 모르면 null. */
  at(page: number): PageSetup | null {
    const s = this.known.get(page);
    return s && (s.revision === this.editor.revision || this.chosen) ? s : null;
  }

  /** 그 구역에서 보일 값: 고른 것이 있으면 그것, 없으면 문서의 값. */
  vals(s: PageSetup): PageVals {
    return this.chosen?.section === s.section ? this.chosen.vals : valsOf(s);
  }

  /** 금을 둘 쪽들. 지금 수정 번호의 값이 없는 쪽만 묻는다. */
  want(pages: readonly number[]): Promise<unknown> {
    this.wanted = pages;
    return Promise.all(pages.map((p) => this.ask(p)));
  }

  private ask(page: number): Promise<PageSetup | null> {
    const rev = this.editor.revision;
    const have = this.known.get(page);
    if (have?.revision === rev) return Promise.resolve(have);
    const flying = this.asking.get(page);
    if (flying?.rev === rev) return flying.answer;
    const answer = this.backend.docPageSetup(this.docId, page).then(
      (s) => {
        // 낡은 답은 새 값을 덮지 않는다. 지난 수정 번호의 것은, 아직 답을 기다리며 보이고 있는 쪽만 남긴다.
        if (s.revision >= (this.known.get(page)?.revision ?? 0)) {
          this.known = new Map([...this.known].filter(([p, k]) => k.revision >= s.revision || this.wanted.includes(p))).set(page, s);
        }
        return s;
      },
      () => null,
    );
    const mine = { rev, answer };
    this.asking.set(page, mine);
    void answer.then(() => {
      if (this.asking.get(page) === mine) this.asking.delete(page);
    });
    return answer;
  }

  /** 판이 다룰 쪽(그 쪽이 든 구역)을 정한다. null이면 판을 닫은 것이다. 값을 받았으면 true. */
  async open(page: number | null): Promise<boolean> {
    const n = ++this.panelSeq;
    if (page === null) {
      this.panel = null;
      return true;
    }
    const s = await this.ask(page);
    if (n !== this.panelSeq || !s) return false;
    this.panelPage = page;
    this.panel = s;
    return true;
  }

  /**
   * 문서가 바뀌었다(되돌리기·글 고치기 포함). 판이 열려 있거나 용지를 바꾸는 중이면 값을 다시 받는다. 쪽 수가 줄어 판이 보던 쪽이
   * 뒤 구역의 것이 되면 앞으로 가며 같은 구역의 쪽을 찾는다(이어 고르는 것이 다른 구역에 들어가지 않게).
   */
  revised(pageCount: number): void {
    if (!this.panel && !this.chosen) return;
    this.refreshed = Promise.all([this.want(this.wanted.filter((p) => p < pageCount)), this.follow(pageCount)]);
  }

  private async follow(pageCount: number): Promise<void> {
    const was = this.panel;
    if (!was) return;
    const n = ++this.panelSeq;
    let page = Math.min(this.panelPage, pageCount - 1);
    let s = await this.ask(page);
    while (s && s.section > was.section && page > 0) s = await this.ask(--page);
    if (n !== this.panelSeq || !s) return;
    this.panelPage = page;
    this.panel = s;
  }

  /** 그 구역의 용지를 바꾼다. `wide`는 `Want.wide`. */
  choose(s: PageSetup, vals: PageVals, wide: number | null = null): void {
    if (s.locked || sameVals(vals, this.vals(s))) return;
    this.chosen = { section: s.section, vals };
    this.next = { section: s.section, vals, wide };
    if (!this.busy) void this.send();
  }

  private async send(): Promise<void> {
    this.busy = true;
    // 판이 닫혀 있으면(여백 금을 끈 것) 알림으로 말한다.
    const timer = setTimeout(() => {
      this.slow = true;
      if (!this.panel) this.say(PAGE_SETUP_TEXT.slow, true);
    }, SLOW_MS);
    try {
      for (let w = this.next; w; w = this.next) {
        this.next = null;
        const { error } = await this.editor.tryBatch([{ kind: 'SetPage', section: w.section, ...w.vals }]);
        await this.refreshed;
        // 기다리는 동안 더 고른 것이 있으면 그것이 답이다.
        if (this.next) continue;
        this.chosen = null;
        if (error) this.reject(error);
        else if (w.wide !== null) this.warnWide(w.section, w.wide);
      }
    } finally {
      clearTimeout(timer);
      this.slow = false;
      this.busy = false;
    }
  }

  private reject(e: BackendError): void {
    if (FATAL.has(e.code)) return;
    this.refused(e);
    this.say(e.code === 'PART_LOCKED' ? PAGE_SETUP_TEXT.locked : PAGE_SETUP_TEXT.refused);
  }

  private warnWide(section: number, was: number): void {
    const now = [...this.known.values()].find((s) => s.section === section && s.revision === this.editor.revision)?.wide ?? 0;
    if (now > was) this.say(PAGE_SETUP_TEXT.wide(now), true);
  }
}
