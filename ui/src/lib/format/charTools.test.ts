import { describe, expect, test } from 'vitest';
import type { CharVals, DocCatalog, FormatState, ParaVals } from '../protocol';
import { BASE_COLORS, charItems, pickTool } from './charTools';

const vals: CharVals = { font: '함초롬바탕', size: 1200, bold: false, italic: false, underline: false, color: '#000000', spacing: 0, ratio: 100 };
const para: ParaVals = {
  align: 'justify', lineSpacing: { kind: 'percent', value: 160 }, indent: 0, marginLeft: 0, marginRight: 0,
  spaceBefore: 0, spaceAfter: 0, head: 'none', level: 0,
};
function state(chars: Partial<Record<keyof CharVals, unknown>> = {}, first: Partial<CharVals> = {}): FormatState {
  return {
    docId: 'd1', revision: 1,
    chars: { ...vals, ...chars } as FormatState['chars'],
    charsFirst: { ...vals, ...first },
    paras: para, parasFirst: para, style: 0, locked: false,
  };
}
const catalog = (colors: string[]): DocCatalog => ({
  docId: 'd1', revision: 1, styles: [], fonts: [], colors, bullet: null, numbering: null, fontAddable: true,
});

describe('charItems main row', () => {
  test('labels, order and pressed', () => {
    const { items, sub } = charItems(state({ bold: true }), catalog([]), 'main');
    expect(items.map((i) => i.label)).toEqual(['굵게', '기울임', '밑줄', '작게', '12pt', '크게', '색']);
    expect(items.map((i) => i.id)).toEqual(['bold', 'italic', 'underline', 'smaller', 'size', 'larger', 'color']);
    expect(items[0]).toMatchObject({ pressed: true });
    expect(items[0].mixed).toBeFalsy();
    expect(items[1]).toMatchObject({ pressed: false });
    expect(sub).toEqual([]);
  });

  test('mixed null is mixed, not pressed', () => {
    const { items } = charItems(state({ bold: null, italic: null }), catalog([]), 'main');
    expect(items[0]).toMatchObject({ mixed: true, pressed: false });
    expect(items[1].mixed).toBe(true);
    expect(items[2].mixed).toBeFalsy();
  });

  test('size: shown disabled, mixed shows 여러 값, half points kept', () => {
    expect(charItems(state(), catalog([]), 'main').items[4]).toMatchObject({ label: '12pt', disabled: true });
    expect(charItems(state({ size: null }), catalog([]), 'main').items[4]).toMatchObject({ label: '여러 값', disabled: true });
    expect(charItems(state({ size: 1050 }), catalog([]), 'main').items[4].label).toBe('10.5pt');
  });

  test('color item is pressed while the color row is open', () => {
    expect(charItems(state(), catalog([]), 'main').items[6].pressed).toBe(false);
    expect(charItems(state(), catalog([]), 'color').items[6].pressed).toBe(true);
  });
});

describe('charItems color row', () => {
  test('4 base + doc colors (dedupe, max 4) + 돌아가기', () => {
    const doc = ['#FF0000', '#123456', '#123456', '#abcdef', '#000000', '#0a0b0c', '#222222', '#333333'];
    const { sub } = charItems(state(), catalog(doc), 'color');
    expect(sub.map((i) => i.label)).toEqual([
      '검정', '빨강', '파랑', '초록', '#123456', '#abcdef', '#0a0b0c', '#222222', '돌아가기',
    ]);
    expect(sub.slice(0, 4).map((i) => i.swatch)).toEqual(BASE_COLORS.map((c) => c.hex));
    expect(sub[4].swatch).toBe('#123456');
    expect(sub[8].swatch).toBeUndefined();
    expect(sub[8].id).toBe('back');
  });

  test('without catalog only the base colors and back', () => {
    const { sub } = charItems(state(), null, 'color');
    expect(sub.map((i) => i.label)).toEqual(['검정', '빨강', '파랑', '초록', '돌아가기']);
  });

  test('current color is pressed', () => {
    const { sub } = charItems(state({ color: '#FF0000' }), null, 'color');
    expect(sub[1].pressed).toBe(true);
    expect(sub[0].pressed).toBe(false);
  });
});

describe('pickTool', () => {
  test('toggle rule: all on turns off, off or mixed turns on', () => {
    expect(pickTool('bold', state({ bold: true }))).toEqual({ bold: false });
    expect(pickTool('bold', state({ bold: false }))).toEqual({ bold: true });
    expect(pickTool('bold', state({ bold: null }))).toEqual({ bold: true });
    expect(pickTool('italic', state({ italic: true }))).toEqual({ italic: false });
    expect(pickTool('underline', state({ underline: null }))).toEqual({ underline: true });
  });

  test('size steps 1pt from the first char value and stops at the ends', () => {
    expect(pickTool('larger', state({}, { size: 1200 }))).toEqual({ size: 1300 });
    expect(pickTool('smaller', state({}, { size: 1200 }))).toEqual({ size: 1100 });
    expect(pickTool('smaller', state({}, { size: 100 }))).toEqual({ size: 100 });
    expect(pickTool('larger', state({}, { size: 409_600 }))).toEqual({ size: 409_600 });
  });

  test('color row open/close and swatches', () => {
    expect(pickTool('color', state())).toBe('openColor');
    expect(pickTool('back', state())).toBe('closeColor');
    expect(pickTool('swatch:#ff0000', state())).toEqual({ color: '#ff0000' });
  });

  test('unknown id throws', () => {
    expect(() => pickTool('nope', state())).toThrow();
    expect(() => pickTool('size', state())).toThrow();
    expect(() => pickTool('swatch:red', state())).toThrow();
  });
});
