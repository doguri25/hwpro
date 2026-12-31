import { expect, test } from 'vitest';
import { TOC_TEXT, mdRefusal, parseToc, tocSaid } from './toc';

test('차례 명령의 글을 읽는다', () => {
  expect(parseToc('')).toEqual({ refresh: false });
  expect(parseToc(' 2 ')).toEqual({ depth: 2, refresh: false });
  expect(parseToc('4수준까지')).toEqual({ depth: 4, refresh: false });
  for (const t of ['새로', '새로  고침', '새로고침', '고치기', '업데이트']) expect(parseToc(t), t).toEqual({ refresh: true });
  for (const t of ['0', '8', '12', '모두', '2 3']) expect(parseToc(t), t).toBeNull();
});

test('마크다운에서 셋보다 깊이 물으면 셋째 수준까지임을 알린다', () => {
  expect(tocSaid('md', { depth: 4, refresh: false }, false)).toBe('마크다운의 차례에는 세 수준까지만 담습니다.');
  expect(tocSaid('md', { depth: 7, refresh: false }, true)).toBe(TOC_TEXT.mdDeepest);
  expect(tocSaid('md', { depth: 3, refresh: false }, false)).toBe(TOC_TEXT.mdPut);
  expect(tocSaid('md', { refresh: true }, false)).toBe(TOC_TEXT.renewed);
  expect(tocSaid('md', { refresh: false }, true)).toBe(TOC_TEXT.same);
  expect(tocSaid('hwpx', { depth: 4, refresh: false }, false)).toBe(TOC_TEXT.put);
  expect(tocSaid('hwpx', { depth: 4, refresh: false }, true)).toBe(TOC_TEXT.same);
});

test('마크다운의 거절은 마크다운에 맞는 말로 바꾼다', () => {
  expect(mdRefusal('NOT_EDITABLE')).toBe(TOC_TEXT.mdOutside);
  expect(TOC_TEXT.mdOutside.startsWith(TOC_TEXT.outside.split('.')[0])).toBe(true);
  expect(mdRefusal('NO_HEADINGS')).toBe(TOC_TEXT.mdNoHeadings);
  expect(mdRefusal('NO_TOC')).toBeNull();
});
