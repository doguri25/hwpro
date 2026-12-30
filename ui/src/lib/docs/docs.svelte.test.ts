import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { FakeBackend, type FakeDoc } from '../backend.fake';
import { BackendError, createBackend } from '../backend';
import { CLOSE_AGAIN_MS, DocsStore, SAVE_POLL_MS } from './docs.svelte';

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

  test('편집으로 쪽 수가 바뀌면 탭의 지금 쪽 수가 따라가고, 다시 열면 처음 값으로 돌아온다', async () => {
    const a = fake.add(doc('a.hwp', { pages: pages(3) }));
    await store.start();
    expect(store.tabs[0].livePageCount).toBeNull();
    store.setPageCount(a.docId, 5);
    expect(store.tabs[0].livePageCount).toBe(5);
    store.setPageCount(a.docId, 2);
    expect(store.tabs[0].livePageCount).toBe(2);
    store.setPageCount('없는 문서', 9); // 없는 탭은 조용히 넘어간다
    expect(store.tabs.length).toBe(1);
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
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS - 1);
    expect(statusCalls().length).toBe(0);
    await vi.advanceTimersByTimeAsync(1);
    expect(statusCalls().map((c) => c.args)).toEqual([{ docId: a.docId }]); // 그 문서만
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS);
    expect(statusCalls().length).toBe(2);
    expect(statusCalls().every((c) => (c.args as { docId: string }).docId === a.docId)).toBe(true);
    expect(b.docId).not.toBe(a.docId);

    // saved가 되면 다음 묻기에서 멈춘다.
    fake.setSaveState(a.docId, { state: 'saved' });
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS);
    const n = statusCalls().length;
    expect(store.tabs[0].status.state === 'ready' && store.tabs[0].status.save.state).toBe('saved');
    await vi.advanceTimersByTimeAsync(5000);
    expect(statusCalls().length).toBe(n);
  });

  test('묻는 사이에 더 고쳤으면 앞선 수정 번호의 "저장됨"은 받지 않고 계속 묻는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    const saveOf = () => (store.tabs[0].status.state === 'ready' ? store.tabs[0].status.save.state : null);
    const rev0 = store.tabs[0].status.state === 'ready' ? store.tabs[0].status.revision : -1;
    // 화면은 rev0+1까지 고친 것을 안다. 핵심부의 답은 아직 rev0의 "저장됨"(낡은 답)이다.
    store.markEdited(a.docId, rev0 + 1);
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS);
    expect(statusCalls().length).toBe(1);
    expect(saveOf()).toBe('pending');
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS);
    expect(statusCalls().length).toBe(2); // 멈추지 않는다
    // 핵심부가 그 수정 번호까지 저장하고 나면 받는다.
    await fake.docEdit(a.docId, [{ kind: 'InsertText', at: { section: 0, para: 0, offset: 0, cell: [] }, text: 'x' }]);
    fake.setSaveState(a.docId, { state: 'saved' });
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS);
    expect(saveOf()).toBe('saved');
  });

  test('조합으로 오른 수정 번호는 기억만 한다: 저장 상태는 그대로고 묻지도 않는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    const rev0 = store.revisionOf(a.docId);
    store.noteRevision(a.docId, rev0 + 2);
    store.noteRevision(a.docId, rev0 + 1);
    expect(store.revisionOf(a.docId)).toBe(rev0 + 2);
    expect(store.tabs[0].status.state === 'ready' && store.tabs[0].status.save.state).toBe('saved');
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS * 2);
    expect(statusCalls().length).toBe(0);
  });

  test('받은 원본으로 되돌리면 수정 번호 기억을 지운다(새 문서의 "저장됨"을 낡았다고 버리지 않는다)', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    store.markEdited(a.docId, 99);
    fake.setOriginalKept(a.docId, true);
    await store.revertOriginal(a.docId);
    await vi.advanceTimersByTimeAsync(500);
    fake.setSaveState(a.docId, { state: 'pending' });
    store.markEdited(a.docId);
    fake.setSaveState(a.docId, { state: 'saved' });
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS);
    expect(store.tabs[0].status.state === 'ready' && store.tabs[0].status.save.state).toBe('saved');
  });

  test('a doc that starts out not saved is polled without markEdited', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'needsLocation', reason: 'READ_ONLY' });
    await store.start();
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS);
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
    expect(statusCalls().filter((c) => (c.args as { docId: string }).docId === a.docId).length).toBe(1000 / SAVE_POLL_MS);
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

  test('revertOriginal waits for settle (remaining edits) before reverting', async () => {
    const a = fake.addEditable('a.hwp', ['원본']);
    fake.setOriginalKept(a.docId, true);
    await store.start();
    const order: string[] = [];
    let release!: () => void;
    const p = store.revertOriginal(a.docId, async () => {
      order.push('settle');
      await new Promise<void>((r) => (release = r));
      order.push('settled');
    });
    await Promise.resolve();
    expect(fake.calls.some((c) => c.name === 'doc_revert_original')).toBe(false);
    release();
    await p;
    expect(order).toEqual(['settle', 'settled']);
    expect(fake.calls.some((c) => c.name === 'doc_revert_original')).toBe(true);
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

  test('saveAs tells how many pictures could not come along', async () => {
    const said: unknown[][] = [];
    store = new DocsStore(fake, { onNotice: (...a) => said.push(a) });
    const a = fake.addEditable('a.md', ['가']);
    await store.start();
    fake.saveAsDialog = async (docId) => ({ ...(await fake.docStatus(docId)), name: 'b.md', picturesLeft: 3 });
    expect(await store.saveAs(a.docId)).toBe(true);
    expect(said).toEqual([[expect.stringMatching(/^그림 3개는 함께 두지 못했습니다/), 8000, a.docId]]);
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

describe('saveNow (Ctrl+S)', () => {
  const flushCalls = () => fake.calls.filter((c) => c.name === 'doc_flush');

  test('고친 문서를 지금 저장하고 돌아온 요약으로 탭을 갱신한다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    await store.start();
    const order: string[] = [];
    const r = await store.saveNow(a.docId, async () => {
      order.push('settle');
    });
    expect(r).toBe('done');
    expect(order).toEqual(['settle']);
    expect(flushCalls().map((c) => c.args)).toEqual([{ docId: a.docId }]);
    const st = store.tabs[0].status;
    expect(st.state === 'ready' && st.save.state).toBe('saved');
  });

  test('조합 확정(settle)이 끝난 뒤에 doc_flush를 부른다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    let release!: () => void;
    const p = store.saveNow(a.docId, () => new Promise<void>((r) => (release = r)));
    await vi.advanceTimersByTimeAsync(10);
    expect(flushCalls().length).toBe(0);
    release();
    await p;
    expect(flushCalls().length).toBe(1);
  });

  test('보기 전용 문서는 부르지 않고 viewOnly', async () => {
    const v = fake.add(doc('v.hwpx'));
    await store.start();
    expect(await store.saveNow(v.docId)).toBe('viewOnly');
    expect(flushCalls().length).toBe(0);
  });

  test('준비 안 된 문서는 아무 일도 없다', async () => {
    const o = fake.add(doc('o.hwp', { openMs: 5000 }));
    await store.start();
    expect(await store.saveNow(o.docId)).toBe('skipped');
    expect(await store.saveNow('d999')).toBe('skipped');
    expect(flushCalls().length).toBe(0);
  });

  test('주의 상태가 돌아오면 탭이 그 상태가 된다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    fake.setFlushOutcome(a.docId, { state: 'needsLocation', reason: 'READ_ONLY' });
    await store.start();
    await store.saveNow(a.docId);
    const st = store.tabs[0].status;
    expect(st.state === 'ready' && st.save).toEqual({ state: 'needsLocation', reason: 'READ_ONLY' });
  });
});

describe('requestClose (잃지 않는 닫기)', () => {
  const flushCalls = () => fake.calls.filter((c) => c.name === 'doc_flush');
  const closeCalls = () => fake.calls.filter((c) => c.name === 'doc_close');

  test('저장됨·보기 전용·여는 중·열지 못함은 바로 닫는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    const v = fake.add(doc('v.hwpx'));
    const o = fake.add(doc('o.hwp', { openMs: 5000 }));
    const f = fake.add(doc('f.hwp', { error: { code: 'CORRUPT', message: '깨짐' } }));
    await store.start();
    for (const id of [a.docId, v.docId, o.docId, f.docId]) {
      expect(await store.requestClose(id)).toEqual({ kind: 'closed' });
    }
    expect(store.tabs.length).toBe(0);
    // 고칠 수 있는 문서는 화면이 "저장됨"으로 알아도 닫기 전에 핵심부에 한 번 묻는다(고친 것이 없으면 바로 답한다).
    expect(flushCalls().map((c) => c.args)).toEqual([{ docId: a.docId }]);
    expect(closeCalls().length).toBe(4);
  });

  test('화면은 저장됨으로 알지만 핵심부에 저장 안 된 고침이 있고 저장하지 못하면 닫지 않고 묻는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    // 화면이 모르는 사이(상태를 묻는 사이에 고침)에 핵심부는 고치는 중이고, 그 자리에는 저장할 수 없다.
    fake.setSaveState(a.docId, { state: 'pending' });
    fake.setFlushOutcome(a.docId, { state: 'needsLocation', reason: 'READ_ONLY' });
    expect(await store.requestClose(a.docId)).toEqual({ kind: 'ask', timedOut: false });
    expect(store.tabs.length).toBe(1);
    expect(closeCalls().length).toBe(0);
  });

  test('고치는 중이면 확정 → 지금 저장 → 저장됨이면 닫는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    await store.start();
    const order: string[] = [];
    const r = await store.requestClose(a.docId, async () => {
      order.push('settle');
    });
    expect(r).toEqual({ kind: 'closed' });
    expect(order).toEqual(['settle']);
    expect(flushCalls().length).toBe(1);
    expect(store.tabs.length).toBe(0);
  });

  test('저장됨으로 보여도 편집기 줄에 남은 고침이 있으면(settle 뒤 고치는 중) 저장하고 닫는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    const r = await store.requestClose(a.docId, async () => {
      // 날고 있던 편집의 답이 와서 위쪽이 고친 것을 안다.
      fake.setSaveState(a.docId, { state: 'pending' });
      store.markEdited(a.docId);
    });
    expect(r).toEqual({ kind: 'closed' });
    expect(flushCalls().length).toBe(1);
    expect(store.tabs.length).toBe(0);
  });

  test('저장하는 동안 그 탭은 닫는 중이고, 다시 눌러도 겹쳐 돌지 않는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'saving' });
    await store.start();
    fake.setLatency(500);
    const first = store.requestClose(a.docId);
    await vi.advanceTimersByTimeAsync(10);
    expect(store.isClosing(a.docId)).toBe(true);
    expect(await store.requestClose(a.docId)).toEqual({ kind: 'busy' });
    await vi.advanceTimersByTimeAsync(1000);
    expect(await first).toEqual({ kind: 'closed' });
    expect(store.isClosing(a.docId)).toBe(false);
    expect(flushCalls().length).toBe(1);
  });

  test('저장 뒤 주의 상태면 닫지 않고 묻는다(시간 넘김 아님)', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    fake.setFlushOutcome(a.docId, { state: 'needsLocation', reason: 'READ_ONLY' });
    await store.start();
    expect(await store.requestClose(a.docId)).toEqual({ kind: 'ask', timedOut: false });
    expect(store.tabs.length).toBe(1);
    expect(closeCalls().length).toBe(0);
    const st = store.tabs[0].status;
    expect(st.state === 'ready' && st.save.state).toBe('needsLocation');
  });

  test('이미 주의 상태면 저장을 다시 하지 않고 묻는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'problem', reason: 'WRITE_FAILED' });
    await store.start();
    expect(await store.requestClose(a.docId)).toEqual({ kind: 'ask', timedOut: false });
    expect(flushCalls().length).toBe(0);
  });

  test('한도가 지나 아직 저장 중이거나 오류면 시간 넘김으로 묻는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    fake.setFlushOutcome(a.docId, { state: 'saving' });
    await store.start();
    expect(await store.requestClose(a.docId)).toEqual({ kind: 'ask', timedOut: true, late: true });
    expect(store.tabs.length).toBe(1);

    const b = fake.addEditable('b.hwp', ['나']);
    store.add([await fake.docStatus(b.docId)]);
    fake.setSaveState(b.docId, { state: 'pending' });
    store.markEdited(b.docId);
    fake.rejectNextFlush(b.docId, 'ENGINE_GONE');
    expect(await store.requestClose(b.docId)).toEqual({ kind: 'ask', timedOut: true });
    expect(store.tabs.some((t) => t.docId === b.docId)).toBe(true);
  });

  test('화면의 마무리가 늦으면(던지면) 늦었다고 답하고 저장하지 않는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    expect(await store.requestClose(a.docId, () => Promise.reject(new Error('늦음')))).toEqual({ kind: 'ask', timedOut: true, late: true });
    expect(flushCalls().length).toBe(0);
  });

  test('저장하는 사이에 더 친 것이 있으면 그것까지 보내고 저장한 뒤에 닫는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    await store.start();
    let settled = 0;
    // 두 번은 저장이 끝났을 때 새 고침이 줄에 있다.
    const r = store.requestClose(a.docId, async () => void settled++, { owes: () => settled < 3 });
    await vi.advanceTimersByTimeAsync(100);
    expect(await r).toEqual({ kind: 'closed' });
    expect(settled).toBe(3);
    expect(flushCalls().length).toBe(3);
  });

  test('저장해도 남은 일이 줄지 않으면 화면을 멈추지 않고 되풀이하다 늦었다고 묻는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    const r = store.requestClose(a.docId, async () => {}, { owes: () => true });
    await vi.advanceTimersByTimeAsync(CLOSE_AGAIN_MS + 100);
    expect(await r).toEqual({ kind: 'ask', timedOut: true, late: true });
    expect(store.isClosing(a.docId)).toBe(false);
  });

  test('기다리는 동안 그만두면 닫지 않는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    await store.start();
    let on = true;
    expect(await store.requestClose(a.docId, async () => void (on = false), { wanted: () => on })).toEqual({ kind: 'busy' });
    expect(flushCalls().length).toBe(0);
    const flush = fake.docFlush.bind(fake);
    fake.docFlush = async (id) => ((on = false), flush(id));
    on = true;
    expect(await store.requestClose(a.docId, undefined, { wanted: () => on })).toEqual({ kind: 'busy' });
    expect(store.tabs.length).toBe(1);
    expect(store.isClosing(a.docId)).toBe(false);
  });

  test('저절로 닫던 것을 그만두고 다시 닫으라고 하면, 돌던 닫기가 그 청을 이어받고 답도 새 청이 받는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    await store.start();
    const flush = fake.docFlush.bind(fake);
    let open!: () => void;
    const held = new Promise<void>((r) => (open = r));
    fake.docFlush = async (id) => (await held, flush(id));
    let on = true;
    const auto = store.requestClose(a.docId, undefined, { wanted: () => on });
    await vi.advanceTimersByTimeAsync(10);
    on = false;
    const again = store.requestClose(a.docId);
    const third = store.requestClose(a.docId);
    open();
    expect(await third).toEqual({ kind: 'busy' });
    expect(await auto).toEqual({ kind: 'busy' });
    expect(await again).toEqual({ kind: 'closed' });
    expect(store.tabs.length).toBe(0);
  });

  test('닫으라고 한 뒤에도 쓰고 있으면 저장만 하고 묻는다. 물을 까닭이 따로 있으면 그 까닭으로 묻는다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    await store.start();
    // 남은 일이 이어져도 되풀이하며 기다리지 않는다.
    expect(await store.requestClose(a.docId, undefined, { owes: () => true, used: () => true })).toEqual({ kind: 'ask', timedOut: false, used: true });
    expect(flushCalls().length).toBe(1);
    expect(store.tabs[0].status).toMatchObject({ save: { state: 'saved' } });
    expect(store.isClosing(a.docId)).toBe(false);
    fake.setSaveState(a.docId, { state: 'needsLocation', reason: 'READ_ONLY' });
    fake.docFlush = async (id) => fake.docStatus(id);
    expect(await store.requestClose(a.docId, undefined, { used: () => true })).toEqual({ kind: 'ask', timedOut: false });
    expect(store.tabs.length).toBe(1);
  });

  test('보고 있는 탭을 빼기 앞에 알린다', async () => {
    const left: [string, number][] = [];
    const s2 = new DocsStore(fake, { onLeaving: (id) => left.push([id, s2.tabs.length]) });
    const [a, b] = [fake.addEditable('a.hwp', ['가']), fake.addEditable('b.hwp', ['나'])];
    await s2.start();
    s2.activate(b.docId);
    await s2.close(a.docId);
    expect(left).toEqual([]);
    await s2.close(b.docId);
    expect(left).toEqual([[b.docId, 1]]);
    s2.dispose();
  });

  test('저장 중 문서가 사라졌으면(UNKNOWN_DOC) 탭만 치운다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    fake.setSaveState(a.docId, { state: 'pending' });
    await store.start();
    fake.rejectNextFlush(a.docId, 'UNKNOWN_DOC');
    expect(await store.requestClose(a.docId)).toEqual({ kind: 'closed' });
    expect(store.tabs.length).toBe(0);
  });
});

