// 편집면과 오른쪽 단추 메뉴에서 칸을 복사하고 붙인다(사건 길). 나누는 규칙은 cellClip, 차례는 cellClipboard의 시험이 본다.
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { CellRange, EditResult } from '../protocol';
import { CellClipboard } from '../table/cellClipboard';
import { cellAt } from '../table/grid';
import type { TableIntent } from '../table/tableKeys';
import { tableKey, type TableHost } from '../table/tableRoutes';
import { TableSession } from '../table/tableSession.svelte';
import { noteCopy } from './copies';
import { drained, EditorSession } from './editor.svelte';
import { holdAnswer } from './holdAnswer';
import EditSurface from './EditSurface.svelte';
import type { PagePlace } from './geometry';
import PaperMenu from './PaperMenu.svelte';
import { PAPER_MENU_TEXT as T } from './paperMenuText';

const places: PagePlace[] = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));
const at = (top: number, left: number, bottom = top, right = left): CellRange => ({ top, left, bottom, right });
let cleanup: (() => void)[] = [];
let board = '';
beforeEach(() => {
  board = '';
  noteCopy('', false);
  const value = { writeText: vi.fn(async (t: string) => void (board = t)), readText: vi.fn(async () => board) };
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value });
});
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

/** 3×3 표 문서(첫 줄 앞 두 칸은 합침: 합침 C / D E F / G H I)를 편집면과 메뉴에 띄운다. */
async function setup(isMac = false) {
  const fake = new FakeBackend({ clock: () => 0 });
  const docId = fake.addTableSample('t.hwp').docId;
  let tables: TableSession;
  const editor: EditorSession = new EditorSession(fake, docId, () => tables.want([0], editor.revision));
  tables = new TableSession(fake, docId);
  tables.want([0], editor.revision);
  await wait();
  const ref = tables.items.get(0)![0].at;
  const box = (r: number, c: number) => cellAt(tables.grid(ref)!, r, c)!;
  await editor.caretAt(box(1, 1).start);
  const said: string[] = [];
  const host: TableHost = { editor, tables, say: (m) => said.push(m), rejected: () => {} };
  const scroller = document.createElement('div');
  document.body.append(scroller);
  const props = { editor, backend: fake, docId, places, scroller, isMac, tables, cells: new CellClipboard(host, fake, docId), ontablekey: (it: TableIntent) => tableKey(host, it) };
  const surface = mount(EditSurface, { target: scroller, props });
  const view = { left: 0, top: 0, width: 800, height: 600 };
  const menu = mount(PaperMenu, { target: scroller, props: { editor, docId, places, scroller, view, surface: () => surface as never, isMac, tables, say: (m: string) => said.push(m) } });
  flushSync();
  cleanup.push(() => void unmount(menu), () => void unmount(surface), () => editor.dispose());
  const settle = async (ms = 0) => {
    for (let i = 0; i < 4; i++) {
      await editor.idle();
      await wait(ms);
      flushSync();
    }
  };
  const texts = (n = 0) => {
    const t = fake.tableState(docId, fake.tableRefs(docId)[n]);
    return Array.from({ length: t.rows }, (_, r) => t.cells.filter((c) => c.row === r).map((c) => c.text));
  };
  /** 칸을 고른다. `ready`면 칸 글을 미리 읽을 때까지 기다린다. */
  const select = async (r: CellRange, ready = true) => {
    tables.adopt({ table: ref, range: r });
    flushSync();
    if (ready) await wait(130);
  };
  const ta = scroller.querySelector('textarea')!;
  return { fake, docId, editor, tables, box, scroller, ta, said, settle, texts, select };
}

