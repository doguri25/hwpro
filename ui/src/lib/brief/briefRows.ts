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
 * 답을 받을 때의 기한 `olds`가 저마다 지금 목록 `dues`의 몇째인가. 없거나 가릴 수 없으면 -1: 할 일이 남의 기한에 붙어 보이느니 제 줄로
 * 떨어지는 편이 낫다. 문서가 그대로면 자리가 답이다. 바뀌었으면 이렇게 본다.
 *
 * - 기한의 수가 그대로이고, 날짜들이나 날짜를 뺀 둘째 줄들이 차례대로 모두 같으면 같은 차례의 것이 그 기한이다.
 * - 아니면 날짜를 뺀 둘째 줄이 그때도 지금도 하나뿐인 것이 그 기한이다. `제출 기한`이 여럿인 표에서는 이것으로 모르므로, 지우기만 했거나
 *   더하기만 했을 때(한쪽이 다른 쪽에 차례대로 들어 있다) 날짜까지 보아 하나뿐인 것을 고른다.
 * - 어느 쪽이든 날짜가 달라졌으면 붙이지 않는다.
 *
 * `olds`에는 할 일이 붙지 않은 살펴볼 날짜가 없다(핵심부가 주지 않는다). 그래서 수와 차례는 기한끼리만 견준다.
 */
export function matchDues(olds: readonly DocDue[], dues: readonly DocDue[], changed: boolean): number[] {
  if (!changed) return olds.map((o) => dues.findIndex((d) => inOrder(d, o) === 0));
  const rest = (d: DocDue) => d.label.split(d.text).join('');
  const full = (d: DocDue) => `${d.text}\n${d.label}`;
  const once = (key: (d: DocDue) => string, o: DocDue) => [olds, dues].every((list) => list.filter((x) => key(x) === key(o)).length === 1);
  const within = (few: DocDue[], many: DocDue[]) => many.reduce((k, d) => (k < few.length && full(few[k]) === full(d) ? k + 1 : k), 0) === few.length;
  const [was, now] = [olds, dues].map((list) => list.filter((d) => d.sure).sort(inOrder));
  const kept = was.length === now.length && (was.every((o, i) => o.text === now[i].text) || was.every((o, i) => rest(o) === rest(now[i])));
  const one = within(now, was) || within(was, now) ? [rest, full] : [rest];
  return olds.map((o) => {
    const key = one.find((k) => once(k, o));
    const it = o.sure && kept ? now[was.indexOf(o)] : key && dues.find((d) => key(d) === key(o));
    return it && it.text === o.text && it.sure === o.sure ? dues.indexOf(it) : -1;
  });
}

/**
 * 카드의 줄. 기한(문서 차례) → 기한에 붙지 않은 할 일(근거를 찾은 것 먼저) → 살펴볼 날짜 → AI 줄. 규칙이 찾은 날짜는 하나도 빠지지 않고,
 * AI의 날짜는 규칙의 것을 바꾸지 않는다. `dues`는 기한이 앞에 온다. `changed`: 답을 받은 뒤 문서가 바뀌었는가.
 */
export function briefRows(dues: readonly DocDue[], brief: DocBrief | null, changed: boolean): BriefRow[] {
  const rows = dues.map((due) => ({ kind: 'due' as const, due, asks: [] as BriefAsk[], other: false }));
  const loose: BriefRow[] = [];
  const own = (ask: BriefAsk) => (ask.grounded && ask.ruled && ask.due) || null;
  // 한 기한에 할 일이 여럿일 수 있다.
  const olds = [...(brief?.asks ?? []).flatMap((a) => own(a) ?? []), ...(brief?.others ?? [])].filter((d, i, all) => all.findIndex((x) => inOrder(x, d) === 0) === i);
  const found = matchDues(olds, dues, changed);
  const rowOf = (due: DocDue) => found[olds.findIndex((o) => inOrder(o, due) === 0)];
  for (const ask of brief?.asks ?? []) {
    const due = own(ask);
    const i = due ? rowOf(due) : -1;
    if (i >= 0) rows[i].asks.push(ask);
    else loose.push({ kind: 'ask', ask });
  }
  for (const due of brief?.others ?? []) {
    const i = rowOf(due);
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
