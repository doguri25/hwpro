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
])('parse %s', (raw, want) => expect(parseFindQuery(raw)).toEqual({ ...want, options: {} }));

test.each([
  ['"시험" 띄어쓰기 무시', { find: '시험', replace: null, options: { ignoreSpace: true } }],
  ['"시험"띄어쓰기무시', { find: '시험', replace: null, options: { ignoreSpace: true } }],
  ['"시험" "검사" 띄어쓰기 무시', { find: '시험', replace: '검사', options: { ignoreSpace: true } }],
  // 둘째 따옴표보다 먼저 적어도 된다.
  ['"시험" 띄어쓰기 무시 "검사"', { find: '시험', replace: '검사', options: { ignoreSpace: true } }],
  ['"AI" 대소문자', { find: 'AI', replace: null, options: { matchCase: true } }],
  ['"AI" 대소문자 가려서 온 낱말', { find: 'AI', replace: null, options: { matchCase: true, wholeWord: true } }],
  // 가리지 말라는 말은 켜지 않는다(원래 가리지 않는다).
  ['"ai" "인공지능" 대소문자 무시', { find: 'ai', replace: '인공지능', options: {} }],
  // 모르는 뒷말이 붙으면 켜지 않는다.
  ['"ai" 대소문자 몰라', { find: 'ai', replace: null, options: {} }],
  ['"AI" 대소문자 구분 "인공지능"', { find: 'AI', replace: '인공지능', options: { matchCase: true } }],
  ['"AI" 대소문자 띄어쓰기 무시', { find: 'AI', replace: null, options: { matchCase: true, ignoreSpace: true } }],
  ['"3" 온낱말 "4"', { find: '3', replace: '4', options: { wholeWord: true } }],
  // 따옴표 안에 적은 것은 찾을 말이다. 모르는 글 뒤는 읽지 않는다.
  ['"띄어쓰기 무시"', { find: '띄어쓰기 무시', replace: null, options: {} }],
  ['"시험" 띄어쓰기', { find: '시험', replace: null, options: {} }],
  ['"시험" 나머지 온 낱말', { find: '시험', replace: null, options: {} }],
  ['"" 온 낱말', { find: '', replace: null, options: {} }],
])('찾는 법 %s', (raw, want) => expect(parseFindQuery(raw)).toEqual(want));

test.each(['무시', '상관없이', '안 가림', '가리지 않기', '구분 안 함', '구분 없이', '구분하지 않기'])('대소문자 %s 뒤의 말도 읽는다', (w) =>
  expect(parseFindQuery(`"ai" 대소문자 ${w} 온 낱말`)).toEqual({ find: 'ai', replace: null, options: { wholeWord: true } }));

test('not find mode', () => expect(parseFindQuery('/인쇄')).toBeNull());

test('bar value', () => {
  expect(findBarValue('빛글')).toBe('"빛글');
  expect(findBarValue('둘\n줄')).toBe('"');
  expect(findBarValue(null)).toBe('"');
});
