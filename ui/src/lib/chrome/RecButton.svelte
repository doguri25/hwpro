<script lang="ts">
  // 입력 막대의 녹음 단추: 한 번 누르면 바로 녹음하고, 녹음 중에는 그 자리가 멈추기·파형·지난 시간이 된다.
  // 눌러도 편집면의 초점·고른 글·한글 조합이 남는다(누르는 순간의 기본 동작을 막는다, UpdatePill과 같은 길).
  import { onMount } from 'svelte';
  import { REC_TEXT } from '../rec/recText';
  import type { Voice } from '../rec/voice.svelte';
  import { barHeight, watchLook } from '../rec/voiceLook';

  let {
    time = '',
    starting = false,
    keys = REC_TEXT.barKeys,
    voice = null,
    onclick,
  }: {
    /** 녹음 중이면 지난 시간('00:12'). 비어 있으면 녹음 중이 아니다. */
    time?: string;
    /** 마이크를 여는 중. */
    starting?: boolean;
    /** 도움말에 적을 글쇠(이 컴퓨터에 맞춘 것). */
    keys?: string;
    /** 파형이 볼 목소리 크기. */
    voice?: Voice | null;
    onclick?: () => void;
  } = $props();

  const BARS = 11;
  let still = $state(false);
  onMount(() => watchLook((s) => (still = s)));
  const label = $derived(time ? REC_TEXT.barStop : starting ? REC_TEXT.starting : REC_TEXT.barStart);
</script>

<button
  type="button"
  class="recbtn"
  class:on={!!time}
  aria-label={label}
  aria-disabled={starting}
  title="{label} ({keys})"
  data-testid="rec-button"
  onmousedown={(e) => e.preventDefault()}
  onclick={() => { if (!starting) onclick?.(); }}
>
  {#if time}
    <span class="chip" data-testid="rec-chip">
      <span class="stop" aria-hidden="true"><i></i></span>
      {#if voice}
        <span class="wave" class:still aria-hidden="true">
          <!-- 새 소리가 오른쪽에서 나와 왼쪽으로 흐른다. -->
          {#each { length: BARS }, i}<i style:transform="scaleY({(0.14 + 0.86 * barHeight(voice.levels, BARS - 1 - i, still)).toFixed(3)})"></i>{/each}
        </span>
      {/if}
      <span class="sr-only">{`${REC_TEXT.recording} `}</span><span class="time">{time}</span>
    </span>
  {:else if starting}
    <i class="spin" aria-hidden="true"></i>
  {:else}
    <svg viewBox="0 0 20 20" width="19" height="19" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round">
      <rect x="7" y="2.4" width="6" height="9.6" rx="3" fill="currentColor" stroke="none" />
      <path d="M4.2 9.6a5.8 5.8 0 0 0 11.6 0M10 15.4v2.4M7.2 17.8h5.6" />
    </svg>
  {/if}
</button>

<style>
  .recbtn {
    all: unset; box-sizing: border-box; flex: none;
    height: 34px; min-width: 34px; border-radius: 17px;
    display: grid; place-items: center;
    color: var(--accent); background: var(--inset);
    cursor: pointer; white-space: nowrap;
  }
  .recbtn:hover { background: color-mix(in srgb, var(--accent) 22%, var(--inset)); }
  .recbtn:focus-visible { outline: 2px solid var(--text); outline-offset: 2px; }
  .recbtn[aria-disabled='true'] { cursor: default; }
  .recbtn.on { box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 55%, transparent); }
  .chip { display: flex; align-items: center; gap: 8px; padding: 0 12px 0 4px; position: relative; }
  .stop { width: 26px; height: 26px; border-radius: 50%; background: var(--grad-diag); display: grid; place-items: center; }
  .stop i { width: 9px; height: 9px; border-radius: 2.5px; background: var(--on-grad); }
  .wave { display: flex; align-items: center; gap: 2px; height: 22px; }
  .wave i { width: 3px; height: 100%; border-radius: 1.5px; background: var(--accent); }
  .wave.still i { transition: transform 0.1s linear; }
  .time { font-size: 13px; font-weight: 700; color: var(--text); font-variant-numeric: tabular-nums; }
  .spin { width: 18px; height: 18px; border-radius: 50%; border: 2px solid color-mix(in srgb, var(--accent) 28%, transparent); border-top-color: var(--accent); animation: rec-spin 0.8s linear infinite; }
  @keyframes rec-spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
  :global([data-effects='plain']) .spin { animation: none; }
</style>
