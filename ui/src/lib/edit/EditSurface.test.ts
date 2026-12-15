import { afterEach, describe, expect, test } from 'vitest';
// mount가 되려면 vitest 설정에 resolve.conditions: ['browser']가 있어야 한다(없으면 서버판 svelte로 풀린다).
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from './editor.svelte';
import EditSurface from './EditSurface.svelte';
import type { PagePlace } from './geometry';

const places: PagePlace[] = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function setup(paras: string[], isMac = false) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', paras).docId;
  const editor = new EditorSession(fake, id, () => {});
  editor.dispatch({ kind: 'move', motion: 'docStart', extend: false });
  await editor.idle();
  const scroller = document.createElement('div');
  document.body.append(scroller);
  const comp = mount(EditSurface, { target: scroller, props: { editor, backend: fake, docId: id, places, scroller, isMac } });
  flushSync();
  cleanup.push(() => void unmount(comp), () => editor.dispose());
  const ta = scroller.querySelector('textarea')!;
  return { fake, id, editor, scroller, ta };
}

function key(ta: HTMLElement, k: string, init: KeyboardEventInit = {}) {
  const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
  ta.dispatchEvent(e);
  return e;
}
function typed(ta: HTMLElement, data: string) {
  const e = new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true });
  ta.dispatchEvent(e);
  return e;
}
function clip(type: 'paste' | 'copy' | 'cut', data: Record<string, string> | null = {}) {
  const e = new Event(type, { bubbles: true, cancelable: true });
  const store: Record<string, string> = { ...(data ?? {}) };
  Object.defineProperty(e, 'clipboardData', {
    value: data === null ? null : { getData: (t: string) => store[t] ?? '', setData: (t: string, v: string) => (store[t] = v) },
  });
  return { e, store };
}

describe('EditSurface', () => {
  test('hidden textarea is labelled, not aria-hidden', async () => {
    const { ta } = await setup(['']);
    expect(ta.getAttribute('aria-label')).toBe('문서 편집');
    expect(ta.closest('[aria-hidden="true"]')).toBeNull();
  });

  test('beforeinput insertText goes into the document', async () => {
    const { ta, fake, id, editor } = await setup(['']);
    const e = typed(ta, 'a');
    expect(e.defaultPrevented).toBe(true);
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['a']);
  });

  test('composition commits exactly once', async () => {
    const { ta, fake, id, editor } = await setup(['']);
    ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '하' }));
    ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '한' }));
    expect(editor.composing).toBe('한');
    // ibus: 빈 끝 뒤에 진짜 끝
    ta.dispatchEvent(new CompositionEvent('compositionend', { data: '' }));
    ta.dispatchEvent(new CompositionEvent('compositionend', { data: '한' }));
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['한']);
    expect(editor.composing).toBe('');
    expect(ta.value).toBe('');
  });

  test('Enter splits and Backspace joins', async () => {
    const { ta, fake, id, editor } = await setup(['가나']);
    editor.dispatch({ kind: 'move', motion: 'lineEnd', extend: false });
    await editor.idle();
    const e = key(ta, 'Enter');
    expect(e.defaultPrevented).toBe(true);
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['가나', '']);
    key(ta, 'Backspace');
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['가나']);
    key(ta, 'Backspace');
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['가']);
  });

  test('Ctrl+Z undoes and Ctrl+Shift+Z redoes', async () => {
    const { ta, fake, id, editor } = await setup(['']);
    typed(ta, 'a');
    await editor.idle();
    key(ta, 'z', { ctrlKey: true });
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['']);
    key(ta, 'Z', { ctrlKey: true, shiftKey: true });
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['a']);
  });

  test('paste inserts multiple lines in one request', async () => {
    const { ta, fake, id, editor } = await setup(['']);
    const { e } = clip('paste', { 'text/plain': '가\r\n나\r다' });
    ta.dispatchEvent(e);
    expect(e.defaultPrevented).toBe(true);
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['가', '나', '다']);
    expect(fake.calls.filter((c) => c.name === 'doc_edit')).toHaveLength(1);
  });

  test('copy sets plain text from the selection, cut also erases it', async () => {
    const { ta, fake, id, editor } = await setup(['가나다']);
    editor.dispatch({ kind: 'move', motion: 'lineEnd', extend: true });
    await editor.idle();
    expect(editor.selectionText).toBe('가나다');
    const c = clip('copy');
    ta.dispatchEvent(c.e);
    expect(c.e.defaultPrevented).toBe(true);
    expect(c.store['text/plain']).toBe('가나다');
    expect(fake.textOf(id)).toEqual(['가나다']);
    const x = clip('cut');
    ta.dispatchEvent(x.e);
    await editor.idle();
    expect(x.store['text/plain']).toBe('가나다');
    expect(fake.textOf(id)).toEqual(['']);
  });

  test('copy without selection is left alone', async () => {
    const { ta } = await setup(['가']);
    const c = clip('copy');
    ta.dispatchEvent(c.e);
    expect(c.e.defaultPrevented).toBe(false);
  });

  test('Ctrl+C keydown is not prevented; window shortcuts bubble', async () => {
    const { ta } = await setup(['']);
    expect(key(ta, 'c', { ctrlKey: true }).defaultPrevented).toBe(false);
    for (const k of ['w', 'o', '1', '=']) expect(key(ta, k, { ctrlKey: true }).defaultPrevented).toBe(false);
    expect(key(ta, 'Tab', { ctrlKey: true }).defaultPrevented).toBe(false);
  });

  test('handled keys do not reach the window handler', async () => {
    const { ta } = await setup(['']);
    let seen = 0;
    const h = () => seen++;
    window.addEventListener('keydown', h);
    cleanup.push(() => window.removeEventListener('keydown', h));
    key(ta, 'Enter');
    expect(seen).toBe(0);
    key(ta, 'w', { ctrlKey: true });
    expect(seen).toBe(1);
  });

  test('keys during composition are left alone', async () => {
    const { ta } = await setup(['']);
    ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    const e = key(ta, 'Enter', { isComposing: true });
    expect(e.defaultPrevented).toBe(false);
  });

  test('focus state is reported', async () => {
    const { ta, fake, id, editor, scroller } = await setup(['']);
    let focused = false;
    const s2 = document.createElement('div');
    document.body.append(s2);
    const comp = mount(EditSurface, {
      target: s2,
      props: {
        editor, backend: fake, docId: id, places, scroller: s2, isMac: false,
        get focused() { return focused; }, set focused(v: boolean) { focused = v; },
      },
    });
    cleanup.push(() => void unmount(comp));
    flushSync();
    const t2 = s2.querySelector('textarea')!;
    t2.focus();
    expect(focused).toBe(true);
    t2.blur();
    expect(focused).toBe(false);
    void ta; void scroller;
  });
});
