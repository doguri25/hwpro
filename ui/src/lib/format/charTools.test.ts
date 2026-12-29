import { describe, expect, test } from 'vitest';
import type { CharVals, DocCatalog, FormatState, ParaVals } from '../protocol';
import { BASE_COLORS, NEAR_COLOR_DISTANCE, charItems, colorDistance, pickTool } from './charTools';

const vals: CharVals = { font: '함초롬바탕', size: 1200, bold: false, italic: false, underline: false, color: '#000000', spacing: 0, ratio: 100, strike: false, shade: 'none' };
const para: ParaVals = {
  align: 'justify', lineSpacing: { kind: 'percent', value: 160 }, indent: 0, marginLeft: 0, marginRight: 0,
  spaceBefore: 0, spaceAfter: 0, head: 'none', level: 0,
};
function state(chars: Partial<Record<keyof CharVals, unknown>> = {}, first: Partial<CharVals> = {}): FormatState {
  return {
    docId: 'd1', revision: 1,
    chars: { ...vals, ...chars } as FormatState['chars'],
    charsFirst: { ...vals, ...first },
    paras: para, parasFirst: para, style: 0, locked: false, pageBreak: false,
  };
}
const catalog = (colors: string[]): DocCatalog => ({
  docId: 'd1', revision: 1, styles: [], fonts: [], docFonts: [], colors, bullet: null, numbering: null, fontAddable: true,
});

describe('charItems main row', () => {
  test('labels, order and pressed', () => {
    const { items, sub } = charItems(state({ bold: true }), catalog([]), 'main');
    expect(items.map((i) => i.label)).toEqual(['굵게', '기울임', '밑줄', '작게', '12pt', '크게', '색', '글꼴']);
    expect(items.map((i) => i.id)).toEqual(['bold', 'italic', 'underline', 'smaller', 'size', 'larger', 'color', 'font']);
    expect(items[0]).toMatchObject({ pressed: true });
    expect(items[0].mixed).toBeFalsy();
    expect(items[1]).toMatchObject({ pressed: false });
    expect(sub).toEqual([]);
  });

  test('마크다운이면 굵게·기울임·취소선만', () => {
    const { items, sub } = charItems({ ...state({ bold: null }), strike: true, code: false }, catalog(['#ff0000']), 'color', true);
    expect(items.map((i) => [i.id, i.label, i.pressed])).toEqual([['bold', '굵게', false], ['italic', '기울임', false], ['strike', '취소선', true]]);
    expect(items[0].mixed).toBe(true);
    expect(sub).toEqual([]);
    expect(pickTool('strike', { ...state(), strike: true })).toEqual({ strike: false });
    expect(pickTool('strike', { ...state(), strike: false })).toEqual({ strike: true });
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

describe('charItems size readout', () => {
  test('size is a readout (not a disabled-looking button), other items are not', () => {
    const { items } = charItems(state(), null, 'main');
    expect(items.find((i) => i.id === 'size')).toMatchObject({ disabled: true, readout: true });
    expect(items.filter((i) => i.readout).map((i) => i.id)).toEqual(['size']);
  });
});

describe('charItems color row', () => {
  test('4 base + doc colors (dedupe, max 4) + 돌아가기', () => {
    const doc = ['#FF0000', '#123456', '#123456', '#abcdef', '#000000', '#fedcba', '#8a2be2', '#654321'];
    const { sub } = charItems(state(), catalog(doc), 'color');
    expect(sub.map((i) => i.label)).toEqual([
      '검정', '빨강', '파랑', '초록', '#123456', '#abcdef', '#fedcba', '#8a2be2', '돌아가기',
    ]);
    expect(sub.slice(0, 4).map((i) => i.swatch)).toEqual(BASE_COLORS.map((c) => c.hex));
    expect(sub[4].swatch).toBe('#123456');
    expect(sub[8].swatch).toBeUndefined();
    expect(sub[8].id).toBe('back');
  });

  test('doc color close to a base swatch replaces the base (the real #c00000 vs 빨강 case)', () => {
    const { sub } = charItems(state(), catalog(['#C00000', '#123456']), 'color');
    expect(sub.map((i) => i.label)).toEqual(['검정', '파랑', '초록', '#c00000', '#123456', '돌아가기']);
    expect(sub[3].swatch).toBe('#c00000');
    expect(sub[3].id).toBe('swatch:#c00000');
  });

  test('threshold: the four bases never merge with each other, the real pair does', () => {
    expect(NEAR_COLOR_DISTANCE).toBeGreaterThan(colorDistance('#ff0000', '#c00000'));
    for (const a of BASE_COLORS) for (const b of BASE_COLORS) if (a !== b) expect(colorDistance(a.hex, b.hex)).toBeGreaterThanOrEqual(NEAR_COLOR_DISTANCE);
    expect(colorDistance('#ff0000', '#c00000')).toBeCloseTo(63, 5);
  });

  test('doc colors close to each other keep only the earlier (more used) one', () => {
    const { sub } = charItems(state(), catalog(['#123456', '#143658', '#abcdef']), 'color');
    expect(sub.map((i) => i.label)).toEqual(['검정', '빨강', '파랑', '초록', '#123456', '#abcdef', '돌아가기']);
  });

  test('just outside the threshold both stay; several bases can drop; max 4 applies after merging', () => {
    // #ff3333은 빨강과 거리 약 72로 문턱 밖이다.
    const far = charItems(state(), catalog(['#ff3333']), 'color').sub.map((i) => i.label);
    expect(far).toEqual(['검정', '빨강', '파랑', '초록', '#ff3333', '돌아가기']);
    const two = charItems(state(), catalog(['#010101', '#0000cc', '#111111', '#a1b2c3', '#f0a000', '#654321']), 'color').sub.map((i) => i.label);
    expect(two).toEqual(['빨강', '초록', '#010101', '#0000cc', '#a1b2c3', '#f0a000', '돌아가기']);
  });

  test('an exact copy of a base keeps the named base (and a doc color next to it is not added)', () => {
    const { sub } = charItems(state(), catalog(['#FF0000', '#c00000']), 'color');
    expect(sub.map((i) => i.label)).toEqual(['검정', '빨강', '파랑', '초록', '돌아가기']);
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
