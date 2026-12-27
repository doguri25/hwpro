import { afterEach, describe, expect, test, vi } from 'vitest';
// mount가 되려면 vitest 설정에 resolve.conditions: ['browser']가 있어야 한다(없으면 서버판 svelte로 풀린다).
import { flushSync, mount, unmount } from 'svelte';
import { BackendError } from '../backend';
import { FAKE_MODEL, FakeBackend } from '../backend.fake';
import { EditorSession } from './editor.svelte';
import EditSurface from './EditSurface.svelte';
import type { PagePlace } from './geometry';
import type { EditCmd, Placement } from '../protocol';
import { PictureSession } from '../picture/pictureSession.svelte';
import PictureLayer from '../picture/PictureLayer.svelte';
import { insertAndSelect } from '../picture/pictureRoutes';
import ExitCard from '../chrome/ExitCard.svelte';
import { HANDLE_IDS, TOOL_ITEM_TEXT, TOOL_LABEL, handleLabel } from '../picture/pictureText';
import { cellAt } from '../table/grid';
import type { TableIntent } from '../table/tableKeys';
import { tableKey, type TableHost } from '../table/tableRoutes';
import { TableSession } from '../table/tableSession.svelte';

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
  return { fake, id, editor, scroller, ta, surface: comp as unknown as { stepAside(): void; commitComposition(force?: boolean): void } };
}

test('커서가 보이는 칸 밖이면 입력칸은 보이는 칸의 가까운 가장자리에 있다', async () => {
  const { editor, fake, id } = await setup(['가나']);
  const at = editor.caretRect!;
  const put = (view: { top: number; height: number } | undefined, on = places) => {
    const comp = mount(EditSurface, { target: document.body, props: { editor, backend: fake, docId: id, places: on, scroller: undefined, isMac: false, view } });
    flushSync();
    const { top } = document.body.querySelector<HTMLElement>(':scope > textarea')!.style;
    void unmount(comp);
    return parseFloat(top);
  };
  expect(put({ top: 0, height: 600 })).toBe(at.y);
  expect(put(undefined)).toBe(at.y);
  expect(put({ top: 2000, height: 600 })).toBe(2000);
  expect(put({ top: 0, height: at.y })).toBe(at.y - at.height);
  // 커서의 쪽이 놓이지 않았거나 창의 크기를 아직 모를 때
  expect(put({ top: 2000, height: 600 }, [])).toBe(2000);
  expect(put({ top: 0, height: 0 })).toBe(at.y);
});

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

/** 맥의 두벌식 흉내: 글자를 칸에 바로 넣고 그 자리를 고쳐 쓴다. 사건 차례는 scripts/mac-ime의 기록 그대로다. */
function kim(ta: HTMLTextAreaElement) {
  let at = 0;
  let now = '';
  const put = (inputType: string, data: string, from: number, to: number) => {
    const init = { inputType, data, bubbles: true };
    if (!ta.dispatchEvent(new InputEvent('beforeinput', { ...init, cancelable: true }))) return;
    ta.value = ta.value.slice(0, from) + data + ta.value.slice(to);
    ta.dispatchEvent(new InputEvent('input', init));
  };
  const fix = (data: string) => {
    put('insertReplacementText', data, at, at + now.length);
    now = data;
  };
  return {
    /** 음절 하나: 첫 자모를 넣고 나머지로 고쳐 쓴다. 글자마다 229 글쇠가 뒤따른다. */
    syllable(steps: string[]) {
      steps.forEach((data, i) => {
        if (i === 0) {
          at = ta.value.length;
          now = data;
          put('insertText', data, at, at);
        } else fix(data);
        key(ta, 'ㄱ', { keyCode: 229 });
      });
    },
    /** 음절을 끝맺는 글쇠: 같은 글자를 한 번 더 바꿔 넣은 뒤 진짜 글쇠가 온다. */
    end(k: string, keyCode: number, init: KeyboardEventInit = {}) {
      if (now !== '') fix(now);
      now = '';
      return key(ta, k, { keyCode, ...init });
    },
  };
}

