import { describe, expect, test } from 'vitest';
import { isCmdError, isDocSummary, isPageSvg, isPagesInfo } from './protocol';

// Rust 쪽 계약 JSON(T8이 만든다). 파일이 없으면 해당 시험은 건너뛴다.
const files = import.meta.glob('../../../crates/bitgeul-core/tests/contract/*.json', {
  eager: true,
  import: 'default',
}) as Record<string, unknown>;

const guards: [prefix: string, guard: (v: unknown) => boolean][] = [
  ['doc_summary_', isDocSummary],
  ['pages_info', isPagesInfo],
  ['page_svg', isPageSvg],
  ['cmd_error', isCmdError],
];

describe('계약 JSON', () => {
  const entries = Object.entries(files);
  for (const [path, value] of entries) {
    const base = path.split('/').pop() ?? path;
    const g = guards.find(([p]) => base.startsWith(p));
    test.runIf(!!g)(`${base} passes its guard`, () => {
      expect(g![1](value)).toBe(true);
    });
  }
  test.skipIf(entries.length > 0)('계약 JSON이 아직 없다(T8 뒤에 돈다)', () => {});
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
});
