// 탭 옆의 '열기' 단추: 파일 창이 닫히면 누르기 전처럼 종이에서 바로 칠 수 있다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { FakeBackend } from '../backend.fake';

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
async function settle(ms: number) {
  for (let i = 0; i < ms; i += 20) {
    await tick();
    await vi.advanceTimersByTimeAsync(20);
  }
  flushSync();
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('ResizeObserver', class {
    observe() {}
    unobserve() {}
    disconnect() {}
  });
});
afterEach(async () => {
  if (app) await unmount(app);
  app = null;
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  for (const d of await (h.fake?.docList() ?? [])) await h.fake.docClose(d.docId);
  document.body.innerHTML = '';
});

const paper = () => document.querySelector<HTMLTextAreaElement>('.scroller:not(.hidden) textarea');
const open = () => document.querySelector<HTMLButtonElement>('button[aria-label="문서 열기"]')!;

// 맥의 웹뷰는 누른 단추에 초점을 주지 않아 초점이 사라지고, 우분투의 웹뷰는 단추에 준다.
for (const keeps of [true, false]) {
  for (const [what, ms] of [['고르지 않고 닫음', null], ['바로 열림', 0], ['여는 데 오래 걸림', 400]] as const) {
    test(`${keeps ? '우분투' : '맥'}: ${what}`, { timeout: 60_000 }, async () => {
      const { default: App } = await import('../../App.svelte');
      h.fake.addEditable('보고.hwpx', ['글']);
      app = mount(App, { target: document.body });
      await settle(200);
      const first = paper()!;
      first.focus();
      let asked = 0;
      vi.spyOn(h.fake, 'openDialog').mockImplementation(async () => {
        asked++;
        await new Promise((r) => setTimeout(r, 50));
        if (ms === null) return [];
        const made = h.fake.addEditable('둘째.hwpx', ['둘']);
        (h.fake as unknown as { find(id: string): { doc: { openMs: number } } }).find(made.docId).doc.openMs = ms;
        return (await h.fake.docList()).filter((d) => d.docId === made.docId);
      });
      if (keeps) open().focus();
      else first.blur();
      open().click();
      open().click(); // 창이 떠 있는 동안 또 눌러도 하나다
      await settle(1500);
      expect(asked).toBe(1);
      expect(document.querySelectorAll('[role=tab]')).toHaveLength(ms === null ? 1 : 2);
      expect(document.activeElement === paper()).toBe(true);
      expect(paper() === first).toBe(ms === null);
    });
  }
}
