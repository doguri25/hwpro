import { describe, expect, it } from 'vitest';
import { HISTORY_TEXT, timeLabel } from './historyText';

// 시각은 지역 시간 생성자(new Date(y, m, d, h, mi))로 만들어 시간대와 상관없이 돈다.
const now = new Date(2026, 11, 18, 15, 0).getTime();

describe('historyText', () => {
  it('시각 글', () => {
    expect(timeLabel(now - 20_000, now)).toBe('방금');
    expect(timeLabel(now - 12 * 60_000, now)).toBe('12분 전');
    expect(timeLabel(new Date(2026, 11, 18, 13, 2).getTime(), now)).toBe('오늘 13:02');
    expect(timeLabel(new Date(2026, 11, 17, 9, 30).getTime(), now)).toBe('어제 09:30');
    expect(timeLabel(new Date(2026, 11, 3, 14, 2).getTime(), now)).toBe('12월 3일');
    expect(timeLabel(new Date(2025, 11, 3, 14, 2).getTime(), now)).toBe('2025년 12월 3일');
  });
  it('미래 시각(시계 어긋남)은 방금', () => {
    expect(timeLabel(now + 5000, now)).toBe('방금');
  });
  it('경계: 59초는 방금, 60초는 1분 전, 59분은 59분 전', () => {
    expect(timeLabel(now - 59_000, now)).toBe('방금');
    expect(timeLabel(now - 60_000, now)).toBe('1분 전');
    expect(timeLabel(now - 59 * 60_000, now)).toBe('59분 전');
  });
  it('1시간이 넘었지만 같은 날이면 오늘, 자정을 넘기면 어제(1시간 안이어도 N분 전이 먼저)', () => {
    const early = new Date(2026, 11, 18, 0, 20).getTime();
    expect(timeLabel(new Date(2026, 11, 17, 23, 50).getTime(), early)).toBe('30분 전');
    expect(timeLabel(new Date(2026, 11, 17, 22, 0).getTime(), early)).toBe('어제 22:00');
    expect(timeLabel(new Date(2026, 11, 18, 14, 0).getTime(), now)).toBe('오늘 14:00');
  });
  it('시·분은 두 자리, 같은 해 다른 달은 M월 D일', () => {
    expect(timeLabel(new Date(2026, 0, 5, 9, 5).getTime(), now)).toBe('1월 5일');
    expect(timeLabel(new Date(2026, 11, 18, 9, 5).getTime(), now)).toBe('오늘 09:05');
  });
  it('글귀는 규약 그대로', () => {
    expect(HISTORY_TEXT.fanName).toBe('지난 모습');
    expect(HISTORY_TEXT.originalSheet).toBe('받은 그대로');
    expect(HISTORY_TEXT.empty).toBe('아직 지난 모습이 없습니다.');
    expect(HISTORY_TEXT.diffCount(3)).toBe('다른 곳 3');
    expect(HISTORY_TEXT.same).toBe('본문 글은 지금과 같습니다. 모양·그림·머리말·각주는 견주지 않습니다.');
    expect(HISTORY_TEXT.tooMany).toBe('다른 곳이 많습니다.');
    expect(HISTORY_TEXT.restore).toBe('이 모습으로 돌아가기');
    expect(HISTORY_TEXT.close).toBe('닫기');
    expect(HISTORY_TEXT.restored('어제 09:30')).toBe('어제 09:30 모습으로 돌아갔습니다.');
    expect(HISTORY_TEXT.undo).toBe('되돌리기');
    expect(HISTORY_TEXT.unreadable).toBe('이 모습은 읽을 수 없습니다.');
    expect(HISTORY_TEXT.saveFailed).toBe('지난 모습을 남기지 못했습니다. 문서는 저장됐습니다.');
    expect(HISTORY_TEXT.commandName).toBe('기록');
    expect(HISTORY_TEXT.commandHint).toBe('지난 모습 펼치기');
    expect(HISTORY_TEXT.source).toEqual({
      typed: '직접 고침', replace: '찾아 바꾸기', restore: '돌아감', revert: '받은 그대로 되돌림', ai: '제안', check: '검사',
    });
  });
});
