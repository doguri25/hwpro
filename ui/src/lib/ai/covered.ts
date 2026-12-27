// 종이에 칠한 네모를 떠 있는 것이 가리는가. 떠 있는 것은 저마다 `data-floats`를 단다(빠진 것은 floats.test.ts가 잡는다).
import type { Box } from '../edit/geometry';

/** `boxes`는 `layer`의 왼쪽 위에서 잰 네모다. 알림처럼 늘 있고 투명해졌다 나타나는 것은 보일 때만 센다. */
export function floatsOver(layer: Element, boxes: Box[]): boolean {
  const o = layer.getBoundingClientRect();
  for (const el of document.querySelectorAll('[data-floats]')) {
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    if (!boxes.some((b) => meets(r, { left: b.left + o.left, top: b.top + o.top, width: b.width, height: b.height }))) continue;
    const s = getComputedStyle(el);
    if (s.visibility !== 'hidden' && s.opacity !== '0') return true;
  }
  return false;
}

/** 두 네모가 겹치는가(변만 닿은 것은 아니다). */
export const meets = (a: Box, b: Box): boolean =>
  a.left < b.left + b.width && b.left < a.left + a.width && a.top < b.top + b.height && b.top < a.top + a.height;
