import { describe, expect, test } from 'vitest';
import type { DocStatus, SaveState } from '../protocol';
import { NOT_EDITABLE_TEXT, SAVE_REASON_TEXT, SAVE_STATE_LABEL } from '../protocol';
import { attentionNotice, cardLines, closeLines, exitNames, pillStatus } from './saveText';

function ready(save: SaveState, over: Partial<{ editable: boolean; reason: 'DISTRIBUTION' | 'OLD_FORMAT' | 'HWPX_NOT_READY' | null; originalKept: boolean }> = {}): DocStatus {
  return {
    state: 'ready',
    pageCount: 3,
    revision: 1,
    editable: { editable: over.editable ?? true, reason: over.reason ?? null },
    save,
    originalKept: over.originalKept ?? false,
    historyCount: 0,
    historyFailed: false,
    aiOffLost: false,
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

describe('pillStatus: 저장 뒤 글 바뀐 곳', () => {
  const saved = ready({ state: 'saved' });
  test('파일이 받은 원본과 같으면 원본 그대로', () => {
    expect(pillStatus(saved, null, { same: true, count: 0 })).toBe('원본 그대로');
  });
  test('글이 바뀌었으면 수를 붙인다', () => {
    expect(pillStatus(saved, null, { same: false, count: 3 })).toBe('저장됨 · 글 바뀐 곳 3');
  });
  test('글은 같거나(모양 따위) 셀 수 없으면 저장됨', () => {
    expect(pillStatus(saved, null, { same: false, count: 0 })).toBe('저장됨');
    expect(pillStatus(saved, null, { same: false, count: null })).toBe('저장됨');
    expect(pillStatus(saved, null, null)).toBe('저장됨');
  });
  test('고치는 중·저장 중·문제·보기만·이름 없는 새 문서에는 붙이지 않는다', () => {
    const c = { same: true, count: 3 };
    expect(pillStatus(ready({ state: 'pending' }), null, c)).toBe('고치는 중');
    expect(pillStatus(ready({ state: 'saving' }), null, c)).toBe('저장 중');
    expect(pillStatus(ready({ state: 'problem', reason: 'WRITE_FAILED' }), null, c)).toBe('문제');
    expect(pillStatus(ready({ state: 'needsLocation', reason: 'MISSING' }), null, c)).toBe('저장할 곳 필요');
    expect(pillStatus(ready({ state: 'saved' }, { editable: false, reason: 'DISTRIBUTION' }), null, c)).toBe('보기만');
    expect(pillStatus(saved, { untitled: true, blank: false }, c)).toBe('새 문서 · 자동 저장됨');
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

describe('closeLines: 닫기 확인 카드', () => {
  test('저장할 곳 필요: 이유 + 사라집니다, 다른 곳에 저장 권함', () => {
    const c = closeLines(ready({ state: 'needsLocation', reason: 'READ_ONLY' }), false);
    expect(c.title).toBe('저장되지 않은 고침이 있습니다');
    expect(c.detail).toBe(`${SAVE_REASON_TEXT.READ_ONLY} 닫으면 고친 내용이 사라집니다.`);
    expect(c.canSaveAs).toBe(true);
  });
  test('문제: 쓰기 실패만 다른 곳에 저장을 권한다', () => {
    expect(closeLines(ready({ state: 'problem', reason: 'WRITE_FAILED' }), false).canSaveAs).toBe(true);
    const v = closeLines(ready({ state: 'problem', reason: 'VERIFY_FAILED' }), false);
    expect(v.canSaveAs).toBe(false);
    expect(v.detail).toBe(`${SAVE_REASON_TEXT.VERIFY_FAILED} 닫으면 고친 내용이 사라집니다.`);
  });
  test('시간이 넘었거나 아직 고치는 중·저장 중이면 "아직 끝나지 않았습니다"', () => {
    for (const s of [ready({ state: 'pending' }), ready({ state: 'saving' })]) {
      const c = closeLines(s, true);
      expect(c.detail).toBe('저장이 아직 끝나지 않았습니다. 닫으면 고친 내용이 사라질 수 있습니다.');
      expect(c.canSaveAs).toBe(false);
    }
    // 시간 넘김 표시가 없어도 고치는 중이면 같은 문구(이유가 없다).
    expect(closeLines(ready({ state: 'pending' }), false).detail).toBe('저장이 아직 끝나지 않았습니다. 닫으면 고친 내용이 사라질 수 있습니다.');
  });
});

describe('exitNames: 끝내기 확인 카드의 이름 줄', () => {
  test('셋까지는 모두, 넘으면 외 N개', () => {
    expect(exitNames(['a.hwp'])).toBe('a.hwp');
    expect(exitNames(['a.hwp', 'b.hwp', 'c.hwp'])).toBe('a.hwp, b.hwp, c.hwp');
    expect(exitNames(['a', 'b', 'c', 'd', 'e'])).toBe('a, b, c 외 2개');
  });
});

describe('새 문서(M3f)', () => {
  const untitled = { untitled: true, blank: false };
  const named = { untitled: false, blank: false };
  test('이름 없는 문서가 저장되면 알약은 새 문서 · 자동 저장됨, 다른 상태는 그대로', () => {
    expect(pillStatus(ready({ state: 'saved' }), untitled)).toBe('새 문서 · 자동 저장됨');
    expect(pillStatus(ready({ state: 'pending' }), untitled)).toBe('고치는 중');
    expect(pillStatus(ready({ state: 'saving' }), untitled)).toBe('저장 중');
    expect(pillStatus(ready({ state: 'problem', reason: 'WRITE_FAILED' }), untitled)).toBe('문제');
    expect(pillStatus(ready({ state: 'saved' }), named)).toBe('저장됨');
    expect(pillStatus(ready({ state: 'saved' }), null)).toBe('저장됨');
    expect(pillStatus({ state: 'opening', elapsedMs: 1, stage: 'queued' }, untitled)).toBeUndefined();
  });
  test('새 문서 카드는 되돌리기 줄이 없고 저장 단추는 이름 정하기', () => {
    const c = cardLines(ready({ state: 'saved' }, { originalKept: true }), untitled);
    expect(c.canRevert).toBe(false);
    expect(c.canSaveAs).toBe(true);
    expect(c.saveLabel).toBe('이름 정하기');
    expect(c.title).toBe('새 문서 · 자동 저장됨');
  });
  test('이름을 정한 새 문서 카드: 되돌리기 없음, 저장 단추 글은 지금 글(saveLabel 없음)', () => {
    const c = cardLines(ready({ state: 'saved' }, { originalKept: true }), named);
    expect(c).toEqual({ title: '저장됨', detail: null, canRevert: false, canSaveAs: false });
    expect(c.saveLabel).toBeUndefined();
  });
  test('받은 문서(newDoc 없음)의 카드 글은 그대로', () => {
    expect(cardLines(ready({ state: 'saved' }, { originalKept: true }), null)).toEqual({ title: '저장됨', detail: null, canRevert: true, canSaveAs: false });
  });
  test('이름 없는 문서 닫기 글', () => {
    expect(closeLines(ready({ state: 'saved' }), { untitled: true })).toEqual({
      title: '이름을 정하지 않은 문서입니다',
      detail: '닫으면 이 문서를 다시 열 수 없습니다. 저장할 곳을 정할까요?',
      saveLabel: '이름 정하기',
      discardLabel: '버리기',
    });
  });
  test('열지 못한 이름 없는 문서 닫기 글에는 이름 정하기가 없다', () => {
    expect(closeLines({ state: 'failed', error: { code: 'CORRUPT', message: 'x' } }, { untitled: true, failed: true })).toEqual({
      title: '이 문서를 열지 못했습니다',
      detail: '자동 저장해 둔 파일을 읽을 수 없습니다. 버리면 그 파일을 지웁니다.',
      saveLabel: null,
      discardLabel: '버리기',
    });
  });
});
