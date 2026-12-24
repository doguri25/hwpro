// 열어 둔 탭 되살리기: 지난 탭과 보던 쪽, 앞에 설 탭, 바뀔 때마다 적기.
import { expect, test } from 'vitest';
import { flushSync } from 'svelte';
import { FakeBackend } from '../backend.fake';
import { DocsStore } from './docs.svelte';
import { SESSION_TEXT } from './outsideText';

const names = (s: DocsStore) => s.tabs.map((t) => t.name);
const active = (s: DocsStore) => s.tabs.find((t) => t.docId === s.activeId)?.name;

async function started(fake: FakeBackend): Promise<DocsStore> {
  const store = new DocsStore(fake, { pollMs: 1 });
  await store.start();
  await new Promise((r) => setTimeout(r, 20));
  flushSync();
  return store;
}

test('지난 탭을 차례대로 열고 보던 탭과 쪽이 돌아온다', async () => {
  const fake = new FakeBackend();
  fake.lastSession = { tabs: [{ name: '가.hwpx', page: 0 }, { name: '나.hwpx', page: 3 }, { name: '다.hwpx', page: 1 }], active: 1 };
  const store = await started(fake);
  expect(names(store)).toEqual(['가.hwpx', '나.hwpx', '다.hwpx']);
  expect(active(store)).toBe('나.hwpx');
  expect(store.tabs.map((t) => t.view.restorePage)).toEqual([undefined, 3, 1]);
  // 아직 보지 않은 탭의 쪽도 그대로 적는다.
  store.remember(store.sessionKey());
  expect(fake.remembered!.tabs.map((t) => t.page)).toEqual([0, 3, 1]);
  expect(fake.remembered!.active).toBe(store.activeId);
});

test('파일을 눌러 켰으면 그 파일이 앞에 온다', async () => {
  const fake = new FakeBackend();
  fake.addEditable('받은.hwpx', ['글']);
  fake.lastSession = { tabs: [{ name: '가.hwpx', page: 0 }], active: 0 };
  const store = await started(fake);
  expect(names(store)).toEqual(['가.hwpx', '받은.hwpx']);
  expect(active(store)).toBe('받은.hwpx');
});

test('닫은 탭은 빠지고, 모두 닫으면 빈 목록을 적는다. 켜자마자 빈 목록은 적지 않는다', async () => {
  const empty = new FakeBackend();
  const none = await started(empty);
  none.remember(none.sessionKey());
  expect(empty.remembered).toBeNull();

  const fake = new FakeBackend();
  fake.lastSession = { tabs: [{ name: '가.hwpx', page: 0 }, { name: '나.hwpx', page: 0 }], active: 0 };
  const store = await started(fake);
  await store.close(store.tabs[0].docId);
  store.remember(store.sessionKey());
  expect(fake.remembered!.tabs).toHaveLength(1);
  await store.close(store.tabs[0].docId);
  store.remember(store.sessionKey());
  expect(fake.remembered).toEqual({ tabs: [], active: null, settled: true });
});

test('되살리기에 실패하면 적지 않는다(지난 목록을 덮지 않는다)', async () => {
  const fake = new FakeBackend();
  fake.sessionRestore = () => Promise.reject(new Error('안 됨'));
  fake.addEditable('가.hwpx', ['글']);
  const store = await started(fake);
  expect(store.sessionKey()).toBe('');
});

test('여는 중인 탭이 있어도 적되 자리 잡지 않았다고 알리고, 찾을 수 없는 문서 수를 말한다', async () => {
  const fake = new FakeBackend();
  fake.lastSession = { tabs: [{ name: '가.hwpx', page: 0 }], active: 0, waiting: 2 };
  const said: string[] = [];
  const store = new DocsStore(fake, { pollMs: 1, onNotice: (t) => said.push(t) });
  await store.start();
  expect(said).toContain(SESSION_TEXT.waiting(2));
  store.dispose();
});

test('이번에 새로 열어 아직 준비된 적 없는 문서는 적지 않는다(여는 중 앱이 꺼지게 해도 다시 열지 않게)', async () => {
  const fake = new FakeBackend();
  fake.lastSession = { tabs: [{ name: '가.hwpx', page: 0 }], active: 0 };
  const store = await started(fake);
  const slow = fake.add({ name: '느림.hwp', openMs: 10_000, pages: [] });
  store.add([await fake.docStatus(slow.docId)]);
  store.remember(store.sessionKey());
  expect(fake.remembered!.tabs.map((t) => t.docId)).toEqual([store.tabs[0].docId]);
  expect(fake.remembered!.settled).toBe(true);
  store.dispose();
});

test('되살리는 중인 탭은 여는 중이어도 적되 자리 잡지 않았다고 알린다', async () => {
  const fake = new FakeBackend();
  const restore = fake.sessionRestore.bind(fake);
  fake.sessionRestore = async () => {
    const r = await restore();
    for (const t of r.tabs) t.doc = { ...t.doc, status: { state: 'opening', elapsedMs: 0, stage: 'queued' } };
    return r;
  };
  fake.lastSession = { tabs: [{ name: '가.hwpx', page: 0 }], active: 0 };
  const store = new DocsStore(fake, { pollMs: 10_000 });
  await store.start();
  store.remember(store.sessionKey());
  expect(fake.remembered!.tabs).toHaveLength(1);
  expect(fake.remembered!.settled).toBe(false);
  store.dispose();
});
