// 시험 전용: 가짜 백엔드로 앱 전체를 띄워 탭을 오간다(`App.svelte`의 탭 바꾸기는 부품 하나로는 볼 수 없다).
// 부르는 시험 파일이 `../backend`를 `fakeModule`로 바꿔치기한다.
import { flushSync, mount, tick, unmount, type Component } from 'svelte';
import { afterEach, beforeAll, beforeEach, vi } from 'vitest';
import { FakeBackend, FAKE_MODEL } from '../backend.fake';
import type { DocId, EditResult, TableCellBox, TextPos } from '../protocol';
import { noteCopy, sawClipboard } from '../edit/copies';

/** 지금 시험이 쓰는 가짜. 앱은 `backend`를 모듈에서 바로 가져오므로 시험마다 갈아 끼운다. */
let now: FakeBackend;

/** `vi.mock('…/backend', fakeModule)`의 공장. */
export async function fakeModule(original: () => Promise<unknown>): Promise<Record<string, unknown>> {
  // 바탕이 여느 객체({})면 카드가 `$state`에 담을 때 Svelte가 다시 감싸 함수를 잃는다.
  const backend = new Proxy(Object.create(null) as object, {
    get: (_t, k) => {
      const v = (now as unknown as Record<PropertyKey, unknown>)[k];
      return typeof v === 'function' ? v.bind(now) : v;
    },
  });
  return { ...((await original()) as Record<string, unknown>), backend, appInfo: () => now.appInfo() };
}

export const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
const SIZE = { width: 1000, height: 900 };

/**
 * 운영체제 클립보드. `changes`는 밖에서 바뀐 횟수이고, null이면 셀 수 없는 곳이다. 그때 `marks`면 글의 지문은 아는 곳(웨이랜드),
 * 아니면 아무것도 모르는 곳(브라우저)이다.
 */
export interface FakeClipboard {
  board: string;
  changes: number | null;
  marks: boolean;
  /** 우분투의 웹뷰(WebKitGTK)처럼 쓴다: 묶음 빈칸(U+00A0)이 보통 빈칸으로 적힌다. */
  gtk: boolean;
  /** 웹뷰가 복사 사건에서 쓴 글이 클립보드에 닿는다. */
  put: (t: string) => void;
  /** `clipMark`처럼 답한다: 물은 때의 것을 조금 뒤에 준다. */
  mark: () => Promise<number | string | null>;
  read: () => Promise<string>;
  write: (t: string) => Promise<void>;
  /** 다른 프로그램에 가서 복사하고 돌아온다. */
  outside: (t: string) => void;
}

const soon = async <T>(v: T): Promise<T> => (await sleep(3), v);

/** 화면 크기와 클립보드가 있는 척한다. */
export function pretend(): FakeClipboard {
  const os: FakeClipboard = {
    board: '',
    changes: 0,
    marks: false,
    gtk: false,
    put: (t) => void (os.board = os.gtk ? t.replace(/\u00a0/g, ' ') : t),
    mark: () => soon(os.changes ?? (!os.marks ? null : os.board === '' ? '' : `지문 ${os.board}`)),
    read: async () => os.board,
    write: async (t) => os.put(t),
    outside: (t) => {
      window.dispatchEvent(new Event('blur'));
      os.board = t;
      if (os.changes !== null) os.changes++;
      window.dispatchEvent(new Event('focus'));
    },
  };
  noteCopy('', false);
  sawClipboard('');
  vi.stubGlobal('ResizeObserver', class {
    constructor(private cb: ResizeObserverCallback) {}
    observe(el: Element) { this.cb([{ target: el } as ResizeObserverEntry], this as unknown as ResizeObserver); }
    unobserve() {}
    disconnect() {}
  });
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(SIZE.width);
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(SIZE.height);
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { readText: () => os.read(), writeText: (t: string) => os.write(t) } });
  return os;
}

/**
 * 핵심부처럼 문서마다 요청을 온 차례대로 하나씩 답한다. 칸 안의 조합과 누르기도 받아 준다(가짜는 본문의 것만 안다). 돌려주는
 * 함수는 그 문서를 `until`까지 붙들어, 뒤에 온 요청이 모두 그 뒤에 답하게 한다(PDF 만들기 같은 긴 일).
 */
