import { describe, expect, test } from 'vitest';
import { shownPage } from './pageTotal';

describe('shownPage', () => {
  test('지금 쪽 번호가 쪽 수를 넘으면 쪽 수로 맞춘다', () => {
    expect(shownPage(5, 3)).toBe(3);
    expect(shownPage(2, 3)).toBe(2);
    expect(shownPage(1, 0)).toBe(1);
  });
});
