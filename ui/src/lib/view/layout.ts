// 쪽 상자 배치, 보이는 범위, 확대 계산. 화면 그리기와 무관한 순수 함수.
import type { PageBox } from '../protocol';

export const PAGE_GAP = 28; // 쪽 사이 px(화면)
export const TOP_PAD = 96; // 알약 줄 아래
export const BOTTOM_PAD = 140; // 입력 막대 위
export const ZOOM_MIN = 0.25;
export const ZOOM_MAX = 4;
export const ZOOM_STEP = 1.1;
const SIDE_PAD = 24;
/** 열면 창 너비의 이만큼에 쪽 너비를 맞춘다(정할 것 U2). */
export const DEFAULT_FIT_RATIO = 0.56;

/** 화면 px, 확대 적용. */
export interface Slot {
  index: number;
  top: number;
  left: number;
  width: number;
  height: number;
}

export function layoutPages(
  pages: PageBox[],
  zoom: number,
  viewportWidth: number,
): { slots: Slot[]; totalHeight: number; totalWidth: number } {
  const slots: Slot[] = [];
  let y = TOP_PAD;
  let maxW = 0;
  for (let i = 0; i < pages.length; i++) {
    const p = pages[i];
    const width = p.width * zoom;
    const height = p.height * zoom;
    if (i > 0) y += PAGE_GAP;
    slots.push({
      index: p.index,
      top: y,
      left: Math.max(SIDE_PAD, (viewportWidth - width) / 2),
      width,
      height,
    });
    y += height;
    if (width > maxW) maxW = width;
  }
  return {
    slots,
    totalHeight: y + BOTTOM_PAD,
    totalWidth: pages.length === 0 ? viewportWidth : Math.max(viewportWidth, maxW + SIDE_PAD * 2),
  };
}

/** 위아래 `overscanScreens` 화면 만큼 넓힌 띠와 겹치는 쪽의 처음·끝 위치(slots 배열 안 위치). 쪽이 없으면 null. */
export function visibleRange(
  slots: Slot[],
  scrollTop: number,
  viewportHeight: number,
  overscanScreens = 1,
): { first: number; last: number } | null {
  const n = slots.length;
  if (n === 0) return null;
  const lo = scrollTop - overscanScreens * viewportHeight;
  const hi = scrollTop + viewportHeight + overscanScreens * viewportHeight;
  // 쪽은 위에서 아래로 쌓이므로 이분 탐색한다.
  let a = 0;
  let b = n; // 첫 번째로 bottom > lo 인 쪽
  while (a < b) {
    const m = (a + b) >> 1;
    if (slots[m].top + slots[m].height > lo) b = m;
    else a = m + 1;
  }
  const first = Math.min(a, n - 1);
  let c = first;
  let d = n; // 첫 번째로 top >= hi 인 쪽
  while (c < d) {
    const m = (c + d) >> 1;
    if (slots[m].top >= hi) d = m;
    else c = m + 1;
  }
  const last = Math.max(first, c - 1);
  return { first, last };
}

/** 화면 세로 가운데 선을 지나는 쪽. 틈이나 여백이면 가장 가까운 쪽. 쪽이 없으면 0. */
export function currentPage(slots: Slot[], scrollTop: number, viewportHeight: number): number {
  if (slots.length === 0) return 0;
  const mid = scrollTop + viewportHeight / 2;
  let best = 0;
  let bestDist = Infinity;
  // 이분 탐색으로 가까운 곳을 찾고 앞뒤 한 칸씩 본다.
  let a = 0;
  let b = slots.length;
  while (a < b) {
    const m = (a + b) >> 1;
    if (slots[m].top + slots[m].height > mid) b = m;
    else a = m + 1;
  }
  for (let i = Math.max(0, a - 1); i <= Math.min(slots.length - 1, a); i++) {
    const s = slots[i];
    const dist = mid < s.top ? s.top - mid : mid > s.top + s.height ? mid - (s.top + s.height) : 0;
    if (dist < bestDist) {
      bestDist = dist;
      best = i;
    }
  }
  return slots[best].index;
}

export function clampZoom(z: number): number {
  if (!Number.isFinite(z)) return 1;
  return Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, z));
}

/** 열었을 때의 확대: 쪽 너비가 창 너비의 56%가 되게, 0.5~1.25 안으로. */
export function defaultZoom(page: PageBox, viewportWidth: number): number {
  if (!(page.width > 0)) return 1;
  const z = (viewportWidth * DEFAULT_FIT_RATIO) / page.width;
  return Math.min(1.25, Math.max(0.5, z));
}

/**
 * 확대를 바꿀 때 앵커(스크롤 상자 안 좌표) 아래의 문서 점이 제자리에 남는 새 스크롤 값.
 * 문서 좌표를 확대에 비례한다고 본다(쪽 사이 틈·위아래 여백이 확대와 무관한 상수라서 생기는 오차는 호출한 쪽이
 * 배치를 다시 계산한 뒤 필요하면 보정한다).
 */
export function zoomAround(
  old: { zoom: number; scrollTop: number; scrollLeft: number },
  newZoom: number,
  anchor: { x: number; y: number },
): { scrollTop: number; scrollLeft: number } {
  const k = newZoom / old.zoom;
  return {
    scrollTop: Math.max(0, (old.scrollTop + anchor.y) * k - anchor.y),
    scrollLeft: Math.max(0, (old.scrollLeft + anchor.x) * k - anchor.x),
  };
}
