import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { BackendError, type AppBackend, type WipeDone, type WipePlan } from '../backend';
import WipeSection from './WipeSection.svelte';
import { blockedUntitled, formatBytes, WIPE_KIND_LABEL, WIPE_TEXT } from './wipeText';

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

function planOf(over: Partial<WipePlan> = {}): WipePlan {
  return {
    items: [
      { kind: 'history', count: 3, bytes: 3 * 1024 * 1024 },
      { kind: 'untitled', count: 0, bytes: 0 },
      { kind: 'recordings', count: 0, bytes: 0 },
      { kind: 'models', count: 1, bytes: 512 },
      { kind: 'cache', count: 0, bytes: 0 },
      { kind: 'logs', count: 0, bytes: 0 },
      { kind: 'settings', count: 1, bytes: 40 },
      { kind: 'keys', count: 1, bytes: 0 },
    ],
    untitledDocs: 0,
    blocked: false,
    reason: null,
    ...over,
  };
}

async function mountWipe(plan: WipePlan = planOf(), run?: () => Promise<WipeDone>) {
  const wipePlan = vi.fn(async () => plan);
  const wipeRun = vi.fn(run ?? (async () => ({ removedBytes: 100, keysRemoved: true, leftover: 0 })));
  const quit = vi.fn();
  const backend = { wipePlan, wipeRun } as unknown as AppBackend;
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(WipeSection, { target, props: { backend, quit, exitDelayMs: 0 } });
  cleanup.push(() => void unmount(comp));
  await settle();
  const section = target.querySelector<HTMLElement>('[data-testid="wipe-section"]')!;
  const press = async (key: string) => {
    const ev = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true });
    section.dispatchEvent(ev);
    await settle();
    return ev;
  };
  return { target, section, wipePlan, wipeRun, quit, press };
}

describe('모두 제거 구역', () => {
  test('종류별 목록과 크기를 보이고, 없는 종류는 빼며, 경로는 없다', async () => {
    const { target } = await mountWipe();
    const rows = [...target.querySelectorAll('[data-testid="wipe-items"] li')];
    expect(rows.map((r) => r.getAttribute('data-kind'))).toEqual(['history', 'models', 'settings', 'keys']);
    expect(rows[0].textContent).toContain(WIPE_KIND_LABEL.history);
    expect(rows[0].textContent).toContain('파일 3개 · 3.0 MB');
    expect(rows[1].textContent).toContain('512 B');
    expect(rows[3].textContent).toContain(WIPE_KIND_LABEL.keys);
    expect(target.textContent).not.toMatch(/[/\\]/);
    expect(formatBytes(1536)).toBe('1.5 KB');
  });

  test('"문서 파일은 지우지 않습니다." 문구가 늘 보인다', async () => {
    const { target } = await mountWipe();
    expect(target.querySelector('[data-testid="wipe-keep-docs"]')?.textContent).toBe('문서 파일은 지우지 않습니다.');
    expect(WIPE_TEXT.keepDocs).toBe('문서 파일은 지우지 않습니다.');
  });

  test('이름 없는 문서가 남아 있으면 막힘 안내를 보이고 시작하지 않는다', async () => {
    const { target, press, wipeRun } = await mountWipe(planOf({ untitledDocs: 2, blocked: true, reason: 'untitled' }));
    expect(target.querySelector('[data-testid="wipe-blocked"]')?.textContent).toBe(
      '이름 없는 문서가 2개 남아 있습니다. 저장하거나 닫은 뒤 다시 해 주세요.',
    );
    expect(blockedUntitled(2)).toBe('이름 없는 문서가 2개 남아 있습니다. 저장하거나 닫은 뒤 다시 해 주세요.');
    expect(target.querySelector<HTMLButtonElement>('[data-testid="wipe-start"]')!.disabled).toBe(true);
    await press('Enter');
    await press('Enter');
    expect(target.querySelector('[data-testid="wipe-confirm"]')).toBeNull();
    expect(wipeRun).not.toHaveBeenCalled();
  });

  test('첫 Enter로는 지우지 않고 확인 줄만 뜬다', async () => {
    const { target, press, wipeRun } = await mountWipe();
    const ev = await press('Enter');
    expect(ev.defaultPrevented).toBe(true);
    expect(target.querySelector('[data-testid="wipe-confirm"]')?.textContent).toContain('정말 지울까요? 되돌릴 수 없습니다.');
    expect(wipeRun).not.toHaveBeenCalled();
  });

  test('확인 뒤 Enter로 한 번만 지우고, 안내 뒤 끝내기 길을 부른다', async () => {
    const { target, section, press, wipeRun, quit } = await mountWipe();
    await press('Enter');
    expect(document.activeElement).toBe(section);
    await press('Enter');
    expect(wipeRun).toHaveBeenCalledTimes(1);
    expect(target.querySelector('[data-testid="wipe-done"]')?.textContent).toBe(WIPE_TEXT.done);
    expect(WIPE_TEXT.done).toContain('sudo apt remove bitgeul');
    await new Promise((r) => setTimeout(r, 5));
    expect(quit).toHaveBeenCalledTimes(1);
    // 다 지운 뒤의 Enter는 다시 지우지 않는다.
    await press('Enter');
    expect(wipeRun).toHaveBeenCalledTimes(1);
  });

  test('Esc는 확인 줄을 거두고(섬은 닫지 않게 막고) 지우지 않는다', async () => {
    const { target, press, wipeRun } = await mountWipe();
    await press('Enter');
    const esc = await press('Escape');
    expect(esc.defaultPrevented).toBe(true);
    expect(target.querySelector('[data-testid="wipe-confirm"]')).toBeNull();
    expect(wipeRun).not.toHaveBeenCalled();
    // 확인 줄이 없을 때의 Esc는 섬이 닫도록 그대로 둔다.
    expect((await press('Escape')).defaultPrevented).toBe(false);
    // 다시 Enter는 처음부터(확인 줄).
    await press('Enter');
    expect(target.querySelector('[data-testid="wipe-confirm"]')).not.toBeNull();
    expect(wipeRun).not.toHaveBeenCalled();
  });

  test('지울 때 막히면(WIPE_BLOCKED) 끝내지 않고 다시 센 목록과 안내를 보인다', async () => {
    const { target, press, wipePlan, quit } = await mountWipe(planOf(), async () => {
      throw new BackendError({ code: 'WIPE_BLOCKED', message: 'x' });
    });
    await press('Enter');
    await press('Enter');
    expect(wipePlan).toHaveBeenCalledTimes(2);
    expect(target.querySelector('[data-testid="wipe-note"]')?.textContent).toBe(WIPE_TEXT.blockedNow);
    expect(target.querySelector('[data-testid="wipe-start"]')).not.toBeNull();
    expect(quit).not.toHaveBeenCalled();
  });

  test('못 지운 항목이 남으면 끝내지 않고 이어서 할 수 있게 둔다', async () => {
    const { target, press, quit } = await mountWipe(planOf(), async () => ({ removedBytes: 1, keysRemoved: true, leftover: 2 }));
    await press('Enter');
    await press('Enter');
    expect(target.querySelector('[data-testid="wipe-note"]')?.textContent).toBe(WIPE_TEXT.leftover(2));
    expect(target.querySelector('[data-testid="wipe-start"]')).not.toBeNull();
    await new Promise((r) => setTimeout(r, 5));
    expect(quit).not.toHaveBeenCalled();
  });
});
