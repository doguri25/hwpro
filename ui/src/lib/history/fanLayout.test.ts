import { describe, expect, it } from 'vitest';
import { STACK_ANGLES, STACK_PIVOT, fanOpacity, fanWindow, sheetPose, visibleCount } from './fanLayout';

describe('fanLayout', () => {
  it('보이는 장수는 너비에 따라 5~9', () => {
    expect(visibleCount(400)).toBe(5);
    expect(visibleCount(1440)).toBe(9);
    expect(visibleCount(10_000)).toBe(9);
    expect(visibleCount(0)).toBe(5);
    expect(visibleCount(Number.NaN)).toBe(5);
    for (let w = 0; w <= 3000; w += 50) {
      const c = visibleCount(w);
      expect(c).toBeGreaterThanOrEqual(5);
      expect(c).toBeLessThanOrEqual(9);
      expect(c).toBeGreaterThanOrEqual(visibleCount(w - 50));
    }
  });

  it('fanWindow는 초점을 안에 두고 끝에서 멈춘다', () => {
    expect(fanWindow(20, 0, 7)).toEqual({ first: 0, last: 6 });
    expect(fanWindow(20, 19, 7)).toEqual({ first: 13, last: 19 });
    expect(fanWindow(3, 1, 7)).toEqual({ first: 0, last: 2 });
    expect(fanWindow(20, 10, 7)).toEqual({ first: 7, last: 13 });
    expect(fanWindow(0, 0, 7)).toEqual({ first: 0, last: -1 });
    // 넘친 초점은 끝으로 잡는다.
    expect(fanWindow(5, 99, 3)).toEqual({ first: 2, last: 4 });
    for (let f = 0; f < 20; f++) {
      const w = fanWindow(20, f, 7);
      expect(w.last - w.first + 1).toBe(7);
      expect(f).toBeGreaterThanOrEqual(w.first);
      expect(f).toBeLessThanOrEqual(w.last);
    }
  });

  it('겹친 종이 각도는 시연 값 그대로', () => {
    expect(STACK_ANGLES).toEqual([3.4, 6.1, 8.6]);
    expect(STACK_PIVOT).toEqual([11, 24, 36]);
  });

  it('펼친 종이는 종이에 가까운 것부터 각도가 커진다', () => {
    const poses = Array.from({ length: 7 }, (_, i) => sheetPose(i, 7));
    expect(poses[0].angle).toBeGreaterThan(STACK_ANGLES[2]);
    for (let i = 1; i < poses.length; i++) {
      expect(poses[i].angle).toBeGreaterThan(poses[i - 1].angle);
      expect(poses[i].dx).toBeGreaterThan(poses[i - 1].dx);
    }
    expect(sheetPose(0, 1)).toEqual(sheetPose(0, 1));
    expect(Number.isFinite(sheetPose(0, 1).angle)).toBe(true);
  });

  it('fanOpacity는 0..2는 그 번호, 그 뒤는 2', () => {
    expect([0, 1, 2, 3, 8].map(fanOpacity)).toEqual([0, 1, 2, 2, 2]);
  });
});
