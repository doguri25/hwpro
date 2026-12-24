// 최근 문서: 첫 화면의 줄, `/최근` 카드, 열기·빼기·끄기. 화면에는 이름과 번호만 온다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { FakeBackend } from '../backend.fake';
import { parseCommand } from '../chrome/commands';
import { RECENT_TEXT } from './recentText';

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
async function settle() {
  for (let i = 0; i < 20; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 2));
  }
  flushSync();
}

async function start(open = false, before: () => void = () => {}) {
  const { default: App } = await import('../../App.svelte');
  h.fake.recentMissing = [];
  h.fake.recentCheckWait = null;
  h.fake.recents = {
    enabled: true,
    hidden: 0,
    items: [
      { id: 2, name: '보고.hwpx', openedAt: Date.now() },
      { id: 1, name: '공문.hwp', openedAt: Date.now() - 86_400_000 },
    ],
  };
  before();
  if (open) h.fake.addEditable('열린.hwpx', ['글']);
  app = mount(App, { target: document.body });
  await settle();
}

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
  if (h.fake) h.fake.calls.length = 0;
  document.body.innerHTML = '';
});

const list = () => document.querySelector('[data-testid="recent-list"]');
const names = () => [...(list()?.querySelectorAll('.name') ?? [])].map((e) => e.textContent);
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.trim().startsWith(text))!;
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
async function command(text: string) {
  bar().focus();
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  await settle();
  bar().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  await settle();
}

test('명령 이름', () => {
  expect(parseCommand('/최근')).toEqual({ kind: 'recent', arg: '' });
});

test('첫 화면에 이름과 때를 보이고, 누르면 번호로 연다', async () => {
  await start();
  expect(names()).toEqual(['보고.hwpx', '공문.hwp']);
  expect(list()!.textContent).toContain('어제');
  list()!.querySelector<HTMLButtonElement>('button.item')!.click();
  await settle();
  expect(h.fake.calls.find((c) => c.name === 'recent_open')?.args).toEqual({ id: 2 });
  expect(list()).toBeNull();
  expect(document.body.textContent).toContain('보고.hwpx');
});

test('하나 빼기와 사라진 파일', async () => {
  await start();
  list()!.querySelector<HTMLButtonElement>('button.del')!.click();
  await settle();
  expect(names()).toEqual(['공문.hwp']);
  // 목록을 읽은 뒤 파일이 없어졌다.
  const item = list()!.querySelector<HTMLButtonElement>('button.item')!;
  h.fake.recents.items = [];
  item.click();
  await settle();
  expect(document.body.textContent).toContain(RECENT_TEXT.gone);
  expect(list()).toBeNull();
});

test('/최근 카드: 끄면 비고 다시 켤 수 있으며 Esc로 닫는다', async () => {
  await start(true);
  expect(list()).toBeNull();
  await command('/최근');
  const card = () => document.querySelector<HTMLElement>('[data-testid="recent-card"]');
  expect(names()).toEqual(['보고.hwpx', '공문.hwp']);
  button(RECENT_TEXT.turnOff).click();
  await settle();
  expect(card()!.textContent).toContain(RECENT_TEXT.off);
  expect(h.fake.recents.items).toEqual([]);
  button(RECENT_TEXT.turnOn).click();
  await settle();
  expect(card()!.textContent).toContain(RECENT_TEXT.empty);
  card()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
  await settle();
  expect(card()).toBeNull();
});

test('확인이 늦어도 목록은 바로 보이고, 끝나면 없는 것만 뺀다', async () => {
  let done!: () => void;
  await import('../../App.svelte');
  const wait = new Promise<void>((r) => (done = r));
  await start(false, () => {
    h.fake.recentCheckWait = wait;
    h.fake.recentMissing = [1];
  });
  expect(names()).toEqual(['보고.hwpx', '공문.hwp']);
  done();
  await settle();
  expect(names()).toEqual(['보고.hwpx']);
});