function likeCore(fake: FakeBackend, delay: { edit: number; ask: number }): (id: DocId, until: Promise<unknown>) => void {
  const lines = new Map<unknown, Promise<unknown>>();
  const f = fake as unknown as Record<string, (...a: unknown[]) => Promise<unknown>>;
  const whole = f.docCompose.bind(fake);
  const { tables, docCaret } = fake;
  const model = (id: DocId) => (fake as unknown as { model(id: DocId): { revision: number } }).model(id);
  f.docCompose = async (...a) => {
    const [id, pos, text] = a as [DocId, TextPos, string];
    if (pos.cell.length === 0) return whole(...a);
    const rect = await docCaret.call(fake, id, pos);
    return { docId: id, revision: model(id).revision, pageCount: 1, caret: { pos: { ...pos, offset: pos.offset + [...text].length }, rect } } as unknown as EditResult;
  };
  const hit = f.docHit.bind(fake);
  f.docHit = async (...a) => {
    const [id, page, x, y] = a as [DocId, number, number, number];
    const cells = (await tables.call(fake, id, [page])).pages.flatMap((p) => p.tables).flatMap((t) => t.cells);
    const c = cells.filter((b) => x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h).pop();
    if (!c) return hit(...a);
    const pos = x < c.x + c.w / 2 ? c.start : c.end;
    return { pos, rect: await docCaret.call(fake, id, pos) };
  };
  /** 가짜가 답하면서 제 요청을 또 부르는 중(`docFormat`): 줄을 다시 서지 않는다. */
  let inside = false;
  for (const name of ['docEdit', 'docUndo', 'docRedo', 'docCompose', 'docHit', 'docCaret', 'docSelect', 'docMove', 'docText', 'tables', 'docPictures', 'docFormat', 'docPages', 'pageSvg']) {
    const orig = f[name].bind(fake);
    f[name] = (...a: unknown[]) => {
      if (inside) return orig(...a);
      const p = (lines.get(a[0]) ?? Promise.resolve()).then(() => sleep(/Edit|Undo|Redo/.test(name) ? delay.edit : delay.ask)).then(() => {
        inside = true;
        try {
          return orig(...a);
        } finally {
          inside = false;
        }
      });
      lines.set(a[0], p.catch(() => {}));
      return p;
    };
  }
  return (id, until) => void lines.set(id, (lines.get(id) ?? Promise.resolve()).then(() => until));
}

const threeByThree = (fake: FakeBackend) => fake.addTableSample('가.hwp');

/**
 * 표 문서(`가.hwp`: 문단 1에 3×3 표, 첫 줄 앞 두 칸은 합침. `make`로 바꾼다)와 여느 문서(`나.hwp`)를 연 앱. 첫 탭이 앞에 있다. `before`는
 * 앱을 띄우기 앞서 문서를 꾸미거나 더한다.
 */
export async function startApp(App: Component, delay = { edit: 0, ask: 0 }, before?: (fake: FakeBackend, second: DocId) => Promise<void>, make = threeByThree) {
  const fake = (now = new FakeBackend({ clock: () => 0 }));
  const a = make(fake).docId;
  const b = fake.addEditable('나.hwp', ['둘째 문서']).docId;
  await before?.(fake, b);
  const app = mount(App, { target: document.body });
  const flush = async (ms = 0) => {
    await sleep(ms);
    await tick();
    flushSync();
  };
  await flush(30);
  const view = () => document.querySelector<HTMLElement>('.scroller:not(.hidden)')!;
  const views = () => [...document.querySelectorAll<HTMLElement>('.scroller')];
  const ta = () => view().querySelector<HTMLTextAreaElement>('textarea.surface')!;
  /** 탭을 누른다. 화면은 누른 그 자리에서 바뀐다. */
  const go = (name: string) => {
    [...document.querySelectorAll<HTMLElement>('[role="tab"]')].find((t) => t.querySelector('.name')?.textContent === name)!.click();
    flushSync();
  };
  const texts = (n = 0) => {
    const t = fake.tableState(a, fake.tableRefs(a)[n]);
    return Array.from({ length: t.rows }, (_, r) => t.cells.filter((c) => c.row === r).map((c) => c.text));
  };
  const box = async (row: number, col: number, n = 0): Promise<TableCellBox> => {
    const all = (await fake.tables(a, [0])).pages.flatMap((p) => p.tables);
    return all[n].cells.find((c) => c.row === row && c.col === col)!;
  };
  /** 쪽 px의 점 → 창 좌표. */
  const point = (x: number, y: number, page = 0) => {
    const s = view().querySelector<HTMLElement>(`.slot[data-page="${page}"]`)!.style;
    const scale = parseFloat(s.width) / 794;
    return { clientX: parseFloat(s.left) + x * scale, clientY: parseFloat(s.top) + y * scale };
  };
  const press = (x: number, y: number) => {
    const init = { ...point(x, y), button: 0, buttons: 1, bubbles: true, cancelable: true };
    view().dispatchEvent(new PointerEvent('pointerdown', init));
    // 브라우저는 사건 사이마다 밀린 화면 고침을 한다.
    flushSync();
    window.dispatchEvent(new PointerEvent('pointerup', { ...init, buttons: 0 }));
    flushSync();
  };
  /** 두 번 누른다(머리말 자리면 그 안으로 들어간다). */
  const pressTwice = (x: number, y: number) => {
    press(x, y);
    press(x, y);
    view().dispatchEvent(new MouseEvent('dblclick', { ...point(x, y), button: 0, bubbles: true, cancelable: true }));
    flushSync();
  };
  go('가.hwp');
  await flush(30);
  /** 처음 표의 칸 자리. 미리 재 둔다(기다리지 않고 누르게). */
  const spots = new Map<string, TableCellBox>();
  for (const [r, c] of [[0, 0], [0, 2], [1, 0], [1, 1], [1, 2], [2, 0], [2, 1], [2, 2]]) spots.set(`${r},${c}`, await box(r, c));
  /** 그 칸을 누른다: 커서는 글 뒤에 선다. */
  const pressCell = (r: number, c: number) => {
    const s = spots.get(`${r},${c}`)!;
    press(s.x + s.w * 0.75, s.y + s.h / 2);
  };
  /** 그 칸 가운데의 창 좌표(처음 놓인 자리). */
  const pointOf = (r: number, c: number) => {
    const s = spots.get(`${r},${c}`)!;
    return point(s.x + s.w / 2, s.y + s.h / 2);
  };
  /** 본문 문단 `para`의 맨 앞을 누른다(종이의 둘째 쪽은 쓰지 않는다). */
  const pressBody = (para: number) => press(FAKE_MODEL.originX + 1, FAKE_MODEL.originY + (para + 0.5) * FAKE_MODEL.lineHeight);
  /**
   * 요청이 한동안 없을 때까지 기다린다. 저장이 끝났는지 0.25초마다 묻는 것(`doc_status`)은 세지 않는다: 느린 기계에서는 그사이가
   * 조용할 틈이 없어, 끝까지 기다리다 알림이 사라진 뒤에야 본다.
   */
  const calm = async (rounds = 6, ms = 10) => {
    let same = 0;
    for (let i = 0, last = -1; i < 400 && same < rounds; i++) {
      await flush(ms);
      const n = fake.calls.filter((c) => c.name !== 'doc_status').length;
      same = n === last ? same + 1 : 0;
      last = n;
    }
  };
  await calm();
  const jam = likeCore(fake, delay);
  const notice = () => document.querySelector('p.note[role="status"]')?.textContent?.trim() ?? '';
  const paper = () => [...(view()?.querySelectorAll('.slot svg text') ?? [])].map((t) => t.textContent).join('|');
  let closed = false;
  const close = async () => {
    if (!closed) await unmount(app);
    closed = true;
  };
  return { fake, a, b, jam, go, ta, view, views, texts, box, point, pointOf, press, pressTwice, pressCell, pressBody, calm, flush, notice, paper, close };
}
export type TestApp = Awaited<ReturnType<typeof startApp>>;

