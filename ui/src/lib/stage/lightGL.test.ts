import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { createLightGL, evenColor } from './lightGL';

const row = (...px: number[][]) => new Uint8Array(px.flatMap((p) => [...p, 255]));

test('한 줄이 한 색이면 빈 그림이다(알갱이 한 단계는 봐준다). 어느 한 색이라도 뚜렷이 다르면 빛이 있다', () => {
  expect(evenColor(row([7, 11, 26], [7, 11, 26], [8, 11, 25]))).toBe(true);
  expect(evenColor(row([0, 0, 0], [0, 0, 0]))).toBe(true);
  expect(evenColor(row([7, 11, 26], [7, 11, 26], [105, 48, 212]))).toBe(false);
  expect(evenColor(row([254, 178, 220], [254, 178, 180]))).toBe(false);
});

describe('그린 뒤 살피기', () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  /** 세 번째 물음에 그리기가 끝나고, 정해 둔 색의 줄이 읽히는 가짜 컨텍스트. */
  function canvasOf(px: number[], lost = false) {
    let asked = 0;
    const calls = {
      readPixels: vi.fn(),
      getBufferSubData: vi.fn((...a: unknown[]) => (a[2] as Uint8Array).set(px)),
    };
    const gl = new Proxy({
      ...calls, TIMEOUT_EXPIRED: 1, isContextLost: () => lost, clientWaitSync: () => (++asked < 3 ? 1 : 0),
      getProgramParameter: () => true, createShader: () => ({}), createProgram: () => ({}), fenceSync: () => ({}),
    } as Record<string, unknown>, { get: (t, k: string) => t[k] ?? (() => null) });
    return { ...calls, canvas: { width: 300, height: 150, getContext: () => gl } as unknown as HTMLCanvasElement };
  }

  test('가운데 한 줄을 버퍼로 옮기고, 그리기가 끝난 뒤에 읽는다', async () => {
    const { canvas, readPixels, getBufferSubData } = canvasOf([10, 10, 10, 255, 10, 10, 10, 255, 200, 10, 10, 255, 200, 10, 10, 255]);
    const g = createLightGL(canvas)!;
    g.resize(8, 8, 1);
    const blank = g.blank();
    expect(readPixels.mock.calls[0].slice(0, 4)).toEqual([0, 2, 4, 1]);
    expect(readPixels.mock.calls[0][6], '받는 배열이 아니라 버퍼의 자리').toBe(0);
    await vi.advanceTimersByTimeAsync(120);
    expect(getBufferSubData, '아직 그리는 중').not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(50);
    expect(await blank).toBe(false);
  });

  test('한 색뿐이면 빈 그림이다. 컨텍스트를 잃은 것은 여기서 판단하지 않는다', async () => {
    for (const lost of [false, true]) {
      const g = createLightGL(canvasOf([], lost).canvas)!;
      g.resize(1440, 900, 1);
      const blank = g.blank();
      await vi.advanceTimersByTimeAsync(500);
      expect(await blank).toBe(!lost);
    }
  });
});
