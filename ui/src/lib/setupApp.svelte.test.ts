// 앱 전체에서만 보이는 것: 첫 화면의 초점, 설정을 연 채 문서를 닫으면 풀리는 "모두 제거".
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { FakeBackend } from './backend.fake';

const h = vi.hoisted(() => ({ fake: null as unknown as FakeBackend }));
vi.mock('./backend', async (original) => {
  const real = await original<typeof import('./backend')>();
  const backend = new Proxy({}, {
    get: (_t, k) => {
      const v = (h.fake as unknown as Record<PropertyKey, unknown>)[k];
      return typeof v === 'function' ? v.bind(h.fake) : v;
    },
  });
  return { ...real, backend };
});

let app: Record<string, unknown> | null = null;
async function settle() {
  for (let i = 0; i < 20; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 2));
  }
  flushSync();
}
async function start() {
  const { default: App } = await import('../App.svelte');
  app = mount(App, { target: document.body });
  await settle();
}
const q = <T extends HTMLElement = HTMLElement>(sel: string) => document.querySelector<T>(sel);

beforeAll(() => import('../App.svelte'), 300_000);
beforeEach(async () => {
  const { FakeBackend } = await import('./backend.fake');
  h.fake = new FakeBackend();
  vi.stubGlobal('ResizeObserver', class {
    observe() {}
    unobserve() {}
    disconnect() {}
  });
});
afterEach(async () => {
  if (app) await unmount(app);
  app = null;
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

test('첫 화면에서 물음의 단추를 누르면 초점이 첫 화면의 단추로 간다', { timeout: 30_000 }, async () => {
  const { defaultsSession } = await import('./defaults/defaultsSession.svelte');
  for (const id of ['default-yes', 'close']) {
    h.fake.defaults = { supported: true, isDefault: false, canUndo: false, ask: true, opens: [], manual: [] };
    defaultsSession.status = null;
    defaultsSession.answered = false;
    await start();
    await vi.waitFor(() => expect(q('[data-testid="default-pill"]')).not.toBeNull(), { timeout: 10_000, interval: 100 });
    const button = id === 'close' ? q('[data-testid="default-pill"] .close')! : q(`[data-testid="${id}"]`)!;
    button.focus();
    button.click();
    await settle();
    expect(document.activeElement?.tagName, id).toBe('BUTTON');
    expect(document.activeElement?.textContent, id).toBe('문서 열기');
    await unmount(app!);
    app = null;
    document.body.innerHTML = '';
  }
});

test('설정을 연 채 막던 문서를 닫으면 "모두 제거"가 풀린다', { timeout: 30_000 }, async () => {
  await start();
  q<HTMLButtonElement>('button.new')!.click();
  await settle();
  const bar = q<HTMLInputElement>('input[aria-label="입력 막대"]')!;
  bar.focus();
  bar.value = '/모두제거';
  bar.dispatchEvent(new Event('input', { bubbles: true }));
  await settle();
  bar.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  await settle();
  expect(q('[data-testid="wipe-blocked"]')).not.toBeNull();
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'w', code: 'KeyW', ctrlKey: true, bubbles: true, cancelable: true }));
  await settle();
  expect(h.fake.calls.some((c) => c.name === 'doc_close')).toBe(true);
  expect(q('[data-testid="wipe-blocked"]')).toBeNull();
  expect(q<HTMLButtonElement>('[data-testid="wipe-start"]')!.disabled).toBe(false);
});
