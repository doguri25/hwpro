import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import InputBar from './InputBar.svelte';
import { FIND_GUIDE, REPLACE_GUIDE } from '../find/findText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

interface Spy {
  submits: string[];
  steps: number[];
  escapes: number;
}

function setup(props: Record<string, unknown>) {
  const spy: Spy = { submits: [], steps: [], escapes: 0 };
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(InputBar, {
    target,
    props: {
      onsubmit: (e: { raw: string }) => spy.submits.push(e.raw),
      onstep: (d: 1 | -1) => spy.steps.push(d),
      onescape: () => spy.escapes++,
      ...props,
    },
  });
  flushSync();
  cleanup.push(() => void unmount(comp));
  const input = target.querySelector('input') as HTMLInputElement;
  const key = (init: KeyboardEventInit & { keyCode?: number }) => {
    const e = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init });
    if (init.keyCode !== undefined) Object.defineProperty(e, 'keyCode', { value: init.keyCode });
    input.dispatchEvent(e);
    flushSync();
    return e;
  };
  return { target, input, spy, key, comp };
}

const byId = (root: HTMLElement, id: string) => root.querySelector(`[data-testid="${id}"]`);
const guideOf = (root: HTMLElement, input: HTMLInputElement) =>
  root.querySelector(`#${input.getAttribute('aria-describedby')}`)?.textContent;

describe('InputBar 찾기·바꾸기', () => {
  test('find mode shows count instead of label and live text', () => {
    const { target, input } = setup({ value: '"시험', count: '3 / 12', live: '12곳을 찾았습니다.' });
    expect(byId(target, 'find-count')?.textContent).toBe('3 / 12');
    expect([...target.querySelectorAll('.chip')].map((c) => c.textContent)).toEqual(['3 / 12']);
    const live = byId(target, 'find-live')!;
    expect(live.textContent).toBe('12곳을 찾았습니다.');
    expect(live.getAttribute('aria-live')).toBe('polite');
    expect(live.classList.contains('sr-only')).toBe(true);
    expect(guideOf(target, input)).toBe(FIND_GUIDE);
  });

  test('find mode with empty count keeps the label', () => {
    const { target } = setup({ value: '"', count: '' });
    expect(byId(target, 'find-count')).toBeNull();
    expect(target.querySelector('.chip')?.textContent).toBe('찾기');
  });

  test('Enter steps forward, Shift+Enter back, composing Enter does nothing', () => {
    const { spy, key } = setup({ value: '"시험', count: '1 / 3' });
    const e1 = key({ key: 'Enter' });
    key({ key: 'Enter', shiftKey: true });
    key({ key: 'Enter', isComposing: true });
    key({ key: 'Enter', keyCode: 229 });
    expect(spy.steps).toEqual([1, -1]);
    expect(spy.submits).toEqual([]);
    expect(e1.defaultPrevented).toBe(true);
  });

  test('replace mode Enter submits, Esc calls onescape', () => {
    const { spy, key } = setup({ value: '"시험" "검사"', count: '1 / 3' });
    key({ key: 'Enter' });
    key({ key: 'Enter', isComposing: true });
    const esc = key({ key: 'Escape' });
    expect(spy.submits).toEqual(['"시험" "검사"']);
    expect(spy.steps).toEqual([]);
    expect(spy.escapes).toBe(1);
    expect(esc.defaultPrevented).toBe(true);
  });

  test('replace mode shows the 바꾸기 label and guide', () => {
    const { target, input } = setup({ value: '"시험" "검', count: '2 / 5' });
    const chips = [...target.querySelectorAll('.chip')].map((c) => c.textContent);
    expect(chips).toEqual(['바꾸기', '2 / 5']);
    expect(byId(target, 'find-count')?.textContent).toBe('2 / 5');
    expect(guideOf(target, input)).toBe(REPLACE_GUIDE);
    expect(target.querySelector('.enter')?.textContent).toBe('Enter');
  });

  test('edit mode Enter still submits and Esc also escapes', () => {
    const { spy, key } = setup({ value: '제목을 굵게' });
    key({ key: 'Enter' });
    key({ key: 'Escape' });
    expect(spy.submits).toEqual(['제목을 굵게']);
    expect(spy.escapes).toBe(1);
  });

  test('the Enter button steps in find mode and submits in replace mode', () => {
    const a = setup({ value: '"시험' });
    const btn = a.target.querySelector('button.enter') as HTMLButtonElement;
    expect(btn.getAttribute('aria-label')).toBe('다음 찾기');
    btn.click();
    expect(a.spy.steps).toEqual([1]);
    expect(a.spy.submits).toEqual([]);

    const b = setup({ value: '"시험" "검사"' });
    const btn2 = b.target.querySelector('button.enter') as HTMLButtonElement;
    expect(btn2.getAttribute('aria-label')).toBe('보내기');
    btn2.click();
    expect(b.spy.steps).toEqual([]);
    expect(b.spy.submits).toEqual(['"시험" "검사"']);
  });

  test('focus puts the caret at the end or selects all', () => {
    const { input, comp } = setup({ value: '"시험' });
    (comp as unknown as { focus: (s?: boolean) => void }).focus();
    expect(document.activeElement).toBe(input);
    expect([input.selectionStart, input.selectionEnd]).toEqual([3, 3]);
    (comp as unknown as { focus: (s?: boolean) => void }).focus(true);
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, 3]);
  });
});
