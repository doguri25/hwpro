// 찾은 곳 하나를 문서가 고쳐진 뒤에도 알아보게 지키는 것(지금 차례, 바꾸기에서 뺀 곳). 번호는 앞에서 하나가 생기거나 없어지면 밀린다.

import type { Follower } from '../edit/editor.svelte';
import type { TextPos } from '../protocol';

/** 핵심부 doc_key(caret.rs:117)와 같은 문서 순서: [구역, 문단, (1, 컨트롤, 칸, 문단)*, 0, 글자]. */
function docKey(p: TextPos): number[] {
  const key = [p.section, p.para];
  for (const s of p.cell) key.push(1, s.control, s.cell, s.para);
  key.push(0, p.offset);
  return key;
}

/** 같은 자리면 같은 글. */
export const placeKey = (p: TextPos): string => docKey(p).join();

/** 핵심부 doc_key(caret.rs:117)와 같은 문서 순서. */
export function docOrder(a: TextPos, b: TextPos): number {
  const x = docKey(a);
  const y = docKey(b);
  const n = Math.min(x.length, y.length);
  for (let i = 0; i < n; i++) if (x[i] !== y[i]) return x[i] - y[i];
  return x.length - y.length;
}

/** 글 자리 하나를 뒤의 고침에 맞춰 지킨다(`EditorSession.follow`). 편집 세션이 없으면 null. */
export type Follow = (pos: TextPos) => Follower | null;

export class FindMark {
  /** 낱말의 앞과 첫 글자 뒤. 낱말 바로 앞에 친 글은 낱말만 밀고 그 앞의 자리는 밀지 않아 둘을 함께 지킨다. */
  private readonly ends: (Follower | null)[];

  /** `start`: 마지막으로 안 낱말의 시작. */
  constructor(public start: TextPos, follow: Follow) {
    this.ends = [follow(start), follow({ ...start, offset: start.offset + 1 })];
  }

  /** 지금 낱말이 시작하는 자리(지워졌으면 있던 곳). 셈할 수 없는 고침이 끼었으면 null. */
  at(): TextPos | null {
    const [before, first] = this.ends.map((f) => f?.at() ?? null);
    if (!before || !first) return null;
    return docOrder(first, before) > 0 ? { ...first, offset: Math.max(0, first.offset - 1) } : before;
  }

  release(): void {
    for (const f of this.ends) f?.release();
  }
}
