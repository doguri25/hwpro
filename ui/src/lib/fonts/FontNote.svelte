<script lang="ts">
  // 알약 줄 곁의 작은 글 "대체 글꼴 2". 누르면 목록. Esc나 바깥을 누르면 닫는다.
  import { ro, type Substitute } from './substitutes.svelte';

  let { fonts }: { fonts: readonly Substitute[] } = $props();
  let open = $state(false);
  let root = $state<HTMLElement>();
  let button = $state<HTMLButtonElement>();

  function onkeydown(e: KeyboardEvent) {
    if (!open || e.key !== 'Escape' || e.defaultPrevented) return;
    e.preventDefault();
    open = false;
    button?.focus();
  }
  function onpointerdown(e: PointerEvent) {
    if (open && !root?.contains(e.target as Node)) open = false;
  }
</script>

<svelte:window {onkeydown} {onpointerdown} />

{#if fonts.length > 0}
  <div class="wrap" bind:this={root}>
    <button data-floats class="tag glass" bind:this={button} aria-expanded={open} aria-haspopup="true" onclick={() => (open = !open)}>대체 글꼴 {fonts.length}</button>
    {#if open}
      <section data-floats class="list glass card" aria-label="대체 글꼴">
        <ul>
          {#each fonts as f (f.name)}<li><b>{f.name}</b> → {f.shown}{ro(f.shown)} 보임</li>{/each}
        </ul>
        <p>저장하는 파일의 글꼴 이름은 바뀌지 않습니다. 줄과 쪽의 자리는 대체 글꼴이 아니라 원래 글꼴의 너비표로 셈하고, 너비표에 없는 글꼴은 어림하므로 줄이 다르게 나뉠 수 있습니다.</p>
        <p>이 문서의 글에 쓰인 한글 글꼴만 셉니다(영문·수식 글꼴은 빼고). 아직 보지 않은 쪽에만 있는 글꼴은 그 쪽을 볼 때 더해집니다.</p>
      </section>
    {/if}
  </div>
{/if}

<style>
  .wrap { position: relative; flex: none; }
  .tag {
    all: unset;
    box-sizing: border-box;
    height: 26px;
    padding: 0 11px;
    border-radius: 13px;
    display: flex;
    align-items: center;
    font-size: 11px;
    color: var(--sub);
    background: var(--glass-pill);
    white-space: nowrap;
    cursor: pointer;
  }
  .tag:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .list {
    position: absolute;
    top: 34px;
    left: 0;
    z-index: 7;
    width: 320px;
    max-width: calc(100vw - 58px);
    max-height: 60vh;
    overflow: auto;
    padding: 13px 16px;
    border-radius: 18px;
    background: var(--glass-pill);
    font-size: 12px;
    line-height: 19px;
  }
  ul { margin: 0; padding: 0; list-style: none; overflow-wrap: anywhere; }
  p { margin: 8px 0 0; font-size: 11px; line-height: 17px; color: var(--sub); }
</style>
