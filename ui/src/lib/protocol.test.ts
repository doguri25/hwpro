import { afterEach, describe, expect, test, vi } from 'vitest';
import { createBackend } from './backend';
import { FakeBackend } from './backend.fake';
import {
  ERROR_CODES,
  NOT_EDITABLE_TEXT,
  SAVE_REASON_TEXT,
  SAVE_STATE_LABEL,
  isAiPrepared,
  isAppInfo,
  isCaret,
  isCaretAt,
  isCmdError,
  isCmdErrorStrict,
  isDocCatalog,
  isDocList,
  isDocSummary,
  isEditCmd,
  isCheckResult,
  isDocBrief,
  isFormFilled,
  isFormSheet,
  isDocDues, isDocSource,
  isDocBookmarks, isDocMemos,
  isSlotAt,
  isLinkAt,
  isFindRects,
  isFindResult,
  isEditResult,
  isDocTables,
  isErrorCodeContract,
  isFileReport,
  isFormatState,
  isPageSetup,
  isHistoryCount,
  isHistoryDiff,
  isHistoryList,
  isHistoryRestored,
  isHistorySvg,
  isRecAudio,
  isRecEdited,
  isMoved,
  isPageSvg,
  isPageNumberState,
  isPagesInfo,
  isPagePictures,
  isPicInfo,
  isPickedPictures,
  isSaveState,
  isSavedCopy,
  isConvertReport,
  isDataOpened, isDefaultsStatus,
  isRecentList,
  isCellsCopy,
  isRichCopy,
  isSessionRestore,
  isOutsideReport,
  isSelection,
  isTextPos,
  isZoneInfo,
  NO_SHADE,
  type NotEditableReason,
  type SaveReason,
} from './protocol';

// Rust 쪽 계약 JSON(`cargo test -p bitgeul-core --test contract`가 만든다). 파일이 없으면 해당 시험은 건너뛴다.
const files = import.meta.glob('../../../crates/bitgeul-core/tests/contract/*.json', {
  eager: true,
  import: 'default',
}) as Record<string, unknown>;

// 계약 파일마다 엄격한 가드(키 집합이 정확히 같아야 통과)가 있어야 한다.
const guards: [prefix: string, guard: (v: unknown) => boolean][] = [
  ['doc_summary_', isDocSummary],
  ['pages_info', isPagesInfo],
  ['page_svg', isPageSvg],
  ['cmd_error', isCmdErrorStrict],
  ['app_info', isAppInfo],
  ['doc_list', isDocList],
  ['saved_copy', isSavedCopy],
  ['saved_copy_left', isSavedCopy],
  ['convert_report', isConvertReport],
  ['data_opened', isDataOpened],
  ['defaults_status', isDefaultsStatus],
  ['recent_list', isRecentList],
  ['session_restore', isSessionRestore],
  ['outside', (v: unknown): v is unknown => Array.isArray(v) && v.every(isOutsideReport)],
  ['error_codes', isErrorCodeContract],
  ['edit_cmds', (v) => Array.isArray(v) && v.length === 77 && v.every(isEditCmd)],
  ['pic_info', isPicInfo],
  ['page_pictures', isPagePictures],
  ['picked_pictures', isPickedPictures],
  ['doc_tables', isDocTables],
  ['find_result', isFindResult],
  ['find_zones', (v: unknown) => Array.isArray(v) && isFindResult({ docId: 'd1', revision: 0, total: v.length, truncated: false, matches: v })],
  ['find_rects', isFindRects],
  ['check_result', isCheckResult],
  ['doc_dues', isDocDues],
  ['doc_source', isDocSource],
  ['doc_brief', (v) => Array.isArray(v) && v.length === 2 && v.every(isDocBrief)],
  ['form_sheet', isFormSheet],
  ['form_filled', isFormFilled],
  ['doc_memos', isDocMemos],
  ['doc_bookmarks', isDocBookmarks],
  ['doc_slot', (v) => Array.isArray(v) && v.length === 2 && v.every(isSlotAt)],
  ['ai_prepared', (v) => Array.isArray(v) && v.length === 8 && v.every(isAiPrepared)],
  ['links', (v) => Array.isArray(v) && v.length === 6 && v.every(isLinkAt)],
  ['text_pos_cell', isTextPos],
  ['edit_result', isEditResult],
  ['edit_result_joined', isEditResult],
  ['cells_copy', isCellsCopy],
  ['rich_copy', isRichCopy],
  ['caret_zones', (v) => Array.isArray(v) && v.length === 9 && v.every(isCaret)],
  ['caret_at', (v) => Array.isArray(v) && v.length === 4 && v.every(isCaretAt)],
  ['note_sides', (v) => {
    const s = v as { caret: unknown; moved: unknown; states: unknown[] };
    return Object.keys(s).join() === 'caret,moved,states' && isCaret(s.caret) && isMoved(s.moved) && s.states.length === 3 && s.states.every(isFormatState);
  }],
  ['endnote_states', (v) => Array.isArray(v) && v.length === 4 && v.every(isFormatState)],
  ['zone_info', (v) => Array.isArray(v) && v.length === 5 && v.every(isZoneInfo)],
  ['format_state', isFormatState],
  ['memo_states', (v) => Array.isArray(v) && v.length === 6 && v.every(isFormatState)],
  ['page_number_state', isPageNumberState],
  ['page_setup', isPageSetup],
  ['doc_catalog', isDocCatalog],
  ['selection', isSelection],
  ['moved', (v) => Array.isArray(v) && v.length > 0 && v.every(isMoved)],
  ['save_states', (v) => Array.isArray(v) && v.length === 5 && v.every(isSaveState)],
  ['file_report', isFileReport],
  ['history_list', isHistoryList],
  ['history_svg', isHistorySvg],
  ['history_count', isHistoryCount],
  ['history_diff', isHistoryDiff],
  ['history_restored', isHistoryRestored],
  ['rec_audio', isRecAudio],
  ['rec_edited', isRecEdited],
];

const READY = {
  state: 'ready',
  pageCount: 3,
  revision: 0,
  editable: { editable: false, reason: null },
  save: { state: 'saved' },
  originalKept: false,
  historyCount: 0,
  historyFailed: false,
  aiOffLost: false,
} as const;

describe('계약 JSON', () => {
  const entries = Object.entries(files);
  for (const [path, value] of entries) {
    const base = path.split('/').pop() ?? path;
    const g = guards.find(([p]) => base.startsWith(p));
    test(`${base} passes its strict guard`, () => {
      // 가드가 없는 새 계약 파일은 화면 시험이 건너뛰지 못하게 실패시킨다.
      expect(g, `${base}에 맞는 가드가 없습니다. protocol.test.ts의 guards에 더하세요`).toBeDefined();
      expect(g![1](value)).toBe(true);
    });
  }
  test.skipIf(entries.length > 0)('계약 JSON이 아직 없다', () => {});

  const errorFile = entries.find(([p]) => p.endsWith('/error_codes.json'));
  test.runIf(!!errorFile)('error_codes.json의 코드 목록이 TS ErrorCode 목록과 정확히 같다', () => {
    const codes = (errorFile![1] as { code: string }[]).map((e) => e.code);
    expect(codes).toEqual([...ERROR_CODES]);
    expect(new Set(codes).size).toBe(codes.length);
  });

  // 핵심부 contract.rs의 같은 이름 시험과 짝: 두 목록이 같고 모든 코드에 한국어 문구가 있다.
  test.runIf(!!errorFile)('error_codes_all_have_korean_message', () => {
    const list = errorFile![1] as { code: string; message: string }[];
    expect(list.map((e) => e.code)).toEqual([...ERROR_CODES]);
    expect(isErrorCodeContract(list)).toBe(true);
    for (const e of list) expect(e.message, e.code).toMatch(/[가-힣]/);
    expect(list.slice(40).map((e) => e.code)).toEqual([
      'PDF_FAILED', 'PAGE_RANGE', 'NO_PRINTER', 'PRINT_FAILED', 'NOT_UTF8', 'MD_EDIT_UNSUPPORTED',
      'ODT_ENCRYPTED', 'ODT_EDIT_UNSUPPORTED', 'AI_NO_KEY', 'AI_KEY_INVALID', 'AI_OFFLINE', 'AI_REFUSED',
      'AI_NOT_FOUND', 'AI_TIMEOUT', 'KEY_STORE_UNAVAILABLE', 'NO_MIC', 'REC_BUSY', 'MODEL_MISSING',
      'MODEL_DOWNLOAD_FAILED', 'MODEL_HASH_MISMATCH', 'WIPE_BLOCKED',
      // 첫 바퀴 D3
      'AI_STALE', 'AI_CANCELLED',
      // 첫 바퀴 E2
      'MODEL_UNAVAILABLE',
      // 첫 바퀴 E3
      'NO_TRANSCRIPT', 'AI_BUSY',
      // 첫 바퀴 S2
      'NAME_TAKEN',
      // 두 번째 바퀴 N5
      'ZONE_UNSUPPORTED',
      // 자동 업데이트
      'UPDATE_OFFLINE', 'UPDATE_REJECTED', 'UPDATE_CANCELLED', 'UPDATE_MOVE_APP', 'UPDATE_FAILED', 'UPDATE_BUSY',
      // 녹음 둘째 판
      'MIC_DENIED',
      // 마크다운 문단 종류
      'MD_BLOCK_KIND',
      // 맥 앱 옮기기
      'UPDATE_MOVE_DENIED',
      // 글상자의 글
      'BOX_TOO_TIGHT',
      'SAVE_REFUSED',
      // AI 사용 한도
      'AI_LIMIT',
      'AI_TOO_LONG',
      // 인쇄의 시간 제한
      'PRINTER_SILENT', 'PRINT_UNSURE',
      // 문서마다 AI 끄기
      'AI_OFF', 'AI_OFF_FULL', 'AI_OFF_UNREAD',
      // 다른 형식으로 저장
      'CONVERT_FAILED', 'CONVERT_STALE', 'MD_PICTURE_UNSAVED',
      // 차례
      'NO_HEADINGS', 'NO_TOC', 'NO_FILE_PANEL',
    ]);
  });
});

