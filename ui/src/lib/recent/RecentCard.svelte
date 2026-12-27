<script lang="ts">
  // `/최근`: 최근 문서 카드. Esc로 닫는다. 모두 빼기와 끄기·켜기는 여기에 둔다.
  import { onMount, tick } from 'svelte';
  import type { Recent } from './recent.svelte';
  import RecentList from './RecentList.svelte';
  import { RECENT_TEXT } from './recentText';

  let { recent, onopen, onclose }: { recent: Recent; onopen: (id: number) => void; onclose: () => void } = $props();

  let box = $state<HTMLElement>();
  let rows = $state<ReturnType<typeof RecentList>>();

  /** 첫 줄(없으면 카드)에 초점. */
  function focus(): void {
    if (!rows?.focus()) box?.focus({ preventScroll: true });
  }

  /** 목록을 새로 읽는다. 초점은 바로 카드에 두고(기다리는 사이에도 Esc가 듣게), 다 읽었을 때 아직 카드에 있으면 첫 줄로 옮긴다. */
  export async function show(): Promise<void> {
    box?.focus({ preventScroll: true });
    await recent.load();
    await tick();
    if (box && document.activeElement === box) focus();
  }

  onMount(() => void show());

  // 뒤에서 확인한 결과로 초점이 있던 줄이 빠지면 카드 안에 다시 둔다(Esc가 듣게).
  let had = false;
  $effect.pre(() => {
    void recent.list;
    had = !!box?.contains(document.activeElement);
  });
  $effect(() => {
    void recent.list;
    if (had && !box?.contains(document.activeElement)) focus();
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'ArrowDown' && e.target === box) {
      // 아직 줄에 서지 않았다(목록을 읽는 사이).
      e.preventDefault();
      focus();
    }
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    onclose();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
<section data-floats class="recent glass card" bind:this={box} tabindex="-1" {onkeydown} aria-label={RECENT_TEXT.title} data-testid="recent-card">
  <header><h2>{RECENT_TEXT.title}</h2><button class="act" onclick={onclose}>{RECENT_TEXT.close}<span class="keycap">Esc</span></button></header>
  <div class="body">
    {#if !recent.list.enabled}
      <p class="sub">{RECENT_TEXT.off}</p>
    {:else if recent.list.items.length === 0}
      <p class="sub">{recent.list.hidden > 0 ? RECENT_TEXT.hidden(recent.list.hidden) : RECENT_TEXT.empty}</p>
    {:else}
      <RecentList bind:this={rows} {recent} {onopen} />
    {/if}
  </div>
  <p class="note">{RECENT_TEXT.note}</p>
  <div class="foot">
    {#if recent.list.items.length > 0 || recent.list.hidden > 0}<button class="act" onclick={() => void recent.clear().then(tick).then(focus)}>{RECENT_TEXT.clear}</button>{/if}
    <button class="act" onclick={() => void recent.setEnabled(!recent.list.enabled)}>{recent.list.enabled ? RECENT_TEXT.turnOff : RECENT_TEXT.turnOn}</button>
  </div>
</section>

<style>
  .recent {
    position: absolute;
    right: 16px;
    top: 84px;
    width: 320px;
    max-width: calc(100vw - 32px);
    max-height: calc(100% - 196px);
    padding: 14px 12px;
    border-radius: 22px;
    background: var(--glass-pill);
    z-index: 6;
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
    word-break: keep-all;
    overflow-wrap: anywhere;
  }
  .recent:focus { outline: none; }
  .recent:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  header { display: flex; align-items: center; justify-content: space-between; padding: 0 4px; }
  h2 { margin: 0; font-size: 15px; font-weight: 700; }
  .body { min-height: 0; overflow-y: auto; }
  .sub, .note { margin: 0; padding: 0 4px; font-size: 12.5px; line-height: 1.5; color: var(--sub); }
  .foot { display: flex; gap: 8px; justify-content: flex-end; }
  .act { all: unset; box-sizing: border-box; cursor: pointer; height: 28px; padding: 0 10px; border-radius: 10px; display: inline-flex; align-items: center; gap: 6px; font-size: 12px; font-weight: 700; white-space: nowrap; color: var(--sub); }
  .act:hover { background: var(--keycap); }
  .act:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
</style>
