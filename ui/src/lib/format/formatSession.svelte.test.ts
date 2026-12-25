import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { FakeBackend } from '../backend.fake';
import type { TextPos } from '../protocol';
import { FORMAT_DEBOUNCE_MS, FormatSession } from './formatSession.svelte';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const sel = (a: number, b: number) => ({ start: pos(0, a), end: pos(0, b) });
const calls = (f: FakeBackend, name: string) => f.calls.filter((c) => c.name === name);

function setup(latency = 0) {
  const fake = new FakeBackend({ clock: () => 0 });
  const doc = fake.addEditable('a.hwp', ['가나다라마', '바사']);
  fake.setLatency(latency);
  const s = new FormatSession(fake, doc.docId);
  return { fake, id: doc.docId, s };
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('current value', () => {
  test('asks once, 150ms after the last change', async () => {
    const { fake, s } = setup();
    expect(FORMAT_DEBOUNCE_MS).toBe(150);
    s.refresh(sel(0, 1), 0);
    s.refresh(sel(0, 2), 0);
    s.refresh(sel(0, 3), 0);
    await vi.advanceTimersByTimeAsync(149);
    expect(calls(fake, 'doc_format')).toHaveLength(0);
    expect(s.state).toBeNull();
    await vi.advanceTimersByTimeAsync(1);
    expect(calls(fake, 'doc_format')).toHaveLength(1);
    expect(calls(fake, 'doc_format')[0].args).toMatchObject({ start: pos(0, 0), end: pos(0, 3) });
    expect(s.state?.chars.bold).toBe(false);
  });

  test('a new revision asks again; the same selection and revision does not', async () => {
    const { fake, s } = setup();
    s.refresh(sel(0, 2), 0);
    await vi.advanceTimersByTimeAsync(150);
    s.refresh(sel(0, 2), 0);
    await vi.advanceTimersByTimeAsync(300);
    expect(calls(fake, 'doc_format')).toHaveLength(1);
    s.refresh(sel(0, 2), 1);
    await vi.advanceTimersByTimeAsync(150);
    expect(calls(fake, 'doc_format')).toHaveLength(2);
    expect(s.state?.revision).toBe(0); // 가짜의 수정 번호는 편집으로만 오른다
  });

  test('stale format answer dropped', async () => {
    const { fake, id, s } = setup();
    await fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 1), props: { bold: true } }]);
    fake.setLatency(50);
    s.refresh(sel(0, 1), 1); // 굵음
    await vi.advanceTimersByTimeAsync(150); // 요청이 나가 대답을 기다린다
    s.refresh(sel(1, 2), 1); // 묻는 사이 선택이 바뀐다(다른 문단, 굵지 않음)
    await vi.advanceTimersByTimeAsync(50); // 앞 대답이 도착하지만 버려진다
    expect(s.state).toBeNull();
    await vi.advanceTimersByTimeAsync(150 + 50);
    expect(s.state?.chars.bold).toBe(false);
  });

  test('answer for an older revision is dropped too', async () => {
    const { fake, id, s } = setup();
    await fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 1), props: { bold: true } }]);
    fake.setLatency(50);
    s.refresh(sel(0, 1), 0);
    await vi.advanceTimersByTimeAsync(150); // 수정 번호 0으로 묻는 중
    s.refresh(sel(0, 1), 1); // 같은 범위, 새 수정 번호
    await vi.advanceTimersByTimeAsync(50);
    expect(s.state).toBeNull();
    await vi.advanceTimersByTimeAsync(200);
    expect(s.state?.revision).toBe(1);
    expect(s.state?.chars.bold).toBe(true);
  });

  test('clearing the selection drops the value and any in-flight answer', async () => {
    const { s } = setup(50);
    s.refresh(sel(0, 1), 0);
    await vi.advanceTimersByTimeAsync(150);
    s.refresh(null, 0);
    await vi.advanceTimersByTimeAsync(200);
    expect(s.state).toBeNull();
    s.refresh(sel(0, 1), 0);
    await vi.advanceTimersByTimeAsync(250);
    expect(s.state).not.toBeNull();
    s.refresh(null, 0);
    expect(s.state).toBeNull();
  });

  test('a failed ask keeps the old value and allows a retry', async () => {
    const { fake, s } = setup();
    s.refresh(sel(0, 1), 0);
    await vi.advanceTimersByTimeAsync(150);
    const first = s.state;
    expect(first).not.toBeNull();
    const orig = fake.docFormat.bind(fake);
    let boom = true;
    fake.docFormat = async (...a) => {
      if (boom) throw new Error('x');
      return orig(...a);
    };
    s.refresh(sel(0, 2), 0);
    await vi.advanceTimersByTimeAsync(150);
    expect(s.state).toBe(first);
    boom = false;
    s.refresh(sel(0, 2), 0);
    await vi.advanceTimersByTimeAsync(150);
    expect(s.state).not.toBe(first);
  });

  test('고른 칸은 물을 때 읽어 모두의 값을 합치고, 읽지 못하면 앞 값을 버린다', async () => {
    const { fake, id, s } = setup();
    await fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 1), props: { bold: true } }]);
    const cells = { table: { section: 0, para: 1, cell: [], control: 0 }, range: { top: 0, left: 0, bottom: 0, right: 1 } };
    const spans = [{ from: pos(0, 0), to: pos(0, 1) }, { from: pos(1, 0), to: pos(1, 2) }];
    const read = vi.fn(async (): Promise<typeof spans | null> => spans);
    s.refresh(sel(0, 1), 1);
    await vi.advanceTimersByTimeAsync(150);
    expect(s.state?.chars.bold).toBe(true);
    for (let i = 0; i < 3; i++) s.refresh({ cells: { ...cells }, read }, 1);
    expect(read).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(150);
    expect([read.mock.calls.length, s.state?.chars.bold]).toEqual([1, null]);
    expect(s.state).toEqual(await s.now(spans));
    read.mockResolvedValueOnce(null);
    s.refresh({ cells, read }, 2);
    await vi.advanceTimersByTimeAsync(150);
    expect(s.state).toBeNull();
    s.refresh({ cells, read }, 2);
    await vi.advanceTimersByTimeAsync(150);
    expect(s.state?.chars.bold).toBeNull();
  });

  test('dispose stops timers and answers', async () => {
    const { fake, s } = setup();
    s.refresh(sel(0, 1), 0);
    s.dispose();
    await vi.advanceTimersByTimeAsync(500);
    expect(calls(fake, 'doc_format')).toHaveLength(0);
    expect(s.state).toBeNull();
    s.refresh(sel(0, 1), 0); // 닫힌 뒤는 아무 일도 없다
    await vi.advanceTimersByTimeAsync(500);
    expect(calls(fake, 'doc_format')).toHaveLength(0);
  });
});

