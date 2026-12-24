// 바깥에서 바뀐 파일: 창이 앞으로 올 때 알리고, 고친 것이 없으면 다시 불러온다. 있으면 사본 저장을 권한다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { FakeBackend } from '../backend.fake';
import { OUTSIDE_TEXT } from './outsideText';

vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: () => Promise.resolve(null) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: () => Promise.resolve(() => {}) }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onDragDropEvent: () => Promise.resolve(() => {}) }) }));

const h = vi.hoisted(() => ({ fake: null as unknown as FakeBackend }));
vi.mock('../backend', async (original) => {
  const real = await original<typeof import('../backend')>();
  const { FakeBackend } = await import('../backend.fake');
  h.fake = new FakeBackend();
  return { ...real, backend: h.fake };
});

let app: Record<string, unknown> | null = null;
let id = '';
async function settle() {
  for (let i = 0; i < 20; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 2));
  }
  flushSync();
}
async function start() {
  const { default: App } = await import('../../App.svelte');
  id = h.fake.addEditable('보고.hwpx', ['글']).docId;
  app = mount(App, { target: document.body });
  await settle();
}
const note = () => document.querySelector<HTMLElement>('[data-testid="action-note"]');
const named = (n: string) => h.fake.calls.filter((c) => c.name === n).length;
const front = async () => {
  window.dispatchEvent(new Event('focus'));
  await settle();
};

beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class {
    observe() {}
    unobserve() {}
    disconnect() {}
  });
});
afterEach(async () => {
  if (app) await unmount(app);
  app = null;
  vi.unstubAllGlobals();
  for (const d of await (h.fake?.docList() ?? [])) await h.fake.docClose(d.docId);
  h.fake.calls.length = 0;
  h.fake.outside.clear();
  document.body.innerHTML = '';
});

test('바뀐 것이 없으면 말이 없다', async () => {
  await start();
  await front();
  expect(named('doc_outside')).toBeGreaterThan(0);
  expect(note()).toBeNull();
});

test('고친 것이 없으면 불러오기를 권하고, 누르면 다시 읽는다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.changed);
  expect(named('doc_reload')).toBe(0);
  note()!.querySelector('button')!.click();
  await settle();
  expect(named('doc_reload')).toBe(1);
});

test('저장하지 않은 고침이 있으면 불러오지 않고 사본 저장을 권한다', async () => {
  await start();
  h.fake.outside.set(id, 'edited');
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.edited);
  note()!.querySelector('button')!.click();
  await settle();
  expect(named('doc_reload')).toBe(0);
  expect(named('save_copy_dialog')).toBe(1);
});
