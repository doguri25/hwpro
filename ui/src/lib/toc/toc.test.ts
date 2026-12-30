import { expect, test } from 'vitest';
import { parseToc } from './toc';

test('차례 명령의 글을 읽는다', () => {
  expect(parseToc('')).toEqual({ refresh: false });
  expect(parseToc(' 2 ')).toEqual({ depth: 2, refresh: false });
  expect(parseToc('4수준까지')).toEqual({ depth: 4, refresh: false });
  for (const t of ['새로', '새로  고침', '새로고침', '고치기', '업데이트']) expect(parseToc(t), t).toEqual({ refresh: true });
  for (const t of ['0', '8', '12', '모두', '2 3']) expect(parseToc(t), t).toBeNull();
});
