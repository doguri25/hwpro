import { describe, expect, it } from 'vitest';
import { familiesFor, fontRows } from './sample';

const has = (...names: string[]) => (n: string) => names.includes(n);
const CAT = { fonts: ['함초롬바탕', '맑은 고딕', '바탕', '나눔고딕', 'HY헤드라인M'], docFonts: [{ name: '함초롬바탕', drawn: '함초롬바탕' }] };

describe('글꼴 목록의 줄', () => {
  it('문서에 쓰인 것, 제 모양으로 보이는 것, 다른 글꼴로 보이는 것 차례로 놓고 무엇으로 보이는지 적는다', () => {
    const rows = fontRows(CAT, has('Batang', '나눔고딕', 'Pretendard'));
    expect(rows.map((r) => r.font)).toEqual(['함초롬바탕', '바탕', '나눔고딕', '맑은 고딕', 'HY헤드라인M']);
    expect(rows.map((r) => r.hint)).toEqual([
      '이 컴퓨터에 없어 바탕(앱에 든 무료 글꼴)으로 보임',
      undefined,
      undefined,
      '이 컴퓨터에 없어 Pretendard(앱에 든 글꼴)로 보임',
      '이 컴퓨터에 없어 Pretendard(앱에 든 글꼴)로 보임',
    ]);
  });

  it('견본은 그 이름부터 종이의 대체 차례로 그린다', () => {
    const [r] = fontRows({ fonts: ["이름'에 따옴표"], docFonts: [] }, has());
    expect(r!.sample.startsWith("'이름\\'에 따옴표', 'Malgun Gothic'")).toBe(true);
    expect(r!.sample.endsWith(', sans-serif')).toBe(true);
    expect(familiesFor('휴먼명조')).toContain('Batang');
    expect(familiesFor('나눔고딕')).not.toContain('Batang');
    expect(familiesFor('Noto Sans Serif')).toContain('sans-serif');
  });

  it('있는지 아직 모르면 받은 차례 그대로 두고 말을 붙이지 않는다', () => {
    const rows = fontRows(CAT);
    expect(rows.map((r) => r.font)).toEqual(CAT.fonts);
    expect(rows.every((r) => r.hint === undefined)).toBe(true);
  });
});
