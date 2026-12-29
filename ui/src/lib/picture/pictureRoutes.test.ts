import { describe, expect, test, vi } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from '../edit/editor.svelte';
import { NOT_EDITABLE_TEXT, type DocStatus, type NotEditableReason, type TextPos } from '../protocol';
import { PictureSession } from './pictureSession.svelte';
import { NO_DOC_TEXT, PICTURE_AWAY_TEXT, PICTURE_FORMAT_TEXT, PICTURE_GRID_TEXT, unknownCommandText } from './pictureText';
import { NOTE_TEXT, ZONE_TEXT } from '../edit/zoneText';
import type { AppPictures } from './files';
import { barCommand, insertAndSelect, pictureGate, picturesDropped } from './pictureRoutes';

const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));

function png(w: number, h: number, salt = 0): Uint8Array {
  const b = new Uint8Array(33 + salt);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  const v = new DataView(b.buffer);
  v.setUint32(16, w);
  v.setUint32(20, h);
  return b;
}

const ready = (editable: boolean, reason: NotEditableReason | null = null): DocStatus => ({
  state: 'ready', pageCount: 1, revision: 0, editable: { editable, reason }, save: { state: 'saved' }, originalKept: false, historyCount: 0, historyFailed: false, aiOffLost: false,
});

function view() {
  return { dropAt: vi.fn(async () => {}), insertAtCaret: vi.fn(async () => {}) };
}

describe('pictureGate', () => {
  test('no doc, view-only, editable', () => {
    expect(pictureGate(null)).toEqual({ notice: NO_DOC_TEXT });
    expect(pictureGate({ docId: 'd', status: { state: 'failed', error: { code: 'ENGINE_GONE', message: 'x' } } })).toEqual({ notice: NO_DOC_TEXT });
    expect(pictureGate({ docId: 'd', status: ready(false, 'DISTRIBUTION') })).toEqual({ notice: NOT_EDITABLE_TEXT.DISTRIBUTION });
    expect(pictureGate({ docId: 'd', status: ready(false) })).toEqual({ notice: '이 문서는 보기만 됩니다.' });
    expect(pictureGate({ docId: 'd', status: ready(true) })).toEqual({ docId: 'd' });
    expect(pictureGate({ docId: 'd', status: ready(true), format: 'md' })).toEqual({ docId: 'd' });
    expect(pictureGate({ docId: 'd', status: ready(true), format: 'odt' })).toEqual({ notice: 'ODT 문서에는 아직 그림을 넣을 수 없습니다.' });
  });
});

describe('picturesDropped', () => {
  test('pictures dropped without doc shows notice', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const said: string[] = [];
    const v = view();
    await picturesDropped({ dropId: 3, x: 10, y: 20, count: 1 }, null, fake, v, (m) => said.push(m));
    expect(said).toEqual([NO_DOC_TEXT]);
    expect(fake.calls.some((c) => c.name === 'pictures_from_drop')).toBe(false);
    expect(v.dropAt).not.toHaveBeenCalled();
  });

  test('view-only doc: drop shows not-editable notice and no upload', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const said: string[] = [];
    const v = view();
    await picturesDropped({ dropId: 3, x: 10, y: 20, count: 2 }, { docId: 'd', status: ready(false, 'DISTRIBUTION') }, fake, v, (m) => said.push(m));
    expect(said).toEqual([NOT_EDITABLE_TEXT.DISTRIBUTION]);
    expect(fake.calls.some((c) => c.name === 'pictures_from_drop' || c.name === 'pic_put')).toBe(false);
    expect(v.dropAt).not.toHaveBeenCalled();
  });

  test('문서와 함께 놓았으면 못 넣는 까닭에 놓은 문서의 이름을 붙인다(새 문서가 앞에 온다)', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const said: string[] = [];
    const drop = { dropId: 3, x: 10, y: 20, count: 1, docs: 1 };
    await picturesDropped(drop, { docId: 'd', name: '공문.hwp', status: ready(false, 'DISTRIBUTION') }, fake, view(), (m) => said.push(m));
    const v = { ...view(), refuses: () => PICTURE_GRID_TEXT };
    await picturesDropped(drop, { docId: 'd', name: '공문.hwp', status: ready(true) }, fake, v, (m) => said.push(m));
    await picturesDropped({ ...drop, docs: 0 }, { docId: 'd', name: '공문.hwp', status: ready(true) }, fake, v, (m) => said.push(m));
    expect(said).toEqual([
      `공문.hwp: ${NOT_EDITABLE_TEXT.DISTRIBUTION} 사진은 넣지 않았습니다.`,
      `공문.hwp: ${PICTURE_GRID_TEXT} 사진은 넣지 않았습니다.`,
      PICTURE_GRID_TEXT,
    ]);
    expect(v.dropAt).not.toHaveBeenCalled();
    expect(fake.calls.some((c) => c.name === 'pictures_from_drop')).toBe(false);
  });

  test('editable doc: takes the drop once and hands it to the view at the drop point', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    fake.pickedFiles = [{ name: 'a.png', bytes: png(1, 1) }];
    const v = view();
    await picturesDropped({ dropId: 7, x: 10, y: 20, count: 1 }, { docId: 'd', status: ready(true) }, fake, v, () => {});
    expect(fake.calls.filter((c) => c.name === 'pictures_from_drop')).toEqual([{ name: 'pictures_from_drop', args: { dropId: 7 } }]);
    expect(v.dropAt).toHaveBeenCalledWith(10, 20, { files: expect.any(Promise), done: expect.any(Function) });
    const src = (v.dropAt.mock.calls as unknown as [number, number, AppPictures][])[0][2];
    expect(await src.files).toEqual([expect.objectContaining({ name: 'a.png', size: 33 })]);
    expect(fake.calls.some((c) => c.name === 'pictures_done')).toBe(false);
    src.done();
    await wait();
    expect(fake.calls.filter((c) => c.name === 'pictures_done')).toHaveLength(1);
  });
});

