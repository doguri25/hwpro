<script module lang="ts">
  export interface BarAction { label: string; key: string; primary?: boolean; onclick: () => void }
  /** 고치기 방식의 오른쪽 딱지: 무엇을 보내는가. `label`은 화면 읽기용이고 `heard`는 막대가 화면 읽기로 알리는 글이다. */
  export interface SendChip { text: string; label: string; heard: string }
</script>

<script lang="ts">
  // 입력 막대: 아래쪽 한 줄 입력. 첫 글자로 방식(고치기·명령·찾기)을 가려 겉모습과 안내를 바꾼다.
  // variant="ask"는 입력 대신 물음과 단추 둘을 보여 주는 모양(처음 켰을 때의 한 줄 물음).
  // 명령 방식(`/`)이면 막대 위에 명령 목록(CommandList)을 띄운다. 초점은 입력칸에 남고 ↑↓·Home·End·Enter·Esc를 목록에 넘긴다.
  // 목록의 내용(항목)은 부르는 쪽이 `items`로 준다. Esc는 먼저 목록을 닫고, 목록이 없을 때 막대를 떠난다.
  import { untrack } from 'svelte';
  import { detectMode, modeInfo, replaceInfo, scopeItems, stripPrefix, type CommandScope, type InputMode } from './inputMode';
  import { parseFindQuery } from '../find/findQuery';
  import CommandList from './CommandList.svelte';
  import { filterItems, placeList, type CommandItem } from './commandList';
  import { FORMAT_TEXT } from '../format/formatText';
  import { repeats } from '../heldKey';
  import RecButton from './RecButton.svelte';
  import VoiceRing from '../rec/VoiceRing.svelte';
  import type { Voice } from '../rec/voice.svelte';

  let {
    value = $bindable(''),
    focused = $bindable(false),
    composing = $bindable(false),
    listHeight = $bindable(0),
    onsubmit,
    sending = null,
    onlook,
    variant = 'input',
    question = '',
    actions = [],
    placeholder,
    count = '',
    note = '',
    live = '',
    onstep,
    onescape,
    onblank,
    aside,
    items = [],
    scope = 'all',
    onpick,
    listOnly = false,
    busy = false,
    recording = '',
    recStarting = false,
    recKeys,
    voice = null,
    onrecord,
  }: {
    value?: string;
    /** 입력칸에 초점이 있다(명령 목록이 열려 있어도 초점은 입력칸에 남는다). */
    focused?: boolean;
    /** 막대에서 글자를 조합하고 있다. */
    composing?: boolean;
    /** 막대 위에 뜬 명령 목록이 차지한 높이(없으면 0). 알림이 그 위로 비킨다. */
    listHeight?: number;
    /** `at`: 글쇠나 단추를 누른 때. */
    onsubmit?: (e: { mode: InputMode; text: string; raw: string; at: number }) => void;
    /** 고치기 방식에서 지금 보낼 것의 딱지. */
    sending?: SendChip | null;
    /** 보내는 내용을 보자고 했다(고치기 방식의 Shift+Enter, 딱지 누르기). */
    onlook?: (text: string) => void;
    variant?: 'input' | 'ask';
    question?: string;
    actions?: BarAction[];
    /** 비어 있을 때 안내 글을 바꾸고 싶으면. */
    placeholder?: string;
    /** 찾기 방식에서 이름표 대신(바꾸기면 이름표 옆에) 보이는 차례 글('3 / 12', '없음', '…'). */
    count?: string;
    /** 막대 아래에 작게 보이는 글줄: 찾기 방식에서 어디서 몇 곳을 찾았는지, 고치기 방식에서 AI를 끈 문서라는 것. */
    note?: string;
    /** 화면 읽기용 찾기 알림(aria-live). */
    live?: string;
    /** 찾기 방식(바꾸기 아님)의 Enter(1) / Shift+Enter(-1). */
    onstep?: (dir: 1 | -1) => void;
    /** Esc. */
    onescape?: () => void;
    /** 빈 막대의 Enter. `at`: 글쇠나 단추를 누른 때. */
    onblank?: (at: number) => void;
    /** 막대보다 먼저 글쇠를 듣는 것(제안 카드). 받았으면 true. */
    aside?: (e: KeyboardEvent) => boolean;
    /** 명령 방식에서 목록에 보일 항목(걸러 내기는 막대 글로 목록이 한다). */
    items?: CommandItem[];
    /** `para`면 문단 명령만(Alt+T). */
    scope?: CommandScope;
    /** 목록에서 줄을 골랐을 때(Enter·누르기). */
    onpick?: (item: CommandItem) => void;
    /** 이 목록에서 고르는 것이 막대에 온 까닭의 전부다(한자): Esc가 목록만 닫지 않고 바로 막대를 떠난다. */
    listOnly?: boolean;
    /** 처리 중(AI가 답을 찾는 중, 첫 바퀴 D3): 고리가 `gather` 빛으로 흐른다. */
    busy?: boolean;
    /** 녹음 중이면 지난 시간 글('00:12'). 비어 있으면 녹음 중이 아니다(첫 바퀴 E3a). */
    recording?: string;
    /** 마이크를 여는 중: 녹음 단추가 도는 표시가 된다. */
    recStarting?: boolean;
    /** 녹음 단추의 도움말에 적을 글쇠. */
    recKeys?: string;
    /** 녹음 중 목소리 크기: 녹음 단추의 파형과 막대 둘레의 파형이 본다. */
    voice?: Voice | null;
    /** 녹음 단추(시작·멈추기). 없으면 녹음 중에만 표시로 보인다. */
    onrecord?: () => void;
  } = $props();

  const mode = $derived(detectMode(value));
  const replacing = $derived(mode === 'find' && (parseFindQuery(value)?.replace ?? null) !== null);
  const info = $derived(modeInfo[mode]);
  const guide = $derived(replacing ? replaceInfo.guide : info.guide);
  const hintId = 'bar-hint';
  const listId = 'bar-command-list';
  let input = $state<HTMLInputElement>();
  let barEl = $state<HTMLElement>();
  let list = $state<ReturnType<typeof CommandList>>();
  let activeId = $state<string | null>(null);
  /** Esc로 목록을 닫았다. 막대 글이 바뀌면 다시 연다. */
  let closed = $state(false);
  let seen = untrack(() => value);
  $effect(() => {
    if (value === seen) return;
    seen = value;
    closed = false;
  });
  const scoped = $derived(scopeItems(items, scope));
  const listOpen = $derived(variant === 'input' && mode === 'command' && !closed && filterItems(scoped, value).length > 0);
  let vw = $state(0);
  let vh = $state(0);
  let anchor = $state({ left: 0, top: 0, width: 0, height: 0 });
  // 목록은 화면 좌표(position: fixed)로 막대 위에 둔다. 열릴 때와 창 크기가 바뀔 때 막대 자리를 잰다.
  $effect(() => {
    if (!listOpen || !barEl) return;
    void [vw, vh];
    const r = barEl.getBoundingClientRect();
    anchor = { left: r.left, top: r.top, width: r.width, height: r.height };
  });
  const view = $derived({ left: 0, top: 0, width: vw, height: vh });
  $effect(() => {
    const at = listOpen ? placeList(anchor, view, filterItems(scoped, value).length) : null;
    listHeight = at?.side === 'above' ? at.height : 0;
  });

  /** 입력칸이 초점을 쥐고 있다. 창이 뒤에 있어도 참이다(`focused`는 그때 거짓이 된다). */
  export function hasFocus(): boolean {
    return !!input && document.activeElement === input;
  }

  /** 막대에 초점. `selectAll`이면 글 전체를 고르고, 아니면 커서를 끝에 둔다. */
  export function focus(selectAll = false): void {
    if (!input) return;
    input.focus();
    if (selectAll) input.select();
    else input.setSelectionRange(input.value.length, input.value.length);
  }

  /**
   * 명령 방식으로 열고 목록을 보인다(Alt+Insert·Alt+Delete의 표 넣기·지우기 목록, 표 글쇠 S의 `/나누기 `).
   * 막대 글을 `text`로 바꾸고, Esc로 닫혀 있던 목록을 다시 열고, 초점을 준다(커서는 끝).
   */
  export function openList(text = '/'): void {
    value = text;
    seen = text;
    closed = false;
    focus();
  }

  function submit(at: number) {
    const raw = value;
    if (!raw.trim()) return onblank?.(at);
    onsubmit?.({ mode, text: stripPrefix(raw, mode), raw, at });
  }
  function look() {
    if (value.trim()) onlook?.(stripPrefix(value, 'edit'));
  }
  /** Enter 키와 Enter 단추가 같이 쓴다: 찾기 방식은 차례 옮기기(보내지 않는다), 바꾸기·고치기·명령 방식은 보낸다. */
  function enter(dir: 1 | -1, at: number) {
    if (mode === 'find' && !replacing) onstep?.(dir);
    else if (mode === 'edit' && dir === -1) look();
    else submit(at);
  }
  /** 막대의 단추를 눌러도 초점은 입력칸에 남는다: 입력칸을 떠나면 보낼 곳의 칠이 걷힌다. 단추에서 누르고 있는 Enter의 되풀이는 듣지 않는다. */
  function keep(node: HTMLElement) {
    const stay = (e: Event) => {
      if (hasFocus()) e.preventDefault();
    };
    const once = (e: KeyboardEvent) => {
      if (e.key === 'Enter' && repeats(e)) e.preventDefault();
    };
    node.addEventListener('mousedown', stay);
    node.addEventListener('keydown', once);
    return () => {
      node.removeEventListener('mousedown', stay);
      node.removeEventListener('keydown', once);
    };
  }
  function onkeydown(e: KeyboardEvent) {
    // 한글 조합 중의 Enter·Esc는 글자를 끝맺거나 조합을 거두는 키다. 막대 동작으로 쓰지 않는다.
    if (e.isComposing || e.keyCode === 229) return;
    if (aside?.(e)) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    if (listOpen && !(listOnly && e.key === 'Escape') && list?.handleKey(e)) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      // 고치기의 Enter는 글을 밖으로 보내고, 명령에는 한 번 더 묻는 것이 있다: 누르고 있는 글쇠의 되풀이는 듣지 않는다.
      if ((mode === 'edit' || mode === 'command') && repeats(e)) return;
      enter(e.shiftKey ? -1 : 1, e.timeStamp);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      onescape?.();
    }
  }
