import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from '../edit/editor.svelte';
import type { PagePlace } from '../edit/geometry';
import type { EditCmd, Placement } from '../protocol';
import PictureOverlay from './PictureOverlay.svelte';
import { OVERLAY_TEXT } from './handles';
import { PictureSession } from './pictureSession.svelte';

const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));
const places: PagePlace[] = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

function png(w: number, h: number): Uint8Array {
  const b = new Uint8Array(33);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  const v = new DataView(b.buffer);
  v.setUint32(16, w);
  v.setUint32(20, h);
  return b;
}

async function setup(placement: Placement, lock: number[] = []) {
  const fake = new FakeBackend({ clock: () => 0 });
  const docId = fake.addEditable('a.hwp', ['첫째', '둘째 문단']).docId;
  const info = await fake.picPut(docId, png(160, 120));
  const ed = new EditorSession(fake, docId, () => {});
  const r = await ed.applyBatch([
    { kind: 'InsertPicture', at: { section: 0, para: 1, offset: 1, cell: [] }, name: info.name, width: null, height: null, placement },
  ]);
  for (const p of lock) fake.lockParagraph(docId, p);
  const s = new PictureSession(fake, docId);
  s.want([0], ed.revision);
  await wait();
  s.select(r!.picture);
  const parent = document.createElement('div');
  let parentDown = 0;
  parent.addEventListener('pointerdown', () => parentDown++);
  document.body.append(parent);
  const lost = vi.fn();
  const comp = mount(PictureOverlay, { target: parent, props: { places, session: s, editor: ed, onlost: lost } });
  flushSync();
  cleanup.push(() => void unmount(comp));
  return { fake, ed, s, parent, lost, parentDown: () => parentDown };
}

function pointer(target: EventTarget, type: string, x: number, y: number) {
  target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0 }));
}

describe('PictureOverlay', () => {
  test('selected picture shows frame and eight labelled handles', async () => {
    const { parent, s } = await setup('wrap');
    const frame = parent.querySelector<HTMLElement>('[data-testid="pic-frame"]')!;
    expect(frame).not.toBeNull();
    expect(frame.dataset.locked).toBeUndefined();
    const it = s.selected!;
    expect(parseFloat(frame.style.left)).toBeCloseTo(it.x);
    expect(parseFloat(frame.style.width)).toBeCloseTo(it.width);
    const handles = [...parent.querySelectorAll<HTMLElement>('[role="button"]')];
    expect(handles).toHaveLength(8);
    expect(handles.map((h) => h.getAttribute('aria-label'))).toEqual(Object.values(OVERLAY_TEXT.handles));
  });

  test('locked picture shows lock and no handles', async () => {
    const { parent } = await setup('wrap', [1]);
    const frame = parent.querySelector<HTMLElement>('[data-testid="pic-frame"]')!;
    expect(frame.dataset.locked).toBe('true');
    expect(parent.querySelectorAll('[role="button"]')).toHaveLength(0);
    expect(parent.querySelector('svg[aria-label]')?.getAttribute('aria-label')).toBe(OVERLAY_TEXT.locked);
  });

  test('labels come from props', async () => {
    const fake = new FakeBackend();
    const s = new PictureSession(fake, 'd1');
    s.items = new Map([[0, [{
      at: { section: 0, para: 0, cell: [], control: 0 }, anchor: { section: 0, para: 0, offset: 0, cell: [] },
      page: 0, x: 10, y: 10, width: 50, height: 50, placement: 'wrap', z: 1, natural: null, locked: false, over: [],
    }]]]);
    s.select({ section: 0, para: 0, cell: [], control: 0 });
    const labels = { handles: { ...OVERLAY_TEXT.handles, se: 'X' }, locked: 'L' };
    const target = document.createElement('div');
    document.body.append(target);
    const comp = mount(PictureOverlay, { target, props: { places, session: s, editor: null, labels } });
    flushSync();
    cleanup.push(() => void unmount(comp));
    expect(target.querySelector('[aria-label="X"]')).not.toBeNull();
  });

  test('handle drag previews and commits on release; pointerdown stays in the overlay', async () => {
    const { parent, s, fake, parentDown } = await setup('wrap');
    const it = s.selected!;
    const se = parent.querySelector<HTMLElement>(`[aria-label="${OVERLAY_TEXT.handles.se}"]`)!;
    pointer(se, 'pointerdown', it.x + it.width, it.y + it.height);
    expect(parentDown()).toBe(0);
    pointer(window, 'pointermove', it.x + it.width + 40, it.y + it.height + 30);
    flushSync();
    const preview = parent.querySelector<HTMLElement>('[data-testid="pic-preview"]')!;
    expect(preview).not.toBeNull();
    expect(parseFloat(preview.style.width)).toBeCloseTo(200);
    pointer(window, 'pointerup', it.x + it.width + 40, it.y + it.height + 30);
    await wait();
    flushSync();
    expect(parent.querySelector('[data-testid="pic-preview"]')).toBeNull();
    const sent = fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds).at(-1);
    expect(sent).toEqual([
      { kind: 'SetPicture', target: it.at, width: 15000, height: 11250, natural: false, dx: 0, dy: 0, placement: null },
    ]);
  });

  test('a drag that a change in the text overtook is told, not silently undone', async () => {
    const { parent, s, fake, ed, lost } = await setup('wrap');
    const it = s.selected!;
    const se = parent.querySelector<HTMLElement>(`[aria-label="${OVERLAY_TEXT.handles.se}"]`)!;
    pointer(se, 'pointerdown', it.x + it.width, it.y + it.height);
    pointer(window, 'pointermove', it.x + it.width + 40, it.y + it.height + 30);
    await ed.applyBatch([{ kind: 'InsertText', at: { section: 0, para: 0, offset: 0, cell: [] }, text: '가' }]);
    const before = fake.calls.filter((c) => c.name === 'doc_edit').length;
    pointer(window, 'pointerup', it.x + it.width + 40, it.y + it.height + 30);
    await wait();
    expect(fake.calls.filter((c) => c.name === 'doc_edit')).toHaveLength(before);
    expect(lost).toHaveBeenCalledTimes(1);
  });

  test('body drag moves a floating picture', async () => {
    const { parent, s, fake } = await setup('front');
    const it = s.selected!;
    const frame = parent.querySelector<HTMLElement>('[data-testid="pic-frame"]')!;
    pointer(frame, 'pointerdown', it.x + 20, it.y + 20);
    pointer(window, 'pointermove', it.x + 30, it.y + 10);
    pointer(window, 'pointerup', it.x + 30, it.y + 10);
    await wait();
    const sent = fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds).at(-1);
    expect(sent).toEqual([
      { kind: 'SetPicture', target: it.at, width: null, height: null, natural: false, dx: 750, dy: -750, placement: null },
    ]);
  });
});
