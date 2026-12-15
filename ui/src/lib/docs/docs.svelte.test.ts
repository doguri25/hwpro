import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { FakeBackend, type FakeDoc } from '../backend.fake';
import { BackendError, createBackend } from '../backend';
import { DocsStore } from './docs.svelte';

const pages = (n: number) =>
  Array.from({ length: n }, (_, i) => ({ index: i, width: 794, height: 1123, pageNumber: i + 1 }));
const doc = (name: string, extra: Partial<FakeDoc> = {}): FakeDoc => ({ name, pages: pages(2), ...extra });

let fake: FakeBackend;
let store: DocsStore;
const names = () => store.tabs.map((t) => t.name);

beforeEach(() => {
  vi.useFakeTimers();
  fake = new FakeBackend();
  store = new DocsStore(fake);
});
afterEach(() => {
  store.dispose();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('DocsStore', () => {
  test('start lists docs and activates last', async () => {
    fake.add(doc('a.hwp'));
    const b = fake.add(doc('b.hwpx'));
    await store.start();
    expect(store.tabs.length).toBe(2);
    expect(store.activeId).toBe(b.docId);
    expect(store.active?.name).toBe('b.hwpx');
  });

  test('opening becomes ready and loads pages', async () => {
    fake.add(doc('a.hwp', { openMs: 300, pages: pages(3) }));
    await store.start();
    expect(store.tabs[0].status.state).toBe('opening');
    await vi.advanceTimersByTimeAsync(300);
    expect(store.tabs[0].status.state).toBe('ready');
    expect(store.tabs[0].pages?.length).toBe(3);
    const n = fake.calls.filter((c) => c.name === 'doc_status').length;
    await vi.advanceTimersByTimeAsync(1000);
    expect(fake.calls.filter((c) => c.name === 'doc_status').length).toBe(n);
    expect(fake.calls.filter((c) => c.name === 'doc_pages').length).toBe(1);
  });

  test('existing focuses instead of adding', async () => {
    const a = fake.add(doc('a.hwp'));
    fake.add(doc('b.hwp'));
    await store.start();
    expect(store.activeId).not.toBe(a.docId);
    store.add([{ ...a, existing: true }]);
    expect(store.tabs.length).toBe(2);
    expect(store.activeId).toBe(a.docId);
  });

  test('docs-added event adds a tab', async () => {
    await store.start();
    const c = fake.add(doc('c.hwp'));
    fake.emitDocsAdded([c]);
    expect(names()).toEqual(['c.hwp']);
    expect(store.activeId).toBe(c.docId);
  });

  test('close active moves to right neighbor', async () => {
    const [a, b, c] = ['a.hwp', 'b.hwp', 'c.hwp'].map((n) => fake.add(doc(n)));
    await store.start();
    store.activate(b.docId);
    await store.close(b.docId);
    expect(store.activeId).toBe(c.docId);
    await store.close(c.docId);
    expect(store.activeId).toBe(a.docId);
    await store.close(a.docId);
    expect(store.activeId).toBeNull();
    expect(store.active).toBeNull();
    expect(fake.calls.filter((x) => x.name === 'doc_close').length).toBe(3);
  });

  test('closing a non-active tab keeps active', async () => {
    const a = fake.add(doc('a.hwp'));
    const b = fake.add(doc('b.hwp'));
    await store.start();
    await store.close(a.docId);
    expect(store.activeId).toBe(b.docId);
  });

  test('next/prev wrap', async () => {
    const [a, b, c] = ['a.hwp', 'b.hwp', 'c.hwp'].map((n) => fake.add(doc(n)));
    await store.start();
    expect(store.activeId).toBe(c.docId);
    store.next();
    expect(store.activeId).toBe(a.docId);
    store.prev();
    expect(store.activeId).toBe(c.docId);
    store.prev();
    expect(store.activeId).toBe(b.docId);
  });

  test('activateIndex(8) picks last', async () => {
    const [a, b, c] = ['a.hwp', 'b.hwp', 'c.hwp'].map((n) => fake.add(doc(n)));
    await store.start();
    store.activateIndex(0);
    expect(store.activeId).toBe(a.docId);
    store.activateIndex(1);
    expect(store.activeId).toBe(b.docId);
    store.activateIndex(8);
    expect(store.activeId).toBe(c.docId);
  });

  test('failed status stops polling', async () => {
    fake.add(doc('a.hwp', { openMs: 200, error: { code: 'ENCRYPTED', message: '암호' } }));
    await store.start();
    await vi.advanceTimersByTimeAsync(200);
    const t = store.tabs[0];
    expect(t.status.state).toBe('failed');
    expect(t.pages).toBeNull();
    const n = fake.calls.length;
    await vi.advanceTimersByTimeAsync(1000);
    expect(fake.calls.length).toBe(n);
  });

  test('UNKNOWN_DOC removes tab', async () => {
    const a = fake.add(doc('a.hwp', { openMs: 1000 }));
    const b = fake.add(doc('b.hwp'));
    await store.start();
    store.activate(a.docId);
    await fake.docClose(a.docId); // 핵심부에서 먼저 닫힘
    await vi.advanceTimersByTimeAsync(100);
    expect(names()).toEqual(['b.hwp']);
    expect(store.activeId).toBe(b.docId);
  });

  test('page_svg ENGINE_PANIC on a ready doc turns only that tab failed', async () => {
    const a = fake.add(doc('a.hwp'));
    const b = fake.add(doc('b.hwp'));
    await store.start();
    expect(store.tabs.map((t) => t.status.state)).toEqual(['ready', 'ready']);
    fake.panic(a.docId);
    const err = await fake.pageSvg(a.docId, 0).catch((e) => e);
    await store.pageError(a.docId, err.code);
    const ta = store.tabs.find((t) => t.docId === a.docId)!;
    expect(ta.status.state).toBe('failed');
    expect(ta.status.state === 'failed' && ta.status.error.code).toBe('ENGINE_PANIC');
    expect(store.tabs.find((t) => t.docId === b.docId)!.status.state).toBe('ready');
  });

  test('the same fatal page error asks doc_status only once', async () => {
    const a = fake.add(doc('a.hwp'));
    await store.start();
    fake.panic(a.docId);
    const before = fake.calls.filter((c) => c.name === 'doc_status').length;
    await Promise.all([store.pageError(a.docId, 'ENGINE_PANIC'), store.pageError(a.docId, 'ENGINE_PANIC')]);
    await store.pageError(a.docId, 'ENGINE_GONE');
    expect(fake.calls.filter((c) => c.name === 'doc_status').length - before).toBe(1);
  });

  test('single page errors do not ask doc_status', async () => {
    const a = fake.add(doc('a.hwp'));
    await store.start();
    const before = fake.calls.length;
    await store.pageError(a.docId, 'RENDER_FAILED');
    await store.pageError(a.docId, 'PAGE_OUT_OF_RANGE');
    expect(fake.calls.length).toBe(before);
    expect(store.tabs[0].status.state).toBe('ready');
  });

  test('openDialog adds the chosen docs', async () => {
    await store.start();
    const d = fake.add(doc('x.hwp'));
    fake.openDialog = async () => [d];
    await store.openDialog();
    expect(store.activeId).toBe(d.docId);
  });
});

describe('저장 상태 폴링', () => {
  const statusCalls = () => fake.calls.filter((c) => c.name === 'doc_status');

  test('polls only while not saved', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    const b = fake.addEditable('b.hwp', ['나']);
    await store.start();
    await vi.advanceTimersByTimeAsync(3000);
    expect(statusCalls().length).toBe(0); // 모두 saved: 묻지 않는다

    fake.setSaveState(a.docId, { state: 'pending' });
    store.markEdited(a.docId);
    await vi.advanceTimersByTimeAsync(999);
    expect(statusCalls().length).toBe(0);
    await vi.advanceTimersByTimeAsync(1);
    expect(statusCalls().map((c) => c.args)).toEqual([{ docId: a.docId }]); // 그 문서만
    await vi.advanceTimersByTimeAsync(1000);
    expect(statusCalls().length).toBe(2);
    expect(statusCalls().every((c) => (c.args as { docId: string }).docId === a.docId)).toBe(true);
    expect(b.docId).not.toBe(a.docId);

    // saved가 되면 다음 묻기에서 멈춘다.
    fake.setSaveState(a.docId, { state: 'saved' });
    await vi.advanceTimersByTimeAsync(1000);
    const n = statusCalls().length;
    expect(store.tabs[0].status.state === 'ready' && store.tabs[0].status.save.state).toBe('saved');
    await vi.advanceTimersByTimeAsync(5000);
    expect(statusCalls().length).toBe(n);
  });

  test('a doc that starts out not saved is polled without markEdited', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'needsLocation', reason: 'READ_ONLY' });
    await store.start();
    await vi.advanceTimersByTimeAsync(1000);
    expect(statusCalls().length).toBe(1);
  });

  test('does not ask twice for a doc that is still opening', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    const o = fake.add(doc('o.hwp', { openMs: 5000 }));
    await store.start();
    await vi.advanceTimersByTimeAsync(1000);
    const asked = statusCalls().filter((c) => (c.args as { docId: string }).docId === o.docId).length;
    // 여는 중 문서는 100ms 폴링 몫: 1초에 열 번 안팎이고, 저장 폴링이 더 묻지 않는다.
    expect(asked).toBeLessThanOrEqual(11);
    expect(statusCalls().filter((c) => (c.args as { docId: string }).docId === a.docId).length).toBe(1);
  });

  test('dispose stops the save timer', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    await store.start();
    store.dispose();
    await vi.advanceTimersByTimeAsync(5000);
    expect(statusCalls().length).toBe(0);
  });

  test('closing the doc stops its polling', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    await store.start();
    await store.close(a.docId);
    await vi.advanceTimersByTimeAsync(5000);
    expect(statusCalls().length).toBe(0);
  });
});

