// 그림 자르기와 돌리기의 화면: 도구, 테의 손잡이 끌기, 글쇠, 막대 명령.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import type { DocTab } from '../docs/docs.svelte';
import { EditorSession } from '../edit/editor.svelte';
import { FormatSession } from '../format/formatSession.svelte';
import { SHAPE_TEXT, TOOL_ITEM_TEXT } from '../picture/pictureText';
import { CAPTION_TEXT } from '../caption/caption';
import { TOC_TEXT } from '../toc/toc';
import type { EditCmd, PicItem, PicShape } from '../protocol';
import DocView from './DocView.svelte';

vi.setConfig({ testTimeout: 20_000 });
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

function png(w: number, h: number): Uint8Array {
  const b = new Uint8Array(33);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  const v = new DataView(b.buffer);
  v.setUint32(16, w);
  v.setUint32(20, h);
  return b;
}

/** 글 가운데에 160×120px 그림 하나를 넣고 고른 문서. */
async function setup(opts: { lock?: boolean; format?: DocTab['format'] } = {}) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  const info = await fake.picPut(id, png(160, 120));
  await new EditorSession(fake, id, () => {}).applyBatch([{ kind: 'InsertPicture', at: { section: 0, para: 1, offset: 1, cell: [] }, name: info.name, width: null, height: null, placement: 'wrap' }]);
  if (opts.lock) fake.lockParagraph(id, 1);
  const sum = await fake.docStatus(id);
  const tab: DocTab = {
    docId: id, name: 'a.hwp', format: opts.format ?? 'hwp', status: sum.status, newDoc: null, pages: (await fake.docPages(id)).pages,
    livePageCount: null, view: { zoom: 1, scrollTop: 0, page: 0, bar: '' },
  };
  const bar: string[] = [];
  const notes: string[] = [];
  const view = mount(DocView, {
    target: document.body,
    props: { backend: fake, tab, onnotice: (m: string) => notes.push(m), fmt: new FormatSession(fake, id, { delayMs: 0 }), onformat: () => {}, onopenbar: (t: string) => bar.push(t) },
  });
  flushSync();
  cleanup.push(() => void unmount(view));
  const editor = view.editSession()!;
  const settle = async () => {
    for (let i = 0; i < 6; i++) {
      await editor.idle();
      await new Promise((r) => setTimeout(r, 0));
      flushSync();
    }
  };
  await settle();
  const pic = async (): Promise<PicItem> => (await fake.docPictures(id, [0])).pages[0].pictures[0];
  const scroller = document.querySelector<HTMLElement>('.scroller')!;
  const point = (type: string, x: number, y: number) => {
    const el = document.querySelector<HTMLElement>('.slot')!;
    return new PointerEvent(type, { clientX: parseFloat(el.style.left) + x, clientY: parseFloat(el.style.top) - scroller.scrollTop + y, button: 0, bubbles: true, cancelable: true });
  };
  const it = await pic();
  scroller.dispatchEvent(point('pointerdown', it.x + 20, it.y + 20));
  window.dispatchEvent(point('pointerup', it.x + 20, it.y + 20));
  await settle();
  const $ = (sel: string) => document.querySelector<HTMLElement>(sel);
  const pick = async (label: string) => {
    [...document.querySelectorAll<HTMLButtonElement>('.tool button')].find((b) => b.textContent!.trim() === label)!.click();
    await settle();
  };
  const drag = async (handle: string, dx: number, dy: number) => {
    const p = await pic();
    const x = p.x + (handle.includes('w') ? 0 : handle.includes('e') ? p.width : p.width / 2);
    const y = p.y + (handle.includes('n') ? 0 : handle.includes('s') ? p.height : p.height / 2);
    $(`[data-handle="${handle}"]`)!.dispatchEvent(point('pointerdown', x, y));
    flushSync();
    window.dispatchEvent(point('pointermove', x + dx, y + dy));
    flushSync();
    const during = { keep: !!$('.pic-keep'), preview: !!$('[data-testid="pic-preview"]') };
    window.dispatchEvent(point('pointerup', x + dx, y + dy));
    await settle();
    return during;
  };
  const key = async (k: string) => {
    document.querySelector('textarea')!.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
    await settle();
  };
  const sent = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds[0]).filter((c) => c.kind === 'ShapePicture');
  return { fake, id, view, editor, settle, pic, $, pick, drag, key, sent, bar, said: () => notes.at(-1) };
}
const shape = (crop: Partial<NonNullable<PicShape['crop']>>, angle = 0, flip: Partial<PicShape['flip']> = {}): PicShape => ({ crop: { left: 0, top: 0, right: 0, bottom: 0, ...crop }, angle, flip: { horz: false, vert: false, ...flip } });

