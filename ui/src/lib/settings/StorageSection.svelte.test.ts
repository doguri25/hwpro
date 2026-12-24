import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { BackendError, type AppBackend, type WipePlan } from '../backend';
import StorageSection from './StorageSection.svelte';
import { STORAGE_TEXT } from './storageText';
import { WIPE_KIND_LABEL } from './wipeText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

const plan = (counts: Record<string, [number, number]>): WipePlan => ({
  items: (['history', 'untitled', 'recordings', 'models', 'cache', 'logs', 'settings', 'keys'] as const).map((kind) => ({
    kind,
    count: counts[kind]?.[0] ?? 0,
    bytes: counts[kind]?.[1] ?? 0,
  })),
  untitledDocs: 0,
  blocked: false,
  reason: null,
});

async function show(p: WipePlan | Error, open: () => Promise<{ opened: boolean }> = async () => ({ opened: true })) {
  const wipePlan = vi.fn(async () => {
    if (p instanceof Error) throw p;
    return p;
  });
  const dataOpen = vi.fn(open);
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(StorageSection, { target, props: { backend: { wipePlan, dataOpen } as unknown as AppBackend } });
  cleanup.push(() => void unmount(comp));
  await settle();
  const press = async () => {
    target.querySelector<HTMLButtonElement>('[data-testid="storage-open"]')!.click();
    await settle();
  };
  return { target, dataOpen, press, note: () => target.querySelector('[data-testid="storage-note"]')?.textContent ?? '' };
}

describe('이 컴퓨터에 두는 것', () => {
  test('모두 제거와 같은 셈으로 종류와 크기를 보이고 경로는 없다', async () => {
    const t = await show(plan({ history: [3, 2048], cache: [2, 10], keys: [1, 0] }));
    const rows = [...t.target.querySelectorAll('[data-testid="storage-items"] li')];
    expect(rows.map((r) => r.getAttribute('data-kind'))).toEqual(['history', 'cache', 'keys']);
    expect(rows[0].textContent).toContain(WIPE_KIND_LABEL.history);
    expect(rows[0].textContent).toContain('파일 3개 · 2.0 KB');
    expect(rows[2].textContent).toContain('저장됨');
    expect(t.target.textContent).not.toMatch(/[/\\]/);
    expect(t.dataOpen).not.toHaveBeenCalled();
    await t.press();
    expect(t.dataOpen).toHaveBeenCalledTimes(1);
    expect(t.note()).toBe('');
  });

  test('둔 것이 없으면 그렇게 말하고, 폴더가 없으면 열지 않았다고 알린다', async () => {
    const t = await show(plan({}), async () => ({ opened: false }));
    expect(t.target.textContent).toContain(STORAGE_TEXT.nothing);
    await t.press();
    expect(t.note()).toBe(STORAGE_TEXT.nothing);
  });

  test('열지 못하면 알리고, 세지 못해도 열 수는 있다', async () => {
    const t = await show(new Error('x'), async () => {
      throw new BackendError({ code: 'READ_FAILED', message: '읽지 못했습니다.' });
    });
    expect(t.target.textContent).toContain(STORAGE_TEXT.loadFailed);
    await t.press();
    expect(t.note()).toBe(STORAGE_TEXT.openFailed);
  });
});
