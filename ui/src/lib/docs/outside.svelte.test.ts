// 바깥에서 바뀐 파일: 창이 앞으로 올 때 알리고, 고친 것이 없으면 다시 불러온다. 있으면 사본 저장을 권한다.
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { FakeBackend } from '../backend.fake';
import { OUTSIDE_TEXT } from './outsideText';
import { COPY_TEXT } from '../chrome/copyText';
import { MEMO_TEXT } from '../memo/memoText';
import { ODT_TEXT } from '../odt/odtText';
import { HISTORY_TEXT } from '../history/historyText';
import { SEEN_MS } from '../chrome/notes.svelte';
import { PAGE_WATCH_MS, pagesChangedText } from './pageWatch';

vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: () => Promise.resolve(null) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: () => Promise.resolve(() => {}) }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onDragDropEvent: () => Promise.resolve(() => {}) }) }));

const h = vi.hoisted(() => ({ fake: null as unknown as FakeBackend }));
vi.mock('../backend', async (original) => {
  const real = await original<typeof import('../backend')>();
  const { FakeBackend } = await import('../backend.fake');
  h.fake = new FakeBackend();
  return { ...real, backend: h.fake };
});

let app: Record<string, unknown> | null = null;
let id = '';
async function settle() {
  for (let i = 0; i < 20; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 2));
  }
  flushSync();
}
async function start() {
  const { default: App } = await import('../../App.svelte');
  id = h.fake.addEditable('보고.hwpx', ['글']).docId;
  app = mount(App, { target: document.body });
  await settle();
}
const note = () => document.querySelector<HTMLElement>('[data-testid="action-note"]');
const named = (n: string) => h.fake.calls.filter((c) => c.name === n).length;
const front = async () => {
  window.dispatchEvent(new Event('focus'));
  await settle();
};

// 앱을 처음 불러오는 시간은 첫 시험의 시간에 넣지 않는다.
beforeAll(() => import('../../App.svelte'), 300_000);
beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class {
    observe() {}
    unobserve() {}
    disconnect() {}
  });
});
afterEach(async () => {
  if (app) await unmount(app);
  app = null;
  vi.unstubAllGlobals();
  for (const d of await (h.fake?.docList() ?? [])) await h.fake.docClose(d.docId);
  h.fake.calls.length = 0;
  h.fake.outside.clear();
  h.fake.outsideMark = 1;
  h.fake.copyDialogName = null;
  h.fake.reloadRejects = null;
  vi.restoreAllMocks();
  document.body.innerHTML = '';
});

test('바뀐 것이 없으면 말이 없다', async () => {
  await start();
  await front();
  expect(named('doc_outside')).toBeGreaterThan(0);
  expect(note()).toBeNull();
});

test('고친 것이 없으면 불러오기를 권하고, 누르면 다시 읽는다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.changed);
  expect(named('doc_reload')).toBe(0);
  note()!.querySelector('button')!.click();
  await settle();
  expect(named('doc_reload')).toBe(1);
});

test('저장하지 않은 고침이 있으면 불러오지 않고 사본 저장을 권한다', async () => {
  await start();
  h.fake.outside.set(id, 'edited');
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.edited);
  note()!.querySelector('button')!.click();
  await settle();
  expect(named('doc_reload')).toBe(0);
  expect(named('save_copy_dialog')).toBe(1);
});

test('같은 바깥 내용은 한 번만 알리고, 단추 달린 다른 알림은 덮지 않는다', async () => {
  await start();
  h.fake.copyDialogName = '내 것.hwpx';
  h.fake.outside.set(id, 'edited');
  await front();
  note()!.querySelector('button')!.click();
  await settle();
  expect(note()!.textContent).toContain(COPY_TEXT.open);
  await front();
  expect(note()!.textContent).toContain(COPY_TEXT.open);
  // 또 바뀌어도 '사본 열기'가 사라진 뒤에 알린다.
  h.fake.outsideMark = 2;
  await front();
  expect(note()!.textContent).toContain(COPY_TEXT.open);
  note()!.querySelector('button')!.click();
  await settle();
  await front();
  expect(note()?.textContent ?? '').not.toContain(COPY_TEXT.open);
});

