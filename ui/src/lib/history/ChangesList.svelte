<script lang="ts">
  // 저장 카드 안의 바뀐 곳 줄. 옮기기는 글쇠만(단추를 늘리지 않는다).
  import { onMount } from 'svelte';
  import { CHANGES_TEXT, changesLines, type ChangesDoc, type ChangesSession } from './changes.svelte';

  let { session, doc }: { session: ChangesSession; doc: Pick<ChangesDoc, 'revision' | 'save'> } = $props();
  const lines = $derived(changesLines(session, doc));
  let root = $state<HTMLElement>();
  // 카드가 열리면 화살표·Enter가 바로 듣게 초점을 가져온다.
  onMount(() => root?.focus({ preventScroll: true }));

  function onkeydown(e: KeyboardEvent) {
    if (lines.count === 0 || e.ctrlKey || e.metaKey || e.altKey) return;
    const by = e.key === 'ArrowDown' || e.key === 'ArrowRight' || (e.key === 'Enter' && !e.shiftKey) ? 1
      : e.key === 'ArrowUp' || e.key === 'ArrowLeft' || e.key === 'Enter' ? -1 : 0;
    if (by === 0) return;
    e.preventDefault();
    e.stopPropagation();
    session.step(by);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
<div class="changes" bind:this={root} tabindex="0" role="group" aria-label="바뀐 곳" {onkeydown}>
  <p class="title" role="status" class:busy={session.busy}>{lines.title}</p>
  {#if lines.count > 0}
    <p class="at" aria-live="polite">{session.index + 1} / {lines.count} <span>{CHANGES_TEXT.move}</span></p>
  {/if}
  {#if lines.note}<p class="note">{lines.note}</p>{/if}
</div>

<style>
  .changes { margin-top: 10px; padding: 9px 11px; border-radius: 11px; background: var(--inset); }
  .changes:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  p { margin: 0; font-size: 12px; line-height: 19px; overflow-wrap: anywhere; }
  .title { font-weight: 700; }
  .at { margin-top: 3px; font-variant-numeric: tabular-nums; }
  .at span, .note { color: var(--sub); }
  .note { margin-top: 5px; font-size: 11px; line-height: 17px; }
  @media (prefers-reduced-motion: no-preference) {
    .busy { animation: wait 1.2s ease-in-out infinite alternate; }
  }
  @keyframes wait { to { opacity: 0.45; } }
</style>
