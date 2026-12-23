import { describe, expect, test } from 'vitest';
import { filterItems, moveActive, placeList, LIST_PAD, MAX_ROWS, ROW_H, type CommandItem } from './commandList';

const mk = (name: string, extra: Partial<CommandItem> = {}): CommandItem => ({ id: name, name, ...extra });
const items = ['굵게', '가운데', '줄간격', '문단위', '글꼴', '색'].map((n) => mk(n));
const names = (xs: CommandItem[]) => xs.map((x) => x.name);

describe('filterItems', () => {
  test('filter prefix before contains', () => {
    expect(names(filterItems(items, '/가'))).toEqual(['가운데']);
    // 앞부분 맞춤(문단위)이 먼저, 포함(굵게의 '게'가 아니라 줄간격의 '간')이 다음
    expect(names(filterItems([mk('줄간격'), mk('간격'), mk('가운데')], '/간'))).toEqual(['간격', '줄간격']);
    // 앞부분 맞춤이 없고 포함만 있는 경우
    expect(names(filterItems(items, '간격'))).toEqual(['줄간격']);
    // 앞부분 → 포함 차례, 각각 원래 차례 유지
    const more = [mk('줄간격'), mk('간격'), mk('문단간격'), mk('간격넓게')];
    expect(names(filterItems(more, '간격'))).toEqual(['간격', '간격넓게', '줄간격', '문단간격']);
  });
  test('이름 그대로가 비슷한 이름보다 먼저다', () => {
    expect(names(filterItems([mk('각주지우기'), mk('각주')], '/각주'))).toEqual(['각주', '각주지우기']);
    expect(names(filterItems([mk('여백주기'), mk('용지', { alias: '여백' })], '여백'))).toEqual(['용지', '여백주기']);
    expect(names(filterItems([mk('각주지우기'), mk('각주')], '/각'))).toEqual(['각주지우기', '각주']);
  });
  test('empty query keeps all, no match is empty, slash and space ignored, no choseong', () => {
    expect(names(filterItems(items, ''))).toEqual(names(items));
    expect(names(filterItems(items, '/'))).toEqual(names(items));
    expect(names(filterItems(items, ' / 굵 '))).toEqual(['굵게']);
    expect(filterItems(items, '없는명령')).toEqual([]);
    expect(filterItems(items, 'ㄱ')).toEqual([]);
  });
  test('case-insensitive and does not mutate', () => {
    const a = [mk('Bold'), mk('Italic')];
    expect(names(filterItems(a, 'bO'))).toEqual(['Bold']);
    expect(filterItems(a, '')).not.toBe(a);
  });
});

describe('moveActive', () => {
  const list = [{}, { disabled: true }, {}, { disabled: true }];
  test('arrow wraps and skips disabled', () => {
    expect(moveActive(0, list, 'ArrowDown')).toBe(2);
    expect(moveActive(2, list, 'ArrowDown')).toBe(0);
    expect(moveActive(0, list, 'ArrowUp')).toBe(2);
    expect(moveActive(2, list, 'ArrowUp')).toBe(0);
    expect(moveActive(0, 3, 'ArrowUp')).toBe(2);
    expect(moveActive(2, 3, 'ArrowDown')).toBe(0);
  });
  test('start from none: down goes to first, up to last', () => {
    expect(moveActive(-1, 3, 'ArrowDown')).toBe(0);
    expect(moveActive(-1, 3, 'ArrowUp')).toBe(2);
    expect(moveActive(9, 3, 'ArrowDown')).toBe(0);
  });
  test('home/end skip disabled', () => {
    const l = [{ disabled: true }, {}, {}, { disabled: true }];
    expect(moveActive(2, l, 'Home')).toBe(1);
    expect(moveActive(1, l, 'End')).toBe(2);
  });
  test('no rows or all disabled gives -1; single row stays', () => {
    expect(moveActive(0, 0, 'ArrowDown')).toBe(-1);
    expect(moveActive(0, [], 'Home')).toBe(-1);
    expect(moveActive(0, [{ disabled: true }], 'ArrowDown')).toBe(-1);
    expect(moveActive(0, 1, 'ArrowDown')).toBe(0);
  });
});

