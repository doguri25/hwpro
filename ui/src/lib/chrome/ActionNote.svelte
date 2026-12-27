<script lang="ts">
  // 단추 하나가 달린 알림(M3g: 돌아간 뒤 `… 모습으로 돌아갔습니다.` + `되돌리기`). 글만 있는 알림(App의 `say`)과 같은 자리·모양이고
  // 정한 시간(기본 8초)이 지나거나 단추를 누르면 사라진다. 다시 띄우려면 부르는 쪽이 새로 그린다({#key}).

  let {
    text,
    action,
    onaction,
    ondone,
    onfocusreturn,
    ms = 8000,
    since = 0,
    above = false,
  }: {
    text: string;
    /** 단추 글. */
    action: string;
    /** 단추를 눌렀다(사라지기 전에 부른다). */
    onaction: () => void;
    /** 사라졌다(단추·시간). */
    ondone?: () => void;
    /** 사라질 때 초점이 이 알림 안에 있었다: 초점을 돌려줄 곳(편집 면)을 부르는 쪽이 정한다. */
    onfocusreturn?: () => void;
    /** 스스로 사라지기까지(ms). */
    ms?: number;
    /** 바뀌면 그 시간을 처음부터 다시 센다. null이면 세지 않는다(창이 뒤에 있다). */
    since?: number | null;
    /** 입력 막대가 보이는 화면: 막대를 가리지 않게 위로 올린다(글 알림과 같다). */
    above?: boolean;
  } = $props();

  let shown = $state(true);
  let box = $state<HTMLElement>();
  let btn = $state<HTMLButtonElement>();

  /** 키보드로 단추에 닿게 한다(편집 면에서 Shift+Tab 길). 단추가 있으면 true. */
  export function focus(): boolean {
    if (!shown || !btn) return false;
    btn.focus();
    return true;
  }

  function finish() {
    if (!shown) return;
    // 초점이 알림 안에 있으면 사라지며 문서 밖으로 떨어지지 않게 돌려준다.
    const had = !!box && box.contains(document.activeElement);
    shown = false;
    ondone?.();
    if (had) onfocusreturn?.();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape' || e.defaultPrevented) return;
    e.preventDefault();
    finish();
  }

  function press() {
    if (!shown) return;
    onaction();
    finish();
  }

  $effect(() => {
    if (since === null) return;
    const t = setTimeout(finish, ms);
    return () => clearTimeout(t);
  });
</script>

{#if shown}
  <div bind:this={box} class="anote glass card" class:above role="status" aria-live="polite" data-testid="action-note">
    <span class="text">{text}</span>
    <button bind:this={btn} type="button" onclick={press} {onkeydown}>{action}</button>
  </div>
{/if}

<style>
  /* App의 글 알림(.note)과 같은 자리·모양. 단추를 누를 수 있게 이 상자만 눌림을 받는다. */
  .anote {
    position: absolute; left: 50%; bottom: 14px; transform: translateX(-50%);
    display: flex; align-items: center; gap: 12px;
    margin: 0; padding: 6px 6px 6px 16px; border-radius: 20px;
    max-width: min(720px, calc(100vw - 48px)); width: max-content;
    font-size: 13px; line-height: 1.45; color: var(--text);
    z-index: 7; pointer-events: auto;
    animation: anote-in 0.16s ease-out;
  }
  .anote.above { bottom: calc(112px + var(--strip, 0px)); }
  .text { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  button {
    flex: none; height: 28px; padding: 0 14px; border-radius: 14px;
    border: 1px solid var(--accent); background: transparent; color: var(--text);
    font: inherit; font-weight: 600; cursor: pointer;
  }
  button:hover { background: color-mix(in srgb, var(--accent) 14%, transparent); }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  @keyframes anote-in { from { opacity: 0; } to { opacity: 1; } }
  @media (prefers-reduced-motion: reduce) { .anote { animation: none; } }
  :global([data-effects='plain']) .anote { animation: none; }
</style>
