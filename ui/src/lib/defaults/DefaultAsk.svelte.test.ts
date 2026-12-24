import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { BackendError, type AppBackend } from '../backend';
import type { DefaultsStatus } from '../protocol';
import DefaultAskPill from './DefaultAskPill.svelte';
import DefaultsSection from '../settings/DefaultsSection.svelte';
import { DefaultsSession } from './defaultsSession.svelte';
import { DEFAULTS_TEXT as T } from './defaultsText';

let cleanup: (() => void)[] = [];
beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  vi.useRealTimers();
});

async function pass(ms = 0): Promise<void> {
  await vi.advanceTimersByTimeAsync(ms);
  for (let i = 0; i < 4; i++) await tick();
  flushSync();
}

const st = (over: Partial<DefaultsStatus> = {}): DefaultsStatus => ({ supported: true, isDefault: false, canUndo: false, ask: true, opens: [], manual: [], ...over });
const refuse = () => Promise.reject(new BackendError({ code: 'WRITE_FAILED', message: '쓰지 못했습니다.' }));

function fake(first: DefaultsStatus) {
  let now = first;
  const api = {
    defaultsStatus: vi.fn(async () => now),
    defaultsAsked: vi.fn(async () => (now = { ...now, ask: false })),
    defaultsSet: vi.fn(async () => (now = st({ isDefault: true, canUndo: true, ask: false }))),
    defaultsUnset: vi.fn(async () => (now = st({ ask: false }))),
  };
  return { api, session: new DefaultsSession(api as unknown as AppBackend) };
}

function pill(first = st()) {
  const world = { blocked: false, quiet: 60_000 };
  const { api, session } = fake(first);
  const say = vi.fn<(m: string) => void>();
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(DefaultAskPill, { target, props: { session, blocked: () => world.blocked, quiet: () => world.quiet, say } });
  cleanup.push(() => void unmount(comp));
  const el = () => target.querySelector('[data-testid="default-pill"]');
  const press = async (sel: string) => {
    target.querySelector<HTMLButtonElement>(sel)!.click();
    await pass();
  };
  return { world, api, say, el, press, target };
}

describe('기본 앱으로 쓸지 묻는 알약', () => {
  test('조용할 때 한 번 보이고, 보인 것을 적으며, 아무것도 바꾸지 않는다', async () => {
    const t = pill();
    await pass(1000);
    expect(t.el()?.textContent).toContain(T.question);
    expect(t.el()?.textContent).toContain(T.yes);
    expect(t.api.defaultsAsked).toHaveBeenCalledTimes(1);
    await pass(10_000);
    expect(t.api.defaultsAsked).toHaveBeenCalledTimes(1);
    expect(t.api.defaultsSet).not.toHaveBeenCalled();
  });

  test('타자 치는 중이거나 녹음·다른 알림이 있으면 기다린다', async () => {
    const t = pill();
    t.world.quiet = 200;
    await pass(5000);
    expect(t.el()).toBeNull();
    t.world.quiet = 60_000;
    t.world.blocked = true;
    await pass(5000);
    expect(t.el()).toBeNull();
    expect(t.api.defaultsAsked).not.toHaveBeenCalled();
    t.world.blocked = false;
    await pass(1000);
    expect(t.el()).not.toBeNull();
  });

  test('물을 것이 없으면 보이지 않는다', async () => {
    for (const first of [st({ ask: false }), st({ supported: false, ask: false }), st({ isDefault: true, ask: false })]) {
      const t = pill(first);
      await pass(10_000);
      expect(t.el()).toBeNull();
      expect(t.api.defaultsAsked).not.toHaveBeenCalled();
    }
  });

  test('닫으면 다시 뜨지 않는다', async () => {
    const t = pill();
    await pass(1000);
    await t.press(`[aria-label="${T.dismiss}"]`);
    await pass(10_000);
    expect(t.el()).toBeNull();
    expect(t.api.defaultsSet).not.toHaveBeenCalled();
  });

  test('그렇게 하기를 누르면 바꾸고 알린다', async () => {
    const t = pill();
    await pass(1000);
    await t.press('[data-testid="default-yes"]');
    expect(t.api.defaultsSet).toHaveBeenCalledTimes(1);
    expect(t.say).toHaveBeenCalledWith(T.done);
    expect(t.el()).toBeNull();
  });

  test('바꾸지 못하면 알린다', async () => {
    const t = pill();
    t.api.defaultsSet.mockImplementation(refuse);
    await pass(1000);
    await t.press('[data-testid="default-yes"]');
    expect(t.say).toHaveBeenCalledWith(T.setFailed);
    expect(t.el()).toBeNull();
  });
});

async function section(first: DefaultsStatus) {
  const { api, session } = fake(first);
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(DefaultsSection, { target, props: { session } });
  cleanup.push(() => void unmount(comp));
  await pass();
  const button = (id: string) => target.querySelector<HTMLButtonElement>(`[data-testid="${id}"]`);
  const press = async (id: string) => {
    button(id)!.click();
    await pass();
  };
  return { api, target, button, press, text: () => target.textContent ?? '' };
}

describe('설정의 기본 앱', () => {
  test('지금 상태를 보이고 켜고 뺀다', async () => {
    const t = await section(st({ ask: false }));
    expect(t.text()).toContain(T.notDefault);
    expect(t.button('default-unset')).toBeNull();
    await t.press('default-set');
    expect(t.text()).toContain(T.isDefault);
    expect(t.button('default-set')).toBeNull();
    await t.press('default-unset');
    expect(t.api.defaultsUnset).toHaveBeenCalledTimes(1);
    expect(t.text()).toContain(T.notDefault);
  });

  test('실패와, 사람이 시스템에서 해야 하는 것을 알린다', async () => {
    const t = await section(st({ isDefault: true, canUndo: true, ask: false }));
    t.api.defaultsUnset.mockImplementationOnce(refuse);
    await t.press('default-unset');
    expect(t.text()).toContain(T.unsetFailed);
    t.api.defaultsUnset.mockImplementationOnce(async () => st({ isDefault: true, manual: ['hwp', 'hwpx'], ask: false }));
    await t.press('default-unset');
    expect(t.text()).toContain(T.manual(['hwp', 'hwpx']));
    expect(t.text()).not.toContain(T.unsetFailed);
  });

  test('바꿀 수 없는 실행이면 단추가 없다', async () => {
    const t = await section(st({ supported: false, ask: false }));
    expect(t.text()).toContain(T.unsupported);
    expect(t.button('default-set')).toBeNull();
    expect(t.button('default-unset')).toBeNull();
  });
});
