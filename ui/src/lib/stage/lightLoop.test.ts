import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { fixedLight, LightLoop, type LoopDeps } from './lightLoop';
import type { LightGL } from './lightGL';
import type { Uniforms } from './lightState';

/** 손으로 돌리는 화면 갱신과 그린 값을 모으는 가짜 그림판. */
function setup(over: Partial<LoopDeps> = {}) {
  let now = 0;
  let cb: ((t: number) => void) | null = null;
  const frames: Uniforms[] = [];
  const gl: LightGL = { resize: vi.fn(), scene: vi.fn(), draw: (u) => frames.push(u), blank: vi.fn(async () => false), dispose: vi.fn() };
  const onlower = vi.fn();
  const loop = new LightLoop({
    gl, theme: 'aurora', level: 'full', now: () => now, onlower,
    raf: (f) => ((cb = f), 1),
    caf: () => (cb = null),
    ...over,
  });
  return {
    loop, gl, frames, onlower,
    get waiting() { return cb !== null; },
    /** `ms` 동안 `step`ms마다 갱신한다. */
    async run(ms: number, step = 16) {
      for (const end = now + ms; now < end; ) {
        now += step;
        const f = cb;
        cb = null;
        f?.(now);
        await Promise.resolve();
      }
    },
  };
}

describe('고리', () => {
  test('첫 장을 곧바로 그리고 이어서 움직인다', async () => {
    const s = setup();
    s.loop.resize(1440, 900, 1);
    expect(s.frames).toHaveLength(1);
    await s.run(1000);
    expect(s.frames.length).toBeGreaterThan(55);
    expect(s.frames.at(-1)!.uL[0]).not.toBe(s.frames[0].uL[0]);
  });

  test('첫 장만 살핀다. 비어 있으면 알리고, 그 사이에 버린 고리면 알리지 않는다', async () => {
    const onblank = vi.fn();
    const s = setup({ onblank });
    s.loop.resize(1440, 900, 1);
    await s.run(1000);
    s.loop.resize(1200, 800, 1);
    s.loop.setTheme('holo');
    expect(s.gl.blank).toHaveBeenCalledTimes(1);
    expect(onblank).not.toHaveBeenCalled();

    for (const gone of [false, true]) {
      const bad = setup({ onblank });
      vi.mocked(bad.gl.blank).mockResolvedValue(true);
      bad.loop.resize(1440, 900, 1);
      if (gone) bad.loop.dispose();
      await bad.run(100);
      expect(onblank, gone ? '버린 고리' : '빈 그림').toHaveBeenCalledTimes(1);
    }
  });

  test('가려지면 멈추고, 돌아오면 건너뛰지 않고 그 자리에서 잇는다', async () => {
    const s = setup();
    s.loop.resize(1440, 900, 1);
    await s.run(3000);
    const [n, x] = [s.frames.length, s.frames.at(-1)!.uL[0]];
    s.loop.setHidden(true);
    expect(s.waiting).toBe(false);
    await s.run(20_000);
    expect(s.frames).toHaveLength(n);
    s.loop.setHidden(false);
    await s.run(32);
    expect(Math.abs(s.frames.at(-1)!.uL[0] - x)).toBeLessThan(1);
  });

  test('움직임 줄이기면 한 장만 남기고, 신호도 움직이지 않는다', async () => {
    const s = setup();
    s.loop.resize(1440, 900, 1);
    s.loop.setReduced(true);
    const n = s.frames.length;
    s.loop.saved(210, 46);
    s.loop.busy(true);
    await s.run(3000);
    expect(s.frames).toHaveLength(n);
    expect(s.waiting).toBe(false);
    // 다시 그려도(크기 바꿈) 신호는 들어가지 않는다.
    s.loop.resize(1200, 800, 1);
    expect(s.frames.at(-1)!.uFocus[2]).toBe(0);
  });

  test('신호가 켜진 채 멈추게 되면 신호를 뺀 장을 남긴다', async () => {
    const s = setup();
    s.loop.resize(1440, 900, 1);
    s.loop.busy(true);
    await s.run(1000);
    expect(s.frames.at(-1)!.uFocus[2]).toBe(1);
    s.loop.setReduced(true);
    expect(s.frames.at(-1)!.uFocus[2]).toBe(0);
    // 다시 움직이면 아직 처리 중이니 모인 빛이 돌아온다.
    s.loop.setReduced(false);
    await s.run(32);
    expect(s.frames.at(-1)!.uFocus[2]).toBe(1);
  });

  test('느리면 스스로 낮추고 알린다. 멈춘 뒤에도 크기가 바뀌면 한 장을 다시 그린다', async () => {
    const s = setup();
    s.loop.resize(1440, 900, 1);
    // 그린 장의 다음 갱신만 40ms 걸리는 기계.
    let n = 0;
    for (let i = 0; i < 600; i++) {
      const drew = s.frames.length !== n;
      n = s.frames.length;
      await s.run(1, drew ? 40 : 16);
    }
    expect(s.onlower.mock.calls.map((c) => c[0])).toEqual(['calm', 'still']);
    expect(s.waiting).toBe(false);
    const drawn = s.frames.length;
    s.loop.resize(1200, 800, 1);
    expect(s.frames).toHaveLength(drawn + 1);
  });

  test('못 박은 시각이면 한 장뿐이고 늘 같다', async () => {
    const fixed = fixedLight('?light=10,busy,rec:0.8,save:0.4');
    const [a, b] = [setup({ fixed }), setup({ fixed })];
    a.loop.resize(1440, 900, 1);
    await b.run(500);
    b.loop.resize(1440, 900, 1);
    await a.run(1000);
    expect(a.frames).toHaveLength(1);
    expect(a.frames[0]).toEqual(b.frames[0]);
    expect(a.frames[0].uFocus[2]).toBe(1);
    expect(a.frames[0].uVoice[1]).toBe(0.8);
    expect(a.frames[0].uPulse[3]).toBeGreaterThan(0);
  });
});

