// 그림 고르기 창을 띄운 채 다른 탭에 다녀온 때: 돌아온 보기의 커서는 문서 처음이다. 고르기 전에 적어 둔 자리에 넣거나, 그 사이 문서가
// 바뀌었으면 넣지 않고 까닭을 말한다. 진짜 쪽 보기와 막대 명령을 이어 본다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { DocTab } from '../docs/docs.svelte';
import { barCommand } from '../picture/pictureRoutes';
import { PICTURE_LOST_TEXT } from '../picture/pictureText';
import DocView from './DocView.svelte';

beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class {
    observe() {}
    unobserve() {}
    disconnect() {}
  });
});
afterEach(() => {
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

function png(): Uint8Array {
  const b = new Uint8Array(33);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 9, 0, 0, 0, 9]);
  return b;
}

/** 두 문단 문서의 문단 1, 글자 2에 커서를 두고 `/그림`을 친다. 창이 떠 있는 동안 `meanwhile`을 한다. */
async function pick(meanwhile: (go: { away(): Promise<void>; back(): Promise<void>; reopen(): Promise<void>; type(text: string): Promise<void> }) => Promise<void>) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  const pages = (await fake.docPages(id)).pages;
  const notes: string[] = [];
  let view: ReturnType<typeof show> | null = null;
  let revision = 0;
  function show(tab: DocTab) {
    const props = { backend: fake, tab, revision: () => revision, onEdited: (r: number) => (revision = r), onnotice: (m: string) => notes.push(m) };
    const v = mount(DocView, { target: document.body, props });
    flushSync();
    return v;
  }
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await view?.editSession()?.idle();
      await new Promise((r) => setTimeout(r, 0));
      flushSync();
    }
  };
  const open = async (load = 0) => {
    const { status } = await fake.docStatus(id);
    view = show({ docId: id, name: 'a.hwp', format: 'hwp', status, newDoc: null, pages, livePageCount: null, load, view: { zoom: 1, scrollTop: 0, page: 0, bar: '' } });
    await settle();
    return view;
  };
  const was = await open();
  for (const motion of ['docEnd', 'left'] as const) was.editSession()!.dispatch({ kind: 'move', motion, extend: false });
  await settle();
  expect(was.editSession()!.caret?.pos).toEqual({ section: 0, para: 1, offset: 2, cell: [] });

  fake.pickedFiles = [{ name: 'a.png', bytes: png() }];
  const dialog = fake.pictureDialog.bind(fake);
  fake.pictureDialog = async (docId) => {
    await meanwhile({
      away: async () => {
        await unmount(view!);
        view = null;
      },
      back: async () => void (await open()),
      // 바깥에서 바뀐 것을 다시 불러왔다: 수정 번호는 도로 0이다.
      reopen: async () => void (await open(1)),
      type: async (text) => {
        view!.editSession()!.dispatch({ kind: 'type', text });
        await settle();
      },
    });
    return dialog(docId);
  };
  const { status } = await fake.docStatus(id);
  await barCommand('그림', { docId: id, status }, { inApp: true, backend: fake, view: was, viewOf: () => view, pickFiles: () => {}, say: (m) => notes.push(m) });
  await settle();
  const sent = fake.calls.flatMap((c) => (c.name === 'doc_edit' ? (c.args as { cmds: { kind: string; at?: unknown }[] }).cmds : []));
  const done = fake.calls.filter((c) => c.name === 'pictures_done').length;
  if (view) await unmount(view);
  return { put: sent.filter((c) => c.kind === 'InsertPicture').map((c) => c.at), notes, done };
}

const SPOT = { section: 0, para: 1, offset: 2, cell: [] };

test('다른 탭에 다녀와도 고르기 전의 자리에 넣는다', async () => {
  expect(await pick(async () => {})).toEqual({ put: [SPOT], notes: [], done: 1 });
  const r = await pick(async ({ away, back }) => {
    await away();
    await back();
  });
  expect(r).toEqual({ put: [SPOT], notes: [], done: 1 });
});

test('다녀온 뒤 문서를 고쳤으면 넣지 않고 까닭을 말한다', async () => {
  const r = await pick(async ({ away, back, type }) => {
    await away();
    await back();
    await type('새 글');
  });
  expect(r).toEqual({ put: [], notes: [PICTURE_LOST_TEXT], done: 1 });
});

test('자리를 뜨지 않았으면 고친 뒤에도 지금 커서 자리에 넣는다', async () => {
  const r = await pick(({ type }) => type('새'));
  expect(r).toEqual({ put: [{ ...SPOT, offset: 3 }], notes: [], done: 1 });
});

test('고르는 동안 고치지 않은 문서를 다시 불러왔으면 넣지 않고 까닭을 말한다', async () => {
  const r = await pick(async ({ away, reopen }) => {
    await away();
    await reopen();
  });
  expect(r).toEqual({ put: [], notes: [PICTURE_LOST_TEXT], done: 1 });
});
