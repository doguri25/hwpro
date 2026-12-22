import { describe, expect, test } from 'vitest';
import type { PageSetup } from '../protocol';
import {
  CELLS, PAPERS, bodyWith, clampMargin, dragMargin, fits, isPaper, marginKey, mmText, moveSetupCell, parseMm, pickedVals, roomOf, sizeText,
  stepMargin, toHu, toMm, valsOf, withMargin, type PageVals,
} from './pageSetup';

const A4: PageVals = {
  width: 59528, height: 84188, landscape: false,
  margins: { left: 8504, right: 8504, top: 5668, bottom: 4252, header: 4252, footer: 4252, gutter: 0 },
};
const paper = (name: string) => PAPERS.find((p) => p.name === name)!;
/** A4 기본 여백에서의 답(쪽 px = HWPUNIT / 75). */
const setup = (over: Partial<PageSetup> = {}): PageSetup => ({
  docId: 'd1', revision: 0, section: 0, sections: 1, ...A4,
  body: { x: 8504 / 75, y: 9920 / 75, width: 42520 / 75, height: 65764 / 75 },
  mirrored: false, wide: 0, locked: false, ...over,
});

describe('mm와 HWPUNIT', () => {
  test('한글이 적는 값은 0.1mm까지 보인다', () => {
    expect([8504, 5668, 4252, 59528, 84188].map(mmText)).toEqual(['30', '20', '15', '210', '297']);
    expect(mmText(toHu(20.5))).toBe('20.5');
    // 0.1mm 단위로 오가도 값이 흐르지 않는다.
    for (let n = 0; n <= 3000; n += 7) expect(Math.round(toMm(toHu(n / 10)) * 10)).toBe(n);
  });

  test('칸에 쓴 글을 읽는다', () => {
    for (const [text, mm] of [['20', 20], [' 20.5 ', 20.5], ['20,5', 20.5], ['.5', 0.5], ['7.', 7], ['20mm', 20], ['20 MM', 20], ['２０', 20], ['0', 0]] as const) {
      expect(parseMm(text), text).toBe(mm);
    }
    for (const text of ['', '-3', 'abc', '1.2.3', '20cm', '.', 'NaN', '1e3']) expect(parseMm(text), text).toBeNull();
  });
});

describe('종이', () => {
  test('0.5mm 안이면 그 종이로 본다. B4·B5는 JIS 크기다', () => {
    expect([toMm(paper('B4').width), toMm(paper('B4').height)].map(Math.round)).toEqual([257, 364]);
    expect([toMm(paper('B5').width), toMm(paper('B5').height)].map(Math.round)).toEqual([182, 257]);
    expect(isPaper(A4, paper('A4'))).toBe(true);
    expect(isPaper({ ...A4, width: A4.width + 141 }, paper('A4'))).toBe(true);
    expect(isPaper({ ...A4, width: A4.width + 143 }, paper('A4'))).toBe(false);
    // 방향과는 상관없다(폭·높이는 세로로 놓은 값이다).
    expect(isPaper({ ...A4, landscape: true }, paper('A4'))).toBe(true);
    // 여섯 종이는 서로 헷갈리지 않는다.
    for (const p of PAPERS) expect(PAPERS.filter((q) => isPaper({ ...A4, width: p.width, height: p.height }, q))).toEqual([p]);
  });

  test('아는 종이가 아니면 보이는 방향의 크기를 글로', () => {
    const odd = { ...A4, height: toHu(330) };
    expect(PAPERS.some((p) => isPaper(odd, p))).toBe(false);
    expect(sizeText(odd)).toBe('210 × 330mm');
    expect(sizeText({ ...odd, landscape: true })).toBe('330 × 210mm');
  });

  test('고르면 그 값만 바뀐다. 이미 그 종이면 조금 다른 값도 그대로 둔다', () => {
    const near = { ...A4, width: A4.width + 100 };
    expect(pickedVals({ kind: 'paper', paper: paper('A4') }, near)).toBe(near);
    expect(pickedVals({ kind: 'paper', paper: paper('A5') }, A4)).toEqual({ ...A4, width: paper('A5').width, height: paper('A5').height });
    expect(pickedVals({ kind: 'turn', landscape: true }, A4)).toEqual({ ...A4, landscape: true });
  });
});

