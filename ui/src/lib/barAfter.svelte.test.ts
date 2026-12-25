// 막대에서 시작한 일(쪽 가기·기호·서식·바뀐 곳)이 끝난 뒤의 고르기·초점·알림. 앱 전체를 가짜 백엔드로 띄운다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { FakeBackend } from './backend.fake';
import type { CellStep, EditCmd, TextPos } from './protocol';

const h = vi.hoisted(() => ({ fake: null as unknown as FakeBackend }));
const photo = vi.hoisted(() => ({ gate: null as Promise<void> | null, converted: 0 }));
const tauri = vi.hoisted(() => ({ handlers: new Map<string, (e: { payload: unknown }) => void>(), invoked: [] as string[] }));
vi.mock('./picture/convert', async (original) => {
  const real = await original<typeof import('./picture/convert')>();
  return {
    ...real,
    preparePicture: async (_file: unknown, _convert?: unknown, onConvert?: () => void) => {
      photo.converted++;
      if (photo.gate) {
        onConvert?.();
        await photo.gate;
      }
      return { blob: null };
    },
  };
});
vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: async (name: string) => void tauri.invoked.push(name) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, f: (e: { payload: unknown }) => void) => {
    tauri.handlers.set(name, f);
    return () => {};
  },
}));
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
  expect(sent.flat().map((c) => c.kind === 'PasteFormat' && c.start.cell.at(-1)?.cell)).toEqual([2, 3]);
  expect(sent).toHaveLength(1);
  spy.mockRestore();
  expect(note()).toContain('서식을 입혔습니다');
  await press(80, 80);
  await key(paper(), 'ArrowRight', { shiftKey: true });
  h.fake.calls.length = 0;
  await altC();
  expect(edits().map((c) => c.kind)).toEqual(['PasteFormat']);
});

test('고른 칸 가운데 잠긴 칸이 있어도 나머지에는 입히고 몇 문단을 두었는지 말한다', async () => {
  const altC = () => key(paper(), 'c', { code: 'KeyC', altKey: true });
  await openCells(async () => {
    await press(80, 80);
    await altC();
  });
  const { docEdit } = h.fake;
  const [{ docId }] = await h.fake.docList();
  h.fake.lockParagraph(docId, 6);
  // 칸 3의 문단을 잠긴 본문 문단 6으로 바꿔 실행한다.
  vi.spyOn(h.fake, 'docEdit').mockImplementation((id, cmds) => {
    const body = (p: TextPos): TextPos => ({ ...p, para: p.cell[0].cell === 3 ? 6 : 0, offset: 0, cell: [] });
    return docEdit.call(h.fake, id, cmds.map((c) => ('start' in c ? { ...c, start: body(c.start), end: body(c.end) } : c) as EditCmd));
  });
  await altC();
  expect(note()).toContain('잠긴 문단 1개는 그대로 두었습니다');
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
  // 입력기가 끝을 보내지 않으면 잠깐 기다린 뒤 아는 글을 넣는다.
  await vi.waitFor(() => expect(edits()).toMatchObject([{ kind: 'InsertText', text: '한' }]), 3000);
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
  }, 10_000);
  await key(bar(), 'Escape');
  await key(paper(), 'Backspace');
  expect(edits().some((c) => c.kind === 'DeletePicture')).toBe(false);
}, 20_000);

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

type Cmd<K extends EditCmd['kind']> = Extract<EditCmd, { kind: K }>;
const pictures = () => edits().filter((c): c is Cmd<'InsertPicture'> => c.kind === 'InsertPicture');
async function openLong(): Promise<string> {
  const { docId } = h.fake.addEditable('글.hwp', LONG);
  h.fake.emitDocsAdded([await h.fake.docStatus(docId)]);
  await settle();
  return docId;
}
/** 문단 `para`의 `chars`자 뒤를 누른다. */
const pressAt = (para: number, chars: number) => press(72 + chars * 10 + 1, 72 + para * 20 + 4);
/** 종이 위에 그림 파일을 끌어다 놓는다. */
async function drop(x: number, y: number): Promise<void> {
  const box = document.querySelector<HTMLElement>('.canvas .slot')!.style;
  const zoom = parseFloat(box.width) / 794;
  const scroller = document.querySelector<HTMLElement>('.scroller')!;
  const e = new Event('drop', { bubbles: true, cancelable: true });
  Object.defineProperties(e, {
    dataTransfer: { value: { files: [new File([PNG as BlobPart], 'b.png', { type: 'image/png' })], types: ['Files'] } },
    clientX: { value: parseFloat(box.left) + x * zoom },
    clientY: { value: parseFloat(box.top) - scroller.scrollTop + y * zoom },
  });
  scroller.dispatchEvent(e);
  await settle();
}

