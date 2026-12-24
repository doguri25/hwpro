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

async function command(text: string) {
  const bar = q<HTMLInputElement>('input[aria-label="입력 막대"]')!;
  bar.focus();
  bar.value = text;
  bar.dispatchEvent(new Event('input', { bubbles: true }));
  await settle();
  bar.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  await settle();
}

test('설정에서 빼면 앞서 켤 때의 알림을 거둔다', { timeout: 30_000 }, async () => {
  const { defaultsSession } = await import('./defaults/defaultsSession.svelte');
  const { DEFAULTS_TEXT: T } = await import('./defaults/defaultsText');
  h.fake.defaults = { supported: true, isDefault: false, canUndo: false, ask: true, opens: [], manual: [] };
  defaultsSession.status = null;
  defaultsSession.answered = false;
  h.fake.addEditable('보고.hwpx', ['글']);
  await start();
  await vi.waitFor(() => expect(q('[data-testid="default-pill"]')).not.toBeNull(), { timeout: 10_000, interval: 100 });
  q('[data-testid="default-yes"]')!.click();
  await settle();
  await command('/설정');
  expect(document.body.textContent).toContain(T.done);
  q('[data-testid="default-unset"]')!.click();
  await settle();
  expect(document.body.textContent).not.toContain(T.done);
});

test('모두 제거 뒤 앱이 남으면 닫힌 문서의 탭을 치우고 목록을 다시 읽는다', { timeout: 30_000 }, async () => {
  const { WIPE_TEXT } = await import('./settings/wipeText');
  h.fake.addEditable('보고.hwpx', ['글']);
  h.fake.wipeRun = async () => {
    for (const d of await h.fake.docList()) await h.fake.docClose(d.docId);
    return { removedBytes: 1, keysRemoved: false, leftover: 0 };
  };
  await start();
  await command('/모두제거');
  q<HTMLButtonElement>('[data-testid="wipe-start"]')!.click();
  await settle();
  expect(q('[data-testid="wipe-confirm"]')!.textContent).toContain(WIPE_TEXT.confirmDocs);
  const before = h.fake.calls.length;
  [...document.querySelectorAll<HTMLButtonElement>('[data-testid="wipe-confirm"] button')].find((b) => b.textContent!.includes('Enter'))!.click();
  await settle();
  expect(document.querySelectorAll('[role="tab"]')).toHaveLength(0);
  expect(q('button.open')).not.toBeNull();
  const after = h.fake.calls.slice(before).map((c) => c.name);
  expect(after).toEqual(expect.arrayContaining(['recent_list', 'rec_list']));
  expect(q('[data-testid="settings-island"]')!.contains(document.activeElement)).toBe(true);
});
