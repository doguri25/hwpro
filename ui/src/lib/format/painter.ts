// 서식 복사(한컴의 Alt+C): 커서 자리의 글자·문단 모양을 핵심부에 기억시켰다가(`doc_copy_format`) 고른 곳에 그대로
// 입힌다(`PasteFormat`). 모양의 값은 화면이 모른다: 여기는 기억시켰는지와 알릴 말만 안다.
import type { EditCmd, LeftOut, TextPos } from '../protocol';
import { isEmptySel, type FormatSel } from './formatCmds';

export type PainterAct = 'toggle' | 'copy' | 'paste';

/** 글꼴 이름은 둘까지만 말한다(언어가 일곱이다). */
const NAMES_MAX = 2;
const KIND: Record<Exclude<LeftOut['kind'], 'font'>, string> = { head: '글머리표·번호', tabs: '탭', border: '테두리', object: '차트나 OLE 개체' };

function leftText(left: readonly LeftOut[]): string {
  const fonts = left.flatMap((x) => (x.kind === 'font' ? [x.name] : []));
  const more = fonts.length > NAMES_MAX ? ` 외 ${fonts.length - NAMES_MAX}개` : '';
  const others = left.flatMap((x) => (x.kind === 'font' ? [] : [KIND[x.kind]]));
  return [...(fonts.length > 0 ? [`글꼴 ${fonts.slice(0, NAMES_MAX).join('·')}${more}`] : []), ...others].join(', ');
}

export const PAINTER_TEXT = {
  copied: (mac: boolean) => `서식을 기억했습니다. 바꿀 곳을 고르고 다시 ${mac ? 'Option' : 'Alt'}+C`,
  /** 커서에서 켜기만 하고 아직 글을 치지 않은 모양은 문서에 없다. */
  notTyped: '켜기만 하고 아직 글을 치지 않은 모양은 뺐습니다',
  nothing: (mac: boolean) => `기억한 서식이 없습니다. 아무것도 고르지 않고 ${mac ? 'Option' : 'Alt'}+C를 눌러 먼저 기억해 주세요.`,
  selectFirst: '서식을 입힐 곳을 먼저 골라 주세요.',
  pasted: '서식을 입혔습니다',
  leftOut: (left: readonly LeftOut[]) => `이 문서에 없는 것은 뺐습니다(${leftText(left)})`,
  unread: '지금 자리의 서식을 읽지 못했습니다.',
} as const;

export type PainterStep = { copy: true } | { error: string } | { cmd: EditCmd };

export class FormatPainter {
  /** 핵심부에 기억시켰는가. 문서를 넘나들며 하나만 기억한다. */
  holds = false;

  constructor(private mac: boolean) {}

  /** `sel`이 비었으면(커서) `toggle`은 기억, 아니면 입히기. */
  step(act: PainterAct, sel: FormatSel): PainterStep {
    if (act === 'copy' || (act === 'toggle' && isEmptySel(sel))) return { copy: true };
    if (!this.holds) return { error: PAINTER_TEXT.nothing(this.mac) };
    if (isEmptySel(sel)) return { error: PAINTER_TEXT.selectFirst };
    return { cmd: { kind: 'PasteFormat', start: sel.start, end: sel.end } };
  }

  /** 고른 칸들에 입힌다: 칸마다의 명령을 한 묶음으로. */
  cells(ranges: readonly { from: TextPos; to: TextPos }[]): { error: string } | { cmds: EditCmd[] } {
    if (!this.holds) return { error: PAINTER_TEXT.nothing(this.mac) };
    return { cmds: ranges.map(({ from, to }) => ({ kind: 'PasteFormat', start: from, end: to })) };
  }

  copied(notTyped: boolean): string {
    this.holds = true;
    const text = PAINTER_TEXT.copied(this.mac);
    return notTyped ? `${text}. ${PAINTER_TEXT.notTyped}` : text;
  }

  pasted(result: { leftOut?: readonly LeftOut[] }): string {
    return result.leftOut ? `${PAINTER_TEXT.pasted}. ${PAINTER_TEXT.leftOut(result.leftOut)}` : PAINTER_TEXT.pasted;
  }
}
