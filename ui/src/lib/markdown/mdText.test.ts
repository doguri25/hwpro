import { describe, expect, test } from 'vitest';
import { MD_TEXT, mdRejectText } from './mdText';

describe('mdRejectText', () => {
  test('잠긴 조각과 모양 거절은 마크다운 문구로, 다른 코드는 null', () => {
    expect(mdRejectText('PART_LOCKED')).toBe('이 부분은 보기만 할 수 있습니다(표·코드 등).');
    expect(mdRejectText('MD_EDIT_UNSUPPORTED')).toBe(MD_TEXT.unsupported);
    expect(mdRejectText('MD_EDIT_UNSUPPORTED')).toBe('마크다운으로 적을 수 없는 서식입니다.');
    expect(mdRejectText('EDIT_FAILED')).toBeNull();
  });
});
