import { describe, expect, test } from 'vitest';
import { cssVars, themeKeys } from './theme';

describe('theme find colors', () => {
  test('find colors come from theme tokens', () => {
    for (const k of themeKeys) {
      expect(Object.keys(cssVars(k))).toEqual(
        expect.arrayContaining(['--find-match', '--find-current', '--find-strike', '--find-new-bg', '--find-new-fg']),
      );
    }
  });
  test('find marks are translucent so body text stays readable', () => {
    for (const k of themeKeys) {
      const v = cssVars(k);
      for (const name of ['--find-match', '--find-current']) {
        const a = Number(/rgba\([^)]*,\s*([\d.]+)\)$/.exec(v[name])?.[1]);
        expect(a).toBeGreaterThan(0);
        expect(a).toBeLessThan(0.7);
      }
    }
  });
  test('find colors are visible on white paper in every theme', () => {
    // 흰 종이 위에 깔았을 때의 색이 흰색과 구별돼야 한다(오로라의 옅은 mark 색을 그대로 쓰면 거의 안 보인다).
    const onWhite = (css: string) => {
      const m = /rgba\((\d+),\s*(\d+),\s*(\d+),\s*([\d.]+)\)/.exec(css)!;
      const a = Number(m[4]);
      return [1, 2, 3].map((i) => Math.round(255 - (255 - Number(m[i])) * a));
    };
    const dist = (c: number[]) => Math.hypot(255 - c[0], 255 - c[1], 255 - c[2]);
    for (const k of themeKeys) {
      const v = cssVars(k);
      expect(dist(onWhite(v['--find-match']))).toBeGreaterThan(40);
      expect(dist(onWhite(v['--find-current']))).toBeGreaterThan(70);
      expect(v['--find-current-edge']).toMatch(/^#[0-9A-Fa-f]{6}$/);
    }
  });
});