test('사진을 바꾸는 동안 친 글은 바로 나가고, 사진은 붙인 자리(그 글 앞)에 들어간다', async () => {
  await openLong();
  const done = hold();
  await paste();
  expect(note()).toContain('사진을 바꾸는 중');
  await typeText('하나');
  expect(edits().map((c) => c.kind)).toEqual(['InsertText']);
  await done();
  await typeText('둘');
  expect(edits().map((c) => c.kind)).toEqual(['InsertText', 'InsertPicture', 'InsertText']);
  expect(pictures()[0].at).toMatchObject({ para: 0, offset: 0 });
  // 커서는 튀지 않는다: 이어 친 글은 친 자리 뒤에.
  expect(edits()[2]).toMatchObject({ text: '둘', at: { para: 0, offset: 2 } });
  expect(note()).toContain('사진을 넣었습니다');
});

test('바꾸는 동안 다른 문단에서 계속 치면 사진이 들어와도 그 자리에 이어 쳐진다', async () => {
  await openLong();
  const done = hold();
  await paste();
  await pressAt(12, 2);
  await typeText('여기');
  await done();
  await typeText('계속');
  const texts = edits().filter((c): c is Cmd<'InsertText'> => c.kind === 'InsertText');
  expect(texts.map((c) => [c.text, c.at.para, c.at.offset])).toEqual([['여기', 12, 2], ['계속', 12, 4]]);
  expect(pictures()[0].at).toMatchObject({ para: 0, offset: 0 });
});

test('조합 중에 사진이 들어와도 조합이 끊기지 않는다', async () => {
  await openLong();
  const done = hold();
  await paste();
  await pressAt(12, 2);
  const ta = paper();
  ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '' }));
  const compose = async (data: string) => {
    ta.value = data;
    ta.dispatchEvent(new InputEvent('input', { inputType: 'insertCompositionText', data, isComposing: true, bubbles: true }));
    await settle();
  };
  await compose('ㅎ');
  await done();
  expect(pictures()).toHaveLength(1);
  await compose('한');
  ta.dispatchEvent(new CompositionEvent('compositionend', { data: '한' }));
  await settle();
  expect(edits().filter((c) => c.kind === 'InsertText')).toMatchObject([{ text: '한', at: { para: 12, offset: 2 } }]);
  expect(h.fake.textOf((await h.fake.docList())[0].docId)[12]).toBe('문단한 12');
});

test('사진을 바꾸는 동안 끝내면 친 글은 곧 핵심부로 가고 끝내기 마무리가 답한다', async () => {
  await openLong();
  const done = hold();
  await paste();
  await typeText('하나');
  tauri.invoked.length = 0;
  tauri.handlers.get('bitgeul://exit-settle')!({ payload: { token: 1 } });
  await vi.waitFor(() => expect(tauri.invoked).toContain('exit_settled'), { timeout: 4500 });
  expect(edits()).toMatchObject([{ kind: 'InsertText', text: '하나' }]);
  expect(note()).toContain('사진은 넣지 않았습니다');
  await done();
  expect(pictures()).toHaveLength(0);
}, 10_000);

test('잠긴 문단에 바꾸는 사진을 붙이면 넣었다고 하지 않고 까닭을 남긴다', async () => {
  const { docId } = h.fake.addEditable('글.hwp', LONG);
  h.fake.lockParagraph(docId, 0);
  h.fake.emitDocsAdded([await h.fake.docStatus(docId)]);
  await settle();
  const done = hold();
  await paste();
  await done();
  expect((await h.fake.docPictures(docId, [0])).pages[0].pictures).toHaveLength(0);
  expect(note()).toContain('잠겨 있습니다');
});

