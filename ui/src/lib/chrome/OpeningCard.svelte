<script module lang="ts">
  /** 빠른 문서가 깜빡이지 않게, 이 시간이 지나기 전에는 아무것도 그리지 않는다. */
  export const SHOW_AFTER_MS = 2000;
</script>

<script lang="ts">
  // 여는 중 카드.
  import type { OpenStage } from '../protocol';
  import { openingStageText } from './openText';

  let { name, elapsedMs, stage, oncancel }: { name: string; elapsedMs: number; stage: OpenStage; oncancel?: () => void } = $props();
  const visible = $derived(elapsedMs >= SHOW_AFTER_MS);
  const seconds = $derived(Math.floor(elapsedMs / 1000));
</script>

{#if visible}
  <section class="card" aria-label="문서 여는 중">
    <div class="bar" aria-hidden="true"><i></i></div>
    <div role="status"><h2>큰 문서를 여는 중입니다<span aria-hidden="true">· {seconds}초</span></h2></div>
    <p class="name" title={name}>{name}</p>
    <p class="stage">{openingStageText(stage)}</p>
    <button class="cancel" onclick={() => oncancel?.()}><span>취소</span><span class="keycap">Esc</span></button>
  </section>
{/if}

<style>
  .card {
    position: absolute;
    left: 50%; top: 240px;
    width: min(380px, calc(100vw - 48px));
    transform: translateX(-50%);
    padding: 24px 26px 22px;
    border-radius: 24px;
    background: var(--glass-card);
    box-shadow: var(--glass-shadow);
    text-align: center;
    z-index: 3;
  }
  :global([data-effects='full']) .card { -webkit-backdrop-filter: blur(14px); backdrop-filter: blur(14px); }
  .bar { height: 5px; border-radius: 3px; background: var(--inset); overflow: hidden; margin-bottom: 20px; }
  .bar i { display: block; width: 38%; height: 100%; border-radius: 3px; background: var(--grad); animation: slide 1.6s ease-in-out infinite; }
  @keyframes slide { 0% { margin-left: -38%; } 100% { margin-left: 100%; } }
  h2 { margin: 0; font-size: 19px; font-weight: 700; letter-spacing: -0.3px; }
  h2 span { margin-left: 0.45em; color: var(--sub); font-weight: 400; font-variant-numeric: tabular-nums; }
  .name { margin: 10px 0 0; font-size: 13px; color: var(--sub); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .stage { margin: 4px 0 0; font-size: 12px; color: var(--sub); }
  .cancel {
    all: unset; box-sizing: border-box;
    margin-top: 18px; height: 38px; padding: 0 16px; border-radius: 14px;
    display: inline-flex; align-items: center; gap: 9px;
    font-size: 14px; font-weight: 700;
    background: var(--inset); box-shadow: inset 0 0 0 1px var(--keycap);
    cursor: pointer;
  }
  .cancel:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  /* 움직임 줄이기: 막대를 멈추고 가득 채운 줄로 둔다. */
  @media (prefers-reduced-motion: reduce) { .bar i { width: 100%; animation: none; opacity: 0.5; } }
  :global([data-effects='calm']) .bar i, :global([data-effects='plain']) .bar i { width: 100%; opacity: 0.5; }
</style>
