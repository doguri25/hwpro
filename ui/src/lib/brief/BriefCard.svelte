<script lang="ts">
  // 기한 목록(`/공문`): 오른쪽 위 카드. 고른 기한의 날짜를 종이에 보인다. 읽기만 한다.
  // 글쇠는 메모 목록(`MemoCard.svelte`)과 같다: ↑↓ 옮기기, Enter(또는 고른 줄을 한 번 더 누르기) 그 자리로, Esc 닫기.
  import { onMount } from 'svelte';
  import type { BriefSession } from './briefSession.svelte';
  import { BRIEF_TEXT } from './briefText';
  import { repeats } from '../heldKey';

  let { session, back = false, onclose }: {
    session: BriefSession;
    /** 다른 카드에 내주었던 자리로 돌아왔다: 초점을 가져가지 않는다. */
    back?: boolean;
    onclose: () => void;
  } = $props();

  let list = $state<HTMLElement>();
  const dues = $derived(session.shown?.dues ?? []);
  const total = $derived(session.shown?.total ?? 0);
  const outside = $derived(session.shown?.outside ?? 0);

  export function focus(): void {
    list?.focus({ preventScroll: true });
  }
  onMount(() => {
    if (!back) focus();
  });

  $effect(() => {
    list?.querySelector(`#due-${session.at}`)?.scrollIntoView?.({ block: 'nearest' });
  });

  // 살피지 않은 글과 잘린 목록은 낭독기에도 들려야 한다.
  const notes = $derived([total > dues.length && 'brief-capped', outside > 0 && 'brief-unseen'].filter(Boolean).join(' '));

  function go() {
    const done = onclose;
    const went = session.go();
    if (went === true) done();
    else if (went) void went.then((closed) => closed && done());
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    const to = { ArrowDown: session.at + 1, ArrowUp: session.at - 1, Home: 0, End: dues.length - 1 }[e.key];
    if (to !== undefined) session.select(to);
    else if (e.key === 'Enter' && !repeats(e)) go();
    else if (e.key === 'Escape') onclose();
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<!-- 제목이나 빈 곳을 눌러도 초점이 카드에 남아 적힌 글쇠가 듣는다(Tab으로는 멈추지 않는다). -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<section class="card glass" aria-label={BRIEF_TEXT.title(total)} tabindex="-1" {onkeydown} data-testid="brief-card">
  <h2>{BRIEF_TEXT.title(total)}</h2>
  <!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
  <ul bind:this={list} role="listbox" tabindex="0" aria-label={BRIEF_TEXT.title(total)} aria-activedescendant="due-{session.at}" aria-describedby={notes || undefined}>
    {#each dues as d, i (i)}
      <!-- 글쇠는 목록이 받는다. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li id="due-{i}" role="option" aria-selected={i === session.at} onclick={() => (i === session.at ? go() : session.select(i))}>
        <strong>{d.text}</strong>
        <p class="text">{d.label}</p>
      </li>
    {/each}
  </ul>
  {#if total > dues.length}<p class="note" id="brief-capped">{BRIEF_TEXT.capped(dues.length)}</p>{/if}
  {#if outside > 0}<p class="note" id="brief-unseen">{BRIEF_TEXT.unseen}</p>{/if}
  <p class="note">{BRIEF_TEXT.help}</p>
</section>

<style>
  .card {
    position: absolute; right: 39px; top: 96px; width: 306px; max-height: min(560px, calc(100vh - 230px));
    display: flex; flex-direction: column; padding: 18px 14px 14px; border-radius: 24px; background: var(--glass-card); z-index: 3;
  }
  .card:focus { outline: none; }
  h2 { margin: 0 7px 10px; font-size: 17px; line-height: 1.25; font-weight: 700; }
  ul { flex: 1 1 auto; min-height: 0; overflow: auto; margin: 0; padding: 0; list-style: none; border-radius: 13px; }
  ul:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  li { padding: 9px 11px; border-radius: 11px; cursor: pointer; }
  li[aria-selected='true'] { background: var(--inset); }
  p { margin: 0; overflow-wrap: anywhere; }
  li strong { display: block; font-size: 14px; line-height: 20px; font-weight: 700; font-variant-numeric: tabular-nums; }
  .text {
    margin-top: 2px; font-size: 12px; line-height: 18px; color: var(--sub);
    display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow: hidden;
  }
  .note { margin: 9px 7px 0; font-size: 11px; line-height: 16px; color: var(--sub); }
</style>
