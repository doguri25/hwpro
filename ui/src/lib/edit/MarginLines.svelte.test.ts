import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { EditCmd } from '../protocol';
import { EditorSession } from './editor.svelte';
import MarginLines from './MarginLines.svelte';
import source from './MarginLines.svelte?raw';
import { HU_PER_MM, toHu } from './pageSetup';
import { PageSetupSession } from './pageSetupSession.svelte';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

/** 한 쪽을 배율 2로 (10, 20)에 둔다. 화면 px에서 1mm = 2 × 96 / 25.4. */
const SCALE = 2;
const MM = (SCALE * HU_PER_MM) / 75;
type Cfg = Parameters<FakeBackend['configurePage']>[1];

async function setup(opts: { cfg?: Cfg; all?: boolean } = {}) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다']).docId;
  if (opts.cfg) fake.configurePage(id, opts.cfg);
  const editor = new EditorSession(fake, id, (_r, pages) => session.revised(pages));
  const session: PageSetupSession = new PageSetupSession(fake, id, editor, () => {});
  await session.want([0]);
  if (opts.all) await session.open(0);
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(MarginLines, {
    target,
    props: {
      places: [{ page: 0, left: 10, top: 20, scale: SCALE, width: 794 * SCALE, height: 1123 * SCALE }], pages: [0], session,
      view: { left: 0, top: 0, width: 1700, height: 900 }, all: opts.all ?? false,
    },
  });
  cleanup.push(() => void unmount(comp), () => editor.dispose());
  flushSync();
  const grip = (side: string) => target.querySelector<HTMLElement>(`[data-testid="margin-grip"][data-side="${side}"]`)!;
  const line = (side: string) => target.querySelector<HTMLElement>(`[data-testid="margin-line"][data-side="${side}"]`)!;
  const tag = () => target.querySelector('[data-testid="margin-tag"]')?.textContent ?? null;
  const px = (el: HTMLElement) => ['left', 'top', 'width', 'height'].map((k) => parseFloat(el.style.getPropertyValue(k)));
  const sent = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  const settled = async () => {
    for (let i = 0; i < 40 && (session.chosen || !editor.quiet); i++) await new Promise((r) => setTimeout(r, 5));
    flushSync();
  };
  return { fake, id, editor, session, target, grip, line, tag, px, sent, settled };
}
const fire = (el: EventTarget, name: string, init: MouseEventInit = {}) => {
  const e = new MouseEvent(name, { bubbles: true, cancelable: true, button: 0, ...init });
  el.dispatchEvent(e);
  flushSync();
  return e;
};
const press = (k: string, type = 'keydown') => {
  const e = new KeyboardEvent(type, { key: k, bubbles: true, cancelable: true });
  document.body.dispatchEvent(e);
  flushSync();
  return e;
};

