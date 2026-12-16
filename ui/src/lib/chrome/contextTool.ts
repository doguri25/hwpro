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
  /** 견본 색(`#rrggbb`). 있으면 글 앞에 작은 동그라미로 그린다. */
  swatch?: string;
  /** 누를 수 없는 읽기 칸(지금 크기 따위). `disabled`와 함께 쓰며, 꺼진 버튼의 흐림 대신 또렷한 읽기 모양으로 그린다. */
  readout?: boolean;
  /** 눌림이 섞여 있다(`aria-pressed="mixed"`). `pressed`보다 앞선다. */
  mixed?: boolean;
}

/** 맥락 도구와 보이는 영역 가장자리 사이에 남기는 여백(px). */
export const EDGE_MARGIN = 8;

/**
 * 고른 네모 위에 띠를 둔다. 위에 자리가 없으면 아래, 가로는 보이는 영역 안쪽 `edge`px 여백 안으로 민다.
 * `anchor`·`view`는 같은 좌표계(스크롤 내용 px). 돌려주는 left/top도 그 좌표계.
 */
export function placeTool(
  anchor: Rect,
  tool: { width: number; height: number },
  view: Rect,
  gap = 8,
  edge = EDGE_MARGIN,
): { left: number; top: number; below: boolean } {
  const above = anchor.top - gap - tool.height;
  const below = above < view.top;
  const top = below ? anchor.top + anchor.height + gap : above;
  const center = anchor.left + anchor.width / 2 - tool.width / 2;
  const maxLeft = view.left + view.width - edge - tool.width;
  // 띠가 영역보다 넓으면 왼쪽 여백에 붙인다.
  const left = Math.max(view.left + edge, Math.min(center, maxLeft));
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

/** 둘째 줄을 오가는 자리: `row` 0은 첫 줄, 1은 둘째 줄. `main`은 둘째 줄을 열기 전 첫 줄 자리(돌아올 곳). */
export interface ToolPos {
  row: 0 | 1;
  i: number;
  main: number;
}

/**
 * ↓는 둘째 줄의 첫 켜진 항목으로 들어가고, ↑는 첫 줄의 `main` 자리로 돌아온다.
 * 갈 곳이 없으면(둘째 줄이 비었거나 모두 꺼짐, 이미 그 줄) `null`이다.
 */
export function nextIndex2(sub: ToolItem[], at: ToolPos, key: 'ArrowDown' | 'ArrowUp'): ToolPos | null {
  if (key === 'ArrowDown') {
    if (at.row === 1) return null;
    const i = nextIndex(sub, -1, 'Home');
    return sub[i] && !sub[i].disabled ? { row: 1, i, main: at.i } : null;
  }
  if (at.row === 0) return null;
  return { row: 0, i: at.main, main: at.main };
}
