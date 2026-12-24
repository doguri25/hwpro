// 누르기·끌기를 의도로 바꾼다. 좌표는 스크롤 내용 좌표(부르는 쪽이 스크롤을 더해 넘긴다).
import { toPage, type PagePlace } from './geometry';

export type PointerIntent =
  | { kind: 'place'; page: number; x: number; y: number; extend: boolean }
  | { kind: 'extendTo'; page: number; x: number; y: number };

const DRAG_THRESHOLD = 4; // px

/** 누른 자리에서 이만큼 움직였으면 누르기가 아니라 끌기다. */
export const isDrag = (from: { x: number; y: number }, x: number, y: number) => Math.hypot(x - from.x, y - from.y) > DRAG_THRESHOLD;

/** 링크를 여는 누르기인가: 맥은 ⌘, 그 밖은 Ctrl만 누른 채. */
export function opensLink(e: Pick<MouseEvent, 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>, isMac: boolean): boolean {
  return (isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey) && !e.shiftKey && !e.altKey;
}

export class PointerTracker {
  #start: { x: number; y: number } | null = null;
  #dragging = false;

  down(sx: number, sy: number, shift: boolean, places: PagePlace[]): PointerIntent | null {
    const at = toPage(places, sx, sy);
    if (!at) {
      this.up();
      return null;
    }
    this.#start = { x: sx, y: sy };
    this.#dragging = false;
    return { kind: 'place', ...at, extend: shift };
  }

  /** 누른 뒤 4px 넘게 움직였을 때부터 의도를 낸다. */
  move(sx: number, sy: number, places: PagePlace[]): PointerIntent | null {
    if (!this.#start) return null;
    if (!this.#dragging) {
      if (!isDrag(this.#start, sx, sy)) return null;
      this.#dragging = true;
    }
    const at = toPage(places, sx, sy);
    return at ? { kind: 'extendTo', ...at } : null;
  }

  up(): void {
    this.#start = null;
    this.#dragging = false;
  }
}
