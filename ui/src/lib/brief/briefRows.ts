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

/** 두 기한을 문서 차례대로 견준다. 같은 자리면 0. */
function inOrder(a: DocDue, b: DocDue): number {
  const path = ({ start: p }: DocDue) => [p.section, p.para, p.cell.length, ...p.cell.flatMap((c) => [c.control, c.cell, c.para]), p.offset];
  const [x, y] = [path(a), path(b)];
  const i = x.findIndex((n, k) => n !== y[k]);
  return i < 0 ? 0 : x[i] - y[i];
}

/**
 * 답을 받을 때의 기한 `due`가 지금 목록 `dues`의 몇째인가. 없으면 -1. `olds`는 그때의 기한 모두(`due`도 든다).
 *
 * 날짜와 둘째 줄이 모두 같은 것이 먼저다. 없으면 같은 문단의 다른 글을 고친 것일 수 있어 날짜만 같은 것에서 찾되, 다른 기한의 짝인 줄과
 * 기한인지 살펴볼 날짜인지가 달라진 줄은 뺀다. 같은 것이 여럿이면 수가 그대로일 때 문서 차례대로 짝짓는다. 수가 달라졌으면 어느 것이
 * 없어졌는지 모르므로 제자리에 남은 것만 받는다. 할 일이 남의 기한에 붙어 보이느니 제 줄로 떨어지는 편이 낫다.
 */
export function matchDue(dues: readonly DocDue[], due: DocDue, olds: readonly DocDue[] = [due]): number {
  const same = (a: DocDue, b: DocDue) => a.text === b.text && a.label === b.label;
  const alike = (a: DocDue, b: DocDue) => a.text === b.text && a.sure === b.sure;
  const here = (d: DocDue) => inOrder(d, due) === 0;
  const far = (d: DocDue) => apart(d.start, due.start);
  /** 그때의 기한들(`due`도 든다)과 지금의 기한들. 둘 다 같은 조건으로 골랐다. */
  const pair = (was: DocDue[], now: DocDue[]): DocDue | undefined => {
    if (was.length === now.length) return now.sort(inOrder)[was.sort(inOrder).findIndex(here)];
    return was.length === 1 ? now.sort((a, b) => far(a) - far(b))[0] : undefined;
  };
  const exact = dues.filter((d) => same(d, due));
  const found =
    exact.length > 0
      ? (pair(olds.filter((o) => same(o, due)), exact) ?? exact.find(here))
      : pair(olds.filter((o) => alike(o, due) && !dues.some((d) => same(d, o))), dues.filter((d) => alike(d, due) && !olds.some((o) => same(o, d))));
  return found ? dues.indexOf(found) : -1;
}

/**
 * 카드의 줄. 기한(문서 차례) → 기한에 붙지 않은 할 일(근거를 찾은 것 먼저) → 살펴볼 날짜 → AI 줄. 규칙이 찾은 날짜는 하나도 빠지지 않고,
 * AI의 날짜는 규칙의 것을 바꾸지 않는다. `dues`는 기한이 앞에 온다.
 */
export function briefRows(dues: readonly DocDue[], brief: DocBrief | null): BriefRow[] {
  const rows = dues.map((due) => ({ kind: 'due' as const, due, asks: [] as BriefAsk[], other: false }));
  const loose: BriefRow[] = [];
  const own = (ask: BriefAsk) => (ask.grounded && ask.ruled && ask.due) || null;
  // 한 기한에 할 일이 여럿일 수 있다.
  const olds = [...(brief?.asks ?? []).flatMap((a) => own(a) ?? []), ...(brief?.others ?? [])].filter((d, i, all) => all.findIndex((x) => inOrder(x, d) === 0) === i);
  for (const ask of brief?.asks ?? []) {
    const due = own(ask);
    const i = due ? matchDue(dues, due, olds) : -1;
    if (i >= 0) rows[i].asks.push(ask);
    else loose.push({ kind: 'ask', ask });
  }
  for (const due of brief?.others ?? []) {
    const i = matchDue(dues, due, olds);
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
