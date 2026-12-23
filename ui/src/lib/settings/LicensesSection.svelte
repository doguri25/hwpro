<script lang="ts">
  // `/설정`의 "쓴 꾸러미와 허가서" 구역(두 번째 바퀴 L1). 한 줄과 "글 보기" 단추만 두고, 누르면 섬 안에서 글로 펼친다.
  // 글은 처음 펼칠 때 한 번 불러온다. 펼친 상태의 Esc는 글만 접고(섬은 defaultPrevented를 보고 닫지 않는다), 접힌 상태의 Esc는 섬을 닫는다.
  // 경로는 보이지 않는다. 글은 읽기만 하고 고칠 수 없다.
  import { tick } from 'svelte';
  import { LICENSES_TEXT, loadNoticesText } from './licensesText';

  // 시험만 넘긴다. 설정 섬은 props 없이 그린다.
  let { load = loadNoticesText }: { load?: () => Promise<string> } = $props();

  let open = $state(false);
  let text = $state<string | null>(null);
  let loading = $state(false);
  let failed = $state(false);
  let box = $state<HTMLElement>();
  let button = $state<HTMLButtonElement>();

  async function toggle(): Promise<void> {
    if (open) {
      open = false;
      return;
    }
    open = true;
    if (text === null) {
      loading = true;
      failed = false;
      try {
        text = await load();
      } catch {
        failed = true;
      } finally {
        loading = false;
      }
    }
    await tick();
    box?.focus({ preventScroll: true });
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing || e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Escape' && open) {
      e.preventDefault();
      open = false;
      void tick().then(() => button?.focus({ preventScroll: true }));
    }
  }
</script>

<!-- 펼친 상태에서 Esc를 받아 글만 접는다. 단추와 글 상자는 각자 초점을 받는다. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="licenses" data-testid="licenses-section" {onkeydown}>
  <p class="line" data-testid="hancom-notice">{LICENSES_TEXT.hancom}</p>
  <div class="row">
    <p class="line sub">{LICENSES_TEXT.intro}</p>
    <button class="ghost" bind:this={button} data-testid="licenses-toggle" aria-expanded={open} onclick={() => void toggle()}>
      {open ? LICENSES_TEXT.hide : LICENSES_TEXT.show}
    </button>
  </div>
  {#if open}
    {#if loading}
      <p class="line sub" role="status">{LICENSES_TEXT.loading}</p>
    {:else if failed}
      <p class="line warn" role="status" data-testid="licenses-failed">{LICENSES_TEXT.failed}</p>
    {:else if text !== null}
      <div class="box" bind:this={box} role="textbox" aria-readonly="true" aria-multiline="true" tabindex="0" aria-label={LICENSES_TEXT.boxLabel} data-testid="licenses-text">{text}</div>
    {/if}
  {/if}
</div>

<style>
  .licenses { display: flex; flex-direction: column; gap: 6px; font-size: 13px; line-height: 1.5; }
  .line { margin: 0; }
  .sub { color: var(--sub); }
  .warn { color: var(--warn); }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .box {
    margin: 0;
    max-height: 240px;
    overflow: auto;
    padding: 8px 10px;
    border-radius: 10px;
    background: var(--keycap);
    color: var(--text);
    font: 11px/1.45 ui-monospace, 'SFMono-Regular', Menlo, Consolas, monospace;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .box:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ghost {
    all: unset;
    box-sizing: border-box;
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 10px;
    border-radius: 10px;
    font-size: 12px;
    font-weight: 700;
    color: var(--accent);
    cursor: pointer;
  }
  .ghost:hover { background: var(--keycap); }
  .ghost:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>