function clip(ta: HTMLElement, type: 'paste' | 'copy' | 'cut', data: Record<string, string> = {}) {
  const e = new Event(type, { bubbles: true, cancelable: true });
  const store = { ...data };
  Object.defineProperty(e, 'clipboardData', { value: { getData: (t: string) => store[t] ?? '', setData: (t: string, v: string) => (store[t] = v) } });
  ta.dispatchEvent(e);
  return { e, store };
}
function key(ta: HTMLElement, k: string, init: KeyboardEventInit = {}) {
  const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
  ta.dispatchEvent(e);
  return e;
}
const typed = (ta: HTMLElement, data: string) => ta.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }));
const bar = () => document.querySelector('[role="toolbar"][aria-label="편집 메뉴"]');
const item = (label: string) => [...(bar()?.querySelectorAll('button') ?? [])].find((b) => b.textContent === label)!;

describe('칸 복사·붙여넣기(편집면)', () => {
  test('고른 칸을 복사하면 글과 표가 함께 실리고, 잘라내면 지워진다', async () => {
    const { ta, select, settle, texts } = await setup();
    await select(at(1, 0, 2, 1));
    const c = clip(ta, 'copy');
    expect(c.e.defaultPrevented).toBe(true);
    expect(c.store['text/plain']).toBe('D\tE\nG\tH');
    expect(c.store['text/html']).toContain('<table>');
    expect(texts()[1]).toEqual(['D', 'E', 'F']);
    expect(clip(ta, 'cut').store['text/plain']).toBe('D\tE\nG\tH');
    await settle();
    expect(texts()).toEqual([['합침', 'C'], ['', '', 'F'], ['', '', 'I']]);
  });

  test('미리 읽기 전에 누른 복사는 비동기 길로 쓰고, 곧바로 붙이면 그 칸들이 붙는다', async () => {
    const { ta, select, settle, texts, box, editor } = await setup();
    await select(at(1, 0, 1, 1), false);
    expect(clip(ta, 'copy').e.defaultPrevented).toBe(true);
    key(ta, 'ArrowDown');
    clip(ta, 'paste', { 'text/plain': '옛 글' });
    await settle();
    expect(board).toBe('D\tE');
    expect(texts()[2]).toEqual(['D', 'E', 'I']);
    expect(editor.caret?.pos).toEqual({ ...box(2, 0).start, offset: 1 });
  });

  test('붙여넣기 사건의 표를 칸마다 나누고, 뒤에 친 글은 그 뒤에 들어간다', async () => {
    const { ta, settle, texts, tables } = await setup();
    const p = clip(ta, 'paste', { 'text/plain': '1\r\n2\r\n', 'text/html': '<table><tr><td>1</td></tr><tr><td>2</td></tr></table>' });
    typed(ta, '뒤');
    expect(p.e.defaultPrevented).toBe(true);
    await settle();
    expect(texts()).toEqual([['합침', 'C'], ['D', '1뒤', 'F'], ['G', '2', 'I']]);
    // 글쇠 사건 없이 들어온 글(입력기·받아쓰기)이어도, 이어 치고 있으면 칸을 고르지 않는다.
    expect(tables.selection).toBeNull();
  });

  test('Ctrl+Shift+V(맥은 Cmd+Shift+V)는 칸 묶음도 글로 넣는다', async () => {
    for (const mac of [false, true]) {
      const { ta, settle, texts, select, tables, said } = await setup(mac);
      const mod = mac ? { metaKey: true } : { ctrlKey: true };
      board = '1\t2';
      await select(at(1, 0, 1, 1), false);
      expect(key(ta, 'V', { ...mod, shiftKey: true, code: 'KeyV' }).defaultPrevented).toBe(true);
      typed(ta, 'x');
      await settle();
      expect(texts()[1]).toEqual(['D', '1\t2xE', 'F']);
      expect(tables.selection).toBeNull();
      // 한글 입력 상태의 글쇠도 듣는다. 글이 없으면 까닭을 말한다.
      board = '';
      key(ta, 'Process', { ...mod, shiftKey: true, code: 'KeyV', keyCode: 229 });
      await settle();
      expect(said).toHaveLength(1);
      expect(said[0]).toContain('붙일 글이 없습니다');
    }
  });

  test('이 앱에서 글로 복사한 탭 든 글은 다시 붙여도 글이다', async () => {
    const { ta, editor, settle, fake, docId } = await setup();
    await editor.caretAt({ section: 0, para: 6, offset: 0, cell: [] });
    typed(ta, '가\t나');
    for (let i = 0; i < 3; i++) editor.dispatch({ kind: 'move', motion: 'left', extend: true });
    await settle();
    const { store } = clip(ta, 'copy');
    expect(store['text/plain']).toBe('가\t나');
    await editor.caretAt({ section: 0, para: 0, offset: 0, cell: [] });
    clip(ta, 'paste', { 'text/plain': '가\t나' });
    await settle();
    expect(fake.tableRefs(docId)).toHaveLength(1);
    expect(fake.textOf(docId)[0]).toBe('가\t나표 앞 문단입니다.');
  });
});

