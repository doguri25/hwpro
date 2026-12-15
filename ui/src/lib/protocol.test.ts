import { describe, expect, test } from 'vitest';
import {
  ERROR_CODES,
  isAppInfo,
  isCmdError,
  isCmdErrorStrict,
  isDocList,
  isDocSummary,
  isErrorCodeContract,
  isPageSvg,
  isPagesInfo,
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
  ['error_codes', isErrorCodeContract],
];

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
});

describe('타입 가드', () => {
  const ok = {
    docId: 'd1',
    name: 'a.hwp',
    format: 'hwp',
    status: { state: 'ready', pageCount: 3 },
    existing: false,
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

describe('여분 필드', () => {
  const err = { code: 'NOT_READY', message: 'x' };
  const ok = {
    docId: 'd1',
    name: 'a.hwp',
    format: 'hwp',
    status: { state: 'ready', pageCount: 3 },
    existing: false,
  };
  test('엄격한 가드는 어느 층의 여분 필드도 거절한다', () => {
    expect(isCmdErrorStrict({ ...err, extra: 1 })).toBe(false);
    expect(isDocSummary({ ...ok, path: '/home/a.hwp' })).toBe(false);
    expect(isDocSummary({ ...ok, status: { state: 'ready', pageCount: 3, extra: 1 } })).toBe(false);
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
  test('오류 코드 계약: 코드 목록이 어긋나면 거절', () => {
    const full = ERROR_CODES.map((code) => ({ code, message: 'x' }));
    expect(isErrorCodeContract(full)).toBe(true);
    expect(isErrorCodeContract(full.slice(1))).toBe(false); // 하나 빠짐
    expect(isErrorCodeContract([...full].reverse())).toBe(false); // 순서가 다름
    expect(isErrorCodeContract([...full, { code: 'NEW_CODE', message: 'x' }])).toBe(false); // 모르는 코드
  });
});