describe('pageError: 편집 쪽의 치명 오류', () => {
  test('UNKNOWN_DOC은 탭을 치운다', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    await fake.docClose(a.docId);
    await store.pageError(a.docId, 'UNKNOWN_DOC');
    expect(store.tabs.length).toBe(0);
  });
});

describe('editRejected: 고침 거절 뒤 상태 다시 묻기', () => {
  test('NOT_EDITABLE이면 doc_status를 다시 물어 탭이 보기만(NOT_PRESERVABLE)을 따른다', async () => {
    const a = fake.addEditable('a.hwpx', ['가']);
    await store.start();
    expect(store.tabs[0].status).toMatchObject({ state: 'ready', editable: { editable: true, reason: null } });
    fake.switchViewOnlyOnNextEdit(a.docId);
    await expect(fake.docEdit(a.docId, [{ kind: 'InsertText', at: { section: 0, para: 0, offset: 0, cell: [] }, text: 'x' }])).rejects.toMatchObject({
      code: 'NOT_EDITABLE',
    });
    await store.editRejected(a.docId, 'NOT_EDITABLE');
    expect(store.tabs[0].status).toMatchObject({ state: 'ready', editable: { editable: false, reason: 'NOT_PRESERVABLE' } });
  });

  test('PART_LOCKED 등 다른 거절은 다시 묻지 않는다(문서 상태는 그대로)', async () => {
    const a = fake.addEditable('a.hwp', ['가']);
    await store.start();
    const before = fake.calls.filter((c) => c.name === 'doc_status').length;
    await store.editRejected(a.docId, 'PART_LOCKED');
    await store.editRejected(a.docId, 'EDIT_FAILED');
    expect(fake.calls.filter((c) => c.name === 'doc_status').length).toBe(before);
    expect(store.tabs[0].status).toMatchObject({ state: 'ready', editable: { editable: true } });
  });
});

