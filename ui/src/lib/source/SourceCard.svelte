<script lang="ts">
  // 마크다운 원문 보기(`/원문`): 종이 오른쪽에 펼친 읽기 전용 글. 커서가 든 문단을 짚고, 고친 줄에는 옆 줄을 긋는다.
  // 한 번 누르거나 Enter를 치면 종이의 그 문단으로 가고, 패널은 Esc나 닫기 단추로 닫을 때까지 남는다.
  import { onMount, untrack } from 'svelte';
  import { repeats } from '../heldKey';
  import type { SourceSession } from './sourceSession.svelte';
  import { SOURCE_TEXT } from './sourceText';

  let { session, back = false, onpaper, onclose }: {
    session: SourceSession;
    /** 다른 카드에 내주었던 자리로 돌아왔다: 초점을 가져가지 않는다. */
    back?: boolean;
    /** 커서를 옮겼다: 초점을 종이로 돌린다. */
    onpaper: () => void;
    onclose: () => void;
  } = $props();

  let list = $state<HTMLElement>();
  const lines = $derived(session.shown?.lines ?? []);
  const digits = $derived(String(lines.length).length);

  export function focus(): void {
    list?.focus({ preventScroll: true });
  }
  onMount(() => {
    if (!back) focus();
  });

  const show = (i: number) => list?.querySelector(`#source-${i}`)?.scrollIntoView?.({ block: 'nearest' });
  $effect(() => show(session.at));
  // 종이에서 커서를 옮기면 그 문단의 줄이 보이게 따라간다.
  $effect(() => {
    void session.shown;
    const at = session.lineOf(session.para);
    if (at >= 0) untrack(() => {
      if (document.activeElement === list) return;
      session.select(at);
      show(at);
    });
  });

  function go() {
    if (session.go()) onpaper();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    const to = { ArrowDown: session.at + 1, ArrowUp: session.at - 1, PageDown: session.at + 15, PageUp: session.at - 15, Home: 0, End: lines.length - 1 }[e.key];
    if (to !== undefined) session.select(to);
    else if (e.key === 'Enter' && !repeats(e)) go();
    else if (e.key === 'Escape') onclose();
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  function press(i: number) {
    // 글을 끌어 골랐으면(베끼려는 것이다) 커서를 옮기지 않는다.
    if (!(getSelection()?.isCollapsed ?? true)) return;
    session.select(i);
    go();
  }
</script>

<!-- 제목이나 빈 곳을 눌러도 초점이 패널에 남아 적힌 글쇠가 듣는다(Tab으로는 멈추지 않는다). -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<section class="card glass" aria-label={SOURCE_TEXT.title} tabindex="-1" {onkeydown} data-testid="source-card">
  <h2>{SOURCE_TEXT.title}</h2>
  <p class="about" id="source-about">{SOURCE_TEXT.about}</p>
  <!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
  <ol bind:this={list} role="listbox" tabindex="0" aria-label={SOURCE_TEXT.title} aria-activedescendant={lines.length > 0 ? `source-${session.at}` : undefined} aria-describedby="source-about" style:--digits={digits}>
    {#each lines as l, i (i)}
      <!-- 글쇠는 목록이 받는다. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li id="source-{i}" role="option" aria-selected={i === session.at} class:here={l.para !== undefined && l.para === session.para} class:changed={l.changed} onclick={() => press(i)}>
        <span class="no" aria-hidden="true">{i + 1}</span><span class="line">{l.text}</span>{#if l.changed}<span class="sr">{SOURCE_TEXT.changed}</span>{/if}
      </li>
    {:else}
      <li class="none" role="presentation">{SOURCE_TEXT.empty}</li>
    {/each}
  </ol>
  {#if session.shown && session.shown.more > 0}<p class="note">{SOURCE_TEXT.more(session.shown.more)}</p>{/if}
  <p class="note">{SOURCE_TEXT.help}</p>
</section>

<style>
  .card {
    position: absolute; right: 39px; top: 96px; width: min(440px, calc(100vw - 78px)); max-height: calc(100vh - 230px);
    display: flex; flex-direction: column; padding: 18px 14px 14px; border-radius: 24px; background: var(--glass-card); z-index: 3;
  }
  .card:focus { outline: none; }
  h2 { flex: none; margin: 0 7px 4px; font-size: 17px; line-height: 1.25; font-weight: 700; }
  .about, .note { flex: none; margin: 0 7px; font-size: 11px; line-height: 16px; color: var(--sub); }
  .about { margin-bottom: 9px; }
  .note { margin-top: 9px; }
  ol { flex: 1 1 auto; min-height: 60px; overflow: auto; margin: 0; padding: 6px 0; list-style: none; border-radius: 13px; box-shadow: inset 0 0 0 1px var(--inset); }
  ol:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  li {
    display: flex; gap: 10px; padding: 0 11px 0 8px; border-left: 3px solid transparent; cursor: pointer;
    font: 12px/19px ui-monospace, SFMono-Regular, Menlo, 'DejaVu Sans Mono', monospace;
    content-visibility: auto; contain-intrinsic-size: auto 19px;
  }
  .no { flex: none; width: calc(var(--digits) * 1ch); text-align: right; color: var(--sub); user-select: none; font-variant-numeric: tabular-nums; }
  .line { flex: 1; min-width: 0; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; min-height: 19px; }
  li.here { background: var(--inset); }
  li.changed { border-left-color: var(--accent); }
  ol:focus-visible li[aria-selected='true'] { box-shadow: inset 0 0 0 1px var(--accent); }
  .none { cursor: default; color: var(--sub); }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
</style>
