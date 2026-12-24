<script lang="ts">
  // `/설정`의 "기본 앱" 구역: hwp·hwpx를 빛글로 여는지와 켜고 빼기.
  import { onMount, tick, untrack } from 'svelte';
  import { wipedVersion } from './dataChanged.svelte';
  import { defaultsSession, type DefaultsSession } from '../defaults/defaultsSession.svelte';
  import { DEFAULTS_TEXT as T } from '../defaults/defaultsText';

  // 시험만 넘긴다. 설정 섬은 props 없이 그린다.
  let { session = defaultsSession }: { session?: DefaultsSession } = $props();

  let note = $state('');
  let root = $state<HTMLElement>();
  const st = $derived(session.status);

  onMount(() => void session.load());

  const wipesBefore = untrack(wipedVersion);
  $effect(() => {
    if (wipedVersion() !== wipesBefore) untrack(() => void reload());
  });

  /** 시스템에서 바꾸고 돌아왔을 수 있다. 달라졌으면 낡은 안내도 거둔다. */
  async function reload(): Promise<void> {
    if (session.busy) return;
    const seen = () => `${session.status?.supported} ${session.status?.isDefault} ${session.status?.canUndo} ${session.status?.opens}`;
    const before = seen();
    await session.load();
    if (seen() !== before) note = '';
  }

  /** 누른 단추가 사라져도 초점은 구역에 남긴다(Esc로 설정을 닫을 수 있게). */
  async function press(change: () => Promise<void>): Promise<void> {
    if (session.busy) return;
    const had = !!root?.contains(document.activeElement);
    note = '';
    await change();
    await tick();
    if (had && (!document.activeElement || document.activeElement === document.body)) root?.focus({ preventScroll: true });
  }

  async function set(): Promise<void> {
    if (!(await session.set())) note = T.setFailed;
  }

  async function unset(): Promise<void> {
    if (!(await session.unset())) note = T.unsetFailed;
    else if (session.status?.manual.length) note = T.manual(session.status.manual);
  }
</script>

<svelte:window onfocus={() => void reload()} />

<div class="defaults" data-testid="defaults-section" bind:this={root} tabindex="-1">
  {#if !st}
    <p class="line sub" role="status">{session.failed ? T.loadFailed : T.loading}</p>
  {:else if !st.supported}
    <p class="line sub">{T.unsupported}</p>
  {:else}
    <p class="line" role="status" data-testid="defaults-state">{st.isDefault ? T.isDefault : st.opens.length ? `${T.notDefault} ${T.opensNow(st.opens)}` : T.notDefault}</p>
    <div class="row">
      {#if !st.isDefault}
        <button class="ghost" data-testid="default-set" onclick={() => void press(set)} aria-disabled={session.busy}>{T.set}</button>
      {/if}
      {#if st.canUndo}
        <button class="ghost" data-testid="default-unset" onclick={() => void press(unset)} aria-disabled={session.busy}>{T.unset}</button>
      {/if}
    </div>
  {/if}
  {#if note}
    <p class="line" role="status" data-testid="defaults-note">{note}</p>
  {/if}
</div>

<style>
  .defaults { display: flex; flex-direction: column; gap: 6px; font-size: 13px; line-height: 1.5; }
  .defaults:focus { outline: none; }
  .defaults:focus-visible { outline: 2px solid var(--accent); outline-offset: 4px; border-radius: 8px; }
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
  .ghost[aria-disabled='true'] { opacity: 0.5; cursor: not-allowed; }
</style>
