import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { PagePlace } from '../edit/geometry';
import FindOverlay from './FindOverlay.svelte';
import { FindSession } from './findSession.svelte';

const places: PagePlace[] = [0, 1].map((page) => ({ page, left: 0, top: page * 1150, scale: 1, width: 794, height: 1123 }));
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

  test('replace preview strikes every place to change and labels one of them', async () => {
    const { s, parent } = await setup('"시험" "검사"', undefined, [1]);
    expect(parent.querySelectorAll('.find-strike')).toHaveLength(2);
    // 바뀔 글 딱지는 한 곳에만 붙는다(아래 글을 가리므로): 지금 차례부터 처음 만나는 바뀔 곳.
    const news = [...parent.querySelectorAll<HTMLElement>('.find-new')];
    expect(news).toHaveLength(1);
    expect(news[0].textContent).toBe('검사');
    const first = parent.querySelector<HTMLElement>('[data-testid="find-mark"][data-index="0"]')!;
    expect(news[0].style.left).toBe(first.style.left);
    expect(parseFloat(news[0].style.top)).toBeLessThan(parseFloat(first.style.top));
    // 그곳을 빼면 딱지는 다음 바뀔 곳으로 옮겨 간다.
    s.toggle(0);
    flushSync();
    expect(parent.querySelectorAll('.find-strike')).toHaveLength(1);
    expect(parent.querySelectorAll('.find-mark.excluded')).toHaveLength(1);
    const moved = parent.querySelectorAll<HTMLElement>('.find-new');
    expect(moved).toHaveLength(1);
    expect(moved[0].style.left).toBe(parent.querySelector<HTMLElement>('[data-testid="find-mark"][data-index="2"]')!.style.left);
    // 바뀔 곳이 하나도 없으면 딱지도 없다.
    s.toggle(2);
    flushSync();
    expect(parent.querySelector('.find-new')).toBeNull();
  });

  test('hovering a place to change moves the label there', async () => {
    const { parent } = await setup('"시험" "검사"');
    const last = parent.querySelector<HTMLElement>('[data-testid="find-mark"][data-index="2"]')!;
    last.dispatchEvent(new Event('pointerenter'));
    flushSync();
    const chip = parent.querySelector<HTMLElement>('.find-new')!;
    expect(chip.style.left).toBe(last.style.left);
    last.dispatchEvent(new Event('pointerleave'));
    flushSync();
    expect(parent.querySelector<HTMLElement>('.find-new')!.style.left).toBe(
      parent.querySelector<HTMLElement>('[data-testid="find-mark"][data-index="0"]')!.style.left,
    );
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

  test('쪽마다 그려지는 머리말의 딱지는 쪽마다 하나다', async () => {
    const { s, parent } = await setup('"시험" "검사"', ['시험 하나']);
    s.result = { ...s.result!, matches: [{ ...s.result!.matches[0], zone: 'header', page: 0, lastPage: 1 }] };
    const [one] = s.rects.get(0)!;
    s.rects = new Map([[0, [one, { ...one, y: one.y + 20 }, { ...one, page: 1 }, { ...one, page: 1, y: one.y + 20 }]]]);
    flushSync();
    expect(parent.querySelectorAll('.find-mark')).toHaveLength(4);
    expect(parent.querySelectorAll('.find-new')).toHaveLength(2);
    // 본문의 것이 두 쪽에 걸치면 앞의 하나다.
    s.result = { ...s.result, matches: [{ ...s.result.matches[0], zone: undefined }] };
    flushSync();
    expect(parent.querySelectorAll('.find-new')).toHaveLength(1);
  });
});
