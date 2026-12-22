import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { EditCmd, PageSetup } from '../protocol';
import { EditorSession } from './editor.svelte';
import PageSetupTool from './PageSetupTool.svelte';
import source from './PageSetupTool.svelte?raw';
import { toHu } from './pageSetup';
import { PageSetupSession } from './pageSetupSession.svelte';
import { PAGE_SETUP_TEXT } from './pageSetupText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

type Cfg = Parameters<FakeBackend['configurePage']>[1];
async function setup(opts: { cfg?: Cfg; before?: Partial<Extract<EditCmd, { kind: 'SetPage' }>> } = {}) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  if (opts.before) {
    const { width, height, landscape, margins } = await fake.docPageSetup(id, 0);
    await fake.docEdit(id, [{ kind: 'SetPage', section: 0, width, height, landscape, margins, ...opts.before }]);
  }
  if (opts.cfg) fake.configurePage(id, opts.cfg);
  const said: string[] = [];
  const editor = new EditorSession(fake, id, (_r, pages) => session.revised(pages));
  editor.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
  await editor.idle();
  const session: PageSetupSession = new PageSetupSession(fake, id, editor, (m) => said.push(m));
  await session.open(0);
  fake.calls.length = 0;
  const target = document.createElement('div');
  document.body.append(target);
  const onclose = vi.fn();
  const comp = mount(PageSetupTool, { target, props: { session, editor, width: 1000, onclose } });
  cleanup.push(() => void unmount(comp), () => editor.dispose());
  await new Promise((r) => setTimeout(r, 30));
  flushSync();
  const tool = target.querySelector<HTMLElement>('[role="toolbar"]')!;
  const btn = (name: string) => [...tool.querySelectorAll('button')].find((b) => b.textContent!.trim() === name)!;
  const box = (name: string) => tool.querySelector<HTMLInputElement>(`input[aria-label="${name} 여백(mm)"]`)!;
  const on = () => [...tool.querySelectorAll('[aria-pressed="true"]')].map((b) => b.textContent!.trim());
  const boxes = () => [...tool.querySelectorAll('input')].map((i) => i.value);
  const note = () => tool.querySelector('.note')?.textContent ?? '';
  const settled = async () => {
    for (let i = 0; i < 40 && (session.chosen || !editor.quiet); i++) await new Promise((r) => setTimeout(r, 5));
    flushSync();
  };
  const sent = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds[0]);
  const now = (): Promise<PageSetup> => fake.docPageSetup(id, 0);
  return { fake, id, editor, session, tool, btn, box, on, boxes, note, settled, sent, now, onclose, said };
}
const key = (k: string, init: KeyboardEventInit = {}) => {
  const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
  document.activeElement!.dispatchEvent(e);
  flushSync();
  return e;
};
const type = (el: HTMLInputElement, text: string) => {
  el.focus();
  el.value = text;
  el.dispatchEvent(new InputEvent('input', { bubbles: true }));
  flushSync();
};

