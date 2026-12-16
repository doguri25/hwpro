import { expect, test } from 'vitest';
import { findBarValue, parseFindQuery } from './findQuery';

test.each([
  ['"시험', { find: '시험', replace: null }],
  ['"시험"', { find: '시험', replace: null }],
  ['“시험” “검사”', { find: '시험', replace: '검사' }],
  ['"시험" "', { find: '시험', replace: '' }],
  ['"시험" ""', { find: '시험', replace: '' }],
  ['"시험" 나머지', { find: '시험', replace: null }],
  [`'그가 "왔다"' '갔다'`, { find: '그가 "왔다"', replace: '갔다' }], // quotes inside find text
  ['"a.*(b"', { find: 'a.*(b', replace: null }],
  ['  "앞 공백', { find: '앞 공백', replace: null }],
  ['"', { find: '', replace: null }],
])('parse %s', (raw, want) => expect(parseFindQuery(raw)).toEqual(want));

test('not find mode', () => expect(parseFindQuery('/인쇄')).toBeNull());

test('bar value', () => {
  expect(findBarValue('빛글')).toBe('"빛글');
  expect(findBarValue('둘\n줄')).toBe('"');
  expect(findBarValue(null)).toBe('"');
});