describe('목소리 크기 묻기', () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  test('녹음 중에만 초당 10번 묻고 부드럽게 잇는다', async () => {
    const askVoice = vi.fn(async () => 0.9);
    const s = setup({ askVoice });
    s.loop.resize(1440, 900, 1);
    await s.run(1000);
    expect(askVoice).not.toHaveBeenCalled();
    s.loop.recording(true);
    await s.run(1000);
    expect(askVoice.mock.calls.length).toBeGreaterThanOrEqual(8);
    expect(askVoice.mock.calls.length).toBeLessThanOrEqual(10);
    expect(s.frames.at(-1)!.uVoice[1]).toBeCloseTo(0.9, 1);
    const n = askVoice.mock.calls.length;
    s.loop.recording(false);
    await s.run(3000);
    expect(askVoice).toHaveBeenCalledTimes(n);
    expect(s.frames.at(-1)!.uVoice[1]).toBe(0);
  });

  test('앞 물음이 끝나기 전에는 또 묻지 않고, 실패하면 0으로 본다. 가려지면 묻지 않는다', async () => {
    let done: (v: number) => void = () => {};
    const askVoice = vi.fn(() => new Promise<number>((r) => (done = r)));
    const s = setup({ askVoice });
    s.loop.resize(1440, 900, 1);
    s.loop.recording(true);
    await s.run(2000);
    expect(askVoice).toHaveBeenCalledTimes(1);
    askVoice.mockImplementation(() => Promise.reject(new Error('끊김')));
    done(0.5);
    await s.run(3000);
    expect(askVoice.mock.calls.length).toBeGreaterThan(5);
    expect(s.frames.at(-1)!.uVoice[1]).toBeLessThan(0.01);
    const n = askVoice.mock.calls.length;
    s.loop.setHidden(true);
    await s.run(1000);
    expect(askVoice).toHaveBeenCalledTimes(n);
  });
});

test('주소 인자: 없으면 null, 모르는 조각은 버리고 값은 0~1로 가둔다', () => {
  expect(fixedLight('')).toBeNull();
  expect(fixedLight('?theme=holo')).toBeNull();
  expect(fixedLight('?light=')).toEqual({ t: 0 });
  expect(fixedLight('?light=abc,x,rec:7,save:-1')).toEqual({ t: 0, rec: 1, save: 0 });
});
