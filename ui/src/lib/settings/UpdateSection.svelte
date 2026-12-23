<script lang="ts">
  // `/설정`의 "업데이트" 구역. `/업데이트`도 설정 섬을 열어 이 구역에 초점을 둔다.
  // 저절로 하는 확인의 실패는 말하지 않는다: "최신"·실패 글은 여기서 `지금 확인`을 누른 뒤에만 보인다.
  import { onMount } from 'svelte';
  import { updateSession, type UpdateSession } from '../update/updateSession.svelte';
  import { BackendError } from '../backend';
  import { checkedLine, downloadingLine, installingText, notesTitle, readyLine, UPDATE_TEXT, updateErrorText, versionLine } from '../update/updateText';

  // 시험만 넘긴다. 설정 섬은 props 없이 그린다.
  let { session = updateSession }: { session?: UpdateSession } = $props();

  let asked = $state(false);
  let note = $state('');

  const status = $derived(session.status);
  const working = $derived(!!status && (status.phase === 'checking' || status.phase === 'downloading' || status.phase === 'installing'));
  const result = $derived.by(() => {
    if (!status) return '';
    if (status.phase === 'checking') return UPDATE_TEXT.loading;
    if (status.phase === 'downloading') return downloadingLine(status.received, status.bytes);
    if (status.phase === 'installing') return installingText();
    if (asked && status.error && status.error !== 'UPDATE_CANCELLED') return updateErrorText(status.error);
    if (status.phase === 'ready') return readyLine(status.latest);
    if (status.phase === 'installed') return UPDATE_TEXT.installed;
    return asked && status.checkedAt !== null ? UPDATE_TEXT.latest : '';
  });

  onMount(() => {
    void session.refresh().catch(() => {
      if (!session.status) note = UPDATE_TEXT.statusFailed;
    });
  });

  async function check(): Promise<void> {
    if (working) return;
    note = '';
    asked = true;
    try {
      await session.check();
    } catch (e) {
      asked = false;
      note = updateErrorText(e instanceof BackendError ? e.code : 'UPDATE_FAILED');
    }
  }

  /** 녹음 중. 알약과 같은 규칙으로 막는다. */
  const recording = $derived(session.deps?.blocked() ?? false);

  function relocate(): void {
    note = '';
    void session.relocate((m) => (note = m));
  }

  async function toggle(): Promise<void> {
    if (!status) return;
    note = '';
    try {
      await session.setAuto(!status.auto);
    } catch {
      note = UPDATE_TEXT.autoFailed;
    }
  }
</script>

<div class="update" tabindex="-1" role="group" aria-label={UPDATE_TEXT.title} data-testid="update-section">
  {#if !status}
    {#if !note}<p class="line sub">{UPDATE_TEXT.loading}</p>{/if}
  {:else if status.phase === 'off'}
    <p class="line sub" data-testid="update-off">{UPDATE_TEXT.off}</p>
  {:else}
    <div class="row">
      <span class="state" data-testid="update-version">{versionLine(status.current)}</span>
      <button class="ghost" onclick={() => void check()} disabled={working}>{UPDATE_TEXT.check}</button>
    </div>
    {#if status.misplaced}
      <p class="line" data-testid="update-misplaced">{UPDATE_TEXT.misplaced}</p>
      <button class="ghost move" onclick={relocate} disabled={session.moving || recording}>
        {session.moving && session.settling ? UPDATE_TEXT.settling : session.moving ? UPDATE_TEXT.relocating : recording ? UPDATE_TEXT.relocateRecording : UPDATE_TEXT.relocate}
      </button>
    {/if}
    <p class="line sub" data-testid="update-checked">{checkedLine(status.checkedAt)}</p>
    <div class="row">
      <span>{UPDATE_TEXT.auto}</span>
      <button class="switch" role="switch" aria-checked={status.auto} aria-label={UPDATE_TEXT.auto} onclick={() => void toggle()}>
        {status.auto ? UPDATE_TEXT.on : UPDATE_TEXT.offSwitch}<span class="track" aria-hidden="true"><span class="knob"></span></span>
      </button>
    </div>
    <p class="line" role="status" data-testid="update-result">{result}</p>
    {#if status.latest && status.notes.length > 0}
      <p class="line sub">{notesTitle(status.latest)}</p>
      <ul data-testid="update-notes">
        {#each status.notes as n}<li>{n}</li>{/each}
      </ul>
    {:else if !status.latest && status.arrived && status.arrived.notes.length > 0}
      <p class="line sub">{UPDATE_TEXT.arrivedTitle}</p>
      <ul data-testid="update-notes">
        {#each status.arrived.notes as n}<li>{n}</li>{/each}
      </ul>
    {/if}
    <p class="line sub">{UPDATE_TEXT.outbound}</p>
  {/if}
  {#if note}
    <p class="line" role="status" data-testid="update-note">{note}</p>
  {/if}
</div>

<style>
  .update { display: flex; flex-direction: column; gap: 6px; font-size: 13px; line-height: 1.5; }
  .update:focus { outline: none; }
  .update:focus-visible { outline: 2px solid var(--accent); outline-offset: 4px; border-radius: 8px; }
  .line { margin: 0; }
  .line:empty { display: none; }
  .sub { color: var(--sub); }
  ul { margin: 0; padding-left: 18px; }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .state { font-weight: 700; font-variant-numeric: tabular-nums; }
  .ghost {
    all: unset;
    box-sizing: border-box;
    flex: none;
    display: inline-flex;
    align-items: center;
    height: 28px;
    padding: 0 10px;
    border-radius: 10px;
    font-size: 12px;
    font-weight: 700;
    color: var(--accent);
    cursor: pointer;
  }
  /* 왼쪽 글 줄에 맞춘다(단추 안쪽 여백만큼 당긴다). */
  .move { align-self: flex-start; margin-left: -10px; }
  .switch {
    all: unset;
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 10px;
    border-radius: 10px;
    font-size: 12px;
    font-weight: 700;
    color: var(--sub);
    cursor: pointer;
  }
  .switch[aria-checked='true'] { color: var(--text); }
  .switch:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .track { box-sizing: border-box; width: 34px; height: 20px; padding: 2px; border: 1px solid var(--sub); border-radius: 10px; }
  .knob { display: block; width: 14px; height: 14px; border-radius: 50%; background: var(--sub); }
  .switch[aria-checked='true'] .track { border-color: transparent; background: var(--grad-diag); }
  .switch[aria-checked='true'] .knob { margin-left: auto; background: #fff; box-shadow: 0 0 2px #0008; }
  .ghost:hover:not(:disabled) { background: var(--keycap); }
  .ghost:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ghost:disabled { opacity: 0.5; cursor: not-allowed; }
</style>
