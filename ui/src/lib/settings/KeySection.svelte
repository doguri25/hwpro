<script lang="ts">
  // `/설정`의 "API 키" 구역(첫 바퀴 D1).
  // 키 글은 이 컴포넌트의 칸 값에만 잠깐 있다: 저장을 누르면(Enter) 곧바로 칸을 비우고 핵심부로 넘긴다.
  // 전역 상태·localStorage·콘솔·알림·오류 글에 넣지 않는다. 저장된 뒤에는 "저장됨"과 가린 점(늘 같은 수)만 보인다.
  // 보안 저장소를 쓸 수 없으면 칸을 막고 한 줄로 알린다.
  // 저장되면 곧바로 맞는 키인지 묻는다. 묻는 동안에도 키를 바꾸거나 지울 수 있고, 틀리거나 확인하지 못해도 키는 그대로 둔다.
  import { onMount, tick, untrack } from 'svelte';
  import { backend as appBackend, BackendError, type AppBackend, type SecretStatus } from '../backend';
  import { KEY_MASK, KEY_PROVIDER, KEY_TEXT } from './keyText';
  import { dataChanged, wipedVersion } from './dataChanged.svelte';

  // 시험만 `backend`를 넘긴다. 설정 섬은 props 없이 그린다.
  let { backend = appBackend }: { backend?: AppBackend } = $props();

  let status = $state<SecretStatus | null>(null);
  let value = $state('');
  let busy = $state(false);
  let note = $state('');
  let input = $state<HTMLInputElement>();
  /** 저장·지우기의 차례. 늦게 온 확인 답이 지금 키의 것인지 가른다. */
  let turn = 0;

  const disabled = $derived(busy || status === null || !status.available);

  onMount(() => {
    void refresh();
  });

  const wipesBefore = untrack(wipedVersion);
  $effect(() => {
    if (wipedVersion() === wipesBefore) return;
    turn++;
    untrack(() => void refresh());
  });

  async function refresh(): Promise<void> {
    try {
      status = await backend.secretStatus(KEY_PROVIDER);
    } catch {
      status = { saved: false, available: false };
      note = KEY_TEXT.statusFailed;
    }
  }

  /** 암호 물음을 취소한 뒤처럼 읽지 못한 것을 다시 읽는다. 누를 때만 읽어, 설정을 여는 것으로는 다시 묻지 않는다. */
  async function retry(): Promise<void> {
    if (busy) return;
    busy = true;
    note = '';
    try {
      status = await backend.secretStatus(KEY_PROVIDER, true);
    } catch {
      note = KEY_TEXT.statusFailed;
    } finally {
      busy = false;
    }
    if (!status?.available) return;
    dataChanged();
    await tick();
    input?.focus();
  }

  async function save(): Promise<void> {
    if (disabled) return;
    // 칸을 먼저 비운다. 실패해도 넣은 글은 되비추지 않는다.
    let key = value;
    value = '';
    if (key.trim() === '') {
      note = KEY_TEXT.empty;
      return;
    }
    busy = true;
    const mine = ++turn;
    try {
      await backend.secretSet(KEY_PROVIDER, key);
      key = '';
      status = { saved: true, available: true };
      note = KEY_TEXT.checking;
      dataChanged();
      void check(mine);
    } catch (e) {
      key = '';
      const code = e instanceof BackendError ? e.code : null;
      if (code === 'KEY_STORE_UNAVAILABLE') {
        status = { saved: false, available: false };
        note = '';
      } else {
        note = code === 'BAD_ARGS' ? KEY_TEXT.invalid : KEY_TEXT.saveFailed;
      }
    } finally {
      busy = false;
    }
  }

  async function check(mine: number): Promise<void> {
    const { state } = await backend.secretTest(KEY_PROVIDER).catch(() => ({ state: 'unknown' as const }));
    if (mine === turn) note = KEY_TEXT.check[state];
  }

  async function remove(): Promise<void> {
    if (disabled) return;
    busy = true;
    turn++;
    try {
      await backend.secretDelete(KEY_PROVIDER);
      status = { saved: false, available: true };
      note = KEY_TEXT.didDelete;
      dataChanged();
    } catch (e) {
      if (e instanceof BackendError && e.code === 'KEY_STORE_UNAVAILABLE') {
        status = { saved: false, available: false };
        note = '';
      } else {
        note = KEY_TEXT.deleteFailed;
      }
    } finally {
      busy = false;
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (e.key === 'Enter' && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      void save();
    }
  }
</script>

<div class="key" data-testid="key-section">
  {#if status === null}
    <p class="line sub">{KEY_TEXT.loading}</p>
  {:else if !status.available}
    <div class="line saved">
      <span class="warn" data-testid="key-unavailable">{KEY_TEXT.unavailable}</span>
      <button class="ghost" data-testid="key-retry" onclick={() => void retry()} disabled={busy}>{KEY_TEXT.retry}</button>
    </div>
  {:else if status.saved}
    <div class="line saved">
      <span data-testid="key-saved">{KEY_TEXT.saved} <span class="mask" aria-hidden="true">{KEY_MASK}</span></span>
      <button class="ghost" onclick={() => void remove()} disabled={busy}>{KEY_TEXT.delete}</button>
    </div>
  {:else}
    <p class="line sub">{KEY_TEXT.notSaved}</p>
  {/if}

  <div class="row">
    <input
      bind:this={input}
      type="password"
      autocomplete="off"
      autocapitalize="off"
      spellcheck="false"
      data-gramm="false"
      aria-label={KEY_TEXT.label}
      placeholder={status?.saved ? KEY_TEXT.placeholderReplace : KEY_TEXT.placeholder}
      bind:value
      {disabled}
      {onkeydown}
      autocorrect="off"
    />
    <button class="ghost" onclick={() => void save()} {disabled}>{KEY_TEXT.save}</button>
  </div>
  <p class="line sub hint">{KEY_TEXT.hint}</p>
  {#if note}
    <p class="line note" role="status" data-testid="key-note">{note}</p>
  {/if}
</div>

<style>
  .key { display: flex; flex-direction: column; gap: 6px; font-size: 13px; line-height: 1.5; }
  .line { margin: 0; }
  .sub { color: var(--sub); }
  .warn { color: var(--warn); }
  .hint { font-size: 12px; }
  .note { color: var(--text); }
  .saved { display: flex; align-items: center; justify-content: space-between; gap: 10px; font-weight: 700; }
  .mask { letter-spacing: 1px; font-weight: 400; color: var(--sub); }
  .row { display: flex; align-items: center; gap: 8px; }
  input {
    all: unset;
    box-sizing: border-box;
    flex: 1;
    min-width: 0;
    height: 32px;
    padding: 0 10px;
    border-radius: 10px;
    background: var(--keycap);
    color: var(--text);
    font-size: 13px;
  }
  input::placeholder { color: var(--sub); opacity: 1; }
  input:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  input:disabled { opacity: 0.5; cursor: not-allowed; }
  .ghost {
    all: unset;
    box-sizing: border-box;
    flex: none;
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