describe('revertOriginal · saveAs', () => {
  test('revertOriginal reopens same tab', async () => {
    const a = fake.addEditable('a.hwp', ['원본']);
    fake.setOriginalKept(a.docId, true);
    await store.start();
    expect(store.tabs.length).toBe(1);
    await store.revertOriginal(a.docId);
    expect(store.tabs.length).toBe(1);
    expect(store.tabs[0].docId).toBe(a.docId);
    expect(fake.calls.some((c) => c.name === 'doc_revert_original')).toBe(true);
    expect(store.tabs[0].status.state).toBe('ready');
    expect(store.tabs[0].pages).not.toBeNull();
  });

  test('revertOriginal failure shows the failed card for that tab only', async () => {
    const a = fake.addEditable('a.hwp', ['가']); // originalKept false → NO_ORIGINAL
    await store.start();
    await expect(store.revertOriginal(a.docId)).rejects.toBeInstanceOf(BackendError);
    expect(store.tabs[0].status.state).toBe('ready'); // 문서는 그대로
  });

  test('saveAs does nothing when the dialog returns null', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    const before = JSON.stringify(store.tabs[0].status);
    await store.saveAs(a.docId);
    expect(fake.calls.some((c) => c.name === 'save_as_dialog')).toBe(true);
    expect(JSON.stringify(store.tabs[0].status)).toBe(before);
    expect(store.tabs[0].name).toBe('a.hwp');
  });

  test('saveAs updates name and status from the returned summary', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'needsLocation', reason: 'READ_ONLY' });
    await store.start();
    fake.saveAsDialog = async (docId) => {
      fake.setSaveState(docId, { state: 'saved' });
      return { ...(await fake.docStatus(docId)), name: 'b.hwp' };
    };
    await store.saveAs(a.docId);
    expect(store.tabs[0].name).toBe('b.hwp');
    const st = store.tabs[0].status;
    expect(st.state === 'ready' && st.save.state).toBe('saved');
  });
});

describe('BackendError', () => {
  test('carries code', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        new Response(JSON.stringify({ error: { code: 'ENCRYPTED', message: '암호가 걸린 문서입니다.' } }), {
          status: 400,
        }),
      ),
    );
    const b = createBackend();
    await expect(b.docStatus('d1')).rejects.toMatchObject({
      name: 'BackendError',
      code: 'ENCRYPTED',
      message: '암호가 걸린 문서입니다.',
    });
  });
});
