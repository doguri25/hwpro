import { describe, expect, test } from 'vitest';
import type { CharVals, FormatState, ParaVals, TextPos } from '../protocol';
import { actionCmd, buildCmd, type FormatSel } from './formatCmds';
import { charPropsSay, keepsPending, pendingCmd, samePending, stackPending, withPending } from './pending';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const CARET: FormatSel = { start: pos(0, 2), end: pos(0, 2) };
const CV: CharVals = { font: '함초롬바탕', size: 1000, bold: false, italic: false, underline: false, color: '#000000', spacing: 0, ratio: 100, strike: false, shade: 'none' };
const PV: ParaVals = {
  align: 'justify', lineSpacing: { kind: 'percent', value: 160 }, indent: 0, marginLeft: 0, marginRight: 0,
  spaceBefore: 0, spaceAfter: 0, head: 'none', level: 0,
};
const ST: FormatState = { docId: 'd1', revision: 1, chars: { ...CV }, charsFirst: { ...CV }, paras: { ...PV }, parasFirst: { ...PV }, style: 0, locked: false, pageBreak: false };

describe('다음 글 모양: 쌓기', () => {
  test('뒤에 온 값이 같은 항목을 덮고, 다른 항목은 남는다', () => {
    let p = stackPending(null, { bold: true });
    expect(p).toEqual({ bold: true });
    p = stackPending(p, { size: 1400 });
    expect(p).toEqual({ bold: true, size: 1400 });
    p = stackPending(p, { bold: false });
    expect(p).toEqual({ bold: false, size: 1400 }); // 끔도 남긴다(앞 글자에서 물려받은 굵게를 꺼야 한다)
  });

  test('빈 값(null·없음)은 쌓지 않는다', () => {
    expect(stackPending(null, {})).toBeNull();
    expect(stackPending({ bold: true }, { italic: null })).toEqual({ bold: true });
  });

  test('같은 모양인지(키 차례와 null은 따지지 않는다)', () => {
    expect(samePending({ bold: true, size: 1000 }, { size: 1000, bold: true })).toBe(true);
    expect(samePending({ bold: true, italic: null }, { bold: true })).toBe(true);
    expect(samePending({ bold: true }, { bold: false })).toBe(false);
    expect(samePending(null, undefined)).toBe(true);
    expect(samePending({ bold: true }, null)).toBe(false);
  });
});

describe('다음 글 모양: 지금 값 위에 얹기', () => {
  test('글자 값과 첫 글자 값에 얹는다(켜고 끄기·단계 명령의 기준)', () => {
    const s = withPending(ST, { bold: true, size: 1400 })!;
    expect(s.chars.bold).toBe(true);
    expect(s.charsFirst.bold).toBe(true);
    expect(s.charsFirst.size).toBe(1400);
    expect(s.chars.italic).toBe(false);
    expect(ST.chars.bold).toBe(false); // 원래 값은 그대로
    expect(withPending(ST, null)).toBe(ST);
    expect(withPending(null, { bold: true })).toBeNull();
  });

  test('pending toggles twice -> off, says 굵게 끔', () => {
    // 커서만: 굵게 → 켬(쌓기), 다시 굵게 → 끔(쌓인 켬 위에서 끈다).
    const a = buildCmd('굵게', '', CARET, withPending(ST, null), null);
    expect(a).toEqual({ pending: { bold: true }, say: '굵게 켬' });
    let p = stackPending(null, (a as { pending: object }).pending);
    const b = actionCmd({ t: 'toggle', key: 'bold' }, CARET, withPending(ST, p), null);
    expect(b).toEqual({ pending: { bold: false }, say: '굵게 끔' });
    p = stackPending(p, (b as { pending: object }).pending);
    expect(p).toEqual({ bold: false });
    // 단계 명령도 쌓인 값에서 한 칸 옮긴다.
    const c = actionCmd({ t: 'step', key: 'size', by: 100 }, CARET, withPending(ST, stackPending(p, { size: 1400 })), null);
    expect(c).toEqual({ pending: { size: 1500 }, say: '크기 15pt' });
  });
});

describe('다음 글 모양: 풀기 규칙', () => {
  test('친 글·조합·Enter·쪽 나누기·물음·모양 명령만 남기고 그 밖의 의도는 푼다', () => {
    for (const k of ['type', 'compose', 'enter', 'pageBreak', 'probe', 'format'] as const) expect(keepsPending(k)).toBe(true);
    for (const k of ['move', 'place', 'extendTo', 'undo', 'redo', 'backspace', 'delete', 'paste', 'cut', 'eraseSelection', 'batch'] as const) {
      expect(keepsPending(k)).toBe(false);
    }
  });
});

describe('다음 글 모양: 명령과 읽어 주기', () => {
  test('넣은 글만 덮는 글자 모양(끝은 글자 수만큼, 서로게이트 쌍은 한 글자)', () => {
    expect(pendingCmd(pos(2, 3), '가😀', { bold: true })).toEqual({ kind: 'FormatChars', start: pos(2, 3), end: pos(2, 5), props: { bold: true } });
    const cell = { section: 0, para: 1, offset: 4, cell: [{ control: 0, cell: 2, para: 1 }] };
    expect(pendingCmd(cell, 'ab', { italic: false })).toEqual({ kind: 'FormatChars', start: cell, end: { ...cell, offset: 6 }, props: { italic: false } });
  });

  test('글자 도구 고르기의 읽어 주기 글', () => {
    expect(charPropsSay({ bold: true })).toBe('굵게 켬');
    expect(charPropsSay({ underline: false })).toBe('밑줄 끔');
    expect(charPropsSay({ size: 1200 })).toBe('크기 12pt');
    expect(charPropsSay({ color: '#ff0000' })).toBe('색 빨강');
    expect(charPropsSay({ color: '#123456' })).toBe('색 #123456');
    expect(charPropsSay({})).toBe('');
  });
});
