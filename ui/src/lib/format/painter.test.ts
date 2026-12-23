import { describe, expect, it } from 'vitest';
import type { DocCatalog, FormatState, TextPos } from '../protocol';
import { FormatPainter, PAINTER_TEXT } from './painter';

const p = (offset: number): TextPos => ({ section: 0, para: 0, offset, cell: [] });
const caret = { start: p(1), end: p(1) };
const sel = { start: p(0), end: p(3) };
const state = (chars: object = {}, paras: object = {}): FormatState =>
  ({
    chars: { font: '바탕', size: 1200, bold: true, italic: false, underline: false, color: '#ff0000', spacing: 0, ratio: 100, ...chars },
    paras: { align: 'center', lineSpacing: { kind: 'percent', value: 160 }, indent: 0, marginLeft: 0, marginRight: 0, spaceBefore: 0, spaceAfter: 0, head: 'none', level: 0, ...paras },
  }) as unknown as FormatState;
const catalog = (over: Partial<DocCatalog> = {}): DocCatalog =>
  ({ fonts: ['바탕'], fontAddable: true, bullet: 3, numbering: null, ...over }) as DocCatalog;
const painter = () => new FormatPainter(false);

describe('서식 복사', () => {
  it('고르지 않고 누르면 기억하고, 고른 채 누르면 글자·문단 모양을 한 묶음으로 입힌다', () => {
    const m = painter();
    expect(m.step('toggle', caret, state(), catalog())).toEqual({ copied: PAINTER_TEXT.copied(false) });
    const out = m.step('toggle', sel, state(), catalog());
    expect(out).toMatchObject({
      cmd: { kind: 'FormatChars', start: sel.start, end: sel.end, props: { font: '바탕', size: 1200, bold: true, italic: false, color: '#ff0000' } },
      more: [{ kind: 'FormatParas', props: { align: 'center', head: { kind: 'off' } } }],
      say: PAINTER_TEXT.pasted,
    });
  });

  it('섞인 값과 알 수 없는 줄 간격은 건드리지 않는다', () => {
    const m = painter();
    m.step('copy', sel, state({ bold: null, color: null }, { align: null, lineSpacing: { kind: 'other' }, head: 'outline' }), catalog());
    const out = m.step('paste', sel, state(), catalog()) as { cmd: { props: object }; more: { props: object }[] };
    expect(out.cmd.props).not.toHaveProperty('bold');
    expect(out.cmd.props).not.toHaveProperty('color');
    expect(out.more[0].props).not.toHaveProperty('align');
    expect(out.more[0].props).not.toHaveProperty('lineSpacing');
    expect(out.more[0].props).not.toHaveProperty('head');
  });

  it('넣을 수 없는 글꼴은 빼고 알린다', () => {
    const m = painter();
    m.step('copy', caret, state(), catalog());
    for (const c of [catalog({ fonts: ['돋움'] }), catalog({ fontAddable: false })]) {
      const out = m.step('paste', sel, state(), c) as { cmd: { props: object }; say: string };
      expect(out.cmd.props).not.toHaveProperty('font');
      expect(out.say).toBe(PAINTER_TEXT.noFont);
    }
  });

  it('번호·글머리표는 문서에 모양이 있을 때 수준과 함께, 없으면 뺀다', () => {
    const m = painter();
    m.step('copy', caret, state({}, { head: 'bullet', level: 2 }), catalog());
    const out = m.step('paste', sel, state(), catalog()) as { more: { props: { head?: object } }[] };
    expect(out.more.map((c) => c.props.head)).toEqual([{ kind: 'bullet', value: 3 }, { kind: 'level', value: 2 }]);
    const none = m.step('paste', sel, state(), catalog({ bullet: null })) as { more: { props: object }[] };
    expect(none.more).toHaveLength(1);
    expect(none.more[0].props).not.toHaveProperty('head');
  });

  it('기억한 것이 없거나 고른 곳이 없으면 알린다', () => {
    const m = painter();
    expect(m.step('paste', sel, state(), catalog())).toEqual({ error: PAINTER_TEXT.nothing(false) });
    expect(m.step('toggle', sel, state(), catalog())).toEqual({ error: PAINTER_TEXT.nothing(false) });
    m.step('copy', caret, state(), catalog());
    expect(m.step('paste', caret, state(), catalog())).toEqual({ error: PAINTER_TEXT.selectFirst });
  });
});
