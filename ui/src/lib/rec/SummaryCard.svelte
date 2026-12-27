<script lang="ts">
  // 요약 카드(첫 바퀴 E3): 녹음 패널과 같은 자리·같은 유리판. 패널이 함께 떠 있으면 패널이 아래로 줄고 카드는 그 위에 선다.
  // 요약 글 → 결정 사항 → 할 일(담당·기한). 항목 뒤 시각은 근거 줄이고, 패널에 그 줄이 있으면 누르면 그 줄로 굴려 간다.
  // Esc는 닫기(기다리는 중이면 그만두기). 넣기·보내기는 단추를 눌렀을 때만 한다.
  import { onDestroy, onMount, tick } from 'svelte';
  import type { SummarySource } from '../backend';
  import type { SummarySession } from './summarySession.svelte';
  import { REC_TEXT, fmtClock } from './recText';
  import { playFrom, type RecPlayer } from './player.svelte';
  import { SUMMARY_TEXT, summaryInsertText, summaryParaLines, todoMeta, ungroundedCount } from './summaryText';
  import type { ParaLine } from './insertLines';

  let {
    session,
    withPanel = false,
    back = false,
    lineCount = 0,
    oninsert,
    onjump,
    player = null,
    recBusy = false,
  }: {
    session: SummarySession;
    /** 녹음 패널이 아래에 함께 떠 있다. */
    withPanel?: boolean;
    /** 다른 카드에 내주었던 자리로 돌아왔다: 초점을 가져가지 않는다. */
    back?: boolean;
    /** 패널에 보이는 이 녹음의 줄 수. 그보다 뒤의 근거는 시각만 글로 보인다. */
    lineCount?: number;
    /** 문서에 넣는다. 넣었으면 true(카드를 닫는다). */
    oninsert?: (text: string, lines: ParaLine[]) => Promise<boolean>;
    onjump?: (line: number) => void;
    /** 근거 시각을 눌러 듣기(H1). 없으면 시각은 패널에 그 줄이 있을 때만 단추다. */
    player?: RecPlayer | null;
    /** 녹음 중이라 들을 수 없다(단추를 흐리게). */
    recBusy?: boolean;
  } = $props();

  const SOURCES_MAX = 3;
  let box = $state<HTMLElement>();
  let inserting = $state(false);
  const resp = $derived(session.resp);
  const skipped = $derived(resp ? ungroundedCount(resp) : 0);

  // 사용자가 연 카드라 처음에는 초점을 받는다(다른 카드가 닫혀 다시 그려진 때는 받지 않는다).
  onMount(() => {
    if (!back && session.phase !== 'shown') focusCard();
  });

  /** 안내 단계면 "요약하기" 단추에, 아니면 카드 상자에. */
  function focusCard() {
    (box?.querySelector<HTMLElement>('button.first') ?? box)?.focus();
  }

  // 답이 왔을 때 초점이 아직 카드 안이면 첫 단추로 옮긴다. 그사이 문서로 돌아갔으면 건드리지 않는다.
  let before = '';
  $effect(() => {
    const p = session.phase;
    if (before === 'busy' && p === 'shown') {
      void tick().then(() => {
        if (box?.contains(document.activeElement)) focusCard();
      });
    }
    before = p;
  });

  // 카드가 사라지면 그 카드에서 튼 소리도 멈춘다.
  onDestroy(() => player?.stop());

  /** 근거 시각을 누른다: 그 시각 0.3초 앞부터 틀고, 받아 적은 줄이 패널에 보이면 그 줄로 옮겨 간다. */
  function pressSource(s: SummarySource) {
    if (player && session.recId !== null) void player.play(session.recId, playFrom(s.startMs));
    if (s.line < lineCount) onjump?.(s.line);
  }

  /** 눌린 단추가 사라져도 초점이 카드 안에 남게 상자로 옮기고 부른다. */
  function send(again: boolean) {
    const id = session.recId;
    if (id === null) return;
    box?.focus();
    void session.run(id, again);
  }

  function cancel() {
    box?.focus();
    session.cancel();
  }

  async function insert() {
    if (!resp || inserting) return;
    inserting = true;
    try {
      if (await oninsert?.(summaryInsertText(resp), summaryParaLines(resp))) session.close();
    } finally {
      inserting = false;
    }
  }

  function onkeydown(e: KeyboardEvent) {
    // 한글 조합 중의 Esc는 조합을 거두는 키다.
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    if (player?.playing) player.stop(); // 소리가 나오는 중이면 소리만 멈춘다
    else if (session.busy) cancel();
    else session.close();
  }
