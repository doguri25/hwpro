// 막대에서 시작한 일(쪽 가기·기호·서식·바뀐 곳)이 끝난 뒤의 고르기·초점·알림. 앱 전체를 가짜 백엔드로 띄운다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { FakeBackend } from './backend.fake';
import type { CellStep, EditCmd, TextPos } from './protocol';

const h = vi.hoisted(() => ({ fake: null as unknown as FakeBackend }));
const photo = vi.hoisted(() => ({ gate: null as Promise<void> | null }));
vi.mock('./picture/convert', async (original) => {
  const real = await original<typeof import('./picture/convert')>();
  return {
    ...real,
    preparePicture: async (file: File, _convert?: unknown, onConvert?: () => void) => {
      if (photo.gate) {
        onConvert?.();
        await photo.gate;
      }
      return { blob: file };
    },
  };
});
vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: async () => undefined }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onDragDropEvent: async () => () => {} }) }));
vi.mock('./backend', async (original) => {
  const real = await original<typeof import('./backend')>();
  const { FakeBackend } = await import('./backend.fake');
  h.fake = new FakeBackend();
  return { ...real, backend: h.fake };
});

let app: Record<string, unknown> | null = null;
async function settle(): Promise<void> {
  for (let i = 0; i < 25; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 2));
  }
  flushSync();
}
const paper = () => document.querySelector<HTMLTextAreaElement>('textarea.surface')!;
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const note = () => document.querySelector('p.note[role="status"]')?.textContent?.trim();
const options = () => document.querySelectorAll('[role="option"]').length;
const edits = () => h.fake.calls.filter((c) => c.name === 'doc_edit').flatMap((c) => (c.args as { cmds: EditCmd[] }).cmds);
async function key(el: Element, k: string, init: KeyboardEventInit = {}): Promise<KeyboardEvent> {
  const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
  el.dispatchEvent(e);
  await settle();
  return e;
}
async function command(text: string, enter = true): Promise<void> {
  bar().focus();
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  await settle();
  if (enter) await key(bar(), 'Enter');
}
/** 첫 쪽의 점(쪽 px)을 누른다. */
async function press(x: number, y: number): Promise<void> {
  const box = document.querySelector<HTMLElement>('.canvas .slot')!.style;
  const zoom = parseFloat(box.width) / 794;
  const scroller = document.querySelector<HTMLElement>('.scroller')!;
  const at = { clientX: parseFloat(box.left) + x * zoom, clientY: parseFloat(box.top) - scroller.scrollTop + y * zoom, button: 0, bubbles: true, cancelable: true };
  scroller.dispatchEvent(new PointerEvent('pointerdown', at));
  window.dispatchEvent(new PointerEvent('pointerup', at));
  await settle();
}

const LONG = Array.from({ length: 40 }, (_, i) => `문단 ${i}`);
const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 50, 0, 0, 0, 50, 8, 6, 0, 0, 0]);
/** 두 쪽 문서의 첫 쪽에 그림을 넣고 고른다. */
async function openPicked(): Promise<void> {
  const { docId } = h.fake.addEditable('그림.hwp', LONG);
  const { name } = await h.fake.picPut(docId, PNG);
  await h.fake.docEdit(docId, [{ kind: 'InsertPicture', at: { section: 0, para: 10, offset: 0, cell: [] }, name, width: null, height: null, placement: 'inline' }]);
  h.fake.emitDocsAdded([await h.fake.docStatus(docId)]);
  await settle();
  const p = (await h.fake.docPictures(docId, [0])).pages[0].pictures[0];
  await press(p.x + 3, p.y + 3);
  h.fake.calls.length = 0;
}
/** 표 문서를 열어 칸 둘을 고른다. 가짜는 칸 누르기와 칸 모양 물음을 모르므로 핵심부처럼 답하게 한다. */
async function openCells(first: () => Promise<unknown> = async () => {}): Promise<void> {
  const { docId } = h.fake.addTableSample('표.hwp');
  const cell = (await h.fake.tables(docId, [0])).pages[0].tables[0].cells[2];
  const { docHit, docFormat } = h.fake;
  vi.spyOn(h.fake, 'docHit').mockImplementation(async (id, page, x, y) =>
    x >= cell.x && x <= cell.x + cell.w && y >= cell.y && y <= cell.y + cell.h
      ? { pos: cell.start, rect: { page, x: cell.x + 4, y: cell.y + 2, height: 20 } }
      : docHit.call(h.fake, id, page, x, y),
  );
  const body = (p: TextPos): TextPos => ({ ...p, para: 0, offset: 0, cell: [] as CellStep[] });
  vi.spyOn(h.fake, 'docFormat').mockImplementation(async (id, a, b) => {
    if (a.cell.length === 0) return docFormat.call(h.fake, id, a, b);
    const s = await docFormat.call(h.fake, id, body(a), body(b));
    return { ...s, chars: { ...s.chars, size: 700 } };
  });
  h.fake.emitDocsAdded([await h.fake.docStatus(docId)]);
  await settle();
  await first();
  await press(cell.x + 6, cell.y + 8);
  await key(paper(), 'F5');
  await key(paper(), 'ArrowRight', { shiftKey: true });
}

