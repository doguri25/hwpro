<script lang="ts">
  // `/설정`의 "이 컴퓨터에 두는 것" 구역. 종류와 크기는 모두 제거가 지울 것을 세는 `wipe_plan` 그대로다(보이는 것 = 지우는 것).
  // "폴더 열기"는 핵심부에 여는 일만 맡긴다. 화면은 경로를 받지도 보내지도 않는다.
  import { untrack } from 'svelte';
  import { backend as appBackend, type AppBackend, type WipePlan } from '../backend';
  import { STORAGE_TEXT } from './storageText';
  import { itemAmount, WIPE_KIND_LABEL } from './wipeText';
  import { dataVersion } from './dataChanged.svelte';

  // 시험만 넘긴다. 설정 섬은 props 없이 그린다.
  let { backend = appBackend }: { backend?: AppBackend } = $props();

  let plan = $state<WipePlan | null>(null);
  let failed = $state(false);
  let note = $state('');
  let busy = $state(false);

  const shown = $derived(plan ? plan.items.filter((i) => i.count > 0) : []);

  // 처음과, 둔 것이 달라질 때마다 센다. 늦게 온 옛 답은 버린다.
  let asked = 0;
  async function count(): Promise<void> {
    const mine = ++asked;
    try {
      const p = await backend.wipePlan();
      if (mine !== asked) return;
      plan = p;
      failed = false;
    } catch {
      if (mine === asked) failed = plan === null;
    }
  }

  $effect(() => {
    dataVersion();
    untrack(() => void count());
  });

  async function open(): Promise<void> {
    if (busy) return;
    busy = true;
    note = '';
    try {
      if (!(await backend.dataOpen()).opened) note = STORAGE_TEXT.nothing;
    } catch {
      note = STORAGE_TEXT.openFailed;
    } finally {
      busy = false;
    }
  }
</script>

<div class="storage" data-testid="storage-section">
  <p class="line sub">{STORAGE_TEXT.intro}</p>
  {#if failed}
    <p class="line warn" role="status">{STORAGE_TEXT.loadFailed}</p>
  {:else if !plan}
    <p class="line sub">{STORAGE_TEXT.loading}</p>
  {:else if shown.length === 0}
    <p class="line sub">{STORAGE_TEXT.nothing}</p>
  {:else}
    <ul class="items" data-testid="storage-items">
      {#each shown as it (it.kind)}
        <li data-kind={it.kind}>
          <span>{WIPE_KIND_LABEL[it.kind]}</span>
          <span class="amount">{itemAmount(it.kind, it.count, it.bytes)}</span>
        </li>
      {/each}
    </ul>
  {/if}
  <div class="row">
    <button class="ghost" data-testid="storage-open" onclick={() => void open()} disabled={busy}>{STORAGE_TEXT.open}</button>
  </div>
  {#if note}
    <p class="line" role="status" data-testid="storage-note">{note}</p>
  {/if}
</div>

<style>
  .storage { display: flex; flex-direction: column; gap: 6px; font-size: 13px; line-height: 1.5; }
  .line { margin: 0; }
  .sub { color: var(--sub); }
  .warn { color: var(--warn); }
  .items { list-style: none; margin: 2px 0; padding: 0; display: flex; flex-direction: column; gap: 2px; }
  .items li { display: flex; justify-content: space-between; gap: 10px; }
  .amount { color: var(--sub); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .row { display: flex; align-items: center; gap: 8px; }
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
