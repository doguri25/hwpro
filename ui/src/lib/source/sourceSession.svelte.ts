// 마크다운 원문 보기(`/원문`). 핵심부가 지금 저장하면 적을 글을 받아 보일 뿐, 문서를 고치지 않는다. 문서 글을 콘솔에 찍지 않는다.
import type { DocId, DocSource, TextPos } from '../protocol';
import { SOURCE_TEXT } from './sourceText';

/** 이 세션이 쓰는 백엔드 몫. */
export interface SourceBackend {
  docSource(docId: DocId): Promise<DocSource>;
}

export interface SourceHost {
  say(text: string, ms?: number): void;
  /** 밀린 입력이 핵심부에 닿을 때까지 기다린다. */
  settle(docId: DocId): Promise<void>;
  /** 종이의 커서가 든 본문 문단. 커서가 없거나 본문이 아니면 null. */
  caretPara(docId: DocId): number | null;
  /** 커서를 그 자리에 둔다. 보기만 되는 문서라 둘 수 없으면 false. */
  caretAt(pos: TextPos): boolean;
}

/** 펼친 채 문서를 고치면 이만큼 조용한 뒤에 다시 읽는다. */
const REREAD_MS = 300;

export class SourceSession {
  /** 펼친 원문. 없으면 패널이 없다. */
  shown = $state.raw<DocSource | null>(null);
  docId = $state<DocId | null>(null);
  /** 고른 줄. */
  at = $state(0);
  /** 종이의 커서가 든 문단. */
  readonly para = $derived.by<number | null>(() => (this.docId === null ? null : this.host.caretPara(this.docId)));

  private gen = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private backend: SourceBackend,
    private host: SourceHost,
  ) {}

  /** `/원문`. 펼쳤으면 true. */
  async open(docId: DocId): Promise<boolean> {
    this.close();
    this.docId = docId;
    const my = this.gen;
    await this.host.settle(docId);
    if (my !== this.gen) return false;
    const read = await this.read();
    if (my !== this.gen) return false;
    if (!read) {
      this.host.say(SOURCE_TEXT.failed, 5000);
      this.docId = null;
      return false;
    }
    this.at = Math.max(0, this.lineOf(this.para));
    return true;
  }

  close(): void {
    this.gen++;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.shown = null;
    this.docId = null;
    this.at = 0;
  }

  forget(docId: DocId): void {
    if (this.docId === docId) this.close();
  }

  /** 그 문단의 첫 줄. 없으면 -1. */
  lineOf(para: number | null): number {
    return para === null || !this.shown ? -1 : this.shown.lines.findIndex((l) => l.para === para);
  }

  select(i: number): void {
    const n = this.shown?.lines.length ?? 0;
    if (n > 0) this.at = Math.max(0, Math.min(n - 1, i));
  }

  /** 고른 줄의 문단에 커서를 둔다. 빈 줄이면 그 뒤(없으면 앞)의 문단으로 간다. 갔으면 true. */
  go(): boolean {
    const lines = this.shown?.lines ?? [];
    const para = lines[this.at]?.para ?? lines.slice(this.at).find((l) => l.para !== undefined)?.para ?? lines.slice(0, this.at).findLast((l) => l.para !== undefined)?.para;
    return para !== undefined && this.host.caretAt({ section: 0, para, offset: 0, cell: [] });
  }

  docChanged(docId: DocId, revision: number): void {
    if (this.docId !== docId || !this.shown || revision === this.shown.revision) return;
    if (this.timer) clearTimeout(this.timer);
    const my = this.gen;
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.host.settle(docId).then(() => (my === this.gen ? this.read() : false));
    }, REREAD_MS);
  }

  /** 다시 읽는다. 못 읽으면(닫는 중, 조합 중) 보이던 것을 둔다. */
  private async read(): Promise<boolean> {
    const [my, id] = [this.gen, this.docId];
    if (id === null) return false;
    const got = await this.backend.docSource(id).catch(() => null);
    if (my !== this.gen || !got) return false;
    if (this.shown && got.revision < this.shown.revision) return true;
    this.shown = got;
    this.at = Math.min(this.at, Math.max(0, got.lines.length - 1));
    return true;
  }
}