test('새 파일이 열리지 않으면 까닭을 말하고 다시 불러올 수 있다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  h.fake.reloadRejects = 'CORRUPT';
  await front();
  note()!.querySelector('button')!.click();
  await settle();
  expect(note()!.textContent).toContain('손상되었거나');
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.again);
  note()!.querySelector('button')!.click();
  await settle();
  expect(named('doc_reload')).toBe(2);
  expect(note()).toBeNull();
});

const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const paper = () => document.querySelector<HTMLTextAreaElement>('textarea')!;
const line = () => document.querySelector('p.note[role="status"]')?.textContent?.trim() ?? '';
async function command(text: string, enter = true) {
  bar().focus();
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  await settle();
  if (enter) bar().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  await settle();
}
const listed = () => [...document.querySelectorAll('[role="option"]')].map((o) => o.textContent ?? '').join('\n');
const type = async (data: string) => {
  paper().dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }));
  await settle();
};
/** 다시 읽기의 답을 붙든다. */
function holdReload() {
  let open = () => {};
  const gate = new Promise<void>((r) => (open = r));
  const real = h.fake.docReload.bind(h.fake);
  vi.spyOn(h.fake, 'docReload').mockImplementation(async (d) => {
    await gate;
    return real(d);
  });
  return async () => {
    open();
    await settle();
  };
}

test('글 알림이 밀어낸 것은 알린 것이 아니다: 그 글이 사라진 뒤나 다음 초점에 다시 뜬다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  await command('/없는명령');
  expect(note()).toBeNull();
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.changed);
});

test('단추나 Esc로 닫은 것은 다시 뜨지 않고, 명령으로는 그 뒤에도 불러온다', async () => {
  await start();
  await command('/바뀐', false);
  expect(listed()).not.toContain(OUTSIDE_TEXT.reload);
  await command('', false);
  h.fake.outside.set(id, 'changed');
  await front();
  note()!.querySelector('button')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
  await settle();
  await front();
  expect(note()).toBeNull();
  await command('/바뀐', false);
  expect(listed()).toContain(OUTSIDE_TEXT.reload);
  await command(`/${OUTSIDE_TEXT.reload}`);
  expect(named('doc_reload')).toBe(1);
  await command('/바뀐', false);
  expect(listed()).not.toContain(OUTSIDE_TEXT.reload);
});

test('묻지 않은 메모 알림은 단추 달린 알림을 지우지 않는다', async () => {
  await start();
  h.fake.copyDialogName = '사본.hwpx';
  h.fake.outside.set(id, 'edited');
  await front();
  note()!.querySelector('button')!.click();
  await settle();
  const other = h.fake.addEditable('메모.hwpx', ['글']);
  h.fake.setMemos(other.docId, [{ author: '', text: '메모', quote: '', start: null, end: null, page: null }]);
  h.fake.emitDocsAdded([other]);
  await settle();
  expect(named('doc_memos')).toBeGreaterThan(1);
  expect(note()!.textContent).toContain(COPY_TEXT.open);
  expect(line()).not.toContain(MEMO_TEXT.opened(1));
});

test('불러오는 동안에는 알리고 글을 받지 않는다. 열리지 않으면 다시 고칠 수 있다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  h.fake.reloadRejects = 'CORRUPT';
  const done = holdReload();
  await front();
  note()!.querySelector('button')!.click();
  await settle();
  expect(line()).toBe(OUTSIDE_TEXT.loading);
  expect(paper().readOnly).toBe(true);
  await type('가');
  expect(named('doc_edit')).toBe(0);
  await done();
  expect(line()).not.toBe(OUTSIDE_TEXT.loading);
  expect(paper().readOnly).toBe(false);
  await type('나');
  expect(named('doc_edit')).toBeGreaterThan(0);
});

test('불러오는 사이 탭을 닫으면 아무 말도 하지 않는다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  const done = holdReload();
  await front();
  note()!.querySelector('button')!.click();
  await settle();
  document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'w', code: 'KeyW', ctrlKey: true, bubbles: true, cancelable: true }));
  await settle();
  await done();
  expect(document.body.textContent).not.toContain('이미 닫힌');
  expect(note()).toBeNull();
});