describe('용지 판', () => {
  test('고르면 바로 보이고 문서에 들어가며 판은 열려 있다. 커서는 그대로다', async () => {
    const { tool, btn, on, boxes, settled, now, editor, onclose } = await setup();
    expect(tool.getAttribute('aria-label')).toBe(PAGE_SETUP_TEXT.tool);
    expect([...tool.querySelectorAll('button')].map((b) => b.textContent!.trim())).toEqual(['A4', 'A3', 'B4', 'B5', 'A5', '레터', '세로', '가로']);
    expect(on()).toEqual(['A4', '세로']);
    expect(boxes()).toEqual(['20', '15', '30', '30']); // 위·아래·왼쪽·오른쪽
    const caret = editor.caret;
    btn('가로').click();
    flushSync();
    expect(on()).toEqual(['A4', '가로']); // 답을 기다리지 않는다
    await settled();
    expect(await now()).toMatchObject({ landscape: true, width: 59528 });
    btn('B5').click();
    expect(document.activeElement).toBe(btn('B5')); // 누른 칸에서 화살표가 이어진다
    await settled();
    expect(on()).toEqual(['B5', '가로']);
    expect(await now()).toMatchObject({ width: toHu(182), height: toHu(257), landscape: true });
    expect(editor.caret?.pos).toEqual(caret?.pos);
    expect(onclose).not.toHaveBeenCalled();
  });

  test('글쇠만으로: 탭 멈춤은 하나, 화살표로 칸을 옮기고 여백은 ↑↓로 1mm씩', async () => {
    const { tool, btn, box, settled, now, onclose } = await setup();
    expect(document.activeElement).toBe(btn('A4'));
    const stops = () => [...tool.querySelectorAll<HTMLElement>('button, input')].filter((b) => b.tabIndex === 0);
    expect(stops()).toEqual([btn('A4')]);
    key('ArrowRight');
    expect(document.activeElement).toBe(btn('A3'));
    key('End');
    expect(document.activeElement).toBe(box('오른쪽'));
    expect(stops()).toEqual([box('오른쪽')]);
    expect([box('오른쪽').selectionStart, box('오른쪽').selectionEnd]).toEqual([0, 2]); // 바로 새 숫자를 칠 수 있다
    expect(key('ArrowUp').defaultPrevented).toBe(true);
    expect(box('오른쪽').value).toBe('31');
    key('ArrowUp');
    key('ArrowDown');
    key('ArrowDown');
    key('ArrowDown');
    expect(box('오른쪽').value).toBe('29');
    await settled();
    expect((await now()).margins.right).toBe(toHu(29));
    // ←→는 칸 안에서는 글자 사이, 끝에서는 옆 칸.
    box('오른쪽').setSelectionRange(1, 1);
    expect(key('ArrowLeft').defaultPrevented).toBe(false);
    expect(document.activeElement).toBe(box('오른쪽'));
    box('오른쪽').setSelectionRange(0, 0);
    key('ArrowLeft');
    expect(document.activeElement).toBe(box('왼쪽'));
    expect(key('ArrowLeft').defaultPrevented).toBe(false); // 모두 골라진 채라 글자 쪽이 먼저다
    expect(key('Escape').defaultPrevented).toBe(true);
    expect(onclose.mock.calls).toEqual([[true]]);
  });

  test('여백은 쓰는 동안 문서를 고치지 않고 Enter나 칸을 떠날 때 넣는다', async () => {
    const { box, btn, boxes, settled, sent, now } = await setup();
    type(box('위'), '1');
    type(box('위'), '12.5');
    expect(sent()).toEqual([]);
    key('Enter');
    await settled();
    expect((await now()).margins.top).toBe(toHu(12.5));
    expect(box('위').value).toBe('12.5');
    type(box('아래'), '25 mm');
    btn('A5').focus();
    flushSync();
    await settled();
    expect((await now()).margins.bottom).toBe(toHu(25));
    expect(boxes()).toEqual(['12.5', '25', '30', '30']);
    const n = sent().length;
    // 숫자가 아니거나 그대로면 보내지 않고 칸을 되돌린다.
    for (const text of ['abc', '', '25']) {
      type(box('아래'), text);
      key('Enter');
      expect(box('아래').value, text).toBe('25');
    }
    await settled();
    expect(sent()).toHaveLength(n);
    // 너무 크면 본문이 30mm 남는 곳까지.
    type(box('왼쪽'), '900');
    key('Enter');
    await settled();
    const s = await now();
    expect(s.width - s.margins.left - s.margins.right).toBe(8504);
  });

  test('쓰다가 Esc는 버리고, 바깥을 누르면 넣고 닫는다. 여백 금은 바깥이 아니다', async () => {
    const a = await setup();
    type(a.box('위'), '10');
    key('Escape');
    await a.settled();
    expect(a.sent()).toEqual([]);
    expect(a.onclose.mock.calls).toEqual([[true]]);

    const b = await setup();
    type(b.box('위'), '10');
    const grip = document.createElement('div');
    grip.setAttribute('data-margin-grip', '');
    document.body.append(grip);
    grip.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    await b.settled();
    expect((await b.now()).margins.top).toBe(toHu(10));
    expect(b.onclose).not.toHaveBeenCalled();
    b.tool.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    expect(b.onclose).not.toHaveBeenCalled();
    // 판 안의 누름은 종이로 올라가지 않는다(편집면이 막으면 칸을 누를 수 없다).
    let up = 0;
    document.body.addEventListener('mousedown', () => up++, { once: true });
    b.box('위').dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
    expect(up).toBe(0);
    document.body.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    expect(b.onclose.mock.calls).toEqual([[false]]);
  });

  test('아는 종이가 아니면 크기를 글로 보인다', async () => {
    const { on, note, btn, settled } = await setup({ before: { height: toHu(330) } });
    expect(on()).toEqual(['세로']);
    expect(note()).toBe('210 × 330mm');
    expect(document.activeElement).toBe(btn('세로'));
    btn('가로').click();
    await settled();
    expect(note()).toBe('330 × 210mm');
    btn('A4').click();
    await settled();
    expect(note()).toBe('');
  });

  test('본문이 30mm보다 작아지는 종이는 고를 수 없다', async () => {
    const margins = { left: toHu(60), right: toHu(60), top: 5668, bottom: 4252, header: 4252, footer: 4252, gutter: 0 };
    const { btn, sent, settled } = await setup({ before: { margins } });
    expect(btn('A5').getAttribute('aria-disabled')).toBe('true');
    expect(btn('B5').getAttribute('aria-disabled')).toBeNull();
    btn('A5').click();
    await settled();
    expect(sent()).toEqual([]);
  });

  test('구역·넓은 표·잠김을 알림 줄로', async () => {
    const a = await setup({ cfg: (p) => ({ section: 1, sections: 3, wide: p.landscape ? 0 : 3 }) });
    expect(a.note()).toBe('2번째 구역만 바뀝니다본문보다 넓은 표가 3개 있습니다. 표는 그대로 두었습니다.');
    a.btn('가로').click();
    await a.settled();
    expect(a.note()).toBe('2번째 구역만 바뀝니다');
    expect(a.sent()[0]).toMatchObject({ section: 1 });

    const b = await setup({ cfg: { locked: true } });
    expect(b.note()).toBe('이 구역의 용지는 원본 그대로 지켜야 해서 바꿀 수 없습니다.');
    expect(b.tool.querySelector('button, input')).toBeNull();
    expect(document.activeElement).toBe(b.tool); // Esc를 듣는다
    key('Escape');
    expect(b.onclose.mock.calls).toEqual([[true]]);
  });

  test('맞쪽 제본의 짝수 쪽에서는 보이는 쪽의 왼쪽·오른쪽이다', async () => {
    const margins = { left: toHu(20), right: toHu(40), top: 5668, bottom: 4252, header: 4252, footer: 4252, gutter: 0 };
    const { boxes, box, settled, now } = await setup({ before: { margins }, cfg: { mirrored: true } });
    expect(boxes().slice(2)).toEqual(['40', '20']);
    type(box('왼쪽'), '35');
    key('Enter');
    await settled();
    expect((await now()).margins).toMatchObject({ left: toHu(20), right: toHu(35) });
  });

  test('거절되면 켜진 칸이 되돌아오고 까닭을 알린다', async () => {
    const { fake, btn, on, settled, said } = await setup();
    fake.rejectNextEdit('NOT_EDITABLE');
    btn('가로').click();
    flushSync();
    expect(on()).toEqual(['A4', '가로']);
    await settled();
    expect(on()).toEqual(['A4', '세로']);
    expect(said).toEqual([PAGE_SETUP_TEXT.refused]);
  });

  test('판 안에서 되돌리고 다시 한다. 숫자를 쓰는 중에는 그 칸의 되돌리기다', async () => {
    const { btn, box, on, settled } = await setup();
    btn('가로').click();
    await settled();
    expect(key('z', { ctrlKey: true }).defaultPrevented).toBe(true);
    await settled();
    await new Promise((r) => setTimeout(r, 20));
    flushSync();
    expect(on()).toEqual(['A4', '세로']);
    key('z', { ctrlKey: true, shiftKey: true });
    await settled();
    await new Promise((r) => setTimeout(r, 20));
    flushSync();
    expect(on()).toEqual(['A4', '가로']);
    type(box('위'), '3');
    expect(key('z', { ctrlKey: true }).defaultPrevented).toBe(false);
  });
});

test('색은 토큰만 쓴다', () => {
  const css = source.slice(source.indexOf('<style>'));
  expect(css).not.toMatch(/#[0-9a-f]{3,8}\b|rgba?\(|hsla?\(/i);
});
