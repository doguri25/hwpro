// 앱이 입력 막대와 찾기 세션을 잇는 데 쓰는 조각: 탭마다 세션 묶음, Mod+F 막대 값, 모두 바꾸기 흐름.
// 화면 부품에 기대지 않는다(App.svelte가 부른다).

import type { Follower } from '../edit/editor.svelte';
import type { Backend, DocId, EditCmd, EditResult, TextPos } from '../protocol';
import { detectMode } from '../chrome/inputMode';
import { findBarValue } from './findQuery';
import { FindSession, type Timers } from './findSession.svelte';
import { forgotText, freedNotice, LEFT_NOTICE, lockedKept, nothingToReplaceNotice, replacedNotice, sameKept, STALE_NOTICE, unreadNotice, type FindTally } from './findText';

/** 탭마다 찾기 세션 하나. 탭이 닫히면(sync) 또는 문서를 다시 열면(쪽 정보가 새 배열) 옛 세션을 내린다. */
export class FindSessions {
  private map = new Map<DocId, { session: FindSession; pages: unknown }>();
  /** 세션마다 지금 곳을 이미 보여 준 찾을 말과 찾는 법. */
  private revealed = new WeakMap<FindSession, string>();

  constructor(
    private backend: Backend,
    /** 그 문서의 지금 커서 자리(첫 차례를 정한다). 모르면 null. */
    private caret: (docId: DocId) => TextPos | null,
    private timers?: Timers,
    /** 그 문서의 글 자리 하나를 뒤의 고침에 맞춰 지킨다(찾기의 지금 차례와 바꾸기에서 뺀 곳). 편집 세션이 없으면 null. */
    private follow: (docId: DocId, pos: TextPos) => Follower | null = () => null,
  ) {}

  /**
   * 그 탭의 세션(없으면 만든다). `pages`는 탭의 쪽 정보: 지난번과 다른 배열이면 문서를 다시 연 것이라(수정 번호가
   * 처음부터 다시 셀 수 있다) 옛 세션을 내리고 새로 만든다.
   */
  session(docId: DocId, pages: unknown): FindSession {
    const had = this.map.get(docId);
    if (had && had.pages === pages) return had.session;
    const lost = had ? had.session.excluded.size + had.session.freed : 0;
    had?.session.dispose();
    const session = new FindSession(this.backend, docId, () => this.caret(docId), this.timers, (pos) => this.follow(docId, pos));
    // 다른 문서가 된 것이나 같아 뺀 곳을 옮길 수 없다. 막대 글은 남아 있으니 풀렸다고 말한다.
    session.freed = lost;
    this.map.set(docId, { session, pages });
    return session;
  }

  get(docId: DocId): FindSession | undefined {
    return this.map.get(docId)?.session;
  }

  /**
   * 결과가 왔을 때 지금 곳을 보여야 하는가: 새 찾을 말의 첫 결과일 때만 true(문서가 바뀌어 다시 찾은 결과나 탭을 바꿔
   * 돌아온 것은 아니다). 찾을 말이 없어지면 잊는다(같은 말을 다시 적으면 다시 보인다).
   */
  shouldReveal(session: FindSession): boolean {
    const q = session.query;
    if (q === null) {
      this.revealed.delete(session);
      return false;
    }
    const key = JSON.stringify([q.find, q.options]);
    if (session.result === null || session.current < 0 || this.revealed.get(session) === key) return false;
    this.revealed.set(session, key);
    return true;
  }

  /** 열린 탭만 남기고 나머지 세션은 내린다. */
  sync(alive: Iterable<DocId>): void {
    const keep = new Set(alive);
    for (const [id, v] of this.map) {
      if (keep.has(id)) continue;
      v.session.dispose();
      this.map.delete(id);
    }
  }

  dispose(): void {
    this.sync([]);
  }
}

