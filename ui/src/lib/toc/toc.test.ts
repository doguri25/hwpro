import { expect, test } from 'vitest';
import { TOC_TEXT, mdRefusal, parseToc } from './toc';

test('차례 명령의 글을 읽는다', () => {
  expect(parseToc('')).toEqual({ refresh: false });
  expect(parseToc(' 2 ')).toEqual({ depth: 2, refresh: false });
  expect(parseToc('4수준까지')).toEqual({ depth: 4, refresh: false });
  for (const t of ['새로', '새로  고침', '새로고침', '고치기', '업데이트']) expect(parseToc(t), t).toEqual({ refresh: true });
  for (const t of ['0', '8', '12', '모두', '2 3']) expect(parseToc(t), t).toBeNull();
});

test('마크다운의 거절은 마크다운에 맞는 말로 바꾼다', () => {
  expect(mdRefusal('NOT_EDITABLE')).toBe(TOC_TEXT.mdOutside);
  expect(TOC_TEXT.mdOutside.startsWith(TOC_TEXT.outside.split('.')[0])).toBe(true);
  expect(mdRefusal('NO_HEADINGS')).toBe(TOC_TEXT.mdNoHeadings);
  expect(mdRefusal('NO_TOC')).toBeNull();
});