test('조합하던 글은 버리지 않고 확정해 먼저 보낸 뒤에 다시 읽는다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  paper().focus();
  paper().dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
  paper().value = '하';
  paper().dispatchEvent(new CompositionEvent('compositionupdate', { data: '하', bubbles: true }));
  paper().dispatchEvent(new InputEvent('input', { inputType: 'insertCompositionText', data: '하', isComposing: true, bubbles: true }));
  await settle();
  note()!.querySelector('button')!.click();
  await settle();
  const order = h.fake.calls.filter((c) => c.name === 'doc_edit' || c.name === 'doc_reload').map((c) => c.name);
  expect(order).toEqual(['doc_edit', 'doc_reload']);
  expect(JSON.stringify(h.fake.calls.find((c) => c.name === 'doc_edit')!.args)).toContain('하');
});

// ---- 알림 자리 하나(chrome/notes.svelte.ts): 명령의 답, 다른 탭, 닫기와 다시 열기, 기다리는 안내 ----
const esc = async () => {
  note()!.querySelector('button')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
  await settle();
};
const go = async (name: string) => {
  [...document.querySelectorAll<HTMLElement>('[role="tab"]')].find((t) => t.textContent?.includes(name))!.click();
  await settle();
};
/** 새 탭으로 연다(그 탭으로 옮겨 간다). */
async function open(name: string, paras = ['글'], memos = 0) {
  const doc = h.fake.addEditable(name, paras);
  if (memos > 0) h.fake.setMemos(doc.docId, Array.from({ length: memos }, () => ({ author: '', text: '메모', quote: '', start: null, end: null, page: null })));
  h.fake.emitDocsAdded([doc]);
  await settle();
  return doc.docId;
}
/** 첫 문서에 '사본 열기' 알림을 띄운다. */
async function copyNote() {
  h.fake.copyDialogName = '사본.hwpx';
  await command('/사본');
  expect(note()!.textContent).toContain(COPY_TEXT.open);
}
const closeTab = async () => {
  document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'w', code: 'KeyW', ctrlKey: true, bubbles: true, cancelable: true }));
  await settle();
};
/** 다음 물음의 답을 붙든다(물을 때의 답을 준다). */
function holdOutside() {
  let open = () => {};
  const gate = new Promise<void>((r) => (open = r));
  const real = h.fake.docOutside.bind(h.fake);
  vi.spyOn(h.fake, 'docOutside').mockImplementationOnce(async (d) => {
    const r = await real(d);
    await gate;
    return r;
  });
  return async () => {
    open();
    await settle();
  };
}

test('명령은 그 자리에서 묻는다: 창과 탭이 그대로여도 바뀐 파일을 불러온다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await command(`/${OUTSIDE_TEXT.reload}`);
  expect(named('doc_reload')).toBe(1);
  expect(line()).not.toBe(OUTSIDE_TEXT.none);
  await command(`/${OUTSIDE_TEXT.reload}`);
  expect(named('doc_reload')).toBe(1);
  expect(line()).toBe(OUTSIDE_TEXT.none);
});

test('명령: 고침이 함께 있으면 없다고 하지 않고 까닭과 사본 저장을 보인다', async () => {
  await start();
  h.fake.outside.set(id, 'edited');
  await command(`/${OUTSIDE_TEXT.reload}`);
  expect(line()).not.toBe(OUTSIDE_TEXT.none);
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.edited);
  expect(named('doc_reload')).toBe(0);
  // 닫은 뒤에도 물으면 늘 답한다. 묻지 않으면 다시 알리지 않는다.
  await esc();
  await front();
  expect(note()).toBeNull();
  await command(`/${OUTSIDE_TEXT.reload}`);
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.edited);
  note()!.querySelector('button')!.click();
  await settle();
  expect(named('save_copy_dialog')).toBe(1);
});

/** 저장이 도는 동안 핵심부는 바깥을 보지 않고 바뀐 것이 없다고 답한다. */
function blindWhileSaving() {
  const real = h.fake.docOutside.bind(h.fake);
  vi.spyOn(h.fake, 'docOutside').mockImplementation(async (d) => {
    const r = await real(d);
    const st = (await h.fake.docStatus(d)).status;
    return st.state === 'ready' && st.save.state === 'saving' ? { change: 'same', mark: 0 } : r;
  });
}

test('저장이 도는 동안의 답은 믿지 않는다: 떠 있는 알림을 거두지 않고, 명령은 저장을 마친 뒤 다시 묻는다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  h.fake.outside.set(id, 'edited');
  blindWhileSaving();
  h.fake.setFlushOutcome(id, { state: 'needsLocation', reason: 'CHANGED_ON_DISK' });
  await type('가');
  h.fake.setSaveState(id, { state: 'saving' });
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.changed);
  await command(`/${OUTSIDE_TEXT.reload}`);
  expect(line()).not.toBe(OUTSIDE_TEXT.none);
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.edited);
});