/** Mod+F가 막대에 둘 값. 이미 찾기 방식이면 그대로 두고 전체를 고른다. 아니면 '"' + (한 문단 안 선택 글), 커서는 끝. */
export function startFindValue(bar: string, selected: string | null): { value: string; selectAll: boolean } {
  if (detectMode(bar) === 'find') return { value: bar, selectAll: true };
  return { value: findBarValue(selected), selectAll: false };
}

export type ReplaceOutcome =
  | { kind: 'busy' }
  | { kind: 'stale' }
  | { kind: 'unread'; rest: string }
  | { kind: 'freed'; count: number }
  | { kind: 'nothing'; same: number; locked: number }
  | { kind: 'rejected' }
  /** 보내기 전에 탭을 떠났다. */
  | { kind: 'left' }
  | { kind: 'done'; replaced: number; same: number; locked: number; tally: FindTally; forgot: number };

/** 모두 바꾸기에 쓰는 편집 세션의 몫. */
export interface BatchEditor {
  readonly revision: number;
  /** 화면이 내려가 새 묶음을 받지 않는다. */
  readonly left: boolean;
  /** `everywhere`: 커서를 고친 곳으로 옮기지 않고 있던 글 자리에 둔다(되돌릴 때도). */
  applyBatch(cmds: EditCmd[], keep: 'everywhere'): Promise<EditResult | null>;
}

/**
 * 모두 바꾸기. 편집 세션에 밀린 입력이 다 핵심부에 닿은 뒤(`settle`)의 수정 번호로 계획한다. 낡았으면 보내지 않는다
 * (세션이 스스로 다시 찾는다). 성공하면 세션에 문서가 바뀌었다고 알린다.
 */
export async function replaceAll(session: FindSession, editor: BatchEditor, settle: () => Promise<void>): Promise<ReplaceOutcome> {
  // 앞 Enter의 모두 바꾸기가 끝나기 전에 다시 누른 Enter는 버린다(같은 곳을 두 번 보내지 않게).
  if (busy.has(session)) return { kind: 'busy' };
  busy.add(session);
  try {
    await settle();
    const plan = session.plan(editor.revision);
    const p = plan instanceof Promise ? await plan : plan;
    if (p.kind !== 'replace') return p;
    // 나머지를 이어 받는 사이 친 글이 있을 수 있다.
    if (plan instanceof Promise) await settle();
    if (editor.left) return { kind: 'left' };
    if (editor.revision !== p.revision) {
      session.docChanged(editor.revision);
      return { kind: 'stale' };
    }
    // 마지막에 고친 곳이 머리말이면 커서가 거기로 들어가 다음 글자가 모든 쪽에 찍힌다.
    const r = await editor.applyBatch(p.cmds, 'everywhere');
    if (r === null) return { kind: 'rejected' };
    session.docChanged(r.revision);
    return { kind: 'done', replaced: p.replaced, same: p.same, locked: p.locked, tally: p.tally, forgot: r.forgot ?? 0 };
  } finally {
    busy.delete(session);
  }
}
const busy = new WeakSet<FindSession>();

/** 모두 바꾸기 결과의 알림: 한 일과 못 한 일. 거절은 편집 세션의 거절 알림이 따로 뜨므로 null, 겹친 Enter도 null. */
export function replaceNotice(o: ReplaceOutcome): { did: string; missed: string } | null {
  switch (o.kind) {
    case 'stale':
      return { did: '', missed: STALE_NOTICE };
    case 'unread':
      return { did: '', missed: unreadNotice(o.rest) };
    case 'freed':
      return { did: '', missed: freedNotice(o.count) };
    case 'nothing':
      return { did: '', missed: nothingToReplaceNotice(o.same, o.locked) };
    case 'left':
      return { did: '', missed: LEFT_NOTICE };
    case 'busy':
    case 'rejected':
      return null;
    case 'done':
      return { did: replacedNotice(o.replaced, o.tally), missed: [sameKept(o.same), lockedKept(o.locked), forgotText(o.forgot)].filter(Boolean).join(' ') };
  }
}
