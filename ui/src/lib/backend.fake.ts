// 시험과 화면 개발용 가짜 백엔드. 메모리 안에서만 움직이고 시간은 시계 함수로 잰다.
import { BackendError } from './backend';
import type {
  AppInfo,
  Backend,
  CmdError,
  DocId,
  DocStatus,
  DocSummary,
  OpenStage,
  PageBox,
  PageSvg,
  PagesInfo,
} from './protocol';

export interface FakeDoc {
  name: string;
  pages: PageBox[];
  openMs?: number;
  error?: CmdError;
  /** 쪽을 그리다 엔진이 패닉한 문서(핵심부가 문서를 failed로 바꾼 뒤의 모습). `panic(docId)`가 켠다. */
  panicked?: boolean;
  svg?: (page: number) => string;
}

interface Entry {
  docId: DocId;
  doc: FakeDoc;
  startedAt: number;
}

const MESSAGES = {
  UNKNOWN_DOC: '이미 닫힌 문서입니다.',
  NOT_READY: '문서를 아직 여는 중입니다.',
  PAGE_OUT_OF_RANGE: '없는 쪽입니다.',
  FORBIDDEN: '내부 오류입니다(코드: FORBIDDEN).',
  ENGINE_PANIC: '이 문서를 처리하다 문제가 생겼습니다. 다른 문서는 영향이 없습니다.',
} as const;

const fail = (code: keyof typeof MESSAGES) => new BackendError({ code, message: MESSAGES[code] });

export class FakeBackend implements Backend {
  calls: { name: string; args: unknown }[] = [];

  private clock: () => number;
  private entries: Entry[] = [];
  private nextId = 1;
  private listeners = new Set<(docs: DocSummary[]) => void>();

  constructor(opts: { clock?: () => number } = {}) {
    this.clock = opts.clock ?? (() => Date.now());
  }

  /** 열기 시작한 것처럼 등록한다(openMs 동안 opening). */
  add(doc: FakeDoc): DocSummary {
    const entry: Entry = { docId: `d${this.nextId++}`, doc, startedAt: this.clock() };
    this.entries.push(entry);
    return this.summary(entry, false);
  }

  /** 이미 열린 문서의 엔진이 패닉한 것처럼 만든다: 이후 page_svg는 ENGINE_PANIC, doc_status는 failed. */
  panic(docId: DocId): void {
    this.find(docId).doc.panicked = true;
  }

  emitDocsAdded(docs: DocSummary[]): void {
    for (const cb of [...this.listeners]) cb(docs);
  }

  private find(docId: DocId): Entry {
    const e = this.entries.find((x) => x.docId === docId);
    if (!e) throw fail('UNKNOWN_DOC');
    return e;
  }

  private status(e: Entry): DocStatus {
    const openMs = e.doc.openMs ?? 0;
    const elapsedMs = Math.max(0, this.clock() - e.startedAt);
    if (elapsedMs < openMs) {
      const stage: OpenStage = elapsedMs === 0 ? 'queued' : elapsedMs < openMs / 2 ? 'reading' : 'layout';
      return { state: 'opening', elapsedMs, stage };
    }
    if (e.doc.panicked) return { state: 'failed', error: { code: 'ENGINE_PANIC', message: MESSAGES.ENGINE_PANIC } };
    if (e.doc.error) return { state: 'failed', error: e.doc.error };
    return { state: 'ready', pageCount: e.doc.pages.length };
  }

  private summary(e: Entry, existing: boolean): DocSummary {
    const m = /\.([a-z0-9]+)$/i.exec(e.doc.name)?.[1]?.toLowerCase();
    const format = m === 'hwp' || m === 'hwpx' || m === 'hwp3' || m === 'hml' ? m : null;
    return { docId: e.docId, name: e.doc.name, format, status: this.status(e), existing };
  }

  private record(name: string, args: unknown) {
    this.calls.push({ name, args });
  }

  async appInfo(): Promise<AppInfo> {
    this.record('app_info', null);
    return { name: '빛글', version: '0.0.0-fake' };
  }

  async docList(): Promise<DocSummary[]> {
    this.record('doc_list', null);
    return this.entries.map((e) => this.summary(e, false));
  }

  async docStatus(docId: DocId): Promise<DocSummary> {
    this.record('doc_status', { docId });
    return this.summary(this.find(docId), false);
  }

  async docPages(docId: DocId): Promise<PagesInfo> {
    this.record('doc_pages', { docId });
    const e = this.find(docId);
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    return { docId, pageCount: e.doc.pages.length, pages: e.doc.pages.map((p) => ({ ...p })) };
  }

  async pageSvg(docId: DocId, page: number): Promise<PageSvg> {
    this.record('page_svg', { docId, page });
    const e = this.find(docId);
    if (e.doc.panicked) throw fail('ENGINE_PANIC');
    if (this.status(e).state !== 'ready') throw fail('NOT_READY');
    if (!Number.isInteger(page) || page < 0 || page >= e.doc.pages.length) throw fail('PAGE_OUT_OF_RANGE');
    const box = e.doc.pages[page];
    const svg =
      e.doc.svg?.(page) ??
      `<svg xmlns="http://www.w3.org/2000/svg" width="${box.width}" height="${box.height}" viewBox="0 0 ${box.width} ${box.height}"><rect width="100%" height="100%" fill="#fff"/></svg>`;
    return { docId, page, rev: 0, svg };
  }

  async docClose(docId: DocId): Promise<void> {
    this.record('doc_close', { docId });
    this.find(docId);
    this.entries = this.entries.filter((x) => x.docId !== docId);
  }

  async openDialog(): Promise<DocSummary[]> {
    this.record('open_dialog', null);
    return [];
  }

  async devOpenPath(path: string): Promise<DocSummary> {
    this.record('doc_open_path', { path });
    throw fail('FORBIDDEN');
  }

  onDocsAdded(cb: (docs: DocSummary[]) => void): () => void {
    this.listeners.add(cb);
    return () => {
      this.listeners.delete(cb);
    };
  }
}
