import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { tokens } from '../theme/theme';
import ContextTool from './ContextTool.svelte';
import source from './ContextTool.svelte?raw';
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

function setup(extra: Record<string, unknown> = {}) {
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
      ...extra,
    },
  });
  flushSync();
  cleanup.push(() => void unmount(comp));
  const bar = target.querySelector('[role="toolbar"]') as HTMLElement;
  const btns = [...bar.querySelectorAll('button')] as HTMLButtonElement[];
  return { comp: comp as unknown as { focusFirst(): void; focusSub(): void; focusItem(id: string): void }, bar, btns, picks, exits: () => exits };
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

describe('ContextTool 둘째 줄·견본·섞임', () => {
  const sub: ToolItem[] = [
    { id: 's1', label: '검정', swatch: '#000000' },
    { id: 's2', label: '빨강', swatch: '#ff0000' },
    { id: 's3', label: '돌아가기' },
  ];
  const row = (bar: HTMLElement, n: number) => bar.querySelectorAll('[data-row]')[n] as HTMLElement;

  test('mixed item gets aria-pressed mixed', () => {
    const { btns } = setup({ items: [{ id: 'x', label: '굵게', pressed: false, mixed: true }, { id: 'y', label: '기울임' }] });
    expect(btns[0].getAttribute('aria-pressed')).toBe('mixed');
    expect(btns[1].getAttribute('aria-pressed')).toBeNull();
  });

  test('swatch is drawn as a dot with that color, hidden from readers', () => {
    const { bar } = setup({ sub });
    const dots = [...bar.querySelectorAll('.swatch')] as HTMLElement[];
    expect(dots.length).toBe(2);
    expect(dots[1].style.background).not.toBe('');
    expect(dots[0].getAttribute('aria-hidden')).toBe('true');
    expect(row(bar, 1).querySelectorAll('button').length).toBe(3);
  });

  test('arrow down enters sub row, up returns, arrows move inside, Enter picks sub item', () => {
    const { comp, bar, picks, exits } = setup({ sub });
    comp.focusFirst();
    const main = [...row(bar, 0).querySelectorAll('button')] as HTMLButtonElement[];
    const subs = [...row(bar, 1).querySelectorAll('button')] as HTMLButtonElement[];
    key(main[0], 'ArrowDown');
    expect(document.activeElement).toBe(subs[0]);
    expect(bar.querySelectorAll('button[tabindex="0"]').length).toBe(1);
    key(subs[0], 'ArrowRight');
    expect(document.activeElement).toBe(subs[1]);
    key(subs[1], 'End');
    expect(document.activeElement).toBe(subs[2]);
    key(subs[2], 'ArrowRight');
    expect(document.activeElement).toBe(subs[0]);
    key(subs[0], 'Enter');
    expect(picks).toEqual(['s1']);
    key(subs[0], 'ArrowUp');
    expect(document.activeElement).toBe(main[0]);
    key(main[0], 'ArrowDown');
    key(subs[0], 'Escape');
    expect(exits()).toBe(1);
  });

  test('arrow down without sub row does nothing', () => {
    const { comp, btns } = setup();
    comp.focusFirst();
    key(btns[0], 'ArrowDown');
    expect(document.activeElement).toBe(btns[0]);
  });

  test('focusSub and focusItem', () => {
    const { comp, bar } = setup({ sub });
    comp.focusSub();
    expect(document.activeElement).toBe(row(bar, 1).querySelector('button'));
    comp.focusItem('b');
    expect(document.activeElement?.getAttribute('data-id')).toBe('b');
  });

  test('keepFocus: pointerdown default is prevented and the editing surface keeps focus', () => {
    const surface = document.createElement('div');
    surface.tabIndex = 0;
    document.body.append(surface);
    surface.focus();
    const { btns, picks } = setup({ keepFocus: true });
    const down = new Event('pointerdown', { bubbles: true, cancelable: true });
    btns[0].dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    btns[0].click();
    expect(document.activeElement).toBe(surface);
    expect(picks).toEqual(['a']);
  });

  test('without keepFocus pointerdown default is left alone', () => {
    const { btns } = setup();
    const down = new Event('pointerdown', { bubbles: true, cancelable: true });
    btns[0].dispatchEvent(down);
    expect(down.defaultPrevented).toBe(false);
  });

  test('readout item: aria-disabled stays but it gets its own look (class readout), a real disabled item does not', () => {
    const { btns } = setup({
      items: [
        { id: 'a', label: '작게' },
        { id: 'size', label: '10pt', disabled: true, readout: true },
        { id: 'c', label: '원래 크기', disabled: true },
      ],
    });
    expect(btns[1].getAttribute('aria-disabled')).toBe('true');
    expect(btns[1].classList.contains('readout')).toBe(true);
    expect(btns[2].getAttribute('aria-disabled')).toBe('true');
    expect(btns[2].classList.contains('readout')).toBe(false);
  });

  test('readout look: full text color (no dimming) and contrast >= 4.5 on both themes', () => {
    const css = source;
    const rule = css.match(/\.item\.readout\s*\{([^}]*)\}/)?.[1] ?? '';
    expect(rule).toMatch(/color:\s*var\(--text\)/);
    expect(rule).not.toMatch(/opacity/);
    // 꺼진 항목 규칙은 읽기 칸을 제외해 서로 겹치지 않는다.
    expect(css).toMatch(/\.item\[aria-disabled='true'\]:not\(\.readout\)\s*\{[^}]*opacity: 0\.45/);
    // 대비: 글자색 --text를 유리 위에서 따진다. 뒤가 가장 나쁜 쪽(오로라는 흰 종이, 홀로그램은 검정)일 때도.
    const lin = (c: number) => ((c /= 255) <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
    const rgb = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
    const lum = ([r, g, b]: number[]) => 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
    const ratio = (a: number[], b: number[]) => {
      const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m);
      return (x + 0.05) / (y + 0.05);
    };
    for (const [key, behind] of [['aurora', [255, 255, 255]], ['holo', [0, 0, 0]]] as const) {
      const t = tokens[key];
      const g = rgb(t.glass);
      const pill = g.map((c, i) => c * t.glassPill + behind[i] * (1 - t.glassPill));
      expect(ratio(rgb(t.text), pill)).toBeGreaterThanOrEqual(4.5);
    }
  });
});