describe('타입 가드', () => {
  const ok = {
    docId: 'd1',
    name: 'a.hwp',
    format: 'hwp',
    status: READY,
    existing: false,
    newDoc: null,
  };
  test('accepts valid DocSummary', () => {
    expect(isDocSummary(ok)).toBe(true);
    expect(isDocSummary({ ...ok, format: null })).toBe(true);
    expect(isDocSummary({ ...ok, status: { state: 'opening', elapsedMs: 5, stage: 'reading' } })).toBe(true);
    expect(
      isDocSummary({ ...ok, status: { state: 'failed', error: { code: 'ENCRYPTED', message: 'x' } } }),
    ).toBe(true);
  });
  test('rejects state "done"', () => {
    expect(isDocSummary({ ...ok, status: { state: 'done' } })).toBe(false);
  });
  test('rejects wrong shapes', () => {
    expect(isDocSummary(null)).toBe(false);
    expect(isDocSummary({ ...ok, format: 'doc' })).toBe(false);
    expect(isDocSummary({ ...ok, docId: 1 })).toBe(false);
    expect(isDocSummary({ ...ok, status: { state: 'ready', page_count: 3 } })).toBe(false);
    expect(isCmdError({ code: 'NOPE', message: 'x' })).toBe(false);
  });
  test('PagesInfo and PageSvg', () => {
    const p = { docId: 'd1', pageCount: 1, pages: [{ index: 0, width: 794, height: 1123, pageNumber: 1 }] };
    expect(isPagesInfo(p)).toBe(true);
    expect(isPagesInfo({ ...p, pages: [{ index: 0 }] })).toBe(false);
    expect(isPageSvg({ docId: 'd1', page: 0, rev: 0, svg: '<svg/>' })).toBe(true);
    expect(isPageSvg({ docId: 'd1', page: 0, svg: '<svg/>' })).toBe(false);
  });
  test('AppInfo and doc list', () => {
    expect(isAppInfo({ name: '빛글', version: '0.1.0' })).toBe(true);
    expect(isAppInfo({ name: '빛글' })).toBe(false);
    expect(isDocList([ok, ok])).toBe(true);
    expect(isDocList([ok, { ...ok, existing: 1 }])).toBe(false);
    expect(isDocList(ok)).toBe(false);
  });
});

describe('새 문서 표시(M3f)', () => {
  const base = {
    docId: 'd1',
    name: '새 문서 1',
    format: 'hwpx',
    status: READY,
    existing: false,
  };
  test('isDocSummary는 newDoc null과 정확한 객체만 받는다', () => {
    expect(isDocSummary({ ...base, newDoc: null })).toBe(true);
    expect(isDocSummary({ ...base, newDoc: { untitled: true, blank: false } })).toBe(true);
    expect(isDocSummary(base)).toBe(false); // 키 없음
    expect(isDocSummary({ ...base, newDoc: { untitled: true } })).toBe(false);
    expect(isDocSummary({ ...base, newDoc: { untitled: 1, blank: false } })).toBe(false);
    expect(isDocSummary({ ...base, newDoc: { untitled: true, blank: false, extra: 1 } })).toBe(false);
  });
});

describe('여분 필드', () => {
  const err = { code: 'NOT_READY', message: 'x' };
  const ok = {
    docId: 'd1',
    name: 'a.hwp',
    format: 'hwp',
    status: READY,
    existing: false,
    newDoc: null,
  };
  test('엄격한 가드는 어느 층의 여분 필드도 거절한다', () => {
    expect(isCmdErrorStrict({ ...err, extra: 1 })).toBe(false);
    expect(isDocSummary({ ...ok, path: '/home/a.hwp' })).toBe(false);
    expect(isDocSummary({ ...ok, status: { ...READY, extra: 1 } })).toBe(false);
    expect(isDocSummary({ ...ok, status: { ...READY, editable: { ...READY.editable, extra: 1 } } })).toBe(false);
    expect(isDocSummary({ ...ok, status: { ...READY, save: { state: 'saved', extra: 1 } } })).toBe(false);
    expect(
      isDocSummary({
        ...ok,
        status: { state: 'opening', elapsedMs: 1, stage: 'queued', extra: 1 },
      }),
    ).toBe(false);
    expect(
      isDocSummary({ ...ok, status: { state: 'failed', error: { ...err, extra: 1 } } }),
    ).toBe(false);
    expect(isDocSummary({ ...ok, status: { state: 'failed', error: err, extra: 1 } })).toBe(false);
    const box = { index: 0, width: 794, height: 1123, pageNumber: 1 };
    expect(isPagesInfo({ docId: 'd1', pageCount: 1, pages: [box], extra: 1 })).toBe(false);
    expect(isPagesInfo({ docId: 'd1', pageCount: 1, pages: [{ ...box, extra: 1 }] })).toBe(false);
    expect(isPageSvg({ docId: 'd1', page: 0, rev: 0, svg: '<svg/>', extra: 1 })).toBe(false);
    expect(isAppInfo({ name: 'a', version: '1', extra: 1 })).toBe(false);
    expect(isDocList([{ ...ok, extra: 1 }])).toBe(false);
  });
  test('실행 중 쓰는 isCmdError는 여분 필드에 관대하다', () => {
    // 핵심부가 오류 객체에 필드를 더해도 화면이 그 오류를 "내부 오류"로 잘못 읽지 않는다.
    expect(isCmdError({ ...err, extra: 1 })).toBe(true);
    expect(isCmdError({ code: 'NOPE', message: 'x' })).toBe(false);
    expect(isCmdError({ code: 'NOT_READY' })).toBe(false);
  });
  test('PART_LOCKED(잠긴 문단)는 아는 오류 코드다', () => {
    expect(ERROR_CODES[23]).toBe('PART_LOCKED'); // 그 뒤는 M3c 그림 코드 셋, M3d 모양 코드 다섯
    expect(isCmdError({ code: 'PART_LOCKED', message: 'x' })).toBe(true);
  });
  test('오류 코드 계약: 코드 목록이 어긋나면 거절', () => {
    const full = ERROR_CODES.map((code) => ({ code, message: 'x' }));
    expect(isErrorCodeContract(full)).toBe(true);
    expect(isErrorCodeContract(full.slice(1))).toBe(false); // 하나 빠짐
    expect(isErrorCodeContract([...full].reverse())).toBe(false); // 순서가 다름
    expect(isErrorCodeContract([...full, { code: 'NEW_CODE', message: 'x' }])).toBe(false); // 모르는 코드
  });
});

