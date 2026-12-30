import { describe, expect, test } from 'vitest';
import { pieces, veiled } from './hiddenText';

describe('숨은 글자', () => {
  test('보이지 않는 글자를 세고, 이모지를 잇는 글자는 세지 않는다', () => {
    expect(veiled('제출 기한')).toBe(0);
    expect(veiled('제\u200b출\u00ad 기한\ufeff')).toBe(3);
    expect(veiled('끝\u{e0053}\u{e0045}')).toBe(2);
    expect(veiled('가족 👨‍👩‍👧 의사 👩🏻‍⚕️')).toBe(0);
    // 잇는 글자라도 이모지 앞이 아니면 숨긴 글이 될 수 있다.
    expect(veiled('가\u200d\u200c\u200d나')).toBe(3);
  });

  test('가린 자리표와 숨은 글자를 갈라 적는다', () => {
    expect(pieces('문의 〔전화1〕\u200b\u200b 끝').filter((p) => p.t)).toEqual([
      { t: '문의 ', kind: 'plain' }, { t: '〔전화1〕', kind: 'masked' }, { t: '\u200b\u200b', kind: 'hidden' }, { t: ' 끝', kind: 'plain' },
    ]);
  });
});