describe('찾기 잇기: 탭마다 막대 글, 첫 찾기 뒤 상태 다시 묻기', () => {
  test('each tab keeps its own bar text', async () => {
    const a = fake.add(doc('a.hwp'));
    const b = fake.add(doc('b.hwp'));
    await store.start();
    const t1 = store.tabs.find((t) => t.docId === a.docId)!;
    const t2 = store.tabs.find((t) => t.docId === b.docId)!;
    expect(t1.view.bar).toBe('');
    store.activate(a.docId);
    t1.view.bar = '"가';
    store.activate(b.docId);
    expect(t2.view.bar).toBe('');
    store.activate(a.docId);
    expect(store.active?.view.bar).toBe('"가');
  });

  test('첫 찾기 결과 뒤 탭마다 한 번 doc_status를 다시 물어 보기만으로 바뀐 것을 따른다', async () => {
    const a = fake.addEditable('a.hwpx', ['가']);
    await store.start();
    const asked = () => fake.calls.filter((c) => c.name === 'doc_status').length;
    // 핵심부가 첫 찾기에서 보존 기준을 만들지 못해 보기만으로 바뀐 것을 흉내 낸다.
    fake.switchViewOnlyOnNextEdit(a.docId);
    await fake.docEdit(a.docId, [{ kind: 'InsertText', at: { section: 0, para: 0, offset: 0, cell: [] }, text: 'x' }]).catch(() => {});
    const before = asked();
    await store.findSeen(a.docId);
    expect(asked()).toBe(before + 1);
    expect(store.tabs[0].status).toMatchObject({ state: 'ready', editable: { editable: false, reason: 'NOT_PRESERVABLE' } });
    await store.findSeen(a.docId);
    expect(asked()).toBe(before + 1);
  });

  test('보기만 문서는 찾기 뒤 다시 묻지 않는다', async () => {
    const a = fake.add(doc('a.hwp'));
    await store.start();
    const before = fake.calls.filter((c) => c.name === 'doc_status').length;
    await store.findSeen(a.docId);
    expect(fake.calls.filter((c) => c.name === 'doc_status').length).toBe(before);
  });
});

