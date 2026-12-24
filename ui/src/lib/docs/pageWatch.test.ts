import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { PageWatch, type WatchedTab } from './pageWatch';

const tab = (over: Partial<WatchedTab> = {}): WatchedTab => ({
  docId: 'd1',
  format: 'hwpx',
  newDoc: null,
  pages: { length: 2 },
  ...over,
});

describe('쪽 수가 달라지면 알리기', () => {
  let said: string[] = [];
  let watch: PageWatch;
  beforeEach(() => {
    vi.useFakeTimers();
    said = [];
    watch = new PageWatch((m) => said.push(m), 1000);
  });
  afterEach(() => vi.useRealTimers());

  const note = (count: number, t = tab()) => watch.note(t, count);
  const rest = () => vi.advanceTimersByTime(1000);

  test('멎고 잠시 뒤의 값으로 한 번만 알린다', () => {
    note(3);
    vi.advanceTimersByTime(900);
    note(2);
    vi.advanceTimersByTime(900);
    note(3);
    expect(said).toEqual([]);
    rest();
    expect(said).toEqual(['2쪽이던 문서가 3쪽이 됐습니다.']);
    note(3);
    rest();
    expect(said).toHaveLength(1);
  });

  test('처음 쪽 수로 돌아오면 알리지 않고 다시 셀 수 있다', () => {
    note(3);
    rest();
    note(2);
    rest();
    note(3);
    rest();
    expect(said).toEqual(['2쪽이던 문서가 3쪽이 됐습니다.', '2쪽이던 문서가 3쪽이 됐습니다.']);
  });

  test('새로 만든 문서와 마크다운은 알리지 않는다', () => {
    note(3, tab({ newDoc: {} }));
    rest();
    note(3, tab({ format: 'md' }));
    rest();
    expect(said).toEqual([]);
  });

  test('다시 열어 처음 쪽 수가 바뀌면 새로 센다', () => {
    note(3);
    rest();
    note(4, tab({ pages: { length: 3 } }));
    rest();
    expect(said.at(-1)).toBe('3쪽이던 문서가 4쪽이 됐습니다.');
  });

  test('보이지 않게 된 문서의 것은 버린다', () => {
    const hidden = new PageWatch((m) => said.push(m), 1000, () => false);
    hidden.note(tab(), 3);
    rest();
    expect(said).toEqual([]);
  });

  test('어느 문서의 것인지 함께 주고, 처음 쪽 수로 돌아오면 앞의 말을 거두게 한다', () => {
    const log: string[] = [];
    const w = new PageWatch((m, id) => log.push(`${id} ${m}`), 1000, undefined, (id) => log.push(`${id} 거둠`));
    w.note(tab(), 3);
    rest();
    w.note(tab(), 2);
    rest();
    expect(log).toEqual(['d1 2쪽이던 문서가 3쪽이 됐습니다.', 'd1 거둠']);
  });

  test('다시 연 문서의 남은 말은 하지 않고 새로 센다', () => {
    note(3);
    watch.forget('d1');
    rest();
    expect(said).toEqual([]);
    note(3);
    rest();
    expect(said).toHaveLength(1);
  });
});
