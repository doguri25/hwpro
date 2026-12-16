// 맥락 도구 틀의 계산(내용은 모른다): 놓을 자리와 화살표 이동.
import type { Box } from '../edit/geometry';

/** 스크롤 내용 px의 네모. 편집 화면의 다른 네모(`Box`)와 같은 모양이다. */
export type Rect = Box;

export interface ToolItem {
  id: string;
  label: string;
  pressed?: boolean;
  disabled?: boolean;
  danger?: boolean;
}

/**
 * 고른 네모 위에 띠를 둔다. 위에 자리가 없으면 아래, 가로는 보이는 영역 안으로 자른다.
 * `anchor`·`view`는 같은 좌표계(스크롤 내용 px). 돌려주는 left/top도 그 좌표계.
 */
export function placeTool(
  anchor: Rect,
  tool: { width: number; height: number },
  view: Rect,
  gap = 8,
): { left: number; top: number; below: boolean } {
  const above = anchor.top - gap - tool.height;
  const below = above < view.top;
  const top = below ? anchor.top + anchor.height + gap : above;
  const center = anchor.left + anchor.width / 2 - tool.width / 2;
  const maxLeft = view.left + view.width - tool.width;
  // 띠가 영역보다 넓으면 왼쪽 끝에 붙인다.
  const left = Math.max(view.left, Math.min(center, maxLeft));
  return { left, top, below };
}

/** 화살표·Home·End로 옮길 다음 항목. 꺼진 항목은 건너뛰고 끝에서 돌아간다. 갈 곳이 없으면 그대로. */
export function nextIndex(
  items: ToolItem[],
  i: number,
  key: 'ArrowLeft' | 'ArrowRight' | 'Home' | 'End',
): number {
  const n = items.length;
  if (n === 0) return i;
  const on = (k: number) => !items[k]?.disabled;
  if (key === 'Home') {
    for (let k = 0; k < n; k++) if (on(k)) return k;
    return i;
  }
  if (key === 'End') {
    for (let k = n - 1; k >= 0; k--) if (on(k)) return k;
    return i;
  }
  const step = key === 'ArrowRight' ? 1 : -1;
  for (let d = 1; d <= n; d++) {
    const k = (((i + step * d) % n) + n) % n;
    if (on(k)) return k;
  }
  return i;
}