describe('barCommand', () => {
  test('/그림 in browser opens hidden file input; unknown command shows notice', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const said: string[] = [];
    const pickFiles = vi.fn();
    const v = view();
    const tab = { docId: 'd', status: ready(true) };
    const deps = { inApp: false, backend: fake, view: v, pickFiles, say: (m: string) => said.push(m) };
    expect(await barCommand('그림', tab, deps)).toBe(true);
    expect(pickFiles).toHaveBeenCalledTimes(1);
    expect(fake.calls.some((c) => c.name === 'picture_dialog')).toBe(false);
    expect(await barCommand('표', tab, deps)).toBe(false);
    expect(said).toEqual([unknownCommandText('표')]);
  });

  test.each([['header', ZONE_TEXT.picture], ['footnote', NOTE_TEXT.picture]] as const)('%s에 들어가 있으면 고르기 전에 까닭을 말한다', async (zone, why) => {
    for (const inApp of [true, false]) {
      const fake = new FakeBackend({ clock: () => 0 });
      const said: string[] = [];
      const pickFiles = vi.fn();
      const v = { ...view(), inZone: () => zone };
      expect(await barCommand('그림', { docId: 'd', status: ready(true) }, { inApp, backend: fake, view: v, pickFiles, say: (m) => said.push(m) })).toBe(false);
      expect(said).toEqual([why]);
      expect(pickFiles).not.toHaveBeenCalled();
      expect(fake.calls).toEqual([]);
      expect(v.insertAtCaret).not.toHaveBeenCalled();
    }
  });

  test('/새문서·/열기는 문서 상태와 상관없이 실행하고 막대를 비우게 한다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const newDoc = vi.fn(async () => {});
    const open = vi.fn(async () => {});
    const said: string[] = [];
    const deps = { inApp: true, backend: fake, view: view(), pickFiles: vi.fn(), say: (m: string) => said.push(m), newDoc, open };
    // 보기 전용 문서에서도 낼 수 있다.
    const locked = { docId: 'd', status: ready(false, 'DISTRIBUTION') };
    expect(await barCommand('새문서', locked, deps)).toBe(true);
    expect(await barCommand('/새문서 hwp', locked, deps)).toBe(true);
    expect(newDoc.mock.calls).toEqual([['hwpx'], ['hwp']]);
    expect(await barCommand('열기', locked, deps)).toBe(true);
    expect(open).toHaveBeenCalledTimes(1);
    // 알 수 없는 인자는 실행하지 않고 알린다.
    expect(await barCommand('새문서 pdf', locked, deps)).toBe(false);
    expect(await barCommand('열기 무엇', locked, deps)).toBe(false);
    expect(newDoc).toHaveBeenCalledTimes(2);
    expect(open).toHaveBeenCalledTimes(1);
    expect(said).toEqual([unknownCommandText('새문서 pdf'), unknownCommandText('열기 무엇')]);
  });

  test('/그림 in app asks the picture dialog and inserts at caret', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const v = view();
    const pickFiles = vi.fn();
    const run = () => barCommand('그림', { docId: 'd', status: ready(true) }, { inApp: true, backend: fake, view: v, pickFiles, say: () => {} });
    await run();
    expect(fake.calls.filter((c) => c.name === 'picture_dialog')).toHaveLength(1);
    expect(v.insertAtCaret).not.toHaveBeenCalled(); // 취소
    fake.pickedFiles = [{ name: 'a.png', bytes: png(1, 1) }];
    await run();
    expect(v.insertAtCaret).toHaveBeenCalledWith({ files: [expect.objectContaining({ name: 'a.png' })], done: expect.any(Function) }, null);
    expect(pickFiles).not.toHaveBeenCalled();
  });

  test('고르는 동안 다른 문서로 갔으면 돌아온 보기의 고르기 전 자리에 넣고, 돌아오지 않았으면 까닭을 알린다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    fake.pickedFiles = [{ name: 'a.png', bytes: png(1, 1) }];
    const said: string[] = [];
    const held = { pos: { section: 0, para: 1, offset: 2, cell: [] }, revision: 3, load: 0 };
    const was = { ...view(), gone: () => true, holdCaret: () => held };
    const back = { ...view(), gone: () => false };
    const run = (viewOf: (id: string) => typeof back | null) =>
      barCommand('그림', { docId: 'd', status: ready(true) }, { inApp: true, backend: fake, view: was, viewOf, pickFiles: () => {}, say: (m) => said.push(m) });
    await run((id) => (id === 'd' ? back : null));
    expect(back.insertAtCaret).toHaveBeenCalledTimes(1);
    expect(back.insertAtCaret).toHaveBeenCalledWith(expect.anything(), held);
    expect([said, fake.calls.filter((c) => c.name === 'pictures_done').length]).toEqual([[], 0]);
    await run(() => null);
    expect(was.insertAtCaret).not.toHaveBeenCalled();
    expect(back.insertAtCaret).toHaveBeenCalledTimes(1);
    expect(said).toEqual([PICTURE_AWAY_TEXT]);
    expect(fake.calls.filter((c) => c.name === 'pictures_done')).toHaveLength(1);
  });

  test('/그림 without doc or on view-only doc only notices', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const said: string[] = [];
    const pickFiles = vi.fn();
    const deps = { inApp: false, backend: fake, view: view(), pickFiles, say: (m: string) => said.push(m) };
    await barCommand('그림', null, deps);
    await barCommand('그림', { docId: 'd', status: ready(false, 'DISTRIBUTION') }, deps);
    expect(said).toEqual([NO_DOC_TEXT, NOT_EDITABLE_TEXT.DISTRIBUTION]);
    expect(pickFiles).not.toHaveBeenCalled();
  });
});