describe('EditSurface', () => {
  test('hidden textarea is labelled, not aria-hidden', async () => {
    const { ta } = await setup(['']);
    expect(ta.getAttribute('aria-label')).toBe('문서 편집');
    expect(ta.closest('[aria-hidden="true"]')).toBeNull();
  });

  test('right button on the paper keeps typing in the document and leaves the caret where it was', async () => {
    const { ta, fake, id, editor, scroller } = await setup(['가나']);
    const other = document.createElement('input');
    document.body.append(other);
    const at = { clientX: 300, clientY: 300, button: 2, bubbles: true, cancelable: true };
    const before = editor.caret?.pos;
    other.focus();
    scroller.dispatchEvent(new PointerEvent('pointerdown', at));
    const down = new MouseEvent('mousedown', at);
    scroller.dispatchEvent(down);
    // 기본 동작을 막아야 초점이 스크롤 상자로 옮겨 가며 조합이 끊기지 않는다.
    expect(down.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(ta);
    // 맥의 웹뷰는 메뉴를 띄우기 전에 누른 낱말을 골라 초점을 뺀다.
    ta.blur();
    scroller.dispatchEvent(new MouseEvent('contextmenu', at));
    expect(document.activeElement).toBe(ta);
    await editor.idle();
    expect(editor.caret?.pos).toEqual(before);
    typed(ta, '다');
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['다가나']);
  });

  test('글이 들어갈 자리가 종이의 글로 옮겨 가면 입력칸으로 되돌린다', async () => {
    const { ta, scroller } = await setup(['가나']);
    const word = document.createElement('p');
    word.textContent = '다라';
    scroller.append(word);
    const back = vi.spyOn(ta, 'setSelectionRange');
    const pick = () => {
      document.getSelection()!.selectAllChildren(word);
      document.dispatchEvent(new Event('selectionchange'));
    };
    // 맥의 웹뷰는 오른쪽을 누르면 초점은 입력칸에 둔 채 가까운 낱말을 고른다. 그대로 두면 지우기만 되고 글이 들어가지 않는다.
    ta.focus();
    ta.value = '가';
    pick();
    expect(document.activeElement).toBe(ta);
    expect(back).toHaveBeenLastCalledWith(1, 1);
    // 다른 칸이 초점을 갖고 있으면(카드의 글을 골라 베끼기) 건드리지 않는다.
    back.mockClear();
    ta.blur();
    pick();
    expect(back).not.toHaveBeenCalled();
  });

  test('종이의 글은 웹뷰가 스스로 고르지 못한다', async () => {
    const { scroller } = await setup(['가나']);
    const word = document.createElement('p');
    word.textContent = '다라';
    scroller.append(word);
    const from = (n: Node) => {
      const e = new Event('selectstart', { bubbles: true, cancelable: true });
      n.dispatchEvent(e);
      return e.defaultPrevented;
    };
    expect(from(word.firstChild!)).toBe(true);
    const field = document.createElement('input');
    scroller.append(field);
    expect(from(field)).toBe(false);
  });

  test('Ctrl+click is the right button on a Mac only', async () => {
    for (const isMac of [true, false]) {
      const { editor, scroller } = await setup(['가나다'], isMac);
      editor.dispatch({ kind: 'selectAll' });
      await editor.idle();
      const at = { clientX: FAKE_MODEL.originX + 1, clientY: FAKE_MODEL.originY + 2, button: 0, ctrlKey: true, bubbles: true, cancelable: true };
      scroller.dispatchEvent(new PointerEvent('pointerdown', at));
      window.dispatchEvent(new PointerEvent('pointerup', at));
      await editor.idle();
      expect(editor.hasSelection).toBe(isMac);
    }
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

  test('맥의 고쳐 쓰기: 치고, 끝까지 지우고, 다시 친다', async () => {
    const { ta, fake, id, editor } = await setup([''], true);
    const ime = kim(ta);
    ime.syllable(['ㄱ', '가', '간', '가']);
    ime.syllable(['나']);
    expect(editor.composing).toBe('나');
    expect(ta.value).toBe('가나');
    // 끝 글자는 버려지고(문서에 넣은 적이 없다) 나머지는 한 글자씩 지운다. 글이 없어진 뒤에도 더 누른다.
    ime.end('Backspace', 8);
    expect(editor.composing).toBe('');
    for (let i = 0; i < 5; i++) ime.end('Backspace', 8);
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['']);
    ime.syllable(['ㄷ', '다', '달', '다']);
    ime.syllable(['라']);
    ime.end(' ', 32);
    typed(ta, ' ');
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['다라 ']);
    expect(ta.value).toBe('');
  });

  test('맥의 고쳐 쓰기: Enter·단축키·누르기·초점 빠짐이 글자를 먼저 확정한다', async () => {
    const { ta, fake, id, editor, scroller } = await setup([''], true);
    const ime = kim(ta);
    ime.syllable(['ㄱ', '가']);
    ime.end('Enter', 13);
    ime.syllable(['ㄴ', '나']);
    ime.end('ㅋ', 229, { code: 'KeyZ', metaKey: true });
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['가', '']);
    ime.syllable(['ㄷ', '다']);
    ta.blur();
    ta.focus();
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['가', '다']);
    const kim2 = kim(ta);
    kim2.syllable(['ㄹ', '라']);
    const at = { clientX: FAKE_MODEL.originX + 1, clientY: FAKE_MODEL.originY + 2, button: 0, bubbles: true, cancelable: true };
    scroller.dispatchEvent(new PointerEvent('pointerdown', at));
    window.dispatchEvent(new PointerEvent('pointerup', at));
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['가', '다라']);
    expect(editor.caret?.pos.para).toBe(0);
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

  test('copy while a selection change is still queued writes the text after the queue empties', async () => {
    const { ta, fake, id, editor } = await setup(['가나다']);
    fake.setLatency(20);
    const written: string[] = [];
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: async (t: string) => void written.push(t) },
    });
    cleanup.push(() => Reflect.deleteProperty(navigator, 'clipboard'));
    editor.dispatch({ kind: 'move', motion: 'right', extend: true });
    await editor.idle();
    expect(editor.selectionText).toBe('가');
    // Shift+→ 직후(아직 날고 있음) Ctrl+C: 옛 선택('가')을 동기 길로 쓰면 안 된다.
    editor.dispatch({ kind: 'move', motion: 'right', extend: true });
    const c = clip('copy');
    ta.dispatchEvent(c.e);
    expect(c.e.defaultPrevented).toBe(true);
    expect(c.store['text/plain']).toBeUndefined();
    await editor.idle();
    await new Promise((r) => setTimeout(r, 0));
    expect(written).toEqual(['가나']);
    // 잘라내기도 같은 길: 복사가 끝난 뒤 지운다.
    editor.dispatch({ kind: 'move', motion: 'right', extend: true });
    const x = clip('cut');
    ta.dispatchEvent(x.e);
    expect(x.e.defaultPrevented).toBe(true);
    await vi.waitFor(() => expect(fake.textOf(id)).toEqual(['']));
    expect(written).toEqual(['가나', '가나다']);
  });

  test('paste right after a pending copy pastes the copied text (clipboard not written yet)', async () => {
    const { ta, fake, id, editor } = await setup(['가나다']);
    fake.setLatency(20);
    let release!: () => void;
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: () => new Promise<void>((r) => (release = r)) },
    });
    cleanup.push(() => Reflect.deleteProperty(navigator, 'clipboard'));
    editor.dispatch({ kind: 'move', motion: 'right', extend: true });
    editor.dispatch({ kind: 'move', motion: 'right', extend: true });
    ta.dispatchEvent(clip('copy').e);
    editor.dispatch({ kind: 'move', motion: 'lineEnd', extend: false });
    // 체계 클립보드에는 아직 옛 글(빈 글)이 있다.
    const p = clip('paste', { 'text/plain': '' });
    ta.dispatchEvent(p.e);
    expect(p.e.defaultPrevented).toBe(true);
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['가나다가나']);
    release?.();
  });

  test('forced commit puts the composing text in when blur does not end the composition (WebKitGTK), once', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['ab']).docId;
    const editor = new EditorSession(fake, id, () => {});
    editor.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    await editor.idle();
    const scroller = document.createElement('div');
    document.body.append(scroller);
    let surface!: { commitComposition(force?: boolean): void };
    const comp = mount(EditSurface, { target: scroller, props: { editor, backend: fake, docId: id, places, scroller, isMac: false } });
    surface = comp as unknown as typeof surface;
    flushSync();
    cleanup.push(() => void unmount(comp), () => editor.dispose());
    const ta = scroller.querySelector('textarea')!;
    ta.focus();
    ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '비' }));
    await editor.idle();
    // 힘주지 않으면(지금 저장): 입력기에 맡긴다.
    surface.commitComposition();
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['ab']);
    // 힘주면(닫기·끝내기): 세션이 아는 조합 글을 확정으로 넣는다.
    surface.commitComposition(true);
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['비ab']);
    expect(fake.composingOf(id)).toBeNull();
    // 늦게 온 같은 확정은 버린다.
    ta.dispatchEvent(new CompositionEvent('compositionend', { data: '비' }));
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['비ab']);
    // 다음 조합은 그대로 들어간다.
    ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '비' }));
    ta.dispatchEvent(new CompositionEvent('compositionend', { data: '비' }));
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['비비ab']);
  });

  /** 실제 앱(WebKitGTK)에서 적은 차례의 사건 하나씩. `229`는 입력기가 쓴 글쇠다. */
  const webkit = (ta: HTMLTextAreaElement) => ({
    key: (isComposing = false) => key(ta, 'Unidentified', { keyCode: 229, isComposing }),
    start: () => ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' })),
    update(data: string) {
      ta.dispatchEvent(new CompositionEvent('compositionupdate', { data }));
      ta.value = data;
    },
    end(data: string) {
      ta.value = data;
      ta.dispatchEvent(new CompositionEvent('compositionend', { data }));
    },
  });
  const press = (scroller: HTMLElement, button: number, x: number, y: number) => {
    const at = { clientX: FAKE_MODEL.originX + x, clientY: FAKE_MODEL.originY + y, button, bubbles: true, cancelable: true };
    scroller.dispatchEvent(new PointerEvent('pointerdown', at));
    window.dispatchEvent(new PointerEvent('pointerup', at));
  };

  test('fcitx5: 웹킷이 확정한 글을 입력기가 늦게 또 보내도, 커서를 옮긴 자리에 들어가지 않는다', async () => {
    const { ta, fake, id, editor } = await setup(['가', '나']);
    const im = webkit(ta);
    im.key();
    im.start();
    im.update('글');
    im.end('글');
    // 오른쪽 누르기가 커서를 옮긴 뒤에 온다.
    editor.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    im.key();
    im.end('글');
    im.key();
    im.start();
    im.update('이');
    im.key(true);
    im.end('이');
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['글가', '나이']);
    expect(ta.value).toBe('');
  });

  test.each([
    ['누르기 뒤에 온 끝 글자까지 누르기 앞에 들어간다', ['그', '글'], '글', '글'],
    ['입력기가 끝을 보내지 않으면 아는 글을 넣는다', ['그'], null, '그'],
  ])('글이 밀린 채 다른 곳을 누른다: %s', async (_name, more, end, want) => {
    const { ta, fake, id, editor, scroller } = await setup(['가', '나']);
    const im = webkit(ta);
    im.key();
    im.start();
    im.update('ㄱ');
    // 누르기는 줄에 남은 글쇠를 앞질러 온다. 웹킷은 초점이 나갔다 와도 조합을 끝내지 않는다.
    press(scroller, 0, 50, FAKE_MODEL.lineHeight + 2);
    // 살아 있는 조합의 칸을 비우면 웹킷이 고를 곳을 잃어 뒤에 치는 글이 모두 사라진다.
    expect(ta.value).toBe('ㄱ');
    for (const t of more) {
      im.key(true);
      im.update(t);
    }
    if (end !== null) {
      im.key(true);
      im.end(end);
      im.key();
      im.start();
      im.update('이');
      im.key(true);
      im.end('이');
    }
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual([`${want}가`, end === null ? '나' : '나이']);
    expect(editor.composing).toBe('');
  });

  test.each([
    ['글', ['글가', '나']],
    [null, ['가', '나']],
  ])('ibus: 빈 끝과 확정 글(%s) 사이에 다른 곳을 누른다', async (end, want) => {
    const at = vi.spyOn(navigator, 'platform', 'get').mockReturnValue('Linux x86_64');
    const { ta, fake, id, editor, scroller } = await setup(['가', '나']);
    at.mockRestore();
    const im = webkit(ta);
    im.key();
    im.start();
    im.update('글');
    im.key(true);
    im.end('');
    press(scroller, 0, 50, FAKE_MODEL.lineHeight + 2);
    if (end !== null) {
      im.key();
      im.end(end);
    }
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(want);
    expect(editor.caret?.pos.para).toBe(1);
  });

  test.each([
    ['제 이름으로 온 Ctrl+A', 65],
    ['229로 온 Ctrl+A', 229],
  ])('조합하던 자모를 지우고 곧바로 모두 고른 뒤 종이를 눌러도 고른 글이 지워지지 않는다: %s', async (_name, keyCode) => {
    const at = vi.spyOn(navigator, 'platform', 'get').mockReturnValue('Linux x86_64');
    const { ta, fake, id, editor, scroller } = await setup(['가', '나']);
    at.mockRestore();
    const im = webkit(ta);
    im.key();
    im.start();
    im.update('ㅁ');
    im.key(true);
    im.end('');
    key(ta, keyCode === 229 ? 'Unidentified' : 'a', { keyCode, code: 'KeyA', ctrlKey: true });
    press(scroller, 0, 50, FAKE_MODEL.lineHeight + 2);
    // 기다릴 확정이 없으므로 누르기가 멈추지 않는다.
    await new Promise((r) => setTimeout(r, 100));
    expect(editor.quiet).toBe(true);
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['가', '나']);
  });

  test('끝을 기다린 조합 글이 비었으면 고른 글을 지우지 않고 조합 칸만 비운다', async () => {
    const { fake, id, editor } = await setup(['가', '나']);
    editor.dispatch({ kind: 'compose', text: 'ㅁ' });
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['ㅁ가', '나']);
    editor.dispatch({ kind: 'type', text: 'ㅁ', later: Promise.resolve('') });
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['가', '나']);
    editor.dispatch({ kind: 'selectAll' });
    editor.dispatch({ kind: 'type', text: '', later: Promise.resolve('') });
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['가', '나']);
    expect(editor.hasSelection).toBe(true);
  });

  test('글이 밀린 채 다른 문서로 간다: 끝(compositionend) 없이 온 글을 넣고, 새 문서는 빼앗긴 초점을 되찾는다', async () => {
    const old = await setup(['가']);
    const next = await setup(['나']);
    const im = webkit(old.ta);
    old.ta.focus();
    im.start();
    im.update('ㄱ');
    await old.editor.idle();
    old.surface.stepAside();
    next.ta.focus();
    // 웹킷은 뒤늦은 조합 글을 숨은 칸에 넣고, 새 칸에서 초점을 거둔다. 글쇠는 새 칸으로 온다.
    webkit(next.ta).key(true);
    old.ta.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertFromComposition', data: '글', isComposing: true, bubbles: true }));
    next.ta.blur();
    await new Promise((r) => setTimeout(r));
    expect(document.activeElement).toBe(next.ta);
    await old.editor.idle();
    expect(old.fake.committedTextOf(old.id)).toEqual(['글가']);
    // 스스로 내놓은 초점은 되찾지 않는다.
    webkit(next.ta).key();
    next.ta.blur();
    await new Promise((r) => setTimeout(r));
    expect(document.activeElement).toBe(document.body);
  });

  test.each([
    ['Linux x86_64', 0],
    ['Win32', 1],
  ])('조합 중 누르기: %s에서 입력칸의 초점을 %i번 뺀다', async (platform, times) => {
    const at = vi.spyOn(navigator, 'platform', 'get').mockReturnValue(platform);
    const { ta, scroller } = await setup(['가']);
    at.mockRestore();
    let blurs = 0;
    ta.addEventListener('blur', () => blurs++);
    ta.focus();
    webkit(ta).start();
    webkit(ta).update('ㄱ');
    press(scroller, 0, 50, 2);
    expect(blurs).toBe(times);
    expect(document.activeElement).toBe(ta);
  });

  /** 끝을 기다리다 아는 글을 넣은 뒤에야 온 조합의 나머지. `u:`는 고친 글, `e:`는 끝, `s`는 새 조합, `←`는 커서 옮기기. */
  test.each<[string, string, string[], string]>([
    ['글자가 마저 이어진다', 'ㄴ', ['u:녀', 'u:녕', 'e:녕'], '녕|가'],
    ['받침이 다음 글자로 간다(fcitx5)', '핫', ['e:하', 's', 'u:세', 'e:세'], '하세|가'],
    ['받침이 다음 글자로 간다(ibus는 빈 끝부터 보낸다)', '핫', ['e:', 'e:하', 's', 'u:세', 'e:', 'e:세'], '하세|가'],
    ['이어진 글까지 확정하지 못한 채 끝난다', 'ㄴ', ['u:녀'], '녀|가'],
    ['고쳤다가 처음 글로 끝난다', '하', ['u:핫', 'e:하'], '하|가'],
    ['같은 글로 끝난다', '하', ['e:하', 's', 'u:세', 'e:세'], '하세|가'],
    ['그사이 커서를 옮겼으면 넣은 글을 건드리지 않는다', 'ㄴ', ['←', 'e:녕'], '녕ㄴ|가'],
  ])('끝을 기다리다 넣은 글은 조합이 이어지면 고쳐 쓴다: %s', async (_name, known, rest, want) => {
    const s = await setup(['', '가']);
    const im = webkit(s.ta);
    im.key();
    im.start();
    im.update(known);
    s.surface.commitComposition(true);
    await s.editor.idle();
    expect(s.fake.committedTextOf(s.id)).toEqual([known, '가']);
    for (const r of rest) {
      if (r === '←') s.editor.dispatch({ kind: 'move', motion: 'left', extend: false });
      else im.key(true);
      if (r === 's') im.start();
      if (r.startsWith('u:')) im.update(r.slice(2));
      if (r.startsWith('e:')) im.end(r.slice(2));
    }
    await s.editor.idle();
    expect(s.fake.committedTextOf(s.id).join('|')).toBe(want);
    expect(s.editor.composing).toBe('');
  });

  test('끝을 기다리다 넣은 글은 숨은 뒤에 온 조합 글로도 고쳐 쓴다', async () => {
    const s = await setup(['가']);
    const im = webkit(s.ta);
    im.start();
    im.update('ㄴ');
    s.surface.stepAside();
    await s.editor.idle();
    s.ta.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertFromComposition', data: '녕', isComposing: true, bubbles: true }));
    await s.editor.idle();
    expect(s.fake.committedTextOf(s.id)).toEqual(['녕가']);
  });

  test('waitInputQuiet resolves once input events stop for the quiet time (capped)', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['']).docId;
    const editor = new EditorSession(fake, id, () => {});
    const scroller = document.createElement('div');
    document.body.append(scroller);
    const comp = mount(EditSurface, { target: scroller, props: { editor, backend: fake, docId: id, places, scroller, isMac: false } });
    const surface = comp as unknown as { waitInputQuiet(quietMs: number, maxMs: number): Promise<void> };
    flushSync();
    cleanup.push(() => void unmount(comp), () => editor.dispose());
    const ta = scroller.querySelector('textarea')!;
    const t0 = performance.now();
    ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    const timers = [20, 40, 60].map((ms) => setTimeout(() => ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '하' })), ms));
    await surface.waitInputQuiet(50, 2000);
    expect(performance.now() - t0).toBeGreaterThanOrEqual(100);
    const t1 = performance.now();
    ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'Process', keyCode: 229, bubbles: true }));
    const iv = setInterval(() => ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'Process', keyCode: 229, bubbles: true })), 10);
    await surface.waitInputQuiet(50, 150);
    clearInterval(iv);
    timers.forEach(clearTimeout);
    const took = performance.now() - t1;
    expect(took).toBeGreaterThanOrEqual(140);
    expect(took).toBeLessThan(600);
  });

  test('화면이 바빠 글쇠를 받지 못한 시간은 그친 시간으로 세지 않는다', async () => {
    const s = await setup(['가']);
    const surface = s.surface as unknown as { waitInputQuiet(quietMs: number, maxMs: number): Promise<void> };
    let got = 0;
    const press = () => {
      got++;
      s.ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'Process', keyCode: 229, bubbles: true }));
    };
    press();
    const quiet = surface.waitInputQuiet(200, 3000).then(() => got);
    // 0.6초 동안 화면이 멈췄고, 그사이 친 글쇠는 멈춤이 풀린 뒤에야 하나씩 온다.
    const until = performance.now() + 600;
    setTimeout(press, 400);
    setTimeout(press, 640);
    while (performance.now() < until);
    expect(await quiet).toBe(3);
  });

  test('방금 친 글이 있으면, 마지막 글쇠가 온 지 오래여도 더 올 것이 있는지 본다', async () => {
    const s = await setup(['가']);
    const surface = s.surface as unknown as { waitInputQuiet(quietMs: number, maxMs: number): Promise<void> };
    let got = 0;
    const press = () => {
      got++;
      s.ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'Process', keyCode: 229, bubbles: true }));
    };
    press();
    await new Promise((r) => setTimeout(r, 300));
    setTimeout(press, 60);
    await surface.waitInputQuiet(200, 3000);
    expect(got).toBe(2);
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

  test('ctrl+enter while composing commits the text first, then breaks the page once', async () => {
    const { ta, fake, id, editor } = await setup(['가나']);
    await editor.caretAt({ section: 0, para: 0, offset: 1, cell: [] });
    ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '한' }));
    // 조합 중인 채로 글쇠가 넘어온 입력기: 조합 글이 먼저 들어가고 그 뒤에서 나뉜다.
    expect(key(ta, 'Enter', { ctrlKey: true, isComposing: true }).defaultPrevented).toBe(true);
    // 늦게 온 확정과, 확정 뒤 다시 온 같은 글쇠는 글도 쪽도 더하지 않는다.
    ta.dispatchEvent(new CompositionEvent('compositionend', { data: '한' }));
    key(ta, 'Enter', { ctrlKey: true });
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['가한', '나']);
    expect((await fake.docPages(id)).pageCount).toBe(2);
    expect(editor.caret?.pos).toEqual({ section: 0, para: 1, offset: 0, cell: [] });
  });

  test('ctrl+enter after the input method committed goes the normal way', async () => {
    const { ta, fake, id, editor } = await setup(['']);
    ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '한' }));
    ta.dispatchEvent(new CompositionEvent('compositionend', { data: '한' }));
    key(ta, 'Enter', { ctrlKey: true });
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['한', '']);
    expect((await fake.docPages(id)).pageCount).toBe(2);
  });

  test('낱말 글쇠: 이동, 넓히기, 지우기가 브라우저로 새지 않는다', async () => {
    const { ta, fake, id, editor } = await setup(['가나 다라 마바']);
    const ctrl = { ctrlKey: true };
    expect(key(ta, 'ArrowRight', ctrl).defaultPrevented).toBe(true);
    expect(key(ta, 'ArrowRight', { ...ctrl, shiftKey: true }).defaultPrevented).toBe(true);
    await editor.idle();
    expect(editor.selectionText).toBe('다라 ');
    // 고른 글이 있으면 그것만 지운다.
    expect(key(ta, 'Backspace', ctrl).defaultPrevented).toBe(true);
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['가나 마바']);
    expect(key(ta, 'Delete', ctrl).defaultPrevented).toBe(true);
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['가나 ']);
    key(ta, 'z', ctrl);
    await editor.idle();
    expect(fake.textOf(id)).toEqual(['가나 마바']);
  });

  test('조합 중에 넘어온 낱말 글쇠는 조합 글을 먼저 넣고 한 번만 듣는다', async () => {
    const start = async (at: number) => {
      const r = await setup(['가나 다라']);
      await r.editor.caretAt({ section: 0, para: 0, offset: at, cell: [] });
      r.ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
      r.ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '한' }));
      return r;
    };
    const move = await start(5);
    // 입력기가 쓴 글쇠(229)는 두고 본다: 입력기가 확정한 뒤 제 이름으로 다시 보낸다.
    expect(key(move.ta, 'ArrowLeft', { ctrlKey: true, isComposing: true, keyCode: 229 }).defaultPrevented).toBe(false);
    expect(key(move.ta, 'ArrowLeft', { ctrlKey: true, isComposing: true, keyCode: 37 }).defaultPrevented).toBe(true);
    move.ta.dispatchEvent(new CompositionEvent('compositionend', { data: '한' }));
    await move.editor.idle();
    expect(move.fake.committedTextOf(move.id)).toEqual(['가나 다라한']);
    expect(move.editor.caret?.pos.offset).toBe(3);
    const erase = await start(5);
    key(erase.ta, 'Backspace', { ctrlKey: true, isComposing: true, keyCode: 8 });
    erase.ta.dispatchEvent(new CompositionEvent('compositionend', { data: '한' }));
    await erase.editor.idle();
    expect(erase.fake.committedTextOf(erase.id)).toEqual(['가나 ']);
    // 입력기가 먼저 확정한 보통 차례.
    const usual = await start(3);
    usual.ta.dispatchEvent(new CompositionEvent('compositionend', { data: '한' }));
    key(usual.ta, 'Delete', { ctrlKey: true, keyCode: 46 });
    await usual.editor.idle();
    expect(usual.fake.committedTextOf(usual.id)).toEqual(['가나 한']);
  });

  test('맥의 고쳐 쓰기: Option·Cmd 글쇠는 들고 있던 글자를 확정한 뒤 듣는다', async () => {
    const { ta, fake, id, editor } = await setup(['가나 '], true);
    await editor.caretAt({ section: 0, para: 0, offset: 3, cell: [] });
    const ime = kim(ta);
    ime.syllable(['ㄷ', '다']);
    expect(ime.end('ArrowLeft', 37, { altKey: true }).defaultPrevented).toBe(true);
    await editor.idle();
    expect([fake.committedTextOf(id), editor.caret?.pos.offset]).toEqual([['가나 다'], 3]);
    ime.syllable(['ㄹ', '라']);
    ime.end('ArrowRight', 39, { metaKey: true });
    ime.syllable(['ㅁ', '마']);
    ime.end('Backspace', 8, { altKey: true });
    await editor.idle();
    // "라다마"가 한 낱말이다: 확정한 글자까지 함께 지운다.
    expect([fake.committedTextOf(id), ta.value]).toEqual([['가나 '], '']);
    ime.syllable(['ㅂ', '바']);
    ime.end('Backspace', 8, { metaKey: true });
    await editor.idle();
    expect(fake.committedTextOf(id)).toEqual(['']);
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

// ---- M3c 그림 고르기·글쇠·붙여 넣기 (화면 잇기) ----
describe('EditSurface pictures', () => {
  const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));
  const pos = (para: number, offset: number) => ({ section: 0, para, offset, cell: [] });
  function png(w: number, h: number, salt = 0): Uint8Array {
    const b = new Uint8Array(33 + salt);
    b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
    const v = new DataView(b.buffer);
    v.setUint32(16, w);
    v.setUint32(20, h);
    return b;
  }
  function pointer(target: EventTarget, type: string, x: number, y: number, init: MouseEventInit = {}) {
    target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, ...init }));
  }
  const editCmds = (fake: FakeBackend): EditCmd[][] =>
    fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);

  /** 둘째 문단(1, 2) 자리에 160×120 그림 하나가 든 문서와 편집면·덧그림 층. */
  async function setupPic(placement: Placement = 'wrap') {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['첫째 문단 글', '둘째 문단 글', '셋째']).docId;
    const info = await fake.picPut(id, png(160, 120));
    const editor = new EditorSession(fake, id, () => {});
    await editor.applyBatch([{ kind: 'InsertPicture', at: pos(1, 2), name: info.name, width: null, height: null, placement }]);
    editor.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    await editor.idle();
    const pictures = new PictureSession(fake, id);
    const refresh = async () => {
      pictures.want([0], editor.revision);
      await wait();
      flushSync();
    };
    await refresh();
    const scroller = document.createElement('div');
    document.body.append(scroller);
    const notices: string[] = [];
    let layer: { focusTool(): boolean } | undefined;
    const layerComp = mount(PictureLayer, {
      target: scroller,
      props: {
        places, session: pictures, editor,
        view: { left: 0, top: 0, width: 794, height: 1123 },
        onexit: () => surface.focusInput(),
        onlocked: () => notices.push('locked'),
      },
    });
    layer = layerComp as unknown as { focusTool(): boolean };
    const surface = mount(EditSurface, {
      target: scroller,
      props: {
        editor, backend: fake, docId: id, places, scroller, isMac: false, pictures,
        ontool: () => layer?.focusTool(),
        onpictures: (files: File[]) => {
          void insertAndSelect(fake, editor, pictures, id, editor.caret!.pos, files).then((m) => m && notices.push(m));
        },
      },
    }) as unknown as { focusInput(): void };
    flushSync();
    cleanup.push(() => void unmount(surface), () => void unmount(layerComp), () => editor.dispose());
    const ta = scroller.querySelector('textarea')!;
    const it = pictures.items.get(0)![0];
    return { fake, id, editor, pictures, scroller, ta, it, refresh, notices };
  }

  test('click on picture selects it without moving caret', async () => {
    const { fake, editor, pictures, scroller, it } = await setupPic();
    const before = editor.caret;
    const hits = fake.calls.filter((c) => c.name === 'doc_hit').length;
    pointer(scroller, 'pointerdown', it.x + 10, it.y + 10);
    pointer(window, 'pointerup', it.x + 10, it.y + 10);
    await editor.idle();
    flushSync();
    expect(pictures.selected?.at).toEqual(it.at);
    expect(editor.caret).toBe(before);
    expect(fake.calls.filter((c) => c.name === 'doc_hit').length).toBe(hits);
    expect(scroller.querySelector('[data-testid="pic-frame"]')).not.toBeNull();
    // 그림 밖을 누르면 고르기가 풀리고 글 자리로 간다.
    pointer(scroller, 'pointerdown', 75, 75);
    pointer(window, 'pointerup', 75, 75);
    await editor.idle();
    expect(pictures.selected).toBeNull();
    expect(fake.calls.filter((c) => c.name === 'doc_hit').length).toBe(hits + 1);
  });

  test('Delete removes selected picture; undo brings it back selected-less', async () => {
    const { fake, editor, pictures, ta, it, refresh } = await setupPic();
    pictures.select(it.at);
    flushSync();
    const e = key(ta, 'Delete');
    expect(e.defaultPrevented).toBe(true);
    await wait();
    await editor.idle();
    expect(editCmds(fake).at(-1)).toEqual([{ kind: 'DeletePicture', target: it.at }]);
    await refresh();
    expect(pictures.items.get(0)).toEqual([]);
    expect(pictures.selected).toBeNull();
    key(ta, 'z', { ctrlKey: true });
    await editor.idle();
    await refresh();
    expect(pictures.items.get(0)).toHaveLength(1);
    expect(pictures.selected).toBeNull();
  });

  test('그림을 골랐을 때 낱말 지우기는 그림을 지우고, 낱말 이동은 고르기를 푼다', async () => {
    const { fake, id, editor, pictures, ta, it } = await setupPic();
    pictures.select(it.at);
    flushSync();
    key(ta, 'ArrowRight', { ctrlKey: true });
    await editor.idle();
    expect([pictures.selected, editor.caret?.pos]).toEqual([null, pos(0, 3)]);
    pictures.select(it.at);
    flushSync();
    expect(key(ta, 'Backspace', { ctrlKey: true }).defaultPrevented).toBe(true);
    await wait();
    await editor.idle();
    expect(editCmds(fake).at(-1)).toEqual([{ kind: 'DeletePicture', target: it.at }]);
    expect(fake.textOf(id)[0]).toBe('첫째 문단 글');
  });

  test('Esc puts caret at picture anchor', async () => {
    const { editor, pictures, ta, it } = await setupPic();
    pictures.select(it.at);
    flushSync();
    const e = key(ta, 'Escape');
    expect(e.defaultPrevented).toBe(true);
    await wait();
    await editor.idle();
    expect(pictures.selected).toBeNull();
    expect(editor.caret?.pos).toEqual(it.anchor);
  });

  test('typing clears picture selection and types at caret', async () => {
    const { fake, id, editor, pictures, ta, it } = await setupPic();
    pictures.select(it.at);
    flushSync();
    typed(ta, 'a');
    await editor.idle();
    expect(pictures.selected).toBeNull();
    expect(fake.textOf(id)[0]).toBe('a첫째 문단 글');
  });

  test('Tab enters tool, Enter on 둘러싸기 sends SetPicture placement wrap', async () => {
    const { fake, editor, pictures, scroller, ta, it } = await setupPic('inline');
    pictures.select(it.at);
    flushSync();
    ta.focus();
    const e = key(ta, 'Tab');
    expect(e.defaultPrevented).toBe(true);
    flushSync();
    const bar = scroller.querySelector('[role="toolbar"]') as HTMLElement;
    expect(bar.getAttribute('aria-label')).toBe(TOOL_LABEL);
    const btns = [...bar.querySelectorAll('button')];
    expect(document.activeElement).toBe(btns[0]);
    expect(btns[0].textContent?.trim()).toBe(TOOL_ITEM_TEXT.inline);
    key(btns[0], 'ArrowRight');
    flushSync();
    expect(document.activeElement?.textContent?.trim()).toBe(TOOL_ITEM_TEXT.wrap);
    key(document.activeElement as HTMLElement, 'Enter');
    await wait();
    await editor.idle();
    expect(editCmds(fake).at(-1)).toEqual([
      { kind: 'SetPicture', target: it.at, width: null, height: null, natural: false, dx: 0, dy: 0, placement: 'wrap' },
    ]);
    // Esc는 도구에서 그림 고르기로, 한 번 더 누르면 고르기를 푼다.
    key(document.activeElement as HTMLElement, 'Escape');
    expect(document.activeElement).toBe(ta);
    await wait();
    flushSync();
    expect(pictures.selected).not.toBeNull();
    key(ta, 'Escape');
    await wait();
    expect(pictures.selected).toBeNull();
  });

  test('handles get the labels of the text table', async () => {
    const { pictures, scroller, it } = await setupPic();
    pictures.select(it.at);
    flushSync();
    const labels = [...scroller.querySelectorAll('[data-handle]')].map((h) => h.getAttribute('aria-label'));
    expect(labels).toEqual(HANDLE_IDS.map(handleLabel));
  });

  test('selecting a locked picture tells once and shows no tool', async () => {
    const { fake, id, pictures, scroller, it, refresh, notices, editor } = await setupPic();
    fake.lockParagraph(id, 1);
    pictures.want([0], editor.revision + 100);
    await refresh();
    pointer(scroller, 'pointerdown', it.x + 10, it.y + 10);
    pointer(window, 'pointerup', it.x + 10, it.y + 10);
    flushSync();
    expect(pictures.selected?.locked).toBe(true);
    expect(notices).toEqual(['locked']);
    expect(scroller.querySelector('[role="toolbar"]')).toBeNull();
  });

  test('paste with picture only inserts at caret and selects it', async () => {
    const { fake, editor, pictures, ta, refresh } = await setupPic();
    const file = new File([png(40, 30, 1) as BlobPart], 'p.png', { type: 'image/png' });
    const e = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(e, 'clipboardData', {
      value: {
        getData: () => '',
        items: [{ kind: 'file', type: 'image/png', getAsFile: () => file }],
        files: [file],
      },
    });
    ta.dispatchEvent(e);
    expect(e.defaultPrevented).toBe(true);
    await wait(30);
    await editor.idle();
    const ins = editCmds(fake).at(-1)!;
    expect(ins[0]).toMatchObject({ kind: 'InsertPicture', at: pos(0, 0) });
    await refresh();
    expect(pictures.selected?.at).toEqual({ section: 0, para: 0, cell: [], control: 0 });
  });
});