test('바꾸는 동안 다른 곳을 눌렀으면 Backspace는 그 자리의 글자를 지운다', async () => {
  await openLong();
  const done = hold();
  await paste();
  await pressAt(12, 2);
  await done();
  await key(paper(), 'Backspace');
  expect(edits().map((c) => c.kind)).toEqual(['InsertPicture', 'DeleteRange']);
});

test('손대지 않았으면 넣은 사진을 고른다', async () => {
  await openLong();
  const done = hold();
  await paste();
  await done();
  await key(paper(), 'Backspace');
  expect(edits().map((c) => c.kind)).toEqual(['InsertPicture', 'DeletePicture']);
});

test('바꾸는 동안 Enter를 치고 놓은 그림도 놓은 문단에, 붙인 차례대로 들어간다', async () => {
  await openLong();
  const done = hold();
  await paste();
  await key(paper(), 'Enter');
  // 나눈 뒤의 화면에서 '문단 15'(열일곱째 줄) 위에 놓고, 놓은 뒤에 또 나눈다.
  await drop(103, 72 + 16 * 20 + 4);
  await key(paper(), 'Enter');
  // 뒤의 것(PNG)은 바로 준비되지만 앞의 것을 기다린다.
  expect(pictures()).toHaveLength(0);
  await done();
  expect(pictures().map((c) => [c.at.para, c.at.offset])).toEqual([[0, 0], [17, 3]]);
});

test('놓은 뒤 앞에 친 글만큼 자리가 밀린다', async () => {
  await openLong();
  const done = hold();
  await paste();
  await pressAt(12, 0);
  await drop(103, 72 + 12 * 20 + 4);
  await typeText('하나');
  await done();
  expect(pictures()[1].at).toMatchObject({ para: 12, offset: 5 });
});

test('되돌리기가 끼면 지금 커서에 넣고 그렇게 말한다', async () => {
  await openLong();
  await typeText('글');
  const done = hold();
  await paste();
  await key(paper(), 'z', { code: 'KeyZ', ctrlKey: true });
  await pressAt(7, 1);
  await done();
  expect(pictures()[0].at).toMatchObject({ para: 7, offset: 1 });
  expect(note()).toContain('지금 커서 자리에 넣었습니다');
});

test('30초 안에 바뀌지 않으면 그만두고 말한다', async () => {
  await openLong();
  const done = hold();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval'] });
  try {
    const file = new File([PNG as BlobPart], 'a.jpg', { type: 'image/jpeg' });
    const e = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(e, 'clipboardData', { value: { getData: () => '', items: [{ kind: 'file', type: file.type, getAsFile: () => file }], files: [file] } });
    paper().dispatchEvent(e);
    await vi.advanceTimersByTimeAsync(31_000);
    expect(note()).toContain('30초 안에');
    expect(pictures()).toHaveLength(0);
  } finally {
    vi.useRealTimers();
    await done();
  }
});

test('바꾸는 중에 탭을 닫으면 넣지 못했다고 말한다', async () => {
  await openLong();
  const done = hold();
  await paste();
  await key(paper(), 'w', { code: 'KeyW', ctrlKey: true });
  await settle();
  expect(note()).toContain('사진을 넣지 못했습니다');
  await done();
  expect(pictures()).toHaveLength(0);
});

