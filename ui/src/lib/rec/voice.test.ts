import { describe, expect, test, vi } from 'vitest';
import { VOICE_KEEP, Voice } from './voice.svelte';
import { barHeight, levelAt } from './voiceLook';

describe('목소리 크기', () => {
  test('둘이 함께 물어도 100ms에 한 번만 묻고 같은 답을 받는다', async () => {
    let now = 0;
    const ask = vi.fn(async () => ({ level: 0.5 }));
    const v = new Voice(ask, () => now);
    expect(await Promise.all([v.read(), v.read()])).toEqual([0.5, 0.5]);
    now = 50;
    await v.read();
    expect(ask).toHaveBeenCalledTimes(1);
    now = 100;
    await v.read();
    expect(ask).toHaveBeenCalledTimes(2);
    expect(v.levels).toHaveLength(VOICE_KEEP);
    expect(v.levels.slice(0, 3)).toEqual([0.5, 0.5, 0]);
  });

  test('못 읽으면 0이고 다음에 다시 묻는다. 0~1을 벗어나지 않는다', async () => {
    let now = 0;
    const ask = vi.fn<() => Promise<{ level: number }>>().mockRejectedValueOnce(new Error('x')).mockResolvedValue({ level: 3 });
    const v = new Voice(ask, () => now);
    expect(await v.read()).toBe(0);
    now = 200;
    expect(await v.read()).toBe(1);
  });

  test('멈춘 모양은 흐르지 않고 지금 크기로 높이만 바뀐다', () => {
    const a = [0.2, 1, 1];
    expect(barHeight(a, 1, false)).toBe(1);
    expect(barHeight(a, 1, true)).toBeLessThanOrEqual(0.2);
    expect(barHeight([0.4, 0, 0], 2, true)).toBeCloseTo(barHeight([0.2, 0, 0], 2, true) * 2);
    expect(levelAt([0, 1], 0.5)).toBe(0.5);
    expect(levelAt([0, 1], 2)).toBe(1);
  });
});