describe('EditSurface tables', () => {
  const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));
  function pointer(target: EventTarget, type: string, x: number, y: number) {
    target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0 }));
  }

  async function setupTable() {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addTableSample('t.hwp').docId;
    const editor = new EditorSession(fake, id, () => {});
    const tables = new TableSession(fake, id);
    tables.want([0], editor.revision);
    await wait();
    const t = tables.items.get(0)![0];
    const box = (r: number, c: number) => cellAt(tables.grid(t.at)!, r, c)!;
    await editor.caretAt(box(1, 1).start);
    const said: string[] = [];
    const host: TableHost = { editor, tables, say: (m) => said.push(m), rejected: () => {} };
    const scroller = document.createElement('div');
    document.body.append(scroller);
    const comp = mount(EditSurface, {
      target: scroller,
      props: { editor, backend: fake, docId: id, places, scroller, isMac: false, tables, ontablekey: (it: TableIntent) => tableKey(host, it) },
    });
    flushSync();
    cleanup.push(() => void unmount(comp), () => editor.dispose());
    const ta = scroller.querySelector('textarea')!;
    const edits = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
    return { fake, editor, tables, t, box, scroller, ta, edits };
  }

  /** 종이에 초점을 둔 채 기다리는 끝내기 카드를 띄운다. */
  async function setupExit() {
    const s = await setupTable();
    s.ta.focus();
    const card = mount(ExitCard, { target: document.body, props: { names: ['t.hwp'], waiting: true } });
    cleanup.push(() => void unmount(card));
    flushSync();
    expect(document.activeElement).toBe(s.ta);
    return s;
  }
  type Exit = Awaited<ReturnType<typeof setupExit>>;
  const spots: [string, (s: Exit) => Promise<void> | void][] = [
    ['본문', ({ editor }) => editor.caretAt({ section: 0, para: 0, offset: 0, cell: [] })],
    ['표의 마지막 칸', ({ editor, tables, t, box }) => editor.caretAt(box(tables.grid(t.at)!.rows - 1, tables.grid(t.at)!.cols - 1).start)],
    ['줄이 바쁜 때', ({ fake, editor }) => {
      fake.setLatency(20);
      typed(document.activeElement as HTMLElement, '가');
      expect(editor.quiet).toBe(false);
    }],
  ];
  test.each(spots.flatMap(([name, go]) => [false, true].map((shiftKey) => [name, shiftKey, go] as const)))(
    '기다리는 끝내기 카드가 떠 있으면 Tab은 문서가 아니라 카드로 간다: %s, Shift %s', async (_name, shiftKey, go) => {
      const s = await setupExit();
      await go(s);
      const [before, at] = [s.edits().length + (s.editor.quiet ? 0 : 1), s.editor.caret!.pos];
      key(s.ta, 'Tab', { shiftKey });
      expect(document.activeElement?.textContent).toBe('취소Esc');
      await wait(120);
      await s.editor.idle();
      expect(s.edits().length).toBeLessThanOrEqual(before);
      expect(JSON.stringify(s.edits())).not.toContain('\\t');
      if (before === 0) expect(s.editor.caret!.pos).toEqual(at);
    });

  test.each<[string, KeyboardEventInit]>([
    ['입력기가 쓴 글쇠', { keyCode: 229 }],
    ['조합 중', { isComposing: true }],
    ['탭 바꾸기', { ctrlKey: true }],
  ])('끝내기 카드는 다른 Tab을 가로채지 않는다: %s', async (_name, init) => {
    const s = await setupExit();
    key(s.ta, 'Tab', init);
    expect(document.activeElement).toBe(s.ta);
  });

  test('caret in a cell before the table list arrives: F5 is swallowed, Alt+Insert opens the list (e2e)', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addTableSample('t.hwp').docId;
    const editor = new EditorSession(fake, id, () => {});
    const loaded = new TableSession(fake, id);
    loaded.want([0], editor.revision);
    await wait();
    const t = loaded.items.get(0)![0];
    await editor.caretAt(cellAt(loaded.grid(t.at)!, 1, 1)!.start);
    // 화면의 표 세션은 아직 아무 표도 모른다(줄을 막 넣어 목록을 다시 묻는 중 따위).
    const tables = new TableSession(fake, id);
    const lists: string[] = [];
    const host: TableHost = { editor, tables, say: () => {}, rejected: () => {}, openList: (g) => lists.push(g) };
    const scroller = document.createElement('div');
    document.body.append(scroller);
    const comp = mount(EditSurface, {
      target: scroller,
      props: { editor, backend: fake, docId: id, places, scroller, isMac: false, tables, ontablekey: (it: TableIntent) => tableKey(host, it) },
    });
    flushSync();
    cleanup.push(() => void unmount(comp), () => editor.dispose());
    const ta = scroller.querySelector('textarea')!;
    expect(key(ta, 'F5').defaultPrevented).toBe(true);
    expect(key(ta, 'Insert', { altKey: true }).defaultPrevented).toBe(true);
    await wait();
    expect(lists).toEqual(['insert']);
    expect(fake.calls.filter((c) => c.name === 'doc_edit')).toEqual([]);
  });

  /**
   * 마지막 칸 Tab으로 줄을 넣고, 문서 보기가 하듯 표 목록을 다시 묻되 그 답을 `release()`까지 붙잡아 둔다
   * (큰 표에서 목록 다시 읽기가 늦는 때). 커서는 새 줄 첫 칸(표 세션이 아직 모르는 칸)에 있다.
   */
  async function afterRowAdd() {
    const s = await setupTable();
    const { fake, editor, tables, box, ta } = s;
    await editor.caretAt(box(2, 2).start);
    key(ta, 'Tab');
    await wait();
    await editor.idle();
    const real = fake.tables.bind(fake);
    let open!: () => void;
    let shut!: (e: unknown) => void;
    const gate = new Promise<void>((r, j) => ((open = r), (shut = j)));
    fake.tables = async (docId, pages) => {
      await gate;
      return real(docId, pages);
    };
    tables.want([0], editor.revision);
    expect(tables.cellOf(editor.caret!.pos)).toBeNull();
    const release = async () => {
      open();
      await wait(30);
      await editor.idle();
    };
    return { ...s, release, fail: (e: unknown) => shut(e) };
  }

  test('ctrl+enter right after a row insert, before the new table list arrives, inserts a row once it arrives (e2e)', async () => {
    const { editor, tables, t, ta, edits, release } = await afterRowAdd();
    const before = edits().length;
    expect(key(ta, 'Enter', { ctrlKey: true }).defaultPrevented).toBe(true);
    await wait(30);
    // 표 정보가 오기 전에는 보내지 않는다.
    expect(edits()).toHaveLength(before);
    await release();
    expect(edits().slice(before)).toEqual([[{ kind: 'TableInsertRow', table: t.at, row: 3, below: true }]]);
    tables.want([0], editor.revision);
    await wait();
    expect(tables.grid(t.at)!.rows).toBe(5);
  });

  test('tab, typed text, tab while the table list is late keep their order', async () => {
    const { editor, box, ta, edits, release } = await afterRowAdd();
    const before = edits().length;
    expect(key(ta, 'Tab').defaultPrevented).toBe(true);
    typed(ta, 'A');
    expect(key(ta, 'Tab').defaultPrevented).toBe(true);
    await wait(30);
    expect(edits()).toHaveLength(before);
    await release();
    // 새 줄(3번 줄) 첫 칸 → 둘째 칸에 A → 셋째 칸. 탭 글자는 들어가지 않는다.
    expect(edits().slice(before)).toEqual([[{ kind: 'InsertText', at: box(3, 1).start, text: 'A' }]]);
    expect(editor.caret!.pos).toEqual(box(3, 2).start);
  });

  test('a table key is dropped quietly when the table list never comes; later typing still goes in', async () => {
    const { editor, ta, edits, fail } = await afterRowAdd();
    const at = editor.caret!.pos;
    const before = edits().length;
    expect(key(ta, 'Tab').defaultPrevented).toBe(true);
    expect(key(ta, 'Enter', { ctrlKey: true }).defaultPrevented).toBe(true);
    typed(ta, 'B');
    fail(new BackendError({ code: 'UNKNOWN_DOC', message: '닫힘' }));
    await wait(30);
    await editor.idle();
    // 칸 옮기기·줄 넣기는 버려지고 글만 그 자리에 들어간다.
    expect(edits().slice(before)).toEqual([[{ kind: 'InsertText', at, text: 'B' }]]);
  });

  test('outside a table tab still types a tab and ctrl+enter breaks the page', async () => {
    const { editor, ta, edits } = await setupTable();
    const outside = { section: 0, para: 0, offset: 0, cell: [] };
    await editor.caretAt(outside);
    // 표 길은 받지 않는다(줄을 넣지 않는다). 칸 밖 Ctrl+Enter는 쪽 나누기다(두 번째 바퀴 N1).
    expect(key(ta, 'Enter', { ctrlKey: true }).defaultPrevented).toBe(true);
    expect(key(ta, 'Tab').defaultPrevented).toBe(true);
    await wait();
    await editor.idle();
    expect(edits()).toEqual([[{ kind: 'PageBreak', at: outside, on: true }], [{ kind: 'InsertText', at: { ...outside, para: 1 }, text: '\t' }]]);
  });

  test('tab pressed while the caret is still on its way into a cell moves on instead of typing a tab there', async () => {
    const { fake, editor, box, ta, edits } = await setupTable();
    await editor.caretAt({ section: 0, para: 0, offset: 0, cell: [] });
    fake.setLatency(20);
    // 칸을 누르고 답이 오기 전에 Tab과 글.
    void editor.caretAt(box(1, 1).start);
    expect(editor.inCell).toBe(false);
    expect(key(ta, 'Tab').defaultPrevented).toBe(true);
    typed(ta, '가');
    await wait(120);
    await editor.idle();
    expect(edits()).toEqual([[{ kind: 'InsertText', at: box(1, 2).start, text: '가' }]]);
  });

  test('tab pressed while the caret is still on its way out of a cell types a tab where it lands', async () => {
    const { fake, editor, ta, edits } = await setupTable();
    const outside = { section: 0, para: 0, offset: 0, cell: [] };
    fake.setLatency(20);
    void editor.caretAt(outside);
    expect(editor.inCell).toBe(true);
    expect(key(ta, 'Tab').defaultPrevented).toBe(true);
    await wait(120);
    await editor.idle();
    expect(edits()).toEqual([[{ kind: 'InsertText', at: outside, text: '\t' }]]);
  });

  test('shift+tab pressed while the caret is still on its way into a cell goes to the cell before it', async () => {
    const { fake, editor, box, ta, edits } = await setupTable();
    await editor.caretAt({ section: 0, para: 0, offset: 0, cell: [] });
    fake.setLatency(20);
    void editor.caretAt(box(1, 1).start);
    expect(editor.inCell).toBe(false);
    // 받지 않으면 브라우저가 초점을 편집기 밖으로 옮긴다.
    expect(key(ta, 'Tab', { shiftKey: true }).defaultPrevented).toBe(true);
    typed(ta, '가');
    await wait(120);
    await editor.idle();
    expect(edits()).toEqual([[{ kind: 'InsertText', at: box(1, 0).start, text: '가' }]]);
  });

  test('shift+tab pressed while the caret is still on its way out of a cell changes nothing', async () => {
    const { fake, editor, ta, edits } = await setupTable();
    const outside = { section: 0, para: 0, offset: 0, cell: [] };
    fake.setLatency(20);
    void editor.caretAt(outside);
    expect(editor.inCell).toBe(true);
    expect(key(ta, 'Tab', { shiftKey: true }).defaultPrevented).toBe(true);
    await wait(120);
    await editor.idle();
    expect(edits()).toEqual([]);
    expect(editor.caret?.pos).toEqual(outside);
  });

  test('tab moves to next cell instead of typing a tab', async () => {
    const { editor, box, ta, edits } = await setupTable();
    const e = key(ta, 'Tab');
    expect(e.defaultPrevented).toBe(true);
    await wait();
    await editor.idle();
    expect(editor.caret!.pos).toEqual(box(1, 2).start);
    expect(edits()).toEqual([]);
  });

  test('f5 selects the cell, arrows move it, typing releases it', async () => {
    const { tables, t, ta } = await setupTable();
    expect(key(ta, 'F5').defaultPrevented).toBe(true);
    await wait();
    expect(tables.selection).toEqual({ table: t.at, range: { top: 1, left: 1, bottom: 1, right: 1 } });
    key(ta, 'ArrowRight');
    expect(tables.selection!.range).toEqual({ top: 1, left: 2, bottom: 1, right: 2 });
    key(ta, 'ArrowUp', { shiftKey: true });
    expect(tables.selection!.range).toEqual({ top: 0, left: 2, bottom: 1, right: 2 });
    // 글자: 선택을 풀고 지금 길(입력)로 간다.
    expect(key(ta, 'a').defaultPrevented).toBe(false);
    expect(tables.selection).toBeNull();
  });

  test('delete key with cellSel sends DeleteRange per cell in one batch', async () => {
    const { tables, t, ta, edits, box } = await setupTable();
    tables.adopt({ table: t.at, range: { top: 2, left: 0, bottom: 2, right: 1 } });
    expect(key(ta, 'Delete').defaultPrevented).toBe(true);
    await wait();
    expect(edits()).toEqual([
      [
        { kind: 'DeleteRange', from: box(2, 0).start, to: box(2, 0).end },
        { kind: 'DeleteRange', from: box(2, 1).start, to: box(2, 1).end },
      ],
    ]);
  });

  test('칸을 골랐을 때 낱말 지우기는 고른 칸을 비우고, 낱말 이동은 칸 고르기를 푼다', async () => {
    const { tables, t, ta, edits, box } = await setupTable();
    tables.adopt({ table: t.at, range: { top: 2, left: 0, bottom: 2, right: 0 } });
    expect(key(ta, 'Backspace', { ctrlKey: true }).defaultPrevented).toBe(true);
    await wait();
    expect(edits()).toEqual([[{ kind: 'DeleteRange', from: box(2, 0).start, to: box(2, 0).end }]]);
    expect(tables.selection).not.toBeNull();
    expect(key(ta, 'ArrowLeft', { ctrlKey: true }).defaultPrevented).toBe(true);
    expect(tables.selection).toBeNull();
  });

  test('drag across cells becomes cell selection and drops the text selection', async () => {
    const { editor, tables, t, box, scroller } = await setupTable();
    const a = box(1, 0);
    const b = box(2, 1);
    pointer(scroller, 'pointerdown', a.x + 3, a.y + 3);
    // 같은 칸 안 끌기는 글 선택 그대로.
    pointer(window, 'pointermove', a.x + 10, a.y + 4);
    expect(tables.selection).toBeNull();
    pointer(window, 'pointermove', b.x + 5, b.y + 5);
    pointer(window, 'pointerup', b.x + 5, b.y + 5);
    await wait();
    await editor.idle();
    expect(tables.selection).toEqual({ table: t.at, range: { top: 1, left: 0, bottom: 2, right: 1 } });
    expect(editor.hasSelection).toBe(false);
    // 다시 누르면 칸 선택이 풀린다.
    pointer(scroller, 'pointerdown', a.x + 3, a.y + 3);
    pointer(window, 'pointerup', a.x + 3, a.y + 3);
    expect(tables.selection).toBeNull();
  });
});

