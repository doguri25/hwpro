<script lang="ts">
  // `/설정`의 "빛글과 데이터 모두 제거" 구역(첫 바퀴 A3). `/모두제거`도 설정 섬을 열어 이 구역에 초점을 둔다(바로 지우지 않는다).
  // 지울 것을 종류·개수·크기로만 보인다(경로 없음). "문서 파일은 지우지 않습니다."를 늘 함께 보인다.
  // 실수로 지우지 않게 두 걸음: "모두 제거"(Enter) → 확인 줄 → 다시 Enter라야 지운다. Esc는 언제나 취소
  // (확인 줄이면 확인만 거두고, 아니면 설정 섬이 닫힌다).
  // 다 지우면 운영체제 방식으로 앱을 지우라는 안내를 보인 뒤 기존 끝내기 길(`confirmExit`)을 부른다. 브라우저 개발 서버에서는 안내만.
  import { onDestroy, onMount, tick, untrack } from 'svelte';
  import { dataChanged, dataVersion, setWiping, wiped } from './dataChanged.svelte';
  import { planOf } from './wipePlan.svelte';
  import { backend as appBackend, BackendError, type AppBackend, type WipeDone } from '../backend';
  import { confirmExit } from '../native';
  import { blockedUntitled, itemAmount, WIPE_KIND_LABEL, WIPE_TEXT } from './wipeText';

  // 시험만 넘긴다. 설정 섬은 props 없이 그린다.
  let {
    backend = appBackend,
    quit = confirmExit,
    exitDelayMs = 6000,
  }: { backend?: AppBackend; quit?: () => Promise<void> | void; exitDelayMs?: number } = $props();

  type Phase = 'loading' | 'ready' | 'confirm' | 'running' | 'done' | 'error';
  let phase = $state<Phase>('loading');
  // svelte-ignore state_referenced_locally
  const counts = planOf(backend);
  const plan = $derived(counts.plan);
  let result = $state<WipeDone | null>(null);
  let note = $state('');
  let root = $state<HTMLElement>();
  let exitTimer: ReturnType<typeof setTimeout> | undefined;

  const shown = $derived(plan ? plan.items.filter((i) => i.count > 0) : []);
  const blockedText = $derived.by(() => {
    if (!plan?.blocked) return '';
    if (plan.reason === 'untitled' || plan.untitledDocs > 0) return blockedUntitled(plan.untitledDocs);
    if (plan.reason === 'recording') return WIPE_TEXT.blockedRecording;
    if (plan.reason === 'folder') return WIPE_TEXT.blockedFolder;
    return WIPE_TEXT.blockedNow;
  });
  const canStart = $derived(phase === 'ready' && plan !== null && !plan.blocked);
  const clean = $derived(result !== null && result.leftover === 0 && result.keysRemoved);

  onMount(() => {
    void load();
  });

  onDestroy(() => {
    if (exitTimer !== undefined) clearTimeout(exitTimer);
    setWiping(false);
  });

  // 둔 것이나 막는 까닭(문서·녹음)이 달라지면 목록만 갈아 끼운다(확인 줄의 단계는 그대로). 지우는 중과 다 지운 뒤에는 세지 않는다.
  async function recount(): Promise<void> {
    if (phase === 'running' || (phase === 'done' && clean)) return;
    if ((await counts.load()) && (phase === 'error' || phase === 'loading')) {
      phase = 'ready';
      note = '';
    }
  }

  const first = untrack(dataVersion);
  $effect(() => {
    if (dataVersion() !== first) untrack(() => void recount());
  });

  /** 세고 단계를 맞춘다. `from` 단계에서 벗어났으면(그 사이 다른 셈이 풀었으면) 아무것도 바꾸지 않는다. */
  async function load(from: Phase = phase): Promise<void> {
    const ok = await counts.load();
    if (phase !== from) return;
    if (ok) {
      phase = 'ready';
    } else {
      phase = 'error';
      note = WIPE_TEXT.loadFailed;
    }
  }

  /** 지우기가 답했다(일부만 지웠어도): 지운 것을 보이던 곳들이 다시 읽는다. */
  function reread(): void {
    dataChanged();
    wiped();
  }

  async function keepFocus(): Promise<void> {
    await tick();
    root?.focus({ preventScroll: true });
  }

  function start(): void {
    if (!canStart) return;
    note = '';
    phase = 'confirm';
    void keepFocus();
  }

  function cancel(): void {
    if (phase !== 'confirm') return;
    phase = 'ready';
    void keepFocus();
  }

  async function wipe(): Promise<void> {
    if (phase !== 'confirm') return;
    phase = 'running';
    note = '';
    setWiping(true);
    try {
      result = await backend.wipeRun();
      setWiping(false);
      phase = 'done';
      reread();
      if (clean) {
        exitTimer = setTimeout(() => void quit(), exitDelayMs);
      } else {
        // 남은 것이 있다: 끝내지 않고 다시 할 수 있게 목록을 새로 센다.
        note = result.leftover > 0 ? WIPE_TEXT.leftover(result.leftover) : WIPE_TEXT.keysLeft;
        await load();
      }
    } catch (e) {
      setWiping(false);
      const blocked = e instanceof BackendError && e.code === 'WIPE_BLOCKED';
      reread();
      await load();
      if (blocked && plan && !plan.blocked) note = WIPE_TEXT.blockedNow;
      else if (!blocked) note = WIPE_TEXT.failed;
    }
    void keepFocus();
  }

  function quitNow(): void {
    if (exitTimer !== undefined) clearTimeout(exitTimer);
    exitTimer = undefined;
    void quit();
  }

  /** 구역에 초점을 둔다(`/모두제거`가 부른다). */
  export function focus(): void {
    root?.focus({ preventScroll: true });
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Enter') {
      // 단추 위 Enter가 click으로 한 번 더 가지 않게 막는다(한 Enter = 한 걸음).
      e.preventDefault();
      if (phase === 'confirm') void wipe();
      else if (phase === 'ready') start();
      else if (phase === 'done' && clean) quitNow();
    } else if (e.key === 'Escape' && phase === 'running') {
      e.preventDefault();
    } else if (e.key === 'Escape' && phase === 'confirm') {
      // 확인만 거둔다. 설정 섬은 defaultPrevented를 보고 닫지 않는다.
      e.preventDefault();
      cancel();
    }
  }
