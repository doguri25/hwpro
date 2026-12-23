import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import source from './CommandList.svelte?raw';
import CommandList from './CommandList.svelte';
import type { CommandItem } from './commandList';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

const base: CommandItem[] = [
  { id: 'bold', name: '굵게', keys: 'Ctrl+B', value: '끔' },
  { id: 'size', name: '크기', hint: '1~4096pt', keys: 'Alt+Shift+E', value: '12pt' },
  { id: 'off', name: '글꼴', hint: '이름', disabled: true },
  { id: 'center', name: '가운데', keys: 'Ctrl+Shift+C' },
];

function setup(over: { items?: CommandItem[]; query?: string; anchor?: object; view?: object } = {}) {
  const picks: string[] = [];
  let closes = 0;
  const target = document.createElement('div');
  document.body.append(target);
  const props = $state({
    items: over.items ?? base,
    query: over.query ?? '/',
    anchor: { left: 100, top: 700, width: 400, height: 48, ...over.anchor },
    view: { left: 0, top: 0, width: 1000, height: 800, ...over.view },
    label: '명령 목록',
    onpick: (it: CommandItem) => picks.push(it.id),
    onclose: () => closes++,
    id: 'cl',
    activeId: null as string | null,
  });
  const comp = mount(CommandList, { target, props });
  flushSync();
  cleanup.push(() => void unmount(comp));
  const ex = comp as unknown as { handleKey(e: KeyboardEvent): boolean };
  const list = () => target.querySelector('[role="listbox"]') as HTMLElement | null;
  const opts = () => [...target.querySelectorAll('[role="option"]')] as HTMLElement[];
  const press = (k: string, init: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
    const used = ex.handleKey(e);
    flushSync();
    return { used, prevented: e.defaultPrevented };
  };
  return { props, list, opts, press, picks, closes: () => closes };
}

