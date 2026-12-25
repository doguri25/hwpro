import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';
import ExitCard from './ExitCard.svelte';

const undo: (() => void)[] = [];
afterEach(() => {
  undo.splice(0).forEach((f) => f());
  document.body.replaceChildren();
});

/** `on`에 초점을 둔 채 카드를 띄운다. */
function show(waiting: boolean, on: 'textarea' | 'button') {
  const was = document.createElement(on);
  document.body.append(was);
  was.focus();
  const props = $state({ names: ['가.hwp'], waiting, oncancel: vi.fn() });
  const card = mount(ExitCard, { target: document.body, props });
  undo.push(() => void unmount(card));
  flushSync();
  return { was, props, cancel: () => [...document.querySelectorAll('button')].find((b) => b.textContent?.startsWith('취소')) };
}

test('글을 치던 중에 뜬 기다리는 카드는 초점을 가져가지 않는다: 늦게 온 빈칸이 끝내기를 거두지 않는다', () => {
  const s = show(true, 'textarea');
  expect(document.activeElement).toBe(s.was);
  // 글쇠로도 고를 수 있다: Tab은 '취소'로 들어가 카드 안에서 돌고(실제 종이에서는 EditSurface.test.ts), Esc는 거둔다.
  const tab = () => document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }));
  tab();
  expect(document.activeElement).toBe(s.cancel());
  tab();
  expect(document.activeElement?.textContent).toBe('기다리지 않고 끝내기');
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  expect(s.props.oncancel).toHaveBeenCalledOnce();
});

test('기다리던 카드가 고를 문서를 묻는 카드로 바뀌면 그때 초점을 받는다', () => {
  const s = show(true, 'textarea');
  s.props.waiting = false;
  flushSync();
  expect(document.activeElement).toBe(s.cancel());
});

test.each([
  [true, 'button'],
  [false, 'textarea'],
] as const)('글을 치던 중이 아니거나 골라야 하는 카드(기다림 %s, %s)는 취소에 초점을 두고, 닫히면 돌려준다', (waiting, on) => {
  const s = show(waiting, on);
  expect(document.activeElement).toBe(s.cancel());
  undo.splice(0).forEach((f) => f());
  flushSync();
  expect(document.activeElement).toBe(s.was);
});
