// 서식 복사(한컴의 Alt+C): 커서 자리의 글자·문단 모양을 기억했다가 고른 곳에 입힌다. 지금 있는 `FormatChars`·
// `FormatParas`만 쓰고 한 묶음으로 보내 되돌리기 한 번이다. 섞인 값(`null`)은 건드리지 않는다.
// 값을 명령으로 짓는 곳은 `build` 하나다("이 자리의 모양을 그대로" 명령이 생기면 거기만 바꾼다).
import {
  INDENT_MAX_HU, LEVEL_MAX, LINE_PCT_MAX, MARGIN_MAX_HU, RATIO_MAX, RATIO_MIN, SIZE_MAX_HU, SIZE_MIN_HU, SPACING_MAX, SPACING_MIN,
  type CharProps, type DocCatalog, type EditCmd, type FormatState, type HeadKind, type ParaProps, type TextPos,
} from '../protocol';
import { isEmptySel, type FormatSel } from './formatCmds';

export type PainterAct = 'toggle' | 'copy' | 'paste';

export const PAINTER_TEXT = {
  copied: (mac: boolean) => `서식을 기억했습니다. 바꿀 곳을 고르고 다시 ${mac ? 'Option' : 'Alt'}+C`,
  nothing: (mac: boolean) => `기억한 서식이 없습니다. 아무것도 고르지 않고 ${mac ? 'Option' : 'Alt'}+C를 눌러 먼저 기억해 주세요.`,
  selectFirst: '서식을 입힐 곳을 먼저 골라 주세요.',
  pasted: '서식을 입혔습니다',
  noFont: '글꼴은 이 문서에 넣을 수 없어 뺐습니다',
  outOfRange: (names: readonly string[]) => `범위를 벗어난 ${names.join('·')}은 뺐습니다`,
  /** 잠긴 문단 수를 바르게 셀 수 없을 때. */
  lockedSome: '잠긴 문단은 그대로 두었습니다.',
  nothingFits: '기억한 서식 가운데 이 곳에 입힐 수 있는 값이 없습니다.',
  unread: '지금 자리의 서식을 읽지 못했습니다.',
} as const;

interface Look {
  chars: CharProps;
  paras: ParaProps;
  head: HeadKind | null;
  level: number | null;
  /** 핵심부가 받지 않는 범위라 담지 않은 값의 이름. */
  left: string[];
}

const within = (lo: number, hi: number) => (v: unknown) => typeof v === 'number' && v >= lo && v <= hi;
const margin = within(0, MARGIN_MAX_HU);
/** 값마다 핵심부가 받는 범위(벗어난 값 하나로 묶음 전체가 거절되지 않게 뺀다). */
const CHAR_KEYS: [keyof CharProps, string, ((v: unknown) => boolean)?][] = [
  ['font', '글꼴'], ['size', '크기', within(SIZE_MIN_HU, SIZE_MAX_HU)], ['bold', '굵게'], ['italic', '기울임'], ['underline', '밑줄'], ['color', '색'],
  ['spacing', '자간', within(SPACING_MIN, SPACING_MAX)], ['ratio', '장평', within(RATIO_MIN, RATIO_MAX)],
];
const PARA_KEYS: [keyof ParaProps & keyof FormatState['paras'], string, ((v: unknown) => boolean)?][] = [
  ['align', '정렬'],
  ['lineSpacing', '줄 간격', (v) => { const l = v as { kind: string; value: number }; return l.value <= (l.kind === 'percent' ? LINE_PCT_MAX : SIZE_MAX_HU); }],
  ['indent', '들여쓰기', within(-INDENT_MAX_HU, INDENT_MAX_HU)], ['marginLeft', '왼쪽 여백', margin], ['marginRight', '오른쪽 여백', margin],
  ['spaceBefore', '문단 위 간격', margin], ['spaceAfter', '문단 아래 간격', margin],
];

function lookOf(state: FormatState): Look {
  const left: string[] = [];
  const pick = (from: object, keys: typeof CHAR_KEYS | typeof PARA_KEYS): Record<string, unknown> => {
    const out: Record<string, unknown> = {};
    for (const [k, name, fits] of keys) {
      const v = (from as Record<string, unknown>)[k];
      if (v === null || v === undefined || (typeof v === 'object' && (v as { kind: string }).kind === 'other')) continue;
      if (fits && !fits(v)) left.push(name);
      else out[k] = v;
    }
    return out;
  };
  const { head, level } = state.paras;
  return { chars: pick(state.chars, CHAR_KEYS), paras: pick(state.paras, PARA_KEYS), head, level, left };
}

export type PainterStep =
  | { copied: string }
  | { error: string }
  | { cmd: EditCmd; more: EditCmd[]; say: string };

export class FormatPainter {
  /** 문서를 넘나들며 하나만 기억한다. */
  private look: Look | null = null;

  constructor(private mac: boolean) {}

  get holds(): boolean {
    return this.look !== null;
  }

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
    const { cmds, say } = this.build(look, sel.start, sel.end, catalog);
    const [cmd, ...more] = cmds;
    return cmd ? { cmd, more, say } : { error: PAINTER_TEXT.nothingFits };
  }

  /** 고른 칸들에 입힌다: 칸마다의 명령을 한 묶음으로. 글 없는 칸에는 문단 모양만. */
  cells(ranges: readonly { from: TextPos; to: TextPos }[], catalog: DocCatalog | null): { error: string } | { cmds: EditCmd[]; say: string } {
    const look = this.look;
    if (!look) return { error: PAINTER_TEXT.nothing(this.mac) };
    let say: string = PAINTER_TEXT.pasted;
    const cmds = ranges.flatMap(({ from, to }) => {
      const built = this.build(look, from, to, catalog);
      say = built.say;
      return isEmptySel({ start: from, end: to }) ? built.cmds.filter((c) => c.kind !== 'FormatChars') : built.cmds;
    });
    return cmds.length > 0 ? { cmds, say } : { error: PAINTER_TEXT.nothingFits };
  }

  /** 기억한 모양을 `start`~`end`에 입히는 명령들과 알릴 말. */
  private build(look: Look, start: TextPos, end: TextPos, catalog: DocCatalog | null): { cmds: EditCmd[]; say: string } {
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
        if (look.level !== null && look.level < LEVEL_MAX) levels.push({ kind: 'FormatParas', start, end, props: { head: { kind: 'level', value: look.level } } });
      }
    }
    const cmds: EditCmd[] = [];
    if (Object.keys(chars).length > 0) cmds.push({ kind: 'FormatChars', start, end, props: chars });
    if (Object.keys(paras).length > 0) cmds.push({ kind: 'FormatParas', start, end, props: paras });
    cmds.push(...levels);
    const say = [PAINTER_TEXT.pasted, noFont ? PAINTER_TEXT.noFont : null, look.left.length > 0 ? PAINTER_TEXT.outOfRange(look.left) : null]
      .filter((x) => x !== null)
      .join('. ');
    return { cmds, say };
  }
}
