import { expect, test } from 'vitest';
import { CONVERT_THINGS, type ConvertNote } from '../protocol';
import { comparesPages, convertLine, convertTo, readTarget } from './convertText';

test('바꿔 저장할 수 있는 형식', () => {
  expect((['hwp', 'hwpx', 'md', 'odt', 'hwp3', 'hml', null] as const).map(convertTo)).toEqual([['hwpx', 'md', 'odt'], ['hwp', 'md', 'odt'], ['hwpx'], ['hwpx'], ['hwpx'], ['hwpx'], []]);
  expect(['마크다운', 'MD', 'Hwpx', 'odt', 'pdf', ''].map(readTarget)).toEqual(['md', 'md', 'hwpx', 'odt', null, null]);
  expect([comparesPages('hwp', 'hwpx'), comparesPages('hml', 'hwpx'), comparesPages('hwp', 'odt'), comparesPages('md', 'hwpx')]).toEqual([true, true, false, false]);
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
    [{ kind: 'flat', what: 'slot', count: 3 }, '누름틀 3개는 보이는 글로만 남습니다.'],
    [{ kind: 'flat', what: 'box', count: 1 }, '글상자 1개는 틀 없이 글만 남습니다.'],
    [{ kind: 'unmerged', count: 2 }, '합친 칸 2개가 나뉘고, 글은 첫 칸에 남습니다.'],
    [{ kind: 'beside', count: 2 }, '그림 2개는 문서 옆 폴더에 따로 둡니다. 문서를 옮길 때 함께 옮겨 주세요.'],
    [{ kind: 'dropped', what: 'font' }, '글꼴과 글자 크기, 색, 밑줄, 정렬이 빠집니다.'],
    [{ kind: 'flat', what: 'raised', count: 2 }, '위첨자와 아래첨자 2곳은 보통 글자로 남습니다.'],
    [{ kind: 'uncut', count: 1 }, '자른 그림 1개는 잘라 낸 부분까지 그대로 들어갑니다.'],
    [{ kind: 'outside', count: 2 }, '이 문서의 폴더 밖에 있는 그림 2개가 새 파일 안에 들어갑니다.'],
    [{ kind: 'lost', what: 'pageMark', count: 2 }, '구역 가운데의 쪽 감추기와 새 쪽 번호 2개가 빠집니다.'],
  ];
  for (const [note, line] of lines) expect(convertLine(note)).toBe(line);
  // 이름과 토씨가 맞는다: 받침이 있으면 '이', 없으면 '가'.
  for (const what of CONVERT_THINGS) {
    const line = convertLine({ kind: 'dropped', what });
    const [, last, subject] = /(.)(이|가) 빠집니다\.$/.exec(line)!;
    expect((last.codePointAt(0)! - 0xac00) % 28 > 0 ? '이' : '가', line).toBe(subject);
  }
});
