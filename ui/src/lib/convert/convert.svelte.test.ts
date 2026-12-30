// 다른 형식으로 저장: `/다른형식`이 카드를 띄우고, 달라지는 것을 먼저 보인 뒤 저장할 곳을 묻는다. 원본 탭은 그대로다.
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { parseCommand } from '../chrome/commands';
import { COPY_TEXT } from '../chrome/copyText';
import { CONVERT_TEXT, convertLine } from './convertText';

const app = vi.hoisted(() => ({ tauri: true }));
vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => app.tauri, invoke: () => Promise.resolve(null) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: () => Promise.resolve(() => {}) }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onDragDropEvent: () => Promise.resolve(() => {}) }) }));

const h = vi.hoisted(() => ({ fake: null as unknown as import('../backend.fake').FakeBackend }));
vi.mock('../backend', async (original) => {
  const real = await original<typeof import('../backend')>();
  const { FakeBackend } = await import('../backend.fake');
  h.fake = new FakeBackend();
  return { ...real, backend: h.fake };
});

let comp: Record<string, unknown> | null = null;

async function settle() {
  for (let i = 0; i < 20; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 2));
  }
  flushSync();
}

async function start(name = '보고.hwp') {
  const { default: App } = await import('../../App.svelte');
  const doc = h.fake.addEditable(name, ['첫 문단', '둘째 문단']);
  comp = mount(App, { target: document.body });
  await settle();
  return doc.docId;
}

beforeAll(() => import('../../App.svelte'), 300_000);
beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class {
    observe() {}
    unobserve() {}
    disconnect() {}
  });
});
afterEach(async () => {
  if (comp) await unmount(comp);
  comp = null;
  vi.unstubAllGlobals();
  for (const d of await (h.fake?.docList() ?? [])) await h.fake.docClose(d.docId);
  if (h.fake) {
    h.fake.calls.length = 0;
    [h.fake.convertDialogName, h.fake.convertNotes, h.fake.convertRejects, h.fake.saveConvertRejects] = [null, [], [], []];
  }
  app.tauri = true;
  document.body.innerHTML = '';
});

const named = (n: string) => h.fake.calls.filter((c) => c.name === n).length;
const card = () => document.querySelector<HTMLElement>('[data-testid="convert-card"]');
const note = () => document.querySelector<HTMLElement>('[data-testid="action-note"]');
const button = () => card()!.querySelector<HTMLButtonElement>('.btns button');
async function bar(text: string) {
  const input = document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
  input.focus();
  input.value = text;
  input.dispatchEvent(new Event('input', { bubbles: true }));
  await settle();
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  await settle();
}
const enter = async () => {
  document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  await settle();
};

test('명령 이름', () => {
  for (const t of ['/다른형식', '/다른 형식', '/다른 형식으로 저장']) expect(parseCommand(t)).toEqual({ kind: 'convert', arg: '' });
  expect(parseCommand('/다른형식 hwpx')).toEqual({ kind: 'convert', arg: 'hwpx' });
  expect(parseCommand('/hwpx로 저장')).toEqual({ kind: 'convert', arg: 'hwpx' });
  expect(parseCommand('/HWP로')).toEqual({ kind: 'convert', arg: 'hwp' });
  expect(parseCommand('/마크다운으로 저장')).toEqual({ kind: 'convert', arg: '마크다운' });
  expect(parseCommand('/odt로 저장')).toEqual({ kind: 'convert', arg: 'odt' });
  expect(parseCommand('/다른 것').kind).toBe('unknown');
});

test('달라지는 것을 먼저 보이고, Enter로 저장할 곳을 묻고, 원본 탭에 남는다', async () => {
  await start();
  h.fake.convertNotes = [{ kind: 'dropped', what: 'tracked' }, { kind: 'pages', from: 1, to: 2 }];
  await bar('/다른형식');
  expect(card()!.textContent).toContain('hwpx로 저장');
  expect([CONVERT_TEXT.title('마크다운'), CONVERT_TEXT.commandHint('odt, 마크다운'), CONVERT_TEXT.noWay('hwp', '마크다운')]).toEqual(['마크다운으로 저장', 'odt, 마크다운으로 바꿔 저장', 'hwp 문서는 마크다운으로만 바꿔 저장할 수 있습니다.']);
  expect(card()!.querySelector('[data-testid="convert-name"]')!.textContent).toBe('보고.hwpx');
  expect([...card()!.querySelectorAll('li')].map((l) => l.textContent)).toEqual(h.fake.convertNotes.map(convertLine));
  expect(named('save_convert_dialog')).toBe(0);
  expect(card()!.contains(document.activeElement)).toBe(true);
  // 취소하면 카드는 그대로다.
  await enter();
  expect([named('save_convert_dialog'), card() !== null, note()]).toEqual([1, true, null]);
  h.fake.convertDialogName = '보고.hwpx';
  await enter();
  expect(card()).toBeNull();
  expect(note()!.textContent).toContain(CONVERT_TEXT.saved('보고.hwpx'));
  expect(document.querySelector('[role="tablist"]')!.textContent).not.toContain('보고.hwpx');
  note()!.querySelector('button')!.click();
  await settle();
  expect(document.querySelector('[role="tablist"]')!.textContent).toContain('보고.hwpx');
});

test('달라지는 것이 없으면 그렇다고 말한다', async () => {
  await start('보고.hwpx');
  await bar('/hwp로 저장');
  expect(card()!.textContent).toContain(CONVERT_TEXT.same);
  expect(card()!.textContent).toContain(CONVERT_TEXT.how);
});

