<script lang="ts">
  // `/설정`의 "기본 앱" 구역: hwp·hwpx를 빛글로 여는지와 켜고 빼기.
  import { onMount } from 'svelte';
  import { defaultsSession, type DefaultsSession } from '../defaults/defaultsSession.svelte';
  import { DEFAULTS_TEXT as T } from '../defaults/defaultsText';

  // 시험만 넘긴다. 설정 섬은 props 없이 그린다.
  let { session = defaultsSession }: { session?: DefaultsSession } = $props();

  let note = $state('');
  const st = $derived(session.status);

  onMount(() => void session.load());

  async function set(): Promise<void> {
    note = '';
    if (!(await session.set())) note = T.setFailed;
  }

  async function unset(): Promise<void> {
    note = '';
    if (!(await session.unset())) note = T.unsetFailed;
    else if (session.status?.manual) note = T.manual;
  }
</script>

<div class="defaults" data-testid="defaults-section">
  {#if st && !st.supported}
    <p class="line sub">{T.unsupported}</p>
  {:else if st}
    <p class="line" data-testid="defaults-state">{st.isDefault ? T.isDefault : T.notDefault}</p>
    <div class="row">
      {#if !st.isDefault}
        <button class="ghost" data-testid="default-set" onclick={() => void set()} disabled={session.busy}>{T.set}</button>
      {/if}
      {#if st.canUndo}
        <button class="ghost" data-testid="default-unset" onclick={() => void unset()} disabled={session.busy}>{T.unset}</button>
      {/if}
    </div>
  {/if}
  {#if note}
    <p class="line" role="status" data-testid="defaults-note">{note}</p>
  {/if}
</div>

<style>
  .defaults { display: flex; flex-direction: column; gap: 6px; font-size: 13px; line-height: 1.5; }
  .line { margin: 0; }
  .sub { color: var(--sub); }
  .row { display: flex; align-items: center; gap: 8px; }
  .row:empty { display: none; }
  .ghost {
    all: unset;
    box-sizing: border-box;
    flex: none;
    height: 28px;
    padding: 0 10px;
    border-radius: 10px;
    background: var(--keycap);
    font-size: 12px;
    font-weight: 700;
    color: var(--accent);
    cursor: pointer;
  }
  .ghost:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ghost:disabled { opacity: 0.5; cursor: not-allowed; }
</style>
