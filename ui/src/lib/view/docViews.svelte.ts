// 문서 보기를 띄우고 내리는 때를 정한다(App이 쓴다). 탭을 바꾸면 그 문서의 보기를 숨기고, 남은 일(줄에 선 글쇠·누르기·복사·
// 붙여넣기, 줄 밖의 그림 넣기 따위)을 다 하면 내린다. 그 사이 돌아오면 살려 둔 것을 다시 보인다. 그래서 하던 일이 탭을 바꾸지
// 않은 때와 똑같이 끝난다. 남은 일이 없으면 곧바로 내린다(보기는 지금 탭의 것 하나뿐이다).
import { untrack } from 'svelte';
import type { DocTab } from '../docs/docs.svelte';
import { stopWaiting } from '../edit/copies';
import { drained, drainingDocs } from '../edit/editor.svelte';
import type { DocId } from '../protocol';

/** 문서가 이만큼 아무 답도 없으면 늦는 것으로 본다. */
const STALL_MS = 30_000;
/** 끝내기 마무리가 다른 문서의 복사를 기다리는 붙여넣기를 이만큼 뒤에 놓아준다(뒤에 친 글이 끝내기의 5초 안에 들어가게). */
const PASTE_WAIT_MS = 3_000;
/** 새 버전을 깔기 전에 하던 일을 이만큼 기다린다. */
const FINISH_MS = 4_500;
/** 숨은 문서의 일이 늦을 때의 알림. */
export const STUCK_TEXT = '하던 일이 아직 끝나지 않았습니다. 끝나는 대로 이어서 합니다.';
/** 되돌리기를 그만둔 까닭(닫기는 확인 카드가 묻는다). */
export const LATE_TEXT = '하던 일이 아직 끝나지 않아 되돌리지 않았습니다. 끝난 뒤 다시 해 주세요.';

/** 문서 보기(DocView)가 내놓는 것. */
export interface LiveView {
  /** 하는 일이 없다: 지금 내려도 잃는 것이 없다. */
  atRest(): boolean;
  /** 하던 일을 다 하면 풀린다. */
  rest(): Promise<void>;
  /** 사용자가 시킨 일(고치기, 복사)이 남았다. 커서 옮기기만이면 false. */
  owes(): boolean;
  holds(): boolean;
  /** 바꾸는 중인 사진을 그만둔다. */
  quitPictures(): void;
  settle(force?: boolean, commit?: boolean): Promise<void>;
  settleForExit(): Promise<void>;
}

/** 이 화면이 문서를 그릴 수 있는가(여는 중·열지 못함·다시 여는 중이 아니다). */
const drawable = (t: DocTab): boolean => t.status.state === 'ready' && !!t.pages;

export class DocViews<V extends LiveView> {
  /** 떠 있는 보기(`bind:this`). 내려가면 null이다. */
  readonly live = $state<Record<DocId, V | null | undefined>>({});
  /** 띄운 뒤 아직 내리지 않은 문서. */
  private up = $state.raw<readonly DocId[]>([]);
  /** 숨어서 남은 일을 하는 문서와, 그것이 끝나는(내리거나 다시 보이는) 약속. `told`: 늦는다는 말을 이미 했다. */
  private readonly hidden = new Map<DocId, { done: Promise<void>; end: () => void; told: boolean }>();
  /** 닫기·되돌리기가 기다리는 중인 문서: 늦으면 그쪽이 제 말로 알린다. */
  private readonly awaited: DocId[] = [];
  /** 문서마다 받은 답의 수: 나아가고 있는지 본다. */
  private readonly answers = new Map<DocId, number>();

  /** 그릴 탭(탭 차례 그대로): 지금 탭과, 숨어서 남은 일을 하는 탭. */
  readonly shown: DocTab[] = $derived.by(() => this.store.tabs.filter((t) => drawable(t) && (t.docId === this.store.activeId || this.up.includes(t.docId))));

