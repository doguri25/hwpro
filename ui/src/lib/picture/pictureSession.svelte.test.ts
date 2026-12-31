import { describe, expect, test } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from '../edit/editor.svelte';
import type { EditCmd, PicItem, PicRef, Placement } from '../protocol';
import { PictureSession } from './pictureSession.svelte';

const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));

/** 가짜 백엔드가 받는 가장 작은 PNG(머리만, 픽셀 크기 w×h). */
function png(w: number, h: number): Uint8Array {
  const b = new Uint8Array(33);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  const v = new DataView(b.buffer);
  v.setUint32(16, w);
  v.setUint32(20, h);
  return b;
}

const pos = (para: number, offset: number) => ({ section: 0, para, offset, cell: [] });

async function setup(placement: Placement = 'wrap', lock: number[] = []) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['첫째 문단 글', '둘째 문단 글', '셋째']);
  const docId = id.docId;
  const info = await fake.picPut(docId, png(160, 120));
  const ed = new EditorSession(fake, docId, () => {});
  const r = await ed.applyBatch([
    { kind: 'InsertPicture', at: pos(1, 2), name: info.name, width: null, height: null, placement },
  ]);
  for (const p of lock) fake.lockParagraph(docId, p);
  const s = new PictureSession(fake, docId);
  s.want([0], ed.revision);
  await wait();
  return { fake, docId, ed, s, ref: r!.picture!, info };
}

const editCmds = (fake: FakeBackend): EditCmd[][] =>
  fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
const pictureCalls = (fake: FakeBackend) => fake.calls.filter((c) => c.name === 'doc_pictures').length;

function item(over: Partial<PicItem>): PicItem {
  return {
    at: { section: 0, para: 0, cell: [], control: 0 }, anchor: pos(0, 0), page: 0,
    x: 0, y: 0, width: 100, height: 100, placement: 'wrap', z: 1, natural: null, locked: false, over: [], ...over,
  };
}