// ---- M3g 기록 부채가 펼쳐진 동안(blocked) ----
describe('EditSurface blocked', () => {
  function pointer(target: EventTarget, type: string, x: number, y: number) {
    target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0 }));
  }
  async function setupBlocked(paras: string[], blocked: boolean) {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', paras).docId;
    const editor = new EditorSession(fake, id, () => {});
    editor.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    await editor.idle();
    const scroller = document.createElement('div');
    document.body.append(scroller);
    const comp = mount(EditSurface, { target: scroller, props: { editor, backend: fake, docId: id, places, scroller, isMac: false, blocked } });
    flushSync();
    cleanup.push(() => void unmount(comp), () => editor.dispose());
    const ta = scroller.querySelector('textarea')!;
    return { fake, id, editor, scroller, ta };
  }
  const sent = (fake: FakeBackend) => fake.calls.filter((c) => c.name === 'doc_edit' || c.name === 'doc_compose' || c.name === 'doc_hit').length;

  test('blocked면 글자 넣기·붙여넣기·끌어 놓기를 보내지 않는다', async () => {
    const { fake, id, editor, scroller, ta } = await setupBlocked(['ab'], true);
    const before = sent(fake);
    // 글자 넣기: 막고 문서로 보내지 않는다.
    const t = typed(ta, 'x');
    expect(t.defaultPrevented).toBe(true);
    // 조합도 문서로 가지 않는다.
    ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
    ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '하' }));
    // 조합이 살아 있는 칸은 끝난 뒤에 비운다(먼저 비우면 막힘이 풀린 뒤에 치는 글이 사라진다).
    ta.value = '하';
    ta.dispatchEvent(new InputEvent('input', { inputType: 'insertCompositionText', data: '하', isComposing: true, bubbles: true }));
    expect(ta.value).toBe('하');
    ta.dispatchEvent(new CompositionEvent('compositionend', { data: '하' }));
    expect(ta.value).toBe('');
    // 편집 글쇠(Enter·Backspace)는 막지 않고(창이 부채로 넘긴다) 문서로도 보내지 않는다.
    const enter = key(ta, 'Enter');
    const back = key(ta, 'Backspace');
    expect(enter.defaultPrevented).toBe(false);
    expect(back.defaultPrevented).toBe(false);
    // 붙여넣기·잘라내기
    const p = clip('paste', { 'text/plain': '붙임' });
    ta.dispatchEvent(p.e);
    expect(p.e.defaultPrevented).toBe(true);
    const c = clip('cut');
    ta.dispatchEvent(c.e);
    expect(c.e.defaultPrevented).toBe(true);
    // 끌어 놓기: 스크롤 상자의 놓기(그림 넣기)는 아래로 내려가지 않는다.
    let dropped = 0;
    scroller.addEventListener('drop', () => dropped++);
    const page = document.createElement('div');
    scroller.append(page);
    const d = new Event('drop', { bubbles: true, cancelable: true });
    page.dispatchEvent(d);
    expect(d.defaultPrevented).toBe(true);
    expect(dropped).toBe(0);
    // 종이 누르기도 커서를 옮기지 않는다.
    pointer(scroller, 'pointerdown', 75, 75);
    pointer(window, 'pointerup', 75, 75);
    await editor.idle();
    expect(sent(fake)).toBe(before);
    expect(fake.textOf(id)).toEqual(['ab']);
  });

  test('blocked가 아니면 놓기는 그대로 아래로 간다', async () => {
    const { scroller } = await setupBlocked(['ab'], false);
    let dropped = 0;
    scroller.addEventListener('drop', () => dropped++);
    const page = document.createElement('div');
    scroller.append(page);
    page.dispatchEvent(new Event('drop', { bubbles: true, cancelable: true }));
    expect(dropped).toBe(1);
  });

  test('겹친 종이 손잡이(data-fan-handle)를 누르면 커서를 옮기지 않고, 다른 button은 예전 규칙대로 간다', async () => {
    const { fake, editor, scroller } = await setupBlocked(['ab'], false);
    const hits = () => fake.calls.filter((c) => c.name === 'doc_hit').length;
    const handle = document.createElement('button');
    handle.setAttribute('data-fan-handle', '');
    scroller.append(handle);
    const h0 = hits();
    pointer(handle, 'pointerdown', 75, 75);
    pointer(window, 'pointerup', 75, 75);
    await editor.idle();
    expect(hits()).toBe(h0);
    // 손잡이 표시가 없는 다른 button은 이 예외에 기대지 않는다: 누르면 종이처럼 간다.
    const other = document.createElement('button');
    scroller.append(other);
    pointer(other, 'pointerdown', 75, 75);
    pointer(window, 'pointerup', 75, 75);
    await editor.idle();
    expect(hits()).toBe(h0 + 1);
    // 종이를 누르면 지금처럼 간다.
    pointer(scroller, 'pointerdown', 75, 75);
    pointer(window, 'pointerup', 75, 75);
    await editor.idle();
    expect(hits()).toBe(h0 + 2);
  });
});

