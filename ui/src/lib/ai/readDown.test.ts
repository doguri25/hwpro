import { expect, test } from 'vitest';
import { ReadDown } from './readDown';

test('한 화면에 다 들면 처음부터 다 본 것이다', () => {
  const r = new ReadDown();
  expect([r.done, r.see(0, 200, 200), r.done]).toEqual([false, true, true]);
  // 짧은 글도 그렇다.
  const s = new ReadDown();
  s.see(0, 200, 120);
  expect(s.done).toBe(true);
});

test('이어서 내려 본 데까지만 본 것이다. 아래 가장자리의 흐린 곳은 아직이다', () => {
  const r = new ReadDown();
  r.see(0, 200, 1000);
  expect([r.low < 200, r.low > 100, r.done]).toEqual([true, true, false]);
  const first = r.low;
  // 되돌아 올라와도 본 것은 그대로고, 새로 보인 것은 없다.
  expect([r.see(100, 200, 1000), r.see(0, 200, 1000)]).toEqual([true, false]);
  expect(r.low).toBeGreaterThan(first);
  // 건너뛰어 끝으로 가면 그 사이는 보지 않은 것이다. 본 것으로 치지 않고, 갈 곳은 위다.
  const low = r.low;
  expect([r.see(800, 200, 1000), r.low, r.done]).toEqual([false, low, false]);
  expect(r.next(800, 200)).toBeLessThanOrEqual(low);
  // 한 화면씩 내리면 빈틈없이 이어지고 끝난다.
  let top = r.next(800, 200);
  for (let i = 0; i < 20 && !r.done; i++) {
    r.see(top, 200, 1000);
    top = Math.min(800, r.next(top, 200));
  }
  expect(r.done).toBe(true);
});

test('크기가 바뀌면 다 본 문단까지로 물러나 다시 잰다. 다 보았으면 그대로다', () => {
  const r = new ReadDown();
  r.see(0, 200, 1000);
  r.fit(60);
  expect([r.low, r.done]).toEqual([60, false]);
  r.see(0, 1200, 1000);
  expect(r.done).toBe(true);
  r.fit(60);
  expect(r.done).toBe(true);
  // 새 카드면 처음부터다.
  r.reset();
  expect([r.low, r.done]).toEqual([0, false]);
});
