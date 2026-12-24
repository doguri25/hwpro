// 기본 앱 알약·설정 구역과 "이 컴퓨터에 두는 것"의 초점, 다시 읽기, 다시 뜨지 않기.
import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount, type Component } from 'svelte';
import type { AppBackend, WipePlan } from '../backend';
import type { DefaultsStatus } from '../protocol';
import DefaultAskPill from '../defaults/DefaultAskPill.svelte';
import { DefaultsSession } from '../defaults/defaultsSession.svelte';
import { DEFAULTS_TEXT as T } from '../defaults/defaultsText';
import DefaultsSection from './DefaultsSection.svelte';
import StorageSection from './StorageSection.svelte';
import KeySection from './KeySection.svelte';
import WipeSection from './WipeSection.svelte';
import { ModelState } from './modelState.svelte';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  vi.useRealTimers();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 8; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

function put(component: Component<any>, props: Record<string, unknown>) {
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(component, { target, props });
  cleanup.push(() => void unmount(comp));
  return target;
}

const q = (el: Element, id: string) => el.querySelector<HTMLElement>(`[data-testid="${id}"]`);
const st = (over: Partial<DefaultsStatus> = {}): DefaultsStatus => ({ supported: true, isDefault: false, canUndo: false, ask: true, manual: false, ...over });

function fake(first: DefaultsStatus) {
  const world = { now: first };
  const api = {
    defaultsStatus: vi.fn(async () => world.now),
    defaultsAsked: vi.fn(async () => (world.now = { ...world.now, ask: false })),
    defaultsSet: vi.fn(async () => (world.now = st({ isDefault: true, canUndo: true, ask: false }))),
    defaultsUnset: vi.fn(async () => (world.now = st({ ask: false }))),
  };
  return { world, api, session: new DefaultsSession(api as unknown as AppBackend) };
}

async function shownPill(first = st()) {
  vi.useFakeTimers();
  const f = fake(first);
  const onfocusreturn = vi.fn();
  const target = put(DefaultAskPill, { session: f.session, blocked: () => false, quiet: () => 60_000, say: () => {}, onfocusreturn });
  await vi.advanceTimersByTimeAsync(1000);
  await settle();
  return { ...f, target, onfocusreturn };
}

async function click(el: HTMLElement | null): Promise<void> {
  el!.focus();
  el!.click();
  await settle();
}

describe('기본 앱', () => {
  test('우리로 떨어지기만 한 상태(isDefault 아님, 뺄 것 있음)에도 알약이 뜨고 설정에 두 단추가 있다', async () => {
    const t = await shownPill(st({ canUndo: true }));
    expect(q(t.target, 'default-pill')).not.toBeNull();
    const section = put(DefaultsSection, { session: t.session });
    await settle();
    expect(q(section, 'default-set')).not.toBeNull();
    expect(q(section, 'default-unset')).not.toBeNull();
  });

  test('설정에서 켰다가 빼도 알약은 다시 뜨지 않는다', async () => {
    const t = await shownPill();
    const section = put(DefaultsSection, { session: t.session });
    await settle();
    await click(q(section, 'default-set'));
    expect(q(t.target, 'default-pill')).toBeNull();
    await click(q(section, 'default-unset'));
    expect(q(t.target, 'default-pill')).toBeNull();
  });

  test('알약의 단추를 글쇠로 누르면 초점을 돌려준다', async () => {
    const t = await shownPill();
    await click(q(t.target, 'default-yes'));
    expect(t.onfocusreturn).toHaveBeenCalledTimes(1);
  });

  test('설정의 단추가 사라져도 초점은 구역에 남고, 상태 줄은 알림이다', async () => {
    const f = fake(st({ ask: false }));
    const section = put(DefaultsSection, { session: f.session });
    await settle();
    for (const id of ['default-set', 'default-unset']) {
      await click(q(section, id));
      expect(q(section, 'defaults-section')!.contains(document.activeElement), id).toBe(true);
    }
    expect(q(section, 'defaults-state')!.getAttribute('role')).toBe('status');
  });

  test('창으로 돌아오면 다시 읽고 낡은 안내를 거둔다', async () => {
    const f = fake(st({ isDefault: true, canUndo: true, ask: false }));
    f.api.defaultsUnset.mockImplementation(async () => (f.world.now = st({ isDefault: true, canUndo: true, ask: false, manual: true })));
    const section = put(DefaultsSection, { session: f.session });
    await settle();
    await click(q(section, 'default-unset'));
    expect(section.textContent).toContain(T.manual);
    window.dispatchEvent(new Event('focus'));
    await settle();
    expect(section.textContent).toContain(T.manual);
    f.world.now = st({ ask: false });
    window.dispatchEvent(new Event('focus'));
    await settle();
    expect(section.textContent).toContain(T.notDefault);
    expect(section.textContent).not.toContain(T.manual);
  });

  test('늦게 온 옛 답은 방금 바꾼 상태를 덮지 않는다', async () => {
    const f = fake(st({ ask: false }));
    await f.session.load();
    let late!: (s: DefaultsStatus) => void;
    f.api.defaultsStatus.mockImplementationOnce(() => new Promise((r) => (late = r)));
    const loading = f.session.load();
    await f.session.set();
    late(st({ ask: false }));
    await loading;
    expect(f.session.status!.isDefault).toBe(true);
  });

  test('확인 중과 확인하지 못함을 말한다', async () => {
    const f = fake(st());
    f.api.defaultsStatus.mockImplementation(() => new Promise(() => {}));
    const waiting = put(DefaultsSection, { session: f.session });
    await settle();
    expect(waiting.textContent).toContain(T.loading);
    const g = fake(st());
    g.api.defaultsStatus.mockImplementation(async () => {
      throw new Error('x');
    });
    const failed = put(DefaultsSection, { session: g.session });
    await settle();
    expect(failed.textContent).toContain(T.loadFailed);
  });
});