beforeEach(async () => {
  vi.stubGlobal('ResizeObserver', class {
    constructor(private cb: ResizeObserverCallback) {}
    observe(el: Element) { this.cb([{ target: el } as ResizeObserverEntry], this as unknown as ResizeObserver); }
    unobserve() {}
    disconnect() {}
  });
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(1000);
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(900);
  const { default: App } = await import('../App.svelte');
  app = mount(App, { target: document.body });
  await settle();
});
afterEach(async () => {
  if (app) await unmount(app);
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  for (const d of await h.fake.docList()) await h.fake.docClose(d.docId);
  h.fake.calls.length = 0;
  document.body.innerHTML = '';
});

test('/쪽 2로 가면 앞 쪽에서 고른 그림이 풀려 Backspace가 지우지 않는다', async () => {
  await openPicked();
  await command('/쪽 2');
  await key(paper(), 'Backspace');
  expect(edits().map((c) => c.kind)).toEqual(['JoinWithPrevious']);
});

test('/쪽으로 가면 고른 칸도 풀린다', async () => {
  await openCells();
  await command('/쪽 1');
  await key(paper(), 'Delete');
  expect(edits().some((c) => c.kind === 'DeleteRange' && c.from.cell.length > 0)).toBe(false);
});

test('/기호 뒤 Backspace는 고른 그림이 아니라 넣은 글자를 지운다', async () => {
  await openPicked();
  await command('/기호 참고');
  await key(paper(), 'Backspace');
  expect(edits().map((c) => c.kind)).toEqual(['InsertText', 'DeleteRange']);
});

test('칸을 고르고 Alt+C를 누르면 고른 칸마다 입히고 기억은 그대로다', async () => {
  const altC = () => key(paper(), 'c', { code: 'KeyC', altKey: true });
  await openCells(async () => {
    await press(80, 80);
    await altC();
    expect(note()).toContain('서식을 기억했습니다');
  });
  // 가짜는 칸 안의 모양 명령을 모른다: 보낸 것을 적어 두고 본문 자리로 바꿔 실행한다.
  const sent: EditCmd[][] = [];
  const { docEdit } = h.fake;
  const spy = vi.spyOn(h.fake, 'docEdit').mockImplementation((id, cmds) => {
    sent.push(cmds);
    const body = (p: TextPos): TextPos => ({ ...p, para: 0, offset: 0, cell: [] });
    return docEdit.call(h.fake, id, cmds.map((c) => ('start' in c && c.start.cell.length > 0 ? { ...c, start: body(c.start), end: body(c.end) } : c) as EditCmd));
  });
  await altC();
  const chars = sent.flat().filter((c) => c.kind === 'FormatChars');
  expect(chars).toHaveLength(2);
  expect(chars.map((c) => c.kind === 'FormatChars' && [c.start.cell.at(-1)?.cell, c.props.size])).toEqual([[2, 1000], [3, 1000]]);
  expect(sent).toHaveLength(1);
  spy.mockRestore();
  expect(note()).toContain('서식을 입혔습니다');
  await press(80, 80);
  await key(paper(), 'ArrowRight', { shiftKey: true });
  h.fake.calls.length = 0;
  await altC();
  expect(edits().find((c) => c.kind === 'FormatChars')).toMatchObject({ props: { size: 1000 } });
});

test('조합 중 Alt+G도 조합 글을 넣고 쪽 막대를 연다', async () => {
  h.fake.emitDocsAdded([h.fake.addEditable('글.hwp', LONG)]);
  await settle();
  paper().dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
  paper().dispatchEvent(new CompositionEvent('compositionupdate', { data: '한', bubbles: true }));
  await settle();
  const e = await key(paper(), 'g', { code: 'KeyG', altKey: true, isComposing: true });
  expect(e.defaultPrevented).toBe(true);
  expect(bar().value).toBe('/쪽 ');
  expect(document.activeElement).toBe(bar());
  expect(edits()).toMatchObject([{ kind: 'InsertText', text: '한' }]);
});

test('Alt+T로 연 막대와 Esc로 닫은 목록에서도 /기호 목록이 뜬다', async () => {
  h.fake.emitDocsAdded([h.fake.addEditable('글.hwp', LONG)]);
  await settle();
  await key(paper(), 't', { code: 'KeyT', altKey: true });
  await command('/기호', false);
  expect(options()).toBeGreaterThan(50);
  await key(bar(), 'Escape');
  expect(options()).toBe(0);
  await key(bar(), 'Enter');
  expect(options()).toBeGreaterThan(50);
});

