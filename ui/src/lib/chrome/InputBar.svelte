<script module lang="ts">
  export interface BarAction { label: string; key: string; primary?: boolean; onclick: () => void }
</script>

<script lang="ts">
  // 입력 막대: 아래쪽 한 줄 입력. 첫 글자로 방식(고치기·명령·찾기)을 가려 겉모습과 안내를 바꾼다.
  // variant="ask"는 입력 대신 물음과 단추 둘을 보여 주는 모양(처음 켰을 때의 한 줄 물음).
  import { detectMode, modeInfo, replaceInfo, stripPrefix, type InputMode } from './inputMode';
  import { parseFindQuery } from '../find/findQuery';

  let {
    value = $bindable(''),
    onsubmit,
    variant = 'input',
    question = '',
    actions = [],
    placeholder,
    count = '',
    live = '',
    onstep,
    onescape,
  }: {
    value?: string;
    onsubmit?: (e: { mode: InputMode; text: string; raw: string }) => void;
    variant?: 'input' | 'ask';
    question?: string;
    actions?: BarAction[];
    /** 비어 있을 때 안내 글을 바꾸고 싶으면. */
    placeholder?: string;
    /** 찾기 방식에서 이름표 대신(바꾸기면 이름표 옆에) 보이는 차례 글('3 / 12', '없음', '…'). */
    count?: string;
    /** 화면 읽기용 찾기 알림(aria-live). */
    live?: string;
    /** 찾기 방식(바꾸기 아님)의 Enter(1) / Shift+Enter(-1). */
    onstep?: (dir: 1 | -1) => void;
    /** Esc. */
    onescape?: () => void;
  } = $props();

  const mode = $derived(detectMode(value));
  const replacing = $derived(mode === 'find' && (parseFindQuery(value)?.replace ?? null) !== null);
  const info = $derived(modeInfo[mode]);
  const guide = $derived(replacing ? replaceInfo.guide : info.guide);
  const hintId = 'bar-hint';
  let input = $state<HTMLInputElement>();

  /** 막대에 초점. `selectAll`이면 글 전체를 고르고, 아니면 커서를 끝에 둔다. */
  export function focus(selectAll = false): void {
    if (!input) return;
    input.focus();
    if (selectAll) input.select();
    else input.setSelectionRange(input.value.length, input.value.length);
  }

  function submit() {
    const raw = value;
    if (!raw.trim()) return;
    onsubmit?.({ mode, text: stripPrefix(raw, mode), raw });
  }
  /** Enter 키와 Enter 단추가 같이 쓴다: 찾기 방식은 차례 옮기기(보내지 않는다), 바꾸기·고치기·명령 방식은 보낸다. */
  function enter(dir: 1 | -1) {
    if (mode === 'find' && !replacing) onstep?.(dir);
    else submit();
  }
  function onkeydown(e: KeyboardEvent) {
    // 한글 조합 중의 Enter·Esc는 글자를 끝맺거나 조합을 거두는 키다. 막대 동작으로 쓰지 않는다.
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      enter(e.shiftKey ? -1 : 1);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      onescape?.();
    }
  }
</script>