describe('여백 끌기', () => {
  const left = (delta: number, fine = false, v = A4) => dragMargin(v, 'left', delta, fine);
  test('1mm마다, Alt를 누르면 0.1mm마다 붙는다', () => {
    expect(mmText(left(toHu(-9.7)))).toBe('20');
    expect(mmText(left(toHu(-9.4)))).toBe('21');
    expect(mmText(left(toHu(-9.44), true))).toBe('20.6');
    expect(mmText(left(toHu(3.2)))).toBe('33');
  });

  test('제자리는 눈금에 맞지 않던 값도 그대로 둔다', () => {
    const odd = withMargin(A4, 'left', 8550);
    expect(left(0, false, odd)).toBe(8550);
    expect(left(toHu(0.4), false, odd)).toBe(8550);
    expect(left(toHu(0.4), true, odd)).toBe(toHu(30.6));
  });

  test('0과 본문 30mm에서 멈춘다', () => {
    expect(left(toHu(-500))).toBe(0);
    const most = left(toHu(500));
    expect(roomOf(A4, 'left') - most).toBeGreaterThanOrEqual(0);
    expect(roomOf(A4, 'left') - most).toBeLessThan(toHu(1));
    expect(fits(withMargin(A4, 'left', most))).toBe(true);
    expect(fits(withMargin(A4, 'left', roomOf(A4, 'left') + 1))).toBe(false);
    const down = dragMargin(A4, 'bottom', toHu(500), true);
    expect(fits(withMargin(A4, 'bottom', down))).toBe(true);
    expect(fits(withMargin(A4, 'bottom', down + toHu(0.1)))).toBe(false);
    // 가로로 놓으면 폭과 높이가 바뀐다.
    expect(roomOf({ ...A4, landscape: true }, 'left')).toBe(84188 - 8504 - 8504);
    expect(clampMargin(A4, 'left', -5)).toBe(0);
    expect(clampMargin(A4, 'left', 1e9)).toBe(roomOf(A4, 'left'));
  });

  test('↑↓는 보이는 값에서 1mm', () => {
    expect(stepMargin(A4, 'left', toMm(8504), 1)).toBe(toHu(31));
    expect(stepMargin(A4, 'left', 20.5, -1)).toBe(toHu(19.5));
    expect(stepMargin(A4, 'left', 0.4, -1)).toBe(0);
  });

  test('맞쪽 제본의 짝수 쪽에서는 왼쪽·오른쪽이 서로의 값을 바꾼다', () => {
    expect((['left', 'right', 'top', 'bottom'] as const).map((s) => marginKey(s, true))).toEqual(['right', 'left', 'top', 'bottom']);
    expect((['left', 'right', 'top', 'bottom'] as const).map((s) => marginKey(s, false))).toEqual(['left', 'right', 'top', 'bottom']);
  });

  test('본문 자리는 여백이 달라진 만큼만 옮긴다', () => {
    const s = setup();
    expect(bodyWith(s, valsOf(s))).toEqual(s.body);
    const moved = bodyWith(s, withMargin(valsOf(s), 'left', 8504 + 750))!;
    expect([moved.x - s.body.x, moved.width - s.body.width, moved.y, moved.height]).toEqual([10, -10, s.body.y, s.body.height].map((v) => expect.closeTo(v, 6)));
    // 위 금은 위 여백만: 머리말 여백은 그대로다.
    const up = bodyWith(s, withMargin(valsOf(s), 'top', 5668 - 750))!;
    expect([up.y - s.body.y, up.height - s.body.height]).toEqual([expect.closeTo(-10, 6), expect.closeTo(10, 6)]);
    // 짝수 쪽: `left` 값은 오른쪽 변을 옮긴다.
    const even = setup({ mirrored: true });
    const m = bodyWith(even, withMargin(valsOf(even), 'left', 8504 + 750))!;
    expect([m.x, m.width - even.body.width]).toEqual([even.body.x, expect.closeTo(-10, 6)]);
    // 종이가 바뀌는 중에는 모른다.
    expect(bodyWith(s, { ...valsOf(s), landscape: true })).toBeNull();
    expect(bodyWith(s, { ...valsOf(s), width: 50000 })).toBeNull();
  });
});

test('판의 칸은 한 줄로 이어지고 끝에서 멈춘다', () => {
  expect(CELLS.map((c) => c.kind)).toEqual([...Array(6).fill('paper'), 'turn', 'turn', ...Array(4).fill('margin')]);
  expect([moveSetupCell(0, 'ArrowLeft'), moveSetupCell(5, 'ArrowRight'), moveSetupCell(11, 'ArrowRight')]).toEqual([0, 6, 11]);
  expect([moveSetupCell(4, 'Home'), moveSetupCell(4, 'End'), moveSetupCell(4, 'a')]).toEqual([0, 11, null]);
});
