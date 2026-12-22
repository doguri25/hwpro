import { describe, expect, test } from 'vitest';
import { nextLevel } from './power';

describe('배터리면 낮춘다', () => {
  test('배터리면 전체가 잔잔으로, 전원이 꽂히면 돌아온다. 모름은 낮추지 않는다', () => {
    expect(nextLevel('full', 'full', 'battery', 'power')).toBe('calm');
    expect(nextLevel('calm', 'full', 'mains', 'power')).toBe('full');
    expect(nextLevel('full', 'full', 'unknown', 'power')).toBe('full');
  });

  test('사용자가 고른 단계나 느려서 낮춘 것보다 높이지 않는다', () => {
    expect(nextLevel('calm', 'calm', 'mains', 'power')).toBe('calm');
    expect(nextLevel('still', 'full', 'mains', 'power')).toBe('still');
    expect(nextLevel('still', 'full', 'battery', 'power')).toBe('still');
    expect(nextLevel('still', 'calm', 'mains', 'user')).toBe('still');
    expect(nextLevel('still', 'full', 'mains', 'user')).toBe('full');
    expect(nextLevel('still', 'full', 'battery', 'user')).toBe('still');
  });
});