test('명령: 저장이 끝나지 않으면 바뀐 것이 없다고 하지 않고 고침이 남았다고 한다', async () => {
  await start();
  blindWhileSaving();
  h.fake.setFlushOutcome(id, { state: 'saving' });
  await type('가');
  h.fake.setSaveState(id, { state: 'saving' });
  await command(`/${OUTSIDE_TEXT.reload}`);
  expect(line()).toBe(OUTSIDE_TEXT.blocked);
});

test('명령: 묻지 못했으면 바뀐 것이 없다고 하지 않는다', async () => {
  await start();
  vi.spyOn(h.fake, 'docOutside').mockRejectedValueOnce(new Error('파일을 읽지 못했습니다.'));
  await command(`/${OUTSIDE_TEXT.reload}`);
  expect(line()).toBe('파일을 읽지 못했습니다.');
});

test('명령: 답을 기다리는 사이 탭을 옮겼으면 이름을 붙이고, 닫았으면 말하지 않는다', async () => {
  await start();
  await open('다른.hwpx');
  await go('보고.hwpx');
  let answer = holdOutside();
  await command(`/${OUTSIDE_TEXT.reload}`);
  await go('다른.hwpx');
  await answer();
  expect(line()).toBe(`보고.hwpx: ${OUTSIDE_TEXT.none}`);
  await go('보고.hwpx');
  await command('/없는명령');
  const before = line();
  answer = holdOutside();
  await command(`/${OUTSIDE_TEXT.reload}`);
  await closeTab();
  await answer();
  expect(line()).toBe(before);
});

test('바깥 변경 알림은 그 문서를 볼 때만 뜬다', async () => {
  await start();
  await open('다른.hwpx');
  await go('보고.hwpx');
  h.fake.outside.set(id, 'changed');
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.changed);
  await go('다른.hwpx');
  expect(note()).toBeNull();
  await go('보고.hwpx');
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.changed);
  // 닫은 것은 다녀와도 다시 뜨지 않는다.
  await esc();
  await go('다른.hwpx');
  await go('보고.hwpx');
  expect(note()).toBeNull();
});

test('닫았다 다시 연 문서에 옛 알림이 남지 않는다', async () => {
  await start();
  await open('다른.hwpx');
  await go('보고.hwpx');
  h.fake.outside.set(id, 'edited');
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.edited);
  await closeTab();
  expect(note()).toBeNull();
  await open('보고.hwpx');
  expect(note()).toBeNull();
});

test('끝난 일의 알림은 탭을 옮겨도 남는다', async () => {
  await start();
  await copyNote();
  await open('다른.hwpx');
  expect(note()!.textContent).toContain(COPY_TEXT.open);
  await go('보고.hwpx');
  expect(note()!.textContent).toContain(COPY_TEXT.open);
});

test('알림이 뜬 채 명령으로 불러오면 불러오는 동안에도, 끝난 뒤에도 그 알림이 없다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  expect(note()).not.toBeNull();
  const done = holdReload();
  await command(`/${OUTSIDE_TEXT.reload}`);
  expect(note()).toBeNull();
  expect(line()).toBe(OUTSIDE_TEXT.loading);
  await done();
  expect(note()).toBeNull();
  expect(named('doc_reload')).toBe(1);
});

test('불러오기가 거절되거나 실패하면 바뀐 것은 말한 것이 아니다: 그 답 뒤에 지금 사실로 다시 알린다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  h.fake.outside.set(id, 'edited');
  note()!.querySelector('button')!.click();
  await settle();
  expect(line()).toBe(OUTSIDE_TEXT.blocked);
  expect(note()).toBeNull();
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.edited);
  h.fake.outside.set(id, 'changed');
  await front();
  h.fake.reloadRejects = 'CORRUPT';
  note()!.querySelector('button')!.click();
  await settle();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.again);
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.again);
  await command('/없는명령');
  await front();
  expect(note()!.textContent).toContain(OUTSIDE_TEXT.changed);
});

test('묻는 사이 불러오기 시작했으면 늦은 답으로 알리지 않는다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  h.fake.outsideMark = 2;
  const answer = holdOutside();
  await front();
  const done = holdReload();
  note()!.querySelector('button')!.click();
  await settle();
  await answer();
  expect(note()).toBeNull();
  await done();
  expect(note()).toBeNull();
  await command('/바뀐', false);
  expect(listed()).not.toContain(OUTSIDE_TEXT.reload);
});