</script>

<!-- 구역 전체가 Enter·Esc를 받는다(두 걸음 확인). 단추에도 같은 일이 있어 마우스로도 된다. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="wipe" bind:this={root} tabindex="-1" role="group" aria-label={WIPE_TEXT.title} data-testid="wipe-section" {onkeydown}>
  <p class="line">{WIPE_TEXT.intro}</p>
  <p class="line strong" data-testid="wipe-keep-docs">{WIPE_TEXT.keepDocs}</p>

  {#if phase === 'loading'}
    <p class="line sub">{WIPE_TEXT.loading}</p>
  {:else if plan && phase !== 'error' && !(phase === 'done' && clean)}
    {#if shown.length === 0}
      <p class="line sub">{WIPE_TEXT.nothing}</p>
    {:else}
      <ul class="items" data-testid="wipe-items">
        {#each shown as it (it.kind)}
          <li data-kind={it.kind}>
            <span>{WIPE_KIND_LABEL[it.kind]}</span>
            <span class="amount">{itemAmount(it.kind, it.count, it.bytes)}</span>
          </li>
        {/each}
      </ul>
    {/if}
    {#if blockedText && phase !== 'done'}
      <p class="line warn" role="status" data-testid="wipe-blocked">{blockedText}</p>
    {/if}
  {/if}

  {#if phase === 'ready' && plan}
    <div class="row">
      <button class="danger" data-testid="wipe-start" onclick={start} disabled={!canStart}>{WIPE_TEXT.start}</button>
    </div>
  {:else if phase === 'confirm'}
    <div class="confirm" role="alertdialog" aria-label={WIPE_TEXT.confirm} data-testid="wipe-confirm">
      <p class="line strong warn">{WIPE_TEXT.confirm}</p>
      <p class="line">{WIPE_TEXT.confirmDocs}</p>
      <div class="row">
        <button class="danger" onclick={() => void wipe()}>{WIPE_TEXT.doWipe} <span class="keycap">Enter</span></button>
        <button class="ghost" onclick={cancel}>{WIPE_TEXT.cancel} <span class="keycap">Esc</span></button>
      </div>
    </div>
  {:else if phase === 'running'}
    <p class="line sub" role="status">{WIPE_TEXT.running}</p>
  {:else if phase === 'done' && clean}
    <p class="line strong" role="status" data-testid="wipe-done">{WIPE_TEXT.done}</p>
    <div class="row">
      <button class="ghost" onclick={quitNow}>{WIPE_TEXT.quit} <span class="keycap">Enter</span></button>
    </div>
  {/if}

  {#if note}
    <p class="line note" role="status" data-testid="wipe-note">{note}</p>
  {/if}
</div>

<style>
  .wipe { display: flex; flex-direction: column; gap: 6px; font-size: 13px; line-height: 1.5; }
  .wipe:focus { outline: none; }
  .wipe:focus-visible { outline: 2px solid var(--accent); outline-offset: 4px; border-radius: 8px; }
  .line { margin: 0; }
  .sub { color: var(--sub); }
  .warn { color: var(--warn); }
  .strong { font-weight: 700; }
  .note { color: var(--text); }
  .items { list-style: none; margin: 2px 0; padding: 0; display: flex; flex-direction: column; gap: 2px; }
  .items li { display: flex; justify-content: space-between; gap: 10px; }
  .amount { color: var(--sub); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .confirm { display: flex; flex-direction: column; gap: 6px; }
  .row { display: flex; align-items: center; gap: 8px; }
  .danger, .ghost {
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
    cursor: pointer;
  }
  .danger { color: var(--warn); background: var(--keycap); }
  .ghost { color: var(--accent); }
  .danger:hover:not(:disabled), .ghost:hover:not(:disabled) { background: var(--keycap); }
  .danger:focus-visible, .ghost:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .danger:disabled { opacity: 0.5; cursor: not-allowed; }
</style>
