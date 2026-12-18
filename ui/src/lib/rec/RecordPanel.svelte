<script lang="ts">
  // 녹음 패널(첫 바퀴 E3a): 화면 오른쪽의 좁은 유리판. 종이를 가리지 않게 종이 밖 오른쪽에 둔다(종이 안에는 효과를 넣지 않는다).
  // 위: 녹음 표시·지난 시간·멈추기. 가운데: 받아 적은 글이 줄마다 흐른다(아래로 따라가되 위로 올려 읽는 중이면 따라가지 않는다).
  // 멈춘 뒤: 저장 알림·글 복사·닫기. Esc는 닫기(녹음 중이면 닫지 않고 한 줄 안내).
  import { tick } from 'svelte';
  import type { RecSession } from './recSession.svelte';
  import { REC_TEXT, fmtClock } from './recText';

  let { session, onclose }: { session: RecSession; onclose?: () => void } = $props();

  let box = $state<HTMLElement>();
  let scroller = $state<HTMLElement>();
  /** 맨 아래를 보고 있는가(아니면 사용자가 위로 올려 읽는 중). */
  let stick = true;

  const recording = $derived(session.state === 'recording' || session.state === 'stopping');
  const done = $derived(session.state === 'done');
  const noLines = $derived((recording || done) && session.ms >= 5000 && session.lines.length === 0);
  const clock = $derived(fmtClock(session.ms));

  /** 패널의 첫 단추에 초점을 준다. */
  export function focus(): void {
    box?.querySelector<HTMLButtonElement>('button')?.focus();
  }

  function onscroll() {
    if (!scroller) return;
    stick = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 24;
  }

  let seen = 0;
  $effect(() => {
    const n = session.lines.length;
    if (n === seen) return;
    seen = n;
    if (!stick) return;
    void tick().then(() => {
      if (scroller) scroller.scrollTop = scroller.scrollHeight;
    });
  });

  function close() {
    if (session.close()) onclose?.();
  }

  function onkeydown(e: KeyboardEvent) {
    // 한글 조합 중의 Esc는 조합을 거두는 키다. 패널 동작으로 쓰지 않는다.
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  }
</script>

<!-- 패널 안 단추가 키보드 길이다. 바깥 상자는 Esc만 받는다. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="rec glass card" bind:this={box} {onkeydown} aria-label={REC_TEXT.panelLabel} data-testid="rec-panel" data-state={session.state}>
  <header>
    {#if recording}
      <span class="dot" aria-hidden="true"></span>
      <span class="state">{REC_TEXT.recording}</span>
    {:else if session.state === 'starting'}
      <span class="state">{REC_TEXT.starting}</span>
    {:else}
      <span class="state">{REC_TEXT.panelLabel}</span>
    {/if}
    <span class="clock" data-testid="rec-clock">{clock}</span>
    {#if session.state === 'recording'}
      <button class="stop" onclick={() => void session.stop()}>{REC_TEXT.stop}</button>
    {/if}
  </header>

  {#if session.state === 'stopping'}<p class="note">{REC_TEXT.stopping}</p>{/if}
  {#if session.showConsent}<p class="consent" data-testid="rec-consent">{REC_TEXT.consent}</p>{/if}

  <div class="lines" bind:this={scroller} {onscroll} role="log" aria-live="polite" aria-label={REC_TEXT.linesLabel} tabindex="-1">
    {#each session.lines as l, i (i)}
      <p class="line"><span class="t">{fmtClock(l.startMs)}</span><span class="x">{l.text}</span></p>
    {/each}
    {#if noLines}
      <p class="empty" data-testid="rec-nolines">{REC_TEXT.noLines} <code>{REC_TEXT.noLinesCommand}</code></p>
    {/if}
  </div>

  {#if done}
    <p class="saved" data-testid="rec-saved">{REC_TEXT.saved(clock)}</p>
  {/if}
  {#if done || session.state === 'idle'}
    <div class="btns">
      {#if session.lines.length > 0}
        <button class="copy" onclick={() => void session.copy()}>{REC_TEXT.copy}</button>
      {/if}
      <button class="close" onclick={close}><span>{REC_TEXT.close}</span><span class="keycap">{REC_TEXT.closeKey}</span></button>
    </div>
  {/if}
</section>

<style>
  .rec {
    position: absolute;
    right: 16px;
    top: 84px;
    bottom: 112px;
    width: 264px;
    padding: 16px 16px 14px;
    border-radius: 22px;
    background: var(--glass-card);
    z-index: 3;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-height: 0;
  }
  header { display: flex; align-items: center; gap: 8px; }
  .state { font-size: 13px; font-weight: 700; color: var(--sub); }
  .clock { margin-left: auto; font-size: 18px; font-weight: 700; font-variant-numeric: tabular-nums; letter-spacing: -0.2px; }
  .dot { width: 10px; height: 10px; border-radius: 50%; background: var(--accent); box-shadow: 0 0 0 0 var(--accent); animation: rec-pulse 1.6s ease-out infinite; }
  @keyframes rec-pulse { 0% { box-shadow: 0 0 0 0 color-mix(in srgb, var(--accent) 55%, transparent); } 100% { box-shadow: 0 0 0 9px transparent; } }
  @media (prefers-reduced-motion: reduce) { .dot { animation: none; } }
  :global([data-effects='plain']) .dot { animation: none; }
  .consent, .note { margin: 0; font-size: 12.5px; line-height: 1.45; padding: 8px 10px; border-radius: 12px; background: var(--inset); }
  .lines { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 7px; padding: 2px 2px 2px 0; }
  .line { margin: 0; display: flex; gap: 9px; font-size: 14px; line-height: 1.45; align-items: baseline; }
  .t { flex: none; font-size: 11.5px; color: var(--sub); font-variant-numeric: tabular-nums; }
  .x { overflow-wrap: anywhere; }
  .empty { margin: 0; font-size: 13px; line-height: 1.5; color: var(--sub); }
  .empty code { font-family: inherit; font-weight: 700; color: var(--accent); }
  .saved { margin: 0; font-size: 13.5px; font-weight: 700; }
  .btns { display: flex; gap: 8px; }
  button {
    all: unset;
    box-sizing: border-box;
    height: 36px;
    padding: 0 14px;
    border-radius: 13px;
    display: flex; align-items: center; gap: 8px;
    font-size: 14px; font-weight: 700;
    cursor: pointer;
    background: var(--inset);
    box-shadow: inset 0 0 0 1px var(--keycap);
  }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .stop { margin-left: 6px; height: 32px; background: var(--grad); color: var(--on-grad); box-shadow: none; }
  .copy { background: var(--grad); color: var(--on-grad); box-shadow: none; }
  @media (max-width: 1239px) {
    .rec { top: auto; bottom: 110px; height: 300px; width: 240px; }
  }
</style>
