<script lang="ts">
  // 녹음 패널(첫 바퀴 E3a): 화면 오른쪽의 좁은 유리판. 종이를 가리지 않게 종이 밖 오른쪽에 둔다(종이 안에는 효과를 넣지 않는다).
  // 위: 녹음 표시·지난 시간·멈추기. 가운데: 받아 적은 글이 줄마다 흐른다(아래로 따라가되 위로 올려 읽는 중이면 따라가지 않는다).
  // 멈춘 뒤: 저장 알림·요약하기(E3)·글 복사·닫기. 받아 적기가 덜 끝났으면 한 줄로 알리고 "요약하기"는 끝난 뒤에 뜬다. Esc는 닫기(녹음 중이면 닫지 않고 한 줄 안내).
  // 요약 카드 따위가 위에 함께 뜨면(`compact`) 아래쪽으로 줄어 겹치지 않는다.
  // 멈춘 뒤에는 받아 적은 줄이 단추다(H1): 누르면 그 줄 시작에서 0.3초 앞부터 소리가 나고, 나오는 줄이 밝아진다(`aria-current`).
  // 다시 누르거나 Esc면 소리만 멈춘다(패널은 그대로). 녹음 중에는 누를 수 없고, 패널이 닫히면 소리도 멈춘다.
  import { onDestroy, tick } from 'svelte';
  import type { RecSession } from './recSession.svelte';
  import { lineAt, playFrom, type RecPlayer } from './player.svelte';
  import { REC_TEXT, fmtClock } from './recText';
  import { SUMMARY_TEXT } from './summaryText';

  let {
    session,
    onclose,
    onsummarize,
    summaryNotice = false,
    compact = false,
    player = null,
  }: {
    session: RecSession;
    onclose?: () => void;
    /** "요약하기"(E3). 없으면(요약 카드가 떠 있을 때 포함) 단추를 보이지 않는다. */
    onsummarize?: (recId: string) => void;
    /** 요약을 아직 한 번도 보내지 않았다: 단추 옆에 무엇을 보내는지 적는다. */
    summaryNotice?: boolean;
    /** 다른 카드와 함께 떠 있다: 아래쪽으로 줄인다. */
    compact?: boolean;
    /** 줄을 눌러 듣기(H1). 없으면 줄은 그냥 글이다. */
    player?: RecPlayer | null;
  } = $props();

  let box = $state<HTMLElement>();
  let scroller = $state<HTMLElement>();
  /** 맨 아래를 보고 있는가(아니면 사용자가 위로 올려 읽는 중). */
  let stick = true;

  const recording = $derived(session.state === 'recording' || session.state === 'stopping');
  const done = $derived(session.state === 'done');
  const noLines = $derived((recording || done) && !session.finishing && session.ms >= 5000 && session.lines.length === 0);
  const clock = $derived(fmtClock(session.ms));
  /** 요약할 수 있는 녹음(멈췄고 받아 적기가 끝났고 글이 있다). */
  const summarizable = $derived(done && !session.finishing && onsummarize && session.info?.hasTranscript ? session.info.recId : null);

  /** 소리를 틀 수 있는 녹음 번호: 멈춘 뒤의 그 녹음. 녹음 중(여는 중·멈추는 중 포함)에는 없다. */
  const playId = $derived(player && done && !recording ? (session.info?.recId ?? null) : null);
  const recBusy = $derived(recording || session.state === 'starting');
  /** 지금 나오는 줄(이 패널의 녹음일 때). 없으면 -1. */
  const nowLine = $derived(player?.playing && player.playing.recId === playId ? lineAt(session.lines, player.playing.ms) : -1);

  /** 줄을 누른다: 나오는 줄이면 멈추고, 아니면 그 줄 시작에서 0.3초 앞부터 튼다. */
  function press(i: number) {
    const l = session.lines[i];
    if (!player || playId === null || !l) return;
    if (nowLine === i) player.stop();
    else void player.play(playId, playFrom(l.startMs));
  }

  // 나오는 줄이 바뀌면 보이는 자리로 따라간다(사용자가 위로 올려 읽는 중이어도 나오는 줄은 보이게).
  $effect(() => {
    const i = nowLine;
    if (i < 0) return;
    void tick().then(() => scroller?.querySelectorAll<HTMLElement>('.line')[i]?.scrollIntoView?.({ block: 'nearest' }));
  });

  // 패널이 닫히면(그리고 이 패널이 튼 소리가 있으면) 소리도 멈춘다.
  onDestroy(() => player?.stop());

  /** 패널의 첫 단추에 초점을 준다. */
  export function focus(): void {
    box?.querySelector<HTMLButtonElement>('button')?.focus();
  }

  /** 멈추기. 단추가 사라지며 초점을 잃었으면(그사이 다른 곳을 누르지 않았으면) "요약하기"에 둔다. */
  async function stop() {
    if (!(await session.stop())) return;
    await tick();
    const a = document.activeElement;
    if (a && a !== document.body && !box?.contains(a)) return;
    box?.querySelector<HTMLButtonElement>('button.summarize')?.focus();
  }

  /** 잠깐 밝힌 줄(요약 카드의 근거 시각을 눌렀을 때). */
  let lit = $state<number | null>(null);
  let litTimer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(litTimer));

  /** 그 줄로 굴려 가 잠깐 밝힌다. */
  export function showLine(i: number): void {
    const el = scroller?.querySelectorAll<HTMLElement>('.line')[i];
    if (!scroller || !el) return;
    stick = false;
    scroller.scrollTop += el.getBoundingClientRect().top - scroller.getBoundingClientRect().top - (scroller.clientHeight - el.offsetHeight) / 2;
    lit = i;
    clearTimeout(litTimer);
    litTimer = setTimeout(() => (lit = null), 1800);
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
      // 소리가 나오는 중이면 소리만 멈춘다. 한 번 더 누르면 닫힌다.
      if (player?.playing) player.stop();
      else close();
    }
  }