describe('M2 편집·저장 타입', () => {
  const pos = { section: 0, para: 1, offset: 2, cell: [] };
  const cellPos = { ...pos, cell: [{ control: 0, cell: 1, para: 0 }] };
  const rect = { page: 0, x: 1.5, y: 2, height: 18 };
  const ok = { docId: 'd1', name: 'a.hwp', format: 'hwp', existing: false, newDoc: null };

  test('isDocStatus는 옛 ready 모양({state, pageCount})을 거절한다', () => {
    expect(isDocSummary({ ...ok, status: { state: 'ready', pageCount: 3 } })).toBe(false);
    expect(isDocSummary({ ...ok, status: READY })).toBe(true);
    expect(
      isDocSummary({
        ...ok,
        status: {
          ...READY,
          revision: 4,
          editable: { editable: false, reason: 'HWPX_NOT_READY' },
          save: { state: 'needsLocation', reason: 'TEMP_FOLDER' },
          originalKept: true,
          historyCount: 2,
        },
      }),
    ).toBe(true);
    expect(isDocSummary({ ...ok, status: { ...READY, editable: { editable: false, reason: 'NOPE' } } })).toBe(false);
    expect(isDocSummary({ ...ok, status: { ...READY, revision: -1 } })).toBe(false);
    expect(isDocSummary({ ...ok, status: { ...READY, save: { state: 'problem' } } })).toBe(false);
  });

  test('위치와 명령', () => {
    expect(isTextPos(pos)).toBe(true);
    expect(isTextPos(cellPos)).toBe(true);
    expect(isTextPos({ ...pos, cell: undefined })).toBe(false);
    expect(isTextPos({ ...pos, cell: [{ control: 0, cell: 1 }] })).toBe(false);
    expect(isTextPos({ ...pos, offset: 1.5 })).toBe(false);
    expect(isEditCmd({ kind: 'InsertText', at: pos, text: '가' })).toBe(true);
    expect(isEditCmd({ kind: 'DeleteRange', from: pos, to: cellPos })).toBe(true);
    expect(isEditCmd({ kind: 'SplitParagraph', at: pos })).toBe(true);
    expect(isEditCmd({ kind: 'JoinWithPrevious', at: pos })).toBe(true);
    expect(isEditCmd({ kind: 'InsertText', at: pos })).toBe(false);
    expect(isEditCmd({ kind: 'SplitParagraph', at: pos, text: '' })).toBe(false);
    expect(isEditCmd({ kind: 'Replace', at: pos })).toBe(false);
    expect(isEditCmd({ kind: 'ReplaceRange', start: pos, end: pos, text: 'a', expect: 'b' })).toBe(true);
    expect(isEditCmd({ kind: 'ReplaceRange', start: pos, end: pos, text: 'a' })).toBe(false); // expect 없음
  });

  test('결과 타입', () => {
    expect(isCaret({ pos, rect })).toBe(true);
    expect(isCaret({ pos, rect: null })).toBe(true);
    expect(isCaret({ pos })).toBe(false);
    // 머리말·꼬리말·각주 안이면 종류가 붙는다(N5).
    expect(isCaret({ pos, rect, zone: 'header' })).toBe(true);
    expect(isCaret({ pos, rect, zone: 'body' })).toBe(false);
    expect(isCaret({ pos, rect, zone: null })).toBe(false);
    expect(isEditResult({ docId: 'd1', revision: 1, caret: { pos, rect: null }, pageCount: 2, picture: null, skipped: 0, cells: null })).toBe(true);
    expect(isEditResult({ docId: 'd1', revision: 1, caret: { pos, rect: null }, pageCount: 2, picture: null, skipped: 0 })).toBe(false); // cells 키가 없음
    expect(isEditResult({ docId: 'd1', revision: 1, caret: { pos, rect: null } })).toBe(false);
    expect(isEditResult({ docId: 'd1', revision: 1, caret: { pos, rect: null }, pageCount: 2 })).toBe(false); // picture 키가 없음
    const sel = { anchor: pos, focus: cellPos, rects: [{ page: 0, x: 1, y: 2, width: 3, height: 4 }] };
    expect(isSelection(sel)).toBe(true);
    expect(isSelection({ ...sel, rects: [{ page: 0, x: 1, y: 2, width: 3 }] })).toBe(false);
    expect(isMoved({ pos, rect, preferredX: 12.5 })).toBe(true);
    expect(isMoved({ pos, rect: null, preferredX: null })).toBe(true);
    expect(isMoved({ pos, rect: null })).toBe(false);
    expect(isFileReport({ size: 1, sha256: 'ab', pageCount: 1, paragraphs: ['가'] })).toBe(true);
    expect(isFileReport({ size: 1, sha256: 'ab', pageCount: 1, paragraphs: [1] })).toBe(false);
  });

  test('저장 상태', () => {
    for (const s of ['saved', 'pending', 'saving']) expect(isSaveState({ state: s })).toBe(true);
    expect(isSaveState({ state: 'needsLocation', reason: 'READ_ONLY' })).toBe(true);
    expect(isSaveState({ state: 'problem', reason: 'ARCHIVE_FAILED' })).toBe(true);
    expect(isSaveState({ state: 'saved', reason: 'READ_ONLY' })).toBe(false);
    expect(isSaveState({ state: 'problem', reason: 'NOPE' })).toBe(false);
    expect(isSaveState({ state: 'done' })).toBe(false);
  });

  test('문구 표는 이유마다 하나씩', () => {
    const saveReasons: SaveReason[] = [
      'READ_ONLY', 'CHANGED_ON_DISK', 'TEMP_FOLDER', 'MISSING', 'NO_LOCATION',
      'VERIFY_FAILED', 'MERGE_FAILED', 'WRITE_FAILED', 'ARCHIVE_FAILED',
    ];
    expect(Object.keys(SAVE_REASON_TEXT).sort()).toEqual([...saveReasons].sort());
    expect(Object.keys(SAVE_REASON_TEXT)).toHaveLength(9);
    const notEditable: NotEditableReason[] = ['DISTRIBUTION', 'OLD_FORMAT', 'HWPX_NOT_READY', 'NOT_PRESERVABLE'];
    expect(Object.keys(NOT_EDITABLE_TEXT).sort()).toEqual([...notEditable].sort());
    expect(Object.keys(NOT_EDITABLE_TEXT)).toHaveLength(4);
    expect(SAVE_REASON_TEXT.TEMP_FOLDER).toBe('메일 첨부 같은 임시 폴더의 파일입니다. 남겨 둘 곳에 저장해 주세요.');
    expect(NOT_EDITABLE_TEXT.HWPX_NOT_READY).toBe('hwpx 문서 고치기는 다음 판에 들어갑니다. 지금은 보기만 됩니다.');
    expect(NOT_EDITABLE_TEXT.NOT_PRESERVABLE).toBe('이 문서는 구조상 원본을 지키며 저장할 수 없어 보기만 됩니다.');
    expect(SAVE_STATE_LABEL).toEqual({
      saved: '저장됨',
      pending: '고치는 중',
      saving: '저장 중',
      needsLocation: '저장할 곳 필요',
      problem: '문제',
    });
  });
});

describe('가짜 백엔드와 새 규약', () => {
  const READY_FAKE = { ...READY, pageCount: 1 };
  test('준비된 문서 상태는 엄격한 가드를 통과하고, 편집 명령은 NOT_EDITABLE로 거절한다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const doc = fake.add({ name: 'a.hwp', pages: [{ index: 0, width: 794, height: 1123, pageNumber: 1 }] });
    expect(isDocSummary(doc)).toBe(true);
    expect(doc.status).toEqual(READY_FAKE);
    const pos = { section: 0, para: 0, offset: 0, cell: [] };
    await expect(fake.docEdit(doc.docId, [{ kind: 'SplitParagraph', at: pos }])).rejects.toMatchObject({
      code: 'NOT_EDITABLE',
      message: '이 문서는 아직 고칠 수 없습니다.',
    });
    await expect(fake.docUndo(doc.docId)).rejects.toMatchObject({ code: 'NOT_EDITABLE' });
    await expect(fake.docMove(doc.docId, pos, 'docEnd', null)).rejects.toMatchObject({ code: 'NOT_EDITABLE' });
    await expect(fake.devInspectFile('work/a.hwp')).rejects.toMatchObject({ code: 'NOT_EDITABLE' });
    expect(await fake.saveAsDialog(doc.docId)).toBeNull();
    expect(fake.calls.map((c) => c.name).slice(-5)).toEqual([
      'doc_edit', 'doc_undo', 'doc_move', 'dev_inspect_file', 'save_as_dialog',
    ]);
  });
});

describe('찾기 계약', () => {
  const find = (n: string) => files[Object.keys(files).find((p) => p.endsWith(`/${n}`)) as string] as any;
  const resultJson = find('find_result.json');
  const rectsJson = find('find_rects.json');
  test('find contract files pass guards', () => {
    expect(isFindResult(resultJson)).toBe(true);
    expect(isFindRects(rectsJson)).toBe(true);
    expect(isFindResult({ ...resultJson, matches: [{ ...resultJson.matches[0], lastPage: undefined }] })).toBe(false);
    expect(isFindResult({ ...resultJson, matches: [{ ...resultJson.matches[0], page: null, lastPage: null }] })).toBe(true);
    expect(isFindResult({ ...resultJson, truncated: 1 })).toBe(false);
    expect(isFindRects({ ...rectsJson, rects: [[{ page: 0 }]] })).toBe(false);
    const cmds = find('edit_cmds.json') as { kind: string }[];
    expect(isEditCmd(cmds.find((c) => c.kind === 'ReplaceRange'))).toBe(true);
  });
  test('본문 밖에서 찾은 곳은 그릇 이름을 달고, 안 보이는 것만 hidden이다', () => {
    const zones = find('find_zones.json') as Record<string, unknown>[];
    const with_ = (m: Record<string, unknown>) => ({ ...resultJson, matches: [m] });
    expect(isFindResult({ ...resultJson, matches: zones })).toBe(true);
    expect(zones.map((m) => m.zone)).toEqual(['header', 'footer', 'footnote', 'endnote', 'textBox', 'caption']);
    expect(zones.map((m) => m.hidden)).toEqual([true, undefined, undefined, undefined, undefined, undefined]);
    expect(isFindResult(with_({ ...zones[1], zone: 'memo' }))).toBe(false);
    expect(isFindResult(with_({ ...zones[1], hidden: false }))).toBe(false);
  });
  test('커서를 지킨 답은 heldCaret이 참이다', () => {
    const r = find('edit_result.json');
    expect(isEditResult({ ...r, heldCaret: true })).toBe(true);
    expect(isEditResult({ ...r, heldCaret: false })).toBe(false);
    // 사라진 되돌리기가 있을 때만 그 수가 있다.
    expect([1, 0, true].map((forgot) => isEditResult({ ...r, forgot }))).toEqual([true, false, false]);
    expect([1, 0, true].map((joined) => isEditResult({ ...r, joined }))).toEqual([true, false, false]);
    const cmds = find('edit_cmds.json') as unknown[];
    expect([cmds, [], [...cmds, { kind: 'SplitParagraph' }], cmds[0]].map((ran) => isEditResult({ ...r, ran }))).toEqual([true, false, false, false]);
  });
  test('가짜 백엔드의 찾기는 없는 문서를 UNKNOWN_DOC으로 거절한다', async () => {
    const b = new FakeBackend();
    await expect(b.docFind('d1', 'a')).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
    await expect(b.docFindRects('d1', [])).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
  });
});

describe('표기 검사 계약', () => {
  test('찾은 곳의 꼴이 다르면 거절한다', () => {
    const json = files[Object.keys(files).find((p) => p.endsWith('/check_result.json')) as string] as any;
    const [first] = json.findings;
    expect(isCheckResult({ ...json, findings: [{ ...first, fix: null }] })).toBe(true);
    expect(isCheckResult({ ...json, findings: [{ ...first, fix: undefined }] })).toBe(false);
    expect(isCheckResult({ ...json, findings: [{ ...first, rule: 'spell' }] })).toBe(false);
    expect(isCheckResult({ ...json, findings: [{ ...first, sure: 1 }] })).toBe(false);
  });
});

