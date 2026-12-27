import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import InputBar from './InputBar.svelte';
import { FIND_GUIDE, REPLACE_GUIDE } from '../find/findText';
import { commandItems } from '../format/formatCmds';
import { tableCommandItems } from './commands';
import { FORMAT_TEXT } from '../format/formatText';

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

  test('막대 아래 글줄은 찾기와 고치기에서 보이고 명령에서는 보이지 않는다', () => {
    const note = '본문 9곳 · 머리말 1곳 · 다른 쪽 8곳';
    expect(byId(setup({ value: '"시험', count: '3 / 12', note }).target, 'find-where')?.textContent).toBe(note);
    expect(byId(setup({ value: '"시험" "검사"', count: '3 / 12', note }).target, 'find-where')?.textContent).toBe(note);
    for (const props of [{ value: '"시험', note: '' }, { value: '굵게', note: '' }, { value: '/굵게', note }]) expect(byId(setup(props).target, 'find-where')).toBeNull();
    // 고치기 방식의 글줄(AI를 끈 문서)은 딱지가 없으므로 화면 읽기로도 알린다.
    const { target } = setup({ value: '굵게', note: '껐습니다' });
    expect([byId(target, 'find-where')?.textContent, byId(target, 'find-live')?.textContent]).toEqual(['껐습니다', '껐습니다']);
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

describe('InputBar 명령 목록 (M3d)', () => {
  const items = [
    ...commandItems(null, null, '/'),
    { id: 'picture', name: '그림' },
  ];
  const rowNames = (root: HTMLElement) =>
    [...root.querySelectorAll('[role="option"]')].map((o) => o.querySelector('.name')?.textContent);

  function bar(value: string, extra: Record<string, unknown> = {}) {
    const picks: string[] = [];
    const s = setup({ value, items, onpick: (it: { id: string }) => picks.push(it.id), ...extra });
    return { ...s, picks };
  }

  test('slash opens list, typing filters, enter runs picked', () => {
    const { target, input, key, spy, picks } = bar('/');
    const list = target.querySelector('[role="listbox"]') as HTMLElement;
    expect(list).not.toBeNull();
    expect(list.getAttribute('aria-label')).toBe(FORMAT_TEXT.listLabel);
    expect(input.getAttribute('aria-expanded')).toBe('true');
    expect(input.getAttribute('aria-controls')).toBe(list.id);
    expect(input.getAttribute('role')).toBe('combobox');
    const first = input.getAttribute('aria-activedescendant')!;
    expect(target.querySelector(`[id="${first}"]`)?.getAttribute('aria-selected')).toBe('true');
    expect(rowNames(target)).toContain('/그림');
    // 거르기: 막대 글이 바뀌면 목록이 따라 거른다.
    input.value = '/가';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    expect(rowNames(target)).toEqual(['/가운데']);
    key({ key: 'ArrowDown' });
    const e = key({ key: 'Enter' });
    expect(e.defaultPrevented).toBe(true);
    expect(picks).toEqual(['cmd:가운데']);
    expect(spy.submits).toEqual([]);
  });

  test('enter with no matching row submits the bar', () => {
    const { key, spy, picks, target } = bar('/없는명령');
    expect(target.querySelector('[role="listbox"]')).toBeNull();
    key({ key: 'Enter' });
    expect(picks).toEqual([]);
    expect(spy.submits).toEqual(['/없는명령']);
  });

  test('alt+t scope shows paragraph commands only', () => {
    const { target } = bar('/', { scope: 'para' });
    const names = rowNames(target);
    expect(names).toContain('/가운데');
    expect(names).toContain('/줄간격');
    expect(names).toContain('/글머리표');
    expect(names).not.toContain('/굵게');
    expect(names).not.toContain('/크기');
    expect(names).not.toContain('/그림');
  });

  test('esc closes list first, second esc leaves bar', () => {
    const { target, input, key, spy } = bar('/');
    const e1 = key({ key: 'Escape' });
    expect(e1.defaultPrevented).toBe(true);
    expect(target.querySelector('[role="listbox"]')).toBeNull();
    expect(input.getAttribute('aria-expanded')).toBe('false');
    expect(input.hasAttribute('aria-activedescendant')).toBe(false);
    expect(spy.escapes).toBe(0);
    key({ key: 'Escape' });
    expect(spy.escapes).toBe(1);
    // 글을 고치면 다시 뜬다.
    input.value = '/굵';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    expect(rowNames(target)).toEqual(['/굵게']);
  });

  test('no list outside command mode; composing keys are left to the input', () => {
    const a = bar('"찾기');
    expect(a.target.querySelector('[role="listbox"]')).toBeNull();
    expect(a.input.getAttribute('aria-expanded')).toBeNull();
    const b = bar('/');
    const e = b.key({ key: 'ArrowDown', isComposing: true });
    expect(e.defaultPrevented).toBe(false);
  });

  test('placeholder is the format text', () => {
    const { input } = bar('/');
    expect(input.placeholder).toBe(FORMAT_TEXT.placeholder);
  });
});

describe('InputBar 초점 알림', () => {
  test('focused는 입력칸에 초점이 있는 동안만 true(명령 목록이 열려 있어도 초점은 입력칸)', () => {
    let focused = false;
    const target = document.createElement('div');
    document.body.append(target);
    const comp = mount(InputBar, {
      target,
      props: {
        value: '/굵',
        items: commandItems(null, null, '/'),
        get focused() { return focused; },
        set focused(v: boolean) { focused = v; },
      },
    });
    flushSync();
    cleanup.push(() => void unmount(comp));
    const input = target.querySelector('input') as HTMLInputElement;
    expect(focused).toBe(false);
    input.focus();
    flushSync();
    expect(focused).toBe(true);
    expect(target.querySelector('[role="listbox"]')).not.toBeNull();
    input.blur();
    flushSync();
    expect(focused).toBe(false);
  });
});

describe('InputBar openList', () => {
  test('opens the command list with the given text and focus (Alt+Insert / Alt+Delete hook)', () => {
    const items = tableCommandItems('insert');
    const { target, input, comp } = setup({ value: '', items });
    expect(target.querySelector('[role="listbox"]')).toBeNull();
    (comp as unknown as { openList(text?: string): void }).openList('/');
    flushSync();
    expect(input.value).toBe('/');
    expect(document.activeElement).toBe(input);
    const list = target.querySelector('[role="listbox"]') as HTMLElement;
    expect([...list.querySelectorAll('[role="option"]')].map((o) => o.textContent?.trim().split(/\s+/)[0])).toEqual(['/줄위', '/줄아래', '/칸왼쪽', '/칸오른쪽']);
  });
});