<div class="bar" class:ask={variant === 'ask'} data-mode={variant === 'ask' ? 'ask' : mode}>
  <div class="ring"></div>
  <div class="inner">
    {#if variant === 'ask'}
      <span class="orb" aria-hidden="true"></span>
      <span class="q">{question}</span>
      <span class="acts">
        {#each actions as a (a.label)}
          <button class="act" class:primary={a.primary} onclick={a.onclick}>
            <span>{a.label}</span><span class="keycap">{a.key}</span>
          </button>
        {/each}
      </span>
    {:else}
      <span class="orb" aria-hidden="true">
        {#if mode === 'command'}<b>/</b>
        {:else if mode === 'find'}
          <svg viewBox="0 0 16 16" width="14" height="14"><circle cx="7" cy="7" r="4.6" fill="none" stroke="currentColor" stroke-width="1.8" /><path d="M10.6 10.6L14 14" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" /></svg>
        {/if}
      </span>
      <input
        type="text"
        bind:this={input}
        bind:value
        {onkeydown}
        placeholder={placeholder && mode === 'edit' ? placeholder : info.placeholder}
        aria-label="입력 막대"
        aria-describedby={hintId}
        autocomplete="off"
        spellcheck="false"
      />
      <span id={hintId} class="sr-only">{guide}</span>
      <span class="sr-only" aria-live="polite" data-testid="find-live">{live}</span>
      {#if replacing}<span class="chip">{replaceInfo.label}</span>{/if}
      {#if mode === 'find' && count !== ''}<span class="chip count" data-testid="find-count">{count}</span>
      {:else if mode !== 'edit' && !replacing}<span class="chip">{info.label}</span>{/if}
      <button class="enter" aria-label={mode === 'find' && !replacing ? '다음 찾기' : '보내기'} onclick={() => enter(1)}>Enter</button>
    {/if}
  </div>
</div>

<style>
  .bar {
    --ring: var(--grad);
    --halo: color-mix(in srgb, var(--grad-first) 40%, transparent);
    position: absolute;
    left: 50%;
    bottom: 38px;
    width: min(616px, calc(100vw - 48px));
    height: 54px;
    transform: translateX(-50%);
    z-index: 4;
  }
  .bar.ask { width: min(898px, calc(100vw - 48px)); height: 62px; bottom: 40px; }
  .bar[data-mode='command'] { --ring: linear-gradient(100deg, var(--accent), var(--accent)); --halo: color-mix(in srgb, var(--accent) 38%, transparent); }
  .bar[data-mode='find'] { --ring: linear-gradient(100deg, var(--grad-last), var(--grad-first)); --halo: color-mix(in srgb, var(--grad-last) 38%, transparent); }

  /* 바깥 빛무리 + 고리 */
  .ring {
    position: absolute;
    inset: 0;
    border-radius: 31px;
    background: var(--ring);
    box-shadow: 0 0 38px 4px var(--halo);
  }
  .ring::before, .ring::after { content: ''; position: absolute; border-radius: 40px; background: var(--ring); z-index: -1; }
  .ring::before { inset: -8px; opacity: 0.3; }
  .ring::after { inset: -15px; opacity: 0.12; }
  .bar:focus-within .ring { box-shadow: 0 0 0 3px var(--accent), 0 0 38px 4px var(--halo); }
  .inner {
    position: absolute;
    inset: 2px;
    border-radius: 29px;
    background: var(--glass-bar);
    display: flex;
    align-items: center;
    padding: 0 10px 0 16px;
    gap: 12px;
  }
  :global([data-theme='holo']) .inner { background: rgba(255, 255, 255, 0.97); }
  :global([data-effects='plain']) .ring { box-shadow: none; }

  .orb {
    flex: none;
    width: 26px; height: 26px; border-radius: 50%;
    background: var(--grad-diag);
    display: grid; place-items: center;
    color: var(--on-grad);
    font-size: 16px;
  }
  .orb b { font-weight: 900; line-height: 1; }
  :global([data-effects='full']) .orb { animation: breathe 5s ease-in-out infinite; }
  @keyframes breathe { 50% { transform: scale(1.06); } }

  input {
    all: unset;
    box-sizing: border-box;
    flex: 1;
    min-width: 0;
    font-size: 17.3px;
    font-weight: 400;
    color: var(--text);
    letter-spacing: -0.2px;
  }
  input::placeholder { color: var(--sub); opacity: 1; }
  input:focus-visible { outline: none; }

  .chip {
    flex: none;
    font-size: 12px; font-weight: 700;
    padding: 3px 10px; border-radius: 10px;
    background: var(--inset);
    color: var(--accent);
  }
  .chip.count { font-variant-numeric: tabular-nums; white-space: nowrap; }
  .enter {
    all: unset;
    box-sizing: border-box;
    flex: none;
    height: 32px; min-width: 56px; padding: 0 12px;
    border-radius: 16px;
    background: var(--grad);
    color: var(--on-grad);
    font-size: 13px; font-weight: 700;
    display: grid; place-items: center;
    cursor: pointer;
  }
  .enter:focus-visible { outline: 2px solid var(--text); outline-offset: 2px; }

  .q { flex: 1; font-size: 15.3px; font-weight: 700; white-space: nowrap; }
  .acts { display: flex; gap: 9px; }
  .act {
    all: unset;
    box-sizing: border-box;
    height: 40px; padding: 0 16px;
    border-radius: 15px;
    display: flex; align-items: center; gap: 10px;
    font-size: 14px; font-weight: 700;
    background: var(--inset);
    box-shadow: inset 0 0 0 1px var(--keycap);
    cursor: pointer;
    white-space: nowrap;
  }
  .act.primary { background: var(--grad); color: var(--on-grad); box-shadow: none; }
  .act:focus-visible { outline: 2px solid var(--text); outline-offset: 2px; }
</style>
