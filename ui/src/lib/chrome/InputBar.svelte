<script module lang="ts">
  export interface BarAction { label: string; key: string; primary?: boolean; onclick: () => void }
</script>

<script lang="ts">
  // 입력 막대: 아래쪽 한 줄 입력. 첫 글자로 방식(고치기·명령·찾기)을 가려 겉모습과 안내를 바꾼다.
  // variant="ask"는 입력 대신 물음과 단추 둘을 보여 주는 모양(처음 켰을 때의 한 줄 물음).
  import { detectMode, modeInfo, stripPrefix, type InputMode } from './inputMode';

  
  let {
    value = $bindable(''),
    onsubmit,
    variant = 'input',
    question = '',
    actions = [],
    placeholder,
  }: {
    value?: string;
    onsubmit?: (e: { mode: InputMode; text: string; raw: string }) => void;
    variant?: 'input' | 'ask';
    question?: string;
    actions?: BarAction[];
    /** 비어 있을 때 안내 글을 바꾸고 싶으면. */
    placeholder?: string;
  } = $props();

  const mode = $derived(detectMode(value));
  const info = $derived(modeInfo[mode]);
  const hintId = 'bar-hint';

  function submit() {
    const raw = value;
    if (!raw.trim()) return;
    onsubmit?.({ mode, text: stripPrefix(raw, mode), raw });
  }
  function onkeydown(e: KeyboardEvent) {
    // 한글 조합 중의 Enter는 글자를 끝맺는 키다. 보내지 않는다.
    if (e.key === 'Enter' && !e.isComposing && e.keyCode !== 229) {
      e.preventDefault();
      submit();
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
        bind:value
        {onkeydown}
        placeholder={placeholder && mode === 'edit' ? placeholder : info.placeholder}
        aria-label="입력 막대"
        aria-describedby={hintId}
        autocomplete="off"
        spellcheck="false"
      />
      <span id={hintId} class="sr-only">{info.guide}</span>
      {#if mode !== 'edit'}<span class="chip">{info.label}</span>{/if}
      <button class="enter" aria-label="보내기" onclick={submit}>Enter</button>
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
