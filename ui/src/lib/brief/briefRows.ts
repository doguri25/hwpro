// 공문 카드의 줄: 규칙이 찾은 기한에 AI가 정리한 할 일을 붙인다. 순수한 계산만 한다.
import type { BriefAsk, DocBrief, DocDue, TextPos } from '../protocol';

export type BriefRow =
  /** 규칙이 찾은 날짜(`due.sure`가 거짓이면 살펴볼 날짜)와 거기 붙은 할 일. `other`: AI가 할 일을 붙이지 않은 기한. */
  | { kind: 'due'; due: DocDue; asks: BriefAsk[]; other: boolean }
  /** 규칙이 찾은 날짜에 붙지 않는 할 일: 기한을 적지 않았거나, AI만 찾은 기한이거나, 근거를 찾지 못했다. */
  | { kind: 'ask'; ask: BriefAsk }
  /** AI로 정리하기. */
  | { kind: 'ai' };

/** 두 자리의 거리. 다른 구역이나 다른 칸이면 아주 멀다. */
export function apart(a: TextPos, b: TextPos): number {
  const far = a.section !== b.section || JSON.stringify(a.cell) !== JSON.stringify(b.cell) ? 1e12 : 0;
  return far + Math.abs(a.para - b.para) * 1e6 + Math.abs(a.offset - b.offset);
}

/** `due`와 같은 날짜의 차례. 둘째 줄까지 같은 것을 먼저, 여럿이면 가장 가까운 것. 없으면 -1. */
export function matchDue(dues: readonly DocDue[], due: DocDue): number {
  const near = (same: (d: DocDue) => boolean) =>
    dues.reduce((best, d, i) => (same(d) && (best < 0 || apart(d.start, due.start) < apart(dues[best].start, due.start)) ? i : best), -1);
  const exact = near((d) => d.text === due.text && d.label === due.label);
  return exact >= 0 ? exact : near((d) => d.text === due.text);
}

/**
 * 카드의 줄. 기한(문서 차례) → 기한에 붙지 않은 할 일(근거를 찾은 것 먼저) → 살펴볼 날짜 → AI 줄. 규칙이 찾은 날짜는 하나도 빠지지 않고,
 * AI의 날짜는 규칙의 것을 바꾸지 않는다. `dues`는 기한이 앞에 온다.
 */
export function briefRows(dues: readonly DocDue[], brief: DocBrief | null): BriefRow[] {
  const rows = dues.map((due) => ({ kind: 'due' as const, due, asks: [] as BriefAsk[], other: false }));
  const loose: BriefRow[] = [];
  for (const ask of brief?.asks ?? []) {
    const i = ask.grounded && ask.ruled && ask.due ? matchDue(dues, ask.due) : -1;
    if (i >= 0) rows[i].asks.push(ask);
    else loose.push({ kind: 'ask', ask });
  }
  for (const due of brief?.others ?? []) {
    const i = matchDue(dues, due);
    if (i >= 0 && rows[i].asks.length === 0) rows[i].other = true;
  }
  const grounded = (r: BriefRow) => r.kind === 'ask' && r.ask.grounded;
  return [
    ...rows.filter((r) => r.due.sure),
    ...loose.filter(grounded),
    ...loose.filter((r) => !grounded(r)),
    ...rows.filter((r) => !r.due.sure),
    { kind: 'ai' },
  ];
}