describe('CommandList', () => {
  test('listbox aria', () => {
    const { list, opts, props, press } = setup();
    const l = list()!;
    expect(l.getAttribute('role')).toBe('listbox');
    expect(l.getAttribute('aria-label')).toBe('명령 목록');
    expect(l.id).toBe('cl');
    const o = opts();
    expect(o.length).toBe(4);
    expect(o.every((x) => x.getAttribute('role') === 'option' && x.id.startsWith('cl-'))).toBe(true);
    expect(new Set(o.map((x) => x.id)).size).toBe(4);
    expect(o.map((x) => x.getAttribute('aria-selected'))).toEqual(['true', 'false', 'false', 'false']);
    expect(props.activeId).toBe(o[0].id);
    press('ArrowDown');
    expect(opts().map((x) => x.getAttribute('aria-selected'))).toEqual(['false', 'true', 'false', 'false']);
    expect(props.activeId).toBe(o[1].id);
    expect(o[2].getAttribute('aria-disabled')).toBe('true');
    // 활성 줄은 목록 안에 실제로 있다(aria-activedescendant가 가리킬 수 있다)
    expect(l.querySelector(`[id="${props.activeId}"]`)).not.toBeNull();
  });

  test('keyboard: arrows wrap and skip disabled, Home/End', () => {
    const { opts, press, props } = setup();
    const id = (i: number) => opts()[i].id;
    press('ArrowDown'); // bold → size
    press('ArrowDown'); // size → (off 건너뜀) → center
    expect(props.activeId).toBe(id(3));
    press('ArrowDown'); // 돌아가기
    expect(props.activeId).toBe(id(0));
    press('ArrowUp');
    expect(props.activeId).toBe(id(3));
    press('Home');
    expect(props.activeId).toBe(id(0));
    press('End');
    expect(props.activeId).toBe(id(3));
  });

  test('enter picks, esc closes, others pass through', () => {
    const { press, picks, closes } = setup();
    press('ArrowDown');
    const r = press('Enter');
    expect(r).toEqual({ used: true, prevented: true });
    expect(picks).toEqual(['size']);
    expect(closes()).toBe(0);
    expect(press('Escape')).toEqual({ used: true, prevented: true });
    expect(closes()).toBe(1);
    // 목록이 먹지 않는 글쇠
    expect(press('a')).toEqual({ used: false, prevented: false });
    expect(press('ArrowLeft').used).toBe(false);
    expect(press('Tab').used).toBe(false);
    expect(press('ArrowDown', { ctrlKey: true }).used).toBe(false);
    expect(press('Enter', { altKey: true }).used).toBe(false);
    expect(picks).toEqual(['size']);
  });

  test('click picks; disabled does not; mousedown keeps input focus', () => {
    const { opts, picks } = setup();
    opts()[3].click();
    flushSync();
    opts()[2].click();
    flushSync();
    expect(picks).toEqual(['center']);
    const md = new MouseEvent('mousedown', { bubbles: true, cancelable: true });
    opts()[0].dispatchEvent(md);
    expect(md.defaultPrevented).toBe(true);
  });

  test('hover moves the active row (not onto disabled)', () => {
    const { opts, props } = setup();
    opts()[1].dispatchEvent(new MouseEvent('mousemove', { bubbles: true }));
    flushSync();
    expect(props.activeId).toBe(opts()[1].id);
    opts()[2].dispatchEvent(new MouseEvent('mousemove', { bubbles: true }));
    flushSync();
    expect(props.activeId).toBe(opts()[1].id);
  });

  test('row shows name hint keys value', () => {
    const { opts } = setup();
    const r = opts()[1];
    expect(r.querySelector('.name')?.textContent).toBe('/크기');
    expect(r.querySelector('.hint')?.textContent).toBe('1~4096pt');
    expect(r.querySelector('.keys')?.textContent).toBe('Alt+Shift+E');
    expect(r.querySelector('.keys')?.classList.contains('keycap')).toBe(true);
    expect(r.querySelector('.value')?.textContent).toBe('12pt');
    // 없는 칸은 만들지 않는다
    const c = opts()[3];
    expect(c.querySelector('.hint')).toBeNull();
    expect(c.querySelector('.value')).toBeNull();
  });

  test('query filters (prefix first) and resets active to first enabled', () => {
    const { opts, props, press } = setup();
    press('End');
    props.query = '/가';
    flushSync();
    expect(opts().map((o) => o.getAttribute('data-id'))).toEqual(['center']);
    expect(props.activeId).toBe(opts()[0].id);
    props.query = '/글';
    flushSync();
    // 맞는 줄이 모두 꺼짐 → 고른 줄 없음, Enter는 먹지 않는다
    expect(props.activeId).toBeNull();
    expect(press('Enter').used).toBe(false);
    expect(press('ArrowDown').used).toBe(true);
  });

  test('꺼진 명령의 이름을 끝까지 치면 비슷한 이름의 명령을 고르지 않는다', () => {
    const items = [{ id: 'drop', name: '각주지우기' }, { id: 'make', name: '각주', disabled: true }];
    const { props, press, picks } = setup({ items, query: '/각' });
    expect(props.activeId).toBe('cl-drop');
    props.query = '/각주';
    flushSync();
    expect([props.activeId, press('Enter').used, picks]).toEqual([null, false, []]);
    // 화살표로 골라 내는 것은 된다.
    press('ArrowDown');
    expect([press('Enter').used, picks]).toEqual([true, ['drop']]);
  });

  test('no match renders nothing and lets keys through', () => {
    const { list, press, props } = setup({ query: '/없는명령' });
    expect(list()).toBeNull();
    expect(props.activeId).toBeNull();
    expect(press('Escape').used).toBe(false);
    expect(press('ArrowDown').used).toBe(false);
  });

  test('places above bar, below when no room (inline style)', () => {
    const a = setup();
    const up = a.list()!;
    expect(parseFloat(up.style.top) + parseFloat(up.style.height) + 8).toBe(700);
    expect(up.classList.contains('below')).toBe(false);
    a.props.anchor = { left: 100, top: 20, width: 400, height: 48 };
    flushSync();
    const dn = a.list()!;
    expect(dn.classList.contains('below')).toBe(true);
    expect(parseFloat(dn.style.top)).toBe(20 + 48 + 8);
  });

  test('many rows: height capped at 8 rows, list scrolls', () => {
    const many = Array.from({ length: 30 }, (_, i) => ({ id: `c${i}`, name: `명령${i}` }));
    const { list, opts } = setup({ items: many });
    expect(opts().length).toBe(30);
    expect(parseFloat(list()!.style.height)).toBe(8 * 36 + 12);
  });

  test('moving selection scrolls it into view without smooth motion', () => {
    const calls: unknown[] = [];
    const proto = HTMLElement.prototype as unknown as { scrollIntoView?: (a?: unknown) => void };
    const prev = proto.scrollIntoView;
    proto.scrollIntoView = (a) => void calls.push(a);
    try {
      const { press } = setup();
      calls.length = 0;
      press('ArrowDown');
      expect(calls.length).toBeGreaterThan(0);
      for (const c of calls) expect((c as { behavior?: string }).behavior).not.toBe('smooth');
    } finally {
      proto.scrollIntoView = prev;
    }
  });

  test('visible focus mark and no motion under reduced-motion (source)', () => {
    const src = source;
    expect(src).toMatch(/\.row\.active\s*\{[^}]*outline:\s*2px solid var\(--accent\)/);
    // 전환은 움직임 줄이기를 켜지 않았을 때만 정의한다
    const css = src.slice(src.indexOf('<style>'));
    const withoutOk = css.replace(/@media \(prefers-reduced-motion: no-preference\)\s*\{[\s\S]*?\n  \}\n/, '');
    expect(withoutOk).not.toMatch(/transition|animation/);
    expect(css).toMatch(/prefers-reduced-motion: no-preference/);
  });

  test('theme tokens only, no literal colors', () => {
    const src = source;
    const css = src.slice(src.indexOf('<style>'));
    expect(css).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    expect(css).not.toMatch(/\brgba?\(/);
    for (const t of ['--sub', '--accent', '--text']) expect(css).toContain(t);
    // 유리판·테두리·키캡은 전역 .glass.card(--glass-card, --stroke-*)와 .keycap(--keycap)에서 온다
    expect(src).toContain('glass card');
    expect(src).toContain('keycap');
  });

  test('listbox is not tabbable and rows do not steal focus', () => {
    const { list, opts } = setup();
    expect(list()!.tabIndex).toBe(-1);
    expect(opts().every((o) => o.tabIndex === -1)).toBe(true);
  });
});
