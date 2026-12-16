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
});