describe('barCommand format (M3d)', () => {
  test('/굵게 goes to the format runner, never to the picture path', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const said: string[] = [];
    const pickFiles = vi.fn();
    const v = view();
    const ran: [string, string][] = [];
    const format = vi.fn(async (name: string, arg: string) => {
      ran.push([name, arg]);
      return name === '굵게';
    });
    const deps = { inApp: true, backend: fake, view: v, pickFiles, say: (m: string) => said.push(m), format };
    const tab = { docId: 'd', status: ready(true) };
    expect(await barCommand('굵게', tab, deps)).toBe(true);
    expect(await barCommand('/글꼴 맑은 고딕', tab, deps)).toBe(false);
    expect(ran).toEqual([['굵게', ''], ['글꼴', '맑은 고딕']]);
    expect(pickFiles).not.toHaveBeenCalled();
    expect(v.insertAtCaret).not.toHaveBeenCalled();
    expect(fake.calls.some((c) => c.name === 'picture_dialog')).toBe(false);
    // 모양 실행기가 없으면 아무 일도 하지 않는다(그림 창을 열지 않는다)
    expect(await barCommand('굵게', tab, { ...deps, format: undefined })).toBe(false);
    expect(pickFiles).not.toHaveBeenCalled();
    expect(said).toEqual([]);
  });
});

describe('insertAndSelect', () => {
  const at: TextPos = { section: 0, para: 0, offset: 1, cell: [] };

  test('inserts files at the point and selects the last one', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['가나다']).docId;
    const ed = new EditorSession(fake, id, () => {});
    const s = new PictureSession(fake, id);
    const files = [new File([png(10, 10) as BlobPart], 'a.png'), new File([png(20, 10, 1) as BlobPart], 'b.png')];
    expect(await insertAndSelect(fake, ed, s, id, at, files)).toBeNull();
    s.want([0], ed.revision);
    await wait();
    expect(s.selected?.at).toEqual({ section: 0, para: 0, cell: [], control: 1 });
  });

  test('put result failures become the notice', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['가나다']).docId;
    const ed = new EditorSession(fake, id, () => {});
    const items = [{ name: 'a.png', read: async () => new Blob([png(10, 10) as BlobPart]) }];
    const msg = await insertAndSelect(fake, ed, null, id, at, { items, failed: [{ name: 'x.svg', message: PICTURE_FORMAT_TEXT }] });
    expect(msg).toBe(`그림 1개를 넣었습니다. 1개는 넣지 못했습니다. x.svg: ${PICTURE_FORMAT_TEXT}`);
  });
});