describe('catalog', () => {
  test('asked only when needed, once per revision', async () => {
    const { fake, s } = setup();
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls(fake, 'doc_catalog')).toHaveLength(0);
    const a = await s.ensureCatalog(0);
    const b = await s.ensureCatalog(0);
    expect(a).toBe(b);
    expect(calls(fake, 'doc_catalog')).toHaveLength(1);
    expect(s.catalog).toBe(a);
  });

  test('concurrent callers share one ask', async () => {
    const { fake, s } = setup(20);
    const p1 = s.ensureCatalog(0);
    const p2 = s.ensureCatalog(0);
    await vi.advanceTimersByTimeAsync(20);
    expect(await p1).toBe(await p2);
    expect(calls(fake, 'doc_catalog')).toHaveLength(1);
  });

  test('a new revision asks again', async () => {
    const { fake, id, s } = setup();
    await s.ensureCatalog(0);
    await fake.docEdit(id, [{ kind: 'FormatChars', start: pos(0, 0), end: pos(0, 2), props: { color: '#ff0000' } }]);
    const c = await s.ensureCatalog(1);
    expect(calls(fake, 'doc_catalog')).toHaveLength(2);
    expect(c?.colors).toEqual(['#ff0000']);
    expect(s.catalog).toBe(c);
  });

  test('a failed ask gives null and keeps the old catalog', async () => {
    const { fake, s } = setup();
    const old = await s.ensureCatalog(0);
    fake.docCatalog = async () => {
      throw new Error('x');
    };
    expect(await s.ensureCatalog(1)).toBeNull();
    expect(s.catalog).toBe(old);
  });

  test('catalog cache is per doc', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const a = fake.addEditable('a.hwp', ['가나']);
    const b = fake.addFormatSample('b.hwp'); // 쓴 색 둘
    const sa = new FormatSession(fake, a.docId);
    const sb = new FormatSession(fake, b.docId);
    const ca = await sa.ensureCatalog(0);
    const cb = await sb.ensureCatalog(0);
    expect(ca?.docId).toBe(a.docId);
    expect(cb?.docId).toBe(b.docId);
    expect(ca?.colors).toEqual([]);
    expect(cb?.colors.length).toBeGreaterThan(0);
    // 한쪽을 다시 물어도 다른 쪽 값은 그대로다
    await sa.ensureCatalog(0);
    expect(sb.catalog).toBe(cb);
    expect(sa.catalog).toBe(ca);
  });
});

describe('say', () => {
  test('skipped notice, announce, both, neither', () => {
    const { s } = setup();
    expect(s.say({ skipped: 0 })).toBeNull();
    expect(s.say({ skipped: 2 })).toBe('잠긴 문단 2개는 그대로 두었습니다.');
    expect(s.say({ skipped: 0 }, '굵게 켬')).toBe('굵게 켬');
    expect(s.say({ skipped: 1 }, '굵게 켬')).toBe('굵게 켬. 잠긴 문단 1개는 그대로 두었습니다.');
    expect(s.say({ skipped: 1 }, '형광펜을 지웠습니다.')).toBe('형광펜을 지웠습니다. 잠긴 문단 1개는 그대로 두었습니다.');
  });
});
