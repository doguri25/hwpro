// 쪽 상자 배치, 보이는 범위, 확대 계산. 화면 그리기와 무관한 순수 함수.
import type { PageBox } from '../protocol';
import type { ViewMode } from './viewMode';

export const PAGE_GAP = 28; // 쪽 사이 px(화면)
export const TOP_PAD = 96; // 알약 줄 아래
export const BOTTOM_PAD = 140; // 입력 막대 위
/**
 * 모두 보기가 되려면 쪽 너비가 창 너비의 18% 이하여야 한다(viewMode의 TO_GRID). A4(794px) 쪽은 창이 440px만 돼도,
 * 가로 A4(1123px)는 창이 620px만 돼도 이 값에서 모두 보기에 닿는다. 그래서 0.25에서 0.1로 낮춘다.
 */
export const ZOOM_MIN = 0.1;
export const ZOOM_MAX = 4;
export const ZOOM_STEP = 1.1;
const SIDE_PAD = 24;
/** 두 쪽 보기에서 두 쪽 사이 가로 틈(기록 부채의 바뀐 곳 빛 띠가 들어갈 만큼). */
export const SPREAD_GAP = 32;
/** 모두 보기 격자의 가로 틈. 세로 틈은 PAGE_GAP. */
export const GRID_GAP = 20;
/** 열면 창 너비의 이만큼에 쪽 너비를 맞춘다(정할 것 U2). */
export const DEFAULT_FIT_RATIO = 0.56;

/** 화면 px, 확대 적용. */
export interface Slot {
  index: number;
  top: number;
  left: number;
  width: number;
  height: number;
  /** 두 쪽·모두 보기에서만: 이 쪽이 놓인 줄의 아래 끝(줄에서 가장 큰 쪽 기준). 한 쪽 보기에는 없다. */
  rowBottom?: number;
}

export interface Layout {
  slots: Slot[];
  totalHeight: number;
  totalWidth: number;
}

/**
 * 쪽 상자를 놓는다. 쪽 번호(`index`)와 쪽 나눔은 핵심부가 준 그대로이고, 보기 방식은 상자를 어디에 놓느냐만 바꾼다.
 * `single`(기본): 세로 한 줄. `double`: 첫 쪽부터 둘씩 한 줄(왼쪽·오른쪽 쪽이 가운데 틈을 마주 본다). `grid`: 창 너비에 들어가는 만큼 격자.
 */
export function layoutPages(pages: PageBox[], zoom: number, viewportWidth: number, mode: ViewMode = 'single'): Layout {
  if (mode === 'double') return layoutRows(pages, zoom, viewportWidth, 2);
  if (mode === 'grid') return layoutRows(pages, zoom, viewportWidth, gridColumns(pages, zoom, viewportWidth));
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

/** 모두 보기의 한 줄에 놓이는 쪽 수: 가장 넓은 쪽 기준으로 창 너비에 들어가는 만큼(적어도 1). */
export function gridColumns(pages: PageBox[], zoom: number, viewportWidth: number): number {
  let maxW = 0;
  for (const p of pages) maxW = Math.max(maxW, p.width * zoom);
  if (maxW <= 0) return 1;
  const fit = Math.floor((viewportWidth - SIDE_PAD * 2 + GRID_GAP) / (maxW + GRID_GAP));
  return Math.max(1, fit);
}

/** 줄마다 `perRow`쪽씩. perRow가 2면 두 쪽 보기(펼침면), 그보다 크면 격자. 줄 전체를 가운데 놓는다. */
function layoutRows(pages: PageBox[], zoom: number, viewportWidth: number, perRow: number): Layout {
  const slots: Slot[] = [];
  let maxW = 0;
  for (const p of pages) maxW = Math.max(maxW, p.width * zoom);
  const spread = perRow === 2;
  const gap = spread ? SPREAD_GAP : GRID_GAP;
  const cols = Math.max(1, Math.min(perRow, pages.length));
  const rowW = cols * maxW + (cols - 1) * gap;
  const totalWidth = pages.length === 0 ? viewportWidth : Math.max(viewportWidth, rowW + SIDE_PAD * 2);
  const x0 = (totalWidth - rowW) / 2;
  let y = TOP_PAD;
  for (let start = 0; start < pages.length; start += perRow) {
    const row = pages.slice(start, start + perRow);
    let rowH = 0;
    for (const p of row) rowH = Math.max(rowH, p.height * zoom);
    if (start > 0) y += PAGE_GAP;
    const first = slots.length;
    row.forEach((p, c) => {
      const width = p.width * zoom;
      const cell = x0 + c * (maxW + gap);
      // 펼침면은 두 쪽이 가운데 틈을 마주 본다(왼쪽 쪽은 오른쪽 맞춤, 오른쪽 쪽은 왼쪽 맞춤). 격자는 칸 가운데.
      const left = spread ? (c === 0 ? cell + maxW - width : cell) : cell + (maxW - width) / 2;
      slots.push({ index: p.index, top: y, left, width, height: p.height * zoom });
    });
    for (let i = first; i < slots.length; i++) slots[i].rowBottom = y + rowH;
    y += rowH;
  }
  return { slots, totalHeight: y + BOTTOM_PAD, totalWidth };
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
  const bottomOf = (s: Slot) => s.rowBottom ?? s.top + s.height;
  const lo = scrollTop - overscanScreens * viewportHeight;
  const hi = scrollTop + viewportHeight + overscanScreens * viewportHeight;
  // 쪽은 위에서 아래로 쌓이므로 이분 탐색한다.
  let a = 0;
  let b = n; // 첫 번째로 bottom > lo 인 쪽
  while (a < b) {
    const m = (a + b) >> 1;
    if (bottomOf(slots[m]) > lo) b = m;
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
  const bottomOf = (s: Slot) => s.rowBottom ?? s.top + s.height;
  let best = 0;
  let bestDist = Infinity;
  // 이분 탐색으로 가까운 곳을 찾고 앞뒤 한 칸씩 본다.
  let a = 0;
  let b = slots.length;
  while (a < b) {
    const m = (a + b) >> 1;
    if (bottomOf(slots[m]) > mid) b = m;
    else a = m + 1;
  }
  // 한 줄에 여러 쪽이 놓이는 보기(두 쪽·모두)에서는 같은 줄의 쪽을 모두 본다. 가운데 선에서 거리가 같으면 왼쪽 쪽.
  let lo = Math.max(0, a - 1);
  let hi = Math.min(slots.length - 1, a);
  while (lo > 0 && slots[lo - 1].top === slots[lo].top) lo--;
  while (hi + 1 < slots.length && slots[hi + 1].top === slots[hi].top) hi++;
  for (let i = lo; i <= hi; i++) {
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