describe('메모와 링크 계약', () => {
  test('자리가 반쯤만 있거나 주소가 없으면 거절한다', () => {
    const json = files[Object.keys(files).find((p) => p.endsWith('/doc_memos.json')) as string] as any;
    const [first] = json.memos;
    expect(isDocMemos({ ...json, memos: [{ ...first, page: null }] })).toBe(true);
    expect(isDocMemos({ ...json, memos: [{ ...first, end: null }] })).toBe(false);
    expect(isDocMemos({ ...json, memos: [{ ...first, start: null }] })).toBe(false);
    expect(isDocMemos({ ...json, memos: [{ ...first, author: null }] })).toBe(false);
    // 고치거나 지울 수 없는 까닭은 있을 때만 온다.
    expect(json.memos.map((m: any) => [m.noEdit, m.noDrop])).toEqual([[undefined, 'reply'], ['place', 'place']]);
    for (const bad of [{ number: undefined }, { number: -1 }, { noEdit: null }, { noEdit: 'taken' }, { noDrop: 'format' }]) {
      expect(isDocMemos({ ...json, memos: [{ ...first, ...bad }] }), JSON.stringify(bad)).toBe(false);
    }
    const web = { address: 'http://a.kr', url: 'http://a.kr', host: 'a.kr', odd: false };
    expect(isLinkAt(web)).toBe(true);
    for (const bad of [{ url: undefined }, { address: null }, { url: null }, { odd: true }, { host: undefined }, { odd: undefined }]) {
      expect(isLinkAt({ ...web, ...bad })).toBe(false);
    }
  });
});

describe('그림 계약', () => {
  const find = (n: string) => files[Object.keys(files).find((p) => p.endsWith(`/${n}`)) as string] as any;
  const pagePicturesJson = find('page_pictures.json');
  const editResultJson = find('edit_result.json');
  const R = { section: 0, para: 3, cell: [], control: 0 };

  test('picture contract files pass guards', () => {
    expect(isPagePictures(pagePicturesJson)).toBe(true);
    expect(isPicInfo(find('pic_info.json'))).toBe(true);
    expect(isEditCmd({ kind: 'SetPicture', target: R, width: null, height: null, natural: false, dx: 0, dy: 0 })).toBe(false); // placement 없음
    expect(isEditCmd({ kind: 'SetPicture', target: R, width: null, height: null, natural: false, dx: 0, dy: -1500, placement: null })).toBe(true);
    expect(isEditCmd({ kind: 'SetPicture', target: R, width: null, height: null, natural: false, dx: 0.5, dy: 0, placement: null })).toBe(false);
    expect(isEditCmd({ kind: 'DeletePicture', target: R })).toBe(true);
    expect(isEditCmd({ kind: 'DeletePicture', target: { ...R, control: -1 } })).toBe(false);
    const at = { section: 0, para: 3, offset: 2, cell: [] };
    expect(isEditCmd({ kind: 'InsertPicture', at, name: 'ab', width: null, height: null, placement: 'inline' })).toBe(true);
    expect(isEditCmd({ kind: 'InsertPicture', at, name: 'ab', width: null, height: null, placement: 'behind' })).toBe(false);
    expect(isEditResult({ ...editResultJson, picture: undefined })).toBe(false);
    expect(isEditResult({ ...editResultJson, picture: R })).toBe(true);
    expect(isEditResult({ ...editResultJson, picture: { ...R, control: 'x' } })).toBe(false);
  });

  test('그림 가드는 모양이 다르면 거절한다', () => {
    const item = pagePicturesJson.pages[0].pictures[0];
    const withItem = (it: unknown) => ({ ...pagePicturesJson, pages: [{ page: 0, pictures: [it] }] });
    expect(isPagePictures(withItem({ ...item, natural: null }))).toBe(true);
    expect(isPagePictures(withItem({ ...item, natural: [640] }))).toBe(false);
    expect(isPagePictures(withItem({ ...item, placement: 'behind' }))).toBe(false);
    expect(isPagePictures(withItem({ ...item, locked: 0 }))).toBe(false);
    expect(isPagePictures(withItem({ ...item, z: 1.5 }))).toBe(false);
    expect(isPagePictures(withItem({ ...item, over: [] }))).toBe(true);
    expect(isPagePictures(withItem({ ...item, over: [[1, 2, 3]] }))).toBe(false);
    expect(isPagePictures(withItem({ ...item, over: undefined }))).toBe(false);
    expect(isPagePictures(withItem({ ...item, extra: 1 }))).toBe(false);
    // 글상자는 `box`가 참이고, 그림에는 그 열쇠가 없다.
    expect(pagePicturesJson.pages[1].pictures.map((x: { box?: unknown }) => x.box)).toEqual([true]);
    expect([true, false].map((box) => isPagePictures(withItem({ ...item, box })))).toEqual([true, false]);
    const make = { kind: 'InsertBox', at: { section: 0, para: 1, offset: 0, cell: [] }, width: 17008, height: 7087, placement: 'inline' };
    expect([make, { ...make, width: null }, { ...make, placement: 'behind' }, { ...make, name: 'x' }].map(isEditCmd)).toEqual([true, false, false, false]);
    // 글상자의 선과 배경: 없는 열쇠는 그대로 두라는 뜻이고, 안의 null은 없애라는 뜻이다.
    const paint = { kind: 'SetBox', target: { section: 0, para: 1, cell: [], control: 0 } };
    const line = { style: 'dash', width: 6, color: null };
    expect([paint, { ...paint, edge: { line } }, { ...paint, edge: { line: null }, fill: { color: null } }].map(isEditCmd)).toEqual([true, true, true]);
    expect([{ ...paint, edge: line }, { ...paint, edge: { line: { ...line, width: 99 } } }, { ...paint, fill: '#ffffff' }, { ...paint, fill: { color: 1 } }].map(isEditCmd)).toEqual([false, false, false, false]);
    const look = { line: null, fill: '#ffffff', fancy: false };
    expect([look, { ...look, line }, { ...look, fancy: 1 }, { ...look, fill: 0 }].map((look) => isPagePictures(withItem({ ...item, box: true, look })))).toEqual([true, true, false, false]);
    // 그림 자르기와 돌리기.
    const crop = { left: 0, top: 0, right: 0, bottom: 1_000 };
    const shaped = { kind: 'ShapePicture', target: paint.target };
    expect([shaped, { ...shaped, crop, angle: 359 }, { ...shaped, flip: { horz: true, vert: false } }, { ...shaped, angle: 360 }, { ...shaped, crop: null }, { ...shaped, crop: { ...crop, left: -1 } }, { ...shaped, flip: { horz: true } }].map(isEditCmd)).toEqual([true, true, true, false, false, false, false]);
    const flip = { horz: false, vert: true };
    const cap = { kind: 'PictureCaption', target: paint.target, caption: { text: '학교', side: 'top' } };
    expect([cap, { ...cap, caption: null }, { ...cap, caption: {} }, { ...cap, caption: { side: 'middle' } }, { kind: 'PictureCaption', target: paint.target }].map(isEditCmd)).toEqual([true, true, true, false, false]);
    expect([{ crop, angle: 0, flip }, { crop: null, angle: 90, flip }, { crop, angle: 0 }, { crop, angle: -1, flip }].map((shape) => isPagePictures(withItem({ ...item, shape })))).toEqual([true, true, false, false]);
    expect(isPickedPictures({ pick: 1, files: [{ name: 'a.webp', bytes: -1 }] })).toBe(false);
    expect(isPickedPictures({ pick: 1, files: [{ name: 'a.webp', bytes: 1, path: '/x/a.webp' }] })).toBe(false);
    expect(isPickedPictures({ pick: 0, files: [] })).toBe(true);
    expect(isPicInfo({ name: 'a', format: 'webp', widthPx: 1, heightPx: 1, bytes: 1 })).toBe(false);
  });

  test('오류 코드 목록에 그림 코드 셋이 끝에 있다', () => {
    expect(ERROR_CODES.slice(24, 27)).toEqual(['PICTURE_FORMAT', 'PICTURE_TOO_LARGE', 'PICTURE_UNRENDERABLE']);
  });

  test('가짜 백엔드의 새 메서드(없는 문서는 UNKNOWN_DOC, 파일 고르기는 빈 결과)', async () => {
    const b = new FakeBackend();
    await expect(b.picPut('d1', new Uint8Array([1]))).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
    await expect(b.docPictures('d1', [0])).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
    await expect(b.pictureDialog('d1')).resolves.toEqual({ pick: 0, files: [] });
    await expect(b.picturesFromDrop(1)).resolves.toEqual({ pick: 0, files: [] });
  });
});

describe('그림 백엔드 호출', () => {
  afterEach(() => vi.unstubAllGlobals());
  const stub = () => {
    const sent: { url: string; body: unknown }[] = [];
    vi.stubGlobal('fetch', async (url: string, init: { body: string }) => {
      sent.push({ url, body: JSON.parse(init.body) });
      return { ok: true, json: async () => ({ put: [], failed: [] }) };
    });
    return sent;
  };
  test('picPut sends base64', async () => {
    const sent = stub();
    await createBackend().picPut('d1', new Uint8Array([0x89, 0x50]));
    expect(sent).toHaveLength(1);
    expect(sent[0].url.endsWith('/cmd/pic_put')).toBe(true);
    expect(sent[0].body).toEqual({ docId: 'd1', dataB64: 'iVA=' });
  });
  test('picPut은 큰 바이트도 풀어 보낸다', async () => {
    const sent = stub();
    const big = new Uint8Array(100_000).fill(0xff);
    await createBackend().picPut('d1', big);
    const b64 = (sent[0].body as { dataB64: string }).dataB64;
    expect(b64.length).toBe(Math.ceil(100_000 / 3) * 4);
    expect(atob(b64).length).toBe(100_000);
  });
  test('docPictures sends pages', async () => {
    const sent = stub();
    await createBackend().docPictures('d1', [0, 1]);
    expect(sent[0].url.endsWith('/cmd/doc_pictures')).toBe(true);
    expect(sent[0].body).toEqual({ docId: 'd1', pages: [0, 1] });
  });
  test('브라우저의 pictureDialog·picturesFromDrop은 빈 결과', async () => {
    const sent = stub();
    const b = createBackend();
    await expect(b.pictureDialog('d1')).resolves.toEqual({ pick: 0, files: [] });
    await expect(b.picturesFromDrop(1)).resolves.toEqual({ pick: 0, files: [] });
    expect(sent).toHaveLength(0);
  });
});

