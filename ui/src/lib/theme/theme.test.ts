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

describe('theme picture colors', () => {
  const lum = (hex: string) => {
    const n = parseInt(hex.slice(1), 16);
    const lin = (c: number) => {
      const x = c / 255;
      return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * lin((n >> 16) & 255) + 0.7152 * lin((n >> 8) & 255) + 0.0722 * lin(n & 255);
  };
  const contrast = (a: string, b: string) => {
    const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
    return (x + 0.05) / (y + 0.05);
  };
  const names = ['--pic-edge', '--pic-handle', '--pic-handle-edge', '--pic-preview', '--pic-locked'];

  test('picture overlay colors come from theme tokens', () => {
    for (const k of themeKeys) expect(Object.keys(cssVars(k))).toEqual(expect.arrayContaining(names));
  });
  test('frame and handles read on white paper and on dark pictures', () => {
    for (const k of themeKeys) {
      const v = cssVars(k);
      for (const n of ['--pic-edge', '--pic-handle', '--pic-handle-edge']) expect(v[n]).toMatch(/^#[0-9A-Fa-f]{6}$/);
      // 테두리 색은 흰 종이 위에서, 손잡이 속(밝은 색)은 어두운 그림 위에서 보인다. 둘은 서로 갈린다.
      expect(contrast(v['--pic-edge'], '#FFFFFF')).toBeGreaterThan(3);
      expect(contrast(v['--pic-handle-edge'], '#FFFFFF')).toBeGreaterThan(3);
      expect(contrast(v['--pic-handle'], '#000000')).toBeGreaterThan(3);
      expect(contrast(v['--pic-handle'], v['--pic-handle-edge'])).toBeGreaterThan(3);
    }
  });
  test('preview and locked frame are translucent so the document stays readable', () => {
    for (const k of themeKeys) {
      const v = cssVars(k);
      for (const n of ['--pic-preview', '--pic-locked']) {
        const a = Number(/rgba\([^)]*,\s*([\d.]+)\)$/.exec(v[n])?.[1]);
        expect(a).toBeGreaterThan(0);
        expect(a).toBeLessThan(n === '--pic-preview' ? 0.4 : 0.9);
      }
    }
  });
});