test('살펴본 뒤 고쳤으면 다시 살펴보고 한 번 더 누르게 한다', async () => {
  const id = await start();
  await bar('/다른형식');
  h.fake.convertDialogName = '보고.hwpx';
  await h.fake.docEdit(id, [{ kind: 'InsertText', at: { section: 0, para: 0, offset: 0, cell: [] }, text: '새 ' }]);
  button()!.click();
  await settle();
  expect(named('doc_convert')).toBe(2);
  expect(card()!.querySelector('[data-testid="convert-note"]')!.textContent).toBe(CONVERT_TEXT.again);
  button()!.click();
  await settle();
  expect(card()).toBeNull();
  expect(note()!.textContent).toContain('보고.hwpx');
});

test('바꾸지 못하면 까닭을 적고 다시 살펴볼 수 있다. 이름이 겹치면 카드를 닫지 않는다', async () => {
  await start();
  h.fake.convertRejects = ['CONVERT_FAILED'];
  await bar('/다른형식');
  expect(card()!.querySelector('[data-testid="convert-note"]')!.textContent).toContain('바꾸지 못해');
  expect(button()!.textContent).toBe(CONVERT_TEXT.retry);
  button()!.click();
  await settle();
  expect(button()!.textContent).toBe(CONVERT_TEXT.save);
  h.fake.saveConvertRejects = ['NAME_TAKEN'];
  button()!.click();
  await settle();
  expect(card()!.querySelector('[data-testid="convert-note"]')!.textContent).toBe(COPY_TEXT.nameTaken);
});

test('Esc로 닫으면 종이로 돌아가고, 늦게 온 답은 버린다', async () => {
  await start();
  let done!: () => void;
  const wait = new Promise<void>((r) => (done = r));
  const real = h.fake.docConvert.bind(h.fake);
  h.fake.docConvert = async (id, to) => {
    await wait;
    return real(id, to);
  };
  try {
    await bar('/다른형식');
    expect(card()!.textContent).toContain(CONVERT_TEXT.looking);
    expect(button()!.disabled).toBe(true);
    card()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    await settle();
    expect(card()).toBeNull();
    done();
    await settle();
    expect([card(), note()]).toEqual([null, null]);
  } finally {
    h.fake.docConvert = real;
  }
});

test('이 길이 없는 문서와 이미 그 형식인 문서는 까닭을 말하고 카드를 띄우지 않는다', async () => {
  await start();
  await bar('/hwp로 저장');
  expect(document.body.textContent).toContain(CONVERT_TEXT.already('hwp'));
  expect(card()).toBeNull();
  h.fake.emitDocsAdded([h.fake.addEditable('글.md', ['글'])]);
  await settle();
  [...document.querySelectorAll<HTMLElement>('[role="tab"]')].find((t) => t.textContent?.includes('글.md'))!.click();
  await settle();
  await bar('/hwp로 저장');
  expect(document.body.textContent).toContain(CONVERT_TEXT.noWay('마크다운', 'hwpx'));
  expect([card(), named('doc_convert')]).toEqual([null, 0]);
  // 마크다운은 hwpx로만 가므로 형식을 고르는 단추가 없다.
  await bar('/다른형식');
  expect(card()!.querySelector('[data-testid="convert-name"]')!.textContent).toBe('글.hwpx');
  expect(card()!.querySelector('.to')).toBeNull();
  expect(card()!.textContent).toContain(CONVERT_TEXT.sameWords);
});

test('브라우저에서는 달라지는 것만 보인다', async () => {
  app.tauri = false;
  await start();
  await bar('/다른형식');
  expect(card()!.textContent).toContain(CONVERT_TEXT.inAppOnly);
  expect(button()).toBeNull();
});

test('바꿀 형식을 카드에서 고르면 다시 살펴보고 그 형식으로 저장한다', async () => {
  await start();
  await bar('/마크다운으로 저장');
  const kinds = () => [...card()!.querySelectorAll<HTMLButtonElement>('.to button')];
  expect(kinds().map((b) => [b.textContent, b.getAttribute('aria-pressed')])).toEqual([['hwpx', 'false'], ['마크다운', 'true'], ['odt', 'false']]);
  expect(card()!.querySelector('[data-testid="convert-name"]')!.textContent).toBe('보고.md');
  expect(card()!.textContent).toContain(CONVERT_TEXT.howWords);
  kinds()[2].click();
  await settle();
  expect(h.fake.calls.filter((c) => c.name === 'doc_convert').map((c) => (c.args as { to: string }).to)).toEqual(['md', 'odt']);
  expect(card()!.querySelector('[data-testid="convert-name"]')!.textContent).toBe('보고.odt');
  expect(card()!.textContent).toContain(CONVERT_TEXT.title('odt'));
});

test('살펴보는 사이 다른 형식을 고르면 앞의 답은 보이지 않는다', async () => {
  await start();
  const real = h.fake.docConvert.bind(h.fake);
  const waits: (() => void)[] = [];
  h.fake.docConvert = async (id, to) => {
    await new Promise<void>((r) => waits.push(r));
    return real(id, to);
  };
  try {
    await bar('/다른형식');
    card()!.querySelectorAll<HTMLButtonElement>('.to button')[1].click();
    await settle();
    waits[0]();
    await settle();
    expect(card()!.textContent).toContain(CONVERT_TEXT.looking);
    waits[1]();
    await settle();
    expect(card()!.querySelector('[data-testid="convert-name"]')!.textContent).toBe('보고.md');
  } finally {
    h.fake.docConvert = real;
  }
});
