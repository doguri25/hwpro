// 고치는 각주의 왼쪽 금(N6 ①): 글 네모에서 조각마다 자리 하나.
import { describe, expect, test } from 'vitest';
import type { SelRect } from '../protocol';
import { noteMarks } from './noteBand';

const line = (page: number, x: number, y: number): SelRect => ({ page, x, y, width: 100, height: 10 });

describe('noteMarks', () => {
  test('한 줄이면 번호 왼쪽에 줄 높이만 한 금 하나다', () => {
    expect(noteMarks({ page: 0, x: 90, y: 500, height: 10 }, [line(0, 90, 500)])).toEqual([{ page: 0, x: 90 - 18 - 6, top: 500, height: 10 }]);
  });

  test('여러 줄이면 가장 왼쪽 글에 맞추고 모든 줄을 덮는다', () => {
    const lines = [line(0, 90, 500), line(0, 60, 516), line(0, 60, 532)];
    expect(noteMarks({ page: 0, x: 90, y: 500, height: 10 }, lines)).toEqual([{ page: 0, x: 54, top: 500, height: 42 }]);
  });

  test('다음 쪽이나 옆 단으로 이어지면 조각마다 하나다', () => {
    const marks = noteMarks({ page: 0, x: 90, y: 800, height: 10 }, [line(0, 90, 800), line(0, 300, 700), line(1, 60, 750), line(1, 60, 766)]);
    expect(marks.map((m) => [m.page, m.x, m.top, m.height])).toEqual([[0, 66, 800, 10], [0, 294, 700, 10], [1, 54, 750, 26]]);
  });

  test('글이 없으면 커서 높이의 금 하나, 커서도 없으면 없다', () => {
    expect(noteMarks({ page: 2, x: 90, y: 500, height: 12 }, [])).toHaveLength(1);
    expect(noteMarks(null, [])).toEqual([]);
  });
});
