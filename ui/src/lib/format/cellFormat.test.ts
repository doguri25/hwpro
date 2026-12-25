import { describe, expect, test, vi } from 'vitest';
import type { CharVals, FormatState, ParaVals, TextPos } from '../protocol';
import { looksAt, mergeLooks, noLetters, toCells } from './cellFormat';

const CV: CharVals = { font: '함초롬바탕', size: 1000, bold: false, italic: false, underline: false, color: '#000000', spacing: 0, ratio: 100, strike: false, shade: 'none' };
const PV: ParaVals = { align: 'justify', lineSpacing: { kind: 'percent', value: 160 }, indent: 0, marginLeft: 0, marginRight: 0, spaceBefore: 0, spaceAfter: 0, head: 'none', level: 0 };
const st = (c: Partial<CharVals> = {}, o: Partial<FormatState> = {}, p: Partial<ParaVals> = {}): FormatState => ({
  docId: 'd1', revision: 1, chars: { ...CV, ...c }, charsFirst: { ...CV, ...c }, paras: { ...PV, ...p }, parasFirst: { ...PV, ...p }, style: 0, locked: false, pageBreak: false, ...o,
});
const at = (cell: number, para: number, offset: number): TextPos => ({ section: 0, para: 3, offset, cell: [{ control: 0, cell, para }] });

describe('고른 칸들의 지금 값', () => {
  test('모두 같으면 그 값, 다르면 섞임이고 첫 칸의 값이 첫 값이다', () => {
    const m = mergeLooks([{ state: st({ bold: true, size: 1200 }), letters: true }, { state: st({ bold: true }, { style: 1 }, { align: 'left', lineSpacing: { kind: 'percent', value: 160 } }), letters: true }])!;
    expect(m.chars).toMatchObject({ bold: true, size: null, italic: false });
    expect([m.charsFirst.size, m.paras.align, m.parasFirst.align, m.paras.lineSpacing, m.style]).toEqual([1200, null, 'justify', { kind: 'percent', value: 160 }, null]);
    expect(mergeLooks([])).toBeNull();
  });
  test('잠긴 칸과 글자 없는 칸은 켬·끔을 정하는 데 세지 않는다', () => {
    const on = { state: st({ bold: true, shade: '#ffff00' }), letters: true };
    const m = mergeLooks([{ state: st({}, { locked: true }, { align: 'left' }), letters: true }, { state: st(), letters: false }, on])!;
    expect([m.chars.bold, m.chars.shade, m.charsFirst.bold, m.paras.align, m.locked]).toEqual([true, '#ffff00', true, 'justify', false]);
    expect(mergeLooks([{ state: st({ bold: true }, { locked: true }), letters: true }])).toMatchObject({ locked: true, chars: { bold: true } });
  });
  test('한컴에서 칠한 형광펜은 한 칸에만 있어도 말하고, 커서가 든 칠은 말하지 않는다', () => {
    const m = mergeLooks([{ state: st({}, { shadeRun: [0, 2] }), letters: true }, { state: st({}, { penMark: true }), letters: true }])!;
    expect([m.penMark, 'shadeRun' in m]).toEqual([true, false]);
  });
  test('각주를 넣지 못하는 까닭은 고른 칸 모두에 같을 때만 말한다', () => {
    const place = { state: st({}, { noNote: 'place' }), letters: true };
    const shut = { state: st({}, { noNote: 'locked', locked: true }), letters: true };
    expect([[place, place], [shut, { state: st(), letters: true }]].map((l) => mergeLooks(l)!.noNote)).toEqual(['place', undefined]);
  });
  test('스타일은 고른 칸 모두에 입힐 수 없을 때만 막는다', () => {
    const shut = { state: st({}, { noStyle: true }), letters: true };
    const open = { state: st(), letters: true };
    expect([[shut, shut], [shut, open], [open, shut], [open]].map((l) => mergeLooks(l)!.noStyle)).toEqual([true, undefined, undefined, undefined]);
  });
  test('빈 문단뿐인 칸은 글을 물어 안다', async () => {
    const docFormat = vi.fn(async (_: string, a: TextPos) => st({ bold: a.cell[0].cell === 0 }));
    const docText = vi.fn(async (_: string, a: TextPos) => (a.cell[0].cell === 1 ? '\n' : '글\n'));
    const cells = [{ from: at(0, 0, 0), to: at(0, 0, 2) }, { from: at(1, 0, 0), to: at(1, 1, 0) }, { from: at(2, 0, 0), to: at(2, 0, 0) }];
    expect((await looksAt({ docFormat, docText }, 'd1', cells))!.chars.bold).toBe(true);
    expect(docText).toHaveBeenCalledTimes(1);
    expect(await looksAt({ docFormat: async () => Promise.reject(new Error('x')), docText }, 'd1', cells)).toBeNull();
  });
});

test('명령 하나를 칸마다 편다', () => {
  const cmd = { kind: 'FormatChars' as const, start: at(0, 0, 0), end: at(0, 0, 1), props: { bold: true } };
  expect(toCells(cmd, [{ from: at(1, 0, 0), to: at(1, 0, 2) }, { from: at(2, 0, 0), to: at(2, 1, 3) }])).toEqual([
    { ...cmd, start: at(1, 0, 0), end: at(1, 0, 2) }, { ...cmd, start: at(2, 0, 0), end: at(2, 1, 3) },
  ]);
});

test('바뀐 것이 없을 때: 이미 그 값인 것과 글자가 없는 것을 가른다', () => {
  const put = (props: object) => ({ kind: 'FormatChars' as const, start: at(0, 0, 0), end: at(0, 1, 0), props });
  expect(noLetters(put({ bold: true }), st())).toBe(true);
  expect(noLetters(put({ size: 1000 }), st())).toBe(false);
  expect(noLetters(put({ size: 1000 }), null)).toBe(false);
  expect(noLetters(put({ strike: true }), st({}, { strike: true }))).toBe(false);
  expect(noLetters({ kind: 'FormatParas', start: at(0, 0, 0), end: at(0, 0, 0), props: { align: 'left' } }, st())).toBe(false);
});