describe('EditSurface 아래 여백(쪽 번호 자리)', () => {
  const FOOT = 1000;
  async function footSetup(blocked = false) {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
    const editor = new EditorSession(fake, id, () => {});
    editor.dispatch({ kind: 'move', motion: 'docStart', extend: false });
    await editor.idle();
    const scroller = document.createElement('div');
    document.body.append(scroller);
    const open = vi.fn();
    const footer = { has: (page: number, y: number) => page === 0 && y > FOOT, open };
    const comp = mount(EditSurface, { target: scroller, props: { editor, backend: fake, docId: id, places, scroller, isMac: false, blocked, footer } });
    flushSync();
    cleanup.push(() => void unmount(comp), () => editor.dispose());
    const at = (type: string, x: number, y: number, init: PointerEventInit = {}) => {
      const target = type === 'pointerdown' ? scroller : window;
      target.dispatchEvent(new PointerEvent(type, { clientX: x, clientY: y, button: 0, bubbles: true, ...init }));
    };
    const hits = () => fake.calls.filter((c) => c.name === 'doc_hit').length;
    return { editor, scroller, open, at, hits };
  }

  test('여백을 눌렀다 떼면 커서를 두고 그 자리를 알린다', async () => {
    const { editor, open, at, hits } = await footSetup();
    const caret = editor.caret;
    at('pointerdown', 400, 1050);
    expect(open).not.toHaveBeenCalled(); // 뗄 때 정한다
    at('pointerup', 401, 1050);
    await editor.idle();
    expect(open.mock.calls).toEqual([[0, 400, 1050]]);
    expect(hits()).toBe(0);
    expect(editor.caret).toBe(caret);
  });

  test('본문·종이 밖·Shift 누름·취소된 누름은 가로채지 않는다', async () => {
    const { editor, open, at, hits } = await footSetup();
    at('pointerdown', 400, 990); // 글 아래 빈 본문
    at('pointerup', 400, 990);
    at('pointerdown', 900, 1050); // 종이 밖
    at('pointerup', 900, 1050);
    at('pointerdown', 400, 1050, { shiftKey: true });
    at('pointerup', 400, 1050, { shiftKey: true });
    await editor.idle();
    expect(hits()).toBe(3);
    at('pointerdown', 400, 1050);
    at('pointercancel', 400, 1050);
    expect(open).not.toHaveBeenCalled();
  });

  test('여백에서 시작한 끌기는 지금처럼 글을 고른다', async () => {
    const { editor, open, at } = await footSetup();
    at('pointerdown', 80, 1050);
    at('pointermove', 80, 500);
    at('pointermove', 80, 80);
    at('pointerup', 80, 80);
    await editor.idle();
    expect(open).not.toHaveBeenCalled();
  });

  test('여백 위에서는 커서가 손가락이고, 부채가 펼쳐지면 듣지 않는다', async () => {
    const a = await footSetup();
    a.scroller.dispatchEvent(new PointerEvent('pointermove', { clientX: 400, clientY: 1050, bubbles: true }));
    expect(a.scroller.style.cursor).toBe('pointer');
    a.scroller.dispatchEvent(new PointerEvent('pointermove', { clientX: 400, clientY: 500, bubbles: true }));
    expect(a.scroller.style.cursor).toBe('');
    const b = await footSetup(true);
    b.at('pointerdown', 400, 1050);
    b.at('pointerup', 400, 1050);
    expect(b.open).not.toHaveBeenCalled();
  });
});