describe('새 문서 (M3f)', () => {
  const ins = (text: string) => [{ kind: 'InsertText' as const, at: { section: 0, para: 0, offset: 0, cell: [] }, text }];
  const closeCalls = () => fake.calls.filter((c) => c.name === 'doc_close');
  let notices: string[];

  beforeEach(() => {
    store.dispose();
    notices = [];
    store = new DocsStore(fake, { onNotice: (t) => notices.push(t) });
  });

  test('newDoc은 새 탭을 끝에 더하고 고른다', async () => {
    const a = fake.add(doc('a.hwp'));
    await store.start();
    await store.newDoc();
    expect(store.tabs.length).toBe(2);
    expect(store.tabs[0].docId).toBe(a.docId);
    const t = store.tabs[1];
    expect(store.activeId).toBe(t.docId);
    expect(t.name).toBe('새 문서 1');
    expect(t.newDoc).toEqual({ untitled: true, blank: true });
    expect(fake.calls.find((c) => c.name === 'doc_new')?.args).toEqual({ format: 'hwpx' });
    await store.newDoc('hwp');
    expect(fake.calls.filter((c) => c.name === 'doc_new').map((c) => c.args)).toEqual([{ format: 'hwpx' }, { format: 'hwp' }]);
    expect(store.active?.name).toBe('새 문서 2');
    expect(notices).toEqual([]);
  });

  test('newDoc은 열기와 같은 규칙(같은 opening 길)을 탄다', async () => {
    await store.start();
    fake.setDocNewOpenMs(300);
    await store.newDoc();
    const t = store.tabs[0];
    expect(t.status.state).toBe('opening');
    expect(store.activeId).toBe(t.docId);
    await vi.advanceTimersByTimeAsync(300);
    expect(store.tabs[0].status.state).toBe('ready');
    expect(store.tabs[0].pages).not.toBeNull();
    expect(store.tabs[0].newDoc).toEqual({ untitled: true, blank: true });
  });

  test('여는 중 요약에 형식이 없어도 새 마크다운 탭은 처음부터 md다', async () => {
    await store.start();
    // 핵심부의 여는 중 요약은 `format: null`이다.
    const real = fake.docNew.bind(fake);
    fake.docNew = async (f) => ({ ...(await real(f)), format: null });
    fake.setDocNewOpenMs(300);
    await store.newDoc('md');
    expect([store.tabs[0].status.state, store.tabs[0].format]).toEqual(['opening', 'md']);
  });

  test('만들기에 실패하면 탭이 생기지 않고 활성 탭도 그대로이며 만들기 실패 글을 알린다(오류 코드와 상관없이)', async () => {
    const a = fake.add(doc('a.hwp'));
    await store.start();
    fake.failNextDocNew();
    await store.newDoc();
    expect(store.tabs.map((t) => t.docId)).toEqual([a.docId]);
    expect(store.activeId).toBe(a.docId);
    expect(notices).toEqual(['새 문서를 만들지 못했습니다.']);
    fake.failNextDocNew('WRITE_FAILED');
    await store.newDoc();
    expect(store.tabs.length).toBe(1);
    expect(notices).toEqual(['새 문서를 만들지 못했습니다.', '새 문서를 만들지 못했습니다.']);
    expect(notices.join('')).not.toContain('고침');
  });

  test('requestClose_blank_untitled_closes', async () => {
    await store.start();
    await store.newDoc();
    const id = store.tabs[0].docId;
    expect(await store.requestClose(id)).toEqual({ kind: 'closed' });
    expect(store.tabs.length).toBe(0);
    expect(closeCalls().map((c) => c.args)).toEqual([{ docId: id }]);
  });

  test('닫으라고 한 뒤에도 쓰고 있는 이름 없는 문서는 비었어도 묻는다', async () => {
    await store.start();
    await store.newDoc();
    const id = store.tabs[0].docId;
    expect(await store.requestClose(id, undefined, { used: () => true })).toEqual({ kind: 'ask', timedOut: false, untitled: true, failed: false });
    expect(store.tabs.length).toBe(1);
  });

  test('고쳤다가 모두 되돌린 이름 없는 문서도 묻지 않고 닫는다', async () => {
    await store.start();
    await store.newDoc();
    const id = store.tabs[0].docId;
    await fake.docEdit(id, ins('가'));
    store.markEdited(id);
    await fake.docUndo(id);
    expect(await store.requestClose(id)).toEqual({ kind: 'closed' });
    expect(closeCalls().length).toBe(1);
  });

  test('고친 이름 없는 문서 닫기는 묻는다', async () => {
    await store.start();
    await store.newDoc();
    const id = store.tabs[0].docId;
    await fake.docEdit(id, ins('가'));
    store.markEdited(id);
    const order: string[] = [];
    const r = await store.requestClose(id, async () => {
      order.push('settle');
    });
    expect(r).toEqual({ kind: 'ask', timedOut: false, untitled: true, failed: false });
    expect(order).toEqual(['settle']);
    expect(closeCalls().length).toBe(0);
    expect(store.tabs.length).toBe(1);
    expect(store.tabs[0].newDoc).toEqual({ untitled: true, blank: false });
    // 자동 저장이 이미 끝나 "저장됨"이어도 이름이 없으면 묻는다.
    const st = store.tabs[0].status;
    expect(st.state === 'ready' && st.save.state).toBe('saved');
    expect(await store.requestClose(id)).toEqual({ kind: 'ask', timedOut: false, untitled: true, failed: false });
  });

  test('requestClose_failed_untitled_asks_discard_only', async () => {
    fake.addRestoredUntitled({ error: { code: 'CORRUPT', message: '깨짐' } });
    await store.start();
    const id = store.tabs[0].docId;
    expect(store.tabs[0].status.state).toBe('failed');
    expect(await store.requestClose(id)).toEqual({ kind: 'ask', timedOut: false, untitled: true, failed: true });
    expect(closeCalls().length).toBe(0);
    expect(store.tabs.length).toBe(1);
  });

  test('이름을 정한 새 문서는 받은 문서처럼 닫는다', async () => {
    await store.start();
    await store.newDoc();
    const id = store.tabs[0].docId;
    await fake.docEdit(id, ins('가'));
    fake.saveAsDialog = (docId) => fake.devSaveAs(docId, '/어딘가/보고서.hwpx');
    expect(await store.saveAs(id)).toBe(true);
    expect(store.tabs[0].name).toBe('보고서.hwpx');
    expect(store.tabs[0].newDoc).toEqual({ untitled: false, blank: false });
    expect(await store.requestClose(id)).toEqual({ kind: 'closed' });
  });

  test('버리기는 doc_discard를 부르고 탭을 뺀다', async () => {
    const a = fake.add(doc('a.hwp'));
    await store.start();
    await store.newDoc();
    const id = store.tabs[1].docId;
    await fake.docEdit(id, ins('가'));
    await store.discard(id);
    expect(fake.calls.filter((c) => c.name === 'doc_discard').map((c) => c.args)).toEqual([{ docId: id }]);
    expect(closeCalls().length).toBe(0);
    expect(store.tabs.map((t) => t.docId)).toEqual([a.docId]);
    expect(store.activeId).toBe(a.docId);
  });

  test('버리기가 실패하면 탭을 남기고 오류를 던진다', async () => {
    const a = fake.add(doc('a.hwp'));
    await store.start();
    await expect(store.discard(a.docId)).rejects.toMatchObject({ name: 'BackendError', code: 'BAD_ARGS' });
    expect(store.tabs.map((t) => t.docId)).toEqual([a.docId]);
  });

  test('되살리다 열지 못한 이름 없는 문서도 버릴 수 있다', async () => {
    fake.addRestoredUntitled({ error: { code: 'CORRUPT', message: '깨짐' } });
    await store.start();
    await store.discard(store.tabs[0].docId);
    expect(store.tabs.length).toBe(0);
  });

  test('이름 정하기 실패(취소·브라우저)면 탭과 newDoc 그대로', async () => {
    await store.start();
    await store.newDoc();
    const id = store.tabs[0].docId;
    await fake.docEdit(id, ins('가'));
    store.markEdited(id);
    const before = { name: store.tabs[0].name, newDoc: { ...store.tabs[0].newDoc } };
    expect(await store.saveAs(id)).toBe(false); // 가짜·브라우저는 null(취소와 같다)
    expect(store.tabs[0].name).toBe(before.name);
    expect(store.tabs[0].newDoc).toEqual(before.newDoc);
    fake.saveAsDialog = async () => {
      throw new BackendError({ code: 'WRITE_FAILED', message: '쓰지 못함' });
    };
    await expect(store.saveAs(id)).rejects.toBeInstanceOf(BackendError);
    expect(store.tabs.length).toBe(1);
    expect(store.tabs[0].name).toBe('새 문서 1');
    expect(store.tabs[0].newDoc?.untitled).toBe(true);
  });

  test('고친 뒤 저장 상태를 물으면 newDoc.blank도 따라간다', async () => {
    await store.start();
    await store.newDoc();
    const id = store.tabs[0].docId;
    await fake.docEdit(id, ins('가'));
    store.markEdited(id);
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS);
    expect(store.tabs[0].newDoc).toEqual({ untitled: true, blank: false });
  });

  test('start: 인자 문서가 현재 탭이고 이름 없는 문서는 뒤에 붙는다', async () => {
    const arg = fake.add(doc('인자.hwp'));
    fake.addRestoredUntitled();
    fake.addRestoredUntitled();
    await store.start();
    expect(names()).toEqual(['인자.hwp', '새 문서 1', '새 문서 2']);
    expect(store.activeId).toBe(arg.docId);
    expect(notices).toEqual(['이름을 정하지 않은 문서 2개를 다시 열었습니다.']);
  });

  test('start: 인자 문서가 없으면 첫 되살린 문서가 현재 탭', async () => {
    const first = fake.addRestoredUntitled();
    fake.addRestoredUntitled({ error: { code: 'CORRUPT', message: '깨짐' } });
    await store.start();
    expect(store.activeId).toBe(first.docId);
    expect(notices).toEqual(['이름을 정하지 않은 문서 2개를 다시 열었습니다.']);
  });

  test('start: 되살린 것이 없으면 알림 없음', async () => {
    const a = fake.add(doc('a.hwp'));
    const b = fake.add(doc('b.hwp'));
    await store.start();
    expect(store.activeId).toBe(b.docId);
    expect(store.activeId).not.toBe(a.docId);
    expect(notices).toEqual([]);
    store.dispose();
    store = new DocsStore(new FakeBackend(), { onNotice: (t) => notices.push(t) });
    await store.start();
    expect(store.activeId).toBeNull();
    expect(notices).toEqual([]);
  });

  test('화면은 경로를 다루지 않는다: 탭·알림 어디에도 이름 없는 파일 경로가 없다', async () => {
    fake.addRestoredUntitled();
    await store.start();
    await store.newDoc();
    const text = JSON.stringify(store.tabs) + notices.join('');
    expect(text).not.toMatch(/untitled\/|\.hwpx\b|[\\/]/);
  });
});