describe('붙이는 동안과 붙인 뒤', () => {
  const body = { section: 0, para: 6, offset: 0, cell: [] };
  const compose = (ta: HTMLElement, text: string) => {
    ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '', bubbles: true }));
    ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: text, bubbles: true }));
  };

  test('뒤에 시작한 한글 조합은 붙이는 묶음이 나가도 남고, 편집 세션이 내려가면 문서에 들어간다', async () => {
    // 친 글, 표 만들기, 채우기의 답을 하나씩 붙든 채 내려간다. 0이면 모두 끝난 뒤다.
    for (const [text, nths] of [['보통', [0, 1, 2]], ['1\t2', [0, 1, 2, 3]]] as const) {
      for (const nth of nths) {
        const { fake, docId, editor, ta, texts } = await setup();
        // 가짜는 칸 안 조합을 모른다: 핵심부처럼 받아 준다.
        const whole = fake.docCompose.bind(fake);
        fake.docCompose = (id, pos, t, after) =>
          pos.cell.length === 0 ? whole(id, pos, t, after) : Promise.resolve({ docId: id, revision: editor.revision, pageCount: 1, caret: { pos: { ...pos, offset: pos.offset + t.length }, rect: null } } as unknown as EditResult);
        await editor.caretAt(body);
        const h = holdAnswer(fake, 'docEdit', nth);
        typed(ta, '앞');
        clip(ta, 'paste', { 'text/plain': text });
        compose(ta, '가');
        await (nth ? h.asked : editor.idle());
        expect(editor.composing).toBe('가');
        editor.dispose();
        h.free();
        await drained(docId);
        if (text === '보통') expect(fake.textOf(docId)[6], `${nth}`).toBe('앞보통가표 뒤 문단입니다.');
        else expect(texts(1), `${nth}`).toEqual([['1가', '2']]);
      }
    }
  });

  test('새 표를 만들 수 없어 거절돼도 뒤에 시작한 조합은 남는다', async () => {
    const { fake, editor, ta } = await setup();
    await editor.caretAt(body);
    fake.setLatency(10);
    fake.rejectNextEdit('ODT_EDIT_UNSUPPORTED');
    clip(ta, 'paste', { 'text/plain': '1\t2' });
    compose(ta, '가');
    await wait(25);
    expect(editor.composing).toBe('가');
    await wait(100);
    expect(editor.composing).toBe('가');
  });

  test('치는 중에 붙이고 곧바로 다른 칸들을 끌어 골라도 커서 자리에 들어간다', async () => {
    const { fake, docId, editor, ta, box, scroller, settle, texts } = await setup();
    await editor.caretAt(body);
    fake.setLatency(20);
    typed(ta, '가');
    clip(ta, 'paste', { 'text/plain': '보통 글' });
    const mid = (r: number, c: number) => ({ clientX: box(r, c).x + box(r, c).w / 2, clientY: box(r, c).y + box(r, c).h / 2, button: 0, buttons: 1, bubbles: true });
    scroller.dispatchEvent(new PointerEvent('pointerdown', mid(1, 0)));
    scroller.dispatchEvent(new PointerEvent('pointermove', mid(2, 1)));
    window.dispatchEvent(new PointerEvent('pointerup', mid(2, 1)));
    await settle(60);
    expect(fake.textOf(docId)[6]).toBe('가보통 글표 뒤 문단입니다.');
    expect(texts()).toEqual([['합침', 'C'], ['D', 'E', 'F'], ['G', 'H', 'I']]);
  });

  test('붙인 뒤 Tab은 다음 칸으로, Shift+Tab은 앞 칸으로 간다', async () => {
    for (const [shiftKey, col] of [[false, 2], [true, 0]] as const) {
      const { editor, ta, box, settle, tables, texts } = await setup();
      clip(ta, 'paste', { 'text/plain': '1\t2' });
      await settle();
      expect(tables.selection?.range).toEqual(at(1, 1, 1, 2));
      expect(key(ta, 'Tab', { shiftKey }).defaultPrevented).toBe(true);
      typed(ta, '3');
      await settle();
      expect(tables.selection).toBeNull();
      expect(texts()[1]).toEqual(shiftKey ? ['3D', '1', '2'] : ['D', '1', '32']);
      expect(editor.caret?.pos).toEqual({ ...box(1, col).start, offset: 1 });
    }
  });

  test('칸 고르기를 옮긴 뒤의 Tab은 고른 칸에서 옮겨 간다. 마지막 칸이면 줄을 넣는다', async () => {
    const { ta, box, settle, tables, select, editor, texts } = await setup();
    await select(at(1, 0), false);
    key(ta, 'ArrowDown');
    key(ta, 'Tab');
    await settle();
    expect(editor.caret?.pos).toEqual(box(2, 1).start);
    await select(at(2, 2), false);
    key(ta, 'Tab');
    await settle();
    expect(tables.selection).toBeNull();
    expect(texts()).toHaveLength(4);
  });
});

