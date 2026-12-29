import { expect, test } from 'vitest';
import { CONVERT_THINGS, type ConvertNote } from '../protocol';
import { convertLine, convertTo } from './convertText';

test('형식의 짝은 hwp와 hwpx뿐이다', () => {
  expect(['hwp', 'hwpx', 'md', 'odt', 'hwp3', null].map(convertTo)).toEqual(['hwpx', 'hwp', null, null, null, null]);
});

test('달라지는 것마다 한 문장', () => {
  const lines: [ConvertNote, string][] = [
    [{ kind: 'text', count: 2 }, '글이 달라지는 문단이 2개 있습니다.'],
    [{ kind: 'lost', what: 'equation', count: 3 }, '수식 3개가 빠집니다.'],
    [{ kind: 'dropped', what: 'tracked' }, '변경 내용 추적 기록이 빠집니다.'],
    [{ kind: 'dropped', what: 'script' }, '스크립트가 빠집니다.'],
    [{ kind: 'moved', what: 'memo', count: 1 }, '메모 1개의 자리나 내용이 달라집니다.'],
    [{ kind: 'looks', count: 4 }, '글자나 문단 모양이 달라지는 문단이 4개 있습니다.'],
    [{ kind: 'pages', from: 8, to: 9 }, '8쪽이던 문서가 9쪽이 됩니다.'],
    [{ kind: 'drawn', pages: [0, 2] }, '1, 3쪽에서 줄이나 그림의 자리가 달라집니다.'],
    [{ kind: 'drawn', pages: [0, 1, 2, 3, 4, 5, 6] }, '1, 2, 3, 4, 5쪽을 비롯한 7쪽에서 줄이나 그림의 자리가 달라집니다.'],
  ];
  for (const [note, line] of lines) expect(convertLine(note)).toBe(line);
  // 이름과 토씨가 맞는다: 받침이 있으면 '이', 없으면 '가'.
  for (const what of CONVERT_THINGS) {
    const line = convertLine({ kind: 'dropped', what });
    const [, last, subject] = /(.)(이|가) 빠집니다\.$/.exec(line)!;
    expect((last.codePointAt(0)! - 0xac00) % 28 > 0 ? '이' : '가', line).toBe(subject);
  }
});
