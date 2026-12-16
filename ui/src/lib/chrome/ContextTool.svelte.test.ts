import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import ContextTool from './ContextTool.svelte';
import type { ToolItem } from './contextTool';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

const items: ToolItem[] = [
  { id: 'a', label: '글자처럼', pressed: false },
  { id: 'b', label: '둘러싸기', pressed: true },
  { id: 'c', label: '원래 크기', disabled: true },
  { id: 'd', label: '지우기', danger: true },
];

function setup() {
  const picks: string[] = [];
  let exits = 0;
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(ContextTool, {
    target,
    props: {
      anchor: { left: 300, top: 300, width: 100, height: 80 },
      view: { left: 0, top: 0, width: 800, height: 600 },
      label: '그림 도구',
      items,
      onpick: (id: string) => picks.push(id),
      onexit: () => exits++,
    },
  });
  flushSync();
  cleanup.push(() => void unmount(comp));
  const bar = target.querySelector('[role="toolbar"]') as HTMLElement;
  const btns = [...bar.querySelectorAll('button')] as HTMLButtonElement[];
  return { comp: comp as unknown as { focusFirst(): void }, bar, btns, picks, exits: () => exits };
}
const key = (el: Element, k: string) => {
  el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
  flushSync();
};

describe('ContextTool', () => {
  test('toolbar semantics and one tab stop', () => {
    const { bar, btns } = setup();
    expect(bar.getAttribute('aria-label')).toBe('그림 도구');
    expect(btns.map((b) => b.textContent?.trim())).toEqual(['글자처럼', '둘러싸기', '원래 크기', '지우기']);
    expect(btns.filter((b) => b.tabIndex === 0).length).toBe(1);
    expect(btns[1].getAttribute('aria-pressed')).toBe('true');
    expect(btns[0].getAttribute('aria-pressed')).toBe('false');
    expect(btns[2].getAttribute('aria-disabled')).toBe('true');
  });

  test('keyboard: arrows move (skip disabled), Enter picks, Esc exits', () => {
    const { comp, btns, picks, exits } = setup();
    comp.focusFirst();
    expect(document.activeElement).toBe(btns[0]);
    key(btns[0], 'ArrowRight');
    expect(document.activeElement).toBe(btns[1]);
    key(btns[1], 'ArrowRight');
    expect(document.activeElement).toBe(btns[3]);
    expect(btns[3].tabIndex).toBe(0);
    expect(btns[0].tabIndex).toBe(-1);
    key(btns[3], 'ArrowRight');
    expect(document.activeElement).toBe(btns[0]);
    key(btns[0], 'End');
    expect(document.activeElement).toBe(btns[3]);
    key(btns[3], 'Home');
    expect(document.activeElement).toBe(btns[0]);
    key(btns[0], 'Enter');
    expect(picks).toEqual(['a']);
    key(btns[0], ' ');
    expect(picks).toEqual(['a', 'a']);
    key(btns[0], 'Escape');
    expect(exits()).toBe(1);
  });

  test('disabled item is not picked by click', () => {
    const { btns, picks } = setup();
    btns[2].click();
    btns[1].click();
    expect(picks).toEqual(['b']);
  });

  test('pointerdown does not bubble to the editing surface', () => {
    const { bar } = setup();
    let up = 0;
    document.body.addEventListener('pointerdown', () => up++);
    bar.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    expect(up).toBe(0);
  });
});