</script>

<svelte:window bind:innerWidth={vw} bind:innerHeight={vh} />

{#if listOpen}
  <CommandList
    bind:this={list}
    bind:activeId
    id={listId}
    items={scoped}
    query={value}
    {anchor}
    {view}
    label={FORMAT_TEXT.listLabel}
    onpick={(it) => onpick?.(it)}
    onclose={() => (closed = true)}
  />
{/if}

<div class="bar" class:ask={variant === 'ask'} data-mode={variant === 'ask' ? 'ask' : mode} data-busy={busy ? '' : undefined} data-recording={recording ? '' : undefined} aria-busy={busy} bind:this={barEl}>
  <div class="ring"></div>
  {#if recording && voice}<VoiceRing {voice} />{/if}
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
        oncompositionstart={() => (composing = true)}
        oncompositionend={() => (composing = false)}
        onfocus={() => (focused = true)}
        onblur={() => (focused = composing = false)}
        placeholder={placeholder && mode === 'edit' ? placeholder : info.placeholder}
        aria-label="입력 막대"
        aria-describedby={hintId}
        role={mode === 'command' ? 'combobox' : undefined}
        aria-autocomplete={mode === 'command' ? 'list' : undefined}
        aria-expanded={mode === 'command' ? listOpen : undefined}
        aria-controls={listOpen ? listId : undefined}
        aria-activedescendant={listOpen && activeId ? activeId : undefined}
        autocomplete="off"
        spellcheck="false"
      />
      <span id={hintId} class="sr-only">{guide}</span>
      <span class="sr-only" aria-live="polite" data-testid="find-live">{live || (mode !== 'edit' ? '' : (sending?.heard ?? note))}</span>
      {#if replacing}<span class="chip">{replaceInfo.label}</span>{/if}
      {#if mode === 'find' && count !== ''}<span class="chip count" data-testid="find-count">{count}</span>
      {:else if mode === 'edit' && sending}<button class="chip send" data-testid="send-chip" aria-label={sending.label} title={sending.label} onclick={look} {@attach keep}>{sending.text}</button>
      {:else if mode !== 'edit' && !replacing}<span class="chip">{info.label}</span>{/if}
      {#if onrecord || recording}<RecButton time={recording} starting={recStarting} keys={recKeys} {voice} onclick={onrecord} />{/if}
      <button class="enter" aria-label={mode === 'find' && !replacing ? '다음 찾기' : '보내기'} onclick={(e) => enter(1, e.timeStamp)} {@attach keep}>Enter</button>
    {/if}
  </div>
  {#if variant === 'input' && mode !== 'command' && note}<p class="where" data-testid="find-where">{note}</p>{/if}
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
  /* 처리 중: 고리를 테마의 gather 두 빛으로 바꾸고 천천히 흘린다(움직임을 줄이면 멈춘 빛). */
  .bar[data-busy] { --ring: linear-gradient(100deg, var(--gather-a), var(--gather-b), var(--gather-a)); --halo: color-mix(in srgb, var(--gather-b) 45%, transparent); }
  .bar[data-busy] .ring { background-size: 200% 100%; animation: gather-flow 1.6s linear infinite; }
  @keyframes gather-flow { to { background-position: -200% 0; } }
  @media (prefers-reduced-motion: reduce) { .bar[data-busy] .ring { animation: none; } }
  :global([data-effects='plain']) .bar[data-busy] .ring { animation: none; }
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

  /* 막대 아래 틈의 작은 글줄. 종이가 밑으로 지나가므로 바탕을 둔다. */
  .where {
    position: absolute;
    left: 50%;
    top: calc(100% + 8px);
    transform: translateX(-50%);
    box-sizing: border-box;
    width: max-content;
    max-width: calc(100vw - 48px);
    margin: 0;
    padding: 0 12px;
    border-radius: 11px;
    background: var(--glass-bar);
    color: var(--text);
    font-size: 12px;
    line-height: 22px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    pointer-events: none;
  }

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
  .bar[data-recording] { --halo: color-mix(in srgb, var(--accent) 38%, transparent); }
  button.chip { all: unset; }
  .chip.send {
    box-sizing: border-box;
    flex: none;
    padding: 3px 11px;
    border-radius: 11px;
    background: color-mix(in srgb, var(--accent) 16%, var(--inset));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 55%, transparent);
    color: var(--accent);
    font-size: 12px;
    font-weight: 700;
    line-height: 18px;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .chip.send:focus-visible { outline: 2px solid var(--text); outline-offset: 2px; }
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