// 막대나 카드에서 누른 Enter는 초점이 종이로 옮겨 온 뒤에도 뗄 때까지 되풀이로 온다. 종이에서 누른 것이 아니니 문서를 고치면 안 된다.
describe('누른 채로 있는 글쇠의 되풀이', () => {
  const texts = (s: Awaited<ReturnType<typeof setup>>) => s.fake.textOf(s.id);
  const again = async (s: Awaited<ReturnType<typeof setup>>, k: string, init: KeyboardEventInit = {}, n = 2) => {
    const got: boolean[] = [];
    for (let i = 0; i < n; i++) got.push(key(s.ta, k, { repeat: true, ...init }).defaultPrevented);
    await s.editor.idle();
    return got;
  };
  const end = async (s: Awaited<ReturnType<typeof setup>>) => {
    s.editor.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
    await s.editor.idle();
  };

  test.each(['Enter', 'Backspace', 'Delete'])('다른 곳에서 누른 %s의 되풀이는 버리고, 종이에서 새로 누르면 그 되풀이까지 듣는다', async (k) => {
    const s = await setup(['가나다라마바']);
    key(s.ta, 'ArrowRight');
    for (let i = 0; i < 3; i++) key(s.ta, 'ArrowRight', { repeat: true });
    s.ta.focus();
    expect(await again(s, k)).toEqual([true, true]);
    expect(texts(s)).toEqual(['가나다라마바']);
    key(s.ta, k);
    key(s.ta, 'Shift', { shiftKey: true });
    await again(s, k);
    expect(texts(s)).toEqual({ Enter: ['가나다라', '', '', '마바'], Backspace: ['가마바'], Delete: ['가나다라'] }[k]);
    // 초점이 나갔다 오면 다시 남의 것이다.
    const was = texts(s);
    s.ta.blur();
    s.ta.focus();
    await again(s, k);
    expect(texts(s)).toEqual(was);
  });

  test.each(['Process', 'Backspace'])('조합을 지우며 누르고 있는 Backspace(입력기가 %s로 알린다)는 조합이 끝난 뒤 앞의 글을 이어 지운다', async (name) => {
    const s = await setup(['가나다']);
    await end(s);
    s.ta.focus();
    const ime = (type: string, data: string) => s.ta.dispatchEvent(new CompositionEvent(type, { data, bubbles: true }));
    key(s.ta, 'Process', { keyCode: 229 });
    ime('compositionstart', '');
    ime('compositionupdate', '하');
    key(s.ta, name, { keyCode: 229, isComposing: true });
    ime('compositionupdate', 'ㅎ');
    expect(await again(s, name, { keyCode: 229, isComposing: true }, 1), '입력기가 쥔 되풀이는 막지 않는다').toEqual([false]);
    ime('compositionupdate', '');
    ime('compositionend', '');
    await again(s, 'Backspace', { keyCode: 8 });
    expect(texts(s)).toEqual(['가']);
  });

  test('조합하다 누른 Ctrl+Backspace도 누르고 있는 동안 이어 지운다', async () => {
    const s = await setup(['가나 다라 마바']);
    await end(s);
    s.ta.focus();
    s.ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '', bubbles: true }));
    s.ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: '하', bubbles: true }));
    key(s.ta, 'Backspace', { ctrlKey: true, keyCode: 8, isComposing: true });
    await s.editor.idle();
    const one = texts(s)[0];
    await again(s, 'Backspace', { ctrlKey: true, keyCode: 8 }, 1);
    expect(texts(s)[0].length).toBeLessThan(one.length);
  });

  test('WebKitGTK: 창 밖에서 뗀 글쇠를 돌아와 다시 누르면 한 번 듣고, 밖에서 누른 채 온 것은 하나만 듣는다', async () => {
    vi.spyOn(navigator, 'platform', 'get').mockReturnValue('Linux x86_64');
    const s = await setup(['가']);
    s.ta.focus();
    const at = (n: number, repeat: boolean) => {
      const e = new KeyboardEvent('keydown', { key: 'Enter', repeat, bubbles: true, cancelable: true });
      Object.defineProperty(e, 'timeStamp', { value: n });
      s.ta.dispatchEvent(e);
    };
    const back = () => {
      s.ta.blur();
      s.ta.focus();
      window.dispatchEvent(new Event('focus'));
    };
    at(0, false);
    back();
    at(900, true);
    await s.editor.idle();
    expect(texts(s)).toEqual(['', '', '가']);
    window.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter' }));
    back();
    at(2000, false);
    for (let n = 1; n < 20; n++) at(2000 + n * 40, true);
    await s.editor.idle();
    expect(texts(s)).toEqual(['', '', '', '가']);
    vi.restoreAllMocks();
  });
});
