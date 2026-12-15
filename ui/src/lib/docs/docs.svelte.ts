// 열린 문서(탭) 상태. 여는 중인 문서는 pollMs마다 doc_status로 묻는다.
import { BackendError } from '../backend';
import type { Backend, DocId, DocStatus, DocSummary, ErrorCode, PageBox } from '../protocol';

export interface DocTab {
  docId: DocId;
  name: string;
  status: DocStatus;
  pages: PageBox[] | null;
  view: { zoom: number | null; scrollTop: number; page: number };
}

export class DocsStore {
  tabs = $state<DocTab[]>([]);
  activeId = $state<DocId | null>(null);
  readonly active = $derived(this.tabs.find((t) => t.docId === this.activeId) ?? null);

  private backend: Backend;
  private pollMs: number;
  private timers = new Map<DocId, ReturnType<typeof setTimeout>>();
  private off: (() => void) | null = null;
  private disposed = false;
  private askedFatal = new Set<DocId>();

  constructor(backend: Backend, opts: { pollMs?: number } = {}) {
    this.backend = backend;
    this.pollMs = opts.pollMs ?? 100;
  }

  start = async (): Promise<void> => {
    // 이벤트를 먼저 받아 두고 목록을 불러, 그 사이에 생긴 문서를 놓치지 않는다.
    this.off = this.backend.onDocsAdded((docs) => this.add(docs));
    const list = await this.backend.docList();
    if (this.disposed) return;
    this.add(list);
  };

  add = (summaries: DocSummary[]): void => {
    for (const s of summaries) {
      const known = this.tabs.some((t) => t.docId === s.docId);
      if (!known) {
        this.tabs.push({
          docId: s.docId,
          name: s.name,
          status: s.status,
          pages: null,
          view: { zoom: null, scrollTop: 0, page: 0 },
        });
        this.afterStatus(s.docId);
      }
      // 새로 열렸거나, 이미 열린 같은 파일이면 그 탭을 앞으로 가져온다.
      if (!known || s.existing) this.activeId = s.docId;
    }
  };

  openDialog = async (): Promise<void> => {
    const docs = await this.backend.openDialog();
    this.add(docs);
  };

  close = async (docId: DocId): Promise<void> => {
    const i = this.tabs.findIndex((t) => t.docId === docId);
    if (i < 0) return;
    this.removeTab(docId);
    try {
      await this.backend.docClose(docId);
    } catch (e) {
      if (!(e instanceof BackendError && e.code === 'UNKNOWN_DOC')) throw e;
    }
  };

  activate = (docId: DocId): void => {
    if (this.tabs.some((t) => t.docId === docId)) this.activeId = docId;
  };

  /**
   * 쪽 하나를 그리다 난 오류를 알린다. 엔진이 죽었다는 오류(ENGINE_PANIC·ENGINE_GONE)면 핵심부는 이미 문서를 failed로
   * 바꿨으므로 doc_status를 한 번만 다시 물어 탭 상태에 반영한다(열기 실패 카드가 뜬다). 문서당 한 번.
   * PAGE_OUT_OF_RANGE·RENDER_FAILED 같은 쪽 하나의 문제는 그 쪽에만 표시하고 여기서는 아무것도 하지 않는다.
   */
  pageError = async (docId: DocId, code: ErrorCode): Promise<void> => {
    if (code !== 'ENGINE_PANIC' && code !== 'ENGINE_GONE') return;
    if (this.askedFatal.has(docId) || !this.tab(docId)) return;
    this.askedFatal.add(docId);
    try {
      const s = await this.backend.docStatus(docId);
      const t = this.tab(docId);
      if (!t || this.disposed) return;
      t.status = s.status;
    } catch (e) {
      this.onError(docId, e);
    }
  };

  next = (): void => this.step(1);
  prev = (): void => this.step(-1);

  activateIndex = (i: number): void => {
    if (this.tabs.length === 0) return;
    // Ctrl+9는 늘 마지막 탭.
    const idx = i >= 8 ? this.tabs.length - 1 : Math.min(i, this.tabs.length - 1);
    this.activeId = this.tabs[Math.max(0, idx)].docId;
  };

  dispose = (): void => {
    this.disposed = true;
    this.off?.();
    this.off = null;
    for (const t of this.timers.values()) clearTimeout(t);
    this.timers.clear();
  };

  private step(d: number) {
    const n = this.tabs.length;
    if (n === 0) return;
    const i = this.tabs.findIndex((t) => t.docId === this.activeId);
    this.activeId = this.tabs[(((i < 0 ? 0 : i + d) % n) + n) % n].docId;
  }

  private removeTab(docId: DocId) {
    const i = this.tabs.findIndex((t) => t.docId === docId);
    if (i < 0) return;
    this.stopPoll(docId);
    const wasActive = this.activeId === docId;
    this.tabs.splice(i, 1);
    if (wasActive) {
      // 오른쪽 이웃(제거 뒤 같은 자리), 없으면 왼쪽.
      this.activeId = (this.tabs[i] ?? this.tabs[i - 1])?.docId ?? null;
    }
  }

  private stopPoll(docId: DocId) {
    const t = this.timers.get(docId);
    if (t !== undefined) clearTimeout(t);
    this.timers.delete(docId);
  }

  private tab(docId: DocId): DocTab | undefined {
    return this.tabs.find((t) => t.docId === docId);
  }

  /** 지금 상태에 맞게 폴링을 걸거나 쪽 정보를 가져온다. */
  private afterStatus(docId: DocId) {
    const t = this.tab(docId);
    if (!t || this.disposed) return;
    if (t.status.state === 'opening') {
      this.stopPoll(docId);
      this.timers.set(docId, setTimeout(() => void this.poll(docId), this.pollMs));
    } else if (t.status.state === 'ready') {
      void this.loadPages(docId);
    }
  }

  private async poll(docId: DocId) {
    this.timers.delete(docId);
    try {
      const s = await this.backend.docStatus(docId);
      const t = this.tab(docId);
      if (!t || this.disposed) return;
      t.status = s.status;
      this.afterStatus(docId);
    } catch (e) {
      this.onError(docId, e);
    }
  }

  private async loadPages(docId: DocId) {
    try {
      const info = await this.backend.docPages(docId);
      const t = this.tab(docId);
      if (t) t.pages = info.pages;
    } catch (e) {
      this.onError(docId, e);
    }
  }

  private onError(docId: DocId, e: unknown) {
    if (e instanceof BackendError && e.code === 'UNKNOWN_DOC') {
      this.removeTab(docId);
      return;
    }
    const t = this.tab(docId);
    if (t && e instanceof BackendError) t.status = { state: 'failed', error: { code: e.code, message: e.message } };
  }
}
