// 탭마다 하나: 고른 글이나 칸들의 지금 값(`doc_format`)과 문서 목록(`doc_catalog`)을 들고 있다.
// 지금 값은 고른 것이나 수정 번호가 바뀌고 150ms 조용하면 한 번만 묻고, 묻는 사이 또 바뀌면 앞 답은 버린다.
// 카탈로그는 명령 목록·글자 도구가 쓸 때만(`ensureCatalog`) 수정 번호마다 한 번 묻는다.
import type { Backend, CellSel, DocCatalog, DocId, FormatState, TextPos } from '../protocol';
import { looksAt, type CellSpan, type LookAt } from './cellFormat';
import { lockedSomeText } from './formatText';

export const FORMAT_DEBOUNCE_MS = 150;

type Ask = Pick<Backend, 'docFormat' | 'docText' | 'docCatalog'>;

/** 지금 고른 것: 글 범위(커서면 처음과 끝이 같다)나 칸들. 칸은 물을 때 `read`로 지금 문서의 자리를 읽는다(못 읽으면 null). */
export type Picked = { start: TextPos; end: TextPos } | { cells: CellSel; read: () => Promise<readonly CellSpan[] | null> };

export class FormatSession {
  readonly docId: DocId;
  /** 고른 것의 지금 값. 고른 것이 없거나 아직 답이 없으면 null. */
  state = $state.raw<FormatState | null>(null);
  /** 문서 목록(스타일·글꼴·쓰인 색…). 아직 안 물었으면 null. */
  catalog = $state.raw<DocCatalog | null>(null);

  private backend: Ask;
  private delay: number;
  private timer: ReturnType<typeof setTimeout> | null = null;
  /** 지금 원하는 질문의 열쇠(범위와 수정 번호). 같은 열쇠로 다시 불려도 다시 묻지 않는다. */
  private want = '';
  private seq = 0;
  private catSeq = 0;
  private catAsk: { rev: number; p: Promise<DocCatalog | null> } | null = null;
  private disposed = false;

  constructor(backend: Ask, docId: DocId, opts: { delayMs?: number } = {}) {
    this.backend = backend;
    this.docId = docId;
    this.delay = opts.delayMs ?? FORMAT_DEBOUNCE_MS;
  }

  /**
   * 고른 것(없으면 null)이나 편집 세션 수정 번호가 바뀌었다고 알린다. 150ms 뒤 그 지금 값(`now`)을 한 번 묻는다.
   * `sel`이 null이면 값을 비우고 낡은 답도 버린다.
   */
  refresh(sel: Picked | null, revision: number): void {
    if (this.disposed) return;
    if (sel === null) {
      this.clearTimer();
      this.seq++;
      this.want = '';
      this.state = null;
      return;
    }
    const key = JSON.stringify('cells' in sel ? [sel.cells, revision] : [sel.start, sel.end, revision]);
    if (key === this.want) return;
    this.want = key;
    this.seq++; // 앞서 묻는 중인 답은 이제 낡았다
    this.clearTimer();
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.ask(sel, key, this.seq);
    }, this.delay);
  }

  /** 그곳의 지금 값. 목록이 보이는 값(`state`)도, 명령이 제 차례에 켬·끔을 정하는 값도 이 셈이다. 못 물으면 null. */
  now(at: LookAt): Promise<FormatState | null> {
    return looksAt(this.backend, this.docId, at);
  }

  private async ask(sel: Picked, key: string, seq: number): Promise<void> {
    const cells = 'cells' in sel ? await sel.read().catch(() => null) : null;
    const at = 'cells' in sel ? cells : sel;
    const r = at && (await this.now(at));
    if (this.disposed || seq !== this.seq || key !== this.want) return;
    // 지금 값을 못 얻어도 편집은 막지 않는다. 같은 열쇠로 다시 불리면 다시 묻도록 비운다. 칸을 골랐으면 앞서 본 커서 자리의 값도 버린다.
    if (!r) this.want = '';
    if (r || 'cells' in sel) this.state = r;
  }

  /**
   * 문서 목록을 돌려준다. 그 수정 번호로 이미 받았으면 그것을, 묻는 중이면 그 물음을 함께 기다린다.
   * 못 받으면 null(이전 목록은 그대로 둔다).
   */
  ensureCatalog(revision: number): Promise<DocCatalog | null> {
    if (this.disposed) return Promise.resolve(null);
    const have = this.catalog;
    if (have !== null && have.revision === revision) return Promise.resolve(have);
    if (this.catAsk !== null && this.catAsk.rev === revision) return this.catAsk.p;
    const seq = ++this.catSeq;
    const ask = { rev: revision, p: null as unknown as Promise<DocCatalog | null> };
    ask.p = (async () => {
      await null; // 동기로 끝나도 아래 `catAsk` 지정이 먼저 되게 한다
      try {
        const c = await this.backend.docCatalog(this.docId);
        if (!this.disposed && seq === this.catSeq) this.catalog = c;
        return c;
      } catch {
        return null;
      } finally {
        if (this.catAsk === ask) this.catAsk = null;
      }
    })();
    this.catAsk = ask;
    return ask.p;
  }

  /**
   * 알릴 글: 읽어 주기 글(`announce`)과 건너뛴 잠긴 문단 알림을 이어 붙인다. 알릴 것이 없으면 null.
   * `result`는 `doc_edit` 답이다(`skipped`만 본다). 선택 없이 쌓기만 한 명령(pending)은 `{ skipped: 0 }`을 넘긴다.
   */
  say(result: { skipped: number }, announce?: string): string | null {
    const parts: string[] = [];
    if (announce) parts.push(announce);
    if (result.skipped > 0) parts.push(lockedSomeText(result.skipped));
    return parts.length === 0 ? null : parts.join('. ').replace('.. ', '. ');
  }

  /** 탭을 닫을 때. 기다리는 질문과 답을 모두 버린다. */
  dispose(): void {
    this.disposed = true;
    this.clearTimer();
    this.seq++;
    this.catSeq++;
    this.catAsk = null;
    this.state = null;
  }

  private clearTimer(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
  }
}
