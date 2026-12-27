<script lang="ts">
  // 닫기 확인 카드: 저장되지 않은 고침이 있는 탭을 닫으려 할 때 그 알약 아래에 열린다(SaveCard와 같은 모양).
  // 처음 초점은 "다른 곳에 저장"(있으면) 아니면 "취소" — 위험한 단추에 처음 초점을 두지 않는다.
  // Esc = 취소. Tab은 카드 안에서 돈다. 초점을 알약으로 돌려 놓는 일은 연 쪽(DocPills)이 한다. `quiet`(그 문서에 치고 있다)면
  // 초점을 가져오지 않는다: 치던 글이 단추로 간다.
  import { onMount } from 'svelte';
  import { trapTab } from './focusTrap';

  let {
    id,
    title,
    detail,
    canSaveAs,
    saveLabel = '다른 곳에 저장',
    discardLabel = '저장하지 않고 닫기',
    quiet = false,
    onsaveas,
    ondiscard,
    oncancel,
  }: {
    id: string;
    title: string;
    detail: string;
    canSaveAs: boolean;
    /** 저장 단추 글(없으면 지금 글). 숨기려면 `canSaveAs = false`. */
    saveLabel?: string;
    /** 버리고 닫는 단추 글(없으면 지금 글, null이면 그 단추를 보이지 않는다). */
    discardLabel?: string | null;
    quiet?: boolean;
    onsaveas?: () => void | Promise<void>;
    ondiscard?: () => void;
    oncancel?: () => void;
  } = $props();

  let busy = $state(false);
  let root = $state<HTMLElement>();
  let saveBtn = $state<HTMLButtonElement>();
  let cancelBtn = $state<HTMLButtonElement>();

  onMount(() => {
    if (!quiet) (canSaveAs ? saveBtn : cancelBtn)?.focus();
  });

  async function saveAs() {
    if (busy) return;
    busy = true;
    try {
      await onsaveas?.();
    } finally {
      busy = false;
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.defaultPrevented) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!busy) oncancel?.();
      return;
    }
    if (root?.contains(document.activeElement)) trapTab(e, root);
  }
</script>

<svelte:window {onkeydown} />

<div data-floats
  {id}
  tabindex="-1"
  bind:this={root}
  class="closecard glass card"
  role="alertdialog"
  aria-labelledby="{id}-title"
  aria-describedby="{id}-detail"
>
  <h3 id="{id}-title">{title}</h3>
  <p class="detail" id="{id}-detail">{detail}</p>
  <div class="btns">
    {#if canSaveAs}<button class="ok" bind:this={saveBtn} disabled={busy} onclick={() => void saveAs()}>{saveLabel}</button>{/if}
    {#if discardLabel !== null}<button class="no danger" disabled={busy} onclick={() => ondiscard?.()}>{discardLabel}</button>{/if}
    <button class="no" bind:this={cancelBtn} disabled={busy} onclick={() => oncancel?.()}>취소</button>
  </div>
</div>

<style>
  .closecard {
    --warn: #ffb02e;
    position: absolute;
    top: 42px;
    left: 0;
    z-index: 8;
    width: 320px;
    max-width: calc(100vw - 58px);
    padding: 14px 16px 14px;
    border-radius: 18px;
    background: var(--glass-pill);
  }
  :global([data-theme='holo']) .closecard { --warn: #e08a00; }
  .closecard::before { background: var(--warn); padding: 1.5px; }
  h3 { margin: 0; font-size: 14px; font-weight: 700; letter-spacing: -0.2px; }
  .detail { margin: 6px 0 0; font-size: 12px; line-height: 19px; color: var(--sub); overflow-wrap: anywhere; }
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
  .danger { color: var(--text); }
</style>
