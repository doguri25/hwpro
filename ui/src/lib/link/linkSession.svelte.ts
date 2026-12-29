// 링크 열기: Ctrl/⌘를 누른 채 누른 자리에 링크가 있으면 주소를 보이고 묻는다. 열 수 있는 주소인지는 핵심부가 가른다.
import type { DocId, LinkAt, TextPos } from '../protocol';
import { LINK_TEXT } from './linkText';

export interface LinkBackend {
  docLinkAt(docId: DocId, page: number, x: number, y: number): Promise<LinkAt | null>;
}

export class LinkSession {
  shown = $state.raw<(LinkAt & { docId: DocId }) | null>(null);
  private gen = 0;

  constructor(
    private backend: LinkBackend,
    /** 시스템 브라우저(메일 프로그램)로 연다. */
    private openUrl: (url: string) => Promise<void>,
    private say: (text: string, ms?: number) => void,
    /** 카드가 뜰 자리를 비운다. 자리가 없으면 알리고 false. */
    private room: () => boolean = () => true,
    /** 문서 안의 책갈피로 간다. */
    private go: (docId: DocId, to: TextPos) => void = () => {},
  ) {}

  /** 그 자리에 링크가 있으면 카드를 띄운다(뜰 자리가 없으면 띄우지 않는다). 책갈피로 가는 링크면 묻지 않고 간다. 없으면 떠 있던 카드를 거둔다. */
  async ask(docId: DocId, page: number, x: number, y: number): Promise<void> {
    const my = ++this.gen;
    const link = await this.backend.docLinkAt(docId, page, x, y).catch(() => null);
    if (my !== this.gen) return;
    if (link?.to) {
      this.shown = null;
      return this.go(docId, link.to);
    }
    if (link && !this.room()) return;
    this.shown = link && { ...link, docId };
  }

  close(): void {
    this.gen++;
    this.shown = null;
  }

  async open(): Promise<void> {
    const url = this.shown?.url;
    if (!url) return;
    this.close();
    await this.openUrl(url).catch(() => this.say(LINK_TEXT.failed, 5000));
  }
}
