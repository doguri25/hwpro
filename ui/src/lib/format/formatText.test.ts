import { describe, expect, test } from 'vitest';
import { FORMAT_TEXT, announceText, lockedSomeText, marginRangeText } from './formatText';
import { unknownCommandText } from '../picture/pictureText';

describe('글귀 표 그대로', () => {
  test('range texts', () => {
    expect(FORMAT_TEXT.sizeRange).toBe('크기는 1pt부터 4096pt까지 넣을 수 있습니다.');
    expect(FORMAT_TEXT.spacingRange).toBe('자간은 -50%부터 50%까지 넣을 수 있습니다.');
    expect(FORMAT_TEXT.ratioRange).toBe('장평은 50%부터 200%까지 넣을 수 있습니다.');
    expect(FORMAT_TEXT.linePctRange).toBe('줄 간격은 0%부터 500%까지 넣을 수 있습니다.');
    expect(FORMAT_TEXT.indentRange).toBe('들여쓰기는 -200pt부터 200pt까지 넣을 수 있습니다.');
    expect(FORMAT_TEXT.levelRange).toBe('수준은 1부터 7까지 넣을 수 있습니다.');
    expect(FORMAT_TEXT.colorUnreadable).toBe('색은 이름(검정·빨강·파랑·초록·회색·흰색)이나 #rrggbb로 넣을 수 있습니다.');
  });
  test('margin names', () => {
    expect(marginRangeText('왼쪽 여백')).toBe('왼쪽 여백은 0pt부터 200pt까지 넣을 수 있습니다.');
    expect(marginRangeText('오른쪽 여백')).toBe('오른쪽 여백은 0pt부터 200pt까지 넣을 수 있습니다.');
    expect(marginRangeText('문단 위 간격')).toBe('문단 위 간격은 0pt부터 200pt까지 넣을 수 있습니다.');
    expect(marginRangeText('문단 아래 간격')).toBe('문단 아래 간격은 0pt부터 200pt까지 넣을 수 있습니다.');
  });
  test('core messages match the backend wording', () => {
    expect(FORMAT_TEXT.fontNotFound).toBe('그런 글꼴을 찾지 못했습니다. 목록에서 골라 주세요.');
    expect(FORMAT_TEXT.fontNotAllowed).toBe('이 문서에서는 글꼴을 바꿀 수 없습니다. 글꼴을 바꾸면 원본 서식대로 저장할 수 없기 때문입니다.');
    expect(FORMAT_TEXT.noBullet).toBe('이 문서에는 글머리표 모양이 없습니다.');
    expect(FORMAT_TEXT.noNumbering).toBe('이 문서에는 번호 모양이 없습니다.');
    expect(FORMAT_TEXT.styleNotFound).toBe('그런 스타일이 없습니다. 목록에서 골라 주세요.');
  });
  test('locked, unknown, labels', () => {
    expect(lockedSomeText(3)).toBe('잠긴 문단 3개는 그대로 두었습니다.');
    expect(FORMAT_TEXT.mixed).toBe('여러 값');
    expect(FORMAT_TEXT.listLabel).toBe('명령 목록');
    expect(FORMAT_TEXT.toolLabel).toBe('글자 도구');
    expect(FORMAT_TEXT.placeholder).toBe('명령을 적으세요 (/굵게 /크기 /스타일 /그림 /표 …)');
    expect(unknownCommandText('표')).toBe('아직 없는 명령입니다: /표');
  });
  test('aria-live announces', () => {
    expect(announceText.toggle('굵게', true)).toBe('굵게 켬');
    expect(announceText.toggle('기울임', false)).toBe('기울임 끔');
    expect(announceText.align('center')).toBe('가운데 정렬');
    expect(announceText.align('left')).toBe('왼쪽 정렬');
    expect(announceText.align('right')).toBe('오른쪽 정렬');
    expect(announceText.align('justify')).toBe('양쪽 정렬');
    expect(announceText.align('distribute')).toBe('배분 정렬');
    expect(announceText.align('split')).toBe('나눔 정렬');
    expect(announceText.size(1200)).toBe('크기 12pt');
    expect(announceText.size(1050)).toBe('크기 10.5pt');
    expect(announceText.style('본문')).toBe('스타일 본문');
  });
});
