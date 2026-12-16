import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { PagePlace } from '../edit/geometry';
import FindOverlay from './FindOverlay.svelte';
import { FindSession } from './findSession.svelte';

const places: PagePlace[] = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
const wait = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function setup(input: string, paras = ['시험 하나', '시험 둘', '그냥 글', '시험 셋'], lock: number[] = []) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', paras).docId;
  for (const p of lock) fake.lockParagraph(id, p);
  const s = new FindSession(fake, id, () => null);
  s.setInput(input);
  await wait(160);
  s.want(0, 0);
  await wait(20);
  const parent = document.createElement('div');
  let parentPointerDown = 0;
  parent.addEventListener('pointerdown', () => parentPointerDown++);
  document.body.append(parent);
  const comp = mount(FindOverlay, { target: parent, props: { places, session: s } });
  flushSync();
  cleanup.push(() => void unmount(comp), () => s.dispose());
  return { s, parent, pd: () => parentPointerDown };
}

describe('FindOverlay', () => {
  test('is decoration: aria-hidden and not focusable', async () => {
    const { parent } = await setup('"시험"');
    expect(parent.querySelector('[aria-hidden="true"]')).not.toBeNull();
    expect(parent.querySelector('[tabindex]')).toBeNull();
  });

  test('draws current brighter and locked dim', async () => {
    const { s, parent } = await setup('"시험"', undefined, [1]);
    s.current = 0;
    flushSync();
    expect(parent.querySelectorAll('[data-testid="find-mark"]')).toHaveLength(3);
    expect(parent.querySelectorAll('.find-mark.current')).toHaveLength(1);
    expect(parent.querySelectorAll('.find-mark.locked')).toHaveLength(1);
  });

  test('draws only matches whose rects are known', async () => {
    const { s, parent } = await setup('"시험"');
    s.rects = new Map([[0, s.rects.get(0)!]]);
    flushSync();
    expect(parent.querySelectorAll('[data-testid="find-mark"]')).toHaveLength(1);
  });

  test('find mode draws no strike/new text', async () => {
    const { parent } = await setup('"시험"');
    expect(parent.querySelector('.find-strike')).toBeNull();
    expect(parent.querySelector('.find-new')).toBeNull();
  });

  test('replace preview shows strike and new text, excluded and locked show neither', async () => {
    const { s, parent } = await setup('"시험" "검사"', undefined, [1]);
    expect(parent.querySelectorAll('.find-strike')).toHaveLength(2);
    const news = [...parent.querySelectorAll('.find-new')];
    expect(news).toHaveLength(2);
    expect(news.every((n) => n.textContent === '검사')).toBe(true);
    s.toggle(0);
    flushSync();
    expect(parent.querySelectorAll('.find-strike')).toHaveLength(1);
    expect(parent.querySelectorAll('.find-new')).toHaveLength(1);
    expect(parent.querySelectorAll('.find-mark.excluded')).toHaveLength(1);
  });

  test('empty replacement draws strike only', async () => {
    const { parent } = await setup('"시험" ""');
    expect(parent.querySelectorAll('.find-strike').length).toBeGreaterThan(0);
    expect(parent.querySelector('.find-new')).toBeNull();
  });

  test('new text label is one line with ellipsis cap', async () => {
    const { parent } = await setup('"시험" "아주아주아주아주아주아주아주 긴 바꿀 말입니다"');
    const el = parent.querySelector<HTMLElement>('.find-new')!;
    expect(el.style.whiteSpace).toBe('nowrap');
    expect(el.style.maxWidth).not.toBe('');
    expect(el.style.textOverflow).toBe('ellipsis');
    expect(el.style.fontSize).not.toBe('');
  });

  test('clicking a match toggles it without moving the caret', async () => {
    const { s, parent, pd } = await setup('"시험" "검사"');
    const mark = parent.querySelector<HTMLElement>('[data-testid="find-mark"]')!;
    const down = new Event('pointerdown', { bubbles: true, cancelable: true });
    mark.dispatchEvent(down);
    expect(pd()).toBe(0);
    const md = new MouseEvent('mousedown', { bubbles: true, cancelable: true });
    mark.dispatchEvent(md);
    expect(md.defaultPrevented).toBe(true);
    mark.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    flushSync();
    expect(s.excluded.has(0)).toBe(true);
    mark.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    expect(s.excluded.has(0)).toBe(false);
  });

  test('locked marks cannot be toggled', async () => {
    const { s, parent } = await setup('"시험" "검사"', undefined, [0]);
    const mark = parent.querySelector<HTMLElement>('.find-mark.locked')!;
    expect(mark.style.pointerEvents).toBe('none');
    mark.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    expect(s.excluded.size).toBe(0);
  });

  test('marks are not clickable in find mode', async () => {
    const { parent } = await setup('"시험"');
    for (const m of parent.querySelectorAll<HTMLElement>('[data-testid="find-mark"]')) {
      expect(m.style.pointerEvents).toBe('none');
    }
  });

  test('marks are clickable while replacing', async () => {
    const { parent } = await setup('"시험" "검사"');
    const m = parent.querySelector<HTMLElement>('.find-mark:not(.locked)')!;
    expect(m.style.pointerEvents).toBe('auto');
  });
});
