import { flushSync, mount, tick, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import type { LightGL } from './lightGL';

// 이 시험 환경(jsdom)에는 WebGL이 없다. 있는 경우는 가짜 그림판으로 본다.
const made = vi.hoisted(() => ({ gl: null as LightGL | null }));
vi.mock('./lightGL', async (orig) => ({ ...(await orig<typeof import('./lightGL')>()), createLightGL: () => made.gl }));
const { default: Stage } = await import('./Stage.svelte');

const fakeGL = () => ({ resize: vi.fn(), scene: vi.fn(), draw: vi.fn(), blank: vi.fn(async () => false), dispose: vi.fn() }) satisfies LightGL;
const root = document.documentElement;
let app: Record<string, unknown> | null = null;
const show = (props: Record<string, unknown> = {}) => {
  app = mount(Stage, { target: document.body, props: { glyphs: [{ text: '공문', size: 100 }], ...props } });
  flushSync();
  return document.querySelector<HTMLElement>('.stage')!;
};

beforeEach(() => {
  root.dataset.theme = 'aurora';
  root.dataset.effects = 'full';
  made.gl = null;
});
afterEach(() => {
  if (app) void unmount(app);
  app = null;
  document.body.innerHTML = '';
});

describe('물러서기', () => {
  test('배터리로 켜서 느려 멈춘 빛도, 전원을 꽂고 이미 골라진 "전체"를 다시 고르면 되살아난다', async () => {
    // 그린 장은 45ms, 그리지 않은 갱신은 16ms가 걸리는 느린 그림판.
    let cb: FrameRequestCallback | null = null;
    vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => ((cb = f), 1));
    vi.stubGlobal('cancelAnimationFrame', () => (cb = null));
    try {
      const gl = (made.gl = fakeGL());
      let power = 'battery';
      const el = show({ askPower: async () => power });
      await vi.waitFor(() => expect(el.dataset.light).toBe('calm'));
      for (let now = 1000, drew = false; cb && now < 10_000; now += drew ? 45 : 16) {
        const before = gl.draw.mock.calls.length;
        const f: FrameRequestCallback = cb;
        cb = null;
        f(now);
        drew = gl.draw.mock.calls.length > before;
      }
      flushSync();
      expect(el.dataset.light).toBe('still');
      power = 'mains';
      document.dispatchEvent(new Event('visibilitychange'));
      await new Promise((r) => setTimeout(r));
      flushSync();
      expect(el.dataset.light, '전원만으로는 되살리지 않는다').toBe('still');
      root.dataset.effects = 'full'; // look.setEffects('full')이 하는 일: 같은 값을 다시 적는다
      await vi.waitFor(() => expect(el.dataset.light).toBe('full'));
      expect(cb, '다시 돈다').not.toBeNull();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  test('WebGL2가 없으면 멈춘 CSS 그림', () => {
    const el = show();
    expect(el.dataset.light).toBe('css');
    expect(el.querySelectorAll('.lights, .ray, .ribbon')).toHaveLength(5);
    expect(el.querySelector('.gl')!.classList.contains('on')).toBe(false);
    expect(el.querySelector('.glyph')!.textContent).toBe('공문');
  });

  test('캔버스가 되면 CSS 그림을 빼고, 컨텍스트를 잃으면 되돌리고, 돌아오면 다시 캔버스', () => {
    const gl = (made.gl = fakeGL());
    const el = show();
    expect(el.dataset.light).toBe('full');
    expect(gl.draw).toHaveBeenCalled();
    expect(el.querySelector('.lights, .ray')).toBeNull();
    expect(el.querySelector('.glyph')).not.toBeNull();
    const canvas = el.querySelector('canvas')!;
    const lost = new Event('webglcontextlost', { cancelable: true });
    canvas.dispatchEvent(lost);
    flushSync();
    expect(lost.defaultPrevented, '막지 않으면 되돌아오지 않는다').toBe(true);
    expect(el.dataset.light).toBe('css');
    expect(el.querySelector('.lights')).not.toBeNull();
    canvas.dispatchEvent(new Event('webglcontextrestored'));
    flushSync();
    expect(el.dataset.light).toBe('full');
    expect(el.querySelector('.lights')).toBeNull();
  });

  test('캔버스가 켜졌는데 그린 것이 비어 있으면 CSS 그림으로 물러선다', async () => {
    const gl = (made.gl = fakeGL());
    gl.blank.mockResolvedValue(true);
    const el = show();
    expect(gl.draw).toHaveBeenCalled();
    await vi.waitFor(() => expect(el.dataset.light).toBe('css'));
    expect(gl.dispose).toHaveBeenCalled();
    expect(el.querySelectorAll('.lights, .ray, .ribbon')).toHaveLength(5);
    expect(el.querySelector('.gl')!.classList.contains('on')).toBe(false);
  });

  // 맥 26의 가상 기계는 WebGL을 바르게 그리고도 화면에 합치지 않는다. 화면 안에서는 알 길이 없어 밑그림을 깔아 둔다.
  test('맥에서는 캔버스가 켜져도 그 밑에 CSS 그림을 남긴다', () => {
    const platform = vi.spyOn(navigator, 'platform', 'get').mockReturnValue('MacIntel');
    made.gl = fakeGL();
    const el = show();
    platform.mockRestore();
    expect(el.dataset.light).toBe('full');
    expect(el.querySelectorAll('.lights, .ray, .ribbon')).toHaveLength(5);
    const canvas = el.querySelector('canvas')!;
    const after = (sel: string) => canvas.compareDocumentPosition(el.querySelector(sel)!) & Node.DOCUMENT_POSITION_FOLLOWING;
    expect(after('.lights'), '밑그림은 캔버스 앞(아래)').toBe(0);
    expect(after('.ray'), '빛줄기도').toBe(0);
    expect(after('.glyph'), '큰 글자는 캔버스 뒤(위)').not.toBe(0);
  });

  test('정지(plain)면 캔버스를 만들지 않고, 단계를 바꾸면 따라간다', async () => {
    root.dataset.effects = 'plain';
    const gl = (made.gl = fakeGL());
    const el = show();
    expect(el.querySelector('canvas')).toBeNull();
    expect(el.dataset.light).toBe('off');
    root.dataset.effects = 'calm';
    await tick();
    flushSync();
    expect(el.dataset.light).toBe('calm');
    root.dataset.theme = 'holo';
    await tick();
    expect(gl.scene).toHaveBeenCalledTimes(2);
    root.dataset.effects = 'plain';
    await tick();
    flushSync();
    expect(el.querySelector('canvas')).toBeNull();
    expect(gl.dispose).toHaveBeenCalled();
  });

  test('배터리면 잔잔으로 낮추고, 창이 다시 보일 때 전원이면 돌아온다', async () => {
    made.gl = fakeGL();
    let power = 'battery';
    const askPower = vi.fn(async () => power);
    const el = show({ askPower });
    await vi.waitFor(() => expect(el.dataset.light).toBe('calm'));
    expect(root.dataset.effects, '고른 단계는 그대로다').toBe('full');
    power = 'mains';
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.waitFor(() => expect(el.dataset.light).toBe('full'));
    expect(askPower).toHaveBeenCalledTimes(2);
  });
});
