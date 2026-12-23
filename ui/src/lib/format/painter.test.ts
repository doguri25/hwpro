import { describe, expect, it } from 'vitest';
import type { TextPos } from '../protocol';
import { FormatPainter, PAINTER_TEXT } from './painter';

const p = (offset: number): TextPos => ({ section: 0, para: 0, offset, cell: [] });
const caret = { start: p(1), end: p(1) };
const sel = { start: p(0), end: p(3) };

describe('서식 복사', () => {
  it('고르지 않고 누르면 기억하고, 고른 채 누르면 명령 하나로 입힌다', () => {
    const m = new FormatPainter(false);
    expect(m.step('toggle', caret)).toEqual({ copy: true });
    expect(m.step('copy', sel)).toEqual({ copy: true });
    expect(m.copied(false)).toBe(PAINTER_TEXT.copied(false));
    expect(m.step('toggle', sel)).toEqual({ cmd: { kind: 'PasteFormat', start: sel.start, end: sel.end } });
    expect(m.step('paste', caret)).toEqual({ error: PAINTER_TEXT.selectFirst });
  });

  it('기억한 것이 없으면 알린다', () => {
    const m = new FormatPainter(true);
    for (const act of ['paste', 'toggle'] as const) expect(m.step(act, sel)).toEqual({ error: PAINTER_TEXT.nothing(true) });
    expect(m.cells([{ from: p(0), to: p(2) }])).toEqual({ error: PAINTER_TEXT.nothing(true) });
  });

  it('고른 칸마다 명령 하나씩, 빈 칸도 넣는다', () => {
    const m = new FormatPainter(false);
    m.copied(false);
    expect(m.cells([{ from: p(0), to: p(2) }, { from: p(0), to: p(0) }])).toEqual({
      cmds: [{ kind: 'PasteFormat', start: p(0), end: p(2) }, { kind: 'PasteFormat', start: p(0), end: p(0) }],
    });
  });

  it('아직 치지 않은 모양을 뺀 것을 알린다', () => {
    expect(new FormatPainter(false).copied(true)).toContain(PAINTER_TEXT.notTyped);
  });

  it('이 문서에 없어 뺀 것을 말한다', () => {
    const m = new FormatPainter(false);
    expect(m.pasted({})).toBe('서식을 입혔습니다');
    expect(m.pasted({ leftOut: [{ kind: 'font', name: '가체' }, { kind: 'head' }] })).toBe('서식을 입혔습니다. 이 문서에 없는 것은 뺐습니다(글꼴 가체, 글머리표·번호)');
    expect(m.pasted({ leftOut: [...'가나다'].map((name) => ({ kind: 'font' as const, name })) })).toContain('(글꼴 가·나 외 1개)');
    expect(m.pasted({ leftOut: [{ kind: 'tabs' }, { kind: 'border' }] })).toContain('(탭, 테두리)');
  });
});