// ---- 입력 사건 ----

export function clip(ta: HTMLElement, type: 'paste' | 'copy' | 'cut', data: Record<string, string> = {}) {
  const e = new Event(type, { bubbles: true, cancelable: true });
  const store = { ...data };
  Object.defineProperty(e, 'clipboardData', { value: { getData: (t: string) => store[t] ?? '', setData: (t: string, v: string) => (store[t] = v), files: [], items: [] } });
  ta.dispatchEvent(e);
  flushSync();
  return { e, store };
}
export function key(ta: HTMLElement, k: string, init: KeyboardEventInit = {}) {
  const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
  ta.dispatchEvent(e);
  flushSync();
  return e;
}
export function type(ta: HTMLElement, data: string) {
  ta.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }));
  flushSync();
}
/** 조합을 시작하거나(`start`) 잇는다. */
export function compose(ta: HTMLElement, text: string, start = true) {
  if (start) ta.dispatchEvent(new CompositionEvent('compositionstart', { data: '', bubbles: true }));
  ta.dispatchEvent(new CompositionEvent('compositionupdate', { data: text, bubbles: true }));
  flushSync();
}
export function commit(ta: HTMLElement, text: string) {
  ta.dispatchEvent(new CompositionEvent('compositionend', { data: text, bubbles: true }));
  flushSync();
}

/** 조합한 채 떠난 문서의 숨은 칸에 웹킷이 확정 글을 넣는다(끝을 알리는 compositionend는 오지 않는다). */
export function commitLeft(ta: HTMLElement, text: string) {
  ta.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertFromComposition', data: text, isComposing: true, bubbles: true, cancelable: true }));
  flushSync();
}

/** 시험마다 화면을 새로 꾸미고 치운다. `os`는 운영체제 클립보드, `setup`은 앱을 띄운다. */
export function tabApps() {
  let os: ReturnType<typeof pretend>;
  let open: TestApp[] = [];
  // 앱을 처음 불러오는 데 새 폴더에서 19초가 걸린 적이 있다: 첫 시험의 시간에 넣지 않는다.
  beforeAll(() => import('../../App.svelte'), 300_000);
  beforeEach(() => {
    os = pretend();
  });
  afterEach(async () => {
    // 밀린 일을 다 하게 한다: 끝나지 않은 편집 세션은 다음 시험의 같은 번호 문서를 붙든다.
    if (vi.isFakeTimers()) for (let i = 0; i < 60; i++) await vi.advanceTimersByTimeAsync(2_000);
    vi.useRealTimers();
    for (const s of open) await s.close();
    open = [];
    document.body.innerHTML = '';
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });
  return {
    os: () => os,
    setup: async (delay = { edit: 40, ask: 2 }, before?: Parameters<typeof startApp>[2], make = threeByThree) => {
      const { default: App } = await import('../../App.svelte');
      const s = await startApp(App, delay, before, make);
      open.push(s);
      return s;
    },
  };
}
