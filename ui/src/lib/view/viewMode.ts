// 보기 방식(한 쪽·두 쪽·모두 보기)과 확대에 따른 전환. 화면 그리기와 무관한 순수 함수.
// 보기 방식은 쪽 상자를 어떻게 늘어놓느냐일 뿐이라서 조판(쪽 나눔·쪽 번호)에는 영향이 없다.
import type { PageBox } from '../protocol';

export type ViewMode = 'single' | 'double' | 'grid';

/** 경계에 여유를 둔 값(기술문서 "확대에 따른 전환"): 확대가 경계 근처에서 흔들려도 보기가 깜빡이지 않는다. */
export const TO_DOUBLE = 0.45; // 한 쪽 → 두 쪽: r ≤ 이 값
export const TO_SINGLE = 0.55; // 두 쪽 → 한 쪽: r > 이 값
export const TO_GRID = 0.18; // 두 쪽 → 모두 보기: r ≤ 이 값
export const FROM_GRID = 0.22; // 모두 보기 → 두 쪽: r > 이 값
/** 모두 보기를 일부러 부를 때(`/쪽`) 쪽 너비가 창 너비의 이만큼이 되게 줄인다(TO_GRID 안쪽, 창에 대여섯 쪽). */
export const GRID_FIT_RATIO = 0.15;

/**
 * 비 r(= 쪽 너비 × 확대 / 창 너비)로 다음 보기 방식을 정한다. 경계 사이(히스테리시스)에서는 지금 방식을 지킨다.
 * 창 크기가 갑자기 바뀌어 r이 두 경계를 한꺼번에 넘으면 차례로 건너간다.
 */
export function nextMode(prev: ViewMode, r: number): ViewMode {
  if (!Number.isFinite(r) || r <= 0) return prev;
  let m = prev;
  for (let i = 0; i < 2; i++) {
    if (m === 'single' && r <= TO_DOUBLE) m = 'double';
    else if (m === 'double' && r <= TO_GRID) m = 'grid';
    else if (m === 'double' && r > TO_SINGLE) m = 'single';
    else if (m === 'grid' && r > FROM_GRID) m = 'double';
    else break;
  }
  return m;
}

/** 모양 글쇠(Mod+B 등)를 받아도 되는 보기인가. 모두 보기는 보기 전용이라 보이지 않는 선택에 모양이 들어가지 않게 막는다. */
export function acceptsFormatKeys(mode: ViewMode): boolean {
  return mode !== 'grid';
}

/** 쪽 가운데 가장 넓은 쪽의 너비(문서 px). 쪽이 없으면 0. */
export function widestPage(pages: PageBox[]): number {
  let w = 0;
  for (const p of pages) if (p.width > w) w = p.width;
  return w;
}

/** 확대 `zoom`일 때의 r. 쪽이나 창이 없으면 NaN(nextMode는 NaN이면 지금 방식을 지킨다). */
export function fitRatio(pages: PageBox[], zoom: number, viewportWidth: number): number {
  const w = widestPage(pages);
  return w > 0 && viewportWidth > 0 ? (w * zoom) / viewportWidth : NaN;
}

/** 쪽 너비가 창 너비의 `ratio`배가 되는 확대(쪽이나 창이 없으면 1). */
export function zoomForRatio(pages: PageBox[], viewportWidth: number, ratio: number): number {
  const w = widestPage(pages);
  return w > 0 && viewportWidth > 0 ? (viewportWidth * ratio) / w : 1;
}