</script>

<!-- 패널 안 단추가 키보드 길이다. 바깥 상자는 Esc만 받는다. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="rec glass card" class:compact bind:this={box} {onkeydown} aria-label={REC_TEXT.panelLabel} data-testid="rec-panel" data-state={session.state}>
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
      <button class="stop" onclick={() => void stop()}>{REC_TEXT.stop}</button>
    {/if}
  </header>

  {#if session.state === 'stopping'}<p class="note">{REC_TEXT.stopping}</p>{/if}
  <!-- 멈춘 뒤 자리가 모자라면(줄어든 모양, 또는 같은 말이 든 요약 안내가 뜰 때) 접는다. -->
  {#if session.showConsent && !(done && (compact || (summarizable && summaryNotice)))}<p class="consent" data-testid="rec-consent">{REC_TEXT.consent}</p>{/if}

  <div class="lines" bind:this={scroller} {onscroll} role="log" aria-live="polite" aria-label={REC_TEXT.linesLabel} tabindex="-1">
    {#each session.lines as l, i (i)}
      {#if player}
        <button
          class="line"
          class:lit={lit === i}
          class:now={nowLine === i}
          aria-current={nowLine === i ? 'true' : undefined}
          disabled={recBusy || playId === null}
          title={recBusy ? REC_TEXT.playBlocked : REC_TEXT.playHint}
          onclick={() => press(i)}
        ><span class="t">{fmtClock(l.startMs)}</span><span class="x">{l.text}</span></button>
      {:else}
        <p class="line" class:lit={lit === i}><span class="t">{fmtClock(l.startMs)}</span><span class="x">{l.text}</span></p>
      {/if}
    {/each}
    {#if noLines}
      <p class="empty" data-testid="rec-nolines">{REC_TEXT.noLines} <code>{REC_TEXT.noLinesCommand}</code></p>
    {/if}
  </div>

  {#if done && !compact}
    <p class="saved" data-testid="rec-saved">{REC_TEXT.saved(clock)}</p>
  {/if}
  {#if session.finishing}<p class="note" role="status" data-testid="rec-finishing">{REC_TEXT.finishing}</p>{/if}
  {#if done || session.state === 'idle'}
    {#if summarizable && summaryNotice}<p class="note" data-testid="summary-notice">{SUMMARY_TEXT.notice}</p>{/if}
    <div class="btns">
      {#if summarizable}
        <button class="summarize" onclick={() => onsummarize?.(summarizable)}>{SUMMARY_TEXT.summarize}</button>
      {/if}
      {#if session.lines.length > 0}
        <button class="copy" class:main={!summarizable && !compact} onclick={() => void session.copy()}>{REC_TEXT.copy}</button>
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
  .lines { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 7px; padding: 4px 5px 4px 4px; }
  .line { margin: 0; display: flex; gap: 9px; font-size: 14px; line-height: 1.45; align-items: baseline; border-radius: 7px; transition: background-color 0.3s, box-shadow 0.3s; }
  /* 줄이 단추일 때(H1): 글 모양은 그대로 두고 안쪽 여백만 조금 준다(밝힌 테두리가 잘리지 않게 목록 여백도 맞췄다). */
  button.line {
    all: unset; box-sizing: border-box; width: 100%; margin: 0; padding: 2px 4px; cursor: pointer;
    display: flex; gap: 9px; font-size: 14px; line-height: 1.45; align-items: baseline; border-radius: 7px; transition: background-color 0.3s, box-shadow 0.3s;
  }
  button.line:disabled { cursor: default; opacity: 0.7; }
  button.line:disabled.now { opacity: 1; }
  .line.now, .line.lit { background: color-mix(in srgb, var(--accent) 24%, transparent); box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 24%, transparent); }
  @media (prefers-reduced-motion: reduce) { .line { transition: none; } }
  .t { flex: none; font-size: 11.5px; color: var(--sub); font-variant-numeric: tabular-nums; }
  .x { overflow-wrap: anywhere; }
  .empty { margin: 0; font-size: 13px; line-height: 1.5; color: var(--sub); }
  .empty code { font-family: inherit; font-weight: 700; color: var(--accent); }
  .saved { margin: 0; font-size: 13.5px; font-weight: 700; }
  .btns { display: flex; gap: 8px; flex-wrap: wrap; }
  header button, .btns button {
    all: unset;
    box-sizing: border-box;
    height: 36px;
    padding: 0 12px;
    border-radius: 13px;
    display: flex; align-items: center; justify-content: center; gap: 8px;
    font-size: 14px; font-weight: 700; white-space: nowrap;
    cursor: pointer;
    background: var(--inset);
    box-shadow: inset 0 0 0 1px var(--keycap);
  }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  button.line:focus-visible { outline-offset: -2px; }
  .stop { margin-left: 6px; height: 32px; background: var(--grad); color: var(--on-grad); box-shadow: none; }
  .summarize { flex: 1 0 100%; }
  .summarize, .copy.main { background: var(--grad); color: var(--on-grad); box-shadow: none; }
  .rec.compact { top: auto; height: 236px; }
  @media (max-width: 1239px) {
    .rec { top: auto; bottom: 110px; height: 300px; width: 240px; }
    .rec.compact { height: 170px; }
  }
</style>