test('도구에서 자르기를 켜고 손잡이를 끌어 자른다. Esc나 Enter로 끝내면 고른 그림은 그대로다', async () => {
  const t = await setup();
  const was = await t.pic();
  expect(t.$('[data-testid="pic-frame"]')).not.toBeNull();
  await t.pick(TOOL_ITEM_TEXT.crop);
  expect(t.$('[data-testid="pic-frame"]')!.dataset.cropping).toBe('true');
  expect(t.$('[data-handle="w"]')!.getAttribute('aria-label')).toBe('자르기: 왼쪽');
  expect(t.$('[data-testid="picture-live"]')!.textContent).toBe(SHAPE_TEXT.cropping);
  // 끄는 동안에는 크기 바꾸기의 미리 보기 대신 잘려 나갈 자리가 어둡다.
  expect(await t.drag('w', 40, 0)).toEqual({ keep: true, preview: false });
  expect(await t.pic()).toMatchObject({ width: was.width * 0.75, height: was.height, shape: shape({ left: 2_500 }) });
  expect(t.$('[data-testid="pic-frame"]')!.dataset.cropping).toBe('true');
  await t.drag('s', 0, -60);
  expect((await t.pic()).shape).toEqual(shape({ left: 2_500, bottom: 5_000 }));
  await t.key('Escape');
  expect(t.$('[data-testid="pic-frame"]')!.dataset.cropping).toBeUndefined();
  // 이제 손잡이는 크기를 바꾼다.
  expect(await t.drag('e', 30, 0)).toEqual({ keep: false, preview: true });
  expect((await t.pic()).shape).toEqual(shape({ left: 2_500, bottom: 5_000 }));
  // 다시 켜서 자르기 전으로 돌린다.
  await t.pick(TOOL_ITEM_TEXT.crop);
  await t.pick(SHAPE_TEXT.cropNone);
  expect((await t.pic()).shape).toEqual(shape({}));
  await t.key('Enter');
  expect(t.$('[data-testid="pic-frame"]')!.dataset.cropping).toBeUndefined();
  await t.key('Escape');
  expect(t.$('[data-testid="pic-frame"]')).toBeNull();
});

test('도구에서 돌린다. 돌린 그림은 보이는 변에서 잘리고, 기울인 그림은 자르기와 변의 손잡이가 없다', async () => {
  const t = await setup();
  const was = await t.pic();
  await t.pick(TOOL_ITEM_TEXT.turn);
  await t.pick(SHAPE_TEXT.right);
  expect(await t.pic()).toMatchObject({ width: was.height, height: was.width, shape: shape({}, 90) });
  await t.pick(TOOL_ITEM_TEXT.crop);
  await t.drag('n', 0, 40);
  expect((await t.pic()).shape).toEqual(shape({ left: 2_500 }, 90));
  await t.key('Escape');
  await t.pick(TOOL_ITEM_TEXT.turn);
  await t.pick(SHAPE_TEXT.turnMore);
  expect(t.bar).toEqual(['/그림 돌리기 ']);
  expect(await t.view.pictureShape('turn', '30')).toBe(true);
  await t.settle();
  expect([...document.querySelectorAll<HTMLElement>('[data-handle]')].map((h) => h.dataset.handle)).toEqual(['nw', 'ne', 'se', 'sw']);
  const cut = () => [...document.querySelectorAll<HTMLButtonElement>('.tool button')].find((b) => b.textContent!.trim() === TOOL_ITEM_TEXT.crop)!;
  expect(cut().getAttribute('aria-disabled')).toBe('true');
  expect(await t.view.pictureShape('crop', '')).toBe(false);
  expect(t.said()).toBe(SHAPE_TEXT.tilted);
  await t.pick(SHAPE_TEXT.upright);
  expect((await t.pic()).shape?.angle).toBe(0);
});

test('잇따라 누른 90도는 누른 만큼 돌아간다', async () => {
  const t = await setup();
  await t.pick(TOOL_ITEM_TEXT.turn);
  const press = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('.tool button')].find((b) => b.textContent!.trim() === label)!.click();
  press(SHAPE_TEXT.right);
  press(SHAPE_TEXT.right);
  press(SHAPE_TEXT.right);
  await t.settle();
  expect((await t.pic()).shape?.angle).toBe(270);
  press(SHAPE_TEXT.right);
  press(SHAPE_TEXT.left);
  press(SHAPE_TEXT.left);
  await t.settle();
  expect((await t.pic()).shape?.angle).toBe(180);
});