test('사진을 바꾸는 동안 탭을 바꿔도 끝까지 넣는다', async () => {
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

test('바꾸는 중에도 저장은 바로 나가고, 친 글은 이미 핵심부에 있다', async () => {
  await openLong();
  const done = hold();
  await paste();
  await typeText('하나');
  const before = h.fake.calls.length;
  await key(paper(), 's', { code: 'KeyS', ctrlKey: true });
  await vi.waitFor(() => expect(h.fake.calls.slice(before).map((c) => c.name)).toContain('doc_flush'));
  expect(edits()).toMatchObject([{ kind: 'InsertText', text: '하나' }]);
  await done();
});

test('다른 탭에서 바꾸던 사진도 끝내기는 기다리지 않고 그만둔다', async () => {
  await openLong();
  const done = hold();
  await paste();
  h.fake.emitDocsAdded([h.fake.addEditable('둘.hwp', LONG)]);
  await settle();
  tauri.invoked.length = 0;
  tauri.handlers.get('bitgeul://exit-settle')!({ payload: { token: 2 } });
  await vi.waitFor(() => expect(tauri.invoked).toContain('exit_settled'), { timeout: 4500 });
  expect(note()).toContain('사진은 넣지 않았습니다');
  await done();
  expect(pictures()).toHaveLength(0);
}, 10_000);

/** 크기(px)만 다른 PNG. `salt`가 다르면 다른 그림이다. */
const png = (px: number, salt = 0) => {
  const b = new Uint8Array([...PNG, salt]);
  b[19] = b[23] = px;
  return b;
};
/** 사진 여러 장을 한 번에 붙여 넣는다. */
async function pasteFiles(files: File[]): Promise<void> {
  const e = new Event('paste', { bubbles: true, cancelable: true });
  const items = files.map((f) => ({ kind: 'file', type: f.type, getAsFile: () => f }));
  Object.defineProperty(e, 'clipboardData', { value: { getData: () => '', items, files } });
  paper().dispatchEvent(e);
  await settle();
}
const photos = (n: number) => Array.from({ length: n }, (_, i) => new File([png(50, i + 1) as BlobPart], `${i}.jpg`, { type: 'image/jpeg' }));
const inDoc = async (docId: string) => (await h.fake.docPictures(docId, [0, 1])).pages.flatMap((p) => p.pictures);

test('바꾸는 동안 고른 다른 그림은 사진이 앞에 끼어도 그대로 골라져 있다', async () => {
  const { docId } = h.fake.addEditable('글.hwp', LONG);
  const { name } = await h.fake.picPut(docId, png(40));
  await h.fake.docEdit(docId, [{ kind: 'InsertPicture', at: { section: 0, para: 3, offset: 4, cell: [] }, name, width: null, height: null, placement: 'inline' }]);
  h.fake.emitDocsAdded([await h.fake.docStatus(docId)]);
  await settle();
  await pressAt(3, 0);
  const done = hold();
  await paste();
  const [x] = await inDoc(docId);
  await press(x.x + x.width - 3, x.y + x.height - 3);
  await done();
  h.fake.calls.length = 0;
  await key(paper(), 'Delete');
  expect(edits()).toMatchObject([{ kind: 'DeletePicture', target: { para: 3, control: 1 } }]);
  expect((await inDoc(docId)).map((p) => p.natural)).toEqual([[50, 50]]);
});

test('사진 아홉 장을 한 번에 붙이면 모두 차례대로 들어간다', async () => {
  const docId = await openLong();
  await pasteFiles(photos(9));
  await vi.waitFor(async () => expect(await inDoc(docId)).toHaveLength(9));
  expect(note()).not.toContain('BAD_ARGS');
});

test('바꾸는 사진 뒤에 아홉 장을 잇달아 붙여도 열 장이 모두 들어간다', async () => {
  const docId = await openLong();
  const done = hold();
  await paste();
  photo.gate = null;
  for (const f of photos(9)) await pasteFiles([f]);
  await done();
  await vi.waitFor(async () => expect(await inDoc(docId)).toHaveLength(10));
});

test('끝내기로 그만둔 뒤에는 남은 사진을 바꾸지 않고 "바꾸는 중"이라고 다시 말하지 않는다', async () => {
  await openLong();
  const first = hold();
  photo.converted = 0;
  await pasteFiles(photos(2));
  tauri.invoked.length = 0;
  tauri.handlers.get('bitgeul://exit-settle')!({ payload: { token: 3 } });
  await vi.waitFor(() => expect(tauri.invoked).toContain('exit_settled'), { timeout: 4500 });
  const second = hold();
  await first();
  expect(note()).toContain('사진은 넣지 않았습니다');
  expect(photo.converted).toBe(1);
  expect(h.fake.calls.filter((c) => c.name === 'pic_put')).toHaveLength(0);
  await second();
}, 10_000);

/** 문단 3에 크기가 다른 그림 가(40)·나(30)가 든 문서. */
async function openTwo(): Promise<string> {
  const { docId } = h.fake.addEditable('글.hwp', LONG);
  for (const [px, offset] of [[40, 2], [30, 4]]) {
    const { name } = await h.fake.picPut(docId, png(px));
    await h.fake.docEdit(docId, [{ kind: 'InsertPicture', at: { section: 0, para: 3, offset, cell: [] }, name, width: null, height: null, placement: 'inline' }]);
  }
  h.fake.emitDocsAdded([await h.fake.docStatus(docId)]);
  await settle();
  return docId;
}
/** 크기가 `px`인 그림을 눌러 고른다. */
async function pickPicture(docId: string, px: number): Promise<void> {
  const it = (await inDoc(docId)).find((p) => p.natural?.[0] === px)!;
  await press(it.x + it.width - 3, it.y + it.height - 3);
}
const sizes = async (docId: string) => (await inDoc(docId)).map((p) => p.natural?.[0]);
const ctrl = (code: 'KeyZ' | 'KeyY') => key(paper(), code.slice(3).toLowerCase(), { code, ctrlKey: true });

test('되돌리기로 사진이 빠지면 그림 고르기를 풀어 Delete가 옆 그림을 지우지 않는다', async () => {
  const docId = await openTwo();
  await pressAt(3, 0);
  await paste();
  await pickPicture(docId, 40);
  await ctrl('KeyZ');
  await key(paper(), 'Delete');
  expect(edits().filter((c) => c.kind === 'DeletePicture')).toHaveLength(0);
  expect(await sizes(docId)).toEqual([40, 30]);
});

test('다시 하기로 사진이 들어와도 그림 고르기를 풀어 Delete가 되살린 사진을 지우지 않는다', async () => {
  const docId = await openTwo();
  await pressAt(3, 0);
  await paste();
  await ctrl('KeyZ');
  await pickPicture(docId, 40);
  await ctrl('KeyY');
  await key(paper(), 'Delete');
  expect(edits().filter((c) => c.kind === 'DeletePicture')).toHaveLength(0);
  expect(await sizes(docId)).toEqual([50, 40, 30]);
});

test.each(['KeyZ', 'KeyY'] as const)('되돌리기·다시 하기는 고른 칸을 푼다(%s)', async (code) => {
  await openCells(async () => {
    await typeText('글');
    await typeText('둘');
    await ctrl('KeyZ');
    if (code === 'KeyZ') await ctrl('KeyY');
  });
  await ctrl(code);
  h.fake.calls.length = 0;
  await key(paper(), 'Delete');
  // 고른 칸이 남았으면 칸마다 지우기가 나간다.
  expect(edits().filter((c) => c.kind === 'DeleteRange' && c.from.cell.length > 0)).toHaveLength(0);
});

test('칸을 끌어 고르는 중에 다른 문단에 사진이 들어와도 끌기가 이어진다', async () => {
  const { docId } = h.fake.addTableSample('표.hwp');
  h.fake.emitDocsAdded([await h.fake.docStatus(docId)]);
  await settle();
  const done = hold();
  await paste();
  const center = async (row: number, col: number) => {
    const c = (await h.fake.tables(docId, [0])).pages[0].tables[0].cells.find((x) => x.row === row && x.col === col)!;
    const box = document.querySelector<HTMLElement>('.canvas .slot')!.style;
    const zoom = parseFloat(box.width) / 794;
    const scroller = document.querySelector<HTMLElement>('.scroller')!;
    return { clientX: parseFloat(box.left) + (c.x + c.w / 2) * zoom, clientY: parseFloat(box.top) - scroller.scrollTop + (c.y + c.h / 2) * zoom, button: 0, buttons: 1, bubbles: true, cancelable: true };
  };
  const send = async (target: EventTarget, type: string, row: number, col: number) => {
    target.dispatchEvent(new PointerEvent(type, await center(row, col)));
    await settle();
  };
  await send(document.querySelector('.scroller')!, 'pointerdown', 1, 0);
  await send(window, 'pointermove', 1, 1);
  await done();
  await send(window, 'pointermove', 2, 1);
  await send(window, 'pointerup', 2, 1);
  h.fake.calls.length = 0;
  await key(paper(), 'Delete');
  expect(edits().filter((c) => c.kind === 'DeleteRange')).toHaveLength(4);
});

/** 그림 넣기를 돌려주는 함수를 부를 때까지 붙든다. */
function slowInsert(): () => void {
  let go = () => {};
  const gate = new Promise<void>((r) => (go = r));
  const { docEdit } = h.fake;
  vi.spyOn(h.fake, 'docEdit').mockImplementation(async (id, cmds) => {
    if (cmds[0].kind === 'InsertPicture') await gate;
    return docEdit.call(h.fake, id, cmds);
  });
  return go;
}

test.each([
  [1, ''],
  [2, '사진 1장은 넣었고'],
])('넣는 중이던 사진이 들어갔으면 넣지 않았다고 하지 않는다(%i장)', async (n, partial) => {
  const docId = await openLong();
  const go = slowInsert();
  await pasteFiles(photos(n));
  tauri.invoked.length = 0;
  tauri.handlers.get('bitgeul://exit-settle')!({ payload: { token: 4 } });
  await settle();
  go();
  await vi.waitFor(() => expect(tauri.invoked).toContain('exit_settled'), { timeout: 4500 });
  await new Promise((r) => setTimeout(r, 400));
  await settle();
  expect(await inDoc(docId)).toHaveLength(1);
  if (partial) expect(note()).toContain(partial);
  else expect(note() ?? '').not.toContain('넣지 않았습니다');
}, 10_000);

/** 글 문서를 열고 사진 한 장을 고르게 해 둔다. 사진을 바꾸는 일은 `go`를 부를 때까지 끝나지 않는다. */
async function openSlowPhoto(): Promise<() => Promise<void>> {
  const { docId } = h.fake.addEditable('사진.hwp', ['가나다']);
  h.fake.emitDocsAdded([await h.fake.docStatus(docId)]);
  await settle();
  h.fake.pickedFiles = [{ name: 'a.png', bytes: PNG }];
  let open = () => {};
  photo.gate = new Promise<void>((r) => (open = r));
  return async () => {
    open();
    photo.gate = null;
    await settle();
  };
}
async function write(text: string): Promise<void> {
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  await settle();
}

test('/그림: 사진을 바꾸는 동안에도 막대는 바로 비고 종이로 돌아가며, 그 뒤 막대에 친 글과 초점은 그대로다', async () => {
  const go = await openSlowPhoto();
  await command('/그림');
  expect(photo.converted).toBeGreaterThan(0);
  expect(bar().value).toBe('');
  expect(document.activeElement).toBe(paper());
  bar().focus();
  await write('찾을 말');
  await go();
  expect(edits().filter((c) => c.kind === 'InsertPicture')).toHaveLength(1);
  expect(bar().value).toBe('찾을 말');
  expect(document.activeElement).toBe(bar());
});

test('/그림: 고르는 창이 떠 있는 동안 막대에 친 글은 지우지 않는다', async () => {
  const go = await openSlowPhoto();
  await go();
  const dialog = h.fake.pictureDialog.bind(h.fake);
  vi.spyOn(h.fake, 'pictureDialog').mockImplementation(async (id) => {
    await write('다른 말');
    return dialog(id);
  });
  await command('/그림');
  await settle();
  expect(edits().filter((c) => c.kind === 'InsertPicture')).toHaveLength(1);
  expect(bar().value).toBe('다른 말');
  expect(document.activeElement).toBe(bar());
});

test('미주 안에서 명령 목록을 펴면 모양을 바꾸는 줄은 꺼져 있고, 각주에서는 켜져 있다', async () => {
  const { FAKE_MODEL } = await import('./backend.fake');
  const bottom = FAKE_MODEL.pageHeight - FAKE_MODEL.originY - FAKE_MODEL.lineHeight + 5;
  for (const end of [true, false]) {
    const { docId } = h.fake.addEditable(`${end}.hwp`, ['가나다']);
    h.fake.setNotes(docId, [{ mark: { para: 0, offset: 1 }, paras: ['  주석'], end }]);
    h.fake.emitDocsAdded([await h.fake.docStatus(docId)]);
    await settle();
    await press(FAKE_MODEL.originX + 45, bottom);
    await command('/', false);
    const off = [...document.querySelectorAll<HTMLElement>('[role="option"][aria-disabled="true"]')].map((o) => o.textContent!.trim());
    const shut = (name: string) => off.some((t) => t.startsWith(`/${name}`));
    expect([end, ...['굵게', '크기', '색', '가운데', '스타일', '서식 붙이기'].map(shut)]).toEqual([end, end, end, end, end, true, end]);
    expect([end, ...['서식 복사', '서식까지 붙이기', '기호'].map(shut)]).toEqual([end, false, false, false]);
  }
});
