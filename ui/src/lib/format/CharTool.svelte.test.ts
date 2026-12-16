import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import CharTool from './CharTool.svelte';
import type { CharProps, CharVals, DocCatalog, FormatState, ParaVals } from '../protocol';

const vals: CharVals = { font: '함초롬바탕', size: 1200, bold: false, italic: false, underline: false, color: '#000000', spacing: 0, ratio: 100 };
const para: ParaVals = {
  align: 'justify', lineSpacing: { kind: 'percent', value: 160 }, indent: 0, marginLeft: 0, marginRight: 0,
  spaceBefore: 0, spaceAfter: 0, head: 'none', level: 0,
};
const baseState = (over: Partial<FormatState> = {}): FormatState => ({
  docId: 'd1', revision: 1, chars: { ...vals }, charsFirst: vals, paras: para, parasFirst: para, style: 0, locked: false, ...over,
});
const catalog: DocCatalog = {
  docId: 'd1', revision: 1, styles: [], fonts: [], colors: ['#123456'], bullet: null, numbering: null, fontAddable: true,
};

type Handle = { focusFirst(): void };
let cleanup: (() => void)[] = [];
beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  vi.useRealTimers();
});

function setup(props: Record<string, unknown> = {}) {
  const formats: CharProps[] = [];
  let exits = 0;
  const target = document.createElement('div');
  document.body.append(target);
  const p = $state({
    state: baseState() as FormatState | null,
    catalog: catalog as DocCatalog | null,
    anchor: { left: 300, top: 300, width: 100, height: 20 },
    view: { left: 0, top: 0, width: 800, height: 600 },
    dragging: false,
    typing: false,
    editable: true,
    ...props,
  });
  const comp = mount(CharTool, {
    target,
    props: Object.assign(p, { onformat: (x: CharProps) => formats.push(x), onexit: () => exits++ }),
  });
  flushSync();
  cleanup.push(() => void unmount(comp));
  const bar = () => target.querySelector('[role="toolbar"]') as HTMLElement | null;
  const wait = (ms: number) => {
    vi.advanceTimersByTime(ms);
    flushSync();
  };
  return { p, comp: comp as unknown as Handle, bar, formats, exits: () => exits, wait, target };
}
const btn = (bar: HTMLElement, id: string) => bar.querySelector(`[data-id="${id}"]`) as HTMLButtonElement;

describe('CharTool', () => {
  test('shown only after 300ms idle', () => {
    const { bar, wait } = setup();
    expect(bar()).toBeNull();
    wait(299);
    expect(bar()).toBeNull();
    wait(1);
    expect(bar()?.getAttribute('aria-label')).toBe('글자 도구');
  });

  test('hidden while dragging or typing, shows after 300ms idle (right away after a drag)', () => {
    const { p, bar, wait } = setup();
    wait(300);
    expect(bar()).not.toBeNull();
    p.dragging = true;
    flushSync();
    expect(bar()).toBeNull();
    wait(1000);
    expect(bar()).toBeNull();
    p.dragging = false;
    flushSync();
    expect(bar()).not.toBeNull();
    p.typing = true;
    flushSync();
    expect(bar()).toBeNull();
    p.typing = false;
    flushSync();
    expect(bar()).toBeNull();
    wait(300);
    expect(bar()).not.toBeNull();
  });

  test('a moved selection hides it until idle again', () => {
    const { p, bar, wait } = setup();
    wait(300);
    p.anchor = { left: 320, top: 300, width: 100, height: 20 };
    flushSync();
    expect(bar()).toBeNull();
    wait(300);
    expect(bar()).not.toBeNull();
  });

  test('not shown when locked, view-only, no selection or anchor scrolled out', () => {
    const a = setup({ state: baseState({ locked: true }) });
    a.wait(500);
    expect(a.bar()).toBeNull();
    const b = setup({ editable: false });
    b.wait(500);
    expect(b.bar()).toBeNull();
    const c = setup({ state: null });
    c.wait(500);
    expect(c.bar()).toBeNull();
    const d = setup({ anchor: { left: 300, top: 900, width: 100, height: 20 } });
    d.wait(500);
    expect(d.bar()).toBeNull();
  });

  test('items and pressed', () => {
    const { bar, wait } = setup({ state: baseState({ chars: { ...vals, bold: true, italic: null, size: null } }) });
    wait(300);
    const b = bar()!;
    expect(btn(b, 'bold').getAttribute('aria-pressed')).toBe('true');
    expect(btn(b, 'italic').getAttribute('aria-pressed')).toBe('mixed');
    expect(btn(b, 'underline').getAttribute('aria-pressed')).toBe('false');
    expect(btn(b, 'size').textContent?.trim()).toBe('여러 값');
    expect(btn(b, 'size').getAttribute('aria-disabled')).toBe('true');
  });

  test('keepFocus: pointerdown does not steal focus, onformat is called', () => {
    const surface = document.createElement('div');
    surface.tabIndex = 0;
    document.body.append(surface);
    surface.focus();
    const { bar, wait, formats } = setup();
    wait(300);
    const bold = btn(bar()!, 'bold');
    const down = new Event('pointerdown', { bubbles: true, cancelable: true });
    bold.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    bold.click();
    expect(document.activeElement).toBe(surface);
    expect(formats).toEqual([{ bold: true }]);
  });

  test('color row: 색 opens it, swatch applies and closes it', () => {
    const { bar, wait, formats } = setup();
    wait(300);
    btn(bar()!, 'color').click();
    flushSync();
    const labels = [...bar()!.querySelectorAll('[data-row="1"] button')].map((b) => b.textContent?.trim());
    expect(labels).toEqual(['검정', '빨강', '파랑', '초록', '#123456', '돌아가기']);
    btn(bar()!, 'swatch:#ff0000').click();
    flushSync();
    expect(formats).toEqual([{ color: '#ff0000' }]);
    expect(bar()!.querySelector('[data-row="1"]')).toBeNull();
    btn(bar()!, 'color').click();
    flushSync();
    btn(bar()!, 'back').click();
    flushSync();
    expect(bar()!.querySelector('[data-row="1"]')).toBeNull();
    expect(formats.length).toBe(1);
  });

  test('alt+l focusFirst (even before idle) and esc onexit', () => {
    const { comp, bar, wait, exits } = setup();
    expect(bar()).toBeNull();
    comp.focusFirst();
    flushSync();
    expect(bar()).not.toBeNull();
    expect(document.activeElement).toBe(btn(bar()!, 'bold'));
    wait(500);
    expect(bar()).not.toBeNull();
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    expect(exits()).toBe(1);
  });

  test('focusFirst does nothing when the tool may not show', () => {
    const { comp, bar } = setup({ state: baseState({ locked: true }) });
    comp.focusFirst();
    flushSync();
    expect(bar()).toBeNull();
  });

  test('keyboard: Enter on 색 moves focus into the color row, Enter on a swatch returns to 색', () => {
    const { comp, bar, wait, formats } = setup();
    wait(300);
    comp.focusFirst();
    const color = btn(bar()!, 'color');
    color.focus();
    color.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    flushSync();
    expect(document.activeElement).toBe(btn(bar()!, 'swatch:#000000'));
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    flushSync();
    expect(formats).toEqual([{ color: '#000000' }]);
    expect(document.activeElement).toBe(btn(bar()!, 'color'));
  });
});