const plan = (keys: number, models: number): WipePlan => ({
  items: (['history', 'untitled', 'recordings', 'models', 'cache', 'logs', 'settings', 'keys'] as const).map((kind) => ({
    kind,
    count: kind === 'keys' ? keys : kind === 'models' ? models : kind === 'settings' ? 1 : 0,
    bytes: kind === 'models' ? models * 100 : 0,
  })),
  untitledDocs: 0,
  blocked: false,
  reason: null,
});

const kinds = (el: Element, list: string) => [...el.querySelectorAll(`[data-testid="${list}"] li`)].map((li) => li.getAttribute('data-kind'));

function computer() {
  const world = { keys: 1, models: 1 };
  const api = {
    wipePlan: vi.fn(async () => plan(world.keys, world.models)),
    secretStatus: vi.fn(async () => ({ saved: world.keys === 1, available: true })),
    secretDelete: vi.fn(async () => void (world.keys = 0)),
    modelDelete: vi.fn(async () => {
      world.models = 0;
      return { available: true, present: false, downloading: false, received: 0, bytes: 100, error: null };
    }),
    dataOpen: vi.fn(),
    wipeRun: vi.fn(),
  };
  return { world, api, backend: api as unknown as AppBackend };
}

describe('지운 것이 목록에 바로 보인다', () => {
  test('API 키를 지우면 두 목록에서 빠진다', async () => {
    const c = computer();
    const key = put(KeySection, { backend: c.backend });
    const storage = put(StorageSection, { backend: c.backend });
    const wipe = put(WipeSection, { backend: c.backend });
    await settle();
    expect(kinds(storage, 'storage-items')).toContain('keys');
    [...key.querySelectorAll('button')].find((b) => b.textContent!.includes('지우기'))!.click();
    await settle();
    expect(kinds(storage, 'storage-items')).not.toContain('keys');
    expect(kinds(wipe, 'wipe-items')).not.toContain('keys');
  });

  test('모델을 지워도 모두 제거의 확인 줄은 그대로다', async () => {
    const c = computer();
    const wipe = put(WipeSection, { backend: c.backend });
    await settle();
    q(wipe, 'wipe-start')!.click();
    await settle();
    expect(q(wipe, 'wipe-confirm')).not.toBeNull();
    await new ModelState(c.backend, 1).remove();
    await settle();
    expect(kinds(wipe, 'wipe-items')).not.toContain('models');
    expect(q(wipe, 'wipe-confirm')).not.toBeNull();
    expect(c.api.wipeRun).not.toHaveBeenCalled();
  });
});
