import { describe, expect, test } from 'vitest';
import type { TextPos } from '../protocol';
import { textToCmds } from './textCmds';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });

describe('textToCmds', () => {
  test('alternates insert and split', () => {
    expect(textToCmds(pos(2, 3), '가\n나')).toEqual([
      { kind: 'InsertText', at: pos(2, 3), text: '가' },
      { kind: 'SplitParagraph', at: pos(2, 4) },
      { kind: 'InsertText', at: pos(3, 0), text: '나' },
    ]);
  });

  test('in cell bumps last cell para', () => {
    const at: TextPos = {
      section: 1,
      para: 4,
      offset: 1,
      cell: [
        { control: 0, cell: 2, para: 1 },
        { control: 3, cell: 0, para: 5 },
      ],
    };
    const cmds = textToCmds(at, 'ab\ncd');
    expect(cmds[1]).toEqual({ kind: 'SplitParagraph', at: { ...at, offset: 3 } });
    expect(cmds[2]).toEqual({
      kind: 'InsertText',
      at: {
        section: 1,
        para: 4,
        offset: 0,
        cell: [
          { control: 0, cell: 2, para: 1 },
          { control: 3, cell: 0, para: 6 },
        ],
      },
      text: 'cd',
    });
    // 넘긴 위치는 그대로다
    expect(at.cell[1].para).toBe(5);
  });

  test('trailing newline ends with split', () => {
    expect(textToCmds(pos(0, 0), '가\n')).toEqual([
      { kind: 'InsertText', at: pos(0, 0), text: '가' },
      { kind: 'SplitParagraph', at: pos(0, 1) },
    ]);
  });

  test('crlf counts as one break', () => {
    const cmds = textToCmds(pos(0, 0), 'a\r\nb\rc');
    expect(cmds.map((c) => c.kind)).toEqual(['InsertText', 'SplitParagraph', 'InsertText', 'SplitParagraph', 'InsertText']);
  });

  test('다음 글 모양을 주면 첫 줄은 넣자마자, 나머지는 마지막 글 줄 뒤에 한 번에 입힌다. 끝의 나누기가 마지막이라 커서가 새 문단에 선다', () => {
    const look = { bold: false };
    expect(textToCmds(pos(2, 3), '가나\n\n다\n라마\n', look)).toEqual([
      { kind: 'InsertText', at: pos(2, 3), text: '가나' },
      { kind: 'FormatChars', start: pos(2, 3), end: pos(2, 5), props: look },
      { kind: 'SplitParagraph', at: pos(2, 5) },
      { kind: 'SplitParagraph', at: pos(3, 0) },
      { kind: 'InsertText', at: pos(4, 0), text: '다' },
      { kind: 'SplitParagraph', at: pos(4, 1) },
      { kind: 'InsertText', at: pos(5, 0), text: '라마' },
      { kind: 'FormatChars', start: pos(4, 0), end: pos(5, 2), props: look },
      { kind: 'SplitParagraph', at: pos(5, 2) },
    ]);
    expect(textToCmds(pos(0, 0), '\n가\n', look)).toEqual([
      { kind: 'SplitParagraph', at: pos(0, 0) },
      { kind: 'InsertText', at: pos(1, 0), text: '가' },
      { kind: 'FormatChars', start: pos(1, 0), end: pos(1, 1), props: look },
      { kind: 'SplitParagraph', at: pos(1, 1) },
    ]);
    expect(textToCmds(pos(0, 0), '\n', look).map((c) => c.kind)).toEqual(['SplitParagraph']);
    expect(textToCmds(pos(0, 0), '가', null)).toEqual([{ kind: 'InsertText', at: pos(0, 0), text: '가' }]);
  });

  test('offset counts code points', () => {
    const cmds = textToCmds(pos(0, 0), '😀a\n');
    expect(cmds[1]).toEqual({ kind: 'SplitParagraph', at: pos(0, 2) });
  });

  test('empty text gives no commands', () => {
    expect(textToCmds(pos(0, 0), '')).toEqual([]);
  });
});