describe('모양 계약', () => {
  const find = (n: string) => files[Object.keys(files).find((p) => p.endsWith(`/${n}`)) as string] as any;
  const formatStateJson = find('format_state.json');
  const docCatalogJson = find('doc_catalog.json');
  const editResultJson = find('edit_result.json');
  const P = { section: 0, para: 2, offset: 0, cell: [] };

  test('format contract files pass guards', () => {
    expect(isFormatState(formatStateJson)).toBe(true);
    const pen = find('format_state_pen.json');
    expect([isFormatState(pen), pen.shadeRun, pen.penMark, pen.noStyle]).toEqual([true, [2, 5], true, true]);
    for (const bad of [{ shadeRun: [2] }, { shadeRun: null }, { penMark: false }, { noStyle: false }]) expect(isFormatState({ ...pen, ...bad })).toBe(false);
    expect(isDocCatalog(docCatalogJson)).toBe(true);
    expect(isEditCmd({ kind: 'ApplyStyle', start: P, end: P })).toBe(false); // style 없음
    expect(isEditCmd({ kind: 'FormatParas', start: P, end: P, props: { align: 'middle' } })).toBe(false);
    expect(isEditResult({ ...editResultJson, skipped: undefined })).toBe(false);
  });

  test('쪽 나누기 명령과 지금 쪽 나눔(N1)', () => {
    const cmds = find('edit_cmds.json') as { kind: string }[];
    expect(isEditCmd(cmds.find((c) => c.kind === 'PageBreak'))).toBe(true);
    expect(isEditCmd({ kind: 'PageBreak', at: P, on: false })).toBe(true);
    expect(isEditCmd({ kind: 'PageBreak', at: P })).toBe(false);
    expect(isEditCmd({ kind: 'PageBreak', at: P, on: 1 })).toBe(false);
    expect(isFormatState({ ...formatStateJson, pageBreak: true })).toBe(true);
    expect(isFormatState({ ...formatStateJson, pageBreak: undefined })).toBe(false);
  });

  test('쪽 번호 명령과 지금 값, 아래 여백(N2)', () => {
    const cmd = (find('edit_cmds.json') as { kind: string }[]).find((c) => c.kind === 'SetPageNumber')!;
    expect(isEditCmd(cmd)).toBe(true);
    for (const bad of [{ pos: 11 }, { style: 17 }, { dash: 1 }, { section: -1 }, { para: 0 }]) expect(isEditCmd({ ...cmd, ...bad }), JSON.stringify(bad)).toBe(false);
    expect(isEditCmd({ ...cmd, style: 129 })).toBe(true); // 사용자 기호의 자리만 옮길 때
    const st = find('page_number_state.json') as object;
    expect(isPageNumberState(st)).toBe(true);
    for (const bad of [{ pos: null }, { locked: undefined }, { extra: 1 }]) expect(isPageNumberState({ ...st, ...bad }), JSON.stringify(bad)).toBe(false);
    const pages = find('pages_info.json') as { pages: { footerTop: number; headerBottom: number; height: number }[] };
    for (const p of pages.pages) expect(p.footerTop).toBeLessThan(p.height);
    expect(isPagesInfo({ ...pages, pages: [{ ...pages.pages[0], footerTop: '1' }] })).toBe(false);
    // 위 여백(N5)
    for (const p of pages.pages) expect(p.headerBottom).toBeLessThan(p.footerTop);
    expect(isPagesInfo({ ...pages, pages: [{ ...pages.pages[0], headerBottom: null }] })).toBe(false);
  });

  test('용지 명령과 지금 용지(N4)', async () => {
    const cmd = (find('edit_cmds.json') as { kind: string }[]).find((c) => c.kind === 'SetPage') as any;
    expect(isEditCmd(cmd)).toBe(true);
    expect(isEditCmd({ ...cmd, width: -1 })).toBe(true); // 음수는 핵심부가 `BAD_ARGS`로 거절한다
    expect(isEditCmd({ ...cmd, width: 1.5 })).toBe(false);
    expect(isEditCmd({ ...cmd, landscape: 1 })).toBe(false);
    expect(isEditCmd({ ...cmd, margins: { ...cmd.margins, gutter: undefined } })).toBe(false);
    expect(isEditCmd({ ...cmd, binding: 0 })).toBe(false);
    const setup = find('page_setup.json');
    expect(isPageSetup(setup)).toBe(true);
    expect(isPageSetup({ ...setup, locked: undefined })).toBe(false);
    expect(isPageSetup({ ...setup, margins: { ...setup.margins, inner: 0 } })).toBe(false);
    for (const bad of [{ body: { x: 0, y: 0, width: 1 } }, { body: null }, { sections: undefined }, { wide: -1 }, { mirrored: 0 }]) {
      expect(isPageSetup({ ...setup, ...bad }), JSON.stringify(bad)).toBe(false);
    }

    const sent: { url: string; body: unknown }[] = [];
    vi.stubGlobal('fetch', async (url: string, init: { body: string }) => {
      sent.push({ url, body: JSON.parse(init.body) });
      return { ok: true, json: async () => ({}) };
    });
    try {
      await createBackend().docPageSetup('d1', 1);
    } finally {
      vi.unstubAllGlobals();
    }
    expect(sent[0].url.endsWith('/cmd/doc_page_setup')).toBe(true);
    expect(sent[0].body).toEqual({ docId: 'd1', page: 1 });
  });

  test('머리말·꼬리말 만들기와 정리(N5)', () => {
    const cmds = (find('edit_cmds.json') as { kind: string }[]).slice(27, 33) as any[];
    expect(cmds.map((c) => c.field ?? c.kind)).toEqual(['MakeZone', 'DropZone', 'SplitOddEven', 'HideOnFirst', 'page', 'pages']);
    const [make, drop, split, hide, field] = cmds;
    for (const bad of [
      { ...make, which: 'footnote' }, { ...make, page: -1 }, { ...make, spot: null }, { ...drop, on: true }, { ...split, on: 1 },
      { ...hide, para: 0 }, { ...hide, which: 'both' }, { ...field, field: 'total' }, { kind: 'InsertZoneField', at: field.at },
    ]) {
      expect(isEditCmd(bad), JSON.stringify(bad)).toBe(false);
    }
  });

  test('메모 달기와 달 수 없는 까닭', () => {
    const memo = (find('edit_cmds.json') as any[]).find((c) => c.kind === 'AddMemo');
    const { author: _, ...plain } = memo;
    expect([isEditCmd(memo), isEditCmd(plain), 'time' in memo]).toEqual([true, true, false]);
    for (const bad of [{ ...memo, time: 1 }, { ...memo, author: null }, { ...plain, text: 1 }, { ...memo, end: undefined }, { kind: 'AddMemo', at: memo.start, text: '글' }]) {
      expect(isEditCmd(bad), JSON.stringify(bad)).toBe(false);
    }
    const states = find('memo_states.json') as any[];
    expect(states.map((s) => s.noMemo)).toEqual(['place', 'locked', 'many', 'taken', 'crossed', 'format']);
    for (const noMemo of [null, 'cell']) expect(isFormatState({ ...states[0], noMemo })).toBe(false);
  });

  test('메모 고치기와 지우기', () => {
    const [set, drop] = ['SetMemo', 'DropMemo'].map((kind) => (find('edit_cmds.json') as any[]).find((c) => c.kind === kind));
    expect([isEditCmd(set), isEditCmd(drop)]).toEqual([true, true]);
    for (const bad of [{ ...set, text: undefined }, { ...set, number: -1 }, { ...set, author: '갑' }, { ...drop, text: '글' }, { ...drop, number: undefined }, { ...drop, at: null }]) {
      expect(isEditCmd(bad), JSON.stringify(bad)).toBe(false);
    }
  });

  test('각주 넣기·지우기와 번호 뒤에 쓰기(N6)', async () => {
    const cmds = (find('edit_cmds.json') as { kind: string }[]).slice(35, 40) as any[];
    expect(cmds.map((c) => c.kind)).toEqual(['MakeNote', 'MakeNote', 'DropNote', 'DropNote', 'InsertTextAfter']);
    const [make, behind, drop, inBody, type] = cmds;
    expect(['after' in make, behind.after, 'control' in drop, inBody.control]).toEqual([false, 2, false, 2]);
    for (const bad of [
      { ...make, after: null }, { ...make, after: -1 }, { ...make, control: 1 }, { ...drop, control: '1' }, { ...drop, after: 1 },
      { ...type, control: undefined }, { kind: type.kind, at: type.at, text: type.text }, { ...type, text: 1 },
    ]) {
      expect(isEditCmd(bad), JSON.stringify(bad)).toBe(false);
    }
    const { caret, moved, states } = find('note_sides.json');
    expect(states.map((s: any) => s.noNote)).toEqual(['place', 'locked', 'numbers']);
    for (const after of [null, -1, 1.5, '2']) expect([isCaret({ ...caret, after }), isMoved({ ...moved, after })], String(after)).toEqual([false, false]);
    for (const noNote of [null, 'cell']) expect(isFormatState({ ...states[0], noNote })).toBe(false);

    // 번호 앞이면 `after`를 보내지 않는다.
    const sent: Record<string, unknown>[] = [];
    vi.stubGlobal('fetch', async (_: string, init: { body: string }) => {
      sent.push(JSON.parse(init.body));
      return { ok: true, json: async () => ({}) };
    });
    try {
      const b = createBackend();
      for (const after of [undefined, 2]) {
        await b.docCompose('d1', P, 'ㅎ', after);
        await b.docCaret('d1', P, after);
        await b.docMove('d1', P, 'right', null, after);
      }
    } finally {
      vi.unstubAllGlobals();
    }
    expect(sent.map((s) => s.after)).toEqual([undefined, undefined, undefined, 2, 2, 2]);
  });

  test('넓히는 이동은 extend를 싣고, 그냥 이동은 싣지 않는다', async () => {
    const sent: any[] = [];
    vi.stubGlobal('fetch', async (_: string, init: { body: string }) => {
      sent.push(JSON.parse(init.body));
      return { ok: true, json: async () => ({}) };
    });
    try {
      const b = createBackend();
      await b.docMove('d1', P, 'down', null);
      await b.docMove('d1', P, 'down', 90, undefined, true);
    } finally {
      vi.unstubAllGlobals();
    }
    expect(sent.map((s) => s.extend)).toEqual([undefined, true]);
  });

  test('미주 넣기·지우기(M5 19절)', () => {
    const cmds = (find('edit_cmds.json') as { kind: string }[]).filter((c) => c.kind.endsWith('Endnote')) as any[];
    expect(cmds.map((c) => [c.kind, c.after ?? c.control])).toEqual([['MakeEndnote', undefined], ['MakeEndnote', 2], ['DropEndnote', undefined], ['DropEndnote', 2]]);
    const [make, , drop] = cmds;
    for (const bad of [{ ...make, after: null }, { ...make, control: 1 }, { ...drop, control: '1' }, { ...drop, after: 1 }]) expect(isEditCmd(bad), JSON.stringify(bad)).toBe(false);
    const states = find('endnote_states.json') as any[];
    expect(states.map((s) => s.noEndnote)).toEqual(['place', 'layout', 'locked', 'numbers']);
    expect([isFormatState({ ...states[0], noEndnote: 'cell' }), isFormatState({ ...states[0], noNote: 'layout' })]).toEqual([false, false]);
    const at = find('caret_at.json').at(-1);
    expect([at.endnote, isCaretAt({ ...at, endnote: false })]).toEqual([true, false]);
  });

  test('머리말·꼬리말에 들어가기(N5)', async () => {
    const [footer, hidden, inCell, none, later] = find('zone_info.json');
    expect(footer.caret.zone).toBe('footer');
    expect([hidden.hidden, hidden.caret.rect]).toEqual([true, null]);
    expect([inCell.exists, inCell.caret, none.exists, none.caret]).toEqual([true, null, false, null]);
    expect([footer.later, later.later, later.locked]).toEqual([false, true, true]);
    expect([footer.canArrange, hidden.oddEven, hidden.firstHidden, inCell.firstHidden, none.canMake]).toEqual([true, true, 'on', 'fixed', true]);
    for (const bad of [{ which: 'footnote' }, { apply: 'first' }, { caret: undefined }, { rect: null }, { hidden: 0 }, { extra: 1 }, { canMake: 1 }, { oddEven: null }, { firstHidden: 'both' }, { canArrange: 'on' }]) {
      expect(isZoneInfo({ ...footer, ...bad }), JSON.stringify(bad)).toBe(false);
    }
    // 본문의 답에는 `zone`이 없고, 있으면 아는 종류여야 한다.
    const [body, inFooter] = find('caret_at.json');
    expect(['zone' in body, inFooter.zone]).toEqual([false, 'footer']);
    for (const [guard, value] of [[isCaretAt, body], [isSelection, find('selection.json')], [isMoved, find('moved.json')[0]]] as const) {
      expect([guard({ ...value, zone: 'header' }), guard({ ...value, zone: 'body' }), guard({ ...value, zone: null })]).toEqual([true, false, false]);
    }

    const sent: { url: string; body: unknown }[] = [];
    vi.stubGlobal('fetch', async (url: string, init: { body: string }) => {
      sent.push({ url, body: JSON.parse(init.body) });
      return { ok: true, json: async () => ({}) };
    });
    try {
      await createBackend().docZone('d1', 1, 'footer');
      await createBackend().docZone('d1', 1, 'header', { x: 0, y: 2.5 });
    } finally {
      vi.unstubAllGlobals();
    }
    expect(sent.every((s) => s.url.endsWith('/cmd/doc_zone'))).toBe(true);
    expect(sent.map((s) => s.body)).toEqual([{ docId: 'd1', page: 1, which: 'footer' }, { docId: 'd1', page: 1, which: 'header', x: 0, y: 2.5 }]);

    const fake = new FakeBackend();
    await expect(fake.docZone('d1', 0, 'header')).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
    const { docId } = fake.add({ name: 'a.hwp', pages: [{ index: 0, width: 794, height: 1123, pageNumber: 1, footerTop: 1009, headerBottom: 113 }] });
    for (const [which, y, height] of [['header', 0, 113], ['footer', 1009, 114]] as const) {
      const z = await fake.docZone(docId, 0, which, { x: 1, y: 1 });
      expect([isZoneInfo(z), z.exists, z.rect]).toEqual([true, false, { x: 0, y, width: 794, height }]);
    }
    await expect(fake.docZone(docId, 1, 'header')).rejects.toMatchObject({ code: 'PAGE_OUT_OF_RANGE' });
  });

  test('모양 명령 가드는 빠진 키를 받고 모르는 키·잘못된 값을 거절한다', () => {
    expect(isEditCmd({ kind: 'FormatChars', start: P, end: P, props: { bold: true } })).toBe(true);
    expect(isEditCmd({ kind: 'FormatChars', start: P, end: P, props: { bold: true, size: null } })).toBe(true);
    expect(isEditCmd({ kind: 'FormatChars', start: P, end: P, props: { bold: 1 } })).toBe(false);
    expect(isEditCmd({ kind: 'FormatChars', start: P, end: P, props: { strike: true, code: false } })).toBe(true);
    expect(isEditCmd({ kind: 'FormatChars', start: P, end: P, props: { shade: NO_SHADE } })).toBe(true);
    expect(isEditCmd({ kind: 'FormatChars', start: P, end: P, props: { shade: false } })).toBe(false);
    expect(isEditCmd({ kind: 'FormatChars', start: P, end: P, props: { blink: true } })).toBe(false);
    expect(isEditCmd({ kind: 'FormatChars', start: P, end: P })).toBe(false);
    expect(isEditCmd({ kind: 'FormatParas', start: P, end: P, props: { head: { kind: 'off' } } })).toBe(true);
    expect(isEditCmd({ kind: 'FormatParas', start: P, end: P, props: { head: { kind: 'bullet' } } })).toBe(false);
    expect(isEditCmd({ kind: 'FormatParas', start: P, end: P, props: { lineSpacing: { kind: 'fixed', value: 2000 } } })).toBe(true);
    expect(isEditCmd({ kind: 'FormatParas', start: P, end: P, props: { lineSpacing: { kind: 'other' } } })).toBe(false);
    expect(isEditCmd({ kind: 'ApplyStyle', start: P, end: P, style: 2 })).toBe(true);
    expect(isEditCmd({ kind: 'ApplyStyle', start: P, end: P, style: -1 })).toBe(false);
  });

  test('지금 값·카탈로그 가드는 모양이 다르면 거절한다', () => {
    expect(isFormatState({ ...formatStateJson, locked: 0 })).toBe(false);
    expect(isFormatState({ ...formatStateJson, extra: 1 })).toBe(false);
    expect(isFormatState({ ...formatStateJson, charsFirst: { ...formatStateJson.charsFirst, bold: null } })).toBe(false); // first는 섞이지 않는다
    expect(isFormatState({ ...formatStateJson, chars: { ...formatStateJson.chars, bold: null } })).toBe(true);
    expect(isFormatState({ ...formatStateJson, paras: { ...formatStateJson.paras, lineSpacing: { kind: 'other' } } })).toBe(true);
    expect(isFormatState({ ...formatStateJson, paras: { ...formatStateJson.paras, head: 'list' } })).toBe(false);
    expect(isDocCatalog({ ...docCatalogJson, fontAddable: undefined })).toBe(false);
    expect(isDocCatalog({ ...docCatalogJson, styles: [{ id: 0 }] })).toBe(false);
    expect(isDocCatalog({ ...docCatalogJson, docFonts: ['바탕'] })).toBe(false);
  });

  test('서식 붙이기 명령과 뺀 것', () => {
    const cmd = (find('edit_cmds.json') as { kind: string }[]).find((c) => c.kind === 'PasteFormat');
    expect(isEditCmd(cmd)).toBe(true);
    expect(isEditCmd({ ...cmd, brush: null })).toBe(false);
    expect(editResultJson.leftOut).toEqual([{ kind: 'font', name: '신명조' }, { kind: 'head' }, { kind: 'tabs' }, { kind: 'border' }]);
    const { leftOut: _, ...none } = editResultJson;
    expect(isEditResult(none)).toBe(true);
    for (const leftOut of [[], [{ kind: 'font' }], [{ kind: 'head', name: 'a' }], [{ kind: 'style' }]]) expect(isEditResult({ ...editResultJson, leftOut }), JSON.stringify(leftOut)).toBe(false);
  });

  test('민 컨트롤 순번', () => {
    expect(editResultJson.shifts).toEqual([3, 2].map((control, i) => ({ at: { section: 0, para: 0, cell: [], control }, delta: i === 0 ? -1 : 1 })));
    const { shifts: _, ...none } = editResultJson;
    expect(isEditResult(none)).toBe(true);
    const [one] = editResultJson.shifts;
    for (const shifts of [[], [{ ...one, delta: 2 }], [{ at: one.at }], [{ delta: 1 }]]) expect(isEditResult({ ...editResultJson, shifts }), JSON.stringify(shifts)).toBe(false);
  });

  test('마크다운 문단의 종류(W2)', () => {
    const [heading, bullet] = (find('edit_cmds.json') as { kind: string }[]).slice(33) as any[];
    expect([heading.block, bullet.block]).toEqual([{ kind: 'heading', value: 2 }, { kind: 'bullet' }]);
    expect(formatStateJson.block).toEqual({ kind: 'heading', value: 2 });
    const { block: _, ...none } = formatStateJson;
    expect(isFormatState(none)).toBe(true); // 마크다운이 아니거나 바꿀 수 없는 문단이면 없다
    for (const block of [{ kind: 'heading' }, { kind: 'heading', value: 0 }, { kind: 'heading', value: 7 }, { kind: 'bullet', value: 1 }, { kind: 'quote' }, null, undefined]) {
      expect(isEditCmd({ ...heading, block }), JSON.stringify(block)).toBe(false);
      expect(isFormatState({ ...formatStateJson, block }), JSON.stringify(block)).toBe(false);
    }
  });

  test('오류 코드 목록 끝에 모양 코드 다섯이 있다', () => {
    expect(ERROR_CODES).toHaveLength(92); // 그 뒤 둘은 M3g 기록 코드, 그 뒤 스물하나는 첫 바퀴 P0 코드, 그 뒤 둘은 D3 코드, 하나는 E2 코드, 둘은 E3 코드, 하나는 S2 코드, 하나는 N5 코드, 여섯은 자동 업데이트 코드, 하나는 녹음 둘째 판 코드, 하나는 마크다운 문단 종류 코드, 하나는 맥 앱 옮기기 코드, 하나는 글상자 코드, 하나는 사본 저장 코드, 하나는 AI 한도 코드, 하나는 AI에 보낼 양 코드, 둘은 인쇄 시간 제한 코드, 맨 뒤 셋은 문서마다 AI 끄기 코드
    expect(ERROR_CODES.slice(27, 32)).toEqual(['FONT_NOT_FOUND', 'FONT_NOT_ALLOWED', 'NO_BULLET', 'NO_NUMBERING', 'STYLE_NOT_FOUND']);
  });

  test('가짜 백엔드의 새 메서드는 없는 문서에 UNKNOWN_DOC을 낸다(T9가 NOT_READY 자리를 채웠다)', async () => {
    const b = new FakeBackend();
    await expect(b.docFormat('d1', P, P)).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
    await expect(b.docCatalog('d1')).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
  });

  test('docFormat·docCatalog·docCopyFormat·docCopyRich는 doc_format·doc_catalog·doc_copy_format·doc_copy_rich로 보낸다', async () => {
    const sent: { url: string; body: unknown }[] = [];
    vi.stubGlobal('fetch', async (url: string, init: { body: string }) => {
      sent.push({ url, body: JSON.parse(init.body) });
      return { ok: true, json: async () => ({}) };
    });
    try {
      await createBackend().docFormat('d1', P, P);
      await createBackend().docCatalog('d1');
      await createBackend().docCopyFormat('d1', P, P);
      await createBackend().docCopyRich('d1', 3, P, P);
    } finally {
      vi.unstubAllGlobals();
    }
    expect(sent[0].url.endsWith('/cmd/doc_format')).toBe(true);
    expect(sent[0].body).toEqual({ docId: 'd1', start: P, end: P });
    expect(sent[1].url.endsWith('/cmd/doc_catalog')).toBe(true);
    expect(sent[1].body).toEqual({ docId: 'd1' });
    expect(sent[2].url.endsWith('/cmd/doc_copy_format')).toBe(true);
    expect(sent[2].body).toEqual({ docId: 'd1', start: P, end: P });
    expect(sent[3].url.endsWith('/cmd/doc_copy_rich')).toBe(true);
    expect(sent[3].body).toEqual({ docId: 'd1', revision: 3, from: P, to: P });
  });
});

