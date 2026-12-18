import { afterEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import source from './ChangeMarks.svelte?raw';
import ChangeMarks from './ChangeMarks.svelte';
import type { DiffMark } from '../protocol';
import type { PagePlace } from '../edit/geometry';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

const at = { section: 0, para: 0, offset: 0, cell: [] };
const mark = (kind: DiffMark['kind'], page: number, y: number, height: number): DiffMark => ({ kind, at, page, y, height });

function setup(marks: DiffMark[], places: PagePlace[], zoom: number) {
  const target = document.createElement('div');
  document.body.append(target);
  const props = $state({ marks, places, zoom });
  const comp = mount(ChangeMarks, { target, props });
  flushSync();
  cleanup.push(() => void unmount(comp));
  const els = () => [...target.querySelectorAll('.mark')] as HTMLElement[];
  return { target, props, els };
}

describe('ChangeMarks', () => {
  it('표시는 쪽 자리 + y*zoom에 놓이고 removed는 짧은 점', () => {
    const places: PagePlace[] = [
      { page: 0, left: 300, top: 96, scale: 2, width: 800, height: 1100 },
      { page: 1, left: 300, top: 1224, scale: 2, width: 800, height: 1100 },
    ];
    const { els } = setup([mark('changed', 0, 100, 40), mark('added', 1, 10, 5), mark('removed', 1, 300, 0)], places, 2);
    const [a, b, c] = els();
    expect(a.style.top).toBe(`${96 + 100 * 2}px`);
    expect(a.style.height).toBe('80px');
    // 쪽 왼쪽 바깥 24px(띠 폭 8px)
    expect(a.style.left).toBe(`${300 - 24 - 8}px`);
    expect(a.dataset.kind).toBe('changed');
    // 아주 낮은 표시도 눈에 보이는 최소 높이는 지킨다.
    expect(parseFloat(b.style.height)).toBeGreaterThanOrEqual(8);
    expect(b.style.top).toBe(`${1224 + 20}px`);
    // 지운 곳은 그 자리의 짧은 점
    expect(c.classList.contains('removed')).toBe(true);
    expect(c.style.height).toBe('8px');
    expect(c.style.top).toBe(`${1224 + 600 - 4}px`);
    for (const el of els()) expect(el.getAttribute('aria-hidden')).toBe('true');
  });

  it('보이는 쪽의 표시만 DOM에 둔다', () => {
    const places: PagePlace[] = [{ page: 3, left: 10, top: 500, scale: 1, width: 600, height: 800 }];
    const { els, props } = setup([mark('changed', 0, 10, 10), mark('changed', 3, 10, 10), mark('added', 9, 1, 1)], places, 1);
    expect(els()).toHaveLength(1);
    expect(els()[0].style.top).toBe('510px');
    props.places = [];
    flushSync();
    expect(els()).toHaveLength(0);
  });

  it('Paper.svelte .mark와 같은 모양: 8px 폭, 둥근 끝, --mark-a→--mark-b, plain이면 그림자 없음(소스)', () => {
    const css = source.slice(source.indexOf('<style>'));
    expect(css).toMatch(/width:\s*8px/);
    expect(css).toMatch(/border-radius/);
    expect(css).toMatch(/linear-gradient\(to bottom, var\(--mark-a\), var\(--mark-b\)\)/);
    expect(css).toMatch(/\[data-effects='plain'\][^{]*\{[^}]*box-shadow:\s*none/);
    expect(css).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    expect(css).not.toMatch(/\brgba?\(/);
  });
});
