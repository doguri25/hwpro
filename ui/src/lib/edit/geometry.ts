// 덧그림 층 좌표 계산. 쪽 좌표(px@96dpi, 쪽 왼쪽 위가 0,0)와 스크롤 내용 좌표 사이의 순수 함수.
// 뷰포트 좌표가 아니다: 스크롤 위치를 빼고 더하는 일은 부르는 쪽이 한다.
import type { CaretRect, PicItem, SelRect } from '../protocol';
import type { Slot } from '../view/layout';

/** 쪽이 스크롤 내용 안에 놓인 자리(화면 px). width·height는 확대가 적용된 쪽 크기: 있어야 쪽 안 판정·자르기가 된다. */
export interface PagePlace {
  page: number;
  left: number;
  top: number;
  scale: number;
  width?: number;
  height?: number;
}

/** layout.ts의 `layoutPages().slots`와 확대 배율에서 PagePlace[]를 만든다. */
export function placesFrom(slots: Slot[], scale: number): PagePlace[] {
  return slots.map((s) => ({ page: s.index, left: s.left, top: s.top, scale, width: s.width, height: s.height }));
}

export function toScreen(p: PagePlace, x: number, y: number): { x: number; y: number } {
  return { x: p.left + x * p.scale, y: p.top + y * p.scale };
}

function dist1d(v: number, lo: number, hi: number): number {
  return v < lo ? lo - v : v > hi ? v - hi : 0;
}

/** 스크롤 내용 좌표 → 쪽 좌표. 어느 쪽 안도 아니면 가장 가까운 쪽으로 보내고 그 쪽 안으로 자른다. 쪽이 없으면 null. */
export function toPage(places: PagePlace[], sx: number, sy: number): { page: number; x: number; y: number } | null {
  if (places.length === 0) return null;
  let best = places[0];
  let bestD = Infinity;
  for (const p of places) {
    const h = p.height ?? 0;
    const w = p.width ?? 0;
    // 쪽은 세로로 쌓이므로 세로 거리를 먼저, 같으면 가로 거리로 가른다.
    const d = dist1d(sy, p.top, p.top + h) * 1e6 + dist1d(sx, p.left, p.left + w);
    if (d < bestD) {
      bestD = d;
      best = p;
    }
  }
  let x = (sx - best.left) / best.scale;
  let y = (sy - best.top) / best.scale;
  if (best.width !== undefined) x = Math.min(Math.max(x, 0), best.width / best.scale);
  if (best.height !== undefined) y = Math.min(Math.max(y, 0), best.height / best.scale);
  return { page: best.page, x, y };
}

function find(places: PagePlace[], page: number): PagePlace | undefined {
  return places.find((p) => p.page === page);
}

export function caretBox(places: PagePlace[], r: CaretRect): { left: number; top: number; height: number } | null {
  const p = find(places, r.page);
  if (!p) return null;
  const s = toScreen(p, r.x, r.y);
  return { left: s.x, top: s.y, height: r.height * p.scale };
}

/** 높이 `height`인 것을 보이는 칸(top~top+height) 안에 두는 자리. 이미 안이면 그대로이고, 칸의 크기를 모르면(0) 건드리지 않는다. */
export function withinView(top: number, height: number, view: { top: number; height: number } | null | undefined): number {
  if (!view || view.height <= 0) return top;
  return Math.max(view.top, Math.min(top, view.top + view.height - height));
}

export function selBoxes(
  places: PagePlace[],
  rects: SelRect[],
): { left: number; top: number; width: number; height: number }[] {
  const out: { left: number; top: number; width: number; height: number }[] = [];
  for (const r of rects) {
    const p = find(places, r.page);
    if (!p) continue;
    const s = toScreen(p, r.x, r.y);
    out.push({ left: s.x, top: s.y, width: r.width * p.scale, height: r.height * p.scale });
  }
  return out;
}

export interface Box { left: number; top: number; width: number; height: number }

/** 그림 하나(쪽 px)의 화면 네모(스크롤 내용 px). 그 쪽이 배치되지 않았으면 null. */
export function picBox(places: PagePlace[], item: Pick<PicItem, 'page' | 'x' | 'y' | 'width' | 'height'>): Box | null {
  const p = find(places, item.page);
  if (!p) return null;
  const s = toScreen(p, item.x, item.y);
  return { left: s.x, top: s.y, width: item.width * p.scale, height: item.height * p.scale };
}

/** 찾은 곳 하나의 화면 네모들과, 바뀔 글을 붙일 자리(마지막 네모 오른쪽 끝). 배치되지 않은 쪽의 네모는 빠지고, 보이는 쪽이 없으면 boxes 빈 열. */
export function matchBoxes(
  places: PagePlace[],
  rects: SelRect[],
): { boxes: Box[]; tail: { left: number; top: number; height: number } | null } {
  const boxes = selBoxes(places, rects);
  const last = boxes[boxes.length - 1];
  return { boxes, tail: last ? { left: last.left + last.width, top: last.top, height: last.height } : null };
}

/** 커서(top~top+height)가 보이는 칸에서 margin 안쪽에 들게 하는 새 scrollTop. 이미 보이면 null. */
export function scrollToReveal(
  viewTop: number,
  viewHeight: number,
  top: number,
  height: number,
  margin = 48,
): number | null {
  if (top < viewTop + margin) return Math.max(0, top - margin);
  if (top + height > viewTop + viewHeight - margin) {
    // 칸보다 크면 위쪽을 우선한다.
    return Math.max(0, Math.min(top - margin, top + height + margin - viewHeight));
  }
  return null;
}

/** 네모들 가운데 쪽마다 첫 것. */
export const firstOnPages = (rects: SelRect[]): SelRect[] => rects.filter((r, i) => r.page !== rects[i - 1]?.page);

/** 쪽마다 그려지는 것(머리말·꼬리말)의 네모들 가운데 지금 자리에서 가장 덜 움직이고 볼 수 있는 쪽의 것. 배치된 쪽이 없으면 빈 열. */
export function nearestRects(places: PagePlace[], rects: SelRect[], viewTop: number, viewHeight: number, margin: number): SelRect[] {
  let best: { page: number; far: number } | null = null;
  for (const r of firstOnPages(rects)) {
    const [box] = selBoxes(places, [r]);
    if (!box) continue;
    const far = Math.abs((scrollToReveal(viewTop, viewHeight, box.top, box.height, margin) ?? viewTop) - viewTop);
    if (!best || far < best.far) best = { page: r.page, far };
  }
  return best ? rects.filter((r) => r.page === best.page) : [];
}
