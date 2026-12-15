import { describe, expect, it } from 'vitest';
import { stageGlyphs } from './glyphs';

describe('stageGlyphs', () => {
  it('name_vertical_first_five_and_page_bottom_right', () => {
    const g = stageGlyphs('방과후학교 운영 계획.hwp', 1, 3);
    expect(g).toHaveLength(2);
    expect(g[0]).toMatchObject({ text: '방과후학교', vertical: true });
    expect(g[1].text).toBe('1/3');
    expect(g[1].right).toBeDefined();
    expect(g[1].bottom).toBeDefined();
  });

  it('shrinks_page_glyph_for_three_digit_totals', () => {
    const small = stageGlyphs(null, 3, 12)[0];
    const big = stageGlyphs(null, 3, 120)[0];
    expect(big.size).toBeLessThanOrEqual(160);
    expect(big.size).toBeLessThan(small.size);
    // 쪽이 바뀌어도 글자 크기가 흔들리지 않는다.
    expect(stageGlyphs(null, 100, 120)[0].size).toBe(big.size);
    expect(stageGlyphs(null, 1, 120)[0].size).toBe(big.size);
  });

  it('null_name_gives_only_page_glyph', () => {
    const g = stageGlyphs(null, 2, 4);
    expect(g).toHaveLength(1);
    expect(g[0].text).toBe('2/4');
  });

  it('strips_only_a_trailing_extension_and_whitespace', () => {
    expect(stageGlyphs('강좌 편성표.hwpx', 1, 1)[0].text).toBe('강좌편성표');
    expect(stageGlyphs('보고서', 1, 1)[0].text).toBe('보고서');
    expect(stageGlyphs('a.b.hwp', 1, 1)[0].text).toBe('a.b');
    expect(stageGlyphs('.hwp', 1, 1)).toHaveLength(1);
  });
});
