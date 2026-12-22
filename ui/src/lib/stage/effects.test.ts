import { describe, expect, test } from 'vitest';
import { Pace, TYPING_MS } from './effects';

/** `gap`ms마다 화면이 갱신되는 `ms` 동안을 흘린다. 그린 장의 다음 갱신은 `cost`만큼 걸린다. */
function run(p: Pace, from: number, ms: number, cost = 16.7, gap = 16.7): { now: number; drawn: number } {
  let now = from;
  let drawn = 0;
  while (now < from + ms) {
    const d = p.tick(now);
    if (d) drawn++;
    now += d ? cost : gap;
  }
  return { now, drawn };
}

describe('단계 판단', () => {
  test('제때 그리면 전체를 지킨다(60Hz, 50Hz 화면 모두)', () => {
    for (const hz of [60, 50]) {
      const p = new Pace('full');
      const r = run(p, 0, 30_000, 1000 / hz, 1000 / hz);
      expect(p.level).toBe('full');
      expect(r.drawn).toBeGreaterThan(29 * hz);
    }
  });

  test('2초 평균이 20ms를 넘으면 잔잔으로, 잔잔에서도 넘으면 한 장 남기고 멈춘다', () => {
    const p = new Pace('full');
    let r = run(p, 0, 2500, 34);
    expect(p.level, '켠 뒤 1초는 세지 않고 2초를 채운다').toBe('full');
    r = run(p, r.now, 1500, 34);
    expect(p.level).toBe('calm');
    r = run(p, r.now, 4000, 34);
    expect(p.level).toBe('still');
    expect(run(p, r.now, 5000).drawn).toBe(0);
  });

  test('잔잔에서 빨라지면 잔잔에 머문다(스스로 올리지 않는다)', () => {
    const p = new Pace('full');
    let now = 0;
    while (p.level === 'full') now = run(p, now, 30, 34).now;
    run(p, now, 60_000);
    expect(p.level).toBe('calm');
  });

  test('화면 갱신 자체가 초당 30번이면 빛 탓이 아니니 멈추지 않는다', () => {
    const p = new Pace('calm');
    const r = run(p, 0, 60_000, 33.4, 33.4);
    expect(p.level).toBe('calm');
    expect(r.drawn).toBeGreaterThan(1500);
  });

  test('한 번 크게 멈칫한 것으로는 낮추지 않는다', () => {
    const p = new Pace('full');
    const r = run(p, 0, 5000);
    p.tick(r.now + 1500);
    run(p, r.now + 1517, 5000);
    expect(p.level).toBe('full');
  });

  test('잔잔은 초당 30장, 글을 적는 동안은 저마다 절반', () => {
    const count = (level: 'full' | 'calm', typing: boolean) => {
      const p = new Pace(level);
      let now = 0;
      let drawn = 0;
      for (; now < 2000; now += 1000 / 60) {
        if (typing) p.typed(now);
        if (p.tick(now)) drawn++;
      }
      return drawn / 2;
    };
    expect(count('full', false)).toBeCloseTo(60, -0.5);
    expect(count('full', true)).toBeCloseTo(30, -0.5);
    expect(count('calm', false)).toBeCloseTo(30, -0.5);
    expect(count('calm', true)).toBeCloseTo(15, -0.5);
  });

  test('마지막 글쇠 0.5초 뒤에는 제 장수로 돌아온다', () => {
    const p = new Pace('full');
    p.tick(0);
    p.typed(0);
    expect([p.tick(16), p.tick(33), p.tick(50)]).toEqual([false, true, false]);
    expect([p.tick(TYPING_MS + 1), p.tick(TYPING_MS + 17), p.tick(TYPING_MS + 34)]).toEqual([true, true, true]);
  });

  test('글을 적는 동안의 느림은 세지 않는다', () => {
    const p = new Pace('full');
    for (let now = 0; now < 20_000; now += 40) {
      p.typed(now);
      p.tick(now);
    }
    expect(p.level).toBe('full');
  });

  test('쉬었다(가려짐) 돌아오면 쉰 시간을 세지 않고 새로 잰다', () => {
    const p = new Pace('full');
    const r = run(p, 0, 2800, 34);
    expect(p.level).toBe('full');
    p.rest();
    run(p, r.now + 60_000, 2500, 34);
    expect(p.level).toBe('full');
  });

  test('사용자가 다시 고르면 그 단계에서 새로 시작한다', () => {
    const p = new Pace('still');
    expect(p.tick(0)).toBe(false);
    p.setLevel('full');
    expect(p.tick(16)).toBe(true);
  });
});
