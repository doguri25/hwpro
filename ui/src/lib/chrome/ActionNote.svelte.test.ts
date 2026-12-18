import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import ActionNote from './ActionNote.svelte';
import source from './ActionNote.svelte?raw';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  vi.useRealTimers();
});

function setup(extra: Record<string, unknown> = {}) {
  const log: string[] = [];
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(ActionNote, {
    target,
    props: {
      text: '오늘 09:30 모습으로 돌아갔습니다.',
      action: '되돌리기',
      onaction: () => log.push('action'),
      ondone: () => log.push('done'),
      ...extra,
    },
  });
  flushSync();
  cleanup.push(() => void unmount(comp));
  return { target, log };
}

describe('ActionNote', () => {
  test('글과 단추 하나, 단추를 누르면 onaction 뒤 사라진다, role=status', () => {
    const { target, log } = setup();
    const box = target.querySelector('[role="status"]');
    expect(box).not.toBeNull();
    expect(box?.textContent).toContain('오늘 09:30 모습으로 돌아갔습니다.');
    const buttons = target.querySelectorAll('button');
    expect(buttons).toHaveLength(1);
    expect(buttons[0].textContent?.trim()).toBe('되돌리기');
    buttons[0].click();
    flushSync();
    expect(log).toEqual(['action', 'done']);
    expect(target.querySelector('[role="status"]')).toBeNull();
    // 두 번 눌러도 한 번만(사라진 뒤).
    buttons[0].click();
    expect(log).toEqual(['action', 'done']);
  });

  test('정한 시간(기본 8초)이 지나면 스스로 사라지고 onaction은 부르지 않는다', () => {
    vi.useFakeTimers();
    const { target, log } = setup();
    vi.advanceTimersByTime(7_999);
    flushSync();
    expect(target.querySelector('[role="status"]')).not.toBeNull();
    vi.advanceTimersByTime(1);
    flushSync();
    expect(target.querySelector('[role="status"]')).toBeNull();
    expect(log).toEqual(['done']);
  });

  test('단추는 누를 수 있고(pointer-events) 움직임은 reduced-motion에서 없다(소스)', () => {
    expect(source).toMatch(/pointer-events:\s*auto/);
    expect(source).toMatch(/prefers-reduced-motion:\s*reduce/);
  });
});