test('기울인 그림을 너무 많이 자르면 까닭을 말한다', async () => {
  const t = await setup();
  expect(await t.view.pictureShape('turn', '30')).toBe(true);
  await t.settle();
  expect(await t.view.pictureShape('crop', '위 98')).toBe(false);
  await t.settle();
  expect(t.said()).toBe(SHAPE_TEXT.small);
  expect((await t.pic()).shape).toEqual(shape({}, 30));
});

test('글쇠로 누르면 초점이 연 줄로 가고, 닫으면 그 줄을 열던 단추로 돌아온다', async () => {
  const t = await setup();
  const button = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('.tool button')].find((b) => b.textContent!.trim() === label)!;
  const press = async (label: string, key = 'Enter') => {
    button(label).focus();
    button(label).dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    await t.settle();
    return document.activeElement?.textContent?.trim();
  };
  expect(await press(TOOL_ITEM_TEXT.turn)).toBe(SHAPE_TEXT.left);
  expect(await press(SHAPE_TEXT.back)).toBe(TOOL_ITEM_TEXT.turn);
  expect(await press(TOOL_ITEM_TEXT.crop)).toBe(SHAPE_TEXT.cropDone);
  expect(await press(SHAPE_TEXT.cropDone)).toBe(TOOL_ITEM_TEXT.crop);
  await press(TOOL_ITEM_TEXT.crop);
  expect(await press(SHAPE_TEXT.cropDone, 'Escape')).toBe(TOOL_ITEM_TEXT.crop);
  // 마우스로 누르면 초점은 있던 데 남는다.
  document.querySelector('textarea')!.focus();
  await t.pick(TOOL_ITEM_TEXT.turn);
  expect(document.activeElement).toBe(document.querySelector('textarea'));
});

test('막대 명령: 적은 만큼 자르고 돌린다. 할 수 없으면 까닭을 말하고 보내지 않는다', async () => {
  const t = await setup();
  expect(t.view.pickedPicture()).toBe(true);
  expect(await t.view.pictureShape('crop', '위 10 왼쪽 5')).toBe(true);
  expect((await t.pic()).shape).toEqual(shape({ top: 1_000, left: 500 }));
  expect(await t.view.pictureShape('turn', '왼쪽')).toBe(true);
  expect((await t.pic()).shape).toEqual(shape({ top: 1_000, left: 500 }, 270));
  expect(await t.view.pictureShape('crop', '')).toBe(true);
  await t.settle();
  expect(t.$('[data-testid="pic-frame"]')!.dataset.cropping).toBe('true');
  const n = t.sent().length;
  for (const [what, arg, why] of [['crop', '많이', SHAPE_TEXT.cropArg], ['crop', '위 99', SHAPE_TEXT.small], ['turn', '조금', SHAPE_TEXT.turnArg]] as const) {
    expect(await t.view.pictureShape(what, arg)).toBe(false);
    await t.settle();
    expect(t.said()).toBe(why);
  }
  expect(t.sent()).toHaveLength(n);
  expect(await t.view.pictureShape('turn', '270')).toBe(true);
  await t.settle();
  expect(t.said()).toBe(SHAPE_TEXT.unchanged);
  await t.key('Escape');
  await t.key('Escape');
  expect(t.view.pickedPicture()).toBe(false);
  expect(await t.view.pictureShape('turn', '')).toBe(false);
  await t.settle();
  expect(t.said()).toBe(SHAPE_TEXT.pick);
});

test('잠긴 그림은 자르거나 돌리지 않는다', async () => {
  const t = await setup({ lock: true });
  expect(t.view.pickedPicture()).toBe(false);
  expect(await t.view.pictureShape('turn', '')).toBe(false);
  await t.settle();
  expect(t.said()).toBe(SHAPE_TEXT.locked);
  expect(t.sent()).toEqual([]);
});

test('도구와 막대에서 뒤집는다. 잘린 변은 따라 옮겨 가고, 눕힌 그림도 보이는 그대로 뒤집힌다', async () => {
  const t = await setup();
  expect(await t.view.pictureShape('crop', '왼쪽 25')).toBe(true);
  await t.settle();
  await t.pick(TOOL_ITEM_TEXT.turn);
  await t.pick(SHAPE_TEXT.flipHorz);
  expect((await t.pic()).shape).toEqual(shape({ right: 2_500 }, 0, { horz: true }));
  await t.pick(SHAPE_TEXT.right);
  expect(await t.view.pictureShape('flip', '')).toBe(true);
  await t.settle();
  expect((await t.pic()).shape).toEqual(shape({ right: 2_500 }, 90, { horz: true, vert: true }));
  expect(await t.view.pictureShape('flip', '바로')).toBe(true);
  await t.settle();
  expect((await t.pic()).shape).toEqual(shape({ left: 2_500 }, 90));
  expect(await t.view.pictureShape('flip', '바로')).toBe(true);
  expect(t.said()).toBe(SHAPE_TEXT.unchanged);
  expect(await t.view.pictureShape('flip', '30')).toBe(false);
  expect(t.said()).toBe(SHAPE_TEXT.flipArg);
});

