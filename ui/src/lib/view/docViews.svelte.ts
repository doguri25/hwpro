// 문서 보기를 띄우고 내리는 때를 정한다(App이 쓴다). 탭을 바꾸면 그 문서의 보기를 숨기고, 남은 일(줄에 선 글쇠·누르기·복사·
// 붙여넣기, 줄 밖의 그림 넣기 따위)을 다 하면 내린다. 그 사이 돌아오면 살려 둔 것을 다시 보인다. 그래서 하던 일이 탭을 바꾸지
// 않은 때와 똑같이 끝난다. 남은 일이 없으면 곧바로 내린다(보기는 지금 탭의 것 하나뿐이다).
import { untrack } from 'svelte';
import type { DocTab } from '../docs/docs.svelte';
import { drained, drainedAll } from '../edit/editor.svelte';
import type { DocId } from '../protocol';

/** 숨은 보기의 문서가 이만큼 아무 답도 없으면 멈춘 것으로 본다. */
const STALL_MS = 30_000;
export const STUCK_TEXT = '하던 일이 끝나지 않아 남은 일을 그만두었습니다. 문서를 확인해 주세요.';

/** 문서 보기(DocView)가 내놓는 것. */
export interface LiveView {
  /** 하는 일이 없다: 지금 내려도 잃는 것이 없다. */
  atRest(): boolean;
  /** 하던 일을 다 하면 풀린다. */
  rest(): Promise<void>;
  /** 남은 일을 버린다(멈춰 버렸다). */
  abandon(): void;
  /** 바꾸는 중인 사진을 그만둔다. */
  quitPictures(): void;
  settle(force?: boolean): Promise<void>;
  settleForExit(): Promise<void>;
}

/** 이 화면이 문서를 그릴 수 있는가(여는 중·열지 못함·다시 여는 중이 아니다). */
const drawable = (t: DocTab): boolean => t.status.state === 'ready' && !!t.pages;

export class DocViews<V extends LiveView> {
  /** 떠 있는 보기(`bind:this`). 내려가면 null이다. */
  readonly live = $state<Record<DocId, V | null | undefined>>({});
  /** 띄운 뒤 아직 내리지 않은 문서. */
  private up = $state.raw<readonly DocId[]>([]);
  /** 숨어서 남은 일을 하는 문서와, 그것이 끝나는(내리거나 다시 보이는) 약속. */
  private readonly hidden = new Map<DocId, { done: Promise<void>; end: () => void }>();
  /** 문서마다 받은 답의 수: 나아가고 있는지 본다. */
  private readonly answers = new Map<DocId, number>();

  /** 그릴 탭(탭 차례 그대로): 지금 탭과, 숨어서 남은 일을 하는 탭. */
  readonly shown: DocTab[] = $derived.by(() => this.store.tabs.filter((t) => drawable(t) && (t.docId === this.store.activeId || this.up.includes(t.docId))));

  /** `onstuck`: 멈춰 버려 남은 일을 버렸다. */
  constructor(
    private readonly store: { readonly tabs: DocTab[]; readonly activeId: DocId | null },
    private readonly onstuck: (docId: DocId) => void,
    private readonly stallMs = STALL_MS,
  ) {
    $effect(() => {
      const ids = this.shown.map((t) => t.docId);
      const on = this.store.activeId;
      untrack(() => {
        // 닫혔거나 다시 여는 문서는 잊는다: 다시 열려도 숨은 채 뜨지 않는다.
        if (ids.length !== this.up.length || ids.some((id, i) => this.up[i] !== id)) this.up = ids;
        for (const [id, h] of this.hidden) if (id === on || !ids.includes(id)) h.end();
        for (const id of ids) if (id !== on && !this.hidden.has(id)) void this.leave(id);
      });
    });
  }

  /** 지금 탭의 보기. */
  get active(): V | undefined {
    const id = this.store.activeId;
    return (id !== null && this.live[id]) || undefined;
  }

  /** 문서의 답을 세는 백엔드. 보기에는 이것을 넘긴다. */
  watched<B extends object>(backend: B): B {
    return new Proxy(backend, {
      get: (target, k) => {
        const f = Reflect.get(target, k) as unknown;
        if (typeof f !== 'function') return f;
        return (...args: unknown[]) => {
          const r: unknown = f.apply(target, args);
          if (r instanceof Promise && typeof args[0] === 'string') {
            const id = args[0];
            const count = () => void this.answers.set(id, (this.answers.get(id) ?? 0) + 1);
            r.then(count, count);
          }
          return r;
        };
      },
    });
  }

  private async leave(id: DocId): Promise<void> {
    const v = this.live[id];
    if (!v || v.atRest()) return this.drop(id);
    let end = () => {};
    const done = new Promise<void>((r) => (end = r));
    const h = { done, end: () => (this.hidden.delete(id), end()) };
    this.hidden.set(id, h);
    const over = Promise.race([v.rest().catch(() => {}), done]);
    for (let was = this.answers.get(id); ; ) {
      let timer: ReturnType<typeof setTimeout> | undefined;
      const late = new Promise<true>((r) => (timer = setTimeout(() => r(true), this.stallMs)));
      const stopped = await Promise.race([over, late]);
      clearTimeout(timer);
      if (this.hidden.get(id) !== h) return; // 돌아왔거나 닫혔다
      const now = this.answers.get(id);
      if (stopped && now !== was) {
        was = now;
        continue;
      }
      if (stopped) {
        v.abandon();
        this.onstuck(id);
      }
      this.drop(id);
      return h.end();
    }
  }

  private drop(id: DocId): void {
    this.up = this.up.filter((x) => x !== id);
  }

  /**
   * 저장·닫기·되돌리기 전에: 그 문서의 화면 쪽 고침을 모두 핵심부에 보낸다. 보이는 문서면 조합을 확정하고 줄을 비우고, 숨어서
   * 남은 일을 하는 문서면 다 하고 내려갈 때까지, 내려간 편집 세션이 있으면 그것이 다 보낼 때까지 기다린다.
   */
  async settle(docId: DocId, force: boolean): Promise<void> {
    const h = this.hidden.get(docId);
    if (h) await h.done;
    await this.live[docId]?.settle(force);
    await drained(docId);
  }

  /** 앱 끝내기 마무리: 보이는 보기의 조합 확정과 줄 비우기, 숨은 보기와 내려간 세션이 남은 일을 다 하기. 하나가 못 해도 나머지는 한다. */
  async settleForExit(): Promise<void> {
    // 바꾸는 중인 사진은 기다리지 않는다: 친 글은 이미 핵심부에 있다.
    for (const v of Object.values(this.live)) (v as V | null | undefined)?.quitPictures();
    await Promise.allSettled([this.active?.settleForExit(), ...[...this.hidden.values()].map((h) => h.done)]);
    // 그 사이 다시 보인 것이 있으면 그것까지.
    await this.active?.settle(true).catch(() => {});
    await drainedAll();
  }
}