describe('칸 복사·붙여넣기(오른쪽 단추 메뉴)', () => {
  async function open(s: Awaited<ReturnType<typeof setup>>, r: number, c: number) {
    const b = s.box(r, c);
    const init = { clientX: b.x + b.w / 2, clientY: b.y + b.h / 2, button: 2, bubbles: true, cancelable: true };
    s.scroller.dispatchEvent(new PointerEvent('pointerdown', init));
    s.scroller.dispatchEvent(new MouseEvent('contextmenu', init));
    await s.settle();
  }

  test('고른 칸 안을 누르면 고르기가 남고 복사·잘라내기가 켜진다. 밖을 누르면 풀린다', async () => {
    const s = await setup();
    await s.select(at(1, 0, 1, 1));
    await open(s, 1, 0);
    expect(s.tables.selection?.range).toEqual(at(1, 0, 1, 1));
    expect(item(T.copy).getAttribute('aria-disabled')).not.toBe('true');
    item(T.cut).click();
    await s.settle();
    expect(board).toBe('D\tE');
    expect(s.texts()[1]).toEqual(['', '', 'F']);
    await open(s, 2, 2);
    expect(s.tables.selection).toBeNull();
    expect(item(T.copy).getAttribute('aria-disabled')).toBe('true');
  });

  test('메뉴로 복사한 칸은(글만 실린다) 메뉴로 붙여도 칸이다', async () => {
    const s = await setup();
    await s.select(at(1, 0, 2, 0));
    await open(s, 1, 0);
    item(T.copy).click();
    await s.settle();
    expect(board).toBe('D\nG');
    await s.select(at(1, 2));
    await open(s, 1, 2);
    item(T.paste).click();
    await s.settle();
    expect(s.texts()).toEqual([['합침', 'C'], ['D', 'E', 'D'], ['G', 'H', 'G']]);
  });

  test('엑셀의 한 열은 메뉴로 붙여도(글만 읽는다) 고른 한 열에 나뉜다', async () => {
    const paste = async (text: string, r: CellRange) => {
      const s = await setup();
      board = text;
      await s.select(r);
      await open(s, r.top, r.left);
      item(T.paste).click();
      await s.settle();
      return s.texts();
    };
    expect(await paste('10\r\n20\r\n', at(1, 2, 2, 2))).toEqual([['합침', 'C'], ['D', 'E', '10'], ['G', 'H', '20']]);
    // 한 칸이면 고른 칸마다. 엑셀이 붙인 끝 줄바꿈은 뗀다.
    expect(await paste('10\r\n', at(1, 2, 2, 2))).toEqual([['합침', 'C'], ['D', 'E', '10'], ['G', 'H', '10']]);
    // 줄 수가 맞지 않거나 한 칸·여러 열을 골랐으면 여러 줄 글이다.
    expect(await paste('1\n2\n3', at(1, 2, 2, 2))).toEqual([['합침', 'C'], ['D', 'E', '1\n2\n3'], ['G', 'H', '1\n2\n3']]);
    expect(await paste('1\n2', at(1, 0))).toEqual([['합침', 'C'], ['1\n2', 'E', 'F'], ['G', 'H', 'I']]);
    expect((await paste('1\n2', at(1, 0, 2, 1)))[2]).toEqual(['1\n2', '1\n2', 'I']);
    // 엑셀이 감싼 칸 하나는 따옴표를 벗긴다. 글 가운데의 따옴표는 글자다.
    expect((await paste('"가\n나"\r\n', at(1, 0)))[1]).toEqual(['가\n나', 'E', 'F']);
    expect((await paste('그는 "가\n나"', at(1, 0)))[1]).toEqual(['그는 "가\n나"', 'E', 'F']);
    // 끝에 줄바꿈이 없으면 엑셀 칸이 아니라 큰따옴표로 묶은 글이다.
    expect((await paste('"가\n나"', at(1, 0)))[1]).toEqual(['"가\n나"', 'E', 'F']);
    expect((await paste('"a\tb"', at(1, 0)))[1]).toEqual(['"a\tb"', 'E', 'F']);
  });

  test('들여쓴 문장과 번호 목록은 메뉴로 붙여도(글만 읽는다) 그 칸의 글이고 옆 칸은 그대로다', async () => {
    for (const text of ['\t들여쓴 문장', '1.\t목적\n2.\t범위']) {
      const s = await setup();
      board = text;
      const d = s.box(1, 0);
      // 가짜는 누른 자리의 칸을 모른다.
      vi.spyOn(s.fake, 'docHit').mockResolvedValue({ pos: d.start, rect: { page: 0, x: d.x + 2, y: d.y + 2, height: 20 } });
      await open(s, 1, 0);
      item(T.paste).click();
      await s.settle();
      expect(s.texts()[1].slice(1)).toEqual(['E', 'F']);
      expect(s.texts()[2]).toEqual(['G', 'H', 'I']);
      expect(s.texts()[1][0]).toContain(text.split('\n')[0].trim());
    }
  });

  test('이 앱에서 글로 복사한 여러 줄은 메뉴로 한 열에 붙여도 칸마다 그 글이다', async () => {
    const s = await setup();
    board = '10\n20';
    noteCopy(board, false);
    await s.select(at(1, 2, 2, 2));
    await open(s, 1, 2);
    item(T.paste).click();
    await s.settle();
    expect(s.texts().slice(1)).toEqual([['D', 'E', '10\n20'], ['G', 'H', '10\n20']]);
  });

  test('메뉴가 떠 있는 동안 칸 선택이 달라지면 거둔다', async () => {
    const s = await setup();
    await s.select(at(1, 0));
    await open(s, 1, 0);
    expect(bar()).not.toBeNull();
    s.tables.clear();
    flushSync();
    expect(bar()).toBeNull();
  });
});
