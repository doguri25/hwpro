// 끄는 표를 놓을 문단 사이 찾기. 그 점의 글 자리(`docHit`)로 문단을 찾고, 문단의 위와 아래 가운데 가까운 쪽을 고른다.
import { BackendError } from '../backend';
import type { Backend, DocId, TableItem, TableRef, TextPos } from '../protocol';
import type { DropSpot } from './seatDrag';

/** 표 왼쪽으로 이만큼(쪽 px)은 표의 자리로 본다. */
const BESIDE = 40;

interface Spots {
  backend: Pick<Backend, 'docHit' | 'docCaret'>;
  docId: DocId;
  /** 그 쪽의 표 목록(모르면 빈 목록). */
  on: (page: number) => readonly TableItem[];
}

const none = (e: unknown): null => {
  if (!(e instanceof BackendError)) throw e;
  return null;
};

/** 문단 `para`에 놓여 글 사이의 자리를 차지하는 표들이 그 쪽에서 덮는 위와 아래. */
function tablesOf(list: readonly TableItem[], section: number, para: number): { top: number; bottom: number } | null {
  const own = list.filter((t) => t.depth === 0 && t.at.section === section && t.at.para === para && t.placement !== 'wrap');
  if (own.length === 0) return null;
  return { top: Math.min(...own.map((t) => t.y)), bottom: Math.max(...own.map((t) => t.y + t.h)) };
}

/** (x, y)에 표 `table`을 놓으면 들어갈 자리. 제 문단 위이거나 본문이 아니면 null(그 자리에 둔다). */
export async function dropSpot({ backend, docId, on }: Spots, table: TableRef, page: number, x: number, y: number): Promise<DropSpot | null> {
  // 표의 왼쪽 여백(손잡이가 있는 곳)도 제자리다.
  const isOwn = (t: TableItem) => t.depth === 0 && t.at.section === table.section && t.at.para === table.para && t.at.control === table.control;
  if (on(page).some((t) => isOwn(t) && y >= t.y && y <= t.y + t.h && x >= t.x - BESIDE && x <= t.x + Math.max(t.w, t.placeW))) return null;
  const hit = await backend.docHit(docId, page, x, y).catch(none);
  if (!hit || hit.zone || hit.pos.section !== table.section || hit.pos.para === table.para) return null;
  const { section, para } = hit.pos;
  const list = on(page);
  const topOf = async (p: number): Promise<{ page: number; x: number; y: number } | null> => {
    const at: TextPos = { section, para: p, offset: 0, cell: [] };
    const r = await backend.docCaret(docId, at).catch(none);
    const t = tablesOf(list, section, p);
    // 자리를 차지하는 표가 든 문단의 글줄은 표 아래에 있다.
    return t ? { page, x: r?.x ?? 0, y: Math.min(t.top, r && r.page === page ? r.y : t.top) } : r;
  };
  const [first, next] = await Promise.all([topOf(para), topOf(para + 1)]);
  const line = hit.rect && hit.rect.page === page && hit.pos.cell.length === 0 ? hit.rect.y + hit.rect.height : 0;
  const least = Math.max(line, tablesOf(list, section, para)?.bottom ?? 0);
  // 앞 쪽에서 이어진 문단이면 이 쪽의 처음부터다. 다음 문단이 다른 쪽이나 다른 단에 있으면 누른 줄까지다.
  const top = first && first.page === page ? first.y : 0;
  const bottom = next && next.page === page && next.y >= least ? next.y : Math.max(least, top);
  const after = y > (top + bottom) / 2;
  const own = list.find(isOwn);
  return { para, after, page, x: first?.x || (own?.x ?? 0), y: after ? bottom : top, w: own?.placeW ?? 0 };
}