describe('placeList', () => {
  const view = { left: 0, top: 0, width: 1000, height: 800 };
  const h = (rows: number) => rows * ROW_H + LIST_PAD * 2;
  test('places above bar, below when no room', () => {
    const bar = { left: 100, top: 700, width: 400, height: 48 };
    const up = placeList(bar, view, 4);
    expect(up.side).toBe('above');
    expect(up.height).toBe(h(4));
    expect(up.top).toBe(700 - 8 - h(4));
    expect(up.left).toBe(100);
    expect(up.width).toBe(400);
    // 막대가 위쪽에 붙어 있어 위에 자리가 없다 → 아래로 뒤집는다
    const top = placeList({ left: 100, top: 20, width: 400, height: 48 }, view, 4);
    expect(top.side).toBe('below');
    expect(top.top).toBe(20 + 48 + 8);
    expect(top.height).toBe(h(4));
  });
  test('exact fit above stays above; one px short flips', () => {
    const need = h(3) + 8;
    expect(placeList({ left: 0, top: need, width: 100, height: 40 }, view, 3).side).toBe('above');
    expect(placeList({ left: 0, top: need - 1, width: 100, height: 40 }, view, 3).side).toBe('below');
  });
  test('many rows cap at MAX_ROWS and scroll', () => {
    const p = placeList({ left: 0, top: 700, width: 400, height: 48 }, view, 30);
    expect(p.height).toBe(h(MAX_ROWS));
    expect(MAX_ROWS).toBe(8);
  });
  test('short window shrinks to the roomier side instead of overflowing', () => {
    const small = { left: 0, top: 0, width: 600, height: 300 };
    // 위 150, 아래 100(=300-200-... ) 정도: 막대 top 160 height 40
    const p = placeList({ left: 0, top: 160, width: 400, height: 40 }, small, 8);
    expect(p.side).toBe('above');
    expect(p.height).toBe(160 - 8);
    expect(p.top).toBe(160 - 8 - p.height);
    expect(p.top).toBeGreaterThanOrEqual(small.top);
    // 아래가 더 넓으면 아래
    const q = placeList({ left: 0, top: 40, width: 400, height: 40 }, small, 8);
    expect(q.side).toBe('below');
    expect(q.top + q.height).toBeLessThanOrEqual(small.top + small.height);
  });
  test('never shorter than one row when rows exist; zero rows is zero height', () => {
    const tiny = { left: 0, top: 0, width: 600, height: 80 };
    const p = placeList({ left: 0, top: 20, width: 400, height: 40 }, tiny, 5);
    expect(p.height).toBe(h(1));
    expect(placeList({ left: 0, top: 700, width: 400, height: 48 }, view, 0).height).toBe(0);
  });
  test('narrow window clamps width and left into view', () => {
    const narrow = { left: 10, top: 0, width: 300, height: 800 };
    const wide = placeList({ left: 5, top: 700, width: 900, height: 48 }, narrow, 3);
    expect(wide.width).toBe(300);
    expect(wide.left).toBe(10);
    const right = placeList({ left: 250, top: 700, width: 200, height: 48 }, narrow, 3);
    expect(right.left + right.width).toBeLessThanOrEqual(310);
    expect(right.left).toBeGreaterThanOrEqual(10);
  });
  test('view with offset origin', () => {
    const v = { left: 50, top: 100, width: 500, height: 400 };
    const p = placeList({ left: 60, top: 440, width: 300, height: 40 }, v, 2);
    expect(p.side).toBe('above');
    expect(p.top).toBeGreaterThanOrEqual(v.top);
  });
});
