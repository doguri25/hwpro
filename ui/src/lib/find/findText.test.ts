import { expect, test } from 'vitest';
import { countText, liveText, lockedKept, nothingToReplaceNotice, replacedNotice, STALE_NOTICE } from './findText';

test('count text', () => {
  expect(countText(2, 12, 'ready')).toBe('3 / 12');
  expect(countText(0, 12345, 'ready')).toBe('1 / 12,345');
  expect(countText(-1, 0, 'ready')).toBe('없음');
  expect(countText(-1, 0, 'searching')).toBe('…');
  expect(countText(-1, 0, 'idle')).toBe('');
});

test('live text', () => {
  expect(liveText(-1, 12, false)).toBe('12곳을 찾았습니다.');
  expect(liveText(-1, 0, false)).toBe('찾은 곳이 없습니다.');
  expect(liveText(2, 12, true)).toBe('3번째, 모두 12곳');
});

test('notices', () => {
  expect(replacedNotice(10, false)).toBe('10곳을 바꿨습니다.');
  expect(lockedKept(2)).toBe('잠긴 2곳은 그대로입니다.');
  expect(lockedKept(0)).toBe('');
  expect(replacedNotice(2000, true)).toBe('2,000곳을 바꿨습니다. 남은 곳은 다시 찾았습니다.');
  expect(nothingToReplaceNotice(3)).toBe('바꿀 수 있는 곳이 없습니다. 잠긴 3곳은 그대로입니다.');
  expect(nothingToReplaceNotice(0)).toBe('바꿀 수 있는 곳이 없습니다.');
  expect(STALE_NOTICE).toBe('문서가 바뀌어 다시 찾았습니다. 확인하고 Enter를 다시 눌러 주세요.');
});