describe('createBackend 새 문서 명령', () => {
  test('doc_new·doc_discard를 규약의 인자 모양으로 부른다', async () => {
    const bodies: { url: string; body: unknown }[] = [];
    const summary = {
      docId: 'd1', name: '새 문서 1', format: 'hwpx', existing: false,
      status: { state: 'opening', elapsedMs: 0, stage: 'queued' }, newDoc: { untitled: true, blank: true },
    };
    vi.stubGlobal(
      'fetch',
      vi.fn(async (url: string, init: RequestInit) => {
        bodies.push({ url, body: JSON.parse(String(init.body)) });
        return new Response(JSON.stringify(url.endsWith('/doc_new') ? summary : null), { status: 200 });
      }),
    );
    const b = createBackend();
    expect(await b.docNew()).toEqual(summary);
    await b.docNew('hwp');
    await b.docDiscard('d1');
    expect(bodies.map((x) => [x.url.split('/cmd/')[1], x.body])).toEqual([
      ['doc_new', {}],
      ['doc_new', { format: 'hwp' }],
      ['doc_discard', { docId: 'd1' }],
    ]);
  });
});

describe('기록 부채 (M3g)', () => {
  const at = (para: number, offset: number) => ({ section: 0, para, offset, cell: [] as never[] });
  const ins = (para: number, offset: number, text: string) => ({ kind: 'InsertText' as const, at: at(para, offset), text });
  let notices: string[];
  /** 그 알림들이 어느 문서의 일인가, 밀려나도 이어 보일 것인가. */
  let about: [string | undefined, boolean | undefined][];
  let fanNotices: { docId: string; text: string }[];

  beforeEach(() => {
    store.dispose();
    notices = [];
    fanNotices = [];
    about = [];
    store = new DocsStore(fake, {
      onNotice: (t, _ms, docId, tail) => {
        notices.push(t);
        about.push([docId, tail]);
      },
      onFanNotice: (docId, n) => fanNotices.push({ docId, text: n.text }),
    });
  });

  /** 받은 문서를 열고 `saves`번 고쳐 저장한다. */
  const opened = async (name: string, saves: number) => {
    const s = fake.addEditable(name, ['가', '나']);
    for (let i = 0; i < saves; i++) {
      await fake.docEdit(s.docId, [ins(0, 0, String(i))]);
      await fake.docFlush(s.docId);
    }
    return s.docId;
  };
  const closes = () => fake.calls.filter((c) => c.name === 'history_close');

  test('탭마다 HistoryFan이 있고 없는 탭은 null', async () => {
    const a = await opened('a.hwp', 1);
    const b = await opened('b.hwp', 1);
    await store.start();
    const fa = store.fan(a);
    const fb = store.fan(b);
    expect(fa).not.toBeNull();
    expect(fb).not.toBeNull();
    expect(fa).not.toBe(fb);
    expect(fa?.docId).toBe(a);
    expect(store.fan(a)).toBe(fa);
    expect(store.fan('없는 문서')).toBeNull();
  });

  test('탭을 바꾸면 앞 탭의 부채가 접힌다', async () => {
    const a = await opened('a.hwp', 2);
    const b = await opened('b.hwp', 1);
    await store.start();
    store.activate(a);
    const fa = store.fan(a)!;
    await fa.openFan();
    expect(fa.open).toBe(true);
    store.activate(b);
    await vi.advanceTimersByTimeAsync(0);
    expect(fa.open).toBe(false);
    expect(closes()).toHaveLength(1);
    // 같은 탭을 다시 고르는 것은 바꾸기가 아니다.
    await fa.openFan();
    store.activate(a);
    store.activate(a);
    await vi.advanceTimersByTimeAsync(0);
    expect(fa.open).toBe(true);
    // 다음·앞 탭 글쇠로 바꿔도 접힌다.
    store.next();
    await vi.advanceTimersByTimeAsync(0);
    expect(fa.open).toBe(false);
  });

  test('closing_tab_with_open_fan_cleans_up', async () => {
    const a = await opened('a.hwp', 2);
    await store.start();
    const fa = store.fan(a)!;
    await fa.openFan();
    await store.close(a);
    expect(closes()).toHaveLength(1);
    expect(store.fan(a)).toBeNull();
    expect(fa.open).toBe(false);
    // 접힌 탭을 닫으면 history_close를 더 부르지 않는다(이미 내렸다).
    const b = await opened('b.hwp', 1);
    store.add([(await fake.docStatus(b))]);
    await store.close(b);
    expect(closes()).toHaveLength(1);
    expect(store.fan(b)).toBeNull();
  });

  test('historyFailed가 처음 오를 때만 알린다', async () => {
    const a = await opened('a.hwp', 1);
    await store.start();
    const edit = async (t: string) => {
      await fake.docEdit(a, [ins(0, 0, t)]);
      store.markEdited(a);
      await store.saveNow(a);
    };
    fake.failNextHistory();
    await edit('x');
    expect(store.tabs[0].status.state === 'ready' && store.tabs[0].status.historyFailed).toBe(true);
    expect(notices).toEqual(['지난 모습을 남기지 못했습니다. 문서는 저장됐습니다.']);
    // 계속 true인 동안(상태 묻기로 같은 값을 받아도) 또 알리지 않는다.
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS * 3);
    await store.saveNow(a);
    expect(notices).toHaveLength(1);
    // 다음 성공에 false로 내려갔다가 다시 오르면 또 한 번.
    await edit('y');
    expect(store.tabs[0].status.state === 'ready' && store.tabs[0].status.historyFailed).toBe(false);
    expect(notices).toHaveLength(1);
    fake.failNextHistory();
    await edit('z');
    expect(notices).toHaveLength(2);
  });

  test('AI 끔을 적지 못했으면 처음 오를 때만 알린다. 지난 모습까지 남기지 못했으면 이 알림이 남는다', async () => {
    const a = await opened('a.hwp', 1);
    await store.start();
    const edit = async (t: string, lost: boolean) => {
      if (lost) fake.aiOffLost.add(a);
      else fake.aiOffLost.delete(a);
      await fake.docEdit(a, [ins(0, 0, t)]);
      store.markEdited(a);
      await store.saveNow(a);
    };
    const said = 'AI 끔을 적지 못했습니다. 앱을 다시 켜면 풀릴 수 있습니다. 디스크 공간과 권한을 확인해 주세요.';
    await edit('ㄱ', false);
    expect(notices).toEqual([]);
    await edit('ㄴ', true);
    await edit('ㄷ', true);
    await vi.advanceTimersByTimeAsync(SAVE_POLL_MS * 3);
    expect(notices).toEqual([said]);
    await edit('ㄹ', false);
    fake.failNextHistory();
    await edit('ㅁ', true);
    expect(notices.slice(1)).toEqual(['지난 모습을 남기지 못했습니다. 문서는 저장됐습니다.', said]);
    expect(about).toEqual([[a, true], [a, undefined], [a, true]]);
  });

  test('restoreTo는 settle을 기다리고 돌아간 요약으로 탭을 갱신한다', async () => {
    const a = await opened('a.hwp', 2);
    await store.start();
    await vi.advanceTimersByTimeAsync(0);
    const fa = store.fan(a)!;
    await fa.openFan();
    let settled = false;
    const r = await store.restoreTo(a, 1, async () => {
      settled = true;
    });
    expect(settled).toBe(true);
    expect(r.before).toBe(2);
    expect(fake.textOf(a)).toEqual(['0가', '나']);
    expect(fa.open).toBe(false);
    expect(fa.lastRestore).toEqual({ before: 2, atMs: r.targetAtMs });
    const st = store.tabs[0].status;
    expect(st.state === 'ready' && st.historyCount).toBe(4);
    expect(store.tabs[0].pages).not.toBeNull();
    expect(fanNotices).toEqual([{ docId: a, text: expect.stringMatching(/모습으로 돌아갔습니다\.$/) }]);
    // 편집이 생기면 되돌리기 거리가 사라진다.
    store.markEdited(a);
    expect(fa.lastRestore).toBeNull();
    expect(await store.undoRestore(a)).toBeNull();
  });

  test('undoRestore는 before로 돌아가고 탭을 갱신한다', async () => {
    const a = await opened('a.hwp', 2);
    await store.start();
    await store.restoreTo(a, 0);
    expect(fake.textOf(a)).toEqual(['가', '나']);
    let settled = false;
    const u = await store.undoRestore(a, async () => {
      settled = true;
    });
    expect(settled).toBe(true);
    expect(u).not.toBeNull();
    expect(fake.textOf(a)).toEqual(['10가', '나']);
    expect(store.fan(a)!.lastRestore).toBeNull();
    const st = store.tabs[0].status;
    expect(st.state === 'ready' && st.historyCount).toBe(5);
  });

  test('restoreTo 실패(RESTORE_BLOCKED)는 던지고 부채는 열린 채', async () => {
    const a = await opened('a.hwp', 2);
    await store.start();
    const fa = store.fan(a)!;
    await fa.openFan();
    await fa.select(1);
    fake.setSaveState(a, { state: 'needsLocation', reason: 'READ_ONLY' });
    await expect(store.restoreTo(a, 1)).rejects.toMatchObject({ code: 'RESTORE_BLOCKED' });
    expect(fa.open).toBe(true);
    expect(fa.selected).toBe(1);
    expect(store.tabs).toHaveLength(1);
  });

  test('restoreTo에서 문서가 사라졌으면(UNKNOWN_DOC) 탭을 치우고 던진다', async () => {
    const a = await opened('a.hwp', 1);
    await store.start();
    await fake.docClose(a);
    await expect(store.restoreTo(a, 0)).rejects.toMatchObject({ code: 'UNKNOWN_DOC' });
    expect(store.tabs).toHaveLength(0);
    expect(store.fan(a)).toBeNull();
  });
});

test('바깥에서 바뀐 것을 다시 읽으면 되돌리기 거리를 지우고, 딸린 것을 비우라고 알린다', async () => {
  const fake = new FakeBackend();
  const reopened: string[] = [];
  const store = new DocsStore(fake, { onReopened: (id) => reopened.push(id) });
  const d = fake.addEditable('가.hwpx', ['글']);
  await store.start();
  store.fan(d.docId)!.lastRestore = { before: 1, atMs: 0 };
  fake.outside.set(d.docId, 'changed');
  expect(store.tabs[0].load ?? 0).toBe(0);
  await store.reload(d.docId);
  expect(store.tabs[0].load).toBe(1);
  expect(store.fan(d.docId)!.lastRestore).toBeNull();
  expect(reopened).toEqual([d.docId]);
  store.dispose();
});