describe('PictureSession', () => {
  test('want asks visible pages ±1 once per revision', async () => {
    const { fake, s, ed } = await setup();
    const asked = fake.calls.filter((c) => c.name === 'doc_pictures').map((c) => (c.args as { pages: number[] }).pages);
    expect(asked).toEqual([[0, 1]]);
    expect(s.items.get(0)).toHaveLength(1);
    s.want([0], ed.revision);
    await wait();
    expect(pictureCalls(fake)).toBe(1);
    s.want([0], ed.revision + 1);
    await wait();
    expect(pictureCalls(fake)).toBe(2);
  });

  test('pick prefers higher z then later item', () => {
    const s = new PictureSession(new FakeBackend(), 'd1');
    const a = item({ at: { section: 0, para: 0, cell: [], control: 0 }, z: 2 });
    const b = item({ at: { section: 0, para: 0, cell: [], control: 1 }, z: 1, x: 50 });
    const c = item({ at: { section: 0, para: 1, cell: [], control: 0 }, z: 1, x: 50 });
    s.items = new Map([[0, [a, b, c]]]);
    expect(s.pick(0, 60, 10)).toBe(a); // z 큰 것
    expect(s.pick(0, 120, 10)).toBe(c); // z가 같으면 뒤 것
    expect(s.pick(0, 300, 300)).toBeNull();
    expect(s.pick(1, 60, 10)).toBeNull();
    // 위에 놓인 글상자 안은 그 그림이 아니다. 그 점에서 글상자보다 위에 있는 그림은 그대로 고른다.
    const under = item({ x: 0, width: 200, z: 1, over: [[50, 0, 60, 50]] });
    const above = item({ at: { section: 0, para: 1, cell: [], control: 0 }, x: 90, width: 100, z: 5 });
    s.items = new Map([[0, [under, above]]]);
    expect([40, 60, 100].map((x) => s.pick(0, x, 10))).toEqual([under, null, above]);
    expect(s.pick(0, 60, 80)).toBe(under);
  });

  test('reselects same PicRef after refresh, clears when gone', async () => {
    const { fake, docId, ed, s, ref } = await setup('wrap');
    s.select(ref);
    expect(s.selected?.at).toEqual(ref);
    const before = s.selected!;
    // 다른 길(가짜에 바로)로 옮긴 뒤 목록이 다시 오면 같은 PicRef의 새 항목을 잡는다.
    await fake.docEdit(docId, [{ kind: 'SetPicture', target: ref, width: null, height: null, natural: false, dx: 750, dy: 0, placement: null }]);
    s.want([0], ed.revision + 1);
    await wait();
    expect(s.selected?.at).toEqual(ref);
    expect(s.selected!.x).toBeCloseTo(before.x + 10);
    await fake.docEdit(docId, [{ kind: 'DeletePicture', target: ref }]);
    s.want([0], ed.revision + 2);
    await wait();
    expect(s.selected).toBeNull();
  });

  test('select before the list arrives waits for it', async () => {
    const { fake, docId, ed, info } = await setup('wrap');
    const s = new PictureSession(fake, docId);
    const r = await ed.applyBatch([
      { kind: 'InsertPicture', at: pos(0, 0), name: info.name, width: null, height: null, placement: 'front' },
    ]);
    s.select(r!.picture);
    expect(s.selected).toBeNull();
    s.want([0], ed.revision);
    await wait();
    expect(s.selected?.at).toEqual(r!.picture);
    expect(s.selected?.placement).toBe('front');
  });

  test('drag commits one SetPicture when nothing moved meanwhile', async () => {
    const { fake, ed, s, ref } = await setup('wrap');
    s.select(ref);
    const start = s.selected!;
    s.beginDrag('move', start.x + 5, start.y + 5, ed.revision, { width: 794, height: 1123 });
    s.dragTo(start.x + 15, start.y + 25);
    expect(s.drag?.rect).toEqual({ left: start.x + 10, top: start.y + 20, width: start.width, height: start.height });
    await s.endDrag(ed);
    expect(s.drag).toBeNull();
    expect(editCmds(fake).at(-1)).toEqual([
      { kind: 'SetPicture', target: ref, width: null, height: null, natural: false, dx: 750, dy: 1500, placement: null },
    ]);
    await wait();
    expect(s.selected?.at).toEqual(ref);
    expect(s.selected!.x).toBeCloseTo(start.x + 10);
    expect(s.selected!.y).toBeCloseTo(start.y + 20);
  });

  test('drag commit is dropped when revision moved', async () => {
    const { fake, ed, s, ref } = await setup('wrap');
    s.select(ref);
    const start = s.selected!;
    s.beginDrag('se', start.x + start.width, start.y + start.height, ed.revision, { width: 794, height: 1123 });
    s.dragTo(9000, start.y + start.height);
    expect(s.drag!.rect.left + s.drag!.rect.width).toBeCloseTo(794);
    s.dragTo(start.x + start.width + 40, start.y + start.height + 30);
    // 끄는 동안 다른 고침이 들어가 수정 번호가 바뀐다.
    await ed.applyBatch([{ kind: 'InsertText', at: pos(2, 0), text: '가' }]);
    const edits = editCmds(fake).length;
    const asked = pictureCalls(fake);
    await s.endDrag(ed);
    expect(s.drag).toBeNull();
    expect(editCmds(fake)).toHaveLength(edits);
    await wait();
    expect(pictureCalls(fake)).toBeGreaterThan(asked);
  });

  test('drag commit is dropped while the editor is busy', async () => {
    const { fake, ed, s, ref } = await setup('wrap');
    s.select(ref);
    const start = s.selected!;
    s.beginDrag('move', start.x, start.y, ed.revision, { width: 794, height: 1123 });
    s.dragTo(start.x + 10, start.y);
    fake.setLatency(20);
    const pending = ed.applyBatch([{ kind: 'InsertText', at: pos(2, 0), text: '가' }]);
    expect(ed.quiet).toBe(false);
    await s.endDrag(ed);
    await pending;
    fake.setLatency(0);
    expect(editCmds(fake).flat().some((c) => c.kind === 'SetPicture')).toBe(false);
  });

  // 놓자마자 다시 끌면 앞의 고침이 아직 오가는 중이다. 둘째 끌기는 앞의 것이 놓인 모양에서 이어진다.
  for (const when of ['둘째를 놓을 때도 가는 중', '둘째를 끄는 동안 끝남'] as const) {
    test(`a second drag right after the first is kept: ${when}`, async () => {
      const { fake, ed, s, ref } = await setup('wrap');
      s.select(ref);
      const start = s.selected!;
      const pull = (dx: number) => {
        const it = s.selected!;
        s.beginDrag('e', it.x + it.width, it.y, ed.revision, { width: 794, height: 1123 });
        s.dragTo(it.x + it.width + dx, it.y);
      };
      fake.setLatency(20);
      pull(40);
      const first = s.endDrag(ed);
      expect(ed.quiet).toBe(false);
      pull(-10);
      expect(s.drag!.rect.width).toBeCloseTo(start.width + 30);
      if (when === '둘째를 끄는 동안 끝남') await first;
      const second = s.endDrag(ed);
      // 기다리는 동안 테는 놓은 자리에 있다.
      expect(s.drag?.rect.width ?? s.selected!.width).toBeCloseTo(start.width + 30);
      await Promise.all([first, second]);
      fake.setLatency(0);
      await wait(60);
      expect(s.drag).toBeNull();
      expect(editCmds(fake).flat().filter((c) => c.kind === 'SetPicture')).toHaveLength(2);
      expect(s.selected!.width).toBeCloseTo(start.width + 30, 0);
    });
  }

  // 셋째는 둘째가 아직 기다리는 동안 끈다. 저마다 앞의 것이 놓인 모양에서 이어진다.
  for (const kind of ['e', 'move'] as const) {
    test(`every drag in a quick row is kept: ${kind}`, async () => {
      const { fake, ed, s, ref } = await setup('wrap');
      s.select(ref);
      const start = s.selected!;
      const seen = (r: { left: number; width: number }) => (kind === 'e' ? r.width - start.width : r.left - start.x);
      fake.setLatency(20);
      const done: Promise<boolean>[] = [];
      for (const [i, dx] of [40, -10, 25, 5].entries()) {
        s.beginDrag(kind, 0, 0, ed.revision, { width: 794, height: 1123 });
        s.dragTo(dx, 0);
        expect(seen(s.drag!.rect)).toBeCloseTo([40, 30, 55, 60][i]);
        done.push(s.endDrag(ed));
        await wait(i * 7);
      }
      expect(await Promise.all(done)).toEqual([true, true, true, true]);
      fake.setLatency(0);
      await wait(60);
      expect(s.drag).toBeNull();
      expect(editCmds(fake).flat().filter((c) => c.kind === 'SetPicture')).toHaveLength(4);
      expect(kind === 'e' ? s.selected!.width - start.width : s.selected!.x - start.x).toBeCloseTo(60, 0);
    });
  }

  test('a second drag is dropped when something else was edited after the first', async () => {
    const { fake, ed, s, ref } = await setup('wrap');
    s.select(ref);
    const start = s.selected!;
    fake.setLatency(20);
    s.beginDrag('e', 0, 0, ed.revision, { width: 794, height: 1123 });
    s.dragTo(40, 0);
    const first = s.endDrag(ed);
    s.beginDrag('e', 0, 0, ed.revision, { width: 794, height: 1123 });
    s.dragTo(-10, 0);
    const typed = ed.applyBatch([{ kind: 'InsertText', at: pos(1, 0), text: '가' }]);
    const second = s.endDrag(ed);
    await Promise.all([first, typed]);
    expect([await first, await second]).toEqual([true, false]);
    fake.setLatency(0);
    await wait(60);
    expect(s.drag).toBeNull();
    expect(editCmds(fake).flat().filter((c) => c.kind === 'SetPicture')).toHaveLength(1);
    expect(s.selected!.width).toBeCloseTo(start.width + 40, 0);
  });

  test('inline picture body does not move; locked picture does not drag', async () => {
    const { ed, s, ref } = await setup('inline');
    s.select(ref);
    const it = s.selected!;
    s.beginDrag('move', it.x + 1, it.y + 1, ed.revision);
    expect(s.drag).toBeNull();
    s.beginDrag('nw', it.x, it.y, ed.revision);
    s.dragTo(it.x - 16, it.y - 12);
    expect(s.drag?.rect.left).toBe(it.x);
    expect(s.drag?.rect.top).toBe(it.y);
    s.cancelDrag();

    const locked = await setup('wrap', [1]);
    locked.s.select(locked.ref);
    expect(locked.s.selected?.locked).toBe(true);
    locked.s.beginDrag('se', 0, 0, locked.ed.revision);
    expect(locked.s.drag).toBeNull();
  });

  test('remove, setPlacement and natural send one command each', async () => {
    const { fake, ed, s, ref } = await setup('wrap');
    s.select(ref);
    await s.setPlacement(ed, 'front');
    expect(editCmds(fake).at(-1)).toEqual([
      { kind: 'SetPicture', target: ref, width: null, height: null, natural: false, dx: 0, dy: 0, placement: 'front' },
    ]);
    await wait();
    expect(s.selected?.placement).toBe('front');
    await s.natural(ed);
    expect(editCmds(fake).at(-1)).toEqual([
      { kind: 'SetPicture', target: ref, width: null, height: null, natural: true, dx: 0, dy: 0, placement: null },
    ]);
    await s.remove(ed);
    expect(editCmds(fake).at(-1)).toEqual([{ kind: 'DeletePicture', target: ref }]);
    await wait();
    expect(s.selected).toBeNull();
    expect(s.items.get(0)).toEqual([]);
  });

  test('a rejected command keeps the document and re-asks the list', async () => {
    const { fake, ed, s, ref } = await setup('wrap');
    s.select(ref);
    fake.failNextPicture('PART_LOCKED');
    const asked = pictureCalls(fake);
    await s.remove(ed);
    await wait();
    expect(pictureCalls(fake)).toBeGreaterThan(asked);
    expect(s.selected?.at).toEqual(ref as PicRef);
  });
});
