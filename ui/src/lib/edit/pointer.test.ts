import { describe, expect, it } from 'vitest';
import type { PagePlace } from './geometry';
import { opensLink, PointerTracker } from './pointer';

const places: PagePlace[] = [{ page: 0, left: 50, top: 100, scale: 1, width: 800, height: 1000 }];

it('링크는 맥에서 ⌘, 그 밖에서 Ctrl 하나만 누른 채 누를 때 연다', () => {
  const key = (k: string) => ({ ctrlKey: k.includes('c'), metaKey: k.includes('m'), shiftKey: k.includes('s'), altKey: k.includes('a') });
  const opens = (mac: boolean) => ['', 'c', 'm', 'cm', 'cs', 'ms', 'ca', 'ma', 's'].filter((k) => opensLink(key(k), mac));
  expect([opens(false), opens(true)]).toEqual([['c'], ['m']]);
});

describe('PointerTracker', () => {
  it('down places the caret', () => {
    const t = new PointerTracker();
    expect(t.down(150, 200, false, places)).toEqual({ kind: 'place', page: 0, x: 100, y: 100, extend: false });
  });

  it('shift click extends', () => {
    const t = new PointerTracker();
    expect(t.down(150, 200, true, places)).toEqual({ kind: 'place', page: 0, x: 100, y: 100, extend: true });
  });

  it('pointer drag starts after 4px', () => {
    const t = new PointerTracker();
    t.down(150, 200, false, places);
    expect(t.move(153, 200, places)).toBeNull(); // 3px
    expect(t.move(154, 200, places)).toBeNull(); // 정확히 4px는 아직
    expect(t.move(156, 200, places)).toEqual({ kind: 'extendTo', page: 0, x: 106, y: 100 });
    // 한 번 시작하면 다시 가까워져도 계속 따라간다
    expect(t.move(151, 200, places)).toEqual({ kind: 'extendTo', page: 0, x: 101, y: 100 });
  });

  it('move without down or after up does nothing', () => {
    const t = new PointerTracker();
    expect(t.move(500, 500, places)).toBeNull();
    t.down(150, 200, false, places);
    t.up();
    expect(t.move(500, 500, places)).toBeNull();
  });

  it('down without pages does not start tracking', () => {
    const t = new PointerTracker();
    expect(t.down(1, 1, false, [])).toBeNull();
    expect(t.move(500, 500, places)).toBeNull();
  });
});
