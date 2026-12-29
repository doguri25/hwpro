import { beforeEach, describe, expect, test } from 'vitest';
import { filterItems } from '../chrome/commandList';
import { findSymbols, rememberSymbol, SYMBOLS, symbolItems } from './symbols';

beforeEach(() => localStorage.clear());

const chars = (q: string) => findSymbols(q).map((s) => s.ch);

describe('기호', () => {
  test('공문에 쓰는 기호가 모두 있고 겹치지 않는다', () => {
    const all = SYMBOLS.map((s) => s.ch);
    for (const c of '○●□■◇◆△▲▷▶※☆★→←↑↓↔·…「」『』【】〈〉《》①⑳㉠㉭㎡㎥㎞㎝㎜㎏℃%‰×÷±≤≥≠≒∴§¶†₩€¥☎☞✓ㆍ〔〕ⅠⅩⅰ⑴⒂㉮㉻㈎㈜№½²³√∞㎖㎎ℓ㏊☑☐✔♡') expect(all, c).toContain(c);
    expect(new Set(all).size).toBe(all.length);
  });

  test('이름으로 거른다(낱말마다 맞아야 하고 글자 그대로도 된다)', () => {
    expect(chars('동그라미').slice(0, 2)).toEqual(['○', '●']);
    expect(chars('화살표')).toEqual(expect.arrayContaining(['→', '←', '↑', '↓', '↔']));
    expect(chars('검은 네모')).toEqual(['■']);
    expect(chars('※')).toEqual(['※']);
    expect(chars('가운뎃점')).toEqual(['ㆍ', '·']);
    expect(chars('로마 숫자 4')).toEqual(['Ⅳ', 'ⅳ']);
    expect(chars('체크')).toEqual(expect.arrayContaining(['✓', '✔', '☑', '☐']));
    expect(chars('주식회사')).toEqual(['㈜']);
    expect(chars('없는말')).toEqual([]);
    expect(chars('')).toHaveLength(SYMBOLS.length);
  });

  test('최근 쓴 것이 앞에 오고, 저장한 값이 깨져도 목록은 나온다', () => {
    rememberSymbol('★');
    rememberSymbol('→');
    rememberSymbol('★');
    expect(chars('').slice(0, 3)).toEqual(['★', '→', '○']);
    expect(chars('화살표')[0]).toBe('→');
    localStorage.setItem('bitgeul.symbols.recent', '{깨짐');
    expect(chars('')[0]).toBe('○');
  });

  test('목록 줄은 막대 글에 걸러지지 않고 글자를 보인다', () => {
    const items = symbolItems('동그라미', {});
    expect(filterItems(items, '/기호 동그라미')).toEqual(items);
    expect(items[0]).toMatchObject({ id: 'sym:25cb', label: '○', hint: '흰 동그라미 원' });
    expect(symbolItems('', { disabled: true }).every((i) => i.disabled)).toBe(true);
  });
});