describe('여백 금', () => {
  test('띠는 본문 상자의 바깥쪽 8px뿐이다', async () => {
    const { grip, px } = await setup();
    const x = 10 + (8504 / 75) * SCALE;
    const y = 20 + (9920 / 75) * SCALE;
    const w = (42520 / 75) * SCALE;
    const h = (65764 / 75) * SCALE;
    const near = (v: number[]) => v.map((n) => expect.closeTo(n, 1));
    expect(px(grip('left'))).toEqual(near([x - 8, y, 8, h]));
    expect(px(grip('right'))).toEqual(near([x + w, y, 8, h]));
    expect(px(grip('top'))).toEqual(near([x, y - 8, w, 8]));
    expect(px(grip('bottom'))).toEqual(near([x, y + h, w, 8]));
  });

  test('끄는 동안은 금과 딱지만 움직이고 놓으면 한 번 보낸다', async () => {
    const { grip, line, tag, px, sent, settled, session } = await setup();
    const at = px(line('left'))[0];
    const down = fire(grip('left'), 'pointerdown', { clientX: 300, clientY: 400 });
    expect(down.defaultPrevented).toBe(true); // 초점과 편집면은 그대로
    expect(line('left').dataset.on).toBe('true');
    expect(tag()).toBe('왼쪽 30mm');
    fire(window, 'pointermove', { clientX: 300 - 10.2 * MM, clientY: 420, buttons: 1 });
    expect(tag()).toBe('왼쪽 20mm');
    expect(px(line('left'))[0] - at).toBeCloseTo(-10 * MM, 0);
    fire(window, 'pointermove', { clientX: 300 - 7 * MM, clientY: 420, buttons: 1 });
    expect(sent()).toEqual([]);
    fire(window, 'pointerup', { clientX: 300 - 10 * MM, clientY: 420 });
    expect(tag()).toBeNull();
    expect(px(line('left'))[0] - at).toBeCloseTo(-10 * MM, 0); // 답을 기다리는 동안에도 놓은 자리
    await settled();
    expect(sent()).toEqual([[expect.objectContaining({ kind: 'SetPage', section: 0, margins: expect.objectContaining({ left: toHu(20), right: 8504 }) })]]);
    expect(session.at(0)!.margins.left).toBe(toHu(20));
    expect(px(line('left'))[0] - at).toBeCloseTo(-10 * MM, 0);
  });

  test('안쪽으로 끌면 커지고, 위·아래는 제 값만 바꾼다', async () => {
    const { grip, sent, settled } = await setup();
    const drag = async (side: string, dx: number, dy: number) => {
      fire(grip(side), 'pointerdown', { clientX: 300, clientY: 400 });
      fire(window, 'pointermove', { clientX: 300 + dx * MM, clientY: 400 + dy * MM, buttons: 1 });
      fire(window, 'pointerup', { clientX: 300 + dx * MM, clientY: 400 + dy * MM });
      await settled();
      const c = sent().at(-1)![0];
      return c.kind === 'SetPage' ? c.margins : null;
    };
    const base = { left: 8504, right: 8504, top: 5668, bottom: 4252, header: 4252, footer: 4252, gutter: 0 };
    expect(await drag('right', -5, 50)).toEqual({ ...base, right: toHu(35) });
    expect(await drag('top', 50, -5)).toEqual({ ...base, right: toHu(35), top: toHu(15) });
    expect(await drag('bottom', 0, -5)).toEqual({ ...base, right: toHu(35), top: toHu(15), bottom: toHu(20) });
  });

  test('Alt는 누르고 떼는 대로 0.1mm·1mm로 붙는다', async () => {
    const { grip, tag } = await setup();
    fire(grip('left'), 'pointerdown', { clientX: 300, clientY: 400 });
    fire(window, 'pointermove', { clientX: 300 - 3.3 * MM, clientY: 400, buttons: 1 });
    expect(tag()).toBe('왼쪽 27mm');
    expect(press('Alt').defaultPrevented).toBe(true);
    expect(tag()).toBe('왼쪽 26.7mm');
    press('Alt', 'keyup');
    expect(tag()).toBe('왼쪽 27mm');
    fire(window, 'pointermove', { clientX: 300 - 3.3 * MM, clientY: 400, buttons: 1, altKey: true });
    expect(tag()).toBe('왼쪽 26.7mm');
  });

  test('0과 본문 30mm에서 멈춘다', async () => {
    const { grip, tag } = await setup();
    fire(grip('left'), 'pointerdown', { clientX: 300, clientY: 400 });
    fire(window, 'pointermove', { clientX: 300 - 400 * MM, clientY: 400, buttons: 1 });
    expect(tag()).toBe('왼쪽 0mm');
    fire(window, 'pointermove', { clientX: 300 + 400 * MM, clientY: 400, buttons: 1 });
    expect(tag()).toBe('왼쪽 150mm'); // 210 − 30 − 30
  });

  test('Esc·포인터 취소·제자리는 아무 일도 없다', async () => {
    const { grip, line, tag, px, sent, settled } = await setup();
    const at = px(line('left'));
    const start = () => {
      fire(grip('left'), 'pointerdown', { clientX: 300, clientY: 400 });
      fire(window, 'pointermove', { clientX: 200, clientY: 400, buttons: 1 });
      expect(tag()).not.toBeNull();
    };
    const back = () => {
      expect(tag()).toBeNull();
      expect(px(line('left'))).toEqual(at);
    };
    start();
    const heard: string[] = [];
    const hear = (e: Event) => heard.push((e as KeyboardEvent).key);
    document.body.addEventListener('keydown', hear);
    expect(press('Escape').defaultPrevented).toBe(true);
    expect(heard).toEqual([]); // 판이나 편집면의 Esc가 되지 않는다
    document.body.removeEventListener('keydown', hear);
    back();
    fire(window, 'pointerup', { clientX: 200, clientY: 400 });
    start();
    fire(window, 'pointercancel');
    back();
    fire(grip('left'), 'pointerdown', { clientX: 300, clientY: 400 });
    fire(window, 'pointerup', { clientX: 301, clientY: 400 });
    fire(grip('left'), 'pointerdown', { clientX: 300, clientY: 400, button: 2 });
    expect(tag()).toBeNull();
    await settled();
    expect(sent()).toEqual([]);
  });

  test('맞쪽 제본의 짝수 쪽: 왼쪽 금은 오른쪽 여백 값을 바꾼다', async () => {
    const { grip, tag, sent, settled } = await setup({ cfg: { mirrored: true } });
    fire(grip('left'), 'pointerdown', { clientX: 300, clientY: 400 });
    fire(window, 'pointermove', { clientX: 300 - 10 * MM, clientY: 400, buttons: 1 });
    expect(tag()).toBe('왼쪽 20mm');
    fire(window, 'pointerup', { clientX: 300 - 10 * MM, clientY: 400 });
    await settled();
    expect(sent()[0][0]).toMatchObject({ margins: { left: 8504, right: toHu(20) } });
  });

  test('잠긴 구역에는 없고, 판이 열려 있으면 네 변이 옅게 보인다', async () => {
    expect((await setup({ cfg: { locked: true } })).target.querySelector('[data-testid^="margin-"]')).toBeNull();
    const { target } = await setup({ all: true });
    expect(target.querySelectorAll('.line.faint')).toHaveLength(4);
    expect((await setup()).target.querySelectorAll('.line.faint')).toHaveLength(0);
  });

  test('끄는 사이 문서가 바뀌면 끌기를 버린다', async () => {
    const { grip, tag, editor, sent } = await setup();
    fire(grip('left'), 'pointerdown', { clientX: 300, clientY: 400 });
    fire(window, 'pointermove', { clientX: 200, clientY: 400, buttons: 1 });
    editor.dispatch({ kind: 'type', text: 'a' });
    await editor.idle();
    flushSync();
    expect(tag()).toBeNull();
    fire(window, 'pointerup', { clientX: 200, clientY: 400 });
    await editor.idle();
    expect(sent().flat().some((c) => c.kind === 'SetPage')).toBe(false);
  });
});

test('색은 토큰만 쓴다', () => {
  const css = source.slice(source.indexOf('<style>'));
  expect(css).not.toMatch(/#[0-9a-f]{3,8}\b|rgba?\(|hsla?\(/i);
});
