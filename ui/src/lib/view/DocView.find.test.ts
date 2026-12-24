// 찾은 곳으로 가기: 쪽 보기를 통째로 띄워 어디로 스크롤했는지 본다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { DocTab } from '../docs/docs.svelte';
import { FindSession } from '../find/findSession.svelte';
import { FormatSession } from '../format/formatSession.svelte';
import type { FindRects } from '../protocol';
import DocView from './DocView.svelte';

let cleanup: (() => void)[] = [];

beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class {
    constructor(private cb: ResizeObserverCallback) {}
    observe(el: Element) { this.cb([{ target: el } as ResizeObserverEntry], this as unknown as ResizeObserver); }
    unobserve() {}
    disconnect() {}
  });
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(1000);
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(900);
});
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const turn = () => new Promise((r) => setTimeout(r, 0));

test('앞서 가던 곳의 네모가 늦게 와도 나중에 고른 곳에 머문다', async () => {
  const fake = new FakeBackend({ clock: () => 0 });
  const paras = Array.from({ length: 200 }, (_, i) => (i === 0 || i === 199 ? '별말' : `문단 ${i}`));
  const id = fake.addEditable('a.hwp', paras).docId;
  const sum = await fake.docStatus(id);
  const tab: DocTab = {
    docId: id, name: 'a.hwp', format: 'hwp', status: sum.status, newDoc: null, pages: (await fake.docPages(id)).pages,
    livePageCount: null, view: { zoom: 1, scrollTop: 0, page: 0, bar: '' },
  };
  const find = new FindSession(fake, id, () => null);
  const view = mount(DocView, { target: document.body, props: { backend: fake, tab, find, fmt: new FormatSession(fake, id), onformat: () => {}, onnotice: () => {} } });
  cleanup.push(() => void unmount(view));
  flushSync();
  // 첫 곳의 네모는 붙들어 두었다가 나중에 준다.
  const real = fake.docFindRects.bind(fake);
  const late: (() => void)[] = [];
  vi.spyOn(fake, 'docFindRects').mockImplementation(async (...args): Promise<FindRects> => {
    const got = await real(...args);
    if (args[1].some((r) => r.start.para === 0)) await new Promise<void>((r) => late.push(r));
    return got;
  });
  find.setInput('"별말"');
  await vi.waitFor(() => expect(find.result?.total).toBe(2));

  const top = () => document.querySelector<HTMLElement>('.scroller')!.scrollTop;
  const first = view.revealMatch(0);
  await view.revealMatch(1);
  const there = top();
  expect(there).toBeGreaterThan(900);
  late.forEach((f) => f());
  await first;
  await turn();
  expect(top()).toBe(there);
});
