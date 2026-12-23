// 서식 복사(한컴의 Alt+C): 커서 자리의 글자·문단 모양을 기억했다가 고른 곳에 입힌다. 지금 있는 `FormatChars`·
// `FormatParas`만 쓰고 한 묶음으로 보내 되돌리기 한 번이다. 섞인 값(`null`)은 건드리지 않는다.
import type { CharProps, DocCatalog, EditCmd, FormatState, HeadKind, ParaProps } from '../protocol';
import { isEmptySel, type FormatSel } from './formatCmds';

export type PainterAct = 'toggle' | 'copy' | 'paste';

export const PAINTER_TEXT = {
  copied: (mac: boolean) => `서식을 기억했습니다. 바꿀 곳을 고르고 다시 ${mac ? 'Option' : 'Alt'}+C`,
  nothing: (mac: boolean) => `기억한 서식이 없습니다. 아무것도 고르지 않고 ${mac ? 'Option' : 'Alt'}+C를 눌러 먼저 기억해 주세요.`,
  selectFirst: '서식을 입힐 곳을 먼저 골라 주세요.',
  pasted: '서식을 입혔습니다.',
  noFont: '서식을 입혔습니다. 글꼴은 이 문서에 넣을 수 없어 뺐습니다.',
  unread: '지금 자리의 서식을 읽지 못했습니다.',
} as const;

interface Look {
  chars: CharProps;
  paras: ParaProps;
  head: HeadKind | null;
  level: number | null;
}

const CHAR_KEYS = ['font', 'size', 'bold', 'italic', 'underline', 'color', 'spacing', 'ratio'] as const;
const PARA_KEYS = ['align', 'lineSpacing', 'indent', 'marginLeft', 'marginRight', 'spaceBefore', 'spaceAfter'] as const;

function lookOf(state: FormatState): Look {
  const chars: Record<string, unknown> = {};
  for (const k of CHAR_KEYS) if (state.chars[k] !== null) chars[k] = state.chars[k];
  const paras: Record<string, unknown> = {};
  for (const k of PARA_KEYS) {
    const v = state.paras[k];
    if (v !== null && !(typeof v === 'object' && v.kind === 'other')) paras[k] = v;
  }
  return { chars, paras, head: state.paras.head, level: state.paras.level };
}

export type PainterStep =
  | { copied: string }
  | { error: string }
  | { cmd: EditCmd; more: EditCmd[]; say: string };

export class FormatPainter {
  /** 문서를 넘나들며 하나만 기억한다. */
  private look: Look | null = null;

  constructor(private mac: boolean) {}

  /** `sel`이 비었으면(커서) `toggle`은 기억, 아니면 입히기. */
  step(act: PainterAct, sel: FormatSel, state: FormatState | null, catalog: DocCatalog | null): PainterStep {
    if (act === 'copy' || (act === 'toggle' && isEmptySel(sel))) {
      if (!state) return { error: PAINTER_TEXT.unread };
      this.look = lookOf(state);
      return { copied: PAINTER_TEXT.copied(this.mac) };
    }
    const look = this.look;
    if (!look) return { error: PAINTER_TEXT.nothing(this.mac) };
    if (isEmptySel(sel)) return { error: PAINTER_TEXT.selectFirst };
    const { start, end } = sel;
    const chars: CharProps = { ...look.chars };
    // 핵심부가 거절할 글꼴(바꿀 수 없는 문서, 후보에 없는 이름)은 뺀다.
    const noFont = chars.font != null && (catalog?.fontAddable === false || (catalog !== null && !catalog.fonts.includes(chars.font)));
    if (noFont) delete chars.font;
    const paras: ParaProps = { ...look.paras };
    const levels: EditCmd[] = [];
    if (look.head === 'none') paras.head = { kind: 'off' };
    else if (look.head === 'bullet' || look.head === 'number') {
      const id = look.head === 'bullet' ? catalog?.bullet : catalog?.numbering;
      if (id != null) {
        paras.head = { kind: look.head, value: id };
        if (look.level !== null) levels.push({ kind: 'FormatParas', start, end, props: { head: { kind: 'level', value: look.level } } });
      }
    }
    return {
      cmd: { kind: 'FormatChars', start, end, props: chars },
      more: [{ kind: 'FormatParas', start, end, props: paras }, ...levels],
      say: noFont ? PAINTER_TEXT.noFont : PAINTER_TEXT.pasted,
    };
  }
}
