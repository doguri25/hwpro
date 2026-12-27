import { describe, expect, test } from 'vitest';
import { eulReul, failedTitle, iGa, OPENABLE_TEXT, openingStageText, pillStatus } from './openText';

test('iGa: 받침을 보고 이/가', () => {
  expect(['기한', '날짜', '3', '2', 'plan', '표(1)', '…'].map(iGa)).toEqual(['이', '가', '이', '가', '이', '이', '이(가)']);
});

describe('eulReul: 받침을 보고 을/를', () => {
  test('한글: 받침 있으면 을, 없으면 를', () => {
    expect(eulReul('공문')).toBe('을');
    expect(eulReul('계획서')).toBe('를');
    expect(eulReul('안내')).toBe('를');
    expect(eulReul('운영 계획안')).toBe('을');
    expect(eulReul('값')).toBe('을');
  });
  test('확장자 영문은 읽는 소리로: l m n r는 받침, 나머지는 없음', () => {
    expect(eulReul('a.hwp')).toBe('를');
    expect(eulReul('a.hwpx')).toBe('를');
    expect(eulReul('ABC')).toBe('를');
    expect(eulReul('mail')).toBe('을');
    expect(eulReul('Team')).toBe('을');
    expect(eulReul('Kern')).toBe('을');
    expect(eulReul('Star')).toBe('을');
  });
  test('숫자는 읽는 소리로: 0 1 3 6 7 8은 받침', () => {
    expect(eulReul('문서1')).toBe('을');
    expect(eulReul('문서2')).toBe('를');
    expect(eulReul('문서3')).toBe('을');
    expect(eulReul('문서4')).toBe('를');
    expect(eulReul('문서5')).toBe('를');
    expect(eulReul('문서6')).toBe('을');
    expect(eulReul('문서9')).toBe('를');
    expect(eulReul('문서0')).toBe('을');
  });
  test('끝의 기호는 건너뛰고, 판단할 글자가 없으면 을(를)', () => {
    expect(eulReul('공문 (1)')).toBe('을');
    expect(eulReul('안내 ')).toBe('를');
    expect(eulReul('')).toBe('을(를)');
    expect(eulReul('...')).toBe('을(를)');
  });
});

describe('failedTitle', () => {
  test('파일 이름 뒤에 알맞은 조사를 붙인다', () => {
    expect(failedTitle('공문.hwp')).toBe('공문.hwp를 열지 못했습니다');
    expect(failedTitle('방과후 계획서')).toBe('방과후 계획서를 열지 못했습니다');
    expect(failedTitle('안내문')).toBe('안내문을 열지 못했습니다');
  });
});

describe('pillStatus', () => {
  test('여는 중, 열지 못함, 쪽 수', () => {
    expect(pillStatus({ state: 'opening', elapsedMs: 10, stage: 'queued' })).toBe('여는 중');
    expect(pillStatus({ state: 'failed', error: { code: 'CORRUPT', message: 'x' } })).toBe('열지 못함');
    expect(
      pillStatus({
        state: 'ready',
        pageCount: 4,
        revision: 0,
        editable: { editable: false, reason: null },
        save: { state: 'saved' },
        originalKept: false,
        historyCount: 0,
        historyFailed: false,
        aiOffLost: false,
      }),
    ).toBe('4쪽');
  });
});

describe('openingStageText', () => {
  test('단계별 한 줄', () => {
    expect(openingStageText('queued')).toBe('차례를 기다리는 중');
    expect(openingStageText('reading')).toBe('파일을 읽는 중');
    expect(openingStageText('layout')).toBe('쪽을 나누는 중');
  });
});

describe('열 수 있는 형식 안내', () => {
  test('마크다운과 ODT를 함께 적는다', () => {
    expect(OPENABLE_TEXT).toContain('hwpx');
    expect(OPENABLE_TEXT).toContain('마크다운');
    expect(OPENABLE_TEXT).toContain('ODT');
  });
});