test('/바뀐 곳 카드를 Esc로 닫으면 종이로 돌아온다. 단추로 열었으면 단추로', async () => {
  h.fake.emitDocsAdded([h.fake.addEditable('글.hwp', LONG)]);
  await settle();
  await command('/바뀐 곳');
  expect(document.querySelector('.savecard')).not.toBeNull();
  await key(document.activeElement!, 'Escape');
  expect(document.querySelector('.savecard')).toBeNull();
  expect(document.activeElement).toBe(paper());
  const state = document.querySelector<HTMLButtonElement>('button.state')!;
  state.click();
  await settle();
  await key(document.activeElement!, 'Escape');
  expect(document.activeElement).toBe(state);
});

test('찾기로 옮기거나 쪽을 나눠도 앞서 고른 그림이 풀린다', async () => {
  await openPicked();
  await key(paper(), 'f', { code: 'KeyF', ctrlKey: true });
  await command(bar().value + '문단 35');
  // 찾기는 미뤄서 묻는다.
  await vi.waitFor(async () => {
    await settle();
    expect(document.querySelector('[data-testid="find-live"]')?.textContent).toContain('1곳');
  });
  await key(bar(), 'Escape');
  await key(paper(), 'Backspace');
  expect(edits().some((c) => c.kind === 'DeletePicture')).toBe(false);
});

test('/쪽나누기 뒤 Backspace는 고른 그림을 지우지 않는다', async () => {
  await openPicked();
  await command('/쪽나누기');
  await key(paper(), 'Backspace');
  expect(edits().some((c) => c.kind === 'DeletePicture')).toBe(false);
});

/** 편집면에 사진 파일을 붙여 넣는다. */
async function paste(name = 'a.jpg'): Promise<void> {
  const file = new File([PNG as BlobPart], name, { type: 'image/jpeg' });
  const e = new Event('paste', { bubbles: true, cancelable: true });
  Object.defineProperty(e, 'clipboardData', { value: { getData: () => '', items: [{ kind: 'file', type: file.type, getAsFile: () => file }], files: [file] } });
  paper().dispatchEvent(e);
  await settle();
}
async function typeText(data: string): Promise<void> {
  paper().dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }));
  await settle();
}
function hold(): () => Promise<void> {
  let open = () => {};
  photo.gate = new Promise<void>((r) => (open = r));
  return async () => {
    photo.gate = null;
    open();
    await settle();
  };
}

test('사진을 바꾸는 동안 친 글은 사진 뒤에 들어가고, 바꾸는 중이라고 알린다', async () => {
  h.fake.emitDocsAdded([h.fake.addEditable('글.hwp', LONG)]);
  await settle();
  const done = hold();
  await paste();
  expect(note()).toContain('사진을 바꾸는 중');
  await typeText('하나');
  expect(edits()).toEqual([]);
  await done();
  await typeText('둘');
  expect(edits().map((c) => c.kind)).toEqual(['InsertPicture', 'InsertText', 'InsertText']);
  const [picture, one, two] = edits() as [Extract<EditCmd, { kind: 'InsertPicture' }>, Extract<EditCmd, { kind: 'InsertText' }>, Extract<EditCmd, { kind: 'InsertText' }>];
  expect([picture.at.offset, one.at.para, two.at.para, one.text, two.text]).toEqual([0, 0, 0, '하나', '둘']);
  expect(one.at.offset).toBeGreaterThanOrEqual(picture.at.offset);
  expect(two.at.offset).toBe(one.at.offset + 2);
  expect(note()).not.toContain('사진을 바꾸는 중');
});

// 건너뜀: 탭을 바꾸면 지금은 DocView가 내려가며 줄의 차례도 버려진다. "줄에 일이 남은 문서의 화면은 살려 둔다"(App·DocView,
// 다른 일감)가 합쳐지면 켠다. 사진 쪽은 변환부터 넣기까지 줄이 비지 않는다.
test.skip('사진을 바꾸는 동안 탭을 바꿔도 끝까지 넣는다', async () => {
  const first = h.fake.addEditable('하나.hwp', LONG);
  h.fake.emitDocsAdded([first]);
  await settle();
  const done = hold();
  await paste();
  h.fake.emitDocsAdded([h.fake.addEditable('둘.hwp', LONG)]);
  await settle();
  await done();
  const sent = h.fake.calls.filter((c) => c.name === 'doc_edit').map((c) => c.args as { docId: string; cmds: EditCmd[] });
  expect(sent).toMatchObject([{ docId: first.docId, cmds: [{ kind: 'InsertPicture' }] }]);
});
