import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { FakeBackend, type FakeDoc } from '../backend.fake';
import { BackendError, createBackend } from '../backend';
import { DocsStore, SAVE_POLL_MS } from './docs.svelte';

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
    expect(await store.requestClose(a.docId)).toEqual({ kind: 'ask', timedOut: true });
    expect(store.tabs.length).toBe(1);

    const b = fake.addEditable('b.hwp', ['나']);
    store.add([await fake.docStatus(b.docId)]);
    fake.setSaveState(b.docId, { state: 'pending' });
    store.markEdited(b.docId);
    fake.rejectNextFlush(b.docId, 'ENGINE_GONE');
    expect(await store.requestClose(b.docId)).toEqual({ kind: 'ask', timedOut: true });
    expect(store.tabs.some((t) => t.docId === b.docId)).toBe(true);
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
