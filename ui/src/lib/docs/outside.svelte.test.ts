// 바깥에서 바뀐 파일: 창이 앞으로 올 때 알리고, 고친 것이 없으면 다시 불러온다. 있으면 사본 저장을 권한다.
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { FakeBackend } from '../backend.fake';
import { OUTSIDE_TEXT } from './outsideText';
import { COPY_TEXT } from '../chrome/copyText';
import { MEMO_TEXT } from '../memo/memoText';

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

// 앱을 처음 불러오는 시간은 첫 시험의 시간에 넣지 않는다.
beforeAll(() => import('../../App.svelte'), 300_000);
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
  h.fake.outsideMark = 1;
  h.fake.copyDialogName = null;
  h.fake.reloadRejects = null;
  vi.restoreAllMocks();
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

test('같은 바깥 내용은 한 번만 알리고, 단추 달린 다른 알림은 덮지 않는다', async () => {
  await start();
  h.fake.copyDialogName = '내 것.hwpx';
  h.fake.outside.set(id, 'edited');
  await front();
  note()!.querySelector('button')!.click();
  await settle();
  expect(note()!.textContent).toContain(COPY_TEXT.open);
  await front();
  expect(note()!.textContent).toContain(COPY_TEXT.open);
  // 또 바뀌어도 '사본 열기'가 사라진 뒤에 알린다.
  h.fake.outsideMark = 2;
  await front();
  expect(note()!.textContent).toContain(COPY_TEXT.open);
  note()!.querySelector('button')!.click();
  await settle();
  await front();
  expect(note()?.textContent ?? '').not.toContain(COPY_TEXT.open);
});

test('새 파일이 열리지 않으면 까닭을 말하고 다시 불러올 수 있다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  h.fake.reloadRejects = 'CORRUPT';
  await front();
  note()!.querySelector('button')!.click();
  await settle();
  expect(note()!.textContent).toContain('손상되었거나');
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.again);
  note()!.querySelector('button')!.click();
  await settle();
  expect(named('doc_reload')).toBe(2);
  expect(note()).toBeNull();
});

const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const paper = () => document.querySelector<HTMLTextAreaElement>('textarea')!;
const line = () => document.querySelector('p.note[role="status"]')?.textContent?.trim() ?? '';
async function command(text: string, enter = true) {
  bar().focus();
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  await settle();
  if (enter) bar().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  await settle();
}
const listed = () => [...document.querySelectorAll('[role="option"]')].map((o) => o.textContent ?? '').join('\n');
const type = async (data: string) => {
  paper().dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }));
  await settle();
};
/** 다시 읽기의 답을 붙든다. */
function holdReload() {
  let open = () => {};
  const gate = new Promise<void>((r) => (open = r));
  const real = h.fake.docReload.bind(h.fake);
  vi.spyOn(h.fake, 'docReload').mockImplementation(async (d) => {
    await gate;
    return real(d);
  });
  return async () => {
    open();
    await settle();
  };
}

test('글 알림이 밀어낸 것은 알린 것이 아니다: 그 글이 사라진 뒤나 다음 초점에 다시 뜬다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  await command('/없는명령');
  expect(note()).toBeNull();
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.changed);
});

test('단추나 Esc로 닫은 것은 다시 뜨지 않고, 명령으로는 그 뒤에도 불러온다', async () => {
  await start();
  await command('/바뀐', false);
  expect(listed()).not.toContain(OUTSIDE_TEXT.reload);
  await command('', false);
  h.fake.outside.set(id, 'changed');
  await front();
  note()!.querySelector('button')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
  await settle();
  await front();
  expect(note()).toBeNull();
  await command('/바뀐', false);
  expect(listed()).toContain(OUTSIDE_TEXT.reload);
  await command(`/${OUTSIDE_TEXT.reload}`);
  expect(named('doc_reload')).toBe(1);
  await command('/바뀐', false);
  expect(listed()).not.toContain(OUTSIDE_TEXT.reload);
});

test('묻지 않은 메모 알림은 단추 달린 알림을 지우지 않는다', async () => {
  await start();
  h.fake.copyDialogName = '사본.hwpx';
  h.fake.outside.set(id, 'edited');
  await front();
  note()!.querySelector('button')!.click();
  await settle();
  const other = h.fake.addEditable('메모.hwpx', ['글']);
  h.fake.setMemos(other.docId, [{ author: '', text: '메모', quote: '', start: null, end: null, page: null }]);
  h.fake.emitDocsAdded([other]);
  await settle();
  expect(named('doc_memos')).toBeGreaterThan(1);
  expect(note()!.textContent).toContain(COPY_TEXT.open);
  expect(line()).not.toContain(MEMO_TEXT.opened(1));
});

test('불러오는 동안에는 알리고 글을 받지 않는다. 열리지 않으면 다시 고칠 수 있다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  h.fake.reloadRejects = 'CORRUPT';
  const done = holdReload();
  await front();
  note()!.querySelector('button')!.click();
  await settle();
  expect(line()).toBe(OUTSIDE_TEXT.loading);
  expect(paper().readOnly).toBe(true);
  await type('가');
  expect(named('doc_edit')).toBe(0);
  await done();
  expect(line()).not.toBe(OUTSIDE_TEXT.loading);
  expect(paper().readOnly).toBe(false);
  await type('나');
  expect(named('doc_edit')).toBeGreaterThan(0);
});

test('불러오는 사이 탭을 닫으면 아무 말도 하지 않는다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  const done = holdReload();
  await front();
  note()!.querySelector('button')!.click();
  await settle();
  document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'w', code: 'KeyW', ctrlKey: true, bubbles: true, cancelable: true }));
  await settle();
  await done();
  expect(document.body.textContent).not.toContain('이미 닫힌');
  expect(note()).toBeNull();
});

test('조합하던 글은 버리지 않고 확정해 먼저 보낸 뒤에 다시 읽는다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  paper().focus();
  paper().dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
  paper().value = '하';
  paper().dispatchEvent(new CompositionEvent('compositionupdate', { data: '하', bubbles: true }));
  paper().dispatchEvent(new InputEvent('input', { inputType: 'insertCompositionText', data: '하', isComposing: true, bubbles: true }));
  await settle();
  note()!.querySelector('button')!.click();
  await settle();
  const order = h.fake.calls.filter((c) => c.name === 'doc_edit' || c.name === 'doc_reload').map((c) => c.name);
  expect(order).toEqual(['doc_edit', 'doc_reload']);
  expect(JSON.stringify(h.fake.calls.find((c) => c.name === 'doc_edit')!.args)).toContain('하');
});
