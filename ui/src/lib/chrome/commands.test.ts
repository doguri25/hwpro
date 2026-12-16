import { expect, test } from 'vitest';
import { parseCommand } from './commands';

test('parseCommand', () => {
  expect(parseCommand('그림')).toEqual({ kind: 'picture' });
  expect(parseCommand(' /그림 ')).toEqual({ kind: 'picture' });
  expect(parseCommand('표')).toEqual({ kind: 'unknown', name: '표' });
  expect(parseCommand('표 3x3')).toEqual({ kind: 'unknown', name: '표' });
  expect(parseCommand('')).toEqual({ kind: 'unknown', name: '' });
});

test('parseCommand keeps picture and unknown', () => {
  expect(parseCommand('/그림')).toEqual({ kind: 'picture' });
  expect(parseCommand('/없음')).toEqual({ kind: 'unknown', name: '없음' });
  expect(parseCommand('/그림 3')).toEqual({ kind: 'picture' });
});

test('parseCommand finds format commands and keeps the argument', () => {
  expect(parseCommand('/굵게')).toEqual({ kind: 'format', name: '굵게', arg: '' });
  expect(parseCommand('굵게')).toEqual({ kind: 'format', name: '굵게', arg: '' });
  expect(parseCommand(' /크기 12.5 ')).toEqual({ kind: 'format', name: '크기', arg: '12.5' });
  expect(parseCommand('/글꼴 맑은 고딕')).toEqual({ kind: 'format', name: '글꼴', arg: '맑은 고딕' });
  expect(parseCommand('/글꼴   맑은   고딕  ')).toEqual({ kind: 'format', name: '글꼴', arg: '맑은   고딕' });
  expect(parseCommand('/줄간격 20pt')).toEqual({ kind: 'format', name: '줄간격', arg: '20pt' });
  expect(parseCommand('/ 가운데')).toEqual({ kind: 'format', name: '가운데', arg: '' });
});

test('every format command name is found, near misses are unknown', () => {
  for (const n of ['굵게', '기울임', '밑줄', '크기', '글꼴', '색', '자간', '장평', '왼쪽', '가운데', '오른쪽', '양쪽', '배분', '나눔',
    '줄간격', '들여쓰기', '왼여백', '오른여백', '문단위', '문단아래', '글머리표', '번호', '수준', '스타일']) {
    expect(parseCommand(`/${n}`)).toMatchObject({ kind: 'format', name: n });
  }
  expect(parseCommand('/굵')).toEqual({ kind: 'unknown', name: '굵' });
  expect(parseCommand('/굵게요')).toEqual({ kind: 'unknown', name: '굵게요' });
});