  /** `onlate`: 숨은 문서의 일이 늦는다(떠날 때마다 한 번). */
  constructor(
    private readonly store: { readonly tabs: DocTab[]; readonly activeId: DocId | null },
    private readonly onlate: (docId: DocId) => void,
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

  /**
   * `p`가 끝나면 true. 그 문서가 `stallMs` 동안 아무 답도 하지 않으면 false. 핵심부는 문서마다 한 번에 한 일만 하므로(PDF 만들기는
   * 1분을 넘기도 한다) false라고 멈춘 것은 아니다: 줄에 남은 일은 버리지 않는다.
   */
  private async ends(id: DocId, p: Promise<unknown>): Promise<boolean> {
    for (;;) {
      const was = this.answers.get(id);
      let timer: ReturnType<typeof setTimeout> | undefined;
      const late = new Promise<false>((r) => (timer = setTimeout(() => r(false), this.stallMs)));
      const ended = await Promise.race([p.then(() => true as const), late]).finally(() => clearTimeout(timer));
      if (ended || this.answers.get(id) === was) return ended;
    }
  }

  private async leave(id: DocId): Promise<void> {
    const v = this.live[id];
    if (!v || v.atRest()) return this.drop(id);
    let end = () => {};
    const done = new Promise<void>((r) => (end = r));
    const h = { done, end: () => (this.hidden.delete(id), end()), told: false };
    this.hidden.set(id, h);
    const over = Promise.race([v.rest().catch(() => {}), done]);
    // 늦으면 한 번 알리고 계속 기다린다. 사용자가 시킨 일이 없으면(들렀다 떠났다) 말하지 않는다.
    if (!(await this.ends(id, over)) && this.hidden.get(id) === h && v.owes() && !h.told && !this.awaited.includes(id)) this.onlate(id);
    await over;
    if (this.hidden.get(id) !== h) return; // 돌아왔거나 닫혔다
    this.drop(id);
    h.end();
  }

  private drop(id: DocId): void {
    this.up = this.up.filter((x) => x !== id);
  }

  /**
   * 저장·닫기·되돌리기 전에: 그 문서의 화면 쪽 고침을 모두 핵심부에 보낸다. 보이는 문서면 조합을 확정하고 줄을 비우고, 숨어서
   * 남은 일을 하는 문서면 다 하고 내려갈 때까지, 내려간 편집 세션이 있으면 그것이 다 보낼 때까지 기다린다. `force`(닫기·되돌리기)는
   * 문서가 한도까지 답하지 않으면 던진다: 닫기는 확인 카드로 묻고 되돌리기는 하지 않는다. 남은 일은 그대로 이어진다. `commit`이
   * false면 조합하고 있는 글자를 두고 줄만 비운다(닫기를 누른 뒤에도 이어 치고 있다).
   */
  async settle(docId: DocId, force: boolean, commit = true): Promise<void> {
    const all = this.settled(docId, force, commit);
    if (!force) return all;
    this.awaited.push(docId);
    const ended = await this.ends(docId, all).finally(() => void this.awaited.splice(this.awaited.indexOf(docId), 1));
    if (ended) return all;
    const h = this.hidden.get(docId);
    if (h) h.told = true;
    throw new Error(LATE_TEXT);
  }

  private async settled(docId: DocId, force: boolean, commit: boolean): Promise<void> {
    const h = this.hidden.get(docId);
    if (h) await h.done;
    await this.live[docId]?.settle(force, commit);
    await drained(docId);
  }

  /** 사용자가 시킨 일이 아직 핵심부에 닿지 않았다. */
  owes(docId: DocId): boolean {
    return !!this.live[docId]?.owes() || drainingDocs().includes(docId);
  }

  /** 그런 문서들(앱 끝내기가 더 기다릴지 묻는다). 저장하지 않고 닫은 문서는 세지 않는다. */
  owing(): DocId[] {
    return this.store.tabs.map((t) => t.docId).filter((id) => this.owes(id));
  }

  /** 닫기 전에 끝나야 하는 일이 남았다(`settle`이 기다리는 것). */
  holds(docId: DocId): boolean {
    return !!this.live[docId]?.holds() || drainingDocs().includes(docId);
  }

  /**
   * 앱 끝내기 마무리: 보이는 보기의 조합 확정과 줄 비우기, 숨은 보기와 열린 문서의 내려간 세션이 남은 일을 다 하기. 하나가 못
   * 해도 나머지는 한다.
   */
  async settleForExit(): Promise<void> {
    // 바꾸는 중인 사진은 기다리지 않는다: 친 글은 이미 핵심부에 있다.
    for (const v of Object.values(this.live)) (v as V | null | undefined)?.quitPictures();
    const release = setTimeout(stopWaiting, PASTE_WAIT_MS);
    try {
      await Promise.allSettled([this.active?.settleForExit(), ...[...this.hidden.values()].map((h) => h.done)]);
      // 그 사이 다시 보인 것이 있으면 그것까지.
      await this.active?.settle(true).catch(() => {});
      await Promise.all(this.store.tabs.map((t) => drained(t.docId)));
    } finally {
      clearTimeout(release);
    }
  }

  /** 새 버전을 깔거나 앱을 옮기기 전의 마무리. 한도 안에 다 했으면 true. */
  async finish(): Promise<boolean> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<void>((r) => (timer = setTimeout(r, FINISH_MS)));
    await Promise.race([this.settleForExit(), late]).finally(() => clearTimeout(timer));
    return this.owing().length === 0;
  }
}