</script>

{#snippet sources(list: SummarySource[], grounded: boolean)}
  {#if grounded}
    {#each list.slice(0, SOURCES_MAX) as s (s.line)}
      {#if player}
        <button class="src" aria-label={REC_TEXT.playSource(fmtClock(s.startMs))} title={recBusy ? REC_TEXT.playBlocked : REC_TEXT.playHint} disabled={recBusy} onclick={() => pressSource(s)}>{fmtClock(s.startMs)}</button>
      {:else if s.line < lineCount}
        <button class="src" aria-label={SUMMARY_TEXT.jump(fmtClock(s.startMs))} onclick={() => onjump?.(s.line)}>{fmtClock(s.startMs)}</button>
      {:else}
        <span class="src plain">{fmtClock(s.startMs)}</span>
      {/if}
    {/each}
    {#if list.length > SOURCES_MAX}<span class="src plain">{SUMMARY_TEXT.moreSources(list.length - SOURCES_MAX)}</span>{/if}
  {:else}
    <span class="none">{SUMMARY_TEXT.ungrounded}</span>
  {/if}
{/snippet}

<!-- 카드 안 단추가 키보드 길이다. 바깥 상자는 Esc만 받는다. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section data-floats class="sum glass card" class:with-panel={withPanel} bind:this={box} {onkeydown} tabindex="-1" aria-label={SUMMARY_TEXT.cardLabel} data-testid="summary-card" data-phase={session.phase}>
  <h2>{SUMMARY_TEXT.cardLabel}</h2>
  {#if session.phase === 'ask'}
    <p class="note" data-testid="summary-notice">{SUMMARY_TEXT.notice}</p>
    <div class="btns">
      <button class="btn first" onclick={() => send(false)}>{SUMMARY_TEXT.summarize}</button>
      <button class="btn" onclick={() => session.close()}><span>{SUMMARY_TEXT.close}</span><span class="keycap">{SUMMARY_TEXT.escKey}</span></button>
    </div>
  {:else if session.phase === 'busy'}
    <p class="busy" role="status">{SUMMARY_TEXT.busy}</p>
    <div class="btns">
      <button class="btn" onclick={cancel}><span>{SUMMARY_TEXT.cancel}</span><span class="keycap">{SUMMARY_TEXT.escKey}</span></button>
    </div>
  {:else if resp}
    <!-- 긴 요약을 글쇠로 굴려 읽을 수 있게 초점을 받는다. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="body" role="group" aria-label={SUMMARY_TEXT.summary} tabindex="0">
      <p class="text">{resp.summary}</p>
      {#if resp.decisions.length > 0}
        <h3>{SUMMARY_TEXT.decisions}</h3>
        <ul>
          {#each resp.decisions as d, i (i)}
            <li class:weak={!d.grounded}>{d.text} {@render sources(d.sources, d.grounded)}</li>
          {/each}
        </ul>
      {/if}
      {#if resp.todos.length > 0}
        <h3>{SUMMARY_TEXT.todos}</h3>
        <ul>
          {#each resp.todos as t, i (i)}
            <li class:weak={!t.grounded}>{t.text} {#if todoMeta(t)}<span class="meta">{todoMeta(t)}</span> {/if}{@render sources(t.sources, t.grounded)}</li>
          {/each}
        </ul>
      {/if}
    </div>
    {#if resp.stale}<p class="skip stale" role="status" data-testid="summary-stale">{SUMMARY_TEXT.stale}</p>{/if}
    {#if skipped > 0}<p class="skip" data-testid="summary-skip">{SUMMARY_TEXT.skipped(skipped)}</p>{/if}
    <div class="btns">
      <button class="btn first" disabled={inserting} onclick={() => void insert()}>{SUMMARY_TEXT.insert}</button>
      <button class="btn" onclick={() => send(true)}>{SUMMARY_TEXT.again}</button>
      <button class="btn" onclick={() => void session.copy()}>{SUMMARY_TEXT.copy}</button>
      <button class="btn" onclick={() => session.close()}><span>{SUMMARY_TEXT.close}</span><span class="keycap">{SUMMARY_TEXT.escKey}</span></button>
    </div>
  {/if}
</section>

<style>
  .sum {
    position: absolute;
    right: 16px;
    top: 84px;
    width: 264px;
    max-height: calc(100% - 196px);
    padding: 16px 16px 14px;
    border-radius: 22px;
    background: var(--glass-card);
    z-index: 3;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-height: 0;
  }
  /* 녹음 패널(줄어든 높이 236px)과 틈 10px을 남긴다. */
  .sum.with-panel { max-height: calc(100% - 196px - 246px); }
  /* 패널에 고친 낱말의 알림이 있으면 패널이 그만큼 커진다. */
  :global(.rec.noted) ~ .sum.with-panel { max-height: calc(100% - 196px - 290px); }
  .sum:focus { outline: none; }
  .sum:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  h2 { margin: 0; font-size: 13px; font-weight: 700; color: var(--sub); }
  .note { margin: 0; font-size: 12.5px; line-height: 1.45; padding: 8px 10px; border-radius: 12px; background: var(--inset); }
  .busy { margin: 0; font-size: 14px; font-weight: 700; }
  .body { min-height: 0; overflow-y: auto; padding: 0 2px 2px 0; border-radius: 6px; }
  .body:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .text { margin: 0; font-size: 14px; line-height: 1.5; white-space: pre-line; overflow-wrap: anywhere; }
  h3 { margin: 12px 0 5px; font-size: 13px; font-weight: 700; }
  ul { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 7px; }
  li { position: relative; padding-left: 11px; font-size: 14px; line-height: 1.45; overflow-wrap: anywhere; }
  li::before { content: ''; position: absolute; left: 1px; top: 0.62em; width: 4px; height: 4px; border-radius: 50%; background: var(--accent); }
  li.weak { color: var(--sub); }
  li.weak::before { background: var(--sub); }
  .meta { margin-right: 4px; font-size: 12.5px; color: var(--sub); }
  .src { display: inline-block; box-sizing: border-box; margin: 0 3px 0 0; padding: 0 6px; height: 19px; line-height: 19px; border-radius: 7px; font-size: 11.5px; font-variant-numeric: tabular-nums; background: var(--inset); color: var(--text); }
  button.src { all: unset; display: inline-block; box-sizing: border-box; margin-right: 3px; padding: 0 6px; height: 19px; line-height: 19px; border-radius: 7px; font-size: 11.5px; font-weight: 700; font-variant-numeric: tabular-nums; background: var(--inset); color: var(--accent); cursor: pointer; }
  .src.plain { background: none; padding: 0; color: var(--sub); }
  .none { font-size: 11.5px; padding: 0 6px; border-radius: 7px; box-shadow: inset 0 0 0 1px var(--keycap); white-space: nowrap; }
  .skip { margin: 0; word-break: keep-all; font-size: 12px; line-height: 1.4; color: var(--sub); }
  .stale { color: var(--text); font-weight: 700; }
  .btns { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; flex: none; }
  .btn {
    all: unset;
    box-sizing: border-box;
    height: 36px;
    padding: 0 10px;
    border-radius: 13px;
    display: flex; align-items: center; justify-content: center; gap: 8px;
    font-size: 14px; font-weight: 700; white-space: nowrap;
    cursor: pointer;
    background: var(--inset);
    box-shadow: inset 0 0 0 1px var(--keycap);
  }
  .btn.first { background: var(--grad); color: var(--on-grad); box-shadow: none; }
  .btn:disabled { opacity: 0.6; cursor: default; }
  button.src:disabled { opacity: 0.6; cursor: default; }
  .btn:focus-visible, button.src:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  @media (max-width: 1239px) {
    .sum { top: auto; bottom: 110px; width: 240px; max-height: min(420px, calc(100% - 194px)); }
    .sum.with-panel { bottom: 290px; max-height: calc(100% - 374px); }
    :global(.rec.noted) ~ .sum.with-panel { bottom: 356px; max-height: calc(100% - 440px); }
  }
</style>
