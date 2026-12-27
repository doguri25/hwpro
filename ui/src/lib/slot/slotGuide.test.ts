import { expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import Overlay from '../edit/Overlay.svelte';
import type { Caret, CaretRect, CellStep } from '../protocol';
import { sanitizeSvg } from '../view/sanitize';
import { guideAt } from './slotGuide';

const mark = (at: string, title: string) => `<g data-rhwp-slot="${at}"><title>${title}</title><path d="M1 1V9" fill="none" stroke="#ff0000"/></g>`;
const page = () => {
  const text = `<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">${mark('0/3/4', '기간 &lt;월&gt;을 적으세요')}${mark('0/1/0/0.1.0', '이름')}</svg>`;
  return sanitizeSvg(text)!.node;
};
const at = (para: number, offset: number, cell: CellStep[] = [], zone?: Caret['zone']): Caret => ({ pos: { section: 0, para, offset, cell }, rect: null, zone });
const cell = { control: 0, cell: 1, para: 0 };

test('커서가 표지의 글 자리에 있을 때만 그 안내문을 준다', () => {
  const svg = page();
  expect(guideAt(svg, at(3, 4))).toBe('기간 <월>을 적으세요');
  expect(guideAt(svg, at(1, 0, [cell]))).toBe('이름');
  for (const other of [at(3, 5), at(1, 0), at(1, 0, [{ ...cell, cell: 2 }]), at(3, 4, [], 'header'), at(3, 4, [], 'footnote'), null]) expect(guideAt(svg, other)).toBe('');
  // 글상자의 글 자리는 본문과 같은 길로 적힌다.
  expect(guideAt(svg, at(1, 0, [cell], 'textBox'))).toBe('이름');
  expect(guideAt(undefined, at(3, 4))).toBe('');
});

test('안내문은 커서가 보이고 치고 있는 글이 없을 때만 줄 위에 뜬다', () => {
  const places = [{ page: 0, left: 10, top: 20, scale: 2, width: 200, height: 300 }];
  const shown = (props: { showCaret?: boolean; preview?: string; guide?: string; caret?: CaretRect }) => {
    const target = document.createElement('div');
    const base = { places, caret: { page: 0, x: 5, y: 30, height: 8 }, selection: [], preview: '', showCaret: true, guide: '기간을 적으세요' };
    const comp = mount(Overlay, { target, props: { ...base, ...props } });
    flushSync();
    const tip = target.querySelector<HTMLElement>('.slot-guide');
    const out = tip && [tip.textContent, tip.style.left, tip.style.top, tip.classList.contains('leftward')];
    void unmount(comp);
    return out;
  };
  expect(shown({})).toEqual(['기간을 적으세요', '20px', '80px', false]);
  expect(shown({ caret: { page: 0, x: 60, y: 30, height: 8 } })).toEqual(['기간을 적으세요', '130px', '80px', true]);
  expect([shown({ showCaret: false }), shown({ preview: '오' }), shown({ guide: '' })]).toEqual([null, null, null]);
});
