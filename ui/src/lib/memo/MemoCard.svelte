<script lang="ts">
  // 메모 목록(`/메모`): 오른쪽 위 카드. 고른 메모가 걸린 글을 종이에 보인다. 읽기만 한다.
  // ↑↓ 옮기기, Enter(또는 고른 줄을 한 번 더 누르기) 그 자리에 커서를 두고 닫기, Esc 닫기.
  import { onMount } from 'svelte';
  import type { MemoSession } from './memoSession.svelte';
  import { MEMO_TEXT } from './memoText';
  import { repeats } from '../heldKey';

  let { session, back = false, onclose }: {
    session: MemoSession;
    /** 다른 카드에 내주었던 자리로 돌아왔다: 초점을 가져가지 않는다. */
    back?: boolean;
    onclose: () => void;
  } = $props();

  let list = $state<HTMLElement>();
  const memos = $derived(session.shown?.memos ?? []);
  const total = $derived(session.shown?.total ?? 0);

  export function focus(): void {
    list?.focus({ preventScroll: true });
  }
  onMount(() => {
    if (!back) focus();
  });

  $effect(() => {
    list?.querySelector(`#memo-${session.at}`)?.scrollIntoView?.({ block: 'nearest' });
  });

  function go() {
    if (session.go()) onclose();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    const to = { ArrowDown: session.at + 1, ArrowUp: session.at - 1, Home: 0, End: memos.length - 1 }[e.key];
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
<section data-floats class="card glass" aria-label={MEMO_TEXT.title(total)} tabindex="-1" {onkeydown} data-testid="memo-card">
  <h2>{MEMO_TEXT.title(total)}</h2>
  <!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
  <ul
    bind:this={list}
    role="listbox"
    tabindex="0"
    aria-label={MEMO_TEXT.title(total)}
    aria-activedescendant="memo-{session.at}"
  >
    {#each memos as m, i (i)}
      <!-- 글쇠는 목록이 받는다. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li id="memo-{i}" role="option" aria-selected={i === session.at} onclick={() => (i === session.at ? go() : session.select(i))}>
        <p class="where">
          <span>{m.start === null ? MEMO_TEXT.nowhere : m.page === null ? '' : MEMO_TEXT.page(m.page + 1)}</span>
          {#if m.author}<span class="who">{m.author}</span>{/if}
        </p>
        {#if m.quote.trim()}<p class="quote">{m.quote}</p>{/if}
        <p class="text">{m.text || MEMO_TEXT.empty}</p>
      </li>
    {/each}
  </ul>
  {#if total > memos.length}<p class="note">{MEMO_TEXT.capped(memos.length)}</p>{/if}
  <p class="note">{MEMO_TEXT.help}</p>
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
  .where { display: flex; justify-content: space-between; gap: 10px; font-size: 11px; line-height: 16px; color: var(--sub); font-variant-numeric: tabular-nums; }
  .who { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .quote {
    margin: 2px 0 3px; font-size: 12px; line-height: 18px; color: var(--sub);
    display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden;
  }
  .text { font-size: 14px; line-height: 20px; white-space: pre-wrap; }
  .note { margin: 9px 7px 0; font-size: 11px; line-height: 16px; color: var(--sub); }
</style>