test('뒤집기를 잇달아 누르면 앞의 모양에서 이어 뒤집는다', async () => {
  const t = await setup();
  await Promise.all([t.view.pictureShape('flip', '좌우'), t.view.pictureShape('flip', '위아래'), t.view.pictureShape('flip', '좌우')]);
  await t.settle();
  expect((await t.pic()).shape).toEqual(shape({}, 0, { vert: true }));
});

test('그림의 캡션: 도구와 막대로 달고, 글을 이어 고치고, 옮기고, 없앤다', async () => {
  const t = await setup();
  const caption = async () => (await t.pic()).caption;
  await t.pick(CAPTION_TEXT.name);
  await t.pick(CAPTION_TEXT.write);
  expect(t.bar).toEqual(['/캡션 ']);
  expect(await t.view.caption('학교 전경')).toBe(true);
  await t.settle();
  expect(t.said()).toBe(CAPTION_TEXT.put);
  expect(await caption()).toEqual({ text: '학교 전경', side: 'bottom', fixed: false });
  expect(t.view.captionText()).toBe('/캡션 학교 전경');
  await t.pick(CAPTION_TEXT.top);
  expect(await caption()).toEqual({ text: '학교 전경', side: 'top', fixed: false });
  expect(await t.view.caption('학교 전경')).toBe(false);
  expect(t.said()).toBe(CAPTION_TEXT.unchanged);
  await t.pick(CAPTION_TEXT.none);
  expect(await caption()).toBeUndefined();
  expect(await t.view.caption('없음')).toBe(false);
  expect(t.said()).toBe(CAPTION_TEXT.absent);
});

test('차례: 막대로 넣고, 제목이 바뀌면 새로 고치고, 할 수 없으면 까닭을 말한다', async () => {
  const t = await setup();
  const toc = async (arg: string) => {
    const done = await t.view.toc(arg);
    await t.settle();
    return [done, t.said()];
  };
  expect(await toc('9')).toEqual([false, TOC_TEXT.unreadable]);
  expect((await toc(''))[0]).toBe(false); // 제목이 없다
  expect((await toc('새로'))[0]).toBe(false); // 차례가 없다
  const at = (para: number, offset: number) => ({ section: 0, para, offset, cell: [] });
  await t.editor.applyBatch([{ kind: 'ApplyStyle', start: at(0, 0), end: at(0, 3), style: 1 }]);
  await t.editor.caretAt(at(0, 0));
  expect(await toc('')).toEqual([true, TOC_TEXT.put]);
  expect(t.editor.caret?.pos).toEqual(at(1, 0));
  expect((await t.fake.docText(t.id, at(0, 0), at(1, 3))).split('\n')).toEqual(['가나다\t1', '가나다']);
  // 제목을 하나 더 만든 뒤: 차례 아래에 있던 커서는 한 줄 밀린다.
  await t.editor.applyBatch([{ kind: 'ApplyStyle', start: at(2, 0), end: at(2, 1), style: 2 }]);
  await t.editor.caretAt(at(2, 1));
  expect(await toc('새로')).toEqual([true, TOC_TEXT.renewed]);
  expect(t.editor.caret?.pos).toEqual(at(3, 1));
  expect((await t.fake.docText(t.id, at(0, 0), at(2, 3))).split('\n')).toEqual(['가나다\t1', '라마바\t1', '가나다']);
});

test('차례: 마크다운에서는 제목을 만드는 법과 피할 자리를 말한다', async () => {
  const t = await setup({ format: 'md' });
  expect(await t.view.toc('')).toBe(false); // 제목이 없다
  await t.settle();
  expect(t.said()).toBe(TOC_TEXT.mdNoHeadings);
  vi.spyOn(t.fake, 'docEdit').mockRejectedValueOnce(new BackendError({ code: 'NOT_EDITABLE', message: '' }));
  expect(await t.view.toc('')).toBe(false);
  await t.settle();
  expect(t.said()).toBe(TOC_TEXT.mdOutside);
});
