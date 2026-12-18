<script lang="ts">
  // `/설정`의 "음성 모델" 구역(첫 바퀴 E2). `/음성모델`도 설정 섬을 열어 이 구역에 초점을 둔다.
  // 상태는 없음(받을 크기)·받는 중 n%·있음(크기) 셋이고, 경로는 보이지 않는다.
  // 받을 모델이 아직 정해지지 않았으면(`available: false`) 단추 대신 "아직 준비 중" 한 줄.
  // 받기는 핵심부가 뒤에서 하고 바로 돌아오므로, 받는 중에는 상태를 잠깐마다 다시 읽는다.
  import { onDestroy, onMount } from 'svelte';
  import { backend as appBackend, type AppBackend, type ModelStatus } from '../backend';
  import { absentLine, downloadingLine, MODEL_TEXT, modelErrorText, presentLine } from './modelText';

  // 시험만 넘긴다. 설정 섬은 props 없이 그린다.
  let { backend = appBackend, pollMs = 500 }: { backend?: AppBackend; pollMs?: number } = $props();

  let status = $state<ModelStatus | null>(null);
  let busy = $state(false);
  let note = $state('');
  let root = $state<HTMLElement>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let alive = true;

  const errorText = $derived(status && !status.downloading ? modelErrorText(status.error) : '');

  onMount(() => {
    void refresh();
  });

  onDestroy(() => {
    alive = false;
    if (timer !== undefined) clearTimeout(timer);
  });

  function show(s: ModelStatus): void {
    status = s;
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
    if (s.downloading && alive) timer = setTimeout(() => void refresh(), pollMs);
  }

  async function refresh(): Promise<void> {
    try {
      show(await backend.modelStatus());
    } catch {
      status = { present: false, bytes: 0, received: 0, downloading: false, available: false, error: null };
      note = MODEL_TEXT.statusFailed;
    }
  }

  async function download(): Promise<void> {
    if (busy || !status || !status.available || status.present || status.downloading) return;
    busy = true;
    note = '';
    try {
      show(await backend.modelDownload());
    } catch {
      await refresh();
      if (status?.available) note = MODEL_TEXT.failed;
    } finally {
      busy = false;
    }
  }

  async function remove(): Promise<void> {
    if (busy || !status) return;
    busy = true;
    try {
      const wasPresent = status.present;
      show(await backend.modelDelete());
      note = wasPresent ? MODEL_TEXT.didDelete : '';
    } catch {
      note = MODEL_TEXT.deleteFailed;
    } finally {
      busy = false;
    }
  }

  /** 구역에 초점을 둔다(`/음성모델`이 부른다). */
  export function focus(): void {
    root?.focus({ preventScroll: true });
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Enter' && status?.available && !status.present && !status.downloading) {
      e.preventDefault();
      void download();
    }
  }
</script>

<!-- 구역 전체가 Enter를 받는다(받기). 단추로도 된다. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="model" bind:this={root} tabindex="-1" role="group" aria-label={MODEL_TEXT.title} data-testid="model-section" {onkeydown}>
  {#if status === null}
    <p class="line sub">{MODEL_TEXT.loading}</p>
  {:else if !status.available}
    <p class="line sub" data-testid="model-not-ready">{MODEL_TEXT.notReady}</p>
  {:else}
    <p class="line sub">{MODEL_TEXT.intro}</p>
    <div class="row">
      {#if status.present}
        <span class="state" data-testid="model-state">{presentLine(status.bytes)}</span>
        <button class="ghost" onclick={() => void remove()} disabled={busy}>{MODEL_TEXT.delete}</button>
      {:else if status.downloading}
        <span class="state" role="status" data-testid="model-state">{downloadingLine(status.received, status.bytes)}</span>
        <button class="ghost" onclick={() => void remove()} disabled={busy}>{MODEL_TEXT.stop}</button>
      {:else}
        <span class="state" data-testid="model-state">{absentLine(status.bytes)}</span>
        <button class="ghost" onclick={() => void download()} disabled={busy}>
          {MODEL_TEXT.download} <span class="keycap">Enter</span>
        </button>
      {/if}
    </div>
    {#if errorText}
      <p class="line warn" role="status" data-testid="model-error">{errorText}</p>
    {/if}
  {/if}
  {#if note}
    <p class="line note" role="status" data-testid="model-note">{note}</p>
  {/if}
</div>

<style>
  .model { display: flex; flex-direction: column; gap: 6px; font-size: 13px; line-height: 1.5; }
  .model:focus { outline: none; }
  .model:focus-visible { outline: 2px solid var(--accent); outline-offset: 4px; border-radius: 8px; }
  .line { margin: 0; }
  .sub { color: var(--sub); }
  .warn { color: var(--warn); }
  .note { color: var(--text); }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .state { font-weight: 700; font-variant-numeric: tabular-nums; }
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
  .ghost:hover:not(:disabled) { background: var(--keycap); }
  .ghost:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ghost:disabled { opacity: 0.5; cursor: not-allowed; }
</style>
