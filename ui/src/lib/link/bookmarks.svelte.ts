// 문서의 책갈피 읽기와 찾아가기. 막대에 `/링크 `나 `/책갈피 `를 적는 동안 목록의 줄로 보인다(`anchors.ts`).
import type { BookmarkItem, CaretAt, DocBookmarks, DocId, SelRect, TextPos } from '../protocol';

export interface BookmarkBackend {
  docBookmarks(docId: DocId): Promise<DocBookmarks>;
  docCaret(docId: DocId, pos: TextPos, after?: number): Promise<CaretAt | null>;
}

export interface BookmarkHost {
  /** 그 문서의 밀린 고침이 끝나기를 기다린다. */
  settle(docId: DocId): Promise<void>;
  viewing(docId: DocId): boolean;
  reveal(rects: SelRect[]): void;
  /** 커서를 그 자리에 둔다. 보기만 되는 문서면 아무 일도 없다. */
  caretAt(pos: TextPos): void;
}

export class Bookmarks {
  /** 읽어 둔 목록. 적는 동안이 아니면 없다. */
  shown = $state.raw<DocBookmarks | null>(null);
  /** 묻는 중인 문서와 수정 번호. */
  private asked = '';

  constructor(
    private backend: BookmarkBackend,
    private host: BookmarkHost,
  ) {}

  /** 그 문서의 목록을 읽어 둔다. 이미 읽었거나 읽는 중이면 그대로다. */
  async look(docId: DocId, revision: number): Promise<void> {
    const key = `${docId}\n${revision}`;
    if (this.asked === key) return;
    this.asked = key;
    if (this.shown?.docId !== docId) this.shown = null;
    const list = await this.backend.docBookmarks(docId).catch(() => null);
    if (this.asked === key && list) this.shown = list;
  }

  close(): void {
    this.asked = '';
    this.shown = null;
  }

  of(docId: DocId): readonly BookmarkItem[] {
    return this.shown?.docId === docId ? this.shown.bookmarks : [];
  }

  async find(docId: DocId, name: string): Promise<BookmarkItem | null | undefined> {
    await this.host.settle(docId);
    const list = await this.backend.docBookmarks(docId).catch(() => undefined);
    return list && (list.bookmarks.find((b) => b.name === name) ?? null);
  }

  async go(docId: DocId, to: { at: TextPos | null }): Promise<boolean> {
    if (!to.at) return false;
    await this.host.settle(docId);
    const c = await this.backend.docCaret(docId, to.at).catch(() => null);
    if (!this.host.viewing(docId)) return false;
    if (c) this.host.reveal([{ page: c.page, x: c.x, y: c.y, width: 3, height: c.height }]);
    this.host.caretAt(to.at);
    return true;
  }
}