describe('표 계약', () => {
  const find = (n: string) => files[Object.keys(files).find((p) => p.endsWith(`/${n}`)) as string] as any;
  const R = { section: 0, para: 3, cell: [], control: 0 };
  const range = { top: 0, left: 1, bottom: 1, right: 2 };
  const P = { section: 0, para: 5, offset: 0, cell: [] };

  test('table types match contract', () => {
    const tablesJson = find('doc_tables.json');
    expect(isDocTables(tablesJson)).toBe(true);
    const item = tablesJson.pages[0].tables[0];
    expect(item.cells[0].minW).toBe(13.5);
    expect(isDocTables({ ...tablesJson, extra: 1 })).toBe(false);
    expect(isDocTables({ ...tablesJson, pages: [{ page: 0, tables: [{ ...item, placeW: undefined }] }] })).toBe(false);
    for (const over of [undefined, [[1, 2, 3]]]) expect(isDocTables({ ...tablesJson, pages: [{ page: 0, tables: [{ ...item, over }] }] })).toBe(false);
    expect(isDocTables({ ...tablesJson, pages: [{ page: 0, tables: [{ ...item, cells: [{ ...item.cells[0], minW: 'x' }] }] }] })).toBe(false);
    expect(isEditResult({ ...find('edit_result.json'), cells: { table: R, range } })).toBe(true);
    expect(isEditResult({ ...find('edit_result.json'), cells: { table: R, range: { ...range, top: -1 } } })).toBe(false);
    expect(isEditResult({ ...find('edit_result.json'), cells: undefined })).toBe(false);
    const codes = (find('error_codes.json') as { code: string }[]).map((e) => e.code);
    expect(codes).toHaveLength(92); // M3g 둘·첫 바퀴 P0 스물하나·D3 둘·E2 하나·E3 둘·S2 하나·N5 하나·자동 업데이트 여섯·녹음 둘째 판 하나·마크다운 문단 종류 하나·맥 앱 옮기기 하나·글상자 하나·사본 저장 하나·AI 한도 하나·AI에 보낼 양 하나·인쇄 시간 제한 둘·문서마다 AI 끄기 셋이 뒤에 붙었다
    expect(codes.slice(32, 38)).toEqual(['CELLS_NOT_RECT', 'LAST_ROW', 'LAST_COL', 'TABLE_SIZE', 'TABLE_TOO_NARROW', 'SIDE_EFFECT_LOCKED']);
  });

  test('표 명령 가드는 스물한 변형을 받고 모양이 다르면 거절한다', () => {
    const cmds = find('edit_cmds.json') as { kind: string }[];
    const kinds = new Set(cmds.map((c) => c.kind).filter((k) => k.startsWith('Table')));
    expect(kinds.size).toBe(21);
    expect(isEditCmd({ kind: 'TableSplit', table: R, at: { row: 0, col: 1 }, into: null })).toBe(true);
    expect(isEditCmd({ kind: 'TableSplit', table: R, at: { row: 0, col: 1 }, into: [2, 1] })).toBe(true);
    expect(isEditCmd({ kind: 'TableSplit', table: R, at: { row: 0, col: 1 }, into: [2] })).toBe(false);
    expect(isEditCmd({ kind: 'TableSplit', table: R, at: { row: 0, col: 1 } })).toBe(false); // into 키 없음
    expect(isEditCmd({ kind: 'TableBorder', table: R, range, border: 'outside' })).toBe(true);
    expect(isEditCmd({ kind: 'TableBorder', table: R, range, border: 'thick' })).toBe(false);
    expect(isEditCmd({ kind: 'TableBorder', table: R, range, kind2: 'all' })).toBe(false);
    expect(isEditCmd({ kind: 'TableFill', table: R, range, color: null })).toBe(true);
    expect(isEditCmd({ kind: 'TableFill', table: R, range })).toBe(false);
    expect(isEditCmd({ kind: 'TableMoveLine', table: R, line: 2, delta: -750 })).toBe(true);
    expect(isEditCmd({ kind: 'TableMoveLine', table: R, line: 2, delta: 0.5 })).toBe(false);
    expect(isEditCmd({ kind: 'TableAlign', table: R, range, align: 'middle' })).toBe(true);
    expect(isEditCmd({ kind: 'TableAlign', table: R, range, align: 'center' })).toBe(false);
    const pad = { left: 850, right: null, top: 0, bottom: null };
    expect(isEditCmd({ kind: 'TablePad', table: R, range, pad })).toBe(true);
    expect(isEditCmd({ kind: 'TableTitle', table: R, rows: 1 })).toBe(true);
    expect(isEditCmd({ kind: 'TableRowHeight', table: R, top: 1, bottom: 1, height: 2835 })).toBe(true);
    expect(isEditCmd({ kind: 'TableRowHeight', table: R, top: 1, bottom: 1, height: -1 })).toBe(false);
    expect(isEditCmd({ kind: 'TableEqualize', table: R, range, axis: 'height' })).toBe(true);
    expect(isEditCmd({ kind: 'TableEqualize', table: R, range, axis: 'both' })).toBe(false);
    expect(isEditCmd({ kind: 'TablePaste', table: R, range, clip: 1 })).toBe(true);
    expect(isEditCmd({ kind: 'TablePaste', table: R, range, clip: -1 })).toBe(false);
    expect(isEditCmd({ kind: 'TableSet', table: R, dx: -1, dy: 0 })).toBe(true);
    expect(isEditCmd({ kind: 'TableSet', table: R, dx: 0, dy: 0, width: 1.5 })).toBe(false);
    expect(isEditCmd({ kind: 'TableSet', table: R, dx: 0, dy: 0, placement: 'front' })).toBe(false);
    expect(isEditCmd({ kind: 'TableMove', table: R, para: 2, after: false })).toBe(true);
    const line = { style: 'dot', width: 15, color: null };
    const border = { kind: 'TableBorder', table: R, range, border: 'all' };
    expect(isEditCmd({ ...border, line })).toBe(true);
    for (const l of [null, { style: 'dot' }, { ...line, width: 16 }, { ...line, style: 'wave' }]) expect(isEditCmd({ ...border, line: l })).toBe(false);
    expect(isEditCmd({ kind: 'TableTitle', table: R, rows: -1 })).toBe(false);
    expect(isEditCmd({ kind: 'TablePad', table: R, range, pad: { left: 850 } })).toBe(false);
    expect(isEditCmd({ kind: 'TablePad', table: R, range, pad: { ...pad, top: -1 } })).toBe(false);
    expect(isEditCmd({ kind: 'TableCreate', at: P, rows: 3, cols: 4 })).toBe(true);
    expect(isEditCmd({ kind: 'TableCreate', at: P, rows: -1, cols: 4 })).toBe(false);
    expect(isEditCmd({ kind: 'TableDelete', table: R })).toBe(true);
    expect(isEditCmd({ kind: 'TableInsertRow', table: R, row: 1 })).toBe(false);
  });

  test('가짜 백엔드: 쪽 표 목록은 비어 있고, 표 명령은 혼자·크기·순서를 본다', async () => {
    const b = new FakeBackend();
    await expect(b.tables('d1', [0])).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
    const id = b.addEditable('a.hwp', ['안녕', '세상']).docId;
    const t = await b.tables(id, [0, 3, 0]);
    expect(t.pages.map((p) => p.page)).toEqual([0, 3]);
    expect(t.pages.every((p) => p.tables.length === 0)).toBe(true);
    await expect(b.tables(id, [0, 1, 2, 3, 4, 5, 6, 7, 8])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    const ins = { kind: 'InsertText', at: P, text: 'a' } as const;
    const del = { kind: 'TableDelete', table: R } as const;
    await expect(b.docEdit(id, [del, ins])).rejects.toMatchObject({ code: 'BAD_ARGS' });
    await expect(b.docEdit(id, [{ kind: 'TableCreate', at: P, rows: 0, cols: 3 }])).rejects.toMatchObject({ code: 'TABLE_SIZE' });
    await expect(b.docEdit(id, [{ kind: 'TableCreate', at: P, rows: 3, cols: 21 }])).rejects.toMatchObject({ code: 'TABLE_SIZE' });
    // 없는 자리(para 5)는 BAD_POSITION, 있는 자리(para 1)에는 3×4 표가 만들어진다.
    await expect(b.docEdit(id, [{ kind: 'TableCreate', at: P, rows: 3, cols: 4 }])).rejects.toMatchObject({ code: 'BAD_POSITION' });
    const made = await b.docEdit(id, [{ kind: 'TableCreate', at: { ...P, para: 1 }, rows: 3, cols: 4 }]);
    expect(made.revision).toBeGreaterThan(t.revision);
    const after = (await b.tables(id, [0])).pages[0].tables;
    expect(after.length).toBe(1);
    expect([after[0].rows, after[0].cols]).toEqual([3, 4]);
    await expect(b.docEdit(id, [{ kind: 'TableMerge', table: R, range: { top: 2, left: 0, bottom: 1, right: 0 } }])).rejects.toMatchObject({ code: 'BAD_ARGS' });
  });

  test('tables는 doc_tables로 보낸다', async () => {
    const sent: { url: string; body: unknown }[] = [];
    vi.stubGlobal('fetch', async (url: string, init: { body: string }) => {
      sent.push({ url, body: JSON.parse(init.body) });
      return { ok: true, json: async () => ({}) };
    });
    try {
      await createBackend().tables('d1', [0, 1]);
    } finally {
      vi.unstubAllGlobals();
    }
    expect(sent[0].url.endsWith('/cmd/doc_tables')).toBe(true);
    expect(sent[0].body).toEqual({ docId: 'd1', pages: [0, 1] });
  });
});

describe('M3g 지난 모습 규약', () => {
  const find = (n: string) => files[Object.keys(files).find((p) => p.endsWith(`/${n}`)) as string] as any;
  const base = { docId: 'd1', name: 'a.hwp', format: 'hwp', existing: false, newDoc: null };
  const withReady = (over: Record<string, unknown>) => ({ ...base, status: { ...READY, ...over } });

  test('ready 상태는 historyCount·historyFailed를 꼭 가진다', () => {
    expect(isDocSummary(withReady({ historyCount: 2, historyFailed: false }))).toBe(true);
    expect(isDocSummary(withReady({ historyCount: 2, historyFailed: undefined }))).toBe(false);
    const { historyFailed: _f, ...noFailed } = READY;
    expect(isDocSummary({ ...base, status: noFailed })).toBe(false);
    expect(isDocSummary(withReady({ historyCount: '2', historyFailed: false }))).toBe(false);
    expect(isDocSummary(withReady({ historyCount: -1, historyFailed: false }))).toBe(false);
    expect(isDocSummary(withReady({ historyCount: 1, historyFailed: 'no' }))).toBe(false);
    // AI 끔을 적지 못했다는 칸도 그렇다.
    expect([true, undefined, 'no'].map((aiOffLost) => isDocSummary(withReady({ aiOffLost })))).toEqual([true, false, false]);
  });

  test('오류 코드 끝에 기록 코드 둘이 이 차례로 있다', () => {
    expect(ERROR_CODES.slice(38, 40)).toEqual(['HISTORY_UNREADABLE', 'RESTORE_BLOCKED']);
    expect(isCmdError({ code: 'RESTORE_BLOCKED', message: 'x' })).toBe(true);
    const codes = (find('error_codes.json') as { code: string; message: string }[]).slice(38, 40);
    expect(codes).toEqual([
      { code: 'HISTORY_UNREADABLE', message: '이 모습은 읽을 수 없습니다.' },
      { code: 'RESTORE_BLOCKED', message: '저장할 수 없는 상태라 돌아가지 않았습니다. 저장 상태를 먼저 확인해 주세요.' },
    ]);
  });

  test('isHistoryList는 모르는 출처를 거른다', () => {
    const list = find('history_list.json');
    expect(isHistoryList(list)).toBe(true);
    expect(list.entries[0].sources).toEqual(['typed', 'replace']);
    const bad = (sources: unknown) => ({ ...list, entries: [{ ...list.entries[0], sources }, list.entries[1]] });
    expect(isHistoryList(bad(['typed', 'x']))).toBe(false);
    expect(isHistoryList(bad(['typed', 'ai', 'check', 'restore', 'revert', 'replace']))).toBe(true);
    expect(isHistoryList({ ...list, extra: 1 })).toBe(false);
    expect(isHistoryList({ ...list, entries: [{ ...list.entries[0], readable: 1 }] })).toBe(false);
    expect(isHistoryList({ ...list, entries: [{ ...list.entries[0], atMs: -1 }] })).toBe(false);
  });

  test('isRecAudio는 모양이 다르면 거절한다', () => {
    const a = find('rec_audio.json');
    expect(isRecAudio(a)).toBe(true);
    expect(isRecAudio({ ...a, ms: '0' })).toBe(false);
    expect(isRecAudio({ ...a, ms: -1 })).toBe(false);
    expect(isRecAudio({ ...a, extra: 1 })).toBe(false);
    expect(isRecAudio({ wav: '', fromMs: 0, ms: 0 })).toBe(false);
  });

  test('isRecEdited는 모양이 다르면 거절한다', () => {
    const a = find('rec_edited.json');
    expect(isRecEdited(a)).toBe(true);
    expect(isRecEdited({ ...a, word: null, undo: [] })).toBe(true);
    expect(isRecEdited({ ...a, word: { from: '가', to: '나' } })).toBe(false);
    expect(isRecEdited({ ...a, undo: [{ line: -1, was: '', text: '' }] })).toBe(false);
    expect(isRecEdited({ ...a, extra: 1 })).toBe(false);
  });

  test('isHistoryCount는 수가 null이어도 받고, 모양이 다르면 거절한다', () => {
    const c = { docId: 'd1', revision: 5, same: false, count: 3 };
    expect(isHistoryCount(c)).toBe(true);
    expect(isHistoryCount({ ...c, count: null })).toBe(true);
    expect(isHistoryCount({ ...c, count: -1 })).toBe(false);
    expect(isHistoryCount({ ...c, same: 'no' })).toBe(false);
    expect(isHistoryCount({ docId: 'd1', revision: 5, same: false })).toBe(false);
  });

  test('isHistorySvg·isHistoryDiff·isHistoryRestored는 모양이 다르면 거절한다', () => {
    const svg = find('history_svg.json');
    expect(isHistorySvg(svg)).toBe(true);
    expect(isHistorySvg({ ...svg, pageCount: '2' })).toBe(false);
    expect(isHistorySvg({ ...svg, extra: 1 })).toBe(false);
    const diff = find('history_diff.json');
    expect(isHistoryDiff(diff)).toBe(true);
    expect(diff.marks[0].kind).toBe('changed');
    expect(isHistoryDiff({ ...diff, marks: [{ ...diff.marks[0], kind: 'moved' }] })).toBe(false);
    expect(isHistoryDiff({ ...diff, marks: [{ ...diff.marks[0], at: { section: 0 } }] })).toBe(false);
    expect(isHistoryDiff({ ...diff, tooMany: 0 })).toBe(false);
    const done = find('history_restored.json');
    expect(isHistoryRestored(done)).toBe(true);
    expect(isHistoryRestored({ ...done, before: -1 })).toBe(false);
    expect(isHistoryRestored({ ...done, summary: { ...done.summary, status: { state: 'ready' } } })).toBe(false);
  });

  test('실제 백엔드는 history_* 다섯 명령으로 보낸다', async () => {
    const sent: { url: string; body: unknown }[] = [];
    vi.stubGlobal('fetch', async (url: string, init: { body: string }) => {
      sent.push({ url, body: JSON.parse(init.body) });
      return { ok: true, json: async () => null };
    });
    try {
      const b = createBackend();
      await b.historyList('d1');
      await b.historyPageSvg('d1', 3, 1);
      await b.historyDiff('d1', 3);
      await b.historyClose('d1');
      await b.historyRestore('d1', 0);
    } finally {
      vi.unstubAllGlobals();
    }
    expect(sent.map((x) => x.url.split('/cmd/')[1])).toEqual([
      'history_list', 'history_page_svg', 'history_diff', 'history_close', 'history_restore',
    ]);
    expect(sent.map((x) => x.body)).toEqual([
      { docId: 'd1' },
      { docId: 'd1', version: 3, page: 1 },
      { docId: 'd1', version: 3 },
      { docId: 'd1' },
      { docId: 'd1', version: 0 },
    ]);
  });
});
