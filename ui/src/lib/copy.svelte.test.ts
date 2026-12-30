// 사본으로 저장: 글쇠·`/사본`·저장 카드, 알림의 `사본 열기`. 원본 탭은 그대로다.
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { keyAction } from './keys';
import { parseCommand } from './chrome/commands';
import { COPY_TEXT } from './chrome/copyText';

vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: () => Promise.resolve(null) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: () => Promise.resolve(() => {}) }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onDragDropEvent: () => Promise.resolve(() => {}) }) }));

const h = vi.hoisted(() => ({ fake: null as unknown as import('./backend.fake').FakeBackend }));
vi.mock('./backend', async (original) => {
  const real = await original<typeof import('./backend')>();
  const { FakeBackend } = await import('./backend.fake');
  h.fake = new FakeBackend();
  return { ...real, backend: h.fake };
});

let comp: Record<string, unknown> | null = null;
const host = () => document.body;

async function settle() {
  for (let i = 0; i < 20; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 2));
  }
  flushSync();
}

async function start() {
  const { default: App } = await import('../App.svelte');
  h.fake.addEditable('보고.hwpx', ['첫 문단', '둘째 문단']);
  comp = mount(App, { target: document.body });
  await settle();
}

// 앱을 처음 불러오는 시간은 첫 시험의 시간에 넣지 않는다.
beforeAll(() => import('../App.svelte'), 300_000);
beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class {
    observe() {}
    unobserve() {}
    disconnect() {}
  });
});
afterEach(async () => {
  if (comp) await unmount(comp);
  comp = null;
  vi.unstubAllGlobals();
  for (const d of await (h.fake?.docList() ?? [])) await h.fake.docClose(d.docId);
  if (h.fake) h.fake.calls.length = 0;
  if (h.fake) h.fake.copyDialogName = null;
  document.body.innerHTML = '';
});

const press = (init: KeyboardEventInit) => document.body.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }));
const named = (n: string) => h.fake.calls.filter((c) => c.name === n).length;
const note = () => document.querySelector<HTMLElement>('[data-testid="action-note"]');

test('글쇠와 명령 이름', () => {
  const k = { key: 'S', code: 'KeyS', ctrlKey: true, metaKey: false, shiftKey: true, isComposing: false };
  expect(keyAction(k, false)).toBe('copy');
  expect(keyAction({ ...k, key: 'ㄴ' }, false)).toBe('copy');
  expect(keyAction({ ...k, shiftKey: false, key: 's' }, false)).toBe('save');
  expect(parseCommand('/사본')).toEqual({ kind: 'copy' });
  expect(parseCommand('/사본 x').kind).toBe('unknown');
});

test('Ctrl+Shift+S: 사본을 저장하고 원본 탭에 남으며, 사본 열기를 누르면 새 탭이 열린다', async () => {
  await start();
  h.fake.copyDialogName = '보고 (사본).hwpx';
  press({ key: 'S', code: 'KeyS', ctrlKey: true, shiftKey: true });
  await settle();
  expect(named('save_copy_dialog')).toBe(1);
  expect(named('save_as_dialog')).toBe(0);
  expect(note()?.textContent).toContain(COPY_TEXT.saved('보고 (사본).hwpx'));
  expect(named('doc_open_copy')).toBe(0);
  expect(document.querySelector('[role="tablist"]')!.textContent).not.toContain('보고 (사본).hwpx');
  note()!.querySelector('button')!.click();
  await settle();
  expect(named('doc_open_copy')).toBe(1);
  expect(host().textContent).toContain('보고 (사본).hwpx');
});

test('마크다운 사본에 함께 두지 못한 그림이 있으면 그 수를 말한다', async () => {
  await start();
  h.fake.copyDialogName = '보고 (사본).md';
  h.fake.copyPicturesLeft = 2;
  press({ key: 'S', code: 'KeyS', ctrlKey: true, shiftKey: true });
  await settle();
  h.fake.copyPicturesLeft = 0;
  expect(note()?.textContent).toContain(COPY_TEXT.saved('보고 (사본).md') + ' 그림 2개는 함께 두지 못했습니다.');
});

test('대화 상자를 취소하면 알림이 없고, 이름이 겹치면 까닭을 말한다', async () => {
  await start();
  press({ key: 'S', code: 'KeyS', ctrlKey: true, shiftKey: true });
  await settle();
  expect(named('save_copy_dialog')).toBe(1);
  expect(note()).toBeNull();
  h.fake.saveCopyRejects = ['NAME_TAKEN'];
  press({ key: 'S', code: 'KeyS', ctrlKey: true, shiftKey: true });
  await settle();
  expect(host().textContent).toContain(COPY_TEXT.nameTaken);
});

test('저장 카드의 `사본으로 저장`', async () => {
  await start();
  h.fake.copyDialogName = '보고 (사본).hwpx';
  [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === '저장됨')!.click();
  await settle();
  [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === COPY_TEXT.button)!.click();
  await settle();
  expect(named('save_copy_dialog')).toBe(1);
  expect(note()?.textContent).toContain(COPY_TEXT.saved('보고 (사본).hwpx'));
});

test('쓰는 사이 다른 탭으로 옮기면 문서 이름을 붙이고, 실제 사본 이름을 말한다', async () => {
  await start();
  h.fake.emitDocsAdded([h.fake.addEditable('다른.hwpx', ['글'])]);
  await settle();
  const tab = (name: string) => [...document.querySelectorAll<HTMLElement>('[role="tab"]')].find((t) => t.textContent?.includes(name))!;
  tab('보고.hwpx').click();
  await settle();
  let done!: () => void;
  const wait = new Promise<void>((r) => (done = r));
  const real = h.fake.saveCopyDialog.bind(h.fake);
  h.fake.saveCopyDialog = async (id) => {
    await wait;
    return real(id);
  };
  h.fake.copyDialogName = '옛.hwp.hwpx';
  press({ key: 'S', code: 'KeyS', ctrlKey: true, shiftKey: true });
  await settle();
  tab('다른.hwpx').click();
  await settle();
  done();
  await settle();
  expect(note()!.textContent).toContain('보고.hwpx: ' + COPY_TEXT.saved('옛.hwp.hwpx', false));
  h.fake.saveCopyDialog = real;
});
