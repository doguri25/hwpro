import { afterEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import source from './FanStack.svelte?raw';
import FanStack from './FanStack.svelte';
import { STACK_ANGLES } from './fanLayout';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

function setup(count: number) {
  let opens = 0;
  const target = document.createElement('div');
  document.body.append(target);
  const props = $state({ count, onopen: () => opens++ });
  const comp = mount(FanStack, { target, props });
  flushSync();
  cleanup.push(() => void unmount(comp));
  const sheets = () => [...target.querySelectorAll('.sheet')] as HTMLElement[];
  const handle = () => target.querySelector('button') as HTMLButtonElement | null;
  return { target, props, sheets, handle, opens: () => opens };
}

const pointer = (type: string, x: number, y: number) => {
  // jsdom에는 PointerEvent가 없을 수 있다: MouseEvent에 pointerId를 붙여 보낸다.
  const e = new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0 });
  Object.defineProperty(e, 'pointerId', { value: 1 });
  return e;
};

describe('FanStack', () => {
  it('count 0이면 아무것도 그리지 않는다', () => {
    const { target, sheets, handle } = setup(0);
    expect(sheets()).toHaveLength(0);
    expect(handle()).toBeNull();
    expect(target.textContent?.trim()).toBe('');
  });

  it('count만큼(최대 3) 종이를 그리고 --fan-fill-i를 쓴다', () => {
    const { props, sheets } = setup(2);
    expect(sheets()).toHaveLength(2);
    sheets().forEach((s, i) => {
      expect(s.getAttribute('style')).toContain(`var(--fan-fill-${i})`);
      expect(s.getAttribute('style')).toContain(`var(--fan-stroke-${i})`);
      expect(s.getAttribute('style')).toContain(`${STACK_ANGLES[i]}deg`);
      expect(s.getAttribute('aria-hidden')).toBe('true');
    });
    props.count = 7;
    flushSync();
    expect(sheets()).toHaveLength(3);
  });

  it('가장자리를 누르거나 24px 넘게 끌면 onopen', () => {
    const { handle, opens } = setup(3);
    const b = handle()!;
    expect(b.getAttribute('aria-label')).toBe('지난 모습');
    // 누르기(단추 click: 글쇠 Enter·Space도 이 길)
    b.click();
    expect(opens()).toBe(1);
    // 20px 끌기는 열지 않는다(놓은 뒤 오는 click도 무시).
    b.dispatchEvent(pointer('pointerdown', 100, 100));
    b.dispatchEvent(pointer('pointermove', 120, 100));
    b.dispatchEvent(pointer('pointerup', 120, 100));
    expect(opens()).toBe(1);
    // 24px 넘게 끌면 끄는 동안 한 번 연다. 놓은 뒤의 click은 다시 열지 않는다.
    b.dispatchEvent(pointer('pointerdown', 100, 100));
    b.dispatchEvent(pointer('pointermove', 115, 110));
    b.dispatchEvent(pointer('pointermove', 126, 100));
    b.dispatchEvent(pointer('pointermove', 160, 100));
    expect(opens()).toBe(2);
    b.dispatchEvent(pointer('pointerup', 160, 100));
    b.click();
    expect(opens()).toBe(2);
    // 다음 누르기는 다시 연다.
    b.click();
    expect(opens()).toBe(3);
  });

  it('움직임은 reduced-motion·plain에서 없고, 초점 표시가 보인다(소스)', () => {
    const css = source.slice(source.indexOf('<style>'));
    const withoutOk = css.replace(/@media \(prefers-reduced-motion: no-preference\)\s*\{[\s\S]*?\n  \}\n/, '');
    expect(withoutOk).not.toMatch(/transition|animation/);
    expect(css).toMatch(/:focus-visible[^{]*\{[^}]*outline:\s*2px solid var\(--accent\)/);
    expect(css).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    expect(css).not.toMatch(/\brgba?\(/);
  });
});