test('적어 둔 것이 모두 안 보이면 그렇게 말하고, 모두 빼기가 된다', async () => {
  await start(true, () => {
    h.fake.recents = { enabled: true, items: [], hidden: 2 };
  });
  await command('/최근');
  const card = () => document.querySelector<HTMLElement>('[data-testid="recent-card"]')!;
  expect(card().textContent).toContain(RECENT_TEXT.hidden(2));
  button(RECENT_TEXT.clear).click();
  await settle();
  expect(h.fake.calls.some((c) => c.name === 'recent_clear')).toBe(true);
  expect(card().textContent).toContain(RECENT_TEXT.empty);
});

test('/최근 카드: 목록을 기다리는 사이에도 Esc가 듣고, 그사이 종이로 간 초점을 빼앗지 않는다', async () => {
  await start(true);
  const card = () => document.querySelector<HTMLElement>('[data-testid="recent-card"]');
  let answer!: () => void;
  const late = (n: number) => {
    const wait = new Promise<void>((r) => (answer = r));
    const real = h.fake.recentList.bind(h.fake);
    for (let i = 0; i < n; i++) vi.spyOn(h.fake, 'recentList').mockImplementationOnce(() => wait.then(real));
  };
  late(1);
  await command('/최근');
  expect(card()!.contains(document.activeElement)).toBe(true);
  document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
  await settle();
  expect(card()).toBeNull();
  answer();
  await settle();
  expect(card()).toBeNull();

  late(1);
  await command('/최근');
  bar().focus();
  answer();
  await settle();
  expect(names()).toEqual(['보고.hwpx', '공문.hwp']);
  expect(document.activeElement).toBe(bar());
});

test('/최근 카드가 떠 있을 때 다시 부르면 목록을 새로 읽는다', async () => {
  await start(true);
  await command('/최근');
  h.fake.recents.items = [{ id: 3, name: '새로 연.hwpx', openedAt: Date.now() }, ...h.fake.recents.items];
  await command('/최근');
  expect(names()).toEqual(['새로 연.hwpx', '보고.hwpx', '공문.hwp']);
  expect(document.activeElement?.textContent).toContain('새로 연.hwpx');
});

test('/최근 카드: 읽는 사이에 옮겨 선 줄을 지킨다', async () => {
  await start(true);
  await command('/최근');
  (document.activeElement as HTMLElement).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
  await settle();
  let answer!: () => void;
  const wait = new Promise<void>((r) => (answer = r));
  const real = h.fake.recentList.bind(h.fake);
  vi.spyOn(h.fake, 'recentList').mockImplementationOnce(() => wait.then(real));
  await command('/최근');
  for (let i = 0; i < 2; i++) document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true }));
  expect(document.activeElement?.textContent).toContain('공문.hwp');
  answer();
  await settle();
  expect(document.activeElement?.textContent).toContain('공문.hwp');
});

test('/최근 카드에서 고른 파일을 열지 못하면 초점이 종이로 돌아온다. 그사이 막대를 눌렀으면 그대로 둔다', async () => {
  await start(true);
  const paper = () => document.querySelector<HTMLElement>('textarea.surface')!;
  await command('/최근');
  h.fake.recents.items = [];
  document.querySelector<HTMLElement>('[data-testid="recent-card"] button.item')!.click();
  await settle();
  expect(document.querySelector('[data-testid="recent-card"]')).toBeNull();
  expect(document.body.textContent).toContain(RECENT_TEXT.gone);
  expect(document.activeElement).toBe(paper());

  h.fake.recents.items = [{ id: 9, name: '끊긴.hwp', openedAt: Date.now() }];
  await command('/최근');
  let answer!: () => void;
  vi.spyOn(h.fake, 'recentOpen').mockImplementationOnce(() => new Promise((_, no) => (answer = () => no(new Error('끊김')))));
  document.querySelector<HTMLElement>('[data-testid="recent-card"] button.item')!.click();
  await settle();
  bar().focus();
  answer();
  await settle();
  expect(document.activeElement).toBe(bar());
});
