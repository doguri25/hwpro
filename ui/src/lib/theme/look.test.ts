import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { Look } from './look.svelte';

/** 시스템이 어두운 모드인지를 바꿀 수 있는 matchMedia 흉내. */
function fakeScheme(dark: boolean) {
  const listeners = new Set<() => void>();
  const mq = {
    matches: dark,
    addEventListener: (_: string, f: () => void) => listeners.add(f),
    removeEventListener: (_: string, f: () => void) => listeners.delete(f),
  };
  vi.stubGlobal('matchMedia', () => mq);
  return {
    set(next: boolean) {
      mq.matches = next;
      listeners.forEach((f) => f());
    },
  };
}
const theme = () => document.documentElement.dataset.theme;
const fx = () => document.documentElement.dataset.effects;

beforeEach(() => localStorage.clear());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('겉모습', () => {
  test('기본은 자동: 밝은 모드면 홀로그램, 어두운 모드면 오로라이고 바뀌면 따라간다', () => {
    const scheme = fakeScheme(false);
    const look = new Look();
    look.start(null, null);
    expect(look.theme).toBe('auto');
    expect(theme()).toBe('holo');
    expect(fx()).toBe('full');
    scheme.set(true);
    expect(theme()).toBe('aurora');
  });

  test('고른 것은 바로 바뀌고 다시 켜도 남으며, 고른 뒤에는 시스템을 따르지 않는다', () => {
    const scheme = fakeScheme(true);
    const look = new Look();
    look.start(null, null);
    look.setTheme('holo');
    look.setEffects('plain');
    expect(theme()).toBe('holo');
    expect(fx()).toBe('plain');
    scheme.set(true);
    expect(theme()).toBe('holo');
    const again = new Look();
    again.start(null, null);
    expect([again.theme, again.effects, theme(), fx()]).toEqual(['holo', 'plain', 'holo', 'plain']);
    again.setTheme('auto');
    expect(theme()).toBe('aurora');
  });

  test('주소·빌드로 준 값이 저장한 값보다 앞서고 저장한 것을 덮지 않는다', () => {
    const scheme = fakeScheme(false);
    new Look().setTheme('holo');
    const look = new Look();
    look.start('aurora', 'calm');
    expect([theme(), fx()]).toEqual(['aurora', 'calm']);
    scheme.set(false);
    expect(theme()).toBe('aurora');
    const again = new Look();
    again.start(null, null);
    expect(theme()).toBe('holo');
  });

  test('둘을 오가기는 지금 보이는 테마의 반대를 고른다', () => {
    fakeScheme(true);
    const look = new Look();
    look.start(null, null);
    expect(look.toggleTheme()).toBe('holo');
    expect(look.toggleTheme()).toBe('aurora');
    expect(look.theme).toBe('aurora');
  });

  test('localStorage를 못 쓰고 matchMedia가 없어도 켜진다', () => {
    vi.stubGlobal('matchMedia', undefined);
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('막힘');
    });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('막힘');
    });
    const look = new Look();
    look.start('이상한 값', null);
    expect(theme()).toBe('aurora');
    look.setTheme('holo');
    expect(theme()).toBe('holo');
  });
});
