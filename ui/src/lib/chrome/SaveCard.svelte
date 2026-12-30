<script lang="ts">
  import { COPY_TEXT } from './copyText';
  // 알약 아래에 열리는 작은 카드: 저장 상태 글, 이유, 그리고 "받은 원본으로 되돌리기"(확인 한 번)와 "다른 곳에 저장".
  // Esc나 카드·상태 단추 밖을 누르면 닫는다. 초점을 상태 단추로 돌려 놓는 일은 연 쪽(DocPills)이 한다.
  import { tick, type Snippet } from 'svelte';

  let {
    id,
    title,
    detail,
    why = '',
    attention = false,
    canRevert,
    canSaveAs,
    canCopy = false,
    saveLabel = '다른 곳에 저장',
    anchor,
    extra,
    onrevert,
    onsaveas,
    oncopy,
    onclose,
  }: {
    id: string;
    title: string;
    detail: string | null;
    /** 이 카드를 연 까닭. 맨 앞에 적는다. */
    why?: string;
    attention?: boolean;
    canRevert: boolean;
    canSaveAs: boolean;
    /** "사본으로 저장" 단추. */
    canCopy?: boolean;
    /** 저장 단추 글(없으면 지금 글). 이름 없는 새 문서는 `이름 정하기`. */
    saveLabel?: string;
    /** 이 카드를 연 상태 단추. 이것을 누르는 것은 "바깥"이 아니다(단추가 스스로 여닫는다). */
    anchor?: HTMLElement | null;
    /** 이유 글 아래에 덧붙는 것(바뀐 곳). */
    extra?: Snippet;
    onrevert?: () => void | Promise<void>;
    onsaveas?: () => void | Promise<void>;
    oncopy?: () => void | Promise<void>;
    /** `pressed`: 바깥을 눌러 닫았다. 초점은 누른 곳의 것이다. */
    onclose?: (pressed?: boolean) => void;
  } = $props();

  let confirming = $state(false);
  let busy = $state(false);
  let confirmBtn = $state<HTMLButtonElement>();
  let root = $state<HTMLElement>();

  async function ask() {
    confirming = true;
    await tick();
    confirmBtn?.focus();
  }

  async function run(fn?: () => void | Promise<void>) {
    if (busy) return;
    busy = true;
    try {
      await fn?.();
    } finally {
      busy = false;
      onclose?.();
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape' || e.defaultPrevented) return;
    e.preventDefault();
    // 확인 중이면 먼저 확인만 거두고, 한 번 더 누르면 카드를 닫는다.
    if (confirming) confirming = false;
    else onclose?.();
  }

  function onpointerdown(e: PointerEvent) {
    const t = e.target as Node | null;
    if (!t || root?.contains(t) || anchor?.contains(t)) return;
    onclose?.(true);
  }
</script>

<svelte:window {onkeydown} {onpointerdown} />

<section {id} bind:this={root} class="savecard glass card" class:attention aria-label="저장 상태">
  <h3>{title}</h3>
  {#if why}<p class="ask">{why}</p>{/if}
  {#if detail}<p class="detail">{detail}</p>{/if}
  {@render extra?.()}
  {#if confirming}
    <p class="ask" role="alert">지금 고친 내용은 보관함에 남고 파일은 받은 원본으로 돌아갑니다. 되돌릴까요?</p>
    <div class="btns">
      <button class="ok" bind:this={confirmBtn} disabled={busy} onclick={() => void run(onrevert)}>되돌리기</button>
      <button class="no" disabled={busy} onclick={() => (confirming = false)}>취소</button>
    </div>
  {:else if canRevert || canSaveAs || canCopy}
    <div class="btns">
      {#if canSaveAs}<button class="ok" disabled={busy} onclick={() => void run(onsaveas)}>{saveLabel}</button>{/if}
      {#if canCopy}<button class="no" disabled={busy} onclick={() => void run(oncopy)}>{COPY_TEXT.button}</button>{/if}
      {#if canRevert}<button class="no" disabled={busy} onclick={() => void ask()}>받은 원본으로 되돌리기</button>{/if}
    </div>
  {/if}
</section>

<style>
  .savecard {
    --warn: #ffb02e;
    position: absolute;
    top: 42px;
    left: 0;
    z-index: 7;
    width: 300px;
    max-width: calc(100vw - 58px);
    padding: 14px 16px 14px;
    border-radius: 18px;
    background: var(--glass-pill);
  }
  :global([data-theme='holo']) .savecard { --warn: #e08a00; }
  .savecard.attention::before { background: var(--warn); padding: 1.5px; }
  h3 { margin: 0; font-size: 14px; font-weight: 700; letter-spacing: -0.2px; }
  .detail, .ask { margin: 6px 0 0; font-size: 12px; line-height: 19px; color: var(--sub); overflow-wrap: anywhere; }
  .ask { color: var(--text); }
  .btns { display: flex; gap: 8px; margin-top: 12px; flex-wrap: wrap; }
  button {
    all: unset;
    box-sizing: border-box;
    height: 32px;
    padding: 0 13px;
    border-radius: 11px;
    display: flex;
    align-items: center;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  button:disabled { opacity: 0.55; cursor: default; }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ok { background: var(--grad); color: var(--on-grad); }
  .no { background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap); }
</style>
