// 종이의 오른쪽 단추 메뉴: 편집면과 함께 띄워 안팎·사라짐·타자·클립보드를 본다.
import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend, FAKE_MODEL } from '../backend.fake';
import { EditorSession } from './editor.svelte';
import EditSurface from './EditSurface.svelte';
import type { PagePlace } from './geometry';
import PaperMenu from './PaperMenu.svelte';
import { PAPER_MENU_TEXT as T } from './paperMenuText';

const places: PagePlace[] = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
let cleanup: (() => void)[] = [];
let clipboard = { text: '' as string, writeText: vi.fn(), readText: vi.fn() };
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function setup(paras: string[], opts: { viewOnly?: boolean; isMac?: boolean; blocked?: boolean } = {}) {
  clipboard = {
    text: '',
    writeText: vi.fn(async (t: string) => void (clipboard.text = t)),
    readText: vi.fn(async () => clipboard.text),
  };
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: clipboard });
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', paras).docId;
  const editor = new EditorSession(fake, id, () => {});
  editor.dispatch({ kind: 'move', motion: 'docStart', extend: false });
  await editor.idle();
  const scroller = document.createElement('div');
  document.body.append(scroller);
  const said: string[] = [];
  let surface: ReturnType<typeof EditSurface> | undefined;
  if (!opts.viewOnly) {
    surface = mount(EditSurface, { target: scroller, props: { editor, backend: fake, docId: id, places, scroller, isMac: !!opts.isMac } }) as never;
    cleanup.push(() => void unmount(surface!));
  }
  const menu = mount(PaperMenu, {
    target: scroller,
    props: {
      editor: opts.viewOnly ? null : editor,
      docId: id,
      backend: fake,
      places,
      scroller,
      view: { left: 0, top: 0, width: 800, height: 600 },
      surface: () => surface,
      isMac: !!opts.isMac,
      blocked: !!opts.blocked,
      say: (m: string) => said.push(m),
    },
  });
  flushSync();
  cleanup.push(() => void unmount(menu), () => editor.dispose());
  const ta = scroller.querySelector('textarea')!;
  return { fake, id, editor, scroller, ta, said };
}

/** `para`째 줄의 `col`째 글자 앞(쪽 px = 화면 px). */
const at = (col: number, para = 0) => ({
  clientX: FAKE_MODEL.originX + col * FAKE_MODEL.charWidth + 1,
  clientY: FAKE_MODEL.originY + para * FAKE_MODEL.lineHeight + 2,
});
const bar = () => document.querySelector('[role="toolbar"][aria-label="편집 메뉴"]');
const item = (label: string) => [...bar()!.querySelectorAll('button')].find((b) => b.textContent === label)!;
const off = () => [...bar()!.querySelectorAll('button[aria-disabled="true"]')].map((b) => b.textContent);
async function settle(editor: EditorSession) {
  for (let i = 0; i < 4; i++) {
    await editor.idle();
    await new Promise((r) => setTimeout(r, 0));
    flushSync();
  }
}
async function rightClick(scroller: HTMLElement, editor: EditorSession, p: { clientX: number; clientY: number }) {
  const init = { ...p, button: 2, bubbles: true, cancelable: true };
  scroller.dispatchEvent(new PointerEvent('pointerdown', init));
  scroller.dispatchEvent(new MouseEvent('mousedown', init));
  const e = new MouseEvent('contextmenu', init);
  scroller.dispatchEvent(e);
  await settle(editor);
  return e;
}
async function choose(editor: EditorSession, label: string) {
  item(label).click();
  await settle(editor);
}
function typed(ta: HTMLElement, data: string) {
  ta.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }));
}
/** 첫 줄의 0..n을 고른다. */
async function select(editor: EditorSession, n: number) {
  for (let i = 0; i < n; i++) editor.dispatch({ kind: 'move', motion: 'right', extend: true });
  await settle(editor);
}

