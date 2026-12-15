import { describe, expect, test } from 'vitest';
import type { DocStatus, SaveState } from '../protocol';
import { NOT_EDITABLE_TEXT, SAVE_REASON_TEXT, SAVE_STATE_LABEL } from '../protocol';
import { attentionNotice, cardLines, pillStatus } from './saveText';

function ready(save: SaveState, over: Partial<{ editable: boolean; reason: 'DISTRIBUTION' | 'OLD_FORMAT' | 'HWPX_NOT_READY' | null; originalKept: boolean }> = {}): DocStatus {
  return {
    state: 'ready',
    pageCount: 3,
    revision: 1,
    editable: { editable: over.editable ?? true, reason: over.reason ?? null },
    save,
    originalKept: over.originalKept ?? false,
  };
}

describe('pillStatus', () => {
  test('다섯 상태 글', () => {
    expect(pillStatus(ready({ state: 'saved' }))).toBe('저장됨');
    expect(pillStatus(ready({ state: 'pending' }))).toBe('고치는 중');
    expect(pillStatus(ready({ state: 'saving' }))).toBe('저장 중');
    expect(pillStatus(ready({ state: 'needsLocation', reason: 'READ_ONLY' }))).toBe('저장할 곳 필요');
    expect(pillStatus(ready({ state: 'problem', reason: 'WRITE_FAILED' }))).toBe('문제');
    expect(pillStatus(ready({ state: 'saved' }))).toBe(SAVE_STATE_LABEL.saved);
  });
  test('고칠 수 없으면 보기만', () => {
    expect(pillStatus(ready({ state: 'saved' }, { editable: false, reason: 'DISTRIBUTION' }))).toBe('보기만');
  });
  test('여는 중·열지 못함은 이 함수의 몫이 아니다', () => {
    expect(pillStatus({ state: 'opening', elapsedMs: 1, stage: 'queued' })).toBeUndefined();
    expect(pillStatus({ state: 'failed', error: { code: 'CORRUPT', message: 'x' } })).toBeUndefined();
  });
});

describe('cardLines', () => {
  test('saved: 제목만, 이유 없음, 되돌리기·다른 곳 저장 없음', () => {
    expect(cardLines(ready({ state: 'saved' }))).toEqual({ title: '저장됨', detail: null, canRevert: false, canSaveAs: false });
  });
  test('needsLocation shows reason and save-as', () => {
    const c = cardLines(ready({ state: 'needsLocation', reason: 'READ_ONLY' }));
    expect(c.title).toBe('저장할 곳 필요');
    expect(c.detail).toBe(SAVE_REASON_TEXT.READ_ONLY);
    expect(c.canSaveAs).toBe(true);
  });
  test('problem shows reason', () => {
    const c = cardLines(ready({ state: 'problem', reason: 'VERIFY_FAILED' }));
    expect(c.title).toBe('문제');
    expect(c.detail).toBe(SAVE_REASON_TEXT.VERIFY_FAILED);
    expect(c.canSaveAs).toBe(false);
  });
  test('write failure offers save-as', () => {
    expect(cardLines(ready({ state: 'problem', reason: 'WRITE_FAILED' })).canSaveAs).toBe(true);
    expect(cardLines(ready({ state: 'problem', reason: 'MERGE_FAILED' })).canSaveAs).toBe(false);
    expect(cardLines(ready({ state: 'problem', reason: 'ARCHIVE_FAILED' })).canSaveAs).toBe(false);
  });
  test('revert only when originalKept', () => {
    expect(cardLines(ready({ state: 'saved' }, { originalKept: true })).canRevert).toBe(true);
    expect(cardLines(ready({ state: 'saved' }, { originalKept: false })).canRevert).toBe(false);
    expect(cardLines(ready({ state: 'pending' }, { originalKept: true })).canRevert).toBe(true);
  });
  test('not editable shows reason', () => {
    const c = cardLines(ready({ state: 'saved' }, { editable: false, reason: 'OLD_FORMAT' }));
    expect(c.title).toBe('보기만');
    expect(c.detail).toBe(NOT_EDITABLE_TEXT.OLD_FORMAT);
    expect(c.canRevert).toBe(false);
    expect(c.canSaveAs).toBe(false);
  });
  test('열리지 않은 문서는 빈 카드', () => {
    expect(cardLines({ state: 'opening', elapsedMs: 1, stage: 'queued' })).toEqual({ title: '', detail: null, canRevert: false, canSaveAs: false });
  });
});

describe('attentionNotice', () => {
  const prob = ready({ state: 'problem', reason: 'WRITE_FAILED' });
  const loc = ready({ state: 'needsLocation', reason: 'MISSING' });
  const ok = ready({ state: 'saved' });
  test('문제·저장할 곳 필요로 바뀔 때만 한 번 문구를 낸다', () => {
    expect(attentionNotice(ok, prob, 'a.hwp')).toBe(`a.hwp: 문제. ${SAVE_REASON_TEXT.WRITE_FAILED}`);
    expect(attentionNotice(undefined, loc, 'a.hwp')).toBe(`a.hwp: 저장할 곳 필요. ${SAVE_REASON_TEXT.MISSING}`);
    expect(attentionNotice(prob, prob, 'a.hwp')).toBeNull();
    expect(attentionNotice(ok, ready({ state: 'pending' }), 'a.hwp')).toBeNull();
  });
  test('같은 종류 안에서 이유가 바뀌면 다시 낸다', () => {
    expect(attentionNotice(loc, ready({ state: 'needsLocation', reason: 'READ_ONLY' }), 'a.hwp')).not.toBeNull();
  });
});
