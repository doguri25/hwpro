// 누르기·끌기를 의도로 바꾼다. 좌표는 스크롤 내용 좌표(부르는 쪽이 스크롤을 더해 넘긴다).
import { toPage, type PagePlace } from './geometry';

export type PointerIntent =
  | { kind: 'place'; page: number; x: number; y: number; extend: boolean }
  | { kind: 'extendTo'; page: number; x: number; y: number };

const DRAG_THRESHOLD = 4; // px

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
      if (Math.hypot(sx - this.#start.x, sy - this.#start.y) <= DRAG_THRESHOLD) return null;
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
