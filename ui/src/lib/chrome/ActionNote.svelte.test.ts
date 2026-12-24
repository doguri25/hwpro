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
  let api: { focus(): boolean } | undefined;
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
  api = comp as unknown as { focus(): boolean };
  flushSync();
  cleanup.push(() => void unmount(comp));
  return { target, log, focus: () => api!.focus() };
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

  test('`since`가 바뀌면 시간을 처음부터 다시 센다', () => {
    vi.useFakeTimers();
    const props = $state({ text: '글', action: '단추', onaction: () => {}, since: 1 });
    const target = document.createElement('div');
    const comp = mount(ActionNote, { target, props });
    cleanup.push(() => void unmount(comp));
    flushSync();
    vi.advanceTimersByTime(7_000);
    props.since = 2;
    flushSync();
    vi.advanceTimersByTime(7_999);
    flushSync();
    expect(target.querySelector('[role="status"]')).not.toBeNull();
    vi.advanceTimersByTime(1);
    flushSync();
    expect(target.querySelector('[role="status"]')).toBeNull();
  });

  test('`since`가 null인 동안은 세지 않고, 다시 주면 처음부터 센다', () => {
    vi.useFakeTimers();
    const props = $state<{ text: string; action: string; onaction: () => void; since: number | null }>({ text: '글', action: '단추', onaction: () => {}, since: 1 });
    const target = document.createElement('div');
    const comp = mount(ActionNote, { target, props });
    cleanup.push(() => void unmount(comp));
    flushSync();
    vi.advanceTimersByTime(7_000);
    props.since = null;
    flushSync();
    vi.advanceTimersByTime(60_000);
    flushSync();
    expect(target.querySelector('[role="status"]')).not.toBeNull();
    props.since = 2;
    flushSync();
    vi.advanceTimersByTime(7_999);
    flushSync();
    expect(target.querySelector('[role="status"]')).not.toBeNull();
    vi.advanceTimersByTime(1);
    flushSync();
    expect(target.querySelector('[role="status"]')).toBeNull();
  });

  test('단추는 누를 수 있고(pointer-events) 움직임은 reduced-motion에서 없다(소스)', () => {
    expect(source).toMatch(/pointer-events:\s*auto/);
    expect(source).toMatch(/prefers-reduced-motion:\s*reduce/);
  });

  test('focus()로 단추에 닿는다(편집 면에서 Shift+Tab 길). 사라진 뒤에는 false', () => {
    const { target, focus } = setup();
    expect(focus()).toBe(true);
    expect(document.activeElement).toBe(target.querySelector('button'));
    (target.querySelector('button') as HTMLButtonElement).click();
    flushSync();
    expect(focus()).toBe(false);
  });

  test('단추에 초점이 있을 때 Esc로 닫으면 초점을 돌려 달라고 알리고 onaction은 부르지 않는다', () => {
    const log: string[] = [];
    const { target, focus } = setup({ onfocusreturn: () => log.push('return') });
    focus();
    target.querySelector('button')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    flushSync();
    expect(target.querySelector('[role="status"]')).toBeNull();
    expect(log).toEqual(['return']);
  });

  test('8초 뒤 사라질 때 초점이 안에 있으면 돌려 달라고 알리고, 밖에 있으면 알리지 않는다', () => {
    vi.useFakeTimers();
    const log: string[] = [];
    const a = setup({ onfocusreturn: () => log.push('return') });
    a.focus();
    vi.advanceTimersByTime(8_000);
    flushSync();
    expect(log).toEqual(['return']);
    const b = setup({ onfocusreturn: () => log.push('return2') });
    (document.activeElement as HTMLElement | null)?.blur();
    vi.advanceTimersByTime(8_000);
    flushSync();
    expect(b.target.querySelector('[role="status"]')).toBeNull();
    expect(log).toEqual(['return']);
  });

  test('단추를 눌러 닫아도 초점을 돌려 달라고 알린다', () => {
    const log: string[] = [];
    const { target, focus } = setup({ onfocusreturn: () => log.push('return') });
    focus();
    target.querySelector('button')!.click();
    flushSync();
    expect(log).toEqual(['return']);
  });
});