describe('PaperMenu', () => {
  test('고른 글 안이면 그대로 두고, 밖이면 커서를 옮긴다', async () => {
    const { scroller, editor, ta } = await setup(['가나다라마바']);
    await select(editor, 3);
    const e = await rightClick(scroller, editor, at(1));
    expect(e.defaultPrevented).toBe(true);
    expect(off()).toEqual([]);
    expect(editor.hasSelection).toBe(true);
    expect(document.activeElement).toBe(ta);
    await rightClick(scroller, editor, at(5));
    expect(editor.hasSelection).toBe(false);
    expect(editor.caret?.pos.offset).toBe(5);
    expect(off()).toEqual([T.cut, T.copy]);
  });

  test('종이 밖은 커서를 옮기지 않는다', async () => {
    const { scroller, editor } = await setup(['가나다']);
    await rightClick(scroller, editor, { clientX: 900, clientY: 2000 });
    expect(bar()).not.toBeNull();
    expect(editor.caret?.pos.offset).toBe(0);
  });

  test('뜬 동안에도, 사라진 뒤에도 바로 칠 수 있다', async () => {
    const { scroller, editor, ta, fake, id } = await setup(['가나']);
    await rightClick(scroller, editor, at(2));
    expect(document.activeElement).toBe(ta);
    typed(ta, '다');
    await settle(editor);
    expect(bar()).toBeNull();
    expect(fake.textOf(id)).toEqual(['가나다']);
  });

  const gone: [string, (s: { scroller: HTMLElement; ta: HTMLElement; editor: EditorSession }) => void][] = [
    ['Esc', ({ ta }) => ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }))],
    ['다른 곳 누르기', () => document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))],
    ['글쇠', ({ ta }) => ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true, cancelable: true }))],
    ['커서 이동', ({ editor }) => editor.dispatch({ kind: 'move', motion: 'right', extend: false })],
    ['굴리기(휠)', ({ scroller }) => scroller.dispatchEvent(new WheelEvent('wheel', { bubbles: true }))],
    ['스크롤', ({ scroller }) => { scroller.scrollTop = 40; scroller.dispatchEvent(new Event('scroll')); }],
    ['창 초점 잃기', () => window.dispatchEvent(new Event('blur'))],
  ];
  test.each(gone)('%s에 사라진다', async (_name, act) => {
    const s = await setup(['가나다']);
    await rightClick(s.scroller, s.editor, at(1));
    expect(bar()).not.toBeNull();
    act(s);
    await settle(s.editor);
    expect(bar()).toBeNull();
    expect(document.activeElement).toBe(s.ta);
  });

  test('Shift+F10·메뉴 키는 첫 켜진 항목에 초점, Esc면 종이로', async () => {
    for (const init of [{ key: 'F10', shiftKey: true }, { key: 'ContextMenu' }]) {
      const { editor, ta } = await setup(['가나']);
      const e = new KeyboardEvent('keydown', { ...init, bubbles: true, cancelable: true });
      ta.dispatchEvent(e);
      await settle(editor);
      expect(e.defaultPrevented).toBe(true);
      expect(document.activeElement).toBe(item(T.paste));
      document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
      await settle(editor);
      expect(bar()).toBeNull();
      expect(document.activeElement).toBe(ta);
      cleanup.forEach((f) => f());
      cleanup = [];
      document.body.innerHTML = '';
    }
  });

  test('띠에 초점이 있을 때 친 글쇠는 편집면으로 돌아간다', async () => {
    const { editor, ta } = await setup(['가나']);
    ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'ContextMenu', bubbles: true, cancelable: true }));
    await settle(editor);
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true, cancelable: true }));
    await settle(editor);
    expect(bar()).toBeNull();
    expect(document.activeElement).toBe(ta);
  });

  test('조합 중이던 한글은 확정된다', async () => {
    const { scroller, editor, ta, fake, id } = await setup(['가']);
    ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '한' }));
    await rightClick(scroller, editor, at(1));
    expect(fake.committedTextOf(id)).toEqual(['한가']);
    expect(bar()).not.toBeNull();
  });

  test('복사·잘라내기·붙여넣기·모두 고르기, 붙여넣기 뒤에 친 글은 그 뒤에', async () => {
    const { scroller, editor, ta, fake, id } = await setup(['가나다라']);
    await select(editor, 2);
    await rightClick(scroller, editor, at(1));
    await choose(editor, T.cut);
    expect(clipboard.text).toBe('가나');
    expect(fake.textOf(id)).toEqual(['다라']);
    await rightClick(scroller, editor, at(2));
    item(T.paste).click();
    typed(ta, '끝');
    await settle(editor);
    expect(fake.textOf(id)).toEqual(['다라가나끝']);
    await rightClick(scroller, editor, at(0));
    await choose(editor, T.selectAll);
    expect(editor.hasSelection).toBe(true);
    await rightClick(scroller, editor, at(1));
    await choose(editor, T.copy);
    expect(clipboard.text).toBe('다라가나끝');
    expect(fake.textOf(id)).toEqual(['다라가나끝']);
  });

  test('클립보드에 못 쓰면 지우지 않고 알린다', async () => {
    const { scroller, editor, fake, id, said } = await setup(['가나다']);
    await select(editor, 2);
    clipboard.writeText.mockRejectedValue(new Error('no'));
    await rightClick(scroller, editor, at(1));
    await choose(editor, T.cut);
    expect(fake.textOf(id)).toEqual(['가나다']);
    expect(said).toEqual([T.copyFailed]);
  });

  test('붙일 글이 없으면 알리고 고른 글을 두며, 맥은 Cmd+V', async () => {
    for (const [isMac, keys] of [[false, 'Ctrl+V'], [true, 'Cmd+V']] as const) {
      const { scroller, editor, fake, id, said } = await setup(['가나다'], { isMac });
      await select(editor, 2);
      await rightClick(scroller, editor, at(1));
      await choose(editor, T.paste);
      expect(fake.textOf(id)).toEqual(['가나다']);
      expect(said).toEqual([`붙일 글이 없습니다. 그림은 ${keys}로 넣어 주세요`]);
      expect(editor.error).toBeNull();
      cleanup.forEach((f) => f());
      cleanup = [];
      document.body.innerHTML = '';
    }
  });

  test('고칠 수 없는 문서는 모두 꺼지고, 막혀 있으면 뜨지 않는다', async () => {
    const a = await setup(['가'], { viewOnly: true });
    await rightClick(a.scroller, a.editor, at(0));
    expect(off()).toEqual([T.cut, T.copy, T.paste, T.selectAll]);
    cleanup.forEach((f) => f());
    cleanup = [];
    document.body.innerHTML = '';
    const b = await setup(['가'], { blocked: true });
    await rightClick(b.scroller, b.editor, at(0));
    expect(bar()).toBeNull();
  });
});
