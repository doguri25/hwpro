<script lang="ts">
  // 끝내기 확인 카드: 앱을 끝내려는데 저장할 곳 필요·문제인 문서가 있거나(`waiting` 아님) 하던 일이 오래 걸릴 때(`waiting`:
  // 다 되면 저절로 끝난다) 화면 가운데에 뜬다(OpenError 카드 모양).
  // 처음 초점은 "취소". Esc = 취소. Tab은 카드 안에서 돈다. 닫히면 초점을 카드를 열기 전 자리로 돌려 놓는다.
  // 글을 치던 중에 뜬 기다리는 카드는 초점을 가져오지 않는다: 입력기가 늦게 넘긴 빈칸이나 Enter가 끝내기를 거두고 글에서도 빠진다.
  // 그때 Tab은 문서보다 먼저 받아 '취소'로 간다. 뒤따라 늦게 온 빈칸이 '기다리지 않고 끝내기'를 누르면 글을 잃는다.
  import { onMount } from 'svelte';
  import { trapTab } from './focusTrap';
  import { EXIT_TEXT, exitNames } from './saveText';

  let { names, waiting = false, ondiscard, oncancel }: { names: string[]; waiting?: boolean; ondiscard?: () => void | Promise<void>; oncancel?: () => void } = $props();

  let root = $state<HTMLElement>();
  let cancelBtn = $state<HTMLButtonElement>();
  let busy = $state(false);

  onMount(() => {
    const before = document.activeElement as HTMLElement | null;
    return () => {
      if (before && before.isConnected && before !== document.body) before.focus({ preventScroll: true });
    };
  });
  $effect(() => {
    if (!waiting || !document.activeElement?.matches('textarea, input')) cancelBtn?.focus();
  });

  async function discard() {
    if (busy) return;
    busy = true;
    try {
      await ondiscard?.();
    } finally {
      busy = false;
    }
  }

  /** 카드가 받는 Tab: 입력기의 것과 꾸밈 글쇠를 붙인 것(탭 바꾸기)은 아니다. */
  const plainTab = (e: KeyboardEvent) => e.key === 'Tab' && !e.isComposing && e.keyCode !== 229 && !e.ctrlKey && !e.altKey && !e.metaKey;

  function onkeydowncapture(e: KeyboardEvent) {
    if (!waiting || !plainTab(e) || root?.contains(document.activeElement)) return;
    e.preventDefault();
    e.stopPropagation();
    cancelBtn?.focus();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.defaultPrevented) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      oncancel?.();
      return;
    }
    if (plainTab(e)) trapTab(e, root);
  }
</script>

<svelte:window {onkeydown} {onkeydowncapture} />

<div data-floats class="card" tabindex="-1" bind:this={root} role="alertdialog" aria-modal="true" aria-labelledby="exit-card-title" aria-describedby="exit-card-body">
  <div class="head"><span class="dot" aria-hidden="true"></span><h2 id="exit-card-title">{waiting ? EXIT_TEXT.busyTitle : EXIT_TEXT.riskyTitle}</h2></div>
  <div id="exit-card-body">
    <p class="names">{exitNames(names)}</p>
    <p class="msg">{waiting ? EXIT_TEXT.busyBody : EXIT_TEXT.riskyBody}</p>
  </div>
  <div class="btns">
    <button class="no danger" disabled={busy} onclick={() => void discard()}>{waiting ? EXIT_TEXT.hurry : EXIT_TEXT.discard}</button>
    <button class="ok" bind:this={cancelBtn} disabled={busy} onclick={() => oncancel?.()}><span>취소</span><span class="keycap">Esc</span></button>
  </div>
</div>

<style>
  .card {
    --warn: #ffb02e;
    position: absolute;
    left: 50%; top: 240px;
    width: min(440px, calc(100vw - 48px));
    transform: translateX(-50%);
    padding: 22px 24px 20px;
    border-radius: 24px;
    background: color-mix(in srgb, var(--glass-solid) 94%, transparent);
    box-shadow: inset 0 0 0 1.5px var(--warn), var(--glass-shadow), 0 0 28px color-mix(in srgb, var(--warn) 28%, transparent);
    z-index: 9;
  }
  :global([data-theme='holo']) .card { --warn: #e08a00; background: rgba(255, 255, 255, 0.96); }
  :global([data-effects='plain']) .card { box-shadow: inset 0 0 0 1.5px var(--warn); }
  .head { display: flex; align-items: flex-start; gap: 10px; }
  .dot { flex: none; width: 10px; height: 10px; margin-top: 7px; border-radius: 50%; background: var(--warn); box-shadow: 0 0 8px var(--warn); }
  h2 { margin: 0; font-size: 18px; line-height: 1.4; font-weight: 700; letter-spacing: -0.3px; overflow-wrap: anywhere; }
  .names { margin: 8px 0 0 20px; font-size: 14px; line-height: 22px; color: var(--text); font-weight: 700; overflow-wrap: anywhere; }
  .msg { margin: 2px 0 0 20px; font-size: 14px; line-height: 22px; color: var(--sub); word-break: keep-all; }
  .btns { display: flex; gap: 10px; margin: 18px 0 0 20px; flex-wrap: wrap; }
  button {
    all: unset; box-sizing: border-box;
    height: 40px; padding: 0 16px; border-radius: 14px;
    display: flex; align-items: center; gap: 9px;
    font-size: 14px; font-weight: 700; cursor: pointer;
  }
  button:disabled { opacity: 0.55; cursor: default; }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ok { background: var(--grad); color: var(--on-grad); }
  .ok .keycap { background: rgba(255, 255, 255, 0.55); }
  .no { background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap); }
</style>
