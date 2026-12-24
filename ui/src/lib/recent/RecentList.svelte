<script lang="ts">
  // 최근 문서 줄들. 첫 화면(몇 줄)과 `/최근` 카드(모두)가 함께 쓴다. 누르면 열고, ×(또는 Delete)는 목록에서만 뺀다.
  import { tick } from 'svelte';
  import type { Recent } from './recent.svelte';
  import { RECENT_TEXT } from './recentText';

  let { recent, limit = 20, onopen }: { recent: Recent; limit?: number; onopen: (id: number) => void } = $props();

  let box = $state<HTMLElement>();
  const rows = () => [...(box?.querySelectorAll<HTMLButtonElement>('button.item') ?? [])];
  const items = $derived(recent.list.items.slice(0, limit));

  export function focus(): boolean {
    const first = rows()[0];
    first?.focus({ preventScroll: true });
    return !!first;
  }

  async function remove(id: number) {
    const at = items.findIndex((i) => i.id === id);
    await recent.remove(id);
    await tick();
    const left = rows();
    left[Math.min(at, left.length - 1)]?.focus();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return;
    const all = rows();
    const i = all.indexOf(e.target as HTMLButtonElement);
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      if (all.length === 0) return;
      e.preventDefault();
      all[e.key === 'ArrowDown' ? Math.min(all.length - 1, i + 1) : Math.max(0, i - 1)].focus();
    } else if (i >= 0 && (e.key === 'Delete' || e.key === 'Backspace')) {
      e.preventDefault();
      void remove(items[i].id);
    }
  }
</script>

<!-- 안의 단추가 키보드 길이다. 바깥 상자는 ↑↓·Delete만 받는다. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<ul bind:this={box} {onkeydown} data-testid="recent-list">
  {#each items as r (r.id)}
    <li>
      <button class="item" title={r.name} onclick={() => onopen(r.id)}>
        <span class="name">{r.name}</span><span class="when">{recent.when(r.openedAt)}</span>
      </button>
      <button class="del" aria-label={RECENT_TEXT.remove(r.name)} title={RECENT_TEXT.remove(r.name)} onclick={() => void remove(r.id)}>×</button>
    </li>
  {/each}
</ul>

<style>
  ul { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 2px; }
  li { display: flex; align-items: center; gap: 2px; min-width: 0; }
  button { all: unset; box-sizing: border-box; cursor: pointer; border-radius: 10px; }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .item { flex: 1; min-width: 0; display: flex; align-items: baseline; gap: 10px; padding: 6px 10px; font-size: 13px; }
  .item:hover, .item:focus-visible { background: var(--inset); }
  .name { flex: 1; min-width: 0; font-weight: 700; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .when { flex: none; font-size: 12px; color: var(--sub); font-variant-numeric: tabular-nums; }
  .del { flex: none; width: 26px; height: 26px; display: grid; place-items: center; font-size: 15px; color: var(--sub); }
  .del:hover { background: var(--keycap); color: var(--text); }
</style>
