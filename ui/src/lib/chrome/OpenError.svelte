<script lang="ts">
  // 열기 실패 카드: 시안의 호박색 테두리 카드. 단추 둘은 Enter(다른 문서 열기)·Esc(닫기).
  import { onMount } from 'svelte';
  import { failedTitle } from './openText';

  let { name, message, onopen, onclose }: { name: string; message: string; onopen?: () => void; onclose?: () => void } = $props();
  let primary = $state<HTMLButtonElement>();
  onMount(() => primary?.focus());
</script>

<section class="card" role="alert" aria-labelledby="open-error-title">
  <div class="head"><span class="dot" aria-hidden="true"></span><h2 id="open-error-title">{failedTitle(name)}</h2></div>
  <p class="msg">{message}</p>
  <div class="btns">
    <button class="ok" bind:this={primary} onclick={() => onopen?.()}><span>다른 문서 열기</span><span class="keycap">Enter</span></button>
    <button class="no" onclick={() => onclose?.()}><span>닫기</span><span class="keycap">Esc</span></button>
  </div>
</section>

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
    z-index: 3;
  }
  :global([data-theme='holo']) .card { --warn: #e08a00; background: rgba(255, 255, 255, 0.96); }
  :global([data-effects='plain']) .card { box-shadow: inset 0 0 0 1.5px var(--warn); }
  .head { display: flex; align-items: flex-start; gap: 10px; }
  .dot { flex: none; width: 10px; height: 10px; margin-top: 7px; border-radius: 50%; background: var(--warn); box-shadow: 0 0 8px var(--warn); }
  h2 { margin: 0; font-size: 18px; line-height: 1.4; font-weight: 700; letter-spacing: -0.3px; overflow-wrap: anywhere; }
  .msg { margin: 8px 0 0 20px; font-size: 14px; line-height: 22px; color: var(--sub); }
  .btns { display: flex; gap: 10px; margin: 18px 0 0 20px; flex-wrap: wrap; }
  button {
    all: unset; box-sizing: border-box;
    height: 40px; padding: 0 16px; border-radius: 14px;
    display: flex; align-items: center; gap: 9px;
    font-size: 14px; font-weight: 700; cursor: pointer;
  }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ok { background: var(--grad); color: var(--on-grad); }
  .ok .keycap { background: rgba(255, 255, 255, 0.55); }
  .no { background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap); }
</style>
