// 그림을 고른 채 막대의 `/그림 자르기`와 `/그림 돌리기`를 쓰는 길을 앱 전체로 본다(가짜 뒷단).
import { beforeEach, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { DocId, EditCmd } from '../protocol';
import { key, tabApps } from '../view/tabFixture';

vi.setConfig({ testTimeout: 30_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));
beforeEach(() => localStorage.clear());
const { setup } = tabApps();

function png(w: number, h: number): Uint8Array {
  const b = new Uint8Array(33);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  const v = new DataView(b.buffer);
  v.setUint32(16, w);
  v.setUint32(20, h);
  return b;
}

test('이름을 고르면 막대에 채우고, 한 번 더 누른 Enter는 적은 것 없이 한다', async () => {
  let docId = '' as DocId;
  const s = await setup({ edit: 0, ask: 0 }, async (fake) => {
    docId = fake.addEditable('그림.hwp', ['가나다', '라마바']).docId;
    const { name } = await fake.picPut(docId, png(160, 120));
    await fake.docEdit(docId, [{ kind: 'InsertPicture', at: { section: 0, para: 1, offset: 1, cell: [] }, name, width: null, height: null, placement: 'wrap' }]);
  });
  s.go('그림.hwp');
  await s.calm();
  const pic = async () => (await s.fake.docPictures(docId, [0])).pages[0].pictures[0];
  const it = await pic();
  const scroller = [...document.querySelectorAll<HTMLElement>('.scroller')].find((e) => e.querySelector('.slot'))!;
  const slot = scroller.querySelector<HTMLElement>('.slot')!;
  const press = (type: string) =>
    new PointerEvent(type, { clientX: parseFloat(slot.style.left) + it.x + 20, clientY: parseFloat(slot.style.top) - scroller.scrollTop + it.y + 20, button: 0, bubbles: true, cancelable: true });
  const pick = async () => {
    scroller.dispatchEvent(press('pointerdown'));
    window.dispatchEvent(press('pointerup'));
    await s.calm();
    expect(document.querySelector('[data-testid="pic-frame"]')).not.toBeNull();
  };
  await pick();
  const bar = document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
  const say = async (text: string) => {
    bar.focus();
    bar.value = text;
    bar.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    await s.calm();
  };
  const enter = async () => {
    key(bar, 'Enter');
    await s.calm();
  };
  const sent = () => s.fake.calls.filter((c) => c.name === 'doc_edit').flatMap((c) => (c.args as { cmds: EditCmd[] }).cmds).filter((c) => c.kind === 'ShapePicture');
  await say('/그림 돌');
  await enter();
  expect([bar.value, sent()]).toEqual(['/그림 돌리기 ', []]);
  await enter();
  expect([bar.value, (await pic()).shape?.angle]).toEqual(['', 90]);
  await say('/그림 자');
  await enter();
  expect(bar.value).toBe('/그림 자르기 ');
  await enter();
  expect(bar.value).toBe('');
  expect(document.querySelector<HTMLElement>('[data-testid="pic-frame"]')!.dataset.cropping).toBe('true');
});
