// 저장 창에서 고른 이름이 NAME_TAKEN으로 거절되면 핵심부 글이 그대로 화면의 알림 줄에 보인다(닫기 카드의 "이름 정하기"로 본다.
// 저장 카드의 "다른 곳에 저장"도 App의 같은 `onerr`를 지난다). 앱(Tauri)에서만 저장 창이 있으므로 그 길을 흉내 내고, 백엔드는 가짜로 바꿔 화면 전체를 띄운다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { FakeBackend } from '../backend.fake';

const h = vi.hoisted(() => ({ fake: null as unknown as FakeBackend }));

vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: async () => undefined }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onDragDropEvent: async () => () => {} }) }));
vi.mock('../backend', async (original) => {
  const real = await original<typeof import('../backend')>();
  const { FakeBackend } = await import('../backend.fake');
  h.fake = new FakeBackend();
  return { ...real, backend: h.fake };
});

const TAKEN = '그 이름의 파일이 이미 있습니다. 다른 이름을 적거나, 덮어쓰려면 확장자까지 적어 주세요.';

let app: Record<string, unknown> | null = null;

async function settle(): Promise<void> {
  for (let i = 0; i < 12; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
}
const button = (name: RegExp) =>
  [...document.querySelectorAll('button')].find((b) => name.test(b.getAttribute('aria-label') ?? b.textContent ?? ''));
const note = () => document.querySelector('p.note[role="status"]')?.textContent?.trim();

beforeEach(async () => {
  // jsdom에 없는 것(쪽 보기가 쓴다).
  vi.stubGlobal('ResizeObserver', class {
    observe() {}
    unobserve() {}
    disconnect() {}
  });
  const { default: App } = await import('../../App.svelte');
  app = mount(App, { target: document.body });
  await settle();
});
afterEach(async () => {
  if (app) await unmount(app);
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

test('save_as_name_taken_message_is_shown', async () => {
  // 이름 없는 문서를 고친 뒤 닫으면 카드가 묻는다.
  button(/새 문서/)!.click();
  await settle();
  const id = (await h.fake.docList())[0].docId;
  await h.fake.docEdit(id, [{ kind: 'InsertText', at: { section: 0, para: 0, offset: 0, cell: [] }, text: '가' }]);
  await settle();
  button(/닫기$/)!.click();
  await settle();
  h.fake.saveAsRejects.push('NAME_TAKEN');
  button(/이름 정하기/)!.click();
  await settle();
  expect(note()).toBe(TAKEN);
  expect(button(/이름 정하기/), '카드는 남아 다시 고를 수 있다').toBeDefined();
  expect(await h.fake.docList()).toHaveLength(1);
});