test('불러오는 동안에도 방금 한 일의 답은 보인다', async () => {
  await start();
  h.fake.outside.set(id, 'changed');
  await front();
  const done = holdReload();
  note()!.querySelector('button')!.click();
  await settle();
  await command('/없는명령');
  expect(line()).toContain('없는명령');
  await done();
});

test('단추 달린 알림이 떠 있는 동안 연 문서의 메모 안내는 자리가 빈 뒤에 나온다', async () => {
  await start();
  await copyNote();
  const other = await open('메모.hwpx', ['글'], 2);
  expect(line()).not.toContain(MEMO_TEXT.opened(2));
  // 다른 문서를 보고 있으면 기다린다.
  await go('보고.hwpx');
  await esc();
  expect(line()).not.toContain(MEMO_TEXT.opened(2));
  await go('메모.hwpx');
  expect(line()).toBe(MEMO_TEXT.opened(2));
  expect(named('doc_memos')).toBe(2);
  expect(h.fake.calls.filter((c) => c.name === 'doc_memos' && (c.args as { docId: string }).docId === other)).toHaveLength(1);
});

test('단추 달린 알림이 떠 있는 동안 달라진 쪽 수도 자리가 빈 뒤에 나온다', async () => {
  const { default: App } = await import('../../App.svelte');
  id = h.fake.addEditable('보고.hwpx', Array.from({ length: 20 }, () => '글')).docId;
  app = mount(App, { target: document.body });
  await settle();
  paper().focus();
  await copyNote();
  paper().focus();
  paper().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }));
  await settle();
  await new Promise((r) => setTimeout(r, PAGE_WATCH_MS + 100));
  await settle();
  expect(note()!.textContent).toContain(COPY_TEXT.open);
  await esc();
  expect(line()).toBe(pagesChangedText(1, 2));
}, 30_000);

test('ODT 안내도 자리가 빈 뒤에, 그 문서를 볼 때 한 번 나온다', async () => {
  await start();
  await copyNote();
  await open('글.odt');
  expect(line()).not.toBe(ODT_TEXT.openNotice);
  await go('보고.hwpx');
  await esc();
  expect(line()).not.toBe(ODT_TEXT.openNotice);
  await go('글.odt');
  expect(line()).toBe(ODT_TEXT.openNotice);
});

test('메모가 있는 문서에서 지난 모습으로 돌아가도 되돌리기 단추가 남고, 이미 말한 메모 수는 되풀이하지 않는다', async () => {
  await start();
  const other = await open('메모.hwpx', ['가나다'], 1);
  expect(line()).toBe(MEMO_TEXT.opened(1));
  // 안내를 다 읽을 만큼 지났다(진짜로 기다리지 않는다).
  const real = Date.now.bind(Date);
  vi.spyOn(Date, 'now').mockImplementation(() => real() + SEEN_MS);
  await h.fake.docEdit(other, [{ kind: 'InsertText', at: { section: 0, para: 0, offset: 0, cell: [] }, text: '하' }]);
  await h.fake.docFlush(other);
  const press = (key: string) => (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
  const back = async () => {
    await command('/기록');
    press('End');
    await settle();
    press('Enter');
    await settle();
    [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === HISTORY_TEXT.restore)!.click();
    await settle();
  };
  await back();
  expect(named('history_restore')).toBe(1);
  expect(note()!.textContent).toContain(HISTORY_TEXT.undo);
  expect(named('doc_memos')).toBeGreaterThan(1);
  await esc();
  expect(line()).toBe('');
  // 수가 달라졌으면 단추 알림이 사라진 뒤에 새 수를 말한다.
  await h.fake.docEdit(other, [{ kind: 'InsertText', at: { section: 0, para: 0, offset: 0, cell: [] }, text: '하' }]);
  await h.fake.docFlush(other);
  h.fake.setMemos(other, [1, 2, 3].map(() => ({ author: '', text: '메모', quote: '', start: null, end: null, page: null })));
  await back();
  expect(note()!.textContent).toContain(HISTORY_TEXT.undo);
  await esc();
  expect(line()).toBe(MEMO_TEXT.opened(3));
}, 30_000);
